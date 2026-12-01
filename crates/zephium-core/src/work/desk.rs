//! A desk's durable searches, pages and pictures. Host-only: these records
//! carry addresses, so they are never decoded from IPC or sent to the frame.
use super::environment::{
    valid_work_coordinates, WorkEnvironmentSummary, MAX_ENVIRONMENT_ELEMENTS,
};
use super::*;
use crate::home::{PageRow, SearchId, SearchKind};
use crate::ids::{ItemId, ProfileId, ResourceId, SpaceId};
use crate::search::SearchEngine;
use sha2::{Digest, Sha256};

pub const MAX_DESKS_PER_PROFILE: usize = 2048;
pub const MAX_DESK_SEARCHES: usize = 32;
pub const MAX_DESK_AGENTS: usize = 32;
pub const MAX_DESK_AGENT_CONTEXT: usize = 16;
pub const MAX_DESK_AGENT_TEXT: usize = 2_000;
pub const MAX_DESK_AGENT_THREAD: usize = 16;
pub const MAX_DESK_AGENT_COMMANDS: usize = 8_192;
pub const MAX_DESK_AGENT_CONTEXT_BYTES: usize = 4_096;
pub const MAX_DESK_AGENT_ASK_FACTS: usize = 6;
pub const MAX_DESK_AGENT_FACT_CHARS: usize = 240;

pub fn desk_display(raw: &str, limit: usize, secret: impl Fn(&str) -> bool) -> String {
    display_text(raw, limit, false, secret)
}

pub fn desk_display_media(
    url: &str,
    limit: usize,
    secret: impl Fn(&str) -> bool,
) -> Option<String> {
    let display = display_text(url, limit, true, secret);
    (!display.is_empty() && display == url).then_some(display)
}

fn display_text(raw: &str, limit: usize, media: bool, secret: impl Fn(&str) -> bool) -> String {
    if secret(raw) {
        return String::new();
    }
    let clean: String = raw
        .chars()
        .filter_map(|character| match character {
            '<' => Some('‹'),
            '>' => Some('›'),
            '&' => Some('＆'),
            '\u{00ad}'
            | '\u{034f}'
            | '\u{061c}'
            | '\u{115f}'..='\u{1160}'
            | '\u{17b4}'..='\u{17b5}'
            | '\u{180b}'..='\u{180f}'
            | '\u{200b}'..='\u{200f}'
            | '\u{202a}'..='\u{202e}'
            | '\u{2060}'..='\u{206f}'
            | '\u{3164}'
            | '\u{fe00}'..='\u{fe0f}'
            | '\u{feff}'
            | '\u{ffa0}'
            | '\u{fff0}'..='\u{fff8}'
            | '\u{1bca0}'..='\u{1bca3}'
            | '\u{1d173}'..='\u{1d17a}'
            | '\u{e0000}'..='\u{e0fff}' => None,
            character if character.is_control() => None,
            character => Some(character),
        })
        .collect();
    let mut final_text = String::new();
    for word in clean
        .split_whitespace()
        .filter(|word| media || !word.contains("://"))
    {
        if !final_text.is_empty() {
            final_text.push(' ');
        }
        final_text.push_str(word);
    }
    if secret(&final_text) {
        return String::new();
    }
    if let Some((index, _)) = final_text.char_indices().nth(limit) {
        final_text.truncate(index);
    }
    if secret(&final_text) {
        String::new()
    } else {
        final_text
    }
}

pub fn desk_exact_preview(text: &str, limit: usize) -> bool {
    desk_display(text, limit, |_| false) == text
}

pub struct DeskLocalApprovalPreview<'a> {
    pub exact: Option<&'a str>,
    pub facts: Vec<(&'static str, &'a str)>,
}

pub fn desk_local_approval_preview(
    kind: &runtime::WorkStepKindV1,
    safe: impl Fn(&str) -> bool,
) -> Option<DeskLocalApprovalPreview<'_>> {
    use runtime::WorkStepKindV1 as Kind;
    let (exact, facts) = match kind {
        Kind::WriteFile { path, content, .. } => {
            (Some(content.as_str()), vec![("File", path.as_str())])
        }
        Kind::EditFile {
            path,
            old,
            new,
            replacements,
            ..
        } if replacements.is_empty() => (
            Some(new.as_str()),
            vec![("File", path.as_str()), ("Replace", old.as_str())],
        ),
        _ => return None,
    };
    (exact.is_none_or(|text| desk_exact_preview(text, MAX_DESK_AGENT_TEXT) && safe(text))
        && facts
            .iter()
            .all(|(_, text)| desk_exact_preview(text, MAX_DESK_AGENT_FACT_CHARS) && safe(text)))
    .then_some(DeskLocalApprovalPreview { exact, facts })
}

pub enum DeskDecision<'a> {
    Ask {
        subject: &'a str,
        choices: &'a [String],
    },
    Operation(DeskLocalApprovalPreview<'a>),
    Elsewhere,
}

