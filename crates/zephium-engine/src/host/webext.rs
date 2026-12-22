//! The browser side of the WebKit extension runtime: on macOS 15.4 or later,
//! one runtime per durable profile, attached from that profile's first view.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use objc2::rc::{Retained, Weak};
use objc2::{MainThreadMarker, Message};
use objc2_app_kit::{
    NSAppearance, NSAppearanceCustomization, NSAppearanceNameAqua, NSAppearanceNameDarkAqua,
    NSPopover,
};
use objc2_app_kit::{NSMenu, NSMenuItem, NSPopoverBehavior, NSView};
use objc2_foundation::{NSPoint, NSRect, NSRectEdge, NSSize, NSString};
use objc2_web_kit::{WKWebExtensionAction, WKWebView, WKWebViewConfiguration, WKWebsiteDataStore};
use zephium_core::extension_data::{
    ExtensionDataCall, ExtensionDataChange, ExtensionDataInterest, ExtensionDataReply,
};
use zephium_core::extensions::{
    ExtensionActionRejection, ExtensionActionRequest, ExtensionActionRevision,
    ExtensionActionScope, ExtensionActionSettlement, ExtensionActionSnapshot,
    ExtensionActionSnapshotSettlement, ExtensionActionState, ExtensionBrowserRequest,
    ExtensionBrowserRequestAction, ExtensionBrowserRequestId, ExtensionBrowserRequestResult,
    ExtensionBrowserRequestSettlement, ExtensionBrowserSurface, ExtensionBrowserSurfaceGeneration,
    ExtensionButtonMenuRow, ExtensionRuntimeGeneration, ExtensionRuntimeInstance,
};
use zephium_core::geometry::Rect;
use zephium_core::ids::{ExtensionInstallId, ItemId, ProfileId, WindowId};
use zephium_core::ports::engine::{EngineEvent, Partition, WebExtensionLoad, WebExtensionLoaded};
use zephium_webext_macos::{
    DownloadRequest, ExtensionSpec, Grants, Host, LogLevel, Runtime, TabRequest, TabRequestDone,
    TabSnapshot, WindowSnapshot,
};

use objc2::runtime::ProtocolObject;
use objc2::{DefinedClass, MainThreadOnly};
use objc2_foundation::{NSObjectProtocol, NSURLRequest, NSURL};
use objc2_web_kit::{WKNavigationDelegate, WKUIDelegate};

use super::permits::{EventPermit, Sink};

#[derive(Default)]
pub(crate) struct WebextHost {
    profiles: HashMap<ProfileId, ProfileRuntime>,
    // Extensions loaded earlier in this session: loading one again (turning it
    // back on, an update) gets no startup event to wake its worker.
    loaded_before: std::collections::HashSet<(ProfileId, String)>,
    pages: HashMap<ItemId, Page>,
    /// Watches for the shortcuts extensions registered, once one is on.
    keys: Option<Retained<objc2::runtime::AnyObject>>,
    #[cfg(test)]
    unsupported: bool,
}

struct Popup {
    anchor: Weak<NSView>,
    popover: Weak<NSPopover>,
    page: Weak<WKWebView>,
}

thread_local! {
    static POPUP: RefCell<Option<Popup>> = const { RefCell::new(None) };
    static DARK: Cell<Option<bool>> = const { Cell::new(None) };
}

fn style_popup(page: &WKWebView, dark: bool) {
    // The shell can override the system appearance. Apply it only to the
    // extension view, leaving the browser window's system observer alone.
    let name = unsafe {
        if dark {
            NSAppearanceNameDarkAqua
        } else {
            NSAppearanceNameAqua
        }
    };
    page.setAppearance(NSAppearance::appearanceNamed(name).as_deref());
    // WebKit leaves the popup clear, and dark words of a popup that names no
    // ground then stand on the window's dark material. Every other browser
    // gives it the page's own canvas.
    let on = objc2_foundation::NSNumber::new_bool(true);
    let _: () = unsafe {
        objc2::msg_send![page, setValue: &*on, forKey: objc2_foundation::ns_string!("drawsBackground")]
    };
}

pub fn extension_appearance(dark: bool) {
    DARK.set(Some(dark));
    if let Some(page) = POPUP.with_borrow(|slot| slot.as_ref()?.page.load()) {
        style_popup(&page, dark);
    }
}

/// Called for browser windows only. A sheet or a file panel temporarily
/// taking key status must leave the extension document alive.
pub fn extension_window(window: &dyn raw_window_handle::HasWindowHandle, showing: bool) {
    let Ok(handle) = window.window_handle() else {
        return;
    };
    let raw_window_handle::RawWindowHandle::AppKit(raw) = handle.as_raw() else {
        return;
    };
    let close = POPUP.with_borrow_mut(|slot| {
        let popup = slot.as_ref()?;
        let same = popup
            .anchor
            .load()
            .is_some_and(|parent| std::ptr::eq(&*parent, raw.ns_view.as_ptr().cast::<NSView>()));
        (showing != same)
            .then(|| slot.take()?.popover.load())
            .flatten()
    });
    if let Some(popover) = close.filter(|p| p.isShown()) {
        popover.close();
    }
}

const UNSUPPORTED: &str = "Extensions need macOS 15.4 or later";

/// An extension page shown in an extension-owned tab.
struct Page {
    profile: ProfileId,
    view: Retained<WKWebView>,
    stage: Retained<crate::platform::imp::ContentStage>,
    _delegate: Retained<PageDelegate>,
}

pub(crate) enum BrowserRequestOutcome {
    NotOurs,
    Settled,
    /// The shell made an extension-owned tab; the page still has to be put
    /// into it.
    Page {
        extension_id: String,
        url: String,
        done: Option<TabRequestDone>,
    },
}

// One deadline for the whole batch. A slow extension cannot renew it.
struct Startup {
    deadline: Instant,
    waiting: RefCell<Vec<(EventPermit, wry::NavigationDecision)>>,
}

impl Startup {
    fn new() -> Self {
        Self {
            deadline: Instant::now() + Duration::from_millis(1500),
            waiting: RefCell::default(),
        }
    }

    fn wait(self: &Rc<Self>, permit: EventPermit, answer: wry::NavigationDecision) {
        use objc2_foundation::{NSRunLoop, NSRunLoopCommonModes, NSTimer};
        if permit.active_token().is_none() {
            return;
        }
        let remaining = self.deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() || self.waiting.borrow().len() >= 64 {
            answer.allow();
            return;
        }
        self.waiting.borrow_mut().push((permit, answer));
        if self.waiting.borrow().len() != 1 {
            return;
        }
        let weak = Rc::downgrade(self);
        let release = block2::RcBlock::new(move |_: std::ptr::NonNull<NSTimer>| {
            if let Some(group) = weak.upgrade() {
                group.release();
            }
        });
        // The timer must run during a menu or modal sheet as well.
        unsafe {
            let timer = NSTimer::scheduledTimerWithTimeInterval_repeats_block(
                remaining.as_secs_f64(),
                false,
                &release,
            );
            NSRunLoop::mainRunLoop().addTimer_forMode(&timer, NSRunLoopCommonModes);
        }
    }

    fn release(&self) {
        let waiting = self.waiting.take();
        for (permit, answer) in waiting {
            if permit.active_token().is_some() {
                answer.allow();
            }
        }
    }
}

impl Drop for Startup {
    fn drop(&mut self) {
        self.release();
    }
}

struct ProfileRuntime {
    starting: std::rc::Weak<Startup>,
    runtime: Option<Runtime>,
    store: Retained<WKWebsiteDataStore>,
    bridge: Rc<Bridge>,
    downloads: Rc<RefCell<super::webext_downloads::DownloadNumbers>>,
    installs: HashMap<ExtensionInstallId, Install>,
    surface: Option<ExtensionBrowserSurface>,
    page_script: Option<zephium_webext_macos::PageScript>,
}

impl ProfileRuntime {
    /// Chrome closes an extension's own pages when it is turned off or
    /// removed; left open they would also keep its process running.
    fn close_pages(&self, extension_id: &str) {
        let Some(runtime) = &self.runtime else {
            return;
        };
        for tab in runtime.tabs_showing(extension_id) {
            if let Some(item) = self.bridge.item(tab) {
                self.bridge.request(
                    ExtensionBrowserRequestAction::CloseTab { tab: item },
                    Box::new(|_| {}),
                );
            }
        }
    }
}

struct Install {
    extension_id: String,
    generation: ExtensionRuntimeGeneration,
    loaded: bool,
    // Unlike the public revision, this identity cannot be reused when the
    // only installation is removed and reloaded. It gates async auth enablement.
    auth_load: Rc<()>,
}

impl WebextHost {
    fn supported(&self) -> bool {
        #[cfg(test)]
        if self.unsupported {
            return false;
        }
        zephium_webext_macos::supported()
    }

    pub(super) fn downloads_runtime(
        &self,
        profile: ProfileId,
    ) -> Option<(
        &Runtime,
        Rc<RefCell<super::webext_downloads::DownloadNumbers>>,
    )> {
        self.profiles
            .get(&profile)
            .and_then(|entry| Some((entry.runtime.as_ref()?, entry.downloads.clone())))
    }

    pub(super) fn data_store(&self, profile: ProfileId) -> Option<&Retained<WKWebsiteDataStore>> {
        self.profiles.get(&profile).map(|p| &p.store)
    }

    /// A fresh configuration for one of the profile's tabs, attached to its
    /// runtime when supported. The runtime is created with the profile's
    /// first view, so every tab can run content scripts on macOS 15.4 or later.
    pub(crate) fn configuration(
        &mut self,
        profile: ProfileId,
        sink: &Sink,
    ) -> Retained<WKWebViewConfiguration> {
        let mtm = MainThreadMarker::new().expect("engine host runs on the main thread");
        let entry = self.profile(profile, sink);
        let configuration = unsafe { WKWebViewConfiguration::new(mtm) };
        unsafe { configuration.setWebsiteDataStore(&entry.store) };
        if let Some(runtime) = &entry.runtime {
            runtime.configure(&configuration);
        } else {
            // SAFETY: configuration was made on the main thread here; the NSString outlives the call.
            unsafe {
                configuration.setApplicationNameForUserAgent(Some(&NSString::from_str(
                    zephium_webext_macos::application_name(),
                )));
            }
        }
        configuration
    }

    /// The scriptlet context of a profile whose runtime exists; `None` too
    /// below macOS 15.4.
    pub(super) fn page_script(
        &self,
        profile: ProfileId,
    ) -> Option<&zephium_webext_macos::PageScript> {
        self.profiles.get(&profile)?.page_script.as_ref()
    }

    pub(super) fn page_scripts(&self) -> impl Iterator<Item = &zephium_webext_macos::PageScript> {
        self.profiles
            .values()
            .filter_map(|entry| entry.page_script.as_ref())
    }

    /// Prepares the profile and, when supported, its runtime before its first view.
    pub(super) fn prepare(&mut self, profile: ProfileId, sink: &Sink) {
        self.profile(profile, sink);
    }

    #[cfg(all(debug_assertions, feature = "check-app"))]
    pub(super) fn prepare_check(
        &mut self,
        profile: ProfileId,
        sink: &Sink,
        store: Retained<WKWebsiteDataStore>,
    ) {
        self.profile_with_store(profile, sink, Some(store));
    }

    pub(super) fn attach_check(
        &self,
        profile: ProfileId,
        store: &WKWebsiteDataStore,
        configuration: &WKWebViewConfiguration,
    ) -> Option<()> {
        let entry = self.profiles.get(&profile)?;
        if !std::ptr::eq(&*entry.store, store) {
            return None;
        }
        entry.runtime.as_ref()?.configure(configuration);
        Some(())
    }

    fn profile(&mut self, profile: ProfileId, sink: &Sink) -> &mut ProfileRuntime {
        self.profile_with_store(profile, sink, None)
    }

    fn profile_with_store(
        &mut self,
        profile: ProfileId,
        sink: &Sink,
        ephemeral: Option<Retained<WKWebsiteDataStore>>,
    ) -> &mut ProfileRuntime {
        let supported = self.supported();
        self.profiles.entry(profile).or_insert_with(|| {
            let mtm = MainThreadMarker::new().expect("engine host runs on the main thread");
            let (store, identifier) = match ephemeral {
                Some(store) => (store, None),
                None => {
                    let identifier = profile_uuid(profile);
                    (
                        unsafe { WKWebsiteDataStore::dataStoreForIdentifier(&identifier, mtm) },
                        Some(identifier),
                    )
                }
            };
            let bridge = Rc::new(Bridge {
                profile,
                sink: sink.clone(),
                ids: RefCell::new(IdMap::default()),
                pending: RefCell::new(HashMap::new()),
                pending_pages: RefCell::new(HashMap::new()),
                next_request: Cell::new(1),
                popup: RefCell::new(None),
                popup_click: Cell::new(0),
                self_weak: RefCell::new(std::rc::Weak::new()),
                repeats: RefCell::new(HashMap::new()),
                access: RefCell::new(HashMap::new()),
                auth_enabled: Cell::new(true),
                auth_extensions: RefCell::new(std::collections::HashSet::new()),
                data: RefCell::new(HashMap::new()),
            });
            *bridge.self_weak.borrow_mut() = Rc::downgrade(&bridge);
            let runtime =
                supported.then(|| Runtime::new(mtm, &store, identifier.as_deref(), bridge.clone()));
            let page_script = runtime.as_ref().map(|runtime| {
                zephium_webext_macos::PageScript::new(runtime.controller(), identifier.is_none())
            });
            ProfileRuntime {
                starting: Default::default(),
                runtime,
                store,
                bridge,
                downloads: Rc::default(),
                installs: HashMap::new(),
                surface: None,
                page_script,
            }
        })
    }

    pub(super) fn await_extensions(
        &self,
        partition: Partition,
        view: &wry::WebView,
        permit: &EventPermit,
    ) {
        use wry::WebViewExtMacOS;
        if !crate::store_allows_extensions(partition) {
            return;
        }
        let Some(profile) = self.profiles.get(&partition.profile()) else {
            return;
        };
        let group = profile.starting.clone();
        if group.strong_count() == 0 {
            return;
        }
        let permit = permit.clone();
        view.defer_next_navigation(move |answer| {
            if let Some(startup) = group.upgrade() {
                startup.wait(permit, answer);
            } else if permit.active_token().is_some() {
                answer.allow();
            }
        });
    }

