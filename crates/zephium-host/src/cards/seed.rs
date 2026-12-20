use super::*;
#[cfg(bundled_rule_list)]
#[path = "../rule_seed.rs"]
mod rule_seed;
pub const PREPARE_BLOCKER: &str = "--prepare-blocker-cache";

/// Early entry point, before platform initialization or opening any database.
pub fn prepare_blocker_cache() -> Result<()> {
    let path = std::env::var_os("ZEPHIUM_SEED_ROOT").context("missing blocker destination")?;
    let dir = ProfileDirectory::open(path.into())?;
    #[cfg(bundled_blocker)]
    if let Ok(cache) = zephium_blocker::CompiledArtifactCacheConfig::new(
        dir.path.join(blocker_service::COMPILED_CACHE_DIRECTORY),
    ) {
        let record = include_bytes!(concat!(env!("OUT_DIR"), "/blocker.gz"));
        cache.seed_if_empty(flate2::read::GzDecoder::new(&record[..]));
    }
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
                #[cfg(bundled_rule_list)]
                if ready {
                    // A miss (including a changed framework) takes the normal compiler
                    // path below. Only WebKit can admit a native list.
                    let _ = install_list(&dir.path, &rules);
                }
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
    #[cfg(not(windows))]
    std::io::stdin().take(64 << 20).read_to_end(&mut input)?;
    #[cfg(windows)]
    {
        // Keep the pipe open after the bounded catalog. EOF then cancels
        // compilation without ever interrupting an in-progress cache rotation.
        let mut length = [0; 4];
        let mut pipe = std::io::stdin().lock();
        pipe.read_exact(&mut length)?;
        let length = u32::from_le_bytes(length) as usize;
        ensure!((1..=64 << 20).contains(&length));
        pipe.take(length as u64).read_to_end(&mut input)?;
        ensure!(input.len() == length);
        zephium_blocker::watch_compile_parent();
    }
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
        #[cfg(windows)]
        let mut pipe = child.stdin.take();
        #[cfg(windows)]
        let written = pipe.as_mut().is_some_and(|stdin| {
            (1..=64 << 20).contains(&input.len())
                && stdin.write_all(&(input.len() as u32).to_le_bytes()).is_ok()
                && input.chunks(64 * 1024).all(|part| {
                    !zephium_blocker::preparation_cancelled() && stdin.write_all(part).is_ok()
                })
        });
        // The helper does the expensive parsing. Only lower it once all
        // input has crossed the pipe, so this worker can always raise it.
        #[cfg(windows)]
        if written && zephium_blocker::preparing_catalog() {
            helper_priority(&child, true);
        }
        #[cfg(not(windows))]
        let written = child
            .stdin
            .take()
            .is_some_and(|mut stdin| stdin.write_all(input).is_ok());
        let deadline = Instant::now() + Duration::from_secs(120);
        loop {
            #[cfg(windows)]
            if pipe.is_some() && (!written || zephium_blocker::preparation_cancelled()) {
                helper_priority(&child, false);
                pipe.take();
            }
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

#[cfg(windows)]
fn helper_priority(child: &std::process::Child, background: bool) {
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::{
        Foundation::HANDLE,
        System::Threading::{SetPriorityClass, BELOW_NORMAL_PRIORITY_CLASS, NORMAL_PRIORITY_CLASS},
    };
    let class = if background {
        BELOW_NORMAL_PRIORITY_CLASS
    } else {
        NORMAL_PRIORITY_CLASS
    };
    // SAFETY: this is the owned handle returned by our own spawn.
    let _ = unsafe { SetPriorityClass(HANDLE(child.as_raw_handle()), class) };
}

#[cfg(bundled_rule_list)]
fn install_list(root: &Path, rules: &zephium_core::blocker::ContentRules) -> Result<()> {
    use std::io::Read;
    if rule_seed::framework_build().as_deref() != Some(env!("ZEPHIUM_RULE_BUILD"))
        || rule_seed::file_name(rules).as_deref() != Some(env!("ZEPHIUM_RULE_FILE"))
    {
        return Ok(());
    }
    let web = ProfileDirectory::private(root.join("web-content"))?;
    let cache = ProfileDirectory::private(web.path.join("content-rules"))?;
    let path = cache.path.join(env!("ZEPHIUM_RULE_FILE"));
    if path.try_exists()? {
        return Ok(());
    }
    // Never expose a partial file to WebKit or replace a list it already owns.
    // Stage outside the store, on the same filesystem.
    let bytes = include_bytes!(concat!(env!("OUT_DIR"), "/rule-list.gz"));
    let mut list = flate2::read::GzDecoder::new(&bytes[..]).take(rule_seed::MAX_BYTES + 1);
    let mut stage = tempfile::NamedTempFile::new_in(&web.path)?;
    let written = std::io::copy(&mut list, &mut stage)?;
    ensure!((1..=rule_seed::MAX_BYTES).contains(&written));
    stage.as_file().sync_all()?;
    stage.persist_noclobber(path)?;
    Ok(())
}
