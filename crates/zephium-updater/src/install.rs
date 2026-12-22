//! Prepare on a worker. Only the clean shutdown path can consume a ready update.
use super::{check, Pending, Version};
use std::time::{Duration, Instant};
use std::{path::PathBuf, process::Command};
use tokio::{sync::watch, task::JoinHandle};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum State {
    Idle,
    Available,
    Ready,
    Failed,
}

pub struct Updates {
    state: watch::Receiver<State>,
    task: JoinHandle<Option<Prepared>>,
}

impl Updates {
    pub fn start(current: &'static str, root: PathBuf) -> Self {
        let (send, state) = watch::channel(State::Idle);
        let task = tokio::spawn(async move {
            match prepare(current, root, &send).await {
                Ok(Some(item)) => {
                    send.send_replace(State::Ready);
                    Some(item)
                }
                Ok(None) => None,
                Err(_) => {
                    send.send_replace(State::Failed);
                    None
                }
            }
        });
        Self { state, task }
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
        tokio::task::spawn_blocking(move || prepared.install(deadline))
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
#[derive(PartialEq, Eq)]
struct Executable {
    device: u64,
    inode: u64,
    changed: (i64, i64),
}

#[cfg(target_os = "macos")]
fn executable(bundle: &std::path::Path) -> Result<Executable, String> {
    use std::os::unix::fs::MetadataExt;
    let metadata = bundle
        .join("Contents/MacOS/zephium-shell")
        .symlink_metadata()
        .map_err(|_| "missing browser executable")?;
    if !metadata.is_file() {
        return Err("invalid browser executable".into());
    }
    Ok(Executable {
        device: metadata.dev(),
        inode: metadata.ino(),
        changed: (metadata.ctime(), metadata.ctime_nsec()),
    })
}

#[cfg(target_os = "macos")]
struct Prepared {
    installed: Executable,
    staged: Executable,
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
        let installed = executable(&live)?;
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::Builder::new()
            .permissions(std::fs::Permissions::from_mode(0o700))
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
        if !candidate.symlink_metadata().is_ok_and(|m| m.is_dir()) {
            return Err("invalid app bundle".into());
        }
        let staged = executable(&candidate)?;
        Self::verify(&candidate, Duration::from_secs(30))?;
        run(
            Command::new(probe).args(["--temporary", "--verify-start", &version]),
            Duration::from_secs(120),
        )?;
        Ok(Self {
            dir,
            live,
            version,
            installed,
            staged,
        })
    }
    fn verify(candidate: &std::path::Path, limit: Duration) -> Result<(), String> {
        run(
            Command::new("/usr/bin/codesign")
                .args([
                    "--verify",
                    "--strict",
                    "--deep",
                    "-R=identifier \"app.zephium.two\" and anchor apple generic",
                ])
                .arg(candidate),
            limit,
        )
    }
    fn install(self, deadline: Instant) -> Result<(), String> {
        let candidate = self.dir.path().join("Zephium.app");
        // Reserve the launch probe and rollback time even on a busy machine.
        let remaining = || {
            deadline
                .saturating_duration_since(Instant::now())
                .saturating_sub(Duration::from_secs(3))
        };
        if remaining().is_zero() {
            return Err("installation deferred".into());
        }
        Self::verify(&candidate, remaining().min(Duration::from_secs(30)))?;
        // Another installer may have replaced the running version since staging.
        if executable(&self.live)? != self.installed
            || executable(&candidate)? != self.staged
            || remaining().is_zero()
        {
            return Err("installation deferred".into());
        }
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
    fn install(mut self, deadline: Instant) -> Result<(), String> {
        use std::os::windows::{
            fs::{MetadataExt, OpenOptionsExt},
            process::CommandExt,
        };
        let mut file = tempfile::Builder::new()
            .suffix(".exe")
            .tempfile_in(&self.root)
            .map_err(|_| "cannot stage installer")?;
        std::io::copy(self.pending.payload.verified_file()?, &mut file)
            .map_err(|_| "cannot write installer")?;
        file.as_file()
            .sync_all()
            .map_err(|_| "cannot flush installer")?;
        let path = self.root.join("installer.exe");
        file.persist_noclobber(&path)
            .map_err(|_| "cannot retain installer")?;
        // Keep writes and renames denied from verification through CreateProcess.
        let mut installer = std::fs::File::options()
            .read(true)
            .share_mode(1) // FILE_SHARE_READ
            .custom_flags(0x0020_0000) // FILE_FLAG_OPEN_REPARSE_POINT
            .open(&path)
            .map_err(|_| "cannot lock installer")?;
        if !installer
            .metadata()
            .is_ok_and(|m| m.is_file() && m.file_attributes() & 0x400 == 0)
        {
            return Err("invalid installer".into());
        }
        self.pending.payload.verify_installer(&mut installer)?;
        if Instant::now() >= deadline {
            return Err("installation deferred".into());
        }
        // NSIS consumes the remainder of the command line after /D= verbatim.
        let mut destination = std::ffi::OsString::from("/D=");
        destination.push(self.dir);
        Command::new(&path)
            .args(["/S", "/UPDATE"])
            .raw_arg(destination)
            .spawn()
            .map_err(|_| "cannot start installer")?;
        drop(installer);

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

#[cfg(all(test, target_os = "macos"))]
#[test]
fn replacing_a_staged_executable_invalidates_the_probe() {
    let dir = tempfile::tempdir().unwrap();
    let bin = dir.path().join("Contents/MacOS");
    std::fs::create_dir_all(&bin).unwrap();
    let path = bin.join("zephium-shell");
    std::fs::write(&path, "tested").unwrap();
    let staged = executable(dir.path()).unwrap();
    std::fs::write(bin.join("other"), "untested").unwrap();
    std::fs::rename(bin.join("other"), path).unwrap();
    assert!(executable(dir.path()).unwrap() != staged);
}

#[cfg(test)]
#[tokio::test]
async fn incomplete_or_late_shutdown_skips_a_ready_update() {
    let ready = || Updates {
        state: watch::channel(State::Ready).1,
        // A missing artifact makes an attempted install observable without launching anything.
        task: tokio::spawn(async { None }),
    };
    let deadline = Instant::now() + Duration::from_secs(30);
    assert!(ready().finish(false, deadline).await);
    assert!(ready().finish(true, Instant::now()).await);
    assert!(!ready().finish(true, deadline).await);
}