pub fn desk_decision(
    step: &runtime::WorkStepFact,
    secret: impl Fn(&str) -> bool,
) -> Option<DeskDecision<'_>> {
    use runtime::{WorkAskPurposeV1 as Purpose, WorkStepKindV1 as Kind};
    let exact = |text: &str, limit| desk_display(text, limit, &secret) == text;
    Some(match &step.kind {
        Kind::Ask {
            prompt,
            options,
            purpose,
            ..
        } => match purpose {
            None | Some(Purpose::Question)
                if !prompt.is_empty()
                    && exact(prompt, MAX_DESK_AGENT_TEXT)
                    && !options.is_empty()
                    && options.len() <= runtime::MAX_WORK_ASK_OPTIONS
                    && options.iter().enumerate().all(|(index, option)| {
                        !option.is_empty()
                            && option.is_ascii()
                            && exact(option, MAX_DESK_AGENT_FACT_CHARS)
                            && !options[..index].contains(option)
                    }) =>
            {
                DeskDecision::Ask {
                    subject: prompt,
                    choices: options,
                }
            }
            None
            | Some(
                Purpose::Question
                | Purpose::Entry
                | Purpose::Screenshot
                | Purpose::Budget
                | Purpose::Context
                | Purpose::Connection
                | Purpose::Confirm
                | Purpose::Folder
                | Purpose::Address,
            ) => DeskDecision::Elsewhere,
        },
        Kind::WriteFile { .. } | Kind::EditFile { .. } => {
            let path = step
                .local
                .as_ref()
                .and_then(|local| local.approval_path.as_deref());
            match (
                path,
                desk_local_approval_preview(&step.kind, |text| !secret(text)),
            ) {
                (Some(path), Some(mut preview)) if exact(path, MAX_DESK_AGENT_FACT_CHARS) => {
                    if preview
                        .facts
                        .first()
                        .is_some_and(|(_, requested)| path != *requested)
                    {
                        preview.facts.insert(0, ("Resolved file", path));
                    }
                    if preview.facts.len() <= MAX_DESK_AGENT_ASK_FACTS {
                        DeskDecision::Operation(preview)
                    } else {
                        DeskDecision::Elsewhere
                    }
                }
                _ => DeskDecision::Elsewhere,
            }
        }
        Kind::Confirm { .. } | Kind::MoveFile { .. } | Kind::DeleteFile { .. } => {
            DeskDecision::Elsewhere
        }
        Kind::RunCommand { .. }
            if step
                .local
                .as_ref()
                .and_then(|local| local.policy.as_ref())
                .is_some_and(|policy| {
                    policy.scope != runtime::WorkCommandApprovalScopeV1::None
                }) =>
        {
            DeskDecision::Elsewhere
        }
        _ => return None,
    })
}

pub fn desk_ask_subject(step: &runtime::WorkStepFact) -> &'static str {
    use runtime::{WorkAskPurposeV1 as Purpose, WorkStepKindV1 as Kind};
    match &step.kind {
        Kind::Ask { purpose, .. } => match purpose {
            Some(Purpose::Entry) => "Use a signed-in site",
            Some(Purpose::Screenshot) => "Take a screenshot",
            Some(Purpose::Budget) => "Continue after a budget limit",
            Some(Purpose::Context) => "Read personal context",
            Some(Purpose::Connection) => "Use a connected service",
            Some(Purpose::Folder) => "Choose a folder",
            Some(Purpose::Address) => "Open a page",
            Some(Purpose::Confirm) => "Confirm an action",
            None | Some(Purpose::Question) => "Answer a question",
        },
        Kind::WriteFile { .. }
            if step
                .local
                .as_ref()
                .is_some_and(|local| local.before_digest.is_some()) =>
        {
            "Replace a file"
        }
        Kind::WriteFile { .. } => "Create a file",
        Kind::EditFile { .. } => "Edit a file",
        Kind::MoveFile { .. } => "Move a file",
        Kind::DeleteFile { .. } => "Move a file to Trash",
        Kind::RunCommand { .. } => "Run a command",
        Kind::Confirm { .. }
            if step
                .local
                .as_ref()
                .is_some_and(|local| local.preview_incomplete) =>
        {
            "Review the full site action"
        }
        Kind::Confirm { .. } => "Confirm an action",
        _ => "Your decision is needed",
    }
}

