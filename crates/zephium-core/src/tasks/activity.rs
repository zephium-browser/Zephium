use super::*;
use crate::{
    ids::{ResourceId, SpaceId},
    inbox::{InboxId, InboxKind, OptionLabel},
};
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum ActivityActor {
    You,
    LegacyAgent,
    Agent {
        session: String,
        provider: AgentProviderKind,
    },
    #[serde(rename = "github")]
    GitHub {
        login: String,
    },
    System,
}
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(deny_unknown_fields)]
pub struct ActivityEntry {
    #[serde(with = "crate::tasks::decimal")]
    #[cfg_attr(feature="ipc-types",specta(type=String))]
    pub at: Timestamp,
    pub actor: ActivityActor,
    pub kind: ActivityKind,
}
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, Copy)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum GithubEventKind {
    Opened,
    Closed,
    Reopened,
    Merged,
    ReviewRequested,
    Renamed,
}
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, Copy)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum SessionOutcome {
    Started,
    Finished,
    Stopped,
    Failed,
}
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, Copy)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum FieldName {
    Title,
    Description,
    Schedule,
    Deadline,
    Duration,
    Home,
    Owner,
    Next,
    Repeat,
    Reminders,
    Priority,
    Steps,
    Pinned,
    Position,
}
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum FieldValue {
    Bytes(u32),
    Schedule {
        date: Option<String>,
        time: Option<String>,
    },
    Date(Option<String>),
    Minutes(Option<u32>),
    Home {
        area: Option<SpaceId>,
        project: Option<crate::projects::ProjectId>,
    },
    Owner {
        owner: TaskOwner,
        agent: Option<TaskAgent>,
    },
    Text(Option<String>),
    Repeat(Option<Repeat>),
    Reminders(Vec<Reminder>),
    Priority(TaskPriority),
    Steps {
        total: u32,
        done: u32,
    },
    Pinned(bool),
}
impl FieldName {
    pub fn value(self, draft: &crate::resources::ResourceDraft) -> Option<FieldValue> {
        let crate::resources::ResourceContent::Task {
            description,
            due_date,
            due_time,
            details,
            area,
            project,
            owner,
            agent,
            next_action,
            repeat,
            reminders,
            sort_key,
            ..
        } = &draft.content
        else {
            return None;
        };
        Some(match self {
            Self::Title => return None,
            Self::Description => FieldValue::Bytes(description.len() as u32),
            Self::Schedule => FieldValue::Schedule {
                date: due_date.clone(),
                time: due_time.clone(),
            },
            Self::Deadline => FieldValue::Date(details.deadline.clone()),
            Self::Duration => FieldValue::Minutes(details.duration),
            Self::Home => FieldValue::Home {
                area: *area,
                project: *project,
            },
            Self::Owner => FieldValue::Owner {
                owner: *owner,
                agent: agent.clone(),
            },
            Self::Next => FieldValue::Text(next_action.clone()),
            Self::Repeat => FieldValue::Repeat(*repeat),
            Self::Reminders => FieldValue::Reminders(reminders.clone()),
            Self::Priority => FieldValue::Priority(details.priority),
            Self::Steps => FieldValue::Steps {
                total: details.steps.len() as u32,
                done: details.steps.iter().filter(|s| s.completed).count() as u32,
            },
            Self::Pinned => FieldValue::Pinned(draft.pinned),
            Self::Position => FieldValue::Text(sort_key.clone()),
        })
    }
}
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum ActivityKind {
    Created {
        origin: TaskOrigin,
    },
    State {
        from: TaskState,
        to: TaskState,
    },
    Field {
        field: FieldName,
        before: Option<FieldValue>,
        after: Option<FieldValue>,
    },
    CompletedOccurrence {
        date: Date,
    },
    Comment {
        text: String,
        untrusted: bool,
    },
    Session {
        session: String,
        summary: String,
        files: u32,
        outcome: SessionOutcome,
    },
    GithubComment {
        author: String,
        body: String,
        url: String,
    },
    GithubEvent {
        event: GithubEventKind,
    },
    Answered {
        item_title: String,
        option_label: OptionLabel,
    },
    Linked {
        link_kind: LinkKind,
    },
    Moved {
        from_area: Option<SpaceId>,
        to_area: Option<SpaceId>,
    },
    Unlinked {
        link: ResourceId,
    },
    PickupRequested,
    Stopped,
}
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum SystemEvent {
    TaskCreated {
        task: ResourceId,
        area: Option<SpaceId>,
        origin: TaskOrigin,
    },
    TaskStateChanged {
        task: ResourceId,
        from: TaskState,
        to: TaskState,
        actor: ActivityActor,
    },
    TaskDue {
        task: ResourceId,
    },
    InboxCreated {
        item: InboxId,
        item_kind: InboxKind,
    },
    InboxAnswered {
        item: InboxId,
        option: String,
    },
    GithubUpdate {
        repo: String,
        reason: String,
        link: Option<ResourceId>,
    },
    AgentFinished {
        task: ResourceId,
        session: String,
    },
}
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum MakeTasksSource {
    Agent {
        task: ResourceId,
        session: String,
    },
    Result {
        item: InboxId,
        task: Option<ResourceId>,
    },
    Checklist {
        resource: ResourceId,
    },
}
impl MakeTasksSource {
    pub fn validate(&self) -> bool {
        match self {
            Self::Agent { session, .. } => {
                !session.is_empty()
                    && session.len() <= 128
                    && !session.chars().any(char::is_control)
            }
            Self::Result { item, .. } => item.validate(),
            Self::Checklist { .. } => true,
        }
    }
}
