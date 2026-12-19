use super::*;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use url::Url;
use zephium_core::{
    certificates,
    geometry::Rect,
    http_auth::{HttpAuthPrompt, HttpCredentials},
    icon,
    ids::{CardId, ItemId},
    navigation,
    permissions::*,
};
pub use zephium_engine::panels::{Dialog, Panel};
use zephium_engine::panels::{PanelRequest, Reply};
use zephium_public_fetch::{Expect, PublicReader, ReadRequest, RouteSource};

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Ticket(u64);

#[derive(Clone)]
pub enum Question {
    Panel(Panel),
    Permission(PagePermissionRequest),
    SignIn(HttpAuthPrompt),
    Certificate {
        url: Url,
        problem: certificates::CertificateProblem,
        can_continue: bool,
    },
    Download(DownloadPermissionPrompt),
    Unresponsive,
}

pub enum Answer {
    Deny,
    AllowOnce,
    SignIn(HttpCredentials),
    Text(String),
    EndProcess,
}

#[derive(Clone)]
pub struct Prompt {
    pub card: CardId,
    pub ticket: Ticket,
    pub question: Question,
}

struct Resident {
    tools: crate::page_tools::Tools,
    visit: Option<crate::history::Visit>,
    hidden_since: Instant,
    anonymous: bool,
    item: ItemId,
    visible: bool,
    picker: Arc<tokio::sync::Semaphore>,
    visibility: tokio::sync::watch::Sender<bool>,
    audible: bool,
    capturing: bool,
    document: Option<NavigationPresentationId>,
    acknowledged: bool,
    url: String,
    probe: Option<DiscardProbeId>,
    panel: Option<PanelRequest>,
    prompt: Option<(Ticket, Instant, Question)>,
}

pub struct CardPages {
    downloads: Weak<crate::downloads::Library>,
    zoom: Weak<crate::page_tools::Zoom>,
    settings: crate::owner::Feed<crate::settings::Settings>,
    history: std::sync::Weak<crate::history::History>,
    engine: Arc<WebviewEngine>,
    partition: Partition,
    public: Partition,
    visible: runs::Presentation,
    public_applied: Option<ContentPolicyGeneration>,
    jobs: Arc<workflows::Jobs>,
    product: Product,
    permissions: tokio::sync::watch::Receiver<crate::sites::Catalog>,
    extensions: Arc<webext::WebExtensions>,
    store: Arc<SqliteStore>,
    pub(crate) ready: Arc<AtomicBool>,
    live: HashMap<CardId, Resident>,
    discarded: HashMap<CardId, ItemId>,
    serial: u64,
    active: bool,
    applied: Option<ContentPolicyGeneration>,
    pub icons: Icons,
    panels: async_channel::Receiver<PanelRequest>,
}

impl Prompt {
    pub fn needs_input(&self) -> bool {
        matches!(
            self.question,
            Question::SignIn(_)
                | Question::Panel(Panel::Dialog {
                    kind: Dialog::Prompt(_),
                    ..
                })
        )
    }
}

