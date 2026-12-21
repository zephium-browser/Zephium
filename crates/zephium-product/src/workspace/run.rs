mod conversation;
mod presentation;
mod query;
mod speech;
use super::model::Tool;
use super::*;
use serde_json::{json, Value};
use std::{collections::BTreeMap, sync::Arc, time::Duration};
use tokio::sync::mpsc;
use zephium_core::work::context::*;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct State {
    version: u8,
    generation: u64,
    pub key: Key,
    pub request: Request,
    /// Never extend a workspace grant to later cards or edits on resume.
    #[serde(default)]
    issued: Option<Revision>,
    #[serde(default)]
    pub plan: Vec<String>,
    corrections: Vec<String>,
    agent: CardId,
    card: Option<(CardId, ResourceId)>,
    pub answer: Answer,
    pub sources: Vec<Source>,
    pub record: Vec<Activity>,
    pub learned: Vec<Learned>,
    queue: Vec<Selection>,
    /// Search results to read without opening them: search card, address.
    #[serde(default)]
    fetches: Vec<(CardId, String)>,
    #[serde(default)]
    depth: Vec<(CardId, u8)>,
    /// Results already asked for, read or not.
    #[serde(default)]
    tried: Vec<String>,
    /// The step of the plan a search serves, counted from 0.
    #[serde(default)]
    serves: Vec<(CardId, u8)>,
    status: TaskState,
    dispatching: bool,
    revision: Revision,
    #[serde(default)]
    pub earlier: Earlier,
    #[serde(default)]
    chat: conversation::Conversation,
    /// Legacy checkpoints.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refusal: Option<String>,
    #[serde(default)]
    guides: Vec<String>,
    #[serde(default)]
    recalled: Vec<ResourceId>,
    #[serde(default)]
    private_outline: bool,
    /// Naming a new space from the question introduces no private context.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    named: Option<String>,
    /// Read old checkpoints without dispatching their pending writer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    draft: Option<Answer>,
}

/// The answer a question goes on from. It and the pages it rests on are the
/// run's first sources; they are data like any page, never the person's words.
#[derive(Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(super) struct Earlier {
    thread: Option<ResourceId>,
    cards: Vec<CardId>,
    pub sources: usize,
    /// It was written from the person's own cards.
    private: bool,
}

/// What earlier answers may bring along, so there is room for new pages.
const MAX_EARLIER: usize = 40 * 1024;
const MAX_EARLIER_WORDS: usize = 8 * 1024;

pub(super) const MAX_SOURCES: usize = 32;
pub(super) const MAX_FETCHES: usize = 12;
// Reserve a final writing turn. Usage arrives after each model response.
const RESEARCH_TIME: Duration = Duration::from_secs(90);
const RESEARCH_MICROS: u32 = 200_000;
pub(super) const MAX_EVIDENCE: usize = 96 * 1024;
/// What one page may keep, so the run can read several.
const MAX_PAGE_EVIDENCE: usize = 20 * 1024;

impl State {
    pub(super) fn searches(&self) -> usize {
        self.record
            .iter()
            .filter(|a| matches!(a, Activity::Search(_)))
            .count()
    }
    fn evidence_room(&self) -> usize {
        let bytes = self.sources.iter().map(|s| s.text.len()).sum::<usize>();
        MAX_SOURCES
            .saturating_sub(self.sources.len())
            .min(MAX_EVIDENCE.saturating_sub(bytes) / 2048)
    }
    /// The question and the answer as plain lines.
    fn written(&self) -> Result<String> {
        let outputs = self.answer.render(&self.sources, &self.request.words)?;
        let mut out = format!("Asked: {}\n", truncate(&self.request.words, 600).0);
        for line in self
            .answer
            .blocks()
            .iter()
            .filter_map(|b| answer::plain(&b.part, outputs.get(&b.id)?, self.answer.language()))
        {
            if out.len() + line.len() + 1 > MAX_EARLIER_WORDS {
                break;
            }
            out.push_str(&line);
            out.push('\n');
        }
        // Preserve the chain as evidence, never as new instructions.
        for prior in self
            .sources
            .iter()
            .filter(|s| self.earlier.cards.contains(&s.card))
        {
            let room = MAX_EARLIER_WORDS.saturating_sub(out.len());
            if room > 0 {
                out.insert_str(0, &truncate(&prior.text, room).0);
            }
        }
        Ok(out)
    }
    /// Whether the run already asked for this address.
    pub(super) fn seen(&self, url: &url::Url) -> bool {
        let same = |u: &str| url::Url::parse(u).is_ok_and(|u| evidence::same_page(&u, url));
        self.tried.iter().any(|u| same(u))
            || self
                .sources
                .iter()
                .any(|s| s.page.as_ref().is_some_and(|(u, _)| same(u)))
    }
    /// Cards the person gave the run, beside an answer it goes on from.
    pub(super) fn chosen(&self) -> impl Iterator<Item = &Selection> {
        self.request
            .selected
            .iter()
            .filter(|s| !self.earlier.cards.contains(&s.card))
    }
    /// An offer expires when used or declined. The work continues, even
    /// across a pause, without granting the old action again.
    pub(super) fn acts(&self) -> bool {
        self.request.workspace
            || self.chosen().next().is_some()
            || !self.request.workflows.is_empty()
            || self
                .record
                .iter()
                .any(|a| matches!(a, Activity::Asked(..) | Activity::Used(..)))
    }
    pub fn words(&self) -> String {
        let mut words = self.request.words.clone();
        for change in &self.corrections {
            words.push_str("\nCorrection from the person: ");
            words.push_str(change);
        }
        words
    }
    fn can_name(&self, canvas: &Canvas) -> bool {
        canvas.workspace.day.is_none()
            && canvas.workspace.name.is_empty()
            && !self.record.iter().any(|a| matches!(a, Activity::Model(_)))
    }

