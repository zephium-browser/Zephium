//! The run as the field says it: its state in words and what it does now at
//! rest, and the run itself when the field opens from it.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, AnyElement, App, Context, InteractiveElement, IntoElement, ParentElement, Pixels,
    SharedString, Styled, Window,
};
use zephium_ui::parts::{Button, ButtonKind, ButtonSize, RunState, TextField, Turning, Typed as _};
use zephium_ui::sign::Sign;
use zephium_ui::tokens::{size, space, text, ActiveLook as _};

use super::answer::{Now, Remedy, RunIntent};
use super::Shell;
use crate::model::CardId;

/// What the field says about the run in this workspace.
#[derive(Clone)]
pub(super) enum RunLine {
    Starting {
        id: u64,
        asked: SharedString,
    },
    Working {
        id: u64,
        what: SharedString,
    },
    /// Stopped to ask the person: a decision the field shows, or a page's
    /// question.
    Asking {
        what: SharedString,
        page: Option<CardId>,
        decides: bool,
    },
    Stopping,
    Stopped {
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
    Done {
        id: u64,
        what: SharedString,
    },
}

impl RunLine {
    /// Its mark at the head of the line.
    pub(super) fn mark(&self) -> RunState {
        match self {
            Self::Starting { .. } => RunState::Starting,
            Self::Working { .. } | Self::Stopping => RunState::Working(Turning::Going),
            Self::Asking { .. } | Self::NotSetUp { .. } => RunState::Waiting,
            Self::Stopped { .. } => RunState::Stopped,
            Self::Failed { .. } => RunState::Failed,
            Self::Done { .. } => RunState::Done,
        }
    }

    /// Its state in a word.
    pub(super) fn word(&self) -> &'static str {
        match self {
            Self::Stopping => "Stopping",
            Self::NotSetUp { .. } => "Agent",
            line => line.mark().word(),
        }
    }

    pub(super) fn step(&self) -> SharedString {
        match self {
            Self::Starting { asked, .. } => asked.clone(),
            Self::Working { what, .. }
            | Self::Asking { what, .. }
            | Self::Stopped { what, .. }
            | Self::Failed { what, .. }
            | Self::Done { what, .. } => what.clone(),
            Self::Stopping => "Finishing the current step".into(),
            Self::NotSetUp { .. } => NOT_SET_UP.into(),
        }
    }

    /// Whether the field shows the decision the run waits for.
    pub(super) fn decides(&self) -> bool {
        matches!(self, Self::Asking { decides: true, .. })
    }

    /// Whether the field opens into the run from this line. A page's
    /// question is answered on the page.
    pub(super) fn opens(&self) -> bool {
        !matches!(self, Self::Asking { .. })
    }
}

const NOT_SET_UP: &str = "The agent needs a model";
const NOT_SET_UP_LONG: &str = "Connect a model in Settings to use the agent. Nothing went wrong.";

impl Shell {
    /// What the run in this workspace has to say, if any.
    pub(super) fn run_line(&self) -> Option<RunLine> {
        let r = self.running.as_ref()?;
        let id = r.view.id;
        let live = matches!(r.view.now, Now::Starting | Now::Working(_));
        if live && let Some(stop) = &self.flow.stop {
            return Some(RunLine::Asking {
                what: if stop.step.is_empty() {
                    format!("Waits for your OK on {}", stop.site).into()
                } else {
                    stop.step.clone()
                },
                page: None,
                decides: true,
            });
        }
        if live && let Some(a) = self.asking.first() {
            return Some(RunLine::Asking {
                what: format!("{} asks you something", a.site).into(),
                page: Some(a.card),
                decides: false,
            });
        }
        Some(match &r.view.now {
            Now::Starting => RunLine::Starting {
                id,
                asked: r.view.asked.clone(),
            },
            Now::Working(what) => RunLine::Working {
                id,
                what: match &r.said {
                    Some(said) => format!("Taking in “{said}”").into(),
                    None => what.clone(),
                },
            },
            Now::Stopping => RunLine::Stopping,
            Now::NeedsPage(card) => RunLine::Asking {
                what: "Open the page to continue".into(),
                page: Some(*card),
                decides: false,
            },
            Now::Stopped(what) => RunLine::Stopped {
                id,
                what: what.clone(),
            },
            Now::Failed { what, remedies } => RunLine::Failed {
                id,
                what: what.clone(),
                remedies: remedies.clone(),
            },
            Now::NotSetUp => RunLine::NotSetUp { id },
            Now::Done(what) => RunLine::Done {
                id,
                what: what.clone(),
            },
        })
    }

