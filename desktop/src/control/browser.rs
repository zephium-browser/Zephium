use std::{
    collections::{BTreeSet, VecDeque},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex as SyncMutex,
    },
    time::{Duration, Instant},
};

use serde::Serialize;
use serde_json::Value;
use tokio::sync::{watch, Mutex};
use zephium_agentic::{
    ContextCookieOrigin, ContextNavigationTarget, SemanticStandaloneWaitBackoff,
    WorkBrowserDocumentPolicy, WorkBrowserObservationCapability, WorkBrowserSession, WorkId,
};
use zephium_control::{
    catalog::{browser::*, types::Id, Action},
    ports::{Access, Caller, Execution, Target},
    wire::Error,
    Scope,
};
use zephium_core::ids::{ItemId, ProfileId};
use zephium_engine::{page_reader, WebviewEngine};
use zephium_ipc::control::{ControlBrowserSessionV1, ControlBrowserSpaceV1, ControlBrowserTabV1};

use super::{
    browser_action::{primary_reference, recipe, recovery},
    browser_native::{ActionFailure, NativeBrowser, NativeFailure, Page},
    browser_projection::{condition_matches, project_read, Observation},
    browser_screenshot,
};

const LEASE_DURATION: Duration = Duration::from_secs(300);
const CAPTURE_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_TABS: usize = 3;
const MAX_RECENT_ACTIONS: usize = 16;

pub(super) struct Browser {
    profile: watch::Sender<(Option<ProfileId>, u64)>,
    lease: Mutex<Option<Lease>>,
    status: SyncMutex<Option<PublishedLease>>,
    changed: Box<dyn Fn(ProfileId) + Send + Sync>,
}
impl Browser {
    pub fn new(changed: impl Fn(ProfileId) + Send + Sync + 'static) -> Self {
        Self {
            profile: watch::channel((None, 0)).0,
            lease: Mutex::new(None),
            status: SyncMutex::new(None),
            changed: Box::new(changed),
        }
    }
}

struct PublishedLease {
    profile: ProfileId,
    generation: u64,
    owner: String,
    deadline: Instant,
    view: ControlBrowserSessionV1,
    stop: watch::Sender<bool>,
    paused: Arc<AtomicBool>,
    store: WorkBrowserSession,
    personal: Vec<PersonalTab>,
}

struct Lease {
    id: Id,
    owner: Caller,
    work: WorkId,
    store: WorkBrowserSession,
    deadline: Instant,
    local_edits: bool,
    signed_in: Option<SignedIn>,
    generation: u64,
    stop: watch::Sender<bool>,
    paused: Arc<AtomicBool>,
    native: Option<NativeBrowser>,
    active: Option<String>,
    tabs: Vec<Tab>,
}

struct Tab {
    id: Id,
    personal: Option<PersonalTab>,
    page: Option<Page>,
    document: Option<Id>,
    observation: Option<Observation>,
    actions: VecDeque<Id>,
}

#[derive(Clone)]
pub(super) struct PersonalTab {
    item: ItemId,
    epoch: u64,
    host: String,
    taken_over: Arc<AtomicBool>,
    document_changed: Arc<AtomicBool>,
}

impl PersonalTab {
    pub fn epoch(&self) -> u64 {
        self.epoch
    }

    pub fn check(&self) -> Result<(), Error> {
        if self.taken_over.load(Ordering::Acquire) {
            return Err(Error::TakenOver);
        }
        if self.document_changed.load(Ordering::Acquire)
            || page_reader::committed_epoch(self.item) != Some(self.epoch)
        {
            return Err(Error::Conflict);
        }
        Ok(())
    }
}

struct SignedIn {
    name: String,
    origin: ContextCookieOrigin,
}

impl Browser {
    pub fn view(&self, profile: ProfileId) -> Option<ControlBrowserSessionV1> {
        let slot = self.status.lock().ok()?;
        let current = slot
            .as_ref()
            .filter(|status| status.profile == profile && Instant::now() < status.deadline)?;
        let mut view = current.view.clone();
        view.stopping = *current.stop.borrow();
        view.paused = current.paused.load(Ordering::Acquire);
        view.tabs.retain(|tab| {
            !tab.personal
                || (!view.stopping
                    && !view.paused
                    && current
                        .personal
                        .iter()
                        .any(|grant| grant.item.to_string() == tab.id && grant.check().is_ok()))
        });
        Some(view)
    }

    pub fn observe_tab(&self, item: ItemId) {
        let Ok(slot) = self.status.lock() else { return };
        let Some(lease) = slot.as_ref() else { return };
        let Some(grant) = lease.personal.iter().find(|grant| grant.item == item) else {
            return;
        };
        if page_reader::committed_epoch(item) == Some(grant.epoch)
            || grant.document_changed.swap(true, Ordering::AcqRel)
        {
            return;
        }
        let profile = lease.profile;
        drop(slot);
        (self.changed)(profile);
    }

    pub fn take_over(&self, profile: ProfileId, session: &str, item: ItemId) -> Result<(), Error> {
        let slot = self.status.lock().map_err(|_| Error::Unavailable)?;
        let current = slot
            .as_ref()
            .filter(|lease| lease.profile == profile && lease.view.id == session)
            .ok_or(Error::NotFound)?;
        let grant = current
            .personal
            .iter()
            .find(|grant| grant.item == item)
            .ok_or(Error::NotFound)?;
        grant.taken_over.store(true, Ordering::Release);
        current.paused.store(true, Ordering::Release);
        drop(slot);
        if let Ok(mut slot) = self.lease.try_lock() {
            if let Some(lease) = slot.as_mut().filter(|lease| lease.id.as_str() == session) {
                lease.clear_references();
            }
        }
        (self.changed)(profile);
        Ok(())
    }

    pub fn personal_access(&self, caller: &Caller, item: ItemId) -> Result<PersonalTab, Error> {
        let (profile, generation) = self.current_profile(caller)?;
        let slot = self.status.lock().map_err(|_| Error::Unavailable)?;
        let lease = slot
            .as_ref()
            .filter(|lease| {
                lease.profile == profile
                    && lease.generation == generation
                    && lease.owner == caller.client
                    && Instant::now() < lease.deadline
                    && !*lease.stop.borrow()
            })
            .ok_or(Error::Scope)?;
        let grant = lease
            .personal
            .iter()
            .find(|grant| grant.item == item)
            .ok_or(Error::Scope)?;
        grant.check()?;
        if lease.paused.load(Ordering::Acquire) {
            return Err(Error::TakenOver);
        }
        Ok(grant.clone())
    }

