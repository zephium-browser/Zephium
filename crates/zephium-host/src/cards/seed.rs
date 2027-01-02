use super::*;
#[cfg(target_os = "macos")]
#[path = "../rule_seed.rs"]
mod rule_seed;
const CANCEL_GRACE: Duration = Duration::from_millis(250);

#[cfg(not(windows))]
pub(super) type Seed = tokio::process::Child;

#[cfg(windows)]
pub(super) struct Seed {
    cancel: oneshot::Sender<()>,
    pub(super) task: tokio::task::JoinHandle<Option<blocker_service::Prepared>>,
}

#[cfg(windows)]
pub(super) fn preload(root: PathBuf, mut child: Option<tokio::process::Child>) -> Seed {
    use std::sync::atomic::{AtomicBool, Ordering};
    let (cancel, mut cancelled) = oneshot::channel();
    let task = tokio::spawn(async move {
        tokio::select! {
            biased;
            _ = &mut cancelled => {
                stop_child(child).await;
                return None;
            }
            _ = Profile::seeded(&mut child) => {}
        }
        let stop = Arc::new(AtomicBool::new(false));
        let mut decode = tokio::task::spawn_blocking({
            let stop = stop.clone();
            move || blocker_service::preload_release(&root, stop)
        });
        // A slow speculative read must yield to the normal bounded compile.
        // Join before releasing the profile or starting any replacement work.
        tokio::select! {
            _ = cancelled => {}
            result = tokio::time::timeout(Duration::from_secs(60), &mut decode) => {
                if let Ok(result) = result {
                    return result.ok().flatten();
                }
            }
        }
        stop.store(true, Ordering::SeqCst);
        decode.abort();
        let _ = decode.await;
        None
    });
    Seed { cancel, task }
}

pub(super) async fn stop_seed(seed: Option<Seed>) {
    #[cfg(windows)]
    if let Some(seed) = seed {
        let _ = seed.cancel.send(());
        let _ = seed.task.await;
    }
    #[cfg(not(windows))]
    stop_child(seed).await;
}

pub(super) async fn join(seed: &mut Option<Seed>) -> Option<blocker_service::Prepared> {
    #[cfg(windows)]
    {
        (&mut seed.as_mut()?.task).await.ok().flatten()
    }
    #[cfg(not(windows))]
    {
        Profile::seeded(seed).await;
        None
    }
}

async fn stop_child(seed: Option<tokio::process::Child>) {
    if let Some(mut child) = seed {
        drop(child.stdin.take());
        if !matches!(
            tokio::time::timeout(CANCEL_GRACE, child.wait()).await,
            Ok(Ok(_))
        ) {
            let _ = child.kill().await;
        }
    }
}

pub const PREPARE_BLOCKER: &str = "--prepare-blocker-cache";

/// Optional cache hints embedded by a native release build.
#[derive(Default)]
pub struct BundledBlocker {
    pub record: Option<&'static [u8]>,
    #[cfg(target_os = "macos")]
    pub native: Option<(&'static str, &'static str, &'static [u8])>,
}

/// Early entry point, before platform initialization or opening any database.
pub fn prepare_blocker_cache(bundle: BundledBlocker) -> Result<()> {
    let path = std::env::var_os("ZEPHIUM_SEED_ROOT").context("missing blocker destination")?;
    let dir = ProfileDirectory::open(path.into())?;
    zephium_blocker::watch_compile_parent();
    policy_step!("seed_begin");
    if let Some(record) = bundle.record
        && let Ok(cache) = zephium_blocker::CompiledArtifactCacheConfig::new(
            dir.path.join(blocker_service::COMPILED_CACHE_DIRECTORY),
        )
    {
        let _persisted = cache.seed_if_empty(flate2::read::GzDecoder::new(record));
        #[cfg(all(windows, feature = "measure"))]
        if _persisted {
            policy_step!("seed_persisted");
        }
    }
    // Validate even a freshly written package and retain source fallback.
    if zephium_blocker::preparation_cancelled() {
        return Ok(());
    }
    let worker = blocker_service::start_seed_only(&dir.path)?;
    #[cfg(test)]
    held(&dir.path);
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
                if zephium_blocker::preparation_cancelled() {
                    return false;
                }
                let ready = rules.enabled() && rules.coverage().has_blocking_entries();
                #[cfg(target_os = "macos")]
                if ready && let Some(native) = bundle.native {
                    // A miss (including a changed framework) takes the normal compiler
                    // path below. Only WebKit can admit a native list.
                    let _ = install_list(&dir.path, &rules, native);
                }
                #[cfg(all(target_os = "macos", not(test)))]
                let ready = ready
                    && !zephium_blocker::preparation_cancelled()
                    && zephium_engine::prepare_rule_list(&dir.path.join("web-content"), &rules);
                ready
            });
    #[cfg(all(windows, feature = "measure"))]
    if ready {
        policy_step!("seed_compiled");
    }
    ensure!(
        worker.shutdown_until(Instant::now() + Duration::from_secs(8))
            == BlockerShutdownOutcome::Clean
            && (ready || zephium_blocker::preparation_cancelled()),
        "blocker preparation failed"
    );
    Ok(())
}

