#[path = "macos/accessibility.rs"]
mod accessibility;
use super::*;
use anyhow::Context;
use gpui::{rgb, Focusable, NativeView};
use objc2::{rc::Retained, MainThreadMarker};
use objc2_app_kit::NSView;
use objc2_foundation::{NSPoint, NSRect, NSSize};
use objc2_quartz_core::CACornerMask;
use raw_window_handle::{AppKitWindowHandle, RawWindowHandle};
use std::ptr::NonNull;

pub(super) struct Host {
    native: NativeView,
    accessibility: std::rc::Rc<accessibility::Page>,
    scaler: Retained<NSView>,
    #[cfg(all(debug_assertions, feature = "check-app"))]
    root: Retained<NSView>,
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
        // GPUI owns the outer frame. The inner view clips in window points.
        let native = unsafe { NativeView::new(NonNull::from(&*root).cast(), window, cx)? };
        native.set_background(rgb(0xf4f5f8), cx);
        let accessibility = accessibility::Page::attach(&scaler, window)?;
        let handle = AppKitWindowHandle::new(NonNull::from(&*scaler).cast());
        ensure!(
            engine.attach_window(stage, RawWindowHandle::AppKit(handle)),
            "stage refused"
        );
        Ok(Self {
            native,
            scaler,
            #[cfg(all(debug_assertions, feature = "check-app"))]
            root,
            accessibility,
        })
    }

    pub fn place(&self, p: Placement, v: Rect, _: &mut Window) -> Result<()> {
        self.accessibility.place(p);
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
        layer.setCornerRadius(p.radius);
        let foot = CACornerMask::LayerMinXMinYCorner | CACornerMask::LayerMaxXMinYCorner;
        let top = CACornerMask::LayerMinXMaxYCorner | CACornerMask::LayerMaxXMaxYCorner;
        layer.setMaskedCorners(match p.round {
            Round::All => foot | top,
            Round::Foot => foot,
        });
        Ok(())
    }

    pub fn visible(&self, shown: bool) -> Result<()> {
        self.accessibility.show(shown);
        Ok(())
    }
    pub fn overlays(&self, regions: &[Rect]) {
        self.accessibility.overlays(regions)
    }
    pub fn region(&self, p: Placement) -> Result<Rect> {
        Ok(p.native_frame())
    }
    pub fn element(&self) -> NativeView {
        self.native.clone()
    }
    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        self.native.focus_handle(cx).focus(window, cx);
    }
    pub fn has_keyboard(&self, window: &Window, cx: &App) -> bool {
        self.native.focus_handle(cx).is_focused(window)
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

#[cfg(all(debug_assertions, feature = "check-app"))]
impl Host {
    /// Straight to the page, whatever lies over it.
    pub(super) fn click(&self, x: f64, y: f64) -> Result<()> {
        let local = NSPoint::new(x, self.scaler.bounds().size.height - y);
        let hit = self
            .scaler
            .hitTest(self.scaler.convertPoint_toView(local, Some(&self.root)))
            .context("no page")?;
        let [down, up] = self.mouse(local)?;
        hit.mouseDown(&down);
        hit.mouseUp(&up);
        Ok(())
    }

    /// Through the window, as a person's press comes.
    pub(super) fn press(&self, x: f64, y: f64) -> Result<()> {
        let local = NSPoint::new(x, self.scaler.bounds().size.height - y);
        let window = self.scaler.window().context("missing window")?;
        for event in self.mouse(local)? {
            window.sendEvent(&event);
        }
        Ok(())
    }

    fn mouse(&self, local: NSPoint) -> Result<[Retained<objc2_app_kit::NSEvent>; 2]> {
        use objc2_app_kit::{NSEvent, NSEventType};
        use objc2_foundation::NSProcessInfo;
        let window = self.scaler.window().context("missing window")?;
        ensure!(window.isKeyWindow());
        let point = self.scaler.convertPoint_toView(local, None);
        let event = |kind| {
            NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
                kind, point, objc2_app_kit::NSEventModifierFlags::empty(), NSProcessInfo::processInfo().systemUptime(),
                window.windowNumber(), None, 1, 1, 1.,
            ).context("missing event")
        };
        Ok([
            event(NSEventType::LeftMouseDown)?,
            event(NSEventType::LeftMouseUp)?,
        ])
    }
}
