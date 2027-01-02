//! One ordinary profile, with card-owned views. No tab actor or account startup.
macro_rules! policy_step {
    ($step:literal) => {
        #[cfg(all(windows, feature = "measure"))]
        {
            static FIRST: std::sync::Once = std::sync::Once::new();
            FIRST.call_once(|| {
                if std::env::var_os("ZEPHIUM_MEASURE_PAIR").is_some() {
                    println!(concat!("MEASURE ", $step));
                }
            });
        }
    };
}

mod leaving;
pub mod outside;
mod pages;
mod pressure;
mod protection;
pub mod runs;
pub mod schedules;
mod search;
mod seed;
mod shutdown;
pub(crate) use shutdown::MAX_SHUTDOWN;
pub use shutdown::{ShutdownProgress, ShutdownStep, SHUTDOWN_WORK};
pub mod workflows;
pub use pages::*;
pub use search::*;
use seed::compile_elsewhere;
pub use seed::{
    compile_blocker_catalog, prepare_blocker_cache, BundledBlocker, COMPILE_BLOCKER,
    PREPARE_BLOCKER,
};

use crate::door::Product;
use crate::{blocker_service, profile, webext, ProfileDirectory, ShutdownOutcome};
use anyhow::{ensure, Context, Result};
use raw_window_handle::HasWindowHandle;
use std::{
    path::{Path, PathBuf},
    sync::{Arc, OnceLock, Weak},
    time::{Duration, Instant},
};
use tokio::sync::oneshot;
use zephium_blocker_service::ManagedBlocker;
use zephium_core::{
    blocker::{BlockerSitePreferences, ContentPolicyGeneration, PreparedBlockerSites},
    ids::ProfileId,
    ports::{blocker::*, engine::*, store::*},
    profiles::ProfileKind,
    runtime_security::RuntimeSecurityAdvisories,
    session::{PersistedProfile, SessionState},
};
pub use zephium_engine::EngineStorage;
use zephium_engine::{InitialUserContent, WebviewEngine};
pub use zephium_store::MediaStore;
use zephium_store::SqliteStore;

/// What a quit gives list work before leaving it behind: longer than the
/// compile helper has to be killed in.
const LIST_STOP: Duration = Duration::from_secs(1);

/// Created under the profile lock before the window can take edits. Only a
/// confirmed drain removes it. No user text or addresses go into this file.
pub struct SessionMarker(PathBuf);

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct SavedWindow {
    pub scope: zephium_core::product::Scope,
    pub slot: u8,
    pub camera: zephium_core::product::Camera,
    pub front: Option<zephium_core::ids::CardId>,
    pub screen: String,
    pub frame: [f32; 4],
    pub maximized: bool,
}

/// What the opening frame needs before the workspace is ready.
#[derive(Default)]
pub struct OpeningWindow {
    pub frame: Option<SavedWindow>,
    #[cfg(windows)]
    pub look: crate::settings::Settings,
}

impl SessionMarker {
    pub async fn finish(self) -> bool {
        tokio::task::spawn_blocking(move || std::fs::remove_file(self.0))
            .await
            .is_ok_and(|v| v.is_ok())
    }
}

pub struct Profile {
    saved: Vec<SavedWindow>,
    pub(crate) private: bool,
    shared_store: bool,
    owner: Option<ProfileId>,
    registration: crate::profiles::Registration,
    pub(crate) slots: Arc<std::sync::atomic::AtomicU32>,
    pub(crate) windows: tokio::sync::watch::Sender<
        Vec<(zephium_core::ids::WindowId, zephium_core::product::Scope)>,
    >,
    pub downloads: Arc<crate::downloads::Library>,
    pub(crate) updates: crate::updates::Control,
    pub migration: crate::migration::MigrationOwner,
    pub extensions: crate::extensions::ExtensionOwner,
    pub credentials: Arc<crate::credentials::CredentialOwner>,
    pub passwords: crate::passwords::PasswordOwner,
    pub(crate) system: crate::passwords::System,
    pub profiles: crate::profiles::ProfileOwner,
    retirement: crate::profiles::Native,
    pub bookmarks: crate::bookmarks::Bookmarks,
    pub looks: crate::looks::Looks,
    pub memory: crate::memory::Memories,
    pub(crate) zoom: Arc<crate::page_tools::Zoom>,
    pub settings: crate::settings::SettingsOwner,
    keys: Arc<crate::keymap::Keymap>,
    network: Arc<OnceLock<zephium_public_fetch::RouteSource>>,
    pub history: Arc<crate::history::History>,
    dir: ProfileDirectory,
    pub(crate) store: Arc<SqliteStore>,
    pub(crate) partition: Partition,
    validator: Arc<OnceLock<Weak<WebviewEngine>>>,
    /// Starts behind the window, once a first launch's cache is compiled.
    blocker: Arc<OnceLock<Arc<ManagedBlocker>>>,
    blocker_ready: tokio::sync::watch::Sender<bool>,
    pub(crate) lists: tokio::sync::watch::Sender<Arc<Option<crate::sites::Lists>>>,
    seed: Option<seed::Seed>,
    /// The binary dispatches the blocker helpers, see [`Profile::prepare_for_shell`].
    helper: bool,
    policy: tokio::sync::watch::Receiver<zephium_core::blocker::ProfileBlockerConfig>,
    sites: tokio::sync::watch::Receiver<Arc<BlockerSitePreferences>>,
    pub controls: crate::sites::Sites,
    permissions: tokio::sync::watch::Receiver<crate::sites::Catalog>,
    refusals: tokio::sync::watch::Receiver<crate::sites::Catalog>,
    product: Product,
    jobs: Arc<workflows::Jobs>,
    pub(crate) runs: Arc<runs::Book>,
    pub(crate) searches: Arc<Searches>,
    pub(crate) app_views: crate::contract::AppViews,
}

pub enum Event {
    Page(EngineEvent),
    Outside(outside::Permission),
    Pressure(MemoryPressure),
    Panel(zephium_core::ids::ItemId),
    /// Something about signing in came back for this page.
    SignIn(zephium_core::ids::ItemId),
    Expire,
    Downloads(ProfileId, zephium_core::downloads::DownloadResponse),
    ProfileFailed(ProfileId),
    Failed,
}

pub(crate) fn emit(tx: &async_channel::Sender<Event>, event: Event) {
    if tx.try_send(event).is_err() {
        tx.close();
    }
}

impl ProfileDirectory {
    pub fn throwaway() -> Result<(Self, tempfile::TempDir)> {
        Self::throwaway_in(&std::env::temp_dir())
    }

    pub(crate) fn throwaway_in(base: &Path) -> Result<(Self, tempfile::TempDir)> {
        let mut builder = tempfile::Builder::new();
        builder.prefix("zephium-two-");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            builder.permissions(std::fs::Permissions::from_mode(0o700));
        }
        let dir = builder.tempdir_in(base)?;
        #[cfg(windows)]
        crate::private_windows::keep_private(dir.path())?;
        Ok((Self::temporary(&dir)?, dir))
    }

    pub fn installed() -> Result<Self> {
        #[cfg(target_os = "macos")]
        let base = std::env::home_dir()
            .context("home")?
            .join("Library/Application Support");
        #[cfg(windows)]
        let base = PathBuf::from(std::env::var_os("LOCALAPPDATA").context("local data")?);
        Self::installed_in(base, crate::launch::identifier())
    }
    fn installed_in(base: PathBuf, id: &str) -> Result<Self> {
        ensure!(base.is_absolute(), "local data");
        Self::private(base.join(id))
    }
    pub(crate) fn private(path: PathBuf) -> Result<Self> {
        let builder = std::fs::DirBuilder::new();
        #[cfg(unix)]
        let builder = {
            use std::os::unix::fs::DirBuilderExt;
            let mut builder = builder;
            builder.mode(0o700);
            builder
        };
        if let Err(e) = builder.create(&path)
            && e.kind() != std::io::ErrorKind::AlreadyExists
        {
            return Err(e.into());
        }
        Self::open(path)
    }
}

pub(crate) fn load_permissions(
    store: &SqliteStore,
    profile: ProfileId,
) -> Result<zephium_core::permissions::PagePermissionCatalog> {
    let (send, recv) = std::sync::mpsc::channel();
    ensure!(store.load_page_permission_catalog(
        profile,
        Box::new(move |v| {
            let _ = send.send(v);
        })
    ));
    let PagePermissionCatalogLoadOutcome::Loaded(permissions) =
        recv.recv_timeout(Duration::from_secs(8))?
    else {
        anyhow::bail!("permission catalog")
    };
    Ok(permissions)
}