    fn admits(&self, card: &Card) -> bool {
        use crate::authority::{self, Ask, Caller, Decision};
        let revision_matches = if let Some(given) =
            self.request.selected.iter().find(|s| s.card == card.id)
        {
            given.changed == card.changed
        } else {
            (self.request.workspace && self.issued.is_some_and(|r| card.changed <= r))
                || self.record.iter().any(|a| {
                    matches!(a, Activity::Opened(id) | Activity::Search(id) | Activity::Note(id) if *id == card.id)
                })
        };
        authority::admit(
            Caller::Agent(self.key),
            &Ask::Card {
                scope: self.key.scope(),
                revision_matches,
            },
        ) == Decision::Allowed
    }
    fn source(&self, id: Citation) -> Result<&Source> {
        self.sources
            .get(usize::from(id).wrapping_sub(1))
            .ok_or(Error::Invalid)
    }
    fn validate(&self, key: Key) -> Result<()> {
        require(
            self.version == 1
                && self.key == key
                && self.generation > 0
                && self.revision > 0
                && self
                    .named
                    .as_ref()
                    .is_none_or(|name| safe(name, 160) && self.request.words.contains(name))
                && self.depth.len() <= 64
                && self.plan.len() <= 64
                && self.guides.len() <= 8
                && self.guides.iter().all(|n| safe(n, 128))
                && self.recalled.len() <= 8
                && self.plan.iter().all(|s| safe(s, 80))
                && self.record.len() <= 256
                && self.corrections.len() <= 16
                && self.sources.len() <= MAX_SOURCES
                && self.queue.len() <= MAX_CONTEXT_ITEMS
                && self.fetches.len() <= MAX_FETCHES
                && self.tried.len() <= 64
                && self.serves.len() <= 64
                && self.learned.len() <= 16
                && self.corrections.iter().all(|c| safe(c, 2048)),
        )?;
        self.request.validate()?;
        for s in &self.sources {
            require(
                safe(&s.text, MAX_CONTEXT_ITEM_BYTES)
                    && s.changed > 0
                    && s.detail
                        .as_ref()
                        .is_none_or(|d| d.valid(&self.request.words))
                    // A result read without opening it keeps its search
                    // card, and a picture the page it is from.
                    && (s.page.is_some() == matches!(s.kind, CardKind::Page(_))
                        || (s.page.is_some()
                            && matches!(s.kind, CardKind::Search(_) | CardKind::Image(_)))),
            )?;
        }
        for item in &self.learned {
            require(
                item.by == key
                    && item.applies == AppliesTo::Workspace(key.workspace)
                    && safe(&item.what, 512),
            )?;
            self.source(item.from)?;
        }
        if let Some(draft) = &self.draft {
            draft.render(&self.sources, &self.request.words)?;
        }
        self.answer.render(&self.sources, &self.request.words)?;
        Ok(())
    }
}

impl Request {
    /// An explicit account reference can narrow a read to a known site.
    /// Never resolve this from a page title, model argument or custom alias.
    pub fn account_site(&self) -> Option<&'static str> {
        if self.workspace || self.beside || !self.workflows.is_empty() {
            return None;
        }
        static SITES: std::sync::LazyLock<zephium_core::search::ShortcutRegistry> =
            std::sync::LazyLock::new(Default::default);
        let mut words = self.words.split_whitespace();
        while let Some(word) = words.next() {
            if !word.eq_ignore_ascii_case("my") {
                continue;
            }
            let name = words.next()?.trim_end_matches(['?', ',', '!', '.']);
            if let Some(site) = SITES.entries().iter().find(|s| {
                s.name.len() >= 3
                    && (s.name.eq_ignore_ascii_case(name) || s.domain.eq_ignore_ascii_case(name))
            }) {
                return Some(site.domain.trim_start_matches("www."));
            }
        }
        None
    }

    /// Mentioning an account in a draft or a how-to question discloses nothing.
    pub fn requests_account_read(&self) -> bool {
        if self.account_site().is_none() {
            return false;
        }
        let lower = self.words.trim().to_ascii_lowercase();
        let lower = lower.strip_prefix("please ").unwrap_or(&lower);
        [
            "check my ",
            "review my ",
            "summarize my ",
            "what should i do ",
            "what needs my attention ",
        ]
        .iter()
        .any(|prefix| lower.starts_with(prefix))
            && !lower.contains(['"', '`', '\n'])
    }

    pub fn account_page(&self, address: &str) -> bool {
        self.account_site()
            .is_some_and(|site| Self::matches_site(site, address))
    }

    pub fn matches_site(site: &str, address: &str) -> bool {
        url::Url::parse(address).is_ok_and(|url| {
            url.scheme() == "https"
                && url.port().is_none()
                && url.username().is_empty()
                && url.password().is_none()
                && evidence::site(&url) == site
        })
    }

    // Only the person's own imperative can enable offers. The usual effect
    // policy and the document-bound host token still decide each action.
    pub(super) fn asks_to_act(&self) -> bool {
        let lower = self.words.trim().to_lowercase();
        let words = ["please ", "can you ", "could you "]
            .iter()
            .find_map(|p| lower.strip_prefix(p))
            .unwrap_or(&lower);
        matches!(
            words.split_whitespace().next(),
            Some(
                "fill"
                    | "type"
                    | "enter"
                    | "open"
                    | "click"
                    | "press"
                    | "check"
                    | "uncheck"
                    | "scroll"
                    | "send"
                    | "submit"
                    | "select"
            )
        )
    }

    fn validate(&self) -> Result<()> {
        require(
            safe(&self.words, 8192)
                && (!self.beside
                    || (!self.workspace && !self.selected.is_empty() && self.workflows.is_empty()))
                && self.selected.len() <= MAX_CONTEXT_ITEMS
                && self.workflows.len() <= 16,
        )?;
        for (i, s) in self.selected.iter().enumerate() {
            require(
                s.changed > 0
                    && s.quote.as_ref().is_none_or(|q| safe(q, 4096))
                    && !self.selected[..i].iter().any(|old| old.card == s.card),
            )?;
        }
        Ok(())
    }
}

