mod log;
mod popover_close;
mod sidebar_edge;
mod sidebar_resize;
mod swipe;
pub use log::redirect_stderr;

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::ptr::null_mut;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use objc2::rc::Retained;
use objc2::runtime::{NSObject, ProtocolObject};
use objc2::{define_class, msg_send, ClassType, MainThreadOnly};
use objc2_foundation::{
    ns_string, MainThreadMarker, NSArray, NSBundle, NSObjectProtocol, NSProcessInfo, NSString,
    NSURL,
};
use objc2_web_kit::{
    WKFrameInfo, WKMediaCaptureType, WKOpenPanelParameters, WKPermissionDecision, WKSecurityOrigin,
    WKUIDelegate, WKWebView,
};
use tauri::{Manager as _, WebviewWindow};

use zephium_app::{
    ChromePresentation, ChromePresentationCallback, ChromePresentationDispatch, PresentationChrome,
    SharedChrome,
};
use zephium_core::geometry::Size;
use zephium_core::ports::chrome::{Chrome, ChromeFrame};
use zephium_engine::MainThreadDispatch;

static CHROME_GENERATION: AtomicU64 = AtomicU64::new(0);
static NEXT_CHROME_GENERATION: AtomicU64 = AtomicU64::new(1);
static NEXT_PRIVILEGED_DELEGATE_GENERATION: AtomicU64 = AtomicU64::new(1);
static CHROME_ORIGIN: Mutex<ChromeOrigin> = Mutex::new(ChromeOrigin::empty());
/// Main chrome, the launcher, and one toolbar per mini window.
const MAX_PRIVILEGED_UI_DELEGATES: usize = 2 + zephium_app::MAX_MINI_WINDOWS;

struct ChromeViewState {
    generation: u64,
    webview: Retained<WKWebView>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct ChromeOrigin {
    generation: u64,
    x: f64,
    y: f64,
}

impl ChromeOrigin {
    const fn empty() -> Self {
        Self {
            generation: 0,
            x: 0.0,
            y: 0.0,
        }
    }

    fn install(&mut self, generation: u64) {
        self.generation = generation;
        self.x = 0.0;
        self.y = 0.0;
    }

    fn publish_if_current(
        &mut self,
        published_generation: u64,
        adapter_generation: u64,
        x: f64,
        y: f64,
    ) -> bool {
        if adapter_generation == 0
            || published_generation != adapter_generation
            || self.generation != adapter_generation
        {
            return false;
        }
        self.x = x;
        self.y = y;
        true
    }

    fn clear_if_current(&mut self, generation: u64) {
        if self.generation == generation {
            *self = Self::empty();
        }
    }

    fn translate(self, x: f64, y: f64) -> (f64, f64) {
        (x + self.x, y + self.y)
    }
}

struct PrivilegedDelegateState {
    label: String,
    generation: u64,
    _delegate: Retained<PrivilegedUIDelegate>,
}

thread_local! {
    // Objective-C UI objects stay owned and dropped on the main thread. The
    // published generation lets queued cross-thread layout work reject a
    // destroyed or replaced view without ever transporting a raw pointer.
    static CHROME_VIEW: RefCell<Option<ChromeViewState>> = const { RefCell::new(None) };

    // WKWebView's UIDelegate property is weak. Retain one deny-only delegate
    // for each exact privileged-view generation and release it after that
    // window is destroyed. The label/generation pair prevents a late destroy
    // event from releasing a replacement view's delegate.
    static PRIVILEGED_UI_DELEGATES: RefCell<Vec<PrivilegedDelegateState>> = const { RefCell::new(Vec::new()) };
}

/// Reject an unsupported system WebKit before Tauri creates any privileged or
/// content WKWebView, and report an outdated one as an update advisory.
///
/// Safari's marketing version alone is not sufficient evidence: the Safari
/// bundle and the WebKit framework loaded for `WKWebView` should report the
/// same canonical build. On Sonoma and Sequoia that binds Apple's Safari
/// security release to the embedder; Tahoe's WebKit comes from the OS update.
pub fn enforce_runtime_security_floor(
) -> Result<zephium_core::runtime_security::RuntimeSecurityAdvisories, String> {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs());

    let reported_os = NSProcessInfo::processInfo().operatingSystemVersion();
    let major = u32::try_from(reported_os.majorVersion)
        .map_err(|_| "NSProcessInfo reported an invalid macOS major version".to_string())?;
    let minor = u32::try_from(reported_os.minorVersion)
        .map_err(|_| "NSProcessInfo reported an invalid macOS minor version".to_string())?;
    let patch = u32::try_from(reported_os.patchVersion)
        .map_err(|_| "NSProcessInfo reported an invalid macOS patch version".to_string())?;
    let operating_system = format!("{major}.{minor}.{patch}");

    // Safari is a protected system application at this canonical path on all
    // admitted macOS lines. Do not resolve an arbitrary third-party bundle
    // with the same identifier from Launch Services.
    let safari = NSBundle::bundleWithPath(ns_string!("/Applications/Safari.app"))
        .ok_or_else(|| "cannot open the system Safari bundle".to_string())?;
    require_bundle_identifier(&safari, "com.apple.Safari", "Safari")?;
    let safari_version = bundle_string(&safari, ns_string!("CFBundleShortVersionString"))?;
    let safari_build = bundle_string(&safari, ns_string!("CFBundleVersion"))?;