    pub(crate) fn load(&mut self, profile: ProfileId, load: WebExtensionLoad, sink: &Sink) {
        if !self.supported() {
            sink.emit(EngineEvent::WebExtensionSettled {
                profile,
                install: load.install,
                result: Err(UNSUPPORTED.into()),
            });
            sink.emit(EngineEvent::ExtensionActionsInvalidated { profile });
            return;
        }
        let reloaded = !self
            .loaded_before
            .insert((profile, load.extension_id.clone()));
        let entry = self.profile(profile, sink);
        entry
            .bridge
            .auth_extensions
            .borrow_mut()
            .remove(&load.extension_id);
        entry.bridge.deny_access(Some(&load.extension_id));
        cancel_extension_auth_flows(profile, &load.extension_id);
        if let Some(install) = entry.installs.remove(&load.install) {
            entry
                .bridge
                .auth_extensions
                .borrow_mut()
                .remove(&install.extension_id);
            entry.bridge.deny_access(Some(&install.extension_id));
            cancel_extension_auth_flows(profile, &install.extension_id);
            // Their views belong to the context being replaced.
            entry.close_pages(&install.extension_id);
            if let Some(runtime) = &entry.runtime {
                runtime.unload(&install.extension_id);
            }
        }
        let generation = entry
            .installs
            .values()
            .map(|install| install.generation.get())
            .max()
            .and_then(|generation| ExtensionRuntimeGeneration::new(generation + 1))
            .unwrap_or(ExtensionRuntimeGeneration::new(1).expect("nonzero"));
        let auth_load = Rc::new(());
        entry.installs.insert(
            load.install,
            Install {
                extension_id: load.extension_id.clone(),
                generation,
                loaded: false,
                auth_load: auth_load.clone(),
            },
        );
        let spec = ExtensionSpec {
            id: load.extension_id.clone(),
            root: load.root,
            grants: Grants::Explicit {
                permissions: load.permissions,
                match_patterns: load.match_patterns,
            },
            external_native_messaging: load.external_native_messaging,
            native_messaging_grantable: load.native_messaging_grantable,
            inspectable: true,
            verify_background_start: true,
        };
        let install = load.install;
        let start_background = load.start_background || reloaded;
        let sink = sink.clone();
        let Some(runtime) = &entry.runtime else {
            sink.emit(EngineEvent::WebExtensionSettled {
                profile,
                install,
                result: Err(UNSUPPORTED.into()),
            });
            sink.emit(EngineEvent::ExtensionActionsInvalidated { profile });
            return;
        };
        // Each native completion owns one strong reference. The last one
        // releases the profile's initial navigations, including on failure.
        let startup = entry.starting.upgrade().unwrap_or_else(|| {
            let group = Rc::new(Startup::new());
            entry.starting = Rc::downgrade(&group);
            group
        });
        runtime.load(spec, move |result| {
            let result = result.map(|loaded| {
                let extension_id = loaded.id.clone();
                super::dispatch::best_effort_with(move |host| {
                    if let Some(entry) = host.webext.profiles.get_mut(&profile)
                        && let Some(install) = entry
                            .installs
                            .get_mut(&install)
                            .filter(|install| Rc::ptr_eq(&install.auth_load, &auth_load))
                    {
                        #[cfg(all(debug_assertions, feature = "check-app"))]
                        if crate::store_allows_extensions(Partition::Ephemeral(profile))
                            && let Some(context) = entry
                                .runtime
                                .as_ref()
                                .and_then(|r| r.context(&extension_id))
                        {
                            // WebKit counts the check's memory-only store as private.
                            unsafe { context.setHasAccessToPrivateData(true) };
                        }
                        install.loaded = true;
                        entry
                            .bridge
                            .auth_extensions
                            .borrow_mut()
                            .insert(extension_id.clone());
                        if start_background && let Some(runtime) = &entry.runtime {
                            runtime.start_background(&extension_id, |_| {});
                        }
                        host.webext.watch_keys();
                    }
                    drop(startup);
                });
                WebExtensionLoaded {
                    name: loaded.name,
                    version: loaded.version,
                }
            });
            if let Err(error) = &result {
                eprintln!("extensions: {} failed to load: {error}", install);
            }
            sink.emit(EngineEvent::WebExtensionSettled {
                profile,
                install,
                result,
            });
            sink.emit(EngineEvent::ExtensionActionsInvalidated { profile });
        });
    }

