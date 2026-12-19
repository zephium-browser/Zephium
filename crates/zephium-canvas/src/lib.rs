#![forbid(unsafe_code)]
//! A workspace-local GPUI canvas. Subscribe to [Intent] and supply confirmed
//! geometry with [Canvas::set_scene]. All window coordinates are logical pixels.

mod images;
mod input;
mod paint;

use gpui::{
    AnyView, App, Context, EventEmitter, FocusHandle, Focusable, Hsla, RenderImage, SharedString,
    Subscription, Task, Window,
};
pub use images::Image;
use model::{Camera, Culling, Detail, Id, Point, Rect, Selection, SpatialIndex};
use std::{
    collections::HashMap,
    sync::Arc,
    time::{Duration, Instant},
};
pub use zephium_canvas_model as model;

pub struct Style {
    pub label: SharedString,
    pub ground: Hsla,
    /// Dots marking the ground, if any. They move and scale with it.
    pub grid: Option<Hsla>,
    pub connection: Hsla,
    pub selection: Hsla,
    /// Corner radius of a card at unit zoom, for its selection ring.
    pub radius: f32,
    pub text_size: f32,
    pub travel: Duration,
}

#[derive(Clone, Debug)]
pub struct Shape {
    /// Shapes with the same key between scenes move instead of jumping.
    pub key: (Id, usize),
    pub rect: Rect,
    pub color: Hsla,
    pub radius: f32,
    /// A name drawn just above the shape at a constant, readable size.
    pub label: Option<(gpui::SharedString, Hsla)>,
}

#[derive(Default)]
pub struct Scene {
    pub cards: SpatialIndex,
    pub connections: Vec<(Id, Id)>,
    pub shapes: Vec<Shape>,
}

impl From<&model::Layout> for Scene {
    fn from(layout: &model::Layout) -> Self {
        let cards = layout.index();
        let connections = layout
            .groups()
            .iter()
            .flat_map(|g| &g.cards)
            .filter_map(|c| Some((c.opener?, c.id)))
            .collect();
        Self {
            cards,
            connections,
            shapes: Vec::new(),
        }
    }
}

pub struct CardFrame {
    pub id: Id,
    pub bounds: Rect,
    pub detail: Detail,
    pub scale: f32,
    pub text_size: Option<f32>,
    pub selected: bool,
    pub entered: bool,
    /// How far the card has grown toward filling the view, from 0 to 1.
    pub opening: f32,
    pub image: Option<Arc<RenderImage>>,
}

#[derive(Clone, Copy, Debug)]
pub struct PagePlacement {
    pub id: Id,
    pub bounds: Rect,
    pub clip: Rect,
    pub scale: f32,
    pub display_scale: f32,
    pub order: usize,
}

/// The view is created only for full detail. Use relative sizing and inherit
/// the supplied text size. Paint simpler representations directly in paint().
pub trait Cards: 'static {
    fn label(&self, id: Id) -> SharedString;
    fn full(&mut self, id: Id, window: &mut Window, cx: &mut App) -> AnyView;
    fn paint(&self, card: &CardFrame, window: &mut Window, cx: &mut App);
    fn image(&self, _id: Id) -> Option<Image> {
        None
    }
    /// Return the page slot in window coordinates, excluding any card chrome.
    fn page(&self, _card: &CardFrame) -> Option<Rect> {
        None
    }
    /// Complete visible set, in paint order. Hide attachments missing from it.
    fn pages(&mut self, _placements: &[PagePlacement], _window: &mut Window, _cx: &mut App) {}
    /// Paints what the cards lie on and says whether it did. `origin` is where
    /// the middle of the canvas is in the window.
    fn ground(
        &self,
        _area: gpui::Bounds<gpui::Pixels>,
        _origin: Point,
        _zoom: f32,
        _window: &mut Window,
        _cx: &mut App,
    ) -> bool {
        false
    }
}

#[derive(Clone, Debug)]
pub enum Intent {
    Place(Vec<(Id, Rect)>),
    Connect {
        from: Id,
        to: Id,
    },
    /// Asked to open a card: a double click, or Enter on the focused one.
    Open(Id),
    /// Escape: back out of whatever is open.
    Back,
    /// A travel finished, inside `entered` or back on the canvas.
    Arrived {
        entered: Option<Id>,
    },
}

impl EventEmitter<Intent> for Canvas {}
pub struct Visible(pub Vec<Id>);
impl EventEmitter<Visible> for Canvas {}

struct Travel {
    start: Instant,
    from: Camera,
    to: Camera,
    opening: f32,
    target: f32,
}

