//! One step of a run at a time, with everything that can overlap
//! overlapping: the model's calls are carried out as they arrive, pages are
//! read side by side, and a word from the person is heard between any two.
use super::conversation::Reply;
use super::*;
use crate::workspace::evidence::{self, Terms, PAGE_LEAST, PAGE_ROOM};
use futures_util::future::BoxFuture;
use std::time::Instant;
use tokio::task::JoinSet;
use zephium_core::work::model::{
    WorkModelError, WorkModelMessage, WorkModelPart, WorkModelReasoning, WorkModelRequest,
    WorkModelToolCall,
};

/// Pages opened where the person watches; the rest are read without it.
const MAX_WATCHED: usize = 3;
/// What is kept of the conversation once a model said it was too long.
const BRIEF: usize = 48 * 1024;
/// A question in no more letters than this may have an answer in a line.
const SMALL: usize = 160;
/// Later than this the answer itself is near.
const EARLY: Duration = Duration::from_secs(6);
/// Addresses one run tries before it writes from what it has.
const MAX_TRIED: usize = 60;

/// What came back of the work under way.
pub(super) enum Landed {
    /// A card read as it stands on the canvas.
    Card(Selection, Box<Card>, ReadMode, Result<Reading>),
    /// A page the run opened, read for its words.
    Page(Selection, Box<Card>, String, Found, Shown),
    Result(CardId, String, Result<Found>),
    /// The answer read a second time against its pages.
    Checked(Option<(WorkUsage, model::review::Second)>),
}

/// What a quick look was at, and what was made of it.
type Early = (Glance, Option<(WorkUsage, String)>);

pub(super) enum Glance {
    Results(Vec<evidence::Hit>),
    Page(CardId, Citation),
}

/// What is in the air. Dropping it stops it; the journal names what to
/// start again.
#[derive(Default)]
pub(super) struct Work {
    jobs: JoinSet<Landed>,
    cards: std::collections::HashSet<CardId>,
    urls: std::collections::HashSet<String>,
    since: Option<Instant>,
    /// Pages that were read and are still looked at. Nobody waits for them.
    looks: JoinSet<(CardId, Citation, Shown)>,
    /// The search whose results may already say it, and the look at them.
    /// Nobody waits for that either.
    glance: Option<CardId>,
    /// Pages just read, whose best line is still to be found.
    pub(super) fresh: Vec<(CardId, Citation)>,
    early: JoinSet<Early>,
}

