use super::*;
use crate::paint::logical;
use gpui::{
    DispatchPhase, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    PinchEvent, ScrollEvent, TouchPhase,
};
use model::Direction;
use std::collections::BTreeSet;

pub(super) struct Gesture {
    /// The press on the screen, which says how far the pointer has gone.
    start: Point,
    /// The same place on the canvas, which stays there while the view moves.
    pub from: Point,
    pub at: Point,
    button: MouseButton,
    /// What is in hand has begun to follow the pointer.
    moved: bool,
    /// The pointer has gone far enough for a drag.
    far: bool,
    /// The sides the view may go toward: left, top, right, bottom.
    armed: [bool; 4],
    /// The view is going toward a side, and when it last went on.
    pushed: Option<Instant>,
    pub kind: Kind,
}

impl Gesture {
    /// The card it carries, where it is a single one and the hand has moved.
    pub(super) fn carries(&self) -> Option<Id> {
        match &self.kind {
            Kind::Move(cards) if self.moved => match cards.as_slice() {
                [(id, _)] => Some(*id),
                _ => None,
            },
            _ => None,
        }
    }
}

pub(super) enum Kind {
    Pan(Camera),
    Marquee(BTreeSet<Id>),
    Move(Vec<(Id, Rect)>),
    Resize(Id, Rect),
    Connect(Id),
}

fn resize(mut rect: Rect, delta: Point) -> Rect {
    rect.size.x = (rect.size.x + delta.x).max(32.);
    rect.size.y = (rect.size.y + delta.y).max(32.);
    rect
}

/// How far the pointer is from each side: left, top, right, bottom.
fn room(view: Rect, at: Point) -> [f32; 4] {
    let (near, far) = (at - view.origin, view.end() - at);
    [near.x, near.y, far.x, far.y]
}

/// How near a side the view goes along with what is in hand.
const BAND: f32 = 56.;
/// How far toward a side the pointer goes to mean it, when pressed beside it.
const LEAN: f32 = 12.;
/// Points of the screen a second, at the side and beyond.
const SPEED: f32 = 1300.;
/// A frame that was missed moves the view no further than this.
const STEP: Duration = Duration::from_millis(50);
/// How near its end a press changes a card's size.
const CORNER: f32 = 12.;
/// How long after its last step a gesture of the wheel is over.
const SETTLES: Duration = Duration::from_millis(120);
/// And how long fingers that are still down may rest, should the word that
/// they lifted never come.
const RESTS: Duration = Duration::from_millis(1500);

impl Canvas {
    /// What lies under the pointer, for the card that answers to it.
    pub(super) fn point(&mut self, e: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.gesture.is_some() || self.opened.is_some() {
            return;
        }
        let at = logical(e.position);
        let card = self.scene.cards.hit(self.camera.world(at, self.viewport));
        let over = card.map(|id| (id, self.on_corner(id, at)));
        if self.over != over {
            self.over = over;
            cx.notify();
        }
    }

    pub(super) fn leave(&mut self, over: &bool, _: &mut Window, cx: &mut Context<Self>) {
        if !over && self.over.take().is_some() {
            cx.notify();
        }
    }

    /// Whether a press at `at` would change the size of the chosen card `id`.
    fn on_corner(&self, id: Id, at: Point) -> bool {
        let Some(rect) = self.scene.cards.rect(id) else {
            return false;
        };
        let left = self.camera.screen(rect.end(), self.viewport) - at;
        self.selection.ids.contains(&id) && left.x <= CORNER && left.y <= CORNER
    }

    pub fn zoom_at(&mut self, at: Point, factor: f32, end: bool, cx: &mut Context<Self>) {
        if self.opened.is_some() || self.gesture.is_some() {
            return;
        }
        self.stalled = None;
        self.travel = None;
        self.touched = true;
        self.camera.zoom_at(at, self.viewport, factor);
        self.publish(cx);
        self.finish_after_input(end, cx);
    }

    /// Move to an absolute position in the same gesture as wheel input.
    pub fn move_camera(&mut self, camera: Camera, cx: &mut Context<Self>) {
        if self.opened.is_some() || self.gesture.is_some() {
            return;
        }
        self.stalled = None;
        self.travel = None;
        self.touched = true;
        self.camera = camera;
        self.publish(cx);
        self.finish_after_input(false, cx);
    }

    pub(super) fn finish_after_input(&mut self, end: bool, cx: &mut Context<Self>) {
        // While the fingers of a gesture are down it is not over, however long
        // they rest: a page that came under the pointer must not take the rest
        // of it.
        let rest = if self.fingers { RESTS } else { SETTLES };
        self.settle = (!end).then(|| {
            let timer = cx.background_executor().timer(rest);
            cx.spawn(async move |canvas, cx| {
                timer.await;
                let _ = canvas.update(cx, |this, cx| {
                    this.settle = None;
                    this.fingers = false;
                    cx.notify();
                });
            })
        });
        cx.notify();
    }

