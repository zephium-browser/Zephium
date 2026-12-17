mod date;
pub(crate) mod decimal;
pub mod owner;
pub mod query;
pub mod reducer;
pub mod reminder;
pub mod repeat;
pub mod state;
pub use date::Date;
pub use owner::*;
pub use query::*;
pub use reminder::Reminder;
pub use repeat::*;
pub use state::*;
pub type Timestamp = i64;
pub(crate) const MAX_TASK_CONTEXT_URL_BYTES: usize = 8 * 1024;
use serde::{Deserialize, Serialize};
/// The page a task came from, so it can reopen its own context. The URL passes
/// the same commit gate as any navigation; a stored task can never become a
/// route to a scheme the browser would refuse to open.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(deny_unknown_fields)]
pub struct TaskContext {
    pub url: String,
    pub title: String,
}

impl TaskContext {
    pub fn validate(&self) -> bool {
        Self::valid_page(&self.url, &self.title)
    }

    pub fn valid_page(url: &str, title: &str) -> bool {
        title.len() <= 1024
            && !title.contains('\0')
            && url.len() <= MAX_TASK_CONTEXT_URL_BYTES
            && url::Url::parse(url).is_ok_and(|target| {
                target.as_str().len() <= MAX_TASK_CONTEXT_URL_BYTES
                    && crate::navigation::is_allowed(&target)
            })
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum TaskPriority {
    #[default]
    None,
    Low,
    Medium,
    High,
    Urgent,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(deny_unknown_fields)]
pub struct TaskStep {
    pub id: String,
    pub title: String,
    pub completed: bool,
}
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(default, deny_unknown_fields)]
pub struct TaskDetails {
    pub priority: TaskPriority,
    pub steps: Vec<TaskStep>,
    /// Native completion time; callers cannot forge or preserve it across reopening.
    pub completed_at: Option<String>,
    /// The day the outcome is owed, independent of the day it is planned for:
    /// `due_date` says when to work on it, `deadline` when it must be finished.
    pub deadline: Option<String>,
    /// Estimated effort in minutes.
    pub duration: Option<u32>,
}
/// Longest estimate a task may carry: a week of wall-clock minutes.
pub const MAX_TASK_DURATION: u32 = 7 * 24 * 60;
mod activity;
pub use activity::*;
pub(crate) fn valid_origin(origin: &TaskOrigin) -> bool {
    !matches!(origin,TaskOrigin::Agent{session:Some(s)} if s.is_empty() || s.len()>128 || s.chars().any(char::is_control))
}
pub(crate) fn valid_next(s: &str) -> bool {
    !s.is_empty() && s == s.trim() && s.chars().count() <= 280 && !s.chars().any(char::is_control)
}
pub(crate) fn valid_comment(s: &str) -> bool {
    !s.trim().is_empty() && s.len() <= 4000 && !s.contains('\0')
}
pub(crate) fn valid_page_link(s: &str) -> bool {
    s.len() <= 4096 && url::Url::parse(s).is_ok_and(|url| crate::navigation::is_allowed(&url))
}
pub(crate) fn deserialize_origin<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<TaskOrigin, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Origin {
        Current(TaskOrigin),
        Legacy(LegacyAgent),
    }
    #[derive(Deserialize)]
    enum LegacyAgent {
        #[serde(rename = "agent")]
        Agent,
    }
    Ok(match Origin::deserialize(d)? {
        Origin::Current(o) => o,
        Origin::Legacy(_) => TaskOrigin::Agent { session: None },
    })
}

pub use reducer::TaskRefusal;
#[cfg(test)]
mod tests;