    pub fn stop(&self, profile: ProfileId, id: &str) -> Result<(), Error> {
        let slot = self.status.lock().map_err(|_| Error::Unavailable)?;
        let current = slot
            .as_ref()
            .filter(|lease| lease.profile == profile && lease.view.id == id)
            .ok_or(Error::NotFound)?;
        current.stop.send_replace(true);
        let store = current.store.clone();
        drop(slot);
        store.close();
        (self.changed)(profile);
        Ok(())
    }

    fn publish(&self, profile: ProfileId, lease: Option<&Lease>) {
        let next = lease.map(|lease| PublishedLease {
            profile,
            generation: lease.generation,
            owner: lease.owner.client.clone(),
            deadline: lease.deadline,
            view: lease.view(),
            stop: lease.stop.clone(),
            paused: lease.paused.clone(),
            store: lease.store.clone(),
            personal: lease
                .tabs
                .iter()
                .filter_map(|tab| tab.personal.clone())
                .collect(),
        });
        if let Ok(mut status) = self.status.lock() {
            if status.as_ref().map(|value| &value.view) == next.as_ref().map(|value| &value.view) {
                return;
            }
            *status = next;
        }
        (self.changed)(profile);
    }

    pub fn select_profile(&self, profile: Option<ProfileId>) {
        self.profile.send_if_modified(|(previous, generation)| {
            if *previous == profile {
                return false;
            }
            *previous = profile;
            *generation = generation.wrapping_add(1);
            true
        });
    }

    fn current_profile(&self, caller: &Caller) -> Result<(ProfileId, u64), Error> {
        let profile = ProfileId::parse(&caller.profile.id).ok_or(Error::Invalid)?;
        let (selected, generation) = *self.profile.borrow();
        if selected != Some(profile) {
            return Err(Error::ProfileClosed);
        }
        Ok((profile, generation))
    }

    pub fn resolve(
        &self,
        caller: &Caller,
        action: &Action,
        scope: Target,
    ) -> Result<Target, Error> {
        let (profile, generation) = self.current_profile(caller)?;
        if let Action::BrowserTab(BrowserTab {
            session,
            request: TabRequest::Grant { .. },
        }) = action
        {
            let slot = self.status.lock().map_err(|_| Error::Unavailable)?;
            let current = slot
                .as_ref()
                .filter(|lease| {
                    lease.profile == profile
                        && lease.generation == generation
                        && lease.owner == caller.client
                        && Instant::now() < lease.deadline
                        && !*lease.stop.borrow()
                })
                .ok_or(Error::NotFound)?;
            session.resolve(std::iter::once(current.view.id.as_str()))?;
            if current.paused.load(Ordering::Acquire) {
                return Err(Error::TakenOver);
            }
        }
        resolve_scope(caller, action, scope)
    }

    pub async fn execute(
        self: Arc<Self>,
        app: tauri::AppHandle,
        engine: Arc<WebviewEngine>,
        execution: Execution,
        action: Action,
        target: Target,
    ) -> Result<Value, Error> {
        let mut slot = self.lease.try_lock().map_err(|_| Error::Busy)?;
        let (caller, current) = execution.commit(&action, &target, |caller| {
            if self.resolve(caller, &action, target.clone())? != target {
                return Err(Error::Conflict);
            }
            Ok((caller.clone(), self.current_profile(caller)?))
        })?;
        if slot
            .as_ref()
            .is_some_and(|lease| lease.generation != current.1 || *lease.stop.borrow())
        {
            return Err(Error::Conflict);
        }
        let paused_at_start = slot.as_ref().is_some_and(Lease::is_paused);
        let projects_page = matches!(
            &action,
            Action::BrowserNavigate(_)
                | Action::BrowserRead(_)
                | Action::BrowserSnapshot(_)
                | Action::BrowserWait(_)
                | Action::BrowserAct(_)
                | Action::BrowserScreenshot(_)
        );
        let result = match action {
            Action::BrowserSession(BrowserSession {
                request: SessionRequest::Start { local_edits, .. },
            }) => {
                if slot.is_some() {
                    return Err(Error::Busy);
                }
                let (profile, generation) = current;
                let mut lease = Lease::new(caller, profile, generation, local_edits);
                if let Some(origin) = target.document {
                    lease.signed_in = Some(SignedIn {
                        name: target.label.ok_or(Error::Conflict)?,
                        origin: ContextCookieOrigin::parse(&origin).map_err(|_| Error::Invalid)?,
                    });
                }
                let result = session_output(Some(&lease));
                tokio::spawn(self.clone().retire_when_due(
                    lease.id.clone(),
                    (Some(profile), generation),
                    lease.deadline,
                    execution.access(),
                    lease.stop.clone(),
                    lease.store.clone(),
                ));
                *slot = Some(lease);
                result
            }
            Action::BrowserSession(BrowserSession {
                request: SessionRequest::List,
            }) => session_output(slot.as_ref().filter(|l| l.belongs_to(&caller))),
            Action::BrowserSession(BrowserSession {
                request: SessionRequest::End { session },
            }) => {
                require_lease(&mut slot, &caller, &session)?;
                if let Some(lease) = slot.take() {
                    let settlement = lease.end().await;
                    self.publish(current.0, None);
                    settlement?;
                }
                session_output(None)
            }
            Action::BrowserTab(p) => {
                require_lease(&mut slot, &caller, &p.session)?
                    .tab_command(p.request, &target)
                    .await
            }
            Action::BrowserNavigate(p) => {
                let command = Action::BrowserNavigate(p.clone());
                let lease = require_lease(&mut slot, &caller, &p.session)?;
                let stop = lease.stop.clone();
                let paused = lease.paused.clone();
                lease
                    .navigate(&app, p, || {
                        execution.checkpoint(&command, &target, |caller| {
                            if paused.load(Ordering::Acquire) {
                                return Err(Error::TakenOver);
                            }
                            if self.current_profile(caller)? != current || *stop.borrow() {
                                return Err(Error::ProfileClosed);
                            }
                            Ok(())
                        })
                    })
                    .await
            }
            Action::BrowserSnapshot(p) => {
                require_lease(&mut slot, &caller, &p.session)?
                    .snapshot(p)
                    .await
            }
            Action::BrowserRead(p) => {
                require_lease(&mut slot, &caller, &p.session)?
                    .read(&engine, p)
                    .await
            }
            Action::BrowserWait(p) => require_lease(&mut slot, &caller, &p.session)?.wait(p).await,
            Action::BrowserAct(p) => {
                let command = Action::BrowserAct(p.clone());
                let lease = require_lease(&mut slot, &caller, &p.session)?;
                let stop = lease.stop.clone();
                let paused = lease.paused.clone();
                lease
                    .act(p, || {
                        execution.checkpoint(&command, &target, |caller| {
                            if paused.load(Ordering::Acquire) {
                                return Err(Error::TakenOver);
                            }
                            if self.current_profile(caller)? != current || *stop.borrow() {
                                return Err(Error::ProfileClosed);
                            }
                            Ok(())
                        })
                    })
                    .await
            }
            Action::BrowserScreenshot(p) => {
                require_lease(&mut slot, &caller, &p.session)?
                    .screenshot(p)
                    .await
            }
            Action::BrowserDownload(p) => {
                let lease = require_lease(&mut slot, &caller, &p.session)?;
                let tab = lease.tab(&p.tab)?;
                if lease.is_paused() || tab.personal.is_some() {
                    return value(BrowserDownloadResult {
                        action: blocked_tab(lease_reason(lease.is_paused()), tab.revision()),
                        file: None,
                    });
                }
                p.action.resolve(tab.actions.iter().map(Id::as_str))?;
                let action = verdict(
                    Verdict::NotDispatched,
                    VerdictReason::NoDownload,
                    tab.revision(),
                    None,
                    Vec::new(),
                    Some(Recovery::ChooseSupportedOperation),
                );
                value(BrowserDownloadResult { action, file: None })
            }
            _ => Err(Error::Invalid),
        };
        if let Some(lease) = slot.as_mut().filter(|lease| lease.is_paused()) {
            lease.clear_references();
        }
        self.publish(current.0, slot.as_ref());
        let live = execution.caller()?;
        if self.current_profile(&live)? != current {
            return Err(Error::ProfileClosed);
        }
        if !live.scopes.allows(Scope::PagesRead, None) {
            return Err(Error::Scope);
        }
        if slot
            .as_ref()
            .is_some_and(|lease| *lease.stop.borrow() || Instant::now() >= lease.deadline)
        {
            return Err(Error::Conflict);
        }
        if projects_page && !paused_at_start && slot.as_ref().is_some_and(Lease::is_paused) {
            return Err(Error::TakenOver);
        }
        result
    }