/// Drag a selected lower-right corner to resize. Alt-drag links two cards.
/// Arrows and Tab navigate, Alt-arrows move, Alt-Shift-arrows resize.
/// C then Enter connects the starting card to the focused card. Escape backs out.
pub struct Canvas {
    pub style: Style,
    pub selection: Selection,
    scene: Scene,
    visible: Vec<Id>,
    cards: Box<dyn Cards>,
    camera: Camera,
    viewport: Rect,
    focus: FocusHandle,
    culling: Culling,
    views: HashMap<Id, AnyView>,
    images: images::Images,
    gesture: Option<input::Gesture>,
    space: bool,
    connecting: Option<Id>,
    travel: Option<Travel>,
    opened: Option<(Id, Camera)>,
    progress: f32,
    settle: Option<Task<()>>,
    /// Cards and shapes sliding from where they were to where the scene puts them.
    moves: HashMap<Id, (Rect, Instant)>,
    shape_moves: HashMap<(Id, usize), (Rect, Instant)>,
    _release: Subscription,
    _blur: Subscription,
}

impl Focusable for Canvas {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Canvas {
    pub fn new(
        scene: Scene,
        cards: impl Cards,
        style: Style,
        image_budget: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle().tab_stop(true);
        let release = cx.on_release(|this, cx| this.images.clear(cx));
        let blur = cx.on_blur(&focus, window, |this, _, cx| {
            this.space = false;
            this.cancel();
            cx.notify();
        });
        let mut images = images::Images::default();
        images.budget = image_budget;
        Self {
            style,
            scene,
            visible: Vec::new(),
            cards: Box::new(cards),
            images,
            focus,
            camera: Camera::default(),
            viewport: Rect::default(),
            selection: Selection::default(),
            views: HashMap::new(),
            culling: Culling::default(),
            gesture: None,
            space: false,
            connecting: None,
            travel: None,
            opened: None,
            progress: 0.,
            settle: None,
            moves: HashMap::new(),
            shape_moves: HashMap::new(),
            _release: release,
            _blur: blur,
        }
    }

    pub fn set_scene(&mut self, scene: Scene, cx: &mut Context<Self>) {
        self.cancel();
        self.selection
            .ids
            .retain(|id| scene.cards.rect(*id).is_some());
        self.selection.focus = self
            .selection
            .focus
            .filter(|id| scene.cards.rect(*id).is_some());
        self.views.retain(|id, _| scene.cards.rect(*id).is_some());
        if let Some((id, back)) = self.opened
            && scene.cards.rect(id).is_none()
        {
            self.set_camera(back, cx);
        }
        if !self.style.travel.is_zero() {
            let now = Instant::now();
            for id in scene.cards.reading_order() {
                let (Some(old), Some(new)) = (self.shown(id), scene.cards.rect(id)) else {
                    continue;
                };
                if old != new {
                    self.moves.insert(id, (old, now));
                }
            }
            self.slide_shapes(&scene.shapes, now);
        }
        self.scene = scene;
        cx.notify();
    }

    fn slide_shapes(&mut self, shapes: &[Shape], now: Instant) {
        let old: HashMap<(Id, usize), Rect> = self
            .scene
            .shapes
            .iter()
            .map(|s| (s.key, self.shown_shape(s)))
            .collect();
        for shape in shapes {
            if let Some(from) = old.get(&shape.key)
                && *from != shape.rect
            {
                self.shape_moves.insert(shape.key, (*from, now));
            }
        }
    }

    /// Keep the index, paint order and active gestures for unaffected cards.
    pub fn update_scene(
        &mut self,
        changed: &[(Id, Rect)],
        removed: &[Id],
        shapes: Vec<Shape>,
        cx: &mut Context<Self>,
    ) {
        let now = Instant::now();
        if !removed.is_empty() {
            self.cancel();
        }
        for &id in removed {
            self.scene.cards.remove(id);
            self.views.remove(&id);
            self.moves.remove(&id);
            self.selection.ids.remove(&id);
            if self.selection.focus == Some(id) {
                self.selection.focus = None;
            }
            if let Some((open, back)) = self.opened
                && open == id
            {
                self.set_camera(back, cx)
            }
        }
        for &(id, to) in changed {
            if !self.style.travel.is_zero()
                && let Some(from) = self.shown(id)
                && from != to
            {
                self.moves.insert(id, (from, now));
            }
            self.scene.cards.set(id, to);
        }
        if !self.style.travel.is_zero() {
            self.slide_shapes(&shapes, now)
        }
        self.scene.shapes = shapes;
        cx.notify();
    }
    pub fn refresh_view(&mut self, id: Id, cx: &mut Context<Self>) {
        self.views.remove(&id);
        cx.notify();
    }

    fn slide(&self) -> f32 {
        self.style.travel.as_secs_f32() * 0.75
    }

