//! A transparent opening through both the GPUI base and every live page.
//! The HWND already has its system backdrop. Sampling the visual behind
//! the card would pick up the document instead.
use super::*;
use gpui::{canvas, BoxShadow, HitboxBehavior, Pixels};
use std::collections::HashMap;
use windows::Win32::Graphics::{
    Direct2D::{
        Common::{
            D2D1_COLOR_F, D2D1_COMPOSITE_MODE_DESTINATION_OUT, D2D1_COMPOSITE_MODE_SOURCE_OVER,
            D2D_RECT_F,
        },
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

// Slots are stable across frames. Paint back to front, hit test front to back.
const SLOTS: usize = 8;
const MAX_MASK_PIXELS: i64 = 16_777_216;
type Stack = [Option<Shape>; SLOTS];
const EMPTY: Stack = [None; SLOTS];

#[cfg(all(debug_assertions, feature = "check-app", feature = "measure"))]
thread_local! {
    static DAY: std::cell::Cell<Option<(bool, u64)>> = const { std::cell::Cell::new(None) };
}

thread_local! {
    // A newly bound or recovered page needs the cut even when the owner
    // of the card is a cached GPUI view and is not rendering this frame.
    static CARDS: RefCell<HashMap<isize, Stack>> = RefCell::default();
}

pub(super) fn current(hwnd: HWND) -> Stack {
    CARDS.with_borrow(|cards| cards.get(&(hwnd.0 as isize)).copied().unwrap_or(EMPTY))
}

pub(super) fn hit(hwnd: HWND, point: POINT) -> Option<usize> {
    CARDS.with_borrow(|cards| topmost(cards.get(&(hwnd.0 as isize))?, point))
}

fn topmost(stack: &Stack, point: POINT) -> Option<usize> {
    stack
        .iter()
        .rposition(|s| s.is_some_and(|s| s.contains(point)))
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
    #[cfg(all(debug_assertions, feature = "check-app", feature = "measure"))]
    field: bool,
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
                && i64::from(width) * i64::from(height) <= MAX_MASK_PIXELS
                && geometry[4] >= 0.
        );
        let radius = geometry[4].min(width.min(height) as f32 * 0.5);
        Ok(Self {
            x,
            y,
            #[cfg(all(debug_assertions, feature = "check-app", feature = "measure"))]
            field: false,
            size: Size {
                width,
                height,
                radius,
            },
        })
    }

    // The frame snaps each edge independently, unlike a translating card.
    // Hide the top arcs above the canvas and the caption's right arcs past it.
    fn hanging(bounds: Bounds<Pixels>, radius: Pixels, scale: f32, caption: bool) -> Result<Self> {
        let snap = |v: Pixels| px((f32::from(v) * scale).round() / scale);
        let top = snap(bounds.top()) - snap(radius);
        let mut right = snap(bounds.right());
        if caption {
            right += snap(radius);
        }
        let bounds = Bounds::from_corners(
            point(snap(bounds.left()), top),
            point(right, snap(bounds.bottom())),
        );
        Self::new(bounds, radius, scale)
    }

    fn pixels(self) -> i64 {
        i64::from(self.size.width) * i64::from(self.size.height)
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

/// A window-relative sibling. Higher z values cover lower ones. Keep interactive
/// children inside the rounded body and use `hit_test` for full-bleed handlers.
pub struct MaterialLayer {
    pub z: usize,
    pub bounds: Bounds<Pixels>,
    pub radius: Pixels,
    pub shadows: Vec<BoxShadow>,
    pub content: gpui::AnyElement,
}

/// Owns one window's material openings. Submit the complete stack in a
/// window-sized layer. Omitted slots close. Drop releases every portal.
pub struct MaterialCard {
    hwnd: HWND,
    window: gpui::AsyncWindowContext,
    portals: RefCell<[Option<WindowCompositionSurface>; SLOTS]>,
}

impl MaterialCard {
    /// Count intersections with the field. Keep the original stack for hit testing.
    #[cfg(all(debug_assertions, feature = "check-app", feature = "measure"))]
    pub fn measure_field(enabled: Option<bool>) {
        DAY.set(enabled.map(|on| (on, 0)));
    }

    #[cfg(all(debug_assertions, feature = "check-app", feature = "measure"))]
    pub fn field_intersections() -> u64 {
        let Some((on, count)) = DAY.get() else {
            return 0;
        };
        DAY.set(Some((on, 0)));
        count
    }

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
            "window already has a material stack"
        );
        let owner = Self {
            hwnd,
            window: window.to_async(cx),
            portals: RefCell::new(std::array::from_fn(|_| None)),
        };
        CARDS.with_borrow_mut(|cards| cards.insert(key, EMPTY));
        Ok(owner)
    }

    fn portal(&self, window: &Window, z: usize) -> Result<WindowCompositionSurface> {
        if let Some(portal) = &self.portals.borrow()[z] {
            return Ok(portal.clone());
        }
        // PaintNativeView keeps only the first occurrence of a portal.
        // Each opening needs a distinct hidden portal, never the page id.
        let tree = window.enable_window_composition()?;
        let portal = tree.create_native_surface()?;
        if let Err(error) = portal
            .platform_surface()
            .and_then(|surface| surface.set_visible(false))
            .and_then(|_| tree.place_below(portal.id(), tree.base_surface()))
        {
            let _ = tree.remove_surface(portal.id());
            return Err(error);
        }
        self.portals.borrow_mut()[z] = Some(portal.clone());
        Ok(portal)
    }

    /// The topmost rounded body at a logical window point. Shadows never hit.
    pub fn hit_test(&self, window: &Window, position: gpui::Point<Pixels>) -> Option<usize> {
        if window.window_handle() != self.window.window_handle() {
            return None;
        }
        let pixel = |v: Pixels| (f32::from(v) * window.scale_factor()).round() as i32;
        hit(
            self.hwnd,
            POINT {
                x: pixel(position.x),
                y: pixel(position.y),
            },
        )
    }

    /// Prepare a detached mask before the first interaction, for example
    /// when mounting a reveal affordance. No card is drawn or hit.
    pub fn prepare(&self, window: &Window, bounds: Bounds<Pixels>, radius: Pixels) -> Result<()> {
        ensure!(
            window.window_handle() == self.window.window_handle(),
            "wrong card window"
        );
        ensure!(current(self.hwnd) == EMPTY, "card already showing");
        let shape = Shape::new(bounds, radius, window.scale_factor())?;
        self.portal(window, 0)?;
        let mut stack = EMPTY;
        stack[0] = Some(shape);
        for page in pointer::pages(self.hwnd) {
            if page.showing()
                && let Some((p, dpi)) = page.geometry.get()
                && shape.portal_origin(p, dpi).is_some()
                && let Some(binding) = page.binding()
            {
                binding
                    .target
                    .try_borrow_mut()?
                    .prepare(&local(stack, p, dpi))?;
            }
        }
        Ok(())
    }

    /// The window already erases its own frame in the base scene. Cut the
    /// same openings through the native pages without adding another element
    /// or registering a second input target. Extend the top arcs above the
    /// canvas so that only the two bottom corners round into the page. The
    /// piece hangs from the field, so its arcs lie inside the field.
    pub fn cut_frame(
        &self,
        window: &Window,
        field: Bounds<Pixels>,
        piece: Option<Bounds<Pixels>>,
        caption: Option<Bounds<Pixels>>,
        radius: Pixels,
    ) -> Result<()> {
        ensure!(window.window_handle() == self.window.window_handle());
        let mut stack = EMPTY;
        let mut pixels = 0;
        for (z, bounds) in [Some(field), caption, piece].into_iter().enumerate() {
            let Some(bounds) = bounds.filter(|b| !b.is_empty()) else {
                continue;
            };
            let shape = Shape::hanging(bounds, radius, window.scale_factor(), z == 1)?;
            #[cfg(all(debug_assertions, feature = "check-app", feature = "measure"))]
            let shape = Shape {
                field: z == 0 && DAY.get().is_some(),
                ..shape
            };
            pixels += shape.pixels();
            ensure!(pixels <= MAX_MASK_PIXELS, "frame exceeds pixel budget");
            stack[z] = Some(shape);
        }
        self.set(stack)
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
        let mut stack = EMPTY;
        stack[0] = Some(shape);
        let portal = self.portal(window, 0)?;
        self.set(stack)?;
        Ok(Self::body(shape, scale, portal, shadows))
    }

    /// Slots 0..8 are back to front, independent of submission order.
    /// Validate the entire frame before changing any page.
    pub fn show_layers(&self, window: &Window, mut layers: Vec<MaterialLayer>) -> Result<Div> {
        ensure!(
            window.window_handle() == self.window.window_handle(),
            "wrong card window"
        );
        ensure!(layers.len() <= SLOTS, "too many material layers");
        let scale = window.scale_factor();
        let mut stack = EMPTY;
        layers.sort_unstable_by_key(|layer| layer.z);
        let mut pixels = 0;
        for layer in &layers {
            let z = layer.z;
            ensure!(z < SLOTS && stack[z].is_none(), "invalid material slot");
            let shape = Shape::new(layer.bounds, layer.radius, scale)?;
            pixels += shape.pixels();
            ensure!(
                pixels <= MAX_MASK_PIXELS,
                "material stack exceeds pixel budget"
            );
            stack[z] = Some(shape);
        }
        let mut group = div().absolute().inset_0();
        for layer in layers {
            let shape = stack[layer.z].context("missing material slot")?;
            let portal = self.portal(window, layer.z)?;
            group =
                group.child(Self::body(shape, scale, portal, layer.shadows).child(layer.content));
        }
        self.set(stack)?;
        Ok(group)
    }

    fn body(
        shape: Shape,
        scale: f32,
        portal: WindowCompositionSurface,
        shadows: Vec<BoxShadow>,
    ) -> Div {
        let bounds = shape.bounds(scale);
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
        div()
            .absolute()
            .left(bounds.left())
            .top(bounds.top())
            .w(bounds.size.width)
            .h(bounds.size.height)
            .rounded(px(shape.size.radius / scale))
            .shadow(shadows)
            .overflow_hidden()
            .child(cut)
    }

    pub fn hide(&self) -> Result<()> {
        self.set(EMPTY)
    }

    #[cfg(feature = "measure-overlay")]
    pub fn geometry(&self, window: &Window) -> Option<[f32; 5]> {
        self.layer_geometry(window, 0)
    }

    #[cfg(feature = "measure-overlay")]
    pub fn layer_geometry(&self, window: &Window, z: usize) -> Option<[f32; 5]> {
        let shape = current(self.hwnd).get(z).copied().flatten()?;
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

    fn set(&self, shape: Stack) -> Result<()> {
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
        let ids = self
            .portals
            .get_mut()
            .iter()
            .flatten()
            .map(WindowCompositionSurface::id)
            .collect::<Vec<_>>();
        if ids.is_empty() {
            return;
        }
        self.window
            .spawn(async move |cx| {
                let _ = cx.update(|w, _| {
                    for id in ids {
                        if let Err(error) = w
                            .enable_window_composition()
                            .and_then(|tree| tree.remove_surface(id))
                        {
                            eprintln!("page-surface: cannot remove card portal: {error:#}");
                        }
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
// portal -> destination-out(union of translated masks) -> inner -> WebView2
//
// The inner visual belongs to GPUI so attaching and restoring the live page
// still happen together with the base cutout in the window's commit.
pub(super) struct Mask {
    device: IDCompositionDevice3,
    filter: IDCompositionVisual2,
    inner: IDCompositionVisual,
    cut: IDCompositionCompositeEffect,
    parts: [Option<Part>; SLOTS],
    attached: bool,
    #[cfg(feature = "measure-overlay")]
    rebuilds: u64,
    #[cfg(feature = "measure-overlay")]
    translations: u64,
}

struct Part {
    translation: IDCompositionAffineTransform2DEffect,
    surface: IDCompositionSurface,
    shape: Shape,
}

fn local(stack: Stack, placement: Placement, dpi: f64) -> Stack {
    stack.map(|slot| {
        let shape = slot?;
        let (x, y) = shape.portal_origin(placement, dpi)?;
        Some(Shape { x, y, ..shape })
    })
}

fn matrix(shape: Shape) -> Matrix3x2 {
    Matrix3x2 {
        M11: 1.,
        M22: 1.,
        M31: shape.x as f32,
        M32: shape.y as f32,
        ..Default::default()
    }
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
    #[cfg(all(debug_assertions, feature = "check-app", feature = "measure"))]
    pub(super) fn surface_bytes(&self) -> usize {
        self.parts
            .iter()
            .flatten()
            .map(|part| {
                let size = part.shape.size;
                size.width as usize * size.height as usize * 4
            })
            .sum()
    }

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

    fn new(portal: &IDCompositionDevice, stack: &Stack) -> Result<Self> {
        let device = filter_device(portal)?;
        unsafe {
            let filter = device.CreateVisual()?;
            let inner = portal.CreateVisual()?;
            let (cut, parts) = Self::graph(&device, stack, &std::array::from_fn(|_| None))?;
            filter.SetEffect(&cut)?;
            filter.AddVisual(&inner, true, None)?;
            device.Commit()?;
            Ok(Self {
                device,
                filter,
                inner,
                cut,
                parts,
                attached: false,
                #[cfg(feature = "measure-overlay")]
                rebuilds: 1,
                #[cfg(feature = "measure-overlay")]
                translations: 0,
            })
        }
    }

    // Only the destination is the live subtree. Combine the finite masks
    // first so overlap removes alpha once and never exposes the page again.
    fn graph(
        device: &IDCompositionDevice3,
        stack: &Stack,
        old: &[Option<Part>; SLOTS],
    ) -> Result<(IDCompositionCompositeEffect, [Option<Part>; SLOTS])> {
        let mut parts = std::array::from_fn(|_| None);
        let mut union: Option<IUnknown> = None;
        unsafe {
            for (z, slot) in stack.iter().enumerate() {
                let Some(shape) = *slot else { continue };
                let surface = match &old[z] {
                    Some(part) if part.shape.size == shape.size => part.surface.clone(),
                    _ => Self::paint(device, shape.size)?,
                };
                let translation = device.CreateAffineTransform2DEffect()?;
                translation.SetInput(0, &surface, 0)?;
                translation.SetTransformMatrix(&matrix(shape))?;
                union = Some(if let Some(prev) = union {
                    let combine = device.CreateCompositeEffect()?;
                    combine.SetMode(D2D1_COMPOSITE_MODE_SOURCE_OVER)?;
                    combine.SetInput(0, &prev, 0)?;
                    combine.SetInput(1, &translation, 0)?;
                    combine.cast()?
                } else {
                    translation.cast()?
                });
                parts[z] = Some(Part {
                    translation,
                    surface,
                    shape,
                });
            }
            let cut = device.CreateCompositeEffect()?;
            cut.SetMode(D2D1_COMPOSITE_MODE_DESTINATION_OUT)?;
            cut.SetInput(0, None, 0)?;
            cut.SetInput(1, &union.context("empty material mask")?, 0)?;
            Ok((cut, parts))
        }
    }

    fn update(&mut self, stack: &Stack) -> Result<()> {
        // A resize can be the last frame before idle. Swap only the effect,
        // never the visual holding the page across the two devices.
        if self
            .parts
            .iter()
            .zip(stack)
            .any(|(part, slot)| part.as_ref().map(|p| p.shape.size) != slot.map(|s| s.size))
        {
            let (cut, parts) = Self::graph(&self.device, stack, &self.parts)?;
            unsafe {
                self.filter.SetEffect(&cut)?;
                if let Err(error) = self.device.Commit() {
                    let _ = self.filter.SetEffect(&self.cut);
                    return Err(error.into());
                }
            }
            #[cfg(feature = "measure-overlay")]
            {
                self.rebuilds += 1;
            }
            self.cut = cut;
            self.parts = parts;
            return Ok(());
        }

        // Motion changes only matrices, together in one commit per page.
        let mut moved = false;
        let result = (|| -> windows_core::Result<()> {
            for (part, slot) in self.parts.iter().zip(stack) {
                if let (Some(part), Some(shape)) = (part, slot)
                    && part.shape != *shape
                {
                    moved = true;
                    unsafe { part.translation.SetTransformMatrix(&matrix(*shape))? };
                }
            }
            if moved {
                unsafe { self.device.Commit()? };
            }
            Ok(())
        })();
        if let Err(error) = result {
            // A failed batch can still be pending at the next Commit.
            for part in self.parts.iter().flatten() {
                unsafe {
                    let _ = part.translation.SetTransformMatrix(&matrix(part.shape));
                }
            }
            return Err(error.into());
        }
        if moved {
            #[cfg(feature = "measure-overlay")]
            {
                self.translations += 1;
            }
            for (part, slot) in self.parts.iter_mut().zip(stack) {
                if let (Some(part), Some(shape)) = (part, slot) {
                    part.shape = *shape;
                }
            }
        }
        Ok(())
    }
}

impl Target {
    #[cfg(feature = "measure-overlay")]
    pub(super) fn masked(&self) -> bool {
        self.attached().is_some()
    }

    #[cfg(feature = "measure-overlay")]
    pub(super) fn mask_activity(&self) -> [u64; 2] {
        self.mask
            .as_ref()
            .map_or([0, 0], |m| [m.rebuilds, m.translations])
    }

    fn attached(&self) -> Option<&Mask> {
        self.mask.as_ref().filter(|m| m.attached)
    }

    pub(super) fn root(&self) -> &IDCompositionVisual {
        self.attached().map_or(&self.child, |m| &m.filter)
    }

    fn restore(&mut self) -> Result<()> {
        if let Some(mask) = self.mask.as_mut().filter(|m| m.attached) {
            unsafe {
                mask.inner.RemoveVisual(&self.child)?;
                if let Err(error) = self.parent.AddVisual(&self.child, true, None) {
                    let _ = mask.inner.AddVisual(&self.child, true, None);
                    return Err(error.into());
                }
                if let Err(error) = self.parent.RemoveVisual(&mask.filter) {
                    let _ = self.parent.RemoveVisual(&self.child);
                    let _ = mask.inner.AddVisual(&self.child, true, None);
                    return Err(error.into());
                }
                mask.attached = false;
            }
        }
        Ok(())
    }

    fn prepare(&mut self, stack: &Stack) -> Result<()> {
        match &mut self.mask {
            Some(mask) => mask.update(stack),
            None => {
                self.mask = Some(Mask::new(&self.device, stack)?);
                Ok(())
            }
        }
    }

    pub(super) fn release_card(&mut self) -> Result<()> {
        self.restore()?;
        self.mask = None;
        Ok(())
    }

    pub(super) fn decorate(&mut self, hwnd: HWND, p: Placement, dpi: f64) {
        if self.apply_card(current(hwnd), p, dpi).is_err() {
            let _ = self.release_card();
            // Let the next frame choose its opaque fallback.
            CARDS.with_borrow_mut(|cards| {
                if let Some(stack) = cards.get_mut(&(hwnd.0 as isize)) {
                    *stack = EMPTY;
                }
            });
        }
    }

    pub(super) fn apply_card(&mut self, stack: Stack, p: Placement, dpi: f64) -> Result<()> {
        let stack = local(stack, p, dpi);
        #[cfg(all(debug_assertions, feature = "check-app", feature = "measure"))]
        let stack = {
            let mut visual = stack;
            if let Some((on, count)) = DAY.get()
                && stack[0].is_some_and(|shape| shape.field)
            {
                DAY.set(Some((on, count + 1)));
                if !on {
                    visual[0] = None;
                }
            }
            visual
        };
        if stack == EMPTY {
            return self.restore();
        }
        self.prepare(&stack)?;
        let mask = self.mask.as_mut().context("missing card mask")?;
        if !mask.attached {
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
        mask.attached = true;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_edges_match_the_opening_at_fractional_scale() -> Result<()> {
        let bounds = Bounds::new(point(px(10.), px(8.)), size(px(101.), px(41.)));
        for scale in [1., 1.25, 1.5] {
            let field = Shape::hanging(bounds, px(12.), scale, false)?;
            let caption = Shape::hanging(bounds, px(12.), scale, true)?;
            let x = (111. * scale).round() as i32 - 1;
            let y = (49. * scale).round() as i32 - 1;
            assert!(field.contains(POINT {
                x,
                y: (8. * scale) as i32
            }));
            assert!(!field.contains(POINT {
                x: x + 1,
                y: (8. * scale) as i32
            }));
            assert!(!field.contains(POINT { x, y }));
            assert!(caption.contains(POINT { x, y }));
            assert!(!caption.contains(POINT { x, y: y + 1 }));
        }
        Ok(())
    }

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
            within: None,
            room: None,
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
        let mut prepared = EMPTY;
        prepared[0] = Some(card(8., 182.)?);
        target.prepare(&local(prepared, page, 1.25))?;
        assert!(target.attached().is_none());
        let prepared_surface = target.mask.as_ref().unwrap().parts[0]
            .as_ref()
            .unwrap()
            .surface
            .as_raw();
        let mut present = |shape| -> Result<_> {
            let mut stack = EMPTY;
            stack[0] = shape;
            target.apply_card(stack, page, 1.25)?;
            unsafe { target.device.Commit()? };
            Ok((
                target.root().as_raw(),
                target
                    .attached()
                    .map(|mask| mask.parts[0].as_ref().unwrap().surface.as_raw()),
            ))
        };
        let closed = present(None)?;
        let sliding = present(Some(card(-113.6, 182.)?))?;
        assert_ne!(sliding.0, closed.0);
        assert_eq!(sliding.1, Some(prepared_surface));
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

        let mut layers = EMPTY;
        layers[0] = Some(card(8., 182.)?);
        layers[3] = Some(card(204., 104.)?);
        layers[1] = Some(card(900., 332.)?);
        target.apply_card(layers, page, 1.25)?;
        unsafe { target.device.Commit()? };
        let surface = |t: &Target, z: usize| {
            t.attached().unwrap().parts[z]
                .as_ref()
                .unwrap()
                .surface
                .as_raw()
        };
        assert_eq!(Some(surface(&target, 0)), short.1);
        let agent = surface(&target, 1);
        layers[0] = None;
        layers[3] = Some(card(210., 152.)?);
        target.apply_card(layers, page, 1.25)?;
        unsafe { target.device.Commit()? };
        assert_eq!(surface(&target, 1), agent);
        assert_eq!(target.root().as_raw(), short.0);
        layers[3] = None;
        target.apply_card(layers, page, 1.25)?;
        assert_eq!(surface(&target, 1), agent);
        target.apply_card(EMPTY, page, 1.25)?;
        unsafe { target.device.Commit()? };
        assert_eq!(target.root().as_raw(), closed.0);
        Ok(())
    }

    #[test]
    fn each_page_only_cuts_intersecting_layers_in_its_own_coordinates() {
        let bounds = Rect::new(280., 52., 600., 720.);
        let page = Placement {
            bounds,
            clip: bounds,
            within: None,
            room: None,
            laid: None,
            radius: 8.,
            round: Round::Foot,
            scale: 1.,
            order: 0,
            under: None,
        };
        let mut stack = EMPTY;
        for (z, x) in [(0, 8.), (1, 900.), (2, 230.)] {
            stack[z] = Some(
                Shape::new(
                    Bounds::new(point(px(x), px(84.)), size(px(200.), px(46.))),
                    px(8.),
                    1.25,
                )
                .unwrap(),
            );
        }
        let cuts = local(stack, page, 1.25);
        assert!(cuts[0].is_none() && cuts[1].is_none());
        let tip = cuts[2].unwrap();
        assert_eq!((tip.x, tip.y), (-62, 40));
        assert!(tip.contains(POINT { x: 0, y: 40 }));
        assert!(!tip.contains(POINT { x: 188, y: 50 }));
    }

    #[test]
    fn top_shape_wins_except_at_the_empty_corner_and_shadow() {
        let shape = |x, y, radius| {
            Shape::new(
                Bounds::new(point(px(x), px(y)), size(px(120.), px(80.))),
                px(radius),
                1.25,
            )
            .unwrap()
        };
        let mut stack = EMPTY;
        stack[0] = Some(shape(8., 8., 12.));
        stack[5] = Some(shape(96., 32., 16.));
        assert_eq!(topmost(&stack, POINT { x: 120, y: 40 }), Some(0));
        assert_eq!(topmost(&stack, POINT { x: 140, y: 60 }), Some(5));
        assert_eq!(topmost(&stack, POINT { x: 200, y: 60 }), Some(5));
        assert_eq!(topmost(&stack, POINT { x: 270, y: 60 }), None);
        stack[5] = None;
        assert_eq!(topmost(&stack, POINT { x: 140, y: 60 }), Some(0));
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
