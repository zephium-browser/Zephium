//! The window's own material over a live page.

use std::cell::Cell;
use std::ptr::NonNull;

use gpui::{AnyElement, App, IntoElement, NativeView, Window};
use objc2::{rc::Retained, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSAppearance, NSAppearanceCustomization, NSAppearanceNameAqua, NSAppearanceNameDarkAqua,
    NSView, NSVisualEffectMaterial, NSVisualEffectView,
};
use objc2_foundation::{NSPoint, NSRect, NSSize};
use objc2_quartz_core::CACornerMask;

use crate::Round;

/// Shows what stands behind the window, whatever lies between.
pub struct Veil {
    native: NativeView,
    view: Retained<NSVisualEffectView>,
    dark: Cell<Option<bool>>,
}

impl Veil {
    pub fn new(radius: f64, round: Round, window: &mut Window, cx: &mut App) -> Option<Self> {
        let mtm = MainThreadMarker::new()?;
        let view = NSVisualEffectView::initWithFrame(
            NSVisualEffectView::alloc(mtm),
            NSRect::new(NSPoint::ZERO, NSSize::ZERO),
        );
        view.setMaterial(NSVisualEffectMaterial::Sidebar);
        view.setWantsLayer(true);
        let layer = view.layer()?;
        layer.setCornerRadius(radius);
        if round == Round::Foot {
            layer.setMaskedCorners(
                CACornerMask::LayerMinXMinYCorner | CACornerMask::LayerMaxXMinYCorner,
            );
        }
        layer.setMasksToBounds(true);
        let plain: &NSView = &view;
        // SAFETY: a live view of this thread that is in no other view.
        let native = unsafe { NativeView::new(NonNull::from(plain).cast(), window, cx) }.ok()?;
        Some(Self {
            native,
            view,
            dark: Cell::new(None),
        })
    }

    /// Fills what holds it.
    pub fn element(&self, dark: bool) -> AnyElement {
        if self.dark.replace(Some(dark)) != Some(dark) {
            // SAFETY: these are AppKit's immutable appearance names.
            let name = unsafe {
                if dark {
                    NSAppearanceNameDarkAqua
                } else {
                    NSAppearanceNameAqua
                }
            };
            self.view
                .setAppearance(NSAppearance::appearanceNamed(name).as_deref());
        }
        self.native.clone().into_any_element()
    }
}