    fn follow_fingers(&mut self, phase: TouchPhase) {
        match phase {
            TouchPhase::Started => self.fingers = true,
            TouchPhase::Ended | TouchPhase::Cancelled => self.fingers = false,
            TouchPhase::Moved => {}
        }
    }

    /// Moves it, or makes it nearer. What stands on it may pass this on.
    pub fn scroll(&mut self, e: &ScrollEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.opened.is_some() || self.gesture.is_some() {
            return;
        }
        let delta =
            logical(e.delta.pixel_delta_for_viewport(
                gpui::px(self.style.text_size * 2.),
                window.viewport_size(),
            ));
        self.follow_fingers(e.touch_phase);
        if e.modifiers.control || e.modifiers.platform {
            self.swipe = None;
            self.zoom_at(logical(e.position), (delta.y * 0.004).exp(), false, cx);
        } else if !self.swiped(delta, e, cx) {
            // Precise wheel deltas already include OS momentum.
            let mut camera = self.camera;
            camera.pan(delta);
            self.move_camera(camera, cx);
        }
        cx.stop_propagation();
    }

    pub(super) fn pinch(&mut self, e: &PinchEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.opened.is_some() || self.gesture.is_some() {
            return;
        }
        self.zoom_at(
            logical(e.position),
            1. + e.delta,
            matches!(e.phase, TouchPhase::Ended | TouchPhase::Cancelled),
            cx,
        );
        cx.stop_propagation();
    }

    pub(super) fn down(&mut self, e: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.opened.is_some() {
            return;
        }
        self.cancel();
        self.first_press = None;
        self.fingers = false;
        self.swipe = None;
        self.cards.pressed();
        self.focus.focus(window, cx);
        self.stalled = None;
        self.travel = None;
        self.touched = true;
        let start = logical(e.position);
        let point = self.camera.world(start, self.viewport);
        let kind = if e.button == MouseButton::Middle || self.moves_by_hand() {
            Kind::Pan(self.camera)
        } else if let Some(id) = self.scene.cards.hit(point) {
            let Some(rect) = self.scene.cards.rect(id) else {
                return;
            };
            if e.modifiers.alt && self.style.connects {
                Kind::Connect(id)
            } else if e.click_count >= 2 {
                cx.emit(Intent::Open(id));
                return;
            } else if self.on_corner(id, start) {
                Kind::Resize(id, rect)
            } else {
                if e.modifiers.shift || !self.selection.ids.contains(&id) {
                    self.selection.select(id, e.modifiers.shift);
                } else {
                    self.selection.focus = Some(id);
                }
                Kind::Move(self.selection.cards(&self.scene.cards))
            }
        } else {
            if !e.modifiers.shift {
                self.selection = Selection::default();
            }
            Kind::Marquee(self.selection.ids.clone())
        };
        self.gesture = Some(Gesture {
            start,
            from: point,
            at: start,
            moved: false,
            far: false,
            armed: room(self.viewport, start).map(|room| room >= BAND),
            pushed: None,
            kind,
            button: e.button,
        });
        let hit = self.scene.cards.hit(point);
        let still = self.stills.iter().find(|(id, _)| hit == Some(*id));
        if let Some(&(id, page)) = still {
            self.press_page(id, page, e);
        }
        cx.notify();
    }

    /// Whether something chosen moves with the pointer.
    pub fn carries(&self) -> bool {
        let gesture = self.gesture.as_ref();
        gesture.is_some_and(|g| g.moved && matches!(g.kind, Kind::Move(_)))
    }

    /// Yield an already moving selection to a drop target outside the canvas.
    /// Restore the scene so only the eventual drop can change the stored bounds.
    pub fn take_drag(&mut self, cx: &mut Context<Self>) -> Option<Id> {
        let gesture = self.gesture.as_ref()?;
        if !gesture.moved || !matches!(gesture.kind, Kind::Move(_)) {
            return None;
        }
        let id = self.selection.focus?;
        self.cancel();
        self.publish(cx);
        cx.notify();
        Some(id)
    }

    pub(super) fn capture(&self, window: &mut Window, cx: &Context<Self>) {
        let weak = cx.weak_entity();
        window.on_mouse_event(move |e: &MouseMoveEvent, phase, _, cx| {
            if phase == DispatchPhase::Capture {
                let _ = weak.update(cx, |this, cx| {
                    if this.gesture.is_some() {
                        this.drag(logical(e.position));
                        this.publish(cx);
                        cx.notify();
                    }
                });
            }
        });
        let weak = cx.weak_entity();
        window.on_mouse_event(move |e: &MouseUpEvent, phase, _, cx| {
            if phase == DispatchPhase::Capture {
                let _ = weak.update(cx, |this, cx| {
                    if this.gesture.as_ref().is_some_and(|g| g.button == e.button) {
                        this.drag(logical(e.position));
                        this.publish(cx);
                        this.finish(cx);
                    }
                });
            }
        });
    }

