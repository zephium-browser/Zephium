//! Let the compositor own one continuous backdrop, including during sidebar travel.

use gpui::{Window, WindowBackgroundAppearance};

pub struct Material {
    #[cfg(target_os = "macos")]
    view: objc2::rc::Retained<objc2_app_kit::NSVisualEffectView>,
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
            use objc2::MainThreadOnly;
            use objc2_app_kit::{
                NSAutoresizingMaskOptions as Resize, NSView, NSVisualEffectMaterial,
                NSVisualEffectView, NSWindowOrderingMode,
            };
            use raw_window_handle::{HasWindowHandle, RawWindowHandle};
            let RawWindowHandle::AppKit(handle) =
                HasWindowHandle::window_handle(window).ok()?.as_raw()
            else {
                return None;
            };
            // SAFETY: GPUI keeps the content view alive for this main-thread update.
            let surface = unsafe { handle.ns_view.cast::<NSView>().as_ref() };
            let content = surface.window()?.contentView()?;
            // GPUI's Blurred removes the system tint. Keep AppKit's own
            // material so a bright desktop cannot wash out dark-mode text.
            let view = NSVisualEffectView::initWithFrame(
                NSVisualEffectView::alloc(surface.mtm()),
                content.bounds(),
            );
            view.setMaterial(NSVisualEffectMaterial::Sidebar);
            view.setAutoresizingMask(Resize::ViewWidthSizable | Resize::ViewHeightSizable);
            content.addSubview_positioned_relativeTo(&view, NSWindowOrderingMode::Below, None);
            window.set_background_appearance(WindowBackgroundAppearance::Transparent);
            Some(Self { view })
        }
        #[cfg(target_os = "windows")]
        {
            if windows_version::OsVersion::current().build < 22621 {
                return None;
            }
            window.set_background_appearance(WindowBackgroundAppearance::MicaBackdrop);
            Some(Self {})
        }
    }

    #[cfg(feature = "measure")]
    pub fn enable(&self, on: bool, window: &mut Window) {
        #[cfg(target_os = "macos")]
        self.view.setHidden(!on);
        #[cfg(target_os = "macos")]
        let background = WindowBackgroundAppearance::Transparent;
        #[cfg(windows)]
        let background = WindowBackgroundAppearance::MicaBackdrop;
        window.set_background_appearance(if on {
            background
        } else {
            WindowBackgroundAppearance::Opaque
        });
    }

    /// The person may have chosen a different look from the system.
    pub fn appearance(&self, _dark: bool) {
        #[cfg(target_os = "macos")]
        {
            use objc2_app_kit::{
                NSAppearance, NSAppearanceCustomization, NSAppearanceNameAqua,
                NSAppearanceNameDarkAqua,
            };
            // SAFETY: these are AppKit's immutable appearance names.
            let name = unsafe {
                if _dark {
                    NSAppearanceNameDarkAqua
                } else {
                    NSAppearanceNameAqua
                }
            };
            self.view
                .setAppearance(NSAppearance::appearanceNamed(name).as_deref());
        }
    }
}
