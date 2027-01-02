use super::*;
use zephium_blocker::CookieQuestions;
use zephium_core::blocker::{BlockerConfig, ContentRules};

pub(super) struct Supply<F> {
    pub seed: Option<seed::Seed>,
    pub start: F,
    pub policy: tokio::sync::watch::Receiver<zephium_core::blocker::ProfileBlockerConfig>,
    pub lists: tokio::sync::watch::Sender<Arc<Option<crate::sites::Lists>>>,
    /// Says where questions about cookies are left to the person.
    pub asking: tokio::sync::watch::Receiver<Arc<BlockerSitePreferences>>,
    pub notify: async_channel::Sender<Event>,
}

/// What answers questions about cookies, made once for all profiles, and
/// again only if that failed.
fn questions() -> Option<Arc<CookieQuestions>> {
    use std::io::Read as _;
    static MADE: std::sync::Mutex<Option<Arc<CookieQuestions>>> = std::sync::Mutex::new(None);
    const UBLOCK: &[u8] =
        include_bytes!("../../../../assets/cookie-rules/v1/ublock-cookies.txt.gz");
    const EASYLIST: &[u8] =
        include_bytes!("../../../../assets/cookie-rules/v1/easylist-cookies.txt.gz");
    let mut made = MADE.lock().unwrap_or_else(|p| p.into_inner());
    if made.is_none() {
        let read = |bytes: &[u8]| {
            let mut text = String::new();
            let mut zip = flate2::read::GzDecoder::new(bytes);
            zip.read_to_string(&mut text).ok().map(|_| text)
        };
        *made = CookieQuestions::compile(&read(UBLOCK)?, &read(EASYLIST)?)
            .inspect_err(|why| eprintln!("questions about cookies: {why}"))
            .ok();
    }
    made.clone()
}

pub(super) async fn protect(
    profiles: [ProfileId; 2],
    store: Arc<SqliteStore>,
    dir: Option<PathBuf>,
    engine: Arc<WebviewEngine>,
    mut changes: Option<tokio::sync::watch::Receiver<Arc<BlockerSitePreferences>>>,
    Supply {
        mut seed,
        start,
        mut policy,
        lists,
        mut asking,
        notify,
    }: Supply<
        impl FnOnce(
                Option<blocker_service::Prepared>,
            ) -> Result<(Arc<ManagedBlocker>, Arc<PreparedBlockerSites>)>
            + Send
            + 'static,
    >,
    shutdown: &mut tokio::sync::watch::Receiver<bool>,
) -> Result<()> {
    let id = profiles[0];
    policy_step!("policy_begin");
    // Made beside the lists, which take longer.
    let refusing = asking.borrow().refuses_cookies();
    let early = refusing.then(|| tokio::task::spawn_blocking(questions));
    let restored = blocking(shutdown, {
        let engine = engine.clone();
        let dir = dir.clone();
        let closing = shutdown.clone();
        move || {
            engine.set_popup_sites(id, store.popup_sites(id).unwrap_or_default());
            ensure!(!*closing.borrow(), "profile closing");
            engine.set_download_sites(id, store.download_sites(id).context("download policy")?);
            ensure!(!*closing.borrow(), "profile closing");
            if let Some(dir) = dir {
                for (install, why) in webext::WebExtensions::new(&dir).restore_cards(id, &engine) {
                    emit(
                        &notify,
                        Event::Page(EngineEvent::WebExtensionSettled {
                            profile: id,
                            install,
                            result: Err(why),
                        }),
                    );
                }
            }
            Ok::<_, anyhow::Error>(())
        }
    })
    .await;
    if restored.is_err() {
        seed::stop_seed(seed).await;
        return restored;
    }
    policy_step!("sites_restored");
    let prepared = tokio::select! {
        biased;
        _ = stopping(shutdown) => {
            seed::stop_seed(seed).await;
            return Ok(());
        }
        prepared = seed::join(&mut seed) => prepared,
    };
    policy_step!("seed_joined");
    let (blocker, sites) = blocking(shutdown, {
        #[cfg(not(windows))]
        let engine = engine.clone();
        move || {
            #[cfg(not(windows))]
            if let Some(dir) = dir {
                engine.retain_content_rule_cache_digests(blocker_service::cached_webkit_digests(
                    &dir,
                ));
            }
            start(prepared)
        }
    })
    .await?;
    policy_step!("blocker_started");
    if let Some(early) = early {
        let _ = early.await;
    }
    let mut next = Some(sites);
    // A private window shares the blocker and its one waker with the profile.
    let mut driver = Protection::new(profiles, blocker.clone(), lists, changes.is_none());
    loop {
        if let Some(sites) = next.take()
            && !install_sites(shutdown, |done| {
                engine.set_blocker_site_preferences(id, sites, done)
            })
            .await?
        {
            return Ok(());
        }
        let config = policy.borrow_and_update().config;
        let preferences = asking.borrow_and_update().clone();
        policy_step!("sites_applied");
        tokio::select! {
            biased;
            _ = stopping(shutdown) => return Ok(()),
            result = driver.update(config, &preferences, |id, generation, rules| {
                engine.install_content_rules(id, generation, rules)
            }) => { result?; }
        }
        tokio::select! {
            biased;
            _ = stopping(shutdown) => return Ok(()),
            Ok(()) = policy.changed() => {},
            Ok(()) = asking.changed() => {},
            sites = async {
                let Some(changes) = &mut changes else { return std::future::pending().await };
                changes.changed().await?;
                Ok::<_, tokio::sync::watch::error::RecvError>(changes.borrow_and_update().clone())
            } => {
                let sites = sites?;
                let blocker = blocker.clone();
                next = Some(blocking(shutdown, move || blocker.prepare_site_preferences(&sites).context("site policy")).await?);
            },
            _ = driver.wait() => {}
        }
    }
}