pub fn validate_desk_agent_text(text: &str) -> Result<(), WorkError> {
    validate_text(text, MAX_DESK_AGENT_TEXT * 4)?;
    if text.trim().is_empty() || text.chars().count() > MAX_DESK_AGENT_TEXT
        || text.chars().any(|c| matches!(c, '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
    {
        return Err(WorkError::Invalid);
    }
    Ok(())
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeskAgentCreate {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_moment: Option<String>,
    pub command: WorkCommandId,
    pub text: String,
    pub context: Vec<DeskContextItem>,
    pub about: Option<WorkId>,
}

#[derive(Clone)]
pub enum DeskAgentReplayInput {
    Ask(DeskAgentCreate),
    Again,
    Continue(WorkId),
    Stop(WorkId),
    Answer {
        work: WorkId,
        step: WorkStepId,
        choice: Option<bool>,
        option: Option<u8>,
    },
}

#[derive(Clone, Copy)]
pub enum DeskAgentReceipt {
    Start { work: WorkId, started: bool },
    Applied,
}

pub fn desk_kept_artifact<'a>(
    run: &'a runtime::WorkExecutionFact,
    artifact: &'a super::artifact::WorkArtifactV1,
) -> Option<&'a super::artifact::WorkArtifactDataV1> {
    let edit = run
        .user_artifacts
        .iter()
        .find(|edit| edit.artifact == artifact.id);
    if edit.is_some_and(|edit| edit.decision == Some(runtime::WorkArtifactDecision::Rejected)) {
        return None;
    }
    Some(
        edit.and_then(|edit| edit.edited_data.as_ref())
            .unwrap_or(&artifact.data),
    )
}

#[derive(Clone)]
pub struct DeskAgentSelection {
    pub desk: WorkEnvironmentId,
    pub space: SpaceId,
    pub items: Vec<DeskContextItem>,
}

#[derive(Clone)]
pub struct DeskAgentRecord {
    pub work: Box<runtime::WorkRuntimeProjection>,
    pub root: Option<WorkId>,
    pub about: Option<WorkId>,
    pub context: Vec<DeskContextItem>,
    pub at: u64,
    pub pending_start: bool,
    pub expired_waits: Vec<WorkStepId>,
}

pub fn desk_budget_step_can_repeat(kind: &runtime::WorkStepKindV1) -> bool {
    use runtime::{WorkAskPurposeV1 as Purpose, WorkStepKindV1 as Kind};
    matches!(
        kind,
        Kind::Turn
            | Kind::Publish
            | Kind::Ask {
                purpose: None | Some(Purpose::Question | Purpose::Budget),
                ..
            }
            | Kind::Steer { .. }
            | Kind::Search { .. }
            | Kind::Discover { .. }
            | Kind::Read { goal: None, .. }
            | Kind::List { .. }
            | Kind::ReadFile { .. }
            | Kind::SearchFiles { .. }
            | Kind::Finish { .. }
    )
}

pub enum DeskRequestState<'a> {
    NotStarted,
    Starting,
    Active(&'a runtime::WorkExecutionFact),
    Settled(&'a runtime::WorkExecutionFact),
    Interrupted,
    Unknown {
        step: Option<&'a runtime::WorkStepFact>,
        active: bool,
    },
}

impl DeskAgentRecord {
    pub fn state(&self) -> DeskRequestState<'_> {
        use runtime::{WorkAttemptStatus, WorkExecutionStatus, WorkStepStatus};
        let interrupted = |run: &runtime::WorkExecutionFact| {
            self.work.interrupted.contains(&run.id)
                || run.status == WorkExecutionStatus::Interrupted
        };
        let active = self
            .work
            .executions
            .iter()
            .rev()
            .find(|run| !run.status.terminal() && !interrupted(run));
        for run in self.work.executions.iter().rev() {
            if let Some(step) = run.steps.iter().rev().find(|step| {
                step.status == WorkStepStatus::OutcomeUnknown
                    || (interrupted(run)
                        && step.interruption_status() == WorkStepStatus::OutcomeUnknown)
            }) {
                return DeskRequestState::Unknown {
                    step: Some(step),
                    active: active.is_some(),
                };
            }
            if run.attempts.iter().any(|attempt| {
                attempt.status == WorkAttemptStatus::OutcomeUnknown
                    || (interrupted(run) && attempt.status == WorkAttemptStatus::Running)
            }) {
                return DeskRequestState::Unknown {
                    step: None,
                    active: active.is_some(),
                };
            }
        }
        if let Some(run) = active {
            return DeskRequestState::Active(run);
        }
        if self.pending_start {
            return DeskRequestState::Starting;
        }
        match self.work.executions.last() {
            Some(run) if interrupted(run) => DeskRequestState::Interrupted,
            Some(run) => DeskRequestState::Settled(run),
            None => DeskRequestState::NotStarted,
        }
    }
}

#[derive(Clone)]
pub struct DeskAgentRecords {
    pub name: String,
    pub records: Vec<DeskAgentRecord>,
    pub omitted: u16,
    pub unreadable: u16,
}

#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum DeskContextItem {
    Element {
        element: WorkElementId,
    },
    Search {
        #[serde(with = "search_hex")]
        #[cfg_attr(feature = "ipc-types", specta(type = String))]
        search: SearchId,
    },
    Page {
        page: DeskPageId,
    },
    Artifact {
        work: WorkId,
        execution: WorkExecutionId,
        artifact: WorkArtifactId,
    },
}

pub fn validate_desk_agent_context(items: &[DeskContextItem]) -> Result<(), WorkError> {
    if items.len() > MAX_DESK_AGENT_CONTEXT {
        return Err(WorkError::Invalid);
    }
    Ok(())
}
pub const MAX_DESK_PAGES: usize = 256;
pub const MAX_DESK_TAB_PAGES: usize = crate::session::MAX_SESSION_ITEMS;
pub const MAX_DESK_SEARCH_TEXT_BYTES: usize = crate::home::MAX_SEARCH_TEXT_BYTES;
pub const MAX_DESK_SEARCH_BODY_BYTES: usize = 64 * 1024;
pub const MAX_DESK_PAGE_URL_BYTES: usize = 8 * 1024;
pub const MAX_DESK_PAGE_TITLE_BYTES: usize = crate::home::MAX_PAGE_TITLE_BYTES;
pub const MAX_DESK_PAGE_HOST_BYTES: usize = crate::home::MAX_PAGE_HOST_BYTES;
pub const MAX_DESK_ROW_ENTRY_BYTES: usize = 64;
pub const DESK_ASSET_DIGEST_BYTES: usize = 32;
/// Searches and pages of every desk in a profile, apart from Work's budget.
pub const MAX_DESK_PAYLOAD_BYTES: usize = 64 * 1024 * 1024;
pub const MAX_DESK_PICTURE_BYTES: usize = 1024 * 1024;
pub const MAX_DESK_PICTURE_DIMENSION: u32 = 8192;
pub const MAX_DESK_PICTURES: usize = 512;
pub const MAX_PROFILE_PICTURES: usize = 8192;
pub const MAX_PROFILE_PICTURE_BYTES: u64 = 256 * 1024 * 1024;
/// A desk not opened for this long keeps its structure and loses its pictures.
pub const DESK_PICTURE_RETENTION_MS: u64 = 30 * 24 * 60 * 60 * 1000;
pub const MAX_DESK_FIND_QUERY_BYTES: usize = 256;
pub const MAX_DESK_FIND_RESULTS: usize = 32;
pub const MAX_DESK_FIND_TERMS: usize = 8;
/// Desks one erasure call removes; a caller repeats while `more` is set.
pub const MAX_DESKS_PER_ERASURE: usize = 64;
/// Desks in front that a startup tidy must leave alone.
pub const MAX_DESKS_KEPT: usize = 64;
const MAX_MILLIS: u64 = i64::MAX as u64;

fn bounded(text: &str, max: usize) -> Result<(), WorkError> {
    if text.len() > max {
        return Err(WorkError::Capacity);
    }
    if text.chars().any(char::is_control) {
        return Err(WorkError::Invalid);
    }
    Ok(())
}

fn required(text: &str, max: usize) -> Result<(), WorkError> {
    bounded(text, max)?;
    if text.trim().is_empty() {
        return Err(WorkError::Invalid);
    }
    Ok(())
}

