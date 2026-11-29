pub(crate) mod dates;
mod fold;
mod grammar;
use crate::{
    ids::SpaceId,
    projects::ProjectId,
    tasks::{Date, Repeat, TaskAgent, TaskContext, TaskOwner, TaskPriority},
};
pub(crate) use fold::fold;
pub use grammar::parse;
pub const MAX_CAPTURE_BYTES: usize = 2000;
pub fn valid_input(s: &str) -> bool {
    s.len() <= MAX_CAPTURE_BYTES
        && !s.contains('\0')
        && !s.lines().next().unwrap_or("").trim().is_empty()
}
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, Default)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(deny_unknown_fields)]
pub struct CaptureContext {
    pub area: Option<SpaceId>,
    pub project: Option<ProjectId>,
    pub page: Option<TaskContext>,
    pub selection: Option<String>,
}
impl CaptureContext {
    pub fn validate(&self) -> bool {
        (self.project.is_none() || self.area.is_some())
            && self.page.as_ref().is_none_or(TaskContext::validate)
            && self
                .selection
                .as_deref()
                .is_none_or(|s| !s.contains('\0') && s.chars().take(4001).count() <= 4000)
    }
}
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, Copy)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum SpanKind {
    Area,
    Project,
    Owner,
    Priority,
    Date,
    Time,
    Repeat,
}
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, Copy)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(deny_unknown_fields)]
pub struct CaptureSpan {
    pub start_utf16: u16,
    pub end_utf16: u16,
    pub kind: SpanKind,
}
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum HomeCandidate {
    Area {
        id: SpaceId,
        label: String,
    },
    Project {
        id: ProjectId,
        area: SpaceId,
        label: String,
    },
}
impl HomeCandidate {
    fn area(&self) -> SpaceId {
        match self {
            Self::Area { id, .. } => *id,
            Self::Project { area, .. } => *area,
        }
    }
    fn label(&self) -> &str {
        match self {
            Self::Area { label, .. } | Self::Project { label, .. } => label,
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(deny_unknown_fields)]
pub struct Ambiguity {
    pub span: CaptureSpan,
    pub candidates: Vec<HomeCandidate>,
}
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum CaptureAgent {
    Selected(TaskAgent),
    NeedsAgent,
}
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(deny_unknown_fields)]
pub struct CaptureReading {
    pub title: String,
    pub notes: String,
    pub area: Option<SpaceId>,
    pub project: Option<ProjectId>,
    pub owner: TaskOwner,
    pub agent: Option<CaptureAgent>,
    pub priority: TaskPriority,
    pub date: Option<Date>,
    pub time: Option<String>,
    pub repeat: Option<Repeat>,
    pub spans: Vec<CaptureSpan>,
    pub ambiguities: Vec<Ambiguity>,
}
impl CaptureReading {
    pub fn state(&self) -> crate::tasks::TaskState {
        if self.area.is_some() {
            crate::tasks::TaskState::Ready
        } else {
            crate::tasks::TaskState::Inbox
        }
    }
}
#[derive(Default)]
pub struct CaptureCatalog {
    homes: Vec<(String, HomeCandidate)>,
    defaults: std::collections::BTreeMap<SpaceId, TaskAgent>,
    acp: Vec<String>,
}
impl CaptureCatalog {
    pub fn new(
        homes: Vec<HomeCandidate>,
        defaults: std::collections::BTreeMap<SpaceId, TaskAgent>,
        acp: Vec<String>,
    ) -> Self {
        Self {
            homes: homes
                .into_iter()
                .map(|home| (name_key(home.label()), home))
                .collect(),
            defaults,
            acp,
        }
    }
}
fn name_key(s: &str) -> String {
    fold(s)
        .split(|c: char| c.is_whitespace() || matches!(c, '-' | '_'))
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}
pub fn extract_items(markdown: &str) -> Vec<String> {
    let mut items = Vec::new();
    let mut fence: Option<(u8, usize)> = None;
    let mut content_columns = vec![];
    for raw in markdown.lines() {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        let mut column = 0;
        for b in raw.bytes() {
            match b {
                b' ' => column += 1,
                b'\t' => column += 4 - column % 4,
                _ => break,
            }
        }
        if fence.is_none() {
            while content_columns
                .last()
                .is_some_and(|indent| *indent > column)
            {
                content_columns.pop();
            }
            if column - content_columns.last().copied().unwrap_or(0) >= 4 {
                continue;
            }
        }
        let marker = line.as_bytes().first().copied();
        if let Some(b @ (b'`' | b'~')) = marker {
            let count = line.bytes().take_while(|c| *c == b).count();
            if count >= 3 {
                match fence {
                    None => fence = Some((b, count)),
                    Some((mark, len))
                        if mark == b && count >= len && line[count..].trim().is_empty() =>
                    {
                        fence = None
                    }
                    _ => {}
                }
                continue;
            }
        }
        if fence.is_some() {
            continue;
        }
        let content = line
            .strip_prefix("- ")
            .or_else(|| line.strip_prefix("* "))
            .or_else(|| {
                let (prefix, text) = line.split_once(". ")?;
                (!prefix.is_empty() && prefix.bytes().all(|b| b.is_ascii_digit())).then_some(text)
            });
        let Some(content) = content else { continue };
        content_columns.push(column + line.len() - content.len());
        let content = content.trim();
        let content = content.strip_prefix("[ ] ").unwrap_or(content).trim();
        if content == "[ ]" {
            continue;
        }
        let text: String = content.chars().take(200).collect();
        if !text.is_empty() && !text.contains('\0') && !items.contains(&text) {
            items.push(text);
            if items.len() == 20 {
                break;
            }
        }
    }
    items
}

impl CaptureReading {
    pub fn into_draft(
        self,
        context: &CaptureContext,
    ) -> Result<crate::resources::ResourceDraft, crate::tasks::TaskRefusal> {
        use crate::{
            resources::{ResourceContent, ResourceDraft},
            tasks::{TaskDetails, TaskOrigin, TaskRefusal},
        };
        if !self.ambiguities.is_empty() || !context.validate() {
            return Err(TaskRefusal::Invalid);
        }
        let status = self.state();
        let agent = match self.agent {
            Some(CaptureAgent::Selected(a)) => Some(a),
            Some(CaptureAgent::NeedsAgent) => return Err(TaskRefusal::NeedsAgent),
            None => None,
        };
        let draft = ResourceDraft {
            title: self.title,
            pinned: false,
            related: vec![],
            content: ResourceContent::Task {
                details: TaskDetails {
                    priority: self.priority,
                    ..Default::default()
                },
                description: self.notes,
                completed: false,
                due_date: self.date.map(String::from),
                due_time: self.time,
                status,
                owner: self.owner,
                origin: TaskOrigin::Capture,
                area: self.area,
                project: self.project,
                agent,
                next_action: None,
                repeat: self.repeat,
                reminders: vec![],
                context: context.page.clone(),
                sort_key: None,
                work: None,
            },
        };
        draft
            .validate()
            .then_some(draft)
            .ok_or(TaskRefusal::Invalid)
    }
}

#[cfg(test)]
mod tests;
