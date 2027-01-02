mod events;
mod prompts;
mod sign_in;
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
pub use zephium_engine::panels::{Dialog, Panel, PRINT_QUESTION};
use zephium_engine::panels::{PanelRequest, Reply};
use zephium_public_fetch::{Expect, PublicReader, ReadRequest, RouteSource};

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Ticket(u64);
impl Ticket {
    pub fn id(self) -> u64 {
        self.0
    }
}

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
    /// A sign-in worked, and what was typed could be kept.
    KeepPassword {
        site: zephium_core::sign_in::SignInSite,
        name: String,
        /// This name is kept already, with another password.
        change: bool,
    },
}

pub enum Answer {
    Deny,
    /// Never ask this of this site again.
    Never,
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

// Stop revokes the document's yes without rewriting the site's choices.
fn saved_answer(
    decision: RememberedPagePermission,
    require_prompt: bool,
) -> Option<RememberedPagePermission> {
    (!require_prompt || decision == RememberedPagePermission::Deny).then_some(decision)
}

#[test]
fn stopping_overrides_a_saved_yes_but_never_a_refusal() {
    use RememberedPagePermission::{Allow, Deny};
    assert_eq!(saved_answer(Allow, false), Some(Allow));
    assert_eq!(saved_answer(Allow, true), None);
    assert_eq!(saved_answer(Deny, true), Some(Deny));
}

/// Which search a card's pages belong to. It ends where the person goes on to
/// another site by themselves.
#[derive(Default)]
struct Trail {
    last: Option<url::Url>,
    found: Option<crate::history::Found>,
}
impl Trail {
    fn next(&mut self, url: &str) -> crate::history::Found {
        use crate::history::Found;
        use zephium_core::search::SearchEngine;
        let now = url::Url::parse(url).ok();
        let results = now.as_ref().and_then(SearchEngine::searched);
        let left = self.last.as_ref().and_then(SearchEngine::searched);
        let same = |last: &url::Url| {
            now.as_ref()
                .is_some_and(|n| n.host_str() == last.host_str())
        };
        let found = match (results, left, &self.last) {
            (Some(words), _, _) | (None, Some(words), _) => Found::By(words),
            (None, None, None) => Found::ByCard,
            (None, None, Some(last)) if same(last) => self.found.clone().unwrap_or_default(),
            _ => Found::Otherwise,
        };
        self.last = now;
        self.found = Some(found.clone());
        found
    }
}

#[test]
fn a_page_belongs_to_the_search_it_was_found_with_while_its_site_stays() {
    use crate::history::Found;
    let mut trail = Trail::default();
    let google = "https://www.google.com/search?q=quiet+headphones";
    let by = || Found::By("quiet headphones".into());
    assert_eq!(trail.next("https://a.example/"), Found::ByCard);
    assert_eq!(trail.next("https://b.example/"), Found::Otherwise);
    assert_eq!(trail.next(google), by());
    assert_eq!(trail.next("https://c.example/1"), by());
    assert_eq!(trail.next("https://c.example/2"), by());
    assert_eq!(trail.next("https://d.example/"), Found::Otherwise);
}

struct Resident {
    tools: crate::page_tools::Tools,
    visit: Option<crate::history::Visit>,
    trail: Trail,
    hidden_since: Instant,
    /// Wanted on the next resting frame. Hiding another page must not
    /// suspend this load or make it a candidate for eviction.
    starting: bool,
    anonymous: bool,
    /// An extension's own page: nobody but the person looks at it, and it
    /// stays awake for what its extension tells it.
    own: bool,
    item: ItemId,
    visible: bool,
    picker: Arc<tokio::sync::Semaphore>,
    visibility: tokio::sync::watch::Sender<bool>,
    audible: bool,
    capturing: bool,
    open: bool,
    capture_access: Option<Arc<()>>,
    capture_document: Option<NavigationPresentationId>,
    pdf: Option<Arc<zephium_engine::PdfInput>>,
    local_pdf: bool,
    document: Option<NavigationPresentationId>,
    acknowledged: bool,
    url: String,
    probe: Option<DiscardProbeId>,
    panel: Option<PanelRequest>,
    permission_revision: Option<PagePermissionCatalogRevision>,
    prompt: Option<(Ticket, Instant, Question)>,
    sign_in: Option<sign_in::Sent>,
}

// An ordinary page goes first, even if the document has been idle longer.
fn rest_priority(local: bool, input: Option<&zephium_engine::PdfInput>) -> Option<bool> {
    if input.is_some_and(|input| input.revision().is_some()) {
        return None;
    }
    Some(local || input.is_some())
}

#[test]
fn documents_rest_after_pages_and_only_until_the_first_edit() {
    let input = zephium_engine::PdfInput::default();
    let now = Instant::now();
    let old = now - Duration::from_secs(30);
    let order = |local, input, used| rest_priority(local, input).map(|rank| (rank, used));
    assert!(order(false, None, now).unwrap() < order(true, Some(&input), old).unwrap());
    assert!(order(false, None, now).unwrap() < order(false, Some(&input), old).unwrap());
    input.edit();
    assert!(order(true, Some(&input), old).is_none());
    assert!(order(false, Some(&input), old).is_none());
}

impl Resident {
    fn new(
        item: ItemId,
        anonymous: bool,
        zoom: Weak<crate::page_tools::Zoom>,
        settings: crate::owner::Feed<crate::settings::Settings>,
    ) -> Self {
        Self {
            tools: crate::page_tools::Tools::new(item, zoom, settings),
            visit: None,
            trail: Trail::default(),
            hidden_since: Instant::now(),
            starting: false,
            item,
            anonymous,
            own: false,
            visible: false,
            picker: Arc::new(tokio::sync::Semaphore::new(1)),
            visibility: tokio::sync::watch::channel(false).0,
            audible: false,
            capturing: false,
            open: false,
            capture_access: None,
            capture_document: None,
            pdf: None,
            local_pdf: false,
            document: None,
            acknowledged: false,
            url: String::new(),
            probe: None,
            panel: None,
            permission_revision: None,
            prompt: None,
            sign_in: None,
        }
    }

