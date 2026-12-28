//! The registry is the visibility boundary. A durable list of unclaimed files
//! precedes the moves and disappears in the transaction that claims them.
use super::*;
use rusqlite::{Error::InvalidQuery, Result, Transaction};
use std::{fs, path::Path};

pub const IMPORT_REPORT: &str = "migration.report";
const MOVING: &str = "migration.moving";
const SELECTED: &str = "profile.selected";

pub struct ImportPlan {
    pub current: ProfileId,
    pub staged: StagedProfiles,
    pub default_apps: &'static [(&'static str, &'static str)],
    pub report: String,
}

fn paths(id: ProfileId) -> [PathBuf; 4] {
    [
        format!("profile-{id}.sqlite").into(),
        format!("product/product-{id}.sqlite").into(),
        format!("product/media/{id}").into(),
        format!("notes/{id}").into(),
    ]
}

impl StagedProfiles {
    /// Review must catch a collision even when no profile claims the files.
    /// The final moves still refuse replacement if a file appears later.
    pub fn destination_clear(&self, root: &Path) -> bool {
        let missing = |path: &Path| {
            path.symlink_metadata()
                .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
        };
        for sub in ["product", "product/media", "notes"] {
            let folder = root.join(sub);
            if !missing(&folder) && !folder.canonicalize().is_ok_and(|p| p == folder) {
                return false;
            }
        }
        self.profiles().iter().all(|profile| {
            paths(profile.id).iter().enumerate().all(|(i, rel)| {
                let file = root.join(rel);
                missing(&file)
                    && (i >= 2
                        || ["sqlite-wal", "sqlite-shm", "sqlite-journal"]
                            .iter()
                            .all(|ext| missing(&file.with_extension(ext))))
            })
        })
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Unclaimed {
    id: ProfileId,
    files: Vec<Option<filesystem::FileIdentity>>,
}

impl Unclaimed {
    fn capture(ready: &Path, id: ProfileId) -> Result<Self> {
        let mut files = vec![None; 4];
        for (i, path) in paths(id).iter().enumerate() {
            let from = ready.join(path);
            if i >= 2 && !io(from.try_exists())? {
                continue;
            }
            if i < 2 && io(from.with_extension("sqlite-wal").try_exists())? {
                return Err(InvalidQuery);
            }
            files[i] = Some(filesystem::import_identity(&from, i >= 2).ok_or(InvalidQuery)?);
        }
        Ok(Self { id, files })
    }

    fn transfer(&self, from: &Path, to: &Path, undo: bool) -> Result<()> {
        // Previous builds journalled just the two databases and media.
        if !(3..=4).contains(&self.files.len()) {
            return Err(InvalidQuery);
        }
        if self.files.len() == 4 {
            for root in [from, to] {
                let notes = root.join("notes");
                if io(notes.canonicalize())? != notes {
                    return Err(InvalidQuery);
                }
            }
        }
        for (i, rel) in paths(self.id).iter().enumerate() {
            let Some(&Some(expected)) = self.files.get(i) else {
                continue;
            };
            let src = from.join(rel);
            let dst = to.join(rel);
            if undo && filesystem::import_identity(&dst, i >= 2) == Some(expected) {
                continue;
            }
            if filesystem::import_identity(&src, i >= 2) != Some(expected) {
                return Err(InvalidQuery);
            }
            move_new(&src, &dst)?;
        }
        Ok(())
    }
}

fn io<T>(r: std::io::Result<T>) -> Result<T> {
    r.map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))
}

pub(super) fn move_new(from: &Path, to: &Path) -> Result<()> {
    #[cfg(target_os = "macos")]
    {
        use std::{ffi::CString, os::unix::ffi::OsStrExt};
        let path = |p: &Path| CString::new(p.as_os_str().as_bytes()).map_err(|_| InvalidQuery);
        let (from, to) = (path(from)?, path(to)?);
        // SAFETY: both paths are live C strings. RENAME_EXCL never clobbers a destination.
        if unsafe { libc::renamex_np(from.as_ptr(), to.as_ptr(), libc::RENAME_EXCL) } != 0 {
            return io(Err(std::io::Error::last_os_error()));
        }
        Ok(())
    }
    #[cfg(windows)]
    {
        use windows::{
            core::HSTRING,
            Win32::Storage::FileSystem::{MoveFileExW, MOVEFILE_WRITE_THROUGH},
        };
        // SAFETY: these native strings live through the synchronous move.
        unsafe {
            MoveFileExW(
                &HSTRING::from(from),
                &HSTRING::from(to),
                MOVEFILE_WRITE_THROUGH,
            )
        }
        .map_err(|_| InvalidQuery)
    }
}

