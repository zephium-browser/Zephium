//! The window only asks for a presence check. Bring is explicit, including
//! after deferral, and never opens a database in the original directory.
mod copy;
pub(crate) use copy::free;
#[cfg(test)]
mod tests;

use crate::{
    owner::{self, Result},
    profiles::{ProfileAsk, ProfileOwner},
    settings::{SettingChange, SettingsOwner},
    ProfileDirectory,
};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU8, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};
use tokio::sync::{mpsc, oneshot, watch};
use zephium_core::{
    ids::ProfileId,
    ports::store::{AppSettingReadback, Store},
    preferences::{Preference, PreferenceValue},
};
use zephium_store::{BrowserImport, SqliteStore, IMPORT_REPORT};

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct PreviousExtension {
    pub id: zephium_webext::ExtensionId,
    pub name: String,
    pub sideloaded: bool,
}

#[derive(Default, Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Migration {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_id: Option<String>,
    /// Confirmation covers these exact profiles, even if all the counts match.
    #[serde(skip)]
    pub imported: Vec<ProfileId>,
    #[serde(skip)]
    pub folder: Option<PathBuf>,
    #[serde(skip)]
    pub fresh_sites: bool,
    #[serde(default)]
    pub downloads: usize,
    #[serde(default)]
    pub unfinished: usize,
    #[serde(default)]
    pub skipped_downloads: usize,
    #[serde(default)]
    pub download_preferences: usize,
    #[serde(default)]
    pub skipped_settings: usize,
    #[serde(default)]
    pub scripts: usize,
    #[serde(default)]
    pub rounds: usize,
    #[serde(default)]
    pub closed: usize,
    #[serde(default)]
    pub folders: usize,
    #[serde(default)]
    pub splits: usize,
    #[serde(default)]
    pub attachments: usize,
    #[serde(default)]
    pub read_only: usize,
    #[serde(default)]
    pub rich_notes: usize,
    #[serde(default)]
    pub hidden: usize,
    #[serde(default)]
    pub temporary_saves: usize,
    #[serde(default)]
    pub unsupported_names: usize,
    #[serde(default)]
    pub deleted_attachments: usize,
    #[serde(default)]
    pub outside_library: usize,
    #[serde(default)]
    pub over_limit: usize,
    #[serde(default)]
    pub damaged_indexes: usize,
    #[serde(default)]
    pub unreadable_lists: usize,
    #[serde(skip)]
    pub extensions: BTreeMap<ProfileId, Vec<PreviousExtension>>,
    pub profiles: usize,
    pub visits: usize,
    pub bookmarks: usize,
    pub spaces: usize,
    pub pages: usize,
    pub notes: usize,
    pub skipped_notes: usize,
    pub skipped_pages: usize,
    #[serde(default)]
    pub extensions_to_reinstall: usize,
    /// The commit succeeded but a live feed couldn't be refreshed.
    #[serde(skip)]
    pub reopen_for_changes: bool,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct SavedMigration {
    // One bit per position in the immutable import list. Reuse this setting
    // even when a full registry has no room for another settings key.
    #[serde(default)]
    local_sites: u64,
    #[serde(flatten)]
    report: Migration,
    imported: Vec<ProfileId>,
    display: BTreeMap<String, String>,
}

pub(crate) fn display(
    raw: &str,
    profile: ProfileId,
) -> Option<BTreeMap<Preference, PreferenceValue>> {
    if raw.len() > 4096 {
        return None;
    }
    let saved: SavedMigration = serde_json::from_str(raw).ok()?;
    if saved.imported.len() != saved.report.profiles
        || saved.imported.len() > zephium_core::session::MAX_SESSION_PROFILES
        || !saved.imported.contains(&profile)
    {
        return None;
    }
    Some(
        BrowserImport::DISPLAY
            .into_iter()
            .filter_map(|key| {
                let value = saved.display.get(key.spec().name)?;
                Some((key, key.decode(value)?))
            })
            .collect(),
    )
}

