//! A transparent opening through both the GPUI base and every live page.
//! The HWND already has its system backdrop. Sampling the visual behind
//! the card would pick up the document instead.
use super::*;
use gpui::{canvas, BoxShadow, HitboxBehavior, Pixels};
use std::collections::HashMap;
use windows::Win32::Graphics::{
    Direct2D::{
        Common::{D2D1_COLOR_F, D2D1_COMPOSITE_MODE_DESTINATION_OUT, D2D_RECT_F},
        D2D1CreateDevice, ID2D1DeviceContext, D2D1_ROUNDED_RECT,
    },
    Dwm::{
        DwmGetWindowAttribute, DWMSBT_MAINWINDOW, DWMSBT_TABBEDWINDOW, DWMSBT_TRANSIENTWINDOW,
        DWMWA_SYSTEMBACKDROP_TYPE, DWM_SYSTEMBACKDROP_TYPE,
    },
    Dxgi::{
        Common::{DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_FORMAT_B8G8R8A8_UNORM},
        IDXGIDevice, IDXGISurface,
    },
};

thread_local! {
    // A newly bound or recovered page needs the cut even when the owner
    // of the card is a cached GPUI view and is not rendering this frame.
    static CARDS: RefCell<HashMap<isize, Option<Shape>>> = RefCell::default();
}

pub(super) fn current(hwnd: HWND) -> Option<Shape> {
    CARDS.with_borrow(|cards| cards.get(&(hwnd.0 as isize)).copied().flatten())
}

#[derive(Clone, Copy, PartialEq)]
struct Size {
    width: i32,
    height: i32,
    radius: f32,
}

#[derive(Clone, Copy, PartialEq)]
pub(super) struct Shape {
    x: i32,
    y: i32,
    size: Size,
}

impl Shape {
    fn new(bounds: Bounds<Pixels>, radius: Pixels, scale: f32) -> Result<Self> {
        // Quantize the origin independently so translating an odd width
        // through a half pixel never resizes or rebuilds the mask.
        let geometry = [
            bounds.left(),
            bounds.top(),
            bounds.size.width,
            bounds.size.height,
            radius,
        ]
        .map(|v| f32::from(v) * scale);
        ensure!(
            scale.is_finite()
                && scale > 0.
                && geometry
                    .iter()
                    .all(|v| v.is_finite() && v.abs() <= 1_000_000.)
        );
        let [x, y, width, height, _] = geometry.map(|v| v.round() as i32);
        ensure!(
            width > 0
                && height > 0
                && width <= 16384
                && height <= 16384
                && i64::from(width) * i64::from(height) <= 16_777_216
                && geometry[4] >= 0.
        );
        let radius = geometry[4].min(width.min(height) as f32 * 0.5);
        Ok(Self {
            x,
            y,
            size: Size {
                width,
                height,
                radius,
            },
        })
    }

    fn bounds(self, scale: f32) -> Bounds<Pixels> {
        let dip = |n: i32| px(n as f32 / scale);
        Bounds::new(
            point(dip(self.x), dip(self.y)),
            size(dip(self.size.width), dip(self.size.height)),
        )
    }

    fn portal_origin(self, placement: Placement, dpi: f64) -> Option<(i32, i32)> {
        let visible = placement.visible()?;
        let pixel = |v: f64| (v as f32 * dpi as f32).round() as i32;
        let x = self.x - pixel(visible.x);
        let y = self.y - pixel(visible.y);
        (x < pixel(visible.width)
            && y < pixel(visible.height)
            && x + self.size.width > 0
            && y + self.size.height > 0)
            .then_some((x, y))
    }

    // GPUI's blockers are rectangular. Use pixel centres on the arcs for
    // mouse, pen, touch and drag. The shadow has no hit region.
    fn inset(self, row: i32) -> i32 {
        let r = self.size.radius;
        let distance = row.min(self.size.height - 1 - row) as f32 + 0.5;
        let dy = (r - distance).max(0.);
        (r - (r * r - dy * dy).max(0.).sqrt()).round() as i32
    }

