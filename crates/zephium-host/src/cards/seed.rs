use super::*;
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
pub(super) fn compile_elsewhere(root: PathBuf) -> zephium_blocker::CompileElsewhere {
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