fn millis(value: u64) -> Result<(), WorkError> {
    if value > MAX_MILLIS {
        return Err(WorkError::Invalid);
    }
    Ok(())
}

/// The sixteen-digit lowercase hexadecimal wire form of a search identity.
pub mod search_hex {
    use crate::home::SearchId;
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(id: &SearchId, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&id.to_string())
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<SearchId, D::Error> {
        let value = String::deserialize(deserializer)?;
        SearchId::parse(&value).ok_or_else(|| serde::de::Error::custom("invalid search id"))
    }
}

/// The map of one search exactly as the desktop folds it. Opaque here: the
/// store checks its size and that it is a JSON object carrying its own `v`.
#[derive(Clone, PartialEq, Eq)]
pub struct DeskSearchBody(String);
impl DeskSearchBody {
    pub fn failed() -> Self {
        Self(r#"{"v":1,"failed":true}"#.into())
    }

    pub fn new(body: String) -> Result<Self, WorkError> {
        if body.is_empty() {
            return Err(WorkError::Invalid);
        }
        if body.len() > MAX_DESK_SEARCH_BODY_BYTES {
            return Err(WorkError::Capacity);
        }
        #[derive(Deserialize)]
        struct Version {
            #[serde(rename = "v")]
            _version: std::num::NonZeroU32,
        }
        serde_json::from_str::<Version>(&body).map_err(|_| WorkError::Invalid)?;
        if !body.trim_start().starts_with('{') {
            return Err(WorkError::Invalid);
        }
        Ok(Self(body))
    }
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct DeskSearch {
    pub id: SearchId,
    pub text: String,
    pub kind: SearchKind,
    pub engine: SearchEngine,
    pub asked_ms: u64,
    pub body: DeskSearchBody,
}
impl DeskSearch {
    pub fn validate(&self) -> Result<(), WorkError> {
        required(&self.text, MAX_DESK_SEARCH_TEXT_BYTES)?;
        millis(self.asked_ms)
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct DeskPage {
    pub pinned: bool,
    pub scroll: i32,
    pub id: DeskPageId,
    pub search: Option<SearchId>,
    pub parent: Option<DeskPageId>,
    pub agent: Option<(WorkId, WorkStepId)>,
    pub row: Option<PageRow>,
    /// The tab showing it, while one does.
    pub tab: Option<ItemId>,
    pub url: String,
    pub title: String,
    pub host: String,
    pub opened_ms: u64,
    pub closed_ms: Option<u64>,
}
impl DeskPage {
    pub fn map_destination(&self) -> bool {
        self.search.is_some() && (self.row.is_some() || self.parent.is_some())
    }
    pub fn validate(&self) -> Result<(), WorkError> {
        if self.url.is_empty() {
            return Err(WorkError::Invalid);
        }
        bounded(&self.url, MAX_DESK_PAGE_URL_BYTES)?;
        if self.url.chars().any(char::is_whitespace) || url::Url::parse(&self.url).is_err() {
            return Err(WorkError::Invalid);
        }
        bounded(&self.title, MAX_DESK_PAGE_TITLE_BYTES)?;
        bounded(&self.host, MAX_DESK_PAGE_HOST_BYTES)?;
        if let Some(row) = &self.row {
            validate_row(row)?;
            if self.search.is_none() {
                return Err(WorkError::Invalid);
            }
        }
        if self.parent == Some(self.id) {
            return Err(WorkError::Invalid);
        }
        millis(self.opened_ms)?;
        if let Some(closed) = self.closed_ms {
            millis(closed)?;
            if closed < self.opened_ms {
                return Err(WorkError::Invalid);
            }
        }
        Ok(())
    }
}

fn validate_row(row: &PageRow) -> Result<(), WorkError> {
    required(&row.entry, MAX_DESK_ROW_ENTRY_BYTES)
}

/// What on a desk a picture shows; one picture per node.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum DeskPictureNode {
    Results {
        #[serde(with = "search_hex")]
        search: SearchId,
    },
    Row {
        #[serde(with = "search_hex")]
        search: SearchId,
        slot: u8,
        entry: String,
    },
    Page {
        page: DeskPageId,
    },
    Asset {
        element: WorkElementId,
        digest: [u8; DESK_ASSET_DIGEST_BYTES],
    },
    Frame {
        attempt: WorkAttemptId,
        step: WorkStepId,
    },
}
impl DeskPictureNode {
    pub fn asset_digest(bytes: &[u8]) -> [u8; DESK_ASSET_DIGEST_BYTES] {
        Sha256::digest(bytes).into()
    }
    pub fn validate(&self) -> Result<(), WorkError> {
        match self {
            Self::Row { entry, .. } => required(entry, MAX_DESK_ROW_ENTRY_BYTES),
            _ => Ok(()),
        }
    }
    /// The canonical text a stored row keeps for this node.
    pub fn key(&self) -> Result<String, WorkError> {
        serde_json::to_string(self).map_err(|_| WorkError::Invalid)
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct DeskPictureKey {
    pub environment: WorkEnvironmentId,
    pub node: DeskPictureNode,
}

/// A picture's file stem: 32 lowercase hexadecimal digits derived from its
/// node, so a name never carries page text and is the same on every write.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct DeskPictureName(String);
impl DeskPictureName {
    pub const LEN: usize = 32;
    pub fn of(node: &DeskPictureNode) -> Result<Self, WorkError> {
        let digest = Sha256::digest(node.key()?.as_bytes());
        Ok(Self(
            digest[..Self::LEN / 2]
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect(),
        ))
    }
    pub fn parse(value: &str) -> Option<Self> {
        (value.len() == Self::LEN
            && value
                .bytes()
                .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')))
        .then(|| Self(value.to_owned()))
    }
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeskPictureMime {
    Jpeg,
    Png,
}
impl DeskPictureMime {
    pub fn sniff(bytes: &[u8]) -> Option<Self> {
        if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
            Some(Self::Png)
        } else if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
            Some(Self::Jpeg)
        } else {
            None
        }
    }
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Jpeg => "image/jpeg",
            Self::Png => "image/png",
        }
    }
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "image/jpeg" => Some(Self::Jpeg),
            "image/png" => Some(Self::Png),
            _ => None,
        }
    }
    pub fn extension(self) -> &'static str {
        match self {
            Self::Jpeg => "jpg",
            Self::Png => "png",
        }
    }
}

