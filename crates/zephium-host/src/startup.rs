use super::*;
use anyhow::{ensure, Context, Result};
use raw_window_handle::HasWindowHandle;
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};
use zephium_core::{
    ports::{
        blocker::BlockerCompiler,
        engine::{Engine, EngineEvent, UserContent, UserContentGeneration},
    },
    runtime_security::RuntimeSecurityAdvisories,
};
use zephium_engine::{InitialUserContent, MainThreadDispatch, WebviewEngine};

/// Validate the caller's private directory before installing native storage.
/// Construct before entering the window loop or on a blocking worker.
pub struct ProfileDirectory {
    pub(crate) path: PathBuf,
    pub(crate) temporary: bool,
}

impl ProfileDirectory {
    /// The caller retains the directory until shutdown completes.
    pub fn temporary(dir: &tempfile::TempDir) -> Result<Self> {
        let mut profile = Self::open(dir.path().to_owned())?;
        profile.temporary = true;
        Ok(profile)
    }

    /// The installed browser's private data directory, including its account.
    pub fn open(path: PathBuf) -> Result<Self> {
        ensure!(path.is_absolute(), "profile directory must be absolute");
        let meta = std::fs::symlink_metadata(&path)?;
        ensure!(meta.is_dir(), "profile root must be a directory");
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            // SAFETY: geteuid has no preconditions.
            ensure!(
                meta.uid() == unsafe { libc::geteuid() } && meta.mode() & 0o077 == 0,
                "profile directory must be private"
            );
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            use windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;
            ensure!(
                meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 == 0,
                "profile root cannot be a reparse point"
            );
        }
        Ok(Self {
            path: path.canonicalize()?,
            temporary: false,
        })
    }
}

pub struct Config<'a> {
    pub profile_dir: ProfileDirectory,
    pub window: &'a dyn HasWindowHandle,
    pub dispatch: MainThreadDispatch,
    pub advisories: RuntimeSecurityAdvisories,
}

