//! The run as the field says it: one line at rest, and the run itself when
//! the field opens from it.

use gpui::prelude::FluentBuilder as _;
use gpui::StatefulInteractiveElement as _;
use gpui::{
    div, px, AnyElement, App, Context, InteractiveElement, IntoElement, ParentElement,
    SharedString, Styled, Window,
};
use gpui_component::input::Input;
use zephium_ui::look::{radius, size, space, text};
use zephium_ui::style::TextStyled;
use zephium_ui::{Button, ButtonKind, ButtonSize, Icon, IconName};

use super::answer::{Now, Remedy, RunIntent};
use super::field::working_mark;
use super::Shell;
use crate::model::CardId;

/// What the field says about the run in this workspace.
#[derive(Clone)]
pub(super) enum RunLine {
    Working {
        id: u64,
        what: SharedString,
    },
    /// Stopped to ask the person: a permission under the field, or a
    /// page's question.
    Asking {
        what: SharedString,
        page: Option<CardId>,
    },
    Paused {
        id: u64,
        what: SharedString,
    },
    Failed {
        id: u64,
        what: SharedString,
        remedies: Vec<Remedy>,
    },
    NotSetUp {
        id: u64,
    },
}

impl RunLine {
    pub(super) fn live(&self) -> bool {
        matches!(self, Self::Working { .. })
    }

    pub(super) fn waiting(&self) -> bool {
        matches!(self, Self::Asking { .. })
    }

    /// Whether the field opens into the run from this line. A question
    /// has its own sheet.
    pub(super) fn opens(&self) -> bool {
        !self.waiting()
    }
}

const NOT_SET_UP: &str = "The agent is not set up";
const NOT_SET_UP_LONG: &str = "Connect a model in Settings to use the agent. Nothing went wrong.";

/// Height of the run opened from the field, at this width.
fn lines(chars: usize, per_line: f32, width: f32, max: usize) -> f32 {
    ((chars as f32 * per_line / width.max(1.)).ceil() as usize).clamp(1, max) as f32
}

impl Shell {
    /// What the run in this workspace has to say, if any.
    pub(super) fn run_line(&self) -> Option<RunLine> {
        let r = self.running.as_ref()?;
        let id = r.view.id;
        Some(match &r.view.now {
            Now::Working(what) => {
                if let Some(stop) = &self.flow.stop {
                    RunLine::Asking {
                        what: format!("Waits for your OK on {}", stop.site).into(),
                        page: None,
                    }
                } else if let Some(a) = self.asking.first() {
                    RunLine::Asking {
                        what: format!("{} asks you something", a.site).into(),
                        page: Some(a.card),
                    }
                } else {
                    RunLine::Working {
                        id,
                        what: match &r.said {
                            Some(said) => format!("Taking in “{said}”").into(),
                            None => what.clone(),
                        },
                    }
                }
            }
            Now::Stopped(what) => RunLine::Paused {
                id,
                what: what.clone(),
            },
            Now::Failed { what, remedies } => RunLine::Failed {
                id,
                what: what.clone(),
                remedies: remedies.clone(),
            },
            Now::NotSetUp => RunLine::NotSetUp { id },
        })
    }

