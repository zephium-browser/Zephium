use std::fs::{File, OpenOptions, TryLockError};
use std::io;
use std::path::Path;

#[derive(Debug)]
pub enum StoreOpenError {
    AlreadyOpen,
    Lock(io::Error),
    Database(rusqlite::Error),
}

impl std::fmt::Display for StoreOpenError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::AlreadyOpen => f.write_str("the store is already open"),
            Self::Lock(_) => f.write_str("the store lock could not be acquired"),
            Self::Database(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for StoreOpenError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::AlreadyOpen => None,
            Self::Lock(error) => Some(error),
            Self::Database(error) => Some(error),
        }
    }
}

impl From<rusqlite::Error> for StoreOpenError {
    fn from(error: rusqlite::Error) -> Self {
        Self::Database(error)
    }
}

pub(super) fn acquire(root: &Path) -> Result<File, StoreOpenError> {
    acquire_file(&root.join(".store-lock"))
}

pub(super) fn acquire_file(path: &Path) -> Result<File, StoreOpenError> {
    let invalid = || {
        StoreOpenError::Lock(io::Error::new(
            io::ErrorKind::InvalidData,
            "store lock is not a regular file",
        ))
    };
    let mut options = OpenOptions::new();
    options.read(true).write(true);
    platform::prepare_options(&mut options);
    let file = match options.clone().create_new(true).open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
            if !path
                .symlink_metadata()
                .map_err(StoreOpenError::Lock)?
                .is_file()
            {
                return Err(invalid());
            }
            options.open(path).map_err(StoreOpenError::Lock)?
        }
        Err(error) => return Err(StoreOpenError::Lock(error)),
    };
    if !platform::matches_path(&file, path).map_err(StoreOpenError::Lock)? {
        return Err(invalid());
    }
    match file.try_lock() {
        Ok(()) if platform::matches_path(&file, path).map_err(StoreOpenError::Lock)? => Ok(file),
        Ok(()) => Err(invalid()),
        Err(TryLockError::WouldBlock) => Err(StoreOpenError::AlreadyOpen),
        Err(TryLockError::Error(error)) => Err(StoreOpenError::Lock(error)),
    }
}

mod platform {
    use super::*;

    pub(super) fn prepare_options(options: &mut OpenOptions) {
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            use windows::Win32::Storage::FileSystem::{
                FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ, FILE_SHARE_WRITE,
            };
            options
                .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0)
                .share_mode((FILE_SHARE_READ | FILE_SHARE_WRITE).0);
        }
    }

    pub(super) fn matches_path(file: &File, path: &Path) -> io::Result<bool> {
        let opened = file.metadata()?;
        let named = path.symlink_metadata()?;
        if !opened.is_file() || !named.is_file() {
            return Ok(false);
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            Ok(opened.nlink() == 1 && opened.ino() == named.ino() && opened.dev() == named.dev())
        }
        #[cfg(windows)]
        {
            Ok(crate::windows_file_identity::verified_file_identity(path).is_some())
        }
        #[cfg(not(any(unix, windows)))]
        Ok(true)
    }
}

pub fn lock_import_destination(root: &Path) -> Result<File, StoreOpenError> {
    acquire_file(&root.join(".carry-lock"))
}

/// Released builds use the single-instance endpoint. Honor an additional
/// writer lock when present, without creating anything in the source.
pub fn lock_legacy_store(root: &Path) -> Result<Option<File>, StoreOpenError> {
    let path = root.join(".store-lock");
    let mut options = OpenOptions::new();
    options.read(true);
    platform::prepare_options(&mut options);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW);
    }
    let lock = match options.open(&path) {
        Ok(lock) => lock,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(StoreOpenError::Lock(e)),
    };
    match lock.try_lock_shared() {
        Ok(()) if platform::matches_path(&lock, &path).map_err(StoreOpenError::Lock)? => {
            Ok(Some(lock))
        }
        Err(TryLockError::Error(e)) => Err(StoreOpenError::Lock(e)),
        Err(TryLockError::WouldBlock) => Err(StoreOpenError::AlreadyOpen),
        Ok(()) => Err(StoreOpenError::Lock(io::ErrorKind::InvalidData.into())),
    }
}

/// Bind a confirmed import to the same filesystem object on later launches.
pub fn legacy_directory_id(path: &Path) -> Option<String> {
    #[cfg(windows)]
    {
        serde_json::to_string(&crate::windows_file_identity::verified_identity(
            path, true,
        )?)
        .ok()
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let m = path.symlink_metadata().ok()?;
        m.is_dir().then(|| format!("{}:{}", m.dev(), m.ino()))
    }
}
