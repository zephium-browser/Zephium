//! Native new-window adoption. Construct once with the original opener's native
//! request/configuration; shell owns the logical tab and never replays its URL.
use super::{construction::NativeViewPurpose, permits::EventPermit, EngineHost};
use crate::navigation_epoch::NavigationActivity;
use std::cell::Cell;
use std::rc::Rc;
use std::sync::atomic::Ordering;
use wry::{NewWindowFeatures, NewWindowResponse};
use zephium_core::geometry::Rect;
use zephium_core::ids::ItemId;
use zephium_core::ports::engine::{EngineEvent, Partition};

#[cfg(target_os = "windows")]
mod windows_save;
#[cfg(target_os = "windows")]
pub(super) use windows_save::ResourceSave;

impl EngineHost {
    #[cfg(target_os = "windows")]
    pub(super) fn finish_windows_native_tab(&mut self, id: ItemId, attached: bool) {
        let result = (|| {
            if !attached {
                return false;
            }
            let Some(profile) = self.partitions.get(&id).copied() else {
                return false;
            };
            let Some(policy) = self.applied_content_policy(profile.profile()) else {
                return false;
            };
            let Some(view) = self.views.get_mut(&id) else {
                return false;
            };
            let Ok(next) = crate::platform::imp::install_scoped_content_policy_on_view(
                &view.view,
                &policy,
                &view.site_scope.pause,
                &view.site_scope.protection,
                &view.site_scope.top_document,
            ) else {
                return false;
            };
            let previous = view.content_policy_registration.replace(next);
            if previous.is_some_and(|previous| previous.retire().is_err()) {
                self.fail_content_policy_retirement();
                return false;
            }
            true
        })();
        if !result {
            let token = self
                .views
                .get(&id)
                .and_then(|view| view.event_permit.active_token());
            self.close(id);
            if let Some(token) = token {
                self.sink
                    .emit_for(token, EngineEvent::ViewCreationFailed { id });
            }
        }
    }

    pub(crate) fn finish_native_tab_adoption(
        &mut self,
        id: ItemId,
        token: &std::sync::Arc<std::sync::atomic::AtomicBool>,
    ) {
        if !self
            .views
            .get(&id)
            .is_some_and(|view| view.event_permit.matches_token(token))
        {
            return;
        }
        self.finish_new_view_insertion(id, token);
        let facts = self.views.get(&id).and_then(|view| {
            view.navigation.current_committed().map(|epoch| {
                (
                    view.event_permit.clone(),
                    view.navigation.clone(),
                    epoch,
                    view.title_ready == Some(epoch),
                )
            })
        });
        if let Some((permit, navigation, epoch, finished)) = facts
            && self.emit_navigation_observation(id, &permit, &navigation, epoch)
        {
            if finished {
                self.complete_title_attribution(id, &permit, &navigation, epoch);
            }
            self.emit_navigation_ready(id, &permit, &navigation, epoch);
        }
    }

    pub(super) fn open_native_tab(
        &mut self,
        source: ItemId,
        permit: &EventPermit,
        activity: NavigationActivity,
        url: &str,
        features: NewWindowFeatures,
        clicked: bool,
    ) -> NewWindowResponse {
        if !features.user_initiated || !permit.allows_target(url) {
            return NewWindowResponse::Deny;
        }
        let Some(view) = self.views.get(&source) else {
            return NewWindowResponse::Deny;
        };
        if !view.event_permit.same_generation(permit)
            || !view.navigation.matches_activity(activity)
            || !view.presentation_permit.load(Ordering::Acquire)
            || !view.download_surface_intent.load(Ordering::Acquire)
        {
            return NewWindowResponse::Deny;
        }
        if permit.active_token().is_none() {
            return NewWindowResponse::Deny;
        }
        let Some(partition) = self.partitions.get(&source).copied() else {
            return NewWindowResponse::Deny;
        };
        if self.erasure_tombstones.contains(&partition.profile()) {
            return NewWindowResponse::Deny;
        }
        #[cfg(target_os = "macos")]
        {
            use objc2::rc::Retained;
            use wry::WebViewExtMacOS;
            let observed = view.view.webview();
            if Retained::as_ptr(&observed).cast::<()>()
                != Retained::as_ptr(&features.opener.webview).cast::<()>()
                || !crate::platform::imp::home_window(&observed)
                    .is_some_and(|window| window.isVisible() && window.isKeyWindow())
            {
                return NewWindowResponse::Deny;
            }
        }
        #[cfg(target_os = "windows")]
        {
            use windows::core::Interface;
            use windows::Win32::Foundation::HWND;
            use windows::Win32::UI::WindowsAndMessaging::{
                GetAncestor, GetForegroundWindow, GA_ROOT,
            };
            use wry::WebViewExtWindows;
            if view.view.webview().as_raw() != features.opener.webview.as_raw() {
                return NewWindowResponse::Deny;
            }
            let mut parent = HWND::default();
            if unsafe { view.view.controller().ParentWindow(&mut parent) }.is_err()
                || unsafe { GetAncestor(parent, GA_ROOT) != GetForegroundWindow() }
            {
                return NewWindowResponse::Deny;
            }
        }
        self.adopt_native_tab(source, permit, activity, url, features, clicked, || true)
    }

