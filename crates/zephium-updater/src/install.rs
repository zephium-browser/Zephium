//! Prepare on a worker. Only the clean shutdown path can consume a ready update.
use super::{check, Pending, Version};
use std::sync::Arc;
use std::time::{Duration, Instant};
use std::{path::PathBuf, process::Command};
use tokio::{
    sync::{watch, Notify},
    task::JoinHandle,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum State {
    Idle,
    Checking,
    /// There is nothing newer.
    Current,
    Available,
    Ready,
    Failed,
}

pub struct Updates {
    state: watch::Receiver<State>,
    again: Arc<Notify>,
    task: JoinHandle<Option<Prepared>>,
}

impl Updates {
    pub fn start(current: &'static str, root: PathBuf) -> Self {
        let (send, state) = watch::channel(State::Idle);
        let again = Arc::new(Notify::new());
        let asked = again.clone();
        let task = tokio::spawn(async move {
            loop {
                // Looks when told: at the start if the person lets it, and
                // whenever they ask.
                asked.notified().await;
                send.send_replace(State::Checking);
                match prepare(current, root.clone(), &send).await {
                    Ok(Some(item)) => {
                        send.send_replace(State::Ready);
                        return Some(item);
                    }
                    Ok(None) => send.send_replace(State::Current),
                    Err(_) => send.send_replace(State::Failed),
                };
            }
        });
        Self { state, again, task }
    }

    /// Notify it to look again.
    pub fn again(&self) -> Arc<Notify> {
        self.again.clone()
    }

    pub fn state(&self) -> watch::Receiver<State> {
        self.state.clone()
    }

    pub async fn finish(self, clean: bool, deadline: Instant) -> bool {
        if !clean
            || deadline.saturating_duration_since(Instant::now()) < Duration::from_secs(3)
            || *self.state.borrow() != State::Ready
        {
            self.task.abort();
            return true;
        }
        let Ok(Some(prepared)) = self.task.await else {
            return false;
        };
        tokio::task::spawn_blocking(move || prepared.install())
            .await
            .is_ok_and(|r| r.is_ok())
    }
}

async fn prepare(
    current: &str,
    root: PathBuf,
    status: &watch::Sender<State>,
) -> Result<Option<Prepared>, String> {
    let current = Version::parse(current).map_err(|_| "invalid current version")?;
    #[cfg(windows)]
    let _ = tokio::fs::remove_file(root.join("installer.exe")).await;
    let Some(update) = check(
        &current,
        status,
        #[cfg(windows)]
        root.join("pending-update"),
    )
    .await?
    else {
        return Ok(None);
    };
    tokio::task::spawn_blocking(move || Prepared::stage(update, root))
        .await
        .map_err(|_| "staging interrupted")?
        .map(Some)
}

#[cfg(target_os = "macos")]
fn run(cmd: &mut Command, limit: Duration) -> Result<(), String> {
    let mut child = cmd.spawn().map_err(|_| "cannot start update step")?;
    let end = std::time::Instant::now() + limit;
    while std::time::Instant::now() < end {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => return Ok(()),
            Ok(Some(_)) => return Err("update step failed".into()),
            Ok(None) => std::thread::sleep(Duration::from_millis(25)),
            Err(_) => break,
        }
    }
    let _ = child.kill();
    let _ = child.wait();
    Err("update step interrupted".into())
}

#[cfg(target_os = "macos")]
struct Prepared {
    dir: tempfile::TempDir,
    live: PathBuf,
    version: String,
}

#[cfg(target_os = "macos")]
impl Prepared {
    fn stage(mut pending: Pending, _root: PathBuf) -> Result<Self, String> {
        let exe = std::env::current_exe().map_err(|_| "cannot find browser")?;
        let live = exe
            .ancestors()
            .nth(3)
            .filter(|p| p.extension().is_some_and(|ext| ext == "app"))
            .ok_or("not bundled")?
            .to_owned();
        let dir = tempfile::Builder::new()
            .prefix(".zephium-")
            .tempdir_in(live.parent().ok_or("not installed")?)
            .map_err(|_| "installation is read only")?;
        let input = pending
            .payload
            .verified_file()?
            .try_clone()
            .map_err(|_| "cannot read package")?;
        run(
            Command::new("/usr/bin/tar")
                .env_clear()
                .current_dir(dir.path())
                .args(["-xzf", "-"])
                .stdin(input),
            Duration::from_secs(60),
        )?;
        let candidate = dir.path().join("Zephium.app");
        let version = pending.version.to_string();
        let probe = candidate.join("Contents/MacOS/zephium-shell");
        if !candidate.symlink_metadata().is_ok_and(|m| m.is_dir())
            || !probe.symlink_metadata().is_ok_and(|m| m.is_file())
        {
            return Err("invalid app bundle".into());
        }
        Self::verify(&candidate)?;
        run(
            Command::new(probe).args(["--temporary", "--verify-start", &version]),
            Duration::from_secs(120),
        )?;
        Ok(Self { dir, live, version })
    }
    fn verify(candidate: &std::path::Path) -> Result<(), String> {
        run(
            Command::new("/usr/bin/codesign")
                .args([
                    "--verify",
                    "--strict",
                    "--deep",
                    "-R=identifier \"app.zephium.two\" and anchor apple generic",
                ])
                .arg(candidate),
            Duration::from_secs(30),
        )
    }
    fn install(self) -> Result<(), String> {
        let candidate = self.dir.path().join("Zephium.app");
        Self::verify(&candidate)?;
        let result = replace(&self.live, &candidate, || {
            run(
                Command::new(self.live.join("Contents/MacOS/zephium-shell")).args([
                    "--temporary",
                    "--verify-install",
                    &self.version,
                ]),
                Duration::from_secs(2),
            )
        });
        if matches!(result, Err(ExchangeError::Rollback)) {
            // The old application is here. Never delete it if rollback itself failed.
            let _ = self.dir.keep();
        }
        result.map_err(|_| "application replacement failed".to_owned())
    }
}