/// A card read has no execution, approval or model authority.
#[derive(Clone)]
pub struct Document {
    pub answer: Answer,
    pub sources: Vec<Source>,
    pub outputs: BTreeMap<u16, Output>,
    request: String,
}

/// Page metadata for a product or stay. A shared page image illustrates
/// the source and need not be a photograph of this particular option.
pub struct Listing<'a> {
    pub title: &'a str,
    pub site: String,
    pub picture: Option<&'a str>,
}

impl Document {
    pub fn listing(&self, id: u16) -> Option<Listing<'_>> {
        let block = self.answer.blocks().iter().find(|b| b.id == id)?;
        let (Part::Product { source, .. } | Part::Stay { source, .. }) = block.part else {
            return None;
        };
        let s = self.sources.get(usize::from(source).checked_sub(1)?)?;
        let (url, title) = s.page.as_ref()?;
        Some(Listing {
            title,
            site: url::Url::parse(url).ok()?.host_str()?.to_owned(),
            picture: s.picture.as_deref(),
        })
    }

    pub fn request(&self) -> &str {
        &self.request
    }
    /// Text as read, with the current case, amounts and units.
    pub fn paragraphs(&self) -> impl Iterator<Item = String> + '_ {
        self.answer.blocks().iter().filter_map(|block| {
            if !matches!(block.part, Part::Text { .. }) {
                return None;
            }
            answer::plain(
                &block.part,
                self.outputs.get(&block.id)?,
                self.answer.language(),
            )
        })
    }

    /// Local preview for a moving control, including during a model turn.
    /// Only Run::adjust commits the final value.
    pub fn recalculate(&mut self, id: u16, value: i64) -> Result<Vec<Event>> {
        let mut next = self.answer.clone();
        next.set(id, value)?;
        let outputs = next.refresh(&self.sources, &self.request)?;
        let changed = changes(&self.answer, &next, &self.outputs, &outputs);
        self.answer = next;
        self.outputs = outputs;
        Ok(changed)
    }
}

fn changes(
    old: &Answer,
    answer: &Answer,
    before: &BTreeMap<u16, Output>,
    after: &BTreeMap<u16, Output>,
) -> Vec<Event> {
    answer
        .blocks()
        .iter()
        .zip(old.blocks())
        .filter_map(|(b, prior)| {
            let value = after.get(&b.id)?;
            (prior != b || before.get(&b.id) != Some(value))
                .then(|| Event::Part(b.clone(), value.clone()))
        })
        .collect()
}

pub struct RunService<H> {
    product: ProductService,
    host: Arc<H>,
}

async fn card(product: &ProductService, scope: Scope, id: CardId) -> Result<Card> {
    match product.read(scope, Query::Card(id)).await? {
        View::Card(Some(card)) => Ok(card),
        _ => Err(Error::Missing),
    }
}

fn opened(op: &Operation) -> Result<CardId> {
    op.changes
        .iter()
        .find_map(|c| match c {
            Change::Card(_, id) => Some(*id),
            _ => None,
        })
        .ok_or(Error::Unavailable)
}

#[async_trait::async_trait]
impl<H: Host + Checkpoints + 'static> connected::CardReader for RunService<H> {
    async fn read(
        &self,
        scope: Scope,
        id: CardId,
        changed: Revision,
    ) -> std::result::Result<String, crate::Error> {
        use crate::Error as Failure;
        let View::Card(Some(item)) = self.product.read(scope, Query::Card(id)).await? else {
            return Err(Failure::Missing);
        };
        if item.changed != changed {
            return Err(Failure::Conflict);
        }
        let doc = self
            .document(scope, id)
            .await
            .map_err(|_| Failure::Unavailable)?;
        serde_json::to_string(&doc.answer).map_err(|_| Failure::Invalid)
    }
}

