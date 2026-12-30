//! The desktop under the two pieces. Trim before the swap and grow after it.

mod notices;

use std::cell::Cell;
use std::rc::Rc;

use gpui::{Context, Pixels, Subscription, Task, UnderlayPhase, Window};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows::core::Interface as _;
use windows::Win32::{
    Foundation::HWND,
    Graphics::{
        Dwm::{DwmSetWindowAttribute, DWMWA_USE_HOSTBACKDROPBRUSH},
        Gdi::{CombineRgn, CreateRoundRectRgn, DeleteObject, SetWindowRgn, RGN_ERROR, RGN_OR},
    },
    System::WinRT::Composition::ICompositorDesktopInterop,
};
use windows::UI::Composition::{
    CompositionRoundedRectangleGeometry, Compositor, ContainerVisual, Core::CompositorController,
    Desktop::DesktopWindowTarget, SpriteVisual,
};
use windows_numerics::{Vector2, Vector3};
use zephium_host::cards::CompositionQueue;
use zephium_ui::parts::launcher::window_outlines;

use super::Launcher;
use notices::{Notices, Popup};

pub(super) struct Backdrop {
    hwnd: HWND,
    generation: Option<u64>,
    last: Option<[Shape; 2]>,
    live: Option<Live>,
}

struct Live {
    _changes: Task<()>,
    _visibility: Subscription,
    tree: Option<Rc<Tree>>,
    notices: Notices,
    _queue: Rc<CompositionQueue>,
    build: u32,
    dirty: bool,
    covered: bool,
}

impl Backdrop {
    pub fn new(window: &mut Window, cx: &mut Context<Launcher>) -> Option<Self> {
        let RawWindowHandle::Win32(handle) = HasWindowHandle::window_handle(window).ok()?.as_raw()
        else {
            return None;
        };
        let hwnd = HWND(handle.hwnd.get() as _);
        let generation = window.underlay_generation();
        let live = generation.and_then(|_| Live::new(hwnd, window, cx));
        Some(Self {
            hwnd,
            generation,
            last: None,
            live,
        })
    }

    fn target(&self) -> Option<&Target> {
        let target = &self.live.as_ref()?.tree.as_ref()?.target;
        (target.window.alive.get() && !target.detached.get()).then_some(target)
    }

    #[cfg(feature = "measure")]
    pub fn committed(&self) -> bool {
        self.target()
            .and_then(|target| target.shown.get())
            .is_some_and(|shapes| shapes.iter().any(|s| s.width > 0. && s.height > 0.))
    }

    pub fn lay(&mut self, high: Pixels, window: &mut Window, cover: f32) -> bool {
        let shapes = shapes(high, window.viewport_size().width, window.scale_factor());
        let changed = self.last != Some(shapes);
        let Some(generation) = window.underlay_generation() else {
            // A plain HWND swap chain cannot leave clear pixels.
            if changed && region(self.hwnd, shapes) {
                self.last = Some(shapes);
            }
            return false;
        };
        let Some(live) = &mut self.live else {
            return false;
        };
        if !live.notices.window.alive.get() {
            return false;
        }
        if generation == 0 {
            live.tree = None;
            live.dirty = true;
            return false;
        }
        if self.generation.replace(generation) != Some(generation) {
            live.tree = None;
            live.dirty = true;
            window.request_animation_frame();
            return false;
        }
        self.last = Some(shapes);
        let covered = cover >= 1.;
        let refresh = live.dirty || live.covered != covered;
        if live
            .tree
            .as_ref()
            .is_some_and(|tree| tree.target.detached.get())
        {
            live.tree = None;
            live.dirty = false;
            return false;
        }
        if refresh {
            live.dirty = false;
            live.covered = covered;
            if covered || !live.notices.allowed(live.build) {
                live.tree = None;
            } else if live.tree.is_none() {
                live.tree = Tree::new(&live.notices.window).map(Rc::new);
            }
        }
        if let Some(tree) = &live.tree
            && (changed || refresh || tree.target.shown.get() != Some(shapes))
            && tree.prepare(shapes, refresh, generation, window).is_err()
        {
            live.tree = None;
        }
        live.tree.is_some()
    }
}

