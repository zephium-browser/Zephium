//! What can be done with an answer once it is there: ask on, keep a part,
//! make it something to do, see what was done for it.

use gpui::{ClickEvent, Focusable as _, MouseButton, Role};
use gpui_component::input::{Input, InputEvent};
use zephium_ui::parts::answer::{words, Act};
use zephium_ui::parts::Handler;
use zephium_ui::sign::Sign;
use zephium_ui::tokens::{size, space, text};

use super::layer::{AnswerLayer, Sight};
use super::*;
use zephium_host::cards::runs::Section;

/// How long it says that it was copied.
const COPIED: std::time::Duration = std::time::Duration::from_secs(2);

const FURTHER_LABEL: &str = "Ask further about this answer";

impl AnswerLayer {
    pub(super) fn act(
        &self,
        cx: &mut Context<Self>,
        act: impl Fn(&mut Self, &mut Context<Self>) + 'static,
    ) -> Handler {
        let layer = cx.weak_entity();
        std::rc::Rc::new(move |_, cx| {
            let _ = layer.update(cx, |this, cx| act(this, cx));
        })
    }

    /// What to do with an answer: ask on from it, keep it, make it a task.
    pub(super) fn onward(
        &mut self,
        doc: &AnswerView,
        sight: &Sight,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let s = sight.scale;
        let (field, acts) = self.asking(doc, sight, window, cx);
        let next = self.next_of(doc, sight, cx);
        let further = div()
            .flex()
            .items_center()
            .gap(s.of(space::s8()))
            .min_h(s.of(size::control_s() + space::s2()))
            .child(field)
            .children(acts);
        div()
            .flex()
            .flex_col()
            .gap(s.of(space::s12()))
            .children(next)
            .child(further)
            .into_any_element()
    }