    /// A page never sees a key an extension's shortcut takes, as in Chrome.
    fn watch_keys(&mut self) {
        if self.keys.is_some() {
            return;
        }
        let taken = block2::RcBlock::new(|event: std::ptr::NonNull<objc2_app_kit::NSEvent>| {
            // SAFETY: AppKit lends the event for this local callback.
            let took = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                crate::perform_extension_command(unsafe { event.as_ref() })
            }));
            if took.unwrap_or_default() {
                std::ptr::null_mut()
            } else {
                event.as_ptr()
            }
        });
        // SAFETY: a local, main-thread monitor needs no input permission.
        self.keys = unsafe {
            objc2_app_kit::NSEvent::addLocalMonitorForEventsMatchingMask_handler(
                objc2_app_kit::NSEventMask::KeyDown,
                &taken,
            )
        };
    }

    pub(crate) fn unload(&mut self, profile: ProfileId, install: ExtensionInstallId, sink: &Sink) {
        if let Some(entry) = self.profiles.get_mut(&profile)
            && let Some(install) = entry.installs.remove(&install)
        {
            entry
                .bridge
                .auth_extensions
                .borrow_mut()
                .remove(&install.extension_id);
            entry.bridge.deny_access(Some(&install.extension_id));
            cancel_extension_auth_flows(profile, &install.extension_id);
            entry.close_pages(&install.extension_id);
            if let Some(runtime) = &entry.runtime {
                runtime.unload(&install.extension_id);
            }
            sink.emit(EngineEvent::ExtensionActionsInvalidated { profile });
        }
    }

    /// Removes an extension for good: unloads it and erases what it stored.
    /// Its origin's data can only be cleared from one of its own pages, so a
    /// disabled extension is loaded first, without its background.
    pub(crate) fn remove(&mut self, profile: ProfileId, load: WebExtensionLoad, sink: &Sink) {
        self.loaded_before
            .remove(&(profile, load.extension_id.clone()));
        let entry = self.profile(profile, sink);
        entry
            .bridge
            .auth_extensions
            .borrow_mut()
            .remove(&load.extension_id);
        entry.bridge.deny_access(Some(&load.extension_id));
        cancel_extension_auth_flows(profile, &load.extension_id);
        entry.installs.remove(&load.install);
        sink.emit(EngineEvent::ExtensionActionsInvalidated { profile });
        let id = load.extension_id;
        entry.close_pages(&id);
        let Some(runtime) = &entry.runtime else {
            return;
        };
        if runtime.context(&id).is_some() {
            return runtime.erase(&id, || {});
        }
        let spec = ExtensionSpec {
            id: id.clone(),
            root: load.root,
            grants: Grants::Explicit {
                permissions: load.permissions,
                match_patterns: load.match_patterns,
            },
            external_native_messaging: false,
            native_messaging_grantable: false,
            inspectable: false,
            verify_background_start: true,
        };
        runtime.load(spec, move |_| {
            super::dispatch::best_effort_with(move |host| {
                if let Some(entry) = host.webext.profiles.get(&profile)
                    && let Some(runtime) = &entry.runtime
                {
                    runtime.erase(&id, || {});
                }
            });
        });
    }

    /// Mirrors the shell's windows and tabs into WebKit.
    pub(crate) fn publish(
        &mut self,
        surface: &ExtensionBrowserSurface,
        view_for: impl Fn(ItemId) -> Option<Retained<WKWebView>>,
        window_for: impl Fn(WindowId) -> Option<Retained<objc2_app_kit::NSWindow>>,
    ) {
        let Some(entry) = self.profiles.get_mut(&surface.profile()) else {
            return;
        };
        let Some(runtime) = &entry.runtime else {
            return;
        };
        let windows: Vec<WindowSnapshot> = {
            let mut ids = entry.bridge.ids.borrow_mut();
            surface
                .windows()
                .iter()
                .filter(|window| !window.is_private())
                .map(|window| WindowSnapshot {
                    id: ids.window(window.id()),
                    tabs: window
                        .tabs()
                        .iter()
                        .map(|tab| TabSnapshot {
                            id: ids.tab(tab.id()),
                            title: tab.title().to_owned(),
                            url: tab.url().map(str::to_owned),
                            loading: tab.loading(),
                            pinned: tab.pinned(),
                        })
                        .collect(),
                    active: window.active().map(|tab| ids.tab(tab)),
                    frame: (0.0, 0.0, 1200.0, 800.0),
                })
                .collect()
        };
        let focused = surface
            .focused()
            .map(|window| entry.bridge.ids.borrow_mut().window(window));
        runtime.publish(&windows, focused);
        for window in surface
            .windows()
            .iter()
            .filter(|window| !window.is_private())
        {
            let id = entry.bridge.ids.borrow_mut().window(window.id());
            runtime.bind_window(id, window_for(window.id()).as_deref());
            for tab in window.tabs() {
                let id = entry.bridge.ids.borrow_mut().tab(tab.id());
                runtime.set_audio(id, tab.muted(), tab.audible());
            }
        }
        let open: std::collections::HashSet<ItemId> = surface.tabs().map(|tab| tab.id()).collect();
        settle_abandoned_auth_flows(surface.profile(), &open);
        // The engine's own views are the truth for residency; the shell's flag
        // trails view creation and would unbind a view bound on insertion.
        let mut views = Vec::new();
        for tab in surface.tabs() {
            let id = entry.bridge.ids.borrow_mut().tab(tab.id());
            // Extension pages are not engine views; without this, every
            // publish after one opens unbinds it, so its messages arrive
            // without a sender tab and the extension cannot close it.
            let view = view_for(tab.id()).or_else(|| {
                self.pages
                    .get(&tab.id())
                    .filter(|page| page.profile == surface.profile())
                    .map(|page| page.view.clone())
            });
            if zephium_webext_macos::tracing() {
                eprintln!(
                    "webext-trace: publish tab {id} resident={} view={} url={:?}",
                    tab.resident(),
                    view.is_some(),
                    tab.url().map(|u| u.split('?').next().unwrap_or(u))
                );
            }
            views.push((id, view));
        }
        runtime.bind_views(views.iter().map(|(id, view)| (*id, view.as_deref())));
        entry.surface = Some(surface.clone());
    }

    /// Offers a site's sign-in challenge to the profile's extensions; `done`
    /// gets their answer, or `None` when the person should be asked.
    pub(crate) fn auth_required(
        &self,
        profile: ProfileId,
        details: zephium_webext_macos::AuthDetails,
        done: Box<dyn FnOnce(Option<zephium_webext_macos::AuthAnswer>)>,
    ) {
        match self
            .profiles
            .get(&profile)
            .and_then(|entry| entry.runtime.as_ref())
        {
            Some(runtime) => runtime.auth_required(details, done),
            None => done(None),
        }
    }

    pub(crate) fn bind_view(&mut self, profile: ProfileId, tab: ItemId, view: Option<&WKWebView>) {
        if view.is_none() {
            settle_auth_flows(
                |flow| flow.profile == profile && flow.tab.get() == Some(tab),
                "The sign-in tab was closed or its native view retired.",
                false,
            );
        }
        if let Some(entry) = self.profiles.get_mut(&profile)
            && let Some(runtime) = &entry.runtime
        {
            let id = entry.bridge.ids.borrow_mut().tab(tab);
            runtime.bind_view(id, view);
        }
    }

    pub(super) fn cancel_profile_auth_flows(&mut self, profile: ProfileId) {
        if let Some(entry) = self.profiles.get(&profile) {
            entry.bridge.auth_enabled.set(false);
            entry.bridge.deny_access(None);
        }
        settle_auth_flows(
            |flow| flow.profile == profile,
            "The sign-in profile was closed.",
            false,
        );
    }

    pub(super) fn cancel_auth_flows(&mut self) {
        for entry in self.profiles.values() {
            entry.bridge.auth_enabled.set(false);
            entry.bridge.deny_access(None);
        }
        settle_auth_flows(|_| true, "The browser is shutting down.", false);
    }

    pub(crate) fn actions(
        &mut self,
        profile: ProfileId,
        tab: ItemId,
        surface_generation: ExtensionBrowserSurfaceGeneration,
    ) -> ExtensionActionSnapshotSettlement {
        let Some(entry) = self.profiles.get_mut(&profile) else {
            return ExtensionActionSnapshotSettlement::Rejected(
                ExtensionActionRejection::RuntimeUnavailable,
            );
        };
        let Some(runtime) = &entry.runtime else {
            return ExtensionActionSnapshotSettlement::Rejected(
                ExtensionActionRejection::RuntimeUnavailable,
            );
        };
        let tab_id = entry.bridge.ids.borrow_mut().tab(tab);
        let tab_object = runtime.tab_object(tab_id);
        let mut actions = Vec::new();
        for (install_id, install) in &entry.installs {
            if !install.loaded {
                continue;
            }
            let Some(context) = runtime.context(&install.extension_id) else {
                continue;
            };
            let Some(action) = (unsafe { context.actionForTab(tab_object.as_deref()) }) else {
                continue;
            };
            let label = first_line(&unsafe { action.label() }.to_string());
            let badge = first_line(&unsafe { action.badgeText() }.to_string());
            let icon = crate::platform::imp::rasterize_action_icon(&action);
            let revision = presentation_revision(&label, &badge, icon.as_ref().map(|i| i.rgba()));
            let runtime = ExtensionRuntimeInstance::new(profile, *install_id, install.generation);
            let badge = truncate(
                &badge,
                zephium_core::extensions::MAX_EXTENSION_ACTION_BADGE_BYTES,
            );
            // WebKit keeps the unread flag after an extension clears its badge.
            let unread = unsafe { action.hasUnreadBadgeText() } && !badge.is_empty();
            match ExtensionActionState::new(
                runtime,
                ExtensionActionScope::Tab(tab),
                revision,
                truncate(
                    &label,
                    zephium_core::extensions::MAX_EXTENSION_ACTION_LABEL_BYTES,
                ),
                badge,
                icon,
                unsafe { action.isEnabled() },
                unsafe { action.presentsPopup() },
                unread,
            ) {
                Ok(state) => actions.push(state),
                Err(error) => {
                    eprintln!(
                        "extensions: {} action not shown: {error:?}",
                        install.extension_id
                    )
                }
            }
        }
        actions.sort_by_key(|action| action.runtime().install_id());
        match ExtensionActionSnapshot::new(profile, tab, surface_generation, actions) {
            Ok(snapshot) => ExtensionActionSnapshotSettlement::Applied(snapshot),
            Err(_) => ExtensionActionSnapshotSettlement::Rejected(
                ExtensionActionRejection::NativeAdmissionFailed,
            ),
        }
    }

    /// Runs the extension command `event` is the shortcut of, in the profile
    /// of the focused window, as Chrome does before the page sees the key.
    /// The browser's own menu shortcuts keep precedence. `_execute_action`
    /// goes through the toolbar so its popup hangs from the button.
    pub(crate) fn perform_command(&self, event: &objc2_app_kit::NSEvent) -> bool {
        let Some((profile, entry, runtime, surface)) =
            self.profiles.iter().find_map(|(profile, entry)| {
                let runtime = entry.runtime.as_ref()?;
                let surface = entry.surface.as_ref().filter(|s| s.focused().is_some())?;
                Some((*profile, entry, runtime, surface))
            })
        else {
            return false;
        };
        let mut found: Option<(ExtensionInstallId, _, _, _)> = None;
        for (install_id, install) in &entry.installs {
            if !install.loaded || found.as_ref().is_some_and(|(id, ..)| id < install_id) {
                continue;
            }
            let Some(context) = runtime.context(&install.extension_id) else {
                continue;
            };
            if let Some(command) = unsafe { context.commandForEvent(event) } {
                found = Some((*install_id, install.generation, context, command));
            }
        }
        let Some((install, generation, context, command)) = found else {
            return false;
        };
        let Some(mtm) = MainThreadMarker::new() else {
            return false;
        };
        if objc2_app_kit::NSApplication::sharedApplication(mtm)
            .mainMenu()
            .is_some_and(|menu| menu_claims(&menu, event))
        {
            return false;
        }
        if event.isARepeat() {
            return true;
        }
        let identifier = unsafe { command.identifier() }.to_string();
        if matches!(
            identifier.as_str(),
            "_execute_action" | "_execute_browser_action" | "_execute_page_action"
        ) {
            if let Some(tab) = shortcut_tab(surface.windows(), surface.focused()) {
                entry
                    .bridge
                    .sink
                    .emit(EngineEvent::ExtensionActionShortcutRequested {
                        runtime: ExtensionRuntimeInstance::new(profile, install, generation),
                        tab,
                        surface_generation: surface.generation(),
                    });
            }
        } else {
            unsafe { context.performCommand(&command) };
        }
        true
    }

    /// Runs a toolbar action. A popup is presented from WebKit's delegate
    /// callback, anchored to the button the user clicked.
    pub(crate) fn invoke(
        &mut self,
        request: ExtensionActionRequest,
        parent: Option<Retained<NSView>>,
    ) -> ExtensionActionSettlement {
        let profile = request.runtime().profile();
        let Some(entry) = self.profiles.get_mut(&profile) else {
            return ExtensionActionSettlement::Rejected(
                ExtensionActionRejection::RuntimeUnavailable,
            );
        };
        let Some(runtime) = &entry.runtime else {
            return ExtensionActionSettlement::Rejected(
                ExtensionActionRejection::RuntimeUnavailable,
            );
        };
        let Some(install) = entry.installs.get(&request.runtime().install_id()) else {
            return ExtensionActionSettlement::Rejected(
                ExtensionActionRejection::RuntimeUnavailable,
            );
        };
        let extension_id = install.extension_id.clone();
        let tab = entry.bridge.ids.borrow_mut().tab(request.tab());
        let Some(clicked) = runtime.context(&extension_id) else {
            return ExtensionActionSettlement::Rejected(
                ExtensionActionRejection::RuntimeUnavailable,
            );
        };
        if let Some(rows) = request.menu_rows() {
            let tab_object = runtime.tab_object(tab);
            // SAFETY: the context and tab object are live on the WebKit main thread.
            let Some(action) = runtime
                .context(&extension_id)
                .and_then(|context| unsafe { context.actionForTab(tab_object.as_deref()) })
            else {
                return ExtensionActionSettlement::Rejected(
                    ExtensionActionRejection::ActionUnavailable,
                );
            };
            if let Some(parent) = parent {
                let sink = entry.bridge.sink.clone();
                present_action_menu(
                    &action,
                    parent,
                    request.anchor().rect(),
                    rows.clone(),
                    move |command| {
                        sink.emit(EngineEvent::ExtensionActionMenuSelected { profile, command });
                    },
                );
            }
            return ExtensionActionSettlement::Dispatched;
        }
        let click = entry.bridge.popup_click.get().wrapping_add(1);
        entry.bridge.popup_click.set(click);
        *entry.bridge.popup.borrow_mut() = parent.map(|parent| (parent, request.anchor().rect()));
        // WebKit drops what a popup sends while the worker sleeps, and the
        // popup then waits forever; wake it first (immediate when running).
        let waking = extension_id.clone();
        let clicked = objc2::rc::Weak::from_retained(&clicked);
        runtime.wake_then(&waking, move || {
            super::dispatch::best_effort_with(move |host| {
                if let Some(entry) = host.webext.profiles.get(&profile) {
                    let Some(runtime) = &entry.runtime else {
                        return;
                    };
                    // A newer click owns the anchor once it has stored its own.
                    let release = || {
                        if entry.bridge.popup_click.get() == click {
                            entry.bridge.popup.borrow_mut().take();
                        }
                    };
                    // An unload or reload while the worker was waking leaves
                    // this click without the context it was made on.
                    let same = match (clicked.load(), runtime.context(&extension_id)) {
                        (Some(clicked), Some(current)) => std::ptr::eq(&*clicked, &*current),
                        _ => false,
                    };
                    if !same {
                        return release();
                    }
                    // Only a popup consumes the anchor; left behind, it would
                    // retain the button and place a later action.openPopup
                    // on it, perhaps in a window since closed.
                    let tab_object = runtime.tab_object(tab);
                    let popup = runtime
                        .context(&extension_id)
                        .and_then(|context| unsafe { context.actionForTab(tab_object.as_deref()) })
                        .is_some_and(|action| unsafe { action.presentsPopup() });
                    if !popup {
                        release();
                    }
                    runtime.perform_action(&extension_id, Some(tab));
                }
            });
        });
        ExtensionActionSettlement::Dispatched
    }

    /// Completes an extension's tab request with the shell's answer. Returns
    /// false when the request is not one of this runtime's.
    pub(crate) fn settle_browser_request(
        &mut self,
        profile: ProfileId,
        request: ExtensionBrowserRequestId,
        settlement: ExtensionBrowserRequestSettlement,
    ) -> BrowserRequestOutcome {
        let Some(entry) = self.profiles.get(&profile) else {
            return BrowserRequestOutcome::NotOurs;
        };
        if let Some(page) = entry.bridge.pending_pages.borrow_mut().remove(&request) {
            if entry.runtime.is_none() {
                if let Some(done) = page.done {
                    done(Err(UNSUPPORTED.into()));
                }
                return BrowserRequestOutcome::Settled;
            }
            return match settlement {
                ExtensionBrowserRequestSettlement::Applied(
                    ExtensionBrowserRequestResult::ExtensionPageAuthorized { .. },
                ) => BrowserRequestOutcome::Page {
                    extension_id: page.extension_id,
                    url: page.url,
                    done: page.done,
                },
                _ => {
                    if let Some(done) = page.done {
                        done(Err("The browser declined to open the page.".into()));
                    }
                    BrowserRequestOutcome::Settled
                }
            };
        }
        let Some(done) = entry.bridge.pending.borrow_mut().remove(&request) else {
            return BrowserRequestOutcome::NotOurs;
        };
        if entry.runtime.is_none() {
            done(Err(UNSUPPORTED.into()));
            return BrowserRequestOutcome::Settled;
        }
        match settlement {
            ExtensionBrowserRequestSettlement::Applied(
                ExtensionBrowserRequestResult::CreatedTab(tab),
            ) => {
                let id = entry.bridge.ids.borrow_mut().tab(tab);
                done(Ok(Some(id)));
            }
            ExtensionBrowserRequestSettlement::Applied(_) => done(Ok(None)),
            ExtensionBrowserRequestSettlement::Rejected(rejection) => done(Err(format!(
                "The browser declined the request ({rejection:?})."
            ))),
        }
        BrowserRequestOutcome::Settled
    }

    /// Shows an extension page in the tab the shell created for it.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn present_page(
        &mut self,
        profile: ProfileId,
        tab: ItemId,
        stage: Retained<crate::platform::imp::ContentStage>,
        permit: Arc<std::sync::atomic::AtomicBool>,
        extension_id: &str,
        url: &str,
        sink: &Sink,
    ) -> Result<(), String> {
        let entry = self
            .profiles
            .get(&profile)
            .ok_or("no runtime for this profile")?;
        let context = entry
            .runtime
            .as_ref()
            .ok_or(UNSUPPORTED)?
            .context(extension_id)
            .ok_or("the extension is not running")?;
        let configuration = unsafe { context.webViewConfiguration() }
            .ok_or("the extension has no page configuration")?;
        crate::platform::imp::proxy::apply(
            &configuration,
            crate::network::for_profile(profile)?.as_ref(),
        )?;
        let mtm = MainThreadMarker::new().ok_or("main thread required")?;
        let frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(960.0, 720.0));
        let view = unsafe {
            WKWebView::initWithFrame_configuration(WKWebView::alloc(mtm), frame, &configuration)
        };
        let origin = format!("chrome-extension://{extension_id}/");
        let delegate = PageDelegate::new(
            mtm,
            profile,
            tab,
            origin,
            sink.clone(),
            Rc::downgrade(&entry.bridge),
        );
        unsafe {
            view.setNavigationDelegate(Some(ProtocolObject::from_ref(&*delegate)));
            view.setUIDelegate(Some(ProtocolObject::from_ref(&*delegate)));
            view.setInspectable(true);
        }
        let url = NSURL::URLWithString(&NSString::from_str(url)).ok_or("invalid page address")?;
        if !stage.insert_view(tab, Retained::into_super(view.clone()), permit) {
            return Err("the tab could not take the page".into());
        }
        unsafe { view.loadRequest(&NSURLRequest::requestWithURL(&url)) };
        let _ = stage.set_ready(tab);
        let id = entry.bridge.ids.borrow_mut().tab(tab);
        if let Some(runtime) = &entry.runtime {
            runtime.bind_view(id, Some(&view));
        }
        self.pages.insert(
            tab,
            Page {
                profile,
                view,
                stage,
                _delegate: delegate,
            },
        );
        Ok(())
    }

    pub(crate) fn tab_number(&self, profile: ProfileId, tab: ItemId) -> u64 {
        self.profiles
            .get(&profile)
            .map_or(0, |entry| entry.bridge.ids.borrow_mut().tab(tab))
    }

    /// Closes an extension page; false when `tab` shows none.
    pub(crate) fn close_page(&mut self, tab: ItemId) -> bool {
        let Some(page) = self.pages.remove(&tab) else {
            return false;
        };
        unsafe {
            page.view.stopLoading();
            page.view.setNavigationDelegate(None);
            page.view.setUIDelegate(None);
        }
        page.stage.remove_view(tab);
        if let Some(entry) = self.profiles.get(&page.profile)
            && let Some(runtime) = &entry.runtime
        {
            let id = entry.bridge.ids.borrow_mut().tab(tab);
            runtime.bind_view(id, None);
        }
        true
    }

    /// Reload (0), back (1), forward (2) or stop (3) on an extension page.
    pub(crate) fn navigate_page(&self, tab: ItemId, action: u8) -> bool {
        let Some(page) = self.pages.get(&tab) else {
            return false;
        };
        unsafe {
            match action {
                0 => drop(page.view.reload()),
                1 => drop(page.view.goBack()),
                2 => drop(page.view.goForward()),
                _ => page.view.stopLoading(),
            }
        }
        true
    }
}

/// The tab a toolbar shortcut acts on: the focused window's active one.
/// Private windows run no extensions, as the snapshot WebKit gets leaves them
/// out, so a shortcut pressed there does nothing.
fn shortcut_tab(
    windows: &[zephium_core::extensions::ExtensionBrowserWindow],
    focused: Option<WindowId>,
) -> Option<ItemId> {
    windows
        .iter()
        .find(|window| Some(window.id()) == focused && !window.is_private())
        .and_then(|window| window.active())
}

/// Chrome's `contextMenus.ACTION_MENU_TOP_LEVEL_LIMIT`.
const ACTION_MENU_TOP_LEVEL_LIMIT: usize = 6;

objc2::define_class!(
    #[unsafe(super(objc2::runtime::NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "ZephiumExtensionMenuTarget"]
    #[ivars = Cell<Option<usize>>]
    struct ExtensionMenuTarget;

    impl ExtensionMenuTarget {
        #[unsafe(method(chooseExtensionMenuItem:))]
        fn choose(&self, item: &NSMenuItem) {
            if item.isEnabled() {
                self.ivars().set(usize::try_from(item.tag()).ok());
            }
        }
    }
);

