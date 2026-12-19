//! What the system says about colour and motion: its accent, selection and
//! focus colours, reduced motion and reduced transparency. Read at launch
//! and again whenever the system says they changed.

use gpui::App;
use zephium_ui::Platform;

/// Reads the system's values now. Platforms without them get the defaults.
pub fn read() -> Platform {
    #[cfg(target_os = "macos")]
    {
        mac::read()
    }
    #[cfg(target_os = "windows")]
    {
        windows::read()
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        Platform::default()
    }
}

thread_local! {
    /// The look a person chose over the system's.
    static CHOSEN: std::cell::Cell<Option<gpui::WindowAppearance>> =
        const { std::cell::Cell::new(None) };
}

/// Light or dark whatever the system says, or like the system. Pages follow
/// the window where the system can tell them.
pub fn choose_appearance(want: Option<gpui::WindowAppearance>, cx: &mut App) {
    if CHOSEN.replace(want) == want {
        return;
    }
    cx.set_window_appearance(want);
    let system = look_of(cx.window_appearance());
    zephium_ui::theme::install(appearance(system), cx);
}

/// The look to draw, when the system has this one.
pub fn appearance(system: zephium_ui::Appearance) -> zephium_ui::Appearance {
    CHOSEN.get().map_or(system, look_of)
}

fn look_of(a: gpui::WindowAppearance) -> zephium_ui::Appearance {
    use gpui::WindowAppearance as W;
    match a {
        W::Dark | W::VibrantDark => zephium_ui::Appearance::Dark,
        W::Light | W::VibrantLight => zephium_ui::Appearance::Light,
    }
}

/// Applies the system's values and keeps them current for the life of the
/// app. Costs nothing between changes: the system calls in.
pub fn watch(cx: &mut App) {
    zephium_ui::theme::set_platform(read(), cx);
    let (tx, rx) = async_channel::bounded::<()>(1);
    #[cfg(target_os = "macos")]
    mac::observe(tx);
    #[cfg(not(target_os = "macos"))]
    drop(tx);
    cx.spawn(async move |cx| {
        while rx.recv().await.is_ok() {
            let platform = read();
            cx.update(|cx| zephium_ui::theme::set_platform(platform, cx));
        }
    })
    .detach();
}

#[cfg(target_os = "macos")]
mod mac {
    use std::sync::OnceLock;

    use objc2::rc::Retained;
    use objc2::runtime::{AnyObject, NSObject};
    use objc2::{class, define_class, msg_send, sel, AllocAnyThread};
    use objc2_foundation::NSString;
    use zephium_ui::{Appearance, Platform, SystemColors};

    static CHANGES: OnceLock<async_channel::Sender<()>> = OnceLock::new();

    define_class!(
        #[unsafe(super(NSObject))]
        #[name = "ZephiumSystemObserver"]
        struct Observer;

        impl Observer {
            #[unsafe(method(changed:))]
            fn changed(&self, _note: *mut AnyObject) {
                if let Some(tx) = CHANGES.get() {
                    // A change already waiting covers this one too.
                    let _ = tx.try_send(());
                }
            }
        }
    );

    /// Listens for the system's colour, accent and accessibility changes.
    pub fn observe(tx: async_channel::Sender<()>) {
        if CHANGES.set(tx).is_err() {
            return;
        }
        let observer: Retained<Observer> = unsafe { msg_send![Observer::alloc(), init] };
        // SAFETY: the observer lives as long as the app (it is leaked below),
        // so the centres never call a freed object. All three centres accept
        // observers from any thread; GPUI calls this on the main thread.
        unsafe {
            let local: *mut AnyObject = msg_send![class!(NSNotificationCenter), defaultCenter];
            let workspace: *mut AnyObject = msg_send![class!(NSWorkspace), sharedWorkspace];
            let shared: *mut AnyObject = if workspace.is_null() {
                std::ptr::null_mut()
            } else {
                msg_send![workspace, notificationCenter]
            };
            let distributed: *mut AnyObject =
                msg_send![class!(NSDistributedNotificationCenter), defaultCenter];
            for (center, name) in [
                (local, "NSSystemColorsDidChangeNotification"),
                (
                    shared,
                    "NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification",
                ),
                (distributed, "AppleColorPreferencesChangedNotification"),
                (distributed, "AppleInterfaceThemeChangedNotification"),
            ] {
                if center.is_null() {
                    continue;
                }
                let name = NSString::from_str(name);
                let _: () = msg_send![
                    center,
                    addObserver: &*observer,
                    selector: sel!(changed:),
                    name: &*name,
                    object: std::ptr::null::<AnyObject>()
                ];
            }
        }
        std::mem::forget(observer);
    }

    pub fn read() -> Platform {
        // SAFETY: class methods of AppKit's shared objects, read on the main
        // thread; nothing returned is kept past this call.
        unsafe {
            let workspace: *mut AnyObject = msg_send![class!(NSWorkspace), sharedWorkspace];
            let (reduce_motion, reduce_transparency) = if workspace.is_null() {
                (false, false)
            } else {
                (
                    msg_send![workspace, accessibilityDisplayShouldReduceMotion],
                    msg_send![workspace, accessibilityDisplayShouldReduceTransparency],
                )
            };
            Platform {
                light: colors(Appearance::Light),
                dark: colors(Appearance::Dark),
                reduce_motion,
                reduce_transparency,
            }
        }
    }

    /// The dynamic system colours resolved under one appearance.
    unsafe fn colors(appearance: Appearance) -> Option<SystemColors> {
        let name = NSString::from_str(match appearance {
            Appearance::Light => "NSAppearanceNameAqua",
            Appearance::Dark => "NSAppearanceNameDarkAqua",
        });
        unsafe {
            let wanted: *mut AnyObject = msg_send![class!(NSAppearance), appearanceNamed: &*name];
            if wanted.is_null() {
                return None;
            }
            let before: *mut AnyObject = msg_send![class!(NSAppearance), currentAppearance];
            let _: () = msg_send![class!(NSAppearance), setCurrentAppearance: wanted];
            let read = || {
                Some(SystemColors {
                    accent: color(msg_send![class!(NSColor), controlAccentColor])?,
                    selection: color(msg_send![class!(NSColor), selectedContentBackgroundColor])?,
                    focus: color(msg_send![class!(NSColor), keyboardFocusIndicatorColor])?,
                })
            };
            let colors = read();
            let _: () = msg_send![class!(NSAppearance), setCurrentAppearance: before];
            colors
        }
    }

    /// An NSColor in sRGB, or nothing when it has no sRGB form.
    unsafe fn color(color: *mut AnyObject) -> Option<gpui::Hsla> {
        if color.is_null() {
            return None;
        }
        unsafe {
            let space: *mut AnyObject = msg_send![class!(NSColorSpace), sRGBColorSpace];
            let srgb: *mut AnyObject = msg_send![color, colorUsingColorSpace: space];
            if srgb.is_null() {
                return None;
            }
            let r: f64 = msg_send![srgb, redComponent];
            let g: f64 = msg_send![srgb, greenComponent];
            let b: f64 = msg_send![srgb, blueComponent];
            let a: f64 = msg_send![srgb, alphaComponent];
            Some(
                gpui::Rgba {
                    r: r as f32,
                    g: g as f32,
                    b: b as f32,
                    a: a as f32,
                }
                .into(),
            )
        }
    }
}

#[cfg(target_os = "windows")]
mod windows {
    use zephium_ui::Platform;

    /// The system accent on Windows comes through GPUI's own appearance
    /// path when it lands; until then Zephium keeps its default colours.
    pub fn read() -> Platform {
        Platform::default()
    }
}