    pub(super) fn contains(self, point: POINT) -> bool {
        if point.y < self.y || point.y >= self.y + self.size.height {
            return false;
        }
        let inset = self.inset(point.y - self.y);
        point.x >= self.x + inset && point.x < self.x + self.size.width - inset
    }

    fn blockers(self, w: &mut Window) {
        let scale = w.scale_factor();
        let dip = |n: i32| px(n as f32 / scale);
        let mut row = 0;
        let h = self.size.height;
        let arc = self.size.radius.ceil() as i32;
        while row < h {
            let inset = self.inset(row);
            let mut end = row + 1;
            while end < h && self.inset(end) == inset {
                end = if end >= arc && end < h - arc {
                    h - arc
                } else {
                    end + 1
                };
            }
            w.insert_hitbox(
                Bounds::from_corners(
                    point(dip(self.x + inset), dip(self.y + row)),
                    point(dip(self.x + self.size.width - inset), dip(self.y + end)),
                ),
                HitboxBehavior::BlockMouse,
            );
            row = end;
        }
    }
}

/// One floating material card per window. Keep this handle in the owning view.
/// Render the returned div in a window-sized layer. Attach handlers to its
/// children, above the rounded blockers that keep the page from receiving input.
/// Call `hide` on removal. Dropping the handle also releases the opening.
pub struct MaterialCard {
    hwnd: HWND,
    window: gpui::AsyncWindowContext,
    portal: WindowCompositionSurface,
}

impl MaterialCard {
    /// Fails if this HWND has no system material. Leave the choice of a
    /// solid alternative to the caller rather than manufacturing a tint.
    pub fn new(window: &Window, cx: &App) -> Result<Self> {
        let RawWindowHandle::Win32(handle) = HasWindowHandle::window_handle(window)?.as_raw()
        else {
            bail!("Win32 window required")
        };
        let hwnd = HWND(handle.hwnd.get() as _);
        let mut backdrop = DWM_SYSTEMBACKDROP_TYPE::default();
        unsafe {
            DwmGetWindowAttribute(
                hwnd,
                DWMWA_SYSTEMBACKDROP_TYPE,
                std::ptr::from_mut(&mut backdrop).cast(),
                std::mem::size_of_val(&backdrop) as u32,
            )?;
        }
        ensure!(
            matches!(
                backdrop,
                DWMSBT_MAINWINDOW | DWMSBT_TABBEDWINDOW | DWMSBT_TRANSIENTWINDOW
            ),
            "window has no system backdrop"
        );
        let key = hwnd.0 as isize;
        ensure!(
            !CARDS.with_borrow(|cards| cards.contains_key(&key)),
            "window already has a material card"
        );
        // PaintNativeView keeps only the first occurrence of a portal.
        // Give the opening its own empty, hidden portal, never the page id.
        let tree = window.enable_window_composition()?;
        let portal = tree.create_native_surface()?;
        if let Err(error) = portal
            .platform_surface()?
            .set_visible(false)
            .and_then(|_| tree.place_below(portal.id(), tree.base_surface()))
        {
            let _ = tree.remove_surface(portal.id());
            return Err(error);
        }
        CARDS.with_borrow_mut(|cards| cards.insert(key, None));
        Ok(Self {
            hwnd,
            window: window.to_async(cx),
            portal,
        })
    }

    /// Prepare a detached mask before the first interaction, for example
    /// when mounting a reveal affordance. No card is drawn or hit.
    pub fn prepare(&self, window: &Window, bounds: Bounds<Pixels>, radius: Pixels) -> Result<()> {
        ensure!(
            window.window_handle() == self.window.window_handle(),
            "wrong card window"
        );
        ensure!(current(self.hwnd).is_none(), "card already showing");
        let shape = Shape::new(bounds, radius, window.scale_factor())?;
        for page in pointer::pages(self.hwnd) {
            if page.showing()
                && let Some((p, dpi)) = page.geometry.get()
                && shape.portal_origin(p, dpi).is_some()
                && let Some(binding) = page.binding()
            {
                binding.target.try_borrow_mut()?.prepare(shape.size, None)?;
            }
        }
        Ok(())
    }