impl Work {
    pub(super) fn clear(&mut self) {
        let looks = std::mem::take(&mut self.looks);
        let early = std::mem::take(&mut self.early);
        let fresh = std::mem::take(&mut self.fresh);
        *self = Self {
            early,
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
    Early(Early),
    Late,
}

/// A turn of the model, and what its calls came to so far.
pub(super) struct Turn {
    model: model::Turn,
    /// Who wrote it, for a second look at what was written.
    lead: Option<LeadModel>,
    replies: Vec<Reply>,
    waiting: Vec<(usize, Block)>,
    /// The way there, offered before anything was written.
    offer: Option<(usize, WorkModelToolCall)>,
    alone: Option<Tool>,
    pub(super) received: usize,
    /// It asked for something to answer from, so its words are not the answer.
    gathers: bool,
    /// A part it showed was refused.
    refused: bool,
    /// The part it showed says it all.
    complete: bool,
    next_text: Option<Instant>,
    last: bool,
}

/// The writer's second look at its own page.
async fn reread(
    writer: LeadModel,
    request: WorkModelRequest,
) -> Option<(WorkUsage, model::review::Second)> {
    let (usage, text) = told(writer, request, Duration::from_secs(40)).await?;
    Some((usage, model::review::second(&text)))
}

/// One reply in words, if it comes in time.
async fn told(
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
        if self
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
        if let Some(search) = self.work.glance.take() {
            self.first_look(search, model);
        }
        for (card, n) in std::mem::take(&mut self.work.fresh) {
            self.glance_at(card, n, model);
        }
        if self.turn.is_none() && self.work.jobs.is_empty() {
            self.work.clear();
            if std::mem::take(&mut self.closing) && self.execute(Tool::Finish {}).await.is_ok() {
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
                Some(Ok(early)) = self.work.early.join_next() => Next::Early(early),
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
                if self.turn.as_ref().is_some_and(|t| t.gathers) {
                    return Ok(());
                }
                self.stream(&text).await
            }
            Next::Call(call) => self.call(*call).await,
            Next::End(end) => self.end_turn(end).await,
            Next::Landed(landed) => self.land(*landed).await,
            Next::Looked(card, n, shown) => self.looked(card, n, shown).await,
            Next::Early((at, said)) => {
                if let Some((usage, said)) = said {
                    self.log(Activity::Model(usage));
                    self.glanced(at, &said);
                }
                Ok(())
            }
            Next::Late => self.give_up_waiting().await,
        }
    }

    /// When enough is read that the slowest pages are no longer worth
    /// waiting for. The person's own cards are always waited for.
    fn late(&self) -> Option<Instant> {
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
        Some(
            (since + patience(self.pages(), searching))
                .min(self.began + self.waited + RESEARCH_TIME),
        )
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
                    if found.passages.iter().map(|p| p.text.len()).sum::<usize>() < PAGE_LEAST {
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
                    self.work.glance = Some(s.card);
                    let count = self
                        .state
                        .depth
                        .iter()
                        .find(|(id, _)| *id == s.card)
                        .map_or(4, |(_, n)| usize::from(*n));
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
            Landed::Result(search, url, found) => {
                self.state.fetches.retain(|(_, u)| *u != url);
                self.work.urls.remove(&url);
                let Ok(item) = card(&self.product, self.key().scope(), search).await else {
                    return Ok(());
                };
                let kept = match found {
                    Ok(found) => self.keep(item, url.clone(), found),
                    Err(e) => Err(e),
                };
                self.trace(|| {
                    format!(
                        "result {}",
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
                        self.choose(search, 1).await?;
                    }
                    Err(e) => return Err(e),
                }
                Ok(())
            }
            Landed::Checked(read) => {
                if let Some((usage, second)) = read {
                    self.log(Activity::Model(usage));
                    self.amend(&second).await?;
                }
                Ok(())
            }
        }
    }

    /// Whether one of the first results already says what was asked. Nothing
    /// waits for it.
    fn first_look(&mut self, search: CardId, model: &LeadModel) {
        let words = &self.state.request.words;
        if self.state.searches() > 1
            || self.has_answer()
            || words.chars().count() > SMALL
            || !self.state.corrections.is_empty()
        {
            return;
        }
        let list = self.state.sources.iter();
        let mut list = list.filter(|s| s.card == search && s.page.is_none());
        let hits = list.next().map(|s| evidence::hits(&s.text));
        let Some(hits) = hits.filter(|hits| !hits.is_empty()) else {
            return;
        };
        let given = hits
            .iter()
            .map(|h| (evidence::site(&h.url), &*h.title, &*h.said));
        let boundary = zephium_agentic::PageDataBoundary::for_run(self.key().run.bytes());
        let results = boundary.evidence(model::early::results(given));
        let today = jiff::Zoned::now().strftime("%A, %-d %B %Y").to_string();
        let request = model::early::of_results(model, (words, &today), results);
        let lead = model.clone();
        (self.work.early).spawn(async move {
            let said = told(lead, request, EARLY).await;
            (Glance::Results(hits), said)
        });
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
        let page = boundary.evidence(model::early::page(title, &source.text));
        let today = jiff::Zoned::now().strftime("%A, %-d %B %Y").to_string();
        let mut words = self.state.words();
        if let Some(aim) = &self.state.chat.aim {
            words = format!(
                "{words}\n\nWhat decides for them: {}.",
                aim.decides.join("; ")
            );
        }
        let request = model::early::of_page(model, (&words, &today), page);
        let lead = model.clone();
        (self.work.early).spawn(async move {
            let said = told(lead, request, EARLY).await;
            (Glance::Page(card, n), said)
        });
        self.glances += 1;
    }

    /// Shows what a quick look found.
    pub(super) fn glanced(&mut self, at: Glance, said: &str) {
        let (words, url, title, from) = match at {
            Glance::Results(hits) => {
                let Some((words, n)) = model::early::read(said) else {
                    return;
                };
                let Some(hit) = hits.get(n - 1) else {
                    return;
                };
                let from = format!("{} {}", hit.title, hit.said);
                (words, hit.url.to_string(), hit.title.clone(), from)
            }
            Glance::Page(card, n) => {
                let Ok(source) = self.state.source(n) else {
                    return;
                };
                let Some((line, answer)) = model::early::line(said, &source.text) else {
                    return;
                };
                let Some((url, title)) = source.page.clone() else {
                    return;
                };
                // Two pages with the same words tell it once.
                if !self.found.iter().any(|(_, said)| *said == line) {
                    self.found.push((n, line.clone()));
                    let found = Event::Finding(card, url.clone(), title.clone(), line.clone());
                    self.events.push(found);
                }
                let Some(words) = answer else {
                    return;
                };
                (words, url, title, line)
            }
        };
        let asked = &self.state.request.words;
        if self.has_answer()
            || asked.chars().count() > SMALL
            || !answer::stated(&words, &from, asked)
        {
            return;
        }
        // One page alone can be wrong or old. Whoever decides it is believed,
        // and so is what a second site says too.
        let own = self.owns(&url);
        if (own || self.seconded(&words, &url)) && (own || !self.early) {
            self.trace(|| "a page says it outright".into());
            self.early = true;
            self.events.push(Event::Early(words, url, title));
        }
    }

    fn owns(&self, url: &str) -> bool {
        let terms = Terms::new(std::iter::once(self.state.request.words.as_str()));
        url::Url::parse(url).is_ok_and(|url| terms.own(&url))
    }

    /// Whether another site says the same, with every figure and name.
    fn seconded(&self, words: &str, url: &str) -> bool {
        let asked = &self.state.request.words;
        let Ok(url) = url::Url::parse(url) else {
            return false;
        };
        let site = evidence::site(&url);
        // Without a figure or a name anything would agree.
        if answer::stated(words, "", asked) {
            return false;
        }
        let says = |text: &str| answer::stated(words, text, asked);
        self.state.sources.iter().any(|s| match &s.page {
            Some((at, title)) => {
                url::Url::parse(at).is_ok_and(|at| evidence::site(&at) != site)
                    && says(&format!("{title} {}", s.text))
            }
            None => (evidence::hits(&s.text).iter()).any(|h| {
                evidence::site(&h.url) != site && says(&format!("{} {}", h.title, h.said))
            }),
        })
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
        let terms = Terms::new(
            std::iter::once(words.as_str()).chain(self.queries.iter().map(String::as_str)),
        );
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
            if watched < MAX_WATCHED && most > 1 && watched < self.state.searches() {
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
                acts: !self.actions.is_empty(),
                last,
                stronger: self.state.chat.stronger,
                unasked: self.state.asked.is_none(),
            },
            &self.state.request,
        )
    }

    /// Who goes on. The small model finds the way and answers what is quick.
    /// A question that took more than one search is one to weigh, so the
    /// stronger model reads what was found and writes. What is the person's
    /// own stays with the model they talk to.
    fn writer<'a>(&mut self, lead: &'a LeadModel) -> &'a LeadModel {
        let stronger = lead
            .page
            .as_deref()
            .filter(|_| !self.private() && self.state.searches() > 1 && self.pages() > 1);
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
            let instruction = if self.state.chat.conclude && self.has_answer() {
                "The answer was cut off. Write it again whole, from what was already gathered."
            } else {
                "The time to look is over. Write the answer now from what was gathered, and say what is still open."
            };
            self.state
                .chat
                .messages
                .push(WorkModelMessage::User(vec![WorkModelPart::Text(
                    instruction.into(),
                )]));
        }
        let model = self.writer(model).clone();
        let (model, request) = self.request(&model, last);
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
        self.settled = 0;
        self.turn = Some(Turn {
            lead: Some(model.clone()),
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
            gathers: false,
            refused: false,
            complete: false,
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
        let mut reply = Reply {
            id: call.id.clone(),
            body: json!("Done"),
            ..Default::default()
        };
        if turn.last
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
        let offers = call.name == "propose_plan";
        if offers
            && !self.state.chat.early
            && !self.has_answer()
            && turn.offer.is_none()
            && turn.model.text.borrow().trim().is_empty()
        {
            // Whether the answer comes after it shows once the turn is over.
            turn.offer = Some((turn.replies.len(), call));
            turn.replies.push(reply);
            self.turn = Some(turn);
            return Ok(());
        }
        // What stood there so far was a word on the way to it.
        let named = matches!(
            call.name.as_str(),
            "name_workspace" | "ask_person" | "aim" | "lean"
        );
        let beside = shows || offers || named;
        if !beside && !std::mem::replace(&mut turn.gathers, true) {
            self.unwrite()?;
        }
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
            Ok(t) => self.carry(t, &mut reply).await?,
        }
        turn.refused |= shows && reply.error;
        turn.complete |= complete && !reply.error;
        turn.replies.push(reply);
        self.turn = Some(turn);
        Ok(())
    }

    async fn carry(&mut self, tool: Tool, r: &mut Reply) -> Result<()> {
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
                r.body = json!("They see it. Go on with all that does not hang on it, and never repeat it in the answer: it stands there until they say it.");
            }
            Tool::Lean { .. } => {
                r.body = json!(format!("They see it.{}", speech::TURNS));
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
                            .and_then(|n| skills::guide(personal, n))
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
        if !partial.is_empty() {
            self.events.push(Event::Text(String::new()));
        }
        let ended = match ended {
            Ok(e) => e,
            Err(e) => {
                let interrupted = turn.received == 0 && safe(&partial, 32768);
                let whole = !self.state.chat.renews;
                if interrupted && whole && !partial.is_empty() {
                    self.write(&partial).await?;
                    self.state
                        .chat
                        .messages
                        .push(WorkModelMessage::Assistant(vec![WorkModelPart::Text(
                            partial,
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
                // The one from before their reply is no answer to it.
                let stale = self.state.chat.renews && !self.written;
                if self.has_answer() && !stale {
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
            partial.as_str()
        } else {
            text.as_str()
        };
        // Words beside a search announce it. The answer is what is written
        // once nothing more is asked for.
        let answers = !turn.gathers && !text.trim().is_empty();
        let bare = answers && !turn.last && self.unread() && speech::composes(text);
        // What was only to be completed stays, unless all of it came again.
        let chat = &self.state.chat;
        let kept = chat.filling && !chat.renews && !speech::composes(text);
        if answers && !bare && !kept {
            self.write(text).await?;
        }
        if let Some((i, call)) = turn.offer.take() {
            let reply = &mut turn.replies[i];
            if !answers || bare {
                // Before the answer stands, it would only repeat it.
                self.trace(|| "the way there came before the answer".into());
                self.state.chat.early = true;
                reply.refuse("Too early. Look up and write the whole answer first, and offer this in the same turn right after its last word: only what is still to do then, nothing the answer already holds.");
            } else {
                match model::parse(call) {
                    Ok(tool) => self.carry(tool, reply).await?,
                    Err(reason) => reply.refuse(&reason),
                }
            }
        }
        let mut seen = std::collections::HashSet::new();
        let parts: Vec<_> = ended
            .assistant
            .into_iter()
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
        let asked = turn.gathers
            || turn.refused
            || (!answers && !turn.complete && !turn.replies.is_empty());
        self.state.chat.pending = turn.replies;
        if self.state.status != TaskState::Running {
            return Ok(());
        }
        if ended.cut && !turn.last {
            self.state.chat.conclude = true;
            return Ok(());
        }
        if bare {
            self.unwrite()?;
            self.look_first();
            return Ok(());
        }
        if answers
            && !turn.last
            && !asked
            && let Some(ask) = self.too_little()
        {
            self.unwrite()?;
            self.append_results()?;
            self.state.chat.thin = true;
            let ask = vec![WorkModelPart::Text(ask)];
            (self.state.chat.messages).push(WorkModelMessage::User(ask));
            return Ok(());
        }
        if answers
            && !turn.last
            && !asked
            && let Some(ask) = self.gaps()
        {
            self.trace(|| "the table lacks values, looking them up".into());
            self.append_results()?;
            self.state.chat.filling = true;
            let turns = self.state.chat.took.as_ref().map(|_| speech::TURNS);
            let ask = ask + turns.unwrap_or_default();
            let ask = vec![WorkModelPart::Text(ask)];
            (self.state.chat.messages).push(WorkModelMessage::User(ask));
            return Ok(());
        }
        // The same turn once more would only come to the same.
        if !turn.last
            && !asked
            && let Some(ask) = self.came_to_nothing(text)
        {
            self.trace(|| "nothing of it stood, told so".into());
            self.append_results()?;
            self.empty += 1;
            self.state.chat.conclude = self.empty > 1;
            let ask = vec![WorkModelPart::Text(ask)];
            (self.state.chat.messages).push(WorkModelMessage::User(ask));
            return Ok(());
        }
        if turn.last || (!asked && self.has_answer()) {
            self.append_results()?;
            if answers
                && !turn.last
                && let Some(ask) = self.second_reading()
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
            if !self.work.jobs.is_empty() {
                self.closing = true;
                return Ok(());
            }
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
        self.answer()
            .blocks()
            .iter()
            .any(|b| !matches!(b.part, Part::Control { .. }))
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
