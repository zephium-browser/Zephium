//! Each profile's scriptlet program, run in page main worlds through a
//! built-in context of the profile's extension controller. Private profiles,
//! which run no extensions, get a nonpersistent controller holding only this
//! context.
//!
//! A package carries the profile's paused sites, so it is content-addressed
//! and shared only among normal profiles. A private profile's packages live
//! in its own directory under a root that is emptied at every start and as
//! its session ends; they never reach the shared store.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use objc2::rc::Retained;
use objc2::MainThreadOnly;
use objc2_web_kit::{
    WKWebExtensionController, WKWebExtensionControllerConfiguration, WKWebViewConfiguration,
    WKWebsiteDataStore,
};
use sha2::{Digest, Sha256};
use zephium_core::blocker::ContentPolicyGeneration;
use zephium_core::ids::ProfileId;
use zephium_core::ports::engine::{BlockerSiteCompletion, Partition};
use zephium_webext_macos::PageScript;

use super::dispatch::with_scriptlets_ready;
use super::EngineHost;

/// How long a policy's settlement, or a site change's, waits for WebKit to
/// read a new program. The shell's startup hold is shorter and gives up first.
const READY_WITHIN: Duration = Duration::from_secs(2);

pub(super) struct Scriptlets {
    root: PathBuf,
    private_root: PathBuf,
    packages: HashMap<ProfileId, PathBuf>,
    private: HashMap<ProfileId, Private>,
    waits: HashMap<ProfileId, Wait>,
    loads: u64,
    swept: bool,
}

struct Private {
    // Dropped after the script, which unloads its context from it.
    script: PageScript,
    controller: Retained<WKWebExtensionController>,
}

/// What waits for a profile's newest program to be in place: a policy's
/// settlement, and site changes, whose page reloads must run the program
/// that knows them.
#[derive(Default)]
struct Wait {
    load: u64,
    generation: Option<ContentPolicyGeneration>,
    sites: Vec<BlockerSiteCompletion>,
    timeout: Option<crate::platform::imp::ContentPolicyTimeout>,
}

pub(crate) fn prepare_private_scriptlets(
    data: &Path,
    bound: Duration,
) -> std::io::Result<(PathBuf, bool)> {
    use std::os::unix::fs::DirBuilderExt;
    let root = crate::erasure::canonical_owned_root(&data.join("private-scriptlets"))?;
    let current = root.join(ProfileId::generate().to_string());
    std::fs::DirBuilder::new().mode(0o700).create(&current)?;
    let keep = current.clone();
    let (send, receive) = std::sync::mpsc::channel();
    let sweep = std::thread::Builder::new().spawn(move || {
        let _ = send.send(empty(&root, Some(&keep)));
    });
    let pending = sweep.is_err() || receive.recv_timeout(bound) != Ok(true);
    Ok((current, pending))
}

impl Scriptlets {
    pub(super) fn new(root: PathBuf, private_root: PathBuf) -> Self {
        Self {
            root,
            private_root,
            packages: HashMap::new(),
            private: HashMap::new(),
            waits: HashMap::new(),
            loads: 0,
            swept: false,
        }
    }

    fn prepare_private(&mut self, profile: ProfileId) -> Option<&Private> {
        if !PageScript::supported() {
            return None;
        }
        let mtm = objc2::MainThreadMarker::new()?;
        Some(self.private.entry(profile).or_insert_with(|| {
            let settings =
                unsafe { WKWebExtensionControllerConfiguration::nonPersistentConfiguration(mtm) };
            let store = unsafe { WKWebsiteDataStore::nonPersistentDataStore(mtm) };
            unsafe { settings.setDefaultWebsiteDataStore(Some(&store)) };
            let controller = unsafe {
                WKWebExtensionController::initWithConfiguration(
                    WKWebExtensionController::alloc(mtm),
                    &settings,
                )
            };
            Private {
                script: PageScript::new(&controller, true),
                controller,
            }
        }))
    }

    /// Gives a private view's configuration the profile's controller.
    pub(super) fn attach_private(
        &mut self,
        profile: ProfileId,
        configuration: &WKWebViewConfiguration,
    ) {
        if let Some(private) = self.prepare_private(profile) {
            unsafe { configuration.setWebExtensionController(Some(&private.controller)) };
        }
    }

