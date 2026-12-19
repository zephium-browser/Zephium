//! The run as the field says it: its state in words and what it does now at
//! rest, and the run itself when the field opens from it.

use gpui::{
    div, AnyElement, App, Context, InteractiveElement, IntoElement, ParentElement, SharedString,
    Styled, Window,
};
use gpui_component::input::Input;
use zephium_ui::activity::AgentState;
use zephium_ui::field::{self as ui, RunDetail};
use zephium_ui::look::text;
use zephium_ui::{Button, ButtonKind, ButtonSize, Glyph, IconName};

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
    Stopping {
        id: u64,
    },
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
    pub(super) fn state(&self) -> AgentState {
        match self {
            Self::Starting { .. } => AgentState::Starting,
            Self::Working { .. } => AgentState::Working,
            Self::Asking { .. } | Self::NotSetUp { .. } => AgentState::Waiting,
            Self::Stopping { .. } => AgentState::Stopping,
            Self::Stopped { .. } => AgentState::Stopped,
            Self::Failed { .. } => AgentState::Failed,
            Self::Done { .. } => AgentState::Done,
        }
    }

    fn step(&self) -> SharedString {
        match self {
            Self::Starting { asked, .. } => asked.clone(),
            Self::Working { what, .. }
            | Self::Asking { what, .. }
            | Self::Stopped { what, .. }
            | Self::Failed { what, .. }
            | Self::Done { what, .. } => what.clone(),
            Self::Stopping { .. } => "Finishing the current step".into(),
            Self::NotSetUp { .. } => NOT_SET_UP.into(),
        }
    }

    /// Whether the field shows the decision the run waits for.
    pub(super) fn decides(&self) -> bool {
        matches!(self, Self::Asking { decides: true, .. })
    }

    /// Whether the field opens into the run from this line. A page's
    /// question is answered on the page.
    fn opens(&self) -> bool {
        !matches!(self, Self::Asking { .. })
    }
}