    /// Both callers authenticate their native opener first. Preserve WebView2's
    /// original request (including OAuth state); never replay just its URL.
    /// `clicked` is the person's click, not an allowed site's own opening.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn adopt_native_tab(
        &mut self,
        source: ItemId,
        permit: &EventPermit,
        activity: NavigationActivity,
        url: &str,
        features: NewWindowFeatures,
        clicked: bool,
        opener_current: impl Fn() -> bool,
    ) -> NewWindowResponse {
        let Some(token) = permit.active_token() else {
            return NewWindowResponse::Deny;
        };
        let Some(partition) = self.partitions.get(&source).copied() else {
            return NewWindowResponse::Deny;
        };
        let child = ItemId::generate();
        let Some(active) =
            self.native_open_authority
                .reserve(source, &token, child, partition.profile())
        else {
            return NewWindowResponse::Deny;
        };
        let adoption = self.native_open_authority.adoption(child, active.clone());
        let foreground = features.foreground;
        // The press that opened it is not good for a file of this page too.
        #[cfg(windows)]
        if clicked {
            let _ = self.chrome.press(source)();
        }
        self.native_tab_download_ask =
            self.views
                .get(&source)
                .map(|view| super::downloads::SiteAsk {
                    item: Rc::new(Cell::new(source)),
                    permit: view.event_permit.clone(),
                    sink: self.sink.clone(),
                    site: super::construction::committed_origin(&view.navigation),
                    opened_by_click: clicked,
                });
        let built = self.build_view(
            Rc::new(Cell::new(child)),
            partition,
            url,
            Rect::default(),
            EventPermit::bound(&active),
            NativeViewPurpose::NativeTab(features.opener),
        );
        self.native_tab_download_ask = None;
        let Some(view) = built else {
            self.native_open_authority.release_failed(child, &active);
            return NewWindowResponse::Deny;
        };
        if !opener_current()
            || !token.load(Ordering::Acquire)
            || !active.load(Ordering::Acquire)
            || !self.views.get(&source).is_some_and(|view| {
                view.event_permit.same_generation(permit)
                    && view.navigation.matches_activity(activity)
            })
        {
            drop(view);
            self.native_open_authority.release_failed(child, &active);
            return NewWindowResponse::Deny;
        }
        #[cfg(target_os = "macos")]
        let native = {
            use objc2::rc::Retained;
            use wry::WebViewExtMacOS;
            let value = view.view.webview();
            Retained::clone(&value).into_super()
        };
        #[cfg(target_os = "windows")]
        let native = {
            use wry::WebViewExtWindows;
            view.view.webview()
        };
        #[cfg(target_os = "windows")]
        let guarded_controller = {
            use wry::WebViewExtWindows;
            view.view.controller()
        };
        #[cfg(target_os = "windows")]
        let guarded_permit = view.event_permit.clone();
        #[cfg(target_os = "windows")]
        let guarded_failure = self.native_terminal_failure.clone();
        #[cfg(target_os = "macos")]
        crate::platform::imp::set_background_suspension(&view.view, false);
        self.partitions.insert(child, partition);
        self.views.insert(child, view);
        permit.emit(
            &self.sink,
            EngineEvent::NativeTabOpened {
                id: source,
                child,
                foreground,
                adoption,
            },
        );
        #[cfg(target_os = "macos")]
        {
            NewWindowResponse::Create { webview: native }
        }
        #[cfg(target_os = "windows")]
        {
            NewWindowResponse::CreateGuarded {
                webview: native,
                attached: Box::new(move |success| {
                    if !super::dispatch::finish_windows_native_tab(child, success) {
                        // Never complete a new-window deferral with an
                        // unattested controller when host ownership reenters.
                        guarded_permit.revoke();
                        unsafe {
                            let _ = guarded_controller.Close();
                        }
                        guarded_failure("native popup post-attachment ownership was unavailable");
                    }
                }),
            }
        }
    }
}

