//! Let the compositor own one continuous backdrop, including during sidebar travel.

use gpui::{Window, WindowBackgroundAppearance};

#[cfg(target_os = "macos")]
type View = objc2::rc::Retained<objc2_app_kit::NSVisualEffectView>;

pub struct Material {
    /// One under the whole window, or one under each piece of it.
    #[cfg(target_os = "macos")]
    views: Vec<View>,
}

/// A piece of a window that is clear around it, and its corners.
#[cfg(target_os = "macos")]
pub type Piece = (gpui::Bounds<gpui::Pixels>, gpui::Pixels);

/// The content of this window, below which its material goes.
#[cfg(target_os = "macos")]
fn content(window: &Window) -> Option<objc2::rc::Retained<objc2_app_kit::NSView>> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let RawWindowHandle::AppKit(handle) = HasWindowHandle::window_handle(window).ok()?.as_raw()
    else {
        return None;
    };
    // SAFETY: GPUI keeps the content view alive for this main-thread update.
    let surface = unsafe { handle.ns_view.cast::<objc2_app_kit::NSView>().as_ref() };
    surface.window()?.contentView()
}

/// GPUI's Blurred removes the system tint. This is AppKit's own material, so a
/// bright desktop cannot wash out dark-mode text.
#[cfg(target_os = "macos")]
fn lay(content: &objc2_app_kit::NSView, at: objc2_foundation::NSRect) -> View {
    use objc2::MainThreadOnly as _;
    use objc2_app_kit::{NSVisualEffectMaterial, NSVisualEffectView, NSWindowOrderingMode};
    let view = NSVisualEffectView::initWithFrame(NSVisualEffectView::alloc(content.mtm()), at);
    view.setMaterial(NSVisualEffectMaterial::Sidebar);
    content.addSubview_positioned_relativeTo(&view, NSWindowOrderingMode::Below, None);
    view
}

/// The desktop under a piece, blurred and with no tone of its own.
#[cfg(target_os = "macos")]
fn blur(content: &objc2_app_kit::NSView, at: objc2_foundation::NSRect) -> View {
    use objc2::{msg_send, MainThreadOnly as _};
    use objc2_app_kit::{NSVisualEffectMaterial, NSWindowOrderingMode};
    // SAFETY: the view's own initialiser, with a frame.
    let view: objc2::rc::Retained<Blur> =
        unsafe { msg_send![Blur::alloc(content.mtm()), initWithFrame: at] };
    view.setMaterial(NSVisualEffectMaterial::UnderWindowBackground);
    content.addSubview_positioned_relativeTo(&view, NSWindowOrderingMode::Below, None);
    view.into_super()
}

#[cfg(target_os = "macos")]
objc2::define_class!(
    /// Only the blur of a material, for a ground that is all our own: Windows
    /// gives the same under it.
    ///
    /// # Safety
    /// NSVisualEffectView may be subclassed, and calls super before this.
    #[unsafe(super(objc2_app_kit::NSVisualEffectView))]
    #[thread_kind = objc2::MainThreadOnly]
    #[name = "ZephiumBlur"]
    struct Blur;

    impl Blur {
        #[unsafe(method(updateLayer))]
        fn update_layer(&self) {
            // SAFETY: AppKit calls this on the main thread with a live layer,
            // and it only reads and sets what every CALayer has.
            unsafe {
                let _: () = objc2::msg_send![super(self), updateLayer];
                let layer: Option<objc2::rc::Retained<objc2::runtime::AnyObject>> =
                    objc2::msg_send![self, layer];
                if let Some(layer) = layer {
                    only_blur(&layer);
                }
            }
        }
    }
);

