use crate::owner::{Owner, Result, CLOSED, STALE};
use std::sync::{mpsc, Arc, OnceLock, Weak};
use tokio::sync::watch;
use zephium_blocker_service::ManagedBlocker;
use zephium_core::{
    blocker::*,
    browsing_data::*,
    ids::ProfileId,
    permissions::*,
    ports::{blocker::BlockerCompiler, engine::*, store::*},
};
use zephium_engine::WebviewEngine;
use zephium_store::SqliteStore;

pub enum SiteAsk {
    Inspect(PageOrigin),
    Permission {
        origin: PageOrigin,
        kind: SitePermissionKind,
        decision: Option<RememberedPagePermission>,
    },
    ForgetAppLink {
        origin: PageOrigin,
        scheme: String,
    },
    ClearData(PageOrigin),
    Block {
        origin: PageOrigin,
        enabled: bool,
    },
    /// Reads what was decided for every site.
    Everywhere,
    /// Takes one of those decisions back.
    TakeBack(SitePermission),
    /// Ads and trackers on a site, by its name.
    AllowAds {
        site: String,
        allow: bool,
    },
    /// Ads and trackers on every site.
    Blocking(bool),
}
/// What was decided for all sites of the profile.
#[derive(Default)]
pub struct Everywhere {
    pub given: Vec<SitePermission>,
    /// Sites that may show ads.
    pub allowed_ads: Vec<String>,
}
#[derive(Default)]
pub struct SiteState {
    pub everywhere: Arc<Everywhere>,
    /// Ads and trackers are blocked.
    pub blocks: bool,
    pub origin: Option<PageOrigin>,
    pub permissions: Vec<SitePermission>,
    pub blocking: Option<bool>,
    pub blocked: Option<u64>,
    pub partially_cleared: bool,
}
pub type Sites = Owner<SiteAsk, SiteState>;
pub(crate) type Catalog = Option<Arc<PagePermissionCatalog>>;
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
struct Service {
    store: Arc<SqliteStore>,
    partition: Partition,
    permissions: watch::Sender<Catalog>,
    blocker: Arc<OnceLock<Arc<ManagedBlocker>>>,
    engine: Arc<OnceLock<Weak<WebviewEngine>>>,
    blocks: watch::Sender<bool>,
}
pub(crate) fn new(
    store: Arc<SqliteStore>,
    partition: Partition,
    permissions: watch::Sender<Catalog>,
    blocker: Arc<OnceLock<Arc<ManagedBlocker>>>,
    engine: Arc<OnceLock<Weak<WebviewEngine>>>,
    blocks: watch::Sender<bool>,
) -> Sites {
    let initial = SiteState {
        blocks: *blocks.borrow(),
        ..Default::default()
    };
    let service = Service {
        store,
        partition,
        permissions,
        blocker,
        engine,
        blocks,
    };
    Owner::new(initial, move |ask, old| service.apply(ask, old))
}
impl Service {
    fn apply(&self, ask: SiteAsk, old: &SiteState) -> Result<SiteState> {
        let id = self.partition.profile();
        let engine = self.engine.get().and_then(Weak::upgrade);
        // A private window decides for itself and leaves nothing behind.
        if matches!(self.partition, Partition::Ephemeral(_)) {
            match ask {
                SiteAsk::Everywhere => return Ok(copy(old)),
                SiteAsk::Blocking(on) => {
                    self.blocks.send_replace(on);
                    return Ok(SiteState {
                        blocks: on,
                        ..copy(old)
                    });
                }
                SiteAsk::TakeBack(_) | SiteAsk::AllowAds { .. } => {
                    return Err("Private pages don’t keep site settings.")
                }
                _ => {}
            }
        }
        match ask {
            SiteAsk::Everywhere => return self.everywhere(engine.as_deref(), id, old),
            SiteAsk::TakeBack(given) => {
                if !old.everywhere.given.contains(&given) {
                    return Err(STALE);
                }
                let engine = engine.ok_or(CLOSED)?;
                if given.kind == SitePermissionKind::AppLinks {
                    let scheme = given.scheme.ok_or(STALE)?;
                    if !self
                        .store
                        .set_app_link_site(id, given.origin, scheme, false)
                    {
                        return Err(WRITE);
                    }
                } else {
                    self.permission(&engine, id, &given.origin, given.kind, None)?;
                }
                return self.everywhere(Some(&engine), id, old);
            }
            SiteAsk::AllowAds { site, allow } => {
                let engine = engine.ok_or(CLOSED)?;
                let site = BlockerSite::from_url(&format!("https://{site}/"))
                    .ok_or("Write a site like example.com.")?;
                self.block(&engine, id, site, !allow)?;
                return self.everywhere(Some(&engine), id, old);
            }
            SiteAsk::Blocking(on) => {
                self.set_blocking(id, on)?;
                self.blocks.send_replace(on);
                return self.everywhere(engine.as_deref(), id, old);
            }
            _ => {}
        }
        let engine = engine.ok_or("Open a page first.")?;
        let origin = match &ask {
            SiteAsk::Inspect(o)
            | SiteAsk::ClearData(o)
            | SiteAsk::Permission { origin: o, .. }
            | SiteAsk::Block { origin: o, .. }
            | SiteAsk::ForgetAppLink { origin: o, .. } => o.clone(),
            _ => return Err(STALE),
        };
        if !matches!(ask, SiteAsk::Inspect(_)) && old.origin.as_ref() != Some(&origin) {
            return Err(STALE);
        }
        if matches!(self.partition, Partition::Ephemeral(_)) {
            return Err("Private pages don’t keep site settings.");
        }
        let site = BlockerSite::from_url(origin.as_str()).ok_or("Choose a web page.")?;
        let mut partial = false;
        match ask {
            SiteAsk::Inspect(_) => {}
            SiteAsk::Permission { kind, decision, .. } => {
                self.permission(&engine, id, &origin, kind, decision)?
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
                }
            }
            SiteAsk::Block { enabled, .. } => self.block(&engine, id, site.clone(), enabled)?,
            _ => return Err(STALE),
        }
        let permissions = self.list(Some(&engine), id, Some(&origin))?;
        let blocking = Some(!self.sites(id)?.paused(&site));
        Ok(SiteState {
            everywhere: old.everywhere.clone(),
            blocks: old.blocks,
            origin: Some(origin),
            permissions,
            blocking,
            blocked: wait(|done| {
                engine.blocked_on_site(id, site, done);
                true
            })?,
            partially_cleared: partial,
        })
    }
    /// The list for all sites. What one site shows stays as it is, read again
    /// only where it is looked at.
    fn everywhere(
        &self,
        engine: Option<&WebviewEngine>,
        id: ProfileId,
        old: &SiteState,
    ) -> Result<SiteState> {
        let mut given = self.list(engine, id, None)?;
        given.sort_by(|a, b| a.origin.as_str().cmp(b.origin.as_str()));
        let sites = self.sites(id)?;
        Ok(SiteState {
            everywhere: Arc::new(Everywhere {
                given,
                allowed_ads: sites
                    .paused_sites()
                    .map(|site| site.as_str().to_owned())
                    .collect(),
            }),
            blocks: *self.blocks.borrow(),
            ..copy(old)
        })
    }
    fn set_blocking(&self, id: ProfileId, on: bool) -> Result<()> {
        const READ: &str = "Couldn’t read blocking preferences.";
        let BlockerConfigLoadOutcome::Loaded(now) =
            wait(|done| self.store.load_profile_blocker_config(id, done))?
        else {
            return Err(READ);
        };
        if now.config.enabled == on {
            return Ok(());
        }
        let next = BlockerConfig { enabled: on };
        match wait(|done| {
            self.store
                .update_profile_blocker_config(id, now.revision, next, done)
        })? {
            BlockerConfigUpdateOutcome::Updated(_) => Ok(()),
            _ => Err("Couldn’t save the blocking change."),
        }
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
        let old = self.sites(id)?;
        let next = old
            .changed(SitePreferenceChange::Pause {
                site,
                paused: !enabled,
            })
            .map_err(|_| "Couldn’t change blocking for this site.")?;
        let prepared = self
            .blocker
            .get()
            .and_then(|b| b.prepare_site_preferences(&next))
            .ok_or("Blocking rules aren’t ready.")?;
        if next != *old
            && !matches!(
                wait(|done| self.store.update_profile_blocker_sites(
                    id,
                    old.revision(),
                    Arc::new(next),
                    done
                ))?,
                BlockerSiteUpdateOutcome::Updated(_)
            )
        {
            return Err("Couldn’t save the blocking change.");
        }
        if !wait(|done| {
            engine.set_blocker_site_preferences(id, prepared, BlockerSiteCompletion::new(done));
            true
        })? {
            return Err("Blocking preference saved. Restart to apply it.");
        }
        Ok(())
    }
    fn list(
        &self,
        engine: Option<&WebviewEngine>,
        id: ProfileId,
        only: Option<&PageOrigin>,
    ) -> Result<Vec<SitePermission>> {
        use RememberedPagePermission::*;
        use SitePermissionKind::*;
        let wanted = |origin: &PageOrigin| only.is_none_or(|only| only == origin);
        let mut rows = if cfg!(windows) {
            let engine = engine.ok_or(CLOSED)?;
            wait(|done| {
                engine.site_permission_snapshot(id, done);
                true
            })?
            .ok_or(READ)?
        } else {
            Vec::new()
        };
        rows.retain(|p| wanted(&p.origin));
        let mut add = |origin: &PageOrigin, kind, decision, scheme| {
            rows.push(SitePermission {
                origin: origin.clone(),
                kind,
                decision,
                scheme,
            })
        };
        if !cfg!(windows) {
            let catalog = self.catalog(id)?;
            for g in catalog.grants().iter().filter(|g| wanted(&g.origin)) {
                if let Some(kind) = SitePermissionKind::from_page(g.kind) {
                    add(&g.origin, kind, g.decision, None)
                }
            }
        }
        for o in self.store.popup_sites(id).ok_or(READ)? {
            if wanted(&o) {
                add(&o, Popups, Allow, None)
            }
        }
        for (o, allow) in self.store.download_sites(id).ok_or(READ)? {
            if wanted(&o) {
                add(&o, Downloads, if allow { Allow } else { Deny }, None)
            }
        }
        for (o, scheme) in self.store.app_link_sites(id).ok_or(READ)? {
            if wanted(&o) {
                add(&o, AppLinks, Allow, Some(scheme))
            }
        }
        Ok(rows)
    }
    fn catalog(&self, id: ProfileId) -> Result<Arc<PagePermissionCatalog>> {
        if let Some(c) = self.permissions.borrow().clone() {
            return Ok(c);
        }
        let PagePermissionCatalogLoadOutcome::Loaded(c) =
            wait(|done| self.store.load_page_permission_catalog(id, done))?
        else {
            return Err(READ);
        };
        let c = Arc::new(c);
        self.permissions.send_replace(Some(c.clone()));
        Ok(c)
    }
    fn permission(
        &self,
        engine: &WebviewEngine,
        id: ProfileId,
        origin: &PageOrigin,
        kind: SitePermissionKind,
        decision: Option<RememberedPagePermission>,
    ) -> Result<()> {
        use SitePermissionKind::*;
        let allow = decision.map(|d| d == RememberedPagePermission::Allow);
        match kind {
            Popups => {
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
                if !self.store.set_download_site(id, origin.clone(), allow) {
                    return Err(WRITE);
                }
                engine.set_download_sites(id, self.store.download_sites(id).ok_or(READ)?);
            }
            AppLinks => return Err(UNSUPPORTED),
            _ if cfg!(windows) => {
                if !wait(|done| {
                    engine.set_site_permission(id, origin.clone(), kind, decision, done);
                    true
                })? {
                    return Err(WRITE);
                }
            }
            _ => {
                let catalog = self.catalog(id)?;
                let patch = patch(&catalog, origin, kind, decision)?;
                let next = catalog
                    .as_ref()
                    .clone()
                    .apply_patch(&patch)
                    .map_err(|_| STALE)?;
                self.permissions.send_replace(None);
                let result = wait(|done| {
                    self.store
                        .mutate_page_permission_catalog(id, catalog.revision(), patch, done)
                })?;
                if !matches!(result,PagePermissionCatalogMutationOutcome::Applied(ref a) if a.catalog_revision==next.catalog().revision())
                {
                    return Err(WRITE);
                }
                self.permissions
                    .send_replace(Some(Arc::new(next.into_parts().0)));
            }
        }
        Ok(())
    }
}
/// The rest of a state whose list was read again.
fn copy(old: &SiteState) -> SiteState {
    SiteState {
        everywhere: old.everywhere.clone(),
        blocks: old.blocks,
        origin: old.origin.clone(),
        permissions: old.permissions.clone(),
        blocking: old.blocking,
        blocked: old.blocked,
        partially_cleared: old.partially_cleared,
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