/// Picture bytes for the native media route, never an IPC projection.
#[derive(Clone, PartialEq, Eq)]
pub struct DeskPictureBytes(pub Vec<u8>);

#[derive(Clone, PartialEq, Eq)]
pub struct DeskPictureEntry {
    pub node: DeskPictureNode,
    pub name: DeskPictureName,
    pub mime: DeskPictureMime,
    pub bytes: u32,
    pub seen_ms: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TabDesk {
    pub profile: ProfileId,
    pub space: SpaceId,
    pub desk: WorkEnvironmentId,
    pub page: DeskPageId,
}

pub const MAX_DESK_THING_TITLE_BYTES: usize = 1024;
pub const MAX_DESK_PLACEMENT_CHANGES: usize = 64;
pub const MAX_DESK_NON_REQUEST_ELEMENTS: usize = MAX_ENVIRONMENT_ELEMENTS - MAX_DESK_AGENTS;

#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(untagged, deny_unknown_fields)]
pub enum DeskThingRef {
    Session {
        session: String,
    },
    Search {
        #[serde(with = "search_hex")]
        #[cfg_attr(feature = "ipc-types", specta(type = String))]
        search: SearchId,
    },
    Request {
        request: WorkId,
    },
    Page {
        page: DeskPageId,
    },
    Element {
        element: WorkElementId,
    },
}

#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeskThingKind {
    Note,
    Checklist,
    Table,
    Calendar,
}

#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeskPoint {
    pub x: i32,
    pub y: i32,
}

#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeskPlacementChange {
    pub thing: DeskThingRef,
    pub x: i32,
    pub y: i32,
}

pub fn validate_desk_placement_count(count: usize) -> Result<(), WorkError> {
    if count > MAX_DESK_PLACEMENT_CHANGES {
        return Err(WorkError::Capacity);
    }
    if count == 0 {
        return Err(WorkError::Invalid);
    }
    Ok(())
}

#[derive(Clone, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum DeskViewChange {
    Place { changes: Vec<DeskPlacementChange> },
    Tidy { things: Vec<DeskThingRef> },
}

impl DeskViewChange {
    pub fn validate(&self) -> Result<(), WorkError> {
        match self {
            Self::Place { changes } => {
                validate_desk_placement_count(changes.len())?;
                if changes
                    .iter()
                    .any(|change| !valid_work_coordinates(change.x, change.y))
                {
                    return Err(WorkError::Invalid);
                }
                Ok(())
            }
            Self::Tidy { things } => validate_desk_placement_count(things.len()),
        }
    }
}

#[derive(Clone, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum DeskAttachmentEdit {
    Add {
        resource_kind: DeskThingKind,
        resource: ResourceId,
        // Unpositioned adds must keep their existing command receipt digest.
        #[serde(skip_serializing_if = "Option::is_none")]
        at: Option<DeskPoint>,
    },
    Remove {
        element: WorkElementId,
    },
}

#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[derive(Clone, Debug, Serialize)]
pub struct DeskSearchPlacement {
    #[serde(with = "search_hex")]
    #[cfg_attr(feature = "ipc-types", specta(type = String))]
    pub search: SearchId,
    pub placement: Option<DeskPoint>,
}

#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[derive(Clone, Debug, Serialize)]
pub struct DeskPagePlacement {
    pub page: DeskPageId,
    pub placement: Option<DeskPoint>,
}

#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[derive(Clone, Debug, Serialize)]
pub struct DeskSessionPlacement {
    pub session: String,
    pub placement: Option<DeskPoint>,
}

#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[derive(Clone, Debug, Serialize)]
pub struct DeskRequestPlacement {
    pub request: WorkId,
    pub placement: Option<DeskPoint>,
}

#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[derive(Clone, Debug, Serialize)]
pub struct DeskThing {
    pub element: WorkElementId,
    pub kind: DeskThingKind,
    pub resource: ResourceId,
    pub title: String,
    pub placement: Option<DeskPoint>,
}

#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[derive(Clone, Debug, Serialize)]
pub struct DeskCanvas {
    pub sessions: Vec<DeskSessionPlacement>,
    pub id: WorkEnvironmentId,
    pub view_revision: WorkRevision,
    pub searches: Vec<DeskSearchPlacement>,
    pub pages: Vec<DeskPagePlacement>,
    pub requests: Vec<DeskRequestPlacement>,
    pub things: Vec<DeskThing>,
}