fn registry(
    store: &SqliteStore,
    layout: Option<oneshot::Sender<OpeningWindow>>,
) -> Result<(PersistedProfile, Vec<SavedWindow>)> {
    let mut load = store.load_session();
    if matches!(load, SessionLoad::Absent) {
        store.save_session(SessionState {
            profiles: vec![PersistedProfile {
                id: ProfileId::generate(),
                name: "Personal".into(),
                kind: ProfileKind::Named,
            }],
            ..Default::default()
        });
        ensure!(store.flush(), "profile registration");
        load = store.load_session();
    }
    let SessionLoad::Loaded { state, .. } = load else {
        anyhow::bail!("profile unavailable")
    };
    ensure!(
        !state.profiles.is_empty()
            && state.items.is_empty()
            && state.spaces.is_empty()
            && state
                .profiles
                .iter()
                .all(|p| p.kind != ProfileKind::Incognito),
        "foreign session"
    );
    let selected = crate::profiles::selected(store, &state).context("profile unavailable")?;
    let Some(layout) = layout else {
        return Ok((selected, Vec::new()));
    };
    let mut saved = Profile::saved_windows(store, &state.profiles);
    // Keep an explicit profile choice when it has a window. If every
    // window of it was closed, don't invent one on the next launch.
    if let Some(i) = saved.iter().position(|w| w.scope.profile == selected.id) {
        saved[..=i].rotate_right(1);
    }
    let initial = saved
        .first()
        .and_then(|w| state.profiles.iter().find(|p| p.id == w.scope.profile))
        .cloned()
        .unwrap_or(selected);
    let _ = layout.send(OpeningWindow {
        frame: saved.first().cloned(),
        #[cfg(windows)]
        // Only the profile owner can claim settings without a prefix.
        look: Profile::settings_prefix(store, initial.id, true)
            .map(|prefix| crate::settings::opening(store, initial.id, &prefix))
            .unwrap_or_default(),
    });
    Ok((initial, saved))
}

#[cfg(test)]
#[test]
#[ignore = "entry point for the windowless cold-start measurement"]
fn seed_helper() {
    if std::env::var_os("ZEPHIUM_SEED_ROOT").is_some() {
        prepare_blocker_cache(Default::default()).unwrap();
    }
}

impl Profile {
    /// Only call from a binary that dispatches PREPARE_BLOCKER before startup.
    /// On first launch the helper fills the cache while the profile opens.
    /// Windows also decodes the release record behind the opening window.
    pub async fn prepare_for_shell(
        dir: ProfileDirectory,
        layout: oneshot::Sender<OpeningWindow>,
    ) -> Result<Self> {
        // Cache presence is a hint only. The normal worker still validates
        // the entire record and falls back to authenticated sources.
        let seed = if dir
            .path
            .join(blocker_service::COMPILED_CACHE_DIRECTORY)
            .join("current.bin")
            .is_file()
        {
            None
        } else {
            let mut cmd = tokio::process::Command::new(std::env::current_exe()?);
            #[cfg(not(test))]
            cmd.arg(PREPARE_BLOCKER);
            #[cfg(test)]
            cmd.args(["--ignored", "--exact", "cards::seed_helper"]);
            #[cfg(windows)]
            cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW
            cmd.env("ZEPHIUM_SEED_ROOT", &dir.path)
                .stdin(std::process::Stdio::piped())
                .kill_on_drop(true);
            Some(cmd.spawn()?)
        };
        #[cfg(windows)]
        let seed = Some(seed::preload(dir.path.clone(), seed));
        let mut profile = match Self::prepare_inner(dir, None, None, Some(layout)).await {
            Ok(profile) => profile,
            Err(error) => {
                seed::stop_seed(seed).await;
                return Err(error);
            }
        };
        profile.seed = seed;
        profile.helper = true;
        Ok(profile)
    }

    /// Wait for the cache writer to release its lock. A miss still takes the
    /// selected catalog's normal compilation path.
    async fn seeded(seed: &mut Option<tokio::process::Child>) {
        let Some(child) = seed.as_mut() else { return };
        // Child::wait closes stdin. Keep the cancellation pipe open until exit.
        let _pipe = child.stdin.take();
        if !matches!(
            tokio::time::timeout(Duration::from_secs(90), child.wait()).await,
            Ok(Ok(status)) if status.success()
        ) {
            let _ = child.kill().await;
            eprintln!("Blocker cache preparation did not finish");
        }
    }