pub const INCLUDED: &[&str] = &[
    "Profiles and pictures",
    "History and bookmarks",
    "Settings and shortcuts you haven’t set here",
    "Pinned apps",
    "Spaces and open pages",
    "Notes, folders and attachments",
    "Focus rounds and download history",
    "Recently closed pages and blocker settings",
    "Site permissions and zoom",
    "Site sign-ins",
    #[cfg(windows)]
    "Saved site passwords and forms",
];
pub const EXCLUDED: &[&str] = &[
    "Zephium account credentials",
    "System permissions",
    "Extension access, scripts and unfinished downloads",
    "Internal pages",
    "Split layouts",
];
const FAILED: &str = "Couldn’t bring over your Zephium 1.0 profiles.";
pub(crate) const REGISTERED: &str = "Reopen Zephium to see the new profiles.";
pub(crate) const DUPLICATE: &str = "One of these profiles is already here.";
pub(crate) const BUSY: &str = "Close Zephium 1.0 first.";
const CANCELLED: &str = "Cancelled.";
const DEFERRED: &str = "later";
const INTERRUPTED: &str = "interrupted";

/// Browser and workspace counts are completed profiles. Files and notes
/// are counted individually, and the copy reports bytes for large databases.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MigrationPart {
    CheckFiles,
    CopyBytes,
    ReadProfiles,
    Browser,
    Workspaces,
    Notes,
    SaveProfiles,
}
impl MigrationPart {
    pub fn label(self) -> &'static str {
        match self {
            Self::CheckFiles => "Checking files",
            Self::CopyBytes => "Copying files",
            Self::ReadProfiles => "Reading profiles",
            Self::Browser => "History and bookmarks",
            Self::Workspaces => "Workspaces and cards",
            Self::Notes => "Notes",
            Self::SaveProfiles => "Saving profiles",
        }
    }
}