    // `bundleForClass` identifies the framework actually supplying WKWebView,
    // unlike locating a possibly unloaded bundle by identifier.
    // SAFETY: `WKWebView::class()` is a live Objective-C class from the linked
    // WebKit framework, exactly as required by `bundleForClass:`.
    let webkit = unsafe { NSBundle::bundleForClass(WKWebView::class()) };
    require_bundle_identifier(&webkit, "com.apple.WebKit", "WKWebView")?;
    let webkit_build = bundle_string(&webkit, ns_string!("CFBundleVersion"))?;

    zephium_core::macos::assess_runtime(
        &operating_system,
        &safari_version,
        &safari_build,
        &webkit_build,
        now,
    )
    .map_err(|error| {
        format!(
            "Zephium needs macOS Sonoma 14 or later with Safari 26 or later. This Mac has macOS {operating_system} with Safari {safari_version}.\n\nOpen System Settings > General > Software Update, install the available updates, then open Zephium again.\n\nDetails: {error}"
        )
    })
}

/// The WebKit that draws pages, and the Safari it ships with.
pub fn webkit_version() -> Option<String> {
    // SAFETY: `WKWebView::class()` is a live Objective-C class from the linked
    // WebKit framework, exactly as required by `bundleForClass:`.
    let webkit = unsafe { NSBundle::bundleForClass(WKWebView::class()) };
    let build = bundle_string(&webkit, ns_string!("CFBundleVersion")).ok()?;
    let safari = NSBundle::bundleWithPath(ns_string!("/Applications/Safari.app"))
        .and_then(|bundle| bundle_string(&bundle, ns_string!("CFBundleShortVersionString")).ok());
    Some(match safari {
        Some(version) => format!("WebKit {build} (Safari {version})"),
        None => format!("WebKit {build}"),
    })
}

fn require_bundle_identifier(
    bundle: &NSBundle,
    expected: &str,
    description: &str,
) -> Result<(), String> {
    let identifier = bundle
        .bundleIdentifier()
        .ok_or_else(|| format!("{description} bundle has no identifier"))?;
    if identifier.to_string() != expected {
        return Err(format!(
            "{description} bundle has unexpected identifier {identifier:?}"
        ));
    }
    Ok(())
}

fn bundle_string(bundle: &NSBundle, key: &NSString) -> Result<String, String> {
    let info = bundle
        .infoDictionary()
        .ok_or_else(|| "bundle has no information dictionary".to_string())?;
    let value = info
        .objectForKey(key)
        .ok_or_else(|| format!("bundle information dictionary has no {key}"))?;
    let value = value
        .downcast::<NSString>()
        .map_err(|_| format!("bundle information dictionary {key} is not a string"))?;
    Ok(value.to_string())
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "ZephiumPrivilegedUIDelegate"]
    #[ivars = ()]
    struct PrivilegedUIDelegate;

    unsafe impl NSObjectProtocol for PrivilegedUIDelegate {}

    unsafe impl WKUIDelegate for PrivilegedUIDelegate {
        #[unsafe(method(webView:requestMediaCapturePermissionForOrigin:initiatedByFrame:type:decisionHandler:))]
        fn deny_media_capture(
            &self,
            _webview: &WKWebView,
            _origin: &WKSecurityOrigin,
            _frame: &WKFrameInfo,
            _capture_type: WKMediaCaptureType,
            decision_handler: &block2::DynBlock<dyn Fn(WKPermissionDecision)>,
        ) {
            decision_handler.call((WKPermissionDecision::Deny,));
        }

        #[unsafe(method(webView:requestDeviceOrientationAndMotionPermissionForOrigin:initiatedByFrame:decisionHandler:))]
        fn deny_device_motion(
            &self,
            _webview: &WKWebView,
            _origin: &WKSecurityOrigin,
            _frame: &WKFrameInfo,
            decision_handler: &block2::DynBlock<dyn Fn(WKPermissionDecision)>,
        ) {
            decision_handler.call((WKPermissionDecision::Deny,));
        }

        #[unsafe(method(webView:runOpenPanelWithParameters:initiatedByFrame:completionHandler:))]
        fn deny_file_chooser(
            &self,
            _webview: &WKWebView,
            _parameters: &WKOpenPanelParameters,
            _frame: &WKFrameInfo,
            completion_handler: &block2::DynBlock<dyn Fn(*mut NSArray<NSURL>)>,
        ) {
            completion_handler.call((null_mut(),));
        }
    }
);

impl PrivilegedUIDelegate {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(());
        unsafe { msg_send![super(this), init] }
    }
}

/// Pointer coords arrive chrome-relative; the shell expects window coords.
/// Here the chrome webview sits at the sidebar rect (Windows/Linux keep it
/// full-window, where this is the identity).
pub fn to_window(x: f64, y: f64) -> (f64, f64) {
    CHROME_ORIGIN
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .translate(x, y)
}