async fn stopping(shutdown: &mut tokio::sync::watch::Receiver<bool>) {
    let _ = shutdown.wait_for(|v| *v).await;
}

// Abort queued work, but join anything already started before its store,
// engine or newly published blocker can be shut down.
async fn blocking<T: Send + 'static>(
    shutdown: &mut tokio::sync::watch::Receiver<bool>,
    work: impl FnOnce() -> Result<T> + Send + 'static,
) -> Result<T> {
    ensure!(!*shutdown.borrow(), "profile closing");
    let mut task = tokio::task::spawn_blocking(work);
    tokio::select! {
        biased;
        _ = stopping(shutdown) => {
            task.abort();
            let _ = task.await;
            anyhow::bail!("profile closing")
        }
        result = &mut task => result?,
    }
}

/// The lists, which package of them, and where cookies may be asked about:
/// nowhere but on these sites, or everywhere.
type Installed = (
    BlockerConfig,
    Option<[u8; 32]>,
    Option<Arc<[zephium_core::blocker::BlockerSite]>>,
);

struct Protection {
    profiles: [ProfileId; 2],
    blocker: Arc<ManagedBlocker>,
    changed: tokio::sync::watch::Receiver<u64>,
    revision: u64,
    installed: Option<Installed>,
    lists: tokio::sync::watch::Sender<Arc<Option<crate::sites::Lists>>>,
}

impl Protection {
    fn new(
        profiles: [ProfileId; 2],
        blocker: Arc<ManagedBlocker>,
        lists: tokio::sync::watch::Sender<Arc<Option<crate::sites::Lists>>>,
        owner: bool,
    ) -> Self {
        // Profiles and private windows can share one blocker and its one waker,
        // so a change is heard by all of them.
        static CHANGED: std::sync::LazyLock<tokio::sync::watch::Sender<u64>> =
            std::sync::LazyLock::new(|| tokio::sync::watch::Sender::new(0));
        let changed = CHANGED.subscribe();
        if owner {
            blocker.set_change_waker(Arc::new(|| {
                CHANGED.send_modify(|n| *n = n.wrapping_add(1));
            }));
        }
        Self {
            profiles,
            blocker,
            changed,
            revision: 0,
            installed: None,
            lists,
        }
    }

    async fn wait(&mut self) {
        let next = self.blocker.next_upkeep_unix();
        tokio::select! {
            _ = self.changed.changed() => {}
            _ = crate::moments::until(next.unwrap_or_default() as i64 * 1000), if next.is_some() => {}
        }
    }

