use super::*;
use crate::{
    ids::{ResourceId, SpaceId},
    tasks::{AgentLabel, Timestamp},
};
#[derive(
    Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, Hash, Ord, PartialOrd,
)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum InboxId {
    Durable(ResourceId),
    Live(String),
    Task(ResourceId),
}
impl InboxId {
    pub fn validate(&self) -> bool {
        match self {
            Self::Live(s) => {
                s.len() <= 384
                    && !s.chars().any(char::is_control)
                    && (s.strip_prefix("control:").is_some_and(|s| !s.is_empty())
                        || s.strip_prefix("agent:")
                            .and_then(|s| s.split_once(':'))
                            .is_some_and(|(s, r)| !s.is_empty() && !r.is_empty()))
            }
            _ => true,
        }
    }
}
#[derive(
    Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, Copy, Ord, PartialOrd, Hash,
)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum InboxKind {
    NeedsYou,
    Result,
    Update,
    Capture,
}
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
#[non_exhaustive]
pub enum InboxSource {
    Agent {
        session: String,
        provider: AgentLabel,
    },
    Control {
        client: String,
    },
    #[serde(rename = "github")]
    GitHub {
        repo: String,
        author: Option<String>,
    },
    System,
    You,
}
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, Copy)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum RecommendedBy {
    Rules,
    System,
    Agent,
}
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(deny_unknown_fields)]
pub struct Recommendation {
    pub option: OptionId,
    pub reason: String,
    pub by: RecommendedBy,
}
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum InboxReason {
    AutomationRun {
        automation: ResourceId,
        run: ResourceId,
    },
    ReviewFinished,
    GithubState {
        item: crate::github::GithubItem,
        status: crate::tasks::TaskState,
    },
}
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(deny_unknown_fields)]
pub struct InboxDraft {
    #[serde(default)]
    pub reason: Option<InboxReason>,
    pub kind: InboxKind,
    pub source: InboxSource,
    pub area: Option<SpaceId>,
    pub area_name: Option<String>,
    pub task: Option<ResourceId>,
    pub task_title: Option<String>,
    pub title: String,
    pub detail: String,
    pub untrusted: bool,
    #[serde(default)]
    pub danger: bool,
    pub options: Vec<InboxOption>,
    pub recommendation: Option<Recommendation>,
    pub group: Option<GroupKey>,
    #[serde(with = "crate::tasks::decimal")]
    #[cfg_attr(feature="ipc-types",specta(type=String))]
    pub created_at: Timestamp,
    #[serde(default, with = "crate::tasks::decimal::optional")]
    #[cfg_attr(feature="ipc-types",specta(type=Option<String>))]
    pub expires_at: Option<Timestamp>,
}
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(deny_unknown_fields)]
pub struct InboxItem {
    pub id: InboxId,
    pub generation: String,
    #[serde(flatten)]
    pub body: InboxDraft,
}
impl std::ops::Deref for InboxItem {
    type Target = InboxDraft;
    fn deref(&self) -> &Self::Target {
        &self.body
    }
}
impl InboxDraft {
    pub fn validate(&self) -> bool {
        let bounded = |s: &str, max| !s.contains('\0') && s.chars().take(max + 1).count() <= max;
        !self.title.trim().is_empty()
            && bounded(&self.title, 200)
            && bounded(&self.detail, 1000)
            && self.area_name.as_deref().is_none_or(|s| bounded(s, 1024))
            && self
                .task_title
                .as_deref()
                .is_none_or(|s| s.len() <= 1024 && !s.contains('\0'))
            && self.options.len() <= 6
            && self.options.iter().enumerate().all(|(i, o)| {
                o.effect.valid_for(&self.source)
                    && !o.id.is_empty()
                    && o.id.len() <= 128
                    && !o.id.chars().any(char::is_control)
                    && !self.options[..i].iter().any(|p| p.id == o.id)
                    && !matches!(&o.label,OptionLabel::Text(s) if s.is_empty() || !bounded(s,200))
            })
            && self.recommendation.as_ref().is_none_or(|r| {
                bounded(&r.reason, 200) && self.options.iter().any(|o| o.id == r.option)
            })
            && self.expires_at.is_none_or(|t| t >= self.created_at)
            && (!matches!(
                self.source,
                InboxSource::Agent { .. } | InboxSource::GitHub { .. }
            ) || self.untrusted)
    }
    pub fn durable(&self) -> bool {
        self.validate()
            && !matches!(self.source, InboxSource::Control { .. })
            && !self.options.iter().any(|o| {
                matches!(
                    o.effect,
                    InboxEffect::AgentAnswer { .. }
                        | InboxEffect::ControlPair { .. }
                        | InboxEffect::ControlConfirm { .. }
                )
            })
            && match self.kind {
                InboxKind::NeedsYou => self.source == InboxSource::System,
                InboxKind::Result | InboxKind::Update => true,
                InboxKind::Capture => false,
            }
    }
}
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, Copy)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum AnswerRefusal {
    Invalid,
    Stale,
    NotFound,
}
impl InboxItem {
    pub fn validate(&self) -> bool {
        self.id.validate()
            && !self.generation.is_empty()
            && self.generation.len() <= 256
            && !self.generation.chars().any(char::is_control)
            && self.body.validate()
            && match &self.id {
                InboxId::Durable(_) => self.body.durable(),
                InboxId::Task(id) => {
                    self.kind == InboxKind::Capture
                        && self.source == InboxSource::You
                        && self.task == Some(*id)
                }
                InboxId::Live(id) => {
                    self.kind == InboxKind::NeedsYou
                        && match &self.source {
                            InboxSource::Agent { session, .. } => id
                                .strip_prefix("agent:")
                                .and_then(|s| s.split_once(':'))
                                .is_some_and(|(s,r)| s==session && self.options.iter().all(|o|!matches!(&o.effect,InboxEffect::AgentAnswer{request,..} if request!=r))),
                            InboxSource::Control { .. } => id.strip_prefix("control:").is_some_and(|r|self.options.iter().all(|o|!matches!(&o.effect,InboxEffect::ControlConfirm{id,..}|InboxEffect::ControlPair{id,..} if id!=r))),
                            _ => false,
                        }
                }
            }
    }
    pub fn option(
        &self,
        generation: &str,
        id: &str,
        now: Timestamp,
    ) -> Result<&InboxOption, AnswerRefusal> {
        if self.generation != generation || self.expires_at.is_some_and(|t| t <= now) {
            return Err(AnswerRefusal::Stale);
        }
        if !self.validate() {
            return Err(AnswerRefusal::Invalid);
        }
        self.options
            .iter()
            .find(|o| o.id == id)
            .ok_or(AnswerRefusal::Invalid)
    }
}
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, Default)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(deny_unknown_fields)]
pub struct InboxCounts {
    pub needs_you: u32,
    pub results: u32,
    pub updates: u32,
    pub captures: u32,
}