    async fn retire_when_due(
        self: Arc<Self>,
        id: Id,
        profile: (Option<ProfileId>, u64),
        deadline: Instant,
        mut access: Access,
        stop: watch::Sender<bool>,
        storage: WorkBrowserSession,
    ) {
        let mut selected = self.profile.subscribe();
        let mut stopped = stop.subscribe();
        tokio::select! {
            _ = tokio::time::sleep_until(deadline.into()) => {}
            _ = selected.wait_for(|current| *current != profile) => {}
            _ = stopped.wait_for(|stopped| *stopped) => {}
            _ = access.wait_for(|caller| caller.as_ref().is_none_or(|caller| {
                !caller.scopes.allows(Scope::PagesRead, None)
            })) => {}
        }
        let newly_stopped = !stop.send_replace(true);
        storage.close();
        if let Some(profile) = profile.0.filter(|_| newly_stopped) {
            (self.changed)(profile);
        }
        let mut slot = self.lease.lock().await;
        if slot
            .as_ref()
            .is_some_and(|lease| lease.id.as_str() == id.as_str())
        {
            if let Some(lease) = slot.take() {
                lease.stop.send_replace(true);
                let profile = ProfileId::parse(&lease.owner.profile.id);
                let _ = lease.end().await;
                if let Some(profile) = profile {
                    self.publish(profile, None);
                }
            }
        }
    }
}

impl Lease {
    fn new(owner: Caller, profile: ProfileId, generation: u64, local_edits: bool) -> Self {
        let work = WorkId::generate();
        let deadline = Instant::now() + LEASE_DURATION;
        Self {
            id: fresh_id(),
            owner,
            work,
            store: WorkBrowserSession::new(profile, work, deadline),
            deadline,
            local_edits,
            signed_in: None,
            generation,
            stop: watch::channel(false).0,
            paused: Arc::new(AtomicBool::new(false)),
            native: None,
            active: None,
            tabs: Vec::new(),
        }
    }

    fn view(&self) -> ControlBrowserSessionV1 {
        ControlBrowserSessionV1 {
            id: self.id.as_str().into(),
            client: self.owner.label.clone(),
            stopping: *self.stop.borrow(),
            paused: self.is_paused(),
            signed_in: self.signed_in.as_ref().map(|grant| ControlBrowserSpaceV1 {
                name: grant.name.clone(),
                origin: grant.origin.as_url().origin().ascii_serialization(),
            }),
            tabs: self
                .tabs
                .iter()
                .map(|tab| ControlBrowserTabV1 {
                    id: tab.id.as_str().into(),
                    personal: tab.personal.is_some(),
                    host: tab
                        .page
                        .as_ref()
                        .and_then(|page| page.target.as_url().host_str())
                        .map(str::to_owned)
                        .or_else(|| tab.personal.as_ref().map(|grant| grant.host.clone())),
                })
                .collect(),
        }
    }

    fn belongs_to(&self, caller: &Caller) -> bool {
        self.owner.client == caller.client
            && self.owner.profile.id == caller.profile.id
            && Instant::now() < self.deadline
    }

    fn is_paused(&self) -> bool {
        self.paused.load(Ordering::Acquire)
    }

    fn clear_references(&mut self) {
        for tab in &mut self.tabs {
            tab.observation = None;
            tab.actions.clear();
        }
    }

    fn tab_index(&self, id: &Id) -> Result<usize, Error> {
        let found = id.resolve(self.tabs.iter().map(|tab| tab.id.as_str()))?;
        self.tabs
            .iter()
            .position(|tab| tab.id.as_str() == found)
            .ok_or(Error::NotFound)
    }

    fn tab(&self, id: &Id) -> Result<&Tab, Error> {
        Ok(&self.tabs[self.tab_index(id)?])
    }