    fn blocker_start(
        &self,
    ) -> impl FnOnce(
        Option<blocker_service::Prepared>,
    ) -> Result<(Arc<ManagedBlocker>, Arc<PreparedBlockerSites>)>
           + Send
           + 'static {
        let root = self.dir.path.clone();
        let target = self.validator.clone();
        let started = self.blocker.clone();
        let stopping = self.jobs.stopping.subscribe();
        let ready = self.blocker_ready.clone();
        let sites = self.sites.borrow().clone();
        let elsewhere = self.helper.then(|| compile_elsewhere(root.clone()));
        move |prepared| {
            ensure!(!*stopping.borrow(), "profile closing");
            let blocker = blocker_service::start_with_updates(
                &root,
                Arc::new(move |rules, done| {
                    if let Some(engine) = target.get().and_then(Weak::upgrade) {
                        engine.validate_content_rules(rules, done)
                    }
                }),
                elsewhere,
                prepared,
            )?;
            let _ = started.set(blocker.clone());
            if *stopping.borrow() {
                blocker.stop_preparation();
                anyhow::bail!("profile closing");
            }
            ready.send_replace(true);
            let sites = blocker
                .prepare_site_preferences(&sites)
                .context("site policy")?;
            Ok((blocker, sites))
        }
    }

    pub fn take_site_data_notice(&self) -> Option<&'static str> {
        self.registration
            .profiles
            .fresh
            .swap(false, std::sync::atomic::Ordering::AcqRel)
            .then_some("Your 1.0 folder is gone, so sites will ask you to sign in again.")
    }

    pub async fn prepare(dir: ProfileDirectory) -> Result<Self> {
        Self::prepare_inner(dir, None, None, None).await
    }

    pub async fn private(&self, dir: ProfileDirectory) -> Result<Self> {
        ensure!(dir.temporary && !self.private);
        self.settings
            .latest()
            .value
            .checked_proxy()
            .map_err(anyhow::Error::msg)?;
        Self::prepare_inner(dir, None, Some(self), None).await
    }

    pub async fn named(&self, id: ProfileId) -> Result<Self> {
        ensure!(!self.private && id != self.id());
        Self::prepare_inner(
            ProfileDirectory {
                path: self.dir.path.clone(),
                temporary: self.dir.temporary,
                gate: None,
                legacy_source: self.dir.legacy_source.clone(),
            },
            Some((self.store.clone(), id, self.registration.profiles.clone())),
            None,
            None,
        )
        .await
    }

    fn settings_prefix(
        store: &SqliteStore,
        profile: ProfileId,
        shared_store: bool,
    ) -> crate::owner::Result<String> {
        let key = "profile.original";
        let id = profile.to_string();
        match store.app_setting_readback(key) {
            AppSettingReadback::Value(original) if original == id => Ok(String::new()),
            AppSettingReadback::Value(_) => Ok(format!("{id}.")),
            AppSettingReadback::Missing if !shared_store => {
                if !store.set_app_setting(key.into(), id.clone())
                    || !store.flush()
                    || store.app_setting_readback(key) != AppSettingReadback::Value(id)
                {
                    return Err("Couldn’t save settings.");
                }
                Ok(String::new())
            }
            AppSettingReadback::Missing | AppSettingReadback::Unavailable => {
                Err("Couldn’t read settings.")
            }
        }
    }

    fn from_registry(store: &SqliteStore, id: ProfileId) -> Result<PersistedProfile> {
        let SessionLoad::Loaded { state, .. } = store.load_session() else {
            anyhow::bail!("missing registry")
        };
        state
            .profiles
            .into_iter()
            .find(|p| p.id == id && p.kind != ProfileKind::Incognito)
            .context("unknown profile")
    }

    async fn prepare_inner(
        mut dir: ProfileDirectory,
        sibling: Option<(Arc<SqliteStore>, ProfileId, crate::profiles::OpenProfiles)>,
        owner: Option<&Self>,
        layout: Option<oneshot::Sender<OpeningWindow>>,
    ) -> Result<Self> {
        crate::network::install();
        let private = owner.is_some();
        let shared_store = sibling.is_some();
        let gate = dir.gate.take();
        let mut source = dir.legacy_source.clone();
        let (store, profile, registration, permissions, sites, config, saved, source) =
            tokio::task::spawn_blocking({
                let root = dir.path.clone();
                move || -> Result<_> {
                    let mut layout = layout;
                    // Each store reconciles its own media tree against its own records.
                    let (store, profile, registration, saved) = if let Some((store, id, open)) =
                        sibling
                    {
                        let registration = open.register(id).map_err(anyhow::Error::msg)?;
                        let selected = Self::from_registry(&store, id)?;
                        (store, selected, registration, Vec::new())
                    } else {
                        let store = Arc::new(if private {
                            SqliteStore::in_memory()?
                        } else {
                            ProfileDirectory::private(root.join("product"))?;
                            SqliteStore::open(&root)?
                        });
                        let open = crate::profiles::OpenProfiles::default();
                        if let Some(gate) = gate {
                            gate.acquire(|| {
                                if let Some(layout) = layout.take() {
                                    let _ = layout.send(OpeningWindow::default());
                                }
                            })?;
                            source = crate::migration::original_folder();
                            crate::migration::restore_shared(&store, source.as_deref(), &open);
                        }
                        let (profile, saved) = registry(&store, layout)?;
                        let registration = open.register(profile.id).map_err(anyhow::Error::msg)?;
                        (store, profile, registration, saved)
                    };
                    let permissions = load_permissions(&store, profile.id)?;
                    let (send, recv) = std::sync::mpsc::channel();
                    ensure!(store.load_profile_blocker_sites(
                        profile.id,
                        Box::new(move |v| {
                            let _ = send.send(v);
                        })
                    ));
                    let BlockerSiteLoadOutcome::Loaded(sites) =
                        recv.recv_timeout(Duration::from_secs(8))?
                    else {
                        anyhow::bail!("blocker sites")
                    };
                    let config =
                        crate::sites::config(&store, profile.id).map_err(anyhow::Error::msg)?;
                    Ok((
                        store,
                        profile,
                        registration,
                        Arc::new(permissions),
                        sites,
                        config,
                        saved,
                        source,
                    ))
                }
            })
            .await??;
        dir.legacy_source = source.clone();
        let partition = if dir.temporary {
            Partition::Ephemeral(profile.id)
        } else {
            Partition::Persistent(profile.id)
        };
        let path = dir.path.join("product");
        let product = if private {
            Product::private(path, profile.id).await
        } else {
            Product::open(
                dir.path.clone(),
                profile,
                matches!(partition, Partition::Persistent(_))
                    || (cfg!(all(debug_assertions, feature = "watch-check"))
                        && dir.temporary
                        && std::env::var("ZEPHIUM_CHECK_ONLY").as_deref() == Ok("watch")),
            )
            .await
        }
        .map_err(|_| anyhow::anyhow!("product database"))?;
        let validator = Arc::new(OnceLock::new());
        let retirement = crate::profiles::Native::default();
        let network = owner.map(|o| o.network.clone()).unwrap_or_default();
        let inherited = owner.map(|o| {
            (
                o.settings.following(crate::settings::Settings::private),
                o.keys.clone(),
            )
        });
        let system = crate::passwords::System::new(dir.temporary);
        let temporary = dir.temporary;
        let (settings, keys, zoom, profiles, own) = tokio::task::spawn_blocking({
            let root = dir.path.clone();
            let passwords = system.keys.clone();
            let store = store.clone();
            let validator = validator.clone();
            let retirement = retirement.clone();
            let open = registration.profiles.clone();
            let network = network.clone();
            move || {
                let profiles =
                    crate::profiles::new(store.clone(), partition.profile(), retirement, open, {
                        Box::new(move |gone| {
                            crate::passwords::forget(&root, gone, &*passwords)
                                && crate::looks::forget(&root, gone)
                                && (temporary
                                    || cfg!(test)
                                    || zephium_credentials::running_identity().is_none()
                                    || crate::settings::provider::edit(
                                        gone,
                                        crate::settings::provider::Edit::Remove,
                                    )
                                    .and_then(|_| crate::settings::services::forget(gone))
                                    .is_ok())
                        })
                    })?;
                if let Some((settings, keys)) = inherited {
                    return Ok((
                        settings,
                        keys,
                        Arc::new(crate::page_tools::levels(store, partition.profile())),
                        profiles,
                        String::new(),
                    ));
                }
                let prefix = Self::settings_prefix(&store, partition.profile(), shared_store)?;
                let own = prefix.clone();
                crate::settings::load_scoped(
                    store.clone(),
                    validator,
                    prefix,
                    partition.profile(),
                    network,
                )
                .map(|(settings, keys)| {
                    (
                        settings,
                        keys,
                        Arc::new(crate::page_tools::levels(store, partition.profile())),
                        profiles,
                        own,
                    )
                })
            }
        })
        .await?
        .map_err(anyhow::Error::msg)?;
        // A private window keeps its owner's network; the app follows the
        // original profile, or the first one opened.
        if !private {
            let routes = network.get_or_init(|| {
                zephium_public_fetch::RouteSource::new(&tokio::runtime::Handle::current())
            });
            if let Ok(proxy) = settings.latest().value.checked_proxy() {
                routes.set_app_proxy(proxy);
            }
            zephium_public_fetch::follow_for_app(routes, own.is_empty());
        }
        let blocker = Arc::new(OnceLock::new());
        let (policy_tx, policy) = tokio::sync::watch::channel(config);
        let grant = crate::sites::Permissions::new(permissions);
        let refusals = owner.map_or_else(|| grant.feed(true), |o| o.refusals.clone());
        let (sites_tx, sites) = tokio::sync::watch::channel(sites);
        let (policy, sites, permissions, controls) = if let Some(owner) = owner {
            (
                owner.policy.clone(),
                owner.sites.clone(),
                refusals.clone(),
                owner.controls.following(crate::sites::SiteState::private),
            )
        } else {
            (
                policy,
                sites,
                grant.feed(false),
                crate::sites::new(
                    policy_tx,
                    sites_tx,
                    store.clone(),
                    partition,
                    grant,
                    blocker.clone(),
                    validator.clone(),
                ),
            )
        };
        let profile = Self {
            private,
            owner: owner.map(Self::id),
            shared_store,
            saved,
            slots: Default::default(),
            windows: tokio::sync::watch::channel(Vec::new()).0,
            migration: crate::migration::installed(
                &dir,
                source,
                store.clone(),
                &profiles,
                &settings,
            ),
            downloads: Arc::new(crate::downloads::Library::new(
                retirement.clone(),
                partition,
                store.clone(),
            )),
            updates: Default::default(),
            retirement,
            extensions: crate::extensions::new(&dir.path, partition, validator.clone()),
            registration,
            policy,
            controls,
            bookmarks: crate::bookmarks::new(store.clone(), partition.profile()),
            looks: {
                let engine = validator.clone();
                let id = partition.profile();
                crate::looks::new(
                    (!private).then(|| crate::looks::file(&dir.path, id)),
                    Box::new(move |site, css| {
                        use zephium_core::ports::engine::Engine as _;
                        if let Some(engine) = engine.get().and_then(Weak::upgrade) {
                            engine.set_page_style(id, site.to_owned(), css);
                        }
                    }),
                )
            },
            memory: crate::memory::new(store.clone(), product.clone(), &own, private),
            jobs: Arc::new(workflows::Jobs::new(settings.feed())),
            settings,
            keys,
            network,
            zoom: zoom.clone(),
            profiles,
            credentials: Arc::new(crate::credentials::CredentialOwner::new()),
            passwords: crate::passwords::new(&dir.path, partition.profile(), system.keys.clone()),
            system,
            history: Arc::new(crate::history::History::new(
                store.clone(),
                partition.profile(),
                private,
                product.clone(),
                Arc::downgrade(&zoom),
            )),
            dir,
            store,
            partition,
            product,
            runs: Default::default(),
            searches: Default::default(),
            app_views: Default::default(),
            validator,
            blocker,
            blocker_ready: tokio::sync::watch::channel(false).0,
            lists: tokio::sync::watch::channel(Arc::new(None)).0,
            seed: None,
            helper: false,
            permissions,
            refusals,
            sites,
        };
        if !profile.private {
            let hands = runs::hands::Hands::new(&profile);
            let _ = profile.runs.hands.set(Arc::new(hands));
        }
        Ok(profile)
    }
    pub async fn begin_session(&self) -> Result<(SessionMarker, bool)> {
        ensure!(!self.private);
        let file = self.dir.path.join(format!(".session-{}", self.id()));
        let session = tokio::task::spawn_blocking(move || -> Result<_> {
            let interrupted = match std::fs::File::create_new(&file) {
                Ok(f) => {
                    if let Err(error) = f.sync_all() {
                        drop(f);
                        let _ = std::fs::remove_file(&file);
                        return Err(error.into());
                    }
                    false
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                    ensure!(
                        std::fs::symlink_metadata(&file)?.is_file(),
                        "session marker"
                    );
                    true
                }
                Err(e) => return Err(e.into()),
            };
            Ok((SessionMarker(file), interrupted))
        })
        .await??;
        if session.1 {
            runs::recover(&self.product, self.id())
                .await
                .map_err(|_| anyhow::anyhow!("Could not restore paused runs"))?;
        }
        Ok(session)
    }

    pub async fn close(self) -> bool {
        self.close_until(
            Instant::now() + Duration::from_secs(8),
            std::future::ready(true),
            ShutdownProgress::default(),
        )
        .await
    }
    async fn close_until(
        self,
        deadline: Instant,
        engine: impl Future<Output = bool>,
        progress: ShutdownProgress,
    ) -> bool {
        progress.enter(ShutdownStep::Jobs);
        seed::stop_seed(self.seed).await;
        self.searches.shutdown().await;
        progress.enter(ShutdownStep::Migration);
        let migration = tokio::time::timeout_at(deadline.into(), self.migration.drain())
            .await
            .unwrap_or(false);
        progress.check(migration);
        progress.enter(ShutdownStep::History);
        let drained = if let Some(history) = Arc::into_inner(self.history) {
            tokio::time::timeout_at(deadline.into(), history.drain())
                .await
                .unwrap_or(false)
        } else {
            false
        };
        progress.check(drained);
        progress.enter(ShutdownStep::Services);
        let drained = tokio::time::timeout_at(deadline.into(), async {
            let (a, b, c, d, e, f, g, h) = tokio::join!(
                async {
                    if let Some(d) = Arc::into_inner(self.downloads) {
                        d.drain().await
                    } else {
                        false
                    }
                },
                self.bookmarks.drain(),
                self.settings.drain(),
                self.controls.drain(),
                self.profiles.drain(),
                self.extensions.drain(),
                self.passwords.drain(),
                self.looks.drain()
            );
            progress.check(a && b && c && d && e && f && g && h);
            progress.enter(ShutdownStep::Zoom);
            let z = if let Some(z) = Arc::into_inner(self.zoom) {
                z.drain().await
            } else {
                false
            };
            a && b && c && d && e && f && g && h && z
        })
        .await
        .unwrap_or(false)
            && drained;
        progress.check(migration && drained);
        // Native settings and the download picker need the engine until their
        // final receipts settle. Its callbacks still need the store on shutdown.
        let engine_stopped = progress.stop_engine(deadline, engine).await;
        progress.check(engine_stopped);
        let deadline = progress.deadline(deadline);
        progress.enter(ShutdownStep::Product);
        let product = progress.check(self.product.close().await.is_ok());
        let stopped = tokio::task::spawn_blocking(move || {
            progress.enter(ShutdownStep::Store);
            let store = if self.shared_store {
                StoreShutdownOutcome::Clean
            } else {
                self.store.shutdown_until(deadline)
            };
            let stored = progress.check(store == StoreShutdownOutcome::Clean);
            // Last, and only briefly: every list can be made again and its
            // files are replaced whole, while the system's list compiler cannot
            // be stopped. What is still busy ends with the process.
            if let Some(blocker) = self
                .blocker
                .get()
                .filter(|_| !self.shared_store && !self.private)
            {
                progress.enter(ShutdownStep::Protection);
                // Ahead of the deadline, so the watchdog cannot end a saved quit.
                let until = (Instant::now() + LIST_STOP).min(deadline - LIST_STOP);
                if blocker.shutdown_until(until) != BlockerShutdownOutcome::Clean {
                    eprintln!("blocker: list work left unfinished; the next start does it again");
                }
            }
            stored
        })
        .await
        .unwrap_or(false);
        migration && drained && engine_stopped && product && stopped
    }
    #[cfg(test)]
    pub(crate) async fn fixture_with_layout(dir: ProfileDirectory) -> Result<Self> {
        Self::prepare_inner(dir, None, None, Some(oneshot::channel().0)).await
    }

    #[cfg(test)]
    pub(crate) fn fixture_store(&self) -> Arc<SqliteStore> {
        self.store.clone()
    }
    pub(crate) fn saved_windows(
        store: &SqliteStore,
        profiles: &[PersistedProfile],
    ) -> Vec<SavedWindow> {
        let mut rows: Vec<SavedWindow> = store
            .app_setting("session.windows")
            .filter(|v| v.len() <= 64 * 1024)
            .and_then(|v| serde_json::from_str(&v).ok())
            .unwrap_or_default();
        let mut seen = std::collections::HashSet::new();
        rows.retain(|row| {
            row.slot < 32
                && row.screen.len() <= 64
                && profiles.iter().any(|p| p.id == row.scope.profile)
                && seen.insert((row.scope.profile, row.slot))
        });
        rows.truncate(32);
        rows
    }
    /// The person's own keys, the same from every profile.
    pub fn own_keys(&self) -> crate::own_keys::OwnKeys {
        crate::own_keys::OwnKeys::new(&self.store)
    }
    pub fn folders(&self) -> crate::folders::Folders {
        crate::folders::Folders::new(&self.store)
    }
    #[cfg(windows)]
    pub fn explained_ready_icon(&self) -> bool {
        self.store.app_setting("windows.ready.explained").as_deref() == Some("1")
    }

    #[cfg(windows)]
    pub fn remember_ready_icon(&self) -> tokio::task::JoinHandle<bool> {
        let store = self.store.clone();
        tokio::task::spawn_blocking(move || {
            store.set_app_setting("windows.ready.explained".into(), "1".into()) && store.flush()
        })
    }
    pub fn take_windows(&mut self) -> Vec<SavedWindow> {
        std::mem::take(&mut self.saved)
    }
    pub fn save_windows(&self, windows: Vec<SavedWindow>) -> tokio::task::JoinHandle<bool> {
        self.window_save(windows)()
    }

    /// Prepare a store write without retaining the UI-owned profile.
    pub fn window_save(
        &self,
        windows: Vec<SavedWindow>,
    ) -> impl FnOnce() -> tokio::task::JoinHandle<bool> + Send + use<> {
        let store = self.store.clone();
        let allowed = !self.private && windows.len() <= 32;
        move || {
            tokio::task::spawn_blocking(move || {
                allowed
                    && serde_json::to_string(&windows).is_ok_and(|value| {
                        store.set_app_setting("session.windows".into(), value) && store.flush()
                    })
            })
        }
    }
    fn register_network(&self, engine: &WebviewEngine) -> Result<Partition> {
        self.settings
            .latest()
            .value
            .page_languages(engine, self.id());
        let proxy = self
            .settings
            .latest()
            .value
            .checked_proxy()
            .map_err(anyhow::Error::msg)?;
        engine
            .public_card_partition(self.id(), self.owner, proxy)
            .context(crate::settings::PROXY_ERROR)
    }

    pub fn owner_id(&self) -> ProfileId {
        self.owner.unwrap_or_else(|| self.id())
    }
    /// It is thrown away with its window.
    pub fn temporary(&self) -> bool {
        self.dir.temporary
    }
    pub fn id(&self) -> ProfileId {
        self.partition.profile()
    }
    pub fn fixture(&self) -> Option<crate::door::Fixture> {
        (self.dir.temporary && !self.private).then(|| crate::door::Fixture(self.product()))
    }
    pub(crate) fn product(&self) -> Product {
        self.product.clone()
    }
    pub fn media(&self) -> MediaStore {
        MediaStore::new(self.dir.path.join("product").join("media"))
    }
}