/// Host-only desk operations. Never decoded from IPC or model output: the
/// application actor admits each one for the profile and Space it owns.
#[derive(Clone)]
pub enum DeskCall {
    RecordContact {
        moment: String,
        contact: threads::MomentContact,
    },
    MapScroll {
        binding: TabDesk,
        tab: ItemId,
        url: String,
        scroll: i32,
    },
    MapFrame {
        binding: TabDesk,
        tab: ItemId,
        url: String,
        bytes: Vec<u8>,
        scroll: Option<i32>,
    },
    Threads {
        desk: WorkEnvironmentId,
        action: threads::ThreadAction,
    },
    SearchFrom {
        environment: WorkEnvironmentId,
        search: DeskSearch,
        source: String,
    },
    HeldList {
        after: Option<i64>,
        limit: u16,
    },
    HeldDelete {
        key: i64,
        expected: WorkRevision,
    },
    HeldMove {
        key: i64,
        expected: WorkRevision,
        space: SpaceId,
    },
    /// Every search and page of one desk, with their addresses.
    Read {
        id: WorkEnvironmentId,
    },
    AgentCreate {
        environment: WorkEnvironmentId,
        space: SpaceId,
        input: DeskAgentCreate,
    },
    AgentReplay {
        environment: WorkEnvironmentId,
        space: SpaceId,
        command: WorkCommandId,
        input: DeskAgentReplayInput,
    },
    AgentAgain {
        environment: WorkEnvironmentId,
        space: SpaceId,
        input: DeskAgentCreate,
        expected: WorkRevision,
        orphaned: Vec<WorkExecutionId>,
        may_create: bool,
    },
    AgentContinue {
        environment: WorkEnvironmentId,
        space: SpaceId,
        work: WorkId,
        command: WorkCommandId,
        expected: WorkRevision,
        orphaned: Vec<WorkExecutionId>,
        may_create: bool,
    },
    AgentCancelStart {
        environment: WorkEnvironmentId,
        space: SpaceId,
        work: WorkId,
        command: WorkCommandId,
    },
    AgentRuntime {
        environment: WorkEnvironmentId,
        space: SpaceId,
        work: WorkId,
        command: WorkCommandId,
        expected: WorkRevision,
        intent: runtime::WorkRuntimeIntent,
    },
    AgentForget {
        environment: WorkEnvironmentId,
        space: SpaceId,
        work: WorkId,
        expected: WorkRevision,
        orphaned: Vec<WorkExecutionId>,
    },
    AgentRead {
        environment: WorkEnvironmentId,
        space: SpaceId,
        work: Option<WorkId>,
    },
    AgentArtifact {
        environment: WorkEnvironmentId,
        space: SpaceId,
        work: WorkId,
        execution: WorkExecutionId,
        artifact: WorkArtifactId,
    },
    AgentContext {
        environment: WorkEnvironmentId,
        space: SpaceId,
        items: Vec<DeskContextItem>,
    },
    /// Rebuilds the durable page bindings of restored tabs.
    TabPages {
        live: Vec<ItemId>,
        limit: usize,
    },
    ReconcileTabClaims {
        agreements: Vec<(ItemId, TabDesk)>,
    },
    /// Reads the tree and its picture roster without computing a deletion token.
    Contents {
        id: WorkEnvironmentId,
    },
    ContentsWithSummary {
        id: WorkEnvironmentId,
    },
    Canvas {
        id: WorkEnvironmentId,
        space: SpaceId,
    },
    CanvasView {
        id: WorkEnvironmentId,
        space: SpaceId,
        expected: WorkRevision,
        edit: DeskViewChange,
    },
    CanvasAttachment {
        id: WorkEnvironmentId,
        space: SpaceId,
        command: WorkCommandId,
        edit: DeskAttachmentEdit,
        note: Result<bool, WorkError>,
    },
    SearchSave {
        environment: WorkEnvironmentId,
        search: DeskSearch,
    },
    /// Adds or replaces one page; `tab: None` detaches it from its tab.
    PageSave {
        environment: WorkEnvironmentId,
        page: DeskPage,
    },
    PageBind {
        space: SpaceId,
        environment: WorkEnvironmentId,
        page: DeskPage,
        existing: bool,
    },
    PageDetach {
        environment: WorkEnvironmentId,
        page: DeskPageId,
        tab: ItemId,
        closed_ms: u64,
    },
    /// The tab closed: the node stays with its address, title and picture.
    PageClose {
        environment: WorkEnvironmentId,
        page: DeskPageId,
        closed_ms: u64,
    },
    PicturePut {
        key: DeskPictureKey,
        mime: DeskPictureMime,
        bytes: Vec<u8>,
    },
    TabPicturePut {
        binding: TabDesk,
        tab: ItemId,
        key: DeskPictureKey,
        mime: DeskPictureMime,
        bytes: Vec<u8>,
    },
    PictureRead {
        environment: WorkEnvironmentId,
        name: DeskPictureName,
    },
    PictureList {
        environment: WorkEnvironmentId,
    },
    /// Removes the desk, its pictures, and what only it referenced: its
    /// objectives with their runs and the pictures fetched for it.
    Delete {
        id: WorkEnvironmentId,
        space: SpaceId,
        expected: WorkRevision,
    },
    /// The Space is gone: removes its desks the same way, a batch at a time.
    DeleteSpace {
        space: SpaceId,
    },
    /// Startup only, after a session restore that fully succeeded: removes
    /// desks whose Space the restored session no longer has.
    ForgetMissingSpaces,
    /// The person left this desk; it goes if nothing was ever done on it.
    Leave {
        id: WorkEnvironmentId,
    },
    /// Startup: removes every untouched desk except the ones in front.
    RemoveUntouched {
        keep: Vec<WorkEnvironmentId>,
    },
    Find {
        space: SpaceId,
        query: String,
        limit: u16,
    },
    /// The desk that holds this objective, most recently opened first.
    OwnerOf {
        objective: WorkId,
    },
    AgentOwnerOf {
        objective: WorkId,
    },
    /// Moves agent frames from the old per-profile folder under their desks.
    ImportFrames,
    /// Moves threads, moments or cards to another desk in one transaction.
    Move {
        command: WorkCommandId,
        space: SpaceId,
        from: WorkEnvironmentId,
        to: DeskDestination,
        items: Vec<DeskMoveItem>,
    },
    /// Everything on `from` lands on `into`; `from` is archived, never erased.
    Merge {
        command: WorkCommandId,
        space: SpaceId,
        from: WorkEnvironmentId,
        into: WorkEnvironmentId,
    },
    /// Sets an idle desk aside; opening it again restores it.
    Archive {
        command: WorkCommandId,
        space: SpaceId,
        id: WorkEnvironmentId,
    },
}