#[derive(Clone, Debug)]
pub enum MigrationState {
    Absent,
    Available,
    Interrupted,
    NotNow,
    Open {
        message: &'static str,
        action: &'static str,
    },
    Bringing {
        can_cancel: bool,
        part: MigrationPart,
        completed: u64,
        total: Option<u64>,
    },
    Review(Migration),
    Done(Migration),
    Failed {
        message: &'static str,
        action: &'static str,
    },
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum MigrationAsk {
    Check,
    Review,
    Bring,
    NotNow,
    Cancel,
}

pub struct Ready {
    pub(crate) shared: zephium_engine::SharedStores,
    pub(crate) staged: zephium_store::StagedProfiles,
    pub(crate) report: String,
}
type Reply = oneshot::Sender<Result<u64>>;
type Job = (MigrationAsk, Reply);
type Publish = watch::Sender<Arc<MigrationState>>;
const IDLE: u8 = 0;
const CHECKING: u8 = 1;
const COPYING: u8 = 2;
const STOP: u8 = 3;
const COMMIT: u8 = 4;

#[derive(Default)]
struct Admission {
    phase: AtomicU8,
    cancel: Mutex<Option<Reply>>,
}
impl Admission {
    fn ask(&self, send: &mpsc::Sender<Job>, ask: MigrationAsk) -> Result<owner::Receipt> {
        let (done, result) = oneshot::channel();
        let phase = &self.phase;
        if ask == MigrationAsk::Cancel {
            let mut slot = self.cancel.lock().map_err(|_| FAILED)?;
            phase
                .compare_exchange(COPYING, STOP, Ordering::AcqRel, Ordering::Acquire)
                .map_err(|_| "There’s no copy to cancel.")?;
            *slot = Some(done);
        } else {
            let next = if matches!(ask, MigrationAsk::Bring | MigrationAsk::Review) {
                COPYING
            } else {
                CHECKING
            };
            phase
                .compare_exchange(IDLE, next, Ordering::AcqRel, Ordering::Acquire)
                .map_err(|_| owner::BUSY)?;
            if send.try_send((ask, done)).is_err() {
                phase.store(IDLE, Ordering::Release);
                return Err(owner::CLOSED);
            }
        }
        Ok(result)
    }
}
/// What a window holds of it, see [`owner::Line`].
pub(crate) struct MigrationLine {
    send: mpsc::WeakSender<Job>,
    admission: Arc<Admission>,
}
impl MigrationLine {
    pub fn ask(&self, ask: MigrationAsk) -> Result<owner::Receipt> {
        let send = self.send.upgrade().ok_or(owner::CLOSED)?;
        self.admission.ask(&send, ask)
    }
}
pub struct MigrationOwner {
    send: mpsc::Sender<Job>,
    feed: watch::Receiver<Arc<MigrationState>>,
    admission: Arc<Admission>,
    worker: tokio::task::JoinHandle<()>,
}
impl MigrationOwner {
    pub fn feed(&self) -> watch::Receiver<Arc<MigrationState>> {
        self.feed.clone()
    }
    pub fn latest(&self) -> Arc<MigrationState> {
        self.feed.borrow().clone()
    }
    pub(crate) fn notice(&self) {
        drop(self.ask(MigrationAsk::Check));
    }
    pub fn ask(&self, ask: MigrationAsk) -> Result<owner::Receipt> {
        self.admission.ask(&self.send, ask)
    }
    pub(crate) fn line(&self) -> MigrationLine {
        MigrationLine {
            send: self.send.downgrade(),
            admission: self.admission.clone(),
        }
    }
    pub(crate) async fn drain(self) -> bool {
        drop(self.ask(MigrationAsk::Cancel));
        drop(self.send);
        self.worker.await.is_ok()
    }
}

#[cfg(windows)]
fn roaming() -> Option<PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    use windows::Win32::{
        System::Com::CoTaskMemFree,
        UI::Shell::{FOLDERID_RoamingAppData, SHGetKnownFolderPath, KF_FLAG_DEFAULT},
    };
    // SAFETY: the OS returns a terminated string allocated for the caller.
    let path =
        unsafe { SHGetKnownFolderPath(&FOLDERID_RoamingAppData, KF_FLAG_DEFAULT, None) }.ok()?;
    if path.is_null() {
        return None;
    }
    let parent = std::ffi::OsString::from_wide(unsafe { path.as_wide() });
    unsafe { CoTaskMemFree(Some(path.0.cast())) };
    Some(parent.into())
}

pub(crate) fn original_folder() -> Option<PathBuf> {
    #[cfg(target_os = "macos")]
    let parent = std::env::home_dir()?.join("Library/Application Support");
    #[cfg(windows)]
    let parent = roaming()?;
    parent.is_absolute().then(|| parent.join("app.zephium"))
}

const INACCESSIBLE: &str = "Zephium couldn’t verify the original site data folder.";

impl SavedMigration {
    fn shared_ids(&self) -> impl Iterator<Item = ProfileId> + '_ {
        const { assert!(zephium_core::session::MAX_SESSION_PROFILES <= u64::BITS as usize) };
        self.imported
            .iter()
            .enumerate()
            .filter_map(|(i, id)| (self.local_sites & (1u64 << i) == 0).then_some(*id))
    }

    #[cfg(any(windows, test))]
    fn detach(
        &mut self,
        store: &SqliteStore,
        active: &[ProfileId],
        verified: &[ProfileId],
    ) -> Result<bool> {
        let before = self.local_sites;
        for (i, id) in self.imported.iter().enumerate() {
            if active.contains(id) && !verified.contains(id) {
                self.local_sites |= 1u64 << i;
            }
        }
        if before == self.local_sites {
            return Ok(false);
        }
        let raw = serde_json::to_string(self).map_err(|_| FAILED)?;
        if !store.set_app_setting(IMPORT_REPORT.into(), raw) || !store.flush() {
            return Err(FAILED);
        }
        Ok(true)
    }
}