pub fn init(window: &WebviewWindow) -> bool {
    crate::material::install(window, false);
    super::window_controls::install(window);
    if !harden_privileged(window) {
        return false;
    }
    let installed = Arc::new(AtomicU64::new(0));
    let completed = installed.clone();
    let scheduled = window.with_webview(move |webview| {
        if MainThreadMarker::new().is_none() {
            return;
        }
        let generation = NEXT_CHROME_GENERATION.fetch_add(1, Ordering::AcqRel);
        if generation == 0 {
            // An epoch wrap would make stale work indistinguishable from new
            // work. It is unreachable in practice, but fail closed anyway.
            return;
        }
        // SAFETY: Tauri supplied a live WKWebView pointer for the duration of
        // this main-thread callback. Retaining it makes the lifetime explicit;
        // it is later released on this same thread by `clear_chrome_view`.
        let Some(webview) = (unsafe { Retained::retain(webview.inner().cast::<WKWebView>()) })
        else {
            return;
        };
        CHROME_VIEW.with(|slot| {
            *slot.borrow_mut() = Some(ChromeViewState {
                generation,
                webview,
            });
        });
        CHROME_GENERATION.store(generation, Ordering::Release);
        CHROME_ORIGIN
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .install(generation);
        completed.store(generation, Ordering::Release);
    });
    if scheduled.is_err() {
        return false;
    }
    let generation = installed.load(Ordering::Acquire);
    if generation == 0 {
        return false;
    }
    window.on_window_event(move |event| {
        if matches!(event, tauri::WindowEvent::Destroyed) {
            clear_chrome_view(generation);
        }
    });
    true
}

/// Hides or shows the chrome WebView while its window stays on screen, so the
/// window shows only its material, never a document that is still loading.
pub fn set_chrome_hidden(window: &WebviewWindow, hidden: bool) -> bool {
    window
        .with_webview(move |webview| {
            // SAFETY: Tauri supplies a live WKWebView pointer for the duration
            // of this main-thread callback.
            let webkit: &WKWebView = unsafe { &*webview.inner().cast() };
            webkit.setHidden(hidden);
        })
        .is_ok()
}

/// Moves the chrome WebView to a new content process with an empty history.
/// What a document left in its process (decoded images, graphics buffers,
/// collected-but-unreturned heap) goes with the old one.
pub fn restart_content_process(window: &WebviewWindow) {
    let app = window.app_handle().clone();
    let _ = window.with_webview(move |webview| {
        // SAFETY: Tauri supplies a live WKWebView pointer for the duration
        // of this main-thread callback.
        let webkit: &WKWebView = unsafe { &*webview.inner().cast() };
        // SAFETY: NSObject's `respondsToSelector:` takes a selector and
        // returns BOOL.
        let restarts: bool = unsafe {
            msg_send![
                webkit,
                respondsToSelector: objc2::sel!(_killWebContentProcessAndResetState)
            ]
        };
        if restarts {
            // Only a restart that happens may stand in for a crash.
            crate::renderer_recovery::expect_restart(&app);
            // SAFETY: checked above; WebKit declares it with no arguments
            // and no result.
            let _: () = unsafe { msg_send![webkit, _killWebContentProcessAndResetState] };
        }
    });
}

/// Pins a mini window's toolbar WebView to the top `height` points of its
/// window, so it never overlaps the page stage below it (the cursor-fight
/// rule). AppKit keeps it there as the window resizes.
pub fn fit_toolbar(window: &WebviewWindow, height: f64) -> bool {
    let (send, receive) = std::sync::mpsc::sync_channel(1);
    let scheduled = window.with_webview(move |webview| {
        use objc2_app_kit::NSAutoresizingMaskOptions as Mask;
        use objc2_foundation::{NSPoint, NSRect, NSSize};
        // SAFETY: Tauri supplies a live WKWebView pointer for the duration
        // of this main-thread callback.
        let webkit: &WKWebView = unsafe { &*webview.inner().cast() };
        let Some(superview) = (unsafe { webkit.superview() }) else {
            let _ = send.send(false);
            return;
        };
        let bounds = superview.bounds();
        let frame = NSRect::new(
            NSPoint::new(0.0, (bounds.size.height - height).max(0.0)),
            NSSize::new(bounds.size.width, height.min(bounds.size.height)),
        );
        webkit.setTranslatesAutoresizingMaskIntoConstraints(true);
        webkit.setAutoresizingMask(Mask::ViewWidthSizable | Mask::ViewMinYMargin);
        webkit.setFrame(frame);
        let _ = send.send(true);
    });
    scheduled.is_ok() && receive.try_recv().unwrap_or(false)
}

/// The size of any window's content area in points, read from AppKit rather
/// than from a WebView that may have been resized inside it.
pub fn window_content_size(window: &WebviewWindow) -> Option<zephium_core::geometry::Size> {
    MainThreadMarker::new()?;
    let pointer = window.ns_window().ok()?;
    if pointer.is_null() {
        return None;
    }
    // SAFETY: Tauri returns the live NSWindow it owns; this runs on the main
    // thread and only reads its content view's bounds.
    let ns_window: &objc2_app_kit::NSWindow = unsafe { &*pointer.cast() };
    let bounds = ns_window.contentView()?.bounds();
    Some(zephium_core::geometry::Size::new(
        bounds.size.width,
        bounds.size.height,
    ))
}

