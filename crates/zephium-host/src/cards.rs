//! One ordinary profile, with card-owned views. No tab actor or account startup.
pub mod outside;
mod pages;
mod pressure;
mod protection;
pub mod runs;
pub mod schedules;
mod search;
mod seed;
pub mod workflows;
pub use pages::*;
pub use search::*;
use seed::compile_elsewhere;
pub use seed::{compile_blocker_catalog, prepare_blocker_cache, COMPILE_BLOCKER, PREPARE_BLOCKER};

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
use zephium_engine::{InitialUserContent, WebviewEngine};
pub use zephium_store::MediaStore;
use zephium_store::SqliteStore;

/// Created under the profile lock before the window can take edits. Only a
/// confirmed drain removes it. No user text or addresses go into this file.
pub struct SessionMarker(PathBuf);

impl SessionMarker {
    pub async fn finish(self) -> bool {
        tokio::task::spawn_blocking(move || std::fs::remove_file(self.0))
            .await
            .is_ok_and(|v| v.is_ok())
    }
}

pub struct Profile {
    pub downloads: Arc<crate::downloads::Library>,
    pub(crate) updates: crate::updates::Control,
    pub migration: crate::migration::MigrationOwner,
    pub extensions: crate::extensions::ExtensionOwner,
    pub credentials: Arc<crate::credentials::CredentialOwner>,
    pub profiles: crate::profiles::ProfileOwner,
    retirement: crate::profiles::Native,
    pub bookmarks: crate::bookmarks::Bookmarks,
    zoom: Arc<crate::page_tools::Zoom>,
    pub settings: crate::settings::SettingsOwner,
    keys: Arc<crate::keymap::Keymap>,
    pub history: Arc<crate::history::History>,
    dir: ProfileDirectory,
    store: Arc<SqliteStore>,
    pub(crate) partition: Partition,
    validator: Arc<OnceLock<Weak<WebviewEngine>>>,
    /// Starts behind the window, once a first launch's cache is compiled.
    blocker: Arc<OnceLock<Arc<ManagedBlocker>>>,
    seed: Option<tokio::process::Child>,
    /// The binary dispatches the blocker helpers, see [`Profile::prepare_for_shell`].
    helper: bool,
    policy: tokio::sync::watch::Receiver<zephium_core::blocker::ProfileBlockerConfig>,
    sites: Arc<BlockerSitePreferences>,
    pub controls: crate::sites::Sites,
    permissions: tokio::sync::watch::Receiver<crate::sites::Catalog>,
    product: Product,
    jobs: Arc<workflows::Jobs>,
    pub(crate) runs: Arc<runs::Book>,
}

pub enum Event {
    Page(EngineEvent),
    Outside(outside::Permission),
    Pressure(MemoryPressure),
    Panel,
    Expire,
    Downloads(zephium_core::downloads::DownloadResponse),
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

fn registry(store: &SqliteStore) -> Result<PersistedProfile> {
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
    crate::profiles::selected(store, &state).context("profile unavailable")
}

#[cfg(test)]
#[test]
#[ignore = "entry point for the windowless cold-start measurement"]
fn seed_helper() {
    if std::env::var_os("ZEPHIUM_SEED_ROOT").is_some() {
        prepare_blocker_cache().unwrap();
    }
}

impl Profile {
    /// Only call from a binary that dispatches PREPARE_BLOCKER before startup.
    /// A first launch compiles the blocker cache in a helper process while the
    /// profile opens, so the window never waits for it and this process only
    /// reads the result.
    pub async fn prepare_for_shell(dir: ProfileDirectory) -> Result<Self> {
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
                .stdin(std::process::Stdio::null())
                .kill_on_drop(true);
            Some(cmd.spawn()?)
        };
        let mut profile = Self::prepare(dir).await?;
        profile.seed = seed;
        profile.helper = true;
        Ok(profile)
    }