    async fn tab_command(&mut self, command: TabRequest, scope: &Target) -> Result<Value, Error> {
        if self.is_paused() && !matches!(command, TabRequest::List) {
            return Err(Error::TakenOver);
        }
        match command {
            TabRequest::New => {
                if self.tabs.len() >= MAX_TABS {
                    return Err(Error::Busy);
                }
                let id = fresh_id();
                self.active = Some(id.as_str().into());
                self.tabs.push(Tab {
                    id,
                    personal: None,
                    page: None,
                    document: None,
                    observation: None,
                    actions: VecDeque::new(),
                });
            }
            TabRequest::Grant { .. } => {
                if self.tabs.len() >= MAX_TABS {
                    return Err(Error::Busy);
                }
                let id = scope.resource.clone().ok_or(Error::Conflict)?;
                if self.tabs.iter().any(|tab| tab.id.as_str() == id) {
                    return Err(Error::Conflict);
                }
                let item = ItemId::parse(&id).ok_or(Error::Invalid)?;
                let document = scope.document.as_deref().ok_or(Error::Conflict)?;
                let url = ContextNavigationTarget::parse(document).map_err(|_| Error::Invalid)?;
                let grant = PersonalTab {
                    item,
                    epoch: scope.document_epoch.ok_or(Error::Conflict)?,
                    host: url.as_url().host_str().ok_or(Error::Invalid)?.into(),
                    taken_over: Arc::new(AtomicBool::new(false)),
                    document_changed: Arc::new(AtomicBool::new(false)),
                };
                grant.check()?;
                self.tabs.push(Tab {
                    id: Id::try_from(id).map_err(|_| Error::Invalid)?,
                    personal: Some(grant),
                    page: None,
                    document: Some(fresh_id()),
                    observation: None,
                    actions: VecDeque::new(),
                });
            }
            TabRequest::List => {}
            TabRequest::Focus { tab } => {
                let tab = self.tab(&tab)?;
                if let Some(grant) = &tab.personal {
                    grant.check()?;
                }
                self.active = Some(tab.id.as_str().into());
            }
            TabRequest::Close { tab } => {
                let index = self.tab_index(&tab)?;
                let tab = &mut self.tabs[index];
                if let (Some(native), Some(page)) = (&self.native, tab.page.as_ref()) {
                    tab.observation = None;
                    native.close(page).await?;
                }
                let tab = self.tabs.remove(index);
                if self.active.as_deref() == Some(tab.id.as_str()) {
                    self.active = self.tabs.last().map(|row| row.id.as_str().to_owned());
                }
            }
        }
        value(BrowserTabResult {
            tabs: self
                .tabs
                .iter()
                .filter(|tab| {
                    tab.personal
                        .as_ref()
                        .is_none_or(|grant| grant.check().is_ok())
                })
                .map(|tab| BrowserTabRow {
                    id: tab.id.clone(),
                    active: self.active.as_deref() == Some(tab.id.as_str()),
                    document: tab.document.clone(),
                })
                .collect(),
        })
    }

    async fn navigate(
        &mut self,
        app: &tauri::AppHandle,
        params: BrowserNavigate,
        check: impl Fn() -> Result<(), Error>,
    ) -> Result<Value, Error> {
        use tauri::Manager;
        let index = self.tab_index(&params.tab)?;
        let paused = self.is_paused();
        let tab = &mut self.tabs[index];
        let before = tab.revision();
        if paused || tab.personal.is_some() {
            return value(BrowserNavigationResult {
                action: blocked_tab(lease_reason(paused), before),
                url: None,
                document: None,
                status: None,
            });
        }
        let target =
            ContextNavigationTarget::parse(params.url.as_str()).map_err(|_| Error::Invalid)?;
        let allowed_by_grant = self
            .signed_in
            .as_ref()
            .is_none_or(|grant| grant.origin.as_url().origin() == target.as_url().origin());
        if !zephium_public_fetch::guard::public_target(target.as_url())
            || !target.is_public_disclosure_safe()
            || !allowed_by_grant
        {
            let action = verdict(
                Verdict::Blocked,
                VerdictReason::BlockedOrigin,
                before,
                None,
                Vec::new(),
                Some(Recovery::CheckDestination),
            );
            audit(&action, target.as_url().origin().ascii_serialization());
            return value(BrowserNavigationResult {
                action,
                url: None,
                document: tab.document.clone(),
                status: None,
            });
        }
        check()?;
        if self.native.is_none() {
            let state = app
                .try_state::<crate::work_product::WorkProductState>()
                .ok_or(Error::Unavailable)?;
            let factory = state.providers.browser.native_factory();
            let profile = ProfileId::parse(&self.owner.profile.id).ok_or(Error::Invalid)?;
            self.native = Some(NativeBrowser::new(factory, profile, self.work)?);
        }
        let native = self.native.as_ref().ok_or(Error::Unavailable)?;
        if let Some(page) = tab.page.as_ref() {
            tab.observation = None;
            native.close(page).await?;
            tab.page = None;
            tab.document = None;
            tab.actions.clear();
        }
        check()?;
        let origin = target.as_url().origin().ascii_serialization();
        let page = match native
            .open(target, &self.store, self.deadline, self.signed_in.is_some())
            .await
        {
            Ok(page) => page,
            Err(failure) => {
                let status = match failure {
                    NativeFailure::Unsettled => Verdict::EffectUnconfirmed,
                    NativeFailure::BlockedOrigin => Verdict::Blocked,
                    NativeFailure::Refused(_) => Verdict::NotDispatched,
                };
                let action = verdict(
                    status,
                    failure.reason(),
                    before,
                    None,
                    Vec::new(),
                    Some(Recovery::InspectBeforeRetrying),
                );
                audit(&action, origin);
                return value(BrowserNavigationResult {
                    action,
                    url: None,
                    document: None,
                    status: None,
                });
            }
        };
        let document = fresh_id();
        let url = page
            .target
            .is_public_disclosure_safe()
            .then(|| page.target.as_url().as_str().to_owned());
        let status = native.response_status(&page, self.deadline).await;
        tab.page = Some(page);
        tab.document = Some(document.clone());
        let action = verdict(
            Verdict::Verified,
            VerdictReason::Committed,
            before,
            None,
            vec![BrowserEvidence::DocumentCommitted],
            None,
        );
        tab.record(&action);
        value(BrowserNavigationResult {
            action,
            url,
            document: Some(document),
            status,
        })
    }

    async fn snapshot(&mut self, params: BrowserSnapshot) -> Result<Value, Error> {
        if self.is_paused() {
            return Err(Error::TakenOver);
        }
        let index = self.tab_index(&params.tab)?;
        let tab = &mut self.tabs[index];
        if let Some(grant) = &tab.personal {
            grant.check()?;
            return Err(Error::Unavailable);
        }
        let native = self.native.as_ref().ok_or(Error::NotFound)?;
        let observation = observe(
            native,
            tab,
            params.scope.as_ref(),
            false,
            self.local_edits,
            Instant::now() + CAPTURE_TIMEOUT,
        )
        .await?;
        let basis = params.since.as_ref().and_then(|since| {
            tab.observation
                .as_ref()
                .filter(|old| exact_id(since, &old.id))
        });
        let result = observation.snapshot(basis);
        tab.observation = Some(observation);
        value(result)
    }