    /// What the finished run made, as the field names it.
    pub(super) fn result_name(&self) -> Option<SharedString> {
        match &self.running.as_ref()?.view.now {
            Now::Done(what) => Some(what.clone()),
            _ => None,
        }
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
                if !matches!(i, RunIntent::Stop(_) | RunIntent::Say { .. }) {
                    this.field.run_open = false;
                }
                this.run_intent(i.clone(), window, cx)
            });
        }
    }

    /// What can be done about the run from its line.
    pub(super) fn run_actions(&self, line: &RunLine, cx: &mut Context<Self>) -> AnyElement {
        let close = |id: &'static str, name: &'static str, i: RunIntent, cx: &mut Context<Self>| {
            Button::icon(id, Sign::Close, name)
                .size(ButtonSize::Small)
                .on_press(self.run_click(i, cx))
        };
        let button = |id: &'static str, label: SharedString| {
            Button::new(id, label)
                .kind(ButtonKind::Usual)
                .size(ButtonSize::Small)
        };
        let mut actions = Vec::new();
        match line {
            RunLine::Starting { id, .. } | RunLine::Working { id, .. } => actions.push(
                Button::icon("run-stop", Sign::Stop, "Stop")
                    .size(ButtonSize::Small)
                    .on_press(self.run_click(RunIntent::Stop(*id), cx)),
            ),
            RunLine::Asking {
                page: Some(card), ..
            } => {
                let card = *card;
                let shell = cx.entity().downgrade();
                actions.push(
                    button("run-show", "Show".into()).on_press(move |window, cx| {
                        let _ = shell.update(cx, |this, cx| this.open_card(card, window, cx));
                    }),
                );
            }
            RunLine::Asking { page: None, .. } | RunLine::Stopping => {}
            RunLine::Stopped { id, .. } => {
                let on = self.run_click(RunIntent::Continue(*id), cx);
                actions.push(button("run-continue", "Continue".into()).on_press(on));
                actions.push(close("run-dismiss", "Close", RunIntent::Dismiss(*id), cx));
            }
            RunLine::Failed { id, remedies, .. } => {
                let only = remedies.len() == 1;
                for (n, remedy) in remedies.iter().enumerate() {
                    if matches!(remedy, Remedy::TryAgain) && !only {
                        let on = self.run_click(RunIntent::TryAgain(*id), cx);
                        let again = Button::icon("run-again", Sign::Reload, "Try again")
                            .size(ButtonSize::Small);
                        actions.push(again.on_press(on));
                        continue;
                    }
                    let (label, i): (SharedString, RunIntent) = match remedy {
                        Remedy::TryAgain => ("Try again".into(), RunIntent::TryAgain(*id)),
                        Remedy::Continue => ("Continue".into(), RunIntent::Continue(*id)),
                        Remedy::Open(card, label) => (label.clone(), RunIntent::Open(*card)),
                        Remedy::SetUp => ("Choose a model".into(), RunIntent::SetUp),
                    };
                    actions.push(
                        Button::new(("run-remedy", n), label)
                            .kind(ButtonKind::Usual)
                            .size(ButtonSize::Small)
                            .on_press(self.run_click(i, cx)),
                    );
                }
                let leave = RunIntent::Dismiss(*id);
                actions.push(close("run-dismiss", "Leave it", leave, cx));
            }
            RunLine::NotSetUp { id } => {
                let on = self.run_click(RunIntent::SetUp, cx);
                actions.push(button("run-setup", "Choose a model".into()).on_press(on));
                actions.push(close("run-later", "Not now", RunIntent::Dismiss(*id), cx));
            }
            RunLine::Done { id, .. } => {
                // In front of the person there is nothing to open.
                if !self.answer_in_sight(cx) {
                    let on = self.run_click(RunIntent::Result, cx);
                    actions.push(button("run-open", "Show".into()).on_press(on));
                }
                actions.push(close("run-dismiss", "Close", RunIntent::Dismiss(*id), cx));
            }
        }
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(space::s4())
            .children(actions)
            .into_any_element()
    }

    /// The run, opened from its line: what was asked, the rest of what it
    /// says, and while it works a line to steer it.
    pub(super) fn run_part(
        &self,
        line: &RunLine,
        width: Pixels,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let look = cx.look();
        let Some(running) = self.running.as_ref() else {
            return div().into_any_element();
        };
        let detail = match line {
            RunLine::NotSetUp { .. } => Some(NOT_SET_UP_LONG.into()),
            RunLine::Stopped { what, .. }
            | RunLine::Failed { what, .. }
            | RunLine::Done { what, .. } => Some(what.clone()),
            _ => None,
        };
        let steer = match line {
            RunLine::Starting { id, .. } | RunLine::Working { id, .. } if *id != 0 => Some(*id),
            _ => None,
        };
        let steer = steer.map(|id| {
            let say = running.say.clone();
            let shell = cx.entity().downgrade();
            let send = std::rc::Rc::new(move |window: &mut Window, cx: &mut App| {
                let text = say.read(cx).value().trim().to_string();
                if text.is_empty() {
                    return;
                }
                let _ = shell.update(cx, |this, cx| {
                    this.run_intent(RunIntent::Say { run: id, text }, window, cx)
                });
            });
            let by_key = send.clone();
            let button = size::control_m();
            div()
                .flex()
                .items_center()
                .gap(space::s8())
                .mt(space::s12())
                .on_key_down(move |e: &gpui::KeyDownEvent, window, cx| {
                    if e.keystroke.key == "enter" {
                        cx.stop_propagation();
                        by_key(window, cx);
                    }
                })
                .child(TextField::new(
                    &running.say,
                    "Tell it what should change",
                    width - space::s6() * 2. - button - space::s8(),
                ))
                .child(
                    Button::icon("run-say", Sign::Send, "Send to the run")
                        .kind(ButtonKind::Main)
                        .on_press(move |window, cx| send(window, cx)),
                )
        });
        let laid = self.field.panel.clone();
        div()
            .flex_none()
            // Its words wrap as they like; the field opens as far as they go.
            .on_children_prepainted(move |parts, window, _| {
                let high = parts.iter().map(|part| f32::from(part.size.height)).sum();
                if laid.replace(high) != high {
                    window.request_animation_frame();
                }
            })
            .child(
                div()
                    .px(space::s6())
                    .pb(space::s8())
                    .child(
                        div()
                            .step(text::small())
                            .text_color(look.ink.tertiary)
                            .child("You asked"),
                    )
                    .child(
                        div()
                            .mt(space::s2())
                            .step(text::label())
                            .text_color(look.ink.primary)
                            .line_clamp(3)
                            .child(running.view.asked.clone()),
                    )
                    .when_some(detail, |el, detail: SharedString| {
                        el.child(
                            div()
                                .mt(space::s8())
                                .step(text::body())
                                .text_color(look.ink.secondary)
                                .child(detail),
                        )
                    })
                    .children(steer),
            )
            .into_any_element()
    }
}