impl CardPages {
    pub(super) fn new(
        engine: Arc<WebviewEngine>,
        profile: &Profile,
        panels: async_channel::Receiver<PanelRequest>,
        public: Partition,
        visible: runs::Presentation,
        downloads: Weak<crate::downloads::Library>,
    ) -> Self {
        let routes = RouteSource::new(&tokio::runtime::Handle::current());
        routes.set_app_proxy(profile.settings.latest().value.proxy());
        let icons = Icons {
            store: profile.store.clone(),
            profile: profile.id(),
            reader: PublicReader::new(Default::default(), routes.clone()),
            routes,
        };
        Self {
            downloads,
            zoom: Arc::downgrade(&profile.zoom),
            settings: profile.settings.feed(),
            history: Arc::downgrade(&profile.history),
            engine,
            partition: profile.partition,
            public,
            visible,
            public_applied: None,
            jobs: profile.jobs.clone(),
            product: profile.product(),
            permissions: profile.permissions.clone(),
            extensions: Arc::new(webext::WebExtensions::new(&profile.dir.path)),
            store: profile.store.clone(),
            ready: Default::default(),
            live: HashMap::new(),
            discarded: HashMap::new(),
            serial: 0,
            panels,
            active: false,
            applied: None,
            icons,
        }
    }
    pub fn workflows(
        &self,
        scope: zephium_core::product::Scope,
        card: Option<CardId>,
    ) -> Option<workflows::Workflows> {
        if !self.visible.active_scope(scope)
            || !self.active
            || !self.ready()
            || !self.jobs.enabled(false)
        {
            return None;
        }
        let page = match card {
            Some(card) => {
                let p = self.live.get(&card)?;
                if !p.visible || p.document.is_none() {
                    return None;
                }
                if self.anonymous(card) {
                    return None;
                }
                Some(workflows::OpenPage {
                    source: self.visible.source(scope, card)?,
                    item: p.item,
                    visible: p.visibility.subscribe(),
                    picker: p.picker.clone(),
                })
            }
            None => None,
        };
        workflows::Workflows::new(
            self.partition,
            self.product.clone(),
            self.jobs.clone(),
            self.engine.clone(),
            scope,
            page,
        )
        .ok()
    }
    pub(crate) fn bind_cards(&self, window: Arc<runs::Window>) {
        self.visible.bind(window)
    }
    pub fn runs(&self, search: Search) -> Option<runs::Runs> {
        if !self.active || !self.ready() || !self.jobs.enabled(true) {
            return None;
        }
        self.profile_runs(search)
    }
    pub(crate) fn profile_runs(&self, search: Search) -> Option<runs::Runs> {
        runs::Runs::new(
            self.visible.clone(),
            self.product.clone(),
            self.engine.clone(),
            self.jobs.clone(),
            self.partition,
            search.anonymous(self.public),
            self.store.clone(),
        )
    }
    pub(crate) fn profile(&self) -> zephium_core::ids::ProfileId {
        self.partition.profile()
    }
    pub fn anonymous(&self, card: CardId) -> bool {
        self.live
            .get(&card)
            .map_or_else(|| self.visible.anonymous(card), |p| p.anonymous)
    }
    pub fn fixture(&self) -> Option<crate::door::Fixture> {
        matches!(self.partition, Partition::Ephemeral(_))
            .then(|| crate::door::Fixture(self.product.clone()))
    }
    pub fn page_feed(&self, card: CardId) -> Option<crate::page_tools::PageFeed> {
        Some(self.live.get(&card)?.tools.feed())
    }
    pub fn page_ask(
        &mut self,
        card: CardId,
        document: NavigationPresentationId,
        ask: crate::page_tools::PageAsk,
    ) -> crate::owner::Result<()> {
        if !self.active || !self.ready() {
            return Err(crate::owner::STALE);
        }
        let page = self
            .live
            .get_mut(&card)
            .filter(|p| p.visible && p.acknowledged && p.document == Some(document))
            .ok_or(crate::owner::STALE)?;
        if matches!(ask, crate::page_tools::PageAsk::PasswordSuggestions)
            && (page.anonymous
                || self.visible.anonymous(card)
                || page.prompt.is_some()
                || !matches!(self.partition, Partition::Persistent(_)))
        {
            return Err("Choose a sign-in field in a regular page.");
        }
        page.tools.ask(&self.engine, ask)
    }
    pub fn engine(&self) -> Arc<WebviewEngine> {
        self.engine.clone()
    }
    pub fn stop(&mut self) {
        self.visible.close();
        self.panels.close();
        while self.panels.try_recv().is_ok() {}
        self.active = false;
        self.ready.store(false, Ordering::Release);
    }
    pub fn ready(&self) -> bool {
        self.ready.load(Ordering::Acquire)
    }
    pub fn policy(
        &mut self,
        profile: ProfileId,
        requested: ContentPolicyGeneration,
        settlement: ContentRuleSettlement,
    ) -> bool {
        let applied = if profile == self.partition.profile() {
            &mut self.applied
        } else if profile == self.public.profile() {
            &mut self.public_applied
        } else {
            return false;
        };
        if applied.is_some_and(|generation| generation.get() >= requested.get()) {
            return true;
        }
        let ok = match settlement {
            ContentRuleSettlement::Applied { generation } if generation == requested => {
                *applied = Some(generation);
                true
            }
            ContentRuleSettlement::Retained { generation, .. } => *applied == Some(generation),
            _ => false,
        };
        self.ready.store(
            ok && self.applied.is_some() && self.public_applied.is_some(),
            Ordering::Release,
        );
        ok
    }
    pub fn open(&mut self, card: CardId, url: &str) -> Option<ItemId> {
        if !self.ready()
            || !navigation::is_allowed_str(url)
            || self.live.contains_key(&card)
            || self.live.len() >= 32
        {
            return None;
        }
        let item = self
            .discarded
            .get(&card)
            .copied()
            .unwrap_or_else(ItemId::generate);
        let partition = if self.visible.anonymous(card) {
            self.public
        } else {
            self.partition
        };
        if !self.engine.create_view(
            item,
            partition,
            &runs::page_url(url),
            Rect::new(0., 0., 1200., 800.),
        ) {
            return None;
        }
        self.discarded.remove(&card);
        self.attach(card, item, partition == self.public);
        Some(item)
    }
    fn attach(&mut self, card: CardId, item: ItemId, anonymous: bool) {
        self.live.insert(
            card,
            Resident {
                tools: crate::page_tools::Tools::new(
                    item,
                    if anonymous || matches!(self.partition, Partition::Ephemeral(_)) {
                        Weak::new()
                    } else {
                        self.zoom.clone()
                    },
                    self.settings.clone(),
                ),
                visit: None,
                hidden_since: Instant::now(),
                item,
                anonymous,
                visible: false,
                picker: Arc::new(tokio::sync::Semaphore::new(1)),
                visibility: tokio::sync::watch::channel(false).0,
                audible: false,
                capturing: false,
                document: None,
                acknowledged: false,
                url: String::new(),
                probe: None,
                panel: None,
                prompt: None,
            },
        );
    }
    pub fn adopt(
        &mut self,
        card: CardId,
        opener: ItemId,
        item: ItemId,
        lease: NativeTabAdoption,
    ) -> bool {
        let ok = self.ready()
            && !self.anonymous(card)
            && self.live.values().any(|r| r.item == opener && !r.anonymous)
            && !self.live.contains_key(&card)
            && self.live.len() < 32;
        if ok {
            self.attach(card, item, false)
        }
        lease.finish(ok);
        ok
    }
    pub fn present(&mut self, card: CardId, navigation: NavigationPresentationId) -> bool {
        let Some(p) = self.live.get_mut(&card) else {
            return false;
        };
        if !p.visible
            || p.document != Some(navigation)
            || self.engine.present_navigation(p.item, navigation) != NativeDispatch::Scheduled
        {
            return false;
        }
        p.acknowledged = true;
        self.visible
            .present(card, p.item, navigation.into_raw(), p.anonymous);
        true
    }
    pub fn active(&mut self, active: bool) {
        self.visible.active(active);
        self.active = active;
    }
    pub fn show(&mut self, card: CardId, visible: bool) {
        if let Some(p) = self.live.get_mut(&card)
            && p.visible != visible
        {
            p.visible = visible;
            self.visible.hold(card, visible);
            if !visible {
                p.hidden_since = Instant::now();
            }
            if matches!(
                self.settings
                    .borrow()
                    .value
                    .values
                    .get(&zephium_core::preferences::Preference::Pip),
                Some(zephium_core::preferences::PreferenceValue::Switch(true))
            ) {
                let _ = self.engine.automatic_pip(p.item, !visible);
            }
            if !visible {
                self.visible.revoke(p.item)
            } else if p.acknowledged
                && let Some(nav) = p.document
            {
                self.visible
                    .present(card, p.item, nav.into_raw(), p.anonymous)
            }
            p.visibility.send_replace(visible);

            if visible && let Some(probe) = p.probe.take() {
                self.engine.cancel_discard(p.item, probe)
            }
            if !visible {
                self.withdraw(card);
            }
            self.sleep_hidden();
        }
    }
    fn sleep_hidden(&mut self) {
        let settings = self.settings.borrow().value.clone();
        self.serial += 1;
        self.engine.set_dormant(
            self.live
                .values()
                .filter(|p| {
                    !p.visible
                        && !p.audible
                        && !p.capturing
                        && p.prompt.is_none()
                        && !self.visible.in_use(p.item)
                        && settings.may_sleep(&p.url)
                })
                .map(|p| p.item)
                .collect(),
            self.serial,
        );
    }
    pub fn pressure(&mut self, level: MemoryPressure) {
        self.engine.set_memory_pressure(level);
        if level != MemoryPressure::Normal {
            self.sleep_hidden();
            let settings = self.settings.borrow().value.clone();
            for card in self
                .live
                .iter()
                .filter(|(_, p)| !p.visible && settings.may_sleep(&p.url))
                .map(|(&card, _)| card)
                .collect::<Vec<_>>()
            {
                self.discard(card)
            }
        }
    }
    pub(crate) fn discardable(&self, card: CardId) -> bool {
        self.live.get(&card).is_some_and(|p| {
            !p.visible
                && !p.audible
                && !p.capturing
                && p.prompt.is_none()
                && !self.visible.in_use(p.item)
                && p.probe.is_none()
                && p.picker.available_permits() > 0
        })
    }
    pub fn discard(&mut self, card: CardId) {
        if self.discardable(card)
            && let Some(p) = self.live.get_mut(&card)
        {
            self.serial += 1;
            let probe = DiscardProbeId(self.serial);
            if self.engine.probe_discard_safety(p.item, probe) {
                p.probe = Some(probe)
            }
        }
    }
    pub fn withdraw(&mut self, card: CardId) {
        if let Some(p) = self.live.get_mut(&card) {
            p.panel.take();
            if let Some((_, _, question)) = p.prompt.take() {
                let item = p.item;
                self.deny(item, &question);
            }
        }
    }
    pub fn forget(&mut self, card: CardId) {
        if let Some(p) = self.live.get(&card) {
            self.visible.revoke(p.item)
        }
        if let Some(p) = self.live.remove(&card)
            && let Some((_, _, question)) = p.prompt
        {
            self.deny(p.item, &question);
        }
    }
    pub fn close(&mut self, card: CardId) {
        if let Some(p) = self.live.get(&card) {
            let item = p.item;
            self.forget(card);
            let _ = self.engine.close(item);
        }
        if let Some(item) = self.discarded.remove(&card) {
            self.engine
                .forget_discarded_state(self.partition.profile(), Some(item))
        }
    }
    pub fn panel(&mut self) {
        let Ok(request) = self.panels.try_recv() else {
            return;
        };
        if !self.active || !request.current() || self.live.values().any(|r| r.panel.is_some()) {
            return;
        }
        let Some(p) = self
            .live
            .values_mut()
            .find(|r| r.item == request.item && r.visible && r.prompt.is_none())
        else {
            return;
        };
        self.serial += 1;
        p.prompt = Some((
            Ticket(self.serial),
            Instant::now(),
            Question::Panel(request.panel.clone()),
        ));
        p.panel = Some(request);
    }
    pub fn expire(&mut self) -> bool {
        if self.settings.has_changed().unwrap_or(false) {
            let settings = self.settings.borrow_and_update().value.clone();
            self.icons.routes.set_app_proxy(settings.proxy());
            self.sleep_hidden();
        }
        let settings = self.settings.borrow().value.clone();
        let delay = settings.sleep_after();
        for card in self
            .live
            .iter()
            .filter(|(_, p)| {
                !p.visible && p.hidden_since.elapsed() >= delay && settings.may_sleep(&p.url)
            })
            .map(|(&card, _)| card)
            .collect::<Vec<_>>()
        {
            self.discard(card);
        }
        let expired = self
            .live
            .values()
            .filter_map(|p| {
                let (ticket, time, _) = p.prompt.as_ref()?;
                (time.elapsed() >= Duration::from_secs(120)
                    || p.panel.as_ref().is_some_and(|r| !r.current()))
                .then_some(*ticket)
            })
            .collect::<Vec<_>>();
        let changed = !expired.is_empty();
        for ticket in expired {
            self.answer(ticket, Answer::Deny);
        }
        changed
    }
    pub fn questions(&self) -> Vec<Prompt> {
        self.live
            .iter()
            .filter_map(|(&card, p)| {
                let (ticket, issued, question) = p.prompt.as_ref()?;
                (p.visible
                    && issued.elapsed() < Duration::from_secs(120)
                    && p.panel.as_ref().is_none_or(PanelRequest::current))
                .then(|| Prompt {
                    card,
                    ticket: *ticket,
                    question: question.clone(),
                })
            })
            .collect()
    }
    fn deny(&self, item: ItemId, q: &Question) -> bool {
        let status = match q {
            Question::Permission(r) => self.engine.settle_page_permission_request(
                self.partition.profile(),
                item,
                r.id,
                PagePermissionRequestSettlement::Deny,
            ),
            Question::SignIn(r) => self.engine.answer_http_auth(item, r.request, None),
            Question::Download(r) => self
                .engine
                .answer_download_permission(item, r.request, false),
            _ => return true,
        };
        status == NativeDispatch::Scheduled
    }
    pub fn answer(&mut self, ticket: Ticket, answer: Answer) -> bool {
        let Some(p) = self
            .live
            .values_mut()
            .find(|p| p.prompt.as_ref().is_some_and(|v| v.0 == ticket))
        else {
            return false;
        };
        let Some((_, issued, q)) = p.prompt.take() else {
            return false;
        };
        let item = p.item;
        let panel = p.panel.take();
        if !self.active
            || !p.visible
            || issued.elapsed() >= Duration::from_secs(120)
            || matches!(answer, Answer::Deny)
        {
            return self.deny(item, &q) && matches!(answer, Answer::Deny);
        }
        if let (Question::Panel(kind), Some(request)) = (&q, panel) {
            let response = match (kind, answer) {
                (
                    Panel::Dialog {
                        kind: Dialog::Prompt(_),
                        ..
                    },
                    Answer::Text(text),
                ) => Reply::Text(text),
                (
                    Panel::Dialog {
                        kind: Dialog::Prompt(_),
                        ..
                    },
                    _,
                ) => return false,
                (_, Answer::AllowOnce) => Reply::Accept,
                _ => return false,
            };
            return request.finish(response);
        }
        let status = match (&q, answer) {
            (Question::Permission(r), Answer::AllowOnce) if !r.blocked_by_system => {
                self.engine.settle_page_permission_request(
                    self.partition.profile(),
                    item,
                    r.id,
                    PagePermissionRequestSettlement::Allow,
                )
            }
            (Question::SignIn(r), Answer::SignIn(credentials)) => {
                self.engine
                    .answer_http_auth(item, r.request, Some(credentials))
            }
            (Question::Download(r), Answer::AllowOnce) => self
                .engine
                .answer_download_permission(item, r.request, true),
            (
                Question::Certificate {
                    url,
                    can_continue: true,
                    ..
                },
                Answer::AllowOnce,
            ) => {
                self.serial += 1;
                return certificates::may_continue(url)
                    && self
                        .engine
                        .allow_certificate_exception(item, url.to_string())
                        == NativeDispatch::Scheduled
                    && self
                        .engine
                        .navigate(item, url.as_str(), NavigationRequestId(self.serial));
            }
            (Question::Unresponsive, Answer::EndProcess) => self.engine.end_unresponsive_page(item),
            _ => {
                self.deny(item, &q);
                return false;
            }
        };
        status == NativeDispatch::Scheduled
    }