pub struct Host {
    engine: Arc<WebviewEngine>,
    services: Arc<OnceLock<Arc<Services>>>,
    closing: Arc<AtomicBool>,
    startup: tokio::task::JoinHandle<Result<()>>,
    runtime: tokio::runtime::Runtime,
}
impl Host {
    /// Install on the window thread. Keep the parent and dispatcher alive until
    /// shutdown resolves. All service construction runs on the blocking pool.
    pub fn start(config: Config<'_>) -> Result<(Self, async_channel::Receiver<Event>)> {
        let Config {
            profile_dir,
            window,
            dispatch,
            advisories,
        } = config;
        let parent = window.window_handle()?.as_raw();
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .thread_stack_size(16 * 1024 * 1024)
            .enable_all()
            .build()?;
        let guard = runtime.enter();
        let handle = runtime.handle().clone();
        let dispatch: MainThreadDispatch = Arc::new(move |job| {
            let handle = handle.clone();
            dispatch(Box::new(move || {
                let _guard = handle.enter();
                job();
            }))
        });
        let (tx, rx) = async_channel::bounded(1024);
        let events = Events(tx);
        let sink = events.clone();
        let slot = Arc::new(OnceLock::<zephium_app::CallbackHandle>::new());
        let callback = slot.clone();
        let engine = Arc::new(
            zephium_engine::install(
                parent,
                dispatch.clone(),
                profile_dir.path.join("web-content"),
                advisories,
                InitialUserContent::new(
                    UserContentGeneration::new(1).context("generation")?,
                    UserContent {
                        scripts: vec![],
                        styles: initial_styles(),
                    },
                ),
                move |event| match event {
                    EngineEvent::CaptureSelection {
                        id,
                        profile,
                        page,
                        selection,
                    } => {
                        sink.send(Event::Capture {
                            id,
                            profile,
                            page,
                            selection,
                        });
                    }
                    EngineEvent::ExtensionActionMenuSelected { profile, command } => {
                        sink.send(Event::ExtensionMenu { profile, command });
                    }
                    EngineEvent::ShortcutPressed { item, command } => {
                        sink.send(Event::Shortcut { item, command });
                    }
                    other => {
                        if let Some(shell) = callback.get() {
                            shell.dispatch(Command::Engine(other));
                        }
                    }
                },
                |_| {
                    eprintln!("Native page security boundary failed");
                    std::process::abort()
                },
            )
            .map_err(anyhow::Error::msg)?,
        );
        let services = Arc::new(OnceLock::new());
        let closing = Arc::new(AtomicBool::new(false));
        let startup = runtime.spawn_blocking({
            let engine = engine.clone();
            let services = services.clone();
            let closing = closing.clone();
            move || {
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    compose(
                        profile_dir,
                        engine,
                        services,
                        slot,
                        closing,
                        &events,
                        dispatch,
                    )
                }))
                .unwrap_or_else(|_| Err(anyhow::anyhow!("host startup interrupted")));
                if result.is_err() {
                    events.send(Event::StartupFailed);
                }
                result
            }
        });
        drop(guard);
        Ok((
            Self {
                engine,
                services,
                closing,
                startup,
                runtime,
            },
            rx,
        ))
    }
    pub fn engine(&self) -> Arc<WebviewEngine> {
        self.engine.clone()
    }
    /// Spawn asynchronous client calls on this runtime from a window executor.
    pub fn runtime(&self) -> &tokio::runtime::Handle {
        self.runtime.handle()
    }
    pub fn client(&self) -> Option<Client> {
        self.services.get()?.client()
    }
    /// Drive this from the window executor, keeping dispatch alive through teardown.
    pub async fn shutdown(self) -> ShutdownOutcome {
        search_providers::cancel_all();
        self.closing.store(true, Ordering::Release);
        let startup_ok = matches!(self.startup.await, Ok(Ok(())));
        let clean = if let Some(services) = self.services.get() {
            let services = services.clone();
            self.runtime
                .spawn(async move {
                    let deadline = services.shell.shutdown_deadline();
                    control::shutdown(&services.control);
                    let (drained, work, system, agents) = tokio::join!(
                        control::drained(&services.control),
                        services.operations.shutdown(),
                        services.workers.shutdown(),
                        services.agents.shutdown()
                    );
                    let result = tokio::task::spawn_blocking(move || {
                        services.shell.shutdown_with_deadline(deadline).recv()
                    })
                    .await;
                    drained
                        && work
                        && system
                        && agents
                        && matches!(result, Ok(Ok(ShutdownOutcome::Clean)))
                })
                .await
                .unwrap_or(false)
        } else {
            let (send, recv) = tokio::sync::oneshot::channel();
            self.engine.shutdown(Box::new(move |ok| {
                let _ = send.send(ok);
            }));
            self.runtime
                .spawn(async move {
                    matches!(
                        tokio::time::timeout(Duration::from_secs(8), recv).await,
                        Ok(Ok(true))
                    )
                })
                .await
                .unwrap_or(false)
        };
        #[cfg(windows)]
        let clean = self
            .runtime
            .spawn_blocking(|| {
                windows_log::flush_stderr_until(Instant::now() + Duration::from_secs(2))
            })
            .await
            .unwrap_or(false)
            && clean;
        let (finished, joined) = tokio::sync::oneshot::channel();
        let runtime = self.runtime;
        let stopped = std::thread::Builder::new()
            .name("host-shutdown".into())
            .spawn(move || {
                let start = Instant::now();
                let limit = Duration::from_secs(8);
                runtime.shutdown_timeout(limit);
                let _ = finished.send(start.elapsed() < limit);
            })
            .is_ok()
            && joined.await.unwrap_or(false);
        if startup_ok && clean && stopped {
            ShutdownOutcome::Clean
        } else {
            ShutdownOutcome::Unclean
        }
    }
}