pub const MAX_DESK_MOVE_ITEMS: usize = 64;

/// One thing a move takes: a whole thread, one of its moments, or a card.
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum DeskMoveItem {
    Thread { thread: ThreadId },
    Moment { moment: String },
    Element { element: WorkElementId },
}

#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum DeskDestination {
    Desk { id: WorkEnvironmentId },
    New { title: String },
}

pub fn validate_desk_move(
    from: WorkEnvironmentId,
    to: &DeskDestination,
    items: &[DeskMoveItem],
) -> Result<(), WorkError> {
    if items.is_empty() {
        return Err(WorkError::Invalid);
    }
    if items.len() > MAX_DESK_MOVE_ITEMS {
        return Err(WorkError::Capacity);
    }
    match to {
        DeskDestination::Desk { id } if *id == from => return Err(WorkError::Invalid),
        DeskDestination::New { title } => {
            super::environment::normalize_environment_title(title)?;
        }
        DeskDestination::Desk { .. } => {}
    }
    let mut seen = std::collections::BTreeSet::new();
    for item in items {
        if let DeskMoveItem::Moment { moment } = item {
            if !threads::valid_moment(moment) {
                return Err(WorkError::Invalid);
            }
        }
        if !seen.insert(item) {
            return Err(WorkError::Invalid);
        }
    }
    Ok(())
}

/// What a move did: where things went, and the live tabs whose pages went with them.
#[derive(Clone, Default)]
pub struct DeskMoved {
    pub to: Option<WorkEnvironmentId>,
    pub replayed: bool,
    pub tabs: Vec<(ItemId, DeskPageId)>,
    pub searches: Vec<SearchId>,
}
pub fn find_terms(query: &str) -> impl Iterator<Item = &str> {
    query
        .split(|c: char| !c.is_alphanumeric())
        .filter(|term| !term.is_empty())
}

pub fn validate_desk_find(query: &str, limit: u16) -> Result<(), WorkError> {
    bounded(query, MAX_DESK_FIND_QUERY_BYTES)?;
    if find_terms(query).nth(MAX_DESK_FIND_TERMS).is_some() {
        return Err(WorkError::Capacity);
    }
    validate_result_limit(limit, MAX_DESK_FIND_RESULTS)
}

pub fn validate_held_desk_limit(limit: u16) -> Result<(), WorkError> {
    validate_result_limit(limit, MAX_HELD_DESK_RESULTS)
}

fn validate_result_limit(limit: u16, maximum: usize) -> Result<(), WorkError> {
    if limit == 0 || usize::from(limit) > maximum {
        return Err(WorkError::Invalid);
    }
    Ok(())
}

impl DeskCall {
    pub fn validate(&self) -> Result<(), WorkError> {
        match self {
            Self::HeldList { limit, .. } => validate_held_desk_limit(*limit),
            Self::RecordContact { moment, contact }
                if !threads::valid_moment(moment) || !contact.valid() =>
            {
                Err(WorkError::Invalid)
            }
            Self::Threads { action, .. } => action.validate(),
            Self::SearchFrom { source, .. } if !super::threads::valid_moment(source) => {
                Err(WorkError::Invalid)
            }
            Self::SearchSave { search, .. } | Self::SearchFrom { search, .. } => search.validate(),
            Self::CanvasView { edit, .. } => edit.validate(),
            Self::CanvasAttachment {
                edit: DeskAttachmentEdit::Add { at: Some(at), .. },
                ..
            } if !valid_work_coordinates(at.x, at.y) => Err(WorkError::Invalid),
            Self::AgentContext { items, .. } => validate_desk_agent_context(items),
            Self::AgentAgain { orphaned, .. }
            | Self::AgentContinue { orphaned, .. }
            | Self::AgentForget { orphaned, .. }
                if orphaned.len() > runtime::MAX_WORK_EXECUTIONS =>
            {
                Err(WorkError::Capacity)
            }
            Self::AgentCreate { input, .. }
            | Self::AgentReplay {
                input: DeskAgentReplayInput::Ask(input),
                ..
            }
            | Self::AgentAgain { input, .. } => {
                if input
                    .source_moment
                    .as_deref()
                    .is_some_and(|id| !super::threads::valid_moment(id))
                {
                    return Err(WorkError::Invalid);
                }
                validate_desk_agent_text(&input.text)?;
                validate_desk_agent_context(&input.context)
            }
            Self::ReconcileTabClaims { agreements } if agreements.len() > MAX_DESK_TAB_PAGES => {
                Err(WorkError::Capacity)
            }
            Self::PageSave { page, .. } => page.validate(),
            Self::PageBind { page, .. } => {
                page.validate()?;
                if page.tab.is_none() || page.closed_ms.is_some() {
                    return Err(WorkError::Invalid);
                }
                Ok(())
            }
            Self::PageClose { closed_ms, .. } | Self::PageDetach { closed_ms, .. } => {
                millis(*closed_ms)
            }
            Self::TabPages { live, limit }
                if live.len() > MAX_DESK_TAB_PAGES || *limit > MAX_DESK_TAB_PAGES =>
            {
                Err(WorkError::Capacity)
            }
            Self::PicturePut { key, mime, bytes }
            | Self::TabPicturePut {
                key, mime, bytes, ..
            } => {
                if bytes.is_empty() {
                    return Err(WorkError::Invalid);
                }
                if bytes.len() > MAX_DESK_PICTURE_BYTES {
                    return Err(WorkError::Capacity);
                }
                if DeskPictureMime::sniff(bytes) != Some(*mime) {
                    return Err(WorkError::Invalid);
                }
                key.node.validate()
            }
            Self::Find { query, limit, .. } => validate_desk_find(query, *limit),
            Self::Move {
                from, to, items, ..
            } => validate_desk_move(*from, to, items),
            Self::Merge { from, into, .. } if from == into => Err(WorkError::Invalid),
            Self::RemoveUntouched { keep } if keep.len() > MAX_DESKS_KEPT => {
                Err(WorkError::Capacity)
            }
            _ => Ok(()),
        }
    }
}

