//! A search in the hand. All of it would hide what it is carried over, so it
//! is its own cover as long as it is carried. Let go, it grows back into
//! itself where it lies then.

use std::sync::Arc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, px, size, Context, Entity, IntoElement, ParentElement as _, Render, RenderImage,
    Styled as _, Window,
};
use zephium_canvas::model::rows::{Row, Thing, Wants};
use zephium_canvas::model::{Camera, Point, Rect};
use zephium_ui::movement::Opening;
use zephium_ui::parts::card::{piece, Hold};
use zephium_ui::parts::cover::{shape, words_high, Cover};
use zephium_ui::tokens::{motion, size as sizes, space, ActiveLook as _};

use super::gather::{Reads, Subject, PICTURES};
use super::{between, Shell};
use crate::model::{Card, CardId};
use crate::shell::canvas_id;
use crate::shell::search::UNSEEN;

/// Its words come after this part of its way, and it is as high as they need
/// before they are read.
const WORDS: f32 = 0.35;
const HIGH: f32 = 0.7;

pub(in crate::shell) struct HandLayer {
    frame: Entity<(Camera, Rect)>,
    holds: Option<Held>,
    reads: Reads,
    way: Opening,
}

struct Held {
    card: CardId,
    subject: Subject,
    /// Where the search lies on the canvas.
    at: Rect,
    /// The point of it the hand has, as a part of its size.
    grip: Point,
    /// Where the hand is on the canvas.
    hand: Point,
    /// What the picture of the cover comes out of, from the corner of the
    /// search.
    from: Option<Rect>,
    /// It was given to another one, and goes back into nothing.
    given: bool,
}

impl HandLayer {
    pub fn new(frame: Entity<(Camera, Rect)>) -> Self {
        Self {
            frame,
            holds: None,
            reads: Reads::default(),
            way: Opening::new(motion::fold(), motion::open()),
        }
    }

    /// Something is in the hand, or on its way out of it.
    pub fn is_seen(&self) -> bool {
        self.holds.is_some()
    }

    /// What is in the hand now.
    pub fn holds(&self) -> Option<CardId> {
        let held = self.holds.as_ref().filter(|_| self.way.heads_open());
        held.map(|held| held.card)
    }

    fn take(
        &mut self,
        held: Held,
        pictures: Vec<Arc<RenderImage>>,
        at_once: bool,
        cx: &mut Context<Self>,
    ) {
        if self.holds.as_ref().is_none_or(|old| old.card != held.card) {
            self.way.turn(false, true);
        }
        // What it is made of is there at once: it is never seen empty.
        self.reads = Reads::default();
        self.reads.knows(held.subject.id, pictures);
        self.holds = Some(held);
        self.way.turn(true, at_once);
        cx.notify();
    }

    fn lies(&mut self, at: Rect, hand: Option<Point>, cx: &mut Context<Self>) {
        let Some(held) = &mut self.holds else { return };
        if held.at != at || hand.is_some_and(|hand| hand != held.hand) {
            held.at = at;
            held.hand = hand.unwrap_or(held.hand);
            cx.notify();
        }
    }

    fn let_go(&mut self, given: bool, at_once: bool, cx: &mut Context<Self>) {
        if let Some(held) = &mut self.holds {
            held.given = given;
            self.way.turn(false, at_once);
            cx.notify();
        }
    }
}

