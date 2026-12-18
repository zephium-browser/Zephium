use super::*;
use zephium_core::{
    resources::{ResourceContent, ResourceDraft, WorkObjectV1},
    work::{
        artifact::{public_host, WorkArtifactDataV1},
        runtime::{path_class, WorkPathClass},
        search::validate_public_search_query,
    },
};

const MAX_PAGES_PER_SITE: usize = 3;

/// The same document, whatever the scheme, a leading www, a closing slash
/// or a fragment say.
fn same_page(a: &url::Url, b: &url::Url) -> bool {
    let key = |u: &url::Url| {
        (
            u.host_str()
                .map(|h| h.trim_start_matches("www.").to_owned()),
            u.path().trim_end_matches('/').to_owned(),
            u.query().map(str::to_owned),
        )
    };
    key(a) == key(b)
}

impl<H: Host + Checkpoints> Run<H> {
    pub(super) async fn read(&mut self, mut s: Selection) -> Result<()> {
        let key = self.key();
        let item = card(&self.product, key.scope(), s.card).await?;
        let mode = if self
            .state
            .record
            .iter()
            .any(|a| matches!(a, Activity::Opened(id) | Activity::Search(id) if *id == s.card))
        {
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
        require(self.state.admits(s.card) && item.changed == s.changed)?;
        if let Some(selected) = self
            .state
            .request
            .selected
            .iter()
            .find(|x| x.card == s.card)
        {
            require(selected.quote == s.quote && selected.changed == s.changed)?;
        }
        let result = tokio::select! {
            biased;
            cmd=self.recv.recv()=>return self.command(cmd.ok_or(Error::Stale)?).await,
            read=tokio::time::timeout(Duration::from_secs(60),self.host.read(key,mode,s.clone()))=>read.map_err(|_|Error::Unavailable)?,
        };
        self.state.queue.remove(0);
        let reading = match result {
            Err(Error::Missing | Error::Invalid | Error::Unavailable) => {
                self.log(Activity::Refused);
                if mode == ReadMode::Public {
                    self.close_unread(s.card).await;
                }
                return Ok(());
            }
            other => other?,
        };
        if let Some(quote) = s.quote {
            require(quote == reading.text && reading.actions.is_empty())?;
        }
        let page = if let CardKind::Page(id) = item.kind {
            let View::Page { url, title, .. } =
                self.product.read(key.scope(), Query::Page(id)).await?
            else {
                return Err(Error::Missing);
            };
            let tab = WorkContextTabV1::from_page(&title, &url).ok_or(Error::Invalid)?;
            require(
                safe(&tab.title, MAX_CONTEXT_TAB_TITLE_BYTES)
                    && safe(&tab.path, MAX_CONTEXT_TAB_PATH_BYTES),
            )?;
            Some((tab.url(), tab.title))
        } else {
            None
        };
        let after = card(&self.product, key.scope(), s.card).await?;
        require(
            after.kind == item.kind && (after.changed == s.changed || mode == ReadMode::Public),
        )?;
        let item = Card {
            changed: after.changed,
            ..item
        };
        require(
            reading.actions.len() <= 16
                && (reading.actions.is_empty() || page.is_some())
                && reading.actions.iter().all(|a| safe(&a.preview, 512)),
        )?;
        let detail = reading
            .detail
            .filter(|d| page.is_some() && d.valid(&self.state.request.words));
        let source = match self.evidence(item, reading.text, page, detail) {
            // A full evidence budget ends reading, not the run: the model
            // is told and answers from what it has.
            Err(Error::Capacity) => {
                self.dropped = Some("no room to keep more pages: answer from what was read".into());
                return Ok(());
            }
            // A page that turned out missing leaves no blank card behind.
            Err(Error::Invalid) if mode == ReadMode::Public => {
                self.dropped = take_why();
                self.close_unread(s.card).await;
                return Ok(());
            }
            other => other?,
        };
        self.actions = reading
            .actions
            .into_iter()
            .map(|action| Offer { source, action })
            .collect();
        Ok(())
    }

    /// Takes away a page this run opened but could not read, so a failed
    /// read leaves no blank card. The lead hears of it next turn.
    async fn close_unread(&mut self, card: CardId) {
        if self.state.sources.iter().any(|s| s.card == card) {
            return;
        }
        if self.submit(Intent::Remove(card)).await.is_ok() {
            let note = "a page could not be read and was closed; read another";
            self.dropped = Some(match self.dropped.take() {
                Some(d) => format!("{d}; {note}"),
                None => note.into(),
            });
        }
    }

    pub(super) fn evidence(
        &mut self,
        item: Card,
        mut text: String,
        page: Option<(String, String)>,
        detail: Option<Detail>,
    ) -> Result<Citation> {
        require(safe(&text, MAX_CONTEXT_ITEM_BYTES))?;
        // A missing page is not a source.
        if page.as_ref().is_some_and(|(_, title)| {
            let t = title.to_lowercase();
            ["not found", "404", "page unavailable", "access denied"]
                .iter()
                .any(|w| t.contains(w))
        }) {
            return Err(why("that page was not found; choose another".into()));
        }
        let bytes = self
            .state
            .sources
            .iter()
            .map(|s| s.text.len())
            .sum::<usize>();
        let selected = |id| self.state.request.selected.iter().any(|s| s.card == id);
        // One long page keeps its beginning and leaves room for the others.
        let room = MAX_PAGE_EVIDENCE.min(MAX_EVIDENCE.saturating_sub(bytes));
        if !selected(item.id) && text.len() > room && room >= 2048 {
            let mut end = text[..room].rfind('\n').unwrap_or(room);
            while !text.is_char_boundary(end) {
                end -= 1;
            }
            text.truncate(end);
        }
        let selected_bytes = self
            .state
            .sources
            .iter()
            .filter(|s| selected(s.card))
            .map(|s| s.text.len())
            .sum::<usize>();
        if self.state.sources.len() >= MAX_SOURCES
            || bytes + text.len() > MAX_EVIDENCE
            || (selected(item.id) && selected_bytes + text.len() > MAX_CONTEXT_TOTAL_BYTES)
        {
            return Err(Error::Capacity);
        }
        let source = self.state.sources.len() as Citation + 1;
        self.state.sources.push(Source {
            card: item.id,
            changed: item.changed,
            kind: item.kind,
            detail,
            text,
            page,
            extraction: WorkArtifactId::generate(),
        });
        self.log(Activity::Read(item.id, source));
        Ok(source)
    }

    pub(super) async fn command(&mut self, command: Command) -> Result<()> {
        match command {
            Command::Pause => {
                self.pending = None;
                self.actions.clear();
                self.status(TaskState::Waiting).await?;
                self.log(Activity::Paused);
            }
            Command::Stop => {
                self.pending = None;
                self.actions.clear();
                self.status(TaskState::Cancelled).await?;
                self.log(Activity::Stopped);
            }
            Command::Correct(words) => {
                if self.state.corrections.len() >= 16 {
                    return Err(Error::Capacity);
                }
                self.pending = None;
                self.actions.clear();
                let selected = &self.state.request.selected;
                self.state
                    .queue
                    .retain(|q| selected.iter().any(|s| s.card == q.card));
                self.state.corrections.push(words);
                if self.state.status != TaskState::Running {
                    self.status(TaskState::Running).await?;
                }
                self.log(Activity::Corrected);
            }
            Command::Decide(id, allow) => {
                if self
                    .pending
                    .as_ref()
                    .is_none_or(|(current, _)| *current != id)
                {
                    self.log(Activity::Refused);
                    return Ok(());
                }
                let (_, offer) = self.pending.take().ok_or(Error::Stale)?;
                self.status(TaskState::Running).await?;
                if allow {
                    self.log(Activity::Approved);
                    self.use_action(offer).await?;
                } else {
                    self.log(Activity::Declined);
                }
            }
        }
        Ok(())
    }

    async fn use_action(&mut self, offer: Offer) -> Result<()> {
        let source = self.source(offer.source)?;
        let item = card(&self.product, self.key().scope(), source.card).await?;
        if item.kind != source.kind || item.changed != source.changed {
            return Err(Error::Stale);
        }
        let effect = offer.action.effect;
        let job = Job::Use {
            card: item.id,
            changed: item.changed,
            action: offer.action,
        };
        if self.perform(job).await?.is_some() {
            self.log(Activity::Used(item.id, effect));
        }
        Ok(())
    }

    async fn perform(&mut self, job: Job) -> Result<Option<String>> {
        let View::Task(task) = self
            .product
            .read(self.key().scope(), Query::Task(self.key().run))
            .await?
        else {
            return Err(Error::Missing);
        };
        require(
            task.run
                && task.context.workspace == Some(self.key().workspace)
                && task.context.owner == Owner::Agent
                && task.state == TaskState::Running,
        )?;
        self.state.dispatching = true;
        self.actions.clear();
        self.save().await?;
        let (cancel, rx) = watch::channel(false);
        let key = self.key();
        let result = {
            let work = self.host.perform(key, job, rx);
            tokio::pin!(work);
            tokio::select! {
                biased;
                cmd=self.recv.recv()=>{
                    cancel.send_replace(true);
                    let status=tokio::time::timeout(Duration::from_secs(15),work).await.unwrap_or(Err(Error::Unknown));
                    (status,cmd)
                }
                status=&mut work=>(status,None),
                _=tokio::time::sleep(Duration::from_secs(u64::from(LIMITS.timeout_seconds)))=>{
                    cancel.send_replace(true);
                    (tokio::time::timeout(Duration::from_secs(15),work).await.unwrap_or(Err(Error::Unknown)),None)
                }
            }
        };
        let value = match result.0 {
            Ok(text) => Some(text),
            Err(Error::Invalid | Error::Stale | Error::Missing) => {
                self.log(Activity::Refused);
                None
            }
            Err(_) => {
                self.log(Activity::Uncertain);
                self.status(TaskState::NeedsYou).await?;
                self.save().await?;
                return Err(Error::Unknown);
            }
        };
        self.state.dispatching = false;
        if let Some(cmd) = result.1 {
            match cmd {
                Command::Pause => {
                    self.pending = None;
                    self.actions.clear();
                    self.status(TaskState::Waiting).await?;
                    self.log(Activity::Paused);
                }
                Command::Stop => {
                    self.status(TaskState::Cancelled).await?;
                    self.log(Activity::Stopped);
                }
                Command::Correct(words) => {
                    if self.state.corrections.len() >= 16 {
                        return Err(Error::Capacity);
                    }
                    self.state.corrections.push(words);
                    self.log(Activity::Corrected);
                }
                Command::Decide(..) => self.log(Activity::Refused),
            }
        }
        Ok(value)
    }

    pub(super) async fn execute(&mut self, tool: Tool) -> Result<()> {
        let key = self.key();
        match tool {
            Tool::Plan { steps } => {
                require(
                    (2..=5).contains(&steps.len())
                        && steps.iter().all(|s| safe(s, 80))
                        && self.state.plan.is_empty(),
                )?;
                self.state.plan = steps.clone();
                self.events.push(Event::Plan(steps));
            }
            Tool::WebFetch { url, parent } => {
                require(
                    safe(&url, 4096)
                        && valid_url(&url)
                        && parent.is_none_or(|c| self.state.admits(c)),
                )?;
                let target = zephium_agentic::ContextNavigationTarget::parse(&url)
                    .map_err(|_| Error::Invalid)?;
                require(
                    zephium_agentic::WorkBrowserDocumentPolicy::PublicQueryFinalization
                        .admits_request(&target),
                )?;
                let parsed = target.as_url();
                let host = parsed.host_str().ok_or(Error::Invalid)?;
                require(
                    parsed.scheme() == "https"
                        && public_host(host)
                        && parsed.port().is_none()
                        && parsed.username().is_empty()
                        && parsed.password().is_none()
                        && parsed.fragment().is_none()
                        && path_class(&url) != WorkPathClass::Action,
                )?;
                let directed = self.state.words().split_whitespace().any(|w| w == url);
                let found = self
                    .state
                    .sources
                    .iter()
                    .find(|s| {
                        matches!(s.kind, CardKind::Search(_))
                            && self.state.record.contains(&Activity::Search(s.card))
                            && s.text.split_whitespace().any(|w| w == url)
                    })
                    .map(|s| s.card);
                require(
                    directed || found.is_some() || (!self.private() && parsed.query().is_none()),
                )?;
                // One card per address, and a few per site: the canvas shows
                // what was read, not every attempt at it.
                let site = host.trim_start_matches("www.").to_owned();
                let (mut same_site, mut same) = (0, false);
                for (_, address) in self.opened_pages().await? {
                    let Ok(address) = url::Url::parse(&address) else {
                        continue;
                    };
                    if address.host_str().map(|h| h.trim_start_matches("www.")) == Some(&site) {
                        same_site += 1;
                        same |= same_page(&address, parsed);
                    }
                }
                if same || same_site >= MAX_PAGES_PER_SITE {
                    self.log(Activity::Refused);
                    return Ok(());
                }
                let item = self
                    .open(
                        Open::Page {
                            title: host.to_owned(),
                            url,
                        },
                        parent.or(found),
                    )
                    .await?;
                let item = self.lay_out(item).await;
                self.log(Activity::Opened(item.id));
                self.queue(item);
            }
            Tool::ReadResults { urls } => {
                require(self.host.reads_results() && self.state.fetches.is_empty())?;
                if urls.len() > MAX_FETCHES {
                    return Err(why(format!("read at most {MAX_FETCHES} results at once")));
                }
                let mut fresh = 0;
                for url in urls {
                    let Ok(parsed) = url::Url::parse(&url) else {
                        continue;
                    };
                    let Some(search) = self.result_of(&url) else {
                        continue;
                    };
                    if self.read_already(&parsed)
                        || self.state.fetches.iter().any(|(_, u)| *u == url)
                    {
                        continue;
                    }
                    fresh += 1;
                    self.events
                        .push(Event::Result(search, url.clone(), Fetch::Reading));
                    self.state.fetches.push((search, url));
                }
                if fresh == 0 {
                    return Err(why(
                        "read_results takes result addresses of this run's searches that were not read yet"
                            .into(),
                    ));
                }
            }
            Tool::WebSearch { query } => {
                // Searching again and again is a loop, not research.
                let searches = self
                    .state
                    .record
                    .iter()
                    .filter(|a| matches!(a, Activity::Search(_)))
                    .count();
                if searches >= MAX_SEARCHES {
                    return Err(why(format!(
                        "no searches left after {MAX_SEARCHES}: read_results from the results you have"
                    )));
                }
                require(
                    validate_public_search_query(&query).is_ok()
                        && crate::work_agent::public_query_allowed(
                            &query,
                            &self.state.words(),
                            self.private(),
                        ),
                )?;
                let item = self.open(Open::Search(query), None).await?;
                let item = self.lay_out(item).await;
                self.log(Activity::Search(item.id));
                self.queue(item);
            }
            Tool::Read { card: id } => {
                require(self.state.admits(id))?;
                let item = card(&self.product, key.scope(), id).await?;
                if let Some(selected) = self.state.request.selected.iter().find(|s| s.card == id) {
                    require(selected.quote.is_none() && selected.changed == item.changed)?;
                }
                self.queue(item);
            }
            Tool::Arrange { card: id, bounds } => {
                require(self.state.admits(id) && bounds.valid())?;
                let item = card(&self.product, key.scope(), id).await?;
                require(item.placed_by == PlacedBy::System)?;
                self.submit(Intent::Place {
                    card: id,
                    bounds,
                    by: PlacedBy::System,
                })
                .await?;
                self.log(Activity::Arranged(id));
            }
            Tool::Note { text, source } => {
                require(safe(&text, 8192))?;
                let from = self.state.source(source)?.card;
                let op = self
                    .product
                    .edit(
                        key.scope(),
                        self.state.revision,
                        CanvasEdit::Note { note: None, text },
                    )
                    .await?;
                self.state.revision = op.revision;
                let item = self.new_card(&op).await?;
                self.submit(Intent::Connect {
                    from,
                    to: item.id,
                    connected: true,
                })
                .await?;
                self.log(Activity::Note(item.id));
            }
            Tool::Workflow { id } => {
                require(self.state.request.workflows.contains(&id))?;
                let View::Workflow(detail) =
                    self.product.read(key.scope(), Query::Workflow(id)).await?
                else {
                    return Err(Error::Missing);
                };
                let title = detail.workflow.name.clone();
                if let Some(text) = self.perform(Job::Workflow(detail.workflow)).await? {
                    self.log(Activity::Workflow(id));
                    self.save().await?;
                    if self.state.status.closed() || !safe(&text, MAX_CONTEXT_ITEM_BYTES) {
                        return Ok(());
                    }
                    let item = self
                        .open(
                            Open::Reference {
                                kind: CardKind::WorkflowBoard(id),
                                title,
                            },
                            None,
                        )
                        .await?;
                    self.evidence(item, text, None, None)?;
                }
            }
            Tool::Use { source, index } => {
                require(self.actions.get(index).is_some_and(|a| a.source == source))?;
                let offer = self.actions.remove(index);
                self.actions.clear();
                if offer.action.effect == Effect::Local {
                    self.use_action(offer).await?;
                } else {
                    let id = ResourceId::generate();
                    let card = self.state.source(source)?.card;
                    let effect = offer.action.effect;
                    let preview = offer.action.preview.clone();
                    let target = offer.action.target.clone();
                    self.status(TaskState::NeedsYou).await?;
                    self.pending = Some((id, offer));
                    self.events.push(Event::Permission(Permission {
                        id,
                        card,
                        effect,
                        target,
                        preview,
                    }));
                    self.log(Activity::Asked(card, effect));
                }
            }
            Tool::Learned { what, source } => {
                self.state.source(source)?;
                require(safe(&what, 512) && self.state.learned.len() < 16)?;
                let learned = Learned {
                    by: key,
                    what,
                    from: source,
                    applies: AppliesTo::Workspace(key.workspace),
                };
                let cited = self.state.source(source)?;
                self.product
                    .propose(
                        key.scope(),
                        Proposal::Learn(Learning {
                            text: learned.what.clone(),
                            source: format!("{}@{} (run {})", cited.card, cited.changed, key.run),
                            by: Owner::Agent,
                            applies: learned.applies,
                            links: vec![],
                        }),
                    )
                    .await?;
                self.state.learned.push(learned.clone());
                self.events.push(Event::Learned(learned));
                self.log(Activity::Learned(source));
            }
            Tool::Publish { block } => self.publish(block).await?,
            Tool::Finish {} => {
                // An answer from several pages is built, not only written.
                let pages = self
                    .state
                    .sources
                    .iter()
                    .filter(|s| s.page.is_some())
                    .count();
                let built = self
                    .answer()
                    .blocks()
                    .iter()
                    .any(|b| !matches!(b.part, Part::Control { .. } | Part::Text { .. }));
                require(pages < 2 || built)?;
                // A control that moves nothing is not offered to the person.
                let mut answer = self.answer().clone();
                if answer.drop_idle_controls() {
                    answer.render(&self.state.sources, &self.state.request.words)?;
                    self.state.answer = answer;
                }
                // A search list is where reading starts, not an answer.
                let searched = self
                    .state
                    .record
                    .iter()
                    .any(|a| matches!(a, Activity::Search(_)));
                if searched && pages < 3 && self.host.reads_results() {
                    return Err(why(format!(
                        "only {pages} pages read; read_results from the search results before finishing"
                    )));
                }
                require(
                    self.answer()
                        .blocks()
                        .iter()
                        .any(|b| !matches!(b.part, Part::Control { .. }))
                        || self.state.record.iter().any(|a| {
                            matches!(
                                a,
                                Activity::Used(..)
                                    | Activity::Note(_)
                                    | Activity::Workflow(_)
                                    | Activity::Arranged(_)
                            )
                        }),
                )?;
                self.status(TaskState::Done).await?;
                self.log(Activity::Finished);
            }
        }
        Ok(())
    }

    /// The pages this run opened, with their addresses now.
    async fn opened_pages(&self) -> Result<Vec<(CardId, String)>> {
        let scope = self.key().scope();
        let mut pages = Vec::new();
        for a in &self.state.record {
            let Activity::Opened(id) = *a else {
                continue;
            };
            let Ok(item) = card(&self.product, scope, id).await else {
                continue;
            };
            if let CardKind::Page(page) = item.kind
                && let View::Page { url, .. } = self.product.read(scope, Query::Page(page)).await?
            {
                pages.push((id, url));
            }
        }
        Ok(pages)
    }

    /// The search of this run that listed `url`.
    fn result_of(&self, url: &str) -> Option<CardId> {
        self.state
            .sources
            .iter()
            .find(|s| {
                matches!(s.kind, CardKind::Search(_))
                    && s.page.is_none()
                    && self.state.record.contains(&Activity::Search(s.card))
                    && s.text.split_whitespace().any(|w| w == url)
            })
            .map(|s| s.card)
    }

    fn read_already(&self, url: &url::Url) -> bool {
        self.state.sources.iter().any(|s| {
            s.page
                .as_ref()
                .and_then(|(u, _)| url::Url::parse(u).ok())
                .is_some_and(|u| same_page(&u, url))
        })
    }

    /// Read the waiting results side by side. What fails is shown as such
    /// and costs the run nothing.
    pub(super) async fn fetch(&mut self) -> Result<()> {
        let key = self.key();
        let jobs = self.state.fetches.clone();
        let host = self.host.clone();
        let reads = futures_util::future::join_all(jobs.iter().map(|(card, url)| {
            let host = host.clone();
            let (card, url) = (*card, url.clone());
            async move {
                tokio::time::timeout(Duration::from_secs(30), host.read_result(key, card, url))
                    .await
                    .unwrap_or(Err(Error::Unavailable))
            }
        }));
        let results = tokio::select! {
            biased;
            cmd=self.recv.recv()=>return self.command(cmd.ok_or(Error::Stale)?).await,
            results=reads=>results,
        };
        self.state.fetches.clear();
        for ((search, url), result) in jobs.into_iter().zip(results) {
            let fetched = match result {
                Ok((title, text))
                    if safe(&title, MAX_CONTEXT_TAB_TITLE_BYTES)
                        && url::Url::parse(&url).is_ok_and(|u| !self.read_already(&u)) =>
                {
                    let item = card(&self.product, key.scope(), search).await?;
                    match self.evidence(item, text, Some((url.clone(), title)), None) {
                        Ok(n) => Fetch::Read(n),
                        Err(Error::Capacity | Error::Invalid) => Fetch::Failed,
                        Err(e) => return Err(e),
                    }
                }
                _ => Fetch::Failed,
            };
            self.events.push(Event::Result(search, url, fetched));
        }
        Ok(())
    }

    /// Lay the run out left to right: the question, a column of what it
    /// searches and opens, then the answer.
    /// The run reads left to right: the question, its searches, the pages
    /// it opened, then the answer.
    async fn lay_out(&mut self, item: Card) -> Card {
        // A card someone else moved meanwhile keeps its place.
        match self.place_run_card(&item).await {
            Ok(Some(placed)) => placed,
            _ => item,
        }
    }

    async fn place_run_card(&mut self, item: &Card) -> Result<Option<Card>> {
        const GAP: i32 = 120;
        const COLUMN: u16 = 480;
        let scope = self.key().scope();
        let agent = card(&self.product, scope, self.state.agent).await?.bounds;
        let searches = agent.x + i32::from(agent.width) + GAP;
        let pages = searches + i32::from(COLUMN) + 80;
        let column = match item.kind {
            CardKind::Search(_) => searches,
            _ => pages,
        };
        let mut bottom = None::<i32>;
        for a in &self.state.record {
            let (Activity::Opened(id) | Activity::Search(id)) = *a else {
                continue;
            };
            if id == item.id {
                continue;
            }
            if let Ok(c) = card(&self.product, scope, id).await
                && c.bounds.x == column
            {
                let end = c.bounds.y + i32::from(c.bounds.height);
                bottom = Some(bottom.map_or(end, |b| b.max(end)));
            }
        }
        let y = bottom.map_or(agent.y, |b| b + 40);
        let bounds = match item.kind {
            CardKind::Answer(_) => Bounds {
                x: pages + i32::from(COLUMN) + GAP,
                y: agent.y,
                width: 1200,
                height: 960,
            },
            CardKind::Search(_) => Bounds {
                x: column,
                y,
                width: COLUMN,
                height: 320,
            },
            _ => Bounds {
                x: column,
                y,
                width: COLUMN,
                height: 360,
            },
        };
        if !bounds.valid() || item.placed_by != PlacedBy::System {
            return Ok(None);
        }
        self.submit(Intent::Place {
            card: item.id,
            bounds,
            by: PlacedBy::System,
        })
        .await?;
        card(&self.product, scope, item.id).await.map(Some)
    }

    fn private(&self) -> bool {
        self.state.request.workspace
            || !self.state.request.selected.is_empty()
            || !self.state.request.workflows.is_empty()
    }

    fn queue(&mut self, item: Card) {
        self.state.queue.push(Selection {
            card: item.id,
            changed: item.changed,
            quote: None,
        });
    }

    pub(super) async fn publish(&mut self, mut block: Block) -> Result<()> {
        let left_out = match answer::prune(&mut block.part, &self.state.sources) {
            // A quote nobody wrote is left out; the rest of the answer stands.
            Err(Error::Invalid) if matches!(block.part, Part::Excerpt { .. }) => {
                self.dropped = take_why();
                return Ok(());
            }
            other => other?,
        };
        if !left_out.is_empty() && self.noted.insert(block.id) {
            self.dropped = Some(format!(
                "block {} is published with a dash where no source says: {}. Fill one only with words copied from a source; otherwise go on",
                block.id,
                left_out.join("; ")
            ));
        }
        let mut answer = self.answer().clone();
        answer.put(block.clone())?;
        let mut values = match answer.render(&self.state.sources, &self.state.request.words) {
            // A quote is a garnish: one that cannot stand is left out.
            Err(Error::Invalid) if matches!(block.part, Part::Excerpt { .. }) => {
                self.dropped = Some(
                    take_why()
                        .unwrap_or_else(|| "excerpt left out: quote a page that was read".into()),
                );
                return Ok(());
            }
            other => other?,
        };
        if self.state.card.is_none() {
            let title = truncate(&self.state.request.words, 160).0;
            let draft = ResourceDraft {
                title: title.clone(),
                pinned: false,
                related: vec![],
                content: ResourceContent::Object {
                    object: WorkObjectV1 {
                        version: 1,
                        provenance: None,
                        evidence: vec![],
                        data: WorkArtifactDataV1::Document {
                            paragraphs: vec![title.clone()],
                            formatted: None,
                        },
                    },
                },
            };
            // The product resource gives the card its stable identity. The
            // revisioned document is resolved through RunService::document.
            let op = self.submit(Intent::CreateObject(Box::new(draft))).await?;
            let resource = op
                .changes
                .iter()
                .find_map(|c| match c {
                    Change::Resource(id) => Some(*id),
                    _ => None,
                })
                .ok_or(Error::Unavailable)?;
            let item = self
                .open(
                    Open::Reference {
                        title,
                        kind: CardKind::Answer(resource),
                    },
                    None,
                )
                .await?;
            let item = self.lay_out(item).await;
            self.state.card = Some((item.id, resource));
            self.log(Activity::Answer(item.id));
        }
        let before = self.outputs()?;
        self.state.answer = answer;
        for b in self.state.answer.blocks() {
            let output = values.remove(&b.id).ok_or(Error::Invalid)?;
            if b.id == block.id || before.get(&b.id) != Some(&output) {
                self.events.push(Event::Part(b.clone(), output));
            }
        }
        self.log(Activity::Part(block.id));
        Ok(())
    }
}