    /// Waits for a first launch's helper, then starts the blocker. Without a
    /// cache the worker compiles in this process instead.
    async fn seeded(seed: Option<tokio::process::Child>) {
        let Some(mut child) = seed else { return };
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
    ) -> impl FnOnce() -> Result<(Arc<ManagedBlocker>, Arc<PreparedBlockerSites>)> + Send + 'static
    {
        let root = self.dir.path.clone();
        let target = self.validator.clone();
        let started = self.blocker.clone();
        let sites = self.sites.clone();
        let elsewhere = self.helper.then(|| compile_elsewhere(root.clone()));
        move || {
            let blocker = blocker_service::start_with_updates(
                &root,
                Arc::new(move |rules, done| {
                    if let Some(engine) = target.get().and_then(Weak::upgrade) {
                        engine.validate_content_rules(rules, done)
                    }
                }),
                elsewhere,
            )?;
            let _ = started.set(blocker.clone());
            let sites = blocker
                .prepare_site_preferences(&sites)
                .context("site policy")?;
            Ok((blocker, sites))
        }
    }

    pub async fn prepare(dir: ProfileDirectory) -> Result<Self> {
        let (store, profile, permissions, sites, config) = tokio::task::spawn_blocking({
            let root = dir.path.clone();
            move || -> Result<_> {
                // Each store reconciles its own media tree against its own records.
                ProfileDirectory::private(root.join("product"))?;
                let store = Arc::new(SqliteStore::open(&root)?);
                let profile = registry(&store)?;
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
                Ok((store, profile, Arc::new(permissions), sites, config))
            }
        })
        .await??;
        let partition = if dir.temporary {
            Partition::Ephemeral(profile.id)
        } else {
            Partition::Persistent(profile.id)
        };
        let product = Product::open(
            dir.path.join("product"),
            profile,
            matches!(partition, Partition::Persistent(_)),
        )
        .await
        .map_err(|_| anyhow::anyhow!("product database"))?;
        let validator = Arc::new(OnceLock::new());
        let retirement = crate::profiles::Native::default();
        let (settings, keys, zoom, profiles) = tokio::task::spawn_blocking({
            let store = store.clone();
            let validator = validator.clone();
            let retirement = retirement.clone();
            move || {
                let profiles =
                    crate::profiles::new(store.clone(), partition.profile(), retirement)?;
                crate::settings::load(store.clone(), validator).map(|(settings, keys)| {
                    (
                        settings,
                        keys,
                        Arc::new(crate::page_tools::levels(store, partition.profile())),
                        profiles,
                    )
                })
            }
        })
        .await?
        .map_err(anyhow::Error::msg)?;
        let blocker = Arc::new(OnceLock::new());
        let (policy_tx, policy) = tokio::sync::watch::channel(config);
        let (grant, permissions) = tokio::sync::watch::channel(Some(permissions));
        Ok(Self {
            migration: crate::migration::installed(&dir, store.clone(), &profiles, &settings),
            downloads: Arc::new(crate::downloads::Library::new(
                retirement.clone(),
                partition,
            )),
            updates: Default::default(),
            retirement,
            extensions: crate::extensions::new(
                &dir.path,
                partition.profile(),
                validator.clone(),
                dir.temporary,
            ),
            policy,
            controls: crate::sites::new(
                policy_tx,
                &sites,
                store.clone(),
                partition,
                grant,
                blocker.clone(),
                validator.clone(),
            ),
            bookmarks: crate::bookmarks::new(store.clone(), partition.profile()),
            jobs: Arc::new(workflows::Jobs::new(settings.feed())),
            settings,
            keys,
            zoom: zoom.clone(),
            profiles,
            credentials: Arc::new(crate::credentials::CredentialOwner::new()),
            history: Arc::new(crate::history::History::new(
                store.clone(),
                partition,
                product.clone(),
                Arc::downgrade(&zoom),
            )),
            dir,
            store,
            partition,
            product,
            runs: Default::default(),
            validator,
            blocker,
            seed: None,
            helper: false,
            permissions,
            sites,
        })
    }
    pub async fn begin_session(&self) -> Result<(SessionMarker, bool)> {
        let file = self.dir.path.join(format!(".session-{}", self.id()));
        let session = tokio::task::spawn_blocking(move || -> Result<_> {
            let interrupted = match std::fs::File::create_new(&file) {
                Ok(f) => {
                    f.sync_all()?;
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
        self.close_until(Instant::now() + Duration::from_secs(8), None)
            .await
    }
    async fn close_until(self, deadline: Instant, engine: Option<Arc<WebviewEngine>>) -> bool {
        let migration = tokio::time::timeout_at(deadline.into(), self.migration.drain())
            .await
            .unwrap_or(false);
        let drained = if let Some(history) = Arc::into_inner(self.history) {
            tokio::time::timeout_at(deadline.into(), history.drain())
                .await
                .unwrap_or(false)
        } else {
            false
        };
        let drained = tokio::time::timeout_at(deadline.into(), async {
            let (a, b, c, d, e, f) = tokio::join!(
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
                self.extensions.drain()
            );
            let z = if let Some(z) = Arc::into_inner(self.zoom) {
                z.drain().await
            } else {
                false
            };
            a && b && c && d && e && f && z
        })
        .await
        .unwrap_or(false)
            && drained;
        // Native settings and the download picker need the engine until their
        // final receipts settle. Its callbacks still need the store on shutdown.
        let engine_stopped = if let Some(engine) = engine {
            let (send, recv) = oneshot::channel();
            engine.shutdown(Box::new(move |ok| {
                let _ = send.send(ok);
            }));
            matches!(
                tokio::time::timeout_at(deadline.into(), recv).await,
                Ok(Ok(true))
            )
        } else {
            true
        };
        let product = self.product.close().await.is_ok();
        let stopped = tokio::task::spawn_blocking(move || {
            let blocker = self
                .blocker
                .get()
                .map_or(BlockerShutdownOutcome::Clean, |b| {
                    b.shutdown_until(deadline)
                });
            let store = self.store.shutdown_until(deadline);
            blocker == BlockerShutdownOutcome::Clean && store == StoreShutdownOutcome::Clean
        })
        .await
        .unwrap_or(false);
        migration && drained && engine_stopped && product && stopped
    }
    #[cfg(test)]
    pub(crate) fn fixture_store(&self) -> Arc<SqliteStore> {
        self.store.clone()
    }
    pub fn id(&self) -> ProfileId {
        self.partition.profile()
    }
    pub fn fixture(&self) -> Option<crate::door::Fixture> {
        self.dir
            .temporary
            .then(|| crate::door::Fixture(self.product()))
    }
    pub(crate) fn product(&self) -> Product {
        self.product.clone()
    }
    pub fn media(&self) -> MediaStore {
        MediaStore::new(self.dir.path.join("product").join("media"))
    }
}

fn sensitive_page(url: &str) -> bool {
    #[cfg(debug_assertions)]
    if zephium_engine::page_reader::camera_page(url) {
        return false;
    }
    zephium_product::sites::site_of(url)
        .is_none_or(|site| zephium_product::sites::is_sensitive(&site))
}

pub struct CardHost {
    pub downloads: Arc<crate::downloads::Library>,
    profile: Profile,
    engine: Arc<WebviewEngine>,
    outside: Option<outside::Owner>,
    pressure: tokio::task::JoinHandle<()>,
    schedules: tokio::task::JoinHandle<()>,
    watches: Option<tokio::task::JoinHandle<()>>,
    startup: tokio::task::JoinHandle<()>,
    stop: oneshot::Sender<()>,
    search: Search,
}

impl CardHost {
    pub fn profile(&self) -> &Profile {
        &self.profile
    }
    pub fn start(
        mut profile: Profile,
        window: &dyn HasWindowHandle,
        dispatch: MainThreadDispatch,
        advisories: RuntimeSecurityAdvisories,
    ) -> Result<(Self, CardPages, async_channel::Receiver<Event>)> {
        profile.migration.notice();
        let (tx, rx) = async_channel::bounded(1024);
        let sink = tx.clone();
        let hidden = HiddenReads::default();
        let reads = hidden.clone();
        let mut engine = zephium_engine::install(
            window.window_handle()?.as_raw(),
            dispatch,
            profile.dir.path.join("web-content"),
            advisories,
            InitialUserContent::new(
                UserContentGeneration::new(1).context("generation")?,
                UserContent {
                    scripts: vec![],
                    styles: profile::initial_styles(),
                },
            ),
            move |event| {
                if !reads.route(&event) {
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
        ensure!(profile.validator.set(Arc::downgrade(&engine)).is_ok());
        engine.set_proxy(profile.settings.latest().value.proxy());
        ensure!(profile
            .retirement
            .set((Arc::downgrade(&engine), tx.clone()))
            .is_ok());
        let weak = Arc::downgrade(&engine);
        profile.keys.attach_engine(Box::new(move |keys| {
            if let Some(engine) = weak.upgrade() {
                engine.set_shortcuts(keys)
            }
        }));
        let id = profile.id();
        let downloads = profile.downloads.clone();
        let library = Arc::downgrade(&downloads);
        ensure!(
            engine.initialize_downloads(profile.store.clone(), move |p| {
                if p == id
                    && let Some(library) = library.upgrade()
                {
                    library.changed();
                }
            })
        );
        let public = engine
            .public_card_partition()
            .context("anonymous card storage")?;
        let touched = visible.clone();
        // Install before the first navigation. Open documents cannot be
        // retrofitted with the isolated reader.
        engine.set_page_reader(Some({
            zephium_engine::page_reader::PageReaderPolicy {
                sensitive: Arc::new(sensitive_page),
                human_input: Arc::new(move |item| touched.touched(item)),
            }
        }));
        engine.prepare_profile(profile.partition);
        let (send, panels) = async_channel::bounded(1);
        let notify = tx.clone();
        ensure!(zephium_engine::panels::on_panel(move |request| {
            if send.try_send(request).is_ok() {
                emit(&notify, Event::Panel)
            }
        }));
        let pages = CardPages::new(
            engine.clone(),
            &profile,
            panels,
            public,
            visible.clone(),
            Arc::downgrade(&downloads),
        );
        let search = Search::new(
            &profile,
            hidden,
            visible.clone(),
            engine.clone(),
            pages.ready.clone(),
        );
        let outside = (!profile.dir.temporary).then(|| {
            outside::Owner::start(
                &profile,
                engine.clone(),
                visible,
                search.clone(),
                public,
                tx.clone(),
            )
        });
        let schedules = schedules::start(&profile, engine.clone(), pages.ready.clone());
        let resume = Arc::new(tokio::sync::Notify::new());
        let watches = crate::watching::start(
            &profile,
            &pages,
            search.clone().anonymous(public),
            public,
            resume.clone(),
            profile.jobs.stopping.subscribe(),
        );
        let pressure = tokio::spawn(pressure::monitor(tx.clone(), resume));
        let (stop, shutdown) = oneshot::channel();
        let startup = tokio::spawn({
            let store = profile.store.clone();
            let dir = profile.dir.path.clone();
            let engine = engine.clone();
            let blocker = (
                profile.seed.take(),
                profile.blocker_start(),
                profile.policy.clone(),
            );
            async move {
                if protection::protect(
                    [id, public.profile()],
                    store,
                    dir,
                    engine,
                    blocker,
                    shutdown,
                )
                .await
                .is_err()
                {
                    emit(&tx, Event::Failed)
                }
            }
        });
        Ok((
            Self {
                downloads,
                profile,
                engine,
                startup,
                stop,
                pressure,
                schedules,
                watches,
                outside,
                search,
            },
            pages,
            rx,
        ))
    }
    pub fn outside(&self) -> Option<outside::Outside> {
        self.outside.as_ref().map(|owner| owner.outside.clone())
    }
    pub fn search(&self) -> Search {
        self.search.clone()
    }

    pub fn begin_shutdown(&self) {
        self.profile.jobs.stopping.send_replace(true);
    }

    pub async fn shutdown(self, deadline: Instant) -> ShutdownOutcome {
        self.pressure.abort();
        self.schedules.abort();
        if let Some(task) = self.watches {
            task.abort();
            let _ = task.await;
        }
        let _ = self.stop.send(());
        self.search.stop();
        let jobs = self.profile.jobs.shutdown().await;
        let outside = match self.outside {
            Some(owner) => owner.join().await,
            None => true,
        };
        drop(self.downloads);
        self.engine.set_page_reader(None);
        let started = self.startup.await.is_ok();

        let stopped = self.profile.close_until(deadline, Some(self.engine)).await;
        if jobs && outside && started && stopped {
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
        Profile::prepare_for_shell(dir).await
    }
    .unwrap();
    let mut profile = profile;
    eprintln!("profile ready {:?}", launch.elapsed());
    Profile::seeded(profile.seed.take()).await;
    eprintln!("cache prepared {:?}", launch.elapsed());
    let (blocker, _) = tokio::task::spawn_blocking(profile.blocker_start())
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

pub use zephium_engine::MainThreadDispatch;
#[cfg(target_os = "macos")]
pub use zephium_engine::{compile_piped_rules, use_rule_helper, RULE_HELPER};