/// Pops up WebKit's action items followed by the browser's rows. WebKit's items
/// run `contextMenus.onClicked` and grant activeTab themselves. The menu tracks
/// in a run loop of its own, so it opens after the host is released.
fn present_action_menu(
    action: &WKWebExtensionAction,
    parent: Retained<NSView>,
    anchor: Rect,
    rows: Arc<[ExtensionButtonMenuRow]>,
    relay: impl FnOnce(String) + Send + 'static,
) {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    // SAFETY: the retained WebKit action is live on the main thread.
    let items: Vec<_> = unsafe { action.menuItems() }
        .iter()
        .take(ACTION_MENU_TOP_LEVEL_LIMIT)
        .collect();
    let bound = dispatch2::MainThreadBound::new((action.retain(), items, parent), mtm);
    dispatch2::DispatchQueue::main().exec_async(move || {
        let Some(mtm) = MainThreadMarker::new() else {
            return;
        };
        let (action, items, parent) = bound.into_inner(mtm);
        // The profile may retire or the view close while this waits.
        // SAFETY: the retained action and its context are read on the main thread.
        let loaded = unsafe { action.webExtensionContext() }
            .is_some_and(|context| unsafe { context.isLoaded() });
        if !loaded || parent.window().is_none() {
            return;
        }
        let target = ExtensionMenuTarget::alloc(mtm).set_ivars(Cell::new(None));
        // SAFETY: the target was allocated on the main thread and its Rust
        // ivars were set before calling NSObject's initializer.
        let target: Retained<ExtensionMenuTarget> =
            unsafe { objc2::msg_send![super(target), init] };
        let menu = NSMenu::new(mtm);
        menu.setAutoenablesItems(false);
        let mut needs_separator = false;
        for item in &items {
            // SAFETY: item is retained and inspected on AppKit's main thread.
            if unsafe { item.menu() }.is_none() {
                menu.addItem(item);
                needs_separator = !item.isSeparatorItem();
            }
        }
        let browser_rows = || ExtensionButtonMenuRow::after_extension_items(&rows, needs_separator);
        for (index, row) in browser_rows().enumerate() {
            match row {
                ExtensionButtonMenuRow::Separator => menu.addItem(&NSMenuItem::separatorItem(mtm)),
                ExtensionButtonMenuRow::Item { label, enabled, .. } => {
                    // SAFETY: the selector takes the NSMenuItem sender. The
                    // target stays retained until AppKit finishes tracking.
                    let item = unsafe {
                        let item = NSMenuItem::initWithTitle_action_keyEquivalent(
                            NSMenuItem::alloc(mtm),
                            &NSString::from_str(label),
                            Some(objc2::sel!(chooseExtensionMenuItem:)),
                            objc2_foundation::ns_string!(""),
                        );
                        item.setTarget(Some(&target));
                        item
                    };
                    item.setTag(index as isize);
                    item.setEnabled(*enabled);
                    menu.addItem(&item);
                }
            }
        }
        if menu.numberOfItems() == 0 {
            return;
        }
        let y = if parent.isFlipped() {
            anchor.y + anchor.height
        } else {
            parent.bounds().size.height - anchor.y - anchor.height
        };
        menu.popUpMenuPositioningItem_atLocation_inView(
            None,
            NSPoint::new(anchor.x, y),
            Some(&parent),
        );
        if let Some(ExtensionButtonMenuRow::Item {
            id, enabled: true, ..
        }) = target
            .ivars()
            .get()
            .and_then(|index| browser_rows().nth(index))
        {
            relay(id.clone());
        }
    });
}

/// Whether a key equivalent in `menu` or its submenus takes `event`.
fn menu_claims(menu: &objc2_app_kit::NSMenu, event: &objc2_app_kit::NSEvent) -> bool {
    use objc2_app_kit::NSEventModifierFlags as Flags;
    let relevant = Flags::Command | Flags::Control | Flags::Option | Flags::Shift;
    let flags = event.modifierFlags() & relevant;
    let Some(key) = event
        .charactersByApplyingModifiers(Flags::empty())
        .map(|key| key.to_string().to_lowercase())
    else {
        return false;
    };
    fn walk(menu: &objc2_app_kit::NSMenu, key: &str, flags: Flags) -> bool {
        menu.itemArray().iter().any(|item| {
            item.submenu().is_some_and(|sub| walk(&sub, key, flags))
                || key_equivalent_matches(
                    &item.keyEquivalent().to_string(),
                    item.keyEquivalentModifierMask(),
                    key,
                    flags,
                )
        })
    }
    walk(menu, &key, flags)
}

/// AppKit spells Shift in a key equivalent as an uppercase letter.
fn key_equivalent_matches(
    equivalent: &str,
    mask: objc2_app_kit::NSEventModifierFlags,
    key: &str,
    flags: objc2_app_kit::NSEventModifierFlags,
) -> bool {
    use objc2_app_kit::NSEventModifierFlags as Flags;
    if equivalent.is_empty() {
        return false;
    }
    let mut mask = mask & (Flags::Command | Flags::Control | Flags::Option | Flags::Shift);
    if equivalent.chars().any(char::is_uppercase) {
        mask |= Flags::Shift;
    }
    mask == flags && equivalent.to_lowercase() == key
}

fn presentation_revision(label: &str, badge: &str, icon: Option<&[u8]>) -> ExtensionActionRevision {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    (label, badge, icon).hash(&mut hasher);
    ExtensionActionRevision::new(hasher.finish().max(1)).expect("nonzero")
}

/// Chrome shows a multi-line title as a tooltip; a button's name is its first
/// line (Google Translate's title goes on to explain its clicks).
/// An API-gap error's wording without addresses or quoted text, which may
/// carry page content.
fn redact(text: &str) -> String {
    let mut out = String::with_capacity(text.len().min(300));
    let mut quote: Option<char> = None;
    for word in text.split(' ') {
        if !out.is_empty() && quote.is_none() {
            out.push(' ');
        }
        if quote.is_none() && word.contains("://") {
            out.push_str("<address>");
            continue;
        }
        for c in word.chars() {
            match quote {
                Some(open) if c == open => {
                    quote = None;
                    out.push('\u{2026}');
                    out.push(c);
                }
                Some(_) => {}
                None if matches!(c, '"' | '`') => {
                    quote = Some(c);
                    out.push(c);
                }
                None => out.push(c),
            }
        }
    }
    out.chars().take(300).collect()
}

fn first_line(text: &str) -> String {
    let line = text
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or_default();
    line.chars().filter(|c| !c.is_control()).collect()
}