    // Dropping the lease revokes capture admission even before native dispatch.
    fn admission(&mut self, active: bool, engine: &WebviewEngine) {
        let enabled = active
            && (self.open || (self.capture_access.is_some() && self.prompt.is_some()))
            && self.visible
            && self.acknowledged
            && !self.anonymous
            && !self.own;
        if enabled == self.capture_access.is_some() {
            return;
        }
        self.capture_access = enabled.then(|| Arc::new(()));
        if let Some(nav) = self.document {
            engine.capture_surface(
                self.item,
                nav,
                self.capture_access.as_ref().map(Arc::downgrade),
            );
        }
    }

    fn transfer(
        from: &mut HashMap<CardId, Self>,
        to: &mut HashMap<CardId, Self>,
        card: CardId,
        serial: &mut u64,
    ) -> Option<ItemId> {
        let mut page = from.remove(&card)?;
        let item = page.item;
        page.visible = false;
        page.open = false;
        page.capture_access = None;
        page.starting = false;
        page.visibility.send_replace(false);
        page.hidden_since = Instant::now();
        // Keep the native completion and its original deadline. A stale
        // answer must stay stale even if the page comes straight back.
        if let Some((ticket, _, _)) = &mut page.prompt {
            *serial += 1;
            *ticket = Ticket(*serial);
        }
        to.insert(card, page);
        Some(item)
    }
}

/// Shared window admission follows native receipts, never a successful
/// decode, compile or dispatch. A retained policy needs a previous receipt.
#[derive(Default)]
struct RuleReceipts {
    profile: Option<ContentPolicyGeneration>,
    public: Option<ContentPolicyGeneration>,
}

impl RuleReceipts {
    fn settle(
        &mut self,
        public: bool,
        requested: ContentPolicyGeneration,
        settlement: ContentRuleSettlement,
        ready: &AtomicBool,
    ) -> bool {
        let applied = if public {
            &mut self.public
        } else {
            &mut self.profile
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
        ready.store(
            ok && self.profile.is_some() && self.public.is_some(),
            Ordering::Release,
        );
        ok
    }
}

#[cfg(all(test, windows))]
#[test]
fn all_windows_wait_for_both_native_receipts_in_either_order() {
    use zephium_core::blocker::ContentRuleApplyFailure::NativeCompilation;
    use ContentRuleSettlement::{Applied, Retained, Unavailable};
    let generation = ContentPolicyGeneration::new(1).unwrap();
    let next = ContentPolicyGeneration::new(2).unwrap();
    for first in [true, false] {
        for refusal in [
            Unavailable {
                failure: NativeCompilation,
            },
            Retained {
                generation,
                failure: NativeCompilation,
            },
            Applied { generation: next },
        ] {
            let mut rules = RuleReceipts::default();
            let ready = Arc::new(AtomicBool::new(false));
            assert!(rules.settle(first, generation, Applied { generation }, &ready));
            let second_window = ready.clone();
            assert!(!second_window.load(Ordering::Acquire));
            assert!(!rules.settle(!first, generation, refusal, &ready));
            assert!(!ready.load(Ordering::Acquire));
        }
        let mut rules = RuleReceipts::default();
        let ready = AtomicBool::new(false);
        for public in [first, !first] {
            assert!(rules.settle(public, generation, Applied { generation }, &ready));
        }
        assert!(ready.load(Ordering::Acquire));
        assert!(rules.settle(
            first,
            next,
            Retained {
                generation,
                failure: NativeCompilation
            },
            &ready
        ));
        assert!(ready.load(Ordering::Acquire));
    }
}

pub struct CardPages {
    pub(crate) prompts: Option<Box<dyn Fn(Vec<Prompt>)>>,
    downloads: Weak<crate::downloads::Library>,
    zoom: Weak<crate::page_tools::Zoom>,
    settings: crate::owner::Feed<crate::settings::Settings>,
    history: std::sync::Weak<crate::history::History>,
    engine: Arc<WebviewEngine>,
    partition: Partition,
    pub(super) public: Partition,
    pub(super) visible: runs::Presentation,
    binding: Arc<runs::Window>,
    private: bool,
    rules: RuleReceipts,
    jobs: Arc<workflows::Jobs>,
    product: Product,
    permissions: tokio::sync::watch::Receiver<crate::sites::Catalog>,
    extensions: Arc<webext::WebExtensions>,
    store: Arc<SqliteStore>,
    media: zephium_store::MediaStore,
    pub(crate) ready: Arc<AtomicBool>,
    live: HashMap<CardId, Resident>,
    discarded: indexmap::IndexMap<CardId, (zephium_core::ids::ProfileId, ItemId)>,
    /// Pages an extension was told of that were never open here.
    named: HashMap<CardId, ItemId>,
    serial: u64,
    active: bool,
    pub icons: Icons,
    pub(super) panels: async_channel::Receiver<PanelRequest>,
    sign_ins: sign_in::SignIns,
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
        zephium_engine::configure_capture_menu(Some("Ask about this".into()));
        let routes = profile
            .network
            .get_or_init(|| {
                let routes = RouteSource::new(&tokio::runtime::Handle::current());
                if let Ok(proxy) = profile.settings.latest().value.checked_proxy() {
                    routes.set_app_proxy(proxy);
                }
                routes
            })
            .clone();
        let icons = Icons {
            store: profile.store.clone(),
            profile: profile.id(),
            reader: PublicReader::new(Default::default(), routes.clone()),
            routes,
        };
        Self {
            prompts: None,
            downloads,
            zoom: Arc::downgrade(&profile.zoom),
            settings: profile.settings.feed(),
            history: Arc::downgrade(&profile.history),
            engine,
            partition: profile.partition,
            public,
            visible,
            private: profile.private,
            binding: Default::default(),
            rules: RuleReceipts::default(),
            jobs: profile.jobs.clone(),
            product: profile.product(),
            permissions: profile.permissions.clone(),
            extensions: Arc::new(webext::WebExtensions::new(&profile.dir.path)),
            store: profile.store.clone(),
            media: profile.media(),
            ready: Default::default(),
            live: HashMap::new(),
            discarded: Default::default(),
            named: Default::default(),
            serial: 0,
            panels,
            active: false,
            icons,
            sign_ins: sign_in::SignIns::new(profile),
        }
    }
    pub fn workflows(
        &self,
        scope: zephium_core::product::Scope,
        card: Option<CardId>,
    ) -> Option<workflows::Workflows> {
        if self.private
            || !self.visible.active_scope(scope)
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
    pub(crate) fn bind_cards(&mut self, window: Arc<runs::Window>) {
        self.binding = window.clone();
        if self.active
            || self
                .visible
                .0
                .lock()
                .is_ok_and(|s| s.window.scope.is_none())
        {
            self.visible.bind(window)
        }
    }
    pub fn runs(&self, search: Search) -> Option<runs::Runs> {
        if !self.active || !self.ready() || !self.jobs.enabled(true) {
            return None;
        }
        self.profile_runs(search)
    }
    pub(crate) fn profile_runs(&self, search: Search) -> Option<runs::Runs> {
        if self.private {
            return None;
        }
        runs::Runs::new(
            self.visible.clone(),
            self.product.clone(),
            self.engine.clone(),
            self.jobs.clone(),
            self.partition,
            search.anonymous(self.public),
            (self.store.clone(), self.media.clone()),
        )
    }
    pub(crate) fn profile(&self) -> zephium_core::ids::ProfileId {
        self.partition.profile()
    }
    pub fn anonymous(&self, card: CardId) -> bool {
        self.live
            .get(&card)
            .map_or_else(|| self.binding.anonymous.contains(&card), |p| p.anonymous)
    }
    pub fn fixture(&self) -> Option<crate::door::Fixture> {
        (matches!(self.partition, Partition::Ephemeral(_)) && !self.private)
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
                || self.binding.anonymous.contains(&card)
                || page.prompt.is_some()
                || !matches!(self.partition, Partition::Persistent(_)))
        {
            return Err("Choose a sign-in field in a regular page.");
        }
        page.tools.ask(&self.engine, ask)
    }