    fn drag(&mut self, at: Point) {
        let Some(g) = &mut self.gesture else {
            return;
        };
        g.at = at;
        let away = at - g.start;
        g.far |= away.x.hypot(away.y) >= self.style.drag;
        let room = room(self.viewport, at);
        let toward = [-away.x, -away.y, away.x, away.y];
        for (side, armed) in g.armed.iter_mut().enumerate() {
            *armed |= room[side] >= BAND || toward[side] >= LEAN;
        }
        let cards = matches!(g.kind, Kind::Move(_) | Kind::Resize(..));
        if !g.moved && cards && !g.far {
            return;
        }
        let begins = !std::mem::replace(&mut g.moved, true);
        let held: Vec<Id> = match &g.kind {
            Kind::Move(cards) if begins => cards.iter().map(|(id, _)| *id).collect(),
            _ => Vec::new(),
        };
        // What was still on its way is where the hand has it now.
        self.moves.retain(|id, _| !held.contains(id));
        self.hold(&held, true);
        self.follow();
        let still = self.push() == Point::default();
        if let Some(g) = &mut self.gesture {
            g.pushed = (!still).then(|| g.pushed.unwrap_or_else(clock::now));
        }
    }

    /// Puts what is in hand where the pointer is now.
    fn follow(&mut self) {
        let Some(g) = &self.gesture else {
            return;
        };
        let to = self.camera.world(g.at, self.viewport);
        let delta = to - g.from;
        match &g.kind {
            Kind::Pan(start) => {
                self.camera = *start;
                self.camera.pan(g.at - g.start);
            }
            Kind::Marquee(base) => {
                self.selection
                    .marquee(&self.scene.cards, Rect::between(g.from, to), base)
            }
            Kind::Move(original) => {
                for &(id, r) in original {
                    self.scene.cards.set(id, r.translated(delta));
                }
            }
            Kind::Resize(id, r) => {
                self.scene.cards.set(*id, resize(*r, delta));
            }
            Kind::Connect(_) => {}
        }
    }

    /// How fast the view goes toward the sides the pointer is near, faster the
    /// nearer, in points of the screen a second.
    fn push(&self) -> Point {
        let gesture = self.gesture.as_ref();
        let Some(g) = gesture.filter(|g| g.far && !matches!(g.kind, Kind::Pan(_))) else {
            return Point::default();
        };
        let room = room(self.viewport, g.at);
        let [left, top, right, bottom] = std::array::from_fn(|side| {
            let near = ((BAND - room[side]) / BAND).clamp(0., 1.);
            if g.armed[side] {
                near * near * SPEED
            } else {
                0.
            }
        });
        Point::new(right - left, bottom - top)
    }

    pub(super) fn pushing(&self) -> bool {
        self.gesture.as_ref().is_some_and(|g| g.pushed.is_some())
    }

    /// Goes a frame further toward the side the pointer rests at.
    pub(super) fn push_on(&mut self, cx: &mut Context<Self>) {
        let push = self.push();
        if push == Point::default() {
            return;
        }
        let Some(last) = self.gesture.as_mut().and_then(|g| g.pushed.as_mut()) else {
            return;
        };
        let passed = clock::since(*last).min(STEP);
        *last = clock::now();
        self.camera.pan(push.scaled(-passed.as_secs_f32()));
        self.follow();
        self.publish(cx);
        cx.notify();
    }

    fn finish(&mut self, cx: &mut Context<Self>) {
        // A click, not a drag: it was meant for the page.
        if let Some((id, at, high)) = self.page_press.take()
            && let Some(g) = &self.gesture
            && !g.moved
            && matches!(g.kind, Kind::Move(_))
        {
            cx.emit(Intent::PressPage { id, at, high });
        }
        if let Some(g) = &self.gesture {
            let changed = |&(id, r): &(Id, Rect)| {
                self.scene
                    .cards
                    .rect(id)
                    .filter(|v| *v != r)
                    .map(|v| (id, v))
            };
            let edits = match &g.kind {
                Kind::Move(cards) => cards.iter().filter_map(changed).collect::<Vec<_>>(),
                Kind::Resize(id, r) => changed(&(*id, *r)).into_iter().collect(),
                Kind::Connect(from) => {
                    if let Some(to) = self.scene.cards.hit(self.camera.world(g.at, self.viewport))
                        && to != *from
                    {
                        cx.emit(Intent::Connect { from: *from, to });
                    }
                    Vec::new()
                }
                _ => Vec::new(),
            };
            if !edits.is_empty() {
                // They stay where they were let go. A place that is refused
                // comes back with the next scene.
                self.let_go();
                self.gesture = None;
                cx.emit(Intent::Place(edits));
            }
        }
        self.cancel();
        cx.notify();
    }