pub fn harden_privileged(window: &WebviewWindow) -> bool {
    let installed = Arc::new(AtomicU64::new(0));
    let completed = installed.clone();
    let label = window.label().to_owned();
    let installed_label = label.clone();
    let scheduled = window.with_webview(move |webview| {
        let webkit: &objc2_web_kit::WKWebView = unsafe { &*webview.inner().cast() };
        let configuration = unsafe { webkit.configuration() };
        let data_store = unsafe { configuration.websiteDataStore() };
        if unsafe { data_store.isPersistent() } {
            crate::write_diagnostic(format_args!(
                "security: privileged WKWebView data store is persistent"
            ));
            return;
        }
        // Never depend on feature/default interactions for release inspector
        // exposure. Debug builds intentionally retain the developer workflow.
        unsafe {
            webkit.setInspectable(cfg!(debug_assertions));
            // Native force-click/long-press link previews bypass browser
            // chrome's origin-labelled popup policy.
            webkit.setAllowsLinkPreview(false);
        }
        let Some(mtm) = MainThreadMarker::new() else {
            return;
        };
        let can_install = PRIVILEGED_UI_DELEGATES.with(|delegates| {
            let delegates = delegates.borrow();
            delegates.len() < MAX_PRIVILEGED_UI_DELEGATES
                && !delegates.iter().any(|state| state.label == installed_label)
        });
        if !can_install {
            crate::write_diagnostic(format_args!(
                "security: privileged WKWebView delegate registry rejected label {installed_label}"
            ));
            return;
        }
        let generation = NEXT_PRIVILEGED_DELEGATE_GENERATION.fetch_add(1, Ordering::AcqRel);
        if generation == 0 {
            return;
        }
        let delegate = PrivilegedUIDelegate::new(mtm);
        unsafe {
            webkit.setUIDelegate(Some(ProtocolObject::from_ref(&*delegate)));
        }
        PRIVILEGED_UI_DELEGATES.with(|delegates| {
            delegates.borrow_mut().push(PrivilegedDelegateState {
                label: installed_label,
                generation,
                _delegate: delegate,
            });
        });
        completed.store(generation, Ordering::Release);
    });
    if scheduled.is_err() {
        return false;
    }
    let generation = installed.load(Ordering::Acquire);
    if generation == 0 {
        return false;
    }
    window.on_window_event(move |event| {
        if matches!(event, tauri::WindowEvent::Destroyed) {
            clear_privileged_delegate(&label, generation);
        }
    });
    true
}

fn clear_privileged_delegate(label: &str, generation: u64) {
    if MainThreadMarker::new().is_none() || generation == 0 {
        return;
    }
    PRIVILEGED_UI_DELEGATES.with(|delegates| {
        delegates
            .borrow_mut()
            .retain(|state| state.label != label || state.generation != generation);
    });
}

pub fn make_chrome(window: &WebviewWindow, dispatch: MainThreadDispatch) -> SharedChrome {
    Arc::new(ChromeAdapter {
        window: window.clone(),
        dispatch,
        generation: CHROME_GENERATION.load(Ordering::Acquire),
        layout: Arc::new(Mutex::new(ChromeLayoutState::default())),
    })
}

struct ChromeAdapter {
    window: WebviewWindow,
    dispatch: MainThreadDispatch,
    generation: u64,
    layout: Arc<Mutex<ChromeLayoutState>>,
}

#[derive(Default)]
struct ChromeLayoutState {
    pending: Option<ChromeFrame>,
    applied: Option<ChromeFrame>,
    scheduled: bool,
}

impl Chrome for ChromeAdapter {
    fn position(&self, frame: ChromeFrame) -> bool {
        let generation = self.generation;
        if generation == 0 || CHROME_GENERATION.load(Ordering::Acquire) != generation {
            return false;
        }
        let published = CHROME_GENERATION.load(Ordering::Acquire);
        if !CHROME_ORIGIN
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .publish_if_current(published, generation, frame.rect.x, frame.rect.y)
        {
            return false;
        }
        let schedule = {
            let mut layout = self
                .layout
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if layout.pending == Some(frame)
                || (layout.pending.is_none() && layout.applied == Some(frame))
            {
                return true;
            }
            layout.pending = Some(frame);
            if layout.scheduled {
                false
            } else {
                layout.scheduled = true;
                true
            }
        };
        if schedule
            && !dispatch_chrome_layout(self.dispatch.clone(), generation, self.layout.clone())
        {
            let mut layout = self
                .layout
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            layout.pending = None;
            layout.scheduled = false;
            crate::write_diagnostic(format_args!(
                "layout: macOS chrome frame was rejected by the main event loop"
            ));
            return false;
        }
        true
    }
}

impl PresentationChrome for ChromeAdapter {
    fn restore_browser_chrome(
        &self,
        revision: u64,
        items: zephium_ipc::ItemsState,
        done: ChromePresentationCallback,
    ) -> ChromePresentationDispatch {
        crate::restore_browser_chrome(&self.window, revision, items, done)
    }

    fn apply_tab_for_presentation(
        &self,
        presentation: ChromePresentation,
        done: ChromePresentationCallback,
    ) -> ChromePresentationDispatch {
        crate::apply_chrome_presentation(&self.window, presentation, done)
    }

    fn apply_mini_presentation(
        &self,
        window: u64,
        presentation: ChromePresentation,
        done: ChromePresentationCallback,
    ) -> ChromePresentationDispatch {
        crate::mini::apply_presentation(self.window.app_handle(), window, presentation, done)
    }
}

fn dispatch_chrome_layout(
    dispatch: MainThreadDispatch,
    generation: u64,
    layout: Arc<Mutex<ChromeLayoutState>>,
) -> bool {
    let next_dispatch = dispatch.clone();
    dispatch(Box::new(move || {
        let frame = layout
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .pending
            .take();
        if let Some(frame) = frame {
            if let Some(held) =
                with_chrome_view(generation, |webview| set_chrome_frame(webview, frame))
            {
                layout
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .applied = Some(frame);
                if held {
                    settle_held_chrome(generation, layout.clone(), frame);
                }
            }
        }

        let reschedule = {
            let mut state = layout
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if state.pending.is_some() {
                true
            } else {
                state.scheduled = false;
                false
            }
        };
        if reschedule && !dispatch_chrome_layout(next_dispatch, generation, layout.clone()) {
            let mut state = layout
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            state.pending = None;
            state.scheduled = false;
            crate::write_diagnostic(format_args!(
                "layout: coalesced macOS chrome frame was rejected by the main event loop"
            ));
        }
    }))
}