    /// The bounds and radius are window logical pixels. Re-submit on motion,
    /// content resize or scale change. Only the caller drives animation.
    pub fn show(
        &self,
        window: &Window,
        bounds: Bounds<Pixels>,
        radius: Pixels,
        shadows: Vec<BoxShadow>,
    ) -> Result<Div> {
        ensure!(
            window.window_handle() == self.window.window_handle(),
            "wrong card window"
        );
        let scale = window.scale_factor();
        let shape = Shape::new(bounds, radius, scale)?;
        let bounds = shape.bounds(scale);
        self.set(Some(shape))?;
        let portal = self.portal.clone();
        let cut = canvas(
            move |_, w, _| {
                // The eraser must never route input to a native visual. Register
                // an empty anchor and give only its paint copy the full bounds.
                let marker = w.insert_hitbox(Bounds::default(), HitboxBehavior::Normal);
                shape.blockers(w);
                marker
            },
            move |bounds, mut marker, w, _| {
                marker.bounds = bounds;
                w.paint_composition_cutout(&portal, &marker);
            },
        )
        .absolute()
        .inset_0();
        // Rounded overflow masks the destination-out quad, clearing premultiplied
        // RGB and alpha together, including the inside of the drop shadow.
        Ok(div()
            .absolute()
            .left(bounds.left())
            .top(bounds.top())
            .w(bounds.size.width)
            .h(bounds.size.height)
            .rounded(px(shape.size.radius / scale))
            .shadow(shadows)
            .overflow_hidden()
            .child(cut))
    }

    pub fn hide(&self) -> Result<()> {
        self.set(None)
    }

    #[cfg(feature = "measure-overlay")]
    pub fn geometry(&self, window: &Window) -> Option<[f32; 5]> {
        let shape = current(self.hwnd)?;
        let scale = window.scale_factor();
        Some(
            [
                shape.x as f32,
                shape.y as f32,
                shape.size.width as f32,
                shape.size.height as f32,
                shape.size.radius,
            ]
            .map(|n| n / scale),
        )
    }

    fn set(&self, shape: Option<Shape>) -> Result<()> {
        let old = current(self.hwnd);
        if shape == old {
            return Ok(());
        }
        let pages = pointer::pages(self.hwnd);
        let apply = |shape| -> Result<()> {
            for page in &pages {
                if page.showing()
                    && let Some(binding) = page.binding()
                    && let Some((p, dpi)) = page.geometry.get()
                {
                    binding.target.try_borrow_mut()?.apply_card(shape, p, dpi)?;
                }
            }
            Ok(())
        };
        if let Err(error) = apply(shape) {
            let _ = apply(old);
            return Err(error);
        }
        CARDS.with_borrow_mut(|cards| cards.insert(self.hwnd.0 as isize, shape));
        Ok(())
    }
}

impl Drop for MaterialCard {
    fn drop(&mut self) {
        CARDS.with_borrow_mut(|cards| cards.remove(&(self.hwnd.0 as isize)));
        for page in pointer::pages(self.hwnd) {
            if let Some(binding) = page.binding()
                && let Ok(mut target) = binding.target.try_borrow_mut()
                && let Err(error) = target.release_card()
            {
                eprintln!("page-surface: cannot restore page: {error:#}");
            }
        }
        let id = self.portal.id();
        self.window
            .spawn(async move |cx| {
                let _ = cx.update(|w, _| {
                    if let Err(error) = w
                        .enable_window_composition()
                        .and_then(|tree| tree.remove_surface(id))
                    {
                        eprintln!("page-surface: cannot remove card portal: {error:#}");
                    }
                    w.refresh();
                });
            })
            .detach();
    }
}