#[cfg(target_os = "windows")]
pub(super) fn windows_context_foreground(
    permit: &EventPermit,
    presented: &std::sync::Arc<std::sync::atomic::AtomicBool>,
    controller: &webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2Controller,
) -> bool {
    use windows::Win32::{
        Foundation::HWND,
        UI::WindowsAndMessaging::{GetAncestor, GetForegroundWindow, GA_ROOT},
    };
    let mut parent = HWND::default();
    permit.active_token().is_some()
        && presented.load(Ordering::Acquire)
        && unsafe { controller.ParentWindow(&mut parent) }.is_ok()
        && unsafe { GetAncestor(parent, GA_ROOT) == GetForegroundWindow() }
}

#[cfg(target_os = "windows")]
pub(super) fn filter_windows_context_menu(
    permit: &EventPermit,
    navigation: &crate::navigation_epoch::NavigationEpochTracker,
    presented: &std::sync::Arc<std::sync::atomic::AtomicBool>,
    controller: &webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2Controller,
    args:&webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2ContextMenuRequestedEventArgs,
) -> bool {
    use windows::{core::PWSTR, Win32::System::Com::CoTaskMemFree};
    let Some(activity) = navigation.activity_snapshot() else {
        return false;
    };
    if !windows_context_foreground(permit, presented, controller) {
        return false;
    }
    let Ok(items) = (unsafe { args.MenuItems() }) else {
        return false;
    };
    let mut count = 0;
    if unsafe { items.Count(&mut count) }.is_err() || count > 64 {
        return false;
    }
    for index in (0..count).rev() {
        let Ok(item) = (unsafe { items.GetValueAtIndex(index) }) else {
            return false;
        };
        let mut name = PWSTR::null();
        if unsafe { item.Name(&mut name) }.is_err() {
            unsafe { CoTaskMemFree(Some(name.0.cast())) };
            return false;
        }
        let text = if name.is_null() {
            None
        } else {
            (0..=128)
                .find(|offset| unsafe { *name.0.add(*offset) } == 0)
                .and_then(|len| {
                    String::from_utf16(unsafe { std::slice::from_raw_parts(name.0, len) }).ok()
                })
        };
        unsafe { CoTaskMemFree(Some(name.0.cast())) };
        if !text.as_deref().is_some_and(windows_menu_item_allowed)
            && unsafe { items.RemoveValueAtIndex(index) }.is_err()
        {
            return false;
        }
    }
    navigation.matches_activity(activity)
        && windows_context_foreground(permit, presented, controller)
}
#[cfg(any(target_os = "windows", test))]
pub(super) fn windows_menu_item_allowed(name: &str) -> bool {
    matches!(
        name,
        "back"
            | "forward"
            | "reload"
            | "undo"
            | "redo"
            | "cut"
            | "copy"
            | "paste"
            | "pasteAndMatchStyle"
            | "selectAll"
            | "copyLinkLocation"
            | "copyImage"
            | "copyImageLocation"
            | "saveImageAs"
            | "saveLinkAs"
            | "saveVideoAs"
            | "saveAudioAs"
            | "saveMediaAs"
            | "copyLink"
            | "loop"
            | "showAllControls"
            // This is the runtime's unlocalized command name, including its typo.
            | "pictureInPciture"
            | "pictureInPicture"
            | "openLinkInNewWindow"
            | "openLinkInNewTab"
            | "openImageInNewWindow"
            | "openImageInNewTab"
            | "inspectElement"
            // WebView2 owns the installed extension's submenu and dispatch.
            // Keep it intact after the same foreground/document checks above.
            | "extension"
    )
}
#[cfg(any(target_os = "macos", target_os = "windows"))]
#[derive(Clone)]
pub(super) struct SelectionMenu {
    profile: zephium_core::ids::ProfileId,
    id: std::rc::Rc<std::cell::Cell<ItemId>>,
    sink: super::permits::Sink,
    permit: EventPermit,
    navigation: crate::navigation_epoch::NavigationEpochTracker,
    presented: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
impl SelectionMenu {
    pub(super) fn new(
        partition: Partition,
        id: std::rc::Rc<std::cell::Cell<ItemId>>,
        sink: super::permits::Sink,
        permit: EventPermit,
        navigation: crate::navigation_epoch::NavigationEpochTracker,
        presented: std::sync::Arc<std::sync::atomic::AtomicBool>,
    ) -> Option<Self> {
        (!matches!(partition, Partition::Ephemeral(_))).then(|| Self {
            profile: partition.profile(),
            id,
            sink,
            permit,
            navigation,
            presented,
        })
    }