impl Drop for ChromeAdapter {
    fn drop(&mut self) {
        let generation = self.generation;
        if generation == 0 {
            return;
        }
        let _ = (self.dispatch)(Box::new(move || clear_chrome_view(generation)));
    }
}

fn with_chrome_view<T>(generation: u64, f: impl FnOnce(&WKWebView) -> T) -> Option<T> {
    MainThreadMarker::new()?;
    if generation == 0 || CHROME_GENERATION.load(Ordering::Acquire) != generation {
        return None;
    }
    let webview = CHROME_VIEW.with(|slot| {
        let state = slot.try_borrow().ok()?;
        let state = state.as_ref()?;
        if state.generation != generation {
            return None;
        }
        Some(state.webview.clone())
    })?;

    // Never hold the RefCell borrow while entering AppKit or caller code:
    // either may synchronously re-enter window teardown/layout. The local
    // retain keeps the exact generation alive without fabricating a borrow.
    if CHROME_GENERATION.load(Ordering::Acquire) != generation || webview.window().is_none() {
        return None;
    }
    let result = f(&webview);

    // Native work may have synchronously destroyed or replaced the view.
    // Results such as content geometry are valid only for the still-published
    // exact generation and an attached surface.
    if CHROME_GENERATION.load(Ordering::Acquire) != generation || webview.window().is_none() {
        return None;
    }
    let still_published = CHROME_VIEW.with(|slot| {
        slot.try_borrow()
            .ok()
            .and_then(|state| state.as_ref().map(|state| state.generation))
            .is_some_and(|published| published == generation)
    });
    still_published.then_some(result)
}

pub fn publish_sidebar_resize_revision(revision: u64) -> bool {
    sidebar_resize::publish_revision(revision)
}

/// How much lower than configured the window controls are put on this
/// macOS, so they line up with the sidebar's head on every release.
pub fn window_controls_lift() -> f64 {
    super::window_controls::inset_lift()
}

thread_local! {
    /// The windows whose sidebar is hidden. Their controls show only with
    /// the sidebar's card.
    static HIDDEN_SIDEBARS: RefCell<HashSet<String>> = RefCell::new(HashSet::new());
}

/// The sidebar is hidden or back: its left edge is watched while it is away,
/// and the window controls go with it.
pub fn sidebar_hidden(window: &WebviewWindow, hidden: bool) {
    let owner = window.clone();
    let _ = window.run_on_main_thread(move || {
        HIDDEN_SIDEBARS.with(|windows| {
            let mut windows = windows.borrow_mut();
            if hidden {
                windows.insert(owner.label().to_owned());
            } else {
                windows.remove(owner.label());
            }
        });
        sidebar_edge::watch(&owner, hidden);
        popover_close::watch(&owner, hidden);
        super::window_controls::set_in_card(&owner, false);
        super::window_controls::set_tucked(&owner, hidden);
    });
}

/// The hidden sidebar's card shows its window controls, or has begun to
/// leave and takes them at once. A sidebar in view keeps its own.
pub fn sidebar_card_lights(window: &WebviewWindow, shown: bool) {
    let owner = window.clone();
    let _ = window.run_on_main_thread(move || {
        if HIDDEN_SIDEBARS.with(|windows| windows.borrow().contains(owner.label())) {
            super::window_controls::set_tucked(&owner, !shown);
            if shown {
                super::window_controls::set_in_card(&owner, true);
            }
        }
    });
}

/// Native has a new column width; a guide left at another edge goes off.
pub fn sidebar_column_width(window: &WebviewWindow, width: f64) {
    let owner = window.clone();
    let _ = window.run_on_main_thread(move || {
        sidebar_resize::column_width(width);
        sidebar_edge::column_width(&owner, width);
    });
}

pub async fn configure_sidebar_resize(
    window: &WebviewWindow,
    width: f64,
    enabled: bool,
    revision: u64,
    shell: zephium_app::Handle,
) -> bool {
    // An older revision may still switch the guide off; only turning it on
    // has to be current.
    if !sidebar_resize::publish_revision(revision) && enabled {
        return false;
    }
    let generation = CHROME_GENERATION.load(Ordering::Acquire);
    let sender = window.clone();
    let (send, receive) = tokio::sync::oneshot::channel();
    let scheduled = window.run_on_main_thread(move || {
        let installed = with_chrome_view(generation, |view| {
            // SAFETY: the published chrome retains this exact main-thread WK view.
            let Some(view) =
                (unsafe { Retained::retain(view as *const WKWebView as *mut WKWebView) })
            else {
                return false;
            };
            let commit = std::rc::Rc::new(move |resize, revision| {
                if CHROME_GENERATION.load(Ordering::Acquire) != generation
                    || !sidebar_resize::publish_revision(revision)
                {
                    return false;
                }
                let (width, travel, event, active) = match resize {
                    sidebar_resize::Resize::CardProgress { width, active } => {
                        (width, false, "zephium:sidebar-resize-progress", Some(active))
                    }
                    sidebar_resize::Resize::ColumnProgress { width, active } => {
                        (width, false, "zephium:sidebar-width-following", Some(active))
                    }
                    sidebar_resize::Resize::Land { width, travel } => {
                        (width, travel, "zephium:sidebar-width-selected", None)
                    }
                    sidebar_resize::Resize::Hide { width } => {
                        return crate::try_emit_to_privileged(
                            sender.app_handle(),
                            crate::MAIN_LABEL,
                            "zephium:sidebar-hide-selected",
                            &serde_json::json!({"width": width, "revision": revision}),
                        );
                    }
                };
                let admitted = shell.dispatch(zephium_app::Command::SetSidebarWidth(width, travel));
                if admitted || active == Some(false) {
                    crate::try_emit_to_privileged(
                        sender.app_handle(),
                        crate::MAIN_LABEL,
                        event,
                        &serde_json::json!({"width": width, "revision": revision, "active": active}),
                    )
                } else {
                    false
                }
            });
            sidebar_resize::configure(&view, generation, width, enabled, revision, commit)
        })
        .unwrap_or(false);
        let _ = send.send(installed);
    });
    if scheduled.is_err() {
        return false;
    }
    receive.await.unwrap_or(false)
}