    pub fn restore_zoom(&mut self, card: CardId, percent: u16) {
        if let Some(page) = self.live.get_mut(&card) {
            page.tools.restore_zoom(&self.engine, percent);
        }
    }
    pub fn may_notify(&self, origin: &PageOrigin) -> bool {
        !(cfg!(windows) && self.private)
            && self.permissions.borrow().as_ref().is_some_and(|catalog| {
                catalog.decision(origin, PagePermissionKind::Notifications)
                    != Some(RememberedPagePermission::Deny)
            })
    }
    pub fn engine(&self) -> Arc<WebviewEngine> {
        self.engine.clone()
    }
    pub fn stop(&mut self) {
        self.active(false);
        for (_, (profile, item)) in self.discarded.drain(..) {
            self.engine.forget_discarded_state(profile, Some(item));
        }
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
        let public = if profile == self.partition.profile() {
            false
        } else if profile == self.public.profile() {
            true
        } else {
            return false;
        };
        self.rules
            .settle(public, requested, settlement, &self.ready)
    }
    pub fn open(&mut self, card: CardId, url: &str, viewport: Option<Rect>) -> Option<ItemId> {
        self.open_with_document(card, url, viewport, None)
    }
    pub(crate) fn open_with_document(
        &mut self,
        card: CardId,
        url: &str,
        viewport: Option<Rect>,
        document: Option<zephium_engine::Document>,
    ) -> Option<ItemId> {
        let own = navigation::extension_page(url).is_some();
        if !self.ready()
            || !(navigation::is_allowed_str(url) || own && !self.private && !self.anonymous(card))
            || self.live.contains_key(&card)
            || self.live.len() >= 32
        {
            return None;
        }
        let partition = if self.binding.anonymous.contains(&card)
            || (self.active && self.visible.anonymous(card))
        {
            self.public
        } else {
            self.partition
        };
        if self
            .discarded
            .get(&card)
            .is_some_and(|(owner, _)| *owner != partition.profile())
        {
            self.release_resting(card);
        }
        let item = self
            .discarded
            .get(&card)
            .map(|(_, id)| *id)
            .or_else(|| self.named.get(&card).copied())
            .unwrap_or_else(ItemId::generate);
        let bounds = viewport.unwrap_or(Rect::new(0., 0., 1200., 800.));
        let local_pdf = document.is_some();
        let created = match document {
            Some(file) => {
                partition == self.public
                    && url == "about:blank"
                    && self.engine.open_document(item, partition, file, bounds)
            }
            None => self
                .engine
                .create_view(item, partition, &runs::page_url(url), bounds),
        };
        if !created {
            return None;
        }
        self.discarded.shift_remove(&card);
        self.named.remove(&card);
        self.attach(
            card,
            item,
            partition == self.public,
            viewport.is_some(),
            own,
        );
        if let Some(page) = self.live.get_mut(&card) {
            page.local_pdf = local_pdf;
        }
        Some(item)
    }
    fn attach(&mut self, card: CardId, item: ItemId, anonymous: bool, starting: bool, own: bool) {
        let zoom = if anonymous || matches!(self.partition, Partition::Ephemeral(_)) {
            Weak::new()
        } else {
            self.zoom.clone()
        };
        let mut page = Resident::new(item, anonymous, zoom, self.settings.clone());
        page.own = own;
        page.starting = starting;
        self.live.insert(card, page);
        self.look_when_due();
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
            self.attach(card, item, false, false, false)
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
        p.admission(self.active, &self.engine);
        p.tools.presented(self.active);
        if self.active && !p.own {
            self.visible
                .present(card, p.item, navigation.into_raw(), p.anonymous);
        }
        true
    }
    pub fn active(&mut self, active: bool) {
        if self.active == active {
            return;
        }
        self.active = active;
        for p in self.live.values_mut() {
            p.tools.presented(active && p.visible && p.acknowledged);
            p.admission(active, &self.engine);
        }
        if active {
            self.visible.bind(self.binding.clone());
            self.visible.active(true);
            for (&card, p) in &self.live {
                self.visible.hold(card, p.visible);
                if p.visible
                    && !p.own
                    && p.acknowledged
                    && let Some(nav) = p.document
                {
                    self.visible
                        .present(card, p.item, nav.into_raw(), p.anonymous);
                }
            }
        } else if self
            .visible
            .0
            .lock()
            .is_ok_and(|s| Arc::ptr_eq(&s.window, &self.binding))
        {
            self.visible.close();
        }
    }
    /// Where the pictures that no longer tell the truth are noted.
    pub(crate) fn pictures(&self) -> &runs::Presentation {
        &self.visible
    }
    pub(crate) fn capture_surface(&mut self, card: CardId, open: bool) {
        if let Some(p) = self.live.get_mut(&card)
            && p.open != open
        {
            p.open = open;
            p.admission(self.active, &self.engine);
        }
    }
    pub fn show(&mut self, card: CardId, visible: bool) {
        if let Some(p) = self.live.get_mut(&card)
            && p.visible != visible
        {
            p.starting = false;
            p.visible = visible;
            if !visible {
                p.open = false;
                // A frame may already be waiting before the first entry.
                #[cfg(windows)]
                if p.capture_access.is_none()
                    && let Some(nav) = p.document
                {
                    self.engine.capture_surface(p.item, nav, None);
                }
                p.admission(self.active, &self.engine);
            }
            p.tools.presented(self.active && visible && p.acknowledged);
            if self.active {
                self.visible.hold(card, visible);
            }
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
            } else if self.active
                && !p.own
                && p.acknowledged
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
            } else if p.prompt.is_some() {
                self.publish_prompts();
            }
            self.look_when_due();
            self.sleep_hidden();
        }
    }
    pub(crate) fn sleep_hidden(&mut self) {
        let settings = self.settings.borrow().value.clone();
        self.serial += 1;
        let mut hidden = Vec::new();
        let mut placed = Vec::new();
        for p in self.live.values() {
            if (!p.visible || cfg!(windows))
                && !p.starting
                && rest_priority(p.local_pdf, p.pdf.as_deref()).is_some()
                && !p.own
                && !p.audible
                && !p.capturing
                && p.prompt.is_none()
                && !self.visible.in_use(p.item)
                && settings.may_sleep(&p.url)
            {
                if p.visible {
                    placed.push(p.item);
                } else {
                    hidden.push(p.item);
                }
            }
        }
        self.engine.set_page_dormancy(hidden, placed, self.serial);
    }
    #[cfg(target_os = "macos")]
    pub fn pressure(&mut self, level: MemoryPressure) {
        self.engine.set_memory_pressure(level);
        if level != MemoryPressure::Normal {
            self.sleep_hidden();
            let settings = self.settings.borrow().value.clone();
            for card in self
                .live
                .iter()
                .filter(|(_, p)| !p.visible && !p.own && settings.may_sleep(&p.url))
                .map(|(&card, _)| card)
                .collect::<Vec<_>>()
            {
                self.discard(card)
            }
        }
    }
    pub fn pdf_input(&self, card: CardId) -> Option<&Arc<zephium_engine::PdfInput>> {
        self.live.get(&card)?.pdf.as_ref()
    }

    pub(crate) fn rest_priority(&self, card: CardId) -> Option<bool> {
        let page = self.live.get(&card)?;
        rest_priority(page.local_pdf, page.pdf.as_deref())
    }

    pub(crate) fn due(&self, card: CardId) -> bool {
        self.live
            .get(&card)
            .is_some_and(|p| p.hidden_since.elapsed() >= self.settings.borrow().value.sleep_after())
    }

    pub(crate) fn discardable(&self, card: CardId) -> bool {
        self.live.get(&card).is_some_and(|p| {
            !p.visible
                && !p.starting
                && rest_priority(p.local_pdf, p.pdf.as_deref()).is_some()
                && !p.own
                && self.settings.borrow().value.may_sleep(&p.url)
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
            && !p.local_pdf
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
                self.publish_prompts();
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
            self.publish_prompts();
        }
    }
    /// The page's view died; whoever reads it is told.
    pub fn stopped(&self, card: CardId) {
        self.visible.stopped(card)
    }
    pub(crate) fn transfer(&mut self, card: CardId, to: &mut Self) -> bool {
        if self.partition != to.partition
            || !Arc::ptr_eq(&self.engine, &to.engine)
            || to.live.contains_key(&card)
            || to.live.len() >= 32
            || !to.binding.pages.contains(&card)
            || self
                .live
                .get(&card)
                .is_none_or(|p| p.anonymous != to.binding.anonymous.contains(&card))
        {
            return false;
        }
        let Some(item) = Resident::transfer(&mut self.live, &mut to.live, card, &mut to.serial)
        else {
            return false;
        };
        if self.active {
            self.visible.hold(card, false);
        }
        self.visible.revoke(item);
        self.publish_prompts();
        to.release_resting(card);
        to.look_when_due();
        true
    }
    pub fn close(&mut self, card: CardId) {
        if let Some(p) = self.live.get(&card) {
            let item = p.item;
            self.forget(card);
            let _ = self.engine.close(item);
        }
        self.release_resting(card);
    }
    fn release_resting(&mut self, card: CardId) {
        self.named.remove(&card);
        if let Some((profile, item)) = self.discarded.shift_remove(&card) {
            self.engine.forget_discarded_state(profile, Some(item));
        }
    }
    pub fn search_pictures(&self) -> Option<zephium_search::Pictures> {
        // The local check must never follow its invented result links.
        #[cfg(debug_assertions)]
        if super::search::check_results(self.partition).is_some() {
            return None;
        }
        // Nobody else learns what is looked at in a private window. A profile
        // that is thrown away at the end is no such window.
        self.ready()
            .then(|| zephium_search::Pictures::new(&self.icons.reader).with_films(!self.private))
    }

    /// Asks sites whether a kept page is still there, without an account.
    pub fn page_check(&self) -> Option<PageCheck> {
        (self.ready() && !self.private && !matches!(self.partition, Partition::Ephemeral(_)))
            .then(|| PageCheck(self.icons.reader.clone()))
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
}

#[derive(Clone)]
pub struct PageCheck(PublicReader);
impl PageCheck {
    /// None where the answer says neither: a site that is down for an hour,
    /// asks for a password or refuses everything that isn't a browser.
    pub async fn is_there(&self, url: String) -> Option<bool> {
        use zephium_public_fetch::{ReadRefusal::Status, StatusRefusal::Missing};
        let answer = self
            .0
            .read(ReadRequest {
                url: Url::parse(&url).ok()?,
                expect: Expect::Html,
                max_bytes: 4 * 1024,
                deadline: Instant::now() + Duration::from_secs(12),
            })
            .await;
        match answer {
            Ok(_) => Some(true),
            Err(Status(Missing)) => Some(false),
            Err(_) => None,
        }
    }
}

#[derive(Clone)]
pub struct Icons {
    store: Arc<SqliteStore>,
    profile: ProfileId,
    pub(crate) reader: PublicReader,
    pub(super) routes: RouteSource,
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
        let icon = Url::parse(url).ok()?.join("/favicon.ico").ok()?;
        self.ask(url, icon).await
    }
    /// The first of these addresses that answers with a picture.
    pub async fn first_of(&self, url: &str, icons: &[String]) -> Option<Vec<u8>> {
        for icon in icons.iter().filter_map(|icon| Url::parse(icon).ok()) {
            if let Some(rgba) = self.ask(url, icon).await {
                return Some(rgba);
            }
        }
        None
    }
    async fn ask(&self, url: &str, icon: Url) -> Option<Vec<u8>> {
        self.routes.settled().await;
        let body = self
            .reader
            .read(ReadRequest {
                url: icon,
                expect: Expect::Raster,
                max_bytes: 256 * 1024,
                deadline: Instant::now() + Duration::from_secs(5),
            })
            .await
            .ok()?;
        if body.truncated {
            return None;
        }
        self.decode(url, body.bytes).await
    }
}