fn resolved(source: &Path) -> Result<PathBuf> {
    copy::directory(source)?;
    #[cfg(windows)]
    {
        zephium_core::webview2::resolve_data_root(source).map_err(|_| INACCESSIBLE)
    }
    #[cfg(not(windows))]
    {
        Ok(source.to_owned())
    }
}

fn saved_import(store: &SqliteStore) -> Result<Option<SavedMigration>> {
    let raw = match store.app_setting_readback(IMPORT_REPORT) {
        AppSettingReadback::Missing => return Ok(None),
        AppSettingReadback::Value(s) if s == DEFERRED || s == INTERRUPTED => return Ok(None),
        AppSettingReadback::Value(s) => s,
        AppSettingReadback::Unavailable => return Err(FAILED),
    };
    let saved: SavedMigration = serde_json::from_str(&raw).map_err(|_| FAILED)?;
    if saved.imported.len() != saved.report.profiles
        || saved.report.profiles > zephium_core::session::MAX_SESSION_PROFILES
    {
        return Err(FAILED);
    }
    Ok(Some(saved))
}

pub(crate) fn restore_shared(
    store: &SqliteStore,
    source: Option<&Path>,
    open: &crate::profiles::OpenProfiles,
) {
    if try_restore_shared(store, source, open).is_err() {
        eprintln!(
            "Could not verify the previous site data. Opening profiles without the shared folder."
        );
    }
}

fn try_restore_shared(
    store: &SqliteStore,
    source: Option<&Path>,
    open: &crate::profiles::OpenProfiles,
) -> Result<()> {
    let Some(saved) = saved_import(store)? else {
        return Ok(());
    };
    use zephium_core::ports::store::{ProfileDeletionLoad, SessionLoad};
    let (SessionLoad::Loaded { state, .. }, ProfileDeletionLoad::Loaded(pending)) =
        (store.load_session(), store.pending_profile_deletions())
    else {
        return Err(FAILED);
    };
    let mut ids: Vec<_> = saved.shared_ids().collect();
    ids.retain(|id| {
        state.profiles.iter().any(|p| p.id == *id) || pending.iter().any(|p| p.profile == *id)
    });
    if ids.is_empty() {
        return Ok(());
    }
    let source = source.and_then(|s| resolved(s).ok()).filter(|s| {
        saved.report.source_id.is_some()
            && saved.report.source_id == zephium_store::legacy_directory_id(s)
    });
    let lock = match source
        .as_deref()
        .map(zephium_store::lock_legacy_store)
        .transpose()
    {
        Ok(lock) => lock.flatten(),
        Err(zephium_store::StoreOpenError::AlreadyOpen) => return Err(BUSY),
        Err(_) => return Err(INACCESSIBLE),
    };
    // WebKit's UUID stores are independent of the old application directory.
    #[cfg(target_os = "macos")]
    let shared = zephium_engine::SharedStores::open(None, ids, lock).map_err(|_| FAILED)?;
    #[cfg(windows)]
    let shared = {
        let shared = zephium_engine::SharedStores::restore(source.as_deref(), &ids, lock);
        let mut saved = saved;
        if saved.detach(store, &ids, shared.as_ref().map_or(&[], |s| s.profiles()))? {
            open.fresh.store(true, Ordering::Release);
        }
        let Some(shared) = shared else { return Ok(()) };
        shared
    };
    open.shared.set(shared).map_err(|_| FAILED)
}

pub(crate) fn installed(
    dir: &ProfileDirectory,
    source: Option<PathBuf>,
    store: Arc<SqliteStore>,
    profiles: &ProfileOwner,
    settings: &SettingsOwner,
) -> MigrationOwner {
    #[cfg(all(debug_assertions, feature = "migration-check"))]
    let source = if dir.temporary
        && std::env::args_os().any(|a| a == "--temporary")
        && std::env::args_os().any(|a| a == "--check-app")
        && std::env::var("ZEPHIUM_CHECK_ONLY").as_deref() == Ok("migration")
    {
        Some(dir.path.join("legacy-check"))
    } else {
        source
    };
    new(dir.path.clone(), source, store, profiles, settings)
}

