use super::*;
use crate::paint::logical;
use gpui::{
    DispatchPhase, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    PinchEvent, ScrollEvent, TouchPhase,
};
use model::Direction;
use std::collections::BTreeSet;

pub(super) struct Gesture {
    pub start: Point,
    pub at: Point,
    button: MouseButton,
    /// The pointer has gone far enough for a drag.
    moved: bool,
    activate: Option<Id>,
    pub kind: Kind,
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

/// How near its end a press changes a card's size.
const CORNER: f32 = 12.;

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
        self.travel = None;
        self.touched = true;
        self.camera = camera;
        self.publish(cx);
        self.finish_after_input(false, cx);
    }

    fn finish_after_input(&mut self, end: bool, cx: &mut Context<Self>) {
        self.settle = (!end).then(|| {
            let timer = cx.background_executor().timer(Duration::from_millis(120));
            cx.spawn(async move |canvas, cx| {
                timer.await;
                let _ = canvas.update(cx, |this, cx| {
                    this.settle = None;
                    cx.notify();
                });
            })
        });
        cx.notify();
    }

    pub(super) fn scroll(&mut self, e: &ScrollEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.opened.is_some() || self.gesture.is_some() {
            return;
        }
        let delta =
            logical(e.delta.pixel_delta_for_viewport(
                gpui::px(self.style.text_size * 2.),
                window.viewport_size(),
            ));
        if e.modifiers.control || e.modifiers.platform {
            self.zoom_at(logical(e.position), (delta.y * 0.004).exp(), false, cx);
        } else {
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
        let start = logical(e.position);
        let point = self.camera.world(start, self.viewport);
        let hit = self.scene.cards.hit(point);
        // A native press may also bubble through the canvas. Never steal
        // focus or detach its page between mouse-down and mouse-up.
        if e.button == MouseButton::Left
            && !self.moves_by_hand()
            && hit.is_some_and(|id| {
                self.placements.iter().any(|p| {
                    p.id == id
                        && self.cards.in_use(id)
                        && p.clip.overlaps(Rect::between(start, start))
                })
            })
        {
            return;
        }
        self.cancel();
        self.cards.pressed();
        self.focus.focus(window, cx);
        self.travel = None;
        self.touched = true;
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
            at: start,
            moved: false,
            activate: hit.filter(|_| {
                matches!(kind, Kind::Move(_))
                    && e.modifiers == gpui::Modifiers::default()
                    && self.selection.ids.len() == 1
            }),
            kind,
            button: e.button,
        });
        cx.notify();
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
        let cards = matches!(g.kind, Kind::Move(_) | Kind::Resize(..));
        if !g.moved && cards && away.x.hypot(away.y) < self.style.drag {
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
        let Some(g) = &self.gesture else {
            return;
        };
        let delta = (at - g.start).scaled(self.camera.zoom().recip());
        match &g.kind {
            Kind::Pan(start) => {
                self.camera = *start;
                self.camera.pan(at - g.start);
            }
            Kind::Marquee(base) => self.selection.marquee(
                &self.scene.cards,
                Rect::between(
                    self.camera.world(g.start, self.viewport),
                    self.camera.world(at, self.viewport),
                ),
                base,
            ),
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

    fn finish(&mut self, cx: &mut Context<Self>) {
        if let Some(g) = &self.gesture {
            if !g.moved
                && let Some(id) = g.activate
            {
                cx.emit(Intent::Activate(id));
            }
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

    pub(super) fn cancel(&mut self) {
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

    pub(super) fn key(&mut self, e: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let key = e.keystroke.key.as_str();
        let mods = e.keystroke.modifiers;
        let focus = self.selection.focus;
        if key == "space"
            && !e.is_held
            && mods == gpui::Modifiers::default()
            && let Some(id) = self.entered().or_else(|| self.over.map(|o| o.0)).or(focus)
            && self.gesture.is_none()
            && self.cards.can_look(id)
        {
            cx.emit(Intent::Look(id));
        } else if key == "escape" {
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