impl Live {
    fn new(hwnd: HWND, window: &mut Window, cx: &mut Context<Launcher>) -> Option<Self> {
        let build = windows_version::OsVersion::current().build;
        if build < 22000 || std::env::var_os("ZEPHIUM_NO_MATERIAL").is_some() {
            return None;
        }
        let queue = CompositionQueue::current()?;
        let (wake, changes) = async_channel::bounded(1);
        let notices = Notices::new(hwnd, wake)?;
        // The first swap runs before the popup is shown.
        let visibility = cx.observe_window_visibility(window, |launcher, state, _, cx| {
            if state.is_visible()
                && let Some(backdrop) = &launcher.backdrop
                && let Some(target) = backdrop.target()
                && target.shown.get() != backdrop.last
            {
                cx.notify();
            }
        });
        let task = cx.spawn(async move |this, cx| {
            while changes.recv().await.is_ok() {
                let updated = this.update(cx, |launcher, cx| {
                    if let Some(live) = launcher.backdrop.as_mut().and_then(|b| b.live.as_mut()) {
                        live.dirty = true;
                        zephium_ui::theme::set_platform(crate::system::read(), cx);
                        cx.notify();
                    }
                });
                if updated.is_err() {
                    return;
                }
            }
            // A caller can still hold the editor after the HWND has gone.
            let _ = this.update(cx, |launcher, _| {
                launcher.material = false;
                launcher.backdrop = None;
            });
        });
        Some(Self {
            _changes: task,
            _visibility: visibility,
            tree: None,
            notices,
            _queue: queue,
            build,
            dirty: true,
            covered: false,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Shape {
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    radius: f32,
}

impl Shape {
    // A resize can grow one edge and draw another in.
    fn shared(self, next: Self) -> Self {
        if self.height == 0. || self.width == 0. {
            return self;
        }
        if next.height == 0. || next.width == 0. {
            return next;
        }
        let x = self.x.max(next.x);
        let y = self.y.max(next.y);
        let width = (self.x + self.width).min(next.x + next.width) - x;
        let height = (self.y + self.height).min(next.y + next.height) - y;
        let round = self.radius.max(next.radius);
        // Keep the arcs inside both corners, even on a very short piece.
        let dx = (round - height / 2.).max(0.);
        let dy = (round - width / 2.).max(0.);
        if width <= 2. * dx || height <= 2. * dy {
            return Self { height: 0., ..self };
        }
        Self {
            x: x + dx,
            y: y + dy,
            width: width - 2. * dx,
            height: height - 2. * dy,
            radius: round - dx - dy,
        }
    }
}

fn clips(shown: Option<[Shape; 2]>, next: [Shape; 2], phase: UnderlayPhase) -> Option<[Shape; 2]> {
    let shared = shown.map(|old| std::array::from_fn(|i| old[i].shared(next[i])));
    match phase {
        UnderlayPhase::Before => shared.filter(|_| shared != shown),
        UnderlayPhase::Presented => (shared != Some(next)).then_some(next),
        UnderlayPhase::Failed => shown.filter(|_| shared != shown),
    }
}

fn shapes(high: Pixels, wide: Pixels, scale: f32) -> [Shape; 2] {
    // Match paint_quad: round each edge, with half pixels going towards zero.
    let snap = |p: Pixels| (f32::from(p) * scale - 0.5).ceil();
    window_outlines(high, wide).map(|(bounds, round)| {
        let x = snap(bounds.left());
        let y = snap(bounds.top());
        let width = (snap(bounds.right()) - x).max(0.);
        let height = (snap(bounds.bottom()) - y).max(0.);
        let radius = (f32::from(round) * scale).min(width.min(height) / 2.);
        Shape {
            x,
            y,
            width,
            height,
            radius,
        }
    })
}

struct Piece {
    sprite: SpriteVisual,
    clip: CompositionRoundedRectangleGeometry,
}

impl Piece {
    fn new(compositor: &Compositor, root: &ContainerVisual) -> windows::core::Result<Self> {
        let sprite = compositor.CreateSpriteVisual()?;
        let clip = compositor.CreateRoundedRectangleGeometry()?;
        sprite.SetClip(&compositor.CreateGeometricClipWithGeometry(&clip)?)?;
        sprite.SetBrush(&compositor.CreateHostBackdropBrush()?)?;
        root.Children()?.InsertAtTop(&sprite)?;
        Ok(Self { sprite, clip })
    }

    fn lay(&self, shape: Shape) -> windows::core::Result<()> {
        if shape.height == 0. || shape.width == 0. {
            return self.sprite.SetIsVisible(false);
        }
        let size = Vector2 {
            X: shape.width,
            Y: shape.height,
        };
        self.sprite.SetOffset(Vector3 {
            X: shape.x,
            Y: shape.y,
            Z: 0.,
        })?;
        self.sprite.SetSize(size)?;
        self.clip.SetSize(size)?;
        self.clip.SetCornerRadius(Vector2 {
            X: shape.radius,
            Y: shape.radius,
        })?;
        self.sprite.SetIsVisible(true)
    }
}

// Detach the tree before releasing its visuals, then close their compositor.
struct Tree<T = Target, P = [Piece; 2], C = Controller> {
    target: T,
    pieces: P,
    controller: C,
}

struct Controller(CompositorController);

struct Target {
    desktop: DesktopWindowTarget,
    window: Rc<Popup>,
    shown: Cell<Option<[Shape; 2]>>,
    staged: Cell<Option<[Shape; 2]>>,
    detached: Cell<bool>,
}

impl Tree {
    fn new(window: &Rc<Popup>) -> Option<Self> {
        let controller = Controller(CompositorController::new().ok()?);
        let compositor = controller.0.Compositor().ok()?;
        let interop: ICompositorDesktopInterop = compositor.cast().ok()?;
        // SAFETY: this live popup reserved its lower target for us.
        let desktop = unsafe { interop.CreateDesktopWindowTarget(window.hwnd, false) }.ok()?;
        let target = Target {
            desktop,
            window: window.clone(),
            shown: Cell::new(None),
            staged: Cell::new(None),
            detached: Cell::new(false),
        };
        if target.desktop.IsTopmost().ok()? {
            return None;
        }
        target.enable(true).ok()?;
        let root = compositor.CreateContainerVisual().ok()?;
        let pieces = [
            Piece::new(&compositor, &root).ok()?,
            Piece::new(&compositor, &root).ok()?,
        ];
        target.desktop.SetRoot(&root).ok()?;
        Some(Self {
            target,
            pieces,
            controller,
        })
    }

    fn prepare(
        self: &Rc<Self>,
        shapes: [Shape; 2],
        refresh: bool,
        generation: u64,
        window: &mut Window,
    ) -> windows::core::Result<()> {
        if refresh {
            self.target.desktop.Root()?;
        }
        let shown = self.target.shown.get();
        // Set the properties now. Only the commit needs to touch the swap.
        self.stage(clips(shown, shapes, UnderlayPhase::Before).unwrap_or(shapes))?;
        let weak = Rc::downgrade(self);
        window.on_underlay_present(generation, move |phase| {
            let Some(tree) = weak.upgrade() else { return };
            let target = &tree.target;
            if !target.window.alive.get() || target.detached.get() {
                return;
            }
            if let Some(size) = clips(shown, shapes, phase)
                && tree.commit(size).is_err()
            {
                target.detach();
                target.window.refresh();
            }
        });
        Ok(())
    }

    fn stage(&self, shapes: [Shape; 2]) -> windows::core::Result<()> {
        if self.target.staged.get() == Some(shapes) {
            return Ok(());
        }
        for (piece, shape) in self.pieces.iter().zip(shapes) {
            piece.lay(shape)?;
        }
        self.target.staged.set(Some(shapes));
        Ok(())
    }

    fn commit(&self, shapes: [Shape; 2]) -> windows::core::Result<()> {
        self.stage(shapes)?;
        self.controller.0.Commit()?;
        self.target.shown.set(Some(shapes));
        Ok(())
    }
}

impl Target {
    fn enable(&self, on: bool) -> windows::core::Result<()> {
        let value = i32::from(on);
        // SAFETY: DWM reads one BOOL for this attribute.
        unsafe {
            DwmSetWindowAttribute(
                self.window.hwnd,
                DWMWA_USE_HOSTBACKDROPBRUSH,
                (&raw const value).cast(),
                std::mem::size_of_val(&value) as u32,
            )
        }
    }

    fn detach(&self) {
        if self.detached.replace(true) {
            return;
        }
        let _ = self.desktop.SetRoot(None);
        let _ = self.desktop.Close();
        if self.window.alive.get() {
            let _ = self.enable(false);
        }
    }
}

impl Drop for Target {
    fn drop(&mut self) {
        self.detach();
    }
}

impl Drop for Controller {
    fn drop(&mut self) {
        let _ = self.0.Close();
    }
}

fn region(hwnd: HWND, [line, piece]: [Shape; 2]) -> bool {
    // SAFETY: the popup has no frame. Only a successful SetWindowRgn takes ownership.
    unsafe {
        let make = |s: Shape| {
            let diameter = (s.radius * 2.).round() as i32;
            CreateRoundRectRgn(
                s.x as i32,
                s.y as i32,
                (s.x + s.width) as i32,
                (s.y + s.height) as i32,
                diameter,
                diameter,
            )
        };
        let both = make(line);
        if both.is_invalid() {
            return false;
        }
        if piece.height > 0. {
            let lower = make(piece);
            let joined = !lower.is_invalid()
                && CombineRgn(Some(both), Some(both), Some(lower), RGN_OR) != RGN_ERROR;
            if !lower.is_invalid() {
                let _ = DeleteObject(lower.into());
            }
            if !joined {
                let _ = DeleteObject(both.into());
                return false;
            }
        }
        if SetWindowRgn(hwnd, Some(both), true) == 0 {
            let _ = DeleteObject(both.into());
            return false;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use gpui::px;

    use super::*;

    #[test]
    fn the_ground_follows_the_frame_the_swap_chain_accepts() {
        use UnderlayPhase::{Before, Failed, Presented};

        let rows = shapes(px(112.), px(784.), 1.);
        let pictures = shapes(px(157.), px(784.), 1.);
        let closed = shapes(px(0.), px(784.), 1.);
        for (old, next) in [(None, rows), (Some(rows), pictures)] {
            assert_eq!(clips(old, next, Before), None);
            assert_eq!(clips(old, next, Failed), None);
            assert_eq!(clips(old, next, Presented), Some(next));
        }
        for next in [rows, closed] {
            let old = Some(pictures);
            assert_eq!(clips(old, next, Before), Some(next));
            assert_eq!(clips(old, next, Failed), old);
            assert_eq!(clips(old, next, Presented), None);
        }
        for phase in [Before, Presented, Failed] {
            assert_eq!(clips(Some(rows), rows, phase), None);
        }
    }

    #[test]
    fn a_narrower_taller_frame_first_keeps_only_the_shared_ground() {
        use UnderlayPhase::{Before, Failed, Presented};

        let old = Some(shapes(px(112.), px(784.), 1.25));
        let next = shapes(px(157.), px(680.), 1.25);
        let shared = shapes(px(112.), px(680.), 1.25);
        assert_eq!(clips(old, next, Before), Some(shared));
        assert_eq!(clips(old, next, Presented), Some(next));
        assert_eq!(clips(old, next, Failed), old);
    }

    #[test]
    fn both_edges_snap_independently_on_the_way_up_and_down() {
        for (scale, left, top, bottom, below, heights) in [
            (1., 32., 24., 84., 94., [0., 0., 17., 147.]),
            (1.25, 40., 30., 105., 117., [0., 1., 22., 185.]),
            (1.5, 48., 36., 126., 141., [0., 1., 26., 221.]),
            (2., 64., 48., 168., 188., [0., 1., 35., 295.]),
        ] {
            let steps = [0., 0.5, 17.5, 147.5].into_iter().zip(heights);
            for (high, height) in steps.clone().chain(steps.rev()) {
                let [line, piece] = shapes(px(high), px(784.), scale);
                assert_eq!((line.x, line.y), (left, top));
                assert_eq!(line.y + line.height, bottom);
                assert_eq!(line.radius, line.height / 2.);
                assert_eq!((piece.x, piece.y), (left, below));
                assert_eq!(piece.width, 720. * scale);
                assert_eq!(line.width, piece.width);
                assert_eq!(piece.height, height);
                assert!(piece.radius <= height / 2.);
                assert!(line.y + line.height < piece.y);
                if high == 147.5 {
                    assert_eq!(piece.radius, 30. * scale);
                }
            }
        }
    }

    #[test]
    fn the_gap_and_air_survive_every_half_point_on_a_small_screen() {
        for scale in [1., 1.25, 1.5, 2.] {
            for step in 0..=1000 {
                let [line, piece] = shapes(px(step as f32 / 2.), px(680.), scale);
                assert!(piece.y - (line.y + line.height) >= (10. * scale).floor());
                assert_eq!(piece.x + piece.width, (680. - 32.) * scale);
                assert!(piece.radius * 2. <= piece.height);
            }
        }
    }

    #[test]
    fn detach_before_releasing_the_visuals_and_their_compositor() {
        struct Record<'a>(&'a RefCell<Vec<&'static str>>, &'static str);
        impl Drop for Record<'_> {
            fn drop(&mut self) {
                self.0.borrow_mut().push(self.1);
            }
        }
        let order = RefCell::new(Vec::new());
        drop(Tree {
            controller: Record(&order, "compositor"),
            pieces: [Record(&order, "line"), Record(&order, "piece")],
            target: Record(&order, "target"),
        });
        assert_eq!(
            order.into_inner(),
            ["target", "line", "piece", "compositor"]
        );
    }
}
