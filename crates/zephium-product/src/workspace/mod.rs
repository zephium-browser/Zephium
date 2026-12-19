//! The Work lead on a product canvas. One owner drives each Run on Tokio and
//! delivers its ordered updates. Only a trusted, scope-checked host calls here.
mod answer;
mod call;
mod comparison;
mod evidence;
mod formula;
mod model;
mod run;
use crate::*;
pub use answer::*;
pub use call::LeadModel;
pub use evidence::Passage;
pub use run::{Control, Document, Run, RunService};
use serde::{Deserialize, Serialize};
use std::future::Future;
use tokio::sync::watch;
use zephium_core::work::{
    artifact::{WorkEvidenceLink, WorkEvidencePreviewV1, WorkEvidenceSourceV1},
    model::WorkModelError,
    runtime::{WorkExecutionLimits, WorkUsage},
    WorkArtifactId,
};

const LIMITS: WorkExecutionLimits = WorkExecutionLimits {
    model_tokens: 500_000,
    cost_micro_usd: 2_000_000,
    operations: 64,
    timeout_seconds: 300,
    max_workers: 1,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Invalid,
    Capacity,
    Stale,
    Missing,
    Unavailable,
    /// The page opens only to those who accept its cookies.
    Consent,
    Unknown,
    Model(WorkModelError),
}
impl From<crate::Error> for Error {
    fn from(e: crate::Error) -> Self {
        use crate::Error as E;
        match e {
            E::Invalid => Self::Invalid,
            E::Capacity => Self::Capacity,
            E::Missing => Self::Missing,
            E::Conflict => Self::Stale,
            E::Unavailable => Self::Unavailable,
        }
    }
}
pub type Result<T> = std::result::Result<T, Error>;
fn require(ok: bool) -> Result<()> {
    ok.then_some(()).ok_or(Error::Invalid)
}
thread_local! {
    static WHY: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}