/// Reads sideways swipes over the sidebar column's `region` (chrome points,
/// from its top-left) from the trackpad itself, or stops when it is `None`.
/// Resolves whether that native stream is live.
pub async fn configure_swipe(window: &WebviewWindow, region: Option<[f64; 4]>) -> bool {
    let generation = CHROME_GENERATION.load(Ordering::Acquire);
    let (send, receive) = tokio::sync::oneshot::channel();
    let scheduled = window.run_on_main_thread(move || {
        let live = with_chrome_view(generation, |view| {
            // SAFETY: the published chrome retains this exact main-thread WK view.
            let Some(view) =
                (unsafe { Retained::retain(view as *const WKWebView as *mut WKWebView) })
            else {
                return false;
            };
            let region = region.map(|[x, y, width, height]| swipe::Region {
                x,
                y,
                width,
                height,
            });
            swipe::configure(&view, generation, region)
        })
        .unwrap_or(false);
        let _ = send.send(live);
    });
    scheduled.is_ok() && receive.await.unwrap_or(false)
}

fn clear_chrome_view(generation: u64) {
    if MainThreadMarker::new().is_none()
        || generation == 0
        || CHROME_GENERATION.load(Ordering::Acquire) != generation
    {
        return;
    }
    CHROME_VIEW.with(|slot| {
        let matches = slot
            .borrow()
            .as_ref()
            .is_some_and(|state| state.generation == generation);
        if matches {
            // Unpublish first so work queued concurrently cannot enter with a
            // generation whose owning retain is about to be released.
            if CHROME_GENERATION
                .compare_exchange(generation, 0, Ordering::AcqRel, Ordering::Acquire)
                .is_ok()
            {
                CHROME_ORIGIN
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .clear_if_current(generation);
                slot.borrow_mut().take();
                sidebar_resize::dispose(Some(generation));
                swipe::dispose(Some(generation));
            }
        }
    });
}

// inner_size() reflects the shrunk chrome webview, so the window's real
// content area is read from the webview's superview instead.
pub fn content_size(_window: &WebviewWindow) -> Option<Size> {
    let generation = CHROME_GENERATION.load(Ordering::Acquire);
    with_chrome_view(generation, |webview| {
        let superview = unsafe { webview.superview() }?;
        let bounds = superview.bounds();
        Some(Size::new(bounds.size.width, bounds.size.height))
    })?
}

/// How long a narrowing chrome keeps its width: the content's slide
/// (--motion-page), and a frame of margin so the slide has visibly ended.
const CHROME_HOLD: std::time::Duration = std::time::Duration::from_millis(420);

/// Narrows a chrome that `set_chrome_frame` held wide for a journey, once the
/// journey is over — unless a newer frame has been applied in the meantime,
/// which is then the one that stands.
fn settle_held_chrome(generation: u64, layout: Arc<Mutex<ChromeLayoutState>>, frame: ChromeFrame) {
    let Ok(when) = dispatch2::DispatchTime::try_from(CHROME_HOLD) else {
        return;
    };
    let _ = dispatch2::DispatchQueue::main().after(when, move || {
        let current = {
            let state = layout
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            state.pending.is_none() && state.applied == Some(frame)
        };
        if current {
            let settled = ChromeFrame {
                travel: false,
                ..frame
            };
            let _ = with_chrome_view(generation, |webview| set_chrome_frame(webview, settled));
        }
    });
}