/// Takes the tint and the added colour from a material's layers. If the system
/// names them another way one day, they stay, and the words still read.
///
/// # Safety
/// `layer` is a CALayer, and this is the main thread.
#[cfg(target_os = "macos")]
unsafe fn only_blur(layer: &objc2::runtime::AnyObject) {
    use objc2::msg_send;
    use objc2::rc::Retained;
    use objc2::runtime::AnyObject;
    use objc2_foundation::NSArray;
    let none: Option<&AnyObject> = None;
    // SAFETY: as above. Both lists hold objects, or are missing.
    unsafe {
        let _: () = msg_send![layer, setBackgroundColor: none.map_or(std::ptr::null(), |it| it as *const AnyObject).cast::<std::ffi::c_void>()];
        if layer.class().name().to_bytes() == b"CAChameleonLayer" {
            let _: () = msg_send![layer, setHidden: true];
            return;
        }
        let filters: Option<Retained<NSArray<AnyObject>>> = msg_send![layer, filters];
        if let Some(filters) = filters {
            let colours = |filter: &Retained<AnyObject>| {
                let name: Option<Retained<objc2_foundation::NSString>> =
                    msg_send![&**filter, valueForKey: objc2_foundation::ns_string!("name")];
                name.is_some_and(|name| name.to_string().contains("Saturat"))
            };
            let all = filters.to_vec();
            let stay: Vec<_> = all.iter().filter(|it| !colours(it)).cloned().collect();
            if stay.len() < all.len() {
                let _: () = msg_send![layer, setFilters: &*NSArray::from_retained_slice(&stay)];
            }
        }
        let below: Option<Retained<NSArray<AnyObject>>> = msg_send![layer, sublayers];
        for layer in below.iter().flat_map(|all| all.to_vec()) {
            only_blur(&layer);
        }
    }
}

/// The same place in a view that counts from below.
#[cfg(target_os = "macos")]
fn within(
    content: &objc2_app_kit::NSView,
    at: gpui::Bounds<gpui::Pixels>,
) -> objc2_foundation::NSRect {
    use objc2_foundation::{NSPoint, NSRect, NSSize};
    let [x, y, wide, tall] =
        [at.left(), at.top(), at.size.width, at.size.height].map(|side| f64::from(f32::from(side)));
    let high = content.bounds().size.height;
    NSRect::new(NSPoint::new(x, high - y - tall), NSSize::new(wide, tall))
}

/// A black form with these corners that stretches between them.
#[cfg(target_os = "macos")]
fn form(corner: f64) -> objc2::rc::Retained<objc2_app_kit::NSImage> {
    use objc2_app_kit::{NSBezierPath, NSColor, NSImage, NSImageResizingMode};
    use objc2_foundation::{NSEdgeInsets, NSRect, NSSize};
    let draw = block2::RcBlock::new(move |all: NSRect| {
        NSColor::blackColor().setFill();
        NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(all, corner, corner).fill();
        true.into()
    });
    let side = corner * 2. + 1.;
    let image =
        NSImage::imageWithSize_flipped_drawingHandler(NSSize::new(side, side), false, &draw);
    image.setCapInsets(NSEdgeInsets {
        top: corner,
        left: corner,
        bottom: corner,
        right: corner,
    });
    image.setResizingMode(NSImageResizingMode::Stretch);
    image
}

impl Material {
    /// The theme supplies an opaque ground if the system has no material
    /// or the person has chosen reduced transparency.
    pub fn install(window: &mut Window) -> Option<Self> {
        if std::env::var_os("ZEPHIUM_NO_MATERIAL").is_some() {
            return None;
        }
        #[cfg(target_os = "macos")]
        {
            use objc2_app_kit::NSAutoresizingMaskOptions as Resize;
            let content = content(window)?;
            let view = lay(&content, content.bounds());
            view.setAutoresizingMask(Resize::ViewWidthSizable | Resize::ViewHeightSizable);
            window.set_background_appearance(WindowBackgroundAppearance::Transparent);
            Some(Self { views: vec![view] })
        }
        #[cfg(target_os = "windows")]
        {
            // The window already wears the app's look, even without a backdrop.
            if windows_version::OsVersion::current().build < 22621 {
                return None;
            }
            window.set_background_appearance(WindowBackgroundAppearance::Blurred);
            Some(Self {})
        }
    }

