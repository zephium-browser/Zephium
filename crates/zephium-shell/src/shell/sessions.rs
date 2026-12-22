//! Coding agents that work in this workspace: what each does, what it asks,
//! what it changed and what it serves.

pub(super) mod diff;
pub(super) mod layer;
pub(super) mod model;
mod near;
mod whole;
mod words;

pub use layer::SessionIntent;
pub(super) use layer::SessionLayer;
pub(super) use model::Work;

use std::collections::{HashMap, HashSet};
use std::time::Instant;

use gpui::{
    div, px, AnyElement, Context, Entity, EventEmitter, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, SharedString, StatefulInteractiveElement as _, Styled as _, Window,
};
use zephium_canvas::model::{Camera, Point, Rect};
use zephium_canvas::Canvas;
use zephium_ui::tokens::ActiveLook as _;

use super::Shell;
use crate::model::CardId;

impl Shell {
    pub(super) fn session_intent(&mut self, intent: &SessionIntent, cx: &mut Context<Self>) {
        match intent {
            SessionIntent::Open(card) => {
                let card = *card;
                self.session_layer
                    .update(cx, |l, cx| l.open(Some(card), cx));
            }
            SessionIntent::Close => self.session_layer.update(cx, |l, cx| l.open(None, cx)),
            SessionIntent::Answer(..)
            | SessionIntent::File(..)
            | SessionIntent::Link(..)
            | SessionIntent::Stop(_) => {}
        }
    }
}