    /// Where a card is drawn now: its place, or on its way there.
    pub(crate) fn shown(&self, id: Id) -> Option<Rect> {
        let to = self.scene.cards.rect(id)?;
        let Some((from, start)) = self.moves.get(&id) else {
            return Some(to);
        };
        if self.gesture.is_some() {
            return Some(to);
        }
        let t = settle((start.elapsed().as_secs_f32() / self.slide()).min(1.));
        Some(Rect {
            origin: from.origin.lerp(to.origin, t),
            size: from.size.lerp(to.size, t),
        })
    }

    fn shown_shape(&self, shape: &Shape) -> Rect {
        match self.shape_moves.get(&shape.key) {
            Some((from, start)) => {
                let t = settle((start.elapsed().as_secs_f32() / self.slide()).min(1.));
                Rect {
                    origin: from.origin.lerp(shape.rect.origin, t),
                    size: from.size.lerp(shape.rect.size, t),
                }
            }
            None => shape.rect,
        }
    }

    /// Forgets finished slides; whether any is still moving.
    fn settle_moves(&mut self) -> bool {
        let slide = self.slide();
        self.moves
            .retain(|_, (_, start)| start.elapsed().as_secs_f32() < slide);
        self.shape_moves
            .retain(|_, (_, start)| start.elapsed().as_secs_f32() < slide);
        !self.moves.is_empty() || !self.shape_moves.is_empty()
    }

    /// The canvas area in window pixels, as of the last frame.
    pub fn viewport(&self) -> Rect {
        self.viewport
    }

    /// Moves the view to `to`, unless a card is open.
    pub fn glide(&mut self, to: Camera, cx: &mut Context<Self>) {
        if self.opened.is_none() {
            self.animate(to, 0., cx);
        }
    }

    /// Leaves the open card for `camera` instead of where the view was before.
    pub fn back_to(&mut self, camera: Camera, cx: &mut Context<Self>) {
        if let Some((id, _)) = self.opened {
            self.opened = Some((id, camera));
            self.animate(camera, 0., cx);
        }
    }

    pub fn image_bytes(&self) -> usize {
        self.images.bytes
    }
    pub fn camera(&self) -> Camera {
        self.camera
    }
    /// The view to return to from the open card.
    pub fn home(&self) -> Option<Camera> {
        self.opened.map(|o| o.1)
    }
    pub fn entered(&self) -> Option<Id> {
        self.opened.map(|o| o.0)
    }
    pub fn set_camera(&mut self, camera: Camera, cx: &mut Context<Self>) {
        self.travel = None;
        self.opened = None;
        self.progress = 0.;
        self.camera = camera;
        cx.notify();
    }

    fn animate(&mut self, to: Camera, target: f32, cx: &mut Context<Self>) {
        self.travel = Some(Travel {
            start: Instant::now(),
            from: self.camera,
            to,
            opening: self.progress,
            target,
        });
        cx.notify();
    }

    pub fn travel_to(&mut self, id: Id, cx: &mut Context<Self>) {
        if let Some(rect) = self.scene.cards.rect(id) {
            self.selection.select(id, false);
            self.animate(Camera::frame(rect, self.viewport, 48.), 0., cx);
        }
    }

    pub fn enter(&mut self, id: Id, cx: &mut Context<Self>) {
        if let Some(rect) = self.scene.cards.rect(id) {
            self.selection.select(id, false);
            self.opened = Some((id, self.opened.map_or(self.camera, |o| o.1)));
            self.animate(Camera::frame(rect, self.viewport, 0.), 1., cx);
        }
    }

    pub fn back(&mut self, cx: &mut Context<Self>) {
        if let Some((_, camera)) = self.opened {
            self.animate(camera, 0., cx);
        }
    }

    fn tick(&mut self, window: &Window, cx: &mut Context<Self>) {
        let Some(t) = &self.travel else {
            return;
        };
        let duration = self.style.travel.as_secs_f32();
        let x = if duration > 0. {
            (t.start.elapsed().as_secs_f32() / duration).min(1.)
        } else {
            1.
        };
        let ease = settle(x);
        self.camera = t.from.lerp(t.to, ease);
        self.progress = t.opening + (t.target - t.opening) * ease;
        if x < 1. {
            window.request_animation_frame();
        } else {
            self.progress = t.target;
            if t.target == 0. {
                self.opened = None;
            }
            self.travel = None;
            cx.emit(Intent::Arrived {
                entered: self.entered().filter(|_| self.progress == 1.),
            });
        }
    }

    /// Whether a travel is under way.
    pub fn travelling(&self) -> bool {
        self.travel.is_some()
    }
}

/// A critically damped spring over normalised time: it leaves gently,
/// covers most of the way early and settles without overshoot.
fn settle(x: f32) -> f32 {
    const K: f32 = 7.;
    let raw = |x: f32| 1. - (1. + K * x) * (-K * x).exp();
    (raw(x) / raw(1.)).min(1.)
}

#[cfg(test)]
mod tests;