pub(crate) fn sensitive_page(url: &str) -> bool {
    #[cfg(debug_assertions)]
    if zephium_engine::page_reader::camera_page(url) {
        return false;
    }
    zephium_product::sites::site_of(url)
        .is_none_or(|site| zephium_product::sites::is_sensitive(&site))
}

type SharedBlocker = (
    Arc<OnceLock<Arc<ManagedBlocker>>>,
    tokio::sync::watch::Receiver<bool>,
);
type ProfileRoute = (
    runs::Presentation,
    Weak<crate::downloads::Library>,
    HiddenReads,
);
struct Routes {
    private_root: PathBuf,
    private_stop: Arc<dyn Fn() + Send + Sync>,
    profiles: std::sync::Mutex<std::collections::HashMap<ProfileId, ProfileRoute>>,
    active: std::sync::Mutex<Option<ProfileId>>,
}
pub struct CardHost {
    #[cfg(windows)]
    devices: std::cell::RefCell<Option<tokio::task::JoinHandle<()>>>,
    #[cfg(windows)]
    devices_ready: Arc<std::sync::atomic::AtomicBool>,
    #[cfg(windows)]
    private_close: std::cell::OnceCell<zephium_engine::PrivateClose>,
    admission: tokio::sync::watch::Sender<Option<bool>>,
    routes: Arc<Routes>,
    primary: bool,
    tx: async_channel::Sender<Event>,
    template: std::cell::RefCell<CardPages>,
    pub downloads: Arc<crate::downloads::Library>,
    profile: Profile,
    engine: Arc<WebviewEngine>,
    outside: Option<outside::Owner>,
    pressure: Option<tokio::task::JoinHandle<()>>,
    schedules: Option<tokio::task::JoinHandle<()>>,
    /// Newer versions of the extensions from the store.
    updates: Option<tokio::task::JoinHandle<()>>,
    watches: Option<tokio::task::JoinHandle<()>>,
    /// What was done on a canvas long ago gets shorter.
    folds: Option<tokio::task::JoinHandle<()>>,
    startup: tokio::task::JoinHandle<()>,
    search: Search,
}

