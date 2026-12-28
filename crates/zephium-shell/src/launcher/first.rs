//! What is there before anything is typed: a question that waits, the few
//! things of this hour, where the person was, what is due.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, img, AnyElement, Context, InteractiveElement, IntoElement, ParentElement, Pixels,
    StatefulInteractiveElement as _, Styled,
};
use zephium_ui::parts::field::under::{Glance, Glances, Hit, Hits};
use zephium_ui::parts::launcher::{act, Tile, Tiles};
use zephium_ui::parts::{Button, ButtonKind, ButtonSize, Lead, Typed as _};
use zephium_ui::tokens::{radius, size, space, text, ActiveLook as _, Look};

use super::high::Holds;
use super::{At, Deed, Launcher};

/// Words that show what the line understands, for who hasn't used it yet.
const TRIES: [&str; 4] = ["20 usd in eur", "18 × 24", "dark mode", "focus 25"];

impl Launcher {
    fn question(&self, look: &Look, cx: &Context<Self>) -> Option<AnyElement> {
        let question = self.waits.first()?;
        let see = question.key.clone();
        let see = self.press(cx, move |this, window, cx| {
            this.deed(Deed::See(see.clone()), window, cx);
        });
        let lead = match &question.lead {
            Lead::By(_, who) => img(who.clone())
                .flex_none()
                .size(size::control_m())
                .into_any_element(),
            lead => lead.clone().draw(look.ink.secondary, look),
        };
        let answers = question
            .answers
            .iter()
            .enumerate()
            .map(|(i, (words, kind))| {
                let press = self.press(cx, move |this, window, cx| {
                    this.give_answer(i, window, cx);
                });
                // One clear yes; the others are only words.
                let kind = match kind {
                    ButtonKind::Danger => ButtonKind::Danger,
                    _ if i + 1 == question.answers.len() => ButtonKind::Main,
                    _ => ButtonKind::Bare,
                };
                div()
                    .relative()
                    .when(self.at == At::Answer(i), |el| {
                        el.child(zephium_ui::material::focus_ring(
                            size::control_s() / 2.,
                            look,
                        ))
                    })
                    .child(
                        Button::new(("answer", i), words.clone())
                            .size(ButtonSize::Small)
                            .kind(kind)
                            .on_press(move |w, cx| press(w, cx)),
                    )
            });
        let more = self.waits.len() - 1;
        let about = match more {
            0 => question.about.clone(),
            1 => "1 more waits for you".into(),
            n => format!("{n} more wait for you").into(),
        };
        Some(
            div()
                .id("launcher-question")
                .flex()
                .flex_none()
                .items_center()
                .gap(space::s12())
                .px(space::s12())
                .py(space::s12())
                .rounded(radius::groove())
                .bg(look.fill.quiet)
                .child(lead)
                .child(
                    div()
                        .id("launcher-question-words")
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .on_click(move |_, w, cx| see(w, cx))
                        .child(
                            div()
                                .step(text::label())
                                .text_color(look.ink.primary)
                                .one_line()
                                .child(question.asks.clone()),
                        )
                        .child(
                            div()
                                .step(text::small())
                                .text_color(look.ink.secondary)
                                .lines(2)
                                .child(if question.means.is_empty() {
                                    about
                                } else {
                                    question.means.clone()
                                }),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .gap(space::s6())
                        .children(answers),
                )
                .into_any_element(),
        )
    }

    fn tiles(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.tiles.is_empty() {
            return None;
        }
        let shown = self.tiles.clone();
        let tiles = shown
            .iter()
            .map(|found| Tile {
                name: found.name.clone().into(),
                mark: self.mark(found, size::launcher_app(), cx),
            })
            .collect();
        let (over, press) = (cx.weak_entity(), cx.weak_entity());
        let chosen = match self.at {
            At::Tile(i) => Some(i),
            _ => None,
        };
        Some(
            Tiles::new("launcher-tiles", tiles)
                .chosen(chosen)
                .on_over(move |i, _, cx| {
                    let _ = over.update(cx, |this, cx| {
                        this.at = At::Tile(i);
                        this.by_keys = false;
                        cx.notify();
                    });
                })
                .on_press(move |i, window, cx| {
                    let _ = press.update(cx, |this, cx| {
                        if let Some(found) = this.tiles.get(i).cloned() {
                            this.pick(found, window, cx);
                        }
                    });
                })
                .into_any_element(),
        )
    }

    fn places(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.places.is_empty() {
            return None;
        }
        let shown = self.places.clone();
        let places = shown
            .iter()
            .map(|found| Glance {
                name: found.name.clone().into(),
                picture: self.seen(found, cx),
                mark: self.mark(found, size::favicon(), cx),
                large: self.mark(found, size::launcher_mark(), cx),
                ticked: false,
            })
            .collect();
        let (over, press) = (cx.weak_entity(), cx.weak_entity());
        let chosen = match self.at {
            At::Place(i) => Some(i),
            _ => None,
        };
        Some(
            Glances::new("launcher-places", "Where you were", places)
                .chosen(chosen)
                .on_over(move |at, _, cx| {
                    let Some(i) = at else { return };
                    let _ = over.update(cx, |this, cx| {
                        this.at = At::Place(i);
                        this.by_keys = false;
                        cx.notify();
                    });
                })
                .on_press(move |i, window, cx| {
                    let _ = press.update(cx, |this, cx| {
                        if let Some(found) = this.places.get(i).cloned() {
                            this.pick(found, window, cx);
                        }
                    });
                })
                .into_any_element(),
        )
    }

    /// What the person has to do today.
    fn dues(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let shown = self.due.clone();
        let look = cx.look();
        let hits: Vec<_> = shown
            .iter()
            .take(self.dues_shown())
            .enumerate()
            .map(|(i, found)| {
                let pick = found.clone();
                let press = self.press(cx, move |this, window, cx| {
                    this.pick(pick.clone(), window, cx);
                });
                let end = if self.at == At::Due(i) {
                    act("Open".into(), cx)
                } else {
                    let more = match self.more_due() {
                        n if n > 0 && i + 1 == self.dues_shown() => format!("and {n} more today"),
                        _ => String::new(),
                    };
                    div()
                        .flex()
                        .gap(space::s8())
                        .step(text::small())
                        .figures()
                        .text_color(look.ink.tertiary)
                        .children(
                            [found.detail.clone(), more]
                                .into_iter()
                                .filter(|s| !s.is_empty()),
                        )
                };
                Hit::new(("launcher-due", i), found.name.clone())
                    .lead(self.mark(found, size::control_s(), cx))
                    .end(end)
                    .on_press(move |w, cx| press(w, cx))
            })
            .collect();
        if hits.is_empty() {
            return None;
        }
        let chosen = match self.at {
            At::Due(i) => i,
            _ => usize::MAX,
        };
        let over = cx.weak_entity();
        let hits = Hits::new("launcher-dues", vec![hits], chosen, self.by_keys).on_over(
            move |i, _, cx| {
                let _ = over.update(cx, |this, cx| {
                    this.at = At::Due(i);
                    this.by_keys = false;
                    cx.notify();
                });
            },
        );
        Some(hits.into_any_element())
    }

    /// What this line can do, for who hasn't been anywhere with it yet.
    fn tries(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.places.is_empty() || !self.around.mind().habits.is_empty() {
            return None;
        }
        let look = cx.look();
        let tries = TRIES.iter().enumerate().map(|(i, words)| {
            let press = self.press(cx, move |this, window, cx| {
                this.write(words, window, cx);
                this.answer(cx);
            });
            Button::new(("try", i), *words)
                .size(ButtonSize::Small)
                .kind(ButtonKind::Bare)
                .on_press(move |w, cx| press(w, cx))
        });
        Some(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(space::s4())
                .px(space::s8())
                .step(text::small())
                .text_color(look.ink.tertiary)
                .child("Type a name, a question, or")
                .children(tries)
                .into_any_element(),
        )
    }

    pub(super) fn empty(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let look = cx.look();
        let question = self.question(&look, cx);
        let just = self.just(cx);
        let (tiles, places) = (self.tiles(cx), self.places(cx));
        let (dues, tries) = (self.dues(cx), self.tries(cx));
        let (drawn, foot) = (cx.weak_entity(), self.foot_high());
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .px(space::s8())
            .gap(space::s12())
            .on_children_prepainted(move |parts, _, cx| {
                let all = match (parts.first(), parts.last()) {
                    (Some(first), Some(last)) => last.bottom() - first.top() + space::s12(),
                    _ => Pixels::ZERO,
                };
                let holds = Holds {
                    above: Pixels::ZERO,
                    all,
                    foot,
                };
                let _ = drawn.update(cx, |this, cx| this.holds(holds, cx));
            })
            .children(question)
            .children(just)
            .children(tiles)
            .children(places)
            .children(dues)
            .children(tries)
            .into_any_element()
    }
}
