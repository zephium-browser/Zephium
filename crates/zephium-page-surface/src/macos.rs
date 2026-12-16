use super::*;
use anyhow::Context;
use gpui::{rgb, Focusable, NativeView};
use objc2::{rc::Retained, MainThreadMarker};
use objc2_app_kit::NSView;
use objc2_foundation::{NSPoint, NSRect, NSSize};
use raw_window_handle::{AppKitWindowHandle, RawWindowHandle};
use std::ptr::NonNull;

pub(super) struct Host {
    native: NativeView,
    scaler: Retained<NSView>,
}

impl Host {
    pub fn new(
        engine: &WebviewEngine,
        stage: WindowId,
        _: ItemId,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<Self> {
        let mtm = MainThreadMarker::new().context("off AppKit thread")?;
        let root = NSView::new(mtm);
        let scaler = NSView::new(mtm);
        scaler.setWantsLayer(true);
        root.addSubview(&scaler);
        // GPUI owns the outer frame. Only the inner view changes coordinate systems.
        let native = unsafe { NativeView::new(NonNull::from(&*root).cast(), window, cx)? };
        native.set_background(rgb(0xf4f5f8), cx);
        let handle = AppKitWindowHandle::new(NonNull::from(&*scaler).cast());
        ensure!(
            engine.attach_window(stage, RawWindowHandle::AppKit(handle)),
            "stage refused"
        );
        Ok(Self { native, scaler })
    }

    pub fn place(&self, p: Placement, v: Rect, _: &mut Window) -> Result<()> {
        let rect = |r: Rect| NSRect::new(NSPoint::new(0., 0.), NSSize::new(r.width, r.height));
        let frame = rect(p.bounds);
        if self.scaler.frame() != frame {
            self.scaler.setFrame(frame);
        }
        if self.scaler.bounds() != rect(v) {
            self.scaler.setBounds(rect(v));
        }
        let layer = self.scaler.layer().context("missing scaler layer")?;
        layer.setMasksToBounds(true);
        layer.setCornerRadius(p.radius / p.scale);
        Ok(())
    }

    pub fn region(&self, p: Placement) -> Result<Rect> {
        p.viewport()
    }
    pub fn element(&self) -> NativeView {
        self.native.clone()
    }
    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        self.native.focus_handle(cx).focus(window, cx);
    }
    pub fn blur(&self, _: &mut Window) {}
    pub fn reserve<A: gpui::Action>(&self) {
        self.native.reserve_action::<A>();
    }
}

pub fn configure_frame(window: &Window) -> Result<()> {
    use objc2_app_kit::{NSAppearance, NSAppearanceCustomization, NSAppearanceNameAqua};
    use raw_window_handle::HasWindowHandle;
    let RawWindowHandle::AppKit(handle) = HasWindowHandle::window_handle(window)?.as_raw() else {
        anyhow::bail!("AppKit window required")
    };
    // GPUI's content view is alive for the duration of this window update.
    let view = unsafe { handle.ns_view.cast::<NSView>().as_ref() };
    let frame = view.window().context("missing frame")?;
    let light = NSAppearance::appearanceNamed(unsafe { NSAppearanceNameAqua });
    frame.setAppearance(light.as_deref());
    Ok(())
}