async fn wait_for_admission(mut state: tokio::sync::watch::Receiver<Option<bool>>) -> Result<()> {
    let admitted =
        tokio::time::timeout(Duration::from_secs(90), state.wait_for(Option::is_some)).await??;
    ensure!(*admitted == Some(true), "Page protection unavailable");
    Ok(())
}

#[cfg(test)]
#[tokio::test(start_paused = true)]
async fn early_page_waits_and_fails_closed() {
    let (policy, state) = tokio::sync::watch::channel(None);
    let waiting = tokio::spawn(wait_for_admission(state.clone()));
    tokio::task::yield_now().await;
    assert!(!waiting.is_finished());
    policy.send_replace(Some(true));
    assert!(waiting.await.unwrap().is_ok());
    policy.send_replace(Some(false));
    assert!(wait_for_admission(state.clone()).await.is_err());
    policy.send_replace(None);
    assert!(wait_for_admission(state.clone()).await.is_err());
    drop(policy);
    assert!(wait_for_admission(state).await.is_err());
}

/// A failed or cancelled open also retires its scratch directory.
pub struct PrivateDirectory(Option<zephium_engine::PrivateScratch>);

impl PrivateDirectory {
    pub fn close(mut self) -> std::io::Result<()> {
        self.0
            .take()
            .map_or(Ok(()), zephium_engine::PrivateScratch::close)
    }
}

impl Drop for PrivateDirectory {
    fn drop(&mut self) {
        if let Some(dir) = self.0.take()
            && let Ok(runtime) = tokio::runtime::Handle::try_current()
        {
            runtime.spawn_blocking(move || dir.close());
        }
    }
}

impl CardHost {
    /// Keep a private window's scratch files with this launch's disposable
    /// data so an interrupted close leaves them for the same startup sweep.
    pub async fn private_directory(&self) -> Result<(ProfileDirectory, PrivateDirectory)> {
        let root = self.routes.private_root.clone();
        tokio::task::spawn_blocking(move || {
            let scratch = zephium_engine::PrivateScratch::create(&root)?;
            let path = scratch.path().to_owned();
            let guard = PrivateDirectory(Some(scratch));
            #[cfg(windows)]
            crate::private_windows::keep_private(&path)?;
            let mut profile = ProfileDirectory::open(path.clone())?;
            ensure!(profile.path == path, "private directory changed");
            profile.temporary = true;
            Ok((profile, guard))
        })
        .await?
    }

    pub fn profile(&self) -> &Profile {
        &self.profile
    }
    pub fn start(
        profile: Profile,
        window: &dyn HasWindowHandle,
        dispatch: MainThreadDispatch,
        advisories: RuntimeSecurityAdvisories,
        storage: EngineStorage,
        private_stop: Arc<dyn Fn() + Send + Sync>,
    ) -> Result<(Self, async_channel::Receiver<Event>)> {
        ensure!(!profile.private);
        profile.migration.notice();
        let (tx, rx) = async_channel::bounded(1024);
        let sink = tx.clone();
        let hidden = HiddenReads::default();
        let routes = Arc::new(Routes {
            private_root: storage.private_root().to_owned(),
            private_stop,
            profiles: Default::default(),
            active: Default::default(),
        });
        let reads = routes.clone();
        let mut engine = zephium_engine::install_prepared(
            window.window_handle()?.as_raw(),
            dispatch,
            storage.with_shared_stores(profile.registration.profiles.shared.clone()),
            advisories,
            InitialUserContent::new(
                UserContentGeneration::new(1).context("generation")?,
                UserContent {
                    scripts: vec![],
                    styles: profile::initial_styles(),
                },
            ),
            move |event| {
                if !reads
                    .profiles
                    .lock()
                    .is_ok_and(|m| m.values().any(|(_, _, h)| h.route(&event)))
                {
                    emit(&sink, Event::Page(event))
                }
            },
            |_| {
                eprintln!("Native page security boundary failed");
                std::process::abort()
            },
        )
        .map_err(anyhow::Error::msg)?;
        let visible = runs::Presentation::default();
        ensure!(profile
            .jobs
            .actions
            .set(Arc::new(crate::door::Native::new(
                &mut engine,
                visible.clone()
            )))
            .is_ok());
        let engine = Arc::new(engine);

        let libraries = routes.clone();
        ensure!(
            engine.initialize_downloads(profile.store.clone(), move |p| {
                if let Some(library) = libraries
                    .profiles
                    .lock()
                    .ok()
                    .and_then(|m| m.get(&p)?.1.upgrade())
                {
                    library.changed();
                }
            })
        );
        let touched = routes.clone();
        engine.set_page_reader(Some(zephium_engine::page_reader::PageReaderPolicy {
            sensitive: Arc::new(sensitive_page),
            human_input: Arc::new(move |item| {
                if let Ok(owners) = touched.profiles.lock() {
                    for (visible, _, _) in owners.values() {
                        visible.touched(item)
                    }
                }
            }),
        }));
        let (send, panels) = async_channel::bounded(1);
        let notify = tx.clone();
        ensure!(zephium_engine::panels::on_panel(move |request| {
            let item = request.item;
            if send.try_send(request).is_ok() {
                emit(&notify, Event::Panel(item))
            }
        }));
        let public = profile.register_network(&engine)?;
        if profile.dir.temporary && !profile.private {
            engine.name_temporary_reader(profile.partition);
        }
        let template = CardPages::new(
            engine.clone(),
            &profile,
            panels,
            public,
            visible,
            Arc::downgrade(&profile.downloads),
        );
        Ok((
            Self::mount(profile, template, hidden, routes, tx, None)?,
            rx,
        ))
    }
    pub fn join(&self, profile: Profile) -> Result<Self> {
        let visible = runs::Presentation::default();
        ensure!(
            self.primary
                && !self
                    .routes
                    .profiles
                    .lock()
                    .map_err(|_| anyhow::anyhow!("registry"))?
                    .contains_key(&profile.id())
        );
        if !profile.private {
            let native = self.profile.jobs.actions.get().context("profile actions")?;
            ensure!(profile
                .jobs
                .actions
                .set(Arc::new(native.for_profile(visible.clone())))
                .is_ok());
        }
        let public = profile.register_network(&self.engine)?;
        let template = CardPages::new(
            self.engine.clone(),
            &profile,
            self.template.borrow().panels.clone(),
            public,
            visible,
            Arc::downgrade(&profile.downloads),
        );
        Self::mount(
            profile,
            template,
            HiddenReads::default(),
            self.routes.clone(),
            self.tx.clone(),
            Some((
                self.profile.blocker.clone(),
                self.profile.blocker_ready.subscribe(),
            )),
        )
    }
    pub fn pages(&self) -> CardPages {
        let t = self.template.borrow();
        let mut pages = CardPages::new(
            self.engine.clone(),
            &self.profile,
            t.panels.clone(),
            t.public,
            t.visible.clone(),
            Arc::downgrade(&self.downloads),
        );
        pages.ready = t.ready.clone();
        pages.follow_passwords(&self.tx);
        pages
    }
    pub fn failed(&self) -> bool {
        *self.admission.borrow() == Some(false)
    }
    pub fn fail_partition(&self, id: ProfileId) -> bool {
        let pages = self.template.borrow();
        if self.profile.id() != id && pages.public.profile() != id {
            return false;
        }
        pages
            .ready
            .store(false, std::sync::atomic::Ordering::Release);
        self.admission.send_replace(Some(false));
        true
    }
    pub fn policy(
        &self,
        profile: ProfileId,
        requested: ContentPolicyGeneration,
        settlement: ContentRuleSettlement,
    ) -> Option<bool> {
        let mut t = self.template.borrow_mut();
        if profile != self.profile.id() && profile != t.public.profile() {
            return None;
        }
        // The native profile can only be reached after policy is installed.
        // Hold its first receipt until saved device decisions have moved.
        #[cfg(windows)]
        if *self.profile.jobs.stopping.borrow() {
            return Some(false);
        }
        #[cfg(windows)]
        if profile == self.profile.id()
            && !self
                .devices_ready
                .load(std::sync::atomic::Ordering::Acquire)
            && matches!(settlement,ContentRuleSettlement::Applied{ generation } if generation == requested)
        {
            let mut task = self.devices.borrow_mut();
            if task.is_none() {
                let mut stopping = self.profile.jobs.stopping.subscribe();
                let Ok(receipt) = self
                    .profile
                    .controls
                    .ask(crate::sites::SiteAsk::TakeDevices(stopping.clone()))
                else {
                    return Some(false);
                };
                let ready = self.devices_ready.clone();
                let tx = self.tx.clone();
                *task = Some(tokio::spawn(async move {
                    tokio::select! {
                        biased;
                        _=stopping.wait_for(|v| *v)=>{},
                        result=receipt=>{
                            if matches!(result,Ok(Ok(_))) {
                                ready.store(true,std::sync::atomic::Ordering::Release);
                                emit(&tx,Event::Page(EngineEvent::ContentRulesSettled{profile,requested,settlement}));
                            } else { emit(&tx,Event::ProfileFailed(profile)); }
                        }
                    }
                }));
            }
            return Some(true);
        }
        let ok = !self.failed() && t.policy(profile, requested, settlement);
        if !ok || t.ready() {
            self.admission.send_replace(Some(ok));
        }
        Some(ok)
    }
    pub fn reject_unowned(&self, event: &EngineEvent) {
        self.template.borrow_mut().observe(event);
    }
    pub fn reject_panel(&self) {
        self.template.borrow_mut().panel();
    }
    pub fn parent(&self, window: &dyn HasWindowHandle) -> bool {
        self.engine.set_parent(window)
    }
    #[cfg(windows)]
    pub fn set_memory_pressure(&self, level: MemoryPressure) {
        self.engine.set_memory_pressure(level);
    }
    #[cfg(windows)]
    pub fn running_downloads(&self) -> Option<Vec<(ProfileId, zephium_core::ids::DownloadId)>> {
        self.engine.running_downloads()
    }
    #[cfg(windows)]
    pub fn background_downloads(&self, parent: isize, changed: impl Fn() + Send + 'static) -> bool {
        self.engine.background_downloads(parent, changed)
    }
    #[cfg(windows)]
    pub fn release_windowless_views(&self, current: Arc<WindowlessRelease>) -> bool {
        // A close during initial protection must follow extension restore.
        // The policy receipts will give the desktop another turn.
        self.admission.borrow().is_some() && self.engine.release_windowless_views(current)
    }

