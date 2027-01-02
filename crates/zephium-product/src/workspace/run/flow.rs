//! One step of a run at a time, with everything that can overlap
//! overlapping: the model's calls are carried out as they arrive, pages are
//! read side by side, and a word from the person is heard between any two.
use super::conversation::Reply;
use super::*;
use crate::workspace::answer::written;
use crate::workspace::blocks;
use crate::workspace::evidence::{self, Terms, PAGE_LEAST, PAGE_ROOM};
use crate::workspace::ways::Ways;
use futures_util::future::BoxFuture;
use std::{collections::HashMap, time::Instant};
use tokio::task::JoinSet;
use zephium_core::work::model::{
    WorkModelError, WorkModelMessage, WorkModelPart, WorkModelReasoning, WorkModelRequest,
    WorkModelToolCall,
};

/// Pages opened where the person watches; the rest are read without it.
const MAX_WATCHED: usize = 3;
/// What is kept of the conversation once a model said it was too long.
const BRIEF: usize = 48 * 1024;
/// Later than this nobody waits for a line of a page.
const EARLY: Duration = Duration::from_secs(6);
/// What is read of a search that asks for no number.
const READS: usize = 3;
/// Pages one run opens in a browser because they show themselves to no reader.
const MAX_OPENED: u8 = 8;
/// So often it may do something once its time to look is over.
const MAX_PUTS: u8 = 2;
/// How often it may look further after the first pages, before a canvas.
pub(super) const ROUNDS: u8 = 2;
/// And what keeps them from acting on it: what there is, and what it costs.
const REPAIRS: u8 = 1;
/// More words than this nobody reads on a canvas.
const LONG: usize = 700;
const TOO_LONG: &str = "They have a canvas before them and read no texts there. Put what you found up in the parts it is made for, all in this turn, and then write your one sentence. If they asked for a text itself, it is a letter.";
/// Addresses one run tries before it writes from what it has.
const MAX_TRIED: usize = 60;

/// What came back of the work under way.
pub(super) enum Landed {
    /// A card read as it stands on the canvas.
    Card(Selection, Box<Card>, ReadMode, Result<Reading>),
    /// A page the run opened, read for its words.
    Page(Selection, Box<Card>, String, Found, Shown),
    Result(CardId, String, Result<Found>),
    /// A result that kept the reader out, read in a browser.
    Opened(CardId, String, Result<Found>),
    /// The answer read a second time against its pages.
    Checked(Option<(WorkUsage, Vec<model::review::Fix>)>),
    /// What was made, read once as they will read it.
    Read(Option<(WorkUsage, Option<model::eyes::Read>)>),
    /// Whether a line is all they want.
    Which(Option<(WorkUsage, bool)>),
}

/// A page that was looked at, and what was made of it.
type Glance = (CardId, Citation, Option<(WorkUsage, String)>);

/// What is in the air. Dropping it stops it; the journal names what to
/// start again.
#[derive(Default)]
pub(super) struct Work {
    pub(super) jobs: JoinSet<Landed>,
    cards: std::collections::HashSet<CardId>,
    urls: std::collections::HashSet<String>,
    pub(super) since: Option<Instant>,
    /// Results open in a browser now, with what the reader got of them, and
    /// since when the first of them is.
    pub(super) opening: HashMap<String, Option<Found>>,
    pub(super) opened: Option<Instant>,
    /// Pages that were read and are still looked at. Nobody waits for them.
    looks: JoinSet<(CardId, Citation, Shown)>,
    /// Pages just read, whose best line is still to be found. Nobody waits
    /// for that either.
    pub(super) fresh: Vec<(CardId, Citation)>,
    glances: JoinSet<Glance>,
    /// What hangs on no page, put up while the pages are read.
    pub(super) mind: JoinSet<Option<(WorkUsage, Vec<WorkModelToolCall>)>>,
    /// What the app finds out for the blocks, beside all else.
    pub(super) known: JoinSet<Vec<(blocks::Want, blocks::Got)>>,
}

impl Work {
    pub(super) fn clear(&mut self) {
        let looks = std::mem::take(&mut self.looks);
        let glances = std::mem::take(&mut self.glances);
        let known = std::mem::take(&mut self.known);
        let mind = std::mem::take(&mut self.mind);
        let fresh = std::mem::take(&mut self.fresh);
        *self = Self {
            glances,
            known,
            mind,
            fresh,
            looks,
            ..Self::default()
        };
    }
}

enum Next {
    Heard(Option<Command>),
    Call(Box<WorkModelToolCall>),
    Text(String),
    End(Result<model::Ended>),
    Landed(Box<Landed>),
    Looked(CardId, Citation, Shown),
    Glanced(Glance),
    Known(Vec<(blocks::Want, blocks::Got)>),
    Mind(Option<(WorkUsage, Vec<WorkModelToolCall>)>),
    Late,
}

/// A turn of the model, and what its calls came to so far.
pub(super) struct Turn {
    model: model::Turn,
    /// Who wrote it, for a second look at what was written.
    lead: Option<LeadModel>,
    /// The small model answers, because a line is all they want. Where it
    /// turns out to be work all the same, the stronger one begins.
    quick: bool,
    replies: Vec<Reply>,
    waiting: Vec<(usize, Block)>,
    /// The way there, offered before anything was written.
    offer: Option<(usize, WorkModelToolCall)>,
    alone: Option<Tool>,
    pub(super) received: usize,
    /// Searches that came with the beginning, for they have replies of their own.
    begun: Vec<WorkModelToolCall>,
    /// It looks something up after it had read the first pages.
    looks_on: bool,
    /// What would look further before anything stands there.
    held: Vec<(usize, WorkModelToolCall)>,
    /// It asked for something to answer from, so its words are not the answer.
    gathers: bool,
    /// A part it showed was refused.
    refused: bool,
    /// The part it showed says it all.
    complete: bool,
    /// It asks them something, and everything waits for that.
    asks: bool,
    next_text: Option<Instant>,
    last: bool,
}

/// Whether this is the beginning of real work, and not one thing that is
/// looked up or done.
fn is_work(call: &WorkModelToolCall) -> bool {
    let many = |name: &str| call.arguments[name].as_array().map_or(0, Vec::len);
    match call.name.as_str() {
        "begin" => many("parts") > 0 || many("ways") > 0,
        "ask_person" => true,
        name => blocks::is_block(name),
    }
}

/// What the beginning asks for besides its places: every search, and what
/// they can move themselves, which hangs on no page. Each runs as if it had
/// been called by itself.
fn beside_the_beginning(call: &mut WorkModelToolCall) -> Vec<WorkModelToolCall> {
    let ways = serde_json::from_value(call.arguments["ways"].clone()).unwrap_or_default();
    let searches = Ways::read(ways).searches().into_iter();
    let mut out: Vec<_> = searches.map(|args| ("web_search", args)).collect();
    let Some(all) = call.arguments.as_object_mut() else {
        return vec![];
    };
    let parts = match all.remove("parts") {
        Some(Value::Array(list)) => list,
        _ => vec![],
    };
    const CALLED: [&str; 4] = ["block", "part", "kind", "type"];
    for part in parts.iter().filter_map(Value::as_object) {
        let control = CALLED
            .iter()
            .any(|name| part.get(*name) == Some(&json!("control")));
        if control && part.contains_key("value") {
            let mut args = part.clone();
            args.retain(|name, _| name != "of" && !CALLED.contains(&&**name));
            out.push(("control", Value::Object(args)));
        }
    }
    all.insert("parts".into(), Value::Array(parts));
    let calls = out.into_iter().enumerate();
    let one = |(n, (name, arguments)): (usize, (&str, Value))| WorkModelToolCall {
        id: format!("{}_{n}", call.id),
        name: name.into(),
        arguments,
    };
    calls.map(one).collect()
}

/// A search as a person types it. What should stand there letter for letter
/// finds one page where there are ten, and "site.gov.pl" is no word at all.
fn plain_query(query: &str) -> String {
    let query = query.replace(['"', '“', '”', '„'], " ");
    let words = query.split_whitespace();
    let words = words.filter(|word| !word.strip_prefix("site.").is_some_and(|w| w.contains('.')));
    let plain = words.collect::<Vec<_>>().join(" ");
    if plain.is_empty() {
        query
    } else {
        plain
    }
}

#[test]
fn a_search_is_typed_as_a_person_types_it() {
    let plain = plain_query("site.gov.pl \"kaucja\" zwrot \"miesiąc\"");
    assert_eq!(plain, "kaucja zwrot miesiąc");
    assert_eq!(
        plain_query("site:example.org opening hours"),
        "site:example.org opening hours"
    );
}

/// The writer's second look at its own page.
async fn reread(
    writer: LeadModel,
    request: WorkModelRequest,
) -> Option<(WorkUsage, Vec<model::review::Fix>)> {
    let (usage, text) = told(writer, request, Duration::from_secs(40)).await?;
    Some((usage, model::review::second(&text)))
}

