mod account;
mod conversation;
mod made;
mod query;
mod said;
mod speech;
mod whole;
use super::model::Tool;
use super::*;
pub use said::Said;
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
    /// The way there it came with, and what the person made of it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub road: Option<Road>,
    corrections: Vec<String>,
    /// What an earlier version asked while it went on.
    #[serde(default, skip_serializing, rename = "asked")]
    _asked: serde::de::IgnoredAny,
    /// What it asked them. Until they say it nothing runs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    asks: Option<Asks>,
    agent: CardId,
    card: Option<(CardId, ResourceId)>,
    pub answer: Answer,
    pub sources: Vec<Source>,
    pub record: Vec<Activity>,
    pub learned: Vec<Learned>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    broke: Option<Broke>,
    queue: Vec<Selection>,
    /// Search results to read without opening them: search card, address.
    #[serde(default)]
    fetches: Vec<(CardId, String)>,
    /// How many of its results each search asked for.
    #[serde(default)]
    depth: Vec<(CardId, u8)>,
    /// Sites the person let this run open as them.
    #[serde(default)]
    entered: Vec<String>,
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
    /// What it did in the browser itself, as the app said it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub did: Vec<hands::Receipt>,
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
    cards: Vec<CardId>,
    pub sources: usize,
    /// It was written from the person's own cards.
    private: bool,
    /// Pages and results that were seen until then, with what they are called:
    /// each may be opened, whatever else was looked at.
    pub seen: Vec<(String, String)>,
    /// What the person typed themselves earlier in this talk.
    #[serde(default)]
    theirs: Vec<String>,
    /// What was looked at of theirs until then.
    #[serde(skip)]
    known: hands::Known,
}

/// What earlier answers may bring along, so there is room for new pages.
const MAX_EARLIER: usize = 40 * 1024;
const MAX_EARLIER_WORDS: usize = 8 * 1024;
const MAX_EARLIER_SEEN: usize = 160;
const MOST_THEIRS: usize = 16;

/// So often a run begins anew where another changed the same meanwhile.
const MOST_ANEW: usize = 3;
pub(super) const MAX_SOURCES: usize = 32;
pub(super) const MAX_FETCHES: usize = 12;
/// How long a question is worth looking into, and what that may cost, in
/// millionths of a dollar. The answer is written after it.
const RESEARCH_TIME: Duration = Duration::from_secs(100);
const RESEARCH_COST: u32 = 200_000;
/// A run with more steps than this has no room for another round.
const ROUND: usize = 140;
pub(super) const MAX_EVIDENCE: usize = 96 * 1024;
/// Stands before each question of an earlier talk.
const ASKED: &str = "Asked: ";
/// How much a person may ask at once, a long letter they paste included.
pub const MOST_WORDS: usize = 32 * 1024;
/// What one page the person attached may keep. They chose it, so it gets
/// more room than a page the run found.
pub const ATTACHED_PAGE: usize = 10 * 1024;
/// Room for all they attached; the rest stays for what the run finds.
const ATTACHED: usize = 64 * 1024;