fn compose(
    root: ProfileDirectory,
    engine: Arc<WebviewEngine>,
    services: Arc<OnceLock<Arc<Services>>>,
    slot: Arc<OnceLock<zephium_app::CallbackHandle>>,
    closing: Arc<AtomicBool>,
    events: &Events,
    _dispatch: MainThreadDispatch,
) -> Result<()> {
    // Several application registries have process lifetime. Never bind a
    // second storage root to them, including after a partial startup.
    static STARTED: AtomicBool = AtomicBool::new(false);
    ensure!(
        !STARTED.swap(true, Ordering::AcqRel),
        "host already started"
    );
    let dir = &root.path;
    let store = Arc::new(SqliteStore::open(dir)?);
    for (key, value) in zephium_core::preferences::migrations(|key| store.app_setting(key)) {
        ensure!(
            store.set_app_setting(key.into(), value),
            "preference migration refused"
        );
    }
    #[cfg(windows)]
    windows_log::redirect_stderr(dir);
    diagnostics::install(dir.clone());
    let onboarding = zephium_app::onboarding_due(store.as_ref());
    zephium_app::decide_desk_intro(store.as_ref(), onboarding, false);
    menu_text::set_language(store.app_setting("ui.language").as_deref());
    let keymap = keymap::Keymap::load(&store);
    let keys = engine.clone();
    keymap.attach_engine(Box::new(move |table| keys.set_shortcuts(table)));
    let downloads = events.clone();
    ensure!(
        engine.initialize_downloads(store.clone(), move |profile| {
            downloads.send(Event::DownloadsChanged(profile));
        }),
        "download admission"
    );
    engine.retain_content_rule_cache_digests(blocker_service::cached_webkit_digests(dir));
    let validator = engine.clone();
    let blocker = blocker_service::start_with_updates(
        dir,
        Arc::new(move |rules, done| validator.validate_content_rules(rules, done)),
        None,
    )?;
    let terminal = events.clone();
    let weak = Arc::downgrade(&services);
    let emit = Box::new(move |projection| {
        if let Some(state) = weak.upgrade()
            && let Some(s) = state.get()
        {
            s.project(projection);
        }
    });
    let cleanup_owner = Arc::downgrade(&services);
    let cleanup = zephium_app::profile_cleanup::CleanupWorker::start(move |profile| {
        let Some(owner) = cleanup_owner.upgrade() else {
            return false;
        };
        let Some(s) = owner.get() else { return false };
        s.runtime.block_on(s.workers.retire(profile))
            && s.runtime
                .block_on(s.agents.sessions.retire(profile))
                .is_ok()
            && zephium_app::work_connections::store::shared().is_some_and(|c| {
                c.retire_profile(
                    &profile.to_string(),
                    &zephium_app::work_connections::client::keychain::SystemVault,
                )
                .is_ok()
            })
            && s.media.retire_profile(profile).is_ok()
            && s.frames.retire_profile(profile).is_ok()
            && s.providers.activity.retire_profile(profile).is_ok()
    })?;
    let shell = match zephium_app::spawn_suspended_with_profile_cleanup(
        engine.clone(),
        store.clone(),
        blocker.clone(),
        Box::new(move |failure| {
            terminal.send(Event::Terminal(failure));
        }),
        Arc::new(events.clone()),
        emit,
        cleanup,
    ) {
        Ok(shell) => shell,
        Err(error) => {
            blocker.shutdown_until(Instant::now() + Duration::from_secs(8));
            return Err(error.into());
        }
    };
    zephium_app::work_connections::store::install(dir);
    zephium_app::work_screenshots::initialize(store.app_setting_readback("work.screenshots"));
    let operations = work_operations::WorkOperations::with_enablement(
        store.app_setting("ai.enabled").as_deref() != Some("false"),
        store.app_setting("work.enabled").as_deref() != Some("false"),
    );
    let runtime = tokio::runtime::Handle::current();
    let routes = zephium_public_fetch::RouteSource::new(&runtime);
    let reader = zephium_public_fetch::PublicReader::new(Default::default(), routes.clone());
    let providers = Arc::new(work_provider::WorkProviders::new(
        engine.clone(),
        store.clone(),
    ));
    providers.browser.set_public_routes(routes.clone());
    providers.browser.set_public_reader(reader.clone());
    let callback = shell.callback_handle();
    providers
        .activity
        .set_page_observer(Arc::new(move |change| {
            callback.dispatch(Command::WorkChanged(change));
        }));
    let human = events.clone();
    providers
        .browser
        .set_human_page_observer(Arc::new(move |change| {
            human.send(Event::WorkHumanChanged(change));
        }));
    let models = events.clone();
    zephium_app::work_models::install_settings(Arc::new(Settings(Arc::downgrade(&store))));
    zephium_app::work_models::set_observer(Box::new(move || {
        models.send(Event::WorkModelsChanged);
    }));
    let extensions = Arc::new(webext::WebExtensions::new(dir));
    extensions.restore(&shell);
    let Some(home) = home::install(events, &shell, reader.clone(), store.clone()) else {
        let _ = shell.shutdown().recv();
        anyhow::bail!("home admission");
    };
    let (control, agents) = match control::mount(
        events,
        store.clone(),
        &root,
        &shell,
        engine.clone(),
        providers.clone(),
        home.clone(),
    ) {
        Ok(mounted) => mounted,
        Err(e) => {
            let _ = shell.shutdown().recv();
            return Err(e.into());
        }
    };
    let ledger = OperationLedger::default();
    let workers = system::Workers::start(
        store.clone(),
        agents.sessions.clone(),
        events.clone(),
        ledger.clone(),
        control.needs.clone(),
    );
    let state = Arc::new(Services {
        routes: routes.clone(),
        reader,
        temporary: root.temporary,
        assistant: OnceLock::new(),
        engine,
        #[cfg(target_os = "macos")]
        dispatch: _dispatch,
        workers,
        control,
        home,
        spaces: Default::default(),
        media: zephium_store::MediaStore::new(dir.join("media")),
        frames: zephium_store::WorkFrameStore::new(dir.join("work-frames")),
        agents,
        imports: Default::default(),
        runtime,
        extensions,
        providers,
        shell: shell.clone(),
        store: store.clone(),
        events: events.clone(),
        ledger,
        keymap,
        size: Mutex::default(),
        scope: Mutex::default(),
        closing,
        operations,
    });
    page_assist::install(&state, state.engine.clone(), store.clone());
    ensure!(services.set(state).is_ok(), "already installed");
    ensure!(
        slot.set(shell.callback_handle()).is_ok(),
        "already attached"
    );

    ensure!(
        shell.dispatch(Command::AttachAppProxy(zephium_app::AppProxyAttachment(
            Arc::new(move |proxy| routes.set_app_proxy(proxy))
        ))),
        "proxy admission"
    );
    if !root.temporary {
        account::install(events, &store);
    }
    notes::install(events, dir, store, &shell);
    ensure!(shell.admit_startup(), "startup refused");
    ensure!(shell.dispatch(Command::Bootstrap), "bootstrap refused");
    if onboarding {
        events.send(Event::OnboardingDue);
    }
    events.send(Event::Ready);
    Ok(())
}