const NOT_SET_UP: &str = "Choose a model to use the agent";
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
            Now::NeedsPage(card) => RunLine::Asking {
                what: "Open the page to continue".into(),
                page: Some(*card),
                decides: false,
            },
            Now::Stopping => RunLine::Stopping { id },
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

    /// Whether the run here finished and made something to open.
    pub(super) fn result_ready(&self) -> bool {
        self.result_name().is_some()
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

    /// The pages the run reads now, newest first, as the field lists them.
    fn reading(&self) -> Vec<(Glyph, SharedString)> {
        let Some(r) = &self.running else {
            return Vec::new();
        };
        let board = self.board.borrow();
        r.view
            .pages
            .iter()
            .filter_map(|url| {
                let site = crate::media::site(url)?;
                let glyph = board
                    .site_icon(&site)
                    .map(Glyph::Image)
                    .unwrap_or(Glyph::Icon(IconName::Globe));
                Some((glyph, site.into()))
            })
            .take(3)
            .collect()
    }

    /// The field's bar while a run is here: its state, what it does, the
    /// pages it reads, and the actions that fit now.
    pub(super) fn run_bar(&self, line: &RunLine, width: f32, cx: &mut Context<Self>) -> AnyElement {
        let open = self.field.run_open;
        let close = |id: &'static str, name: &'static str, i: RunIntent, cx: &mut Context<Self>| {
            Button::icon(id, IconName::Cancel, name)
                .size(ButtonSize::Regular)
                .on_click(self.run_click(i, cx))
                .into_any_element()
        };
        let button = |id: &'static str, label: &'static str| {
            Button::new(id, label)
                .kind(ButtonKind::Secondary)
                .size(ButtonSize::Regular)
        };
        let mut actions = Vec::new();
        match line {
            // Opened, the run shows its own Stop below.
            RunLine::Starting { .. } | RunLine::Working { .. } if open => {}
            RunLine::Starting { id, .. } | RunLine::Working { id, .. } => actions.push(
                Button::icon("field-stop-quick", IconName::Stop, "Stop")
                    .size(ButtonSize::Regular)
                    .on_click(self.run_click(RunIntent::Stop(*id), cx))
                    .into_any_element(),
            ),
            RunLine::Asking {
                page: Some(card), ..
            } => {
                let card = *card;
                let shell = cx.entity().downgrade();
                actions.push(
                    button("run-show", "Show")
                        .on_click(move |window, cx| {
                            let _ = shell.update(cx, |this, cx| this.open_card(card, window, cx));
                        })
                        .into_any_element(),
                )
            }
            RunLine::Asking { page: None, .. } | RunLine::Stopping { .. } => {}
            RunLine::Stopped { id, .. } => {
                actions.push(
                    button("run-continue", "Continue")
                        .on_click(self.run_click(RunIntent::Continue(*id), cx))
                        .into_any_element(),
                );
                actions.push(close("run-dismiss", "Close", RunIntent::Dismiss(*id), cx));
            }
            RunLine::Failed { id, remedies, .. } => {
                for (n, m) in remedies.iter().enumerate() {
                    let (label, i): (SharedString, RunIntent) = match m {
                        Remedy::TryAgain => ("Try again".into(), RunIntent::TryAgain(*id)),
                        Remedy::Continue => ("Continue".into(), RunIntent::Continue(*id)),
                        Remedy::Open(card, label) => (label.clone(), RunIntent::Open(*card)),
                        Remedy::SetUp => ("Choose a model".into(), RunIntent::SetUp),
                    };
                    actions.push(
                        Button::new(("run-remedy", n), label)
                            .kind(ButtonKind::Secondary)
                            .size(ButtonSize::Regular)
                            .on_click(self.run_click(i, cx))
                            .into_any_element(),
                    );
                }
                actions.push(close(
                    "run-dismiss",
                    "Leave it",
                    RunIntent::Dismiss(*id),
                    cx,
                ));
            }
            RunLine::NotSetUp { id } => {
                actions.push(
                    button("run-setup", "Check setup")
                        .on_click(self.run_click(RunIntent::SetUp, cx))
                        .into_any_element(),
                );
                actions.push(close("run-later", "Not now", RunIntent::Dismiss(*id), cx));
            }
            RunLine::Done { id, .. } => {
                actions.push(
                    button("run-open", "Open")
                        .on_click(self.run_click(RunIntent::Result, cx))
                        .into_any_element(),
                );
                actions.push(close("run-dismiss", "Close", RunIntent::Dismiss(*id), cx));
            }
        }
        let toggle = line.opens().then(|| {
            let shell = cx.entity().downgrade();
            (
                open,
                ui::handler(move |_, cx| {
                    let _ = shell.update(cx, |this, cx| {
                        this.field.run_open = !this.field.run_open;
                        cx.notify();
                    });
                }),
            )
        });
        let pages = if matches!(line, RunLine::Working { .. } | RunLine::Stopping { .. }) {
            self.reading()
        } else {
            Vec::new()
        };
        ui::run_bar(
            ui::RunLine {
                state: line.state(),
                step: line.step(),
                pages,
            },
            width,
            toggle,
            actions,
        )
    }

    /// The run, opened from the field: what was asked, the rest of what it
    /// says, and while it works a line to steer it and its Stop. Returns
    /// the panel and its height.
    pub(super) fn run_panel(
        &self,
        line: &RunLine,
        width: f32,
        cx: &mut Context<Self>,
    ) -> Option<(AnyElement, f32)> {
        let r = self.running.as_ref()?;
        let (detail, id, live): (Option<SharedString>, u64, bool) = match line {
            RunLine::Starting { id, .. } => (None, *id, true),
            RunLine::Working { id, .. } => (None, *id, true),
            RunLine::Stopping { id } => (Some(line.step()), *id, false),
            RunLine::Stopped { id, what }
            | RunLine::Failed { id, what, .. }
            | RunLine::Done { id, what } => (Some(what.clone()), *id, false),
            RunLine::NotSetUp { id } => (Some(NOT_SET_UP_LONG.into()), *id, false),
            RunLine::Asking { .. } => return None,
        };
        let steer = (live && id != 0).then(|| {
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
            let input = div()
                .on_key_down(move |e: &gpui::KeyDownEvent, window, cx| {
                    if e.keystroke.key == "enter" {
                        cx.stop_propagation();
                        send_key(window, cx);
                    }
                })
                .child(
                    Input::new(&say)
                        .appearance(false)
                        .px_0()
                        .py_0()
                        .text_size(text::BODY.size)
                        .aria_label("Steer now"),
                );
            ui::steer_line(
                input,
                Button::icon("run-say", IconName::Forward, "Send to the run")
                    .size(ButtonSize::Regular)
                    .on_click(send)
                    .into_any_element(),
            )
        });
        let actions = if live {
            vec![Button::new("field-stop", "Stop")
                .leading(IconName::Stop)
                .kind(ButtonKind::Secondary)
                .size(ButtonSize::Regular)
                .on_click(self.run_click(RunIntent::Stop(id), cx))
                .into_any_element()]
        } else {
            Vec::new()
        };
        Some(ui::run_panel(
            RunDetail {
                asked: r.view.asked.clone(),
                detail,
            },
            width,
            steer,
            actions,
            cx,
        ))
    }
}
