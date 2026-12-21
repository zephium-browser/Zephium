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
    WorkModelError, WorkModelMessage, WorkModelPart, WorkModelToolCall,
};

/// Pages opened where the person watches; the rest are read without it.
const MAX_WATCHED: usize = 3;

/// What came back of the work under way.
pub(super) enum Landed {
    /// A card read as it stands on the canvas.
    Card(Selection, Box<Card>, ReadMode, Result<Reading>),
    /// A page the run opened, read for its words.
    Page(Selection, Box<Card>, String, Found, Shown),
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
    Text(String),
    End(Result<model::Ended>),
    Landed(Box<Landed>),
    Late,
}

/// A turn of the model, and what its calls came to so far.
pub(super) struct Turn {
    model: model::Turn,
    replies: Vec<Reply>,
    waiting: Vec<(usize, Block)>,
    alone: Option<Tool>,
    received: usize,
    complete: bool,
    next_text: Option<Instant>,
    last: bool,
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
        self.start_reads().await?;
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
                // Do not preview a web draft that the second reading can
                // contradict. Local prose streams only up to the first
                // formatting boundary, so no partial link can appear.
                let local = self.state.request.beside
                    && self
                        .state
                        .sources
                        .iter()
                        .skip(self.state.earlier.sources)
                        .filter(|s| s.page.is_some())
                        .all(|s| self.state.chosen().any(|c| c.card == s.card));
                if (local || self.pages() == 0)
                    && let Some(prefix) = speech::preview(&text)
                {
                    self.events.push(Event::Text(prefix.to_owned()));
                }
                Ok(())
            }
            Next::Call(call) => self.call(*call).await,
            Next::End(end) => self.end_turn(end).await,
            Next::Landed(landed) => self.land(*landed).await,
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
        Some((since + patience(self.pages(), searching)).min(self.began + RESEARCH_TIME))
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
        let mode = if let Some(site) = self.state.request.account_site() {
            require(self.chosen(s.card) && matches!(item.kind, CardKind::Page(_)))?;
            ReadMode::Account(site)
        } else if self.public_card(s.card) {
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
                    let Ok(Ok(found)) = result else {
                        return Err(Error::Unavailable);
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
                    let count = self
                        .state
                        .depth
                        .iter()
                        .find(|(id, _)| *id == s.card)
                        .map_or(5, |(_, n)| usize::from((*n).clamp(1, 8)));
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
                        if shown == Shown::Covered {
                            self.covered(s.card, n).await?;
                        } else {
                            self.events.push(Event::Step(read));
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
                        self.choose(search, 1).await?;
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
        if self
            .state
            .sources
            .iter()
            .any(|s| s.page.is_some() && opening(&s.text) == opening(&text))
        {
            return Err(Error::Invalid);
        }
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
        let busy = self.state.fetches.len() + self.state.queue.len();
        let room = self
            .state
            .evidence_room()
            .saturating_sub(busy)
            .min(MAX_FETCHES.saturating_sub(self.state.fetches.len()))
            .min(64usize.saturating_sub(self.state.tried.len() + busy))
            .min(most);
        if room == 0 || self.budget()? {
            return Ok(());
        }
        let opened = self.opened_pages().await?;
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
            self.familiar = Some(
                tokio::time::timeout(
                    Duration::from_millis(100),
                    self.host.familiar_sites(self.key()),
                )
                .await
                .unwrap_or_default(),
            );
        }
        let familiar = self
            .familiar
            .as_deref()
            .filter(|_| self.host.uses_memory())
            .unwrap_or_default();
        let next = evidence::choose(&hits, &terms, familiar, &taken, room);
        let mut watched = opened.len();
        for url in next {
            let url = String::from(url);
            if watched < MAX_WATCHED && watched < self.state.searches() {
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

    async fn start_turn(&mut self, model: &LeadModel, canvas: &Canvas) -> Result<()> {
        self.conversation(canvas).await?;
        let pages = self.pages();
        let near_limit = match self.budget() {
            Ok(near_limit) => near_limit,
            Err(_) if self.has_answer() && !self.state.chat.conclude => {
                return self.complete().await
            }
            Err(e) => return Err(e),
        };
        let last = self.state.chat.conclude || near_limit;
        if last {
            let instruction = if self.state.chat.conclude && self.has_answer() {
                "Continue the interrupted answer without repeating it. Finish using only the available evidence."
            } else {
                "Conclude now using only the evidence already gathered. State any gap briefly."
            };
            self.state
                .chat
                .messages
                .push(WorkModelMessage::User(vec![WorkModelPart::Text(
                    instruction.into(),
                )]));
        }
        let review = if pages >= 2
            && self
                .answer()
                .blocks()
                .iter()
                .all(|b| matches!(b.part, Part::Image { .. }))
            && !self.state.acts()
            && !self.state.earlier.private
            && !self.state.private_outline
            && self.state.recalled.is_empty()
            && self.state.earlier.sources == 0
            && !last
        {
            Some(model::review::Review {
                prepare: pages >= 6,
                question: self.state.words(),
                pages: self
                    .state
                    .sources
                    .iter()
                    .enumerate()
                    .filter(|(_, s)| s.page.is_some() && !matches!(s.kind, CardKind::Image(_)))
                    .map(|(i, s)| conversation::evidence(i, s))
                    .collect(),
                boundary: zephium_agentic::PageDataBoundary::for_run(self.key().run.bytes()),
            })
        } else {
            None
        };
        let (model, request) = model::turn(
            model,
            self.state.chat.messages.clone(),
            pages,
            self.host.reads_results(),
            self.state.chat.unnamed,
            last,
            &self.state.request,
        );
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
        self.turn = Some(Turn {
            model: model::start(&model, request, review, move || {
                if pages == 0 {
                    host.responding();
                }
            }),
            replies: vec![],
            waiting: vec![],
            alone: None,
            received: 0,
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
        if turn.model.preparing && call.name == "prepare_answer" {
            self.observations(&call.arguments, true).await?;
            self.turn = Some(turn);
            return Ok(());
        }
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
        if call.name == "show_measurements" && model::valid_reply(&call.arguments) {
            self.observations(&json!({"chart":call.arguments}), true)
                .await?;
            if !self
                .answer()
                .blocks()
                .iter()
                .any(|b| matches!(b.part, Part::Chart { .. }))
            {
                reply.refuse("Copy at least two measured labels and numbers verbatim from their source pages.");
            }
            turn.replies.push(reply);
            self.turn = Some(turn);
            return Ok(());
        }
        if matches!(call.name.as_str(), "show_products" | "show_stays")
            && model::valid_reply(&call.arguments)
        {
            let shown = self
                .listings(&call.arguments["items"], call.name == "show_stays")
                .await?;
            if shown.is_empty() {
                reply.refuse("Use a page number and a short exact name from that page.");
            } else {
                reply.body = json!({"shown":shown});
            }
            turn.replies.push(reply);
            self.turn = Some(turn);
            return Ok(());
        }
        let complete = matches!(
            call.name.as_str(),
            "show_time"
                | "show_calculation"
                | "show_conversion"
                | "show_message_draft"
                | "show_day_plan"
        ) && call
            .arguments
            .as_object_mut()
            .and_then(|a| a.remove("complete"))
            == Some(Value::Bool(true));
        match model::parse(call) {
            Err(reason) => reply.refuse(&reason),
            Ok(t @ (Tool::Use { .. } | Tool::Workflow { .. })) => {
                turn.alone = Some(t);
                reply.action = true;
            }
            Ok(Tool::Publish { mut block }) => {
                if let Part::DayPlan { events, .. } = &mut block.part {
                    presentation::join_intervals(events);
                }
                self.carry(
                    Tool::Publish {
                        block: block.clone(),
                    },
                    &mut reply,
                )
                .await?;
                turn.complete = complete
                    && !reply.error
                    && self.answer().blocks().iter().any(|b| b.id == block.id);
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
        turn.replies.push(reply);
        self.turn = Some(turn);
        Ok(())
    }

    async fn carry(&mut self, tool: Tool, r: &mut Reply) -> Result<()> {
        let at = self.state.record.len();
        let name = tool.name();
        let mut inspect = false;
        let mut computed = None;
        match &tool {
            Tool::Skill { .. } | Tool::Recall { .. } => inspect = true,
            Tool::WebSearch { query, .. } => {
                r.site = query
                    .split_whitespace()
                    .find_map(|s| s.strip_prefix("site:"))
                    .and_then(|s| s.split('/').next())
                    .map(str::to_ascii_lowercase)
            }
            Tool::Read { card } => r.card = Some(*card),
            Tool::ReadResults { urls } => r.more = urls.clone(),
            Tool::Publish { block } => {
                if matches!(block.part, Part::Image { .. }) {
                    r.picture = Some(block.id);
                }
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
                    let library = if name == "recall" && self.state.request.workspace {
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
                    let personal = if name == "skill"
                        && self.state.private_outline
                        && self.state.request.account_site().is_none()
                    {
                        self.product.scoped_skills(self.key().scope()).await?
                    } else {
                        vec![]
                    };
                    let body = if name == "skill" {
                        self.state
                            .guides
                            .last()
                            .filter(|n| self.host.uses_skill(n))
                            .and_then(|n| skills::guide(&personal, n))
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
                if interrupted {
                    self.speak(&partial).await?;
                    self.state
                        .chat
                        .messages
                        .push(WorkModelMessage::Assistant(vec![WorkModelPart::Text(
                            partial,
                        )]));
                }
                if !turn.last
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
                    self.state.chat.conclude = true;
                    return Ok(());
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
        let checked = if let Some((usage, value)) = ended.checked {
            self.log(Activity::Model(usage));
            self.checked(&value).await?
        } else {
            false
        };
        if !checked && !text.trim().is_empty() {
            self.speak(text).await?;
        }
        let single = ended
            .assistant
            .iter()
            .filter(|p| matches!(p, WorkModelPart::ToolCall(_)))
            .count()
            == 1;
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
        if !parts.is_empty() {
            self.state
                .chat
                .messages
                .push(WorkModelMessage::Assistant(parts));
        }
        if let Some(tool) = turn.alone {
            if single
                && turn.received == 1
                && turn.replies.len() == 1
                && !ended.cut
                && self.budget().is_ok()
            {
                self.state.chat.pending = turn.replies.clone();
                self.carry(tool, &mut turn.replies[0]).await?;
            } else {
                for r in turn.replies.iter_mut().filter(|r| r.action) {
                    r.refuse("Request the action alone.");
                }
            }
        }
        let calls = turn.replies.len();
        self.state.chat.pending = turn.replies;
        if self.state.status != TaskState::Running {
            return Ok(());
        }
        if ended.cut {
            if turn.last {
                return Err(Error::Capacity);
            }
            self.state.chat.conclude = true;
            return Ok(());
        }
        if turn.last
            || (calls == 0 && self.has_answer())
            || (single
                && turn.received == 1
                && calls == 1
                && turn.complete
                && self.state.fetches.is_empty()
                && self.work.jobs.is_empty()
                && self.state.queue.is_empty())
        {
            self.append_results()?;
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
            read_ms: from.read_ms,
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
