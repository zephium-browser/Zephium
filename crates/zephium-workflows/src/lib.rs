//! Profile-scoped workflows. The host supplies a verified ordinary profile,
//! chosen tabs, the product worker and the engine's existing reader policy.
mod address;
mod capture;
mod native;
mod record;
mod run;
mod schedule;

pub use capture::{Grab, Value};
pub use native::{Actions, Browser, Shown};
pub use record::{Draft, PickChange, Picker, Preview, Recording};
pub use run::{Approval, Decision, Outcome, Pause, Runner};
pub use schedule::{Clock, Notice};
use zephium_core::product::*;

use address::{address, sanitize};
pub use zephium_engine::workflow::{Follow, Reason};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    InvalidWorkflow,
    InvalidApproval,
    InvalidScope,
    IncompleteReceipt,
    StoreRejected,
    Conflict,
    Capacity,
    Unavailable,
    WorkflowNotFound,
    StepNotFound,
    CollectionNotFound,
    HistoryUnavailable,
    StoreRecordNotFound,
    Refused(Reason),
    /// Zero-based index in the recording, run, or source receipt.
    Step {
        index: usize,
        why: Reason,
    },
}

impl From<zephium_core::product::Error> for Error {
    fn from(error: zephium_core::product::Error) -> Self {
        use zephium_core::product::Error as Store;
        match error {
            Store::Invalid => Self::StoreRejected,
            Store::Conflict => Self::Conflict,
            Store::Capacity => Self::Capacity,
            Store::Unavailable => Self::Unavailable,
            Store::Missing => Self::StoreRecordNotFound,
        }
    }
}

impl From<Reason> for Error {
    fn from(why: Reason) -> Self {
        Self::Refused(why)
    }
}

impl Error {
    fn at(self, index: usize) -> Self {
        match self {
            Self::Refused(why) => Self::Step { index, why },
            other => other,
        }
    }
}