    pub fn search_pictures(&self) -> Option<zephium_search::Pictures> {
        (self.ready() && !matches!(self.partition, Partition::Ephemeral(_)))
            .then(|| zephium_search::Pictures::new(&self.icons.reader))
    }

    pub fn downloads(
        &self,
        call: zephium_core::downloads::DownloadCall,
        done: zephium_core::downloads::DownloadCompletion,
    ) -> bool {
        self.downloads
            .upgrade()
            .is_some_and(|library| library.submit(call, Some(done)).is_ok())
    }

    /// Retire the exact discarded view without sending a second close.
    pub fn observe(&mut self, event: &EngineEvent) -> Option<CardId> {
        use EngineEvent::*;
        let id = match event {
            // Card views have no extension tab surface. Never infer authority
            // to mutate the workspace or disclose history from a native ID.
            ExtensionBrowserRequested { request } => {
                use zephium_core::extensions::{
                    ExtensionBrowserRequestRejection, ExtensionBrowserRequestSettlement,
                };
                let _ = self.engine.settle_extension_browser_request(
                    request.profile(),
                    request.id(),
                    ExtensionBrowserRequestSettlement::Rejected(
                        ExtensionBrowserRequestRejection::Unsupported,
                    ),
                    None,
                );
                return None;
            }
            WebExtensionDataRequested(request) => {
                let _ = self.engine.answer_web_extension_data(
                    request.profile,
                    request.request,
                    zephium_core::extension_data::ExtensionDataReply::Unavailable,
                );
                return None;
            }
            WebExtensionAccessRequested(request) => {
                let _ = self.engine.answer_web_extension_access(
                    request.profile,
                    request.request,
                    false,
                );
                return None;
            }
            WebExtensionAccessRemoved(removal) if removal.profile == self.partition.profile() => {
                webext::access_removed(&self.extensions, removal.as_ref().clone());
                return None;
            }
            FindResult { id, .. }
            | ZoomSettled { id, .. }
            | ZoomGesture { id, .. }
            | MediaChanged { id, .. }
            | DocumentRead { id, .. } => {
                if let Some(p) = self.live.values_mut().find(|p| p.item == *id) {
                    p.tools.observe(event)
                }
                return None;
            }
            UrlChanged { id, .. }
            | PresentationPending { id, .. }
            | PresentationReady { id, .. }
            | LoadingChanged { id, .. }
            | TitleChanged { id, .. }
            | MediaCaptureChanged { id, .. }
            | AudioChanged { id, .. }
            | DiscardSafety { id, .. }
            | ViewDiscarded { id, .. }
            | ViewDiscardRefused { id, .. }
            | PermissionRequested { id, .. }
            | HttpAuthRequested { id, .. }
            | HttpAuthEnded { id, .. }
            | DownloadPermissionRequested { id, .. }
            | DownloadPermissionEnded { id, .. }
            | NavigationFailureReported { id, .. }
            | PageResponsiveness { id, .. } => *id,
            _ => return None,
        };
        let Some((&card, p)) = self.live.iter_mut().find(|(_, p)| p.item == id) else {
            match event {
                PermissionRequested {
                    profile, request, ..
                } => {
                    let _ = self.engine.settle_page_permission_request(
                        *profile,
                        id,
                        request.id,
                        PagePermissionRequestSettlement::Deny,
                    );
                }
                HttpAuthRequested { prompt, .. } => {
                    self.deny(id, &Question::SignIn(prompt.clone()));
                }
                DownloadPermissionRequested { prompt, .. } => {
                    self.deny(id, &Question::Download(prompt.clone()));
                }
                _ => {}
            }
            return None;
        };
        let anonymous = p.anonymous;
        let profile = self.partition.profile();
        if matches!(event,UrlChanged{url,..} if url!=&p.url)
            || matches!(event,PresentationPending{navigation,..}|PresentationReady{navigation,..} if Some(*navigation)!=p.document)
        {
            p.acknowledged = false;
            self.visible.revoke(id)
        }
        if anonymous {
            match event {
                HttpAuthRequested { prompt, .. } => {
                    self.deny(id, &Question::SignIn(prompt.clone()));
                    return None;
                }
                DownloadPermissionRequested { prompt, .. } => {
                    self.deny(id, &Question::Download(prompt.clone()));
                    return None;
                }
                NavigationFailureReported { .. } => return None,
                _ => {}
            }
        }
        let record = |url: &str| {
            if anonymous
                || matches!(self.partition, Partition::Ephemeral(_))
                || url.len() > 8 * 1024
                || !navigation::is_allowed_str(url)
                || url == "about:blank"
            {
                return None;
            }
            let scope = self.visible.history_scope(card)?;
            self.history
                .upgrade()?
                .record(scope, card, url.to_owned())
                .ok()
        };
        let q = match event {
            LoadingChanged { loading: true, .. } if p.panel.is_some() => None,
            UrlChanged { url, .. } => {
                if p.url == *url {
                    return None;
                }
                p.tools.reset();
                p.url = url.clone();
                p.document = None;
                p.visit = record(url);
                None
            }
            TitleChanged { title, .. } => {
                if !anonymous
                    && title.len() <= 4096
                    && let Some(visit) = &p.visit
                    && let Some(history) = self.history.upgrade()
                {
                    let _ = history.title(visit.clone(), title.clone());
                }
                return None;
            }
            PresentationPending {
                navigation, url, ..
            }
            | PresentationReady {
                navigation, url, ..
            } => {
                if &p.url != url || p.document == Some(*navigation) {
                    return None;
                }
                if p.document.is_some() {
                    // A reload can commit a new document at the identical address.
                    p.visit = record(url);
                }
                p.capturing = false;
                p.document = Some(*navigation);
                p.tools.document(&self.engine, navigation.into_raw(), url);
                None
            }
            MediaCaptureChanged {
                navigation, state, ..
            } if p.document == Some(*navigation) => {
                p.capturing = state.is_capturing();
                self.sleep_hidden();
                return None;
            }
            AudioChanged { audible, .. } => {
                p.audible = *audible;
                self.sleep_hidden();
                return None;
            }
            DiscardSafety {
                probe, can_discard, ..
            } => {
                if p.probe == Some(*probe)
                    && (!can_discard
                        || p.visible
                        || p.audible
                        || p.capturing
                        || p.prompt.is_some()
                        || p.picker.available_permits() == 0
                        || self.visible.in_use(id)
                        || !self.engine.discard_view(id, *probe))
                {
                    p.probe = None
                }
                return None;
            }
            ViewDiscardRefused { probe, .. } => {
                if p.probe == Some(*probe) {
                    p.probe = None
                }
                return None;
            }
            ViewDiscarded { profile: owner, .. }
                if *owner
                    == if anonymous {
                        self.public.profile()
                    } else {
                        profile
                    } =>
            {
                self.discarded.insert(card, id);
                self.forget(card);
                return Some(card);
            }
            PermissionRequested {
                profile: owner,
                navigation,
                request,
                ..
            } => {
                let origin = Url::parse(&p.url)
                    .ok()
                    .and_then(|u| PageOrigin::from_url(&u).ok());
                let valid = *owner == profile
                    && self.active
                    && p.visible
                    && Some(*navigation) == p.document
                    && origin.as_ref() == Some(&request.origin)
                    && !request.blocked_by_system;
                let mut granted = 0;
                let mut denied = !valid || self.permissions.borrow().is_none();
                for grant in self
                    .permissions
                    .borrow()
                    .iter()
                    .flat_map(|catalog| catalog.grants())
                    .filter(|g| g.origin == request.origin && request.kind.contains(g.kind))
                {
                    if grant.decision == RememberedPagePermission::Deny {
                        denied = true
                    } else {
                        granted += 1
                    }
                }
                if denied || granted == request.kind.len() {
                    let answer = if denied {
                        PagePermissionRequestSettlement::Deny
                    } else {
                        PagePermissionRequestSettlement::Allow
                    };
                    let _ = self
                        .engine
                        .settle_page_permission_request(*owner, id, request.id, answer);
                    return None;
                }
                Some(Question::Permission(request.clone()))
            }
            HttpAuthRequested { prompt, .. } => Some(Question::SignIn(prompt.clone())),
            DownloadPermissionRequested { prompt, .. } => Some(Question::Download(prompt.clone())),
            HttpAuthEnded { request, .. } if matches!(&p.prompt,Some((_,_,Question::SignIn(q))) if q.request==*request) =>
            {
                p.prompt = None;
                return None;
            }
            DownloadPermissionEnded { request, .. } if matches!(&p.prompt,Some((_,_,Question::Download(q))) if q.request==*request) =>
            {
                p.prompt = None;
                return None;
            }
            NavigationFailureReported {
                reason: NavigationFailureReason::Certificate(problem),
                url: Some(url),
                ..
            } => {
                let url = Url::parse(url).ok().filter(navigation::is_allowed)?;
                p.tools.certificate_failed(&self.engine, &url, *problem);
                Some(Question::Certificate {
                    can_continue: certificates::may_continue(&url),
                    url,
                    problem: *problem,
                })
            }
            PageResponsiveness {
                responding: false, ..
            } if p.visible && p.prompt.is_none() => Some(Question::Unresponsive),
            PageResponsiveness {
                responding: true, ..
            } if matches!(p.prompt, Some((_, _, Question::Unresponsive))) => None,
            _ => return None,
        };
        p.panel.take();
        let old = p.prompt.take();
        if let Some(q) = q {
            self.serial += 1;
            p.prompt = Some((Ticket(self.serial), Instant::now(), q));
        }
        if let Some((_, _, old)) = old {
            self.deny(id, &old);
        }
        None
    }
}

