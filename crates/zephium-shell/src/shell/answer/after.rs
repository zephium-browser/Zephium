//! What can be done with an answer once it is there: ask on, keep a part,
//! make it something to do, see what was done for it.

use gpui::{Focusable as _, MouseButton};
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

impl AnswerLayer {
    fn act(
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
        let (s, look) = (sight.scale, sight.look);
        let card = doc.card;
        let title = doc.name();
        let state = match &self.further {
            Some((state, _)) => state.clone(),
            None => {
                let state = cx.new(|cx| InputState::new(window, cx).placeholder("Ask further"));
                let sub = cx.subscribe_in(&state, window, move |this, state, e, window, cx| {
                    if !matches!(e, InputEvent::PressEnter { .. }) {
                        return cx.notify();
                    }
                    let words = state.read(cx).value().trim().to_owned();
                    let Some(card) = this.doc.as_ref().map(|d| d.0.card) else {
                        return;
                    };
                    if words.is_empty() {
                        return;
                    }
                    state.update(cx, |state, cx| state.set_value("", window, cx));
                    cx.emit(AnswerIntent::Further(card, words));
                });
                self.further = Some((state.clone(), sub));
                state
            }
        };
        let typing = state.focus_handle(cx).is_focused(window);
        let typed = !state.read(cx).value().trim().is_empty();
        let mut acts = Vec::new();
        if typing || typed {
            let state = state.clone();
            let layer = cx.weak_entity();
            acts.push(
                Act::new(
                    "Ask",
                    std::rc::Rc::new(move |window, cx| {
                        let words = state.read(cx).value().trim().to_owned();
                        if words.is_empty() {
                            return;
                        }
                        state.update(cx, |state, cx| state.set_value("", window, cx));
                        let _ = layer.update(cx, |_, cx| {
                            cx.emit(AnswerIntent::Further(card, words));
                        });
                    }),
                )
                .sign(Sign::Send)
                .bare()
                .draw("answer-ask", &look, s),
            );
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
            acts.push(copy.draw("answer-copy", &look, s));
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
                    .draw("answer-keep", &look, s),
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
            acts.push(task.draw("answer-task", &look, s));
        }
        let step = text::reading();
        let next = self.next_of(doc, sight, cx);
        let further = div()
            .flex()
            .items_center()
            .gap(s.of(space::s8()))
            .min_h(s.of(size::control_s() + space::s2()))
            .child(
                div()
                    .id("answer-further")
                    .flex_1()
                    .min_w_0()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .text_color(look.ink.primary)
                    .child(
                        Input::new(&state)
                            .appearance(false)
                            .px_0()
                            .py_0()
                            .h(s.of(step.line))
                            .text_size(s.step(step).size)
                            .aria_label("Ask further about this answer"),
                    ),
            )
            .children(acts);
        div()
            .flex()
            .flex_col()
            .gap(s.of(space::s12()))
            .children(next)
            .child(further)
            .into_any_element()
    }

    /// What was set differently since the words were written, and a way to
    /// have them written again.
    pub(super) fn rewrite(
        &self,
        doc: &AnswerView,
        sight: &Sight,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if self.written.is_empty() || doc.next.is_some() {
            return None;
        }
        let live = doc
            .blocks
            .iter()
            .any(|b| matches!(&b.part, Part::Text { title, live: true, .. } if !title.is_empty()));
        if live {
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
        // A whole page is written again by asking again.
        let ask = doc
            .written()
            .then(|| format!("The same for {}", now.join(", ")));
        let again = self.act(cx, move |_, cx| {
            cx.emit(match &ask {
                Some(words) => AnswerIntent::Further(card, words.clone()),
                None => AnswerIntent::Rewrite(card),
            })
        });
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
                .child(Act::new("Write them again", again).draw("answer-rewrite", &look, s))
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
        let parts: Vec<String> = self.blocks.iter().filter_map(|b| b.part.kept()).collect();
        parts.join("\n\n")
    }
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
