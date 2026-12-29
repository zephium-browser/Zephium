//! The run in this workspace in a line: its state, what it does now, and
//! what it needs.

use gpui::SharedString;
use zephium_ui::parts::{RunState, Turning};

use super::answer::{Now, Remedy};
use super::Shell;
use crate::model::CardId;

/// What there is to say about the run in this workspace.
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
    /// Stopped to ask the person: a decision, or a page's question.
    Asking {
        what: SharedString,
        page: Option<CardId>,
    },
    /// What it has to know from them before it begins.
    Question {
        what: SharedString,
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
            Self::Asking { .. } | Self::Question { .. } | Self::NotSetUp { .. } => {
                RunState::Waiting
            }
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
            | Self::Question { what, .. }
            | Self::Stopped { what, .. }
            | Self::Failed { what, .. }
            | Self::Done { what, .. } => what.clone(),
            Self::Stopping => "Finishing the current step".into(),
            Self::NotSetUp { .. } => NOT_SET_UP.into(),
        }
    }

    /// Whether the line opens into the run. A page's question is answered on
    /// the page.
    pub(super) fn opens(&self) -> bool {
        !matches!(self, Self::Asking { .. } | Self::Question { .. })
    }
}

const NOT_SET_UP: &str = "The agent needs a model";
pub(super) const NOT_SET_UP_LONG: &str =
    "Connect a model in Settings to use the agent. Nothing went wrong.";

impl Shell {
    /// What the run set out to do, step by step.
    pub(super) fn run_plan(&self) -> Vec<SharedString> {
        let run = self.connected.agent.projected.as_ref();
        run.map(|run| run.plan.iter().cloned().map(Into::into).collect())
            .unwrap_or_default()
    }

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
            });
        }
        if live && let Some(a) = self.asking.first() {
            return Some(RunLine::Asking {
                what: format!("{} asks you something", a.site).into(),
                page: Some(a.card),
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
            },
            Now::Asks(what) => RunLine::Question { what: what.clone() },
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
}
