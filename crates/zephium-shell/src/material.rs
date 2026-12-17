//! The window's material: the system's own sidebar material behind the
//! sidebar, an opaque ground behind everything else. The system composites
//! the material; at rest it costs this process nothing.

use gpui::{Hsla, Rgba, Window, WindowBackgroundAppearance};

/// Lays the material under the window's content. Returns whether the sidebar
/// should leave its ground to the material.
pub struct Material {
    #[cfg(target_os = "macos")]
    mac: Option<mac::Views>,
    width: f32,
    ground: Option<Rgba>,
}

impl Material {
    /// Puts the material in place, or leaves the window opaque where the
    /// system has none.
    pub fn install(window: &mut Window) -> Self {
        let mut material = Self {
            #[cfg(target_os = "macos")]
            mac: None,
            width: -1.,
            ground: None,
        };
        if std::env::var_os("ZEPHIUM_NO_MATERIAL").is_some() {
            return material;
        }
        #[cfg(target_os = "macos")]
        {
            material.mac = mac::Views::install(window);
            if material.mac.is_some() {
                window.set_background_appearance(WindowBackgroundAppearance::Transparent);
            }
        }
        #[cfg(target_os = "windows")]
        if windows_version::OsVersion::current().build >= 22621 {
            window.set_background_appearance(WindowBackgroundAppearance::MicaBackdrop);
            material.width = 0.;
        }
        let _ = window;
        material
    }

    /// Whether the sidebar stands on the material.
    pub fn active(&self) -> bool {
        #[cfg(target_os = "macos")]
        if self.mac.is_some() {
            return true;
        }
        cfg!(target_os = "windows") && self.width >= 0.
    }

    /// Keeps the material under the sidebar's current width and the ground in
    /// the canvas's colour. Does nothing when neither changed.
    pub fn frame(&mut self, sidebar: f32, ground: Hsla) {
        let ground: Rgba = ground.into();
        if (sidebar - self.width).abs() < 0.25 && self.ground == Some(ground) {
            return;
        }
        self.width = sidebar;
        self.ground = Some(ground);
        #[cfg(target_os = "macos")]
        if let Some(views) = &self.mac {
            views.frame(sidebar, ground);
        }
    }
}

#[cfg(target_os = "macos")]
mod mac {
    use gpui::{Rgba, Window};
    use objc2::rc::Retained;
    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send};
    use objc2_foundation::{NSInteger, NSPoint, NSRect, NSSize};
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};

    /// NSVisualEffectMaterialSidebar.
    const SIDEBAR: NSInteger = 7;
    /// NSVisualEffectBlendingModeBehindWindow.
    const BEHIND_WINDOW: NSInteger = 0;
    /// NSVisualEffectStateFollowsWindowActiveState.
    const FOLLOWS_WINDOW: NSInteger = 0;
    /// NSWindowBelow.
    const BELOW: NSInteger = -1;
    /// NSBoxCustom and NSNoTitle.
    const CUSTOM_BOX: usize = 4;
    const NO_TITLE: usize = 0;
    /// NSViewWidthSizable | NSViewHeightSizable, and NSViewHeightSizable alone.
    const FILL: usize = 2 | 16;
    const TALL: usize = 16;

    pub struct Views {
        effect: Retained<AnyObject>,
        ground: Retained<AnyObject>,
    }

    impl Views {
        pub fn install(window: &Window) -> Option<Self> {
            let RawWindowHandle::AppKit(handle) =
                HasWindowHandle::window_handle(window).ok()?.as_raw()
            else {
                return None;
            };
            let view = handle.ns_view.as_ptr().cast::<AnyObject>();
            // SAFETY: GPUI calls this on the main thread with its live content
            // view. Both new views are retained here and stay in the window's
            // view tree until it closes; GPUI keeps views it did not attach
            // behind its own.
            unsafe {
                let content: *mut AnyObject = msg_send![view, superview];
                if content.is_null() {
                    return None;
                }
                let bounds: NSRect = msg_send![content, bounds];
                // A plain filled box: drawn once, then left to the compositor.
                let ground: Retained<AnyObject> = msg_send![class!(NSBox), new];
                let _: () = msg_send![&*ground, setBoxType: CUSTOM_BOX];
                let _: () = msg_send![&*ground, setTitlePosition: NO_TITLE];
                let _: () = msg_send![&*ground, setBorderWidth: 0f64];
                let _: () = msg_send![&*ground, setContentViewMargins: NSSize::new(0., 0.)];
                let _: () = msg_send![&*ground, setFrame: bounds];
                let _: () = msg_send![&*ground, setAutoresizingMask: FILL];
                let effect: Retained<AnyObject> = msg_send![class!(NSVisualEffectView), new];
                let strip = NSRect::new(NSPoint::new(0., 0.), NSSize::new(0., bounds.size.height));
                let _: () = msg_send![&*effect, setFrame: strip];
                let _: () = msg_send![&*effect, setMaterial: SIDEBAR];
                let _: () = msg_send![&*effect, setBlendingMode: BEHIND_WINDOW];
                let _: () = msg_send![&*effect, setState: FOLLOWS_WINDOW];
                let _: () = msg_send![&*effect, setAutoresizingMask: TALL];
                let none: *mut AnyObject = std::ptr::null_mut();
                let _: () =
                    msg_send![content, addSubview: &*ground, positioned: BELOW, relativeTo: none];
                let _: () =
                    msg_send![content, addSubview: &*effect, positioned: BELOW, relativeTo: view];
                Some(Self { effect, ground })
            }
        }

        pub fn frame(&self, sidebar: f32, ground: Rgba) {
            // SAFETY: main thread; both views are retained by `self`.
            unsafe {
                let content: *mut AnyObject = msg_send![&*self.effect, superview];
                if content.is_null() {
                    return;
                }
                let bounds: NSRect = msg_send![content, bounds];
                let width = f64::from(sidebar.max(0.));
                let strip =
                    NSRect::new(NSPoint::new(0., 0.), NSSize::new(width, bounds.size.height));
                let _: () = msg_send![&*self.effect, setFrame: strip];
                let _: () = msg_send![&*self.effect, setHidden: width < 0.5];
                // The ground starts where the material ends, so the material
                // never shows a colour under it.
                let rest = NSRect::new(
                    NSPoint::new(width, 0.),
                    NSSize::new((bounds.size.width - width).max(0.), bounds.size.height),
                );
                let _: () = msg_send![&*self.ground, setFrame: rest];
                let color: *mut AnyObject = msg_send![
                    class!(NSColor),
                    colorWithSRGBRed: f64::from(ground.r),
                    green: f64::from(ground.g),
                    blue: f64::from(ground.b),
                    alpha: 1f64
                ];
                let _: () = msg_send![&*self.ground, setFillColor: color];
            }
        }
    }
}