/// Refuse with words the model can act on. Read back by [`take_why`] in
/// the same synchronous step, so it never crosses tasks.
fn why(reason: String) -> Error {
    WHY.with(|w| *w.borrow_mut() = Some(reason));
    Error::Invalid
}
/// Like [`why`], keeping a more exact reason already given.
fn why_or(reason: impl FnOnce() -> String) -> Error {
    WHY.with(|w| {
        let mut w = w.borrow_mut();
        if w.is_none() {
            *w = Some(reason());
        }
    });
    Error::Invalid
}
fn take_why() -> Option<String> {
    WHY.with(|w| w.borrow_mut().take())
}
fn safe(s: &str, limit: usize) -> bool {
    bounded(s, limit) && !zephium_agentic::contains_recognized_secret(s)
}
fn encoded<T: Serialize>(v: &T) -> Result<Vec<u8>> {
    serde_json::to_vec(v).map_err(|_| Error::Invalid)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Key {
    pub profile: ProfileId,
    pub space: SpaceId,
    pub workspace: WorkspaceId,
    pub run: ResourceId,
}
impl Key {
    pub fn scope(self) -> Scope {
        Scope {
            profile: self.profile,
            space: self.space,
            workspace: Some(self.workspace),
        }
    }
}

/// A selection is bound to the card revision seen by the person. The host
/// must verify the live selection in that document before releasing it.
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Selection {
    pub card: CardId,
    pub changed: Revision,
    pub quote: Option<String>,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub words: String,
    pub selected: Vec<Selection>,
    /// Disclose the workspace outline and admit reads of its other cards.
    pub workspace: bool,
    /// Only workflows offered to this run by the trusted caller.
    pub workflows: Vec<ResourceId>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Effect {
    Local,
    Send,
    Publish,
    Pay,
    Delete,
    Irreversible,
}

/// The host derives this from its own policy and a fresh semantic observation.
/// It binds the opaque token to the exact target, arguments, run and document.
/// No page or model supplied effect class or executable recipe is accepted.
pub struct Action {
    pub token: ResourceId,
    pub effect: Effect,
    pub target: String,
    pub preview: String,
}
/// Optional observations from the trusted reader. A subject may only
/// repeat a short name from the request, never text supplied by a page.
#[derive(Clone, Serialize, Deserialize)]
pub enum Detail {
    Product(String),
    Reviews { count: u16, subject: String },
}

impl Detail {
    fn valid(&self, request: &str) -> bool {
        let subject = match self {
            Self::Product(name) => name,
            Self::Reviews { count, subject } if *count > 0 => subject,
            _ => return false,
        };
        safe(subject, 72)
            && subject
                .chars()
                .all(|c| c.is_alphanumeric() || matches!(c, ' ' | '-'))
            && request.contains(subject)
    }
}

pub struct Reading {
    pub detail: Option<Detail>,
    pub text: String,
    pub actions: Vec<Action>,
}
pub struct Permission {
    pub id: ResourceId,
    pub card: CardId,
    pub effect: Effect,
    pub target: String,
    pub preview: String,
}

pub enum Job {
    Use {
        card: CardId,
        changed: Revision,
        action: Action,
    },
    Workflow(Workflow),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReadMode {
    /// An agent-created page or search. Anonymous, with public navigation policy.
    Public,
    /// Revalidate the caller's current disclosure and document before reading.
    Workspace,
}

/// A public page read for its words, whole and in reading order.
pub struct Found {
    pub title: String,
    /// The day the page says it is from, as YYYY-MM-DD.
    pub dated: Option<String>,
    /// The picture the page names for itself.
    pub picture: Option<String>,
    pub passages: Vec<Passage>,
}

/// Implement on the existing retained page and workflow owners. Read only
/// redacted, policy-admitted data. On cancellation revoke and drain leases.
/// Dispatch consumes one live token after revalidation. Workflows check their
/// own individual steps with no inherited approvals. Return verified results
/// only. A lost receipt is Unknown, never an invitation to retry.
pub trait Host: Send + Sync {
    fn responding(&self) {}
    fn read(
        &self,
        key: Key,
        mode: ReadMode,
        selection: Selection,
    ) -> impl Future<Output = Result<Reading>> + Send;
    fn perform(
        &self,
        key: Key,
        job: Job,
        cancel: watch::Receiver<bool>,
    ) -> impl Future<Output = Result<String>> + Send;
    /// Whether results of the run's own searches can be read without
    /// opening them.
    fn reads_results(&self) -> bool {
        false
    }
    /// Read one public page for its words: a result of the search on
    /// `search`, or a page the run opened.
    fn read_result(
        &self,
        _key: Key,
        _search: Option<CardId>,
        _url: String,
    ) -> impl Future<Output = Result<Found>> + Send {
        async { Err(Error::Unavailable) }
    }
    /// The bytes of a picture a page that was read names for itself.
    fn picture(&self, _key: Key, _url: String) -> impl Future<Output = Result<Vec<u8>>> + Send {
        async { Err(Error::Unavailable) }
    }
    /// A page the run opened for the person to see: bring it into view and
    /// refuse its cookie banner. The run does not wait for it.
    fn present(&self, _key: Key, _card: CardId) {}
}

/// Private profile storage. Replace atomically only if the previous generation
/// matches (zero creates). Never log or expose these bytes to web content.
pub trait Checkpoints: Send + Sync {
    fn load(&self, key: Key) -> impl Future<Output = Result<Vec<u8>>> + Send;
    fn replace(
        &self,
        key: Key,
        previous: u64,
        bytes: Vec<u8>,
    ) -> impl Future<Output = Result<()>> + Send;
}

impl Checkpoints for ProductService {
    async fn load(&self, key: Key) -> Result<Vec<u8>> {
        let (send, recv) = tokio::sync::oneshot::channel();
        self.edit(
            key.scope(),
            0,
            CanvasEdit::LoadRun {
                run: key.run,
                reply: Box::new(move |bytes| {
                    let _ = send.send(bytes);
                }),
            },
        )
        .await?;
        recv.await.map_err(|_| Error::Unavailable)
    }
    async fn replace(&self, key: Key, previous: u64, bytes: Vec<u8>) -> Result<()> {
        self.edit(
            key.scope(),
            0,
            CanvasEdit::SaveRun {
                run: key.run,
                previous,
                bytes,
            },
        )
        .await?;
        Ok(())
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Source {
    pub card: CardId,
    pub changed: Revision,
    pub kind: CardKind,
    pub detail: Option<Detail>,
    pub text: String,
    pub page: Option<(String, String)>,
    /// The day the page says it is from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dated: Option<String>,
    /// The picture the page names for itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    picture: Option<String>,
    extraction: WorkArtifactId,
}
impl Source {
    /// Whether the page names a picture of its own.
    fn pictured(&self) -> bool {
        self.picture.is_some()
    }

    pub fn summary(&self) -> String {
        match &self.detail {
            Some(Detail::Product(name)) => format!("Read the {name} product page"),
            Some(Detail::Reviews { count: 1, subject }) => {
                format!("Read a review of the {subject}")
            }
            Some(Detail::Reviews { count, subject }) => {
                format!("Read {count} reviews of the {subject}")
            }
            None => match self.kind {
                CardKind::Page(_) => "Read a page",
                CardKind::Note(_) => "Read a note",
                CardKind::Search(_) => "Read the search results",
                CardKind::Image(_) => "A picture from a page",
                CardKind::WorkflowBoard(_) => "Checked the workflow results",
                _ => "Read a card",
            }
            .to_owned(),
        }
    }

    fn preview(&self) -> Result<WorkEvidencePreviewV1> {
        let (url, title) = self.page.as_ref().ok_or(Error::Invalid)?;
        Ok(WorkEvidencePreviewV1 {
            version: 1,
            link: WorkEvidenceLink {
                extraction_id: self.extraction,
                source_id: 1,
            },
            origin: url::Url::parse(url)
                .map_err(|_| Error::Invalid)?
                .origin()
                .ascii_serialization(),
            role: "page".into(),
            text: self.text.clone(),
            truncated: false,
            source_bytes: self.text.len().to_string(),
            link_destination: None,
            source: WorkEvidenceSourceV1::PublicPage {
                url: url.clone(),
                title: title.clone(),
            },
        })
    }
}

/// A proposal for the visible system feed. This service never submits Learn.
#[derive(Clone, Serialize, Deserialize)]
pub struct Learned {
    pub by: Key,
    pub what: String,
    pub from: Citation,
    pub applies: AppliesTo,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Activity {
    Started(CardId),
    Opened(CardId),
    Search(CardId),
    Read(CardId, Citation),
    Arranged(CardId),
    Note(CardId),
    Answer(CardId),
    Part(u16),
    Adjusted(u16),
    Learned(Citation),
    Asked(CardId, Effect),
    Declined,
    Approved,
    Used(CardId, Effect),
    Workflow(ResourceId),
    Corrected,
    Stopped,
    Paused,
    Continued,
    Finished,
    Refused,
    Uncertain,
    Model(WorkUsage),
    /// Pages being read side by side.
    Reading(u8),
    /// The answer being written, from this many pages.
    Writing(u8),
    /// A page that opens only to those who accept its cookies was left.
    Declining,
}

/// "Reading 1 page" to "Reading 12 pages", as the log's closed vocabulary.
macro_rules! counted {
    ($n:expr, $one:literal, $before:literal, $after:literal) => {{
        const WORDS: [&str; 13] = [
            $one,
            $one,
            concat!($before, "2", $after),
            concat!($before, "3", $after),
            concat!($before, "4", $after),
            concat!($before, "5", $after),
            concat!($before, "6", $after),
            concat!($before, "7", $after),
            concat!($before, "8", $after),
            concat!($before, "9", $after),
            concat!($before, "10", $after),
            concat!($before, "11", $after),
            concat!($before, "12 or more", $after),
        ];
        WORDS[usize::from($n).min(12)]
    }};
}
impl Activity {
    /// Closed vocabulary for the log. Names and page text stay in the document.
    pub fn words(self) -> &'static str {
        match self {
            Self::Started(_) => "Started work",
            Self::Opened(_) => "Opened a page",
            Self::Search(_) => "Started a search",
            Self::Read(..) => "Read a page",
            Self::Arranged(_) => "Arranged a card",
            Self::Note(_) => "Took a note",
            Self::Answer(_) => "Started the answer",
            Self::Part(_) => "Added to the answer",
            Self::Adjusted(_) => "Recalculated the answer",
            Self::Learned(_) => "Learned something new",
            Self::Asked(..) => "Asked for permission",
            Self::Declined => "Skipped the action",
            Self::Approved => "Received permission",
            Self::Used(_, Effect::Send) => "Sent the message",
            Self::Used(_, Effect::Publish) => "Published the work",
            Self::Used(_, Effect::Pay) => "Made the payment",
            Self::Used(_, Effect::Delete) => "Deleted the item",
            Self::Used(..) => "Completed a page action",
            Self::Workflow(_) => "Ran a workflow",
            Self::Corrected => "Changed direction",
            Self::Paused => "Paused work",
            Self::Stopped => "Stopped work",
            Self::Continued => "Continued work",
            Self::Finished => "Finished work",
            Self::Refused => "Skipped a step that did not work",
            Self::Uncertain => "Could not confirm the outcome",
            Self::Model(_) => "Considered the evidence",
            Self::Reading(n) => counted!(n, "Reading a page", "Reading ", " pages at once"),
            Self::Declining => "Left a page that asks to accept cookies first",
            Self::Writing(0) => "Writing the answer",
            Self::Writing(n) => counted!(
                n,
                "Writing the answer from 1 page",
                "Writing the answer from ",
                " pages"
            ),
        }
    }
}

/// A search result read without opening it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fetch {
    Reading,
    Read(Citation),
    Failed,
}

pub enum Event {
    Plan(Vec<String>),
    Result(CardId, String, Fetch),
    Card(CardId, CardKind),
    Part(Block, Output),
    Learned(Learned),
    Permission(Permission),
    Step(Activity),
}
