use crate::{
    ids::{ResourceId, SpaceId},
    resources::ResourceError,
    search::SearchEngine,
    work::WorkEnvironmentId,
};
use serde::{Deserialize, Serialize};
use url::Url;

pub mod port;

pub const MAX_AUTOMATIONS: usize = 64;
pub const MAX_RUNS: usize = 200;
pub const MAX_TEXT: usize = 8192;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(tag = "version", rename_all = "snake_case", deny_unknown_fields)]
pub enum AutomationRecipe {
    V1 {
        instruction: String,
        desk: WorkEnvironmentId,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(
    tag = "version",
    content = "trigger",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub enum AutomationTrigger {
    V1(TriggerV1),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum TriggerV1 {
    Schedule {
        hour: u8,
        minute: u8,
        weekdays: Vec<u8>,
    },
    PageChange {
        url: String,
        selector: Option<String>,
        threshold: u8,
    },
    NewResults {
        query: String,
        engine: SearchEngine,
    },
    TaskDue {
        task: ResourceId,
    },
    Mail,
    Calendar,
    Github,
    SiteOpen,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum RunLocation {
    Local,
    Cloud,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum AutomationScope {
    PublicRead,
    SignedInRead,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(deny_unknown_fields)]
pub struct AutomationGrant {
    pub origin: String,
    pub scope: AutomationScope,
}

pub enum Access {
    PublicRead,
    SignedInRead,
    Outward,
    Irreversible,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(deny_unknown_fields)]
pub struct AutomationDraft {
    #[serde(default)]
    pub summary: String,
    pub name: String,
    pub enabled: bool,
    pub trigger: AutomationTrigger,
    pub recipe: AutomationRecipe,
    pub location: RunLocation,
    pub grants: Vec<AutomationGrant>,
}

pub fn bounded(text: &str, max: usize) -> bool {
    text.len() <= max && !text.trim().is_empty() && !text.contains('\0')
}

fn https(raw: &str) -> Option<Url> {
    if !bounded(raw, 2048) || raw.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return None;
    }
    let url = Url::parse(raw).ok()?;
    (url.scheme() == "https"
        && url.username().is_empty()
        && url.password().is_none()
        && url.domain().is_some()
        && url.fragment().is_none())
    .then_some(url)
}

pub fn valid_selector(s: &str) -> bool {
    let token = s.strip_prefix(['#', '.']).unwrap_or(s);
    !token.is_empty()
        && s.len() <= 128
        && token
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
}

impl TriggerV1 {
    pub fn valid(&self) -> bool {
        match self {
            TriggerV1::Schedule {
                hour,
                minute,
                weekdays,
            } => {
                *hour < 24
                    && *minute < 60
                    && weekdays.len() <= 7
                    && weekdays
                        .iter()
                        .enumerate()
                        .all(|(i, d)| (1..=7).contains(d) && !weekdays[..i].contains(d))
            }
            TriggerV1::PageChange {
                url,
                selector,
                threshold,
            } => {
                https(url).is_some()
                    && *threshold <= 100
                    && selector.as_deref().is_none_or(valid_selector)
            }
            TriggerV1::NewResults { query, .. } => bounded(query, 512),
            _ => true,
        }
    }
}

impl AutomationDraft {
    pub fn validate(&self) -> bool {
        let AutomationRecipe::V1 { instruction, .. } = &self.recipe;
        let AutomationTrigger::V1(trigger) = &self.trigger;
        (self.summary.is_empty() || bounded(&self.summary, 1024))
            && bounded(&self.name, 160)
            && !self.name.chars().any(char::is_control)
            && bounded(instruction, 4096)
            && self.grants.len() <= 16
            && self.grants.iter().enumerate().all(|(i, g)| {
                https(&g.origin).is_some_and(|url| url.origin().ascii_serialization() == g.origin)
                    && !self.grants[..i].contains(g)
            })
            && trigger.valid()
    }
    pub fn runnable(&self) -> Result<(), AutomationRefusal> {
        use TriggerV1::*;
        if !self.enabled {
            return Err(AutomationRefusal::Disabled);
        }
        if self.location == RunLocation::Cloud {
            return Err(AutomationRefusal::CloudUnavailable);
        }
        match self.trigger {
            AutomationTrigger::V1(Schedule { .. } | PageChange { .. } | TaskDue { .. }) => Ok(()),
            _ => Err(AutomationRefusal::TriggerUnavailable),
        }
    }
    pub fn authorize(&self, site: &str, access: Access) -> Result<(), AutomationRefusal> {
        let origin = https(site)
            .ok_or(AutomationRefusal::Invalid)?
            .origin()
            .ascii_serialization();
        let granted = |scope| {
            self.grants
                .iter()
                .any(|g| g.origin == origin && g.scope == scope)
        };
        let watched = matches!(&self.trigger, AutomationTrigger::V1(TriggerV1::PageChange { url, .. })
            if https(url).is_some_and(|url| url.origin().ascii_serialization() == origin));
        match access {
            Access::PublicRead if watched || granted(AutomationScope::PublicRead) => Ok(()),
            Access::SignedInRead if granted(AutomationScope::SignedInRead) => Ok(()),
            Access::Outward | Access::Irreversible
                if watched || self.grants.iter().any(|g| g.origin == origin) =>
            {
                Err(AutomationRefusal::ApprovalRequired)
            }
            _ => Err(AutomationRefusal::GrantRequired),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum AutomationRefusal {
    Invalid,
    Private,
    NotFound,
    Conflict,
    Capacity,
    Unavailable,
    OutcomeUnknown,
    Disabled,
    CloudUnavailable,
    TriggerUnavailable,
    GrantRequired,
    ApprovalRequired,
    ExecutorUnavailable,
    ModelRefused,
    TimeLimit,
    Denied,
    ReadRefused,
    RobotsDenied,
    SelectorMissing,
    Interrupted,
}
impl From<ResourceError> for AutomationRefusal {
    fn from(error: ResourceError) -> Self {
        match error {
            ResourceError::Invalid => Self::Invalid,
            ResourceError::Private => Self::Private,
            ResourceError::NotFound => Self::NotFound,
            ResourceError::Conflict => Self::Conflict,
            ResourceError::Capacity => Self::Capacity,
            ResourceError::OutcomeUnknown => Self::OutcomeUnknown,
            _ => Self::Unavailable,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
pub struct Automation {
    pub id: ResourceId,
    pub area: SpaceId,
    pub owner: Option<ResourceId>,
    pub draft: AutomationDraft,
    pub output: ResourceId,
    pub revision: u32,
    #[serde(with = "crate::tasks::decimal")]
    #[cfg_attr(feature="ipc-types",specta(type=String))]
    pub created_at: i64,
    #[serde(with = "crate::tasks::decimal")]
    #[cfg_attr(feature="ipc-types",specta(type=String))]
    pub updated_at: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum AutomationStatus {
    Queued,
    Running,
    WaitingOnYou,
    Cancelled,
    Done,
    Failed,
    Skipped,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
pub struct AutomationDiff {
    pub removed: String,
    pub added: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
pub struct AutomationResult {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data: Option<crate::work::artifact::WorkArtifactDataV1>,
    pub object: ResourceId,
    pub version: u32,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AutomationSummary {
    Pending,
    BaselineEstablished,
    NoChange,
    Output { excerpt: String },
    Refused { reason: AutomationRefusal },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
pub struct AutomationRun {
    pub id: ResourceId,
    pub automation: ResourceId,
    #[serde(with = "crate::tasks::decimal")]
    #[cfg_attr(feature="ipc-types",specta(type=String))]
    pub started_at: i64,
    #[serde(with = "crate::tasks::decimal::optional")]
    #[cfg_attr(feature="ipc-types",specta(type=Option<String>))]
    pub finished_at: Option<i64>,
    pub status: AutomationStatus,
    pub summary: AutomationSummary,
    pub result_version: Option<u32>,
    pub diff: Option<AutomationDiff>,
    pub error: Option<AutomationRefusal>,
}

/// When a listed automation last ran and runs next, so a list needs no read of runs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
pub struct AutomationTimes {
    pub automation: ResourceId,
    /// The newest run, without its diff.
    pub last_run: Option<AutomationRun>,
    #[serde(default, with = "crate::tasks::decimal::optional")]
    #[cfg_attr(feature="ipc-types",specta(type=Option<String>))]
    pub next_run: Option<i64>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum AutomationCall {
    List {
        after: Option<ResourceId>,
    },
    Create {
        draft: AutomationDraft,
    },
    Update {
        id: ResourceId,
        revision: u32,
        draft: AutomationDraft,
    },
    SetEnabled {
        id: ResourceId,
        revision: u32,
        enabled: bool,
    },
    Delete {
        id: ResourceId,
        revision: u32,
    },
    RunNow {
        id: ResourceId,
    },
    Runs {
        id: ResourceId,
        before: Option<ResourceId>,
    },
    Result {
        id: ResourceId,
        version: Option<u32>,
    },
}
impl AutomationCall {
    pub fn valid(&self) -> bool {
        match self {
            Self::Create { draft } => draft.validate(),
            Self::Update {
                revision, draft, ..
            } => *revision > 0 && draft.validate(),
            Self::SetEnabled { revision, .. } | Self::Delete { revision, .. } => *revision > 0,
            _ => true,
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AutomationReply {
    List {
        items: Vec<Automation>,
        next: Option<ResourceId>,
        #[serde(default)]
        times: Vec<AutomationTimes>,
    },
    Saved {
        automation: Automation,
    },
    Runs {
        items: Vec<AutomationRun>,
        next: Option<ResourceId>,
    },
    Run {
        run: AutomationRun,
    },
    Result {
        value: Option<AutomationResult>,
    },
    Deleted,
    Error {
        error: AutomationRefusal,
    },
}

pub fn difference(old: &str, new: &str, threshold: u8) -> Option<AutomationDiff> {
    if old.split_whitespace().eq(new.split_whitespace()) {
        return None;
    }
    let left: Vec<_> = old.split_whitespace().collect();
    let right: Vec<_> = new.split_whitespace().collect();
    let front = left.iter().zip(&right).take_while(|(a, b)| a == b).count();
    let back = left[front..]
        .iter()
        .rev()
        .zip(right[front..].iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    let removed = &left[front..left.len() - back];
    let added = &right[front..right.len() - back];
    let total = left.len().max(right.len());
    if threshold > 0 {
        let mut counts = std::collections::HashMap::new();
        for word in removed {
            *counts.entry(*word).or_insert(0usize) += 1;
        }
        let mut common = 0;
        for word in added {
            if let Some(n) = counts.get_mut(word) {
                if *n > 0 {
                    *n -= 1;
                    common += 1;
                }
            }
        }
        let changed = (removed.len().max(added.len()) - common).max(1);
        if changed * 100 < usize::from(threshold) * total {
            return None;
        }
    }
    let excerpt = |words: &[&str]| {
        let mut s = String::new();
        for word in words {
            if !s.is_empty() && s.len() < MAX_TEXT {
                s.push(' ');
            }
            let room = MAX_TEXT - s.len();
            s.push_str(&word[..word.floor_char_boundary(room.min(word.len()))]);
            if s.len() == MAX_TEXT || room < word.len() {
                break;
            }
        }
        s
    };
    Some(AutomationDiff {
        removed: excerpt(removed),
        added: excerpt(added),
    })
}

#[cfg(test)]
mod tests;