    /// Lets go of a profile's wait as its policy retires, and of a private
    /// profile's context and everything it wrote.
    pub(super) fn forget(&mut self, profile: ProfileId) {
        self.waits.remove(&profile);
        if self.private.remove(&profile).is_some() {
            self.packages.remove(&profile);
        }
        let _ = remove_child(&self.private_dir(profile));
    }

    /// Every private session ends with the engine.
    pub(super) fn end_private(&mut self) -> bool {
        let profiles: Vec<ProfileId> = self.private.keys().copied().collect();
        for profile in profiles {
            self.forget(profile);
        }
        empty(&self.private_root, None)
    }

    pub(super) fn private_dir(&self, profile: ProfileId) -> PathBuf {
        self.private_root.join(hex(&profile.bytes()))
    }

    fn package(&mut self, profile: ProfileId, private: bool, program: &str) -> Option<PathBuf> {
        let name = hex(&Sha256::digest(program.as_bytes())[..16]);
        let dir = if private {
            self.private_dir(profile).join(name)
        } else {
            self.root.join(name)
        };
        // A package left with other contents, by a crash or a hand, is
        // written again rather than trusted for its name.
        if dir.is_dir() && !PageScript::holds(&dir, program) && remove_child(&dir).is_err() {
            eprintln!("content blocker: cannot replace a damaged scriptlet package");
            self.packages.remove(&profile);
            return None;
        }
        if !dir.is_dir() {
            use std::os::unix::fs::DirBuilderExt;
            let written = dir
                .parent()
                .map_or(Ok(()), |parent| {
                    std::fs::DirBuilder::new()
                        .recursive(true)
                        .mode(0o700)
                        .create(parent)
                })
                .and_then(|()| PageScript::write(&dir, program));
            if let Err(error) = written {
                eprintln!("content blocker: cannot write the scriptlet package: {error}");
                self.packages.remove(&profile);
                return None;
            }
        }
        self.packages.insert(profile, dir.clone());
        Some(dir)
    }

    /// Removes every package no profile wants or still runs.
    fn sweep(&mut self, running: impl Iterator<Item = PathBuf>) {
        self.swept = true;
        let keep: HashSet<PathBuf> = self.packages.values().cloned().chain(running).collect();
        prune(&self.root, &keep);
        for entry in std::fs::read_dir(&self.private_root)
            .into_iter()
            .flatten()
            .flatten()
        {
            let path = entry.path();
            if !entry.file_type().is_ok_and(|kind| kind.is_dir()) || !package_key(&path) {
                continue;
            }
            prune(&path, &keep);
            let _ = std::fs::remove_dir(&path);
        }
    }
}

fn prune(dir: &Path, keep: &HashSet<PathBuf>) {
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if !keep.contains(&path) {
            let _ = remove_child(&path);
        }
    }
}

fn package_key(path: &Path) -> bool {
    path.file_name().and_then(|n| n.to_str()).is_some_and(|s| {
        s.len() == 32
            && s.bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    })
}

// Anchor the single child name to a direct parent. In particular, a replaced
// packages directory must never redirect a profile close into another store.
pub(crate) fn remove_child(path: &Path) -> std::io::Result<()> {
    use std::io::{Error, ErrorKind};
    use std::os::fd::AsRawFd;
    use std::os::unix::fs::OpenOptionsExt;
    unsafe extern "C" {
        fn removefileat(
            fd: libc::c_int,
            path: *const libc::c_char,
            state: *mut libc::c_void,
            flags: u32,
        ) -> libc::c_int;
    }
    let invalid = || Error::other("invalid scriptlet directory");
    let parent = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW_ANY)
        .open(path.parent().ok_or_else(invalid)?)?;
    let name = std::ffi::CString::new(path.file_name().ok_or_else(invalid)?.as_encoded_bytes())?;
    if !std::fs::symlink_metadata(path)?.is_dir() {
        return Err(invalid());
    }
    // SAFETY: the directory and single terminated name are live for this
    // synchronous call. REMOVEFILE_RECURSIVE alone does not cross mounts.
    if unsafe { removefileat(parent.as_raw_fd(), name.as_ptr(), std::ptr::null_mut(), 1) } != 0 {
        return Err(Error::last_os_error());
    }
    match std::fs::symlink_metadata(path) {
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        _ => Err(invalid()),
    }
}