    pub(super) fn action(&self) -> Option<impl Fn(String, String) + 'static + use<>> {
        use std::sync::atomic::Ordering;
        if !self.presented.load(Ordering::Acquire) {
            return None;
        }
        let token = self.permit.active_token()?;
        let activity = self.navigation.activity_snapshot()?;
        let (epoch, url) = self.navigation.committed_snapshot()?;
        if url.len() > 8192 {
            return None;
        }
        let menu = self.clone();
        Some(move |title: String, selection: String| {
            if !token.load(Ordering::Acquire)
                || !menu.presented.load(Ordering::Acquire)
                || !menu.navigation.matches_activity(activity)
                || !menu.navigation.matches_committed_snapshot(epoch, &url)
            {
                return;
            }
            let selection: String = selection
                .chars()
                .take(4000)
                .filter(|c| *c != '\0')
                .collect();
            let mut title = title;
            title.truncate(title.floor_char_boundary(1024));
            title.retain(|c| c != '\0');
            let page = zephium_core::tasks::TaskContext {
                url: url.clone(),
                title,
            };
            if page.validate() && !selection.trim().is_empty() {
                menu.sink.emit_for(
                    token.clone(),
                    EngineEvent::CaptureSelection {
                        id: menu.id.get(),
                        profile: menu.profile,
                        page,
                        selection,
                    },
                );
            }
        })
    }