/// For a test that stops the helper: it waits here, with the cache its own and
/// the work before it, for as long as `hold` lies in the profile.
#[cfg(test)]
fn held(root: &Path) {
    let hold = root.join("hold");
    if hold.exists() {
        std::fs::write(root.join("held"), "").unwrap();
    }
    let limit = Instant::now() + Duration::from_secs(60);
    while hold.exists() && Instant::now() < limit {
        std::thread::sleep(Duration::from_millis(2));
    }
}

pub const COMPILE_BLOCKER: &str = "--compile-blocker-catalog";

/// Early entry point: compiles a list update read from standard input into the
/// profile's blocker cache, so the browser never holds the compiler's memory.
pub fn compile_blocker_catalog() -> Result<()> {
    use std::io::Read;
    let path = std::env::var_os("ZEPHIUM_SEED_ROOT").context("missing blocker destination")?;
    let dir = ProfileDirectory::open(path.into())?;
    let mut input = Vec::new();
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
    let rules = zephium_blocker::compile_into_cache(&input, cache);
    drop(input);
    // A browser that quits takes the pipe with it. A compile it cut short
    // gives no rules, and that is no fault to report.
    if zephium_blocker::preparation_cancelled() {
        return Ok(());
    }
    let rules = rules.context("blocker compile")?;
    ensure!(rules.enabled() && rules.coverage().has_blocking_entries());
    #[cfg(target_os = "macos")]
    ensure!(
        zephium_engine::prepare_rule_list(&dir.path.join("web-content"), &rules)
            || zephium_blocker::preparation_cancelled()
    );
    Ok(())
}

/// Runs [`compile_blocker_catalog`] in a child process of this binary.
pub(super) fn compile_elsewhere(root: PathBuf) -> zephium_blocker::CompileElsewhere {
    Arc::new(move |input: &[u8]| {
        use std::io::Write;
        if !(1..=64 << 20).contains(&input.len()) || zephium_blocker::preparation_cancelled() {
            return false;
        }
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
        let mut deadline = Instant::now() + Duration::from_secs(120);
        // Keep the worker able to stop a helper stalled before its first read.
        let mut pipe = std::thread::scope(|scope| {
            let mut pipe = child.stdin.take()?;
            let writer = std::thread::Builder::new()
                .spawn_scoped(scope, move || {
                    pipe.write_all(&(input.len() as u32).to_le_bytes()).ok()?;
                    pipe.write_all(input).ok()?;
                    Some(pipe)
                })
                .ok()?;
            while !writer.is_finished() {
                if zephium_blocker::preparation_cancelled() || Instant::now() >= deadline {
                    let _ = child.kill();
                    break;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            writer.join().ok().flatten()
        });
        if pipe.is_none() {
            let _ = child.kill();
            let _ = child.wait();
            return false;
        }
        // The helper does the expensive parsing. Only lower it once all
        // input has crossed the pipe, so this worker can always raise it.
        #[cfg(windows)]
        if zephium_blocker::preparing_catalog() {
            helper_priority(&child, true);
        }
        loop {
            if pipe.is_some() && zephium_blocker::preparation_cancelled() {
                #[cfg(windows)]
                helper_priority(&child, false);
                pipe.take();
                // Give a rotation its final syncs. A native compiler cannot
                // observe the pipe once it has entered the system framework.
                deadline = deadline.min(Instant::now() + CANCEL_GRACE);
            }
            match child.try_wait() {
                Ok(Some(status)) => return pipe.is_some() && status.success(),
                Ok(None) if Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(20))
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

#[cfg(target_os = "macos")]
fn install_list(
    root: &Path,
    rules: &zephium_core::blocker::ContentRules,
    (build, name, bytes): (&str, &str, &[u8]),
) -> Result<()> {
    use std::io::Read;
    if rule_seed::framework_build().as_deref() != Some(build)
        || rule_seed::file_name(rules).as_deref() != Some(name)
    {
        return Ok(());
    }
    let web = ProfileDirectory::private(root.join("web-content"))?;
    let cache = ProfileDirectory::private(web.path.join("content-rules"))?;
    let path = cache.path.join(name);
    if path.try_exists()? {
        return Ok(());
    }
    // Never expose a partial file to WebKit or replace a list it already owns.
    // Stage outside the store, on the same filesystem.
    let mut list = flate2::read::GzDecoder::new(bytes).take(rule_seed::MAX_BYTES + 1);
    let mut stage = tempfile::NamedTempFile::new_in(&web.path)?;
    let mut buffer = [0; 32 * 1024];
    let mut written = 0;
    while !zephium_blocker::preparation_cancelled() {
        let n = list.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        std::io::Write::write_all(&mut stage, &buffer[..n])?;
        written += n as u64;
    }
    ensure!(!zephium_blocker::preparation_cancelled());
    ensure!((1..=rule_seed::MAX_BYTES).contains(&written));
    stage.as_file().sync_all()?;
    stage.persist_noclobber(path)?;
    Ok(())
}