    async fn read(&mut self, engine: &WebviewEngine, params: BrowserRead) -> Result<Value, Error> {
        if self.is_paused() {
            return Err(Error::TakenOver);
        }
        let index = self.tab_index(&params.tab)?;
        let tab = &mut self.tabs[index];
        if let Some(grant) = &tab.personal {
            grant.check()?;
            if params.scope.is_some() {
                return Err(Error::Invalid);
            }
            let document = tab.document.clone().ok_or(Error::NotFound)?;
            let read = read_personal(engine, grant.item, grant.epoch).await?;
            grant.check()?;
            let (text, truncated) = project_personal_text(&read, 12_000);
            return value(BrowserReadResult {
                document,
                text,
                links: Vec::new(),
                tables: Vec::new(),
                truncated,
                untrusted: zephium_control::catalog::types::True,
            });
        }
        let native = self.native.as_ref().ok_or(Error::NotFound)?;
        let observation = observe(
            native,
            tab,
            params.scope.as_ref(),
            true,
            self.local_edits,
            Instant::now() + CAPTURE_TIMEOUT,
        )
        .await?;
        let result = project_read(
            &observation.tree,
            tab.document.clone().ok_or(Error::NotFound)?,
        )?;
        tab.observation = None;
        value(result)
    }

    async fn wait(&mut self, params: BrowserWait) -> Result<Value, Error> {
        if self.is_paused() {
            return Err(Error::TakenOver);
        }
        let index = self.tab_index(&params.tab)?;
        let tab = &mut self.tabs[index];
        if let Some(grant) = &tab.personal {
            grant.check()?;
            return Err(Error::Unavailable);
        }
        let native = self.native.as_ref().ok_or(Error::NotFound)?;
        let reference = match &params.condition {
            BrowserCondition::RefState { target, .. } => {
                let (prior, id) = tab.scope(target)?;
                Some((&prior.tree, id))
            }
            _ => None,
        };
        let deadline = (Instant::now() + Duration::from_millis(u64::from(params.timeout_ms.0)))
            .min(self.deadline);
        let mut last = None;
        let mut backoff = SemanticStandaloneWaitBackoff::new();
        let status = loop {
            let result = observe(native, tab, None, false, self.local_edits, deadline).await;
            match result {
                Ok(observed) => {
                    let page = tab.page.as_ref().ok_or(Error::NotFound)?;
                    let matched = condition_matches(
                        &params.condition,
                        page.target.as_url().as_str(),
                        &observed.tree,
                        reference,
                    );
                    last = Some(observed);
                    if matched {
                        break WaitStatus::Satisfied;
                    }
                }
                Err(Error::Busy) => {}
                Err(_) if Instant::now() >= deadline => break WaitStatus::TimedOut,
                Err(error) => return Err(error),
            }
            let delay = Duration::from_millis(u64::from(backoff.next_delay_millis()));
            let wake = (Instant::now() + delay).min(deadline);
            tokio::time::sleep_until(wake.into()).await;
            if Instant::now() >= deadline {
                break WaitStatus::TimedOut;
            }
        };
        let output = last.as_ref().map(|observation| observation.snapshot(None));
        tab.observation = last;
        value(BrowserWaitResult {
            status,
            observation: output,
        })
    }

    async fn screenshot(&mut self, params: BrowserScreenshot) -> Result<Value, Error> {
        let index = self.tab_index(&params.tab)?;
        let paused = self.is_paused();
        let tab = &mut self.tabs[index];
        if paused || self.signed_in.is_some() || tab.personal.is_some() {
            return value(BrowserScreenshotResult {
                action: blocked_tab(
                    if paused {
                        VerdictReason::Takeover
                    } else {
                        VerdictReason::ScreenshotProtected
                    },
                    tab.revision(),
                ),
                png_base64: None,
                observation: None,
            });
        }
        let native = self.native.as_ref().ok_or(Error::NotFound)?;
        let before = tab.revision();
        let deadline = Instant::now() + CAPTURE_TIMEOUT;
        let observation = observe(native, tab, None, false, self.local_edits, deadline).await?;
        let page = tab.page.as_ref().ok_or(Error::NotFound)?;
        let projection = observation.snapshot(None);
        let result = native.screenshot(page, &observation.tree).await;
        let (image, source) = match result {
            Ok(result) => result,
            Err(ActionFailure(status, reason)) => {
                let action = verdict(
                    status,
                    reason,
                    before,
                    Some(observation.id.clone()),
                    Vec::new(),
                    Some(recovery(status, reason)),
                );
                audit(&action, page.target.as_url().origin().ascii_serialization());
                tab.observation = Some(observation);
                return value(BrowserScreenshotResult {
                    action,
                    png_base64: None,
                    observation: Some(projection),
                });
            }
        };
        let marks = if params.marks {
            browser_screenshot::marks(&observation, &projection)
        } else {
            Vec::new()
        };
        if !source.while_current(&mut || {}) {
            return Err(Error::Conflict);
        }
        let png = tokio::task::spawn_blocking(move || browser_screenshot::encode(image, &marks))
            .await
            .map_err(|_| Error::Unavailable)??;
        if !source.while_current(&mut || {}) {
            return Err(Error::Conflict);
        }
        let action = verdict(
            Verdict::Verified,
            VerdictReason::VerifiedEffect,
            before,
            Some(observation.id.clone()),
            vec![BrowserEvidence::RedactedViewport],
            None,
        );
        audit(&action, page.target.as_url().origin().ascii_serialization());
        tab.observation = Some(observation);
        value(BrowserScreenshotResult {
            action,
            png_base64: Some(png),
            observation: Some(projection),
        })
    }

