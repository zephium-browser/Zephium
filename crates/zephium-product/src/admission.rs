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
