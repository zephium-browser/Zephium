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
    pub connection: Hsla,
    pub selection: Hsla,
    pub text_size: f32,
    pub travel: Duration,
}

#[derive(Clone, Copy, Debug)]
pub struct Shape {
    pub rect: Rect,
    pub color: Hsla,
    pub radius: f32,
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
}

#[derive(Clone, Debug)]
pub enum Intent {
    Place(Vec<(Id, Rect)>),
    Connect { from: Id, to: Id },
}

impl EventEmitter<Intent> for Canvas {}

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
        self.scene = scene;
        cx.notify();
    }

    pub fn image_bytes(&self) -> usize {
        self.images.bytes
    }
    pub fn camera(&self) -> Camera {
        self.camera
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

    fn tick(&mut self, window: &Window) {
        let Some(t) = &self.travel else {
            return;
        };
        let duration = self.style.travel.as_secs_f32();
        let x = if duration > 0. {
            (t.start.elapsed().as_secs_f32() / duration).min(1.)
        } else {
            1.
        };
        let ease = x * x * (3. - 2. * x);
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
        }
    }
}

#[cfg(test)]
mod tests;
