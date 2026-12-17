use crate::{areas::ConnectionId, ids::ResourceId, tasks::Date};
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum OptionLabel {
    Allow,
    AllowAlways,
    Deny,
    Confirm,
    Accept,
    Resume,
    StartFresh,
    TakeBack,
    TrustAndStart,
    OpenSettings,
    MakeTask,
    LinkTask,
    Dismiss,
    Done,
    Cancel,
    Ready,
    Schedule,
    Reply,
    MakeTasks,
    ReviewOnGithub,
    Merge,
    Later,
    Text(String),
}
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, Copy)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum Tone {
    Primary,
    Neutral,
    Danger,
}
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, Copy)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum AnswerClass {
    Affirm,
    Negate,
    Neutral,
}
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, Copy)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum PairPreset {
    CommandLine,
    Read,
    ReadAndChange,
}
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, Copy)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum PairAnswer {
    Allow {
        preset: PairPreset,
        browser_access: bool,
        ask_start_stop: bool,
    },
    Deny,
}
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, Copy)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum SettingsSection {
    Agents,
    Connections,
    Rules,
}
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum InboxEffect {
    AgentAnswer {
        session: String,
        request: String,
        native: String,
    },
    ControlConfirm {
        id: String,
        allow: bool,
    },
    ControlPair {
        id: String,
        answer: PairAnswer,
    },
    TaskDone {
        task: ResourceId,
    },
    TaskCancel {
        task: ResourceId,
    },
    TaskReady {
        task: ResourceId,
    },
    TaskTakeBack {
        task: ResourceId,
    },
    ResumeAgent {
        task: ResourceId,
        session: String,
    },
    RestartAgent {
        task: ResourceId,
    },
    TrustFolderAndStart {
        task: ResourceId,
        folder: ConnectionId,
    },
    AcceptResult,
    OpenSettings {
        section: SettingsSection,
    },
    MakeTaskFromUpdate,
    LinkUpdateTo {
        task: ResourceId,
    },
    Dismiss,
    Schedule {
        date: Option<Date>,
    },
    Reply {
        session: String,
    },
    MakeTasks,
    ReviewOnGithub {
        link: ResourceId,
    },
    Merge {
        link: ResourceId,
    },
}
pub type OptionId = String;
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(deny_unknown_fields)]
pub struct InboxOption {
    pub id: OptionId,
    pub label: OptionLabel,
    pub tone: Tone,
    pub class: AnswerClass,
    pub once: bool,
    pub effect: InboxEffect,
}
impl InboxOption {
    pub fn batch_safe(&self) -> bool {
        self.once
            && self.tone != Tone::Danger
            && self.label != OptionLabel::AllowAlways
            && !matches!(&self.effect, InboxEffect::AgentAnswer{native,..} if native=="allow_always")
            && !matches!(
                self.effect,
                InboxEffect::Merge { .. }
                    | InboxEffect::TrustFolderAndStart { .. }
                    | InboxEffect::ControlPair {
                        answer: PairAnswer::Allow { .. },
                        ..
                    }
            )
    }
}

impl InboxEffect {
    pub(crate) fn valid_for(&self, source: &super::InboxSource) -> bool {
        use super::InboxSource;
        let key = |s: &str| !s.is_empty() && s.len() <= 256 && !s.chars().any(char::is_control);
        match self {
            Self::AgentAnswer {
                session,
                request,
                native,
            } => {
                matches!(source,InboxSource::Agent{session:origin,..} if origin==session)
                    && key(session)
                    && key(request)
                    && key(native)
            }
            Self::ControlConfirm { id, .. } | Self::ControlPair { id, .. } => {
                matches!(source, InboxSource::Control { .. }) && key(id)
            }
            Self::ResumeAgent { session, .. } | Self::Reply { session } => key(session),
            _ => true,
        }
    }
}
