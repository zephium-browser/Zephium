//! What the system says about motion and transparency. Read at launch and
//! again whenever the system says it changed.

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
        // The system can change while there are no windows to hear it.
        #[cfg(windows)]
        if want.is_none() {
            let system = look_of(cx.window_appearance());
            if cx.global::<zephium_ui::Look>().appearance != system {
                zephium_ui::theme::install(system, cx);
            }
        }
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
    use zephium_ui::Platform;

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

    /// Listens for changes of what the system says about motion and
    /// transparency.
    pub fn observe(tx: async_channel::Sender<()>) {
        if CHANGES.set(tx).is_err() {
            return;
        }
        let observer: Retained<Observer> = unsafe { msg_send![Observer::alloc(), init] };
        // SAFETY: the observer lives as long as the app (it is leaked below),
        // so the centre never calls a freed object. It accepts observers from
        // any thread; GPUI calls this on the main thread.
        unsafe {
            let workspace: *mut AnyObject = msg_send![class!(NSWorkspace), sharedWorkspace];
            let shared: *mut AnyObject = if workspace.is_null() {
                std::ptr::null_mut()
            } else {
                msg_send![workspace, notificationCenter]
            };
            if !shared.is_null() {
                let name = NSString::from_str(
                    "NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification",
                );
                let _: () = msg_send![
                    shared,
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
                high_contrast: !workspace.is_null()
                    && msg_send![workspace, accessibilityDisplayShouldIncreaseContrast],
                reduce_motion,
                reduce_transparency,
                // Apps are given no size of text to follow.
                large_text: false,
            }
        }
    }
}

#[cfg(target_os = "windows")]
mod windows {
    use zephium_ui::Platform;

    #[repr(C)]
    struct HighContrast {
        size: u32,
        flags: u32,
        scheme: *mut u16,
    }
    #[link(name = "user32")]
    unsafe extern "system" {
        fn SystemParametersInfoW(
            action: u32,
            param: u32,
            data: *mut std::ffi::c_void,
            flags: u32,
        ) -> i32;
    }
    #[link(name = "advapi32")]
    unsafe extern "system" {
        fn RegGetValueW(
            key: isize,
            subkey: *const u16,
            value: *const u16,
            flags: u32,
            kind: *mut u32,
            data: *mut std::ffi::c_void,
            size: *mut u32,
        ) -> i32;
    }

    /// A number of this person's own settings, where it has been written.
    fn dword(key: &str, name: &str) -> Option<u32> {
        const CURRENT_USER: isize = 0x8000_0001_u32 as i32 as isize;
        const ONLY_DWORD: u32 = 0x0000_0010;
        let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
        let (key, name) = (wide(key), wide(name));
        let mut value = 0u32;
        let mut size = size_of::<u32>() as u32;
        // SAFETY: both names end in zero and outlive the call, and the value
        // fits the size passed with it.
        let failed = unsafe {
            RegGetValueW(
                CURRENT_USER,
                key.as_ptr(),
                name.as_ptr(),
                ONLY_DWORD,
                std::ptr::null_mut(),
                (&raw mut value).cast(),
                &mut size,
            )
        };
        (failed == 0).then_some(value)
    }

    /// "Transparency effects" under colors in Settings. Only the registry has
    /// it for a program like this one; it is on where nothing is said.
    fn transparency() -> bool {
        dword(
            r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize",
            "EnableTransparency",
        ) != Some(0)
    }

    /// "Text size" under accessibility in Settings, in percent. It is written
    /// only once somebody has moved it.
    fn text_scale() -> u32 {
        dword(r"Software\Microsoft\Accessibility", "TextScaleFactor").unwrap_or(100)
    }

    pub fn read() -> Platform {
        const GET_HIGH_CONTRAST: u32 = 0x0042;
        const GET_CLIENT_AREA_ANIMATION: u32 = 0x1042;
        let mut contrast = HighContrast {
            size: size_of::<HighContrast>() as u32,
            flags: 0,
            scheme: std::ptr::null_mut(),
        };
        let mut animate = 1i32;
        // SAFETY: both queries synchronously fill the indicated Win32 structures.
        unsafe {
            SystemParametersInfoW(
                GET_HIGH_CONTRAST,
                contrast.size,
                (&raw mut contrast).cast(),
                0,
            );
            SystemParametersInfoW(GET_CLIENT_AREA_ANIMATION, 0, (&raw mut animate).cast(), 0);
        }
        Platform {
            high_contrast: contrast.flags & 1 != 0,
            reduce_motion: animate == 0,
            reduce_transparency: contrast.flags & 1 != 0 || !transparency(),
            large_text: text_scale() >= 125,
        }
    }
}