// GPUI's DCompositionCreateDevice cannot create filter effects. Keep the
// Device3 visual itself alive across the device boundary. Dropping its last
// local reference after AddVisual disconnects the entire filtered subtree.
//
// portal -> destination-out(translated mask) -> inner -> WebView2
//
// The inner visual belongs to GPUI so attaching and restoring the live page
// still happen together with the base cutout in the window's commit.
pub(super) struct Mask {
    device: IDCompositionDevice3,
    filter: IDCompositionVisual2,
    translation: IDCompositionAffineTransform2DEffect,
    inner: IDCompositionVisual,
    surface: IDCompositionSurface,
    size: Size,
    origin: Option<(i32, i32)>,
}

fn filter_device(device: &IDCompositionDevice) -> Result<IDCompositionDevice3> {
    unsafe {
        // Borrow the portal's actual DXGI device, including after GPU recovery.
        let probe = device.CreateSurface(
            1,
            1,
            DXGI_FORMAT_B8G8R8A8_UNORM,
            DXGI_ALPHA_MODE_PREMULTIPLIED,
        )?;
        let surface: IDXGISurface = probe.BeginDraw(None, &mut POINT::default())?;
        let dxgi = surface.GetDevice::<IDXGIDevice>();
        drop(surface);
        probe.EndDraw()?;
        let d2d = D2D1CreateDevice(&dxgi?, None)?;
        let desktop: IDCompositionDesktopDevice = DCompositionCreateDevice3(&d2d)?;
        Ok(desktop.cast()?)
    }
}

impl Mask {
    fn paint(device: &IDCompositionDevice3, size: Size) -> Result<IDCompositionSurface> {
        unsafe {
            let surface = device.CreateSurface(
                size.width as u32,
                size.height as u32,
                DXGI_FORMAT_B8G8R8A8_UNORM,
                DXGI_ALPHA_MODE_PREMULTIPLIED,
            )?;
            let mut offset = POINT::default();
            let dc: ID2D1DeviceContext = surface.BeginDraw(None, &mut offset)?;
            let painted = (|| -> Result<()> {
                dc.SetDpi(96., 96.);
                dc.Clear(None);
                let brush = dc.CreateSolidColorBrush(
                    &D2D1_COLOR_F {
                        a: 1.,
                        ..Default::default()
                    },
                    None,
                )?;
                dc.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: offset.x as f32,
                            top: offset.y as f32,
                            right: (offset.x + size.width) as f32,
                            bottom: (offset.y + size.height) as f32,
                        },
                        radiusX: size.radius,
                        radiusY: size.radius,
                    },
                    &brush,
                );
                Ok(())
            })();
            drop(dc);
            surface.EndDraw()?;
            painted?;
            Ok(surface)
        }
    }

    fn new(portal: &IDCompositionDevice, size: Size) -> Result<Self> {
        let device = filter_device(portal)?;
        let surface = Self::paint(&device, size)?;
        unsafe {
            let translation = device.CreateAffineTransform2DEffect()?;
            translation.SetInput(0, &surface, 0)?;
            let cut = device.CreateCompositeEffect()?;
            cut.SetMode(D2D1_COMPOSITE_MODE_DESTINATION_OUT)?;
            cut.SetInput(0, None, 0)?; // the live visual subtree
            cut.SetInput(1, &translation, 0)?;
            let filter = device.CreateVisual()?;
            let inner = portal.CreateVisual()?;
            filter.SetEffect(&cut)?;
            filter.AddVisual(&inner, true, None)?;
            device.Commit()?;
            Ok(Self {
                device,
                filter,
                translation,
                inner,
                surface,
                size,
                origin: None,
            })
        }
    }

    fn update(&mut self, size: Size, origin: Option<(i32, i32)>) -> Result<()> {
        // A resize can be the last frame before idle. Replacing the filter
        // would commit it with an empty inner visual on one device, then
        // reparent the page on another. Keep the live subtree attached and
        // publish the new mask pixels and position in one filter commit.
        let next = (size != self.size)
            .then(|| Self::paint(&self.device, size))
            .transpose()?;
        let moved = origin != self.origin;
        if next.is_none() && !moved {
            return Ok(());
        }
        let matrix = |(x, y): (i32, i32)| Matrix3x2 {
            M11: 1.,
            M22: 1.,
            M31: x as f32,
            M32: y as f32,
            ..Default::default()
        };
        unsafe {
            if let Some(surface) = &next {
                self.translation.SetInput(0, surface, 0)?;
            }
            let result = (|| -> windows_core::Result<()> {
                if moved && let Some(point) = origin {
                    self.translation.SetTransformMatrix(&matrix(point))?;
                }
                self.device.Commit()
            })();
            if let Err(error) = result {
                // A failed batch can still be pending at the next Commit.
                let _ = self.translation.SetInput(0, &self.surface, 0);
                if let Some(point) = self.origin {
                    let _ = self.translation.SetTransformMatrix(&matrix(point));
                }
                return Err(error.into());
            }
        }
        if let Some(surface) = next {
            self.surface = surface;
            self.size = size;
        }
        Ok(())
    }
}