    async fn update(
        &mut self,
        config: BlockerConfig,
        preferences: &BlockerSitePreferences,
        install: impl Fn(ProfileId, ContentPolicyGeneration, Arc<ContentRules>) -> NativeDispatch,
    ) -> Result<BlockerCatalogSnapshot> {
        let catalog = self.blocker.maintain();
        let status = Some(crate::sites::Lists {
            phase: catalog.phase,
            count: catalog.source_count,
            revision: catalog.package_revision,
            refresh: catalog.refresh_supported && !catalog.enabled_policy_terminal,
        });
        self.lists.send_if_modified(|old| {
            let changed = **old != status;
            if changed {
                *old = Arc::new(status);
            }
            changed
        });
        ensure!(
            !config.enabled || !catalog.enabled_policy_terminal,
            "policy unavailable"
        );
        let asking = preferences
            .refuses_cookies()
            .then(|| preferences.asking_sites().cloned().collect());
        let next = (config, catalog.installed_manifest_sha256, asking);
        if self.installed.as_ref() != Some(&next) {
            self.revision += 1;
            let generation = ContentPolicyGeneration::new(self.revision).context("generation")?;
            policy_step!("rules_requested");
            let mut rules = compile(self.profiles[0], generation, &self.blocker, config).await?;
            if let Some(asking) = &next.2
                && let Some(questions) = tokio::task::spawn_blocking(questions).await?
            {
                let styles = questions.beside(rules.cosmetics().cloned(), asking.clone());
                rules = rules.with_page_styles(styles);
            }
            policy_step!("rules_received");
            for id in self.profiles {
                ensure!(install(id, generation, rules.clone()) == NativeDispatch::Scheduled);
            }
            self.installed = Some(next);
        }
        Ok(catalog)
    }
}

async fn install_sites(
    shutdown: &mut tokio::sync::watch::Receiver<bool>,
    install: impl FnOnce(BlockerSiteCompletion),
) -> Result<bool> {
    tokio::select! {
        biased;
        _ = stopping(shutdown) => Ok(false),
        result = async {
            let (send, recv) = oneshot::channel();
            install(BlockerSiteCompletion::new(move |ok| {
                let _ = send.send(ok);
            }));
            tokio::time::timeout(Duration::from_secs(8), recv).await
        } => {
            ensure!(result??);
            Ok(true)
        }
    }
}