impl Render for HandLayer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let root = div().absolute().inset_0().overflow_hidden();
        if self.way.step(cx.background_executor().now()) {
            window.request_animation_frame();
        } else if !self.way.heads_open() {
            self.holds = None;
        }
        let Some(held) = &self.holds else {
            return root;
        };
        let wide = f32::from(sizes::in_hand());
        let small = Point::new(wide, (wide / shape(1)).round());
        let (camera, view) = *self.frame.read(cx);
        let off = Point::default() - view.origin;
        let hand = camera.screen(held.hand, view) + off;
        let grip = Point::new(held.grip.x * small.x, held.grip.y * small.y);
        let to = Rect::new(hand.x - grip.x, hand.y - grip.y, small.x, small.y);
        // It fades where the picture itself stands, not on the way there.
        let seen = (self.way.part() / UNSEEN).min(1.);
        let part = ((self.way.part() - UNSEEN) / (1. - UNSEEN)).max(0.);
        let from = held.from.filter(|_| !held.given);
        // Its ground would darken the picture while one fades over the other.
        let has_ground = from.is_none() || part > 0.;
        let at = match from {
            Some(from) => {
                let from = camera.project(from.translated(held.at.origin), view);
                between(from.translated(off), to, part)
            }
            // It comes and goes around the point the hand has.
            None => {
                let by = 0.86 + 0.14 * part;
                let corner = hand - grip.scaled(by);
                Rect::new(corner.x, corner.y, small.x * by, small.y * by)
            }
        };
        let (inside, said) = self.reads.inside(&held.subject);
        let words = ((part - WORDS) / (1. - WORDS)).clamp(0., 1.);
        let cover = Cover::new(
            "in-hand",
            size(px(at.size.x), px(at.size.y)),
            held.subject.name.clone(),
            inside,
        )
        .said(said)
        .when(held.subject.when.clone())
        .marks(held.subject.marks.clone())
        .coming(words, 1. - part);
        let hold = Hold {
            lift: part,
            ..Hold::default()
        };
        let around = space::s4() * part;
        // Under the picture there is room for the words as they come.
        let high = px(at.size.y) + (words_high() + space::s4()) * (part / HIGH).min(1.);
        root.child(
            div()
                .absolute()
                .left(px(at.origin.x) - around)
                .top(px(at.origin.y) - around)
                .opacity(seen)
                .child(
                    piece(hold, &cx.look())
                        .when(!has_ground, |el| el.bg(gpui::transparent_black()))
                        .overflow_hidden()
                        .p(around)
                        .w(px(at.size.x) + around * 2.)
                        .h(high + around * 2.)
                        .child(cover),
                ),
        )
    }
}

impl Shell {
    /// Goes along with a search that is carried, as its cover. Whether one is
    /// over another that would take it.
    pub(in crate::shell) fn follow_carried(&mut self, cx: &mut Context<Self>) -> Option<CardId> {
        let canvas = self.canvas.read(cx);
        let (held, hand) = (canvas.in_hand(), canvas.hand());
        let held = held.map(|(id, at)| (CardId::from(id), at)).zip(hand);
        let held = held.filter(|((card, _), _)| self.layer_of(*card, cx).is_some());
        let holds = self.hand.read(cx).holds();
        let reduce = self.reduce();
        match held {
            Some(((card, at), hand)) if holds == Some(card) => {
                let hand = Some(hand);
                self.hand.update(cx, |layer, cx| layer.lies(at, hand, cx));
            }
            Some(((card, at), hand)) => {
                let subject = self.cover_alone(card, cx)?;
                let layer = self.layer_of(card, cx)?;
                let by = hand - at.origin;
                let grip = Point::new(by.x / at.size.x.max(1.), by.y / at.size.y.max(1.));
                let held = Held {
                    card,
                    subject,
                    at,
                    grip: Point::new(grip.x.clamp(0., 1.), grip.y.clamp(0., 1.)),
                    hand,
                    from: layer.read(cx).picture_within(),
                    given: false,
                };
                let pictures = layer.read(cx).covers(PICTURES);
                self.hand
                    .update(cx, |layer, cx| layer.take(held, pictures, reduce, cx));
                self.fade_held(card, true, cx);
            }
            None => {
                if let Some(card) = holds {
                    self.hand
                        .update(cx, |layer, cx| layer.let_go(false, reduce, cx));
                    self.fade_held(card, false, cx);
                }
                let card = self.hand.read(cx).holds.as_ref().map(|held| held.card);
                let at = card.and_then(|card| self.canvas.read(cx).shown(canvas_id(card)));
                if let Some(at) = at {
                    self.hand.update(cx, |layer, cx| layer.lies(at, None, cx));
                }
            }
        }
        let ((card, _), hand) = held?;
        self.compares_with(card, hand, cx)
    }