    #[cfg(target_os = "windows")]
    pub(super) fn windows_item(
        &self,
        controller: &webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2Controller,
        args: &webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2ContextMenuRequestedEventArgs,
    ) -> windows::core::Result<()> {
        use webview2_com::{CustomItemSelectedEventHandler, Microsoft::Web::WebView2::Win32::*};
        use windows::core::{Interface, BOOL, HSTRING, PWSTR};
        use windows::Win32::System::Com::CoTaskMemFree;
        fn read(
            get: impl FnOnce(*mut PWSTR) -> windows::core::Result<()>,
            limit: usize,
        ) -> windows::core::Result<String> {
            let mut ptr = PWSTR::null();
            let result = get(&mut ptr);
            let mut units = Vec::new();
            if result.is_ok() && !ptr.is_null() {
                for i in 0..limit {
                    let unit = unsafe { *ptr.0.add(i) };
                    if unit == 0 {
                        break;
                    }
                    units.push(unit);
                }
            }
            unsafe { CoTaskMemFree(Some(ptr.0.cast())) };
            result.map(|()| String::from_utf16_lossy(&units))
        }
        unsafe {
            let target = args.ContextMenuTarget()?;
            let mut selected = BOOL::default();
            target.HasSelection(&mut selected)?;
            if !selected.as_bool() {
                return Ok(());
            }
            let Some(label) = crate::CAPTURE_MENU_LABEL.read().unwrap().clone() else {
                return Ok(());
            };
            let Some(action) = self.action() else {
                return Ok(());
            };
            let core = controller.CoreWebView2()?;
            let env: ICoreWebView2Environment9 =
                core.cast::<ICoreWebView2_2>()?.Environment()?.cast()?;
            let item = env.CreateContextMenuItem(
                &HSTRING::from(label),
                None,
                COREWEBVIEW2_CONTEXT_MENU_ITEM_KIND_COMMAND,
            )?;
            let controller = controller.clone();
            let permit = self.permit.clone();
            let presented = self.presented.clone();
            let mut token = 0;
            item.add_CustomItemSelected(
                &CustomItemSelectedEventHandler::create(Box::new(move |_, _| {
                    if windows_context_foreground(&permit, &presented, &controller) {
                        action(
                            read(|out| core.DocumentTitle(out), 1024)?,
                            read(|out| target.SelectionText(out), 8000)?,
                        );
                    }
                    Ok(())
                })),
                &mut token,
            )?;
            let items = args.MenuItems()?;
            let mut count = 0;
            items.Count(&mut count)?;
            items.InsertValueAtIndex(count, &item)
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_windows_context_menu_keeps_file_actions_but_denies_unbrokered_surfaces() {
        assert!(windows_menu_item_allowed("saveImageAs"));
        assert!(windows_menu_item_allowed("copyLinkLocation"));
        assert!(windows_menu_item_allowed("extension"));
        assert!(windows_menu_item_allowed("inspectElement"));
        assert!(windows_menu_item_allowed("pictureInPciture"));
        assert!(windows_menu_item_allowed("saveMediaAs"));
        for name in [
            "print",
            "savePageAs",
            "share",
            "unknownFutureCommand",
            "custom",
        ] {
            assert!(!windows_menu_item_allowed(name));
        }
    }
}

#[cfg(test)]
mod capture_tests {
    use super::*;
    use crate::navigation_epoch::NavigationEpochTracker;
    use std::sync::{atomic::AtomicBool, Arc, Mutex};

    #[test]
    fn native_selection_is_bound_to_the_visible_persistent_document() {
        let active = Arc::new(AtomicBool::new(true));
        let shown = Arc::new(AtomicBool::new(true));
        let navigation = NavigationEpochTracker::new();
        let received = Arc::new(Mutex::new(vec![]));
        let events = received.clone();
        let sink = super::super::permits::Sink::new(Arc::new(move |event| {
            events.lock().unwrap().push(event.event)
        }));
        let menu = |partition| {
            SelectionMenu::new(
                partition,
                Rc::new(Cell::new(1.into())),
                sink.clone(),
                EventPermit::bound(&active),
                navigation.clone(),
                shown.clone(),
            )
        };
        assert!(menu(Partition::Ephemeral(1.into())).is_none());
        let menu = menu(Partition::Persistent(2.into())).unwrap();
        assert!(menu.action().is_none());
        let url = "https://example.test/";
        navigation.begin(url).unwrap();
        for phase in [
            wry::NavigationEventPhase::Started,
            wry::NavigationEventPhase::Committed,
        ] {
            navigation
                .observe_navigation(&wry::NavigationEvent {
                    id: wry::NavigationId::from_raw(1),
                    phase,
                    url: url.into(),
                })
                .unwrap();
        }
        let action = menu.action().unwrap();
        action("title".into(), " \0 ".into());
        assert!(received.lock().unwrap().is_empty());
        action("Native\0 title".into(), format!("x\0{}", "🌙".repeat(4500)));
        let EngineEvent::CaptureSelection {
            profile,
            page,
            selection,
            ..
        } = received.lock().unwrap().pop().unwrap()
        else {
            panic!()
        };
        assert_eq!(profile, 2.into());
        assert_eq!(page.title, "Native title");
        assert_eq!(page.url, url);
        assert!(selection.chars().count() <= 4000 && !selection.contains('\0'));
        shown.store(false, Ordering::Release);
        assert!(menu.action().is_none());
        action("hidden".into(), "stale".into());
        shown.store(true, Ordering::Release);
        navigation.begin("https://next.test/").unwrap();
        action("replaced".into(), "stale".into());
        active.store(false, Ordering::Release);
        action("retired".into(), "stale".into());
        assert!(received.lock().unwrap().is_empty());
    }
}
