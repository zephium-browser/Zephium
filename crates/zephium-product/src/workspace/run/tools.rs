use super::*;
use crate::workspace::evidence::same_page;
use zephium_core::{
    resources::{ResourceContent, ResourceDraft, WorkObjectV1},
    work::{
        artifact::{public_host, WorkArtifactDataV1},
        runtime::{path_class, WorkPathClass},
        search::validate_public_search_query,
    },
};

const MAX_PAGES_PER_SITE: usize = 3;

impl<H: Host + Checkpoints + 'static> Run<H> {
    /// Takes in a card read as it stands on the canvas.
    pub(super) async fn land_card(
        &mut self,
        s: Selection,
        item: Card,
        mode: ReadMode,
        result: Result<Reading>,
    ) -> Result<()> {
        let key = self.key();
        let reading = match result {
            Err(Error::Consent) => {
                self.log(Activity::Declining);
                self.close_unread(s.card).await;
                return Ok(());
            }
            // A page the run opened may move on while it is read.
            Err(Error::Stale) if mode == ReadMode::Public => {
                self.close_unread(s.card).await;
                return Ok(());
            }
            Err(Error::Missing | Error::Invalid | Error::Unavailable) => {
                if mode == ReadMode::Public {
                    self.close_unread(s.card).await;
                } else {
                    self.log(Activity::Refused);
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
            // A page the run opened is cited at its exact address; the
            // person's own pages keep theirs short.
            Some((
                if mode == ReadMode::Public {
                    url
                } else {
                    tab.url()
                },
                tab.title,
            ))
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
        let search = matches!(item.kind, CardKind::Search(_));
        let id = item.id;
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
        let read = Activity::Read(id, source);
        if search {
            // A result list is where reading starts, not a page that was read.
            self.state.record.push(read);
        } else {
            // Read as it stands in the window, banner and all.
            self.unseen.retain(|(c, _)| *c != id);
            self.log(read);
        }
        self.actions = reading
            .actions
            .into_iter()
            .map(|action| Offer { source, action })
            .collect();
        Ok(())
    }

    /// Takes away a page this run opened but could not read, so a failed
    /// read leaves no blank card. The lead hears of it next turn.
    pub(super) async fn close_unread(&mut self, card: CardId) {
        self.unseen.retain(|(c, _)| *c != card);
        if self.state.sources.iter().any(|s| s.card == card) {
            return;
        }
        if self.submit(Intent::Remove(card)).await.is_ok() {
            let note = "a page could not be read and was closed";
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
            [
                "not found",
                "404",
                "page unavailable",
                "access denied",
                "just a moment",
                "attention required",
                "verify you are human",
                "are you a robot",
            ]
            .iter()
            .any(|w| t.contains(w))
        }) {
            return Err(why("that page did not open; choose another".into()));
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
            dated: None,
            picture: None,
            extraction: WorkArtifactId::generate(),
        });
        Ok(source)
    }

    pub(super) async fn command(&mut self, command: Command) -> Result<()> {
        match command {
            Command::Pause => {
                self.halt();
                self.status(TaskState::Waiting).await?;
                self.log(Activity::Paused);
            }
            Command::Stop => {
                self.halt();
                self.close_early(false).await;
                self.status(TaskState::Cancelled).await?;
                self.log(Activity::Stopped);
            }
            Command::Correct(words) => {
                if self.state.corrections.len() >= 16 {
                    return Err(Error::Capacity);
                }
                self.pending = None;
                self.actions.clear();
                // The turn was answering another question. What is being read
                // is still worth having.
                self.turn = None;
                self.closing = false;
                self.repairs = 0;
                self.written = false;
                self.calls = 0;
                self.dug = false;
                self.stalls = 0;
                self.state.refusal = None;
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
                    self.use_action(offer, true).await?;
                } else {
                    self.log(Activity::Declined);
                }
            }
        }
        Ok(())
    }

    /// Says of pages still on their way into view that they were read.
    fn say_read(&mut self) {
        self.showing.abort_all();
        for (id, n) in std::mem::take(&mut self.unseen) {
            if let Some(n) = n {
                self.events.push(Event::Step(Activity::Read(id, n)));
            }
        }
    }

    /// An opened page as the person sees it. One that stays covered by a
    /// consent banner, or blank, leaves the canvas; its words came without
    /// accepting anything and stay a source under the search that found it.
    pub(super) async fn seen(&mut self, id: CardId, shown: Shown) -> Result<()> {
        let Some(at) = self.unseen.iter().position(|(c, _)| *c == id) else {
            return Ok(());
        };
        self.trace(|| format!("page {shown:?}"));
        let read = self.unseen[at].1;
        if shown == Shown::Clear {
            self.unseen.remove(at);
            if let Some(n) = read {
                self.events.push(Event::Step(Activity::Read(id, n)));
            }
            return Ok(());
        }
        // Not read yet: it is judged again with its words.
        let Some(n) = read else {
            self.showing.spawn(async move {
                tokio::time::sleep(Duration::from_millis(700)).await;
                (id, shown)
            });
            return Ok(());
        };
        self.unseen.remove(at);
        let scope = self.key().scope();
        let mut search = None;
        let from = card(&self.product, scope, id).await.ok().map(|c| c.origin);
        let parent = match from {
            Some(Origin::Card(c) | Origin::Search(c) | Origin::Result(c, _)) => Some(c),
            _ => None,
        };
        for c in parent
            .into_iter()
            .chain(self.state.record.iter().filter_map(|a| match a {
                Activity::Search(c) => Some(*c),
                _ => None,
            }))
        {
            if let Ok(c) = card(&self.product, scope, c).await
                && matches!(c.kind, CardKind::Search(_))
            {
                search = Some(c);
                break;
            }
        }
        let source = self
            .state
            .sources
            .get_mut(usize::from(n).wrapping_sub(1))
            .filter(|s| s.card == id);
        let (Some(search), Some(source)) = (search, source) else {
            self.events.push(Event::Step(Activity::Read(id, n)));
            return Ok(());
        };
        let url = source.page.as_ref().map(|(u, _)| u.clone());
        (source.card, source.changed, source.kind) = (search.id, search.changed, search.kind);
        for step in &mut self.state.record {
            if *step == Activity::Read(id, n) {
                *step = Activity::Read(search.id, n);
            }
        }
        if let Some(url) = url {
            self.events
                .push(Event::Result(search.id, url, Fetch::Read(n)));
        }
        if shown == Shown::Covered {
            self.log(Activity::Declining);
        }
        // Gone already is as good.
        let _ = self.submit(Intent::Remove(id)).await;
        Ok(())
    }

    /// Ends what is under way. What was found stays in the journal.
    fn halt(&mut self) {
        self.say_read();
        self.pending = None;
        self.actions.clear();
        self.turn = None;
        self.closing = false;
        self.work.clear();
    }

    async fn use_action(&mut self, offer: Offer, approved: bool) -> Result<()> {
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
            approved,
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
                    let grace=if matches!(cmd,Some(Command::Pause)){3}else{15};
                    let status=tokio::time::timeout(Duration::from_secs(grace),work).await.unwrap_or(Err(Error::Unknown));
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
            Tool::Plan {
                steps,
                name,
                design,
            } => {
                // A plan already shown stays; it is not worth a turn.
                if !self.state.plan.is_empty() {
                    return Ok(());
                }
                let steps: Vec<String> = steps
                    .iter()
                    .map(|s| truncate(s, 80).0)
                    .filter(|s| safe(s, 80))
                    .take(5)
                    .collect();
                if steps.len() < 2 {
                    return Err(why("give two to four nonempty steps".into()));
                }
                if design.as_ref().is_some_and(|d| !d.valid()) {
                    return Err(why("provide a language code, up to three short controls and either no options or two to eleven distinct names under 64 bytes".into()));
                }
                let mut design = design;
                if let Some(d) = &mut design {
                    d.controls_for(&self.state.words())?;
                }
                self.state.answer.design = design;
                self.state.plan = steps.clone();
                self.events.push(Event::Plan(steps));
                self.name_workspace(name.as_deref()).await?;
            }
            Tool::WebFetch { url, parent } => {
                require(safe(&url, 4096) && valid_url(&url))?;
                if let Some(id) = parent {
                    require(
                        self.state
                            .admits(&card(&self.product, key.scope(), id).await?),
                    )?;
                }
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
                let (id, seen) = (item.id, self.host.present(key, item.id));
                self.showing.spawn(async move { (id, seen.await) });
                self.unseen.push((id, None));
                self.queue(item);
            }
            Tool::Trust { sites } => {
                self.trusted = sites
                    .iter()
                    .filter_map(|s| {
                        let s = s.trim().to_ascii_lowercase();
                        let s = s.trim_start_matches("https://").trim_start_matches("www.");
                        let s = s.split('/').next()?;
                        (s.contains('.') && safe(s, 80)).then(|| s.to_owned())
                    })
                    .take(10)
                    .collect();
            }
            Tool::ReadResults { urls } => {
                require(self.host.reads_results())?;
                let mut fresh = 0;
                for url in urls {
                    let Ok(parsed) = url::Url::parse(&url) else {
                        continue;
                    };
                    let Some(search) = self.result_of(&url) else {
                        continue;
                    };
                    if self.read_already(&parsed)
                        || self.state.tried.contains(&url)
                        || self.state.fetches.iter().any(|(_, u)| *u == url)
                        || self.state.fetches.len() >= MAX_FETCHES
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
            Tool::WebSearch { query, step } => {
                if self
                    .queries
                    .iter()
                    .any(|q| q.eq_ignore_ascii_case(query.trim()))
                {
                    return Ok(());
                }
                // Searching again and again is a loop, not research.
                if self.state.searches_left() == 0 {
                    return Err(why(
                        "no searches left; write the answer from the pages that were read".into(),
                    ));
                }
                require(
                    validate_public_search_query(&query).is_ok()
                        && super::query::public_query_allowed(
                            &query,
                            &self.state.words(),
                            self.private(),
                        ),
                )?;
                self.queries.push(query.trim().to_owned());
                let item = self.open(Open::Search(query), None).await?;
                let item = self.lay_out(item).await;
                self.log(Activity::Search(item.id));
                if let Some(step) = step
                    .and_then(|n| n.checked_sub(1))
                    .filter(|n| usize::from(*n) < self.state.plan.len())
                {
                    self.state.serves.push((item.id, step));
                    self.events.push(Event::Serves(item.id, step.into()));
                }
                self.queue(item);
            }
            Tool::Read { card: id } => {
                let item = card(&self.product, key.scope(), id).await?;
                require(self.state.admits(&item))?;
                if let Some(selected) = self.state.request.selected.iter().find(|s| s.card == id) {
                    require(selected.quote.is_none() && selected.changed == item.changed)?;
                }
                self.queue(item);
            }
            Tool::Arrange { card: id, bounds } => {
                let item = card(&self.product, key.scope(), id).await?;
                require(
                    self.state.admits(&item)
                        && bounds.valid()
                        && item.placed_by == PlacedBy::System,
                )?;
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
                    let id = item.id;
                    let source = self.evidence(item, text, None, None)?;
                    self.log(Activity::Read(id, source));
                }
            }
            Tool::Use { source, index } => {
                require(self.actions.get(index).is_some_and(|a| a.source == source))?;
                let offer = self.actions.remove(index);
                self.actions.clear();
                use crate::authority::{self, Ask, Caller, Decision};
                match authority::admit(
                    Caller::Agent(key),
                    &Ask::Act {
                        owner: key.run,
                        effect: offer.action.effect,
                        approved: false,
                    },
                ) {
                    Decision::Refused(_) => return Err(Error::Invalid),
                    Decision::Allowed => self.use_action(offer, false).await?,
                    Decision::NeedsYou(effect) => {
                        let id = ResourceId::generate();
                        let card = self.state.source(source)?.card;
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
            Tool::Explain {
                title,
                why: reason,
                change,
                disagreement,
                sources,
            } => {
                require(
                    self.answer().has_verdict()
                        && safe(&title, 160)
                        && safe(&reason, 1024)
                        && safe(&change, 1024)
                        && (disagreement.is_empty()
                            || (safe(&disagreement, 1024)
                                && sources.iter().any(|id| Some(id) != sources.first())))
                        && sources
                            .iter()
                            .all(|n| self.state.source(*n).is_ok_and(|s| s.page.is_some())),
                )?;
                let id = (100..=164)
                    .find(|id| !self.answer().blocks().iter().any(|b| b.id == *id))
                    .ok_or(Error::Capacity)?;
                let text = [reason, change, disagreement]
                    .into_iter()
                    .filter(|s| !s.is_empty())
                    .collect::<Vec<_>>()
                    .join(" ");
                let block = Block {
                    id,
                    part: Part::Text {
                        title,
                        text,
                        sources,
                        cases: vec![],
                        values: vec![],
                    },
                };
                self.answer().check_context(&block)?;
                self.publish_checked(block).await?;
            }
            Tool::Schedule(schedule) => {
                let design = self.answer().design.as_ref().ok_or(Error::Invalid)?;
                let answer = schedule.build(design, &self.state.sources, &self.state.words())?;
                let values = answer.render(&self.state.sources, &self.state.request.words)?;
                self.show_answer(answer, values, 4).await?;
            }
            Tool::Insufficient { sources } => {
                require(
                    !sources.is_empty()
                        && sources
                            .iter()
                            .all(|n| self.state.source(*n).is_ok_and(|s| s.page.is_some())),
                )?;
                let block = self.answer().abstain(sources)?;
                self.publish_checked(block).await?;
            }
            Tool::Finish {} => {
                // An incomplete comparison can be continued, but must never
                // be marked done with an unsupported pick or inert controls.
                if let Some(reason) = self.answer().missing_parts() {
                    if self.calls >= 5 {
                        return Err(Error::Unavailable);
                    }
                    return Err(why(reason));
                }
                if !self.answer().insufficient() && self.answer().design.is_some() {
                    self.answer()
                        .tried(&self.state.sources, &self.state.request.words)?;
                }
                if self
                    .answer()
                    .design
                    .as_ref()
                    .is_some_and(|d| d.choice == Choice::Recommend)
                    && !self
                        .answer()
                        .blocks()
                        .iter()
                        .any(|b| matches!(&b.part,Part::Text{title,..} if !title.is_empty()))
                {
                    return Err(why(
                        "publish a cited text lead with a short title, matching the pick".into(),
                    ));
                }
                // A cited explanation can stand alone, including a gap
                // documented across the relevant pages.
                let pages = self.pages();
                let built = self
                    .answer()
                    .blocks()
                    .iter()
                    .any(|b| !matches!(b.part, Part::Control { .. } | Part::Text { .. }));
                let cited_text = self.answer().design.as_ref().is_some_and(|d| d.choice == Choice::None)
                    && self.answer().blocks().iter().any(|b| matches!(&b.part,Part::Text{sources,..} if sources.iter().any(|s| Some(s) != sources.first())));
                if pages >= 2 && !built && !self.answer().insufficient() && !cited_text {
                    return Err(why(
                        "publish the table, plan, diagram or chart the question needs".into(),
                    ));
                }
                // A control that moves nothing is not offered to the person.
                let mut answer = self.answer().clone();
                if answer.drop_idle_controls() {
                    answer.render(&self.state.sources, &self.state.request.words)?;
                    self.state.answer = answer;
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
                self.say_read();
                if !self.named && self.state.plan.is_empty() {
                    self.name_workspace(None).await?;
                }
                self.status(TaskState::Done).await?;
                self.log(Activity::Finished);
            }
        }
        Ok(())
    }

    /// The pages this run opened, with their addresses now.
    pub(super) async fn opened_pages(&self) -> Result<Vec<(CardId, String)>> {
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

    pub(super) fn read_already(&self, url: &url::Url) -> bool {
        self.state.sources.iter().any(|s| {
            s.page
                .as_ref()
                .and_then(|(u, _)| url::Url::parse(u).ok())
                .is_some_and(|u| same_page(&u, url))
        })
    }

    /// The run reads left to right: the question, its searches, the pages
    /// it opened, then the answer.
    pub(super) async fn lay_out(&mut self, item: Card) -> Card {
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
        let opened = self.state.record.iter().filter_map(|a| match a {
            Activity::Opened(id) | Activity::Search(id) => Some(*id),
            _ => None,
        });
        let pictures = self
            .state
            .sources
            .iter()
            .filter(|s| matches!(s.kind, CardKind::Image(_)))
            .map(|s| s.card);
        for id in opened.chain(pictures) {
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
            || self.state.chosen().next().is_some()
            || self.state.earlier.private
            || !self.state.request.workflows.is_empty()
    }

    fn queue(&mut self, item: Card) {
        self.state.queue.push(Selection {
            card: item.id,
            changed: item.changed,
            quote: None,
        });
    }

    /// Names the workspace after the work, unless someone named it.
    async fn name_workspace(&mut self, name: Option<&str>) -> Result<()> {
        self.named = true;
        let name = whole_name(name.unwrap_or_default())
            .or_else(|| whole_name(&self.state.request.words))
            .filter(|n| safe(n, 160));
        let Some(name) = name else {
            return Ok(());
        };
        let scope = self.key().scope();
        let snapshot = self.product.snapshot(scope).await?;
        let unnamed = snapshot
            .active
            .iter()
            .find(|w| Some(w.id) == scope.workspace)
            .is_some_and(|w| {
                let rest = w.name.trim().strip_prefix("New workspace");
                // The window calls it after its first card: the question,
                // often cut.
                let made = w.name.trim().trim_end_matches(['…', '.']).trim_end();
                (!made.is_empty() && self.state.request.words.trim().starts_with(made))
                    || rest.is_some_and(|n| n.trim().is_empty() || n.trim().parse::<u32>().is_ok())
            });
        if unnamed {
            // A name is a convenience; the run goes on without one.
            let _ = self
                .product
                .submit(scope, snapshot.revision, Intent::RenameWorkspace(name))
                .await;
        }
        Ok(())
    }

    pub(super) async fn publish(&mut self, block: Block) -> Result<()> {
        if self.answer().accepts(&block)? {
            self.publish_checked(block).await?;
        }
        Ok(())
    }

    pub(super) async fn publish_checked(&mut self, mut block: Block) -> Result<()> {
        if let Part::Image { source, .. } = block.part
            && !matches!(self.state.source(source)?.kind, CardKind::Image(_))
        {
            return self.picture(block, source);
        }
        answer::fit(&mut block.part);
        // A table without its total has no point; anything else it lacks is
        // asked for once.
        let unworked = answer::unworked(&block.part, &self.state.sources);
        // Never let pruning turn an intermediate row into the verdict.
        let total = unworked
            .as_ref()
            .is_some_and(|u| u.1 || self.answer().design.as_ref().is_some_and(Design::ranked));
        let mut lacks: Vec<_> = unworked
            .map(|u| u.0)
            .into_iter()
            .chain(answer::wordy(&block.part))
            .collect();
        if !lacks.is_empty() && (self.asked.insert(block.id) || total) {
            // An amount no page gives may be looked for once more.
            if total && !self.sought {
                self.sought = true;
                self.lacking = true;
                lacks.push("or get the missing amount first with one web_search".into());
            }
            return Err(why(lacks.join("; ")));
        }
        match self.answer().place(&block) {
            Some(id) => block.id = id,
            None => {
                self.dropped = Some(format!(
                    "block {} was left out: another text already says it",
                    block.id
                ));
                return Ok(());
            }
        }
        // The lead gives its reason in two sentences.
        let lead = self
            .answer()
            .blocks()
            .iter()
            .find(|b| matches!(b.part, Part::Text { .. }))
            .is_none_or(|b| b.id == block.id);
        if lead && let Some(rest) = answer::brief(&mut block.part) {
            self.dropped = Some(format!(
                "the lead keeps two sentences; left out: \"{rest}\". Say it in another part if it matters"
            ));
        }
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
        // Key numbers that were none are not missed.
        if matches!(&block.part, Part::Figures { items } if items.is_empty()) {
            return Ok(());
        }
        if let Some(note) = self.answer().choice(&mut block.part)? {
            self.dropped = Some(note);
        }
        // The lead is written in the person's language, also where the
        // question is only names.
        let mut said = self.state.words();
        let texts = self.answer().blocks().iter().map(|b| &b.part);
        for part in texts.chain([&block.part]) {
            if let Part::Text { text, .. } = part {
                said.push(' ');
                said.push_str(text);
            }
        }
        let language = self.answer().design.as_ref().map_or_else(
            || if money::english(&said) { "en" } else { "" },
            |d| d.language.as_str(),
        );
        answer::one_way(&mut block.part, language);
        answer::unsupported(&block.part, &self.state.sources, &self.state.words())?;
        let mut answer = self.answer().clone();
        answer.put(block.clone())?;
        self.answer()
            .check_sums(&block.part, &self.state.sources, &self.state.words())?;
        let values = match answer.refresh(&self.state.sources, &self.state.request.words) {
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
        if answer.coarse(block.id, &self.state.sources) {
            return Err(why(
                "the chart's numbers are too small for whole units; use a smaller unit or leave it out"
                    .into(),
            ));
        }
        self.show_answer(answer, values, block.id).await
    }

    async fn show_answer(
        &mut self,
        answer: Answer,
        mut values: BTreeMap<u16, Output>,
        changed: u16,
    ) -> Result<()> {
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
        let old = std::mem::replace(&mut self.state.answer, answer);
        for (i, b) in self.state.answer.blocks().iter().enumerate() {
            let output = values.remove(&b.id).ok_or(Error::Invalid)?;
            if b.id == changed
                || old.blocks().get(i) != Some(b)
                || before.get(&b.id) != Some(&output)
            {
                self.events.push(Event::Part(b.clone(), output));
            }
        }
        self.log(Activity::Part(changed));
        Ok(())
    }
}

/// A short name that ends where its words do: "How does GPUI compare with
/// Tauri" of "How does GPUI compare with Tauri for a canvas application?".
pub(super) fn whole_name(words: &str) -> Option<String> {
    const MOST: usize = 40;
    /// Words that lead on to what was left out.
    const LEADS_ON: &[&str] = &[
        "a", "an", "the", "and", "or", "of", "in", "on", "at", "to", "for", "from", "with", "by",
        "is", "are", "vs", "than", "under", "about", "between", "my", "der", "die", "das", "ein",
        "eine", "und", "oder", "von", "im", "mit", "für", "zu", "le", "la", "les", "de", "des",
        "et", "pour", "el", "los", "y", "con", "para", "un", "una",
    ];
    let line = words.lines().map(str::trim).find(|l| !l.is_empty())?;
    let mut name: Vec<&str> = Vec::new();
    let mut whole = true;
    for word in line.split_whitespace() {
        let bare = word.trim_end_matches([',', '.', ':', ';', '?', '!', '…']);
        let long = name.iter().map(|w| w.chars().count() + 1).sum::<usize>() + bare.chars().count();
        if long > MOST {
            whole = false;
            break;
        }
        name.push(bare);
        // A clause ends here, and says enough.
        if bare.len() < word.len() && name.len() >= 2 {
            break;
        }
    }
    while !whole
        && name.len() > 1
        && name
            .last()
            .is_some_and(|w| LEADS_ON.contains(&w.to_lowercase().as_str()))
    {
        name.pop();
    }
    let name = name.join(" ").trim().to_owned();
    (!name.is_empty()).then_some(name)
}
