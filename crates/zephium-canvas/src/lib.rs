#![forbid(unsafe_code)]
//! A workspace-local GPUI canvas. Subscribe to [Intent] and supply confirmed
//! geometry with [Canvas::set_scene]. All window coordinates are logical pixels.

pub mod clock;
mod images;
mod input;
mod paint;
mod stands;
mod swipe;
mod thumbnail;
mod travel;
pub use stands::{Front, Seen, Standing, Stands, Weight, Wished};
pub use swipe::Reach;
pub use thumbnail::thumbnail;

use gpui::{
    AnyElement, AnyView, App, AppContext as _, Context, Entity, EventEmitter, FocusHandle,
    Focusable, Hsla, RenderImage, SharedString, Subscription, Task, Window,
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
    pub text_size: f32,
    /// The response of the spring that moves the view and opens a card; none
    /// where nothing may move.
    pub travel: Duration,
    /// How long a card takes into the hand, and back out of it.
    pub lift: Duration,
    /// How far the pointer goes before a press is a drag.
    pub drag: f32,
    /// Whether a drag with Alt held draws a line from card to card.
    pub connects: bool,
}

/// Cards that belong together, and where they begin.
#[derive(Clone, Debug)]
pub struct Shape {
    /// Shapes with the same key between scenes move instead of jumping.
    pub key: (Id, usize),
    pub rect: Rect,
    /// What the cards in it are called together.
    pub name: SharedString,
    pub count: usize,
}

#[derive(Default)]
pub struct Scene {
    pub cards: SpatialIndex,
    pub connections: Vec<(Id, Id)>,
    pub shapes: Vec<Shape>,
    /// What else lies here and is drawn by others. Lines may lead to it.
    pub others: Vec<(Id, Rect)>,
}

pub struct CardFrame {
    pub id: Id,
    pub bounds: Rect,
    pub detail: Detail,
    pub scale: f32,
    pub text_size: Option<f32>,
    /// The side of one dot of the screen.
    pub pixel: f32,
    pub selected: bool,
    /// The keyboard is on it.
    pub focused: bool,
    /// The pointer is on it.
    pub over: bool,
    /// How far it is in the hand, from 0 to 1.
    pub lift: f32,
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
    /// The view is on its way, so what lies here is about to lie elsewhere.
    pub moving: bool,
    /// Card and zoom at the end of the camera's travel, before the page inset.
    pub destination: Option<(Rect, f32)>,
    pub order: usize,
}

/// The view is created only for full detail. Use relative sizing and inherit
/// the supplied text size. Paint simpler representations directly in paint().
pub trait Cards: 'static {
    fn label(&self, id: Id) -> SharedString;
    fn full(&mut self, id: Id, window: &mut Window, cx: &mut App) -> Option<AnyView>;
    /// Nothing clips this, so a shadow or a ring may reach past the card.
    fn paint(&self, card: &CardFrame, window: &mut Window, cx: &mut App);
    /// Something that lies on the card and draws itself, as large as the card.
    fn over(&self, _card: &CardFrame, _cx: &mut App) -> Option<AnyElement> {
        None
    }
    /// Paints what says that cards belong together.
    fn group(&self, _shape: &Shape, _at: Rect, _zoom: f32, _window: &mut Window, _cx: &mut App) {}
    /// Paints the line from one card to another.
    fn link(&self, _from: Rect, _to: Rect, _window: &mut Window, _cx: &mut App) {}
    fn image(&self, _id: Id) -> Option<Image> {
        None
    }
    /// Return the page slot in window coordinates, excluding any card chrome.
    fn page(&self, _card: &CardFrame) -> Option<Rect> {
        None
    }
    /// The same for a page that is only a picture, being too small to be live.
    /// A press there is meant for the page all the same.
    fn still(&self, _card: &CardFrame) -> Option<Rect> {
        None
    }
    /// Whether the page on this card has the pointer for itself. Otherwise the
    /// canvas has it there as everywhere.
    fn in_use(&self, _card: Id) -> bool {
        true
    }
    /// The wheel that is on its way is for the page on a card in use.
    fn passes_wheel(&self) {}
    /// Only a revealed native page may receive a press through its card.
    fn interactive(&self, card: Id) -> bool {
        self.in_use(card)
    }
    /// The person pressed the canvas itself.
    fn pressed(&mut self) {}
    /// Complete visible set, in paint order. Hide attachments missing from it.
    fn pages(
        &mut self,
        _placements: &[PagePlacement],
        _manipulating: bool,
        _window: &mut Window,
        _cx: &mut App,
    ) {
    }
    /// Layers beside the canvas, in paint order. Its clip must apply to
    /// neither their hitboxes nor their paint.
    fn beside(&self) -> Vec<AnyElement> {
        Vec::new()
    }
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
    /// A native page took the first press on its card.
    UsePage(Id),
    /// A click on a page that could not take it yet, such as one that is still
    /// a picture. `at` is where, in shares of the page's width and height, and
    /// `high` the page's height over its width.
    PressPage {
        id: Id,
        at: Point,
        high: f32,
    },
    /// Escape: back out of whatever is open.
    Back,
    /// A swipe went far enough past an end: to the day before, or the one after.
    Turn {
        before: bool,
    },
    /// A travel finished, inside `entered` or back on the canvas.
    Arrived {
        entered: Option<Id>,
    },
}