pub const MAX_HELD_DESK_RESULTS: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HeldDeskReason {
    UnreadableIdentity,
    UnreadableBody,
    UnreadableView,
    UnreadableChildren,
    OwnershipConflict,
    MissingSpace,
}

#[derive(Clone)]
pub struct HeldDesk {
    pub key: i64,
    pub id: Option<WorkEnvironmentId>,
    pub space: Option<SpaceId>,
    pub title: Option<String>,
    pub reason: HeldDeskReason,
    pub confirmation: WorkRevision,
}

#[derive(Clone)]
pub struct DeskRecord {
    pub id: WorkEnvironmentId,
    pub space: SpaceId,
    /// The confirmation for the content and incarnation removed by Delete.
    pub revision: WorkRevision,
    pub searches: Vec<DeskSearch>,
    pub pages: Vec<DeskPage>,
    /// The 30-day rule removed this desk's pictures.
    pub pictures_dropped: bool,
    /// Stored rows that no longer validate; they are left as they are.
    pub unreadable: u16,
}

#[derive(Clone)]
pub struct DeskContents {
    pub id: WorkEnvironmentId,
    pub space: SpaceId,
    pub summary: Option<WorkEnvironmentSummary>,
    pub searches: Vec<DeskSearch>,
    pub pages: Vec<DeskPage>,
    pub pictures: Vec<DeskPictureEntry>,
    pub pictures_dropped: bool,
    pub held_pictures: u16,
    pub unreadable: u16,
}

#[derive(Clone, Debug)]
pub struct DeskTabPage {
    pub profile: crate::ids::ProfileId,
    pub desk: WorkEnvironmentId,
    pub space: SpaceId,
    pub page: DeskPage,
}

impl DeskTabPage {
    pub fn agreement(&self) -> TabDesk {
        TabDesk {
            profile: self.profile,
            space: self.space,
            desk: self.desk,
            page: self.page.id,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct DeskPageAdmission {
    pub desk: WorkEnvironmentId,
    pub parent: Option<DeskPageId>,
    pub search: Option<SearchId>,
}

#[derive(Clone, Default)]
pub struct DeskTabClaims {
    pub map_tabs: Vec<(ItemId, bool)>,
    pub names: Vec<(WorkEnvironmentId, String)>,
    pub agreements: Vec<(ItemId, TabDesk)>,
    pub listed: Vec<(SpaceId, WorkEnvironmentId)>,
}

#[derive(Clone, Default)]
pub struct DeskTabPages {
    pub pages: Vec<DeskTabPage>,
    pub truncated: bool,
    pub unreadable: u32,
}

/// What an erasure removed. `works` and `media` name what callers must drop
/// from their own caches; `files_pending` means the journal will finish the
/// file removal on a later open.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DeskErasure {
    pub desks: Vec<WorkEnvironmentId>,
    pub works: Vec<WorkId>,
    /// Content digests of fetched media whose records were removed.
    pub media: Vec<String>,
    pub files_pending: bool,
    pub more: bool,
    /// Selected desks whose stored identity is unreadable; they were kept.
    pub held: u16,
}

#[derive(Clone)]
pub enum DeskReply {
    Threads(threads::DeskThreads),
    Ledger(Vec<threads::MomentContact>),
    AgentCreated {
        work: WorkId,
        revision: WorkRevision,
        replayed: bool,
        started: bool,
    },
    AgentStartCancelled(bool),
    AgentReceipt(Option<DeskAgentReceipt>),
    AgentArtifact(Box<super::artifact::WorkArtifactDataV1>),
    Agents(Box<DeskAgentRecords>),
    AgentRuntime(Box<runtime::WorkRuntimeProjection>),
    Held {
        desks: Vec<HeldDesk>,
        next: Option<i64>,
    },
    Desk(Box<DeskRecord>),
    TabPages(DeskTabPages),
    TabClaims(DeskTabClaims),
    Contents(Box<DeskContents>),
    Canvas(Box<DeskCanvas>),
    CanvasApplied {
        view_revision: WorkRevision,
        replayed: bool,
    },
    Saved,
    Picture {
        mime: DeskPictureMime,
        bytes: DeskPictureBytes,
    },
    PictureStored {
        name: DeskPictureName,
    },
    Pictures(Vec<DeskPictureEntry>),
    PicturesWithHeld {
        pictures: Vec<DeskPictureEntry>,
        held: u16,
    },
    Erased(DeskErasure),
    Found(Vec<WorkEnvironmentSummary>),
    FoundWithHeld {
        matches: Vec<WorkEnvironmentSummary>,
        held: u16,
    },
    Owner(Option<WorkEnvironmentId>),
    Moved(Box<DeskMoved>),
    /// `moved` and `dropped` count frames whose old files are gone; `kept`
    /// frames stay in the old folder (no desk holds their live work, or their
    /// picture cannot be used); `more` means another call has work to do.
    Imported {
        moved: u16,
        dropped: u16,
        kept: u16,
        more: bool,
    },
}

macro_rules! redacted {
    ($($kind:ty),+) => { $(impl std::fmt::Debug for $kind {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { f.write_str(concat!(stringify!($kind), "([content redacted])")) }
    })+ };
}
redacted!(
    DeskSearchBody,
    DeskSearch,
    DeskPage,
    DeskPictureNode,
    DeskPictureKey,
    DeskPictureBytes,
    DeskPictureEntry,
    DeskCall,
    DeskRecord,
    DeskContents,
    DeskReply
);

#[cfg(test)]
mod tests;