fn empty(dir: &Path, keep: Option<&Path>) -> bool {
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) => return error.kind() == std::io::ErrorKind::NotFound,
    };
    let mut clean = true;
    for (index, entry) in entries.enumerate() {
        if index >= 1024 {
            return false;
        }
        clean &= entry.is_ok_and(|entry| {
            let path = entry.path();
            if Some(path.as_path()) == keep {
                return true;
            }
            let launch = keep.is_some()
                && entry.file_name().to_str().is_some_and(|name| {
                    ProfileId::parse(name).is_some_and(|id| id.to_string() == name)
                });
            (launch || package_key(&path)) && remove_child(&path).is_ok()
        });
    }
    clean
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

impl EngineHost {
    /// Makes the profile's scriptlet context before its first view, so the
    /// startup hold, which waits for the policy's settlement, covers it.
    pub(crate) fn prepare_profile(&mut self, partition: Partition) {
        let profile = partition.profile();
        if self.erasure_tombstones.contains(&profile)
            || !super::profiles::bind_profile_persistence_class(
                &mut self.profile_persistence_classes,
                partition,
            )
        {
            return;
        }
        match partition {
            #[cfg(all(debug_assertions, feature = "check-app"))]
            Partition::Ephemeral(_) if crate::store_allows_extensions(partition) => {
                if let Ok(store) = super::profiles::profile_scoped_value(
                    &mut self.macos_ephemeral_data_stores,
                    profile,
                    crate::platform::imp::new_ephemeral_data_store,
                ) {
                    self.webext.prepare_check(profile, &self.sink, store);
                }
            }
            Partition::Ephemeral(_) => {
                self.scriptlets.prepare_private(profile);
            }
            Partition::Default(_) | Partition::Persistent(_) => {
                self.webext.prepare(profile, &self.sink);
            }
        }
    }

    /// Reports the policy applied once the profile's program runs from it
    /// too. True when that waits on WebKit; the settlement then follows from
    /// [`Self::scriptlets_ready`].
    pub(super) fn wait_for_scriptlets(
        &mut self,
        profile: ProfileId,
        generation: ContentPolicyGeneration,
    ) -> bool {
        self.refresh_profile_scriptlets(profile);
        // A generation joins the wait still open from an earlier load; the
        // one it replaces settles now.
        let Some(wait) = self.scriptlets.waits.get_mut(&profile) else {
            return false;
        };
        if let Some(replaced) = wait.generation.replace(generation) {
            self.settle_applied_content_policy(profile, replaced);
        }
        true
    }

    /// Finishes a site change now, or once a program it caused is in place.
    pub(crate) fn finish_site_change(
        &mut self,
        profile: ProfileId,
        completion: BlockerSiteCompletion,
    ) {
        match self.scriptlets.waits.get_mut(&profile) {
            Some(wait) => wait.sites.push(completion),
            None => completion.finish(true),
        }
    }

    /// `load` names the load that finished or ran out of time; an older
    /// one's is ignored. Site changes finish applied either way, since their
    /// network side did; a program that missed them is logged.
    fn scriptlets_ready(&mut self, profile: ProfileId, load: u64, timed_out: bool) {
        if self.scriptlets.waits.get(&profile).map(|wait| wait.load) != Some(load) {
            return;
        }
        if timed_out {
            eprintln!("content blocker: the scriptlet program was not in place in time");
        }
        let Some(wait) = self.scriptlets.waits.remove(&profile) else {
            return;
        };
        if let Some(generation) = wait.generation {
            self.settle_applied_content_policy(profile, generation);
        }
        for site in wait.sites {
            site.finish(true);
        }
    }