#[cfg(target_os = "macos")]
pub(crate) fn initial_styles() -> Vec<zephium_core::ports::engine::UserStyle> {
    vec![]
}
#[cfg(target_os = "windows")]
pub(crate) fn initial_styles() -> Vec<zephium_core::ports::engine::UserStyle> {
    use zephium_core::{
        ids::ScriptId,
        injection::MatchSet,
        ports::engine::{ScriptOwner, UserStyle},
    };
    const SCROLLBAR_CSS: &str = "::-webkit-scrollbar{width:10px;height:10px;background:transparent}::-webkit-scrollbar-thumb{background:rgba(140,140,150,.45);border-radius:8px;border:2px solid transparent;background-clip:padding-box}::-webkit-scrollbar-thumb:hover{background:rgba(140,140,150,.75);background-clip:padding-box}::-webkit-scrollbar-track{background:transparent}::-webkit-scrollbar-button{display:none}::-webkit-scrollbar-corner{background:transparent}";
    vec![UserStyle {
        id: ScriptId::from(4),
        owner: ScriptOwner::Builtin,
        css: SCROLLBAR_CSS.into(),
        matches: MatchSet::all_urls(),
        all_frames: true,
    }]
}

struct Settings(std::sync::Weak<SqliteStore>);
impl zephium_app::work_models::WorkModelSettings for Settings {
    fn get(&self, key: &str) -> Option<String> {
        self.0.upgrade()?.app_setting(key)
    }
    fn set(&self, key: String, value: String) -> bool {
        self.0
            .upgrade()
            .is_some_and(|s| s.set_app_setting(key, value))
    }
}

#[cfg(all(test, unix))]
#[test]
fn rejects_shared_or_redirected_profile_without_changing_permissions() {
    use std::os::unix::fs::{symlink, PermissionsExt};
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path().join("private");
    std::fs::create_dir(&dir).unwrap();
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert!(ProfileDirectory::open(dir.clone()).is_err());
    assert_eq!(
        std::fs::metadata(&dir).unwrap().permissions().mode() & 0o777,
        0o755
    );
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).unwrap();
    let link = temp.path().join("redirect");
    symlink(&dir, &link).unwrap();
    assert!(ProfileDirectory::open(link).is_err());
    assert!(ProfileDirectory::open(dir).is_ok());
}
