//! Changing what stands in an answer where it stands, as in anything the
//! person made: a press puts the caret there, and what they write is theirs.

use gpui::ElementId;
use zephium_host::cards::runs::{Hand, Spot};
use zephium_ui::parts::inline::{self, InputEvent, TextareaState};
use zephium_ui::tokens::{line, radius, space, Step};

use super::layer::Sight;
use super::*;

/// A place in an answer that can be written in.
#[derive(Clone)]
pub(super) struct Where {
    pub block: u16,
    pub at: Spot,
    /// What stands there now.
    pub words: String,
}

pub(super) struct Writing {
    at: Where,
    state: Entity<TextareaState>,
    _heard: gpui::Subscription,
}

impl AnswerLayer {
    /// `drawn` where it can be pressed to write there instead. While it is
    /// written in, the words stand where they stood.
    pub(super) fn writable(
        &self,
        id: impl Into<ElementId>,
        at: Where,
        drawn: impl IntoElement,
        (step, ink): (Step, gpui::Hsla),
        sight: &Sight,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (s, look) = (sight.scale, sight.look);
        let writes = self
            .writing
            .as_ref()
            .filter(|w| w.at.block == at.block && w.at.at == at.at);
        let around = |el: Div| {
            el.absolute()
                .top(-s.of(space::s4()))
                .bottom(-s.of(space::s4()))
                .left(-s.of(space::s6()))
                .right(-s.of(space::s6()))
                .rounded(s.of(radius::mark()))
        };
        let Some(writes) = writes else {
            let group: SharedString = format!("write-{}-{}", at.block, at.name()).into();
            let press = cx.listener(move |this, _, window, cx| {
                // The end of marking some words is no press.
                if this.marks.words().is_none() {
                    cx.stop_propagation();
                    this.write_at(at.clone(), window, cx);
                }
            });
            return div()
                .id(id)
                .group(group.clone())
                .relative()
                .min_w_0()
                .cursor_text()
                .on_click(press)
                .child(
                    around(div())
                        .invisible()
                        .group_hover(group, |el| el.visible())
                        .bg(look.fill.quiet),
                )
                .child(div().relative().child(drawn))
                .into_any_element();
        };
        let ring = look.focus;
        div()
            .id(id)
            .relative()
            .min_w_0()
            .text_color(ink)
            .capture_key_down(cx.listener(|this, e: &gpui::KeyDownEvent, window, cx| {
                if e.keystroke.key == "escape" {
                    cx.stop_propagation();
                    this.writing = None;
                    window.blur(cx);
                    cx.notify();
                }
            }))
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(|_, _, cx| cx.stop_propagation())
            .child(
                around(div())
                    .bg(look.tone.overlay)
                    .border(line::focus())
                    .border_color(ring),
            )
            .child(div().relative().w_full().child(inline::paragraph(
                &writes.state,
                s.step(step),
                |_, _, _| {},
            )))
            .into_any_element()
    }

    /// Words that can be changed where they stand, once the answer is theirs.
    pub(super) fn open_to(
        &self,
        doc: &AnswerView,
        place: Where,
        drawn: impl IntoElement,
        step: (Step, gpui::Hsla),
        sight: &Sight,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if !self.free || !self.theirs(doc, cx) {
            return drawn.into_any_element();
        }
        let id = format!("write-at-{}-{}", place.block, place.name());
        self.writable(
            ElementId::from(SharedString::from(id)),
            place,
            drawn,
            step,
            sight,
            cx,
        )
    }

    /// Whether this answer can be changed where it stands: it is done, and
    /// the one that is asked on from.
    pub(super) fn theirs(&self, doc: &AnswerView, cx: &gpui::App) -> bool {
        doc.next.is_none() && self.followed.is_none() && !self.by_hand(cx)
    }

    pub(super) fn write_at(&mut self, at: Where, window: &mut Window, cx: &mut Context<Self>) {
        self.keep_written(cx);
        let words = at.words.clone();
        let state = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(1, 24)
                .submit_on_enter(true)
                .default_value(words)
        });
        let heard = cx.subscribe_in(&state, window, |this, state, e: &InputEvent, _, cx| {
            if this.writing.as_ref().is_none_or(|w| w.state != *state) {
                return;
            }
            match e {
                InputEvent::PressEnter { .. } | InputEvent::Blur => this.keep_written(cx),
                InputEvent::Change => cx.notify(),
                _ => {}
            }
        });
        state.update(cx, |state, cx| {
            state.focus(window, cx);
        });
        self.writing = Some(Writing {
            at,
            state,
            _heard: heard,
        });
        cx.notify();
    }

    fn keep_written(&mut self, cx: &mut Context<Self>) {
        let Some(Writing { at, state, .. }) = self.writing.take() else {
            return;
        };
        let words = state.read(cx).value().trim().to_owned();
        cx.notify();
        if words == at.words.trim() {
            return;
        }
        let (block, at) = (at.block, at.at);
        self.change(
            match words.is_empty() {
                true => Hand::Drop { block, at },
                false => Hand::Write { block, at, words },
            },
            cx,
        );
    }

    pub(super) fn change(&self, hand: Hand, cx: &mut Context<Self>) {
        if let Some((doc, _)) = &self.doc {
            cx.emit(AnswerIntent::Hand(doc.card, hand));
        }
    }
}

impl Where {
    fn name(&self) -> String {
        match &self.at {
            Spot::All => String::new(),
            Spot::One(name) => name.clone(),
            Spot::Cell { of, what } => format!("{of}-{what}"),
        }
    }
}

/// The block that is the head of an answer.
pub(super) fn head_of(doc: &AnswerView) -> Option<u16> {
    use zephium_host::cards::runs::Section;
    let title = |b: &&Block| matches!(b.part, Part::Written(Section::Title { .. }));
    doc.blocks.iter().find(title).map(|b| b.id)
}