impl<H: Host + Checkpoints + 'static> RunService<H> {
    pub fn new(product: ProductService, host: Arc<H>) -> Self {
        Self { product, host }
    }

    pub async fn start(&self, scope: Scope, request: Request) -> Result<Run<H>> {
        self.start_at(scope, request, Revision::MAX).await
    }
    pub async fn start_at(
        &self,
        scope: Scope,
        request: Request,
        issued: Revision,
    ) -> Result<Run<H>> {
        let workspace = scope.workspace.ok_or(Error::Invalid)?;
        request.validate()?;
        let snapshot = self.product.snapshot(scope).await?;
        let canvas = snapshot.canvas.ok_or(Error::Missing)?;
        let mut cards = Vec::new();
        for s in &request.selected {
            let item = canvas
                .cards
                .iter()
                .find(|c| c.id == s.card)
                .ok_or(Error::Missing)?;
            require(
                item.changed == s.changed
                    && (s.quote.is_none() || matches!(item.kind, CardKind::Page(_))),
            )?;
            if request.beside && cards.is_empty() {
                require(matches!(item.kind, CardKind::Page(_)))?;
            }
            if request.account_site().is_some() && !matches!(item.kind, CardKind::Answer(_)) {
                let CardKind::Page(page) = item.kind else {
                    return Err(Error::Invalid);
                };
                let View::Page { url, .. } = self.product.read(scope, Query::Page(page)).await?
                else {
                    return Err(Error::Missing);
                };
                require(request.account_page(&url))?;
            }
            cards.push(item.id);
        }
        let (mut earlier, mut sources) = (Earlier::default(), vec![]);
        for s in &request.selected {
            if canvas
                .cards
                .iter()
                .any(|c| c.id == s.card && matches!(c.kind, CardKind::Answer(_)))
            {
                self.go_on(scope, s, &mut earlier, &mut sources).await?;
            }
        }
        earlier.sources = sources.len();
        let title = truncate(&request.words, 256).0;
        let origin = if request.account_site().is_some() && earlier.cards.is_empty() {
            Origin::Field
        } else {
            cards.first().copied().map_or(Origin::Field, Origin::Card)
        };
        let op = self
            .product
            .submit(
                scope,
                snapshot.revision,
                Intent::StartRun {
                    owner: Owner::Agent,
                    title: title.clone(),
                    cards,
                },
            )
            .await?;
        let run = op
            .changes
            .iter()
            .find_map(|c| match c {
                Change::Task(id) => Some(*id),
                _ => None,
            })
            .ok_or(Error::Unavailable)?;
        let key = Key {
            profile: scope.profile,
            space: scope.space,
            workspace,
            run,
        };
        let started = async {
            let op = self
                .product
                .submit(
                    scope,
                    op.revision,
                    Intent::Open {
                        origin,
                        content: Open::Reference {
                            kind: CardKind::AgentSession(run),
                            title,
                        },
                    },
                )
                .await?;
            let agent = opened(&op)?;
            let state = State {
                version: 1,
                key,
                generation: 0,
                issued: Some(issued.min(snapshot.revision)),
                queue: request
                    .selected
                    .iter()
                    .filter(|s| {
                        (request.beside || request.account_site().is_some() || s.quote.is_some())
                            && !earlier.cards.contains(&s.card)
                    })
                    .cloned()
                    .collect(),
                fetches: vec![],
                depth: vec![],
                request,
                agent,
                record: vec![Activity::Started(agent)],
                sources,
                earlier,
                answer: Answer::default(),
                card: None,
                plan: vec![],
                corrections: vec![],
                learned: vec![],
                status: TaskState::Running,
                dispatching: false,
                revision: op.revision,
                refusal: None,
                chat: Default::default(),
                draft: None,
                guides: vec![],
                recalled: vec![],
                private_outline: false,
                named: None,
                tried: vec![],
                serves: vec![],
            };
            let mut active = self.attach(state);
            active.save().await?;
            active
                .events
                .push(Event::Card(agent, CardKind::AgentSession(run)));
            Ok(active)
        }
        .await;
        if started.is_err() {
            self.product
                .submit(
                    scope,
                    op.revision,
                    Intent::SetRun {
                        run,
                        state: TaskState::Cancelled,
                        result: None,
                    },
                )
                .await?;
        }
        started
    }

    fn attach(&self, state: State) -> Run<H> {
        let (send, recv) = mpsc::channel(8);
        Run {
            state,
            product: self.product.clone(),
            host: self.host.clone(),
            send,
            recv,
            actions: vec![],
            pending: None,
            events: vec![],
            failed: false,
            dropped: None,
            noted: std::collections::HashSet::new(),
            told: false,
            written: false,
            closing: false,
            turn: None,
            work: flow::Work::default(),
            queries: vec![],
            familiar: None,
            began: std::time::Instant::now(),
        }
    }

    async fn load(&self, key: Key) -> Result<State> {
        let bytes = self.host.load(key).await?;
        require(bytes.len() <= 512 * 1024)?;
        let mut state: State = serde_json::from_slice(&bytes).map_err(|_| Error::Invalid)?;
        // Recreate translated leads saved with an earlier sentence format.
        if state.answer.has_verdict() {
            state.answer.refresh(&state.sources, &state.request.words)?;
        }
        state.validate(key)?;
        Ok(state)
    }

    pub async fn uncertain(&self, key: Key) -> Result<bool> {
        Ok(self.load(key).await?.dispatching)
    }
    /// Also available when an uncertain effect blocks continuation.
    pub async fn history(&self, key: Key) -> Result<Vec<Activity>> {
        Ok(self.progress(key).await?.1)
    }

    /// The step of the plan each search serves, counted from 0.
    pub async fn serves(&self, key: Key) -> Result<Vec<(CardId, usize)>> {
        let saved = self.load(key).await?;
        Ok(saved
            .serves
            .iter()
            .map(|(c, n)| (*c, usize::from(*n)))
            .collect())
    }

    pub async fn progress(&self, key: Key) -> Result<(Vec<String>, Vec<Activity>)> {
        let (_, plan, steps) = self.thread_progress(key).await?;
        Ok((plan, steps))
    }

    pub async fn thread_progress(
        &self,
        key: Key,
    ) -> Result<(ResourceId, Vec<String>, Vec<Activity>)> {
        let View::Task(task) = self.product.read(key.scope(), Query::Task(key.run)).await? else {
            return Err(Error::Missing);
        };
        require(
            task.run
                && task.context.owner == Owner::Agent
                && task.context.workspace == Some(key.workspace),
        )?;
        let saved = self.load(key).await?;
        Ok((
            saved.earlier.thread.unwrap_or(key.run),
            saved.plan,
            saved.record,
        ))
    }

    /// Takes an earlier answer along: what it says, then the public pages it
    /// rests on, so that new facts are cited to those and not to it.
    async fn go_on(
        &self,
        scope: Scope,
        s: &Selection,
        earlier: &mut Earlier,
        sources: &mut Vec<Source>,
    ) -> Result<()> {
        let item = card(&self.product, scope, s.card).await?;
        let state = self.answered(scope, s.card).await?;
        earlier
            .thread
            .get_or_insert(state.earlier.thread.unwrap_or(state.key.run));
        earlier.cards.push(s.card);
        earlier.private |= state.private_outline
            || state.request.workspace
            || state.chosen().next().is_some()
            || !state.request.workflows.is_empty()
            || state.earlier.private;
        let words = state.written()?;
        if !safe(&words, MAX_EARLIER_WORDS) {
            return Ok(());
        }
        sources.push(Source {
            card: item.id,
            changed: item.changed,
            kind: item.kind,
            detail: None,
            text: words,
            page: None,
            read_ms: None,
            dated: None,
            picture: None,
            extraction: WorkArtifactId::generate(),
        });
        let mut room = MAX_EARLIER.saturating_sub(sources.iter().map(|s| s.text.len()).sum());
        for page in state.sources {
            let public = matches!(page.kind, CardKind::Page(_) | CardKind::Search(_));
            if public
                && !earlier.private
                && page.page.is_some()
                && page.text.len() <= room
                && sources.len() < MAX_SOURCES / 2
            {
                room -= page.text.len();
                sources.push(page);
            }
        }
        Ok(())
    }

    /// Resolve an answer from its actual canvas origin. No task is woken
    /// and reading it cannot invalidate a live producer.
    pub async fn document(&self, scope: Scope, id: CardId) -> Result<Document> {
        let state = self.answered(scope, id).await?;
        let outputs = state.answer.render(&state.sources, &state.request.words)?;
        Ok(Document {
            request: state.request.words,
            answer: state.answer,
            sources: state.sources,
            outputs,
        })
    }

    async fn answered(&self, scope: Scope, id: CardId) -> Result<State> {
        let workspace = scope.workspace.ok_or(Error::Invalid)?;
        let item = card(&self.product, scope, id).await?;
        let (CardKind::Answer(resource), Origin::Agent(agent)) = (item.kind, item.origin) else {
            return Err(Error::Invalid);
        };
        let CardKind::AgentSession(run) = card(&self.product, scope, agent).await?.kind else {
            return Err(Error::Missing);
        };
        let state = self
            .load(Key {
                profile: scope.profile,
                space: scope.space,
                workspace,
                run,
            })
            .await?;
        require(state.agent == agent && state.card == Some((id, resource)))?;
        Ok(state)
    }

    /// Take over a saved generation explicitly. A pending question has no
    /// surviving capability. A dispatched write needs host reconciliation.
    pub async fn resume(&self, key: Key) -> Result<Run<H>> {
        let scope = key.scope();
        // Recovery can have paused the task after the last checkpoint. Take
        // the base before validation so concurrent changes still conflict.
        let revision = self
            .product
            .snapshot(Scope {
                workspace: None,
                ..scope
            })
            .await?
            .revision;
        let View::Task(task) = self.product.read(scope, Query::Task(key.run)).await? else {
            return Err(Error::Missing);
        };
        require(
            task.run
                && task.context.owner == Owner::Agent
                && task.context.workspace == scope.workspace,
        )?;
        let state = self.load(key).await?;
        require(
            task.context.cards
                == state
                    .request
                    .selected
                    .iter()
                    .map(|s| s.card)
                    .collect::<Vec<_>>(),
        )?;
        require(
            card(&self.product, scope, state.agent).await?.kind == CardKind::AgentSession(key.run),
        )?;
        if let Some((id, resource)) = state.card {
            require(card(&self.product, scope, id).await?.kind == CardKind::Answer(resource))?;
        }
        if state.dispatching {
            return Err(Error::Unknown);
        }
        let mut run = self.attach(state);
        run.state.revision = revision;
        if !run.state.plan.is_empty() {
            run.events.push(Event::Plan(run.state.plan.clone()));
        }
        if task.state.closed() {
            if task.state != run.state.status {
                run.state.status = task.state;
                run.log(if task.state == TaskState::Done {
                    Activity::Finished
                } else {
                    Activity::Stopped
                });
            }
        } else {
            require(!run.state.status.closed())?;
            run.state.answer.clear_pause();
            run.log(Activity::Continued);
            run.save().await?;
            run.status(TaskState::Running).await?;
        }
        run.save().await?;
        Ok(run)
    }
}

