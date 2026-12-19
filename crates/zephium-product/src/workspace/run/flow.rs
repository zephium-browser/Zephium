//! One step of a run at a time, with everything that can overlap
//! overlapping: the model's calls are carried out as they arrive, pages are
//! read side by side, and a word from the person is heard between any two.
use super::*;
use crate::workspace::evidence::{self, Terms, PAGE_LEAST, PAGE_ROOM};
use futures_util::future::BoxFuture;
use std::time::Instant;
use tokio::task::JoinSet;
use zephium_core::work::model::WorkModelToolCall;

/// Pages an answer is normally written from.
const MAX_PAGES: usize = 10;
/// Pages opened where the person watches; the rest are read without it.
const MAX_WATCHED: usize = 3;
/// Addresses one run tries before it writes from what it has.
const MAX_TRIED: usize = 24;

/// What came back of the work under way.
pub(super) enum Landed {
    /// A card read as it stands on the canvas.
    Card(Selection, Box<Card>, ReadMode, Result<Reading>),
    /// A page the run opened, read for its words.
    Page(Selection, Box<Card>, Found),
    Result(CardId, String, Result<Found>),
    Picture(Block, Citation, Result<Vec<u8>>),
}

/// What is in the air. Dropping it stops it; the journal names what to
/// start again.
#[derive(Default)]
pub(super) struct Work {
    jobs: JoinSet<Landed>,
    cards: std::collections::HashSet<CardId>,
    urls: std::collections::HashSet<String>,
    since: Option<Instant>,
}

impl Work {
    pub(super) fn clear(&mut self) {
        *self = Self::default();
    }
}

enum Next {
    Heard(Option<Command>),
    Call(Box<WorkModelToolCall>),
    End(Result<model::Ended>),
    Landed(Box<Landed>),
    Seen(CardId, Shown),
    Late,
}

/// A turn of the model, and what its calls came to so far.
pub(super) struct Turn {
    model: model::Turn,
    calls: usize,
    /// It says what to find out; what it asks for is no second look.
    look: bool,
    writing: bool,
    reply: Option<Value>,
    done: bool,
    /// Parts that read a control not published yet.
    waiting: Vec<Block>,
    /// An action or workflow, carried out only if it was the one call.
    alone: Option<Tool>,
    finish: bool,
    /// A part the answer needs was refused.
    broken: bool,
    /// Parts this turn published, and how many there were before it.
    published: usize,
    blocks: usize,
    reasons: Vec<String>,
    started: Instant,
    first: Option<Instant>,
}