    /// Brings the profile's scriptlet context in line with its applied
    /// policy and paused sites; true while WebKit reads a new package.
    pub(super) fn refresh_profile_scriptlets(&mut self, profile: ProfileId) -> bool {
        if !self.scriptlets.private.contains_key(&profile)
            && self.webext.page_script(profile).is_none()
        {
            return false;
        }
        let program = self.scriptlet_source(profile);
        let before = self.scriptlets.packages.get(&profile).cloned();
        let private = self.scriptlets.private.contains_key(&profile);
        let dir = match &program {
            // A package that cannot be written leaves the running program in
            // place; the next refresh tries again.
            Some(program) => match self.scriptlets.package(profile, private, program) {
                Some(dir) => Some(dir),
                None => return false,
            },
            None => {
                self.scriptlets.packages.remove(&profile);
                None
            }
        };
        let Some(script) = self
            .scriptlets
            .private
            .get(&profile)
            .map(|private| &private.script)
            .or_else(|| self.webext.page_script(profile))
        else {
            return false;
        };
        self.scriptlets.loads += 1;
        let load = self.scriptlets.loads;
        let waiting = Rc::new(std::cell::Cell::new(false));
        let notify = waiting.clone();
        let pending = script.set(dir.as_deref(), move |result| {
            if let Err(error) = result {
                eprintln!("content blocker: the scriptlet program did not load: {error}");
            }
            if notify.get() {
                with_scriptlets_ready(profile, move |host| {
                    host.scriptlets_ready(profile, load, false)
                });
            }
        });
        waiting.set(pending);
        if pending {
            let wait = self.scriptlets.waits.entry(profile).or_default();
            wait.load = load;
            wait.timeout =
                crate::platform::imp::schedule_content_policy_timeout(READY_WITHIN, move || {
                    with_scriptlets_ready(profile, move |host| {
                        host.scriptlets_ready(profile, load, true)
                    });
                });
        }
        if before != dir || !self.scriptlets.swept {
            let running: Vec<PathBuf> = self
                .webext
                .page_scripts()
                .chain(
                    self.scriptlets
                        .private
                        .values()
                        .map(|private| &private.script),
                )
                .filter_map(PageScript::root)
                .collect();
            self.scriptlets.sweep(running.into_iter());
        }
        pending
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scriptlets() -> (tempfile::TempDir, Scriptlets) {
        let temp = tempfile::tempdir_in(std::env::temp_dir().canonicalize().unwrap()).unwrap();
        let (root, private) = (temp.path().join("shared"), temp.path().join("private"));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::create_dir_all(&private).unwrap();
        (temp, Scriptlets::new(root, private))
    }

    fn files(dir: &Path) -> Vec<PathBuf> {
        let mut files = Vec::new();
        let mut pending = vec![dir.to_path_buf()];
        while let Some(dir) = pending.pop() {
            for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    pending.push(path);
                } else {
                    files.push(path);
                }
            }
        }
        files
    }

    #[test]
    fn packages_are_shared_by_content_and_swept_once_unused() {
        let (temp, mut scriptlets) = scriptlets();
        let (first, second) = (ProfileId::generate(), ProfileId::generate());
        let a = scriptlets
            .package(first, false, "globalThis.a = 1;")
            .unwrap();
        assert_eq!(
            scriptlets
                .package(second, false, "globalThis.a = 1;")
                .unwrap(),
            a
        );
        assert_eq!(
            std::fs::read_to_string(a.join("program.js")).unwrap(),
            "globalThis.a = 1;"
        );

        let b = scriptlets
            .package(first, false, "globalThis.a = 2;")
            .unwrap();
        assert_ne!(a, b);
        let stale = temp.path().join("shared/stale");
        std::fs::create_dir(&stale).unwrap();
        scriptlets.sweep(std::iter::empty());
        assert!(a.is_dir() && b.is_dir());
        assert!(!stale.exists());

        scriptlets.packages.remove(&second);
        scriptlets.sweep(std::iter::once(a.clone()));
        assert!(a.is_dir(), "a running package stays until it is replaced");
        scriptlets.sweep(std::iter::empty());
        assert!(!a.exists() && b.is_dir());
    }

    #[test]
    fn a_package_with_other_contents_is_written_again() {
        let (_temp, mut scriptlets) = scriptlets();
        let profile = ProfileId::generate();
        let dir = scriptlets
            .package(profile, false, "globalThis.a = 1;")
            .unwrap();
        std::fs::write(dir.join("program.js"), "globalThis.a = 2;").unwrap();
        assert_eq!(
            scriptlets
                .package(profile, false, "globalThis.a = 1;")
                .unwrap(),
            dir
        );
        assert_eq!(
            std::fs::read_to_string(dir.join("program.js")).unwrap(),
            "globalThis.a = 1;"
        );
        std::fs::write(dir.join("manifest.json"), "{}").unwrap();
        scriptlets
            .package(profile, false, "globalThis.a = 1;")
            .unwrap();
        assert!(PageScript::holds(&dir, "globalThis.a = 1;"));
    }

    #[test]
    fn a_private_pause_never_reaches_the_shared_store() {
        let (temp, mut scriptlets) = scriptlets();
        let private = ProfileId::generate();
        let site =
            zephium_core::blocker::BlockerSite::try_from("paused.example".to_owned()).unwrap();
        let program =
            zephium_core::blocker::scriptlet_program_with_pauses("globalThis.a = 1;", [&site]);
        let dir = scriptlets.package(private, true, &program).unwrap();
        assert!(dir.starts_with(temp.path().join("private")));
        use std::os::unix::fs::PermissionsExt;
        let mode = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&scriptlets.private_dir(private)), 0o700);
        assert_eq!(mode(&dir), 0o700);
        for file in files(&dir) {
            assert_eq!(mode(&file), 0o600, "{}", file.display());
        }
        let shared = scriptlets
            .package(ProfileId::generate(), false, "globalThis.a = 1;")
            .unwrap();
        assert!(shared.starts_with(temp.path().join("shared")));
        scriptlets.sweep(std::iter::empty());
        let leaked = files(&temp.path().join("shared")).into_iter().any(|file| {
            std::fs::read_to_string(file)
                .unwrap_or_default()
                .contains("paused.example")
        });
        assert!(!leaked, "a private pause reached the shared store");
        assert!(dir.is_dir());
        scriptlets.forget(private);
        assert!(files(&temp.path().join("private")).is_empty());

        scriptlets.package(private, true, &program).unwrap();
        assert!(scriptlets.end_private());
        assert!(files(&temp.path().join("private")).is_empty());
    }

    #[test]
    fn redirected_parent_and_unrecognised_siblings_are_left_alone() {
        use std::os::unix::fs::symlink;
        let temp = tempfile::tempdir().unwrap();
        let (old, _) = prepare_private_scriptlets(temp.path(), READY_WITHIN).unwrap();
        let other = old.with_file_name("other");
        let key = hex(&ProfileId::generate().bytes());
        std::fs::create_dir_all(other.join(&key)).unwrap();
        let sentinel = other.join(&key).join("keep");
        std::fs::write(&sentinel, b"keep").unwrap();
        symlink(&other, old.join("packages")).unwrap();
        assert!(remove_child(&old.join("packages").join(&key)).is_err());
        symlink(
            &other,
            old.with_file_name(ProfileId::generate().to_string()),
        )
        .unwrap();
        let (_, pending) = prepare_private_scriptlets(temp.path(), READY_WITHIN).unwrap();
        assert!(pending && sentinel.exists());
    }

    #[test]
    fn blocked_private_cleanup_is_reported_and_tried_again() {
        let temp = tempfile::tempdir().unwrap();
        let (old, _) = prepare_private_scriptlets(temp.path(), READY_WITHIN).unwrap();
        let blocked = old
            .parent()
            .unwrap()
            .join(ProfileId::generate().to_string());
        std::fs::write(&blocked, b"unrecognised").unwrap();
        let (fresh, pending) = prepare_private_scriptlets(temp.path(), READY_WITHIN).unwrap();
        assert!(pending && blocked.exists());
        assert_ne!(fresh, old);
        std::fs::remove_file(&blocked).unwrap();
        std::fs::create_dir(&blocked).unwrap();
        let (_, pending) = prepare_private_scriptlets(temp.path(), READY_WITHIN).unwrap();
        assert!(!pending && !blocked.exists());
    }

    #[test]
    fn leftover_private_packages_go_at_start() {
        let temp = tempfile::tempdir().unwrap();
        let private = temp.path().join("private-scriptlets");
        let package = private
            .join(hex(&ProfileId::generate().bytes()))
            .join("package");
        std::fs::create_dir_all(&package).unwrap();
        std::fs::write(package.join("program.js"), "x").unwrap();
        let (current, pending) = prepare_private_scriptlets(temp.path(), READY_WITHIN).unwrap();
        assert!(!pending);
        assert!(current.is_dir());
        assert!(files(&private).is_empty());
    }
}