/// One reply in words, if it comes in time.
pub(super) async fn told(
    writer: LeadModel,
    request: WorkModelRequest,
    within: Duration,
) -> Option<(WorkUsage, String)> {
    let call = writer.client.call(request, &|_| {});
    let reply = tokio::time::timeout(within, call).await.ok()?.ok()?;
    let text: String = reply
        .assistant
        .iter()
        .filter_map(|p| match p {
            WorkModelPart::Text(t) => Some(t.as_str()),
            _ => None,
        })
        .collect();
    Some((call::usage(&writer.entry, reply.usage), text))
}

/// How long the slowest pages are worth waiting for.
pub(super) fn patience(pages: usize, searching: bool) -> Duration {
    let seconds = match pages {
        6.. => 3,
        3.. => 5,
        1.. => 7,
        // A page that has to be watched to be read needs longer.
        _ => 25,
    };
    Duration::from_secs(if searching { seconds.max(10) } else { seconds })
}

impl<H: Host + Checkpoints + 'static> Run<H> {
    /// One line per step for the person tuning runs: what, and how long
    /// since the run began. Never an address, a page's words or a question.
    pub(super) fn trace(&self, step: impl FnOnce() -> String) {
        #[cfg(debug_assertions)]
        if std::env::var_os("ZEPHIUM_AGENT_TRACE").is_some() {
            eprintln!("TRACE {:>6} {}", self.began.elapsed().as_millis(), step());
        }
        #[cfg(not(debug_assertions))]
        let _ = step;
    }

    /// Pages read so far, each once.
    pub(super) fn pages(&self) -> usize {
        let pages = self
            .state
            .sources
            .iter()
            .skip(self.state.earlier.sources)
            .filter(|s| s.page.is_some() && !matches!(s.kind, CardKind::Image(_)));
        if !self.state.request.beside {
            return pages.count();
        }
        pages
            .map(|s| &s.page)
            .collect::<std::collections::HashSet<_>>()
            .len()
    }

    pub(super) async fn advance_inner(&mut self, model: &LeadModel) -> Result<()> {
        if let Some(command) = self.recv.try_recv() {
            if self.control.stopping() {
                self.halt();
            }
            self.save().await?;
            return self.command(command).await;
        }
        if self.pending.is_some() {
            let asked = Instant::now();
            let command = tokio::time::timeout(
                zephium_core::work::runtime::WORK_HUMAN_WAIT,
                self.recv.recv(),
            )
            .await
            .map_err(|_| Error::Unavailable)?
            .ok_or(Error::Stale)?;
            self.waited += asked.elapsed();
            if self.control.stopping() {
                self.halt();
            }
            self.save().await?;
            return self.command(command).await;
        }
        let snapshot = self.product.snapshot(self.key().scope()).await?;
        let canvas = snapshot.canvas.ok_or(Error::Missing)?;
        require(canvas.cards.iter().any(|c| {
            c.id == self.state.agent && c.kind == CardKind::AgentSession(self.key().run)
        }))?;
        if let Some((id, resource)) = self.state.card {
            require(
                canvas
                    .cards
                    .iter()
                    .any(|c| c.id == id && c.kind == CardKind::Answer(resource)),
            )?;
        }
        // What it was told to close, move or delete is not there any more.
        let took = self.state.did.iter().any(hands::Receipt::takes_away);
        if !took
            && self
                .state
                .request
                .selected
                .iter()
                .any(|s| !canvas.cards.iter().any(|c| c.id == s.card))
        {
            return Err(Error::Stale);
        }
        self.state.revision = snapshot.revision;
        if let Some(command) = self.recv.interruption() {
            return self.command(command).await;
        }
        self.start_reads().await?;
        if let Some(command) = self.recv.interruption() {
            return self.command(command).await;
        }
        for (card, n) in std::mem::take(&mut self.work.fresh) {
            self.glance_at(card, n, model);
        }
        let ends = self.closing && !self.work.mind.is_empty();
        if self.turn.is_none() && self.work.jobs.is_empty() && !ends {
            self.work.clear();
            if std::mem::take(&mut self.closing) {
                // The second look did not come back in time.
                if self.unseen {
                    self.settle(&[]).await?;
                }
                if self.execute(Tool::Finish {}).await.is_ok() {
                    return Ok(());
                }
            }
            if self.open_what_is_named() {
                return Ok(());
            }
            if self.asks_which_it_is(model) {
                return Ok(());
            }
            self.start_turn(model, &canvas).await?;
            if !self.events.is_empty() {
                return Ok(());
            }
        }
        let late = self.late();
        let next = {
            let next_text = self.turn.as_ref().and_then(|t| t.next_text);
            let (calls, end, text) = match self.turn.as_mut() {
                Some(t) => (
                    Some(&mut t.model.calls),
                    Some(&mut t.model.end),
                    Some(&mut t.model.text),
                ),
                None => (None, None, None),
            };
            let stream = async {
                let text = text?;
                text.changed().await.ok()?;
                if let Some(at) = next_text {
                    tokio::time::sleep_until(at.into()).await;
                }
                let words = text.borrow_and_update().clone();
                safe(&words, 32768).then_some(words)
            };
            let call = async {
                match calls {
                    Some(calls) => calls.recv().await,
                    None => None,
                }
            };
            let end = async {
                match end {
                    Some(end) => match end.join_next().await {
                        Some(Ok(ended)) => ended,
                        _ => Err(Error::Unavailable),
                    },
                    None => std::future::pending().await,
                }
            };
            tokio::select! {
                biased;
                command = self.recv.recv() => Next::Heard(command),
                Some(call) = call => Next::Call(Box::new(call)),
                Some(text)=stream=>Next::Text(text),
                end = end => Next::End(end),
                Some(landed) = self.work.jobs.join_next() => match landed {
                    Ok(landed) => Next::Landed(Box::new(landed)),
                    Err(_) => Next::Late,
                },
                Some(Ok((card, n, shown))) = self.work.looks.join_next() => {
                    Next::Looked(card, n, shown)
                }
                Some(Ok(glance)) = self.work.glances.join_next() => Next::Glanced(glance),
                Some(Ok(known)) = self.work.known.join_next() => Next::Known(known),
                Some(said) = self.work.mind.join_next() => Next::Mind(said.ok().flatten()),
                () = async {
                    match late {
                        Some(at) => tokio::time::sleep_until(at.into()).await,
                        None => std::future::pending().await,
                    }
                } => Next::Late,
            }
        };
        match next {
            Next::Heard(command) => self.command(command.ok_or(Error::Stale)?).await,
            Next::Text(text) => {
                if let Some(t) = self.turn.as_mut() {
                    t.next_text = Some(Instant::now() + Duration::from_millis(32));
                }
                // Words that may still be dropped are not shown.
                if { self.turn.as_ref() }.is_some_and(|t| t.gathers || t.quick) {
                    return Ok(());
                }
                self.stream(&text).await
            }
            Next::Call(call) => {
                if is_work(&call) && self.hand_over() {
                    return Ok(());
                }
                if let Some(turn) = self.turn.as_mut() {
                    turn.quick = false;
                }
                self.call(*call).await
            }
            Next::End(end) => {
                // A few words that lay nothing out are the answer.
                let few = |ended: &model::Ended| {
                    let words = ended.assistant.iter().map(|part| match part {
                        WorkModelPart::Text(words) => words.as_str(),
                        _ => "",
                    });
                    let words: String = words.collect();
                    let is_short = !words.trim().is_empty() && words.len() <= LONG;
                    is_short && !written::composes(&words)
                };
                if !end.as_ref().is_ok_and(few) && self.hand_over() {
                    if let Ok(ended) = end {
                        self.log(Activity::Model(ended.usage));
                    }
                    return Ok(());
                }
                self.end_turn(end).await
            }
            Next::Landed(landed) => self.land(*landed).await,
            Next::Looked(card, n, shown) => self.looked(card, n, shown).await,
            Next::Glanced((card, n, said)) => {
                if let Some((usage, said)) = said {
                    self.log(Activity::Model(usage));
                    self.glanced(card, n, &said);
                }
                Ok(())
            }
            Next::Known(known) => {
                self.found_out(known);
                Ok(())
            }
            Next::Mind(said) => self.put_up_what_is_known(said).await,
            Next::Late => self.give_up_waiting().await,
        }
    }

    /// When enough is read that the slowest pages are no longer worth
    /// waiting for. The person's own cards are always waited for.
    pub(super) fn late(&self) -> Option<Instant> {
        if self.turn.is_some() || self.work.jobs.is_empty() {
            return None;
        }
        let since = self.work.since?;
        if self.work.cards.iter().any(|id| !self.public_card(*id)) {
            return None;
        }
        if self.closing {
            return Some(since + Duration::from_secs(12));
        }
        // A search still out was asked for because something is missing, and
        // so was one that no page was read from yet.
        let served = |search: CardId| {
            self.state.record.iter().any(|a| {
                matches!(a, Activity::Read(id, n) if *id == search
                    && self.state.source(*n).is_ok_and(|s| s.page.is_some()))
            })
        };
        let searching = self
            .state
            .queue
            .iter()
            .any(|q| self.state.record.contains(&Activity::Search(q.card)))
            || self
                .state
                .fetches
                .iter()
                .any(|(search, _)| !served(*search));
        let mut late = since + patience(self.pages(), searching);
        // A page that has to load whole takes longer. Where a price is wanted
        // it is mostly the one that has it.
        if let Some(opened) = self.work.opened
            && !self.work.opening.is_empty()
        {
            let matters = self.pages() < READS || self.wants_prices() && !self.has_prices();
            late = late.max(opened + Duration::from_secs(if matters { 15 } else { 6 }));
        }
        Some(late.min(self.began + self.waited + RESEARCH_TIME))
    }

    /// Two pages say what it costs where they live, so no third one is worth
    /// a long wait.
    fn has_prices(&self) -> bool {
        let home = zephium_search::Home::get();
        let home = home
            .iter()
            .flat_map(|h| h.signs.iter().chain([&h.currency]));
        let signs: Vec<_> = home.collect();
        let read = self.state.sources.iter().skip(self.state.earlier.sources);
        let says = |s: &&Source| {
            let theirs = signs.is_empty() || signs.iter().any(|sign| s.text.contains(&***sign));
            s.page.is_some() && theirs && evidence::priced(&s.text)
        };
        read.filter(says).nth(1).is_some()
    }

    /// Whether what they ask hangs on what something costs today.
    fn wants_prices(&self) -> bool {
        let mut guides = self.state.guides.iter();
        guides.any(|g| matches!(&**g, "Shop" | "Trip"))
            || evidence::priced(&self.state.words())
            || self.queries.iter().any(|q| evidence::asks_price(q))
    }

    pub(super) async fn give_up_waiting(&mut self) -> Result<()> {
        self.trace(|| format!("late, {} left behind", self.work.jobs.len()));
        self.work.clear();
        for (search, url) in std::mem::take(&mut self.state.fetches) {
            self.events
                .push(Event::Result(search, url.clone(), Fetch::Failed));
            self.tried(url);
        }
        for s in std::mem::take(&mut self.state.queue) {
            self.close_unread(s.card).await;
        }
        if self.closing {
            self.work.since = Some(Instant::now());
        }
        Ok(())
    }

    pub(super) fn tried(&mut self, url: String) {
        if self.state.tried.len() < 64 && !self.state.tried.contains(&url) {
            self.state.tried.push(url);
        }
    }

    /// Puts everything the journal names for reading to work.
    async fn start_reads(&mut self) -> Result<()> {
        for s in self.state.queue.clone() {
            if self.control.stopping() {
                return Ok(());
            }
            if self.work.cards.contains(&s.card) {
                continue;
            }
            match self.begin(s.clone()).await {
                Ok(job) => {
                    if self.control.stopping() {
                        return Ok(());
                    }
                    self.work.cards.insert(s.card);
                    self.work.jobs.spawn(job);
                }
                // A card of the run's own that went away is not missed.
                // One they attached that changed since is named as unread.
                Err(Error::Missing | Error::Invalid)
                    if !self.chosen(s.card) || !self.state.request.beside =>
                {
                    self.state.queue.retain(|q| q.card != s.card);
                }
                Err(e) => return Err(e),
            }
        }
        let key = self.key();
        for (search, url) in self.state.fetches.clone() {
            if self.control.stopping() {
                return Ok(());
            }
            if !self.work.urls.insert(url.clone()) {
                continue;
            }
            let host = self.host.clone();
            self.work.jobs.spawn(async move {
                let found = tokio::time::timeout(
                    Duration::from_secs(16),
                    host.read_result(key, Some(search), url.clone()),
                )
                .await
                .unwrap_or(Err(Error::Unavailable));
                Landed::Result(search, url, found)
            });
        }
        // Counted from the last search that came back or page asked for by
        // the model; a page in place of one that failed gets no more time.
        if !self.work.jobs.is_empty() {
            self.work.since.get_or_insert_with(Instant::now);
        }
        // Said once, when the first pages are on their way.
        if !self.told && !self.state.fetches.is_empty() {
            self.told = true;
            self.log(Activity::Reading);
        }
        Ok(())
    }

    fn public_card(&self, card: CardId) -> bool {
        self.state
            .record
            .iter()
            .any(|a| matches!(a,Activity::Opened(id)|Activity::Search(id) if *id==card))
    }
    fn chosen(&self, card: CardId) -> bool {
        self.state.request.selected.iter().any(|s| s.card == card)
    }

    /// Checks what may be read and returns the reading itself, to run
    /// beside the others.
    pub(super) async fn begin(&mut self, mut s: Selection) -> Result<BoxFuture<'static, Landed>> {
        let key = self.key();
        let item = card(&self.product, key.scope(), s.card).await?;
        let mode = if self.state.record.contains(&Activity::Visited(s.card)) {
            ReadMode::Personal
        } else if self.public_card(s.card) {
            ReadMode::Public
        } else {
            ReadMode::Workspace
        };
        // A page this run opened changes as it loads and as its neighbours
        // are placed; what it is stays the same. The person's own cards are
        // read only at the revision they chose.
        if mode != ReadMode::Workspace {
            s.changed = item.changed;
        }
        require(self.state.admits(&item) && item.changed == s.changed)?;
        if let Some(selected) = self
            .state
            .request
            .selected
            .iter()
            .find(|x| x.card == s.card)
        {
            require(selected.quote == s.quote && selected.changed == s.changed)?;
        }
        // The first read of an opened page is for its words. Reading it
        // again is for what can be done on it, which only the live page has.
        let mut words = None;
        let from = match item.origin {
            Origin::Card(id) | Origin::Search(id) | Origin::Result(id, _) => Some(id),
            _ => None,
        };
        if let CardKind::Page(id) = item.kind
            && mode == ReadMode::Public
            && !self.state.sources.iter().any(|x| x.card == s.card)
        {
            let View::Page { url, .. } = self.product.read(key.scope(), Query::Page(id)).await?
            else {
                return Err(Error::Missing);
            };
            words = Some(url);
        }
        let host = self.host.clone();
        let product = self.product.clone();
        Ok(Box::pin(async move {
            if let Some(url) = words {
                // A background snippet cannot vouch for a challenge in the live page.
                // Presentation may be waiting for another page's turn.
                // Only a background source needs it. A live read takes
                // its own turn and checks the actual document and walls.
                let background = async {
                    let result = tokio::time::timeout(
                        Duration::from_secs(10),
                        host.read_result(key, from, url.clone()),
                    )
                    .await;
                    let found = match result {
                        Ok(Ok(found)) => found,
                        // The site says there is no such page, so nobody
                        // has to look at its excuse.
                        Ok(Err(Error::Missing)) => return Err(Error::Invalid),
                        _ => return Err(Error::Unavailable),
                    };
                    if found.blocked() {
                        return Err(Error::Invalid);
                    }
                    if found.length() < PAGE_LEAST || found.hides_prices(&url) {
                        return Err(Error::Unavailable);
                    }
                    Ok(found)
                };
                let visible = async {
                    let shown = host.present(key, s.card).await;
                    if shown == Shown::Blank {
                        Err(Error::Invalid)
                    } else {
                        Ok(shown)
                    }
                };
                match tokio::try_join!(background, visible) {
                    Ok((found, shown)) => {
                        return Landed::Page(s, Box::new(item), url, found, shown)
                    }
                    Err(Error::Invalid) => {
                        return Landed::Card(s, Box::new(item), mode, Err(Error::Invalid))
                    }
                    Err(_) => {}
                }
                // Presenting the page can change its title or placement.
                // Refresh only this run's own unchanged navigation before
                // the live reader checks its revision and document epoch.
                let current = card(&product, key.scope(), s.card).await;
                let same = if let CardKind::Page(id) = item.kind {
                    matches!(product.read(key.scope(),Query::Page(id)).await,
                        Ok(View::Page {url: now,..}) if now == url)
                } else {
                    false
                };
                match current {
                    Ok(now) if same && now.kind == item.kind => s.changed = now.changed,
                    _ => return Landed::Card(s, Box::new(item), mode, Err(Error::Stale)),
                }
            }
            let read = tokio::time::timeout(
                if mode == ReadMode::Workspace {
                    zephium_core::work::runtime::WORK_HUMAN_WAIT
                } else {
                    Duration::from_secs(60)
                },
                host.read(key, mode, s.clone()),
            )
            .await
            .unwrap_or(Err(Error::Unavailable));
            Landed::Card(s, Box::new(item), mode, read)
        }))
    }

    pub(super) async fn land(&mut self, landed: Landed) -> Result<()> {
        match landed {
            Landed::Card(s, item, mode, read) => {
                self.state.queue.retain(|q| q.card != s.card);
                self.work.cards.remove(&s.card);
                let search = matches!(item.kind, CardKind::Search(_));
                self.trace(|| {
                    format!(
                        "{} {}",
                        if search { "search" } else { "card" },
                        if read.is_ok() { "read" } else { "failed" }
                    )
                });
                let origin = item.origin;
                let failed = read.is_err();
                match self.land_card(s.clone(), *item, mode, read).await {
                    // It changed while it was read.
                    Err(Error::Missing | Error::Invalid | Error::Stale)
                        if self.chosen(s.card) && !self.state.request.beside =>
                    {
                        self.log(Activity::Refused)
                    }
                    other => other?,
                }
                if failed
                    && !search
                    && mode == ReadMode::Public
                    && let Origin::Search(list) | Origin::Result(list, _) | Origin::Card(list) =
                        origin
                {
                    self.choose(list, 1).await?;
                }
                if search && mode == ReadMode::Public {
                    self.work.since = None;
                    let count = self
                        .state
                        .depth
                        .iter()
                        .find(|(id, _)| *id == s.card)
                        .map_or(READS, |(_, n)| usize::from(*n));
                    self.choose(s.card, count).await?;
                }
                Ok(())
            }
            Landed::Page(s, item, requested, found, shown) => {
                self.state.queue.retain(|q| q.card != s.card);
                self.work.cards.remove(&s.card);
                self.trace(|| "page read".into());
                let CardKind::Page(id) = item.kind else {
                    return Err(Error::Invalid);
                };
                // A page the person closed meanwhile is not read after all.
                let scope = self.key().scope();
                let Ok(View::Page { url, .. }) = self.product.read(scope, Query::Page(id)).await
                else {
                    return Ok(());
                };
                if url != requested {
                    self.tried(requested);
                    return Ok(());
                }
                // The card as it is now is what the source names.
                let Ok(item) = card(&self.product, scope, s.card).await else {
                    return Ok(());
                };
                match self.keep(item, url, found) {
                    Ok(n) => {
                        let read = Activity::Read(s.card, n);
                        self.state.record.push(read);
                        if shown != Shown::Covered {
                            self.events.push(Event::Step(read));
                        }
                        if shown == Shown::Clear {
                            let look = self.host.watch(self.key(), s.card);
                            let card = s.card;
                            let looks = &mut self.work.looks;
                            looks.spawn(async move { (card, n, look.await) });
                        }
                        self.looked(s.card, n, shown).await
                    }
                    Err(Error::Invalid | Error::Capacity) => {
                        self.close_unread(s.card).await;
                        Ok(())
                    }
                    Err(e) => Err(e),
                }
            }
            // It shows itself only to a browser, so it is opened in one, and
            // the next result is read meanwhile.
            Landed::Result(search, url, found)
                if (found.as_ref()).map_or_else(
                    |why| matches!(why, Error::Invalid | Error::Unavailable),
                    |page| {
                        !page.blocked() && (page.length() < PAGE_LEAST || page.hides_prices(&url))
                    },
                ) && self.opened < MAX_OPENED
                    && self.host.opens(&url) =>
            {
                self.trace(|| "result opened".into());
                self.opened += 1;
                self.work.opening.insert(url.clone(), found.ok());
                self.work.opened.get_or_insert_with(Instant::now);
                (self.events).push(Event::Result(search, url.clone(), Fetch::Opening));
                let (host, key) = (self.host.clone(), self.key());
                self.work.jobs.spawn(async move {
                    let read = host.open_result(key, url.clone());
                    let found = tokio::time::timeout(Duration::from_secs(40), read).await;
                    Landed::Opened(search, url, found.unwrap_or(Err(Error::Unavailable)))
                });
                self.choose(search, 1).await
            }
            Landed::Result(search, url, found) | Landed::Opened(search, url, found) => {
                self.state.fetches.retain(|(_, u)| *u != url);
                self.work.urls.remove(&url);
                let before = self.work.opening.remove(&url);
                let opened = before.is_some();
                // What the reader got of it is better than nothing.
                let found = found.or_else(|why| before.flatten().ok_or(why));
                if self.work.opening.is_empty() {
                    self.work.opened = None;
                }
                let Ok(item) = card(&self.product, self.key().scope(), search).await else {
                    return Ok(());
                };
                let kept = match found {
                    Ok(found) => self.keep(item, url.clone(), found),
                    Err(e) => Err(e),
                };
                self.trace(|| {
                    format!(
                        "{} {}",
                        if opened { "opened result" } else { "result" },
                        if kept.is_ok() { "read" } else { "not readable" }
                    )
                });
                self.tried(url.clone());
                match kept {
                    Ok(n) => {
                        self.state.record.push(Activity::Read(search, n));
                        self.events.push(Event::Result(search, url, Fetch::Read(n)));
                    }
                    Err(
                        Error::Invalid
                        | Error::Capacity
                        | Error::Unavailable
                        | Error::Consent
                        | Error::Missing,
                    ) => {
                        self.events.push(Event::Result(search, url, Fetch::Failed));
                        // Another result of the same search takes its place.
                        if !opened {
                            self.choose(search, 1).await?;
                        }
                    }
                    Err(e) => return Err(e),
                }
                Ok(())
            }
            Landed::Checked(read) => {
                let fixes = read.map(|(usage, fixes)| {
                    self.log(Activity::Model(usage));
                    fixes
                });
                self.settle(&fixes.unwrap_or_default()).await
            }
            Landed::Which(which) => {
                let is_line = which.map(|(usage, is_line)| {
                    self.log(Activity::Model(usage));
                    is_line
                });
                let is_line = is_line.unwrap_or(false);
                self.trace(|| match is_line {
                    true => "a line is all they want".into(),
                    false => "it is work, so the stronger one begins".into(),
                });
                self.is_line = Some(is_line);
                Ok(())
            }
            Landed::Read(read) => {
                let read = read.and_then(|(usage, read)| {
                    self.log(Activity::Model(usage));
                    read
                });
                let came = read.is_some();
                let words = self.state.chat.page.clone();
                let read = read.unwrap_or_default();
                self.trace(|| format!("they would read: {read:?}"));
                let ask = match self.repair(&read) {
                    Some(ask) => {
                        self.trace(|| format!("not to be acted on yet, told so: {ask}"));
                        (self.finds, self.rounds) = (true, self.looked + REPAIRS);
                        self.before = Some((self.answer().made().to_vec(), words));
                        ask
                    }
                    None => {
                        self.leave_idle_lines(&read.idle).await?;
                        if came {
                            self.leave_what_is_unknown().await?;
                        }
                        return self.settle(&[]).await;
                    }
                };
                self.closing = false;
                let ask = vec![WorkModelPart::Text(format!("{ask} {}", speech::UNSEEN))];
                (self.state.chat.messages).push(WorkModelMessage::User(ask));
                Ok(())
            }
        }
    }

    /// Looks for the line of a page that tells most of what was asked.
    fn glance_at(&mut self, card: CardId, n: Citation, model: &LeadModel) {
        /// More than these nobody reads along with.
        const MOST: usize = 12;
        if self.glances >= MOST {
            return;
        }
        let Ok(source) = self.state.source(n) else {
            return;
        };
        let title = source.page.as_ref().map_or("", |(_, title)| title);
        let boundary = zephium_agentic::PageDataBoundary::for_run(self.key().run.bytes());
        let page = boundary.evidence(model::quote::page(title, &source.text));
        let today = jiff::Zoned::now().strftime("%A, %-d %B %Y").to_string();
        let words = self.state.words();
        let request = model::quote::of_page(model, (&words, &today), page);
        let lead = model.clone();
        (self.work.glances).spawn(async move { (card, n, told(lead, request, EARLY).await) });
        self.glances += 1;
    }

    /// Shows the sentence a page was found to say.
    pub(super) fn glanced(&mut self, card: CardId, n: Citation, said: &str) {
        let Ok(source) = self.state.source(n) else {
            return;
        };
        let Some(line) = model::quote::line(said, &source.text) else {
            return;
        };
        let Some((url, title)) = source.page.clone() else {
            return;
        };
        // Two pages with the same words tell it once.
        if !self.found.iter().any(|(_, said)| *said == line) {
            self.found.push((n, line.clone()));
            self.events.push(Event::Finding(card, url, title, line));
        }
    }

    /// What a look at a page it read has shown.
    async fn looked(&mut self, card: CardId, n: Citation, shown: Shown) -> Result<()> {
        match shown {
            Shown::Refused => self.log(Activity::Refusing),
            // What a person can't see is no page to show them.
            Shown::Covered | Shown::Blank => self.unseen(card, n, shown == Shown::Covered).await?,
            Shown::Clear => {}
        }
        Ok(())
    }

    /// Keeps a page as evidence: the part of it the question is about.
    fn keep(&mut self, item: Card, url: String, found: Found) -> Result<Citation> {
        let parsed = url::Url::parse(&url).map_err(|_| Error::Invalid)?;
        if found.blocked()
            || matches!(item.kind, CardKind::Page(_)) && access_challenge(&item.title, "")
            || self.read_already(&parsed)
        {
            return Err(Error::Invalid);
        }
        let words = self.state.words();
        let queries: Vec<&str> = self.queries.iter().map(String::as_str).collect();
        let terms = Terms::new(std::iter::once(words.as_str()).chain(queries));
        let text = evidence::cut(&found.passages, &terms, PAGE_ROOM);
        if text.len() < PAGE_LEAST {
            return Err(Error::Invalid);
        }
        let is_found = matches!(item.kind, CardKind::Search(_))
            || matches!(item.origin, Origin::Search(_) | Origin::Result(..));
        if is_found && !terms.meets(&found.title, &text) {
            self.trace(|| format!("{} is about something else", found.title));
            return Err(Error::Invalid);
        }
        // The same article under another address is one source.
        let opening = |t: &str| t.lines().take(6).collect::<String>();
        let same = (self.state.sources.iter())
            .position(|s| s.page.is_some() && opening(&s.text) == opening(&text));
        let host = parsed.host_str().ok_or(Error::Invalid)?;
        let title = truncate(
            &zephium_search::page_title(&found.title),
            MAX_CONTEXT_TAB_TITLE_BYTES,
        )
        .0;
        let title = if safe(&title, MAX_CONTEXT_TAB_TITLE_BYTES) {
            title
        } else {
            host.to_owned()
        };
        if let Some(at) = same {
            // The one they can watch stands for both.
            let source = &mut self.state.sources[at];
            let page = |kind: &CardKind| matches!(kind, CardKind::Page(_));
            require(page(&item.kind) && !page(&source.kind))?;
            (source.card, source.changed, source.kind) = (item.id, item.changed, item.kind);
            source.page = Some((url.clone(), title.clone()));
            let n = Citation::try_from(at + 1).map_err(|_| Error::Capacity)?;
            if let Some((_, found)) = self.found.iter().find(|f| f.0 == n) {
                let found = Event::Finding(item.id, url, title, found.clone());
                self.events.push(found);
            }
            return Ok(n);
        }
        let n = self.evidence(item, text, Some((url, title)), None)?;
        if let Some(source) = self.state.sources.last_mut() {
            source.dated = found.dated.filter(|d| safe(d, 16));
            source.picture = found.picture.filter(|u| safe(u, 4096) && valid_url(u));
            let told = |shown: &Pictured| {
                safe(&shown.under, 1024)
                    && safe(&shown.says, 1024)
                    && safe(&shown.url, 4096)
                    && valid_url(&shown.url)
            };
            source.shown = found.shown.into_iter().filter(told).collect();
        }
        Ok(n)
    }

    /// Reads on from a search: its best results that were not tried yet,
    /// the first where the person can watch.
    async fn choose(&mut self, search: CardId, most: usize) -> Result<()> {
        if !self.host.reads_results() || self.state.status != TaskState::Running {
            return Ok(());
        }
        let Some(list) = self
            .state
            .sources
            .iter()
            .find(|s| s.card == search && s.page.is_none())
        else {
            return Ok(());
        };
        let opened = self.opened_pages().await?;
        let busy = self.state.fetches.len() + self.state.queue.len();
        let room = self
            .state
            .evidence_room()
            .saturating_sub(busy)
            .min(MAX_FETCHES.saturating_sub(self.state.fetches.len()))
            .min(MAX_TRIED.saturating_sub(self.state.tried.len() + busy))
            .min(most);
        if room == 0 || self.spent() {
            return Ok(());
        }
        let taken: Vec<url::Url> = self
            .state
            .tried
            .iter()
            .chain(self.state.fetches.iter().map(|(_, u)| u))
            .chain(opened.iter().map(|(_, u)| u))
            .chain(
                self.state
                    .sources
                    .iter()
                    .filter_map(|s| s.page.as_ref().map(|(u, _)| u)),
            )
            .filter_map(|u| url::Url::parse(u).ok())
            .collect();
        let words = self.state.words();
        let terms = self.terms_of(search).unwrap_or_else(|| {
            let queries = self.queries.iter().map(String::as_str);
            Terms::new(std::iter::once(words.as_str()).chain(queries))
        });
        let hits = evidence::hits(&list.text);
        if hits.is_empty() {
            return Ok(());
        }
        if self.familiar.is_none() && self.host.uses_memory() {
            let sites = self.host.familiar_sites(self.key());
            self.familiar = Some(
                tokio::time::timeout(Duration::from_millis(100), sites)
                    .await
                    .unwrap_or_default(),
            );
        }
        let familiar = self.familiar.as_deref().unwrap_or_default();
        let next = evidence::choose(&hits, &terms, familiar, &taken, room);
        let mut watched = opened.len();
        for url in next {
            let url = String::from(url);
            self.reads_for(search, &url);
            if watched < MAX_WATCHED
                && !self.state.request.aside
                && most > 1
                && watched < self.state.searches()
            {
                let tool = Tool::WebFetch {
                    url: url.clone(),
                    parent: Some(search),
                };
                watched += 1;
                if self.execute(tool).await.is_ok() {
                    continue;
                }
            }
            self.events
                .push(Event::Result(search, url.clone(), Fetch::Reading));
            self.state.fetches.push((search, url));
        }
        take_why();
        Ok(())
    }

    /// The next request, with everything said so far.
    pub(super) fn request(&self, model: &LeadModel, last: bool) -> (LeadModel, WorkModelRequest) {
        model::turn(
            model,
            self.state.chat.messages.clone(),
            &model::Offered {
                pages: self.pages(),
                results: self.host.reads_results(),
                unnamed: self.state.chat.unnamed,
                memories: !self.state.chat.memories.is_empty(),
                own_skills: !self.state.chat.closed.is_empty(),
                others: !self.state.chat.others.is_empty(),
                hands: self.host.has_hands() && self.state.request.typed,
                acts: !self.actions.is_empty(),
                last,
                stronger: self.state.chat.stronger,
                says: self.only_says(),
                from_itself: self.builds()
                    && self.pages() == 0
                    && !self.answer().planned().is_empty(),
            },
            &self.state.request,
        )
    }

    /// The stronger model, where it may see what this run knows: what is the
    /// person's own stays with the house they talk to. One that failed is not
    /// asked again, and no third takes its place.
    fn stronger<'a>(&self, lead: &'a LeadModel) -> Option<&'a LeadModel> {
        let may = !self.let_down && (!self.private() || lead.same_house);
        lead.page.as_deref().filter(|_| may)
    }

    /// Who goes on. The small model answers what is quick. What stands on a
    /// canvas is planned, looked up and written by the stronger one, and so is
    /// a question that took more than one search, which is one to weigh.
    fn writer<'a>(&mut self, lead: &'a LeadModel) -> &'a LeadModel {
        let stronger = self.stronger(lead).filter(|_| {
            let weighs = self.state.searches() > 1 && self.pages() > 1;
            let makes = self.has_made()
                || !self.answer().planned().is_empty()
                || self.is_line == Some(false);
            weighs || self.builds() && makes
        });
        if std::mem::replace(&mut self.state.chat.stronger, stronger.is_some())
            != stronger.is_some()
        {
            // What one model thought is no use to the other.
            for m in &mut self.state.chat.messages {
                if let WorkModelMessage::Assistant(parts) = m {
                    parts.retain(|p| !matches!(p, WorkModelPart::Replay(_)));
                }
            }
        }
        stronger.unwrap_or(lead)
    }

    /// Nothing was looked up or said yet, and there are two who could begin.
    fn is_fresh(&self, lead: &LeadModel) -> bool {
        self.builds()
            && self.stronger(lead).is_some()
            && self.pages() == 0
            && self.state.searches() == 0
            && !self.has_answer()
    }

    /// Nobody knows yet whether a line does or it is work, and a model that is
    /// stopped half way has been paid for all the same. So that is asked first,
    /// in one word, and then one of the two begins.
    fn asks_which_it_is(&mut self, lead: &LeadModel) -> bool {
        const WITHIN: Duration = Duration::from_millis(1500);
        if self.is_line.is_some() || self.state.chat.conclude || !self.is_fresh(lead) {
            return false;
        }
        let asked = self.state.sources.iter().find_map(|source| {
            let at = source.text.rfind(ASKED)? + ASKED.len();
            source.text[at..].lines().next().map(str::to_owned)
        });
        let before = asked.unwrap_or_default();
        let request = model::which::of(lead, &self.state.request.words, &before);
        let lead = lead.clone();
        self.work.jobs.spawn(async move {
            let said = told(lead, request, WITHIN).await;
            Landed::Which(said.map(|(usage, said)| (usage, model::which::is_line(&said))))
        });
        true
    }

    /// The stronger model takes it from the start.
    fn hand_over(&mut self) -> bool {
        if !self.turn.as_ref().is_some_and(|turn| turn.quick) {
            return false;
        }
        self.turn = None;
        self.is_line = Some(false);
        self.trace(|| "it is work after all, so the stronger one begins".into());
        true
    }

    async fn start_turn(&mut self, model: &LeadModel, canvas: &Canvas) -> Result<()> {
        self.conversation(canvas).await?;
        if let Some(command) = self.recv.interruption() {
            return self.command(command).await;
        }
        let pages = self.pages();
        let near_limit = match self.budget() {
            Ok(near_limit) => near_limit,
            Err(_) if self.has_answer() => return self.complete().await,
            Err(e) => return Err(e),
        };
        let last = self.state.chat.conclude || near_limit;
        if last {
            let instruction = "The time to look is over. Write the whole answer now from what was gathered, and say what is still open.";
            self.state
                .chat
                .messages
                .push(WorkModelMessage::User(vec![WorkModelPart::Text(
                    instruction.into(),
                )]));
        }
        let quick = self.is_line == Some(true) && self.is_fresh(model) && !last;
        let model = self.writer(model).clone();
        let (model, request) = self.request(&model, last);
        self.led = self.state.chat.known.outside
            || self.state.searches() > 0
            || !self.state.sources.is_empty();
        let host = self.host.clone();
        if pages > 0
            && matches!(
                self.state.record.last(),
                Some(Activity::Read(..) | Activity::Declining)
            )
        {
            self.events.push(Event::Step(Activity::Considering));
        }
        self.state.chat.first = self.state.sources.len();
        self.state.chat.since = self.state.record.len();
        (self.settled, self.stands, self.held) = (0, false, false);
        self.turn = Some(Turn {
            lead: Some(model.clone()),
            quick,
            model: model::start(&model, request, move || {
                if pages == 0 {
                    host.responding();
                }
            }),
            replies: vec![],
            waiting: vec![],
            offer: None,
            alone: None,
            received: 0,
            begun: vec![],
            looks_on: false,
            held: vec![],
            gathers: false,
            refused: false,
            complete: false,
            asks: false,
            next_text: None,
            last,
        });
        Ok(())
    }

    async fn call(&mut self, mut call: WorkModelToolCall) -> Result<()> {
        let Some(mut turn) = self.turn.take() else {
            return Ok(());
        };
        turn.received += 1;
        // What is looked up from the beginning runs as if each search had
        // been called by itself beside it.
        let mut beside = vec![];
        let again = call.name == "begin"
            && (self.state.searches() > 0 || !self.answer().planned().is_empty());
        if call.name == "begin" {
            beside = beside_the_beginning(&mut call);
        }
        if call.name == "web_search"
            && let Some(query) = call.arguments["query"].as_str()
        {
            call.arguments["query"] = json!(plain_query(query));
        }
        let mut reply = Reply {
            id: call.id.clone(),
            body: json!("Done"),
            ..Default::default()
        };
        // What was found may still be put where they wanted it.
        let puts = call.name == "do_here" && self.puts < MAX_PUTS;
        if turn.last && !puts
            || turn.replies.len() >= model::MAX_CALLS
            || !safe(&call.id, 256)
            || !safe(&call.name, 64)
            || turn.replies.iter().any(|r| r.id == call.id)
        {
            self.turn = Some(turn);
            return Ok(());
        }
        if let Some(index) = call.arguments["card"]
            .as_str()
            .and_then(|s| s.strip_prefix("card"))
            .and_then(|s| s.parse::<usize>().ok())
            && let Some(id) = self.state.chat.cards.get(index.wrapping_sub(1))
        {
            call.arguments["card"] = json!(id);
        }
        if call.name.starts_with("show_")
            && call.arguments.is_object()
            && call.arguments["id"]
                .as_u64()
                .is_none_or(|id| !(1..=99).contains(&id))
        {
            let id = (1..=99)
                .find(|n| !self.answer().blocks().iter().any(|b| b.id == *n))
                .unwrap_or(100);
            call.arguments["id"] = json!(id);
        }
        let shows = call.name.starts_with("show_");
        if again {
            match beside.is_empty() {
                true => reply.refuse("It has begun. Put the parts up as you have them, and look up what is missing with web_search."),
                false => reply.body = json!("It had begun. What you look for with this runs."),
            }
            turn.begun.extend(beside.iter().cloned());
            turn.replies.push(reply);
            self.turn = Some(turn);
            for call in beside {
                Box::pin(self.call(call)).await?;
            }
            return Ok(());
        }
        if turn.asks {
            // Nothing is done beside a question.
            reply.refuse("They were asked first. Wait for what they say.");
            turn.replies.push(reply);
            self.turn = Some(turn);
            return Ok(());
        }
        if call.name == "propose_plan" && turn.offer.is_none() {
            // Whether the answer comes with it shows once the turn is over.
            turn.offer = Some((turn.replies.len(), call));
            turn.replies.push(reply);
            self.turn = Some(turn);
            return Ok(());
        }
        let looks = matches!(
            call.name.as_str(),
            "web_search"
                | "read_results"
                | "web_fetch"
                | "visit_site"
                | "read"
                | "skill"
                | "recall"
        );
        if self.stands && looks {
            reply.refuse("They are reading your answer already, and it stays as it is. End here.");
            turn.replies.push(reply);
            self.turn = Some(turn);
            return Ok(());
        }
        // They wait before empty places. What the pages carry comes first,
        // and what is looked up besides runs beside it.
        let looks_on = self.builds()
            && self.pages() > 1
            && matches!(
                call.name.as_str(),
                "web_search" | "read_results" | "web_fetch"
            );
        if looks_on && self.looked >= self.rounds {
            reply.refuse("You have looked twice, and they wait. What you have is what there is: put up what is still missing from it, leave out what no page gives, and end.");
            turn.gathers = true;
            turn.replies.push(reply);
            self.turn = Some(turn);
            return Ok(());
        }
        turn.looks_on |= looks_on;
        if looks_on && !self.stands_something() && !self.urged {
            turn.gathers = true;
            turn.held.push((turn.replies.len(), call));
            turn.replies.push(reply);
            self.turn = Some(turn);
            return Ok(());
        }
        // What was written so far was a word on the way to it.
        let named = matches!(
            call.name.as_str(),
            "name_workspace" | "ask_person" | "put_on_canvas" | "tell_work"
        );
        turn.gathers |= !(shows || named || self.stands);
        let complete = shows
            && call
                .arguments
                .as_object_mut()
                .and_then(|a| a.remove("complete"))
                == Some(Value::Bool(true))
            // Once pages were read, a figure still wants the answer in words.
            && self.pages() == 0;
        match model::parse(call) {
            Err(reason) => reply.refuse(&reason),
            Ok(t @ (Tool::Use { .. } | Tool::Workflow { .. })) => {
                turn.alone = Some(t);
                reply.action = true;
            }
            Ok(Tool::Publish { block }) => {
                self.carry(
                    Tool::Publish {
                        block: block.clone(),
                    },
                    &mut reply,
                )
                .await?;
                if reply.error
                    && reply
                        .body
                        .as_str()
                        .is_some_and(|s| s.contains("is not published"))
                {
                    reply.error = false;
                    turn.waiting.push((turn.replies.len(), block));
                }
            }
            Ok(t @ Tool::AskPerson { .. }) => {
                self.carry(t, &mut reply).await?;
                turn.asks = !reply.error;
            }
            Ok(t) => self.carry(t, &mut reply).await?,
        }
        turn.refused |= shows && reply.error;
        turn.complete |= complete && !reply.error;
        turn.replies.push(reply);
        if self.stands_something() {
            self.look_further(&mut turn).await?;
        }
        turn.begun.extend(beside.iter().cloned());
        self.turn = Some(turn);
        for call in beside {
            Box::pin(self.call(call)).await?;
        }
        Ok(())
    }

    /// Looks up what was held back until something stood there.
    async fn look_further(&mut self, turn: &mut Turn) -> Result<()> {
        for (at, call) in std::mem::take(&mut turn.held) {
            let reply = &mut turn.replies[at];
            match model::parse(call) {
                Ok(tool) => self.carry(tool, reply).await?,
                Err(reason) => reply.refuse(&reason),
            }
        }
        Ok(())
    }

    pub(super) async fn carry(&mut self, tool: Tool, r: &mut Reply) -> Result<()> {
        let name = tool.name();
        let done = self.carried(tool, r).await;
        self.trace(|| match r.error {
            true => format!("{name} refused: {}", r.body),
            false => format!("{name} taken"),
        });
        done
    }

    async fn carried(&mut self, tool: Tool, r: &mut Reply) -> Result<()> {
        let at = self.state.record.len();
        let name = tool.name();
        let mut inspect = false;
        let mut computed = None;
        match &tool {
            Tool::Skill { .. } | Tool::Recall { .. } => inspect = true,
            Tool::WebSearch { query, .. } => {
                self.trace(|| format!("looks for {query}"));
                r.site = query
                    .split_whitespace()
                    .find_map(|s| s.strip_prefix("site:"))
                    .and_then(|s| s.split('/').next())
                    .map(str::to_ascii_lowercase)
            }
            Tool::Read { card } => r.card = Some(*card),
            Tool::VisitSite { .. } => r.visit = true,
            Tool::ProposePlan { .. } => {
                r.body = json!("The steps stand beside your answer now. Repeat none of them there, and write no list of things to do.");
            }
            Tool::AskPerson { .. } => {
                r.body = json!("They were asked. What they say comes next.");
            }
            Tool::DoHere { .. } | Tool::Restyle { .. } => r.did = Some(self.state.did.len()),
            Tool::PutOnCanvas {} => {
                r.body = json!("Your answer stands on their canvas, and the chat points to it.");
            }
            Tool::TellWork { .. } => {
                r.body = json!("It has heard them and takes it in. Say so in one short sentence, in their language, and end.");
            }
            Tool::ReadResults { urls } => r.more = urls.clone(),
            Tool::Publish { block } => {
                if !matches!(block.part, Part::Control { .. })
                    && let Some(existing) =
                        self.answer().blocks().iter().find(|b| b.part == block.part)
                {
                    r.body = json!({"already_shown":existing.id});
                    return Ok(());
                }
                r.body = json!({"shown":block.id});
                if matches!(
                    block.part,
                    Part::Conversion { .. }
                        | Part::Time { .. }
                        | Part::Table { .. }
                        | Part::Chart { .. }
                ) {
                    computed = Some(block.id);
                }
            }
            _ => {}
        }
        take_why();
        self.dropped = None;
        match self.execute(tool).await {
            Ok(()) => {
                if let Some(reason) = self.dropped.take() {
                    r.refuse(&reason);
                }
                if let Some(seen) = self.seen_here.take() {
                    r.body = seen;
                }
                if !r.error
                    && let Some(id) = computed
                    && let Some(b) = self.answer().blocks().iter().find(|b| b.id == id)
                    && let Some(s) = self
                        .outputs()?
                        .get(&id)
                        .and_then(|o| answer::plain(&b.part, o, self.answer().language()))
                {
                    r.body["result"] = json!(truncate(&s, 400).0);
                }
                if inspect {
                    let library = if self.state.request.workspace
                        || self.host.visible_pages(self.key()).is_some()
                    {
                        Some(
                            self.product
                                .library(
                                    self.key().scope(),
                                    self.state.words().chars().take(240).collect(),
                                )
                                .await?,
                        )
                    } else {
                        None
                    };
                    let body = if name == "skill" {
                        let personal = library
                            .as_ref()
                            .map(|l| l.skills.as_slice())
                            .unwrap_or_default();
                        self.state
                            .guides
                            .last()
                            .filter(|n| self.host.uses_skill(n))
                            .and_then(|n| {
                                let body = skills::guide(personal, n);
                                // One of their own may bear the name of ours.
                                if skills::guide(&[], n) != body {
                                    let known = &mut self.state.chat.known;
                                    known.sees(body.unwrap_or_default(), true);
                                }
                                body
                            })
                    } else {
                        library
                            .as_ref()
                            .filter(|_| self.host.uses_memory())
                            .and_then(|l| {
                                l.knowledge
                                    .iter()
                                    .find(|k| Some(&k.page.id) == self.state.recalled.last())
                                    .map(|k| k.page.text.as_str())
                            })
                    };
                    if let Some(body) = body {
                        r.body = json!(body);
                    } else {
                        r.refuse("Unavailable in this workspace.");
                    }
                }
                for a in &self.state.record[at..] {
                    match a {
                        Activity::Opened(id) | Activity::Search(id) => r.card = Some(*id),
                        Activity::Refused => r.refuse("Already attempted or unavailable."),
                        Activity::Note(_) | Activity::Arranged(_) => r.body = json!({"receipt":a}),
                        _ => {}
                    }
                }
            }
            Err(Error::Invalid | Error::Capacity) if !self.state.dispatching => {
                r.refuse(&take_why().unwrap_or_else(|| {
                    format!("{name} unavailable: check the inputs and evidence or answer in words.")
                }));
            }
            Err(e) => return Err(e),
        }
        Ok(())
    }

    async fn end_turn(&mut self, ended: Result<model::Ended>) -> Result<()> {
        while let Some(call) = self
            .turn
            .as_mut()
            .and_then(|t| t.model.calls.try_recv().ok())
        {
            if let Some(command) = self.recv.interruption() {
                return self.command(command).await;
            }
            self.call(call).await?;
        }
        let Some(mut turn) = self.turn.take() else {
            return Ok(());
        };
        let partial = turn.model.text.borrow().clone();
        if self.stands {
            self.events.push(Event::Text(String::new()));
        }
        let ended = match ended {
            Ok(e) => e,
            // The one they talk to goes on by itself.
            Err(Error::Model(_) | Error::Unavailable)
                if self.state.chat.stronger && !self.let_down =>
            {
                self.trace(|| "the stronger one failed, so the other goes on".into());
                self.let_down = true;
                return Ok(());
            }
            Err(e) => {
                let interrupted = turn.received == 0 && safe(&partial, 32768);
                let whole = !self.state.chat.renews;
                if interrupted && !partial.is_empty() {
                    self.state
                        .chat
                        .messages
                        .push(WorkModelMessage::Assistant(vec![WorkModelPart::Text(
                            partial.clone(),
                        )]));
                }
                // A line that breaks off is no reason to leave half an answer.
                let again = interrupted && self.broken < 2;
                self.broken += u8::from(interrupted);
                if (!turn.last || again)
                    && (interrupted || self.pages() > 0)
                    && matches!(
                        e,
                        Error::Unavailable
                            | Error::Model(
                                WorkModelError::Protocol
                                    | WorkModelError::Network
                                    | WorkModelError::ContextTooLong
                            )
                    )
                {
                    if matches!(e, Error::Model(WorkModelError::ContextTooLong)) {
                        // The next try is no longer than what surely fits.
                        self.state.chat.bound(BRIEF)?;
                    }
                    self.state.chat.conclude = true;
                    return Ok(());
                }
                if interrupted && whole && !partial.trim().is_empty() {
                    self.show(&partial).await?;
                }
                // The one from before their reply is no answer to it.
                if self.has_answer() && whole {
                    return self.complete().await;
                }
                return Err(e);
            }
        };
        self.log(Activity::Model(ended.usage));
        self.trace(|| {
            format!(
                "{} in, {} cached, {} out",
                ended.tokens.input_tokens,
                ended.tokens.cached_input_tokens,
                ended.tokens.output_tokens
            )
        });
        for (i, block) in turn.waiting {
            self.carry(Tool::Publish { block }, &mut turn.replies[i])
                .await?;
        }
        for reply in turn.replies.iter().filter(|reply| reply.error) {
            self.trace(|| format!("refused: {}", reply.body));
        }
        self.looked += u8::from(turn.looks_on && turn.held.is_empty());
        self.finds &= !turn.looks_on;
        if !turn.held.is_empty() {
            self.urged = true;
            self.trace(|| "nothing stood there yet, told so".into());
            for (at, _) in std::mem::take(&mut turn.held) {
                turn.replies[at].refuse("They have waited and nothing stands there yet. First put up what these pages carry, in this turn, with the amounts they give; after it, in the same turn, look for what is still missing.");
            }
        }
        let text = ended
            .assistant
            .iter()
            .filter_map(|p| {
                if let WorkModelPart::Text(t) = p {
                    Some(t.as_str())
                } else {
                    None
                }
            })
            .collect::<String>();
        // Stream deltas preview a turn. A tool call can replace that draft
        // entirely, including when it published the answer itself.
        let text = if text.is_empty() && turn.received == 0 {
            partial
        } else {
            text
        };
        let text = self.over_blocks(&text);
        let text = text.as_str();
        // Words beside a search announce it. The answer is what is written
        // once nothing more is asked for.
        let answers = !turn.gathers && !turn.asks && !text.trim().is_empty();
        let silent = !answers && turn.replies.is_empty();
        let bare = answers
            && !self.has_made()
            && !turn.last
            && !self.stands
            && self.unread()
            && written::composes(text);
        // Nobody has seen it yet, so it can still be sent back.
        let hidden = !self.stands && !turn.last && !turn.refused && !bare;
        let cut = ended.cut && hidden;
        let mut back = None;
        let mut second = None;
        let mut reads = false;
        let long = answers && self.builds() && !self.has_made() && text.len() > LONG;
        if long && hidden && !std::mem::replace(&mut self.shortened, true) {
            self.trace(|| "a text on the canvas, told so".into());
            back = Some(speech::Back::Again(format!(
                "{TOO_LONG} {}",
                speech::UNSEEN
            )));
        } else if self.has_made() {
            if answers && let Some(words) = self.keep_the_better(text).await? {
                self.show(&words).await?;
            } else if answers {
                self.take_the_named(text).await?;
                if let Some(open) = hidden.then(|| self.way_is_open()).flatten() {
                    back = Some(speech::Back::Open(format!("{open} {}", speech::UNSEEN)));
                } else if let Some(wrong) = hidden.then(|| self.wrong_words(text)).flatten() {
                    back = Some(speech::Back::Again(format!("{wrong} {}", speech::UNSEEN)));
                } else {
                    // They have it while it is read once more as they will.
                    self.show(text).await?;
                    reads = self.pages() > 0
                        && !self.spent()
                        && !std::mem::replace(&mut self.weighed, true);
                }
            }
        } else if (answers || silent) && !bare && !cut {
            let draft = self.draft(text)?;
            back = self
                .sent_back(&draft, text, true)
                .filter(|_| hidden && (answers || !self.has_answer()));
            if back.is_none() && answers {
                second = self.second_reading(&draft).filter(|_| !turn.last);
                match second {
                    Some(_) => self.keeps(text),
                    None => self.show(text).await?,
                }
            }
        }
        if let Some((i, call)) = turn.offer.take() {
            let reply = &mut turn.replies[i];
            let early = !answers || bare || cut || back.is_some();
            if early && !std::mem::replace(&mut self.state.chat.early, true) {
                // Before the answer stands, it would only repeat it.
                self.trace(|| "the way there came before the answer".into());
                reply.refuse("Too early. Write the whole answer first, and offer this in the same turn right after its last word.");
            } else {
                match model::parse(call) {
                    Ok(tool) => self.carry(tool, reply).await?,
                    Err(reason) => reply.refuse(&reason),
                }
            }
        }
        let mut seen = std::collections::HashSet::new();
        let begun = turn.begun.drain(..).map(WorkModelPart::ToolCall);
        let parts: Vec<_> = ended
            .assistant
            .into_iter()
            .chain(begun)
            .filter(|p| match p {
                WorkModelPart::ToolCall(c) => {
                    turn.replies.iter().any(|r| r.id == c.id)
                        && model::valid_reply(&c.arguments)
                        && seen.insert(c.id.clone())
                }
                WorkModelPart::Text(s) => safe(s, 32768),
                WorkModelPart::Replay(v) => encoded(v).is_ok_and(|b| b.len() <= 96 * 1024),
                WorkModelPart::Image { .. } => false,
            })
            .collect();
        turn.replies.retain(|r| {
            parts
                .iter()
                .any(|p| matches!(p,WorkModelPart::ToolCall(c) if c.id==r.id))
        });
        if let Some(command) = self.recv.interruption() {
            return self.command(command).await;
        }
        if !parts.is_empty() {
            self.state
                .chat
                .messages
                .push(WorkModelMessage::Assistant(parts));
        }
        if let Some(tool) = turn.alone {
            if turn.received == 1 && turn.replies.len() == 1 && !ended.cut && self.budget().is_ok()
            {
                self.state.chat.pending = turn.replies.clone();
                self.carry(tool, &mut turn.replies[0]).await?;
            } else {
                for r in turn.replies.iter_mut().filter(|r| r.action) {
                    r.refuse("Request the action alone.");
                }
            }
        }
        let more = turn.gathers
            || turn.refused
            || (!answers && !turn.complete && !turn.replies.is_empty());
        let deed = more && turn.received == 1 && !answers;
        self.state.chat.pending = turn.replies;
        if let Some(writer) = turn.lead.as_ref().filter(|_| !turn.asks && !turn.last) {
            self.say_what_is_known(writer);
        }
        if self.state.status != TaskState::Running {
            return Ok(());
        }
        if turn.asks {
            // Nothing runs until they answer, however long that takes.
            return self.status(TaskState::NeedsYou).await;
        }
        if cut {
            self.state.chat.conclude = true;
            return Ok(());
        }
        if bare {
            self.look_first();
            return Ok(());
        }
        if let Some(back) = back {
            self.append_results()?;
            let ask = match back {
                speech::Back::Read(ask) => {
                    self.trace(|| "too little was read, told so".into());
                    // Once is enough: what is missing now, no page says.
                    (self.state.chat.thin, self.state.chat.filling) = (true, true);
                    ask
                }
                speech::Back::Fill(ask) => {
                    self.trace(|| "the table lacks values, told so".into());
                    self.state.chat.filling = true;
                    ask
                }
                speech::Back::Whole(ask) => {
                    self.trace(|| "not all they asked for, told so".into());
                    (self.state.chat.whole, self.state.chat.filling) = (true, true);
                    ask
                }
                speech::Back::Open(ask) => ask,
                speech::Back::Again(ask) => {
                    self.trace(|| "nothing of it stood, told so".into());
                    self.empty += 1;
                    self.state.chat.conclude = self.empty > 1;
                    ask
                }
            };
            let ask = vec![WorkModelPart::Text(ask)];
            (self.state.chat.messages).push(WorkModelMessage::User(ask));
            return Ok(());
        }
        if turn.last && deed && self.puts < MAX_PUTS {
            // The words come after what was done, and know what came of it.
            self.puts += 1;
            return Ok(());
        }
        if turn.last || !more && (self.has_answer() || second.is_some()) {
            self.append_results()?;
            if reads && let Some(writer) = turn.lead.take() {
                self.read_it_once(&writer);
            }
            if let Some(ask) = second
                && let Some(writer) = turn.lead.take()
            {
                let (writer, mut request) = self.request(&writer, false);
                let ask = vec![WorkModelPart::Text(ask)];
                request.messages.push(WorkModelMessage::User(ask));
                request.max_output_tokens = 2048.min(writer.entry.max_output);
                request.reasoning = request.reasoning.map(|_| WorkModelReasoning::Low);

                if let Some(command) = self.recv.interruption() {
                    return self.command(command).await;
                }
                self.log(Activity::Checking);
                self.work.since = Some(Instant::now());
                self.work
                    .jobs
                    .spawn(async move { Landed::Checked(reread(writer, request).await) });
            }
            if !self.work.jobs.is_empty() || !self.work.mind.is_empty() {
                self.closing = true;
                return Ok(());
            }
            self.all_found_out().await;
            match self.execute(Tool::Finish {}).await {
                Ok(()) => return Ok(()),
                Err(Error::Invalid | Error::Capacity) => {}
                Err(e) => return Err(e),
            }
            if self.has_answer() {
                return self.complete().await;
            }
            if turn.last {
                // An empty response cannot be presented as a completed answer.
                return Err(Error::Unavailable);
            }
        }
        Ok(())
    }

    pub(super) fn has_answer(&self) -> bool {
        self.answer().shows()
            || self.state.record.iter().any(|a| {
                matches!(
                    a,
                    Activity::Used(..)
                        | Activity::Workflow(_)
                        | Activity::Note(_)
                        | Activity::Arranged(_)
                )
            })
    }

    fn read_pages(&self) -> Vec<Citation> {
        self.state
            .sources
            .iter()
            .enumerate()
            .filter(|(_, s)| s.page.is_some() && !matches!(s.kind, CardKind::Image(_)))
            .map(|(i, _)| i as Citation + 1)
            .take(16)
            .collect()
    }

    /// Keep a person's stop distinct from an evidence-based answer.
    pub(super) async fn close_early(&mut self, paused: bool) {
        let pages = self.read_pages();
        if pages.is_empty() {
            return;
        }
        let count = match self.pages() {
            1 => "1 page that was".to_owned(),
            n => format!("{n} pages that were"),
        };
        let blocks = self.answer().blocks();
        let written = blocks.iter().any(|b| matches!(b.part, Part::Text { .. }));
        let Some(id) = (100..=164).find(|id| !blocks.iter().any(|b| b.id == *id)) else {
            return;
        };
        let (title, text) = if paused {
            ("", answer::PAUSED.to_owned())
        } else if written {
            (
                "Stopped before it was finished",
                format!("What is here rests on the {count} read until then."),
            )
        } else {
            (
                "Stopped before an answer",
                format!("No conclusion was written yet. The {count} read are kept below."),
            )
        };
        let block = Block {
            id,
            part: Part::Text {
                title: title.into(),
                text,
                sources: pages,
                cases: vec![],
                values: vec![],
            },
        };
        // Stopping never waits on whether this can be added.
        let _ = self.publish_checked(block).await;
    }
}
