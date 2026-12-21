//! What the system puts behind the window: the blurred desktop the sidebar
//! stands on, and a solid ground under the canvas, behind its live pages. The
//! system composites both; at rest they cost this process nothing.

use gpui::{Bounds, Hsla, Pixels, Window, WindowBackgroundAppearance};
#[cfg(target_os = "macos")]
use zephium_ui::tokens::size;

pub struct Material {
    #[cfg(target_os = "macos")]
    mac: Option<mac::Views>,
    active: bool,
    last: Option<(Bounds<Pixels>, Hsla)>,
}

impl Material {
    /// Puts the material in place, or leaves the window opaque where the
    /// system has none.
    pub fn install(window: &mut Window) -> Self {
        let mut material = Self {
            #[cfg(target_os = "macos")]
            mac: None,
            active: false,
            last: None,
        };
        if std::env::var_os("ZEPHIUM_NO_MATERIAL").is_some() {
            return material;
        }
        #[cfg(target_os = "macos")]
        {
            window.set_background_appearance(WindowBackgroundAppearance::Blurred);
            material.mac = mac::Views::install(window);
            material.active = material.mac.is_some();
            if !material.active {
                window.set_background_appearance(WindowBackgroundAppearance::Opaque);
            }
        }
        #[cfg(target_os = "windows")]
        if windows_version::OsVersion::current().build >= 22621 {
            window.set_background_appearance(WindowBackgroundAppearance::MicaBackdrop);
            material.active = true;
        }
        let _ = window;
        material
    }

    /// Whether the desktop can show through.
    pub fn active(&self) -> bool {
        self.active
    }

    /// Keeps the blur where it can be seen and the ground under the canvas at
    /// `well`. `tone` is the window's own colour: it looks out at the round
    /// corners of a page. Does nothing while neither changes.
    pub fn frame(&mut self, well: Bounds<Pixels>, tone: Hsla) {
        let _changed = self.last.replace((well, tone)) != Some((well, tone));
        #[cfg(target_os = "macos")]
        if let Some(views) = self.mac.as_ref().filter(|_| _changed) {
            // From there on the window's material is whole.
            views.frame(well, f32::from(well.left() + size::sidebar()), tone.into());
        }
    }
}

#[cfg(target_os = "macos")]
mod mac {
    use gpui::{Bounds, Pixels, Rgba, Window};
    use objc2::rc::Retained;
    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send};
    use objc2_foundation::{NSInteger, NSPoint, NSRect, NSSize};
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};

    /// NSWindowAbove.
    const ABOVE: NSInteger = 1;
    /// NSBoxCustom and NSNoTitle.
    const CUSTOM_BOX: usize = 4;
    const NO_TITLE: usize = 0;
    /// NSViewHeightSizable.
    const TALL: usize = 16;

    pub struct Views {
        /// GPUI's own blur, kept as wide as it can be seen.
        blur: Retained<AnyObject>,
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
            // view. Both views are retained here and stay in the window's view
            // tree until it closes; GPUI keeps views it did not attach behind
            // its own, and the blur is only resized.
            unsafe {
                let content: *mut AnyObject = msg_send![view, superview];
                if content.is_null() {
                    return None;
                }
                let blur = blur_in(content)?;
                // A plain filled box: drawn once, then left to the compositor.
                let ground: Retained<AnyObject> = msg_send![class!(NSBox), new];
                let _: () = msg_send![&*ground, setBoxType: CUSTOM_BOX];
                let _: () = msg_send![&*ground, setTitlePosition: NO_TITLE];
                let _: () = msg_send![&*ground, setBorderWidth: 0f64];
                let _: () = msg_send![&*ground, setContentViewMargins: NSSize::new(0., 0.)];
                let _: () =
                    msg_send![content, addSubview: &*ground, positioned: ABOVE, relativeTo: &*blur];
                let _: () = msg_send![&*blur, setAutoresizingMask: TALL];
                Some(Self { blur, ground })
            }
        }

        pub fn frame(&self, well: Bounds<Pixels>, seen: f32, tone: Rgba) {
            // SAFETY: main thread; both views are retained by `self`.
            unsafe {
                let content: *mut AnyObject = msg_send![&*self.blur, superview];
                if content.is_null() {
                    return;
                }
                let bounds: NSRect = msg_send![content, bounds];
                let strip = NSRect::new(
                    NSPoint::new(0., 0.),
                    NSSize::new(f64::from(seen).min(bounds.size.width), bounds.size.height),
                );
                let _: () = msg_send![&*self.blur, setFrame: strip];
                let side = |v: Pixels| f64::from(f32::from(v));
                let below = bounds.size.height - side(well.bottom());
                let under = NSRect::new(
                    NSPoint::new(side(well.left()), below),
                    NSSize::new(side(well.size.width), side(well.size.height)),
                );
                let _: () = msg_send![&*self.ground, setFrame: under];
                let color: *mut AnyObject = msg_send![
                    class!(NSColor),
                    colorWithSRGBRed: f64::from(tone.r),
                    green: f64::from(tone.g),
                    blue: f64::from(tone.b),
                    alpha: 1f64
                ];
                let _: () = msg_send![&*self.ground, setFillColor: color];
            }
        }
    }

    /// The blur GPUI has put behind its own view.
    ///
    /// # Safety
    ///
    /// `content` must be a live `NSView`, on the main thread.
    unsafe fn blur_in(content: *mut AnyObject) -> Option<Retained<AnyObject>> {
        // SAFETY: the array and its views are live for this call, and the one
        // returned is retained.
        unsafe {
            let views: *mut AnyObject = msg_send![content, subviews];
            let count: usize = msg_send![views, count];
            for i in 0..count {
                let view: *mut AnyObject = msg_send![views, objectAtIndex: i];
                let blurs: bool = msg_send![view, isKindOfClass: class!(NSVisualEffectView)];
                if blurs {
                    return Retained::retain(view);
                }
            }
            None
        }
    }
}
