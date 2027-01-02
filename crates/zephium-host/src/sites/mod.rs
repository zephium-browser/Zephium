#[cfg(any(test, windows))]
mod devices;
use crate::owner::{Owner, Result, STALE};
use std::sync::{mpsc, Arc, OnceLock, Weak};
use tokio::sync::watch;
use zephium_blocker_service::ManagedBlocker;
use zephium_core::{
    blocker::*,
    browsing_data::*,
    ids::ProfileId,
    permissions::*,
    ports::{
        blocker::{BlockerCatalog, BlockerCompiler},
        engine::*,
        store::*,
    },
};
use zephium_engine::WebviewEngine;
use zephium_store::SqliteStore;

#[derive(Clone)]
pub struct Allowed {
    pub(crate) allow: bool,
    pub(crate) origin: PageOrigin,
    pub(crate) kind: PagePermissionRequestKind,
}
#[derive(Clone)]
pub enum SiteAsk {
    #[cfg(windows)]
    TakeDevices(watch::Receiver<bool>),
    Remember(Allowed),
    /// This site may save no files here.
    NoDownloads(PageOrigin),
    List,
    RefreshLists,
    Revoke(SitePermission),
    Blocking(bool),
    Resume(BlockerSite),
    /// Ads and trackers may show on a site the person names.
    Pause(BlockerSite),
    Inspect(PageOrigin),
    Hide {
        origin: PageOrigin,
        selector: String,
        label: String,
    },
    Restore {
        origin: PageOrigin,
        rule: u64,
    },
    Permission {
        origin: PageOrigin,
        kind: SitePermissionKind,
        decision: Option<RememberedPagePermission>,
    },
    ForgetAppLink {
        origin: PageOrigin,
        scheme: String,
    },
    StoredSites,
    ClearCache {
        since: Option<i64>,
    },
    ClearCookies {
        since: Option<i64>,
    },
    ClearData(PageOrigin),
    Block {
        origin: PageOrigin,
        enabled: bool,
    },
    /// Whether questions about cookies are refused.
    Cookies(bool),
    CookiesOn {
        origin: PageOrigin,
        refuse: bool,
    },
}
/// Only the package facts the person can act on. Worker revisions and
/// download progress must not wake every window.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Lists {
    pub phase: zephium_core::ports::blocker::BlockerCatalogPhase,
    pub count: Option<u32>,
    pub revision: Option<u64>,
    pub refresh: bool,
}