    /// The same only under these pieces of a window that is clear otherwise.
    /// It looks the same whichever app is in front: the launcher lies over the
    /// one that is.
    #[cfg(target_os = "macos")]
    pub fn under(window: &mut Window, pieces: &[Piece]) -> Option<Self> {
        use objc2_app_kit::NSVisualEffectState;
        window.set_background_appearance(WindowBackgroundAppearance::Transparent);
        if std::env::var_os("ZEPHIUM_NO_MATERIAL").is_some() {
            return None;
        }
        let content = content(window)?;
        let views = pieces.iter().map(|(at, corner)| {
            let view = blur(&content, within(&content, *at));
            view.setState(NSVisualEffectState::Active);
            view.setMaskImage(Some(&form(f64::from(f32::from(*corner)))));
            view
        });
        let this = Self {
            views: views.collect(),
        };
        this.lay(pieces);
        Some(this)
    }

    /// The pieces are here now. One without any height isn't there.
    #[cfg(target_os = "macos")]
    pub fn lay(&self, pieces: &[Piece]) {
        for (view, (at, _)) in self.views.iter().zip(pieces) {
            view.setHidden(at.size.height <= gpui::px(0.));
            // SAFETY: a view is only used on the main thread, where its
            // window is.
            let Some(content) = (unsafe { view.superview() }) else {
                continue;
            };
            view.setFrame(within(&content, *at));
        }
    }

    #[cfg(feature = "measure")]
    pub fn enable(&self, on: bool, window: &mut Window) {
        #[cfg(target_os = "macos")]
        for view in &self.views {
            view.setHidden(!on);
        }
        #[cfg(target_os = "macos")]
        let background = WindowBackgroundAppearance::Transparent;
        #[cfg(windows)]
        let background = WindowBackgroundAppearance::Blurred;
        window.set_background_appearance(if on {
            background
        } else {
            WindowBackgroundAppearance::Opaque
        });
    }

    /// AppKit views need the look separately. Windows colours the whole frame.
    #[cfg(target_os = "macos")]
    pub fn appearance(&self, dark: bool) {
        use objc2_app_kit::{
            NSAppearance, NSAppearanceCustomization, NSAppearanceNameAqua, NSAppearanceNameDarkAqua,
        };
        // SAFETY: these are AppKit's immutable appearance names.
        let name = unsafe {
            if dark {
                NSAppearanceNameDarkAqua
            } else {
                NSAppearanceNameAqua
            }
        };
        let look = NSAppearance::appearanceNamed(name);
        for view in &self.views {
            view.setAppearance(look.as_deref());
        }
    }
}

/// The colours of the desktop come through as they are.
#[cfg(target_os = "macos")]
#[test]
fn nothing_but_the_blur_is_left_of_a_material() {
    use objc2::rc::Retained;
    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send};
    use objc2_foundation::{ns_string, NSArray, NSString};
    // SAFETY: layers and filters without a view or a window, made and read as
    // their classes say.
    let left = unsafe {
        let layer: Retained<AnyObject> = msg_send![class!(CALayer), layer];
        let filter = |name: &NSString| -> Retained<AnyObject> {
            msg_send![class!(CAFilter), filterWithType: name]
        };
        let filters = [
            filter(ns_string!("gaussianBlur")),
            filter(ns_string!("colorSaturate")),
        ];
        let _: () = msg_send![&layer, setFilters: &*NSArray::from_retained_slice(&filters)];
        only_blur(&layer);
        let left: Retained<NSArray<AnyObject>> = msg_send![&layer, filters];
        let names = left.to_vec().into_iter().map(|filter| {
            let name: Retained<NSString> = msg_send![&filter, valueForKey: ns_string!("name")];
            name.to_string()
        });
        names.collect::<Vec<_>>()
    };
    assert_eq!(left, ["gaussianBlur"]);
}
