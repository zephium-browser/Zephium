use std::{
    ffi::{CStr, CString, OsStr, OsString},
    fs,
    io::{self, Read},
    os::{
        fd::OwnedFd,
        unix::{ffi::OsStrExt, fs::symlink, net::UnixStream},
    },
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

use super::{CliPathStatus, CliShellSetup, Operation};

const PATH_LIMIT: usize = 64 * 1024;
const SHELL_TIMEOUT: Duration = Duration::from_secs(2);

pub(super) fn apply(
    operation: Operation,
    source: &Path,
    name: &str,
    home: &Path,
) -> io::Result<CliPathStatus> {
    let dirs = [
        PathBuf::from("/opt/homebrew/bin"),
        PathBuf::from("/usr/local/bin"),
        home.join(".local/bin"),
        home.join("bin"),
    ];
    let shell = login_shell().ok();
    let path = shell
        .as_deref()
        .and_then(|shell| read_path(shell, SHELL_TIMEOUT).ok())
        .map(|path| std::env::split_paths(&path).collect::<Vec<_>>())
        .unwrap_or_default();
    let mut status = apply_to(operation, source, name, &dirs, &path)?;
    if let Some(setup) = &mut status.shell_setup {
        setup.shell = shell
            .as_deref()
            .and_then(|shell| Path::new(shell).file_name())
            .and_then(OsStr::to_str)
            .filter(|shell| matches!(*shell, "bash" | "zsh" | "fish"))
            .map(str::to_owned);
    }
    Ok(status)
}

fn apply_to(
    operation: Operation,
    source: &Path,
    name: &str,
    dirs: &[PathBuf; 4],
    path: &[PathBuf],
) -> io::Result<CliPathStatus> {
    let fallback = &dirs[2];
    match operation {
        Operation::Status => {}
        Operation::Install => {
            if !source.is_file() {
                return Err(io::ErrorKind::NotFound.into());
            }
            let dir = dirs
                .iter()
                .find(|dir| path.contains(dir) && writable(dir))
                .unwrap_or(fallback);
            let link = dir.join(name);
            if !owned(&link, source) {
                if dir == fallback {
                    fs::create_dir_all(dir)?;
                }
                symlink(source, link)?;
            }
        }
        Operation::Remove => {
            for dir in dirs {
                let link = dir.join(name);
                if owned(&link, source) {
                    match fs::remove_file(link) {
                        Ok(()) => {}
                        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                        Err(error) => return Err(error),
                    }
                }
            }
        }
    }

    let first_on_path = path
        .iter()
        .filter(|dir| dir.is_absolute())
        .map(|dir| dir.join(name))
        .find(|command| executable(command));
    let on_path = first_on_path
        .as_deref()
        .is_some_and(|link| owned(link, source));
    let link = first_on_path.filter(|_| on_path).or_else(|| {
        dirs.iter()
            .map(|dir| dir.join(name))
            .find(|link| owned(link, source))
    });
    let shell_setup =
        (!on_path && link.as_deref() == Some(fallback.join(name).as_path())).then(|| {
            CliShellSetup {
                shell: None,
                bash: r#"export PATH="$HOME/.local/bin:$PATH""#.into(),
                zsh: r#"export PATH="$HOME/.local/bin:$PATH""#.into(),
                fish: "fish_add_path $HOME/.local/bin".into(),
            }
        });

    Ok(CliPathStatus {
        installed: link.is_some(),
        on_path,
        version: None,
        path: link.map(|path| path.to_string_lossy().into_owned()),
        shell_setup,
    })
}

fn owned(link: &Path, source: &Path) -> bool {
    fs::read_link(link).is_ok_and(|destination| destination == source)
}

fn writable(dir: &Path) -> bool {
    dir.is_dir() && access(dir, libc::W_OK | libc::X_OK)
}

fn executable(path: &Path) -> bool {
    path.is_file() && access(path, libc::X_OK)
}

fn access(path: &Path, mode: libc::c_int) -> bool {
    CString::new(path.as_os_str().as_bytes())
        .is_ok_and(|path| unsafe { libc::access(path.as_ptr(), mode) == 0 })
}

fn login_shell() -> io::Result<OsString> {
    let mut entry = std::mem::MaybeUninit::<libc::passwd>::uninit();
    let mut result = std::ptr::null_mut();
    let mut buffer = [0u8; 16 * 1024];
    let status = unsafe {
        libc::getpwuid_r(
            libc::geteuid(),
            entry.as_mut_ptr(),
            buffer.as_mut_ptr().cast(),
            buffer.len(),
            &mut result,
        )
    };
    if status != 0 || result.is_null() {
        return Err(io::ErrorKind::NotFound.into());
    }
    let entry = unsafe { entry.assume_init() };
    if entry.pw_shell.is_null() {
        return Err(io::ErrorKind::NotFound.into());
    }
    let shell = OsStr::from_bytes(unsafe { CStr::from_ptr(entry.pw_shell) }.to_bytes());
    if !Path::new(shell).is_absolute() {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(shell.to_owned())
}

fn read_path(shell: &OsStr, timeout: Duration) -> io::Result<OsString> {
    let (reader, writer) = UnixStream::pair()?;
    let mut child = Command::new(shell)
        .args(["-lc", r#"printf %s "$PATH""#])
        .stdin(Stdio::null())
        .stdout(Stdio::from(OwnedFd::from(writer)))
        .stderr(Stdio::null())
        .spawn()?;
    let deadline = Instant::now() + timeout;
    let result = collect_path(reader, deadline).and_then(|path| loop {
        if let Some(status) = child.try_wait()? {
            break if status.success() {
                Ok(path)
            } else {
                Err(io::ErrorKind::InvalidData.into())
            };
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            break Err(io::ErrorKind::TimedOut.into());
        }
        std::thread::sleep(remaining.min(Duration::from_millis(5)));
    });
    if result.is_err() {
        let _ = child.kill();
        let _ = child.wait();
    }
    result
}

fn collect_path(mut reader: UnixStream, deadline: Instant) -> io::Result<OsString> {
    let mut bytes = Vec::new();
    let mut chunk = [0; 4096];
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err(io::ErrorKind::TimedOut.into());
        }
        reader.set_read_timeout(Some(remaining))?;
        let length = reader.read(&mut chunk)?;
        if length == 0 {
            return Ok(OsStr::from_bytes(&bytes).to_owned());
        }
        if bytes.len() + length > PATH_LIMIT || chunk[..length].contains(&0) {
            return Err(io::ErrorKind::InvalidData.into());
        }
        bytes.extend_from_slice(&chunk[..length]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn chooses_first_writable_path_entry_then_removes_only_owned_links() {
        let root = tempfile::tempdir().unwrap();
        let source = root.path().join("zephium-cli");
        fs::write(&source, b"cli").unwrap();
        fs::set_permissions(&source, fs::Permissions::from_mode(0o700)).unwrap();
        let dirs = ["one", "two", ".local/bin", "bin"].map(|name| root.path().join(name));
        fs::create_dir(&dirs[0]).unwrap();
        fs::create_dir(&dirs[1]).unwrap();
        let path = [dirs[1].clone(), dirs[0].clone()];

        let status = apply_to(Operation::Install, &source, "zephium", &dirs, &path).unwrap();
        assert!(status.installed && status.on_path);
        assert_eq!(fs::read_link(dirs[0].join("zephium")).unwrap(), source);
        apply_to(Operation::Install, &source, "zephium", &dirs, &path).unwrap();

        fs::write(dirs[1].join("zephium"), b"someone else's command").unwrap();
        let status = apply_to(Operation::Remove, &source, "zephium", &dirs, &path).unwrap();
        assert!(!status.installed);
        assert!(dirs[1].join("zephium").is_file());
    }

    #[test]
    fn fallback_is_copyable_and_foreign_command_is_a_conflict() {
        let root = tempfile::tempdir().unwrap();
        let source = root.path().join("zephium-cli");
        fs::write(&source, b"cli").unwrap();
        let dirs = ["one", "two", ".local/bin", "bin"].map(|name| root.path().join(name));

        let status = apply_to(Operation::Install, &source, "zephium-dev", &dirs, &[]).unwrap();
        assert!(status.installed && !status.on_path);
        assert!(status.shell_setup.unwrap().fish.contains("fish_add_path"));

        fs::remove_file(dirs[2].join("zephium-dev")).unwrap();
        symlink("/some/other/command", dirs[2].join("zephium-dev")).unwrap();
        let error = apply_to(Operation::Install, &source, "zephium-dev", &dirs, &[])
            .err()
            .unwrap();
        assert_eq!(error.kind(), io::ErrorKind::AlreadyExists);
    }

    #[test]
    fn refuses_invalid_shell_output_and_honors_deadline() {
        let (reader, mut writer) = UnixStream::pair().unwrap();
        writer.write_all(b"/bin\0/usr/bin").unwrap();
        let error = collect_path(reader, Instant::now() + Duration::from_secs(1)).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);

        let (reader, _writer) = UnixStream::pair().unwrap();
        let error = collect_path(reader, Instant::now() - Duration::from_millis(1)).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::TimedOut);
    }
}