#[derive(Clone)]
pub struct Icons {
    store: Arc<SqliteStore>,
    profile: ProfileId,
    reader: PublicReader,
    routes: RouteSource,
}

impl Icons {
    pub fn save(&self, url: &str, rgba: &[u8]) {
        if icon::validated_rgba32(rgba).is_some()
            && let Some(origin) = Url::parse(url)
                .ok()
                .and_then(|u| PageOrigin::from_url(&u).ok())
        {
            self.store.save_favicon(
                self.profile,
                origin.as_str().into(),
                Some(icon::RGBA32_MIME.into()),
                rgba.to_vec(),
            );
        }
    }
    pub async fn decode(&self, url: &str, png: Vec<u8>) -> Option<Vec<u8>> {
        let rgba = tokio::task::spawn_blocking(move || crate::raster::icon(&png))
            .await
            .ok()??;
        self.save(url, &rgba);
        Some(rgba)
    }
    /// The icon kept from an earlier visit. It never asks the site, so a list
    /// of sites can be drawn without telling any of them.
    pub async fn stored(&self, url: &str) -> Option<Vec<u8>> {
        let url = Url::parse(url).ok()?;
        let key = PageOrigin::from_url(&url).ok()?.as_str().to_string();
        let (store, profile) = (self.store.clone(), self.profile);
        let read = move || store.favicon_raster_with_age(profile, &key);
        let (rgba, _) = tokio::task::spawn_blocking(read).await.ok()??;
        icon::validated_rgba32(&rgba)?;
        Some(rgba)
    }
    pub async fn load(&self, url: &str) -> Option<Vec<u8>> {
        if let Some(rgba) = self.stored(url).await {
            return Some(rgba);
        }
        let url = Url::parse(url).ok()?;
        self.routes.settled().await;
        let body = self
            .reader
            .read(ReadRequest {
                url: url.join("/favicon.ico").ok()?,
                expect: Expect::Raster,
                max_bytes: 256 * 1024,
                deadline: Instant::now() + Duration::from_secs(5),
            })
            .await
            .ok()?;
        if body.truncated {
            return None;
        }
        let rgba = tokio::task::spawn_blocking(move || crate::raster::icon(&body.bytes))
            .await
            .ok()??;
        self.save(url.as_str(), &rgba);
        Some(rgba)
    }
}
