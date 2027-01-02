use super::*;
use crate::workspace::{
    answer::layout,
    evidence::same_page,
    ways::{Is, Ways},
};
use zephium_core::{
    resources::{ResourceContent, ResourceDraft, WorkObjectV1},
    work::{
        artifact::{public_host, WorkArtifactDataV1},
        runtime::{path_class, WorkPathClass},
        search::validate_public_search_query,
    },
};

const MAX_PAGES_PER_SITE: usize = 3;
/// Pages of a site one run opens as the person.
const MAX_VISITS: usize = 10;

/// An address of a public site that can be opened as the person: it does
/// nothing by being opened and names no one.
fn personal_address(url: &str) -> Result<url::Url> {
    require(safe(url, 2048) && valid_url(url))?;
    let target =
        zephium_agentic::ContextNavigationTarget::parse(url).map_err(|_| Error::Invalid)?;
    let parsed = target.as_url().clone();
    require(
        parsed.scheme() == "https"
            && parsed.host_str().is_some_and(public_host)
            && parsed.port().is_none()
            && parsed.username().is_empty()
            && parsed.password().is_none()
            && parsed.fragment().is_none()
            && path_class(url) != WorkPathClass::Action,
    )?;
    Ok(parsed)
}

/// It came from the web, and is none of their own cards.
fn public(source: &Source) -> bool {
    source.page.is_some() || matches!(source.kind, CardKind::Search(_))
}

/// It names a site or a plain place in it, and has no room for more.
fn bare_address(url: &str) -> bool {
    personal_address(url).is_ok_and(|url| {
        url.query().is_none()
            && url.path().len() <= 48
            && url.host_str().is_some_and(|host| host.len() <= 48)
    })
}

