//! The files behind desk pictures: `<root>/<profile>/<desk>/<name>.<ext>`.
//! Every path is built from validated identities, every directory on the way
//! must be a real directory, and nothing here decides what may be removed:
//! callers prove that from SQL rows first.
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use zephium_core::ids::ProfileId;
use zephium_core::work::desk::{DeskPictureMime, DeskPictureName, MAX_DESK_PICTURE_BYTES};
use zephium_core::work::WorkEnvironmentId;

/// Directory entries a scan looks at per store turn.
pub(crate) const PICTURE_SCAN_PER_TURN: usize = 256;
const ERASING_PREFIX: &str = ".erasing-";

#[derive(Clone)]
pub(crate) struct DeskPictureStore {
    root: PathBuf,
    state: Arc<Mutex<std::collections::HashMap<ProfileId, ProfileState>>>,
}

#[derive(Default)]
pub(crate) struct ProfileState {
    pub(crate) resumed: bool,
    pub(crate) sweep_due: bool,
    /// A foreground open is being applied; the age sweep waits for it.
    pub(crate) sweep_held: bool,
    pub(crate) journal_due: bool,
    /// The last erasure journal entry a turn finished, for a fair next turn.
    pub(crate) journal_cursor: Option<Vec<u8>>,
    pub(crate) scan: Scan,
}

#[derive(Default)]
pub(crate) struct Scan {
    top: Option<std::fs::ReadDir>,
    inner: Option<(WorkEnvironmentId, std::fs::ReadDir)>,
    complete: bool,
    retry: bool,
}

/// One thing a scan turn found, for the caller to judge against its rows.
pub(crate) enum Found {
    /// A desk directory, or what is left of one being erased.
    Desk(WorkEnvironmentId),
    File {
        desk: WorkEnvironmentId,
        name: DeskPictureName,
        mime: DeskPictureMime,
        version: u32,
        path: PathBuf,
    },
    Temporary(PathBuf),
}

fn denied() -> std::io::Error {
    std::io::Error::from(std::io::ErrorKind::InvalidInput)
}