impl Target {
    #[cfg(feature = "measure-overlay")]
    pub(super) fn masked(&self) -> bool {
        self.attached().is_some()
    }

    fn attached(&self) -> Option<&Mask> {
        self.mask.as_ref().filter(|m| m.origin.is_some())
    }

    pub(super) fn root(&self) -> &IDCompositionVisual {
        self.attached().map_or(&self.child, |m| &m.filter)
    }

    fn restore(&mut self) -> Result<()> {
        if let Some(mask) = self.mask.as_mut().filter(|m| m.origin.is_some()) {
            unsafe {
                mask.inner.RemoveVisual(&self.child)?;
                if let Err(error) = self.parent.AddVisual(&self.child, true, None) {
                    let _ = mask.inner.AddVisual(&self.child, true, None);
                    return Err(error.into());
                }
                mask.origin = None;
                self.parent.RemoveVisual(&mask.filter)?;
            }
        }
        Ok(())
    }

    fn prepare(&mut self, size: Size, origin: Option<(i32, i32)>) -> Result<()> {
        let mask = match &mut self.mask {
            Some(mask) => mask,
            None => self.mask.insert(Mask::new(&self.device, size)?),
        };
        mask.update(size, origin)
    }

    pub(super) fn release_card(&mut self) -> Result<()> {
        self.restore()?;
        self.mask = None;
        Ok(())
    }