    /// Another one took what was in the hand.
    pub(in crate::shell) fn hand_gave(&mut self, cx: &mut Context<Self>) {
        let reduce = self.reduce();
        let given = self.hand.read(cx).holds();
        self.hand
            .update(cx, |layer, cx| layer.let_go(true, reduce, cx));
        if let Some(card) = given {
            self.fade_held(card, false, cx);
        }
    }

    fn fade_held(&self, card: CardId, away: bool, cx: &mut Context<Self>) {
        let reduce = self.reduce();
        if let Some(layer) = self.layer_of(card, cx) {
            layer.update(cx, |layer, cx| layer.in_hand(away, reduce, cx));
        }
    }

    /// What one thing of a row looks like by itself.
    pub(in crate::shell) fn cover_alone(&self, card: CardId, cx: &gpui::App) -> Option<Subject> {
        let id = canvas_id(card);
        let things = self.rows.order.iter().flat_map(|row| &row.things);
        let known = things.copied().find(|thing| thing.id == id);
        let thing = known.unwrap_or(Thing {
            id,
            wants: Wants::default(),
            put: None,
        });
        let row = Row {
            id,
            things: vec![thing],
            ..Row::default()
        };
        let mut subject = self.cover_of(&row, cx)?;
        let of: &Card = self.card(card).or_else(|| self.run_cards().get(&card))?;
        subject.name = self.thing_called(of, cx);
        Some(subject)
    }
}

#[cfg(test)]
mod tests {
    use gpui::{MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PlatformInput};

    use super::*;
    use crate::shell::bench::{run, Bench};
    use crate::shell::rows::tests::{asks, draw};

    fn does(b: &mut Bench, event: PlatformInput) -> anyhow::Result<()> {
        b.cx.update_window(b.window, |_, w, cx| {
            w.dispatch_event(event, cx);
        })?;
        draw(b)
    }

    #[test]
    fn what_is_carried_is_its_cover_until_it_is_let_go() -> anyhow::Result<()> {
        run(|b| {
            let card = asks(b, "descale a kettle")?;
            let (from, was) = b.update(|s, _, cx| {
                let at = s.canvas.read(cx).shown(canvas_id(card)).expect("it stands");
                let layer = s.layer_of(card, cx).expect("it is near");
                let name = layer.read(cx).a_name().expect("it has one");
                let canvas = s.canvas.read(cx);
                let name = canvas.camera().screen(name, canvas.viewport());
                (gpui::point(px(name.x), px(name.y)), at.origin)
            })?;
            let to = gpui::point(from.x * 1.2, from.y * 1.4);
            let button = MouseButton::Left;
            let down = MouseDownEvent {
                button,
                position: from,
                click_count: 1,
                ..Default::default()
            };
            does(b, PlatformInput::MouseDown(down))?;
            for at in [gpui::point(from.x * 1.1, from.y * 1.2), to] {
                let moves = MouseMoveEvent {
                    position: at,
                    pressed_button: Some(button),
                    ..Default::default()
                };
                does(b, PlatformInput::MouseMove(moves))?;
            }
            let holds = |b: &mut Bench| b.update(|s, _, cx| s.hand.read(cx).holds());
            assert_eq!(holds(b)?, Some(card));
            let up = MouseUpEvent {
                button,
                position: to,
                click_count: 1,
                ..Default::default()
            };
            does(b, PlatformInput::MouseUp(up))?;
            assert_eq!(holds(b)?, None);
            for _ in 0..30 {
                b.cx.advance_clock(zephium_ui::motion::FADE);
                b.cx.update_window(b.window, |_, w, cx| w.simulate_next_frame(cx))?;
                draw(b)?;
            }
            b.update(|s, _, cx| {
                // It is there itself again, where the hand left it.
                assert!(!s.hand.read(cx).is_seen());
                let layer = s.layer_of(card, cx).expect("it is near");
                assert!(!layer.read(cx).is_in_hand());
                let at = s.canvas.read(cx).shown(canvas_id(card)).expect("it stands");
                assert!(at.origin.x > was.x && at.origin.y > was.y);
            })
        })
    }
}
