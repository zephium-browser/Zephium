//! What is there before anything is typed: a question that waits, what was just
//! copied, the few things of this hour and what is due, and at the bottom where
//! the person was.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, img, AnyElement, Context, InteractiveElement, IntoElement, ParentElement, Pixels,
    StatefulInteractiveElement as _, Styled,
};
use zephium_find::{Found, What};
use zephium_ui::parts::field::under::{corner, pad, Glance, Glances, Hit, Hits};
use zephium_ui::parts::launcher::act;
use zephium_ui::parts::{Button, ButtonKind, ButtonSize, Lead, Typed as _};
use zephium_ui::tokens::{size, space, text, ActiveLook as _, Look};

use super::{At, Deed, Launcher};

/// Words that show what the line understands, for who hasn't used it yet.
const TRIES: [&str; 4] = ["20 usd in eur", "18 × 24", "dark mode", "focus 25"];

/// How high the question is, and the row with what was just copied.
pub(super) fn question_high() -> Pixels {
    text::label().line + text::small().line * 2. + space::s8() * 2.
}

pub(super) fn just_high() -> Pixels {
    size::control_l() + space::s8()
}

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
                .h(question_high())
                .px(space::s12())
                .rounded(corner())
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

    /// What is likely wanted now, and below it what is due today.
    fn offers(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (likely, due) = (self.likely.clone(), self.due.clone());
        let look = cx.look();
        let going = self.ongoing.clone();
        let mut goes = Vec::with_capacity(going.len());
        for (i, found) in going.iter().enumerate() {
            let end = (self.at == At::Ongoing(i)).then(|| act(self.verb(&found.what).into(), cx));
            goes.push(self.offer_row(("launcher-ongoing", i), found, true, end, cx));
        }
        let mut offers = Vec::with_capacity(likely.len());
        for (i, found) in likely.iter().enumerate() {
            let end = if self.at == At::Likely(i) {
                Some(act(self.verb(&found.what).into(), cx))
            } else if matches!(&found.what, What::App(id) if self.running.contains(id)) {
                Some(quiet(&look).child("Open"))
            } else {
                None
            };
            offers.push(self.offer_row(("launcher-likely", i), found, true, end, cx));
        }
        let shown = self.dues_shown();
        let mut dues = Vec::with_capacity(shown);
        for (i, found) in due.iter().take(shown).enumerate() {
            let end = if self.at == At::Due(i) {
                act(self.verb(&found.what).into(), cx)
            } else {
                let hour = Some(found.detail.clone()).filter(|hour| !hour.is_empty());
                quiet(&look).children(hour)
            };
            dues.push(self.offer_row(("launcher-due", i), found, false, Some(end), cx));
        }
        let ahead = goes.len();
        let first = ahead + offers.len();
        if first + dues.len() == 0 {
            return None;
        }
        let chosen = match self.at {
            At::Ongoing(i) => i,
            At::Likely(i) => ahead + i,
            At::Due(i) => first + i,
            _ => usize::MAX,
        };
        let over = cx.weak_entity();
        let hits = Hits::new(
            "launcher-offers",
            vec![goes, offers, dues],
            chosen,
            self.by_keys,
        )
        .on_over(move |i, _, cx| {
            let _ = over.update(cx, |this, cx| {
                this.at = match (i.checked_sub(first), i.checked_sub(ahead)) {
                    (Some(i), _) => At::Due(i),
                    (None, Some(i)) => At::Likely(i),
                    (None, None) => At::Ongoing(i),
                };
                this.by_keys = false;
                cx.notify();
            });
        });
        Some(hits.into_any_element())
    }

    fn offer_row(
        &mut self,
        id: (&'static str, usize),
        found: &Found,
        about: bool,
        end: Option<gpui::Div>,
        cx: &mut Context<Self>,
    ) -> Hit {
        let key = found.key.as_deref();
        let key = key.and_then(|key| super::key_of(key, cx));
        let end = match (end, key) {
            (end, None) => end,
            (end, Some(key)) => {
                let end = end.unwrap_or_else(|| quiet(&cx.look()));
                let ink = cx.look().ink.tertiary;
                Some(
                    end.gap(space::s12())
                        .child(div().text_color(ink).child(key)),
                )
            }
        };
        let pick = found.clone();
        let press = self.press(cx, move |this, window, cx| {
            this.pick(pick.clone(), window, cx);
        });
        let over = matches!(found.what, What::Task(id) if self.is_ticked(id));
        Hit::new(id, found.name.clone())
            .over(over)
            .detail(if about {
                found.detail.clone()
            } else {
                String::new()
            })
            .lead(self.mark(found, size::control_s(), cx))
            .when_some(end, Hit::end)
            .on_press(move |w, cx| press(w, cx))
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

    /// How high it is what lies at the bottom.
    pub(super) fn below_high(&self) -> Pixels {
        if self.places.is_empty() {
            size::control_m() + space::s12()
        } else {
            Glances::height() + space::s4()
        }
    }

    pub(super) fn empty(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let look = cx.look();
        let question = self.question(&look, cx);
        let just = self.just(cx);
        let offers = self.offers(cx);
        let below = self.places(cx).or_else(|| self.tries(cx));
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .px(pad())
            .gap(space::s6())
            .children(question)
            .children(just)
            .children(offers)
            .child(div().flex_1())
            .child(div().flex_none().h(self.below_high()).children(below))
            .into_any_element()
    }
}

/// What stands at the end of a row that isn't chosen.
fn quiet(look: &Look) -> gpui::Div {
    div()
        .flex()
        .gap(space::s8())
        .step(text::small())
        .figures()
        .text_color(look.ink.tertiary)
}
