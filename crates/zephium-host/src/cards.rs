//! One ordinary profile, with card-owned views. No tab actor or account startup.
pub mod outside;
mod pages;
mod pressure;
pub mod runs;
pub mod schedules;
mod search;
pub mod workflows;
pub use pages::*;
pub use search::*;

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
    pub migration: crate::migration::MigrationOwner,
    pub extensions: crate::extensions::ExtensionOwner,
    pub credentials: crate::credentials::CredentialOwner,
    pub profiles: crate::profiles::ProfileOwner,
    retirement: crate::profiles::Native,
    pub bookmarks: crate::bookmarks::Bookmarks,
    pub memory: crate::memory::Memories,
    zoom: Arc<crate::page_tools::Zoom>,
    pub settings: crate::settings::SettingsOwner,
    keys: Arc<crate::keymap::Keymap>,
    pub history: Arc<crate::history::History>,
    dir: ProfileDirectory,
    store: Arc<SqliteStore>,
    partition: Partition,
    validator: Arc<OnceLock<Weak<WebviewEngine>>>,
    /// Starts behind the window, once a first launch's cache is compiled.
    blocker: Arc<OnceLock<Arc<ManagedBlocker>>>,
    seed: Option<tokio::process::Child>,
    /// The binary dispatches the blocker helpers, see [`Profile::prepare_for_shell`].
    helper: bool,
    sites: Arc<BlockerSitePreferences>,
    pub controls: crate::sites::Sites,
    /// Whether ads and trackers are blocked.
    blocks: tokio::sync::watch::Receiver<bool>,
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

pub const PREPARE_BLOCKER: &str = "--prepare-blocker-cache";

/// Early entry point, before platform initialization or opening any database.
pub fn prepare_blocker_cache() -> Result<()> {
    let path = std::env::var_os("ZEPHIUM_SEED_ROOT").context("missing blocker destination")?;
    let dir = ProfileDirectory::open(path.into())?;
    let worker = blocker_service::start_seed_only(&dir.path)?;
    let (send, receive) = std::sync::mpsc::sync_channel(1);
    let scheduled = worker.compile(
        ProfileId::generate(),
        ContentPolicyGeneration::new(1).context("generation")?,
        zephium_core::blocker::BlockerConfig { enabled: true },
        Box::new(move |v| {
            let _ = send.send(v);
        }),
    );
    let ready = scheduled == BlockerDispatch::Scheduled
        && receive
            .recv_timeout(Duration::from_secs(60))
            .is_ok_and(|outcome| {
                let BlockerCompileOutcome::Compiled(rules) = outcome else {
                    return false;
                };
                let ready = rules.enabled() && rules.coverage().has_blocking_entries();
                #[cfg(all(target_os = "macos", not(test)))]
                let ready = ready
                    && zephium_engine::prepare_rule_list(&dir.path.join("web-content"), &rules);
                ready
            });
    ensure!(
        worker.shutdown_until(Instant::now() + Duration::from_secs(8))
            == BlockerShutdownOutcome::Clean
            && ready,
        "blocker preparation failed"
    );
    Ok(())
}

pub const COMPILE_BLOCKER: &str = "--compile-blocker-catalog";

/// Early entry point: compiles a list update read from standard input into the
/// profile's blocker cache, so the browser never holds the compiler's memory.
pub fn compile_blocker_catalog() -> Result<()> {
    use std::io::Read;
    let path = std::env::var_os("ZEPHIUM_SEED_ROOT").context("missing blocker destination")?;
    let dir = ProfileDirectory::open(path.into())?;
    let mut input = Vec::new();
    std::io::stdin().take(64 << 20).read_to_end(&mut input)?;
    let cache = zephium_blocker::CompiledArtifactCacheConfig::new(
        dir.path.join(blocker_service::COMPILED_CACHE_DIRECTORY),
    )?;
    let rules = zephium_blocker::compile_into_cache(&input, cache).context("blocker compile")?;
    drop(input);
    ensure!(rules.enabled() && rules.coverage().has_blocking_entries());
    #[cfg(target_os = "macos")]
    ensure!(zephium_engine::prepare_rule_list(
        &dir.path.join("web-content"),
        &rules
    ));
    Ok(())
}

