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

impl Canvas {
    pub fn zoom_at(&mut self, at: Point, factor: f32, end: bool, cx: &mut Context<Self>) {
        if self.opened.is_some() || self.gesture.is_some() {
            return;
        }
        self.travel = None;
        self.camera.zoom_at(at, self.viewport, factor);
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
            self.travel = None;
            self.camera.pan(delta);
            cx.notify();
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
        self.focus.focus(window, cx);
        self.travel = None;
        let start = logical(e.position);
        let point = self.camera.world(start, self.viewport);
        let kind = if e.button == MouseButton::Middle || self.space {
            Kind::Pan(self.camera)
        } else if let Some(id) = self.scene.cards.hit(point) {
            let Some(rect) = self.scene.cards.rect(id) else {
                return;
            };
            let corner = self.camera.screen(rect.end(), self.viewport) - start;
            if e.modifiers.alt {
                Kind::Connect(id)
            } else if e.click_count >= 2 {
                cx.emit(Intent::Open(id));
                return;
            } else if self.selection.ids.contains(&id) && corner.x <= 12. && corner.y <= 12. {
                Kind::Resize(id, rect)
            } else {
                if e.modifiers.shift || !self.selection.ids.contains(&id) {
                    self.selection.select(id, e.modifiers.shift);
                } else {
                    self.selection.focus = Some(id);
                }
                let original = self
                    .selection
                    .ids
                    .iter()
                    .filter_map(|&id| Some((id, self.scene.cards.rect(id)?)))
                    .collect();
                Kind::Move(original)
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
            kind,
            button: e.button,
        });
        cx.notify();
    }

    pub(super) fn capture(&self, window: &mut Window, cx: &Context<Self>) {
        let weak = cx.weak_entity();
        window.on_mouse_event(move |e: &MouseMoveEvent, phase, _, cx| {
            if phase == DispatchPhase::Capture {
                let _ = weak.update(cx, |this, cx| {
                    if this.gesture.is_some() {
                        this.drag(logical(e.position));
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
                cx.emit(Intent::Place(edits));
            }
        }
        self.cancel();
        cx.notify();
    }

    pub(super) fn cancel(&mut self) {
        self.connecting = None;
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
                "c" if !mods.platform && !mods.control => self.connecting = focus,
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
                        let edits = self
                            .selection
                            .ids
                            .iter()
                            .filter_map(|&id| {
                                let r = self.scene.cards.rect(id)?;
                                let r = if mods.shift {
                                    resize(r, delta)
                                } else {
                                    r.translated(delta)
                                };
                                r.valid().then_some((id, r))
                            })
                            .collect::<Vec<_>>();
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