fn truncate(text: &str, max: usize) -> &str {
    let mut end = text.len().min(max);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

fn profile_uuid(profile: ProfileId) -> Retained<objc2_foundation::NSUUID> {
    let bytes = profile.bytes();
    let text = format!(
        "{:02X}{:02X}{:02X}{:02X}-{:02X}{:02X}-{:02X}{:02X}-{:02X}{:02X}-{:02X}{:02X}{:02X}{:02X}{:02X}{:02X}",
        bytes[0],
        bytes[1],
        bytes[2],
        bytes[3],
        bytes[4],
        bytes[5],
        bytes[6],
        bytes[7],
        bytes[8],
        bytes[9],
        bytes[10],
        bytes[11],
        bytes[12],
        bytes[13],
        bytes[14],
        bytes[15]
    );
    objc2_foundation::NSUUID::from_string(&NSString::from_str(&text)).expect("formatted UUID")
}

/// Stable runtime-local numbers for the shell's tab and window identities.
#[derive(Default)]
struct IdMap {
    tabs: HashMap<ItemId, u64>,
    tabs_back: HashMap<u64, ItemId>,
    windows: HashMap<WindowId, u64>,
    windows_back: HashMap<u64, WindowId>,
    next: u64,
}

impl IdMap {
    fn tab(&mut self, id: ItemId) -> u64 {
        if let Some(number) = self.tabs.get(&id) {
            return *number;
        }
        self.next += 1;
        self.tabs.insert(id, self.next);
        self.tabs_back.insert(self.next, id);
        self.next
    }

    fn window(&mut self, id: WindowId) -> u64 {
        if let Some(number) = self.windows.get(&id) {
            return *number;
        }
        self.next += 1;
        self.windows.insert(id, self.next);
        self.windows_back.insert(self.next, id);
        self.next
    }
}

struct Bridge {
    profile: ProfileId,
    sink: Sink,
    ids: RefCell<IdMap>,
    pending: RefCell<HashMap<ExtensionBrowserRequestId, TabRequestDone>>,
    pending_pages: RefCell<HashMap<ExtensionBrowserRequestId, PendingPage>>,
    next_request: Cell<u64>,
    popup: RefCell<Option<(Retained<NSView>, Rect)>>,
    /// The toolbar click that stored `popup`.
    popup_click: Cell<u64>,
    self_weak: RefCell<std::rc::Weak<Bridge>>,
    repeats: RefCell<HashMap<u64, (std::time::Instant, u32)>>,
    access: RefCell<HashMap<u64, (String, AccessAnswer)>>,
    auth_enabled: Cell<bool>,
    auth_extensions: RefCell<std::collections::HashSet<String>>,
    data: RefCell<HashMap<u64, DataAnswer>>,
}

impl Drop for Bridge {
    fn drop(&mut self) {
        for (_, (_, answer)) in self.access.get_mut().drain() {
            answer(false);
        }
    }
}

type AccessAnswer = Box<dyn FnOnce(bool)>;
type DataAnswer = Box<dyn FnOnce(ExtensionDataReply)>;
const REPLY_TIMEOUT_SECONDS: f64 = 60.0;

impl Bridge {
    fn request(&self, action: ExtensionBrowserRequestAction, done: TabRequestDone) {
        let number = self.next_request.get();
        self.next_request.set(number + 1);
        // The high bit keeps these apart from the previous runtime's ids.
        let Some(id) = ExtensionBrowserRequestId::new(number | (1 << 63)) else {
            return done(Err("request identity exhausted".into()));
        };
        match ExtensionBrowserRequest::new(self.profile, id, action) {
            Ok(request) => {
                self.pending.borrow_mut().insert(id, done);
                self.sink
                    .emit(EngineEvent::ExtensionBrowserRequested { request });
            }
            Err(_) => done(Err("That address cannot be opened.".into())),
        }
    }

    fn item(&self, tab: u64) -> Option<ItemId> {
        self.ids.borrow().tabs_back.get(&tab).copied()
    }

    /// Asks the shell for an extension-owned tab showing one of an
    /// extension's own pages; WebKit serves those pages only to views built
    /// from that extension's configuration.
    fn open_page(&self, extension_id: String, url: String, done: Option<TabRequestDone>) {
        let number = self.next_request.get();
        self.next_request.set(number + 1);
        let Some(id) = ExtensionBrowserRequestId::new(number | (1 << 63)) else {
            if let Some(done) = done {
                done(Err("request identity exhausted".into()));
            }
            return;
        };
        match ExtensionBrowserRequest::new(
            self.profile,
            id,
            ExtensionBrowserRequestAction::OpenExtensionPage,
        ) {
            Ok(request) => {
                self.pending_pages.borrow_mut().insert(
                    id,
                    PendingPage {
                        extension_id,
                        url,
                        done,
                    },
                );
                self.sink
                    .emit(EngineEvent::ExtensionBrowserRequested { request });
            }
            Err(_) => {
                if let Some(done) = done {
                    done(Err("The page cannot be opened.".into()));
                }
            }
        }
    }
}

struct PendingPage {
    extension_id: String,
    url: String,
    done: Option<TabRequestDone>,
}

const MAX_PENDING_AUTH_FLOWS: usize = 16;
const AUTH_FLOW_TIMEOUT: Duration = Duration::from_secs(10 * 60);

/// Owns one extension callback and the exact native generation of its login
/// tab. A retired generation is never rebound to a replacement view.
struct AuthFlow {
    id: u64,
    profile: ProfileId,
    extension: String,
    initial_url: Arc<str>,
    cleanup: zephium_core::extensions::AuthTabCleanupPermit,
    tab: Rc<Cell<Option<ItemId>>>,
    generation: Option<std::sync::Weak<AtomicBool>>,
    bridge: std::rc::Weak<Bridge>,
    deadline: Instant,
    watchdog: Option<crate::platform::imp::ContentPolicyTimeout>,
    done: Box<dyn FnOnce(Result<String, String>)>,
}

impl AuthFlow {
    fn finish(self, result: Result<String, String>, close_tab: bool) {
        // Removal and timer cancellation precede arbitrary extension callback
        // code. Reentrant sign-in cannot observe or complete this flow again.
        drop(self.watchdog);
        let completed = result.is_ok();
        (self.done)(result);
        let Some(token) = self.generation.and_then(|generation| generation.upgrade()) else {
            return;
        };
        if !close_tab || !token.load(Ordering::Acquire) {
            return;
        }
        let (Some(tab), Some(bridge)) = (self.tab.get(), self.bridge.upgrade()) else {
            return;
        };
        let profile = self.profile;
        let initial_url = self.initial_url;
        let cleanup = self.cleanup;
        // Read the live view after the callback, which may synchronously
        // navigate or retire it. The Shell then rechecks the exact document
        // when this queued close reaches its authoritative mutation turn.
        let _ = super::dispatch::try_with(move |host| {
            let Some(view) = host.views.get(&tab) else {
                return;
            };
            if !view.event_permit.matches_token(&token)
                || !view.navigation.auth_cleanup_is_owned()
                || host
                    .partitions
                    .get(&tab)
                    .is_none_or(|partition| partition.profile() != profile)
            {
                return;
            }
            let snapshot = if completed {
                view.navigation.resident_document_snapshot()
            } else {
                view.navigation.committed_snapshot()
            };
            let Some((epoch, url)) = snapshot else {
                return;
            };
            if !auth_cleanup_matches(&initial_url, &url, completed)
                || crate::platform::imp::current_url(&view.view).as_deref() != Some(url.as_str())
                || !view.event_permit.matches_token(&token)
                || !view.navigation.auth_cleanup_is_owned()
                || view.navigation.resident_document_snapshot() != Some((epoch, url.clone()))
            {
                return;
            }
            bridge.request(
                ExtensionBrowserRequestAction::CloseTabIfUnchanged {
                    tab,
                    navigation: epoch.presentation_id(),
                    url: Arc::from(url),
                    cleanup,
                },
                Box::new(|_| {}),
            );
        });
    }
}

fn auth_cleanup_matches(initial: &str, current: &str, completed: bool) -> bool {
    let (Ok(initial), Ok(current)) = (url::Url::parse(initial), url::Url::parse(current)) else {
        return false;
    };
    zephium_core::navigation::is_browser_target(&current)
        && current.as_str() != "about:blank"
        && (completed || initial.origin() == current.origin())
}

/// A native link/history/reload may be the person repurposing the sign-in
/// tab, even on the same provider origin. This only relinquishes cleanup;
/// legitimate OAuth completion remains independently authenticated below.
pub(super) fn note_auth_native_navigation(
    navigation: &crate::navigation_epoch::NavigationEpochTracker,
    action: wry::AppleNavigationAction,
) {
    if action.target_is_main_frame == Some(true)
        && matches!(
            action.navigation_type,
            wry::AppleNavigationType::LinkActivated
                | wry::AppleNavigationType::BackForward
                | wry::AppleNavigationType::Reload
        )
    {
        navigation.release_auth_cleanup();
    }
}

pub(super) fn bind_auth_cleanup_fence(
    profile: ProfileId,
    tab: ItemId,
    permit: &EventPermit,
    navigation: &crate::navigation_epoch::NavigationEpochTracker,
) {
    let Some(token) = permit.active_token() else {
        return;
    };
    let fence = AUTH_FLOWS.with(|flows| {
        flows
            .borrow()
            .pending
            .iter()
            .find(|flow| {
                flow.profile == profile
                    && flow.tab.get() == Some(tab)
                    && flow.generation.as_ref().is_some_and(|generation| {
                        generation.upgrade().is_some_and(|bound| {
                            Arc::ptr_eq(&bound, &token) && bound.load(Ordering::Acquire)
                        })
                    })
            })
            .map(|flow| flow.cleanup.clone())
    });
    if let Some(fence) = fence {
        navigation.attach_auth_cleanup_fence(fence);
    }
}

#[derive(Default)]
struct AuthFlowRegistry {
    next_id: u64,
    pending: Vec<AuthFlow>,
}

impl AuthFlowRegistry {
    fn reserve(&mut self, profile: ProfileId, extension: &str) -> Option<u64> {
        if self.pending.len() >= MAX_PENDING_AUTH_FLOWS
            && !self
                .pending
                .iter()
                .any(|flow| flow.profile == profile && flow.extension == extension)
        {
            return None;
        }
        self.next_id = self.next_id.checked_add(1)?;
        Some(self.next_id)
    }

    fn insert(&mut self, flow: AuthFlow) -> Option<AuthFlow> {
        let previous = self.pending.iter().position(|previous| {
            previous.profile == flow.profile && previous.extension == flow.extension
        });
        let previous = previous.map(|index| self.pending.remove(index));
        self.pending.push(flow);
        previous
    }

    fn bind_created_tab(&self, id: u64, tab: ItemId) -> bool {
        let Some(flow) = self.pending.iter().find(|flow| flow.id == id) else {
            return false;
        };
        // A native tabs.create terminal is at most once. Reject duplicates
        // rather than changing the identity that was bound at construction.
        if flow.tab.get().is_some() || Instant::now() >= flow.deadline {
            return false;
        }
        flow.tab.set(Some(tab));
        true
    }

    fn take_matching(&mut self, matches: impl Fn(&AuthFlow) -> bool) -> Vec<AuthFlow> {
        let (taken, kept) = std::mem::take(&mut self.pending)
            .into_iter()
            .partition(matches);
        self.pending = kept;
        taken
    }

    fn take_redirect(
        &mut self,
        profile: ProfileId,
        tab: ItemId,
        token: &Arc<AtomicBool>,
        url: &str,
    ) -> Option<AuthFlow> {
        let url = url::Url::parse(url).ok()?;
        if !zephium_core::navigation::is_allowed(&url) || url.scheme() != "https" {
            return None;
        }
        let index = self.pending.iter().position(|flow| {
            flow.profile == profile
                && flow.tab.get() == Some(tab)
                && url.host_str() == Some(format!("{}.chromiumapp.org", flow.extension).as_str())
                && url.port_or_known_default() == Some(443)
                && flow.generation.as_ref().is_some_and(|generation| {
                    generation.upgrade().is_some_and(|bound| {
                        Arc::ptr_eq(&bound, token) && bound.load(Ordering::Acquire)
                    })
                })
        })?;
        Some(self.pending.remove(index))
    }
}

thread_local! {
    static AUTH_FLOWS: RefCell<AuthFlowRegistry> = RefCell::new(AuthFlowRegistry::default());
}

/// The Shell replies to tabs.create before first navigation. Bind only at
/// native construction/adoption, never from an untrusted navigation callback.
pub(super) fn bind_auth_flow_view(
    profile: ProfileId,
    tab: ItemId,
    token: &Arc<AtomicBool>,
    initial_url: &str,
) {
    let retired = AUTH_FLOWS.with(|flows| {
        let mut flows = flows.borrow_mut();
        for flow in &mut flows.pending {
            if flow.profile == profile
                && flow.tab.get() == Some(tab)
                && flow.generation.is_none()
                && url::Url::parse(initial_url)
                    .is_ok_and(|url| url.as_str() == flow.initial_url.as_ref())
            {
                flow.generation = Some(Arc::downgrade(token));
            }
        }
        flows.take_matching(|flow| {
            flow.profile == profile
                && flow.tab.get() == Some(tab)
                && !flow.generation.as_ref().is_some_and(|generation| {
                    generation.upgrade().is_some_and(|bound| {
                        Arc::ptr_eq(&bound, token) && bound.load(Ordering::Acquire)
                    })
                })
        })
    });
    for flow in retired {
        flow.finish(
            Err("The sign-in tab's native view was replaced.".into()),
            false,
        );
    }
}

/// Only the current auth tab's main-frame native policy callback can complete
/// a flow. Subframes, other profiles/tabs and retired view callbacks leave it
/// untouched; URL equality never grants authority.
pub(super) fn intercept_auth_redirect(
    profile: ProfileId,
    tab: ItemId,
    permit: &EventPermit,
    navigation: &crate::navigation_epoch::NavigationEpochTracker,
    main_frame: Option<bool>,
    url: &str,
) -> bool {
    if main_frame != Some(true)
        || !permit.allows_navigation(url)
        || !navigation.admits_target(url)
        || navigation.activity_snapshot().is_none()
    {
        return false;
    }
    let Some(token) = permit.active_token() else {
        return false;
    };
    let flow = AUTH_FLOWS.with(|flows| flows.borrow_mut().take_redirect(profile, tab, &token, url));
    let Some(flow) = flow else {
        return false;
    };
    let result = if Instant::now() >= flow.deadline {
        Err("The sign-in flow timed out.".into())
    } else {
        Ok(url.to_owned())
    };
    flow.finish(result, true);
    true
}

fn settle_auth_flows(matches: impl Fn(&AuthFlow) -> bool, message: &str, close_tab: bool) {
    let flows = AUTH_FLOWS.with(|flows| flows.borrow_mut().take_matching(matches));
    for flow in flows {
        flow.finish(Err(message.to_owned()), close_tab);
    }
}

fn cancel_extension_auth_flows(profile: ProfileId, extension: &str) {
    settle_auth_flows(
        |flow| flow.profile == profile && flow.extension == extension,
        "The extension's sign-in runtime was retired.",
        true,
    );
}

fn settle_abandoned_auth_flows(profile: ProfileId, open: &std::collections::HashSet<ItemId>) {
    settle_auth_flows(
        |flow| flow.profile == profile && flow.tab.get().is_some_and(|tab| !open.contains(&tab)),
        "The user did not approve access.",
        false,
    );
}

/// The extension a `chrome-extension://<id>/…` address belongs to.
fn extension_of(url: &str) -> Option<&str> {
    let rest = url.strip_prefix(concat!("chrome-extension", "://"))?;
    let id = rest.split('/').next()?;
    (id.len() == 32 && id.bytes().all(|b| (b'a'..=b'p').contains(&b))).then_some(id)
}

impl Bridge {
    fn expire_reply(&self, on_timeout: impl Fn(&Bridge) + 'static) {
        let bridge = self.self_weak.borrow().clone();
        let expire = block2::RcBlock::new(
            move |_timer: std::ptr::NonNull<objc2_foundation::NSTimer>| {
                if let Some(bridge) = bridge.upgrade() {
                    on_timeout(&bridge);
                }
            },
        );
        unsafe {
            objc2_foundation::NSTimer::scheduledTimerWithTimeInterval_repeats_block(
                REPLY_TIMEOUT_SECONDS,
                false,
                &expire,
            )
        };
    }

    fn deny_access(&self, extension: Option<&str>) {
        let answers = self
            .access
            .borrow_mut()
            .extract_if(|_, (id, _)| extension.is_none_or(|e| e == id))
            .collect::<Vec<_>>();
        for (_, (_, done)) in answers {
            done(false);
        }
    }

    fn track_access(&self, extension: &str, done: AccessAnswer) -> u64 {
        static NEXT_ACCESS: AtomicU64 = AtomicU64::new(1);
        let number = NEXT_ACCESS.fetch_add(1, Ordering::Relaxed);
        self.access
            .borrow_mut()
            .insert(number, (extension.to_owned(), done));
        number
    }

    fn answer_access(&self, request: u64, allowed: bool) {
        let done = self.access.borrow_mut().remove(&request);
        if let Some((_, done)) = done {
            done(allowed);
        }
    }

    fn answer_data(&self, request: u64, reply: ExtensionDataReply) {
        let done = self.data.borrow_mut().remove(&request);
        if let Some(done) = done {
            done(reply);
        }
    }
}

impl Host for Bridge {
    fn password_filling_changed(&self, enabled: bool) {
        crate::platform::macos::autofill::set_filling(self.profile, enabled);
    }

    fn access_removed(
        &self,
        extension: &str,
        permissions: &[String],
        patterns: &[String],
        done: AccessAnswer,
    ) {
        if !self.auth_enabled.get() || self.access.borrow().len() >= 8 {
            return done(false);
        }
        let request = self.track_access(extension, done);
        self.sink
            .emit(EngineEvent::WebExtensionAccessRemoved(Box::new(
                zephium_core::ports::engine::WebExtensionAccessRemoval {
                    profile: self.profile,
                    request,
                    extension_id: extension.to_owned(),
                    permissions: permissions.to_vec(),
                    patterns: patterns.to_vec(),
                },
            )));
        self.expire_reply(move |bridge| bridge.answer_access(request, false));
    }

    fn prompt_access(
        &self,
        request: zephium_webext_macos::AccessRequest,
        done: Box<dyn FnOnce(bool)>,
    ) {
        if !self.auth_enabled.get() || self.access.borrow().len() >= 8 {
            return done(false);
        }
        let number = self.track_access(&request.extension, done);
        self.expire_reply(move |bridge| bridge.answer_access(number, false));
        self.sink
            .emit(EngineEvent::WebExtensionAccessRequested(Box::new(
                zephium_core::ports::engine::WebExtensionAccessRequest {
                    profile: self.profile,
                    request: number,
                    extension_id: request.extension,
                    warnings: request.warnings,
                    permissions: request.permissions,
                    patterns: request.patterns,
                },
            )));
    }

    fn action_changed(&self, _extension: &str) {
        self.sink.emit(EngineEvent::ExtensionActionsInvalidated {
            profile: self.profile,
        });
    }

    fn browser_data(&self, _extension: &str, call: ExtensionDataCall, done: DataAnswer) {
        let number = self.next_request.get();
        self.next_request.set(number.wrapping_add(1));
        self.data.borrow_mut().insert(number, done);
        self.sink
            .emit(EngineEvent::WebExtensionDataRequested(Box::new(
                zephium_core::ports::engine::WebExtensionDataRequest {
                    profile: self.profile,
                    request: number,
                    call,
                },
            )));
        self.expire_reply(move |bridge| {
            bridge.answer_data(number, ExtensionDataReply::Unavailable);
        });
    }

    fn downloads(&self, request: DownloadRequest, done: super::webext_downloads::DownloadDone) {
        let Some(mtm) = MainThreadMarker::new() else {
            return done(Err("Downloads are not available.".into()));
        };
        let profile = self.profile;
        // The runtime asks from inside its own callbacks; the host answers
        // once it is free.
        let bound = dispatch2::MainThreadBound::new((request, done), mtm);
        dispatch2::DispatchQueue::main().exec_async(move || {
            let mtm = MainThreadMarker::new().expect("the main queue runs on the main thread");
            let (request, done) = bound.into_inner(mtm);
            let slot = Rc::new(RefCell::new(Some(done)));
            let handed = slot.clone();
            let admitted = super::try_with(move |host| {
                if let Some(done) = handed.borrow_mut().take() {
                    host.extension_downloads(profile, request, done);
                }
            });
            if !admitted && let Some(done) = slot.borrow_mut().take() {
                done(Err("Downloads are not available right now.".into()));
            }
        });
    }

    fn data_interest(&self, interest: ExtensionDataInterest) {
        self.sink.emit(EngineEvent::WebExtensionDataInterest {
            profile: self.profile,
            interest,
        });
    }

    fn log(&self, extension: &str, level: LogLevel, message: &str) {
        // Extensions retry failing calls in loops; print each distinct line
        // once a minute with how often it repeated.
        use std::hash::{Hash, Hasher};
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        (extension, message).hash(&mut hasher);
        let now = std::time::Instant::now();
        let repeated = {
            let mut repeats = self.repeats.borrow_mut();
            if repeats.len() > 512 {
                repeats.retain(|_, (since, _)| now.duration_since(*since).as_secs() < 60);
            }
            let entry = repeats.entry(hasher.finish()).or_insert((now, 0));
            if entry.1 > 0 && now.duration_since(entry.0).as_secs() < 60 {
                entry.1 += 1;
                return;
            }
            let repeated = entry.1.saturating_sub(1);
            *entry = (now, 1);
            repeated
        };
        let suffix = if repeated > 0 {
            format!(" (repeated {repeated} more times)")
        } else {
            String::new()
        };
        let tag = match level {
            LogLevel::Info => "info",
            LogLevel::Warning => "warning",
            LogLevel::Error => "error",
        };
        // What extensions log is often page addresses, page text or tokens.
        // The local log a person may attach to a report keeps only its size.
        if cfg!(debug_assertions) {
            eprintln!("extension {extension} {tag}: {message}{suffix}");
        } else if let Some(gap) = message.strip_prefix("[gap] ") {
            eprintln!("extension {extension} {tag}: gap {}{suffix}", redact(gap));
        } else {
            let length = message.chars().count();
            eprintln!("extension {extension} {tag}: {length} characters{suffix}");
        }
    }

    fn tab_request(&self, request: TabRequest, done: TabRequestDone) {
        let tab = |id: u64| self.item(id);
        match &request {
            TabRequest::Create { url: Some(url), .. } => {
                if let Some(extension) = extension_of(url) {
                    return self.open_page(extension.to_owned(), url.clone(), Some(done));
                }
            }
            TabRequest::Load { tab: id, url } => {
                if let (Some(extension), Some(item)) = (extension_of(url), tab(*id)) {
                    // A website sending its tab to an extension page (1Password's
                    // sign-in) gets the page in an extension-owned tab instead.
                    let extension = extension.to_owned();
                    let url = url.clone();
                    self.request(
                        ExtensionBrowserRequestAction::CloseTab { tab: item },
                        Box::new(|_| {}),
                    );
                    return self.open_page(extension, url, Some(done));
                }
            }
            _ => {}
        }
        let action = match request {
            TabRequest::Create {
                window,
                url,
                active,
                ..
            } => ExtensionBrowserRequestAction::CreateTab {
                window: window.and_then(|w| self.ids.borrow().windows_back.get(&w).copied()),
                url: url.filter(|url| url != "about:blank").map(Arc::from),
                active,
            },
            TabRequest::Activate { tab: id } => match tab(id) {
                Some(tab) => ExtensionBrowserRequestAction::ActivateTab { tab },
                None => return done(Err("No tab with that id.".into())),
            },
            TabRequest::Close { tab: id } => match tab(id) {
                Some(tab) => ExtensionBrowserRequestAction::CloseTab { tab },
                None => return done(Err("No tab with that id.".into())),
            },
            TabRequest::Load { tab: id, url } => match tab(id) {
                Some(tab) => ExtensionBrowserRequestAction::LoadTabUrl {
                    tab,
                    url: Arc::from(url),
                },
                None => return done(Err("No tab with that id.".into())),
            },
            TabRequest::Reload { tab: id, .. } => match tab(id) {
                Some(tab) => ExtensionBrowserRequestAction::ReloadTab { tab },
                None => return done(Err("No tab with that id.".into())),
            },
            TabRequest::Back { tab: id } => match tab(id) {
                Some(tab) => ExtensionBrowserRequestAction::GoBack { tab },
                None => return done(Err("No tab with that id.".into())),
            },
            TabRequest::Forward { tab: id } => match tab(id) {
                Some(tab) => ExtensionBrowserRequestAction::GoForward { tab },
                None => return done(Err("No tab with that id.".into())),
            },
            TabRequest::Duplicate { tab: id } => match tab(id) {
                Some(tab) => ExtensionBrowserRequestAction::DuplicateTab { tab },
                None => return done(Err("No tab with that id.".into())),
            },
            TabRequest::Mute { tab: id, muted } => match tab(id) {
                Some(tab) => ExtensionBrowserRequestAction::SetTabMuted { tab, muted },
                None => return done(Err("No tab with that id.".into())),
            },
            TabRequest::Zoom { tab: id, factor } => {
                let percent = factor.map(|factor| (factor * 100.0).round());
                if percent.is_some_and(|percent| {
                    !(f64::from(zephium_core::zoom::MIN_PERCENT)
                        ..=f64::from(zephium_core::zoom::MAX_PERCENT))
                        .contains(&percent)
                }) {
                    return done(Err(format!(
                        "Zoom factor must be between {} and {}.",
                        zephium_core::zoom::scale(zephium_core::zoom::MIN_PERCENT),
                        zephium_core::zoom::scale(zephium_core::zoom::MAX_PERCENT)
                    )));
                }
                match tab(id) {
                    Some(tab) => ExtensionBrowserRequestAction::SetTabZoom {
                        tab,
                        percent: percent.map(|percent| percent as u16),
                    },
                    None => return done(Err("No tab with that id.".into())),
                }
            }
            TabRequest::Move { tabs, before } => {
                let moved: Option<Box<[ItemId]>> = tabs.iter().map(|id| tab(*id)).collect();
                match (moved, before.map(|id| tab(id).ok_or(())).transpose()) {
                    (Some(tabs), Ok(before)) => {
                        ExtensionBrowserRequestAction::MoveTabs { tabs, before }
                    }
                    _ => return done(Err("No tab with that id.".into())),
                }
            }
            TabRequest::Pin { .. } | TabRequest::FocusWindow { .. } => {
                return done(Ok(None));
            }
        };
        self.request(action, done);
    }

    fn start_auth_flow(
        &self,
        extension: &str,
        url: &str,
        done: Box<dyn FnOnce(Result<String, String>)>,
    ) {
        if !self.auth_enabled.get() || !self.auth_extensions.borrow().contains(extension) {
            return done(Err("The sign-in runtime is no longer available.".into()));
        }
        if !zephium_core::navigation::is_allowed_str(url)
            || url.len() > zephium_core::extensions::MAX_EXTENSION_BROWSER_REQUEST_URL_BYTES
            || url == "about:blank"
            || extension_of(&format!("chrome-extension://{extension}/")).is_none()
        {
            return done(Err("The authorization page must be a web address.".into()));
        }
        let Ok(initial_url) = url::Url::parse(url) else {
            return done(Err("The authorization page must be a web address.".into()));
        };
        let Some(id) = AUTH_FLOWS.with(|flows| flows.borrow_mut().reserve(self.profile, extension))
        else {
            return done(Err("Too many sign-in flows are pending.".into()));
        };
        let Some(watchdog) =
            crate::platform::imp::schedule_content_policy_timeout(AUTH_FLOW_TIMEOUT, move || {
                settle_auth_flows(|flow| flow.id == id, "The sign-in flow timed out.", true);
            })
        else {
            return done(Err("The sign-in timeout could not be installed.".into()));
        };
        let tab = Rc::new(Cell::new(None));
        let replaced = AUTH_FLOWS.with(|flows| {
            flows.borrow_mut().insert(AuthFlow {
                id,
                profile: self.profile,
                extension: extension.to_owned(),
                initial_url: Arc::from(initial_url.as_str()),
                cleanup: zephium_core::extensions::AuthTabCleanupPermit::default(),
                tab,
                generation: None,
                bridge: self.self_weak.borrow().clone(),
                deadline: Instant::now() + AUTH_FLOW_TIMEOUT,
                watchdog: Some(watchdog),
                done,
            })
        });
        if let Some(previous) = replaced {
            previous.finish(Err("Another sign-in started.".into()), true);
        }
        // A replaced callback can synchronously start a newer flow. Do not
        // create an orphan tab for this now-cancelled identity.
        if !AUTH_FLOWS.with(|flows| flows.borrow().pending.iter().any(|flow| flow.id == id)) {
            return;
        }
        let ids = self.self_weak.borrow().clone();
        self.request(
            ExtensionBrowserRequestAction::CreateTab {
                window: None,
                url: Some(Arc::from(url)),
                active: true,
            },
            Box::new(move |result| {
                let bridge = ids.upgrade();
                let item = match (result, bridge.as_ref()) {
                    (Ok(Some(number)), Some(bridge)) => bridge.item(number),
                    _ => None,
                };
                if let Some(item) = item {
                    let bound = AUTH_FLOWS.with(|flows| flows.borrow().bind_created_tab(id, item));
                    if !bound {
                        settle_auth_flows(
                            |flow| flow.id == id,
                            "The sign-in page could not be opened.",
                            false,
                        );
                        // Cancellation can precede an accepted tabs.create
                        // reply. Close that exact newly-created logical tab;
                        // never resurrect the expired callback or generation.
                        if let Some(bridge) = bridge {
                            bridge.request(
                                ExtensionBrowserRequestAction::CloseTabIfPristine { tab: item },
                                Box::new(|_| {}),
                            );
                        }
                    }
                } else {
                    settle_auth_flows(
                        |flow| flow.id == id,
                        "The sign-in page could not be opened.",
                        false,
                    );
                }
            }),
        );
    }

    fn open_options(&self, extension: &str, url: &str) {
        self.open_page(extension.to_owned(), url.to_owned(), None);
    }

    fn present_popup(&self, _extension: &str, action: &WKWebExtensionAction) -> bool {
        let Some((parent, anchor)) = self.popup.borrow_mut().take() else {
            return false;
        };
        let Some(popover) = (unsafe { action.popupPopover() }) else {
            return false;
        };
        if !parent
            .window()
            .is_some_and(|window| window.isVisible() && !window.isMiniaturized())
        {
            return false;
        }
        let bounds = parent.bounds();
        let flipped = parent.isFlipped();
        let y = if flipped {
            anchor.y
        } else {
            bounds.size.height - anchor.y - anchor.height
        };
        let rect = NSRect::new(
            NSPoint::new(anchor.x, y),
            NSSize::new(anchor.width.max(1.0), anchor.height.max(1.0)),
        );
        let edge = if flipped {
            NSRectEdge::MaxY
        } else {
            NSRectEdge::MinY
        };
        popover.setBehavior(NSPopoverBehavior::Semitransient);
        popover.showRelativeToRect_ofView_preferredEdge(rect, &parent, edge);
        if !popover.isShown() {
            return false;
        }
        if let Some(page) = unsafe { action.popupWebView() } {
            if let Some(dark) = DARK.get() {
                style_popup(&page, dark);
            }
            POPUP.set(Some(Popup {
                anchor: Weak::from_retained(&parent),
                popover: Weak::from_retained(&popover),
                page: Weak::from_retained(&page),
            }));
        }
        true
    }
}

impl super::EngineHost {
    // Loading or erasing an extension can create its runtime. Never let
    // either fall through to a disk-backed controller for an ephemeral ID.
    fn extension_store_ready(&self, profile: ProfileId) -> bool {
        self.profile_persistence_classes.get(&profile)
            != Some(&super::ProfilePersistenceClass::Ephemeral)
            || (crate::store_allows_extensions(Partition::Ephemeral(profile))
                && self.webext.data_store(profile).is_some())
    }

    pub(crate) fn load_web_extension(&mut self, profile: ProfileId, load: WebExtensionLoad) {
        if !self.extension_store_ready(profile) {
            self.sink.emit(EngineEvent::WebExtensionSettled {
                profile,
                install: load.install,
                result: Err("Extensions are unavailable in private profiles.".into()),
            });
            return;
        }
        let sink = self.sink.clone();
        self.webext.load(profile, load, &sink);
    }

    pub(crate) fn unload_web_extension(&mut self, profile: ProfileId, install: ExtensionInstallId) {
        let sink = self.sink.clone();
        self.webext.unload(profile, install, &sink);
    }

    pub(crate) fn open_web_extension_options(&mut self, profile: ProfileId, extension_id: &str) {
        if let Some(runtime) = self
            .webext
            .profiles
            .get(&profile)
            .and_then(|entry| entry.runtime.as_ref())
        {
            runtime.open_options(extension_id);
        }
    }

    pub(crate) fn answer_web_extension_access(
        &mut self,
        profile: ProfileId,
        request: u64,
        allowed: bool,
    ) {
        if let Some(entry) = self.webext.profiles.get(&profile) {
            entry
                .bridge
                .answer_access(request, allowed && entry.runtime.is_some());
        }
    }

    pub(crate) fn remove_web_extension(&mut self, profile: ProfileId, load: WebExtensionLoad) {
        if !self.extension_store_ready(profile) {
            return;
        }
        let sink = self.sink.clone();
        self.webext.remove(profile, load, &sink);
    }

    pub(crate) fn answer_web_extension_data(
        &mut self,
        profile: ProfileId,
        request: u64,
        reply: ExtensionDataReply,
    ) {
        if let Some(entry) = self.webext.profiles.get(&profile) {
            entry.bridge.answer_data(
                request,
                if entry.runtime.is_some() {
                    reply
                } else {
                    ExtensionDataReply::Unavailable
                },
            );
        }
    }

    pub(crate) fn web_extension_data_changed(
        &mut self,
        profile: ProfileId,
        change: ExtensionDataChange,
    ) {
        if let Some(runtime) = self
            .webext
            .profiles
            .get(&profile)
            .and_then(|entry| entry.runtime.as_ref())
        {
            runtime.data_changed(change);
        }
    }
}

// objc2 lays out ivars only up to 8-byte alignment; the 16-byte-aligned
// identities stay behind pointers.
struct PageIvars {
    profile: Box<ProfileId>,
    tab: Box<ItemId>,
    origin: String,
    sink: Sink,
    bridge: std::rc::Weak<Bridge>,
}

objc2::define_class!(
    #[unsafe(super(objc2::runtime::NSObject))]
    #[thread_kind = objc2::MainThreadOnly]
    #[name = "ZephiumWebExtPageDelegate"]
    #[ivars = PageIvars]
    struct PageDelegate;

    unsafe impl NSObjectProtocol for PageDelegate {}

    unsafe impl WKNavigationDelegate for PageDelegate {
        #[unsafe(method(webView:decidePolicyForNavigationAction:decisionHandler:))]
        fn decide_policy(
            &self,
            _view: &WKWebView,
            action: &objc2_web_kit::WKNavigationAction,
            decision: &block2::DynBlock<dyn Fn(objc2_web_kit::WKNavigationActionPolicy)>,
        ) {
            use objc2_web_kit::WKNavigationActionPolicy as Policy;
            let url = unsafe { action.request() }
                .URL()
                .and_then(|url| url.absoluteString())
                .map(|url| url.to_string())
                .unwrap_or_default();
            let main_frame =
                unsafe { action.targetFrame() }.is_some_and(|frame| unsafe { frame.isMainFrame() });
            // An extension-owned tab only shows its extension's pages; leaving
            // for the web continues in a normal tab.
            if main_frame && !url.starts_with(&self.ivars().origin) && url.starts_with("http") {
                decision.call((Policy::Cancel,));
                if let Some(bridge) = self.ivars().bridge.upgrade() {
                    bridge.request(
                        ExtensionBrowserRequestAction::CreateTab {
                            window: None,
                            url: Some(Arc::from(url.as_str())),
                            active: true,
                        },
                        Box::new(|_| {}),
                    );
                }
                return;
            }
            decision.call((Policy::Allow,));
        }

        #[unsafe(method(webView:didCommitNavigation:))]
        fn did_commit(&self, view: &WKWebView, _navigation: Option<&objc2_web_kit::WKNavigation>) {
            self.changed(view);
        }

        #[unsafe(method(webView:didFinishNavigation:))]
        fn did_finish(&self, view: &WKWebView, _navigation: Option<&objc2_web_kit::WKNavigation>) {
            self.changed(view);
        }

        #[unsafe(method(webView:didFailNavigation:withError:))]
        fn did_fail(
            &self,
            view: &WKWebView,
            _navigation: Option<&objc2_web_kit::WKNavigation>,
            _error: &objc2_foundation::NSError,
        ) {
            self.changed(view);
        }
    }

    unsafe impl WKUIDelegate for PageDelegate {
        // WebKit's default for an omitted method is its own prompt; extension
        // pages never receive camera, microphone or motion access.
        #[unsafe(method(webView:requestMediaCapturePermissionForOrigin:initiatedByFrame:type:decisionHandler:))]
        fn deny_media_capture(
            &self,
            _view: &WKWebView,
            _origin: &objc2_web_kit::WKSecurityOrigin,
            _frame: &objc2_web_kit::WKFrameInfo,
            _capture_type: objc2_web_kit::WKMediaCaptureType,
            decision: &block2::DynBlock<dyn Fn(objc2_web_kit::WKPermissionDecision)>,
        ) {
            decision.call((objc2_web_kit::WKPermissionDecision::Deny,));
        }

        #[unsafe(method(webView:requestDeviceOrientationAndMotionPermissionForOrigin:initiatedByFrame:decisionHandler:))]
        fn deny_device_motion(
            &self,
            _view: &WKWebView,
            _origin: &objc2_web_kit::WKSecurityOrigin,
            _frame: &objc2_web_kit::WKFrameInfo,
            decision: &block2::DynBlock<dyn Fn(objc2_web_kit::WKPermissionDecision)>,
        ) {
            decision.call((objc2_web_kit::WKPermissionDecision::Deny,));
        }
        #[unsafe(method(webViewDidClose:))]
        fn did_close(&self, _view: &WKWebView) {
            let ivars = self.ivars();
            ivars.sink.emit(EngineEvent::ExtensionPageClosed {
                profile: *ivars.profile,
                id: *ivars.tab,
            });
        }

        #[unsafe(method_id(webView:createWebViewWithConfiguration:forNavigationAction:windowFeatures:))]
        fn create_view(
            &self,
            _view: &WKWebView,
            _configuration: &WKWebViewConfiguration,
            action: &objc2_web_kit::WKNavigationAction,
            _features: &objc2_web_kit::WKWindowFeatures,
        ) -> Option<Retained<WKWebView>> {
            let url: Option<String> = unsafe { action.request() }
                .URL()
                .and_then(|url| url.absoluteString())
                .map(|url| url.to_string());
            if let (Some(url), Some(bridge)) = (url, self.ivars().bridge.upgrade()) {
                match extension_of(&url) {
                    Some(extension) => bridge.open_page(extension.to_owned(), url, None),
                    None => bridge.request(
                        ExtensionBrowserRequestAction::CreateTab {
                            window: None,
                            url: Some(Arc::from(url.as_str())),
                            active: true,
                        },
                        Box::new(|_| {}),
                    ),
                }
            }
            None
        }
    }
);

impl PageDelegate {
    fn new(
        mtm: MainThreadMarker,
        profile: ProfileId,
        tab: ItemId,
        origin: String,
        sink: Sink,
        bridge: std::rc::Weak<Bridge>,
    ) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(PageIvars {
            profile: Box::new(profile),
            tab: Box::new(tab),
            origin,
            sink,
            bridge,
        });
        unsafe { objc2::msg_send![super(this), init] }
    }

    fn changed(&self, view: &WKWebView) {
        let ivars = self.ivars();
        let title = unsafe { view.title() }
            .map(|title| title.to_string())
            .unwrap_or_default();
        ivars.sink.emit(EngineEvent::ExtensionPageChanged {
            profile: *ivars.profile,
            id: *ivars.tab,
            title: zephium_core::item::sanitize_page_title(&title),
            loading: unsafe { view.isLoading() },
            can_go_back: unsafe { view.canGoBack() },
            can_go_forward: unsafe { view.canGoForward() },
        });
    }
}

