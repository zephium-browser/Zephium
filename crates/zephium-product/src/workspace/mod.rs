//! The Work lead on a product canvas. One owner drives each Run on Tokio and
//! delivers its ordered updates. Only a trusted, scope-checked host calls here.
mod answer;
pub mod blocks;
mod brief;
mod call;
mod comparison;
mod evidence;
mod formula;
pub mod hands;
mod model;
mod money;
mod road;
mod run;
pub(crate) use run::guest;
#[cfg(test)]
mod shared;
mod skills;
use crate::*;
pub use answer::*;
pub use brief::{brief, Sentence};
pub use call::LeadModel;
pub use evidence::{access_challenge, page_passages, Passage};
pub(crate) use money::prices;
pub use money::{currency, regional, regional_english, total};
pub use road::{Leg, Road, Travel};
pub use run::{
    asked, Command, Commands, Control, Document, Listing, Run, RunService, Said, ATTACHED_PAGE,
    MOST_WORDS,
};
use serde::{Deserialize, Serialize};
pub use skills::{describe, SkillInfo};
use std::future::Future;
use tokio::sync::watch;
use zephium_control::catalog::Reach;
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
/// Why a run stopped by itself, kept so that it says the same after a restart.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Broke {
    Network,
    SignIn,
    Busy,
    Limits,
    Unusable,
    TooLong,
    Full,
    Gone,
}

impl Broke {
    fn of(error: &Error) -> Self {
        use WorkModelError as M;
        match error {
            Error::Model(M::Network) => Self::Network,
            Error::Model(M::Unauthorized | M::MissingKey) => Self::SignIn,
            Error::Model(M::RateLimited { .. } | M::Overloaded) => Self::Busy,
            Error::Model(M::OverBudget | M::PlanLimit | M::Hosted { .. }) => Self::Limits,
            Error::Model(M::ContextTooLong) => Self::TooLong,
            Error::Model(_) => Self::Unusable,
            Error::Capacity => Self::Full,
            _ => Self::Gone,
        }
    }

    pub fn error(self) -> Error {
        use WorkModelError as M;
        match self {
            Self::Network => Error::Model(M::Network),
            Self::SignIn => Error::Model(M::Unauthorized),
            Self::Busy => Error::Model(M::Overloaded),
            Self::Limits => Error::Model(M::OverBudget),
            Self::Unusable => Error::Model(M::Protocol),
            Self::TooLong => Error::Model(M::ContextTooLong),
            Self::Full => Error::Capacity,
            Self::Gone => Error::Unavailable,
        }
    }

    /// One line on it, for a list of what is at work.
    pub fn told(self) -> &'static str {
        match self {
            Self::Network => "The connection was lost",
            Self::SignIn => "Sign in to continue",
            Self::Busy => "The service was busy",
            Self::Limits => "The limit of the account was reached",
            Self::Unusable => "The service gave no usable answer",
            Self::TooLong => "Too long to read at once",
            Self::Full => "It reached its limit",
            Self::Gone => "It stopped before it was finished",
        }
    }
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

/// A piece of a page, as the page itself gave it. Both are page data: neither
/// is ever read as something the person said.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Picked {
    pub selector: String,
    /// Its visible words.
    pub words: String,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub words: String,
    /// The person typed these words themselves, for this request. What was
    /// spoken, offered by an answer, scheduled or sent by a program was not.
    #[serde(default)]
    pub typed: bool,
    /// The person said these words aloud themselves, for this request.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub spoken: bool,
    /// The person said in the interface that this is to be done on the page.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub does: bool,
    /// The piece of the page in front that they pointed at.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picked: Option<Picked>,
    pub selected: Vec<Selection>,
    /// The first card is the live page. Read it and the cards named with it before answering.
    #[serde(default)]
    pub beside: bool,
    /// Disclose the workspace outline and admit reads of its other cards.
    pub workspace: bool,
    /// Only workflows offered to this run by the trusted caller.
    pub workflows: Vec<ResourceId>,
    /// What the steps before this one came to, one line each. It was written
    /// by whoever did them, so it is read as data and never asks for anything.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub before: Vec<String>,
    /// The question this one follows in its conversation. It only says that
    /// they belong together, and lets nothing of it be read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after: Option<CardId>,
    /// Asked in the chat, so it is answered there and stands nowhere else.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub aside: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Effect {
    Local,
    /// Does something with what is theirs in this app.
    Here,
    /// Read a site the person named in their own session.
    Enter,
    Send,
    Publish,
    Pay,
    Delete,
    Irreversible,
}