impl State {
    pub(super) fn searches(&self) -> usize {
        self.record
            .iter()
            .filter(|a| matches!(a, Activity::Search(_)))
            .count()
    }
    /// Pages there is still room for.
    pub(super) fn evidence_room(&self) -> usize {
        let bytes = self.sources.iter().map(|s| s.text.len()).sum::<usize>();
        MAX_SOURCES
            .saturating_sub(self.sources.len())
            .min(MAX_EVIDENCE.saturating_sub(bytes) / 2048)
    }
    /// Whether the run read something in the person's own session.
    pub(super) fn visited(&self) -> bool {
        self.record
            .iter()
            .any(|a| matches!(a, Activity::Visited(_)))
    }
    /// They gave it something of theirs along, it was read signed in as them,
    /// or it opened what was kept for them. What was looked at in the browser,
    /// and what stands on the canvas by its name, is held against each search
    /// by itself.
    pub(super) fn given(&self) -> bool {
        let mut guides = self.guides.iter();
        self.request.workspace
            || self.chosen().next().is_some()
            || self.earlier.private
            || self.visited()
            || !self.request.workflows.is_empty()
            || !self.recalled.is_empty()
            || guides.any(|name| skills::guide(&[], name).is_none())
    }
    /// Whether `value` stands letter for letter in what the person typed in
    /// this talk.
    pub(super) fn typed(&self, value: &str) -> bool {
        let typed = self.request.typed.then_some(&self.request.words);
        let typed = typed.into_iter().chain(&self.earlier.theirs);
        let mut typed = typed.chain(&self.corrections);
        typed.any(|text| stands_in(text, value))
    }
    /// The same in a thing of theirs that goes along. Never a page, an answer
    /// or a search.
    pub(super) fn in_theirs(&self, value: &str) -> bool {
        let own = |s: &&Source| {
            matches!(
                s.kind,
                CardKind::Note(_) | CardKind::Task(_) | CardKind::File(_)
            ) && self.request.selected.iter().any(|c| c.card == s.card)
        };
        let mut things = self.sources.iter().filter(own);
        things.any(|s| stands_in(&s.text, value))
    }
    /// The question and the answer as plain lines.
    fn written(&self) -> Result<String> {
        self.lines(format!("{ASKED}{}\n", truncate(&self.request.words, 600).0))
    }
    /// The answer as plain lines after these.
    fn lines(&self, mut out: String) -> Result<String> {
        let outputs = self.answer.render(&self.sources, &self.request.words)?;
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
        for block in self.answer.board(false).plain() {
            if out.len() + block.len() + 1 > MAX_EARLIER_WORDS {
                break;
            }
            out.push_str(&block);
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
                let mut prior = truncate(&prior.text, room - 1).0.trim_end().to_owned();
                prior.push('\n');
                out.insert_str(0, &prior);
            }
        }
        Ok(out)
    }
    /// Every address that came from outside or stood in what it goes on from,
    /// those with a name first.
    fn seen_until_now(&self) -> Vec<(String, String)> {
        let outside = |s: &&Source| s.page.is_some() || matches!(s.kind, CardKind::Search(_));
        let sources = || self.sources.iter().filter(outside);
        let pages = sources().filter_map(|s| s.page.clone());
        let pages = pages.map(|(url, title)| (title, url));
        let lists = sources().filter(|s| s.page.is_none());
        let hits = lists.flat_map(|s| evidence::hits(&s.text));
        let hits = hits.map(|hit| (hit.title, hit.url.to_string()));
        let told = sources().flat_map(|s| hands::addresses(&s.text));
        let told = (self.tried.iter().map(String::as_str)).chain(told);
        let told = told.map(|url| (String::new(), url.to_owned()));
        let all = pages.chain(hits).chain(self.earlier.seen.iter().cloned());
        all.chain(told)
            .filter(|(_, url)| safe(url, 2048) && valid_url(url))
            .map(|(title, url)| (truncate(&title, 160).0, url))
            .collect()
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
            || self.acted()
    }
    /// Whether it did something in a page, or asked to.
    pub(super) fn acted(&self) -> bool {
        self.record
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
                    matches!(a, Activity::Opened(id) | Activity::Visited(id) | Activity::Search(id) | Activity::Note(id) if *id == card.id)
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
    /// Whether their work may be called this: in words they used themselves.
    fn may_name(&self, name: &str) -> bool {
        let words = &self.request.words;
        let copied = words.to_lowercase().contains(&name.to_lowercase());
        safe(name, 160) && (copied || answer::layout::worded(name, words))
    }

    fn validate(&self, key: Key) -> Result<()> {
        require(
            self.version == 1
                && self.key == key
                && self.generation > 0
                && self.revision > 0
                && self.named.as_ref().is_none_or(|name| self.may_name(name))
                && self.plan.len() <= 64
                && self.guides.len() <= 8
                && self.guides.iter().all(|n| safe(n, 128))
                && self.recalled.len() <= 8
                && self.plan.iter().all(|s| safe(s, 80))
                && self.record.len() <= 256
                && self.corrections.len() <= 16
                && self.asks.iter().all(Asks::valid)
                && self.sources.len() <= MAX_SOURCES
                && self.queue.len() <= MAX_CONTEXT_ITEMS
                && self.fetches.len() <= MAX_FETCHES
                && self.tried.len() <= 64
                && self.earlier.seen.len() <= MAX_EARLIER_SEEN
                && self.depth.len() <= 64
                && self.entered.len() <= 8
                && self.entered.iter().all(|s| safe(s, 256))
                && self.chat.page.len() <= 32 * 1024
                && self.serves.len() <= 64
                && self.learned.len() <= 16
                && self.corrections.iter().all(|c| safe(c, 2048)),
        )?;
        self.request.validate()?;
        for s in &self.sources {
            require(
                safe(&s.text, ATTACHED_PAGE)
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

/// `value` stands in `text` as written, not cut out of a longer word or number.
fn stands_in(text: &str, value: &str) -> bool {
    let joins = |a: Option<char>, b: Option<char>| {
        a.zip(b)
            .is_some_and(|(a, b)| a.is_ascii_alphanumeric() && b.is_ascii_alphanumeric())
    };
    !value.trim().is_empty()
        && text.match_indices(value).any(|(at, _)| {
            !joins(text[..at].chars().next_back(), value.chars().next())
                && !joins(
                    value.chars().next_back(),
                    text[at + value.len()..].chars().next(),
                )
        })
}

impl Request {
    /// What comes of it stands on the canvas, and not in a talk.
    pub(super) fn builds(&self) -> bool {
        !self.beside && !self.aside
    }

    /// They typed these words or said them aloud, for this request.
    pub(super) fn own(&self) -> bool {
        self.typed || self.spoken
    }

    // Only the person's own imperative counts. The usual effect policy and the
    // document-bound host token still decide each action.
    pub(super) fn asks_to_act(&self) -> bool {
        let lower = self.words.trim().to_lowercase();
        let words = ["please ", "can you ", "could you "]
            .iter()
            .find_map(|p| lower.strip_prefix(p))
            .unwrap_or(&lower);
        self.own()
            && matches!(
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
    /// Whether they asked for the page in front to be worked on or changed.
    /// Without that, whatever would be done there waits for their yes.
    pub(super) fn may_act(&self) -> bool {
        self.does || self.asks_to_act()
    }
    pub(super) fn validate(&self) -> Result<()> {
        require(
            safe(&self.words, MOST_WORDS)
                && (!self.beside
                    || (!self.workspace && !self.selected.is_empty() && self.workflows.is_empty()))
                && self.selected.len() <= MAX_CONTEXT_ITEMS
                && self.workflows.len() <= 16
                && self.before.len() <= MAX_CONTEXT_ITEMS
                && self.before.iter().all(|line| safe(line, 1024))
                && self.picked.as_ref().is_none_or(|p| {
                    self.beside
                        && safe(&p.selector, 2048)
                        && p.words.chars().count() <= 600
                        && (p.words.is_empty() || safe(&p.words, 2400))
                }),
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
    /// The way there, where it takes more than the answer.
    pub road: Option<Road>,
    pub sources: Vec<Source>,
    pub outputs: BTreeMap<u16, Output>,
    request: String,
    asks: Option<Asks>,
}

/// Page metadata for a product or stay. A shared page image illustrates
/// the source and need not be a photograph of this particular option.
pub struct Listing<'a> {
    pub title: &'a str,
    pub site: String,
    pub picture: Option<&'a str>,
}

impl Document {
    /// How it stands on the canvas.
    pub fn layout(&self) -> super::answer::Layout {
        let words = self.answer.their_words(&self.request);
        let layout = super::answer::Layout::of(self.answer.blocks(), &self.sources, &words);
        self.told(layout.settled(&self.answer))
    }

    /// How it stands while more of it is written.
    pub fn layout_so_far(&self) -> super::answer::Layout {
        let words = self.answer.their_words(&self.request);
        self.told(super::answer::Layout::so_far(
            self.answer.blocks(),
            &self.sources,
            &words,
        ))
    }

    fn told(&self, mut layout: super::answer::Layout) -> super::answer::Layout {
        let asks = self.asks.clone();
        layout.told = asks.and_then(|asks| Some((asks.question, asks.said?)));
        layout
    }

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
            match &block.part {
                Part::Text { .. } => {}
                Part::Written { section } => {
                    return match section {
                        Section::Title { text } | Section::Heading { text } => Some(text.clone()),
                        Section::Text { words } => Some(answer::spoken(words)),
                        Section::List { items, .. } => Some(
                            items
                                .iter()
                                .map(|w| answer::spoken(w))
                                .collect::<Vec<_>>()
                                .join("\n"),
                        ),
                        _ => None,
                    }
                }
                _ => return None,
            }
            answer::plain(
                &block.part,
                self.outputs.get(&block.id)?,
                self.answer.language(),
            )
        })
    }

    /// Shows what was changed by hand before it is kept.
    pub fn by_hand(&mut self, hand: &Hand) -> Result<()> {
        let mut next = self.answer.clone();
        next.by_hand(hand)?;
        self.outputs = next.refresh(&self.sources, &self.request)?;
        self.answer = next;
        Ok(())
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
        // Others work in the same place. Where one of them was quicker, this
        // begins from what stands there now.
        for _ in 0..MOST_ANEW {
            match self.begin(scope, request.clone(), issued).await {
                Err(Error::Stale) => {}
                begun => return begun,
            }
        }
        self.begin(scope, request, issued).await
    }

    async fn begin(&self, scope: Scope, request: Request, issued: Revision) -> Result<Run<H>> {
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
        // One that is gone by now leaves this one to begin anew.
        let after = request.after.filter(|id| {
            let asked = |c: &&Card| matches!(c.kind, CardKind::AgentSession(_));
            let there = canvas.cards.iter().filter(asked).any(|c| c.id == *id);
            there && !cards.contains(id) && cards.len() < MAX_SELECTION
        });
        cards.extend(after);
        let title = truncate(&request.words, 256).0;
        // In the chat it follows what was said before, whatever goes along.
        let follows = after.filter(|_| request.aside && !request.beside);
        let from = follows.or_else(|| cards.first().copied());
        let origin = from.map_or(Origin::Field, Origin::Card);
        let start = match request.aside {
            true => Intent::StartTalk {
                title: title.clone(),
                cards,
            },
            false => Intent::StartRun {
                owner: Owner::Agent,
                title: title.clone(),
                cards,
            },
        };
        let op = self.product.submit(scope, snapshot.revision, start).await?;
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
            let state = State::begin(
                key,
                request,
                agent,
                earlier,
                sources,
                issued.min(snapshot.revision),
                op.revision,
            );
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
        let (control, recv) = Control::bounded(8);
        Run {
            product: self.product.by(Author::Run(state.key.run)),
            state,
            host: self.host.clone(),
            control,
            recv,
            actions: vec![],
            pending: None,
            broken: 0,
            empty: 0,
            puts: 0,
            led: false,
            events: vec![],
            failed: false,
            dropped: None,
            seen_here: None,
            called: None,
            found: vec![],
            glances: 0,
            asked_for: vec![],
            needs: Default::default(),
            ways: Default::default(),
            told_open: 0,
            minded: false,
            known: vec![],
            recounted: false,
            is_line: None,
            let_down: false,
            weighed: false,
            before: None,
            headed: false,
            finds: false,
            shortened: false,
            translated: 0,
            urged: false,
            looked: 0,
            rounds: flow::ROUNDS,
            noted: std::collections::HashSet::new(),
            told: false,
            written: false,
            stands: false,
            held: false,
            unseen: false,
            closing: false,
            settled: 0,
            turn: None,
            work: flow::Work::default(),
            queries: vec![],
            familiar: None,
            opened: 0,
            began: std::time::Instant::now(),
            waited: Duration::ZERO,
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
        // The work keeps its name either way, and a name is no reason to lose
        // what was made in it.
        if state.named.as_ref().is_some_and(|n| !state.may_name(n)) {
            state.named = None;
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

    pub async fn talk(&self, key: Key) -> Result<Talk> {
        let saved = self.load(key).await?;
        Ok(Talk {
            words: saved.request.words,
            beside: saved.request.beside,
            aside: saved.request.aside,
            said: saved.corrections,
            asks: saved.asks,
            did: saved.did,
            page: saved.chat.page,
            broke: saved.broke,
        })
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
        let View::Task(task) = self.product.read(key.scope(), Query::Task(key.run)).await? else {
            return Err(Error::Missing);
        };
        // A connected program can leave a completed answer with its own
        // checkpoint. Only its history is shared. Resume still requires our run.
        let guest =
            task.context.owner == Owner::OutsideAgent(key.run) && task.state == TaskState::Done;
        require(
            task.run
                && (task.context.owner == Owner::Agent || guest)
                && task.context.workspace == Some(key.workspace),
        )?;
        let saved = self.load(key).await?;
        require(!guest || (saved.status == TaskState::Done && saved.card.is_some()))?;
        Ok((saved.plan, saved.record))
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
        earlier.cards.push(s.card);
        earlier.private |= state.given();
        for (title, url) in state.seen_until_now() {
            let known = earlier.seen.iter().any(|(_, u)| *u == url);
            if !known && earlier.seen.len() < MAX_EARLIER_SEEN {
                earlier.seen.push((title, url));
            }
        }
        let mut words = state.written()?;
        for did in state.did.iter().filter(|did| did.done) {
            let undone = if did.undone { ", taken back since" } else { "" };
            // By its id, which it still has where the thing itself is gone.
            let named = |t: &hands::Thing| {
                let id = t.is.as_ref().and_then(|is| state.chat.known.id(is));
                match id {
                    Some(id) => format!("{id} {}", t.title),
                    None => t.title.clone(),
                }
            };
            let titles = did.things.iter().map(named);
            let titles = titles.collect::<Vec<_>>().join(", ");
            let line = format!("(You did: {}: {titles}{undone})\n", did.says);
            if words.len() + line.len() < MAX_EARLIER_WORDS {
                words.push_str(&line);
            }
        }
        let asked = state.request.typed.then_some(&state.request.words);
        let typed = state.earlier.theirs.iter().chain(asked);
        earlier
            .theirs
            .extend(typed.chain(&state.corrections).cloned());
        let extra = earlier.theirs.len().saturating_sub(MOST_THEIRS);
        earlier.theirs.drain(..extra);
        earlier.known.carries(state.chat.known.clone(), &words);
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
            shown: vec![],
            entered: false,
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
            asks: state.asks,
            answer: state.answer,
            road: state.road,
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
        self.wake(key, None).await
    }

    /// Whether a program from outside does this work.
    pub async fn outside(&self, key: Key) -> Result<bool> {
        let View::Task(task) = self.product.read(key.scope(), Query::Task(key.run)).await? else {
            return Err(Error::Missing);
        };
        Ok(task.context.owner == Owner::OutsideAgent(key.run))
    }

    /// What the person changes in what such a program put up. There is nothing
    /// to wake for it.
    pub async fn by_hand(&self, key: Key, hand: &Hand) -> Result<()> {
        require(self.outside(key).await?)?;
        let mut state = self.load(key).await?;
        require(state.status.closed() && !state.dispatching)?;
        state.answer.by_hand(hand)?;
        (state.answer).refresh(&state.sources, &state.request.words)?;
        let previous = state.generation;
        state.generation += 1;
        self.host.replace(key, previous, encoded(&state)?).await
    }

    /// Goes on with what it asked before it began, or with a finished answer
    /// that they changed something about. That one changes where it stands.
    pub async fn reply(&self, key: Key, reply: Reply) -> Result<Run<H>> {
        require(safe(&reply.words, 2048) && !reply.words.trim().is_empty())?;
        self.wake(key, Some(reply)).await
    }

    async fn wake(&self, key: Key, reply: Option<Reply>) -> Result<Run<H>> {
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
        // The question it follows may stand behind what it was asked of.
        let asked = state.request.selected.iter().map(|s| s.card);
        let asked = asked.collect::<Vec<_>>();
        let behind = task.context.cards.strip_prefix(&asked[..]);
        require(behind.is_some_and(|rest| match rest {
            [] => true,
            [one] => Some(*one) == state.request.after,
            _ => false,
        }))?;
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
        let waits = run.state.asks.clone().filter(Asks::waits);
        // It may have asked something else since they looked.
        if reply.as_ref().is_some_and(|reply| reply.to != waits) {
            return Err(Error::Stale);
        }
        let waits = waits.is_some();
        let reply = reply.map(|reply| reply.words);
        if let Some(words) = reply.as_ref().filter(|_| waits) {
            // Their answer to what it asked before it began.
            require(!task.state.closed() && !run.state.status.closed())?;
            if let Some(asks) = &mut run.state.asks {
                asks.said = Some(words.clone());
                run.events.push(Event::Asks(asks.clone()));
            }
            run.take_in(words.clone());
            run.log(Activity::Corrected);
            run.save().await?;
            run.status(TaskState::Running).await?;
        } else if let Some(words) = reply {
            require(task.state == TaskState::Done && run.state.status == TaskState::Done)?;
            require(run.state.card.is_some() && !run.state.chat.messages.is_empty())?;
            if run.state.corrections.len() >= 16 || run.state.record.len() > ROUND {
                return Err(Error::Capacity);
            }
            run.take_reply(words)?;
            run.log(Activity::Corrected);
            run.save().await?;
            run.status(TaskState::Running).await?;
        } else if task.state.closed() {
            if task.state != run.state.status {
                run.state.status = task.state;
                run.log(if task.state == TaskState::Done {
                    Activity::Finished
                } else {
                    Activity::Stopped
                });
            }
        } else {
            // Without their answer there is nothing to go on with.
            require(!waits && !run.state.status.closed())?;
            run.state.answer.clear_pause();
            run.log(Activity::Continued);
            run.save().await?;
            run.status(TaskState::Running).await?;
        }
        run.save().await?;
        Ok(run)
    }
}

/// What a run that is kept here waits for the person to say.
pub fn asked(kept: &[u8]) -> Option<Asks> {
    #[derive(Deserialize)]
    struct Kept {
        asks: Option<Asks>,
    }
    let kept = serde_json::from_slice::<Kept>(kept).ok()?;
    kept.asks.filter(Asks::waits)
}

/// What the person asks of work under way.
pub enum Command {
    Pause,
    Stop,
    Correct(String),
    Decide(ResourceId, bool),
}
#[derive(Clone)]
pub struct Control {
    send: mpsc::Sender<Command>,
    interrupt: watch::Sender<Option<Halt>>,
}

#[derive(Clone, Copy)]
enum Halt {
    Pause,
    Stop,
}
impl Halt {
    fn command(self) -> Command {
        match self {
            Self::Pause => Command::Pause,
            Self::Stop => Command::Stop,
        }
    }
}

// Stopping has its own slot. It must outrank even a full queue of earlier
// instructions, including an approval that has not been dispatched.
pub struct Commands {
    input: mpsc::Receiver<Command>,
    halt: watch::Receiver<Option<Halt>>,
}
impl Commands {
    fn interruption(&self) -> Option<Command> {
        self.halt.borrow().map(Halt::command)
    }
    fn try_recv(&mut self) -> Option<Command> {
        self.interruption().or_else(|| self.input.try_recv().ok())
    }
    pub async fn recv(&mut self) -> Option<Command> {
        tokio::select! {
            biased;
            halt = self.halt.wait_for(Option::is_some) => halt.ok()?.map(Halt::command),
            next = self.input.recv() => next,
        }
    }
}
impl Control {
    /// Runs and outside programs must both hear Stop before any queued yes.
    pub fn channel() -> (Self, Commands) {
        Self::bounded(16)
    }
    fn bounded(capacity: usize) -> (Self, Commands) {
        let (send, input) = mpsc::channel(capacity);
        let (interrupt, halt) = watch::channel(None);
        (Self { send, interrupt }, Commands { input, halt })
    }
    pub fn stopping(&self) -> bool {
        self.interrupt.borrow().is_some()
    }
    fn halt(&self, halt: Halt) -> Result<()> {
        if self.interrupt.is_closed() {
            return Err(Error::Stale);
        }
        self.interrupt.send_if_modified(|current| {
            if matches!(current, Some(Halt::Stop)) {
                return false;
            }
            *current = Some(halt);
            true
        });
        Ok(())
    }
    pub(crate) fn send(&self, c: Command) -> Result<()> {
        match c {
            Command::Pause => return self.halt(Halt::Pause),
            Command::Stop => return self.halt(Halt::Stop),
            _ if self.stopping() => return Err(Error::Stale),
            _ => {}
        }
        self.send.try_send(c).map_err(|e| {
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

/// What waits for the person's yes.
enum Pending {
    Offer(Offer),
    /// Pages to open in their own session.
    Pages(Vec<String>),
    /// To be done in the browser itself.
    Here(Vec<hands::Step>),
}

pub struct Run<H> {
    state: State,
    host: Arc<H>,
    product: ProductService,
    actions: Vec<Offer>,
    pending: Option<(ResourceId, Pending)>,
    events: Vec<Event>,
    control: Control,
    recv: Commands,
    failed: bool,
    /// How often the line to the model broke while it wrote.
    broken: u8,
    /// How often nothing was left of what it wrote.
    empty: u8,
    /// What others wrote was there when it was last asked what to do next.
    led: bool,
    /// How often it did something in the browser after its time to look.
    puts: u8,
    /// What the last publish left out, told to the lead next turn.
    dropped: Option<String>,
    /// What was seen of theirs, for the one who asked.
    seen_here: Option<serde_json::Value>,
    /// What the lead would call this work, should it become any.
    called: Option<String>,
    /// What was taken from each page for the person to see, so that no two
    /// of them say the same.
    found: Vec<(Citation, String)>,
    /// How many pages were looked at for that.
    glances: usize,
    /// What the app looks for by itself, or has.
    asked_for: Vec<super::blocks::Want>,
    /// What the choice hangs on for them.
    needs: Vec<String>,
    /// The ways there are to it, first the one that is theirs, and what each
    /// of them takes.
    ways: super::ways::Ways,
    /// How often it was told that something its way takes is open.
    told_open: u8,
    /// What hangs on no page was put up beside the reading.
    minded: bool,
    /// Those parts, as they were put up.
    known: Vec<String>,
    /// It was told once that figures over its blocks stand nowhere.
    recounted: bool,
    /// Whether a line is all they want, once somebody said so.
    is_line: Option<bool>,
    /// The stronger model failed, and is not asked again.
    let_down: bool,
    /// It was read once as the person will.
    weighed: bool,
    /// How it stood before that was mended, with the words over it.
    before: Option<(Vec<super::blocks::Made>, String)>,
    /// It was told once what the sentence over a choice says.
    headed: bool,
    /// It looks for just that now.
    finds: bool,
    /// It was told once that nobody reads a page there.
    shortened: bool,
    /// How often it wrote in another language than theirs.
    translated: u8,
    /// It was told once to put up what it has before it looks further.
    urged: bool,
    /// How often it looked further once it had the first pages, and how often
    /// it may.
    looked: u8,
    rounds: u8,
    /// Blocks already told what was left out of them; telling twice only
    /// starts a loop of republishing.
    noted: std::collections::HashSet<u16>,
    told: bool,
    written: bool,
    /// They see what this turn writes. It is neither taken back nor changed.
    stands: bool,
    /// What it writes is not shown before all of it is there.
    held: bool,
    /// The page is written and waits for a second look before they see it.
    unseen: bool,
    /// The answer is written; only a second look at it is still on its way.
    closing: bool,
    /// How much of the reply being written is on the page already.
    settled: usize,
    turn: Option<flow::Turn>,
    work: flow::Work,
    /// What was searched for, which also says what matters on a page.
    queries: Vec<String>,
    familiar: Option<Vec<String>>,
    /// Results that were opened in a browser so far.
    opened: u8,
    began: std::time::Instant,
    waited: Duration,
}

impl<H: Host + Checkpoints + 'static> Run<H> {
    pub fn key(&self) -> Key {
        self.state.key
    }
    pub fn control(&self) -> Control {
        self.control.clone()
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
    /// It asked them something and does nothing before they answer.
    pub fn waits(&self) -> bool {
        self.state.status == TaskState::NeedsYou
            && self.state.asks.as_ref().is_some_and(Asks::waits)
    }
    /// Whether it may still ask: before it looked at anything, and once.
    fn may_ask(&self) -> bool {
        self.state.asks.is_none()
            && self.state.corrections.is_empty()
            && self.state.searches() == 0
            && self.pages() == 0
            && !self.stands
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
        if let Err(e) = self.state.validate(self.key()) {
            // What is written has to be read again, or it is lost.
            self.trace(|| format!("could not be read back: {e:?}"));
            #[cfg(test)]
            panic!("a run was saved that cannot be read back: {e:?}");
        }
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
        let scope = self.key().scope();
        // What only comes beside a card takes nothing from whoever changed
        // that card meanwhile.
        let adds = matches!(intent, Intent::Open { .. } | Intent::Connect { .. });
        let mut base = self.state.revision;
        let mut left = if adds { MOST_ANEW } else { 0 };
        let op = loop {
            match self.product.submit(scope, base, intent.clone()).await {
                Err(zephium_core::product::Error::Conflict) if left > 0 => left -= 1,
                done => break done?,
            }
            base = self.product.snapshot(scope).await?.revision;
        };
        self.state.revision = op.revision;
        Ok(op)
    }
    async fn status(&mut self, state: TaskState) -> Result<()> {
        if state != TaskState::Waiting {
            self.state.broke = None;
        }
        if state != TaskState::Running {
            self.state.answer.plan(vec![]);
        }
        let broke = self.state.broke.map(|broke| ResultBoard {
            shows: vec![],
            came: None,
            summary: broke.told().into(),
            picture: None,
            pieces: vec![],
        });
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
                    Part::Written { section } => match section {
                        Section::Title { text } => text.clone(),
                        Section::Text { words } => {
                            first.get_or_insert_with(|| answer::spoken(words));
                            return None;
                        }
                        _ => return None,
                    },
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
            // Parts say themselves what they came to.
            let (line, shows) = self.came_to();
            let line = line
                .or(heading)
                .or(computed)
                .or(first)
                .unwrap_or_else(|| self.state.request.words.clone());
            ResultBoard {
                shows,
                came: self.answer().came(outputs.as_ref()),
                summary: line.chars().take(240).collect(),
                picture,
                pieces: vec![],
            }
        });
        self.submit(Intent::SetRun {
            run: self.key().run,
            state,
            result: result.or(broke),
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

    /// What the person changes in the answer themselves. Nothing is read or
    /// written anew for it.
    pub async fn by_hand(&mut self, hand: &Hand) -> Result<()> {
        require(!self.failed && !self.state.dispatching && self.state.status.closed())?;
        let mut answer = self.state.answer.clone();
        answer.by_hand(hand)?;
        answer.refresh(&self.state.sources, &self.state.request.words)?;
        let old = std::mem::replace(&mut self.state.answer, answer);
        self.failed = true;
        if let Err(e) = self.save().await {
            self.state.answer = old;
            return Err(e);
        }
        self.failed = false;
        Ok(())
    }

    /// The last so many things it did were taken back.
    pub async fn undone(&mut self, many: usize) -> Result<()> {
        require(!self.failed && !self.state.dispatching && self.state.status.closed())?;
        hands::undone(&mut self.state.did, many);
        self.failed = true;
        self.save().await?;
        self.failed = false;
        Ok(())
    }

    /// The person changes the way there, or starts it as it stands.
    pub async fn on_road(&mut self, change: Travel) -> Result<()> {
        require(!self.failed && !self.state.dispatching && self.state.status.closed())?;
        let scope = self.key().scope();
        let mut road = self.state.road.clone().ok_or(Error::Missing)?;
        for (at, doer) in change.give.iter().flat_map(|(all, doer)| {
            let doer = std::iter::repeat(doer);
            all.iter().copied().zip(doer)
        }) {
            road.give(at, doer.clone())?;
            if let Some(task) = road.tasks.get(at).copied() {
                let assignment = road.legs[at].step.assignment.clone();
                let base = self.product.snapshot(scope).await?.revision;
                let edit = CanvasEdit::Planner(PlannerEdit::Assign(task, assignment));
                self.product.edit(scope, base, edit).await?;
            }
        }
        if change.begin {
            require(road.ready())?;
            road.begin(&self.product, scope).await?;
        }
        self.state.road = Some(road);
        self.failed = true;
        self.save().await?;
        self.failed = false;
        Ok(())
    }

    pub async fn advance(&mut self, model: &LeadModel) -> Result<Vec<Event>> {
        require(!self.failed && !self.state.dispatching)?;
        if !self.events.is_empty() && self.recv.interruption().is_none() {
            return Ok(std::mem::take(&mut self.events));
        }
        require(
            !self.state.status.closed() && self.state.status != TaskState::Waiting && !self.waits(),
        )?;
        // A dropped future must be resumed from the journal, never re-polled
        // as a new call on the same live owner.
        self.failed = true;
        if let Err(e) = self.advance_inner(model).await {
            if !self.state.dispatching
                && matches!(e, Error::Model(_) | Error::Capacity | Error::Unavailable)
            {
                self.settled = 0;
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
                self.state.broke = Some(Broke::of(&e));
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
        let share = self.state.request.workspace || (!self.state.request.beside && pages.is_some());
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
                        matches!(a, Activity::Opened(id) | Activity::Visited(id) | Activity::Search(id) | Activity::Answer(id) if *id == c.id)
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
                if !title.is_empty() {
                    let own = !matches!(
                        c.kind,
                        CardKind::Page(_) | CardKind::Search(_) | CardKind::Answer(_)
                    );
                    self.state.chat.known.sees(title, own);
                }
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
                    if read.is_none() {
                        item["could_not_be_read"] = json!(true);
                    }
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
        if self.state.can_name(canvas) {
            outline["unnamed"] = json!(true);
        }
        let mut personal = vec![];
        if share {
            let name = &canvas.workspace.name;
            if safe(name, 160) && !name.contains("://") {
                self.state.chat.known.sees(name, true);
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
                self.state.chat.known.sees(label, true);
                knowledge.push(json!({"id":k.page.id,"name":label}));
            }
            self.state.private_outline |= !cards.is_empty()
                || !knowledge.is_empty()
                || !personal.is_empty()
                || canvas.workspace.day.is_none()
                    && !name.is_empty()
                    && self.state.named.as_ref() != Some(name);
            outline["knowledge"] = json!(knowledge);
        }
        for own in &personal {
            let when = own.instructions.trim().lines().next().unwrap_or_default();
            self.state.chat.known.sees(&own.name, true);
            self.state.chat.known.sees(when, true);
        }
        let mut skills = skills::index(&personal, self.builds());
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

    /// What was done since they last asked. A reply to a finished answer has
    /// as much room as a question.
    fn round(&self) -> &[Activity] {
        let record = &self.state.record;
        let done = record.iter().rposition(|a| *a == Activity::Finished);
        done.map_or(record, |at| &record[at + 1..])
    }

    /// Whether looking further is over: what is known now has to do.
    fn spent(&self) -> bool {
        let cost = self.round().iter().fold(0u32, |sum, a| match a {
            Activity::Model(usage) => sum.saturating_add(usage.cost_micro_usd),
            _ => sum,
        });
        // Time the person took to answer is not time spent looking.
        self.began.elapsed().saturating_sub(self.waited) >= RESEARCH_TIME || cost >= RESEARCH_COST
    }

    fn budget(&self) -> Result<bool> {
        let mut calls = 0;
        let mut tokens = 0u32;
        let mut cost = 0u32;
        for activity in self.round() {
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
        Ok(self.spent()
            || calls + 1 >= LIMITS.operations
            || tokens >= LIMITS.model_tokens * 4 / 5
            || cost >= LIMITS.cost_micro_usd * 4 / 5
            || self.state.record.len() >= 200)
    }
}

mod flow;

mod tools;

#[cfg(test)]
mod flow_tests;
#[cfg(test)]
mod tests;

impl State {
    fn begin(
        key: Key,
        request: Request,
        agent: CardId,
        mut earlier: Earlier,
        sources: Vec<Source>,
        issued: Revision,
        revision: Revision,
    ) -> Self {
        let known = std::mem::take(&mut earlier.known);
        Self {
            version: 1,
            key,
            generation: 0,
            issued: Some(issued),
            // What they attached is read before anything is asked.
            queue: request
                .selected
                .iter()
                .filter(|s| !earlier.cards.contains(&s.card))
                .cloned()
                .collect(),
            fetches: vec![],
            depth: vec![],
            entered: vec![],
            request,
            agent,
            record: vec![Activity::Started(agent)],
            sources,
            earlier,
            answer: Answer::default(),
            card: None,
            plan: vec![],
            road: None,
            corrections: vec![],
            _asked: Default::default(),
            asks: None,
            learned: vec![],
            broke: None,
            status: TaskState::Running,
            dispatching: false,
            revision,
            refusal: None,
            chat: conversation::Conversation::knowing(known),
            draft: None,
            guides: vec![],
            recalled: vec![],
            did: vec![],
            private_outline: false,
            named: None,
            tried: vec![],
            serves: vec![],
        }
    }
}
pub(crate) mod guest;

#[cfg(test)]
#[test]
fn only_whole_words_of_theirs_are_typed() {
    let words = "Fill in Ada Lovelace, ada@example.com, born 1815. Ich heiße Jürgen";
    for value in ["Ada Lovelace", "ada@example.com", "1815", "Jürgen"] {
        assert!(stands_in(words, value), "{value}");
    }
    for value in ["Ada Byron", "ada lovelace", "181", "love", "", " "] {
        assert!(!stands_in(words, value), "{value}");
    }
}