#[tokio::test]
async fn a_permission_request_moves_twice_without_extending_its_life_or_reusing_authority() {
    let (dir, _temp) = ProfileDirectory::throwaway().unwrap();
    let profile = Profile::prepare(dir).await.unwrap();
    let card = CardId::generate();
    let item = ItemId::generate();
    let mut page = Resident::new(item, false, Weak::new(), profile.settings.feed());
    let request = PagePermissionRequest {
        id: PagePermissionRequestId::new(42).unwrap(),
        origin: PageOrigin::from_url(&Url::parse("https://example.org").unwrap()).unwrap(),
        kind: PagePermissionRequestKind::CameraAndMicrophone,
        blocked_by_system: false,
    };
    let issued = Instant::now() - Duration::from_secs(60);
    let revision = PagePermissionCatalogRevision::new(3);
    page.permission_revision = revision;
    page.visible = true;
    page.prompt = Some((Ticket(7), issued, Question::Permission(request.clone())));
    let (mut a, mut b) = (HashMap::from([(card, page)]), HashMap::new());
    let (mut left, mut right) = (7, 11);
    for hop in 0..2 {
        let (from, to, serial) = if hop == 0 {
            (&mut a, &mut b, &mut right)
        } else {
            (&mut b, &mut a, &mut left)
        };
        let before = *serial;
        assert_eq!(Resident::transfer(from, to, card, serial), Some(item));
        assert!(from.is_empty());
        let p = to.get_mut(&card).unwrap();
        assert!(!p.visible && p.permission_revision == revision);
        let Some((ticket, time, Question::Permission(q))) = &p.prompt else {
            panic!()
        };
        assert!(ticket.id() > before);
        assert_eq!((*time, q), (issued, &request));
        p.visible = true;
    }
    assert!(profile.close().await);
}

