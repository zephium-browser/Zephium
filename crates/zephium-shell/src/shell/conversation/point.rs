//! What is named in the conversation is shown where it stands on the canvas,
//! and the other way round. Nothing moves for it: only a line comes around
//! the thing, and the view stays until one presses.

use std::time::Instant;

use gpui::{
    div, px, Context, Entity, IntoElement, ParentElement as _, Render, SharedString, Styled as _,
    Window,
};
use zephium_canvas::model::{Camera, Rect};
use zephium_canvas::Canvas;
use zephium_ui::parts::companion::ring;
use zephium_ui::tokens::{motion, radius, ActiveLook as _};

use crate::model::{self as m, CardId};
use crate::shell::page::talk::same_page;
use crate::shell::{canvas_id, Shell};

/// The line around it, over the canvas.
pub(in crate::shell) struct Around {
    frame: Entity<(Camera, Rect)>,
    at: Option<Rect>,
    shown: bool,
    part: f32,
    last: Option<Instant>,
}

impl Around {
    pub fn new(canvas: &Entity<Canvas>, cx: &mut Context<Self>) -> Self {
        let frame = canvas.read(cx).projection.frame.clone();
        cx.observe(&frame, |this: &mut Self, _, cx| {
            if this.at.is_some() {
                cx.notify();
            }
        })
        .detach();
        Self {
            frame,
            at: None,
            shown: false,
            part: 0.,
            last: None,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.at.is_none()
    }

    fn show(&mut self, at: Option<Rect>, cx: &mut Context<Self>) {
        self.shown = at.is_some();
        self.at = at.or(self.at);
        self.last = None;
        cx.notify();
    }
}

impl Render for Around {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = cx.look();
        let now = cx.background_executor().now();
        let time = match self.shown {
            true => motion::warm(),
            false => motion::cool(),
        };
        let gone = self.last.map_or(0., |last| (now - last).as_secs_f32());
        let step = match look.reduce_motion {
            true => 1.,
            false => gone / time.as_secs_f32(),
        };
        self.part = match self.shown {
            true => (self.part + step).min(1.),
            false => (self.part - step).max(0.),
        };
        let goal = if self.shown { 1. } else { 0. };
        self.last = (self.part != goal).then_some(now);
        if self.last.is_some() {
            window.request_animation_frame();
        } else if !self.shown {
            self.at = None;
        }
        let around = self.at.map(|at| {
            let (camera, view) = *self.frame.read(cx);
            let at = camera.project(at, view);
            let corner = px(f32::from(radius::card()) * camera.zoom().min(1.));
            div()
                .absolute()
                .left(px(at.origin.x))
                .top(px(at.origin.y))
                .w(px(at.size.x))
                .h(px(at.size.y))
                .opacity(self.part)
                .child(ring(corner, look.ink.secondary))
        });
        div()
            .relative()
            .size_full()
            .overflow_hidden()
            .children(around)
    }
}

impl Shell {
    /// Where this page or card stands on the canvas in front.
    fn lies_here(&self, card: Option<CardId>, url: Option<&SharedString>) -> Option<CardId> {
        card.filter(|id| self.card(*id).is_some()).or_else(|| {
            let url = url?;
            let is = |id: &CardId| {
                let own = self.card_url(*id);
                same_page(own.as_deref(), url)
            };
            self.cards().iter().map(|c| c.id).find(is)
        })
    }

    pub(in crate::shell) fn point_at(&mut self, card: Option<CardId>, cx: &mut Context<Self>) {
        if self.companion.pointed == card {
            return;
        }
        self.companion.pointed = card;
        let lies = card.and_then(|card| self.canvas.read(cx).lies(canvas_id(card)));
        self.around.update(cx, |around, cx| around.show(lies, cx));
        cx.notify();
    }

    /// One of the things an answer is about.
    pub(super) fn thing_named(
        &mut self,
        (card, url): (Option<CardId>, Option<&SharedString>),
        goes: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let there = self.lies_here(card, url);
        if !goes {
            return self.point_at(there, cx);
        }
        self.point_at(None, cx);
        match (there, url) {
            (Some(card), _) => self.open_card(card, w, cx),
            (None, Some(url)) => self.open_page(url.to_string(), m::Origin::Field),
            (None, None) => {}
        }
    }

    /// What the pointer is on, on the canvas, lights up in the conversation.
    pub(in crate::shell) fn hear_canvas(&mut self, cx: &mut Context<Self>) {
        self.follow_cards(cx);
        self.is_at_day(Some(self.canvas.read(cx).camera()));
        self.follow_chosen(cx);
        self.near_searches(cx);
        self.follow_zoom(cx);
        let over = self.canvas.read(cx).over().filter(|_| self.aside_out());
        if self.companion.over == over {
            return;
        }
        self.companion.over = over;
        let card = over.map(|id| {
            let card = CardId::from(id);
            (card, self.card_url(card))
        });
        self.dialogue.update(cx, |d, cx| d.point_at(card, cx));
    }
}