impl Effect {
    /// How far it goes, by the list that every agent shares.
    pub fn reach(self) -> Reach {
        match self {
            Self::Local | Self::Here => Reach::Changes,
            Self::Enter => Reach::AsThem,
            Self::Send | Self::Publish | Self::Pay | Self::Delete | Self::Irreversible => {
                Reach::Leaves
            }
        }
    }
}

/// The host derives this from its own policy and a fresh semantic observation.
/// It binds the opaque token to the exact target, arguments, run and document.
/// No page or model supplied effect class or executable recipe is accepted.
pub struct Action {
    pub token: ResourceId,
    pub effect: Effect,
    pub target: String,
    pub preview: String,
    /// What the page names as the one total, where this pays.
    pub cost: Option<String>,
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
    /// What it costs, as the page itself says it.
    pub cost: Option<String>,
    /// What it is for, in the agent's words. Never more than its word.
    pub why: String,
}

pub enum Job {
    Use {
        card: CardId,
        changed: Revision,
        action: Action,
        approved: bool,
    },
    Workflow(Workflow),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReadMode {
    /// An agent-created page or search. Anonymous, with public navigation policy.
    Public,
    /// Revalidate the caller's current disclosure and document before reading.
    Workspace,
    /// A site the person named, opened by the run in their own session. Read
    /// only while they can see it, and never acted on.
    Personal,
}

/// A public page read for its words, whole and in reading order.
pub struct Found {
    pub title: String,
    /// The day the page says it is from, as YYYY-MM-DD.
    pub dated: Option<String>,
    /// The picture the page names for itself.
    pub picture: Option<String>,
    /// Those that stand in what it says.
    pub shown: Vec<Pictured>,
    pub passages: Vec<Passage>,
}

/// A picture as it stands on a page: under which heading, and what it says it
/// shows.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Pictured {
    pub under: String,
    pub says: String,
    pub url: String,
}

/// Implement on the existing retained page and workflow owners. Read only
/// redacted, policy-admitted data. On cancellation revoke and drain leases.
/// Dispatch consumes one live token after revalidation. Workflows check their
/// own individual steps with no inherited approvals. Return verified results
/// only. A lost receipt is Unknown, never an invitation to retry.
pub trait Host: Send + Sync {
    /// A bound window can share names without granting access to contents.
    fn visible_pages(&self, _key: Key) -> Option<Vec<CardId>> {
        None
    }
    /// Sites the person comes back to, to read first where results are equal.
    /// They stay on this computer and are never told to a model.
    fn familiar_sites(&self, _key: Key) -> impl Future<Output = Vec<String>> + Send {
        async { Vec::new() }
    }
    fn responding(&self) {}
    /// What else goes on in this workspace for the person, as they asked it.
    fn at_work(&self, _key: Key) -> Vec<(ResourceId, String)> {
        vec![]
    }
    /// Gives their own words to another one that is still at work here.
    fn tell(&self, _key: Key, _run: ResourceId, _words: String) -> Result<()> {
        Err(Error::Missing)
    }
    /// Whether a window of theirs is there to look and act in.
    fn has_hands(&self) -> bool {
        false
    }
    /// What is theirs in this browser, as the window shows it.
    fn look_here(
        &self,
        _key: Key,
        _look: hands::Look,
    ) -> impl Future<Output = Result<Vec<hands::Shown>>> + Send {
        async { Err(Error::Unavailable) }
    }
    /// Does this in the window, in order, and says of each what came of it.
    fn do_here(
        &self,
        _key: Key,
        _steps: Vec<hands::Step>,
    ) -> impl Future<Output = Result<Vec<hands::Receipt>>> + Send {
        async { Err(Error::Unavailable) }
    }
    fn uses_memory(&self) -> bool {
        true
    }
    fn uses_skill(&self, _name: &str) -> bool {
        true
    }
    fn allows_page(&self, _url: &str) -> bool {
        true
    }
    /// Whether the person once said that this site is opened as them
    /// whenever they name it.
    fn enters(&self, _site: &str) -> bool {
        false
    }
    /// How the page in front of them is laid out: its pieces by selector,
    /// with their colours and sizes.
    fn page_design(&self, _key: Key, _card: CardId) -> impl Future<Output = Result<String>> + Send {
        async { Err(Error::Unavailable) }
    }
    /// Puts a look on the site in front. A look that is refused comes back as
    /// a receipt that says why in words.
    fn restyle(
        &self,
        _key: Key,
        _card: CardId,
        _name: String,
        _css: String,
    ) -> impl Future<Output = Result<hands::Receipt>> + Send {
        async { Err(Error::Unavailable) }
    }
    /// Marks quotes of the page in front; answers those found, from 1.
    fn mark_quotes(
        &self,
        _key: Key,
        _card: CardId,
        _quotes: Vec<String>,
    ) -> impl Future<Output = Result<Vec<u8>>> + Send {
        async { Err(Error::Unavailable) }
    }
    /// Puts their own words into an action that types or chooses. The effect
    /// and what they are asked may change with it.
    fn bind_theirs(&self, _action: &mut Action, _value: String) -> Result<()> {
        Err(Error::Invalid)
    }
    /// Profile rules can only strengthen the product's decision.
    fn restrict(
        &self,
        _effect: Effect,
        decision: crate::authority::Decision,
    ) -> crate::authority::Decision {
        decision
    }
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
    /// What is openly known of these, in their order: a thing by its name, the
    /// weather of a place. Nothing but the names leaves the browser, and none
    /// does from a private window.
    fn know(
        &self,
        _key: Key,
        _wants: Vec<blocks::Want>,
    ) -> impl Future<Output = Vec<blocks::Got>> + Send {
        async { vec![] }
    }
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
    /// Whether a page that could not be read just now shows itself to a
    /// browser, and may be opened for that.
    fn opens(&self, _url: &str) -> bool {
        false
    }
    /// Read such a page as what it is: opened whole, signed out, where nobody
    /// looks, and left again.
    fn open_result(&self, _key: Key, _url: String) -> impl Future<Output = Result<Found>> + Send {
        async { Err(Error::Unavailable) }
    }
    /// A page the run opened for the person to see: bring it into view,
    /// refuse its cookie banner, and say how it stands. The run goes on.
    fn present(&self, _key: Key, _card: CardId) -> impl Future<Output = Shown> + Send + 'static {
        async { Shown::Clear }
    }
    /// Keep looking for a while at a page that stood clear: its cookie banner
    /// may come after it. Nobody waits for what this says.
    fn watch(&self, _key: Key, _card: CardId) -> impl Future<Output = Shown> + Send + 'static {
        async { Shown::Clear }
    }
}