    /// Puts the cards in the hand back on the canvas.
    fn let_go(&mut self) {
        let lifts = self.lifts.iter().filter(|(_, lift)| lift.held);
        let held: Vec<Id> = lifts.map(|(id, _)| *id).collect();
        self.hold(&held, false);
    }

    /// A press went down on a page that cannot take it.
    pub(super) fn press_page(&mut self, id: Id, page: Rect, e: &MouseDownEvent) {
        let plain = !e.modifiers.modified() && e.click_count == 1;
        let moving = matches!(&self.gesture, Some(g) if matches!(g.kind, Kind::Move(_)));
        let at = logical(e.position) - page.origin;
        let at = Point::new(at.x / page.size.x, at.y / page.size.y);
        if plain && moving && (0. ..1.).contains(&at.x) && (0. ..1.).contains(&at.y) {
            self.page_press = Some((id, at, page.size.y / page.size.x));
            // A second click soon opens it, as on a page that was live.
            self.first_press = Some(id);
        }
    }

    pub(super) fn cancel(&mut self) {
        self.page_press = None;
        self.connecting = None;
        self.let_go();
        if let Some(g) = self.gesture.take() {
            match g.kind {
                Kind::Move(original) => {
                    for (id, r) in original {
                        self.scene.cards.set(id, r);
                    }
                }
                Kind::Resize(id, r) => {
                    self.scene.cards.set(id, r);
                }
                _ => {}
            }
        }
    }

    pub(super) fn key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = e.keystroke.key.as_str();
        let mods = e.keystroke.modifiers;
        let focus = self.selection.focus;
        // What a page or a card with the keyboard leaves is not the canvas's.
        if key != "escape" && !self.focus.is_focused(window) {
            return;
        }
        if key == "escape" {
            self.cancel();
            cx.emit(Intent::Back);
        } else if self.opened.is_some() || self.gesture.is_some() {
            return;
        } else {
            match key {
                "space" => self.space = true,
                "enter" => {
                    if let Some(to) = focus {
                        if let Some(from) = self.connecting.take() {
                            if from != to {
                                cx.emit(Intent::Connect { from, to });
                            }
                        } else {
                            cx.emit(Intent::Open(to));
                        }
                    }
                }
                "c" if self.style.connects && !mods.platform && !mods.control => {
                    self.connecting = focus
                }
                "+" | "=" | "-" => self.zoom_at(
                    self.viewport.center(),
                    if key == "-" { 0.8 } else { 1.25 },
                    false,
                    cx,
                ),
                "left" | "right" | "up" | "down" => {
                    let (dir, delta) = match key {
                        "left" => (Direction::Left, Point::new(-8., 0.)),
                        "right" => (Direction::Right, Point::new(8., 0.)),
                        "up" => (Direction::Up, Point::new(0., -8.)),
                        _ => (Direction::Down, Point::new(0., 8.)),
                    };
                    if mods.alt {
                        let mut edits = self.selection.cards(&self.scene.cards);
                        edits.retain_mut(|(_, r)| {
                            *r = if mods.shift {
                                resize(*r, delta)
                            } else {
                                r.translated(delta)
                            };
                            r.valid()
                        });
                        if !edits.is_empty() {
                            cx.emit(Intent::Place(edits));
                        }
                    } else if let Some(id) = self.scene.cards.next(focus, dir) {
                        self.go(id, mods.shift, cx);
                    }
                }
                "tab" | "home" | "end" => {
                    let order = self.scene.cards.reading_order();
                    let index = focus.and_then(|id| order.iter().position(|v| *v == id));
                    let target = match key {
                        "home" => order.first(),
                        "end" => order.last(),
                        _ if mods.shift => order.get(index.unwrap_or(order.len()).wrapping_sub(1)),
                        _ => order.get(index.map_or(0, |i| i + 1)),
                    };
                    let Some(&id) = target else {
                        return;
                    };
                    self.go(id, false, cx);
                }
                _ => return,
            }
        }
        cx.notify();
        cx.stop_propagation();
    }

    fn go(&mut self, id: Id, extend: bool, cx: &mut Context<Self>) {
        self.touched = true;
        self.selection.select(id, extend);
        let Some(r) = self.scene.cards.rect(id) else {
            return;
        };
        let projected = self.camera.project(r, self.viewport);
        let safe = self.viewport.expand(self.viewport.size.scaled(-0.05));
        if projected.origin.x < safe.origin.x
            || projected.origin.y < safe.origin.y
            || projected.end().x > safe.end().x
            || projected.end().y > safe.end().y
        {
            self.animate(Camera::new(r.center(), self.camera.zoom()), 0., cx);
        }
    }
}