    /// Where one asks on, and what else can be done with all of it.
    pub(super) fn asking(
        &mut self,
        doc: &AnswerView,
        sight: &Sight,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> (AnyElement, Vec<AnyElement>) {
        let (s, look) = (sight.scale, sight.look);
        let card = doc.card;
        let title = doc.name();
        let step = text::reading();
        let mut acts = Vec::new();
        let field = if let Some((state, _)) = &self.further
            && (state.focus_handle(cx).is_focused(window)
                || !state.read(cx).value().trim().is_empty())
        {
            let ask_state = state.clone();
            let layer = cx.weak_entity();
            let about = self.about.clone().map(|(_, name)| {
                let drop = self.act(cx, |this, cx| {
                    this.about = None;
                    cx.notify();
                });
                Act::new(name, drop)
                    .sign(Sign::Close)
                    .draw("about", &look, s)
            });
            acts.push(
                Act::new(
                    "Ask",
                    std::rc::Rc::new(move |window, cx| {
                        let _ = layer.update(cx, |this, cx| {
                            this.submit_further(&ask_state, window, cx);
                        });
                    }),
                )
                .sign(Sign::Send)
                .bare()
                .draw("answer-ask", &look, s)
                .into_any_element(),
            );
            div()
                .id("answer-further")
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .gap(s.of(space::s8()))
                .children(about)
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .text_color(look.ink.primary)
                .child(
                    gpui::Styled::h(Input::new(state), s.of(step.line))
                        .appearance(false)
                        .px_0()
                        .py_0()
                        .text_size(s.step(step).size)
                        .line_height(s.step(step).line)
                        .aria_label(FURTHER_LABEL),
                )
        } else {
            let copied = self.copied.is_some();
            let copy = self.act(cx, move |layer, cx| {
                if let Some((doc, _)) = &layer.doc
                    && doc.card == card
                {
                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(doc.kept()));
                    layer.copied = Some(cx.spawn(async move |this, cx| {
                        cx.background_executor().timer(COPIED).await;
                        let _ = this.update(cx, |this, cx| {
                            this.copied = None;
                            cx.notify();
                        });
                    }));
                    cx.notify();
                }
            });
            let copy = match copied {
                true => Act::done("Copied"),
                false => Act::new("Copy", copy).sign(Sign::Copy).bare(),
            };
            acts.push(copy.draw("answer-copy", &look, s).into_any_element());
            let keep = self.act(cx, move |layer, cx| {
                if let Some((doc, _)) = &layer.doc
                    && doc.card == card
                {
                    cx.emit(AnswerIntent::Keep(doc.kept()));
                }
            });
            acts.push(
                Act::new("Keep as a note", keep)
                    .sign(Sign::Note)
                    .bare()
                    .draw("answer-keep", &look, s)
                    .into_any_element(),
            );
            let task = if self.tasked {
                Act::done("In Tasks")
            } else {
                let make = self.act(cx, move |this, cx| {
                    this.tasked = true;
                    cx.emit(AnswerIntent::Task(card, title.to_string()));
                    cx.notify();
                });
                Act::new("Make it a task", make).sign(Sign::Task).bare()
            };
            acts.push(task.draw("answer-task", &look, s).into_any_element());
            div()
                .id("answer-further")
                .role(Role::Button)
                .aria_label(FURTHER_LABEL)
                .tab_index(0)
                .focus_visible(|el| {
                    el.border(zephium_ui::tokens::line::edge())
                        .border_color(look.focus)
                })
                .flex_1()
                .min_w_0()
                .h(s.of(step.line))
                .flex()
                .items_center()
                .cursor_text()
                .text_color(look.ink.secondary)
                .text_size(s.step(step).size)
                .line_height(s.step(step).line)
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.focus_further(card, window, cx);
                    }),
                )
                .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                    cx.stop_propagation();
                    if !matches!(event, ClickEvent::Mouse(_)) {
                        this.focus_further(card, window, cx);
                    }
                }))
                .child(self.further_says())
        };
        (field.into_any_element(), acts)
    }

    /// What it asked is answered here.
    fn further_says(&self) -> &'static str {
        match self.doc.as_ref().is_some_and(|(doc, _)| doc.asks_back()) {
            true => "Your answer",
            false => "Ask further",
        }
    }

    /// Asks on about one thing of it.
    pub(super) fn ask_about(
        &mut self,
        card: CardId,
        at: usize,
        name: SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.about = Some((at, name));
        self.focus_further(card, window, cx);
    }

    pub(super) fn focus_further(
        &mut self,
        card: CardId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self
            .doc
            .as_ref()
            .is_none_or(|(doc, _)| doc.card != card || doc.next.is_some())
        {
            return;
        }
        let state = match &self.further {
            Some((state, _)) => {
                let draft = state.read(cx).value();
                if !draft.is_empty() && draft.trim().is_empty() {
                    state.update(cx, |state, cx| state.set_value("", window, cx));
                }
                state.clone()
            }
            None => {
                let says = self.further_says();
                let state = cx.new(|cx| {
                    InputState::new(window, cx).placeholder(zephium_ui::parts::inline::hint(says))
                });
                let sub = cx.subscribe_in(&state, window, |this, state, e, window, cx| {
                    if matches!(e, InputEvent::PressEnter { .. }) {
                        this.submit_further(state, window, cx);
                    } else {
                        cx.notify();
                    }
                });
                self.further = Some((state.clone(), sub));
                state
            }
        };
        state.focus_handle(cx).focus(window, cx);
        cx.notify();
    }

    fn submit_further(
        &mut self,
        state: &Entity<InputState>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((doc, _)) = &self.doc else {
            return;
        };
        if doc.next.is_some()
            || self
                .further
                .as_ref()
                .is_none_or(|(current, _)| current != state)
        {
            return;
        }
        let words = state.read(cx).value().trim().to_owned();
        if words.is_empty() {
            return;
        }
        // What is refused for its length stays, so that they can shorten it.
        if words.len() <= zephium_host::cards::runs::MOST_WORDS {
            state.update(cx, |state, cx| state.set_value("", window, cx));
        }
        let card = doc.card;
        // What it is about is a name; the question stays in their words.
        let words = match &self.about {
            Some((_, name)) => format!("{name}: {words}"),
            None => words,
        };
        cx.emit(AnswerIntent::Further {
            card,
            words,
            // A name in front of them came from a page.
            typed: self.about.is_none(),
        });
    }

    /// What was set differently since the page was written, and a way to ask
    /// for it again with what is set now.
    pub(super) fn again(
        &self,
        doc: &AnswerView,
        sight: &Sight,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if doc.next.is_some() {
            return None;
        }
        let moved: Vec<(String, String)> = doc
            .blocks
            .iter()
            .filter_map(|b| match &b.part {
                Part::Control {
                    label,
                    input,
                    value,
                } => {
                    let was = self.written.get(&b.id).filter(|was| *was != value)?;
                    let (name, currency) = super::parts::named(label);
                    let at =
                        |n: i64| format!("{} {}", name.to_lowercase(), input.reads(n, currency));
                    Some((at(*was), at(*value)))
                }
                _ => None,
            })
            .collect();
        if moved.is_empty() {
            return None;
        }
        let (s, look, card) = (sight.scale, sight.look, doc.card);
        let (was, now): (Vec<_>, Vec<_>) = moved.into_iter().unzip();
        let ask = format!("The same for {}", now.join(", "));
        let again = self.act(cx, move |_, cx| {
            cx.emit(AnswerIntent::further(card, ask.clone()))
        });
        let button = Act::new("Write them again", again).draw("answer-again", &look, s);
        #[cfg(all(debug_assertions, feature = "check-app"))]
        let button = crate::shell::check::locate(button, self.anew.clone());
        Some(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(s.of(space::s12()))
                .min_h(s.of(size::control_m()))
                .child(
                    words(
                        format!("The words above are for {}.", was.join(", ")),
                        text::small(),
                        2,
                        look.ink.tertiary,
                        s,
                    )
                    .flex_1(),
                )
                .child(button)
                .into_any_element(),
        )
    }

    /// Keeps one part as a card of its own.
    pub(super) fn keep_part(
        &self,
        block: &Block,
        sight: &Sight,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let kept = block.part.kept()?;
        let keep = self.act(cx, move |_, cx| cx.emit(AnswerIntent::Keep(kept.clone())));
        let act = Act::new("Keep as a note", keep).sign(Sign::Note).bare();
        Some(
            act.draw(("part-keep", block.id as usize), &sight.look, sight.scale)
                .into_any_element(),
        )
    }
}