/// How long the slowest pages are worth waiting for.
pub(super) fn patience(pages: usize, searching: bool) -> Duration {
    let seconds = match pages {
        6.. => 3,
        4.. => 5,
        1.. => 10,
        // A page that has to be watched to be read needs longer.
        _ => 40,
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
        self.state
            .sources
            .iter()
            .skip(self.state.earlier.sources)
            .filter(|s| s.page.is_some() && !matches!(s.kind, CardKind::Image(_)))
            .count()
    }

    pub(super) async fn advance_inner(&mut self, model: &LeadModel) -> Result<()> {
        if let Ok(command) = self.recv.try_recv() {
            self.save().await?;
            return self.command(command).await;
        }
        if self.pending.is_some() {
            let command = tokio::time::timeout(
                zephium_core::work::runtime::WORK_HUMAN_WAIT,
                self.recv.recv(),
            )
            .await
            .map_err(|_| Error::Unavailable)?
            .ok_or(Error::Stale)?;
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
        let look = self.looks_first();
        if look && self.queries.is_empty() {
            self.search_at_once().await?;
        }
        self.start_reads().await?;
        if self.turn.is_none() && (look || self.work.jobs.is_empty()) {
            if !look {
                self.work.clear();
            }
            if std::mem::take(&mut self.closing) && self.execute(Tool::Finish {}).await.is_ok() {
                return Ok(());
            }
            // Nothing came back of the searches: there is nothing to answer
            // from, and asking again at once would not change it.
            if !look
                && self.host.reads_results()
                && self.state.searches() > 0
                && self.state.sources.is_empty()
            {
                return Err(Error::Unavailable);
            }
            self.budget()?;
            // Three turns in a row that changed nothing: what was already
            // checked and published stands as the answer.
            if self.stalls >= 3 {
                if self.execute(Tool::Finish {}).await.is_ok() {
                    return Ok(());
                }
                return Err(Error::Capacity);
            }
            self.start_turn(model, &canvas, look).await?;
            self.looked = true;
            if !self.events.is_empty() {
                return Ok(());
            }
        }
        self.save().await?;
        let late = self.late();
        let next = {
            let (calls, end) = match self.turn.as_mut() {
                Some(t) => (Some(&mut t.model.calls), Some(&mut t.model.end)),
                None => (None, None),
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
                end = end => Next::End(end),
                Some(landed) = self.work.jobs.join_next() => match landed {
                    Ok(landed) => Next::Landed(Box::new(landed)),
                    Err(_) => Next::Late,
                },
                Some(Ok((id, shown))) = self.showing.join_next() => Next::Seen(id, shown),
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
            Next::Call(call) => self.call(*call).await,
            Next::End(end) => self.end_turn(end).await,
            Next::Landed(landed) => self.land(*landed).await,
            Next::Seen(id, shown) => self.seen(id, shown).await,
            Next::Late => self.give_up_waiting().await,
        }
    }

    /// Whether the run has yet to say what it will find out. A question
    /// about cards or work the person named starts from those instead.
    pub(super) fn looks_first(&self) -> bool {
        self.retry_plan && !self.looked
            || self.host.reads_results()
                && !self.looked
                && self.state.plan.is_empty()
                && !self.state.steered()
                && self.pages() == 0
                && self.state.refusal.is_none()
                && self.state.chosen().next().is_none()
                && self.state.request.workflows.is_empty()
                && !self.state.request.workspace
    }

    /// Searches for the person's own words while the model thinks, when
    /// they read like a question for the web and hold nothing of their own.
    async fn search_at_once(&mut self) -> Result<()> {
        let words = self.state.request.words.trim().to_owned();
        let digits = |w: &str| w.bytes().filter(u8::is_ascii_digit).count() > 6;
        if words.len() > 200
            || words.lines().count() != 1
            || words.contains('@')
            || words.contains("://")
            || words.split_whitespace().any(digits)
        {
            return Ok(());
        }
        match self
            .execute(Tool::WebSearch {
                query: words,
                step: None,
            })
            .await
        {
            Ok(()) | Err(Error::Invalid) => {
                take_why();
                Ok(())
            }
            Err(e) => Err(e),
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
            return Some(since + Duration::from_secs(5));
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
        Some(since + patience(self.pages(), searching))
    }

    async fn give_up_waiting(&mut self) -> Result<()> {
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

    fn tried(&mut self, url: String) {
        if self.state.tried.len() < 64 && !self.state.tried.contains(&url) {
            self.state.tried.push(url);
        }
    }

    /// Puts everything the journal names for reading to work.
    async fn start_reads(&mut self) -> Result<()> {
        for s in self.state.queue.clone() {
            if self.work.cards.contains(&s.card) {
                continue;
            }
            match self.begin(s.clone()).await {
                Ok(job) => {
                    self.work.cards.insert(s.card);
                    self.work.jobs.spawn(job);
                }
                // A card of the run's own that went away is not missed.
                Err(Error::Missing | Error::Invalid) if !self.chosen(s.card) => {
                    self.state.queue.retain(|q| q.card != s.card);
                }
                Err(e) => return Err(e),
            }
        }
        let key = self.key();
        for (search, url) in self.state.fetches.clone() {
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
        let mode = if self.public_card(s.card) {
            ReadMode::Public
        } else {
            ReadMode::Workspace
        };
        // A page this run opened changes as it loads and as its neighbours
        // are placed; what it is stays the same. The person's own cards are
        // read only at the revision they chose.
        if mode == ReadMode::Public {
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
        Ok(Box::pin(async move {
            if let Some(url) = words
                && let Ok(Ok(found)) =
                    tokio::time::timeout(Duration::from_secs(10), host.read_result(key, from, url))
                        .await
                // A page that shows its words only when it runs is read live.
                && found.passages.iter().map(|p| p.text.len()).sum::<usize>() >= PAGE_LEAST
            {
                return Landed::Page(s, Box::new(item), found);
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
                self.land_card(s.clone(), *item, mode, read).await?;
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
                    // The person's own words find the general pages; the plan's
                    // searches find its facts.
                    let first = self.state.draft.is_none()
                        && self.state.serves.iter().all(|(c, _)| *c != s.card)
                        && self.state.plan.len() > 2;
                    self.choose(s.card, if first { 2 } else { 3 }).await?;
                }
                Ok(())
            }
            Landed::Page(s, item, found) => {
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
                // The card as it is now is what the source names.
                let Ok(item) = card(&self.product, scope, s.card).await else {
                    return Ok(());
                };
                match self.keep(item, url, found) {
                    Ok(n) => {
                        let read = Activity::Read(s.card, n);
                        self.state.record.push(read);
                        // Said when the person can see it too.
                        match self.unseen.iter_mut().find(|(c, _)| *c == s.card) {
                            Some(waiting) => waiting.1 = Some(n),
                            None => self.events.push(Event::Step(read)),
                        }
                        Ok(())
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
                        if self.state.draft.is_none() && (self.turn.is_none() || self.pages() < 6) {
                            self.choose(search, 1).await?;
                        }
                    }
                    Err(e) => return Err(e),
                }
                Ok(())
            }
            Landed::Picture(block, page, bytes) => {
                if let Ok(bytes) = bytes
                    && let Err(e) = self.hang(block, page, bytes).await
                    && !matches!(e, Error::Invalid | Error::Unavailable | Error::Capacity)
                {
                    return Err(e);
                }
                Ok(())
            }
        }
    }

    /// Keeps a page as evidence: the part of it the question is about.
    fn keep(&mut self, item: Card, url: String, found: Found) -> Result<Citation> {
        let parsed = url::Url::parse(&url).map_err(|_| Error::Invalid)?;
        if self.read_already(&parsed) {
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
        if self
            .state
            .sources
            .iter()
            .any(|s| s.page.is_some() && opening(&s.text) == opening(&text))
        {
            return Err(Error::Invalid);
        }
        let host = parsed.host_str().ok_or(Error::Invalid)?;
        let title = truncate(&found.title, MAX_CONTEXT_TAB_TITLE_BYTES).0;
        let title = if safe(&title, MAX_CONTEXT_TAB_TITLE_BYTES) {
            title
        } else {
            host.to_owned()
        };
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
        // A price lookup spends at most three reads, including failures.
        let pricing = self.state.draft.is_some();
        let opened = self.opened_pages().await?;
        let busy = self.state.fetches.len() + self.state.queue.len();
        // What is looked for late is what is missing: it has room of its own.
        let full = MAX_PAGES + if self.dug { 3 } else { 0 };
        let room = full
            .saturating_sub(self.pages() + busy)
            .min(MAX_TRIED.saturating_sub(self.state.tried.len() + busy))
            .min(most);
        let taken: Vec<url::Url> = self
            .state
            .tried
            .iter()
            .chain(self.state.fetches.iter().map(|(_, u)| u))
            .chain(opened.iter().map(|(_, u)| u))
            .filter_map(|u| url::Url::parse(u).ok())
            .collect();
        let words = self.state.words();
        let terms = Terms::new(
            std::iter::once(words.as_str()).chain(self.queries.iter().map(String::as_str)),
        );
        let next = evidence::choose(
            &evidence::hits(&list.text),
            &terms,
            &self.trusted,
            &taken,
            room,
        );
        let mut watched = opened.len();
        for url in next {
            let url = String::from(url);
            if !pricing && watched < MAX_WATCHED && most > 1 && watched < self.state.searches() {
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

    async fn start_turn(&mut self, model: &LeadModel, canvas: &Canvas, look: bool) -> Result<()> {
        let outline = self.outline(canvas).await?;
        let actions = self
            .actions
            .iter()
            .enumerate()
            .map(|(index, offer)| {
                let action = &offer.action;
                json!({
                    "source": offer.source,
                    "index": index,
                    "effect": action.effect,
                    "preview": action.preview,
                })
            })
            .collect::<Vec<_>>();
        let request = model::request(
            &self.state,
            model,
            outline,
            Value::Array(actions),
            self.host.reads_results(),
            if look {
                model::Stage::Look
            } else {
                model::Stage::Write {
                    call: self.calls,
                    dig: (!self.dug && self.calls == 0) || self.lacking,
                }
            },
        )?;
        self.lacking = false;
        let pages = self.pages();
        if !self.written && !look && pages > 0 {
            self.written = true;
            self.log(Activity::Writing);
        }
        let host = self.host.clone();
        let quiet = pages > 0;
        self.trace(|| {
            format!(
                "turn begins, {pages} pages{}",
                if model.entry.supports.reasoning {
                    ", may think"
                } else {
                    ""
                }
            )
        });
        self.turn = Some(Turn {
            calls: 0,
            look,
            writing: request.tools.iter().any(|t| t.name == "answer"),
            reply: None,
            model: model::start(model, request, move || {
                if !quiet {
                    host.responding();
                }
            }),
            done: false,
            waiting: vec![],
            alone: None,
            finish: false,
            broken: false,
            published: 0,
            blocks: self.answer().blocks().len(),
            reasons: vec![],
            started: Instant::now(),
            first: None,
        });
        Ok(())
    }

    /// Carries out one call of the turn that is still being written.
    async fn call(&mut self, call: WorkModelToolCall) -> Result<()> {
        let Some(turn) = self.turn.as_mut() else {
            return Ok(());
        };
        turn.calls += 1;
        turn.first.get_or_insert_with(Instant::now);
        if turn.calls > model::MAX_CALLS {
            return Ok(());
        }
        let planning = turn.look && call.name == "look";
        if turn.writing {
            if call.name == "answer" && turn.reply.is_none() {
                turn.reply = model::answer_parts(call.arguments);
                return Ok(());
            }
            if self.dug
                || answer::shopping(&self.state.request.words)
                || turn.reply.is_some()
                || !matches!(call.name.as_str(), "web_search" | "read_results")
            {
                return Ok(());
            }
        }
        let name = call.name.clone();
        let asked = match model::parse(call) {
            Ok(asked) => asked,
            Err(Error::Invalid) => vec![(Err(format!("{name}: its shape")), false)],
            Err(e) => return Err(e),
        };
        self.trace(|| format!("call {name}, {} in it", asked.len()));
        for (tool, needed) in asked {
            if planning
                && self.answer().design.is_none()
                && matches!(tool, Ok(Tool::WebSearch { .. } | Tool::WebFetch { .. }))
            {
                continue;
            }
            let Some(turn) = self.turn.as_mut() else {
                return Ok(());
            };
            match tool {
                Err(reason) => {
                    turn.broken |= needed;
                    turn.reasons.push(reason);
                }
                Ok(Tool::Finish {}) => turn.finish = true,
                Ok(tool @ (Tool::Use { .. } | Tool::Workflow { .. })) => turn.alone = Some(tool),
                Ok(tool) => {
                    // Only what the model asks for after reading; pages the
                    // run opens by itself are no second look.
                    self.dug |= !turn.look
                        && matches!(
                            tool,
                            Tool::WebSearch { .. }
                                | Tool::ReadResults { .. }
                                | Tool::WebFetch { .. }
                        );
                    self.carry_out(tool, needed, false).await?
                }
            }
        }
        // A malformed look must not fall through to an unconstrained
        // writing turn after its searches return.
        if planning
            && self.answer().design.is_none()
            && let Some(turn) = self.turn.as_mut()
        {
            turn.broken = true;
        }
        Ok(())
    }

    async fn carry_out(&mut self, tool: Tool, needed: bool, last: bool) -> Result<()> {
        let name = tool.name();
        let block = match &tool {
            Tool::Publish { block } => Some(block.clone()),
            _ => None,
        };
        take_why();
        let result = self.execute(tool).await;
        let Some(turn) = self.turn.as_mut() else {
            return result;
        };
        match result {
            Ok(()) => {
                turn.done = true;
                turn.published += usize::from(block.is_some());
                if block.is_some_and(|b| matches!(b.part, Part::Control { .. })) {
                    for block in std::mem::take(&mut turn.waiting) {
                        Box::pin(self.carry_out(Tool::Publish { block }, true, false)).await?;
                    }
                }
                Ok(())
            }
            Err(Error::Invalid) if !self.state.dispatching => {
                let reason = take_why().unwrap_or_else(|| "the shape or its evidence".into());
                match block {
                    Some(block) if !last && reason.contains("is not published") => {
                        turn.waiting.push(block);
                    }
                    _ => {
                        turn.broken |= needed;
                        turn.reasons.push(format!("{name}: {reason}"));
                    }
                }
                Ok(())
            }
            Err(e) => Err(e),
        }
    }

    async fn end_turn(&mut self, ended: Result<model::Ended>) -> Result<()> {
        // What arrived with the last words is carried out first.
        while let Some(call) = self
            .turn
            .as_mut()
            .and_then(|t| t.model.calls.try_recv().ok())
        {
            self.call(call).await?;
        }
        for block in self
            .turn
            .as_mut()
            .map(|t| std::mem::take(&mut t.waiting))
            .unwrap_or_default()
        {
            self.carry_out(Tool::Publish { block }, true, true).await?;
        }
        let Some(mut turn) = self.turn.take() else {
            return Ok(());
        };
        let ended = match ended {
            Ok(ended) => ended,
            // The connection broke after the answer was written: it stands.
            Err(_) if turn.writing && (turn.reply.is_some() || self.state.draft.is_some()) => {
                model::Ended::default()
            }
            Err(Error::Invalid | Error::Model(WorkModelError::Protocol)) if turn.writing => {
                model::Ended::default()
            }
            Err(Error::Model(_)) if turn.finish && turn.done => model::Ended::default(),
            Err(e) => return Err(e),
        };
        self.log(Activity::Model(ended.usage));
        self.trace(|| {
            format!(
                "turn ends: {} ms, first call {} ms, {} calls, {} in ({} cached), {} out ({} thinking)",
                turn.started.elapsed().as_millis(),
                turn.first
                    .map_or(0, |f| (f - turn.started).as_millis()),
                turn.calls,
                ended.tokens.input_tokens,
                ended.tokens.cached_input_tokens,
                ended.tokens.output_tokens,
                ended.tokens.reasoning_tokens,
            )
        });
        if ended.cut {
            turn.reasons.push(
                "the reply was cut off at its length limit: publish fewer, shorter blocks".into(),
            );
            turn.broken = true;
        }
        if turn.writing && !turn.done {
            return self.finish_answer(turn.reply).await;
        }
        self.budget()?;
        if turn.look && turn.broken && self.answer().design.is_none() {
            if self.retry_plan
                && self.pages() == 0
                && self.state.queue.is_empty()
                && self.state.fetches.is_empty()
            {
                return Err(Error::Unavailable);
            }
            if self.retry_plan || self.pages() > 0 {
                self.state.refusal = None;
                return Ok(());
            }
            self.retry_plan = true;
            self.looked = false;
            turn.reasons
                .push("Call look again with the corrected plan.".into());
            self.state.refusal = Some(truncate(&turn.reasons.join("; "), 1500).0);
            return Ok(());
        }
        if let Some(tool) = turn.alone.take() {
            if turn.calls == 1 {
                take_why();
                match self.execute(tool).await {
                    Ok(()) => turn.done = true,
                    Err(Error::Invalid) if !self.state.dispatching => turn
                        .reasons
                        .push(take_why().unwrap_or_else(|| "that action is not offered".into())),
                    Err(e) => return Err(e),
                }
            } else {
                turn.reasons
                    .push("use and workflow must be called alone".into());
            }
        }
        let reading = !self.state.queue.is_empty() || !self.state.fetches.is_empty();
        if turn.published > 0 && self.host.reads_results() {
            self.calls += 1;
            // Updating existing blocks need not end a page task. It may
            // still have another action to take before it says finish.
            if !self.state.acts() {
                let same = self.answer().blocks().len() <= turn.blocks && turn.reasons.is_empty();
                turn.finish |= same || self.calls >= 5;
            }
        }
        if turn.finish && !reading {
            take_why();
            if !turn.broken
                && !self.answer().insufficient()
                && self.repairs == 0
                && self
                    .answer()
                    .tried(&self.state.sources, &self.state.request.words)
                    == Err(Error::Invalid)
            {
                turn.broken = true;
                turn.reasons
                    .push(take_why().unwrap_or_else(|| "a control breaks the answer".into()));
            }
            // One more turn corrects what was refused; after that the
            // answer stands with what could be supported.
            if turn.broken && self.repairs == 0 {
                self.repairs = 1;
            } else if self.work.jobs.is_empty() {
                match self.execute(Tool::Finish {}).await {
                    Ok(()) => return Ok(()),
                    Err(Error::Invalid) => turn.reasons.push(format!(
                        "finish: {}",
                        take_why().unwrap_or_else(|| "publish the answer first".into())
                    )),
                    Err(e) => return Err(e),
                }
            } else {
                // A picture is still on its way.
                self.closing = true;
                self.work.since = Some(Instant::now());
                return Ok(());
            }
        }
        turn.reasons.extend(self.dropped.take());
        self.state.refusal =
            (!turn.reasons.is_empty()).then(|| truncate(&turn.reasons.join("; "), 1500).0);
        #[cfg(debug_assertions)]
        if let Some(r) = &self.state.refusal
            && std::env::var_os("ZEPHIUM_AGENT_TRACE").is_some()
        {
            eprintln!("REFUSED {r}");
        }
        if turn.done {
            self.stalls = 0;
        } else {
            self.stalls += 1;
        }
        Ok(())
    }

    /// Keep a usable first answer private until the one joint correction lands.
    async fn finish_answer(&mut self, reply: Option<Value>) -> Result<()> {
        let pages = self.read_pages();
        let (mut answer, mut issues) = answer::check(
            reply.as_ref().unwrap_or(&Value::Null),
            &self.state.sources,
            &self.state.words(),
            &pages,
        );
        let retry = self.repairs == 0 && !self.retry_plan && self.budget().is_ok();
        if retry
            && !self.dug
            && !self.private()
            && self.state.searches() > 0
            && self.state.searches_left() > 0
            && let Some(query) = answer.price_query()
        {
            match self.execute(Tool::WebSearch { query, step: None }).await {
                Ok(()) => issues.push(
                    "Use any new listings for the same models, keeping supported choices.".into(),
                ),
                Err(Error::Invalid | Error::Capacity | Error::Unavailable) => {
                    take_why();
                }
                Err(e) => return Err(e),
            }
        }
        if retry && !issues.is_empty() {
            let correction = match reply {
                Some(v) => format!(
                    "Correct the whole answer once. {}. Previous draft: {v}",
                    issues.join("; ")
                ),
                None => format!(
                    "No complete answer arrived. Call answer once with a short lead. {}",
                    issues.join(" ")
                ),
            };
            self.state.refusal = Some(truncate(&correction, 6000).0);
            self.repairs = 1;
            self.dug = true;
            self.state.draft = Some(answer);
            return Ok(());
        }
        if let Some(first) = self.state.draft.take()
            && !answer.has_verdict()
            && (answer.only_fallback()
                || !issues.is_empty()
                    && (first.blocks().len() > answer.blocks().len()
                        || answer.insufficient() && !first.insufficient())
                || (first.blocks().iter().any(|b| b.id == 7)
                    && !answer.blocks().iter().any(|b| b.id == 7)))
        {
            answer = first;
        }
        self.state.refusal = None;
        let values = answer.render(&self.state.sources, &self.state.request.words)?;
        let changed = answer.blocks().first().ok_or(Error::Invalid)?.id;
        self.show_answer(answer, values, changed).await?;
        self.complete().await
    }

    /// Fetches the picture a page names for itself, for an image part that
    /// cites the page. A page without one leaves the part out.
    pub(super) fn picture(&mut self, block: Block, page: Citation) -> Result<()> {
        let Some(url) = self.state.source(page)?.picture.clone() else {
            self.dropped = Some(format!("source {page} has no picture"));
            return Ok(());
        };
        let host = self.host.clone();
        let key = self.key();
        self.work.since.get_or_insert_with(Instant::now);
        self.work.jobs.spawn(async move {
            let bytes = tokio::time::timeout(Duration::from_secs(8), host.picture(key, url))
                .await
                .unwrap_or(Err(Error::Unavailable));
            Landed::Picture(block, page, bytes)
        });
        Ok(())
    }

    /// Puts a fetched picture on the canvas beside the pages and publishes
    /// the part that shows it.
    async fn hang(&mut self, mut block: Block, page: Citation, bytes: Vec<u8>) -> Result<()> {
        let Part::Image { source, alt } = &mut block.part else {
            return Err(Error::Invalid);
        };
        let from = self.state.source(page)?.clone();
        let (url, title) = from.page.clone().ok_or(Error::Invalid)?;
        let address = from.picture.clone().ok_or(Error::Invalid)?;
        let scope = self.key().scope();
        // The store takes a fetched picture only as something a search led to.
        let mut search = None;
        for id in
            std::iter::once(from.card).chain(self.state.record.iter().filter_map(|a| match a {
                Activity::Search(id) => Some(*id),
                _ => None,
            }))
        {
            if card(&self.product, scope, id)
                .await
                .is_ok_and(|c| matches!(c.kind, CardKind::Search(_)))
            {
                search = Some(id);
                break;
            }
        }
        let op = self
            .submit(Intent::Open {
                origin: Origin::Search(search.ok_or(Error::Invalid)?),
                content: Open::Picture {
                    title: truncate(alt, 256).0,
                    url: address,
                    bytes: bytes.into(),
                },
            })
            .await?;
        let item = self.new_card(&op).await?;
        let item = self.lay_out(item).await;
        require(self.state.sources.len() < MAX_SOURCES)?;
        self.state.sources.push(Source {
            card: item.id,
            changed: item.changed,
            kind: item.kind,
            detail: None,
            text: truncate(alt, 512).0,
            page: Some((url, title)),
            dated: from.dated,
            picture: None,
            extraction: WorkArtifactId::generate(),
        });
        *source = self.state.sources.len() as Citation;
        self.publish(block).await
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