#[cfg(all(debug_assertions, feature = "check-app"))]
impl super::EngineHost {
    fn check_action(
        &self,
        key: ExtensionRuntimeInstance,
        tab: ItemId,
    ) -> Option<Retained<WKWebExtensionAction>> {
        let entry = self.webext.profiles.get(&key.profile())?;
        let install = entry.installs.get(&key.install_id())?;
        if !install.loaded || install.generation != key.generation() {
            return None;
        }
        let runtime = entry.runtime.as_ref()?;
        let object = runtime.tab_object(entry.bridge.ids.borrow_mut().tab(tab))?;
        let context = runtime.context(&install.extension_id)?;
        // SAFETY: this is the live WebKit context on the native thread.
        unsafe { context.actionForTab(Some(&object)) }
    }

    pub(crate) fn check_popup_escape(
        &self,
        key: ExtensionRuntimeInstance,
        tab: ItemId,
        press: bool,
    ) -> Option<bool> {
        use objc2_app_kit::{NSEvent, NSEventModifierFlags, NSEventType};
        let action = self.check_action(key, tab)?;
        let shown = unsafe { action.popupPopover() }.is_some_and(|p| p.isShown());
        if shown && press {
            let view = unsafe { action.popupWebView() }?;
            let window = view.window()?;
            let escape = NSString::from_str("\u{1b}");
            let event = NSEvent::keyEventWithType_location_modifierFlags_timestamp_windowNumber_context_characters_charactersIgnoringModifiers_isARepeat_keyCode(
                NSEventType::KeyDown, NSPoint::new(0.,0.), NSEventModifierFlags::empty(),
                objc2_foundation::NSProcessInfo::processInfo().systemUptime(),
                window.windowNumber(), None, &escape, &escape, false, 53)?;
            window.sendEvent(&event);
        }
        Some(shown)
    }

