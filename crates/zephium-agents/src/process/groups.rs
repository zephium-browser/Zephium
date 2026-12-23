use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{self, Read},
    os::unix::fs::{DirBuilderExt, OpenOptionsExt},
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
};

struct Helpers {
    directory: PathBuf,
    groups: Mutex<Option<std::collections::HashSet<i32>>>,
}

static HELPERS: OnceLock<Helpers> = OnceLock::new();

pub fn install(root: &Path) -> io::Result<()> {
    recover(root)?;
    HELPERS
        .set(Helpers {
            directory: root.join(ulid::Ulid::nil().to_string()),
            groups: Mutex::new(Some(Default::default())),
        })
        .map_err(|_| {
            io::Error::new(
                io::ErrorKind::AlreadyExists,
                "Agent supervisor already installed",
            )
        })
}

pub(super) fn helper_record() -> Option<PathBuf> {
    HELPERS
        .get()
        .map(|helpers| helpers.directory.join(ulid::Ulid::new().to_string()))
}

impl Helpers {
    fn register(&self, pid: i32) -> io::Result<()> {
        let mut state = self.groups.lock().expect("helper groups");
        state.as_mut().ok_or(io::ErrorKind::BrokenPipe)?.insert(pid);
        Ok(())
    }

    fn shutdown(&self) {
        let mut state = self.groups.lock().expect("helper groups");
        if let Some(groups) = state.take() {
            // Tree's hold on the unreaped leader ends only after forget_helper acquires this lock.
            for pid in groups {
                unsafe {
                    libc::killpg(pid, libc::SIGKILL);
                }
            }
        }
    }
}

pub(super) fn register_helper(pid: i32) -> io::Result<()> {
    HELPERS
        .get()
        .map_or(Ok(()), |helpers| helpers.register(pid))
}

pub(super) fn forget_helper(pid: i32) {
    if let Some(helpers) = HELPERS.get()
        && let Some(groups) = helpers.groups.lock().expect("helper groups").as_mut()
    {
        groups.remove(&pid);
    }
}

pub fn shutdown_helpers() {
    if let Some(helpers) = HELPERS.get() {
        helpers.shutdown();
    }
}

#[derive(Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Group {
    pid: i32,
    seconds: u64,
    micros: u64,
}

fn identity(pid: i32) -> io::Result<Option<Group>> {
    if pid <= 1 || pid == unsafe { libc::getpgrp() } {
        return Ok(None);
    }
    let Some(info) = bsd_info(pid)? else {
        return Ok(None);
    };
    Ok(
        (info.pbi_pgid == pid as u32 && info.pbi_uid == unsafe { libc::geteuid() }).then_some(
            Group {
                pid,
                seconds: info.pbi_start_tvsec,
                micros: info.pbi_start_tvusec,
            },
        ),
    )
}

fn bsd_info(pid: i32) -> io::Result<Option<libc::proc_bsdinfo>> {
    let mut info = std::mem::MaybeUninit::<libc::proc_bsdinfo>::uninit();
    let size = size_of::<libc::proc_bsdinfo>() as i32;
    let read = unsafe {
        libc::proc_pidinfo(
            pid,
            libc::PROC_PIDTBSDINFO,
            0,
            info.as_mut_ptr().cast(),
            size,
        )
    };
    if read != size {
        let err = io::Error::last_os_error();
        return if err.raw_os_error() == Some(libc::ESRCH) {
            Ok(None)
        } else {
            Err(err)
        };
    }
    Ok(Some(unsafe { info.assume_init() }))
}

fn directory(path: &Path) -> io::Result<()> {
    match fs::DirBuilder::new().mode(0o700).create(path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists && path.symlink_metadata()?.is_dir() => {
            Ok(())
        }
        Err(e) => Err(e),
    }
}

pub(super) fn record(path: &Path, pid: i32) -> io::Result<()> {
    let dir = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
    directory(dir)?;
    let group = identity(pid)?.ok_or(io::ErrorKind::NotFound)?;
    let mut file = tempfile::NamedTempFile::new_in(dir)?;
    serde_json::to_writer(&mut file, &group)?;
    file.persist_noclobber(path)?;
    Ok(())
}

// Darwin checks the PID generation in the audit token when delivering the signal.
unsafe extern "C" {
    fn proc_signal_with_audittoken(token: *const [u32; 8], signal: i32) -> i32;
}