impl EventEmitter<Intent> for Canvas {}
pub struct Visible(pub Vec<Id>);
impl EventEmitter<Visible> for Canvas {}

/// A card on its way into the hand or out of it.
struct Lift {
    held: bool,
    from: f32,
    since: Instant,
}

/// Independent dependencies for the layers, zoom control and sidebar.
#[derive(Clone)]
pub struct Projection {
    pub frame: Entity<(Camera, Rect)>,
    pub percent: Entity<u16>,
    visibility: Entity<Visibility>,
}

#[derive(Default)]
struct Visibility {
    world: std::cell::Cell<Rect>,
    watching: std::cell::Cell<Option<Rect>>,
}

impl Projection {
    /// Only the transition into or out of sight changes the sidebar selection.
    pub fn watch(&self, area: Option<Rect>, cx: &App) -> bool {
        let v = self.visibility.read(cx);
        v.watching.set(area);
        area.is_some_and(|r| r.overlaps(v.world.get()))
    }

    fn publish(&self, camera: Camera, view: Rect, cx: &mut App) {
        let next = (camera, view);
        if *self.frame.read(cx) == next {
            return;
        }
        self.frame.update(cx, |f, cx| {
            *f = next;
            cx.notify();
        });
        let percent = (camera.zoom() * 100.).round() as u16;
        if *self.percent.read(cx) != percent {
            self.percent.update(cx, |p, cx| {
                *p = percent;
                cx.notify();
            });
        }
        let v = self.visibility.read(cx);
        let world = camera.visible(view);
        let old = v.world.replace(world);
        if v.watching
            .get()
            .is_some_and(|r| r.overlaps(world) != r.overlaps(old))
        {
            self.visibility.update(cx, |_, cx| cx.notify());
        }
    }
}

