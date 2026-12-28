//! A window may outlive a change of name anywhere in its scratch path.
//! Only the directory made here may be removed at close.
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use zephium_core::ids::ProfileId;

pub struct PrivateScratch {
    path: PathBuf,
    #[cfg(windows)]
    pins: Vec<File>,
    #[cfg(target_os = "macos")]
    original: File,
}

impl PrivateScratch {
    pub fn create(root: &Path) -> io::Result<Self> {
        let path = root.join(format!("zephium-two-{}", ProfileId::generate()));
        #[cfg(windows)]
        {
            let _parents = zephium_core::webview2::pin_runtime_directory(root)?;
            fs::create_dir(&path)?;
            let pins = zephium_core::webview2::pin_runtime_directory(&path)?;
            Ok(Self { path, pins })
        }
        #[cfg(target_os = "macos")]
        {
            use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
            fs::DirBuilder::new().mode(0o700).create(&path)?;
            let original = fs::OpenOptions::new()
                .read(true)
                .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW_ANY)
                .open(&path)?;
            Ok(Self { path, original })
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    #[cfg(target_os = "macos")]
    pub fn close(self) -> io::Result<()> {
        use std::os::unix::fs::MetadataExt;
        let old = self.original.metadata()?;
        let now = fs::symlink_metadata(&self.path)?;
        if (old.dev(), old.ino()) != (now.dev(), now.ino()) {
            return Err(io::Error::other("private directory replaced"));
        }
        crate::host::remove_child(&self.path)
    }

    #[cfg(windows)]
    pub fn close(mut self) -> io::Result<()> {
        for (index, entry) in fs::read_dir(&self.path)?.enumerate() {
            if index >= 250_000 {
                return Err(io::Error::other("too many private entries"));
            }
            let path = entry?.path();
            let meta = fs::symlink_metadata(&path)?;
            if meta.is_dir() {
                if !crate::erasure::metadata_is_direct_directory(&meta) {
                    return Err(io::Error::other("redirected private directory"));
                }
                fs::remove_dir_all(path)?;
            } else {
                fs::remove_file(path)?;
            }
        }
        self.pins.pop();
        fs::remove_dir(&self.path)?;
        match fs::symlink_metadata(&self.path) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            _ => Err(io::Error::other("private directory remains")),
        }
    }
}

#[test]
fn private_scratch_closes_only_its_original_directory() {
    let root = tempfile::tempdir().unwrap();
    let base = root.path().canonicalize().unwrap();
    let first = PrivateScratch::create(&base).unwrap();
    let other = PrivateScratch::create(&base).unwrap();
    let name = first.path().to_owned();
    fs::write(name.join("data"), b"x").unwrap();
    let moved = fs::rename(&name, base.join("moved"));
    #[cfg(windows)]
    {
        assert!(moved.is_err());
        first.close().unwrap();
        assert!(!name.exists());
    }
    #[cfg(target_os = "macos")]
    {
        moved.unwrap();
        fs::create_dir(&name).unwrap();
        fs::write(name.join("keep"), b"keep").unwrap();
        assert!(first.close().is_err());
        assert!(name.join("keep").exists());
    }
    let remaining = other.path().to_owned();
    other.close().unwrap();
    assert!(!remaining.exists());
}