fn audit_token(pid: i32) -> io::Result<[u32; 8]> {
    // XNU's PROC_PIDUNIQIDENTIFIERINFO includes the exec generation used by
    // proc_signal_with_audittoken. Unknown layouts must fail closed.
    #[repr(C)]
    struct UniqueInfo {
        executable: [u8; 16],
        unique_id: u64,
        parent_unique_id: u64,
        id_version: i32,
        reserved: u32,
        reserved2: [u64; 2],
    }
    let mut info = std::mem::MaybeUninit::<UniqueInfo>::zeroed();
    let size = size_of::<UniqueInfo>() as i32;
    if unsafe { libc::proc_pidinfo(pid, 17, 0, info.as_mut_ptr().cast(), size) } != size {
        return Err(io::Error::last_os_error());
    }
    let version = unsafe { info.assume_init() }.id_version as u32;
    if version == 0 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok([0, 0, 0, 0, 0, pid as u32, 0, version])
}

fn signal(token: &[u32; 8], sig: i32) -> io::Result<bool> {
    if unsafe { proc_signal_with_audittoken(token, sig) } == 0 {
        return Ok(true);
    }
    let error = io::Error::last_os_error();
    if error.raw_os_error() == Some(libc::ESRCH) {
        Ok(false)
    } else {
        Err(error)
    }
}

/// Whether anything of the group still runs, one of it left aside. If that
/// cannot be told, it does.
pub(super) fn runs(group: i32, besides: Option<i32>) -> bool {
    let mut members = [0i32; 64];
    let count = unsafe {
        libc::proc_listpgrppids(
            group,
            members.as_mut_ptr().cast(),
            size_of_val(&members) as i32,
        )
    };
    let Some(members) = usize::try_from(count).ok().and_then(|n| members.get(..n)) else {
        return true;
    };
    members.len() == 64
        || members.iter().any(|&pid| {
            let live = |info: libc::proc_bsdinfo| info.pbi_status != libc::SZOMB;
            pid > 1 && Some(pid) != besides && !bsd_info(pid).is_ok_and(|i| !i.is_some_and(live))
        })
}

