use crate::Error;
use std::path::{Path, PathBuf};
use zephium_agents::SessionId;
use zephium_core::work::WorkAreaId;

pub fn session_id(s: &str) -> Result<SessionId, Error> {
    WorkAreaId::parse(s)
        .map(|id| SessionId(u128::from_be_bytes(id.bytes()).into()))
        .ok_or(Error::Invalid)
}

pub fn folder(path: &Path) -> Result<PathBuf, Error> {
    let text = path.to_str().ok_or(Error::Invalid)?;
    if text.len() > 32768
        || !path.is_absolute()
        || text.starts_with("//")
        || text.starts_with(r"\\") && !text.starts_with(r"\\?\")
    {
        return Err(Error::Invalid);
    }
    #[cfg(windows)]
    if !local(path) {
        return Err(Error::Invalid);
    }
    let canonical = path.canonicalize().map_err(|_| Error::Invalid)?;
    if canonical.parent().is_none() || !canonical.is_dir() || !local(&canonical) {
        return Err(Error::Invalid);
    }
    Ok(canonical)
}

/// Whether anything lies in it that could be harmed.
pub fn holds_work(folder: &Path) -> bool {
    std::fs::read_dir(folder).is_ok_and(|entries| {
        let named = entries.flatten().map(|e| e.file_name());
        named.into_iter().any(|n| n != ".DS_Store" && n != ".git")
    })
}

/// A folder nobody edits freely in: a disk, the home folder or one around it,
/// and one with somebody's keys in it. What cannot be read counts as one.
pub fn guarded(folder: &Path) -> bool {
    let Ok(folder) = folder.canonicalize() else {
        return true;
    };
    guarded_from(&folder, std::env::home_dir())
}

fn guarded_from(folder: &Path, home: Option<PathBuf>) -> bool {
    let Some(home) = home.and_then(|h| h.canonicalize().ok()) else {
        return true;
    };
    if home.starts_with(folder) || folder.parent().is_none() || disk(folder) {
        return true;
    }
    // One with a dot in the home folder, or the system's own for programs.
    if let Ok(inside) = folder.strip_prefix(&home)
        && let Some(first) = inside.components().next()
    {
        let first = first.as_os_str().to_string_lossy();
        if first.starts_with('.') || ["Library", "AppData"].contains(&&*first) {
            return true;
        }
    }
    let Ok(entries) = std::fs::read_dir(folder) else {
        return true;
    };
    for (n, entry) in entries.enumerate() {
        let Ok(entry) = entry else { return true };
        let name = entry.file_name().to_string_lossy().to_lowercase();
        let ends = |end: &&str| name.ends_with(end);
        if n >= 20_000
            || [".ssh", ".gnupg", ".aws", ".kube", "keychains"].contains(&&*name)
            || (name.starts_with("id_") && !name.contains('.'))
            || [
                ".pem",
                ".key",
                ".p8",
                ".p12",
                ".pfx",
                ".ppk",
                ".jks",
                ".keystore",
                ".kdbx",
            ]
            .iter()
            .any(ends)
        {
            return true;
        }
    }
    false
}

/// Whether another disk begins here.
#[cfg(unix)]
fn disk(folder: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    let on = |p: &Path| p.metadata().ok().map(|m| m.dev());
    folder.parent().is_none_or(|above| on(above) != on(folder))
}
#[cfg(not(unix))]
fn disk(_: &Path) -> bool {
    false
}

#[cfg(target_os = "macos")]
fn local(path: &Path) -> bool {
    use std::{ffi::CString, os::unix::ffi::OsStrExt};
    let Ok(path) = CString::new(path.as_os_str().as_bytes()) else {
        return false;
    };
    let mut info = std::mem::MaybeUninit::uninit();
    // statfs initializes the structure only on success.
    unsafe {
        libc::statfs(path.as_ptr(), info.as_mut_ptr()) == 0
            && info.assume_init().f_flags & libc::MNT_LOCAL as u32 != 0
    }
}
#[cfg(windows)]
fn local(path: &Path) -> bool {
    use std::path::{Component, Prefix};
    use windows::{core::PCWSTR, Win32::Storage::FileSystem::GetDriveTypeW};
    let Some(Component::Prefix(prefix)) = path.components().next() else {
        return false;
    };
    let (Prefix::Disk(letter) | Prefix::VerbatimDisk(letter)) = prefix.kind() else {
        return false;
    };
    let root = [u16::from(letter), 58, 92, 0];
    matches!(
        unsafe { GetDriveTypeW(PCWSTR(root.as_ptr())) },
        2 | 3 | 5 | 6
    )
}
#[cfg(not(any(windows, target_os = "macos")))]
fn local(_: &Path) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nobody_edits_freely_at_home_or_beside_keys() {
        let root = tempfile::tempdir().unwrap();
        let root = root.path().canonicalize().unwrap();
        let home = root.join("people/ada");
        let make = |path: &str| {
            let folder = home.join(path);
            std::fs::create_dir_all(&folder).unwrap();
            folder
        };
        let project = make("code/list");
        make("code/list/.git");
        std::fs::write(project.join("main.rs"), "").unwrap();
        let guarded = |folder: &Path| guarded_from(folder, Some(home.clone()));
        assert!(!guarded(&project));
        for wide in [&home, &root.join("people"), &root, Path::new("/")] {
            assert!(guarded(wide), "{wide:?}");
        }
        for own in [".ssh", ".config/tool", "Library/Notes", "AppData/Roaming"] {
            assert!(guarded(&make(own)), "{own}");
        }
        for key in ["id_ed25519", "Server.PEM", "sign.p12", "all.kdbx"] {
            let folder = make(&format!("keys/{key}"));
            assert!(!guarded(&folder));
            std::fs::write(folder.join(key), "").unwrap();
            assert!(guarded(&folder), "{key}");
        }
        assert!(guarded(&home.join("gone")));
        assert!(guarded_from(&project, None));
    }
}