#[cfg(target_os = "macos")]
#[derive(Debug)]
enum ExchangeError {
    Refused,
    Startup,
    Rollback,
}

#[cfg(target_os = "macos")]
fn replace(
    live: &std::path::Path,
    candidate: &std::path::Path,
    probe: impl FnOnce() -> Result<(), String>,
) -> Result<(), ExchangeError> {
    use std::{ffi::CString, os::unix::ffi::OsStrExt};
    let path = |p: &std::path::Path| {
        CString::new(p.as_os_str().as_bytes()).map_err(|_| ExchangeError::Refused)
    };
    let (a, b) = (path(live)?, path(candidate)?);
    let swap = || {
        // SAFETY: two live, NUL-terminated paths on the same filesystem.
        if unsafe { libc::renamex_np(a.as_ptr(), b.as_ptr(), libc::RENAME_SWAP) } == 0 {
            Ok(())
        } else {
            Err(ExchangeError::Refused)
        }
    };
    swap()?;
    if probe().is_err() {
        swap().map_err(|_| ExchangeError::Rollback)?;
        return Err(ExchangeError::Startup);
    }
    Ok(())
}

#[cfg(windows)]
struct Prepared {
    pending: Pending,
    dir: PathBuf,
    root: PathBuf,
}
#[cfg(windows)]
impl Prepared {
    fn stage(pending: Pending, root: PathBuf) -> Result<Self, String> {
        let exe = std::env::current_exe().map_err(|_| "missing installation")?;
        let dir = exe.parent().ok_or("missing installation")?.to_owned();
        let marker = dir.join("zephium.identity");
        if !marker
            .symlink_metadata()
            .is_ok_and(|m| m.is_file() && m.len() == b"app.zephium.two".len() as u64)
            || std::fs::read(marker).as_deref().ok() != Some(b"app.zephium.two")
        {
            return Err("not installed".into());
        }
        Ok(Self { pending, dir, root })
    }
    fn install(mut self) -> Result<(), String> {
        let mut file = tempfile::Builder::new()
            .suffix(".exe")
            .tempfile_in(&self.root)
            .map_err(|_| "cannot stage installer")?;
        std::io::copy(self.pending.payload.verified_file()?, &mut file)
            .map_err(|_| "cannot write installer")?;
        let path = self.root.join("installer.exe");
        file.persist_noclobber(&path)
            .map_err(|_| "cannot retain installer")?;
        // NSIS consumes the remainder of the command line after /D= verbatim.
        use std::os::windows::process::CommandExt;
        let mut cmd = Command::new(&path);
        cmd.args(["/S", "/UPDATE"])
            .raw_arg(format!("/D={}", self.dir.display()));
        cmd.spawn().map_err(|_| "cannot start installer")?;

        Ok(())
    }
}

#[cfg(all(test, target_os = "macos"))]
#[test]
fn failed_launch_exchanges_the_previous_bundle_back() {
    let root = tempfile::tempdir().unwrap();
    let old = root.path().join("live");
    let new = root.path().join("new");
    std::fs::write(&old, "working").unwrap();
    std::fs::write(&new, "broken").unwrap();
    assert!(replace(&old, &new, || {
        assert_eq!(std::fs::read(&old).unwrap(), b"broken");
        Err("failed".into())
    })
    .is_err());
    assert_eq!(std::fs::read(&old).unwrap(), b"working");
    replace(&old, &new, || Ok(())).unwrap();
    assert_eq!(std::fs::read(&old).unwrap(), b"broken");
}