/// Applies `frame`, and reports whether it held the chrome at its current
/// width because the frame narrows it on a journey.
fn set_chrome_frame(view: &WKWebView, frame: ChromeFrame) -> bool {
    use objc2_app_kit::NSAutoresizingMaskOptions as Mask;
    use objc2_foundation::{NSPoint, NSRect, NSSize};

    let Some(sv) = (unsafe { view.superview() }) else {
        return false;
    };
    let h = sv.bounds().size.height;
    let r = frame.rect;
    // Height follows the window; width either follows (fill) or stays fixed
    // and pinned left. AppKit applies this in the window's own layout pass.
    let mask = if frame.fill_width {
        Mask::ViewWidthSizable | Mask::ViewHeightSizable
    } else {
        Mask::ViewMaxXMargin | Mask::ViewHeightSizable
    };
    let current = view.frame();
    // Narrowing on a journey keeps the old width: the page slides over what
    // the chrome draws there, and cutting it away first shows a cropped frame.
    let hold = frame.travel
        && !frame.fill_width
        && current.origin.x == r.x
        && current.size.width > r.width;
    let width = if hold { current.size.width } else { r.width };
    let f = NSRect::new(
        NSPoint::new(r.x, h - r.y - r.height),
        NSSize::new(width, r.height),
    );
    view.setTranslatesAutoresizingMaskIntoConstraints(true);
    view.setAutoresizingMask(mask);
    if current.origin.x != f.origin.x
        || current.origin.y != f.origin.y
        || current.size.width != f.size.width
        || current.size.height != f.size.height
    {
        view.setFrame(f);
    }
    sidebar_resize::refresh();
    hold
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chrome_layout_mailbox_applies_one_latest_frame_per_main_loop_turn() {
        type Task = Box<dyn FnOnce() + Send + 'static>;
        let tasks = Arc::new(Mutex::new(Vec::<Task>::new()));
        let queued = tasks.clone();
        let dispatch: MainThreadDispatch = Arc::new(move |task| {
            queued
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .push(task);
            true
        });
        let frame = ChromeFrame {
            rect: zephium_core::geometry::Rect::new(8.0, 8.0, 240.0, 700.0),
            fill_width: false,
            travel: false,
        };
        let layout = Arc::new(Mutex::new(ChromeLayoutState {
            pending: Some(frame),
            applied: None,
            scheduled: true,
        }));

        assert!(dispatch_chrome_layout(dispatch, 0, layout.clone()));
        let task = tasks
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .pop()
            .unwrap();
        task();

        let layout = layout
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        // Generation zero has no live chrome view. A failed native lookup
        // must not poison duplicate suppression with a frame never applied.
        assert_eq!(layout.applied, None);
        assert!(layout.pending.is_none());
        assert!(!layout.scheduled);
    }

    #[test]
    fn privileged_ui_delegate_class_registers() {
        let _ = <PrivilegedUIDelegate as objc2::ClassType>::class();
    }

    #[test]
    fn chrome_origin_rejects_stale_generations_and_publishes_coordinates_as_a_pair() {
        let mut origin = ChromeOrigin::empty();
        origin.install(7);
        assert!(origin.publish_if_current(7, 7, 11.0, 29.0));
        assert_eq!(origin.translate(2.0, 3.0), (13.0, 32.0));

        assert!(!origin.publish_if_current(8, 7, 101.0, 202.0));
        assert!(!origin.publish_if_current(7, 6, 303.0, 404.0));
        assert_eq!(origin.translate(2.0, 3.0), (13.0, 32.0));
        origin.clear_if_current(6);
        assert_eq!(origin.generation, 7);
        origin.clear_if_current(7);
        assert_eq!(origin, ChromeOrigin::empty());
    }

    #[test]
    #[ignore = "requires a release-qualified system Safari/WebKit pair; the explicit native security probe owns this environment-dependent gate"]
    fn system_safari_matches_the_framework_owning_wkwebview() {
        let safari = NSBundle::bundleWithPath(ns_string!("/Applications/Safari.app"))
            .expect("system Safari bundle");
        require_bundle_identifier(&safari, "com.apple.Safari", "Safari").unwrap();
        let safari_build = bundle_string(&safari, ns_string!("CFBundleVersion")).unwrap();

        // SAFETY: `WKWebView::class()` is a live linked Objective-C class.
        let webkit = unsafe { NSBundle::bundleForClass(WKWebView::class()) };
        require_bundle_identifier(&webkit, "com.apple.WebKit", "WKWebView").unwrap();
        let webkit_build = bundle_string(&webkit, ns_string!("CFBundleVersion")).unwrap();

        assert_eq!(safari_build, webkit_build);
    }
}