/// Drag the lower-right corner of a chosen card to resize it. Where the style
/// allows it, Alt-drag links two cards.
/// Arrows and Tab navigate, Alt-arrows move, Alt-Shift-arrows resize.
/// C then Enter connects the starting card to the focused card. Escape backs out.
pub struct Canvas {
    pub style: Style,
    pub selection: Selection,
    scene: Scene,
    visible: Vec<Id>,
    placements: Vec<PagePlacement>,
    /// Pages seen as pictures only, and where.
    stills: Vec<(Id, Rect)>,
    prepared: Vec<paint::Prepared>,
    cards: Box<dyn Cards>,
    pub projection: Projection,
    camera: Camera,
    viewport: Rect,
    focus: FocusHandle,
    culling: Culling,
    views: HashMap<Id, AnyView>,
    /// Those that draw themselves.
    things: HashMap<Id, stands::Held>,
    from: model::rows::Distance,
    images: images::Images,
    gesture: Option<input::Gesture>,
    first_press: Option<Id>,
    /// Where on a page that could not take it the button is held.
    page_press: Option<(Id, Point, f32)>,
    /// Fingers are still on the pad for a gesture the canvas took.
    fingers: bool,
    /// What the wheel sends just now is for a page.
    passes: bool,
    reach: Option<Reach>,
    swipe: Option<swipe::Swipe>,
    space: bool,
    /// The person chose to move the view by hand.
    hand: bool,
    /// The card the pointer is on, and whether it is on the corner that
    /// changes its size.
    over: Option<(Id, bool)>,
    lifts: HashMap<Id, Lift>,
    /// The person has moved the view or something on it.
    touched: bool,
    connecting: Option<Id>,
    travel: Option<travel::Travel>,
    tick_pending: bool,
    window_visible: bool,
    stalled: Option<Task<()>>,
    advanced: bool,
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
            placements: Vec::new(),
            stills: Vec::new(),
            prepared: Vec::new(),
            cards: Box::new(cards),
            images,
            focus,
            projection: Projection {
                frame: cx.new(|_| (Camera::default(), Rect::default())),
                percent: cx.new(|_| 100),
                visibility: cx.new(|_| Visibility::default()),
            },
            camera: Camera::default(),
            viewport: Rect::default(),
            selection: Selection::default(),
            views: HashMap::new(),
            things: HashMap::new(),
            from: Default::default(),
            culling: Culling::default(),
            gesture: None,
            first_press: None,
            page_press: None,
            fingers: false,
            passes: false,
            reach: None,
            swipe: None,
            space: false,
            hand: false,
            over: None,
            lifts: HashMap::new(),
            touched: false,
            connecting: None,
            travel: None,
            tick_pending: false,
            window_visible: window.is_visible(),
            stalled: None,
            advanced: false,
            opened: None,
            progress: 0.,
            settle: None,
            moves: HashMap::new(),
            shape_moves: HashMap::new(),
            _release: release,
            _blur: blur,
        }
    }

    /// Chooses these in place of what was chosen before.
    pub fn choose(&mut self, ids: impl IntoIterator<Item = Id>, cx: &mut Context<Self>) {
        let there = |id: &Id| self.scene.cards.rect(*id).is_some();
        self.selection.ids = ids.into_iter().filter(there).collect();
        self.selection.focus = None;
        cx.notify();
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
            let now = clock::now();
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
        connections: Vec<(Id, Id)>,
        cx: &mut Context<Self>,
    ) {
        let now = clock::now();
        if !removed.is_empty() {
            self.cancel();
        }
        for &id in removed {
            self.scene.cards.remove(id);
            self.views.remove(&id);
            self.things.remove(&id);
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
        self.scene.connections = connections;
        cx.notify();
    }
    /// Cards stand elsewhere because what is around them became larger or
    /// smaller. What was looked at came to stand `by` further, and the view
    /// goes along at once, so that it is not seen to move.
    pub fn rearrange(&mut self, changed: &[(Id, Rect)], by: Point, cx: &mut Context<Self>) {
        let now = clock::now();
        if by != Point::default() {
            let on = |camera: &mut Camera| {
                *camera = Camera::new(camera.center + by, camera.zoom());
            };
            on(&mut self.camera);
            if let Some((_, home)) = &mut self.opened {
                on(home);
            }
            if let Some(travel) = &mut self.travel {
                travel.go_along(by);
            }
        }
        for &(id, to) in changed {
            let Some(from) = self.shown(id).map(|from| from.translated(by)) else {
                continue;
            };
            let is_near = |a: Point, b: Point| (a.x - b.x).abs() < 0.5 && (a.y - b.y).abs() < 0.5;
            let stays = is_near(from.origin, to.origin) && is_near(from.size, to.size);
            if stays || self.style.travel.is_zero() {
                self.moves.remove(&id);
            } else {
                self.moves.insert(id, (from, now));
            }
            self.scene.cards.set(id, to);
        }
        cx.notify();
    }

    /// What leads from one thing to another.
    pub fn lines(&mut self, lines: Vec<(Id, Id)>, cx: &mut Context<Self>) {
        if self.scene.connections != lines {
            self.scene.connections = lines;
            cx.notify();
        }
    }
    /// Where the things lie that others draw here.
    pub fn others(&mut self, others: Vec<(Id, Rect)>, cx: &mut Context<Self>) {
        if self.scene.others != others {
            self.scene.others = others;
            cx.notify();
        }
    }
    /// The card the pointer is on.
    pub fn over(&self) -> Option<Id> {
        self.over.map(|(id, _)| id)
    }
    /// Where a card lies.
    pub fn lies(&self, id: Id) -> Option<Rect> {
        self.scene.cards.rect(id)
    }
    /// The one card somebody is carrying, and where it is now.
    pub fn in_hand(&self) -> Option<(Id, Rect)> {
        let id = self.gesture.as_ref()?.carries()?;
        Some((id, self.scene.cards.rect(id)?))
    }
    /// The point of the canvas under the hand that carries something.
    pub fn hand(&self) -> Option<Point> {
        let gesture = self.gesture.as_ref().filter(|_| self.carries())?;
        Some(self.camera.world(gesture.at, self.viewport))
    }
    /// A card goes along with something that is moved by hand.
    pub fn carry(&mut self, id: Id, to: Rect, cx: &mut Context<Self>) {
        self.moves.remove(&id);
        self.scene.cards.set(id, to);
        cx.notify();
    }
    pub fn refresh_view(&mut self, id: Id, cx: &mut Context<Self>) {
        self.views.remove(&id);
        cx.notify();
    }

    fn slide(&self) -> f32 {
        self.slides_for().as_secs_f32()
    }

    /// How long a card takes to its new place. What is drawn with it goes at
    /// the same pace.
    pub fn slides_for(&self) -> Duration {
        self.style.travel.mul_f32(0.75)
    }

    /// Lets a card that has just come grow out of `from`.
    pub fn grow(&mut self, id: Id, from: Rect, cx: &mut Context<Self>) {
        if !self.style.travel.is_zero() && self.scene.cards.rect(id).is_some() {
            self.moves.insert(id, (from, clock::now()));
            cx.notify();
        }
    }

    /// Where a card is drawn now: its place, or on its way there.
    pub fn shown(&self, id: Id) -> Option<Rect> {
        let to = self.scene.cards.rect(id)?;
        let Some((from, start)) = self.moves.get(&id) else {
            return Some(to);
        };
        if self.gesture.is_some() {
            return Some(to);
        }
        let t = settle((clock::since(*start).as_secs_f32() / self.slide()).min(1.));
        Some(Rect {
            origin: from.origin.lerp(to.origin, t),
            size: from.size.lerp(to.size, t),
        })
    }

    fn shown_shape(&self, shape: &Shape) -> Rect {
        match self.shape_moves.get(&shape.key) {
            Some((from, start)) => {
                let t = settle((clock::since(*start).as_secs_f32() / self.slide()).min(1.));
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
            .retain(|_, (_, start)| clock::since(*start).as_secs_f32() < slide);
        self.shape_moves
            .retain(|_, (_, start)| clock::since(*start).as_secs_f32() < slide);
        !self.moves.is_empty() || !self.shape_moves.is_empty()
    }

    /// Whether the person has moved the view or something on it since
    /// [`Self::untouch`].
    pub fn touched(&self) -> bool {
        self.touched
    }

    /// Says that the person moved the view by other means than the canvas.
    pub fn touch(&mut self) {
        self.touched = true;
    }

    pub fn untouch(&mut self) {
        self.touched = false;
    }

    /// How far a card is in the hand now.
    fn lift(&self, id: Id) -> f32 {
        self.lifts.get(&id).map_or(0., |lift| {
            let whole = self.style.lift.as_secs_f32();
            let part = if whole > 0. {
                settle((clock::since(lift.since).as_secs_f32() / whole).min(1.))
            } else {
                1.
            };
            let to = if lift.held { 1. } else { 0. };
            lift.from + (to - lift.from) * part
        })
    }

    pub(crate) fn hold(&mut self, ids: &[Id], held: bool) {
        for &id in ids {
            let from = self.lift(id);
            let since = clock::now();
            self.lifts.insert(id, Lift { held, from, since });
        }
    }

    /// Forgets cards that lie on the canvas again; whether any still moves.
    fn settle_lifts(&mut self) -> bool {
        let whole = self.style.lift;
        self.lifts
            .retain(|_, lift| lift.held || clock::since(lift.since) < whole);
        self.lifts
            .values()
            .any(|lift| clock::since(lift.since) < whole)
    }

    /// The canvas area in window pixels, as of the last frame.
    pub fn viewport(&self) -> Rect {
        self.viewport
    }

    /// Frame new content within a fixed time, including on the way out of a page.
    pub fn frame_view(&mut self, camera: Camera, duration: Duration, cx: &mut Context<Self>) {
        self.settle = None;
        if let Some((_, home)) = &mut self.opened {
            *home = camera;
        }
        let to = travel::Place { camera, open: 0. };
        self.travel = Some(travel::Travel::timed(self.place(), to, duration));
        self.tick(cx);
        cx.notify();
    }

    /// Where the view is, or is on its way to.
    pub fn heading(&self) -> Camera {
        let to = self.travel.map(|mut travel| travel.heading().camera);
        self.home().or(to).unwrap_or(self.camera)
    }

    /// Moves the view to `to`, unless a card is open.
    pub fn glide(&mut self, to: Camera, cx: &mut Context<Self>) {
        if self.opened.is_none() {
            self.animate(to, 0., cx);
        }
    }

    /// Comes to rest at `to` from `off` it, in points of the screen. A way it
    /// was on before goes on at its speed.
    pub fn arrive(&mut self, to: Camera, off: Point, cx: &mut Context<Self>) {
        self.opened = None;
        self.progress = 0.;
        self.camera = to;
        self.camera.pan(off);
        self.animate(to, 0., cx);
    }

    /// Leaves the open card for `camera` instead of where the view was before.
    pub fn back_to(&mut self, camera: Camera, cx: &mut Context<Self>) {
        if let Some((id, _)) = self.opened {
            self.opened = Some((id, camera));
            self.animate(camera, 0., cx);
        }
    }

    /// The open card is left for `camera` later, instead of where the view was.
    pub fn set_home(&mut self, camera: Camera) {
        if let Some((_, home)) = &mut self.opened {
            *home = camera;
        }
    }

    /// Where the view heads for lies this much further along, because what
    /// stands beside the canvas is about to take room from it or give it back.
    pub fn bear(&mut self, by: Point) {
        let on = |camera: &mut Camera| {
            let center = camera.center + by.scaled(1. / camera.zoom());
            *camera = Camera::new(center, camera.zoom());
        };
        if let Some((_, home)) = &mut self.opened {
            on(home);
        } else if let Some(travel) = &mut self.travel {
            on(&mut travel.heading().camera);
        }
    }

    /// The same for what is seen now, a frame at a time while that happens, so
    /// that everything on the canvas lies still on the screen.
    pub fn lean(&mut self, by: Point, cx: &mut Context<Self>) {
        if self.opened.is_none() {
            let center = self.camera.center + by.scaled(1. / self.camera.zoom());
            self.camera = Camera::new(center, self.camera.zoom());
            self.publish(cx);
        }
    }

    /// How far a card is open over the canvas: 0 not at all, 1 all the way.
    pub fn opening(&self) -> f32 {
        self.progress
    }

    pub fn image_bytes(&self) -> usize {
        self.images.bytes
    }
    /// The hand is chosen or the space bar held, so a drag moves the view.
    pub fn moves_by_hand(&self) -> bool {
        self.hand || self.space
    }
    pub fn set_hand(&mut self, hand: bool, cx: &mut Context<Self>) {
        if self.hand != hand {
            self.hand = hand;
            cx.notify();
        }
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
        self.settle = None;
        self.stalled = None;
        self.travel = None;
        self.opened = None;
        self.progress = 0.;
        self.camera = camera;
        self.publish(cx);
        cx.notify();
    }

    fn publish(&self, cx: &mut Context<Self>) {
        self.projection.publish(self.camera, self.viewport, cx);
    }

    pub fn manipulating(&self) -> bool {
        self.settle.is_some()
            || self.pushing()
            || self
                .gesture
                .as_ref()
                .is_some_and(|g| matches!(g.kind, input::Kind::Pan(_)))
    }

    fn place(&self) -> travel::Place {
        travel::Place {
            camera: self.camera,
            open: self.progress,
        }
    }

    fn animate(&mut self, camera: Camera, open: f32, cx: &mut Context<Self>) {
        self.settle = None;
        let to = travel::Place { camera, open };
        self.travel = Some(travel::Travel::new(to, self.travel));
        self.tick(cx);
        cx.notify();
    }

    pub fn travel_to(&mut self, id: Id, cx: &mut Context<Self>) {
        if let Some(rect) = self.scene.cards.rect(id) {
            self.selection.select(id, false);
            self.animate(Camera::frame(rect, self.viewport, 48.), 0., cx);
        }
    }

    /// Finish entry without painting the journey. An app has no scene rectangle.
    pub fn enter_now(&mut self, id: Id, cx: &mut Context<Self>) {
        let home = self.heading();
        self.settle = None;
        self.stalled = None;
        self.travel = None;
        self.opened = Some((id, home));
        self.progress = 1.;
        self.camera = self.scene.cards.rect(id).map_or(home, |rect| {
            self.selection.select(id, false);
            Camera::frame(rect, self.viewport, 0.)
        });
        self.publish(cx);
        cx.notify();
    }

    pub fn enter(&mut self, id: Id, cx: &mut Context<Self>) {
        if let Some(rect) = self.scene.cards.rect(id) {
            self.selection.select(id, false);
            // On a way somewhere, it comes back to the end of that.
            self.opened = Some((id, self.heading()));
            self.animate(Camera::frame(rect, self.viewport, 0.), 1., cx);
        }
    }

    pub fn back(&mut self, cx: &mut Context<Self>) {
        if let Some((_, camera)) = self.opened {
            self.animate(camera, 0., cx);
        }
    }

    fn tick(&mut self, cx: &mut Context<Self>) {
        let at = self.place();
        let Some(travel) = &mut self.travel else {
            return;
        };
        let response = if self.window_visible {
            self.style.travel
        } else {
            Duration::ZERO
        };
        let (next, there) = travel.step(at, clock::now(), response, self.viewport);
        (self.camera, self.progress) = (next.camera, next.open);
        if !there {
            self.publish(cx);
            self.watch_travel(cx);
            return;
        }
        self.finish_travel(cx);
    }

    /// A hidden canvas has no display link to deliver its arrival.
    pub fn set_window_visible(&mut self, visible: bool, cx: &mut Context<Self>) {
        self.window_visible = visible;
        if !visible && self.travel.is_some() {
            self.finish_travel(cx);
            cx.notify();
        }
    }

    fn finish_travel(&mut self, cx: &mut Context<Self>) {
        let Some(travel) = self.travel.take() else {
            return;
        };
        self.stalled = None;
        let to = travel.to();
        (self.camera, self.progress) = (to.camera, to.open);
        self.publish(cx);
        if to.open == 0. {
            self.opened = None;
        }
        cx.emit(Intent::Arrived {
            entered: self.entered().filter(|_| self.progress == 1.),
        });
    }

    // A covered HWND can still report visible. Keep one wakeup only while
    // travelling, in case the compositor stops delivering frames mid-flight.
    fn watch_travel(&mut self, cx: &mut Context<Self>) {
        self.advanced = self.stalled.is_some();
        if self.advanced {
            return;
        }
        self.stalled = Some(cx.spawn(async move |this, cx| loop {
            cx.background_executor()
                .timer(Duration::from_millis(150))
                .await;
            let again = this.update(cx, |this, cx| {
                if std::mem::take(&mut this.advanced) {
                    return true;
                }
                if this.travel.is_some() {
                    this.finish_travel(cx);
                    cx.notify();
                }
                false
            });
            if !matches!(again, Ok(true)) {
                break;
            }
        }));
    }

    /// Whether a travel is under way.
    pub fn travelling(&self) -> bool {
        self.travel.is_some()
    }
}

/// A critically damped spring over normalised time: it leaves gently,
/// covers most of the way early and settles without overshoot.
pub fn settle(x: f32) -> f32 {
    const K: f32 = 7.;
    let raw = |x: f32| 1. - (1. + K * x) * (-K * x).exp();
    (raw(x) / raw(1.)).min(1.)
}

#[cfg(test)]
mod tests;