enum Command {
    Pause,
    Stop,
    Correct(String),
    Decide(ResourceId, bool),
}
#[derive(Clone)]
pub struct Control(mpsc::Sender<Command>);
impl Control {
    fn send(&self, c: Command) -> Result<()> {
        self.0.try_send(c).map_err(|e| {
            if matches!(e, mpsc::error::TrySendError::Full(_)) {
                Error::Capacity
            } else {
                Error::Stale
            }
        })
    }
    pub fn pause(&self) -> Result<()> {
        self.send(Command::Pause)
    }
    pub fn stop(&self) -> Result<()> {
        self.send(Command::Stop)
    }
    pub fn correct(&self, words: String) -> Result<()> {
        require(safe(&words, 2048))?;
        self.send(Command::Correct(words))
    }
    pub fn decide(&self, id: ResourceId, allow: bool) -> Result<()> {
        self.send(Command::Decide(id, allow))
    }
}

struct Offer {
    source: Citation,
    action: Action,
}

pub struct Run<H> {
    state: State,
    host: Arc<H>,
    product: ProductService,
    actions: Vec<Offer>,
    pending: Option<(ResourceId, Offer)>,
    events: Vec<Event>,
    send: mpsc::Sender<Command>,
    recv: mpsc::Receiver<Command>,
    failed: bool,
    /// What the last publish left out, told to the lead next turn.
    dropped: Option<String>,
    /// Blocks already told what was left out of them; telling twice only
    /// starts a loop of republishing.
    noted: std::collections::HashSet<u16>,
    told: bool,
    written: bool,
    /// The answer is written; only a picture is still on its way.
    closing: bool,
    turn: Option<flow::Turn>,
    work: flow::Work,
    /// What was searched for, which also says what matters on a page.
    queries: Vec<String>,
    familiar: Option<Vec<String>>,
    began: std::time::Instant,
}