#[derive(Clone, Default)]
pub struct SiteState {
    /// Saved target. Policy installation is asynchronous.
    pub enabled: bool,
    /// Questions about cookies are left to the person, everywhere or here.
    pub cookies_ask: bool,
    pub cookies_ask_here: bool,
    pub exceptions: Arc<[BlockerSite]>,
    pub hidden: Vec<PersonalHide>,
    pub grants: Arc<[SitePermission]>,
    /// The system could not be asked for the ones it keeps itself. On Windows
    /// it answers only once a page of the profile has been open.
    pub grants_partly: bool,
    pub origin: Option<PageOrigin>,
    pub permissions: Vec<SitePermission>,
    pub blocking: Option<bool>,
    pub blocked: Option<u64>,
    pub stored: Option<(Arc<[EngineSite]>, bool)>,
    pub partially_cleared: bool,
}
pub type Sites = Owner<SiteAsk, SiteState>;
pub(crate) type Catalog = Option<Arc<PagePermissionCatalog>>;
pub(crate) struct Permissions {
    all: watch::Sender<Catalog>,
    denied: watch::Sender<Catalog>,
}
impl Permissions {
    pub(crate) fn new(catalog: Arc<PagePermissionCatalog>) -> Self {
        let this = Self {
            all: watch::channel(None).0,
            denied: watch::channel(None).0,
        };
        this.publish(Some(catalog));
        this
    }
    pub(crate) fn feed(&self, private: bool) -> watch::Receiver<Catalog> {
        if private {
            self.denied.subscribe()
        } else {
            self.all.subscribe()
        }
    }
    fn publish(&self, catalog: Catalog) {
        let denied = catalog.as_ref().and_then(|c| {
            let grants = c
                .grants()
                .iter()
                .filter(|g| g.decision == RememberedPagePermission::Deny)
                .cloned()
                .collect();
            PagePermissionCatalog::new(c.revision(), grants)
                .ok()
                .map(Arc::new)
        });
        self.denied.send_replace(denied);
        self.all.send_replace(catalog);
    }
}
const READ: &str = "Couldn’t read this site’s permissions.";
const WRITE: &str = "Couldn’t save this site’s permissions.";
const UNSUPPORTED: &str = "This permission can’t be saved on this system.";
fn wait<T: Send + 'static>(send: impl FnOnce(Box<dyn FnOnce(T) + Send>) -> bool) -> Result<T> {
    let (tx, rx) = mpsc::sync_channel(1);
    if !send(Box::new(move |value| {
        let _ = tx.send(value);
    })) {
        return Err(crate::owner::BUSY);
    }
    rx.recv_timeout(std::time::Duration::from_secs(8))
        .map_err(|_| "The change couldn’t be confirmed. Refresh the site controls.")
}
pub(crate) fn config(store: &SqliteStore, id: ProfileId) -> Result<ProfileBlockerConfig> {
    match wait(|done| store.load_profile_blocker_config(id, done))? {
        BlockerConfigLoadOutcome::Loaded(value) => Ok(value),
        _ => Err("Couldn’t read blocking preferences."),
    }
}
impl SiteState {
    pub(crate) fn private(&self) -> Self {
        Self {
            enabled: self.enabled,
            cookies_ask: self.cookies_ask,
            exceptions: self.exceptions.clone(),
            ..Default::default()
        }
    }
}
struct Service {
    sites: watch::Sender<Arc<BlockerSitePreferences>>,
    policy: watch::Sender<ProfileBlockerConfig>,
    store: Arc<SqliteStore>,
    partition: Partition,
    permissions: Permissions,
    blocker: Arc<OnceLock<Arc<ManagedBlocker>>>,
    engine: Arc<OnceLock<Weak<WebviewEngine>>>,
}
pub(crate) fn new(
    policy: watch::Sender<ProfileBlockerConfig>,
    sites: watch::Sender<Arc<BlockerSitePreferences>>,
    store: Arc<SqliteStore>,
    partition: Partition,
    permissions: Permissions,
    blocker: Arc<OnceLock<Arc<ManagedBlocker>>>,
    engine: Arc<OnceLock<Weak<WebviewEngine>>>,
) -> Sites {
    let initial = SiteState {
        enabled: policy.borrow().config.enabled,
        cookies_ask: !sites.borrow().refuses_cookies(),
        exceptions: sites.borrow().paused_sites().cloned().collect(),
        ..Default::default()
    };
    let service = Service {
        sites,
        policy,
        store,
        partition,
        permissions,
        blocker,
        engine,
    };
    Owner::new(initial, move |ask, old| service.apply(ask, old))
}
impl Service {
    fn engine(&self) -> Result<Arc<WebviewEngine>> {
        self.engine
            .get()
            .and_then(Weak::upgrade)
            .ok_or("Open a page first.")
    }
    fn apply(&self, ask: SiteAsk, old: &SiteState) -> Result<SiteState> {
        let id = self.partition.profile();
        let origin = match &ask {
            #[cfg(windows)]
            SiteAsk::TakeDevices(stopping) => {
                if matches!(self.partition, Partition::Ephemeral(_)) {
                    return Err(UNSUPPORTED);
                }
                self.take_devices(id, stopping)?;
                return Ok(old.clone());
            }
            SiteAsk::NoDownloads(origin) => {
                if matches!(self.partition, Partition::Ephemeral(_)) {
                    return Err(UNSUPPORTED);
                }
                let never = Some(RememberedPagePermission::Deny);
                self.permission(id, origin, SitePermissionKind::Downloads, never)?;
                let mut next = old.clone();
                next.grants = self.list(id)?.into();
                return Ok(next);
            }
            SiteAsk::Remember(grant) => {
                if matches!(self.partition, Partition::Ephemeral(_)) {
                    return Err(UNSUPPORTED);
                }
                use PagePermissionKind::*;
                use PagePermissionRequestKind::*;
                let decision = Some(if grant.allow {
                    RememberedPagePermission::Allow
                } else {
                    RememberedPagePermission::Deny
                });
                if grant.kind == CameraAndMicrophone {
                    let catalog = self.catalog(id)?;
                    let mut changes = Vec::new();
                    for kind in [SitePermissionKind::Camera, SitePermissionKind::Microphone] {
                        changes.extend_from_slice(
                            patch(&catalog, &grant.origin, kind, decision)?.changes(),
                        );
                    }
                    self.save_permissions(
                        id,
                        catalog,
                        PagePermissionPatch::new(changes).map_err(|_| WRITE)?,
                    )?;
                } else {
                    for kind in [
                        Camera,
                        Microphone,
                        Geolocation,
                        Notifications,
                        ClipboardRead,
                    ] {
                        if !grant.kind.contains(kind) {
                            continue;
                        }
                        let site = match kind {
                            Notifications => SitePermissionKind::Notifications,
                            ClipboardRead => SitePermissionKind::ClipboardRead,
                            _ => SitePermissionKind::from_page(kind).ok_or(UNSUPPORTED)?,
                        };
                        self.permission(id, &grant.origin, site, decision)?;
                    }
                }
                let mut next = old.clone();
                next.grants = self.list(id)?.into();
                return Ok(next);
            }
            SiteAsk::RefreshLists => {
                use zephium_core::ports::blocker::BlockerCatalogRefreshDispatch::*;
                let blocker = self.blocker.get().ok_or("Protection is still starting.")?;
                return match blocker.request_refresh() {
                    Accepted { .. } => Ok(old.clone()),
                    Busy => Err("A check is already in progress."),
                    RetryLimitReached => {
                        Err("Couldn’t update the lists. Try again after restarting.")
                    }
                    Unsupported => Err("These lists update with Zephium."),
                    Unavailable(_) | Terminal => Err("Couldn’t check the lists. Try again later."),
                };
            }
            SiteAsk::StoredSites | SiteAsk::ClearCache { .. } | SiteAsk::ClearCookies { .. } => {
                if matches!(self.partition, Partition::Ephemeral(_)) {
                    return Err("Open a regular window to manage site data.");
                }
                let engine = self.engine()?;
                let call = match ask {
                    SiteAsk::ClearCache { since } => EngineDataCall::Clear {
                        kinds: EngineDataKinds {
                            cache: true,
                            ..Default::default()
                        },
                        since,
                    },
                    SiteAsk::ClearCookies { since } => {
                        if !wait(|done| self.store.discard_session_backup(id, done))? {
                            return Err("Couldn’t remove the recovery copy of site data.");
                        }
                        EngineDataCall::Clear {
                            kinds: EngineDataKinds {
                                site_data: true,
                                ..Default::default()
                            },
                            since,
                        }
                    }
                    _ => EngineDataCall::Sites,
                };
                let result = wait(|done| {
                    engine.browsing_data_call(
                        self.partition,
                        call,
                        EngineDataCompletion::new(done),
                    );
                    true
                })?;
                let mut next = old.clone();
                next.partially_cleared = false;
                next.stored = None;
                match result {
                    EngineDataReply::Sites { sites, partial } => {
                        next.stored = Some((sites.into(), partial))
                    }
                    EngineDataReply::Cleared => crate::history::erased(&self.store)?,
                    EngineDataReply::PartlyCleared => {
                        crate::history::erased(&self.store)?;
                        next.partially_cleared = true
                    }
                    EngineDataReply::Failed(_) => {
                        return Err("Couldn’t finish the request for website data.")
                    }
                }
                return Ok(next);
            }
            SiteAsk::List
            | SiteAsk::Revoke(_)
            | SiteAsk::Cookies(_)
            | SiteAsk::Blocking(_)
            | SiteAsk::Resume(_)
            | SiteAsk::Pause(_) => {
                let (mut grants, mut partly) = (old.grants.clone(), old.grants_partly);
                match ask {
                    SiteAsk::List => {
                        let (known, missing) = self.known(id)?;
                        (grants, partly) = (known.into(), missing);
                    }
                    SiteAsk::Revoke(_) => (grants, partly) = (self.list(id)?.into(), false),
                    _ => {}
                }
                match ask {
                    SiteAsk::Blocking(enabled) => {
                        let current = *self.policy.borrow();
                        if enabled != current.config.enabled {
                            let BlockerConfigUpdateOutcome::Updated(next) = wait(|done| {
                                self.store.update_profile_blocker_config(
                                    id,
                                    current.revision,
                                    BlockerConfig { enabled },
                                    done,
                                )
                            })?
                            else {
                                return Err("Couldn’t save blocking preferences.");
                            };
                            self.policy.send_replace(next);
                        }
                    }
                    SiteAsk::Cookies(refuse) => {
                        self.save_site(id, SitePreferenceChange::RefuseCookies { refuse })?;
                    }
                    SiteAsk::Resume(site) => {
                        if !old.exceptions.contains(&site) {
                            return Err(STALE);
                        }
                        self.block(self.engine()?.as_ref(), id, site, true)?;
                    }
                    SiteAsk::Pause(site) => {
                        self.block(self.engine()?.as_ref(), id, site, false)?;
                    }
                    SiteAsk::Revoke(row) => {
                        if !old.grants.contains(&row) || !grants.contains(&row) {
                            return Err(STALE);
                        }
                        if let Some(scheme) = row.scheme {
                            if !self.store.set_app_link_site(id, row.origin, scheme, false) {
                                return Err(WRITE);
                            }
                        } else {
                            self.permission(id, &row.origin, row.kind, None)?;
                        }
                        grants = self.list(id)?.into();
                    }
                    _ => {}
                }
                let sites = self.sites(id)?;
                return Ok(SiteState {
                    enabled: self.policy.borrow().config.enabled,
                    cookies_ask: !sites.refuses_cookies(),
                    exceptions: sites.paused_sites().cloned().collect(),
                    grants,
                    grants_partly: partly,
                    ..Default::default()
                });
            }
            SiteAsk::Inspect(o)
            | SiteAsk::Hide { origin: o, .. }
            | SiteAsk::Restore { origin: o, .. }
            | SiteAsk::ClearData(o)
            | SiteAsk::Permission { origin: o, .. }
            | SiteAsk::Block { origin: o, .. }
            | SiteAsk::CookiesOn { origin: o, .. }
            | SiteAsk::ForgetAppLink { origin: o, .. } => o.clone(),
        };
        if !matches!(ask, SiteAsk::Inspect(_)) && old.origin.as_ref() != Some(&origin) {
            return Err(STALE);
        }
        let engine = self.engine()?;
        let site = BlockerSite::from_url(origin.as_str()).ok_or("Choose a web page.")?;
        let mut partial = false;
        match ask {
            SiteAsk::StoredSites
            | SiteAsk::ClearCache { .. }
            | SiteAsk::ClearCookies { .. }
            | SiteAsk::RefreshLists
            | SiteAsk::List
            | SiteAsk::Revoke(_)
            | SiteAsk::Cookies(_)
            | SiteAsk::Blocking(_)
            | SiteAsk::Resume(_)
            | SiteAsk::Pause(_) => {
                unreachable!()
            }
            #[cfg(windows)]
            SiteAsk::TakeDevices(_) => return Err(STALE),
            SiteAsk::Remember(_) | SiteAsk::NoDownloads(_) => return Err(STALE),
            SiteAsk::Inspect(_) => {}
            SiteAsk::Permission { kind, decision, .. } => {
                self.permission(id, &origin, kind, decision)?
            }
            SiteAsk::ForgetAppLink { scheme, .. } => {
                if !old
                    .permissions
                    .iter()
                    .any(|p| p.scheme.as_ref() == Some(&scheme))
                    || !self
                        .store
                        .set_app_link_site(id, origin.clone(), scheme, false)
                {
                    return Err(WRITE);
                }
            }
            SiteAsk::ClearData(_) => {
                let host = page_origin_host(origin.as_str()).ok_or(STALE)?;
                if !wait(|done| self.store.discard_session_backup(id, done))? {
                    return Err("Couldn’t remove the recovery copy of site data.");
                }
                let (mut origins, mut complete) = wait(|done| {
                    self.store
                        .site_origins(id, host.clone(), Box::new(move |v, c| done((v, c))))
                })?;
                if !origins.iter().any(|o| o == origin.as_str()) {
                    if origins.len() >= MAX_SITE_ORIGINS {
                        origins.pop();
                        complete = false;
                    }
                    origins.push(origin.as_str().into())
                }
                let reply = wait(|done| {
                    engine.browsing_data_call(
                        self.partition,
                        EngineDataCall::ForgetSite {
                            site: host,
                            origins,
                        },
                        EngineDataCompletion::new(done),
                    );
                    true
                })?;
                partial = match reply {
                    EngineDataReply::Cleared => cfg!(windows) && !complete,
                    EngineDataReply::PartlyCleared => true,
                    _ => return Err("Couldn’t clear this site’s cookies and data."),
                };
                crate::history::erased(&self.store)?;
            }
            SiteAsk::Hide {
                selector, label, ..
            } => {
                let selector = self
                    .blocker
                    .get()
                    .and_then(|b| b.validate_personal_selector(&selector))
                    .ok_or("That part of the page can’t be hidden safely.")?;
                let hide = PersonalHide {
                    id: 0,
                    site: site.clone(),
                    selector,
                    label: zephium_core::item::sanitize_page_title(&label),
                    enabled: true,
                };
                self.change_site(
                    &engine,
                    id,
                    site.clone(),
                    SitePreferenceChange::AddHide(hide),
                )?;
            }
            SiteAsk::Restore { rule, .. } => self.change_site(
                &engine,
                id,
                site.clone(),
                SitePreferenceChange::RemoveHide { id: rule },
            )?,
            SiteAsk::CookiesOn { refuse, .. } => {
                let site = site.clone();
                self.save_site(id, SitePreferenceChange::RefuseCookiesOn { site, refuse })?;
            }
            SiteAsk::Block { enabled, .. } => self.block(&engine, id, site.clone(), enabled)?,
        }
        let grants = self.list(id)?;
        let permissions = grants
            .iter()
            .filter(|p| p.origin == origin)
            .cloned()
            .collect();
        let sites = self.sites(id)?;
        let enabled = self.policy.borrow().config.enabled;
        let blocking = Some(enabled && !sites.paused(&site));
        Ok(SiteState {
            enabled,
            cookies_ask: !sites.refuses_cookies(),
            cookies_ask_here: !sites.refuses_cookies_on(&site),
            exceptions: sites.paused_sites().cloned().collect(),
            hidden: sites
                .hides()
                .iter()
                .filter(|h| h.site == site)
                .cloned()
                .collect(),
            grants: grants.into(),
            origin: Some(origin),
            permissions,
            blocking,
            blocked: wait(|done| {
                engine.blocked_on_site(id, site, done);
                true
            })?,
            grants_partly: false,
            stored: None,
            partially_cleared: partial,
        })
    }
    fn sites(&self, id: ProfileId) -> Result<Arc<BlockerSitePreferences>> {
        match wait(|done| self.store.load_profile_blocker_sites(id, done))? {
            BlockerSiteLoadOutcome::Loaded(p) => Ok(p),
            _ => Err("Couldn’t read blocking preferences."),
        }
    }
    fn block(
        &self,
        engine: &WebviewEngine,
        id: ProfileId,
        site: BlockerSite,
        enabled: bool,
    ) -> Result<()> {
        self.change_site(
            engine,
            id,
            site.clone(),
            SitePreferenceChange::Pause {
                site,
                paused: !enabled,
            },
        )
    }