fn sync_dirs(root: &Path) -> Result<()> {
    #[cfg(unix)]
    for dir in [
        root.to_owned(),
        root.join("product"),
        root.join("product/media"),
    ] {
        io(fs::File::open(dir).and_then(|f| f.sync_all()))?;
    }
    #[cfg(unix)]
    if io(root.join("notes").try_exists())? {
        io(fs::File::open(root.join("notes")).and_then(|f| f.sync_all()))?;
    }
    #[cfg(windows)]
    let _ = root;
    Ok(())
}

impl Hub {
    pub(crate) fn undo_import(&mut self) -> Result<()> {
        use zephium_core::ports::store::AppSettingReadback::*;
        let raw = match self.app_setting_readback(MOVING) {
            Missing => return Ok(()),
            Value(s) => s,
            Unavailable => return Err(InvalidQuery),
        };
        let pending: Vec<Unclaimed> = serde_json::from_str(&raw).map_err(|_| InvalidQuery)?;
        let root = self.dir.as_ref().ok_or(InvalidQuery)?;
        let ready = root.join(".carry-stage/ready");
        if pending.len() > MAX_SESSION_PROFILES
            || self.recovery_required.is_some()
            || pending.iter().any(|p| self.knows(p.id))
            || self
                .profile_deletion_journal_entries()?
                .iter()
                .any(|d| pending.iter().any(|p| p.id == d.profile))
            || io(ready.canonicalize())? != ready
        {
            return Err(InvalidQuery);
        }
        for entry in pending {
            filesystem::product_artifacts(root, entry.id)?;
            filesystem::product_artifacts(&ready, entry.id)?;
            entry.transfer(root, &ready, true)?;
        }
        sync_dirs(root)?;
        sync_dirs(&ready)?;
        self.meta
            .execute("DELETE FROM settings WHERE key=?1", [MOVING])?;
        Ok(())
    }

    pub(crate) fn publish_import(
        &mut self,
        plan: ImportPlan,
        reserve: impl FnOnce(HashSet<String>) -> bool,
    ) -> Result<()> {
        let root = self.dir.clone().ok_or(InvalidQuery)?;
        let ready = root.join(".carry-stage/ready");
        if io(ready.canonicalize())? != ready
            || !plan.staged.destination_clear(&root)
            || plan.report.len() > 4096
            || !self.knows(plan.current)
        {
            return Err(InvalidQuery);
        }
        let mut state = self.load()?.ok_or(InvalidQuery)?;
        let StagedProfiles {
            profiles,
            selected,
            mut keys,
        } = plan.staged;
        if profiles.is_empty()
            || !state.items.is_empty()
            || !state.spaces.is_empty()
            || state.profiles.len() + profiles.len() > MAX_SESSION_PROFILES
        {
            return Err(InvalidQuery);
        }
        let mut ids = Vec::new();
        for mut p in profiles {
            if self.knows(p.id) {
                return Err(InvalidQuery);
            }
            ids.push(p.id);
            p.kind = ProfileKind::Named;
            state.profiles.push(p);
        }
        let prepared = self.prepare_session(&state)?;
        self.validate_session_transition(&prepared.registry)?;
        let active = selected.filter(|id| ids.contains(id)).unwrap_or(ids[0]);
        keys.extend([MOVING.into(), IMPORT_REPORT.into(), SELECTED.into()]);
        if !reserve(keys) {
            return Err(InvalidQuery);
        }
        for dir in [&root, &ready] {
            for media in [dir.join("product/media"), dir.join("notes")] {
                if !io(media.try_exists())? {
                    io(fs::create_dir(&media))?;
                }
                if io(media.canonicalize())? != media {
                    return Err(InvalidQuery);
                }
            }
        }
        let mut pending = Vec::new();
        for &id in &ids {
            if io(root
                .join(format!("profile-{id}.sqlite-journal"))
                .try_exists())?
            {
                return Err(InvalidQuery);
            }
            pending.push(Unclaimed::capture(&ready, id)?);
        }
        // The journal must never outlive the paths needed to undo its moves.
        sync_dirs(&ready)?;
        #[cfg(unix)]
        io(fs::File::open(root.join(".carry-stage")).and_then(|f| f.sync_all()))?;
        sync_dirs(&root)?;
        let journal = serde_json::to_string(&pending).map_err(|_| InvalidQuery)?;
        if journal.len() > MAX_SETTING_VALUE_BYTES {
            return Err(InvalidQuery);
        }
        self.meta.execute(
            "INSERT INTO settings(key,value) VALUES(?1,?2)",
            params![MOVING, journal],
        )?;
        for entry in pending {
            entry.transfer(&ready, &root, false)?;
        }
        sync_dirs(&root)?;
        let select = self
            .app_setting(SELECTED)
            .is_none_or(|s| ProfileId::parse(&s) == Some(plan.current))
            && self
                .empty_for_import(plan.current, plan.default_apps)
                .unwrap_or(false);
        let meta = ready.join("meta.sqlite");
        if !regular_file_exists(&meta)? {
            return Err(InvalidQuery);
        }
        self.meta.execute(
            "ATTACH DATABASE ? AS carried",
            [meta.to_str().ok_or(InvalidQuery)?],
        )?;
        let result = self.commit_session_with(prepared, None, |tx| {
            merge(tx, &ids, &plan.report, select.then_some(active))
        });
        let _ = self.meta.execute_batch("DETACH DATABASE carried");
        // A maintenance checkpoint may have failed after the commit.
        if ids.iter().all(|id| self.knows(*id)) {
            Ok(())
        } else {
            result
        }
    }