/// How a page the person should see stands in the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shown {
    Clear,
    /// It asked about cookies, and those that are optional were refused.
    Refused,
    /// A consent banner that offers no refusal lies over it.
    Covered,
    /// Nothing of it came to be drawn.
    Blank,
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
    /// Capture time belongs to the evidence, including when a later answer cites it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub read_ms: Option<i64>,
    /// The day the page says it is from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dated: Option<String>,
    /// The picture the page names for itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    picture: Option<String>,
    /// The pictures beside what it says of one thing and another.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    shown: Vec<Pictured>,
    /// Read signed in as the person, so it is looked at nowhere else.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub entered: bool,
    extraction: WorkArtifactId,
}
impl Source {
    /// Whether the page names a picture of its own, and not only its sign.
    fn pictured(&self) -> bool {
        { self.picture.as_deref() }.is_some_and(|url| !blocks::is_sign(url))
    }

    /// Whether it calls something by just this name, without what stands
    /// behind it in brackets or after a comma.
    fn says_name(&self, name: &str) -> bool {
        let end = name.find([',', '(']).unwrap_or(name.len());
        let name = blocks::spelled(&name[..end]);
        let (_, title) = self.page.as_ref().map_or(("", ""), |(u, t)| (u, t));
        let all = [title, &self.text];
        !name.is_empty() && all.iter().any(|all| blocks::spelled(all).contains(&name))
    }

    /// The picture the page names for itself.
    pub fn picture(&self) -> Option<&str> {
        self.picture.as_deref()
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
    Reading,
    Considering,
    /// The answer being written.
    Writing,
    /// A page that opens only to those who accept its cookies was left.
    Declining,
    /// A page asked about cookies, and those that are optional were refused.
    Refusing,
    /// A site the person named, opened as them.
    Visited(CardId),
    /// What was written is being held against the pages.
    Checking,
    /// How many places that changed.
    Checked(u8),
}

impl Activity {
    /// Closed vocabulary for the log. Names and page text stay in the document.
    pub fn words(self) -> &'static str {
        match self {
            Self::Started(_) => "Started work",
            Self::Opened(_) => "Opened a page",
            Self::Search(_) => "Started a search",
            Self::Read(..) => "Read a card",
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
            Self::Reading => "Started reading the best results",
            Self::Declining => "Left a page that asks to accept cookies first",
            Self::Refusing => "Refused the optional cookies of a page",
            Self::Considering => "Reviewing the sources",
            Self::Writing => "Started writing the answer",
            Self::Visited(_) => "Opened a site as you",
            Self::Checking => "Checking the answer against the pages",
            Self::Checked(0) => "Checked the answer",
            Self::Checked(_) => "Corrected the answer",
        }
    }
}