fn new(
    root: PathBuf,
    source: Option<PathBuf>,
    store: Arc<SqliteStore>,
    profiles: &ProfileOwner,
    settings: &SettingsOwner,
) -> MigrationOwner {
    let (send, mut queue) = mpsc::channel::<Job>(1);
    let (publish, feed) = watch::channel(Arc::new(MigrationState::Absent));
    let admission = Arc::new(Admission::default());
    let register = profiles.submitter();
    let refresh = settings.submitter();
    let context = Arc::new(Context {
        root,
        source,
        store,
        admission: admission.clone(),
        publish,
        register: Box::new(move |ready| {
            match register(ProfileAsk::Publish(Arc::new(Mutex::new(Some(ready))))) {
                Err(REGISTERED) => Ok(register(ProfileAsk::Refresh).is_ok()),
                result => result.map(|_| true),
            }
        }),
        refresh: Box::new(move || refresh(SettingChange::Refresh)),
    });
    let worker = tokio::spawn(async move {
        let mut revision = 0;
        let mut reopen_for_changes = false;
        while let Some((ask, done)) = queue.recv().await {
            revision += 1;
            let mut old = context.publish.borrow().clone();
            let cx = context.clone();
            let outcome = tokio::task::spawn_blocking(move || cx.run(ask))
                .await
                .unwrap_or(Err(FAILED));
            let (cancelled, cancel) = {
                let mut cancel = context
                    .admission
                    .cancel
                    .lock()
                    .unwrap_or_else(|e| e.into_inner());
                (
                    context.admission.phase.swap(IDLE, Ordering::AcqRel) == STOP,
                    cancel.take(),
                )
            };
            let mut outcome = if cancelled { Err(CANCELLED) } else { outcome };
            if matches!(outcome, Err(DUPLICATE)) && !matches!(&*old, MigrationState::Done(_)) {
                let cx = context.clone();
                if let Ok(Ok(MigrationState::Done(mut saved))) =
                    tokio::task::spawn_blocking(move || cx.saved_state()).await
                {
                    saved.reopen_for_changes = reopen_for_changes;
                    old = Arc::new(MigrationState::Done(saved));
                }
            }
            if let Ok(MigrationState::Done(report)) = &mut outcome {
                if ask == MigrationAsk::Bring {
                    reopen_for_changes = report.reopen_for_changes;
                } else {
                    report.reopen_for_changes = reopen_for_changes;
                }
            }
            context.publish.send_replace(match &outcome {
                Ok(value) => Arc::new(value.clone()),
                Err(CANCELLED) => old,
                Err(DUPLICATE) if matches!(&*old, MigrationState::Done(_)) => old,
                Err(BUSY) => Arc::new(MigrationState::Open {
                    message: BUSY,
                    action: "Try again",
                }),
                Err(message) => Arc::new(MigrationState::Failed {
                    message,
                    action: "Try again",
                }),
            });
            if let Some(cancel) = cancel {
                let _ = cancel.send(Ok(revision));
            }
            let _ = done.send(outcome.map(|_| revision));
        }
    });
    MigrationOwner {
        send,
        feed,
        admission,
        worker,
    }
}

struct Context {
    root: PathBuf,
    source: Option<PathBuf>,
    store: Arc<SqliteStore>,
    admission: Arc<Admission>,
    publish: Publish,
    register: Box<dyn Fn(Ready) -> Result<bool> + Send + Sync>,
    refresh: Box<dyn Fn() -> Result<u64> + Send + Sync>,
}