impl AnswerView {
    /// What the answer is called: its own heading, or what was asked.
    pub(super) fn name(&self) -> SharedString {
        self.blocks
            .iter()
            .find_map(|b| match &b.part {
                Part::Text { title, .. } if !title.is_empty() => Some(title.clone()),
                Part::Written(Section::Title { text }) => Some(text.clone().into()),
                Part::Pair(pair) if !pair.alike => {
                    Some(format!("{} {}", pair.to.large, pair.to.name).into())
                }
                _ => None,
            })
            .unwrap_or_else(|| first_line(&self.asked))
    }

    /// The whole answer in words, for a note.
    pub(in crate::shell) fn kept(&self) -> String {
        let open = self.still_open();
        let parts = [in_words(&self.blocks), open.into()];
        let parts: Vec<_> = parts.into_iter().filter(|part| !part.is_empty()).collect();
        parts.join("\n\n")
    }
}

pub(in crate::shell) fn in_words(blocks: &[super::Block]) -> String {
    let parts: Vec<String> = blocks.iter().filter_map(|b| b.part.kept()).collect();
    parts.join("\n\n")
}

/// What was asked, without what an earlier question added to it.
pub(super) fn first_line(words: &str) -> SharedString {
    words.lines().next().unwrap_or(words).to_owned().into()
}