/// The site itself, which they named by its own name. Nothing else has room
/// for a word a page could want to have.
fn named_alone(url: &str, words: &str) -> bool {
    personal_address(url).is_ok_and(|parsed| {
        let host = parsed.host_str().unwrap_or_default();
        let bare = host.strip_prefix("www.").unwrap_or(host);
        parsed.path() == "/"
            && parsed.query().is_none()
            && sites::site_of(url).as_deref() == Some(bare)
            && sites::names_site(words, bare)
    })
}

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
                if mode == ReadMode::Public {
                    self.close_unread(s.card).await;
                }
                return Ok(());
            }
            // A page the run opened may move on while it is read.
            Err(Error::Stale) if mode == ReadMode::Personal => {
                self.log(Activity::Refused);
                return Ok(());
            }
            Err(Error::Stale) if mode == ReadMode::Public => {
                self.close_unread(s.card).await;
                return Ok(());
            }
            Err(Error::Missing | Error::Invalid | Error::Unavailable) => {
                if mode == ReadMode::Public {
                    self.close_unread(s.card).await;
                } else if mode == ReadMode::Personal {
                    self.dropped = Some("that page could not be read".into());
                    self.log(Activity::Refused);
                } else {
                    self.log(Activity::Refused);
                }
                return Ok(());
            }
            other => other?,
        };
        if !self.state.request.beside
            && let Some(quote) = s.quote
        {
            require(quote == reading.text && reading.actions.is_empty())?;
        }
        let page = if let CardKind::Page(id) = item.kind {
            let View::Page { url, title, .. } =
                self.product.read(key.scope(), Query::Page(id)).await?
            else {
                return Err(Error::Missing);
            };
            // A page opened as the person counts only on the site they
            // allowed, wherever it sent them.
            if mode == ReadMode::Personal
                && !crate::sites::site_of(&url).is_some_and(|s| self.state.entered.contains(&s))
            {
                self.log(Activity::Refused);
                return Ok(());
            }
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
            after.kind == item.kind && (after.changed == s.changed || mode != ReadMode::Workspace),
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
        let page_read = page.is_some();
        // Number live passages separately. Citations resolve against exactly the
        // text the model saw, without a second, fuzzy search for a relevant line.
        let beside = self.state.request.beside && mode == ReadMode::Workspace && page_read;
        let mut lines = reading.text.lines().filter(|l| !l.trim().is_empty());
        let first = if beside {
            lines.next().ok_or(Error::Invalid)?
        } else {
            &reading.text
        };
        let source = match self.evidence(item.clone(), first.to_owned(), page.clone(), detail) {
            // A full evidence budget ends reading, not the run: the model
            // is told and answers from what it has.
            Err(Error::Capacity) => {
                if mode == ReadMode::Public {
                    self.close_unread(s.card).await;
                }
                self.dropped = Some("no room to keep more pages: answer from what was read".into());
                return Ok(());
            }
            // A page that turned out missing leaves no blank card behind.
            Err(Error::Invalid) if page_read || mode == ReadMode::Public => {
                self.dropped = take_why();
                if mode == ReadMode::Public {
                    self.close_unread(s.card).await;
                }
                return Ok(());
            }
            other => other?,
        };
        if mode == ReadMode::Personal
            && let Some(read) = self.state.sources.last_mut()
        {
            read.entered = true;
        }
        if beside {
            for line in lines.take(12) {
                if self
                    .evidence(item.clone(), line.to_owned(), page.clone(), None)
                    .is_err()
                {
                    break;
                }
            }
        }
        let read = Activity::Read(id, source);
        if search {
            // A result list is where reading starts, not a page that was read.
            self.state.record.push(read);
        } else {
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
        if !self
            .state
            .record
            .iter()
            .any(|a| matches!(a,Activity::Opened(id)|Activity::Search(id) if *id==card))
            || self.state.sources.iter().any(|s| s.card == card)
        {
            return;
        }
        if let Ok(pages) = self.opened_pages().await
            && let Some((_, url)) = pages.into_iter().find(|(id, _)| *id == card)
        {
            let parent = crate::workspace::run::card(&self.product, self.key().scope(), card)
                .await
                .ok()
                .and_then(|c| match c.origin {
                    Origin::Search(id) | Origin::Card(id) | Origin::Result(id, _) => Some(id),
                    _ => None,
                });
            self.events.push(Event::Result(
                parent.unwrap_or(card),
                url.clone(),
                Fetch::Failed,
            ));
            self.tried(url);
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
        let selected = |id| self.state.request.selected.iter().any(|s| s.card == id);
        let own = selected(item.id);
        require(safe(
            &text,
            if own {
                ATTACHED_PAGE
            } else {
                MAX_CONTEXT_ITEM_BYTES
            },
        ))?;
        // A missing page is not a source.
        if page.as_ref().is_some_and(|(_, title)| {
            access_challenge(title, &text) || !own && evidence::says_nothing(title, &text)
        }) {
            return Err(why("that page did not open; choose another".into()));
        }
        let bytes = self
            .state
            .sources
            .iter()
            .map(|s| s.text.len())
            .sum::<usize>();
        // Of many attached cards each keeps its share.
        let room = if own {
            ATTACHED / self.state.request.selected.len().max(1)
        } else {
            MAX_EVIDENCE.saturating_sub(bytes)
        };
        if text.len() > room && room >= 2048 {
            let mut end = text[..text.floor_char_boundary(room)]
                .rfind('\n')
                .unwrap_or(room);
            while !text.is_char_boundary(end) {
                end -= 1;
            }
            text.truncate(end);
        }
        if self.state.sources.len() >= MAX_SOURCES || bytes + text.len() > MAX_EVIDENCE {
            return Err(Error::Capacity);
        }
        let source = self.state.sources.len() as Citation + 1;
        if let Some((url, title)) = &page
            && !own
        {
            // Its line follows once it was looked for.
            let line = String::new();
            self.events
                .push(Event::Finding(item.id, url.clone(), title.clone(), line));
            self.work.fresh.push((item.id, source));
        }
        self.state.sources.push(Source {
            card: item.id,
            changed: item.changed,
            kind: item.kind,
            detail,
            text,
            page,
            read_ms: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .ok()
                .and_then(|d| d.as_millis().try_into().ok()),
            dated: None,
            picture: None,
            shown: vec![],
            entered: false,
            extraction: WorkArtifactId::generate(),
        });
        Ok(source)
    }

    /// Takes in what they said since they asked.
    pub(super) fn take_in(&mut self, words: String) {
        self.state.answer.heard(&words);
        self.events.push(Event::Heard(words.clone()));
        self.state.corrections.push(words);
    }

    pub(super) async fn command(&mut self, command: Command) -> Result<()> {
        match self.recv.interruption().unwrap_or(command) {
            command @ (Command::Pause | Command::Stop) => return self.stop_run(command).await,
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
                (self.written, self.unseen) = (false, false);
                self.state.chat.filling = false;
                self.events.push(Event::Text(String::new()));
                self.take_in(words);
                if self.state.status != TaskState::Running {
                    self.status(TaskState::Running).await?;
                }
                self.log(Activity::Corrected);
                // What they said is theirs, whatever becomes of the run.
                self.save().await?;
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
                let (_, pending) = self.pending.take().ok_or(Error::Stale)?;
                self.status(TaskState::Running).await?;
                self.log(if allow {
                    Activity::Approved
                } else {
                    Activity::Declined
                });
                match pending {
                    Pending::Offer(offer) if allow => self.use_action(offer, true).await?,
                    Pending::Offer(_) => {}
                    Pending::Pages(pages) if allow => self.enter(pages).await?,
                    Pending::Pages(_) => {}
                    Pending::Here(steps) if allow => self.do_here(steps).await?,
                    Pending::Here(_) => {}
                }
            }
        }
        Ok(())
    }

    /// The page they look at, where one goes along.
    fn front_page(&self) -> Result<CardId> {
        let first = self.state.request.selected.first();
        first
            .filter(|_| self.state.request.beside)
            .map(|s| s.card)
            .ok_or(Error::Invalid)
    }

    /// Has it done in their window, once. What came of it is kept, whatever
    /// becomes of the run.
    async fn do_here(&mut self, steps: Vec<hands::Step>) -> Result<()> {
        let time = Duration::from_secs(60);
        let many = steps.len();
        let did = self.host.do_here(self.key(), steps);
        let did = match tokio::time::timeout(time, did).await {
            Ok(Ok(did)) => did,
            // It may have been done all the same.
            _ => vec![hands::Receipt::not(
                "No receipt came back. Say that you cannot tell whether it was done.",
            )],
        };
        for receipt in did.into_iter().take(many) {
            if receipt.done && receipt.does == Some(hands::Do::Undo) && receipt.things.is_empty() {
                hands::undone(&mut self.state.did, usize::MAX);
            }
            if self.state.did.len() < 64 {
                self.state.did.push(receipt.clone());
            }
            self.events.push(Event::Did(receipt));
        }
        self.save().await
    }

    /// Takes a page off the canvas that is nothing to look at: a cookie wall
    /// lies over it, or it stays empty. What was read of it elsewhere remains
    /// a source.
    pub(super) async fn unseen(&mut self, id: CardId, n: Citation, walled: bool) -> Result<()> {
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
        if walled {
            self.log(Activity::Declining);
        }
        // Gone already is as good.
        let _ = self.submit(Intent::Remove(id)).await;
        Ok(())
    }

    async fn stop_run(&mut self, command: Command) -> Result<()> {
        self.halt();
        match command {
            // What they had stands as it was.
            Command::Pause | Command::Stop if self.state.chat.renews => {
                self.give_up_waiting().await?;
                self.log(Activity::Stopped);
                if self.state.answer.unturned() {
                    self.state.answer.by_hand(&answer::Hand::Back)?;
                }
                self.state.chat.renews = false;
                self.status(TaskState::Done).await?;
                self.log(Activity::Finished);
            }
            Command::Pause => {
                self.status(TaskState::Waiting).await?;
                self.log(Activity::Paused);
            }
            Command::Stop => {
                self.give_up_waiting().await?;
                self.close_early(false).await;
                self.status(TaskState::Cancelled).await?;
                self.log(Activity::Stopped);
            }
            _ => return Err(Error::Invalid),
        }
        Ok(())
    }

    /// Ends what is under way. What was found stays in the journal.
    pub(super) fn halt(&mut self) {
        self.events
            .retain(|event| !matches!(event, Event::Permission(_)));
        self.pending = None;
        self.actions.clear();
        self.turn = None;
        self.closing = false;
        self.work = flow::Work::default();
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
        if let Some(command) = self.recv.interruption() {
            self.state.dispatching = false;
            self.stop_run(command).await?;
            return Ok(None);
        }
        let (cancel, rx) = watch::channel(false);
        let key = self.key();
        let result = {
            let host = self.host.clone();
            let control = self.control.clone();
            let work = async move {
                // A command can win the select before the first poll. Only
                // already admitted work needs a receipt after cancellation.
                if control.stopping() || *rx.borrow() {
                    return Err(Error::Stale);
                }
                host.perform(key, job, rx).await
            };
            tokio::pin!(work);
            tokio::select! {
                biased;
                cmd=self.recv.recv()=>{
                    cancel.send_replace(true);
                    if matches!(cmd, Some(Command::Pause | Command::Stop)) {
                        self.halt();
                    }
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
        if let Some(cmd) = self.recv.interruption().or(result.1) {
            match cmd {
                Command::Pause | Command::Stop => {
                    self.stop_run(cmd).await?;
                }
                Command::Correct(words) => {
                    if self.state.corrections.len() >= 16 {
                        return Err(Error::Capacity);
                    }
                    self.take_in(words);
                    self.log(Activity::Corrected);
                    self.save().await?;
                }
                Command::Decide(..) => self.log(Activity::Refused),
            }
        }
        Ok(value)
    }

    pub(super) async fn execute(&mut self, tool: Tool) -> Result<()> {
        require(!self.control.stopping())?;
        let key = self.key();
        if matches!(
            tool,
            Tool::Read { .. }
                | Tool::WebSearch { .. }
                | Tool::WebFetch { .. }
                | Tool::VisitSite { .. }
        ) && self.state.queue.len() >= MAX_CONTEXT_ITEMS
        {
            return Err(why("Wait for the current reads to finish".into()));
        }
        if self.state.request.beside {
            match &tool {
                Tool::Note { .. }
                | Tool::Arrange { .. }
                | Tool::Learned { .. }
                | Tool::ProposePlan { .. }
                | Tool::ProposeWatch { .. }
                | Tool::AskPerson { .. }
                | Tool::NameWorkspace { .. }
                | Tool::Workflow { .. } => return Err(Error::Invalid),
                _ => {}
            }
        }
        match tool {
            Tool::NameWorkspace { name } => {
                require(
                    safe(&name, 160)
                        && name.chars().count() <= 40
                        && !name.contains(['\n', '\r', '/'])
                        && self.state.request.words.contains(&name),
                )?;
                let snapshot = self.product.snapshot(key.scope()).await?;
                require(
                    snapshot
                        .canvas
                        .as_ref()
                        .is_some_and(|c| self.state.can_name(c)),
                )?;
                // It is a name now, wherever in the sentence it stood.
                let mut letters = name.chars();
                let name: String = (letters.next().into_iter().flat_map(char::to_uppercase))
                    .chain(letters)
                    .collect();
                self.called = Some(name);
            }
            Tool::Skill { name } => {
                require(
                    safe(&name, 128)
                        && self.state.guides.len() < 8
                        && !self.state.guides.contains(&name),
                )?;
                require(self.host.uses_skill(&name) && self.state.chat.skills.contains(&name))?;
                self.state.guides.push(name);
            }
            Tool::Recall { id } => {
                require(
                    self.host.uses_memory()
                        && self.state.recalled.len() < 8
                        && !self.state.recalled.contains(&id)
                        && self.state.chat.memories.contains(&id),
                )?;
                self.state.recalled.push(id);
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
                if !directed && found.is_none() && (self.private() || parsed.query().is_some()) {
                    return Err(why(
                        "Only an address they gave or a search found. A page that is open in their browser is read with look_here, by its id."
                            .into(),
                    ));
                }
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
                if !self.host.allows_page(&url)
                    || same
                    || self.state.seen(parsed)
                    || self
                        .state
                        .fetches
                        .iter()
                        .any(|(_, u)| url::Url::parse(u).is_ok_and(|v| same_page(&v, parsed)))
                    || same_site >= MAX_PAGES_PER_SITE
                {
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
                if let Some(step) = parent.or(found).and_then(|id| {
                    self.state
                        .serves
                        .iter()
                        .find(|(c, _)| *c == id)
                        .map(|p| p.1)
                }) {
                    require(self.state.serves.len() < 64)?;
                    self.state.serves.push((item.id, step));
                    self.events.push(Event::Serves(item.id, step.into()));
                }
                self.queue(item);
            }
            Tool::VisitSite { urls } => self.visit(urls).await?,
            Tool::ReadResults { urls } => {
                require(self.host.reads_results())?;
                let opened = self.opened_pages().await?;
                let mut fresh = 0;
                for url in urls {
                    let Ok(parsed) = url::Url::parse(&url) else {
                        continue;
                    };
                    let Some(search) = self.result_of(&url) else {
                        continue;
                    };
                    if self.state.seen(&parsed)
                        || opened
                            .iter()
                            .chain(&self.state.fetches)
                            .any(|(_, u)| url::Url::parse(u).is_ok_and(|v| same_page(&parsed, &v)))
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
            Tool::WebSearch {
                query,
                step,
                pages,
                of,
            } => {
                let query = self.of_its_own(&query, of.as_deref());
                let query = match zephium_search::Home::get() {
                    Some(home) => home.leave_out(&query, &self.state.words()),
                    None => query,
                };
                if self
                    .queries
                    .iter()
                    .any(|q| q.eq_ignore_ascii_case(query.trim()))
                {
                    return Err(why(
                        "Already searched. Use what came back or explain the gap.".into(),
                    ));
                }
                // Searching again and again is a loop, not research.
                if self.spent() || self.state.evidence_room() == 0 {
                    return Err(why(
                        "Enough was gathered. Write the answer from the pages that were read."
                            .into(),
                    ));
                }
                self.may_leave(&query)?;
                self.queries.push(query.trim().to_owned());
                let item = self.open(Open::Search(query), None).await?;
                let item = self.lay_out(item).await;
                self.log(Activity::Search(item.id));
                self.looks_for(of.as_deref(), item.id);
                require(self.state.depth.len() < 64)?;
                self.state
                    .depth
                    .push((item.id, pages.unwrap_or(4).clamp(1, 8)));
                let label = step.filter(|s| safe(s, 80)).unwrap_or_else(|| {
                    truncate(self.queries.last().map_or("", String::as_str), 80).0
                });
                if safe(&label, 80) && self.state.serves.len() < 64 && self.state.plan.len() < 64 {
                    let step = match self.state.plan.iter().position(|v| *v == label) {
                        Some(n) => n,
                        None => {
                            self.state.plan.push(label);
                            self.events.push(Event::Plan(self.state.plan.clone()));
                            self.state.plan.len() - 1
                        }
                    };
                    self.state.serves.push((item.id, step as u8));
                    self.events.push(Event::Serves(item.id, step));
                }
                self.queue(item);
            }
            Tool::Read { card: id } => {
                require(!self.state.queue.iter().any(|s| s.card == id))?;
                let item = card(&self.product, key.scope(), id).await?;
                require(self.state.admits(&item))?;
                if let Some(selected) = self.state.request.selected.iter().find(|s| s.card == id) {
                    require(selected.quote.is_none() && selected.changed == item.changed)?;
                }
                if !matches!(item.kind, CardKind::Page(_))
                    && self
                        .state
                        .sources
                        .iter()
                        .any(|s| s.card == id && s.changed == item.changed)
                {
                    return Err(why("That card is already in evidence".into()));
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
                if self.private()
                    && self.led
                    && !hands::addresses(&text).all(|url| self.known_address(url))
                {
                    return Err(why(
                        "Leave out the addresses that stood on no page you read.".into(),
                    ));
                }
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
                require(
                    self.state.request.workflows.contains(&id)
                        && !self.state.record.contains(&Activity::Workflow(id)),
                )?;
                let View::Workflow(detail) =
                    self.product.read(key.scope(), Query::Workflow(id)).await?
                else {
                    return Err(Error::Missing);
                };
                let title = detail.workflow.name.clone();
                if let Some(text) = self.perform(Job::Workflow(detail.workflow)).await? {
                    self.log(Activity::Workflow(id));
                    self.save().await?;
                    if self.state.status != TaskState::Running
                        || self.control.stopping()
                        || !safe(&text, MAX_CONTEXT_ITEM_BYTES)
                    {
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
            Tool::Use {
                source,
                index,
                why: reason,
                value,
            } => {
                require(self.actions.get(index).is_some_and(|a| a.source == source))?;
                // Out of a thing of theirs they have not seen it leave yet.
                let unseen = !value.is_empty() && !self.state.typed(&value);
                if !value.is_empty() {
                    if unseen && !self.state.in_theirs(&value) {
                        return Err(why(
                            "Type only what they wrote themselves, letter for letter, or what a note, task or file of theirs that goes along says. Never anything from a page. Ask them for it.".into(),
                        ));
                    }
                    let action = &mut self.actions[index].action;
                    self.host.bind_theirs(action, value)?;
                }
                let offer = self.actions.remove(index);
                self.actions.clear();
                use crate::authority::{self, Ask, Caller, Decision};
                let decided = self.host.restrict(
                    offer.action.effect,
                    authority::admit(
                        Caller::Agent(key),
                        &Ask::Act {
                            owner: key.run,
                            effect: offer.action.effect,
                            approved: false,
                        },
                    ),
                );
                // Beside a page they only asked about, the page may be what
                // led to this, so even a harmless press waits for their yes.
                let unasked = self.state.request.beside && !self.state.request.may_act();
                let decided = match decided {
                    Decision::Allowed if unasked || unseen => {
                        Decision::NeedsYou(offer.action.effect)
                    }
                    other => other,
                };
                match decided {
                    Decision::Refused(_) => return Err(Error::Invalid),
                    Decision::Allowed => self.use_action(offer, false).await?,
                    Decision::NeedsYou(effect) => {
                        let id = ResourceId::generate();
                        let card = self.state.source(source)?.card;
                        let preview = offer.action.preview.clone();
                        let target = offer.action.target.clone();
                        let cost = offer.action.cost.clone();
                        self.status(TaskState::NeedsYou).await?;
                        self.pending = Some((id, Pending::Offer(offer)));
                        self.events.push(Event::Permission(Permission {
                            id,
                            card,
                            effect,
                            target,
                            preview,
                            cost,
                            why: if safe(&reason, 160)
                                && zephium_core::work::desk::desk_exact_preview(&reason, 160)
                            {
                                reason
                            } else {
                                String::new()
                            },
                        }));
                        self.log(Activity::Asked(card, effect));
                    }
                }
            }
            Tool::ProposePlan { steps } => {
                let mut road = Road::proposed(steps, &self.state.request)?;
                road.offer(&self.product, key.scope()).await?;
                self.state.road = Some(road);
            }
            Tool::AskPerson { question, answers } => {
                let looks = self.host.has_hands() && self.state.request.typed;
                if looks && !self.state.chat.known.looked() {
                    return Err(why(
                        "They may have written that down. look_here first, in notes, tasks and pages, and ask only what that leaves open."
                            .into(),
                    ));
                }
                if !self.may_ask() {
                    return Err(why(
                        "Decide it yourself and say in the answer what you went by".into(),
                    ));
                }
                let line = |words: &str, most| safe(words, most) && !words.contains('\n');
                let question = question.trim().to_owned();
                let mut said = std::collections::HashSet::new();
                let answers: Vec<String> = answers
                    .iter()
                    .map(|a| a.trim().trim_end_matches('.').to_owned())
                    .filter(|a| line(a, 80) && said.insert(a.to_lowercase()))
                    .take(4)
                    .collect();
                if !line(&question, 240) || answers.len() < 2 {
                    return Err(why("Give one short question and two to four answers".into()));
                }
                let asks = Asks {
                    question,
                    answers,
                    said: None,
                };
                self.events.push(Event::Asks(asks.clone()));
                self.state.asks = Some(asks);
            }
            Tool::PutOnCanvas {} => {
                require(self.state.request.aside)?;
                self.submit(Intent::PlaceTalk(key.run)).await?;
                self.state.request.aside = false;
                self.events.push(Event::Placed);
            }
            Tool::LookHere {
                r#in,
                find,
                days,
                read,
            } => {
                // So many things can be read whole at once.
                const READ: usize = 6;
                let known = &self.state.chat.known;
                let read = read.iter().map(|id| match id.trim() {
                    "this" => Ok(hands::Is::Front),
                    id => known
                        .is(id)
                        .cloned()
                        .ok_or_else(|| why(format!("There is no {id:?} in what look_here gave."))),
                });
                let read = read.take(READ).collect::<Result<Vec<_>>>()?;
                require(find.len() <= 12 && find.iter().all(|word| safe(word, 200)))?;
                require(!r#in.is_empty() || !read.is_empty())?;
                let look = hands::Look {
                    at: r#in,
                    find,
                    days,
                    read,
                };
                let time = Duration::from_secs(20);
                let shown = tokio::time::timeout(time, self.host.look_here(key, look)).await;
                let shown = shown.map_err(|_| Error::Unavailable).flatten();
                let shown = shown.map_err(|_| why("The browser could not be looked at".into()))?;
                let known = &mut self.state.chat.known;
                known.outside |= shown.iter().any(|s| s.others);
                self.seen_here = Some(known.read(&shown));
            }
            Tool::PageDesign {} => {
                let front = self.front_page()?;
                let design = self.host.page_design(key, front).await;
                let design = design.map_err(|_| why("The page can’t be looked at".into()))?;
                let picked = self.state.request.picked.as_ref();
                self.seen_here = Some(match picked {
                    Some(picked) => {
                        serde_json::json!({ "page_design": design, "picked_piece": picked })
                    }
                    None => serde_json::json!({ "page_design": design }),
                });
            }
            Tool::Restyle { name, css } => {
                let front = self.front_page()?;
                require(safe(&name, 160) && safe(&css, 32 * 1024))?;
                if !self.state.request.may_act() {
                    return Err(why(
                        "They did not ask for the page to change. Only offer the look in words, and let them ask for it.".into(),
                    ));
                }
                let receipt = self.host.restyle(key, front, name, css).await;
                let receipt = receipt.map_err(|_| why("The look can’t be changed here".into()))?;
                if !receipt.done {
                    return Err(why(receipt.says));
                }
                if self.state.did.len() < 64 {
                    self.state.did.push(receipt.clone());
                }
                self.events.push(Event::Did(receipt));
                self.save().await?;
            }
            Tool::Mark { quotes } => {
                let front = self.front_page()?;
                require(
                    !quotes.is_empty() && quotes.len() <= 3 && quotes.iter().all(|q| safe(q, 2048)),
                )?;
                let found = self.host.mark_quotes(key, front, quotes).await;
                let found = found.map_err(|_| why("Nothing can be marked here".into()))?;
                self.seen_here = Some(serde_json::json!({ "marked": found }));
            }
            Tool::DoHere { steps } => {
                if self.pending.is_some() {
                    return Err(why("One question at a time.".into()));
                }
                require(!steps.is_empty() && steps.len() <= hands::STEPS)?;
                let known = &self.state.chat.known;
                let steps = steps.into_iter().map(|step| known.step(step).map_err(why));
                let steps = steps.collect::<Result<Vec<_>>>()?;
                // What a page says may have led to this.
                let outside = known.outside || self.state.searches() > 0 || self.pages() > 0;
                // An address could carry out what was read here.
                if self.private() && self.led {
                    let own = |is: &hands::Is| match is {
                        hands::Is::Page(url) => known.has(is) || self.known_address(url),
                        _ => true,
                    };
                    let written = |s: &hands::Step| {
                        [&s.text, &s.more]
                            .into_iter()
                            .flat_map(|words| hands::addresses(words))
                            .all(|url| self.known_address(url))
                    };
                    if !steps.iter().all(|s| s.with.iter().all(own) && written(s)) {
                        let not = steps.iter().flat_map(|s| &s.with).find_map(|is| match is {
                            hands::Is::Page(url) if !own(is) => Some(format!("{url} did not. ")),
                            _ => None,
                        });
                        return Err(why(format!(
                            "Only addresses that stood on a page of this search or that they gave, or the front page of a site they named. {}Leave the others out.",
                            not.unwrap_or_default()
                        )));
                    }
                } else if self.private() {
                    let words = self.state.words();
                    let mut led = (steps.iter())
                        .filter(|s| matches!(s.does, hands::Do::Open | hands::Do::Move));
                    let safe = |is: &hands::Is| match is {
                        hands::Is::Page(url) => {
                            known.has(is)
                                || words.contains(url.as_str())
                                || url::Url::parse(url).is_ok_and(|url| self.state.seen(&url))
                                || bare_address(url)
                        }
                        _ => true,
                    };
                    if !led.all(|s| s.with.iter().all(safe)) {
                        return Err(why(
                            "Open the site itself, without what stands behind it.".into()
                        ));
                    }
                }
                let Some(question) = known.question(&steps, outside) else {
                    return self.do_here(steps).await;
                };
                let id = ResourceId::generate();
                let card = self.state.agent;
                self.status(TaskState::NeedsYou).await?;
                self.events.push(Event::Permission(Permission {
                    id,
                    card,
                    effect: Effect::Here,
                    target: String::new(),
                    preview: question,
                    cost: None,
                    why: hands::Known::reason(&steps).into(),
                }));
                self.pending = Some((id, Pending::Here(steps)));
                self.log(Activity::Asked(card, Effect::Here));
            }
            Tool::TellWork { work, does } => {
                if does == model::ToWork::AsksAnother {
                    return Err(why(
                        "Then it is a question of its own. That work goes on as it is: answer this one yourself, and read it with what was asked there."
                            .into(),
                    ));
                }
                let others = &self.state.chat.others;
                let other = work.checked_sub(1).and_then(|n| others.get(n)).copied();
                let other = other.ok_or_else(|| why("There is no such work".into()))?;
                // Whatever a page said may have led to this from there on.
                if !self.may_ask() {
                    return Err(why("You have begun yourself, so answer them".into()));
                }
                // Their own words, never what was made of them.
                let words = self.state.request.words.clone();
                (self.host.tell(key, other, words))
                    .map_err(|_| why("It is done by now, so answer them yourself".into()))?;
            }
            Tool::ProposeWatch {
                source,
                below,
                currency,
                product,
            } => {
                let cited = self.state.source(source)?;
                let target = match (&cited.kind, below, currency, product) {
                    (CardKind::Search(id), None, None, None) => {
                        let View::Search { query, .. } =
                            self.product.read(key.scope(), Query::Search(*id)).await?
                        else {
                            return Err(Error::Missing);
                        };
                        watching::Target::Search { query }
                    }
                    (CardKind::Page(_), Some(below), Some(currency), product) => {
                        let (url, _) = cited.page.as_ref().ok_or(Error::Missing)?;
                        watching::Target::Price {
                            url: url.clone(),
                            product,
                            currency,
                            below,
                        }
                    }
                    _ => return Err(Error::Invalid),
                };
                self.product
                    .propose(
                        key.scope(),
                        Proposal::Watch(watching::Start {
                            card: cited.card,
                            changed: cited.changed,
                            target,
                            minutes: None,
                        }),
                    )
                    .await?;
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
            Tool::Begin {
                means,
                parts,
                guide,
                needs,
                ways,
            } => {
                let mut parts = blocks::Planned::read(parts).map_err(why)?;
                self.trace(|| format!("settled first: {means}"));
                let needs = needs.into_iter().map(|need| need.trim().to_owned());
                let needs = needs.filter(|need| safe(need, 48));
                self.needs = needs.take(4).collect();
                self.ways = Ways::read(ways);
                // What one buys for the way that is theirs are the things of a
                // set, so its place is kept as wide as it will be.
                let first = self.ways.all.first().map_or(&[][..], |(_, takes)| takes);
                let bought = first
                    .iter()
                    .filter(|at| self.ways.takes[**at].is == Is::Buy);
                let bought = bought.count();
                if let Some(set) = parts.iter_mut().find(|part| part.block == "set") {
                    set.many = bought;
                }
                if self.state.chat.skills.contains(&guide)
                    && !self.state.chat.closed.contains(&guide)
                    && !self.state.guides.contains(&guide)
                {
                    self.state.guides.push(guide);
                }
                self.stand_card().await?;
                self.state.answer.plan(parts);
                self.events.push(Event::Made);
            }
            Tool::PutUp { name, args } => {
                self.seen_here = Some(self.put_up(&name, &args).await?);
            }
            Tool::Finish {} => {
                // A control that moves nothing is not offered to the person.
                let mut answer = self.answer().clone();
                if answer.drop_idle_controls() {
                    answer.render(&self.state.sources, &self.state.request.words)?;
                    self.state.answer = answer;
                }
                self.answer()
                    .tried(&self.state.sources, &self.state.request.words)?;
                require(
                    self.answer().shows()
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
                self.complete().await?;
            }
        }
        Ok(())
    }

    /// The pages this run opened, with their addresses now.
    pub(super) async fn opened_pages(&self) -> Result<Vec<(CardId, String)>> {
        let scope = self.key().scope();
        let mut pages = Vec::new();
        for a in &self.state.record {
            let (Activity::Opened(id) | Activity::Visited(id)) = *a else {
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
    /// It stood somewhere already, letter for letter, or is the front page of
    /// a site they named.
    fn known_address(&self, url: &str) -> bool {
        let words = self.state.words();
        let Ok(parsed) = url::Url::parse(url) else {
            return false;
        };
        let same = |u: &str| url::Url::parse(u).is_ok_and(|u| u == parsed);
        let read = self.state.sources.iter().filter(|s| public(s));
        hands::addresses(&words).any(same)
            || self.state.tried.iter().any(|u| same(u))
            || self.state.earlier.seen.iter().any(|(_, u)| same(u))
            || read.into_iter().any(|s| {
                s.page.as_ref().is_some_and(|(u, _)| same(u)) || hands::addresses(&s.text).any(same)
            })
            || named_alone(url, &words)
    }

    /// What went out in searches or came in from outside until now.
    fn public(&self) -> String {
        let read = self.state.sources.iter().filter(|s| public(s));
        let read = read.flat_map(|s| [s.page.as_ref().map_or("", |(_, t)| t), &s.text]);
        let all = self.queries.iter().map(String::as_str).chain(read);
        all.collect::<Vec<_>>().join("\n")
    }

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
            Activity::Opened(id) | Activity::Visited(id) | Activity::Search(id) => Some(*id),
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

    /// Something of theirs was read, by whatever way.
    pub(super) fn private(&self) -> bool {
        self.state.given() || self.state.private_outline || self.state.chat.known.looked()
    }

    /// Asks to open pages of one site as the person: only a site they named
    /// or gave the run themselves, never a bank, a password manager or a
    /// health record, and only addresses that carry nothing out. Nothing is
    /// opened before their yes, which is for exactly these pages, or for the
    /// site whenever they name it in words they typed.
    async fn visit(&mut self, urls: Vec<String>) -> Result<()> {
        use crate::sites;
        let refused = |words: &str| Err(why(words.to_owned()));
        require(!self.state.request.beside && !urls.is_empty())?;
        if urls.len() > 6 {
            return refused("Six pages at a time. Ask for the ones that matter most.");
        }
        if self.pending.is_some() {
            return refused("One question at a time. Ask for the pages of a site together.");
        }
        let words = self.state.words();
        let seen = |text: &str, url: &str| text.split_whitespace().any(|w| w == url);
        let mut opened: Vec<url::Url> = self
            .opened_pages()
            .await?
            .iter()
            .filter_map(|(_, u)| url::Url::parse(u).ok())
            .collect();
        let mut site = None::<String>;
        let mut pages = vec![];
        for url in urls {
            // A bare site starts where a person would: GitHub at what is new.
            let url = sites::entry_url(&url).map_or(url, str::to_owned);
            let parsed = personal_address(&url)?;
            // The person decides on what they can read in full.
            require(url.len() <= 240)?;
            let this = sites::site_of(&url).ok_or(Error::Invalid)?;
            if sites::is_sensitive(&this) || !self.host.allows_page(&url) {
                return refused("Zephium never opens this site for a person. They can open it themselves and ask about the page.");
            }
            if site.get_or_insert_with(|| this.clone()) != &this {
                return refused("One site at a time.");
            }
            if parsed.query().is_some()
                && !seen(&words, &url)
                && !self.state.sources.iter().any(|s| {
                    s.page
                        .as_ref()
                        .is_some_and(|(u, _)| sites::site_of(u).as_ref() == Some(&this))
                        && seen(&s.text, &url)
                })
            {
                return refused("Use an address without a query, or one that stood on the site.");
            }
            if !opened.iter().any(|u| same_page(u, &parsed)) {
                opened.push(parsed);
                pages.push(url);
            }
        }
        let site = site.ok_or(Error::Invalid)?;
        // A bare name fits every address that begins with it. Once something
        // of theirs was read, only the site itself will do, so that no page
        // can send what stood there to a look-alike.
        let named = sites::named_services(&words).contains(&site)
            || sites::gives_address(&words, &site)
            || self.given_site(&site).await?
            || !self.private() && sites::names_site(&words, &site);
        if !named {
            return refused("Only a site the person named or attached is opened as them. Use web_fetch for a public page.");
        }
        if pages.is_empty() {
            return refused("Already opened.");
        }
        let visited = self
            .state
            .record
            .iter()
            .filter(|a| matches!(a, Activity::Visited(_)))
            .count();
        if visited + pages.len() > MAX_VISITS {
            return refused("Enough pages of this site were opened. Answer from them.");
        }
        // Only this request's own typed words count, and only short ones: a
        // page of text put into the field was written by somebody else.
        let asked = &self.state.request;
        let typed = asked.typed && asked.words.len() <= 600 && !asked.words.contains('\n');
        if typed
            && (sites::named_services(&asked.words).contains(&site)
                || sites::gives_address(&asked.words, &site))
            && self.host.enters(&site)
        {
            return self.enter(pages).await;
        }
        let id = ResourceId::generate();
        let card = self.state.agent;
        self.status(TaskState::NeedsYou).await?;
        self.events.push(Event::Permission(Permission {
            id,
            card,
            effect: Effect::Enter,
            target: format!("https://{site}"),
            preview: pages.join("\n"),
            cost: None,
            why: String::new(),
        }));
        self.pending = Some((id, Pending::Pages(pages)));
        self.log(Activity::Asked(card, Effect::Enter));
        Ok(())
    }

    /// Opens the pages the person said yes to, each in their own session
    /// from the moment it exists, so nothing else can take its place.
    async fn enter(&mut self, pages: Vec<String>) -> Result<()> {
        let scope = self.key().scope();
        for url in pages {
            if let Some(command) = self.recv.interruption() {
                return self.stop_run(command).await;
            }
            let title = crate::sites::site_of(&url)
                .map(|s| crate::sites::site_name(&s))
                .ok_or(Error::Invalid)?;
            let item = self
                .open(
                    Open::Page {
                        title,
                        url: url.clone(),
                    },
                    None,
                )
                .await?;
            let CardKind::Page(page) = item.kind else {
                return Err(Error::Invalid);
            };
            let View::Page { url: now, .. } = self.product.read(scope, Query::Page(page)).await?
            else {
                return Err(Error::Missing);
            };
            require(now == url)?;
            if let Some(command) = self.recv.interruption() {
                return self.stop_run(command).await;
            }
            let site = crate::sites::site_of(&url).ok_or(Error::Invalid)?;
            if !self.state.entered.contains(&site) {
                self.state.entered.push(site);
            }
            let op = self
                .product
                .edit(
                    scope,
                    self.state.revision,
                    CanvasEdit::Visit {
                        card: item.id,
                        changed: item.changed,
                    },
                )
                .await?;
            self.state.revision = op.revision;
            self.log(Activity::Visited(item.id));
            let item = card(&self.product, scope, item.id).await?;
            let item = self.lay_out(item).await;
            self.queue(item);
        }
        Ok(())
    }

    /// Whether the person gave the run a page of this site.
    async fn given_site(&self, site: &str) -> Result<bool> {
        let scope = self.key().scope();
        let given: Vec<_> = self.state.chosen().map(|s| s.card).collect();
        for id in given {
            if let CardKind::Page(page) = card(&self.product, scope, id).await?.kind
                && let View::Page { url, .. } = self.product.read(scope, Query::Page(page)).await?
                && crate::sites::site_of(&url).as_deref() == Some(site)
            {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn queue(&mut self, item: Card) {
        self.state.queue.push(Selection {
            card: item.id,
            changed: item.changed,
            quote: None,
        });
    }

    /// What it wrote for them to keep becomes a note of theirs, once.
    async fn keep_note(&mut self) -> Result<()> {
        let kept = |a: &Activity| matches!(a, Activity::Note(_));
        let Some((answer, _)) = self.state.card else {
            return Ok(());
        };
        let before = self.state.record.iter().rev().copied().find(kept);
        if self.state.request.beside || before.is_some() && !self.state.chat.renews {
            return Ok(());
        }
        let noted = |blocks: &[Block]| {
            blocks.iter().find_map(|b| match &b.part {
                Part::Written {
                    section: Section::Note { title, text },
                } => Some(match title.is_empty() {
                    true => text.clone(),
                    false => format!("# {title}\n\n{text}"),
                }),
                _ => None,
            })
        };
        let Some(words) = noted(self.answer().blocks()) else {
            return Ok(());
        };
        let was = self.answer().earlier().and_then(noted);
        if was.as_ref() == Some(&words) {
            return Ok(());
        }
        // The text of before lies in a note. This takes its place there,
        // unless they wrote on in it: then it is theirs, and this another.
        if let (Some(Activity::Note(id)), Some(was)) = (before, was)
            && let Ok(CardKind::Note(note)) = card(&self.product, self.key().scope(), id)
                .await
                .map(|c| c.kind)
            && let Ok(View::Resource(kept)) =
                (self.product.read(self.key().scope(), Query::Resource(note))).await
            && let ResourceContent::Note { document } = &kept.draft.content
            && letters(&document.plain_text()).eq(letters(&was))
        {
            require(!self.control.stopping())?;
            let edit = CanvasEdit::TypedNote(note, words);
            let scope = self.key().scope();
            let op = self.product.edit(scope, self.state.revision, edit).await?;
            self.state.revision = op.revision;
            return Ok(());
        }
        require(!self.control.stopping())?;
        let edit = CanvasEdit::KeepNote(answer, words);
        let scope = self.key().scope();
        let op = self.product.edit(scope, self.state.revision, edit).await?;
        self.state.revision = op.revision;
        let item = self.new_card(&op).await?;
        self.log(Activity::Note(item.id));
        Ok(())
    }

    pub(super) async fn complete(&mut self) -> Result<()> {
        if let Some(command) = self.recv.interruption() {
            return self.stop_run(command).await;
        }
        if let Err(why) = self.keep_note().await {
            // The words stand in the answer all the same.
            self.trace(|| format!("the note was not kept: {why:?}"));
        }
        if self.state.named.is_none() && !self.state.request.aside {
            let snapshot = self.product.snapshot(self.key().scope()).await?;
            if let Some(canvas) = snapshot.canvas.as_ref()
                && canvas.workspace.day.is_none()
                && canvas.workspace.name.is_empty()
            {
                let question = self.state.request.words.trim();
                let (blocks, sources) = (self.answer().blocks(), &self.state.sources);
                let layout = layout::Layout::of(blocks, sources, question);
                // One line answers it, so there is nothing to come back to
                // and it is no work with a name.
                let short = !self.has_made()
                    && matches!(
                        layout.stands,
                        layout::Stands::Fact(_) | layout::Stands::Said
                    );
                let named = self.made_name().or(layout.name(question));
                let named = named.or(self.called.take());
                let name = named.unwrap_or_else(|| asked_name(question));
                if !short
                    && !self.control.stopping()
                    && self.state.may_name(&name)
                    && self
                        .submit(Intent::RenameWorkspace(name.clone()))
                        .await
                        .is_ok()
                {
                    self.state.named = Some(name);
                }
            }
        }
        if let Some(command) = self.recv.interruption() {
            return self.stop_run(command).await;
        }
        self.state.chat.renews = false;
        self.status(TaskState::Done).await?;
        self.log(Activity::Finished);
        Ok(())
    }

    pub(super) async fn publish(&mut self, block: Block) -> Result<()> {
        self.answer().accepts(&block)?;
        self.publish_checked(block).await
    }

    pub(super) async fn publish_checked(&mut self, mut block: Block) -> Result<()> {
        answer::fit(&mut block.part);
        answer::chart_labels(
            &mut block.part,
            &self.state.sources,
            &self.state.request.words,
        );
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
        let left_out = match answer::prune(
            &mut block.part,
            &self.state.sources,
            &self.state.request.words,
        ) {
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
        // One figure is a line, and no table with a single place in it.
        if let (Part::Table { columns, rows, .. }, Some(Output::Table(told, _))) =
            (&block.part, values.get(&block.id))
            && let ([_, _], [_], Some([_, value])) =
                (&columns[..], &rows[..], told.first().map(|r| &r[..]))
        {
            self.dropped = Some(format!("It comes to {value}. Write that as one line, with the figure in bold and what it is, and nothing else: one figure is no table."));
            return Ok(());
        }
        if !self.written {
            self.written = true;
            self.log(Activity::Writing);
        }
        self.show_answer(answer, values, block.id).await
    }

    /// Gives the answer its place on the canvas, once.
    pub(super) async fn stand_card(&mut self) -> Result<()> {
        if self.state.card.is_none() {
            let title = truncate(&self.state.request.words, 160).0;
            let draft = answer_resource(&title);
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
        Ok(())
    }

    /// Whether this may be told outside the browser. What is theirs and was
    /// not said by them stays in it.
    pub(super) fn may_leave(&self, query: &str) -> Result<()> {
        require(validate_public_search_query(query).is_ok())?;
        let words = self.state.words();
        if !super::query::public_query_allowed(query, &words, self.state.given()) {
            return Err(why(
                "A search leaves the browser. After reading something of the person's own it may hold only one unbroken piece of their question, word for word, and not all of it. Where no such piece would find it, look no further: answer from what you have, and say what it leaves open.".into(),
            ));
        }
        let known = &self.state.chat.known;
        let public = (self.led && known.holds()).then(|| self.public());
        if public.is_some()
            && known.is_full()
            && !super::query::public_query_allowed(query, &words, true)
        {
            return Err(why(
                "A search leaves the browser. Take only one unbroken piece of their question for it.".into(),
            ));
        }
        if let Err(own) = known.may_search(query, &words, public.as_deref()) {
            let left = known.fit_to_search(query, &words, public.as_deref());
            let left = left.map(|query| format!(", such as “{query}”"));
            let left = left.unwrap_or_default();
            return Err(why(format!(
                "A search leaves the browser, and “{own}” is theirs. Ask the same without it{left}."
            )));
        }
        Ok(())
    }

    pub(super) async fn show_answer(
        &mut self,
        answer: Answer,
        mut values: BTreeMap<u16, Output>,
        changed: u16,
    ) -> Result<()> {
        self.stand_card().await?;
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
        // A table comes line by line, and is one thing it wrote.
        if self.state.record.last() != Some(&Activity::Part(changed)) {
            self.log(Activity::Part(changed));
        }
        Ok(())
    }
}

/// What two ways to write the same words have in common.
fn letters(words: &str) -> impl Iterator<Item = char> + '_ {
    words.chars().filter(|c| c.is_alphanumeric())
}

pub(super) fn answer_resource(title: &str) -> ResourceDraft {
    ResourceDraft {
        title: title.to_owned(),
        pinned: false,
        related: vec![],
        content: ResourceContent::Object {
            object: WorkObjectV1 {
                version: 1,
                provenance: None,
                evidence: vec![],
                data: WorkArtifactDataV1::Document {
                    paragraphs: vec![title.to_owned()],
                    formatted: None,
                },
            },
        },
    }
}

/// What work is called by the question alone: its first few words, up to where
/// it takes a breath.
fn asked_name(question: &str) -> String {
    const MOST: usize = 40;
    /// Fewer say too little by themselves.
    const LEAST: usize = 12;
    const HOLDS: [&str; 16] = [
        "a", "an", "and", "by", "for", "from", "in", "is", "of", "on", "or", "that", "the", "to",
        "which", "with",
    ];
    let line = question
        .split(['/', '\n', '\r', '?'])
        .next()
        .unwrap_or_default();
    let first = line.find([',', ';', '.', ':']).map(|at| line[..at].trim());
    let line = first
        .filter(|first| first.chars().count() >= LEAST)
        .unwrap_or(line.trim());
    let mut name: String = line.chars().take(MOST).collect();
    let rest = &line[name.len()..];
    if rest.starts_with(char::is_alphanumeric) {
        name.truncate(name.rfind(char::is_whitespace).unwrap_or(name.len()));
    }
    if !rest.is_empty() {
        while let Some((head, last)) = name.trim_end().rsplit_once(char::is_whitespace)
            && HOLDS.contains(&last.to_lowercase().as_str())
        {
            name.truncate(head.len());
        }
    }
    zephium_search::search_name(name.trim(), "")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn work_without_a_name_is_called_by_the_first_breath_of_its_question() {
        for (question, name) in [
            (
                "my sourdough bread does not rise, what am i doing wrong",
                "My sourdough bread does not rise",
            ),
            (
                "a phone for my mother who only calls and takes photos",
                "A phone for my mother who only calls",
            ),
            ("Hi, what now", "Hi, what now"),
            ("what is a cpu?", "What is a cpu"),
        ] {
            assert_eq!(asked_name(question), name);
        }
    }
}