impl CardPages {
    pub fn active_for_extensions(&self) -> bool {
        self.active && !self.private
    }
    pub(crate) fn sees_extensions(&self) -> bool {
        !self.private
    }
    /// Whether the page is an extension's own.
    pub(crate) fn own(&self, card: CardId) -> bool {
        self.live.get(&card).is_some_and(|p| p.own)
    }
    pub(crate) fn in_front(&self) -> bool {
        self.active
    }
    /// The page's identity while it is asleep. It keeps it when it wakes, so
    /// an extension's tab stays the same tab.
    pub(crate) fn rest(&mut self, card: CardId) -> ItemId {
        self.resting(card)
            .unwrap_or_else(|| *self.named.entry(card).or_insert_with(ItemId::generate))
    }
    pub(crate) fn resting(&self, card: CardId) -> Option<ItemId> {
        self.discarded
            .get(&card)
            .map(|(_, id)| *id)
            .or_else(|| self.named.get(&card).copied())
    }
    pub(crate) fn resting_card(&self, item: ItemId) -> Option<CardId> {
        self.discarded
            .iter()
            .find(|(_, (_, id))| *id == item)
            .map(|(card, _)| *card)
            .or_else(|| {
                let mut named = self.named.iter();
                named.find(|(_, id)| **id == item).map(|(card, _)| *card)
            })
    }
}