async fn compile(
    profile: ProfileId,
    generation: ContentPolicyGeneration,
    blocker: &ManagedBlocker,
    config: BlockerConfig,
) -> Result<Arc<ContentRules>> {
    let (send, recv) = oneshot::channel();
    ensure!(
        blocker.compile(
            profile,
            generation,
            config,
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
    ensure!(
        rules.enabled() == config.enabled
            && (!config.enabled || rules.coverage().has_blocking_entries())
    );
    Ok(rules)
}

#[cfg(test)]
mod fixture;

#[cfg(test)]
#[tokio::test(start_paused = true)]
async fn quit_during_site_install_does_not_wait_for_a_native_receipt() {
    let (stop, mut shutdown) = tokio::sync::watch::channel(false);
    let (send, recv) = oneshot::channel();
    let pending = tokio::spawn(async move {
        install_sites(&mut shutdown, |done| send.send(done).ok().unwrap()).await
    });
    let receipt = recv.await.unwrap();
    let start = tokio::time::Instant::now();
    stop.send_replace(true);
    assert!(!pending.await.unwrap().unwrap());
    assert_eq!(start.elapsed(), Duration::ZERO);
    receipt.finish(true);
}

#[cfg(all(test, windows))]
#[tokio::test(start_paused = true)]
async fn first_rules_wait_for_native_sites_and_fail_closed() {
    for accepted in [false, true] {
        let (send, receipt) = oneshot::channel();
        let (_stop, mut shutdown) = tokio::sync::watch::channel(false);
        let pending = tokio::spawn(async move {
            install_sites(&mut shutdown, |done| send.send(done).ok().unwrap()).await
        });
        let done = receipt.await.unwrap();
        assert!(!pending.is_finished());
        done.finish(accepted);
        assert_eq!(matches!(pending.await.unwrap(), Ok(true)), accepted);
    }
    let (_stop, mut shutdown) = tokio::sync::watch::channel(false);
    let mut held = None;
    assert!(install_sites(&mut shutdown, |done| held = Some(done))
        .await
        .is_err());
    held.unwrap().finish(true);
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::sync::{mpsc, RwLock};
    use tokio::time::timeout;
    use zephium_core::blocker::{
        NetworkDecision, NetworkRequest, NetworkRequestSourceKind, NetworkResourceType,
    };

    const LIMIT: Duration = Duration::from_secs(6);
    const BOTH: &str = "https://always.invalid/ad.js";
    const OLD: &str = "https://old.invalid/ad.js";
    const NEW: &str = "https://new.invalid/ad.js";
    const CANDIDATE: &str = "||always.invalid^\n||new.invalid^";

    fn blocked(rules: &ContentRules, url: &str) -> bool {
        let request = NetworkRequest::top_level_approximation(
            url,
            "https://publisher.invalid/",
            "GET",
            NetworkResourceType::Script,
            NetworkRequestSourceKind::Document,
        )
        .unwrap();
        rules.runtime_policy().unwrap().decide(&request) == NetworkDecision::Block
    }

    type Installed = Arc<RwLock<HashMap<ProfileId, Arc<ContentRules>>>>;

    struct Run {
        driver: Protection,
        installed: Installed,
        validation: tokio::sync::mpsc::Receiver<ContentRuleValidationCompletion>,
        _root: tempfile::TempDir,
    }

    impl Run {
        async fn start(candidate: &str) -> Self {
            let root = tempfile::tempdir_in(std::env::current_dir().unwrap()).unwrap();
            // The profile can change after the release was prepared. Its
            // authenticated current catalog must win for both partitions.
            let prepared = blocker_service::preload_release(root.path(), Arc::default()).unwrap();
            fixture::stage(
                root.path().join("blocker-official-v1"),
                "||always.invalid^\n||old.invalid^",
                candidate,
            )
            .unwrap();
            let (send, validation) = tokio::sync::mpsc::channel(1);
            let blocker = blocker_service::start_with_updates(
                root.path(),
                Arc::new(move |_, done| {
                    send.try_send(done).unwrap();
                }),
                None,
                Some(prepared),
            )
            .unwrap();
            let mut run = Self {
                driver: Protection::new(
                    [ProfileId::from(1), ProfileId::from(2)],
                    blocker,
                    tokio::sync::watch::channel(Default::default()).0,
                    true,
                ),
                installed: Installed::default(),
                validation,
                _root: root,
            };
            let catalog = run.update().await;
            assert!(catalog.candidate_revision.is_some());
            let installed = run.installed.read().unwrap();
            assert_eq!(installed.len(), 2);
            for rules in installed.values() {
                assert_eq!(
                    [BOTH, OLD, NEW].map(|url| blocked(rules, url)),
                    [true, true, false],
                    "{:?}",
                    rules.runtime_policy().unwrap().diagnostics()
                );
            }
            drop(installed);
            run
        }

        async fn update(&mut self) -> BlockerCatalogSnapshot {
            self.driver
                .update(
                    BlockerConfig::default(),
                    &Default::default(),
                    |id, _, rules| {
                        self.installed.write().unwrap().insert(id, rules);
                        NativeDispatch::Scheduled
                    },
                )
                .await
                .unwrap()
        }

        async fn next(&mut self) -> BlockerCatalogSnapshot {
            self.driver.wait().await;
            self.update().await
        }

        async fn finish(&mut self) -> BlockerCatalogSnapshot {
            loop {
                let catalog = self.next().await;
                if catalog.candidate_revision.is_none() {
                    return catalog;
                }
            }
        }
    }

    impl Drop for Run {
        fn drop(&mut self) {
            let _ = self
                .driver
                .blocker
                .shutdown_until(Instant::now() + Duration::from_secs(2));
        }
    }

    #[tokio::test]
    async fn refusing_either_native_install_never_commits_the_pair() {
        let mut run = Run::start(CANDIDATE).await;
        for refused in run.driver.profiles {
            run.driver.installed = None;
            let result = run
                .driver
                .update(BlockerConfig::default(), &Default::default(), |id, _, _| {
                    if id == refused {
                        NativeDispatch::Rejected
                    } else {
                        NativeDispatch::Scheduled
                    }
                })
                .await;
            assert!(result.is_err(), "refused {refused:?}");
            assert!(run.driver.installed.is_none(), "refused {refused:?}");
            run.update().await;
            assert!(run.driver.installed.is_some(), "retry after {refused:?}");
        }
    }

    #[tokio::test]
    async fn both_profiles_block_through_replacement_and_release_the_old_matcher() {
        let mut run = Run::start(CANDIDATE).await;
        let installed = run.installed.clone();
        let (old, matcher) = {
            let profiles = installed.read().unwrap();
            let old = &profiles[&run.driver.profiles[0]];
            (
                Arc::downgrade(old),
                Arc::downgrade(old.runtime_policy().unwrap()),
            )
        };
        let (started, ready) = oneshot::channel();
        let (stop, done) = mpsc::channel();
        let reader = std::thread::spawn(move || {
            let check = || {
                let profiles = installed.read().unwrap();
                assert_eq!(profiles.len(), 2);
                for rules in profiles.values() {
                    assert!(
                        blocked(rules, BOTH),
                        "{:?}",
                        rules.runtime_policy().unwrap().diagnostics()
                    );
                }
            };
            check();
            started.send(()).unwrap();
            while matches!(done.try_recv(), Err(mpsc::TryRecvError::Empty)) {
                check();
                std::thread::yield_now();
            }
            check();
        });
        ready.await.unwrap();
        timeout(LIMIT, async {
            let candidate = run.next().await.candidate_revision.unwrap();
            let done = run.validation.recv().await.unwrap();
            assert!(old.upgrade().is_some());
            done.finish(ContentRuleValidationOutcome::Valid);
            assert_eq!(run.finish().await.installed_revision, Some(candidate));
            assert!(old.upgrade().is_none() && matcher.upgrade().is_none());
        })
        .await
        .expect("replacement waited for the ten-second tick");
        let _ = stop.send(());
        reader.join().unwrap();
        for rules in run.installed.read().unwrap().values() {
            assert_eq!(
                [BOTH, OLD, NEW].map(|url| blocked(rules, url)),
                [true, false, true],
                "{:?}",
                rules.runtime_policy().unwrap().diagnostics()
            );
        }
    }

    #[tokio::test]
    async fn a_compile_failure_keeps_the_installed_rules() {
        // The store accepts the list, but a single line exceeds the compiler limit.
        let mut run = Run::start(&format!("{CANDIDATE}\n||{}^", "a".repeat(65536))).await;
        let old = Arc::downgrade(&run.installed.read().unwrap()[&run.driver.profiles[0]]);
        let catalog = timeout(LIMIT, run.finish()).await.unwrap();
        assert_eq!(
            catalog.phase,
            BlockerCatalogPhase::Failed(BlockerCatalogFailure::Catalog)
        );
        assert!(run.validation.try_recv().is_err());
        for rules in run.installed.read().unwrap().values() {
            assert!(Arc::ptr_eq(rules, &old.upgrade().unwrap()));
            assert!(blocked(rules, OLD) && blocked(rules, BOTH) && !blocked(rules, NEW));
        }
    }

    #[tokio::test]
    async fn native_rejection_leaves_both_profiles_protected() {
        use tokio::time::{timeout_at, Instant};

        let mut run = Run::start(CANDIDATE).await;
        let old = Arc::downgrade(&run.installed.read().unwrap()[&run.driver.profiles[0]]);
        let deadline = Instant::now() + LIMIT;
        timeout_at(deadline, run.next())
            .await
            .expect("first policy did not wake the driver");
        let done = timeout_at(deadline, run.validation.recv())
            .await
            .expect("candidate did not reach native validation")
            .unwrap();
        done.finish(ContentRuleValidationOutcome::Rejected(
            zephium_core::blocker::ContentRuleApplyFailure::NativeCompilation,
        ));
        let catalog = timeout_at(deadline, run.finish())
            .await
            .expect("native rejection did not settle");
        assert_eq!(
            catalog.phase,
            BlockerCatalogPhase::Failed(BlockerCatalogFailure::Catalog)
        );
        for rules in run.installed.read().unwrap().values() {
            assert!(Arc::ptr_eq(rules, &old.upgrade().unwrap()));
            assert!(blocked(rules, OLD) && blocked(rules, BOTH) && !blocked(rules, NEW));
        }
    }

    #[tokio::test]
    async fn a_completion_before_wait_wakes_once_then_respects_the_retry_deadline() {
        let mut run = Run::start(CANDIDATE).await;
        timeout(LIMIT, async {
            run.next().await;
            let done = run.validation.recv().await.unwrap();
            done.finish(ContentRuleValidationOutcome::Unavailable);
            assert!(run.next().await.candidate_revision.is_some());
        })
        .await
        .unwrap();
        assert!(timeout(Duration::from_millis(100), run.driver.wait())
            .await
            .is_err());
        assert!(run.validation.try_recv().is_err());
    }
}
