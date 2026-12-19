//! What Zephium knows, as pages a person can read: every line says where it
//! came from and can be put right or removed. And who may work here from
//! outside.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, AnyElement, Context, InteractiveElement, IntoElement, ParentElement, Pixels, SharedString,
    StatefulInteractiveElement as _, Styled, Window,
};
use gpui_component::input::Input;
use zephium_ui::parts::place::{Compose, Empty, FactRow, GroupHead, PlaceHead};
use zephium_ui::parts::{Button, ButtonKind, ButtonSize, KeyHint, Typed as _};
use zephium_ui::sign::Sign;
use zephium_ui::tokens::{space, text, ActiveLook as _};

use super::{act, PlaceIntent};
use crate::model::{ResourceId, WorkspaceId};
use crate::shell::Shell;

#[derive(Clone)]
pub struct Fact {
    pub id: ResourceId,
    pub text: SharedString,
    /// Where it came from: "You said it, 4 Dec", "Read on the flights page".
    pub from: SharedString,
    pub workspace: Option<WorkspaceId>,
}

/// What Zephium knows in one place: everywhere, a space or a workspace.
#[derive(Clone)]
pub struct Known {
    pub space: SharedString,
    pub facts: Vec<Fact>,
}

/// An agent from outside Zephium that works through it.
#[derive(Clone)]
pub struct Outside {
    pub id: ResourceId,
    /// The name it gives itself.
    pub name: SharedString,
    /// What it may touch, each as a short phrase.
    pub may: Vec<SharedString>,
    pub seen: SharedString,
    pub cut: bool,
}

impl Shell {
    /// Starts correcting a fact in place.
    pub fn correct_fact(&mut self, id: ResourceId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(text) = self
            .places
            .known
            .iter()
            .flat_map(|known| &known.facts)
            .find(|fact| fact.id == id)
            .map(|fact| fact.text.to_string())
        else {
            return;
        };
        self.edit_words(id, text, Self::corrected, window, cx);
    }

    fn corrected(
        &mut self,
        fact: ResourceId,
        text: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let same = self
            .places
            .known
            .iter()
            .flat_map(|known| &known.facts)
            .any(|f| f.id == fact && f.text == text.as_str());
        if !text.is_empty() && !same {
            self.place_intent(PlaceIntent::Correct { fact, text }, window, cx);
        }
    }

    fn teach(&mut self, _: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some((line, _)) = &self.places.line else {
            return;
        };
        let words = line.read(cx).value().trim().to_owned();
        if !words.is_empty() {
            self.clear_line(window, cx);
            self.place_intent(PlaceIntent::Teach(words), window, cx);
        }
    }