    pub(super) fn apply_card(
        &mut self,
        shape: Option<Shape>,
        p: Placement,
        dpi: f64,
    ) -> Result<()> {
        let Some(shape) = shape else {
            return self.restore();
        };
        let Some((x, y)) = shape.portal_origin(p, dpi) else {
            return self.restore();
        };
        self.prepare(shape.size, Some((x, y)))?;
        let mask = self.mask.as_mut().context("missing card mask")?;
        if mask.origin.is_none() {
            unsafe {
                self.parent.AddVisual(&mask.filter, true, None)?;
                if let Err(error) = self.parent.RemoveVisual(&self.child) {
                    let _ = self.parent.RemoveVisual(&mask.filter);
                    return Err(error.into());
                }
                if let Err(error) = mask.inner.AddVisual(&self.child, true, None) {
                    let _ = self.parent.AddVisual(&self.child, true, None);
                    let _ = self.parent.RemoveVisual(&mask.filter);
                    return Err(error.into());
                }
            }
        }
        mask.origin = Some((x, y));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settled_resize_keeps_the_live_page_in_the_same_visual_tree() -> Result<()> {
        use windows::Win32::Graphics::{
            Direct3D::D3D_DRIVER_TYPE_WARP,
            Direct3D11::{D3D11CreateDevice, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION},
        };

        // Exercise both composition devices without a window or a browser.
        let mut target = unsafe {
            let mut d3d = None;
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_WARP,
                Default::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut d3d),
                None,
                None,
            )?;
            let dxgi = d3d.context("missing WARP device")?.cast::<IDXGIDevice>()?;
            let device: IDCompositionDevice = DCompositionCreateDevice(&dxgi)?;
            Target::from_portal(device.CreateVisual()?, device)?
        };
        let bounds = Rect::new(8., 52., 1264., 760.);
        let page = Placement {
            bounds,
            clip: bounds,
            laid: None,
            radius: 8.,
            round: Round::Foot,
            scale: 1.,
            order: 0,
            under: None,
        };
        target.place(page, 1.25, None)?;
        let card = |x, height| {
            Shape::new(
                Bounds::new(point(px(x), px(8.)), size(px(252.), px(height))),
                px(20.),
                1.25,
            )
        };
        let mut present = |shape| -> Result<_> {
            target.apply_card(shape, page, 1.25)?;
            unsafe { target.device.Commit()? };
            Ok((
                target.root().as_raw(),
                target.attached().map(|mask| mask.surface.as_raw()),
            ))
        };
        let closed = present(None)?;
        let sliding = present(Some(card(-113.6, 182.)?))?;
        assert_ne!(sliding.0, closed.0);
        assert_eq!(present(Some(card(8., 182.)?))?, sliding);
        let tall = present(Some(card(8., 332.)?))?;
        assert_eq!(tall.0, sliding.0);
        assert_ne!(tall.1, sliding.1);
        assert_eq!(present(Some(card(8., 332.)?))?, tall);
        let short = present(Some(card(8., 182.)?))?;
        assert_eq!(short.0, tall.0);
        assert_ne!(short.1, tall.1);
        assert_eq!(present(Some(card(-113.6, 182.)?))?, short);
        assert_eq!(present(None)?, closed);
        Ok(())
    }

    #[test]
    fn rounded_hits_leave_the_corner_and_the_retracted_foot_to_the_page() {
        let card = |height| {
            Shape::new(
                Bounds::new(point(px(8.), px(8.)), size(px(252.), px(height))),
                px(20.),
                1.25,
            )
            .unwrap()
        };
        let tall = card(332.);
        assert!(!tall.contains(POINT { x: 11, y: 11 }));
        assert!(tall.contains(POINT { x: 35, y: 10 }));
        assert!(tall.contains(POINT { x: 324, y: 100 }));
        assert!(!tall.contains(POINT { x: 325, y: 100 }));
        assert!(!tall.contains(POINT { x: 324, y: 424 }));
        let extra = POINT { x: 100, y: 300 };
        assert!(tall.contains(extra));
        assert!(!card(182.).contains(extra));
    }

    #[test]
    fn sliding_offscreen_does_not_round_the_clipped_side() {
        let card = Shape::new(
            Bounds::new(point(px(-224.), px(8.)), size(px(252.), px(182.))),
            px(20.),
            1.5,
        )
        .unwrap();
        assert!(card.contains(POINT { x: 0, y: 12 }));
        assert!(!card.contains(POINT { x: 41, y: 12 }));
        assert!(card.contains(POINT { x: 41, y: 101 }));
    }

    #[test]
    fn invalid_masks_are_refused_before_allocating_a_surface() {
        for (height, radius) in [(0., 0.), (f32::NAN, 1.), (12., -1.), (100_000., 8.)] {
            let bounds = Bounds::new(point(px(0.), px(0.)), size(px(80.), px(height)));
            assert!(Shape::new(bounds, px(radius), 1.25).is_err());
        }
    }
}