    fn empty_for_import(&mut self, id: ProfileId, default_apps: &[(&str, &str)]) -> Result<bool> {
        let product = self
            .dir
            .as_ref()
            .ok_or(InvalidQuery)?
            .join(format!("product/product-{id}.sqlite"));
        let db = filesystem::read_only(&product)?;
        let made = db.prepare("SELECT 1 WHERE EXISTS(SELECT 1 FROM cards)
            OR EXISTS(SELECT 1 FROM workspaces WHERE day IS NULL)
            OR EXISTS(SELECT 1 FROM user_resources) OR EXISTS(SELECT 1 FROM workflows)
            OR EXISTS(SELECT 1 FROM runs) OR EXISTS(SELECT 1 FROM field_drafts)
            OR EXISTS(SELECT 1 FROM skills) OR EXISTS(SELECT 1 FROM knowledge_details)
            OR EXISTS(SELECT 1 FROM outside_runs) OR EXISTS(SELECT 1 FROM card_groups)
            OR (SELECT count(*) FROM spaces)>1
            OR EXISTS(SELECT 1 FROM spaces WHERE name<>'Personal' OR context<>'' OR look<>'{}' OR removed<>0)")?.exists([])?;
        if made
            || self
                .profile_conn(id)?
                .prepare(
                    "SELECT 1 WHERE EXISTS(SELECT 1 FROM bookmarks)
            OR EXISTS(SELECT 1 FROM history) OR EXISTS(SELECT 1 FROM downloads)",
                )?
                .exists([])?
        {
            return Ok(false);
        }
        let mut apps = db.prepare("SELECT title,url,position FROM apps ORDER BY position")?;
        let mut rows = apps.query([])?;
        let mut n = 0;
        while let Some(row) = rows.next()? {
            if default_apps.get(n) != Some(&(row.get_ref(0)?.as_str()?, row.get_ref(1)?.as_str()?))
                || row.get::<_, usize>(2)? != n
            {
                return Ok(false);
            }
            n += 1;
        }
        // None: the first start asks for them, and nobody has chosen yet.
        Ok(n == 0 || n == default_apps.len())
    }
}

fn merge(
    tx: &Transaction<'_>,
    ids: &[ProfileId],
    report: &str,
    selected: Option<ProfileId>,
) -> Result<()> {
    for id in ids {
        tx.execute(
            "INSERT OR REPLACE INTO settings SELECT key,value FROM carried.settings WHERE key=?1",
            [BrowserImport::extension_key(*id)],
        )?;
        tx.execute("INSERT OR REPLACE INTO profile_blocker_settings SELECT * FROM carried.profile_blocker_settings WHERE profile_id=?1",[id.to_string()])?;
        tx.execute("INSERT OR REPLACE INTO profile_blocker_sites SELECT * FROM carried.profile_blocker_sites WHERE profile_id=?1",[id.to_string()])?;
        tx.execute(
            "INSERT INTO profile_avatars SELECT * FROM carried.profile_avatars WHERE profile_id=?1",
            [id.to_string()],
        )?;
    }
    for key in zephium_core::preferences::KEYS
        .iter()
        .copied()
        .chain(["keymap"])
    {
        tx.execute("INSERT INTO settings SELECT key,value FROM carried.settings WHERE key=?1 ON CONFLICT(key) DO NOTHING",[key])?;
    }
    if let Some(id) = selected {
        tx.execute(
            "INSERT OR REPLACE INTO settings(key,value) VALUES(?1,?2)",
            params![SELECTED, id.to_string()],
        )?;
    }
    tx.execute("DELETE FROM settings WHERE key=?1", [MOVING])?;
    tx.execute(
        "INSERT OR REPLACE INTO settings(key,value) VALUES(?1,?2)",
        params![IMPORT_REPORT, report],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ProductStore;
    #[test]
    fn failed_registry_commit_leaves_only_recoverable_unclaimed_files() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        let current = ProfileId::generate();
        let incoming = ProfileId::generate();
        let state = |id| SessionState {
            profiles: vec![PersistedProfile {
                id,
                name: "Personal".into(),
                kind: ProfileKind::Named,
            }],
            ..Default::default()
        };
        let mut live = Hub::open(root.clone()).unwrap();
        live.save(&state(current)).unwrap();
        let ready = root.join(".carry-stage/ready");
        fs::create_dir_all(ready.join("product")).unwrap();
        fs::create_dir_all(root.join("product")).unwrap();
        ProductStore::open(&root.join("product"), current, None).unwrap();
        let mut staged = Hub::open(ready.clone()).unwrap();
        staged.save(&state(incoming)).unwrap();
        ProductStore::open(&ready.join("product"), incoming, None).unwrap();
        staged.profile_conn(incoming).unwrap();
        staged.set_app_setting("zoom.default", "125").unwrap();
        let note = format!("notes/{incoming}/Notes/Folder/One.md");
        fs::create_dir_all(ready.join(&note).parent().unwrap()).unwrap();
        fs::write(ready.join(&note), "keep").unwrap();
        drop(staged);
        live.meta
            .execute_batch(
                "CREATE TEMP TRIGGER fail_report BEFORE INSERT ON settings
             WHEN new.key='migration.report' BEGIN SELECT RAISE(ABORT,'interrupted'); END",
            )
            .unwrap();
        let plan = ImportPlan {
            current,
            default_apps: &[],
            report: "{}".into(),
            staged: StagedProfiles {
                profiles: state(incoming).profiles,
                selected: None,
                keys: HashSet::from(["zoom.default".into()]),
            },
        };
        assert!(live.publish_import(plan, |_| true).is_err());
        assert!(root.join(&note).exists());
        assert!(root.join(paths(incoming)[0].as_path()).exists());
        drop(live);
        let mut reopened = Hub::open(root.clone()).unwrap();
        assert_eq!(reopened.load().unwrap().unwrap(), state(current));
        for key in ["zoom.default", SELECTED, IMPORT_REPORT] {
            assert_eq!(reopened.app_setting(key), None);
        }
        let browser = &paths(incoming)[0];
        move_new(&root.join(browser), &ready.join(browser)).unwrap();
        drop(reopened);
        let mut reopened = Hub::open(root.clone()).unwrap();
        reopened.undo_import().unwrap();
        reopened.undo_import().unwrap();
        assert_eq!(fs::read_to_string(ready.join(note)).unwrap(), "keep");
        for rel in &paths(incoming)[..2] {
            assert!(ready.join(rel).is_file());
            assert!(!root.join(rel).exists());
        }
        assert!(root.join(&paths(current)[1]).is_file());
        assert!(reopened.app_setting(MOVING).is_none());
    }
}