    pub(super) fn render_system(
        &mut self,
        wide: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let look = cx.look();
        let line = self.line(
            "Tell Zephium something to remember",
            Self::teach,
            window,
            cx,
        );
        let mut compose = Compose::new(&line, "Tell Zephium something to remember");
        if self.places.written.is_some() {
            compose = compose.end(KeyHint("↩".into()));
        }
        let mut page = div().flex().flex_col().w(wide).mx_auto().pb(space::s32());

        let suggestions = self.places.suggestions.clone();
        if !suggestions.is_empty() {
            page = page.child(GroupHead::new(
                "suggested",
                "Should it remember this?",
                suggestions.len(),
            ));
            page = page.children(suggestions.into_iter().map(|s| {
                let id = s.id;
                let decide = |keep: bool| {
                    act(cx, move |this, window, cx| {
                        this.place_intent(
                            PlaceIntent::Decide {
                                suggestion: id,
                                keep,
                            },
                            window,
                            cx,
                        )
                    })
                };
                FactRow::new(SharedString::from(format!("suggestion-{id}")), s.text)
                    .from(match (s.from.is_empty(), s.holds.is_empty()) {
                        (_, true) => s.from,
                        (true, false) => s.holds,
                        (false, false) => format!("{} · {}", s.from, s.holds).into(),
                    })
                    .answer(
                        Button::new(SharedString::from(format!("refuse-{id}")), "No")
                            .kind(ButtonKind::Bare)
                            .size(ButtonSize::Small)
                            .on_press(decide(false)),
                    )
                    .answer(
                        Button::new(SharedString::from(format!("keep-{id}")), "Remember")
                            .size(ButtonSize::Small)
                            .on_press(decide(true)),
                    )
            }));
        }

        let known = self.places.known.clone();
        if known.is_empty() {
            page = page.child(Empty::new(
                "It knows nothing about you yet",
                "Tell it something above, like “I fly from Berlin”, and every answer can use \
                 it. When an agent finds something worth keeping, it asks you first.",
            ));
        }
        for (n, area) in known.into_iter().enumerate() {
            let count = area.facts.len();
            page = page.child(GroupHead::new(("known", n), area.space, count));
            for fact in area.facts {
                let id = fact.id;
                let mut row =
                    FactRow::new(SharedString::from(format!("fact-{id}")), fact.text.clone())
                        .from(fact.from)
                        .action(
                            Button::icon(
                                SharedString::from(format!("correct-{id}")),
                                Sign::Rename,
                                "Correct",
                            )
                            .size(ButtonSize::Small)
                            .on_press(act(cx, move |this, window, cx| {
                                this.correct_fact(id, window, cx)
                            })),
                        )
                        .action(
                            Button::icon(
                                SharedString::from(format!("forget-{id}")),
                                Sign::Delete,
                                "Forget",
                            )
                            .size(ButtonSize::Small)
                            .on_press(act(
                                cx,
                                move |this, window, cx| {
                                    this.place_intent(PlaceIntent::Forget(id), window, cx)
                                },
                            )),
                        )
                        .on_press(act(cx, move |this, window, cx| {
                            this.correct_fact(id, window, cx)
                        }));
                if let Some((_, input, _)) = self.places.editing.as_ref().filter(|(e, ..)| *e == id)
                {
                    row = row.editor(
                        Input::new(input)
                            .appearance(false)
                            .px_0()
                            .py_0()
                            .h(text::reading().line)
                            .text_size(text::reading().size)
                            .aria_label("What it knows"),
                    );
                }
                page = page.child(row);
            }
        }

        if let Some(host) = self.connected.outside.clone() {
            let on = host.enabled();
            let detail = if host.failed() {
                "Couldn’t start listening. Turn access off and on to try again."
            } else if on {
                "Local agents can ask for access. Turning this off cuts their access."
            } else {
                "Let local agents ask for access to a space."
            };
            page = page.child(
                FactRow::new("outside-setting", "Outside agents")
                    .from(detail)
                    .answer(
                        Button::new("outside-toggle", if on { "Turn off" } else { "Turn on" })
                            .size(ButtonSize::Small)
                            .disabled(self.connected.setting.is_some())
                            .on_press(act(cx, move |this, _, cx| {
                                let host = host.clone();
                                this.connected.setting = Some(cx.spawn(async move |this, cx| {
                                    let result = host.enable(!on).await;
                                    let _ = this.update(cx, |s, cx| {
                                        s.connected.setting = None;
                                        if result.is_err() {
                                            s.notice("Couldn’t save access settings", cx)
                                        }
                                        cx.notify();
                                    });
                                }));
                                cx.notify();
                            })),
                    ),
            );
        }
        let outside = self.places.tasks.outside.clone();
        if !outside.is_empty() {
            page = page.child(GroupHead::new(
                "outside",
                "Other agents that may work here",
                outside.len(),
            ));
            page = page.children(outside.into_iter().map(|o| {
                let id = o.id;
                let may = o
                    .may
                    .iter()
                    .map(|m| m.to_string())
                    .collect::<Vec<_>>()
                    .join(" · ");
                FactRow::new(SharedString::from(format!("outside-{id}")), o.name)
                    .from(if may.is_empty() {
                        o.seen.clone()
                    } else {
                        format!("{} · {may}", o.seen).into()
                    })
                    .when(!o.cut, |row| {
                        row.answer(
                            Button::new(SharedString::from(format!("cut-{id}")), "Cut access")
                                .size(ButtonSize::Small)
                                .on_press(act(cx, move |this, window, cx| {
                                    this.place_intent(PlaceIntent::CutAccess(id), window, cx)
                                })),
                        )
                    })
            }));
        }
        let focus = self
            .places
            .focus
            .get_or_insert_with(|| cx.focus_handle())
            .clone();
        div()
            .id("system-place")
            .key_context("Place")
            .track_focus(&focus)
            .flex()
            .flex_col()
            .size_full()
            .gap(space::s8())
            .text_color(look.ink.primary)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_none()
                    .gap(space::s16())
                    .w(wide)
                    .mx_auto()
                    .child(PlaceHead::new("What Zephium knows about you"))
                    .child(compose),
            )
            .child(
                div()
                    .id("system-page")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.places.scroll)
                    .step(text::body())
                    .child(page),
            )
            .into_any_element()
    }
}