/// A search result read without opening it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fetch {
    Reading,
    /// It shows itself only to a browser, and is opened in one.
    Opening,
    Read(Citation),
    Failed,
}

/// A question to the person, with answers they can press. Everything waits
/// for one, or for their own words.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Asks {
    pub question: String,
    pub answers: Vec<String>,
    /// What they said to it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub said: Option<String>,
}

impl Asks {
    pub fn waits(&self) -> bool {
        self.said.is_none()
    }
    fn valid(&self) -> bool {
        safe(&self.question, 240)
            && (2..=4).contains(&self.answers.len())
            && self.answers.iter().all(|a| safe(a, 80))
            && self.said.iter().all(|a| safe(a, 2048))
    }
}

/// What they say to a run that waits or is done.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reply {
    pub words: String,
    /// The question they saw, where it waited with one. Nothing else hears
    /// these words.
    pub to: Option<Asks>,
}

/// What was said between them and it so far.
pub struct Talk {
    pub words: String,
    pub beside: bool,
    pub aside: bool,
    /// What they said to it since, in its order.
    pub said: Vec<String>,
    pub asks: Option<Asks>,
    /// What it did in the browser itself.
    pub did: Vec<hands::Receipt>,
    /// The answer as it was written.
    pub page: String,
    /// Why it stopped by itself, if it did.
    pub broke: Option<Broke>,
}

pub enum Event {
    /// Replace the in-progress text. Empty clears it when parts take over.
    Text(String),
    Plan(Vec<String>),
    /// A search and the step of the plan it serves, counted from 0.
    Serves(CardId, usize),
    Result(CardId, String, Fetch),
    /// What it has to know from them before it begins, and then what they said.
    Asks(Asks),
    /// Something they said to it was taken in.
    Heard(String),
    /// What was answered in the chat stands on the canvas now.
    Placed,
    /// It did something in the browser itself.
    Did(hands::Receipt),
    /// A short passage from evidence admitted for this run.
    Finding(CardId, String, String, String),
    Card(CardId, CardKind),
    Part(Block, Output),
    /// Something of what stands on the canvas is new or was found out.
    Made,
    Learned(Learned),
    Permission(Permission),
    Step(Activity),
}

impl LeadModel {
    /// A guest question has no implicit access to the person's pages,
    /// workflows, history or memories. Use one answer turn with no tools.
    pub async fn guest_answer(&self, words: String) -> Result<String> {
        use zephium_core::work::model::{WorkModelMessage, WorkModelPart};
        let messages = vec![WorkModelMessage::User(vec![WorkModelPart::Text(
            words.clone(),
        )])];
        let request = Request {
            spoken: false,
            does: false,
            picked: None,
            words,
            selected: vec![],
            beside: false,
            typed: false,
            workspace: false,
            workflows: vec![],
            before: vec![],
            after: None,
            aside: false,
        };
        request.validate()?;
        let offered = model::Offered {
            hands: false,
            pages: 0,
            results: false,
            unnamed: false,
            memories: false,
            own_skills: false,
            others: false,
            acts: false,
            last: true,
            stronger: false,
            from_itself: false,
            says: false,
        };
        let (lead, request) = model::turn(self, messages, &offered, &request);
        let mut turn = model::start(&lead, request, || {});
        let end = turn
            .end
            .join_next()
            .await
            .ok_or(Error::Unavailable)?
            .map_err(|_| Error::Unavailable)??;
        require(!end.cut && turn.calls.try_recv().is_err())?;
        let mut text = String::new();
        for part in end.assistant {
            if let WorkModelPart::Text(words) = part {
                require(text.len() + words.len() <= 32768)?;
                text.push_str(&words);
            }
        }
        if text.is_empty() {
            text = turn.text.borrow().clone();
        }
        require(safe(&text, 32768))?;
        Ok(text)
    }
}
