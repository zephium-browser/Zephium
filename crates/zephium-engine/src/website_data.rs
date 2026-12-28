//! An imported profile keeps its original native store. The registry publishes
//! this binding once, under the same gate as opening a named profile.
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};
use zephium_core::ids::ProfileId;

pub struct WebsiteData {
    pub root: PathBuf,
    pub shared: Arc<OnceLock<SharedStores>>,
}

impl From<PathBuf> for WebsiteData {
    fn from(root: PathBuf) -> Self {
        Self {
            root,
            shared: Default::default(),
        }
    }
}

pub struct SharedStores {
    // Must outlive every controller, including native erasure and Work.
    _lock: Option<std::fs::File>,
    profiles: Vec<ProfileId>,
    #[cfg(any(windows, test))]
    root: PathBuf,
}

impl SharedStores {
    /// Only after confirmation or a committed import. The source must have
    /// been resolved and locked by the profile owner on a blocking worker.
    pub fn open(
        source: Option<&std::path::Path>,
        profiles: Vec<ProfileId>,
        lock: Option<std::fs::File>,
    ) -> std::io::Result<Self> {
        if profiles.len() > zephium_core::session::MAX_SESSION_PROFILES
            || profiles
                .iter()
                .enumerate()
                .any(|(i, id)| profiles[..i].contains(id))
        {
            return Err(std::io::ErrorKind::InvalidData.into());
        }
        #[cfg(not(any(windows, test)))]
        let _ = source;
        #[cfg(any(windows, test))]
        let root = {
            let root = folders(source.ok_or(std::io::ErrorKind::NotFound)?, true)?;
            for &id in &profiles {
                verify(&root, id, true)?;
            }
            root
        };
        Ok(Self {
            _lock: lock,
            profiles,
            #[cfg(any(windows, test))]
            root,
        })
    }

    /// A vanished Windows folder is never re-created on restart. A damaged
    /// profile must not detach the other profiles from their working stores.
    #[cfg(any(windows, test))]
    pub fn restore(
        source: Option<&std::path::Path>,
        ids: &[ProfileId],
        lock: Option<std::fs::File>,
    ) -> Option<Self> {
        if ids.len() > zephium_core::session::MAX_SESSION_PROFILES {
            return None;
        }
        let root = folders(source?, false).ok()?;
        let profiles: Vec<_> = ids
            .iter()
            .copied()
            .filter(|id| verify(&root, *id, false).is_ok())
            .collect();
        (!profiles.is_empty()).then_some(Self {
            _lock: lock,
            profiles,
            root,
        })
    }

    pub fn profiles(&self) -> &[ProfileId] {
        &self.profiles
    }

    #[cfg(any(windows, test))]
    pub(crate) fn root(&self, profile: ProfileId) -> Option<&PathBuf> {
        self.profiles.contains(&profile).then_some(&self.root)
    }
}

#[cfg(any(windows, test))]
fn folders(source: &std::path::Path, create: bool) -> std::io::Result<PathBuf> {
    use zephium_core::webview2::canonical_user_data_directory;
    let mut parent = canonical_user_data_directory(source)?;
    for name in ["web-content", "profiles"] {
        let child = parent.join(name);
        if create
            && let Err(e) = std::fs::create_dir(&child)
            && e.kind() != std::io::ErrorKind::AlreadyExists
        {
            return Err(e);
        }
        let canonical = canonical_user_data_directory(&child)?;
        if canonical.parent() != Some(&parent) {
            return Err(std::io::ErrorKind::InvalidData.into());
        }
        parent = crate::erasure::canonical_owned_root(&canonical)?;
    }
    Ok(parent)
}