pub(crate) type KeyTable =
    Arc<std::sync::RwLock<Vec<(zephium_core::accelerator::Accelerator, &'static str)>>>;
#[derive(Default)]
struct KeyMonitorWindows {
    labels_by_window: HashMap<usize, String>,
    registrations: HashMap<String, KeyMonitorWindow>,
}

impl KeyMonitorWindows {
    fn insert(&mut self, native_window: usize, label: String, registration: KeyMonitorWindow) {
        self.labels_by_window.insert(native_window, label.clone());
        self.registrations.insert(label, registration);
    }

    fn remove_label(&mut self, label: &str) {
        self.registrations.remove(label);
        self.labels_by_window
            .retain(|_, registered| registered != label);
    }

    fn label_for_window(&self, native_window: usize) -> Option<&str> {
        self.labels_by_window
            .get(&native_window)
            .map(String::as_str)
    }
}

#[cfg(test)]
mod key_monitor_windows_tests {
    use super::{KeyMonitorWindow, KeyMonitorWindows};
    use std::sync::{Arc, RwLock};

    #[test]
    fn destroyed_window_registration_is_removed_by_label() {
        let mut windows = KeyMonitorWindows::default();
        windows.insert(
            42,
            "browser-42".into(),
            KeyMonitorWindow {
                table: Arc::new(RwLock::new(Vec::new())),
                on: Box::new(|_| {}),
            },
        );

        windows.remove_label("browser-42");

        assert_eq!(windows.label_for_window(42), None);
        assert!(!windows.registrations.contains_key("browser-42"));
    }
}

thread_local! {
    static KEY_MONITOR: RefCell<Option<Retained<objc2::runtime::AnyObject>>> =
        const { RefCell::new(None) };
    static KEY_WINDOWS: RefCell<Option<Rc<RefCell<KeyMonitorWindows>>>> =
        const { RefCell::new(None) };
}

struct KeyMonitorWindow {
    table: KeyTable,
    on: Box<dyn Fn(&str)>,
}

/// Keyboard-only commands (Select Tab 1-9) have no menu item to carry their
/// key equivalent, and Next/Previous Tab must not reach the page (a page
/// keystroke hides the pointer), so a local monitor matches them before the
/// focused web view sees the keystroke, and extensions' commands after them.
/// Every registered browser window shares one local app key monitor; the
/// launcher panel keeps its own shortcuts.
pub(crate) fn install_key_monitor(
    window: &WebviewWindow,
    table: KeyTable,
    on: impl Fn(&str) + 'static,
) {
    use block2::RcBlock;
    use objc2_app_kit::{NSEvent, NSEventMask, NSEventModifierFlags};
    use std::ptr::NonNull;

    let Ok(native_window) = window.ns_window() else {
        return;
    };
    let native_window = native_window as usize;
    let label = window.label().to_owned();
    let windows = KEY_WINDOWS.with(|slot| {
        let mut slot = slot.borrow_mut();
        let windows =
            slot.get_or_insert_with(|| Rc::new(RefCell::new(KeyMonitorWindows::default())));
        let mut registrations = windows.borrow_mut();
        registrations.insert(
            native_window,
            label,
            KeyMonitorWindow {
                table,
                on: Box::new(on),
            },
        );
        windows.clone()
    });
    let should_install = KEY_MONITOR.with(|slot| slot.borrow().is_none());
    if !should_install {
        return;
    }
    let handler_windows = windows.clone();
    let handler = RcBlock::new(move |event: NonNull<NSEvent>| -> *mut NSEvent {
        // SAFETY: AppKit passes a live event for the duration of the block.
        let event_ref = unsafe { event.as_ref() };
        let Some(mtm) = MainThreadMarker::new() else {
            return event.as_ptr();
        };
        let Some(native_window) = event_ref.window(mtm) else {
            return event.as_ptr();
        };
        let native_window = Retained::as_ptr(&native_window) as usize;
        let windows = handler_windows.borrow();
        let Some(label) = windows.label_for_window(native_window) else {
            return event.as_ptr();
        };
        let Some(target) = windows.registrations.get(label) else {
            return event.as_ptr();
        };
        let flags = event_ref.modifierFlags();
        let character = event_ref
            .charactersByApplyingModifiers(NSEventModifierFlags::empty())
            .map(|text| text.to_string().to_lowercase());
        let key_code = event_ref.keyCode();
        let hit = target
            .table
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .iter()
            .find(|(accelerator, _)| {
                flags.contains(NSEventModifierFlags::Command) == accelerator.meta
                    && flags.contains(NSEventModifierFlags::Control) == accelerator.ctrl
                    && flags.contains(NSEventModifierFlags::Option) == accelerator.alt
                    && flags.contains(NSEventModifierFlags::Shift) == accelerator.shift
                    && key_matches(accelerator.key, character.as_deref(), key_code)
            })
            .map(|(_, id)| *id);
        match hit {
            Some(id) => {
                if !event_ref.isARepeat() {
                    (target.on)(id);
                }
                std::ptr::null_mut()
            }
            // Extension commands come after the browser's keys (these and
            // the menus') and before the page's, as in Chrome.
            None if zephium_engine::perform_extension_command(event_ref) => std::ptr::null_mut(),
            None => event.as_ptr(),
        }
    });
    // SAFETY: the block returns the event it was given, or null to consume it,
    // as AppKit requires.
    let monitor = unsafe {
        NSEvent::addLocalMonitorForEventsMatchingMask_handler(NSEventMask::KeyDown, &handler)
    };
    KEY_MONITOR.with(|slot| *slot.borrow_mut() = monitor);
}

pub(crate) fn remove_key_monitor(label: &str) {
    KEY_WINDOWS.with(|slot| {
        if let Some(windows) = slot.borrow().as_ref() {
            let mut windows = windows.borrow_mut();
            windows.remove_label(label);
        }
    });
}

/// Printable keys compare by the character they type unmodified, so the
/// layout decides; the rest compare by macOS virtual key code.
fn key_matches(key: zephium_core::accelerator::Key, character: Option<&str>, code: u16) -> bool {
    use zephium_core::accelerator::Key;
    if let Some(expected) = key.character() {
        return character.is_some_and(|typed| typed.chars().eq(std::iter::once(expected)));
    }
    let expected: u16 = match key {
        Key::Tab => 48,
        Key::Space => 49,
        Key::Enter => 36,
        Key::Escape => 53,
        Key::Backspace => 51,
        Key::Delete => 117,
        Key::Left => 123,
        Key::Right => 124,
        Key::Down => 125,
        Key::Up => 126,
        Key::Home => 115,
        Key::End => 119,
        Key::PageUp => 116,
        Key::PageDown => 121,
        Key::Function(number) => match number {
            1 => 122,
            2 => 120,
            3 => 99,
            4 => 118,
            5 => 96,
            6 => 97,
            7 => 98,
            8 => 100,
            9 => 101,
            10 => 109,
            11 => 103,
            12 => 111,
            _ => return false,
        },
        _ => return false,
    };
    code == expected
}