/// Runs [`compile_blocker_catalog`] in a child process of this binary.
fn compile_elsewhere(root: PathBuf) -> zephium_blocker::CompileElsewhere {
    Arc::new(move |input: &[u8]| {
        use std::io::Write;
        let Ok(exe) = std::env::current_exe() else {
            return false;
        };
        let mut cmd = std::process::Command::new(exe);
        cmd.arg(COMPILE_BLOCKER)
            .env("ZEPHIUM_SEED_ROOT", &root)
            .stdin(std::process::Stdio::piped());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW
        }
        let Ok(mut child) = cmd.spawn() else {
            return false;
        };
        let written = child
            .stdin
            .take()
            .is_some_and(|mut stdin| stdin.write_all(input).is_ok());
        let deadline = Instant::now() + Duration::from_secs(120);
        loop {
            match child.try_wait() {
                Ok(Some(status)) => return written && status.success(),
                Ok(None) if Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(50))
                }
                _ => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return false;
                }
            }
        }
    })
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
        let (store, profile, permissions, sites, blocks) = tokio::task::spawn_blocking({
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
                let (send, recv) = std::sync::mpsc::channel();
                ensure!(store.load_profile_blocker_config(
                    profile.id,
                    Box::new(move |v| {
                        let _ = send.send(v);
                    })
                ));
                // Anything but a clear answer keeps blocking on.
                let blocks = !matches!(
                    recv.recv_timeout(Duration::from_secs(8))?,
                    BlockerConfigLoadOutcome::Loaded(now) if !now.config.enabled
                );
                Ok((store, profile, Arc::new(permissions), sites, blocks))
            }
        })
        .await??;
        let partition = if dir.temporary {
            Partition::Ephemeral(profile.id)
        } else {
            Partition::Persistent(profile.id)
        };
        let product = Product::open(dir.path.join("product"), profile)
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
        let (grant, permissions) = tokio::sync::watch::channel(Some(permissions));
        let (block, blocks) = tokio::sync::watch::channel(blocks);
        Ok(Self {
            migration: crate::migration::installed(&dir, store.clone(), &profiles, &settings),
            retirement,
            extensions: crate::extensions::new(
                &dir.path,
                partition.profile(),
                validator.clone(),
                dir.temporary,
            ),
            controls: crate::sites::new(
                store.clone(),
                partition,
                grant,
                blocker.clone(),
                validator.clone(),
                block,
            ),
            blocks,
            bookmarks: crate::bookmarks::new(store.clone(), partition.profile()),
            memory: crate::memory::new(store.clone(), product.clone()),
            jobs: Arc::new(workflows::Jobs::new(settings.feed())),
            settings,
            keys,
            zoom: zoom.clone(),
            profiles,
            credentials: crate::credentials::CredentialOwner::new(),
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
        self.close_until(Instant::now() + Duration::from_secs(8))
            .await
    }
    async fn close_until(self, deadline: Instant) -> bool {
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
            let (a, b, c, d, e) = tokio::join!(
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
            a && b && c && d && e && z
        })
        .await
        .unwrap_or(false)
            && drained;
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
        migration && drained && product && stopped
    }
    #[cfg(test)]
    pub(crate) fn fixture_store(&self) -> Arc<SqliteStore> {
        self.store.clone()
    }
    #[cfg(test)]
    pub(crate) fn store(&self) -> Arc<SqliteStore> {
        self.store.clone()
    }
    /// It is thrown away with its window.
    pub fn temporary(&self) -> bool {
        self.dir.temporary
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
        profile.keys.attach_engine(Box::new(move |mut keys| {
            keys.retain(|key| crate::keymap::IN_USE.contains(&key.id.as_str()));
            if let Some(engine) = weak.upgrade() {
                engine.set_shortcuts(keys)
            }
        }));
        let id = profile.id();
        let downloads = Arc::new(crate::downloads::Library::new(
            Arc::downgrade(&engine),
            profile.partition,
            tx.clone(),
        ));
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
        let pressure = tokio::spawn(pressure::monitor(tx.clone()));
        let (stop, shutdown) = oneshot::channel();
        let startup = tokio::spawn({
            let store = profile.store.clone();
            let dir = profile.dir.path.clone();
            let engine = engine.clone();
            let blocker = (profile.seed.take(), profile.blocker_start());
            let blocks = profile.blocks.clone();
            async move {
                if protect(
                    [id, public.profile()],
                    store,
                    dir,
                    engine,
                    blocker,
                    blocks,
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
        let _ = self.stop.send(());
        self.search.stop();
        let jobs = self.profile.jobs.shutdown().await;
        let outside = match self.outside {
            Some(owner) => owner.join().await,
            None => true,
        };
        let downloads = if let Some(downloads) = Arc::into_inner(self.downloads) {
            tokio::time::timeout_at(deadline.into(), downloads.drain())
                .await
                .unwrap_or(false)
        } else {
            false
        };
        self.engine.set_page_reader(None);
        let started = self.startup.await.is_ok();

        let (send, recv) = oneshot::channel();
        self.engine.shutdown(Box::new(move |ok| {
            let _ = send.send(ok);
        }));
        let engine = matches!(
            tokio::time::timeout_at(deadline.into(), recv).await,
            Ok(Ok(true))
        );
        let stopped = self.profile.close_until(deadline).await;
        if jobs && outside && started && engine && stopped && downloads {
            ShutdownOutcome::Clean
        } else {
            ShutdownOutcome::Unclean
        }
    }
}

async fn protect(
    profiles: [ProfileId; 2],
    store: Arc<SqliteStore>,
    dir: PathBuf,
    engine: Arc<WebviewEngine>,
    (seed, start): (
        Option<tokio::process::Child>,
        impl FnOnce() -> Result<(Arc<ManagedBlocker>, Arc<PreparedBlockerSites>)> + Send + 'static,
    ),
    mut blocks: tokio::sync::watch::Receiver<bool>,
    mut shutdown: oneshot::Receiver<()>,
) -> Result<()> {
    let id = profiles[0];
    tokio::task::spawn_blocking({
        let engine = engine.clone();
        let dir = dir.clone();
        move || {
            engine.set_popup_sites(id, store.popup_sites(id).unwrap_or_default());
            engine.set_download_sites(id, store.download_sites(id).unwrap_or_default());
            webext::WebExtensions::new(&dir).restore_cards(id, &engine);
        }
    })
    .await?;
    // A quit while the helper still compiles drops it, which ends it.
    tokio::select! {
        _ = &mut shutdown => return Ok(()),
        _ = Profile::seeded(seed) => {}
    }
    let (blocker, sites) = tokio::task::spawn_blocking({
        let engine = engine.clone();
        move || {
            engine.retain_content_rule_cache_digests(blocker_service::cached_webkit_digests(&dir));
            start()
        }
    })
    .await??;
    let (send, recv) = oneshot::channel();
    engine.set_blocker_site_preferences(
        id,
        sites,
        BlockerSiteCompletion::new(move |ok| {
            let _ = send.send(ok);
        }),
    );
    ensure!(tokio::time::timeout(Duration::from_secs(8), recv).await??);
    let mut revision = 0;
    let mut installed = None;
    let mut on = *blocks.borrow_and_update();
    let mut turned = false;
    loop {
        let catalog = blocker.maintain();
        ensure!(
            !on || !catalog.enabled_policy_terminal,
            "policy unavailable"
        );
        if revision == 0
            || std::mem::take(&mut turned)
            || installed != catalog.installed_manifest_sha256
        {
            revision += 1;
            let generation = ContentPolicyGeneration::new(revision).context("generation")?;
            tokio::select! {
                _ = &mut shutdown => return Ok(()),
                result = compile(profiles, generation, on, &engine, &blocker) => result?,
            }
            installed = catalog.installed_manifest_sha256;
        }
        tokio::select! {
            _ = &mut shutdown => return Ok(()),
            Ok(()) = blocks.changed() => {
                on = *blocks.borrow_and_update();
                turned = true;
            }
            _ = tokio::time::sleep(Duration::from_secs(10)) => {}
        }
    }
}

async fn compile(
    profiles: [ProfileId; 2],
    generation: ContentPolicyGeneration,
    on: bool,
    engine: &WebviewEngine,
    blocker: &ManagedBlocker,
) -> Result<()> {
    let (send, recv) = oneshot::channel();
    ensure!(
        blocker.compile(
            profiles[0],
            generation,
            zephium_core::blocker::BlockerConfig { enabled: on },
            Box::new(move |v| {
                let _ = send.send(v);
            })
        ) == BlockerDispatch::Scheduled
    );
    let BlockerCompileOutcome::Compiled(rules) =
        tokio::time::timeout(Duration::from_secs(60), recv).await??
    else {
        anyhow::bail!("policy failed")
    };
    // Off is a policy of its own, so pages never wait for rules.
    ensure!(rules.enabled() == on && (!on || rules.coverage().has_blocking_entries()));
    for id in profiles {
        ensure!(
            engine.install_content_rules(id, generation, rules.clone())
                == NativeDispatch::Scheduled
        );
    }
    Ok(())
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
    tokio::time::sleep(Duration::from_secs(2)).await;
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