#[cfg(any(windows, test))]
fn verify(parent: &std::path::Path, id: ProfileId, new: bool) -> std::io::Result<()> {
    use zephium_core::webview2::canonical_user_data_directory;
    for key in [id, crate::work_website_data::native_profile(id)] {
        let child = crate::erasure::profile_path(parent, key);
        match std::fs::symlink_metadata(&child) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound && (new || key != id) => continue,
            result => {
                result?;
            }
        }
        if canonical_user_data_directory(&child)?.parent() != Some(parent) {
            return Err(std::io::ErrorKind::InvalidData.into());
        }
    }
    Ok(())
}

#[test]
fn shared_data_uses_only_the_approved_profile_and_its_work_store() {
    use crate::erasure::{prepare_profile_directory, profile_path};
    use std::fs;
    let temp = tempfile::tempdir().unwrap();
    let source = temp.path().canonicalize().unwrap();
    let profiles = source.join("web-content/profiles");
    let id = ProfileId::generate();
    let work = crate::work_website_data::native_profile(id);
    let other = ProfileId::generate();
    let open = || SharedStores::open(Some(&source), vec![id], None);
    for key in [id, work] {
        let path = profile_path(&profiles, key);
        fs::create_dir_all(&path).unwrap();
        fs::write(path.join("session"), key.bytes()).unwrap();
    }
    // A non-directory must refuse admission if and only if it is in scope.
    fs::write(profile_path(&profiles, other), b"unrelated").unwrap();
    let restored = SharedStores::restore(Some(&source), &[id, other], None).unwrap();
    assert_eq!(restored.profiles(), [id]);
    let stores = open().unwrap();
    assert!(stores.root(other).is_none());
    let root = stores.root(id).unwrap();
    for key in [id, work] {
        let path = prepare_profile_directory(root, key).unwrap();
        assert_eq!(fs::read(path.join("session")).unwrap(), key.bytes());
    }
    let path = profile_path(&profiles, work);
    fs::rename(&path, profiles.join("elsewhere")).unwrap();
    fs::write(&path, b"wrong type").unwrap();
    assert!(open().is_err());
    #[cfg(unix)]
    {
        fs::remove_file(&path).unwrap();
        std::os::unix::fs::symlink(profiles.join("elsewhere"), &path).unwrap();
        assert!(open().is_err());
    }
    fs::rename(source.join("web-content"), source.join("moved")).unwrap();
    assert!(SharedStores::restore(Some(&source), &[id], None).is_none());
    assert!(!source.join("web-content").exists());
}

// The native boundaries are built on different targets. Guard their ordering
// even on builders that cannot create WebView2 controllers.
#[test]
fn upgrade_windows_bootstrap_precedes_content_and_only_human_views_restore_autofill() {
    let platform = include_str!("platform/windows/mod.rs");
    let construction = include_str!("host/construction.rs");
    let gate = include_str!("host/webext_windows.rs");
    fn ordered(mut source: &str, steps: &[&str]) {
        for step in steps {
            source = source
                .split_once(step)
                .unwrap_or_else(|| panic!("missing or out of order: {step}"))
                .1;
        }
    }
    ordered(
        platform,
        &[
            "SetIsPasswordAutosaveEnabled(false)",
            "SetIsGeneralAutofillEnabled(false)",
            "IsPasswordAutosaveEnabled(&mut",
            "IsGeneralAutofillEnabled(&mut",
        ],
    );
    ordered(
        construction,
        &[
            "ensure_windows_profile_environment_at_path(",
            "with_browser_extension_startup_gate(",
            "let mut security_policy = match crate::platform::imp::configure(",
            "self.windows_extensions.autofill(",
            "if !matches!(partition, Partition::Ephemeral(_))",
            "SetIsPasswordAutosaveEnabled(password)",
            "SetIsGeneralAutofillEnabled(forms)",
        ],
    );
    ordered(
        gate,
        &[
            "native::list(&profile)",
            "native::enable(&item, false)",
            "self.initialized.set(true)",
            "native::add(&native_profile, &load.root)",
            "native::extension_id(&item)",
            "native::enable(&item, true)",
        ],
    );
}