impl Part {
    /// The part in words, the way someone would write it down.
    pub(super) fn kept(&self) -> Option<String> {
        let mut lines: Vec<String> = Vec::new();
        match self {
            Self::Written(section) => lines.extend(super::written::kept(section)),
            Self::Text { title, text, .. } => {
                lines.extend([title, text].iter().map(|s| s.to_string()));
            }
            Self::Figures { items } => lines.extend(
                items
                    .iter()
                    .map(|(name, value, _)| format!("{name}: {value}")),
            ),
            Self::Table {
                title,
                columns,
                rows,
                ..
            } => {
                lines.push(title.to_string());
                for row in rows {
                    let name = row
                        .first()
                        .map(|c| c.words().to_string())
                        .unwrap_or_default();
                    let cells = row.iter().zip(columns).skip(1).map(|(c, head)| {
                        if columns.len() > 2 {
                            format!("{head} {}", c.words())
                        } else {
                            c.words().to_string()
                        }
                    });
                    lines.push(format!("{name}: {}", cells.collect::<Vec<_>>().join(", ")));
                }
            }
            Self::Chart {
                title,
                unit,
                points,
            } => {
                lines.push(title.to_string());
                lines.extend(
                    points
                        .iter()
                        .map(|p| format!("{}: {}", p.0, quantity(p.2, unit))),
                );
            }
            Self::Comparison { options, .. } => lines.extend(
                options
                    .iter()
                    .map(|o| format!("{}: {}", o.name, o.values.join(", "))),
            ),
            Self::Plan { title, items, .. } => {
                lines.push(title.to_string());
                let steps = items.iter().enumerate();
                lines.extend(steps.map(|(i, step)| format!("{}. {}", i + 1, step.0)));
            }
            Self::Excerpt { quote, .. } => lines.push(format!("“{quote}”")),
            Self::Pair(pair) => {
                let end = |r: &zephium_ui::parts::answer::Reading| {
                    let words = [&r.large, &r.name, &r.note].map(|w| w.to_string());
                    let words = words.into_iter().filter(|w| !w.is_empty());
                    words.collect::<Vec<_>>().join(" ")
                };
                lines.push(format!("{} {}", pair.name, pair.price).trim().to_owned());
                lines.push(format!("{} → {}", end(&pair.from), end(&pair.to)));
            }
            Self::Listing(item) => {
                let words = [&item.name, &item.price, &item.about].map(|w| w.to_string());
                let words = words.into_iter().filter(|w| !w.is_empty());
                lines.push(words.collect::<Vec<_>>().join(", "));
            }
            Self::Day { date, events } => {
                use zephium_ui::parts::answer::at;
                lines.push(date.to_string());
                let events = events.iter();
                lines.extend(events.map(|e| format!("{}–{} {}", at(e.from), at(e.to), e.title)));
            }
            Self::Letter {
                to, subject, body, ..
            } => lines.extend([to, subject, body].iter().map(|s| s.to_string())),
            Self::Diagram { .. } | Self::Image { .. } | Self::Control { .. } => return None,
        }
        lines.retain(|l| !l.trim().is_empty());
        (!lines.is_empty()).then(|| lines.join("\n"))
    }
}

#[cfg(test)]
fn recorded_asks(
    app: &mut gpui::HeadlessAppContext,
    layer: &Entity<AnswerLayer>,
) -> Entity<Vec<(CardId, String)>> {
    app.new(|cx| {
        cx.subscribe(layer, |sent: &mut Vec<_>, _, intent, _| {
            if let AnswerIntent::Further { card, words, .. } = intent {
                sent.push((*card, words.clone()));
            }
        })
        .detach();
        Vec::new()
    })
}