impl<H: Host + Checkpoints + 'static> Run<H> {
    /// Follow-ups share a canvas thread, but never an action grant or checkpoint.
    pub fn thread(&self) -> ResourceId {
        self.state.earlier.thread.unwrap_or(self.key().run)
    }
    pub fn key(&self) -> Key {
        self.state.key
    }
    pub fn control(&self) -> Control {
        Control(self.send.clone())
    }
    pub fn answer(&self) -> &Answer {
        &self.state.answer
    }
    pub fn answer_card(&self) -> Option<(CardId, ResourceId)> {
        self.state.card
    }
    pub fn source(&self, id: Citation) -> Result<&Source> {
        self.state.source(id)
    }
    pub fn record(&self) -> &[Activity] {
        &self.state.record
    }
    pub fn learned(&self) -> &[Learned] {
        &self.state.learned
    }
    pub fn status_now(&self) -> TaskState {
        self.state.status
    }
    pub fn outputs(&self) -> Result<BTreeMap<u16, Output>> {
        self.state
            .answer
            .render(&self.state.sources, &self.state.request.words)
    }
    fn log(&mut self, step: Activity) {
        self.state.record.push(step);
        self.events.push(Event::Step(step));
    }
    async fn save(&mut self) -> Result<()> {
        let previous = self.state.generation;
        let next = previous.checked_add(1).ok_or(Error::Capacity)?;
        self.state.generation = next;
        let encoded = encoded(&self.state).and_then(|bytes| {
            if bytes.len() <= 512 * 1024 {
                return Ok(bytes);
            }
            self.state.chat.bound(48 * 1024)?;
            encoded(&self.state)
        });
        self.state.generation = previous;
        let bytes = encoded?;
        if bytes.len() > 512 * 1024 || self.state.record.len() > 256 {
            return Err(Error::Capacity);
        }
        self.host.replace(self.key(), previous, bytes).await?;
        self.state.generation = next;
        Ok(())
    }
    async fn submit(&mut self, intent: Intent) -> Result<Operation> {
        let op = self
            .product
            .submit(self.key().scope(), self.state.revision, intent)
            .await?;
        self.state.revision = op.revision;
        Ok(op)
    }
    async fn status(&mut self, state: TaskState) -> Result<()> {
        let result = (state == TaskState::Done).then(|| {
            let blocks = self.answer().blocks();
            let outputs = self.outputs().ok();
            let mut first = None;
            let heading = blocks.iter().find_map(|block| {
                let title = match &block.part {
                    Part::Text { .. } => {
                        let text = answer::plain(
                            &block.part,
                            outputs.as_ref()?.get(&block.id)?,
                            self.answer().language(),
                        )?;
                        if let Some((title, _)) = text.split_once('\n') {
                            title.to_owned()
                        } else {
                            first.get_or_insert(text);
                            return None;
                        }
                    }
                    Part::Plan { title, .. }
                    | Part::Table { title, .. }
                    | Part::Chart { title, .. }
                    | Part::Diagram { title, .. } => title.clone(),
                    Part::Image { alt: name, .. }
                    | Part::Product { name, .. }
                    | Part::Stay { name, .. }
                    | Part::Place { name, .. }
                    | Part::Flight { carrier: name, .. }
                    | Part::DayPlan { date: name, .. }
                    | Part::MessageDraft { body: name, .. } => {
                        first.get_or_insert_with(|| name.clone());
                        return None;
                    }
                    _ => return None,
                };
                (!title.trim().is_empty()).then_some(title)
            });
            let picture = blocks.iter().find_map(|block| {
                let Part::Image { source, .. } = block.part else {
                    return None;
                };
                let CardKind::Image(id) = self.source(source).ok()?.kind else {
                    return None;
                };
                Some(id)
            });
            let computed = blocks.first().and_then(|b| match b.part {
                Part::Time { .. } | Part::Conversion { .. } => answer::plain(
                    &b.part,
                    outputs.as_ref()?.get(&b.id)?,
                    self.answer().language(),
                ),
                _ => None,
            });
            let line = heading
                .or(computed)
                .or(first)
                .unwrap_or_else(|| self.state.request.words.clone());
            ResultBoard {
                summary: line.chars().take(240).collect(),
                picture,
                pieces: vec![],
            }
        });
        self.submit(Intent::SetRun {
            run: self.key().run,
            state,
            result,
        })
        .await?;
        self.state.status = state;
        Ok(())
    }
    async fn open(&mut self, content: Open, parent: Option<CardId>) -> Result<Card> {
        let origin = parent.map_or(Origin::Agent(self.state.agent), Origin::Card);
        let op = self.submit(Intent::Open { origin, content }).await?;
        self.new_card(&op).await
    }
    async fn new_card(&mut self, op: &Operation) -> Result<Card> {
        let item = card(&self.product, self.key().scope(), opened(op)?).await?;
        self.events.push(Event::Card(item.id, item.kind.clone()));
        Ok(item)
    }

    /// Return only changed projections. A failed operation leaves the prior
    /// controls, ordering and results intact. This path has no model client.
    pub async fn rewrite(&mut self) -> Result<()> {
        require(self.state.status == TaskState::Done && !self.failed)?;
        let output = self.outputs()?;
        let (text, sources) = output
            .values()
            .find_map(|value| {
                let Output::Comparison { rows, recommended } = value else {
                    return None;
                };
                let text =
                    match recommended.and_then(|id| rows.iter().find(|r| r.name.source == id)) {
                        Some(row) => {
                            format!("With these settings, {} is the top choice.", row.name.text)
                        }
                        None => "There is no clear recommendation with these settings.".into(),
                    };
                Some((text, rows.iter().take(16).map(|r| r.name.source).collect()))
            })
            .ok_or(Error::Missing)?;
        let (id, title) = self
            .answer()
            .blocks()
            .iter()
            .find_map(|b| match &b.part {
                Part::Text { title, .. } => Some((b.id, title.clone())),
                _ => None,
            })
            .ok_or(Error::Missing)?;
        self.publish(Block {
            id,
            part: Part::Text {
                title,
                text,
                sources,
                cases: vec![],
                values: vec![],
            },
        })
        .await?;
        self.save().await
    }

    pub async fn adjust(&mut self, id: u16, n: i64) -> Result<Vec<Event>> {
        require(!self.failed && !self.state.dispatching)?;
        let mut answer = self.state.answer.clone();
        answer.set(id, n)?;
        let before = self.outputs()?;
        let after = answer.refresh(&self.state.sources, &self.state.request.words)?;
        if before == after {
            return Ok(vec![]);
        }
        let old = std::mem::replace(&mut self.state.answer, answer);
        self.failed = true;
        let count = self.state.record.len();
        if self.state.record.last() != Some(&Activity::Adjusted(id)) {
            self.state.record.push(Activity::Adjusted(id));
        }
        if let Err(e) = self.save().await {
            self.state.answer = old;
            self.state.record.truncate(count);
            return Err(e);
        }
        self.failed = false;
        Ok(changes(&old, self.answer(), &before, &after))
    }

    pub async fn advance(&mut self, model: &LeadModel) -> Result<Vec<Event>> {
        require(!self.failed && !self.state.dispatching)?;
        if !self.events.is_empty() {
            return Ok(std::mem::take(&mut self.events));
        }
        require(!self.state.status.closed())?;
        // A dropped future must be resumed from the journal, never re-polled
        // as a new call on the same live owner.
        self.failed = true;
        if let Err(e) = self.advance_inner(model).await {
            if !self.state.dispatching
                && matches!(e, Error::Model(_) | Error::Capacity | Error::Unavailable)
            {
                if !self.state.acts()
                    && self.host.reads_results()
                    && self.pages() > 0
                    && self
                        .answer()
                        .blocks()
                        .iter()
                        .all(|b| matches!(b.part, Part::Control { .. }))
                {
                    self.close_early(true).await;
                }
                self.log(Activity::Paused);
                self.save().await?;
                self.status(TaskState::Waiting).await?;
                self.save().await?;
            }
            return Err(e);
        }
        if !matches!(self.events.as_slice(), [Event::Text(_)]) {
            self.save().await?;
        }
        self.failed = false;
        Ok(std::mem::take(&mut self.events))
    }

    async fn outline(&mut self, canvas: &Canvas) -> Result<Value> {
        let pages = self.host.visible_pages(self.key());
        let share = self.state.request.workspace;
        let personal_allowed = pages.is_some()
            && !self.state.request.beside
            && self.state.request.account_site().is_none();
        let pages = pages.unwrap_or_default();
        let selected = |c: &Card| self.state.request.selected.iter().find(|s| s.card == c.id);
        let mut cards = Vec::new();
        for priority in [true, false] {
            for c in &canvas.cards {
                if cards.len() >= 32 {
                    break;
                }
                let selection = selected(c);
                let open = pages.contains(&c.id);
                if (selection.is_some() || open) != priority
                    || c.id == self.state.agent
                    || self.state.record.iter().any(|a| {
                        matches!(a, Activity::Opened(id) | Activity::Search(id) | Activity::Answer(id) if *id == c.id)
                    })
                {
                    continue;
                }
                let admitted = self.state.admits(c);
                if !admitted
                    && (!share
                        || selection.is_some()
                        || self.state.issued.is_none_or(|r| c.changed > r))
                {
                    continue;
                }
                let title = if selection.is_none_or(|s| s.quote.is_none())
                    && safe(&c.title, 256)
                    && !c.title.contains("://")
                {
                    c.title.as_str()
                } else {
                    ""
                };
                let kind = match c.kind {
                    CardKind::Page(_) => "page",
                    CardKind::Note(_) => "note",
                    CardKind::Task(_) => "task",
                    CardKind::Image(_) => "image",
                    CardKind::File(_) => "file",
                    CardKind::Search(_) => "search",
                    CardKind::Answer(_) => "answer",
                    CardKind::Calendar => "calendar",
                    CardKind::Table(_) => "table",
                    CardKind::AgentSession(_) => "agent",
                    CardKind::WorkflowBoard(_) => "workflow",
                    CardKind::Piece(_) => "piece",
                    CardKind::Objective(_) => "objective",
                    CardKind::Artifact { .. } => "artifact",
                };
                let mut item = json!({"name":title,"kind":kind});
                let read = self.state.sources.iter().position(|s| s.card == c.id);
                if let Some(index) = read {
                    item["source"] = json!(index + 1);
                }
                if admitted
                    && (read.is_none() || matches!(c.kind, CardKind::Page(_)))
                    && selection.is_none_or(|s| s.quote.is_none())
                {
                    item["card"] = json!(c.id);
                }
                if selection.is_some() {
                    item["selected"] = json!(true);
                }
                if open {
                    item["open"] = json!(true);
                }
                cards.push(item);
            }
        }
        let mut workflows = Vec::new();
        if !self.state.request.workflows.is_empty() {
            let View::Workflows(list) = self
                .product
                .read(self.key().scope(), Query::Workflows)
                .await?
            else {
                return Err(Error::Missing);
            };
            for w in list {
                if self.state.request.workflows.contains(&w.id) && safe(&w.command, 64) {
                    workflows.push(json!({"id":w.id,"command":w.command}));
                }
            }
        }
        let mut outline = json!({"cards":cards,"workflows":workflows});
        if let Some(site) = self.state.request.account_site() {
            outline["account_site"] = json!(site);
        }
        if self.state.can_name(canvas) {
            outline["unnamed"] = json!(true);
        }
        let mut personal = vec![];
        if share {
            let name = &canvas.workspace.name;
            if safe(name, 160) && !name.contains("://") {
                outline["name"] = json!(name);
            }
            let library = self
                .product
                .library(
                    self.key().scope(),
                    self.state.words().chars().take(240).collect(),
                )
                .await?;
            personal = library.skills;
            let mut knowledge = vec![];
            for k in library
                .knowledge
                .into_iter()
                .filter(|_| self.host.uses_memory())
            {
                let label = if safe(&k.page.source, 80) && !k.page.source.contains("://") {
                    k.page.source.as_str()
                } else {
                    "Workspace memory"
                };
                knowledge.push(json!({"id":k.page.id,"name":label}));
            }
            self.state.private_outline |= !cards.is_empty()
                || !knowledge.is_empty()
                || !personal.is_empty()
                || canvas.workspace.day.is_none()
                    && !name.is_empty()
                    && self.state.named.as_ref() != Some(name);
            outline["knowledge"] = json!(knowledge);
        } else if personal_allowed {
            personal = self.product.scoped_skills(self.key().scope()).await?;
            self.state.private_outline |= !personal.is_empty();
        }
        let mut skills = skills::index(&personal);
        if let Some(list) = skills.as_array_mut() {
            list.retain(|v| {
                v["name"]
                    .as_str()
                    .is_some_and(|name| self.host.uses_skill(name))
            });
        }
        outline["skills"] = skills;
        Ok(outline)
    }

    fn budget(&self) -> Result<bool> {
        let mut calls = 0;
        let mut tokens = 0u32;
        let mut cost = 0u32;
        for activity in &self.state.record {
            if let Activity::Model(usage) = activity {
                calls += 1;
                cost = cost.saturating_add(usage.cost_micro_usd);
                tokens = tokens.saturating_add(usage.model_tokens);
            }
        }
        if calls >= LIMITS.operations
            || tokens >= LIMITS.model_tokens
            || cost >= LIMITS.cost_micro_usd
            || self.state.record.len() > 220
        {
            return Err(Error::Capacity);
        }
        Ok(self.began.elapsed() >= RESEARCH_TIME
            || cost >= RESEARCH_MICROS.min(LIMITS.cost_micro_usd * 4 / 5)
            || calls + 1 >= LIMITS.operations
            || tokens >= LIMITS.model_tokens * 4 / 5
            || self.state.record.len() >= 200)
    }
}

mod flow;

mod tools;

#[cfg(test)]
mod flow_tests;
#[cfg(any(test, feature = "test-support"))]
pub(super) mod replay;
#[cfg(test)]
mod tests;