    #[cfg(windows)]
    pub async fn restore_extensions(&self) -> Result<()> {
        let profile = self.profile.id();
        let dir = self.profile.dir.path.clone();
        let engine = self.engine.clone();
        let failures = tokio::task::spawn_blocking(move || {
            webext::WebExtensions::new(&dir).restore_cards(profile, &engine)
        })
        .await?;
        for (install, why) in failures {
            emit(
                &self.tx,
                Event::Page(EngineEvent::WebExtensionSettled {
                    profile,
                    install,
                    result: Err(why),
                }),
            );
        }
        Ok(())
    }
    pub fn private(&self) -> bool {
        self.profile.private
    }
    pub fn activate(&self) {
        if let Ok(mut active) = self.routes.active.lock() {
            *active = Some(self.profile.owner.unwrap_or_else(|| self.profile.id()));
        }
        self.profile.keys.refresh_tables();
    }
    fn mount(
        mut profile: Profile,
        mut template: CardPages,
        hidden: HiddenReads,
        routes: Arc<Routes>,
        tx: async_channel::Sender<Event>,
        shared: Option<SharedBlocker>,
    ) -> Result<Self> {
        let primary = shared.is_none();
        let engine = template.engine();
        let public = template.public;
        let visible = template.visible.clone();
        let id = profile.id();
        let downloads = profile.downloads.clone();
        ensure!(profile.validator.set(Arc::downgrade(&engine)).is_ok());
        ensure!(profile
            .retirement
            .set((Arc::downgrade(&engine), tx.clone()))
            .is_ok());
        let weak = Arc::downgrade(&engine);
        let focused = routes.clone();
        if primary && let Ok(mut active) = routes.active.lock() {
            *active = Some(id);
        }
        if !profile.private {
            profile.keys.attach_engine(Box::new(move |keys| {
                if focused.active.lock().is_ok_and(|v| *v == Some(id))
                    && let Some(engine) = weak.upgrade()
                {
                    engine.set_shortcuts(keys)
                }
            }));
        }
        let mut registry = routes
            .profiles
            .lock()
            .map_err(|_| anyhow::anyhow!("registry"))?;
        registry.insert(
            id,
            (visible.clone(), Arc::downgrade(&downloads), hidden.clone()),
        );
        drop(registry);
        engine.prepare_profile(profile.partition);
        for (site, css) in profile.looks.latest().value.sheets() {
            use zephium_core::ports::engine::Engine as _;
            engine.set_page_style(id, site, css);
        }
        template.follow_passwords(&tx);
        let admission = tokio::sync::watch::channel(None).0;
        let search = Search::new(
            &profile,
            template.icons.routes.clone(),
            hidden,
            visible.clone(),
            engine.clone(),
            template.ready.clone(),
            admission.subscribe(),
        );
        let outside = (primary && !profile.private)
            .then(|| outside::Owner::start(&profile, engine.clone(), visible, tx.clone()));
        let schedules = (!profile.private).then(|| {
            schedules::start(
                &profile,
                engine.clone(),
                template.ready.clone(),
                outside.as_ref().map(|o| o.outside.clone()),
            )
        });
        let updates = (!profile.private && !profile.dir.temporary)
            .then(|| crate::extensions::keep_current(&profile.dir.path, id, &profile.extensions));
        let mut settings = profile.settings.feed();
        tokio::spawn(async move {
            while settings.changed().await.is_ok() {
                crate::moments::look_again(Duration::ZERO);
            }
        });
        let watches = crate::watching::start(
            &profile,
            &template,
            search.clone().anonymous(public),
            public,
            profile.jobs.stopping.subscribe(),
        );
        let folds = (!profile.private).then(|| tokio::spawn(profile.product().folds()));
        let pressure = primary.then(|| tokio::spawn(pressure::monitor(tx.clone())));
        let mut shutdown = profile.jobs.stopping.subscribe();
        let startup = tokio::spawn({
            let admitted = admission.clone();
            let private = profile.private;
            let store = profile.store.clone();
            let dir = (!profile.private).then(|| profile.dir.path.clone());
            let engine = engine.clone();
            let notify = tx.clone();
            let policy = profile.policy.clone();
            let lists = profile.lists.clone();
            let asking = profile.sites.clone();
            let mut changes = profile.sites.clone();
            let sites = changes.borrow_and_update().clone();
            let seed = profile.seed.take();
            let start = profile.blocker_start();
            let mut shared = shared;
            let local = profile.blocker.clone();
            async move {
                if let Some((_, ready)) = &mut shared {
                    tokio::select! {
                        result=ready.wait_for(|v|*v)=>if result.is_err(){return},
                        _=shutdown.wait_for(|v|*v)=>return,
                    }
                }
                let blocker = protection::Supply {
                    seed,
                    start: move |prepared| {
                        if let Some((shared, _)) = shared {
                            let blocker = shared.get().context("policy unavailable")?.clone();
                            let _ = local.set(blocker.clone());
                            let sites = blocker
                                .prepare_site_preferences(&sites)
                                .context("site policy")?;
                            Ok((blocker, sites))
                        } else {
                            start(prepared)
                        }
                    },
                    policy,
                    lists,
                    asking,
                    notify: notify.clone(),
                };
                if protection::protect(
                    [id, public.profile()],
                    store,
                    dir,
                    engine,
                    private.then_some(changes),
                    blocker,
                    &mut shutdown,
                )
                .await
                .is_err()
                    && !*shutdown.borrow()
                {
                    admitted.send_replace(Some(false));
                    emit(&notify, Event::ProfileFailed(id))
                }
            }
        });
        Ok(Self {
            #[cfg(windows)]
            devices: Default::default(),
            #[cfg(windows)]
            devices_ready: Arc::new(std::sync::atomic::AtomicBool::new(
                profile.private || profile.dir.temporary,
            )),
            #[cfg(windows)]
            private_close: Default::default(),
            admission,
            primary,
            tx,
            template: std::cell::RefCell::new(template),
            routes,
            downloads,
            profile,
            engine,
            startup,
            pressure,
            schedules,
            updates,
            watches,
            folds,
            outside,
            search,
        })
    }
    pub fn outside(&self) -> Option<outside::Outside> {
        self.outside.as_ref().map(|owner| owner.outside.clone())
    }
    pub fn search(&self) -> Search {
        self.search.clone()
    }
    /// A site's icon as it was kept, 32 pixels wide, for a place without a
    /// window. The site is never asked.
    pub fn stored_icon(&self, url: String) -> impl Future<Output = Option<Vec<u8>>> + use<> {
        let icons = self.template.borrow().icons.clone();
        async move { icons.stored(&url).await }
    }

    #[cfg(windows)]
    pub fn watch_private_close(&self, stop: Arc<dyn Fn() + Send + Sync>) {
        if self.profile.private && !self.primary {
            self.private_close.get_or_init(|| {
                let profiles = [self.profile.id(), self.template.borrow().public.profile()];
                self.engine.watch_private_close(profiles, stop)
            });
        }
    }

    pub fn begin_shutdown(&self) {
        self.profile.jobs.stopping.send_replace(true);
        #[cfg(windows)]
        if let Some(task) = self.devices.borrow().as_ref() {
            task.abort();
        }
        if !self.profile.private
            && !self.profile.shared_store
            && let Some(blocker) = self.profile.blocker.get()
        {
            blocker.stop_preparation();
        }
    }

    pub async fn shutdown(self, deadline: Instant) -> ShutdownOutcome {
        self.shutdown_with_progress(deadline, ShutdownProgress::default())
            .await
    }