#[test]
fn extending_answer_retires_draft_and_refuses_stale_ask() -> anyhow::Result<()> {
    use super::layer::{open_answer, test_answer};

    let (mut app, window, layer) = open_answer(1.)?;
    let sent = recorded_asks(&mut app, &layer);
    let first = CardId::from(1u128);
    let second = CardId::from(2u128);
    let (old, current) = app.update_window(window, |_, w, cx| {
        let old = layer.update(cx, |answer, cx| {
            answer.focus_further(first, w, cx);
            answer.further.as_ref().unwrap().0.clone()
        });
        old.update(cx, |state, cx| state.set_value("Old draft", w, cx));
        w.draw(cx).clear(cx);
        assert!(old.focus_handle(cx).is_focused(w));
        layer.update(cx, |answer, cx| {
            answer.extend_answer("And then?".into(), Point::default(), cx)
        });
        let answer = layer.read(cx);
        assert!(answer.doc.is_none());
        assert!(answer.further.is_none());
        assert_eq!(answer.history.len(), 1);
        let previous = answer.history[0].read(cx);
        assert_eq!(previous.doc.as_ref().unwrap().0.card, first);
        assert!(previous.further.is_none());

        let current = layer.update(cx, |answer, cx| {
            answer.set_answer(Some((test_answer(2), Point::default())), cx);
            assert!(answer.further.is_none());
            answer.focus_further(second, w, cx);
            answer.further.as_ref().unwrap().0.clone()
        });
        assert!(old != current);
        assert!(current.read(cx).value().is_empty());
        current.update(cx, |state, cx| state.set_value("Current draft", w, cx));
        layer.update(cx, |answer, cx| answer.submit_further(&old, w, cx));
        (old, current)
    })?;
    app.update_window(window, |_, w, cx| {
        assert!(sent.read(cx).is_empty());
        assert_eq!(old.read(cx).value(), "Old draft");
        assert_eq!(current.read(cx).value(), "Current draft");
        assert!(layer.read(cx).further.as_ref().unwrap().0 == current);
        layer.update(cx, |answer, cx| answer.submit_further(&current, w, cx));
    })?;
    app.update_window(window, |_, _, cx| {
        assert_eq!(
            sent.read(cx).as_slice(),
            &[(second, "Current draft".to_owned())]
        );
        assert!(current.read(cx).value().is_empty());
        assert_eq!(old.read(cx).value(), "Old draft");
    })?;
    Ok(())
}

#[test]
fn pending_answer_refuses_focus_and_submit() -> anyhow::Result<()> {
    use super::layer::{open_answer, test_answer};

    let (mut app, window, layer) = open_answer(1.)?;
    let sent = recorded_asks(&mut app, &layer);
    let card = CardId::from(1u128);
    let mut pending = test_answer(1);
    pending.next = Some("Reading the next page".into());
    let input = app.update_window(window, |_, w, cx| {
        let input = layer.update(cx, |answer, cx| {
            answer.set_answer(Some((pending.clone(), Point::default())), cx);
            answer.focus_further(card, w, cx);
            assert!(answer.further.is_none());

            answer.set_answer(Some((test_answer(1), Point::default())), cx);
            answer.focus_further(card, w, cx);
            answer.further.as_ref().unwrap().0.clone()
        });
        input.update(cx, |state, cx| state.set_value("Unsent draft", w, cx));
        w.blur(cx);
        layer.update(cx, |answer, cx| {
            answer.set_answer(Some((pending, Point::default())), cx);
        });
        input
    })?;
    app.update_window(window, |_, w, cx| {
        w.draw(cx).clear(cx);
        assert!(!input.focus_handle(cx).is_focused(w));
        layer.update(cx, |answer, cx| {
            answer.focus_further(card, w, cx);
            answer.submit_further(&input, w, cx);
        });
        assert!(!input.focus_handle(cx).is_focused(w));
        assert_eq!(input.read(cx).value(), "Unsent draft");
    })?;
    app.update_window(window, |_, w, cx| {
        assert!(sent.read(cx).is_empty());
        layer.update(cx, |answer, cx| {
            answer.set_answer(Some((test_answer(1), Point::default())), cx);
            answer.focus_further(card, w, cx);
            answer.submit_further(&input, w, cx);
        });
    })?;
    app.update_window(window, |_, _, cx| {
        assert_eq!(
            sent.read(cx).as_slice(),
            &[(card, "Unsent draft".to_owned())]
        );
        assert!(input.read(cx).value().is_empty());
    })?;
    Ok(())
}