    fn run_click(
        &self,
        i: RunIntent,
        cx: &mut Context<Self>,
    ) -> impl Fn(&mut Window, &mut App) + 'static {
        let shell = cx.entity().downgrade();
        move |window, cx| {
            cx.stop_propagation();
            let _ = shell.update(cx, |this, cx| {
                this.field.run_open = false;
                this.run_intent(i.clone(), window, cx)
            });
        }
    }

    /// The field at rest while a run is here: its mark, what it does, and
    /// the one action that fits now.
    pub(super) fn run_bar(&self, line: &RunLine, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let look = self.look;
        let p = look.palette;
        let open = self.field.run_open;
        let mark = |icon: IconName, color| {
            div()
                .flex_none()
                .size(px(18.))
                .flex()
                .items_center()
                .justify_center()
                .child(Icon::new(icon).size(size::ICON_SMALL).color(color))
                .into_any_element()
        };
        let (mark, what, tone) = match line {
            RunLine::Working { what, .. } => (working_mark(false), what, p.text.primary),
            RunLine::Asking { what, .. } => (working_mark(true), what, p.text.primary),
            RunLine::Paused { what, .. } => {
                (mark(IconName::Stop, p.text.secondary), what, p.text.primary)
            }
            RunLine::Failed { what, .. } => (
                mark(IconName::Alert, p.status.warning),
                what,
                p.text.primary,
            ),
            RunLine::NotSetUp { .. } => (
                mark(IconName::Settings, p.text.secondary),
                &SharedString::new_static(NOT_SET_UP),
                p.text.primary,
            ),
        };
        let summary = div()
            .id("run-line")
            .role(gpui::Role::Button)
            .aria_label(what.clone())
            .aria_expanded(open)
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .items_center()
            .gap(space::S8)
            .child(mark)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .one_line()
                    .text_step(text::BODY)
                    .medium()
                    .text_color(tone)
                    .child(what.clone()),
            )
            .when(line.opens(), |el| {
                el.cursor_pointer()
                    .child(
                        Icon::new(if open {
                            IconName::ArrowUp
                        } else {
                            IconName::ArrowDown
                        })
                        .size(size::ICON_SMALL)
                        .color(p.text.tertiary),
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        cx.stop_propagation();
                        this.field.run_open = !this.field.run_open;
                        cx.notify();
                    }))
            });
        let small = |id: &'static str, label: &'static str, kind| {
            Button::new(id, label).kind(kind).size(ButtonSize::Regular)
        };
        let close = |id: &'static str, name: &'static str, i: RunIntent, cx: &mut Context<Self>| {
            Button::icon(id, IconName::Cancel, name)
                .size(ButtonSize::Regular)
                .on_click(self.run_click(i, cx))
                .into_any_element()
        };
        let mut out = vec![summary.into_any_element()];
        match line {
            // Opened, the run shows its own Pause below.
            RunLine::Working { .. } if open => {}
            RunLine::Working { id, .. } => out.push(
                Button::icon(
                    "field-stop-quick",
                    IconName::Stop,
                    if *id == 0 { "Stop" } else { "Pause" },
                )
                .size(ButtonSize::Regular)
                .on_click(self.run_click(RunIntent::Stop(*id), cx))
                .into_any_element(),
            ),
            RunLine::Asking {
                page: Some(card), ..
            } => {
                let card = *card;
                let shell = cx.entity().downgrade();
                out.push(
                    small("run-show", "Show", ButtonKind::Secondary)
                        .on_click(move |window, cx| {
                            let _ = shell.update(cx, |this, cx| this.open_card(card, window, cx));
                        })
                        .into_any_element(),
                )
            }
            RunLine::Asking { page: None, .. } => {}
            RunLine::Paused { id, .. } => {
                out.push(
                    small("run-continue", "Continue", ButtonKind::Primary)
                        .on_click(self.run_click(RunIntent::Continue(*id), cx))
                        .into_any_element(),
                );
                out.push(close("run-dismiss", "Close", RunIntent::Dismiss(*id), cx));
            }
            RunLine::Failed { id, remedies, .. } => {
                for (n, m) in remedies.iter().enumerate() {
                    let (label, i): (SharedString, RunIntent) = match m {
                        Remedy::TryAgain => ("Try again".into(), RunIntent::TryAgain(*id)),
                        Remedy::Continue => ("Continue".into(), RunIntent::Continue(*id)),
                        Remedy::Open(card, label) => (label.clone(), RunIntent::Open(*card)),
                        Remedy::SetUp => ("Choose a model".into(), RunIntent::SetUp),
                    };
                    out.push(
                        Button::new(("run-remedy", n), label)
                            .kind(if n + 1 == remedies.len() {
                                ButtonKind::Primary
                            } else {
                                ButtonKind::Secondary
                            })
                            .size(ButtonSize::Regular)
                            .on_click(self.run_click(i, cx))
                            .into_any_element(),
                    );
                }
                out.push(close(
                    "run-dismiss",
                    "Leave it",
                    RunIntent::Dismiss(*id),
                    cx,
                ));
            }
            RunLine::NotSetUp { id } => {
                out.push(
                    small("run-setup", "Check setup", ButtonKind::Primary)
                        .on_click(self.run_click(RunIntent::SetUp, cx))
                        .into_any_element(),
                );
                out.push(close("run-later", "Not now", RunIntent::Dismiss(*id), cx));
            }
        }
        out
    }

    /// The run, opened from the field: what was asked, the rest of what it
    /// says, and while it works a line to add to it or correct it. Returns
    /// the panel and its height.
    pub(super) fn run_panel(
        &self,
        line: &RunLine,
        width: f32,
        cx: &mut Context<Self>,
    ) -> Option<(AnyElement, f32)> {
        let r = self.running.as_ref()?;
        let look = self.look;
        let p = look.palette;
        let inner = width - 32.;
        let asked = r.view.asked.clone();
        let asked_lines = lines(asked.chars().count(), 7.6, inner, 3);
        let (detail, id): (Option<SharedString>, u64) = match line {
            RunLine::Working { id, .. } => (None, *id),
            RunLine::Paused { id, .. } => (None, *id),
            RunLine::Failed { id, what, .. } => (Some(what.clone()), *id),
            RunLine::NotSetUp { id } => (Some(NOT_SET_UP_LONG.into()), *id),
            RunLine::Asking { .. } => return None,
        };
        let detail_lines = detail
            .as_ref()
            .map_or(0., |d| lines(d.chars().count(), 7., inner, 3));
        let working = line.live();
        let say_row = working && id != 0;
        let h = 12.
            + 16.
            + 6.
            + asked_lines * 21.
            + detail.as_ref().map_or(0., |_| 6. + detail_lines * 18.)
            + if say_row { 6. + 32. } else { 0. }
            + if working { 6. + 24. } else { 0. }
            + 14.;
        let mut el = div()
            .flex()
            .flex_none()
            .flex_col()
            .gap(space::S6)
            .h(px(h))
            .px(space::S16)
            .pt(space::S12)
            .child(
                div()
                    .text_step(text::CALLOUT)
                    .medium()
                    .text_color(p.text.tertiary)
                    .child("You asked"),
            )
            .child(
                div()
                    .text_step(text::READING)
                    .text_color(p.text.primary)
                    .clamp_lines(3)
                    .child(asked),
            )
            .children(detail.map(|d| {
                div()
                    .text_step(text::BODY)
                    .text_color(p.text.secondary)
                    .clamp_lines(3)
                    .child(d)
            }));
        if working {
            let say = r.say.clone();
            let send = {
                let shell = cx.entity().downgrade();
                let say = say.clone();
                move |window: &mut Window, cx: &mut App| {
                    let text = say.read(cx).value().trim().to_string();
                    if text.is_empty() {
                        return;
                    }
                    let _ = shell.update(cx, |this, cx| {
                        this.run_intent(RunIntent::Say { run: id, text }, window, cx)
                    });
                }
            };
            let send_key = send.clone();
            el = el
                .when(say_row, |el| {
                    el.child(
                        div()
                            .h(px(32.))
                            .pl(space::S8)
                            .pr(space::S4)
                            .rounded(radius::BUTTON)
                            .bg(if look.is_dark() {
                                p.control.fill
                            } else {
                                p.control.pressed.opacity(0.6)
                            })
                            .flex()
                            .items_center()
                            .gap(space::S4)
                            .on_key_down(move |e: &gpui::KeyDownEvent, window, cx| {
                                if e.keystroke.key == "enter" {
                                    cx.stop_propagation();
                                    send_key(window, cx);
                                }
                            })
                            .child(
                                div().flex_1().min_w_0().child(
                                    Input::new(&say)
                                        .appearance(false)
                                        .px_0()
                                        .py_0()
                                        .text_size(text::BODY.size),
                                ),
                            )
                            .child(
                                Button::icon("run-say", IconName::Forward, "Send to the run")
                                    .size(ButtonSize::Regular)
                                    .on_click(send),
                            ),
                    )
                })
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_end()
                        .gap(space::S4)
                        .when(id != 0, |el| {
                            el.child(
                                Button::new("run-cancel", "Cancel")
                                    .kind(ButtonKind::Ghost)
                                    .size(ButtonSize::Regular)
                                    .on_click(self.run_click(RunIntent::Cancel(id), cx)),
                            )
                        })
                        .child(
                            Button::new("field-stop", if id == 0 { "Stop" } else { "Pause" })
                                .leading(IconName::Stop)
                                .kind(ButtonKind::Secondary)
                                .size(ButtonSize::Regular)
                                .on_click(self.run_click(RunIntent::Stop(id), cx)),
                        ),
                );
        }
        Some((el.into_any_element(), h))
    }
}
