use zephium_agents::{State, StopReason};
use zephium_core::{
    ids::ResourceId,
    tasks::{TaskPriority, TaskState},
};
use zephium_ipc::agent_session::AgentRefusalV1 as Refusal;

pub struct Pickup {
    pub task: ResourceId,
    pub priority: TaskPriority,
    pub at: i64,
}
pub fn due(mut pickups: Vec<Pickup>, now: i64, running: usize) -> Vec<Pickup> {
    pickups.retain(|p| p.at <= now);
    pickups.sort_unstable_by_key(|p| (std::cmp::Reverse(p.priority as u8), p.at, p.task));
    pickups.truncate(3usize.saturating_sub(running));
    pickups
}

#[derive(Debug, PartialEq, Eq)]
pub enum StartDecision {
    Trust,
    ProviderUnavailable,
    RetryAt(i64),
    Capacity,
    Invalid,
}
pub fn refusal(reason: Refusal, retries: u8, now: i64) -> StartDecision {
    match reason {
        Refusal::NeedsTrust => StartDecision::Trust,
        Refusal::Provider | Refusal::Unavailable => StartDecision::ProviderUnavailable,
        Refusal::Full | Refusal::Busy if retries < 10 => {
            StartDecision::RetryAt(now.saturating_add(30_000))
        }
        Refusal::Full | Refusal::Busy => StartDecision::Capacity,
        _ => StartDecision::Invalid,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Transition {
    Working,
    Ask,
    Finished,
    Review,
    Stopped,
    Interrupted,
}
impl Transition {
    pub fn state(self) -> TaskState {
        match self {
            Self::Working => TaskState::Running,
            Self::Ask | Self::Interrupted | Self::Review => TaskState::NeedsYou,
            Self::Stopped => TaskState::Ready,
            Self::Finished => TaskState::Done,
        }
    }
}

pub fn fold<'a>(
    states: impl IntoIterator<Item = &'a State>,
    needs_answer: bool,
    finished_turn: bool,
    review: bool,
) -> Option<Transition> {
    if needs_answer {
        return Some(Transition::Ask);
    }
    let mut working = false;
    let mut stopped = false;
    let mut interrupted = false;
    let mut ready = false;
    for state in states {
        match state {
            State::NeedsYou { .. } => return Some(Transition::Ask),
            State::Working { .. } | State::Starting(_) | State::Stopping => working = true,
            State::Stopped(StopReason::Person) => stopped = true,
            State::Stopped(_) | State::Failed(_) => interrupted = true,
            State::Ready { .. } => ready = true,
        }
    }
    if working {
        Some(Transition::Working)
    } else if ready && finished_turn {
        Some(if review {
            Transition::Review
        } else {
            Transition::Finished
        })
    } else if interrupted {
        Some(Transition::Interrupted)
    } else if stopped {
        Some(Transition::Stopped)
    } else {
        None
    }
}