impl Context {
    fn saved_state(&self) -> Result<MigrationState> {
        Ok(match self.store.app_setting_readback(IMPORT_REPORT) {
            AppSettingReadback::Value(s) if s == DEFERRED => MigrationState::NotNow,
            AppSettingReadback::Value(s) if s == INTERRUPTED => MigrationState::Interrupted,
            AppSettingReadback::Value(s) => {
                let Ok(saved) = serde_json::from_str::<SavedMigration>(&s) else {
                    // Early imports saved only the counts. They still own their profiles.
                    let counts: Migration = serde_json::from_str(&s).map_err(|_| FAILED)?;
                    return Ok(MigrationState::Done(counts));
                };
                let mut report = saved.report;
                if saved.imported.len() != report.profiles
                    || report.profiles > zephium_core::session::MAX_SESSION_PROFILES
                {
                    return Err(FAILED);
                }
                report.imported = saved.imported.clone();
                report.folder = self.source.clone();
                report.fresh_sites = saved.local_sites != 0;
                for id in saved.imported {
                    match self
                        .store
                        .app_setting_readback(&BrowserImport::extension_key(id))
                    {
                        AppSettingReadback::Missing => continue,
                        AppSettingReadback::Value(json) => {
                            if let Ok(list) = serde_json::from_str::<Vec<PreviousExtension>>(&json)
                                && list.len()
                                    <= zephium_core::extensions::MAX_EXTENSION_INSTALLS_PER_PROFILE
                            {
                                report.extensions.insert(id, list);
                            } else {
                                report.unreadable_lists += 1;
                            }
                        }
                        AppSettingReadback::Unavailable => report.unreadable_lists += 1,
                    }
                }
                MigrationState::Done(report)
            }
            AppSettingReadback::Missing => MigrationState::Available,
            AppSettingReadback::Unavailable => return Err(FAILED),
        })
    }

    fn run(&self, ask: MigrationAsk) -> Result<MigrationState> {
        let Some(source) = self.source.as_deref() else {
            return if ask == MigrationAsk::Check {
                Ok(MigrationState::Absent)
            } else {
                Err("No Zephium 1.0 profiles are available.")
            };
        };
        #[cfg(all(debug_assertions, feature = "migration-check"))]
        if source == self.root.join("legacy-check") && !source.try_exists().map_err(|_| FAILED)? {
            zephium_store::legacy_fixture::create_with_lock(source).map_err(|_| FAILED)?;
            fs::create_dir(self.root.join(".carry-stage")).map_err(|_| FAILED)?;
        }
        if matches!(ask, MigrationAsk::Bring | MigrationAsk::Review) {
            return self.bring(&resolved(source)?, ask);
        }
        let stage = self.root.join(".carry-stage");
        let destination =
            if ask == MigrationAsk::NotNow || stage.try_exists().map_err(|_| FAILED)? {
                Some(
                    zephium_store::lock_import_destination(&self.root)
                        .map_err(|_| "Another window is bringing over profiles.")?,
                )
            } else {
                None
            };
        let mut state = self.saved_state()?;
        if destination.is_some() && stage.try_exists().map_err(|_| FAILED)? {
            if !self.store.undo_interrupted_import() {
                return Err(FAILED);
            }
            if !matches!(state, MigrationState::Done(_)) {
                if !self
                    .store
                    .set_app_setting(IMPORT_REPORT.into(), INTERRUPTED.into())
                    || !self.store.flush()
                {
                    return Err(FAILED);
                }
                state = MigrationState::Interrupted;
            }
            copy::clear(&stage)?;
        }
        if matches!(state, MigrationState::Done(_)) {
            return Ok(state);
        }
        if !source.try_exists().map_err(|_| FAILED)? {
            return Ok(MigrationState::Absent);
        }
        copy::directory(source)?;
        if !source
            .join("meta.sqlite")
            .try_exists()
            .map_err(|_| FAILED)?
        {
            return Ok(MigrationState::Absent);
        }
        if ask == MigrationAsk::NotNow
            && (!self
                .store
                .set_app_setting(IMPORT_REPORT.into(), DEFERRED.into())
                || !self.store.flush())
        {
            return Err("Couldn’t save your choice.");
        }
        Ok(if ask == MigrationAsk::NotNow {
            MigrationState::NotNow
        } else {
            state
        })
    }