/// Ok(false) when absent; an error for anything but a real directory.
pub(crate) fn real_directory(path: &Path) -> std::io::Result<bool> {
    match std::fs::symlink_metadata(path) {
        Ok(meta) if meta.file_type().is_dir() => Ok(true),
        Ok(_) => Err(denied()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}

pub(crate) fn create_directory(path: &Path) -> std::io::Result<()> {
    if !real_directory(path)? {
        match std::fs::create_dir(path) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
        if !real_directory(path)? {
            return Err(denied());
        }
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

fn sync_directory(path: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    std::fs::File::open(path)?.sync_all()?;
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
}

fn publish(temporary: &Path, path: &Path) -> std::io::Result<()> {
    #[cfg(target_os = "windows")]
    return crate::windows_file_identity::publish_file(temporary, path);
    #[cfg(not(target_os = "windows"))]
    std::fs::rename(temporary, path)
}

/// `<name>.<ext>` at version 0, `<name>.<version>.<ext>` after it.
pub(crate) fn file_name(name: &DeskPictureName, mime: DeskPictureMime, version: u32) -> String {
    match version {
        0 => format!("{}.{}", name.as_str(), mime.extension()),
        _ => format!("{}.{version}.{}", name.as_str(), mime.extension()),
    }
}

fn parse_file(file: &str) -> Option<(DeskPictureName, DeskPictureMime, u32)> {
    let (stem, rest) = file.split_once('.')?;
    let (version, extension) = match rest.split_once('.') {
        None => (0, rest),
        Some((digits, extension)) => {
            let version: u32 = digits.parse().ok()?;
            (version > 0 && version.to_string() == digits).then_some((version, extension))?
        }
    };
    let mime = match extension {
        "jpg" => DeskPictureMime::Jpeg,
        "png" => DeskPictureMime::Png,
        _ => return None,
    };
    Some((DeskPictureName::parse(stem)?, mime, version))
}

fn is_temporary(file: &str) -> bool {
    let Some(rest) = file.strip_prefix('.') else {
        return false;
    };
    let mut parts = rest.split('.');
    let (Some(stem), Some(process), Some(counter), Some("tmp"), None) = (
        parts.next(),
        parts.next(),
        parts.next(),
        parts.next(),
        parts.next(),
    ) else {
        return false;
    };
    DeskPictureName::parse(stem).is_some()
        && !process.is_empty()
        && process.bytes().all(|b| b.is_ascii_digit())
        && !counter.is_empty()
        && counter.bytes().all(|b| b.is_ascii_digit())
}

impl DeskPictureStore {
    pub(crate) fn new(root: PathBuf) -> Self {
        Self {
            root,
            state: Default::default(),
        }
    }

    pub(crate) fn with_state<T>(
        &self,
        profile: ProfileId,
        work: impl FnOnce(&mut ProfileState) -> T,
    ) -> T {
        let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        work(state.entry(profile).or_default())
    }

    pub(crate) fn forget_profile(&self, profile: ProfileId) {
        self.state
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .remove(&profile);
    }

    fn profile_dir(&self, profile: ProfileId) -> PathBuf {
        self.root.join(profile.to_string())
    }

    /// The desk directory if it and every parent up to the root is real.
    fn existing_desk_dir(
        &self,
        profile: ProfileId,
        desk: WorkEnvironmentId,
    ) -> std::io::Result<Option<PathBuf>> {
        let profile_dir = self.profile_dir(profile);
        let dir = profile_dir.join(desk.to_string());
        if !real_directory(&self.root)? || !real_directory(&profile_dir)? || !real_directory(&dir)?
        {
            return Ok(None);
        }
        Ok(Some(dir))
    }

    pub(crate) fn write(
        &self,
        profile: ProfileId,
        desk: WorkEnvironmentId,
        name: &DeskPictureName,
        mime: DeskPictureMime,
        version: u32,
        bytes: &[u8],
    ) -> std::io::Result<()> {
        if bytes.is_empty() || bytes.len() > MAX_DESK_PICTURE_BYTES {
            return Err(denied());
        }
        let profile_dir = self.profile_dir(profile);
        let dir = profile_dir.join(desk.to_string());
        for path in [&self.root, &profile_dir, &dir] {
            create_directory(path)?;
        }
        let path = dir.join(file_name(name, mime, version));
        if let Ok(meta) = std::fs::symlink_metadata(&path) {
            if !meta.file_type().is_file() {
                return Err(denied());
            }
        }
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut reserved = None;
        for _ in 0..16 {
            let temporary = dir.join(format!(
                ".{}.{}.{}.tmp",
                name.as_str(),
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            match options.open(&temporary) {
                Ok(file) => {
                    reserved = Some((temporary, file));
                    break;
                }
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(error) => return Err(error),
            }
        }
        let (temporary, mut file) =
            reserved.ok_or_else(|| std::io::Error::from(std::io::ErrorKind::AlreadyExists))?;
        let result = (|| {
            file.write_all(bytes)?;
            file.sync_all()?;
            drop(file);
            publish(&temporary, &path)
        })();
        if let Err(error) = result {
            let _ = std::fs::remove_file(&temporary);
            return Err(error);
        }
        sync_directory(&dir)?;
        sync_directory(&profile_dir)?;
        sync_directory(&self.root)
    }

    pub(crate) fn read(
        &self,
        profile: ProfileId,
        desk: WorkEnvironmentId,
        name: &DeskPictureName,
        mime: DeskPictureMime,
        version: u32,
        expected: usize,
    ) -> Option<Vec<u8>> {
        let path = self
            .existing_desk_dir(profile, desk)
            .ok()??
            .join(file_name(name, mime, version));
        let meta = std::fs::symlink_metadata(&path).ok()?;
        if !meta.file_type().is_file() || meta.len() != expected as u64 {
            return None;
        }
        let mut bytes = Vec::with_capacity(expected.min(MAX_DESK_PICTURE_BYTES));
        std::fs::File::open(path)
            .ok()?
            .take(MAX_DESK_PICTURE_BYTES as u64 + 1)
            .read_to_end(&mut bytes)
            .ok()?;
        (bytes.len() == expected).then_some(bytes)
    }

    /// Unlinks one picture file; a link is unlinked itself, never followed.
    pub(crate) fn remove(
        &self,
        profile: ProfileId,
        desk: WorkEnvironmentId,
        name: &DeskPictureName,
        mime: DeskPictureMime,
        version: u32,
    ) -> std::io::Result<()> {
        let Some(dir) = self.existing_desk_dir(profile, desk)? else {
            return Ok(());
        };
        remove_entry(&dir.join(file_name(name, mime, version)))
    }

    /// Removes one desk's directory: renamed aside first, so a partial removal
    /// is never mistaken for a live desk. A linked desk directory, or any
    /// linked parent, fails closed with nothing removed.
    pub(crate) fn erase_desk(
        &self,
        profile: ProfileId,
        desk: WorkEnvironmentId,
    ) -> std::io::Result<()> {
        let profile_dir = self.profile_dir(profile);
        if !real_directory(&self.root)? || !real_directory(&profile_dir)? {
            return Ok(());
        }
        let live = profile_dir.join(desk.to_string());
        let erasing = profile_dir.join(format!("{ERASING_PREFIX}{desk}"));
        if real_directory(&live)? {
            if real_directory(&erasing)? {
                std::fs::remove_dir_all(&erasing)?;
            }
            std::fs::rename(&live, &erasing)?;
        }
        if real_directory(&erasing)? {
            std::fs::remove_dir_all(&erasing)?;
        }
        sync_directory(&profile_dir)
    }

    /// One bounded turn over this profile's directories. `judge` returns
    /// whether a found item may be removed; it must check SQL rows.
    pub(crate) fn scan_turn(
        &self,
        profile: ProfileId,
        mut judge: impl FnMut(&Found) -> std::io::Result<bool>,
    ) -> std::io::Result<()> {
        let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        let scan = &mut state.entry(profile).or_default().scan;
        if scan.complete {
            return Ok(());
        }
        let profile_dir = self.profile_dir(profile);
        if scan.top.is_none() {
            if !real_directory(&self.root)? || !real_directory(&profile_dir)? {
                scan.complete = true;
                return Ok(());
            }
            scan.top = Some(std::fs::read_dir(&profile_dir)?);
        }
        let mut budget = PICTURE_SCAN_PER_TURN;
        while budget > 0 {
            budget -= 1;
            if let Some((desk, entries)) = scan.inner.as_mut() {
                let desk = *desk;
                let Some(entry) = entries.next() else {
                    scan.inner = None;
                    continue;
                };
                let entry = entry?;
                if !entry.file_type()?.is_file() {
                    continue;
                }
                let file = entry.file_name();
                let Some(file) = file.to_str() else { continue };
                let found = if let Some((name, mime, version)) = parse_file(file) {
                    Found::File {
                        desk,
                        name,
                        mime,
                        version,
                        path: entry.path(),
                    }
                } else if is_temporary(file) {
                    Found::Temporary(entry.path())
                } else {
                    continue;
                };
                if judge(&found)? {
                    let path = match &found {
                        Found::File { path, .. } | Found::Temporary(path) => path,
                        Found::Desk(_) => continue,
                    };
                    if remove_entry(path).is_err() {
                        scan.retry = true;
                    }
                }
                continue;
            }
            let Some(entry) = scan.top.as_mut().and_then(Iterator::next) else {
                scan.top = None;
                scan.complete = !scan.retry;
                scan.retry = false;
                break;
            };
            let entry = entry?;
            if !entry.file_type()?.is_dir() {
                continue;
            }
            let file = entry.file_name();
            let Some(file) = file.to_str() else { continue };
            let Some(desk) =
                WorkEnvironmentId::parse(file.strip_prefix(ERASING_PREFIX).unwrap_or(file))
            else {
                continue;
            };
            let found = Found::Desk(desk);
            if judge(&found)? {
                if self.erase_desk(profile, desk).is_err() {
                    scan.retry = true;
                }
            } else if !file.starts_with(ERASING_PREFIX) {
                scan.inner = Some((desk, std::fs::read_dir(entry.path())?));
            }
        }
        Ok(())
    }

    pub(crate) fn restart_scan(&self, profile: ProfileId) {
        self.with_state(profile, |state| state.scan = Scan::default());
    }
}

pub(crate) fn remove_entry(path: &Path) -> std::io::Result<()> {
    match std::fs::symlink_metadata(path) {
        Ok(meta) if meta.file_type().is_dir() => Err(denied()),
        Ok(_) => match std::fs::remove_file(path) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(error),
        },
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_temporaries_and_unknown_files_are_told_apart() {
        let name = "0123456789abcdef0123456789abcdef";
        assert_eq!(parse_file(&format!("{name}.png")).map(|f| f.2), Some(0));
        assert!(parse_file(&format!("{name}.jpg")).is_some());
        assert_eq!(parse_file(&format!("{name}.7.png")).map(|f| f.2), Some(7));
        for refused in [
            format!("{name}.gif"),
            format!("{name}.png.bak"),
            format!("{name}.0.png"),
            format!("{name}.07.png"),
            format!("{name}.-1.png"),
            format!("{name}.4294967296.png"),
            format!("{name}.1.2.png"),
            format!("{}.png", name.to_uppercase()),
            "notes.png".into(),
        ] {
            assert!(parse_file(&refused).is_none(), "{refused}");
        }
        assert!(is_temporary(&format!(".{name}.12.3.tmp")));
        assert!(!is_temporary(&format!(".{name}.12.tmp")));
        assert!(!is_temporary(&format!("{name}.12.3.tmp")));
        assert!(!is_temporary(".erasing-01ARZ3NDEKTSV4RRFFQ69G5FAV"));
    }

    #[cfg(unix)]
    #[test]
    fn a_linked_profile_or_desk_directory_is_never_written_through_or_erased() {
        let temp = tempfile::tempdir().unwrap();
        let store = DeskPictureStore::new(temp.path().join("desk-pictures"));
        let profile = ProfileId::from(5);
        let desk = WorkEnvironmentId::from(6);
        let outside = temp.path().join("outside");
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(outside.join("kept"), b"kept").unwrap();
        let profile_dir = store.root.join(profile.to_string());
        std::fs::create_dir_all(&profile_dir).unwrap();
        std::os::unix::fs::symlink(&outside, profile_dir.join(desk.to_string())).unwrap();
        let name = DeskPictureName::parse("0123456789abcdef0123456789abcdef").unwrap();
        assert!(store
            .write(profile, desk, &name, DeskPictureMime::Png, 0, b"png")
            .is_err());
        assert!(store.erase_desk(profile, desk).is_err());
        assert!(store
            .read(profile, desk, &name, DeskPictureMime::Png, 0, 3)
            .is_none());
        assert_eq!(std::fs::read(outside.join("kept")).unwrap(), b"kept");
        assert_eq!(std::fs::read_dir(&outside).unwrap().count(), 1);
        let other = ProfileId::from(7);
        std::os::unix::fs::symlink(&outside, store.root.join(other.to_string())).unwrap();
        assert!(store
            .write(other, desk, &name, DeskPictureMime::Png, 0, b"png")
            .is_err());
        assert!(store.erase_desk(other, desk).is_err());
        assert_eq!(std::fs::read_dir(&outside).unwrap().count(), 1);
    }
}