fn reap(group: &Group) -> io::Result<()> {
    if identity(group.pid)?.as_ref() != Some(group) {
        return Ok(());
    }
    let mut members = vec![0i32; 64];
    let until = std::time::Instant::now() + std::time::Duration::from_secs(2);
    loop {
        let leader = match audit_token(group.pid) {
            Err(_) if identity(group.pid)?.as_ref() != Some(group) => return Ok(()),
            result => result?,
        };
        if identity(group.pid)?.as_ref() != Some(group) {
            return Ok(());
        }
        let stopped = signal(&leader, libc::SIGSTOP)?;
        let count = unsafe {
            libc::proc_listpgrppids(
                group.pid,
                members.as_mut_ptr().cast(),
                (members.len() * size_of::<i32>()) as i32,
            )
        };
        if count <= 0 {
            return Err(io::Error::last_os_error());
        }
        if count as usize >= members.len() {
            if members.len() >= 131072 {
                return Err(io::ErrorKind::InvalidData.into());
            }
            members.resize(members.len() * 2, 0);
            continue;
        }
        let mut live = false;
        for &pid in &members[..count as usize] {
            if pid <= 1 || pid == group.pid {
                continue;
            }
            let Some(info) = bsd_info(pid)? else {
                continue;
            };
            if info.pbi_pgid != group.pid as u32 || info.pbi_status == libc::SZOMB {
                continue;
            }
            let token = match audit_token(pid) {
                Ok(t) => t,
                Err(_) if bsd_info(pid)?.is_none_or(|info| info.pbi_status == libc::SZOMB) => {
                    continue
                }
                Err(e) => return Err(e),
            };
            if bsd_info(pid)?.is_some_and(|info| info.pbi_pgid == group.pid as u32)
                && identity(group.pid)?.as_ref() == Some(group)
            {
                signal(&token, libc::SIGKILL)?;
                live = true;
            }
        }
        if !live && stopped && signal(&leader, libc::SIGKILL)? {
            return Ok(());
        }
        if std::time::Instant::now() >= until {
            return Err(io::ErrorKind::TimedOut.into());
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

pub fn recover(root: &Path) -> io::Result<()> {
    directory(root)?;
    for profile in fs::read_dir(root)? {
        let profile = profile?;
        if !profile.file_type()?.is_dir() || !valid_id(&profile.path()) {
            continue;
        }
        for entry in fs::read_dir(profile.path())? {
            let entry = entry?;
            if !entry.file_type()?.is_file() || !valid_id(&entry.path()) {
                continue;
            }
            let file = fs::OpenOptions::new()
                .read(true)
                .custom_flags(libc::O_NOFOLLOW)
                .open(entry.path())?;
            if file.metadata()?.len() <= 128
                && let Ok(group) = serde_json::from_reader(file.take(129))
            {
                reap(&group)?;
            }
            fs::remove_file(entry.path())?;
        }
        match fs::remove_dir(profile.path()) {
            Err(e) if e.kind() != io::ErrorKind::DirectoryNotEmpty => return Err(e),
            _ => {}
        }
    }
    Ok(())
}

fn valid_id(path: &Path) -> bool {
    path.file_name()
        .and_then(|s| s.to_str())
        .is_some_and(|s| s.len() == 26 && ulid::Ulid::from_string(s).is_ok())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        os::unix::process::CommandExt,
        process::{Command, Stdio},
    };
    #[test]
    fn recovery_checks_the_birth_time_before_signalling_a_group() {
        let mut child = Command::new("/bin/cat")
            .process_group(0)
            .stdin(Stdio::piped())
            .spawn()
            .unwrap();
        let pid = child.id() as i32;
        let root = tempfile::tempdir().unwrap();
        let path = root
            .path()
            .join(ulid::Ulid::new().to_string())
            .join(ulid::Ulid::new().to_string());
        record(&path, pid).unwrap();
        let mut reused = identity(pid).unwrap().unwrap();
        reused.micros ^= 1;
        fs::write(&path, serde_json::to_vec(&reused).unwrap()).unwrap();
        recover(root.path()).unwrap();
        assert!(child.try_wait().unwrap().is_none());
        record(&path, pid).unwrap();
        recover(root.path()).unwrap();
        assert!(!child.wait().unwrap().success());
        assert!(!path.exists());
    }
    #[test]
    fn recovery_across_login_sessions_checks_the_same_leader() {
        use std::io::BufRead;
        let mut command = Command::new("/bin/sh");
        command
            .args(["-c", "/bin/sleep 30 & echo $!; wait"])
            .stdout(Stdio::piped());
        unsafe {
            command.pre_exec(|| {
                if libc::setsid() < 0 {
                    Err(io::Error::last_os_error())
                } else {
                    Ok(())
                }
            });
        }
        let mut child = command.spawn().unwrap();
        let pid = child.id() as i32;
        let mut line = String::new();
        std::io::BufReader::new(child.stdout.take().unwrap())
            .read_line(&mut line)
            .unwrap();
        let descendant: i32 = line.trim().parse().unwrap();
        let group = identity(pid).unwrap().unwrap();
        let result = reap(&group);
        if result.is_err() {
            child.kill().unwrap();
        }
        let status = child.wait().unwrap();
        result.unwrap();
        assert!(!status.success());
        assert!(bsd_info(descendant)
            .unwrap()
            .is_none_or(|info| info.pbi_status == libc::SZOMB));
    }
    #[test]
    fn shutdown_kills_live_helpers_and_closes_helper_admission() {
        let helpers = Helpers {
            directory: PathBuf::new(),
            groups: Mutex::new(Some(Default::default())),
        };
        let mut child = Command::new("/bin/cat")
            .process_group(0)
            .stdin(Stdio::piped())
            .spawn()
            .unwrap();
        let pid = child.id() as i32;
        helpers.register(pid).unwrap();
        helpers.shutdown();
        assert!(!child.wait().unwrap().success());
        assert!(helpers.register(pid).is_err());
        helpers.shutdown();
    }

    #[test]
    fn invalid_records_cannot_target_the_callers_group() {
        assert!(identity(-1).unwrap().is_none());
        assert!(identity(unsafe { libc::getpgrp() }).unwrap().is_none());
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join(ulid::Ulid::new().to_string());
        fs::create_dir(&dir).unwrap();
        let path = dir.join(ulid::Ulid::new().to_string());
        fs::write(&path, b"garbage").unwrap();
        recover(root.path()).unwrap();
        assert!(!path.exists());
    }
}