    pub async fn shutdown_with_progress(
        self,
        deadline: Instant,
        progress: ShutdownProgress,
    ) -> ShutdownOutcome {
        self.begin_shutdown();
        progress.enter(ShutdownStep::Jobs);
        if let Some(task) = self.pressure {
            task.abort();
        }
        if let Some(task) = self.updates {
            task.abort();
        }
        if let Some(task) = self.folds {
            task.abort();
        }
        if let Some(task) = self.schedules {
            task.abort();
        }
        if let Ok(mut routes) = self.routes.profiles.lock() {
            routes.remove(&self.profile.id());
        }
        let public = self.template.borrow().public.profile();
        drop(self.template);
        if let Some(task) = self.watches {
            task.abort();
            let _ = task.await;
        }
        self.profile.searches.shutdown().await;
        self.search.stop();
        let (jobs, outside) = tokio::join!(self.profile.jobs.shutdown(), async {
            match self.outside {
                Some(owner) => owner.join().await,
                None => true,
            }
        });
        drop(self.downloads);
        if self.primary {
            self.engine.set_page_reader(None);
        }
        #[cfg(windows)]
        if let Some(task) = self.devices.into_inner() {
            let _ = task.await;
        }
        let started = self.startup.await.is_ok();
        progress.check(jobs && outside && started);

        self.engine.forget_profile_proxy(self.profile.id(), public);
        let mut erased = true;
        // The shared engine outlives a joined profile. Retire its disposable
        // public views too, keeping the named profile's persistent data.
        if !self.primary {
            progress.enter(ShutdownStep::Erasure);
            let private = self.profile.private.then_some(self.profile.id());
            // Both partitions belong to the same closing window. Start both
            // clocks before waiting for either browser to leave.
            let mut replies = Vec::with_capacity(2);
            for id in private.into_iter().chain([public]) {
                let (send, receive) = oneshot::channel();
                let done = Box::new(move |result| {
                    let _ = send.send(result);
                });
                if self.profile.private {
                    #[cfg(windows)]
                    if let Some(close) = self.private_close.get() {
                        self.engine.erase_watched_profile(id, done, close);
                        replies.push(receive);
                        continue;
                    }
                    self.engine.erase_private_profile_data(
                        id,
                        done,
                        self.routes.private_stop.clone(),
                    );
                } else {
                    self.engine.erase_profile_data(id, done);
                }
                replies.push(receive);
            }
            for receive in replies {
                erased &= matches!(
                    tokio::time::timeout_at(deadline.into(), receive).await,
                    Ok(Ok(ProfileDataErasureOutcome::Verified))
                );
            }
        }
        progress.check(erased);
        let watch = progress.clone();
        let engine = self.primary.then_some(self.engine);
        let stop = async move {
            let Some(engine) = engine else { return true };
            let (send, recv) = oneshot::channel();
            engine.shutdown_with_process_wait(
                Box::new(move |ok| {
                    let _ = send.send(ok);
                }),
                move |milestone| watch.milestone(deadline, milestone),
            );
            recv.await.unwrap_or(false)
        };
        let stopped = self.profile.close_until(deadline, stop, progress).await;
        if erased && jobs && outside && started && stopped {
            ShutdownOutcome::Clean
        } else {
            ShutdownOutcome::Unclean
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_quit_leaves_a_compile_it_cannot_stop_and_keeps_what_was_saved() {
        let (dir, root) = ProfileDirectory::throwaway().unwrap();
        let cache = dir.path.join(blocker_service::COMPILED_CACHE_DIRECTORY);
        let profile = Profile::prepare(dir).await.unwrap();
        let (marker, _) = profile.begin_session().await.unwrap();
        let url = "https://example.org/";
        let add = crate::bookmarks::BookmarkAsk::Add {
            parent: None,
            title: String::new(),
            url: url.into(),
        };
        profile.bookmarks.ask(add).unwrap().await.unwrap().unwrap();
        let (entered_tx, entered) = std::sync::mpsc::sync_channel(1);
        let (release, held) = std::sync::mpsc::channel::<()>();
        let held = std::sync::Mutex::new(held);
        // The system's compiler: it takes no notice of the quit.
        let blocker = blocker_service::start_held(
            &cache,
            Arc::new(move |_| {
                let _ = entered_tx.send(());
                let _ = held.lock().unwrap().recv();
                false
            }),
        )
        .unwrap();
        let compile = |blocker: &ManagedBlocker| {
            let (send, receive) = oneshot::channel();
            let scheduled = blocker.compile(
                ProfileId::generate(),
                ContentPolicyGeneration::new(1).unwrap(),
                zephium_core::blocker::BlockerConfig { enabled: true },
                Box::new(move |outcome| {
                    let _ = send.send(outcome);
                }),
            );
            assert_eq!(scheduled, BlockerDispatch::Scheduled);
            receive
        };
        let first = compile(&blocker);
        entered.recv_timeout(Duration::from_secs(60)).unwrap();
        assert!(profile.blocker.set(blocker).is_ok());

        let progress = ShutdownProgress::watch();
        let started = Instant::now();
        let clean = profile
            .close_until(
                started + SHUTDOWN_WORK,
                std::future::ready(true),
                progress.clone(),
            )
            .await;
        assert!(
            clean,
            "{:?}",
            progress.steps().and_then(|s| s.1).map(|s| s.label())
        );
        assert!(started.elapsed() < SHUTDOWN_WORK / 2);
        assert!(marker.finish().await);

        drop(release);
        let _ = first.await;
        // The old worker has let go of the cache once it drops the compiler.
        assert!(entered.recv_timeout(Duration::from_secs(60)).is_err());
        let next = Profile::prepare(ProfileDirectory::temporary(&root).unwrap())
            .await
            .unwrap();
        let (marker, interrupted) = next.begin_session().await.unwrap();
        assert!(!interrupted);
        let find = crate::bookmarks::BookmarkAsk::Current(url.into());
        next.bookmarks.ask(find).unwrap().await.unwrap().unwrap();
        let found = next.bookmarks.latest().value.current.clone();
        assert!(matches!(found, Some((_, Some(_)))));
        let blocker =
            blocker_service::start_seed_only(&ProfileDirectory::temporary(&root).unwrap().path)
                .unwrap();
        let rules = tokio::time::timeout(Duration::from_secs(60), compile(&blocker))
            .await
            .unwrap()
            .unwrap();
        assert!(matches!(rules, BlockerCompileOutcome::Compiled(r) if r.enabled()));
        assert_eq!(
            blocker.shutdown_until(Instant::now() + Duration::from_secs(8)),
            BlockerShutdownOutcome::Clean
        );
        assert!(cache.join("current.bin").is_file());
        assert!(next.close().await);
        assert!(marker.finish().await);
    }

    #[tokio::test]
    async fn quit_during_seed_helper_releases_the_cache_for_restart() {
        let (dir, root) = ProfileDirectory::throwaway().unwrap();
        let path = dir.path.join(blocker_service::COMPILED_CACHE_DIRECTORY);
        // However long the profile takes to open, the helper isn't done before.
        let (hold, held) = (dir.path.join("hold"), dir.path.join("held"));
        std::fs::write(&hold, "").unwrap();
        let mut profile = Profile::prepare_for_shell(dir, oneshot::channel().0)
            .await
            .unwrap();
        let limit = Instant::now() + Duration::from_secs(60);
        while !held.exists() {
            assert!(Instant::now() < limit, "the helper never began");
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        let seed = profile.seed.as_mut().unwrap();
        #[cfg(not(windows))]
        assert!(seed.try_wait().unwrap().is_none());
        #[cfg(windows)]
        assert!(!seed.task.is_finished());
        // Let go of, it is stopped in the middle of its work.
        std::fs::remove_file(&hold).unwrap();
        let start = Instant::now();
        seed::stop_seed(profile.seed.take()).await;
        eprintln!("seed shutdown {:?}", start.elapsed());
        assert!(start.elapsed() < Duration::from_millis(750));
        assert!(!path.join("stage.bin").exists());
        assert!(profile.close().await);
        let dir = ProfileDirectory::temporary(&root).unwrap();
        let blocker = blocker_service::start_seed_only(&dir.path).unwrap();
        let (tx, rx) = oneshot::channel();
        assert_eq!(
            blocker.compile(
                ProfileId::generate(),
                ContentPolicyGeneration::new(1).unwrap(),
                zephium_core::blocker::BlockerConfig::default(),
                Box::new(move |v| {
                    let _ = tx.send(v);
                })
            ),
            BlockerDispatch::Scheduled
        );
        let rules = tokio::time::timeout(Duration::from_secs(60), rx)
            .await
            .unwrap()
            .unwrap();
        assert!(
            matches!(rules, BlockerCompileOutcome::Compiled(r) if r.enabled() && r.coverage().has_blocking_entries())
        );
        assert_eq!(
            blocker.shutdown_until(Instant::now() + Duration::from_secs(2)),
            BlockerShutdownOutcome::Clean
        );
        assert!(path.join("current.bin").is_file());
    }

    #[test]
    fn only_the_root_can_claim_unscoped_settings() {
        let store = SqliteStore::in_memory().unwrap();
        let original = ProfileId::generate();
        let sibling = ProfileId::generate();
        assert_eq!(
            Profile::settings_prefix(&store, sibling, true),
            Err("Couldn’t read settings.")
        );
        assert!(matches!(
            store.app_setting_readback("profile.original"),
            AppSettingReadback::Missing
        ));
        assert_eq!(
            Profile::settings_prefix(&store, original, false).unwrap(),
            ""
        );
        assert_eq!(
            Profile::settings_prefix(&store, sibling, true).unwrap(),
            format!("{sibling}.")
        );
        assert_eq!(
            store.app_setting("profile.original"),
            Some(original.to_string())
        );
    }

    #[test]
    fn unconfirmed_original_profile_cannot_load_unscoped_settings() {
        let (dir, _keep) = ProfileDirectory::throwaway().unwrap();
        let store = SqliteStore::open(&dir.path).unwrap();
        let other = ProfileId::generate();
        let db = rusqlite::Connection::open(dir.path.join("meta.sqlite")).unwrap();
        db.execute_batch(&format!(
            "CREATE TRIGGER change_owner AFTER INSERT ON settings
             WHEN NEW.key = 'profile.original' BEGIN
             UPDATE settings SET value = '{other}' WHERE key = NEW.key;
             END;"
        ))
        .unwrap();
        drop(db);
        assert_eq!(
            Profile::settings_prefix(&store, ProfileId::generate(), false),
            Err("Couldn’t save settings.")
        );
        assert_eq!(
            store.app_setting("profile.original"),
            Some(other.to_string())
        );
    }

    #[test]
    fn unavailable_settings_cannot_be_claimed_at_startup() {
        let store = SqliteStore::in_memory().unwrap();
        assert_eq!(
            store.shutdown_until(Instant::now() + Duration::from_secs(30)),
            StoreShutdownOutcome::Clean
        );
        assert_eq!(
            Profile::settings_prefix(&store, ProfileId::generate(), false),
            Err("Couldn’t read settings.")
        );
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn a_slow_runtime_leaves_time_to_close_storage_and_finish_the_session() {
        let (dir, temp) = ProfileDirectory::throwaway().unwrap();
        let profile = Profile::prepare(dir).await.unwrap();
        let (marker, interrupted) = profile.begin_session().await.unwrap();
        assert!(!interrupted);
        let progress = ShutdownProgress::watch();
        let deadline = Instant::now() + SHUTDOWN_WORK;
        let engine = async {
            tokio::time::pause();
            progress.milestone(deadline, zephium_engine::ShutdownMilestone::Processes);
            tokio::time::sleep(Duration::from_secs(10)).await;
            // Keep the simulated wait, but don't jump to the route refresh
            // while waiting for the product writer's reply.
            tokio::time::resume();
            progress.milestone(
                deadline,
                zephium_engine::ShutdownMilestone::Exited { clean: true },
            );
            true
        };
        let clean = profile
            .close_until(deadline, engine, progress.clone())
            .await;
        assert!(clean && marker.finish().await);
        assert!(progress.deadline(deadline) > tokio::time::Instant::now().into_std());
        let reopened = Profile::prepare(ProfileDirectory::temporary(&temp).unwrap())
            .await
            .unwrap();
        let (marker, interrupted) = reopened.begin_session().await.unwrap();
        assert!(!interrupted);
        // Resuming Tokio keeps the ten-second offset from the wall clock.
        let next_deadline = tokio::time::Instant::now().into_std() + SHUTDOWN_WORK;
        assert!(
            reopened
                .close_until(
                    next_deadline,
                    std::future::ready(true),
                    ShutdownProgress::default()
                )
                .await
        );
        assert!(marker.finish().await);
    }

    #[tokio::test]
    async fn store_cleanup_does_not_hide_an_unfinished_history_drain() {
        let (dir, _temp) = ProfileDirectory::throwaway().unwrap();
        let profile = Profile::prepare(dir).await.unwrap();
        let _reader = profile.history.clone();
        let progress = ShutdownProgress::watch();
        let clean = profile
            .close_until(
                Instant::now() + Duration::from_secs(8),
                std::future::ready(true),
                progress.clone(),
            )
            .await;
        assert!(!clean);
        assert!(matches!(
            progress.steps(),
            Some((ShutdownStep::Store, Some(ShutdownStep::History)))
        ));
    }

    #[tokio::test]
    async fn development_registry_survives_reopen_and_never_uses_an_installed_identity() {
        let base = tempfile::tempdir().unwrap();
        let open =
            || ProfileDirectory::installed_in(base.path().into(), "app.zephium.two-dev").unwrap();
        assert_eq!(open().path.file_name().unwrap(), "app.zephium.two-dev");
        let mut identity = None;
        for _ in 0..2 {
            let profile = Profile::prepare(open()).await.unwrap();
            assert!(matches!(profile.partition, Partition::Persistent(_)));
            assert_eq!(*identity.get_or_insert(profile.id()), profile.id());
            assert!(profile.close().await);
        }
    }
}

#[cfg(test)]
#[tokio::test]
async fn incomplete_session_is_reported_until_a_clean_close() {
    let (dir, temp) = ProfileDirectory::throwaway().unwrap();
    let profile = Profile::prepare(dir).await.unwrap();
    let (_, interrupted) = profile.begin_session().await.unwrap();
    assert!(!interrupted);
    assert!(profile.close().await);
    let profile = Profile::prepare(ProfileDirectory::temporary(&temp).unwrap())
        .await
        .unwrap();
    let (marker, interrupted) = profile.begin_session().await.unwrap();
    assert!(interrupted);
    assert!(marker.finish().await);
    let (marker, interrupted) = profile.begin_session().await.unwrap();
    assert!(!interrupted);
    assert!(marker.finish().await);
    assert!(profile.close().await);
}

#[cfg(all(test, target_os = "macos"))]
#[tokio::test]
#[ignore = "run alone to measure process memory"]
async fn cold_profile_measurement() {
    let launch = Instant::now();
    let (dir, _tmp) = ProfileDirectory::throwaway().unwrap();
    let profile = if std::env::var_os("ZEPHIUM_MEASURE_IN_PROCESS").is_some() {
        Profile::prepare(dir).await
    } else {
        Profile::prepare_for_shell(dir, oneshot::channel().0).await
    }
    .unwrap();
    let mut profile = profile;
    eprintln!("profile ready {:?}", launch.elapsed());
    Profile::seeded(&mut profile.seed).await;
    eprintln!("cache prepared {:?}", launch.elapsed());
    let start = profile.blocker_start();
    let (blocker, _) = tokio::task::spawn_blocking(move || start(None))
        .await
        .unwrap()
        .unwrap();
    let (tx, rx) = oneshot::channel();
    assert_eq!(
        blocker.compile(
            profile.id(),
            ContentPolicyGeneration::new(1).unwrap(),
            zephium_core::blocker::BlockerConfig { enabled: true },
            Box::new(move |v| {
                let _ = tx.send(v);
            })
        ),
        BlockerDispatch::Scheduled
    );
    let BlockerCompileOutcome::Compiled(rules) = tokio::time::timeout(Duration::from_secs(90), rx)
        .await
        .unwrap()
        .unwrap()
    else {
        panic!()
    };
    eprintln!("rules available {:?}", launch.elapsed());
    assert!(rules.enabled() && rules.coverage().has_blocking_entries());
    let mut info = std::mem::MaybeUninit::<libc::rusage_info_v4>::uninit();
    // SAFETY: the OS writes the matching v4 layout on success.
    unsafe {
        if libc::proc_pid_rusage(
            libc::getpid(),
            libc::RUSAGE_INFO_V4,
            info.as_mut_ptr().cast(),
        ) == 0
        {
            let info = info.assume_init();
            eprintln!(
                "rss {} footprint {} peak footprint {}",
                info.ri_resident_size, info.ri_phys_footprint, info.ri_lifetime_max_phys_footprint
            );
        }
    }
    let mut usage = std::mem::MaybeUninit::uninit();
    // SAFETY: read the output only after getrusage succeeds.
    unsafe {
        assert_eq!(libc::getrusage(libc::RUSAGE_SELF, usage.as_mut_ptr()), 0);
        eprintln!("peak bytes {}", usage.assume_init().ru_maxrss);
    }
    assert!(profile.close().await);
}

#[cfg(target_os = "macos")]
pub use zephium_engine::{compile_piped_rules, use_rule_helper, RULE_HELPER};
#[cfg(windows)]
pub use zephium_engine::{
    release_main_thread_host, stop_previews, CompositionQueue, WindowlessRelease,
};
pub use zephium_engine::{MainThreadDispatch, ViewConstruction};