    fn bring(&self, source: &Path, ask: MigrationAsk) -> Result<MigrationState> {
        let previous = self.publish.borrow().clone();
        let progress = Progress::new(self);
        progress.show(MigrationPart::CheckFiles, 0, None)?;
        let _destination = zephium_store::lock_import_destination(&self.root)
            .map_err(|_| "Another window is bringing over profiles.")?;
        let stage = self.root.join(".carry-stage");
        if !self.store.undo_interrupted_import() {
            return Err(FAILED);
        }
        copy::clear(&stage)?;
        if matches!(self.saved_state()?, MigrationState::Done(_)) {
            return Err(DUPLICATE);
        }
        let result = (|| {
            let (saved, staged, legacy_lock) = copy::build(source, &stage, &progress)?;
            if !staged.destination_clear(&self.root) {
                return Err(DUPLICATE);
            }
            let json = serde_json::to_string(&saved).map_err(|_| FAILED)?;
            // Reserve room for the Windows fallback mask to grow to 20 digits.
            if json.len() + 19 > 4096 {
                return Err("The import report is too large to save safely.");
            }
            let mut report = saved.report;
            report.imported = saved.imported.clone();
            report.folder = self.source.clone();
            if ask == MigrationAsk::Review
                || !matches!(&*previous, MigrationState::Review(before) if before == &report)
            {
                return Ok(MigrationState::Review(report));
            }
            progress.tick()?;
            self.admission
                .phase
                .compare_exchange(COPYING, COMMIT, Ordering::AcqRel, Ordering::Acquire)
                .map_err(|_| CANCELLED)?;
            self.publish
                .send_replace(Arc::new(MigrationState::Bringing {
                    part: MigrationPart::SaveProfiles,
                    completed: 0,
                    total: Some(report.profiles as u64),
                    can_cancel: false,
                }));
            let shared =
                zephium_engine::SharedStores::open(Some(source), saved.imported, legacy_lock)
                    .map_err(|_| INACCESSIBLE)?;
            let refreshed = (self.register)(Ready {
                shared,
                staged,
                report: json,
            })?;
            report.reopen_for_changes = (self.refresh)().is_err() || !refreshed;
            Ok(MigrationState::Done(report))
        })();
        if result.is_ok() || self.store.undo_interrupted_import() {
            let _ = copy::clear(&stage);
        }
        result
    }
}

struct Progress {
    admission: Arc<Admission>,
    publish: Publish,
    last: Mutex<Instant>,
}
impl Progress {
    fn new(cx: &Context) -> Arc<Self> {
        Arc::new(Self {
            admission: cx.admission.clone(),
            publish: cx.publish.clone(),
            last: Mutex::new(Instant::now()),
        })
    }
    fn tick(&self) -> Result<()> {
        if self.admission.phase.load(Ordering::Acquire) != COPYING {
            return Err(CANCELLED);
        }
        let mut last = self.last.lock().map_err(|_| FAILED)?;
        if last.elapsed() > Duration::from_secs(300) {
            return Err("The copy stopped making progress.");
        }
        *last = Instant::now();
        Ok(())
    }
    fn show(&self, part: MigrationPart, completed: u64, total: Option<u64>) -> Result<()> {
        self.tick()?;
        self.publish
            .send_replace(Arc::new(MigrationState::Bringing {
                can_cancel: true,
                part,
                completed,
                total,
            }));
        Ok(())
    }
    fn callback(self: &Arc<Self>) -> zephium_store::ImportProgress {
        let this = self.clone();
        Arc::new(move || this.tick().is_ok())
    }
}