    fn change_site(
        &self,
        engine: &WebviewEngine,
        id: ProfileId,
        site: BlockerSite,
        change: SitePreferenceChange,
    ) -> Result<()> {
        let old = self.sites(id)?;
        if let SitePreferenceChange::RemoveHide { id } = &change
            && !old.hides().iter().any(|h| h.id == *id && h.site == site)
        {
            return Err(STALE);
        }
        let prepared = old
            .changed(change.clone())
            .ok()
            .and_then(|next| self.blocker.get()?.prepare_site_preferences(&next))
            .ok_or("Blocking rules aren’t ready.")?;
        self.save_site(id, change)?;
        if !wait(|done| {
            engine.set_blocker_site_preferences(id, prepared, BlockerSiteCompletion::new(done));
            true
        })? {
            return Err("Blocking preference saved. Restart to apply it.");
        }
        Ok(())
    }
    /// Saves a change and tells the owner of the rules.
    fn save_site(&self, id: ProfileId, change: SitePreferenceChange) -> Result<()> {
        let old = self.sites(id)?;
        let next = old
            .changed(change)
            .map_err(|_| "Couldn’t change blocking for this site.")?;
        if next != *old
            && !matches!(
                wait(|done| self.store.update_profile_blocker_sites(
                    id,
                    old.revision(),
                    Arc::new(next.clone()),
                    done
                ))?,
                BlockerSiteUpdateOutcome::Updated(_)
            )
        {
            return Err("Couldn’t save the blocking change.");
        }
        self.sites.send_replace(Arc::new(next));
        Ok(())
    }
    fn list(&self, id: ProfileId) -> Result<Vec<SitePermission>> {
        match self.known(id)? {
            (rows, false) => Ok(rows),
            _ => Err(READ),
        }
    }
    /// What is decided for sites, and whether some of it may be missing.
    fn known(&self, id: ProfileId) -> Result<(Vec<SitePermission>, bool)> {
        use RememberedPagePermission::*;
        use SitePermissionKind::*;
        let native = if cfg!(windows) {
            let engine = self.engine()?;
            wait(|done| {
                engine.site_permission_snapshot(id, done);
                true
            })?
        } else {
            Some(Vec::new())
        };
        let partly = native.is_none();
        let mut rows = native.unwrap_or_default();
        let mut add = |origin: PageOrigin, kind, decision, scheme| {
            if cfg!(windows)
                && matches!(kind, Camera | Microphone)
                && rows
                    .iter()
                    .any(|row| row.origin == origin && row.kind == kind)
            {
                return;
            }
            rows.push(SitePermission {
                origin,
                kind,
                decision,
                scheme,
            })
        };
        {
            for g in self.catalog(id)?.grants() {
                if let Some(kind) = SitePermissionKind::from_page(g.kind)
                    && (!cfg!(windows) || matches!(kind, Camera | Microphone))
                {
                    add(g.origin.clone(), kind, g.decision, None)
                }
            }
        }
        for o in self.store.popup_sites(id).ok_or(READ)? {
            add(o, Popups, Allow, None)
        }
        for (o, allow) in self.store.download_sites(id).ok_or(READ)? {
            add(o, Downloads, if allow { Allow } else { Deny }, None)
        }
        for (o, scheme) in self.store.app_link_sites(id).ok_or(READ)? {
            add(o, AppLinks, Allow, Some(scheme))
        }
        rows.sort_by(|a, b| a.origin.as_str().cmp(b.origin.as_str()));
        Ok((rows, partly))
    }
    fn catalog(&self, id: ProfileId) -> Result<Arc<PagePermissionCatalog>> {
        if let Some(c) = self.permissions.all.borrow().clone() {
            return Ok(c);
        }
        let PagePermissionCatalogLoadOutcome::Loaded(c) =
            wait(|done| self.store.load_page_permission_catalog(id, done))?
        else {
            return Err(READ);
        };
        let c = Arc::new(c);
        self.permissions.publish(Some(c.clone()));
        Ok(c)
    }
    fn permission(
        &self,
        id: ProfileId,
        origin: &PageOrigin,
        kind: SitePermissionKind,
        decision: Option<RememberedPagePermission>,
    ) -> Result<()> {
        use SitePermissionKind::*;
        let allow = decision.map(|d| d == RememberedPagePermission::Allow);
        match kind {
            Popups => {
                let engine = self.engine()?;
                if allow == Some(false) {
                    return Err("Remove the exception to block pop-ups.");
                }
                if !self
                    .store
                    .set_popup_site(id, origin.clone(), allow.unwrap_or(false))
                {
                    return Err(WRITE);
                }
                engine.set_popup_sites(id, self.store.popup_sites(id).ok_or(READ)?);
            }
            Downloads => {
                let engine = self.engine()?;
                if !self.store.set_download_site(id, origin.clone(), allow) {
                    return Err(WRITE);
                }
                engine.set_download_sites(id, self.store.download_sites(id).ok_or(READ)?);
            }
            AppLinks => return Err(UNSUPPORTED),
            _ if cfg!(windows) => {
                let engine = self.engine()?;
                // Older profiles may have a native decision that bypasses the
                // request event. Clear it before handing this site to our catalog.
                let device = matches!(kind, Camera | Microphone);
                let native = if device { None } else { decision };
                if !wait(|done| {
                    engine.set_site_permission(id, origin.clone(), kind, native, done);
                    true
                })? {
                    return Err(WRITE);
                }
                if device {
                    let catalog = self.catalog(id)?;
                    if catalog.decision(origin, kind.page().ok_or(UNSUPPORTED)?) != decision {
                        let patch = patch(&catalog, origin, kind, decision)?;
                        self.save_permissions(id, catalog, patch)?;
                    }
                }
            }
            _ => {
                let catalog = self.catalog(id)?;
                let patch = patch(&catalog, origin, kind, decision)?;
                self.save_permissions(id, catalog, patch)?;
            }
        }
        Ok(())
    }
    fn save_permissions(
        &self,
        id: ProfileId,
        catalog: Arc<PagePermissionCatalog>,
        patch: PagePermissionPatch,
    ) -> Result<()> {
        let next = catalog
            .as_ref()
            .clone()
            .apply_patch(&patch)
            .map_err(|_| STALE)?;
        self.permissions.publish(None);
        let result = wait(|done| {
            self.store
                .mutate_page_permission_catalog(id, catalog.revision(), patch, done)
        })?;
        if !matches!(result,PagePermissionCatalogMutationOutcome::Applied(ref a) if a.catalog_revision==next.catalog().revision())
        {
            return Err(WRITE);
        }
        self.permissions
            .publish(Some(Arc::new(next.into_parts().0)));
        Ok(())
    }
}
fn patch(
    catalog: &PagePermissionCatalog,
    origin: &PageOrigin,
    kind: SitePermissionKind,
    decision: Option<RememberedPagePermission>,
) -> Result<PagePermissionPatch> {
    use PagePermissionChange::*;
    let kind = kind.page().ok_or(UNSUPPORTED)?;
    let existing = catalog
        .grants()
        .iter()
        .find(|g| &g.origin == origin && g.kind == kind);
    let change = match (existing, decision) {
        (Some(g), Some(decision)) => Update {
            id: g.id,
            expected: g.revision,
            decision,
        },
        (Some(g), None) => Delete {
            id: g.id,
            expected: g.revision,
        },
        (None, Some(decision)) => Create {
            id: zephium_core::ids::PagePermissionGrantId::generate(),
            origin: origin.clone(),
            kind,
            decision,
        },
        _ => return Err(STALE),
    };
    PagePermissionPatch::new(vec![change]).map_err(|_| WRITE)
}

