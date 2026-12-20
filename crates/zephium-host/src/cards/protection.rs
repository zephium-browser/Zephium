use super::*;

pub(super) struct Supply<F> {
    pub seed: Option<tokio::process::Child>,
    pub start: F,
    pub policy: tokio::sync::watch::Receiver<zephium_core::blocker::ProfileBlockerConfig>,
    pub lists: tokio::sync::watch::Sender<Arc<Option<crate::sites::Lists>>>,
}

pub(super) async fn protect(
    profiles: [ProfileId; 2],
    store: Arc<SqliteStore>,
    dir: Option<PathBuf>,
    engine: Arc<WebviewEngine>,
    mut changes: Option<tokio::sync::watch::Receiver<Arc<BlockerSitePreferences>>>,
    Supply {
        seed,
        start,
        mut policy,
        lists,
    }: Supply<
        impl FnOnce() -> Result<(Arc<ManagedBlocker>, Arc<PreparedBlockerSites>)> + Send + 'static,
    >,
    mut shutdown: oneshot::Receiver<()>,
) -> Result<()> {
    let id = profiles[0];
    tokio::task::spawn_blocking({
        let engine = engine.clone();
        let dir = dir.clone();
        move || {
            engine.set_popup_sites(id, store.popup_sites(id).unwrap_or_default());
            engine.set_download_sites(id, store.download_sites(id).context("download policy")?);
            if let Some(dir) = dir {
                webext::WebExtensions::new(&dir).restore_cards(id, &engine);
            }
            Ok::<_, anyhow::Error>(())
        }
    })
    .await??;
    // A quit while the helper still compiles drops it, which ends it.
    tokio::select! {
        _ = &mut shutdown => return Ok(()),
        _ = Profile::seeded(seed) => {}
    }
    let (blocker, sites) = tokio::task::spawn_blocking({
        let engine = engine.clone();
        move || {
            if let Some(dir) = dir {
                engine.retain_content_rule_cache_digests(blocker_service::cached_webkit_digests(
                    &dir,
                ));
            }
            start()
        }
    })
    .await??;
    install_sites(&engine, id, sites).await?;
    let wake = Arc::new(tokio::sync::Notify::new());
    if changes.is_none() {
        let signal = wake.clone();
        blocker.set_change_waker(Arc::new(move || signal.notify_one()));
    }
    let mut revision = 0;
    let mut installed = None;
    loop {
        let config = policy.borrow_and_update().config;
        let catalog = blocker.maintain();
        let status = crate::sites::Lists {
            phase: catalog.phase,
            count: catalog.source_count,
            revision: catalog.package_revision,
            refresh: catalog.refresh_supported && !catalog.enabled_policy_terminal,
        };
        lists.send_if_modified(|old| {
            if **old == Some(status) {
                return false;
            }
            *old = Arc::new(Some(status));
            true
        });
        ensure!(
            !config.enabled || !catalog.enabled_policy_terminal,
            "policy unavailable"
        );
        if revision == 0 || installed.as_ref() != Some(&(config, catalog.installed_manifest_sha256))
        {
            revision += 1;
            let generation = ContentPolicyGeneration::new(revision).context("generation")?;
            tokio::select! {
                _ = &mut shutdown => return Ok(()),
                result = compile(profiles, generation, &engine, &blocker,config) => result?,
            }
            installed = Some((config, catalog.installed_manifest_sha256));
        }
        tokio::select! {
            _ = &mut shutdown => return Ok(()),
            Ok(()) = policy.changed() => {},
            _ = wake.notified() => {},
            sites = async {
                let Some(changes) = &mut changes else { return std::future::pending().await };
                changes.changed().await?;
                Ok::<_, tokio::sync::watch::error::RecvError>(changes.borrow_and_update().clone())
            } => {
                let sites = sites?;
                let blocker = blocker.clone();
                let next = tokio::task::spawn_blocking(move || blocker.prepare_site_preferences(&sites)).await?.context("site policy")?;
                install_sites(&engine, id, next).await?;
            },
            _ = tokio::time::sleep(Duration::from_secs(10)) => {}
        }
    }
}

async fn install_sites(
    engine: &WebviewEngine,
    id: ProfileId,
    sites: Arc<PreparedBlockerSites>,
) -> Result<()> {
    let (send, recv) = oneshot::channel();
    engine.set_blocker_site_preferences(
        id,
        sites,
        BlockerSiteCompletion::new(move |ok| {
            let _ = send.send(ok);
        }),
    );
    ensure!(tokio::time::timeout(Duration::from_secs(8), recv).await??);
    Ok(())
}

async fn compile(
    profiles: [ProfileId; 2],
    generation: ContentPolicyGeneration,
    engine: &WebviewEngine,
    blocker: &ManagedBlocker,
    config: zephium_core::blocker::BlockerConfig,
) -> Result<()> {
    let (send, recv) = oneshot::channel();
    ensure!(
        blocker.compile(
            profiles[0],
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
    for id in profiles {
        ensure!(
            engine.install_content_rules(id, generation, rules.clone())
                == NativeDispatch::Scheduled
        );
    }
    Ok(())
}