    pub(crate) fn check_popup(
        &self,
        key: ExtensionRuntimeInstance,
        tab: ItemId,
        done: crate::TabPreviewCompletion,
    ) {
        let page = self.check_action(key, tab).and_then(|action| {
            if !unsafe { action.popupPopover() }?.isShown() {
                return None;
            }
            unsafe { action.popupWebView() }
        });
        let Some(view) = page else { return done(None) };
        crate::platform::imp::tab_preview::capture_popup(&view, done)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn unsupported_load_and_action_settle_without_a_runtime() {
        use zephium_core::extensions::{ExtensionActionRequestId, ExtensionPopupAnchor};

        let events = Arc::new(std::sync::Mutex::new(Vec::new()));
        let observed = events.clone();
        let sink = Sink::new(Arc::new(move |event| {
            observed.lock().unwrap().push(event.event);
        }));
        let mut host = WebextHost {
            unsupported: true,
            ..WebextHost::default()
        };
        let profile = ProfileId::from(1);
        let install = ExtensionInstallId::from(2);
        let tab = ItemId::from(3);
        host.load(
            profile,
            WebExtensionLoad {
                install,
                extension_id: AUTH_EXTENSION.into(),
                root: "/nonexistent-extension".into(),
                permissions: Vec::new(),
                external_native_messaging: false,
                native_messaging_grantable: false,
                match_patterns: Vec::new(),
                start_background: true,
            },
            &sink,
        );
        let events = events.lock().unwrap();
        assert_eq!(events.len(), 2);
        assert!(matches!(&events[0], EngineEvent::WebExtensionSettled {
            profile: actual_profile, install: actual_install, result: Err(reason),
        } if *actual_profile == profile && *actual_install == install && reason == UNSUPPORTED));
        assert!(
            matches!(events[1], EngineEvent::ExtensionActionsInvalidated { profile: p } if p == profile)
        );
        assert!(host.profiles.is_empty());
        assert!(host.loaded_before.is_empty());

        let surface = ExtensionBrowserSurfaceGeneration::new(1).unwrap();
        let request = ExtensionActionRequest::new(
            ExtensionActionRequestId::new(1).unwrap(),
            ExtensionRuntimeInstance::new(
                profile,
                install,
                ExtensionRuntimeGeneration::new(1).unwrap(),
            ),
            tab,
            surface,
            ExtensionActionRevision::INITIAL,
            ExtensionPopupAnchor::new(Rect {
                x: 0.0,
                y: 0.0,
                width: 20.0,
                height: 20.0,
            })
            .unwrap(),
        );
        assert_eq!(
            host.invoke(request, None),
            ExtensionActionSettlement::Rejected(ExtensionActionRejection::RuntimeUnavailable,)
        );
        assert_eq!(
            host.actions(profile, tab, surface),
            ExtensionActionSnapshotSettlement::Rejected(
                ExtensionActionRejection::RuntimeUnavailable,
            )
        );
        assert!(host.downloads_runtime(profile).is_none());
        assert!(host.page_script(profile).is_none());
    }

    #[test]
    fn an_action_shortcut_acts_on_the_focused_window_unless_it_is_private() {
        use zephium_core::extensions::{ExtensionBrowserTab, ExtensionBrowserWindow};
        let window = |id: WindowId, private: bool, tab: u128| {
            let item = ItemId::from(tab);
            let tab = ExtensionBrowserTab::from_snapshot(
                None,
                item,
                true,
                "Example",
                Some(&url::Url::parse("https://example.test/").unwrap()),
                false,
                false,
            )
            .unwrap();
            ExtensionBrowserWindow::new(id, private, Some(item), vec![tab]).unwrap()
        };
        let windows = [window(1, false, 10), window(2, true, 20)];
        assert_eq!(
            super::shortcut_tab(&windows, Some(1)),
            Some(ItemId::from(10))
        );
        assert_eq!(super::shortcut_tab(&windows, Some(2)), None);
        assert_eq!(super::shortcut_tab(&windows, None), None);
    }

    use super::*;

    const AUTH_EXTENSION: &str = "abcdefghijklmnopabcdefghijklmnop";
    const AUTH_START: &str = "https://accounts.example/login";
    const AUTH_REDIRECT: &str =
        "https://abcdefghijklmnopabcdefghijklmnop.chromiumapp.org/cb?code=synthetic&state=fixture";
    type AuthResults = Rc<RefCell<Vec<Result<String, String>>>>;

    fn fixture_flow(id: u64, profile: ProfileId, tab: ItemId, results: &AuthResults) -> AuthFlow {
        let results = results.clone();
        AuthFlow {
            id,
            profile,
            extension: AUTH_EXTENSION.to_owned(),
            initial_url: Arc::from(AUTH_START),
            cleanup: zephium_core::extensions::AuthTabCleanupPermit::default(),
            tab: Rc::new(Cell::new(Some(tab))),
            generation: None,
            bridge: std::rc::Weak::new(),
            deadline: Instant::now() + AUTH_FLOW_TIMEOUT,
            watchdog: None,
            done: Box::new(move |result| results.borrow_mut().push(result)),
        }
    }

    fn reset_auth_registry() {
        AUTH_FLOWS.with(|flows| *flows.borrow_mut() = AuthFlowRegistry::default());
    }

    #[test]
    fn cancelled_auth_cleanup_stays_on_provider_but_completion_preserves_cross_origin_redirects() {
        assert!(auth_cleanup_matches(
            AUTH_START,
            "https://accounts.example/challenge",
            false
        ));
        for current in [
            "https://reading.example/article",
            "https://accounts.example.evil/article",
            "http://accounts.example/login",
            "https://accounts.example:444/login",
        ] {
            assert!(!auth_cleanup_matches(AUTH_START, current, false));
        }
        // The exact native OAuth callback has completed; an intermediate SSO
        // provider may legitimately differ from the initially requested host.
        assert!(auth_cleanup_matches(
            AUTH_START,
            "https://sso.example/consent",
            true
        ));
        assert!(!auth_cleanup_matches(AUTH_START, "about:blank", true));
    }

    #[test]
    fn auth_initial_view_binding_rejects_a_repurposed_creation_target() {
        reset_auth_registry();
        let profile = ProfileId::from(1);
        let tab = ItemId::from(100);
        let results = AuthResults::default();
        AUTH_FLOWS.with(|flows| {
            flows
                .borrow_mut()
                .insert(fixture_flow(1, profile, tab, &results))
        });
        let token = Arc::new(AtomicBool::new(true));
        bind_auth_flow_view(profile, tab, &token, "https://accounts.example/article");
        assert_eq!(results.borrow().len(), 1);
        assert!(results.borrow()[0].is_err());
        AUTH_FLOWS.with(|flows| assert!(flows.borrow().pending.is_empty()));
        bind_auth_flow_view(profile, tab, &token, AUTH_START);
        assert_eq!(results.borrow().len(), 1);
    }

    #[test]
    fn provider_dashboard_link_gives_up_cleanup_without_breaking_oauth_completion() {
        reset_auth_registry();
        let profile = ProfileId::from(1);
        let tab = ItemId::from(100);
        let results = AuthResults::default();
        let flow = fixture_flow(1, profile, tab, &results);
        let fence = flow.cleanup.clone();
        AUTH_FLOWS.with(|flows| flows.borrow_mut().insert(flow));
        let token = Arc::new(AtomicBool::new(true));
        let permit = EventPermit::bound(&token);
        bind_auth_flow_view(profile, tab, &token, AUTH_START);
        let navigation = crate::navigation_epoch::NavigationEpochTracker::new();
        navigation.begin(AUTH_START).unwrap();
        bind_auth_cleanup_fence(profile, tab, &permit, &navigation);
        note_auth_native_navigation(
            &navigation,
            wry::AppleNavigationAction {
                navigation_type: wry::AppleNavigationType::LinkActivated,
                is_get: true,
                target_is_main_frame: Some(true),
                source: None,
            },
        );
        assert!(!navigation.auth_cleanup_is_owned());
        assert!(!fence.is_owned());
        assert!(intercept_auth_redirect(
            profile,
            tab,
            &permit,
            &navigation,
            Some(true),
            AUTH_REDIRECT
        ));
        assert_eq!(results.borrow().as_slice(), &[Ok(AUTH_REDIRECT.to_owned())]);
    }

    #[test]
    fn native_provider_redirects_forms_and_child_links_keep_the_disposable_signin_tab() {
        let navigation = crate::navigation_epoch::NavigationEpochTracker::new();
        navigation.begin(AUTH_START).unwrap();
        for (kind, frame) in [
            (wry::AppleNavigationType::Other, Some(true)),
            (wry::AppleNavigationType::FormSubmitted, Some(true)),
            (wry::AppleNavigationType::FormResubmitted, Some(true)),
            (wry::AppleNavigationType::LinkActivated, Some(false)),
            (wry::AppleNavigationType::LinkActivated, None),
        ] {
            note_auth_native_navigation(
                &navigation,
                wry::AppleNavigationAction {
                    navigation_type: kind,
                    is_get: true,
                    target_is_main_frame: frame,
                    source: None,
                },
            );
            assert!(navigation.auth_cleanup_is_owned());
        }
    }

    #[test]
    fn auth_redirect_requires_own_profile_tab_live_generation_and_main_frame() {
        reset_auth_registry();
        let profile = ProfileId::from(1);
        let tab = ItemId::from(100);
        let results = AuthResults::default();
        AUTH_FLOWS.with(|flows| {
            flows
                .borrow_mut()
                .insert(fixture_flow(1, profile, tab, &results));
        });
        let token = Arc::new(AtomicBool::new(true));
        let permit = EventPermit::bound(&token);
        let navigation = crate::navigation_epoch::NavigationEpochTracker::new();
        navigation.begin("https://accounts.example/login").unwrap();
        let attempt = |profile, tab, permit: &EventPermit, frame, url: &str| {
            intercept_auth_redirect(profile, tab, permit, &navigation, frame, url)
        };
        // Navigation cannot grant a flow its initial generation.
        assert!(!attempt(profile, tab, &permit, Some(true), AUTH_REDIRECT));
        bind_auth_flow_view(ProfileId::from(2), tab, &token, AUTH_START);
        assert!(!attempt(profile, tab, &permit, Some(true), AUTH_REDIRECT));
        bind_auth_flow_view(profile, tab, &token, AUTH_START);
        assert!(!attempt(
            ProfileId::from(2),
            tab,
            &permit,
            Some(true),
            AUTH_REDIRECT
        ));
        assert!(!attempt(
            profile,
            ItemId::from(101),
            &permit,
            Some(true),
            AUTH_REDIRECT
        ));
        assert!(!attempt(profile, tab, &permit, Some(false), AUTH_REDIRECT));
        assert!(!attempt(profile, tab, &permit, None, AUTH_REDIRECT));
        let replacement = Arc::new(AtomicBool::new(true));
        assert!(!attempt(
            profile,
            tab,
            &EventPermit::bound(&replacement),
            Some(true),
            AUTH_REDIRECT
        ));
        for url in [
            "http://abcdefghijklmnopabcdefghijklmnop.chromiumapp.org/cb",
            "https://abcdefghijklmnopabcdefghijklmnop.chromiumapp.org:444/cb",
            "https://abcdefghijklmnopabcdefghijklmnop.chromiumapp.org.evil.example/cb",
            "https://user@abcdefghijklmnopabcdefghijklmnop.chromiumapp.org/cb",
        ] {
            assert!(!attempt(profile, tab, &permit, Some(true), url));
        }
        assert!(results.borrow().is_empty());
        assert!(attempt(profile, tab, &permit, Some(true), AUTH_REDIRECT));
        assert!(!attempt(profile, tab, &permit, Some(true), AUTH_REDIRECT));
        assert_eq!(results.borrow().as_slice(), &[Ok(AUTH_REDIRECT.to_owned())]);
    }

    #[test]
    fn auth_native_replacement_cancels_without_rebinding_or_accepting_old_callbacks() {
        reset_auth_registry();
        let profile = ProfileId::from(1);
        let tab = ItemId::from(100);
        let results = AuthResults::default();
        AUTH_FLOWS.with(|flows| {
            flows
                .borrow_mut()
                .insert(fixture_flow(1, profile, tab, &results));
        });
        let original = Arc::new(AtomicBool::new(true));
        bind_auth_flow_view(profile, tab, &original, AUTH_START);
        original.store(false, Ordering::Release);
        let replacement = Arc::new(AtomicBool::new(true));
        bind_auth_flow_view(profile, tab, &replacement, AUTH_START);
        assert_eq!(results.borrow().len(), 1);
        assert!(results.borrow()[0].is_err());
        AUTH_FLOWS.with(|flows| assert!(flows.borrow().pending.is_empty()));
        bind_auth_flow_view(profile, tab, &original, AUTH_START);
        assert_eq!(results.borrow().len(), 1);
    }

    #[test]
    fn auth_expired_or_revoked_navigation_cannot_return_success() {
        reset_auth_registry();
        let profile = ProfileId::from(1);
        let tab = ItemId::from(100);
        let results = AuthResults::default();
        let mut flow = fixture_flow(1, profile, tab, &results);
        flow.deadline = Instant::now();
        AUTH_FLOWS.with(|flows| flows.borrow_mut().insert(flow));
        let token = Arc::new(AtomicBool::new(true));
        let permit = EventPermit::bound(&token);
        bind_auth_flow_view(profile, tab, &token, AUTH_START);
        let navigation = crate::navigation_epoch::NavigationEpochTracker::new();
        assert!(!intercept_auth_redirect(
            profile,
            tab,
            &permit,
            &navigation,
            Some(true),
            AUTH_REDIRECT
        ));
        navigation.begin("https://accounts.example/login").unwrap();
        assert!(intercept_auth_redirect(
            profile,
            tab,
            &permit,
            &navigation,
            Some(true),
            AUTH_REDIRECT
        ));
        assert_eq!(
            results.borrow().as_slice(),
            &[Err("The sign-in flow timed out.".to_owned())]
        );

        AUTH_FLOWS.with(|flows| {
            flows
                .borrow_mut()
                .insert(fixture_flow(2, profile, tab, &results))
        });
        bind_auth_flow_view(profile, tab, &token, AUTH_START);
        permit.revoke();
        assert!(!intercept_auth_redirect(
            profile,
            tab,
            &permit,
            &navigation,
            Some(true),
            AUTH_REDIRECT
        ));
        let permit = EventPermit::bound(&token);
        navigation.revoke();
        assert!(!intercept_auth_redirect(
            profile,
            tab,
            &permit,
            &navigation,
            Some(true),
            AUTH_REDIRECT
        ));
        settle_auth_flows(|_| true, "cancelled", false);
        assert_eq!(results.borrow().len(), 2);
    }

    #[test]
    fn auth_replacement_is_profile_scoped_and_stale_timeout_is_inert() {
        reset_auth_registry();
        let first_profile = ProfileId::from(1);
        let second_profile = ProfileId::from(2);
        let first_results = AuthResults::default();
        let second_results = AuthResults::default();
        let replacement_results = AuthResults::default();
        let insert = |profile, tab, results: &AuthResults| {
            AUTH_FLOWS.with(|flows| {
                let mut flows = flows.borrow_mut();
                let id = flows.reserve(profile, AUTH_EXTENSION).unwrap();
                (id, flows.insert(fixture_flow(id, profile, tab, results)))
            })
        };
        let (first, previous) = insert(first_profile, ItemId::from(100), &first_results);
        assert!(previous.is_none());
        let (_, previous) = insert(second_profile, ItemId::from(200), &second_results);
        assert!(previous.is_none());
        let (_, previous) = insert(first_profile, ItemId::from(101), &replacement_results);
        let previous = previous.unwrap();
        assert_eq!(previous.id, first);
        previous.finish(Err("replaced".into()), false);
        settle_auth_flows(|flow| flow.id == first, "stale timeout", true);
        assert_eq!(first_results.borrow().len(), 1);
        assert!(second_results.borrow().is_empty());
        assert!(replacement_results.borrow().is_empty());
        cancel_extension_auth_flows(first_profile, AUTH_EXTENSION);
        assert_eq!(replacement_results.borrow().len(), 1);
        assert!(second_results.borrow().is_empty());
        settle_abandoned_auth_flows(second_profile, &std::collections::HashSet::new());
        assert_eq!(second_results.borrow().len(), 1);
        AUTH_FLOWS.with(|flows| assert!(flows.borrow().pending.is_empty()));
    }

    #[test]
    fn auth_terminals_release_registry_before_reentrant_callback() {
        reset_auth_registry();
        let profile = ProfileId::from(1);
        let tab = ItemId::from(100);
        let results = AuthResults::default();
        let mut flow = fixture_flow(1, profile, tab, &results);
        flow.done = Box::new(move |_| {
            AUTH_FLOWS.with(|flows| {
                let mut flows = flows.borrow_mut();
                assert!(flows.pending.is_empty());
                let id = flows.reserve(profile, AUTH_EXTENSION).unwrap();
                flows.insert(fixture_flow(
                    id,
                    profile,
                    ItemId::from(101),
                    &AuthResults::default(),
                ));
            });
        });
        AUTH_FLOWS.with(|flows| {
            let mut flows = flows.borrow_mut();
            flows.next_id = 1;
            flows.insert(flow);
        });
        settle_auth_flows(|flow| flow.id == 1, "cancelled", false);
        AUTH_FLOWS.with(|flows| {
            let flows = flows.borrow();
            assert_eq!(flows.pending.len(), 1);
            assert_eq!(flows.pending[0].tab.get(), Some(ItemId::from(101)));
        });
        reset_auth_registry();
    }

    #[test]
    fn auth_capacity_is_bounded_and_identity_never_wraps() {
        let mut registry = AuthFlowRegistry::default();
        let results = AuthResults::default();
        for value in 1..=MAX_PENDING_AUTH_FLOWS {
            let profile = ProfileId::from(value as u128);
            let id = registry.reserve(profile, AUTH_EXTENSION).unwrap();
            registry.insert(fixture_flow(
                id,
                profile,
                ItemId::from(value as u128),
                &results,
            ));
        }
        assert!(registry
            .reserve(ProfileId::from(100), AUTH_EXTENSION)
            .is_none());
        // Replacing an existing owner needs no extra registry slot.
        let id = registry
            .reserve(ProfileId::from(1), AUTH_EXTENSION)
            .unwrap();
        assert!(registry
            .insert(fixture_flow(
                id,
                ProfileId::from(1),
                ItemId::from(101),
                &results
            ))
            .is_some());
        assert_eq!(registry.pending.len(), MAX_PENDING_AUTH_FLOWS);
        registry.next_id = u64::MAX;
        assert!(registry
            .reserve(ProfileId::from(1), AUTH_EXTENSION)
            .is_none());
        assert_eq!(registry.pending.len(), MAX_PENDING_AUTH_FLOWS);
    }

    #[test]
    fn auth_creation_reply_cannot_resurrect_cancelled_flow_or_change_its_tab() {
        let mut registry = AuthFlowRegistry::default();
        let profile = ProfileId::from(1);
        let results = AuthResults::default();
        let id = registry.reserve(profile, AUTH_EXTENSION).unwrap();
        let flow = fixture_flow(id, profile, ItemId::from(100), &results);
        flow.tab.set(None);
        registry.insert(flow);
        assert!(registry.bind_created_tab(id, ItemId::from(100)));
        assert!(!registry.bind_created_tab(id, ItemId::from(101)));
        assert_eq!(registry.pending[0].tab.get(), Some(ItemId::from(100)));
        let cancelled = registry.take_matching(|flow| flow.id == id);
        for flow in cancelled {
            flow.finish(Err("cancelled".into()), false);
        }
        let replacement = registry.reserve(profile, AUTH_EXTENSION).unwrap();
        let flow = fixture_flow(replacement, profile, ItemId::from(200), &results);
        flow.tab.set(None);
        registry.insert(flow);
        assert!(!registry.bind_created_tab(id, ItemId::from(101)));
        assert!(registry.bind_created_tab(replacement, ItemId::from(200)));
        assert_eq!(results.borrow().len(), 1);
        assert_eq!(registry.pending.len(), 1);
        assert_eq!(registry.pending[0].tab.get(), Some(ItemId::from(200)));
    }

    #[test]
    fn a_menu_key_equivalent_claims_exactly_its_keys() {
        use objc2_app_kit::NSEventModifierFlags as Flags;
        let cmd = Flags::Command;
        let cmd_shift = Flags::Command | Flags::Shift;
        assert!(key_equivalent_matches("t", cmd, "t", cmd));
        assert!(key_equivalent_matches("T", cmd, "t", cmd_shift));
        assert!(key_equivalent_matches("t", cmd_shift, "t", cmd_shift));
        assert!(key_equivalent_matches(
            "t",
            cmd | Flags::NumericPad,
            "t",
            cmd
        ));
        assert!(!key_equivalent_matches("t", cmd, "t", cmd_shift));
        assert!(!key_equivalent_matches("T", cmd, "t", cmd));
        assert!(!key_equivalent_matches("y", cmd, "t", cmd));
        assert!(!key_equivalent_matches("", cmd, "", cmd));
    }

    #[test]
    fn gap_errors_keep_their_wording_but_not_addresses_or_quoted_text() {
        assert_eq!(
            super::redact(
                "TypeError: chrome.idle.queryState is not a function @ chrome-extension://abc/w.js:1:2"
            ),
            "TypeError: chrome.idle.queryState is not a function @ <address>"
        );
        assert_eq!(
            super::redact("Invalid call to x(\"secret token\") for `me@example.com`"),
            "Invalid call to x(\"\u{2026}\") for `\u{2026}`"
        );
    }

    #[test]
    fn an_action_is_named_by_the_first_line_of_its_title() {
        assert_eq!(
            first_line("Google Translate\n\nLeft-click to translate!"),
            "Google Translate"
        );
        assert_eq!(first_line("\n  Dark Reader \t"), "Dark Reader");
        assert_eq!(first_line("a\u{7}b"), "ab");
        assert_eq!(first_line(""), "");
    }
}