#[test]
fn revoke_never_crosses_an_origin_boundary() {
    let a = PageOrigin::parse_exact("https://example.org").unwrap();
    let b = PageOrigin::parse_exact("https://example.org:8443").unwrap();
    let kind = SitePermissionKind::Camera;
    let c =
        PagePermissionCatalog::new(PagePermissionCatalogRevision::new(1).unwrap(), vec![]).unwrap();
    let change = patch(&c, &a, kind, Some(RememberedPagePermission::Allow)).unwrap();
    let c = c.apply_patch(&change).unwrap().into_parts().0;
    assert!(patch(&c, &b, kind, None).is_err());
    assert!(patch(&c, &a, SitePermissionKind::Microphone, None).is_err());
    let remove = patch(&c, &a, kind, None).unwrap();
    assert!(c
        .apply_patch(&remove)
        .unwrap()
        .catalog()
        .grants()
        .is_empty());
}

#[cfg(all(test, target_os = "macos"))]
#[tokio::test]
async fn revocation_through_the_window_removes_only_the_selected_grant() {
    use crate::{
        cards::{load_permissions, Profile},
        contract::{Ask, Outcome, Window},
        ProfileDirectory,
    };
    let (_, temp) = ProfileDirectory::throwaway().unwrap();
    let dir = ProfileDirectory::open(temp.path().into()).unwrap();
    let profile = Profile::prepare(dir).await.unwrap();
    let id = profile.id();
    let store = profile.fixture_store();
    for url in ["https://example.org", "https://example.org:8443"] {
        let c = load_permissions(&store, id).unwrap();
        let change = patch(
            &c,
            &PageOrigin::parse_exact(url).unwrap(),
            SitePermissionKind::Camera,
            Some(RememberedPagePermission::Allow),
        )
        .unwrap();
        assert!(matches!(
            wait(|done| store.mutate_page_permission_catalog(id, c.revision(), change, done)),
            Ok(PagePermissionCatalogMutationOutcome::Applied(_))
        ));
    }
    drop(store);
    assert!(profile.close().await);
    let dir = ProfileDirectory::open(temp.path().into()).unwrap();
    let profile = Profile::prepare(dir).await.unwrap();
    let store = profile.fixture_store();
    let (mut link, writer) = Window::connect(&profile).await.unwrap();
    assert!(matches!(
        link.ask(Ask::Site(SiteAsk::List)).settled.await.unwrap(),
        Outcome::Done(_)
    ));
    let frame = link.advance();
    let grant = frame
        .sites
        .value
        .grants
        .iter()
        .find(|g| g.origin.as_str() == "https://example.org")
        .unwrap()
        .clone();
    let revoke = || Ask::Site(SiteAsk::Revoke(grant.clone()));
    assert!(matches!(
        link.ask(revoke()).settled.await.unwrap(),
        Outcome::Done(_)
    ));
    assert_eq!(link.advance().sites.value.grants.len(), 1);
    assert!(matches!(
        link.ask(revoke()).settled.await.unwrap(),
        Outcome::Refused(crate::contract::Refusal::Stale)
    ));
    let saved = load_permissions(&store, id).unwrap();
    assert_eq!(saved.grants().len(), 1);
    assert_eq!(
        saved.grants()[0].origin.as_str(),
        "https://example.org:8443"
    );
    let origin = PageOrigin::parse_exact("https://example.org").unwrap();
    let grant = Allowed {
        allow: true,
        origin: origin.clone(),
        kind: PagePermissionRequestKind::CameraAndMicrophone,
    };
    assert!(matches!(
        link.ask(Ask::Site(SiteAsk::Remember(grant)))
            .settled
            .await
            .unwrap(),
        Outcome::Done(_)
    ));
    let saved = load_permissions(&store, id).unwrap();
    assert_eq!(saved.grants().len(), 3);
    for kind in [PagePermissionKind::Camera, PagePermissionKind::Microphone] {
        assert_eq!(
            saved.decision(&origin, kind),
            Some(RememberedPagePermission::Allow)
        );
    }
    let never = Allowed {
        allow: false,
        origin: origin.clone(),
        kind: PagePermissionRequestKind::CameraAndMicrophone,
    };
    assert!(matches!(
        link.ask(Ask::Site(SiteAsk::Remember(never)))
            .settled
            .await
            .unwrap(),
        Outcome::Done(_)
    ));
    let saved = load_permissions(&store, id).unwrap();
    for kind in [PagePermissionKind::Camera, PagePermissionKind::Microphone] {
        assert_eq!(
            saved.decision(&origin, kind),
            Some(RememberedPagePermission::Deny)
        );
    }
    assert!(writer.finish().await && profile.close().await);
}