    async fn act(
        &mut self,
        params: BrowserAct,
        check: impl Fn() -> Result<(), Error>,
    ) -> Result<Value, Error> {
        let index = self.tab_index(&params.tab)?;
        let paused = self.is_paused();
        let tab = &mut self.tabs[index];
        let before = tab.revision();
        let mut actions = Vec::with_capacity(params.actions.len());
        if paused || self.signed_in.is_some() || tab.personal.is_some() {
            let reason = lease_reason(paused);
            return value(BrowserActResult {
                actions: params
                    .actions
                    .iter()
                    .map(|_| blocked_tab(reason, before.clone()))
                    .collect(),
                observation: None,
            });
        }
        if tab
            .observation
            .as_ref()
            .is_none_or(|o| !exact_id(&params.revision, &o.id))
        {
            for index in 0..params.actions.len() {
                let reason = if index == 0 {
                    VerdictReason::StaleReference
                } else {
                    VerdictReason::BatchStopped
                };
                let result = verdict(
                    Verdict::NotDispatched,
                    reason,
                    before.clone(),
                    None,
                    Vec::new(),
                    Some(Recovery::Snapshot),
                );
                tab.record(&result);
                actions.push(result);
            }
            return value(BrowserActResult {
                actions,
                observation: None,
            });
        }
        let baseline = tab.observation.take().ok_or(Error::Conflict)?;
        let page = tab.page.as_ref().ok_or(Error::NotFound)?;
        let native = self.native.as_ref().ok_or(Error::NotFound)?;
        let document = tab.document.clone().ok_or(Error::NotFound)?;
        let run = ActionRun {
            native,
            page,
            baseline: &baseline,
            document: &document,
            local_edits: self.local_edits,
        };
        let mut latest = None;
        let mut touched = BTreeSet::new();
        let mut stopped = false;
        for action in params.actions {
            let previous = latest.as_ref().unwrap_or(&baseline);
            let before = Some(previous.id.clone());
            if !independent(&action, &mut touched, stopped) {
                actions.push(verdict(
                    Verdict::NotDispatched,
                    VerdictReason::BatchStopped,
                    before,
                    None,
                    Vec::new(),
                    Some(Recovery::Snapshot),
                ));
                stopped = true;
                continue;
            }
            let step = run.step(previous, &action, &check).await;
            match step {
                Ok((observed, expectation_met)) => {
                    let mut evidence = vec![BrowserEvidence::EffectObserved];
                    if action.expect.is_some() && expectation_met {
                        evidence.push(BrowserEvidence::ExpectationSatisfied);
                    }
                    let (status, reason, recovery) = if expectation_met {
                        (Verdict::Verified, VerdictReason::VerifiedEffect, None)
                    } else {
                        stopped = true;
                        (
                            Verdict::EffectUnconfirmed,
                            VerdictReason::ExpectationNotMet,
                            Some(Recovery::InspectBeforeRetrying),
                        )
                    };
                    actions.push(verdict(
                        status,
                        reason,
                        before,
                        Some(observed.id.clone()),
                        evidence,
                        recovery,
                    ));
                    latest = Some(observed);
                }
                Err(ActionFailure(status, reason)) => {
                    stopped = true;
                    actions.push(verdict(
                        status,
                        reason,
                        before,
                        None,
                        Vec::new(),
                        Some(recovery(status, reason)),
                    ));
                    latest = None;
                }
            }
        }
        for action in &actions {
            tab.record(action);
        }
        let observation = latest
            .as_ref()
            .map(|current| current.snapshot(Some(&baseline)));
        tab.observation = latest;
        value(BrowserActResult {
            actions,
            observation,
        })
    }

    async fn end(self) -> Result<(), Error> {
        self.stop.send_replace(true);
        self.store.close();
        let mut result = Ok(());
        if let Some(native) = self.native {
            for tab in self.tabs {
                if let Some(page) = tab.page {
                    if native.close(&page).await.is_err() {
                        result = Err(Error::Unavailable);
                    }
                }
            }
            native.retire().await?;
        }
        result
    }
}

impl Tab {
    fn record(&mut self, action: &BrowserVerdict) {
        if let Some(page) = &self.page {
            audit(action, page.target.as_url().origin().ascii_serialization());
        }
        if !matches!(
            action.verdict,
            Verdict::Verified | Verdict::EffectUnconfirmed
        ) {
            return;
        }
        if self.actions.len() == MAX_RECENT_ACTIONS {
            self.actions.pop_front();
        }
        self.actions.push_back(action.id.clone());
    }

    fn revision(&self) -> Option<Id> {
        self.observation
            .as_ref()
            .map(|observation| observation.id.clone())
    }

    fn scope(
        &self,
        target: &BrowserRef,
    ) -> Result<(&Observation, zephium_agentic::SemanticReferenceId), Error> {
        let observation = self
            .observation
            .as_ref()
            .filter(|o| exact_id(&target.revision, &o.id))
            .ok_or(Error::Conflict)?;
        Ok((observation, observation.reference(&target.reference)?))
    }
}

fn audit(action: &BrowserVerdict, origin: String) {
    crate::write_diagnostic(format_args!(
        "control browser action={} origin={} decision={:?} reason={:?}",
        action.id.as_str(),
        origin,
        action.verdict,
        action.reason,
    ));
}

async fn observe(
    native: &NativeBrowser,
    tab: &Tab,
    scope: Option<&BrowserRef>,
    whole_page: bool,
    edits: bool,
    deadline: Instant,
) -> Result<Observation, Error> {
    let page = tab.page.as_ref().ok_or(Error::NotFound)?;
    let document = tab.document.clone().ok_or(Error::NotFound)?;
    let expansion = scope
        .map(|target| tab.scope(target))
        .transpose()?
        .map(|(observation, reference)| (&observation.tree, reference));
    let limited = WorkBrowserObservationCapability::RESTRICTED;
    let capability = if whole_page {
        limited.for_whole_page_read()
    } else {
        limited
    };
    let mut observation = native
        .observe(page, capability, expansion, deadline)
        .await?;
    if let Some(previous) = &tab.observation {
        observation.retain_reference_ids(&previous.tree);
    }
    Observation::new(fresh_id(), document, observation, edits)
}

fn independent(action: &PageAction, touched: &mut BTreeSet<String>, stopped: bool) -> bool {
    if stopped {
        return false;
    }
    let mut references = vec![primary_reference(&action.input).map_or("document", |r| r.as_str())];
    if let PageInput::Select { option, .. } = &action.input {
        references.push(option.as_str());
    }
    references
        .into_iter()
        .all(|reference| touched.insert(reference.to_owned()))
}

struct ActionRun<'a> {
    native: &'a NativeBrowser,
    page: &'a Page,
    baseline: &'a Observation,
    document: &'a Id,
    local_edits: bool,
}

