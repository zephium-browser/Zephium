use anyhow::{ensure, Result};
use std::path::PathBuf;
/// Validate the caller's private directory before installing native storage.
/// Construct before entering the window loop or on a blocking worker.
pub struct ProfileDirectory {
    pub(crate) path: PathBuf,
    pub(crate) temporary: bool,
    pub(crate) gate: Option<crate::launch::legacy::Gate>,
    pub(crate) legacy_source: Option<PathBuf>,
}

impl ProfileDirectory {
    /// The caller retains the directory until shutdown completes.
    pub fn temporary(dir: &tempfile::TempDir) -> Result<Self> {
        let mut profile = Self::open(dir.path().to_owned())?;
        profile.temporary = true;
        Ok(profile)
    }

    /// The installed browser's private data directory, including its account.
    pub fn open(path: PathBuf) -> Result<Self> {
        ensure!(path.is_absolute(), "profile directory must be absolute");
        let meta = std::fs::symlink_metadata(&path)?;
        ensure!(meta.is_dir(), "profile root must be a directory");
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            // SAFETY: geteuid has no preconditions.
            ensure!(
                meta.uid() == unsafe { libc::geteuid() } && meta.mode() & 0o077 == 0,
                "profile directory must be private"
            );
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            use windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;
            ensure!(
                meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 == 0,
                "profile root cannot be a reparse point"
            );
        }
        Ok(Self {
            path: path.canonicalize()?,
            temporary: false,
            gate: None,
            legacy_source: None,
        })
    }
}
#[cfg(target_os = "macos")]
pub(crate) fn initial_styles() -> Vec<zephium_core::ports::engine::UserStyle> {
    vec![]
}
#[cfg(target_os = "windows")]
pub(crate) fn initial_styles() -> Vec<zephium_core::ports::engine::UserStyle> {
    use zephium_core::{
        ids::ScriptId,
        injection::MatchSet,
        ports::engine::{ScriptOwner, UserStyle},
    };
    const SCROLLBAR_CSS: &str = "::-webkit-scrollbar{width:10px;height:10px;background:transparent}::-webkit-scrollbar-thumb{background:rgba(140,140,150,.45);border-radius:8px;border:2px solid transparent;background-clip:padding-box}::-webkit-scrollbar-thumb:hover{background:rgba(140,140,150,.75);background-clip:padding-box}::-webkit-scrollbar-track{background:transparent}::-webkit-scrollbar-button{display:none}::-webkit-scrollbar-corner{background:transparent}";
    vec![UserStyle {
        id: ScriptId::from(4),
        owner: ScriptOwner::Builtin,
        css: SCROLLBAR_CSS.into(),
        matches: MatchSet::all_urls(),
        all_frames: true,
    }]
}
#[cfg(all(test, unix))]
#[test]
fn rejects_shared_or_redirected_profile_without_changing_permissions() {
    use std::os::unix::fs::{symlink, PermissionsExt};
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path().join("private");
    std::fs::create_dir(&dir).unwrap();
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert!(ProfileDirectory::open(dir.clone()).is_err());
    assert_eq!(
        std::fs::metadata(&dir).unwrap().permissions().mode() & 0o777,
        0o755
    );
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).unwrap();
    let link = temp.path().join("redirect");
    symlink(&dir, &link).unwrap();
    assert!(ProfileDirectory::open(link).is_err());
    assert!(ProfileDirectory::open(dir).is_ok());
}