#[test]
fn private_permissions_follow_refusals_and_fail_closed_during_replacement() {
    let origin = PageOrigin::parse_exact("https://example.org").unwrap();
    let mut catalog =
        PagePermissionCatalog::new(PagePermissionCatalogRevision::INITIAL, vec![]).unwrap();
    for (kind, decision) in [
        (SitePermissionKind::Camera, RememberedPagePermission::Allow),
        (
            SitePermissionKind::Microphone,
            RememberedPagePermission::Deny,
        ),
    ] {
        let change = patch(&catalog, &origin, kind, Some(decision)).unwrap();
        catalog = catalog.apply_patch(&change).unwrap().into_parts().0;
    }
    let permissions = Permissions::new(Arc::new(catalog.clone()));
    let private = permissions.feed(true);
    let initial = private.borrow().clone().unwrap();
    assert_eq!(initial.decision(&origin, PagePermissionKind::Camera), None);
    assert_eq!(
        initial.decision(&origin, PagePermissionKind::Microphone),
        Some(RememberedPagePermission::Deny)
    );
    permissions.publish(None);
    assert!(private.borrow().is_none());
    let change = patch(&catalog, &origin, SitePermissionKind::Microphone, None).unwrap();
    let updated = catalog.apply_patch(&change).unwrap().into_parts().0;
    permissions.publish(Some(Arc::new(updated)));
    let latest = private.borrow().clone().unwrap();
    assert_ne!(latest.revision(), initial.revision());
    assert!(latest.grants().is_empty());
}

#[tokio::test]
async fn whether_cookies_are_refused_is_there_after_a_restart() {
    use crate::{
        cards::Profile,
        contract::{Ask, Outcome, Window},
        ProfileDirectory,
    };
    let (_, temp) = ProfileDirectory::throwaway().unwrap();
    for (was, refuse) in [(true, false), (false, true), (true, true)] {
        let dir = ProfileDirectory::open(temp.path().into()).unwrap();
        let profile = Profile::prepare(dir).await.unwrap();
        let (mut link, writer) = Window::connect(&profile).await.unwrap();
        assert_eq!(!link.current().sites.value.cookies_ask, was);
        let ask = link.ask(Ask::Site(SiteAsk::Cookies(refuse)));
        assert!(matches!(ask.settled.await.unwrap(), Outcome::Done(_)));
        let sites = &link.advance().sites.value;
        assert_eq!(!sites.cookies_ask, refuse);
        assert!(sites.enabled, "ads are another matter");
        assert!(writer.finish().await && profile.close().await);
    }
}