impl ActionRun<'_> {
    async fn step(
        &self,
        previous: &Observation,
        action: &PageAction,
        check: impl FnOnce() -> Result<(), Error>,
    ) -> Result<(Observation, bool), ActionFailure> {
        let expectation_node = match &action.expect {
            Some(BrowserCondition::RefState { target, .. }) => {
                if !exact_id(&target.revision, &self.baseline.id) {
                    return Err(ActionFailure(
                        Verdict::NotDispatched,
                        VerdictReason::StaleReference,
                    ));
                }
                let id = self.baseline.reference(&target.reference).map_err(|_| {
                    ActionFailure(Verdict::NotDispatched, VerdictReason::StaleReference)
                })?;
                Some((&self.baseline.tree, id))
            }
            _ => None,
        };
        let (proposal, effect) = recipe(
            &action.input,
            self.baseline,
            &previous.tree,
            self.local_edits,
        )?;
        let deadline =
            Instant::now() + Duration::from_millis(u64::from(proposal.settle_budget().millis()));
        let mut tree = self
            .native
            .act(self.page, &previous.tree, proposal, effect, check)
            .await?;
        let mut matched = true;
        if let Some(condition) = &action.expect {
            let mut backoff = SemanticStandaloneWaitBackoff::new();
            loop {
                matched = condition_matches(
                    condition,
                    self.page.target.as_url().as_str(),
                    &tree,
                    expectation_node,
                );
                if matched || Instant::now() >= deadline {
                    break;
                }
                let delay = Duration::from_millis(u64::from(backoff.next_delay_millis()));
                tokio::time::sleep_until((Instant::now() + delay).min(deadline).into()).await;
                match self
                    .native
                    .observe(
                        self.page,
                        WorkBrowserObservationCapability::RESTRICTED,
                        None,
                        deadline,
                    )
                    .await
                {
                    Ok(current) => tree = current,
                    Err(Error::Busy) if Instant::now() < deadline => {}
                    Err(_) => break,
                }
            }
        }
        tree.retain_reference_ids(&previous.tree);
        let after = Observation::new(fresh_id(), self.document.clone(), tree, self.local_edits)
            .map_err(|_| {
                ActionFailure(Verdict::EffectUnconfirmed, VerdictReason::NativeUnsettled)
            })?;
        Ok((after, matched))
    }
}

fn require_lease<'a>(
    slot: &'a mut Option<Lease>,
    caller: &Caller,
    id: &Id,
) -> Result<&'a mut Lease, Error> {
    let lease = slot
        .as_mut()
        .filter(|l| l.belongs_to(caller))
        .ok_or(Error::NotFound)?;
    id.resolve(std::iter::once(lease.id.as_str()))?;
    if *lease.stop.borrow() || !lease.store.is_current() {
        return Err(Error::Conflict);
    }
    Ok(lease)
}

fn exact_id(given: &Id, current: &Id) -> bool {
    given.as_str().eq_ignore_ascii_case(current.as_str())
}

fn resolve_scope(caller: &Caller, action: &Action, mut scope: Target) -> Result<Target, Error> {
    if matches!(
        action,
        Action::BrowserTab(BrowserTab {
            request: TabRequest::Grant { .. },
            ..
        })
    ) {
        if caller.kind == zephium_control::ports::ClientKind::Session {
            return Err(Error::Scope);
        }
        let id = scope
            .resource
            .as_deref()
            .and_then(ItemId::parse)
            .ok_or(Error::NotFound)?;
        let url = scope.document.as_deref().ok_or(Error::NotFound)?;
        let target = ContextNavigationTarget::parse(url).map_err(|_| Error::Invalid)?;
        let epoch = page_reader::committed_epoch(id).ok_or(Error::Unavailable)?;
        if !target.is_public_disclosure_safe()
            || !page_reader::readable(id)
            || !page_reader::matches_document(id, epoch, url)
        {
            return Err(Error::Unavailable);
        }
        scope.document_epoch = Some(epoch);
        return Ok(scope);
    }
    let Action::BrowserSession(BrowserSession {
        request:
            SessionRequest::Start {
                space: Some(space),
                origin: Some(origin),
                local_edits: false,
            },
    }) = action
    else {
        return Ok(Target::default());
    };
    if caller.kind == zephium_control::ports::ClientKind::Session {
        return Err(Error::Scope);
    }
    space.resolve(scope.space.as_deref())?;
    let target = ContextNavigationTarget::parse(origin.as_str()).map_err(|_| Error::Invalid)?;
    let url = target.as_url();
    if !WorkBrowserDocumentPolicy::PublicOriginPage.admits_request(&target)
        || !zephium_public_fetch::guard::public_target(url)
        || url.path() != "/"
        || url.query().is_some()
    {
        return Err(Error::Invalid);
    }
    scope.document = Some(url.origin().ascii_serialization());
    Ok(scope)
}

pub(super) async fn read_personal(
    engine: &WebviewEngine,
    item: ItemId,
    epoch: u64,
) -> Result<page_reader::PageReadout, Error> {
    let (send, receive) = tokio::sync::oneshot::channel();
    engine.page_read(item, epoch, move |result| {
        let _ = send.send(result);
    });
    let read = tokio::time::timeout(CAPTURE_TIMEOUT, receive)
        .await
        .map_err(|_| Error::Unavailable)?
        .map_err(|_| Error::Unavailable)?
        .map_err(|_| Error::Unavailable)?;
    if read.epoch != epoch || page_reader::committed_epoch(item) != Some(epoch) {
        return Err(Error::Conflict);
    }
    Ok(read)
}

pub(super) fn project_personal_text(
    read: &page_reader::PageReadout,
    max_chars: usize,
) -> (String, bool) {
    let mut chars = read
        .passages
        .iter()
        .filter(|passage| {
            !matches!(passage.role, page_reader::PageRole::Field(_))
                && !zephium_agentic::contains_recognized_secret(&passage.text)
        })
        .flat_map(|passage| passage.text.chars().chain(std::iter::once('\n')));
    let text = chars.by_ref().take(max_chars).collect();
    (text, chars.next().is_some())
}

fn blocked_tab(reason: VerdictReason, before: Option<Id>) -> BrowserVerdict {
    verdict(Verdict::Blocked, reason, before, None, Vec::new(), None)
}

fn lease_reason(paused: bool) -> VerdictReason {
    if paused {
        VerdictReason::Takeover
    } else {
        VerdictReason::ReadOnlyLease
    }
}

fn session_output(lease: Option<&Lease>) -> Result<Value, Error> {
    value(BrowserSessionResult {
        sessions: lease
            .into_iter()
            .map(|lease| BrowserSessionRow {
                id: lease.id.clone(),
                storage: if lease.signed_in.is_some() {
                    SessionStorage::SignedIn
                } else {
                    SessionStorage::SignedOut
                },
                local_edits: lease.local_edits,
                paused: lease.is_paused(),
                expires_in_ms: lease
                    .deadline
                    .saturating_duration_since(Instant::now())
                    .as_millis() as u32,
            })
            .collect(),
    })
}

fn fresh_id() -> Id {
    Id::try_from(zephium_app::agent_sessions::new_id()).expect("generated control identifier")
}

pub(super) fn verdict(
    verdict: Verdict,
    reason: VerdictReason,
    before: Option<Id>,
    after: Option<Id>,
    evidence: Vec<BrowserEvidence>,
    recovery: Option<Recovery>,
) -> BrowserVerdict {
    BrowserVerdict {
        id: fresh_id(),
        verdict,
        reason,
        before,
        after,
        evidence,
        recovery,
    }
}

fn value(result: impl Serialize) -> Result<Value, Error> {
    serde_json::to_value(result).map_err(|_| Error::Unavailable)
}

#[cfg(test)]
mod tests {
    use super::*;
    use zephium_control::{
        catalog::types::{LinkUrl, Profile},
        ports::ClientKind,
        McpPreset, ScopeSet,
    };

    fn caller(profile: ProfileId) -> Caller {
        Caller {
            client: fresh_id().as_str().into(),
            kind: ClientKind::Mcp,
            label: "Fixture client".into(),
            profile: Profile {
                id: profile.to_string(),
                name: "Fixture profile".into(),
            },
            scopes: ScopeSet::paired_mcp(McpPreset::Read, true, false),
            space: None,
            task: None,
            session: None,
            permission_tool: false,
        }
    }

    #[test]
    fn lease_authority_joins_client_and_profile() {
        let profile = 1_u128.into();
        let owner = caller(profile);
        let lease = Lease::new(owner.clone(), profile, 1, false);
        let id = lease.id.clone();
        let mut slot = Some(lease);
        assert!(require_lease(&mut slot, &owner, &id).is_ok());
        assert!(matches!(
            require_lease(&mut slot, &caller(profile), &id),
            Err(Error::NotFound)
        ));
        let mut elsewhere = owner.clone();
        elsewhere.profile = caller(2_u128.into()).profile;
        assert!(matches!(
            require_lease(&mut slot, &elsewhere, &id),
            Err(Error::NotFound)
        ));
    }

    #[test]
    fn stop_closes_storage_and_blocks_the_lease_before_native_cleanup() {
        let profile = 1_u128.into();
        let owner = caller(profile);
        let lease = Lease::new(owner.clone(), profile, 1, false);
        let id = lease.id.clone();
        let browser = Browser::new(|_| {});
        browser.publish(profile, Some(&lease));
        assert_eq!(
            browser.stop(2_u128.into(), id.as_str()),
            Err(Error::NotFound)
        );
        assert!(lease.store.admits(profile, lease.work));
        assert_eq!(browser.stop(profile, id.as_str()), Ok(()));
        assert!(!lease.store.is_current());
        assert!(matches!(browser.view(profile), Some(view) if view.stopping));
        assert!(matches!(
            require_lease(&mut Some(lease), &owner, &id),
            Err(Error::Conflict)
        ));
    }

    #[test]
    fn signed_in_scope_is_resolved_in_the_selected_space_and_requires_one_origin() {
        let profile = 1_u128.into();
        let owner = caller(profile);
        let space = fresh_id();
        let scope = Target {
            space: Some(space.as_str().into()),
            label: Some("Fixture Space".into()),
            ..Target::default()
        };
        let command = |origin: &str| {
            Action::BrowserSession(BrowserSession {
                request: SessionRequest::Start {
                    space: Some(space.clone()),
                    origin: Some(LinkUrl::try_from(origin.to_owned()).unwrap()),
                    local_edits: false,
                },
            })
        };
        let browser = Browser::new(|_| {});
        let exact = command("https://docs.example.com");
        assert_eq!(
            browser.resolve(&owner, &exact, scope.clone()).err(),
            Some(Error::ProfileClosed)
        );
        browser.select_profile(Some(profile));
        let authorized = browser.resolve(&owner, &exact, scope.clone()).unwrap();
        assert_eq!(
            authorized.document.as_deref(),
            Some("https://docs.example.com")
        );
        assert_eq!(authorized.label, scope.label);
        for invalid in [
            "https://docs.example.com/page",
            "https://docs.example.com/?name=alice",
            "http://docs.example.com/",
            "https://localhost/",
        ] {
            assert_eq!(
                browser
                    .resolve(&owner, &command(invalid), scope.clone())
                    .err(),
                Some(Error::Invalid)
            );
        }
        let mut managed = owner;
        managed.kind = ClientKind::Session;
        assert_eq!(
            browser.resolve(&managed, &exact, scope).err(),
            Some(Error::Scope)
        );
    }

    #[test]
    fn takeover_pauses_the_session_and_withdraws_previously_admitted_authority() {
        let profile = 1_u128.into();
        let browser = Browser::new(|_| {});
        let owner = caller(profile);
        let item = ItemId::generate();
        let grant = PersonalTab {
            item,
            epoch: 1,
            host: "docs.example.com".into(),
            taken_over: Arc::new(AtomicBool::new(false)),
            document_changed: Arc::new(AtomicBool::new(false)),
        };
        let mut lease = Lease::new(owner, profile, 1, false);
        lease.tabs.push(Tab {
            id: Id::try_from(item.to_string()).unwrap(),
            personal: Some(grant.clone()),
            page: None,
            document: Some(fresh_id()),
            observation: None,
            actions: VecDeque::from([fresh_id()]),
        });
        let id = lease.id.clone();
        browser.publish(profile, Some(&lease));
        *browser.lease.try_lock().unwrap() = Some(lease);
        assert_eq!(
            browser.take_over(2_u128.into(), id.as_str(), item),
            Err(Error::NotFound)
        );
        assert_eq!(browser.take_over(profile, id.as_str(), item), Ok(()));
        assert_eq!(grant.check(), Err(Error::TakenOver));
        let slot = browser.lease.try_lock().unwrap();
        let lease = slot.as_ref().unwrap();
        assert!(lease.is_paused());
        assert!(lease.tabs[0].actions.is_empty());
        let result = serde_json::to_value(blocked_tab(lease_reason(true), None)).unwrap();
        assert_eq!(result["verdict"], "blocked");
        assert_eq!(result["reason"], "taken_over");
    }

    #[tokio::test]
    async fn deadline_withdraws_access_while_an_operation_still_holds_the_lease() {
        let profile = 1_u128.into();
        let browser = Arc::new(Browser::new(|_| {}));
        browser.select_profile(Some(profile));
        let owner = caller(profile);
        let lease = Lease::new(owner.clone(), profile, 1, false);
        let mut slot = browser.lease.lock().await;
        let (_access, receiver) = watch::channel(Some(owner));
        let mut stopped = lease.stop.subscribe();
        let cleanup = tokio::spawn(browser.clone().retire_when_due(
            lease.id.clone(),
            (Some(profile), 1),
            Instant::now(),
            receiver,
            lease.stop.clone(),
            lease.store.clone(),
        ));
        *slot = Some(lease);
        tokio::time::timeout(Duration::from_secs(2), stopped.wait_for(|value| *value))
            .await
            .unwrap()
            .unwrap();
        assert!(slot.as_ref().is_some_and(|lease| *lease.stop.borrow()));
        drop(slot);
        cleanup.await.unwrap();
        assert!(browser.lease.lock().await.is_none());
    }
}
