use super::*;
use std::fs::File;
use std::io::{Read, Write};
use zephium_core::{
    product::*,
    session::{PersistedKind, SessionState},
};
use zephium_store::{CanvasEdit, ProductStore, StoreOpenError};

const SPACE: &str = "Free up some disk space before bringing over your profiles.";
const LIMIT: &str = "The previous profile is too large to bring over safely.";

pub(super) fn clear(stage: &Path) -> Result<()> {
    if !stage.try_exists().map_err(|_| FAILED)? {
        return Ok(());
    }
    directory(stage)?;
    for item in fs::read_dir(stage).map_err(|_| FAILED)? {
        let item = item.map_err(|_| FAILED)?;
        if item.file_name() != "copy" && item.file_name() != "ready" {
            return Err(FAILED);
        }
        directory(&item.path())?;
    }
    fs::remove_dir_all(stage).map_err(|_| FAILED)
}

#[cfg(target_os = "macos")]
pub(crate) fn free(root: &Path) -> Result<u64> {
    use std::{ffi::CString, mem::MaybeUninit, os::unix::ffi::OsStrExt};
    let path = CString::new(root.as_os_str().as_bytes()).map_err(|_| FAILED)?;
    let mut stat = MaybeUninit::<libc::statfs>::uninit();
    // SAFETY: the terminated path and output buffer live through statfs.
    let stat = unsafe {
        if libc::statfs(path.as_ptr(), stat.as_mut_ptr()) != 0 {
            return Err(FAILED);
        }
        stat.assume_init()
    };
    Ok(stat.f_bavail.saturating_mul(u64::from(stat.f_bsize)))
}
#[cfg(windows)]
pub(crate) fn free(root: &Path) -> Result<u64> {
    use windows::{core::HSTRING, Win32::Storage::FileSystem::GetDiskFreeSpaceExW};
    let mut available = 0;
    // SAFETY: valid directory and caller-owned output for this call.
    unsafe { GetDiskFreeSpaceExW(&HSTRING::from(root), Some(&mut available), None, None) }
        .map_err(|_| FAILED)?;
    Ok(available)
}

#[derive(Default)]
struct Notebook {
    notes: usize,
    attachments: usize,
    outside_library: usize,
}

struct Copy<'a> {
    progress: &'a Progress,
    files: u64,
    bytes: u64,
    total: Option<u64>,
    last: Instant,
    hidden: usize,
    temporary_saves: usize,
    unsupported_names: usize,
    stamp: u64,
    files_by_profile: BTreeMap<ProfileId, Notebook>,
}
impl<'a> Copy<'a> {
    fn new(progress: &'a Progress, total: Option<u64>) -> Self {
        Self {
            progress,
            files: 0,
            bytes: 0,
            total,
            last: Instant::now(),
            hidden: 0,
            temporary_saves: 0,
            unsupported_names: 0,
            stamp: 0,
            files_by_profile: BTreeMap::new(),
        }
    }
    fn tick(&mut self) -> Result<()> {
        self.progress.tick()?;
        self.files += 1;
        if self.files > 100_000 {
            return Err(LIMIT);
        }
        if self.total.is_none() && self.last.elapsed() >= Duration::from_millis(100) {
            self.progress
                .show(MigrationPart::CheckFiles, self.files, None)?;
            self.last = Instant::now();
        }
        Ok(())
    }
    fn file(&mut self, from: &Path, to: &Path, note: bool) -> Result<()> {
        let meta = from.symlink_metadata().map_err(|_| FAILED)?;
        if !meta.is_file() {
            return Err(FAILED);
        }
        // Directory iteration order is unspecified. Compare the set of file
        // names, sizes and write times when we reacquire the 1.0 lock.
        use std::hash::{DefaultHasher, Hash, Hasher};
        let len = meta.len();
        let mut hash = DefaultHasher::new();
        (from, len, meta.modified().map_err(|_| FAILED)?).hash(&mut hash);
        self.stamp ^= hash.finish();
        let end = self
            .bytes
            .checked_add(len)
            .filter(|n| *n <= 8 << 30)
            .ok_or(LIMIT)?;
        let Some(total) = self.total else {
            self.bytes = end;
            return Ok(());
        };
        if end > total {
            return Err("The previous profile changed during the copy.");
        }
        let mut file = open(from)?;
        let mut out = File::create_new(to).map_err(|_| FAILED)?;
        let mut buf = [0; 64 << 10];
        loop {
            self.progress.tick()?;
            let n = file.read(&mut buf).map_err(|_| FAILED)?;
            if n == 0 {
                break;
            }
            self.bytes += n as u64;
            if self.bytes > end {
                return Err(FAILED);
            }
            out.write_all(&buf[..n]).map_err(|_| SPACE)?;
            if self.last.elapsed() >= Duration::from_millis(100) {
                self.progress
                    .show(MigrationPart::CopyBytes, self.bytes, Some(total))?;
                self.last = Instant::now();
            }
        }
        if note {
            out.set_modified(meta.modified().map_err(|_| FAILED)?)
                .map_err(|_| FAILED)?;
            out.sync_all().map_err(|_| SPACE)?;
        }
        if self.bytes != end {
            return Err(FAILED);
        }
        Ok(())
    }

    fn scan(&mut self, source: &Path, copy: &Path) -> Result<()> {
        let mut meta = false;
        for entry in fs::read_dir(source).map_err(|_| FAILED)? {
            self.tick()?;
            let path = entry.map_err(|_| FAILED)?.path();
            let Some(name) = path.file_name().and_then(|s| s.to_str()) else {
                continue;
            };
            let base = name
                .strip_suffix("-wal")
                .or_else(|| name.strip_suffix("-journal"))
                .unwrap_or(name);
            if base == "meta.sqlite"
                || base
                    .strip_prefix("profile-")
                    .and_then(|s| s.strip_suffix(".sqlite"))
                    .and_then(ProfileId::parse)
                    .is_some()
            {
                // Opening a truncated database as a fresh profile would
                // publish an empty history and permanently consume the retry.
                if base == name && path.symlink_metadata().map_err(|_| FAILED)?.len() == 0 {
                    return Err(FAILED);
                }
                if self.total.is_some() && base != name {
                    let main = source.join(base).symlink_metadata().map_err(|_| FAILED)?;
                    if !main.is_file() || main.len() == 0 {
                        return Err(FAILED);
                    }
                }
                self.file(&path, &copy.join(name), false)?;
                meta |= name == "meta.sqlite";
            }
        }
        if !meta {
            return Err(FAILED);
        }
        for name in ["media", "notes"] {
            let folder = source.join(name);
            if !folder.try_exists().map_err(|_| FAILED)? {
                continue;
            }
            directory(&folder)?;
            let target = copy.join(name);
            if self.total.is_some() {
                fs::create_dir(&target).map_err(|_| FAILED)?;
            }
            for item in fs::read_dir(folder).map_err(|_| FAILED)? {
                self.tick()?;
                let item = item.map_err(|_| FAILED)?;
                let Some(id) = ProfileId::parse(&item.file_name().to_string_lossy()) else {
                    continue;
                };
                directory(&item.path())?;
                let dir = target.join(item.file_name());
                if self.total.is_some() {
                    fs::create_dir(&dir).map_err(|_| FAILED)?;
                }
                if name == "notes" {
                    let notes = item.path().join("Notes");
                    if notes.try_exists().map_err(|_| FAILED)? {
                        self.notes(id, &notes, &dir.join("Notes"), "", 0)?;
                        for file in ["index.sqlite", "index.sqlite-wal", "index.sqlite-journal"] {
                            let path = item.path().join(file);
                            if path.try_exists().map_err(|_| FAILED)? {
                                self.file(&path, &dir.join(file), false)?;
                            }
                        }
                    }
                } else {
                    for blob in fs::read_dir(item.path()).map_err(|_| FAILED)? {
                        self.tick()?;
                        let blob = blob.map_err(|_| FAILED)?;
                        let name = blob.file_name();
                        if name.len() == 64
                            && name
                                .to_string_lossy()
                                .bytes()
                                .all(|b| b.is_ascii_hexdigit())
                        {
                            self.file(&blob.path(), &dir.join(name), false)?;
                        }
                    }
                }
            }
        }
        if self.total.is_some_and(|total| total != self.bytes) {
            return Err("The previous profile changed during the copy.");
        }
        Ok(())
    }

    fn notes(
        &mut self,
        id: ProfileId,
        root: &Path,
        to: &Path,
        prefix: &str,
        depth: u8,
    ) -> Result<()> {
        directory(root)?;
        if depth > 32 {
            return Err(LIMIT);
        }
        if self.total.is_some() {
            fs::create_dir(to).map_err(|_| FAILED)?;
        }
        for item in fs::read_dir(root).map_err(|_| FAILED)? {
            self.tick()?;
            let item = item.map_err(|_| FAILED)?;
            let name = item.file_name();
            let Some(text) = name.to_str() else {
                self.unsupported_names += 1;
                continue;
            };
            if text.ends_with(".zephium-save") {
                self.temporary_saves += 1;
                continue;
            }
            if text.starts_with('.') && !(depth == 0 && name == ".trash") {
                self.hidden += 1;
                continue;
            }
            if text.contains(['\\', ':']) || text.chars().any(char::is_control) {
                self.unsupported_names += 1;
                continue;
            }
            let path = item.path();
            let target = to.join(&name);
            if item.file_type().map_err(|_| FAILED)?.is_dir() {
                self.notes(id, &path, &target, &format!("{prefix}{text}/"), depth + 1)?;
            } else {
                self.file(&path, &target, true)?;
                let counts = self.files_by_profile.entry(id).or_default();
                if path
                    .extension()
                    .is_some_and(|s| s.eq_ignore_ascii_case("md"))
                {
                    if zephium_product::valid_note_path(&format!("{prefix}{text}")) {
                        counts.notes += 1;
                    } else {
                        counts.outside_library += 1;
                    }
                } else {
                    counts.attachments += 1;
                }
            }
        }
        #[cfg(unix)]
        if self.total.is_some() {
            File::open(to)
                .and_then(|f| f.sync_all())
                .map_err(|_| SPACE)?;
        }
        Ok(())
    }
}

pub(super) fn build(
    source: &Path,
    stage: &Path,
    progress: &Arc<Progress>,
) -> Result<(SavedMigration, zephium_store::StagedProfiles, Option<File>)> {
    directory(source)?;
    let lock = zephium_store::lock_legacy_store(source).map_err(|e| match e {
        StoreOpenError::AlreadyOpen => BUSY,
        _ => INACCESSIBLE,
    })?;
    let identity = zephium_store::legacy_directory_id(source).ok_or(INACCESSIBLE)?;
    let copy = stage.join("copy");
    let ready = stage.join("ready");
    for path in [stage, &copy, &ready, &ready.join("product")] {
        ProfileDirectory::private(path.to_owned()).map_err(|_| FAILED)?;
    }
    let mut scan = Copy::new(progress, None);
    scan.scan(source, &copy)?;
    // Snapshot, browser and product files, plus conversion journal and small-file overhead.
    if free(stage)? < scan.bytes * 4 + scan.files * 4096 + (64 << 20) {
        return Err(SPACE);
    }
    progress.show(MigrationPart::CopyBytes, 0, Some(scan.bytes))?;
    let mut transfer = Copy::new(progress, Some(scan.bytes));
    transfer.scan(source, &copy)?;
    let original_lists = extension_lists(source, progress)?;
    drop(lock);
    progress.show(MigrationPart::ReadProfiles, 0, None)?;
    let serialized = original_lists
        .iter()
        .filter_map(|(&id, list)| {
            let list = list.as_ref().filter(|l| !l.is_empty())?;
            Some(serde_json::to_string(list).map(|s| (id, s)))
        })
        .collect::<std::result::Result<BTreeMap<_, _>, _>>()
        .map_err(|_| FAILED)?;
    let zephium_store::BrowserImport {
        display,
        staged,
        state,
        visits,
        bookmarks,
        notes,
        downloads,
        unfinished,
        skipped_downloads,
        scripts,
        download_preferences,
        skipped_settings,
    } = zephium_store::import_browser(&copy, &ready, progress.callback(), &serialized, |i, n| {
        let _ = progress.show(MigrationPart::Browser, i as u64, Some(n as u64));
    })
    .map_err(|_| FAILED)?;
    let mut report = Migration {
        source_id: Some(identity.clone()),
        visits,
        bookmarks,
        notes,
        profiles: state.profiles.len(),
        spaces: state.spaces.len(),
        downloads,
        unfinished,
        skipped_downloads,
        scripts,
        download_preferences,
        skipped_settings,
        rich_notes: notes,
        closed: state.recently_closed.len(),
        splits: usize::from(state.splits.is_some()),
        hidden: transfer.hidden,
        temporary_saves: transfer.temporary_saves,
        unsupported_names: transfer.unsupported_names,
        ..Default::default()
    };
    for item in &state.items {
        match item.kind {
            PersistedKind::Tab { .. } => report.pages += 1,
            PersistedKind::BrowserTab { .. } => report.skipped_pages += 1,
            PersistedKind::Folder { .. } => report.folders += 1,
        }
    }
    fs::create_dir(ready.join("notes")).map_err(|_| FAILED)?;
    for (i, p) in state.profiles.iter().enumerate() {
        match original_lists.get(&p.id) {
            Some(Some(list)) => {
                report.extensions_to_reinstall += list.len();
                report.extensions.insert(p.id, list.clone());
            }
            Some(None) => report.unreadable_lists += 1,
            None => {}
        }
        progress.show(
            MigrationPart::Workspaces,
            i as u64,
            Some(report.profiles as u64),
        )?;
        let mut product = ProductStore::open_with_progress(
            &ready.join("product"),
            p.id,
            Some(&copy),
            progress.callback(),
        )
        .map_err(|_| FAILED)?;
        let folder = copy.join("notes").join(p.id.to_string());
        if folder.try_exists().map_err(|_| FAILED)? {
            let target = ready.join("notes").join(p.id.to_string());
            fs::create_dir(&target).map_err(|_| FAILED)?;
            if folder.join("Notes").try_exists().map_err(|_| FAILED)? {
                fs::rename(folder.join("Notes"), target.join("Notes")).map_err(|_| FAILED)?;
            }
            let files = transfer.files_by_profile.remove(&p.id).unwrap_or_default();
            report.attachments += files.attachments;
            report.outside_library += files.outside_library;
            let before = report.notes;
            import_notes(&mut product, &state, p.id, &ready, &mut report, progress)?;
            let indexed = files.notes.min(zephium_core::notes::MAX_NOTES);
            if report.notes - before != indexed {
                return Err(FAILED);
            }
            report.over_limit += files.notes - indexed;
            #[cfg(unix)]
            File::open(target)
                .and_then(|f| f.sync_all())
                .map_err(|_| SPACE)?;
        }
        report.rounds += product.carry_activity(&copy, &state).map_err(|_| FAILED)?;
    }
    for files in transfer.files_by_profile.into_values() {
        report.skipped_notes += files.notes + files.outside_library;
        report.deleted_attachments += files.attachments;
    }
    // Discard the raw snapshot (including records deliberately not imported)
    // before making any profile visible.
    fs::remove_dir_all(copy).map_err(|_| FAILED)?;
    let saved = SavedMigration {
        local_sites: 0,
        report,
        imported: state.profiles.iter().map(|p| p.id).collect(),
        display,
    };
    let lock = zephium_store::lock_legacy_store(source).map_err(|_| BUSY)?;
    let mut current = Copy::new(progress, None);
    current.scan(source, stage)?;
    if zephium_store::legacy_directory_id(source).as_ref() != Some(&identity)
        || current.stamp != transfer.stamp
        || current.files != transfer.files
        || extension_lists(source, progress)? != original_lists
    {
        return Err("Zephium 1.0 changed during the copy. Review your profiles again.");
    }
    Ok((saved, staged, lock))
}

fn extension_lists(
    source: &Path,
    progress: &Progress,
) -> Result<BTreeMap<ProfileId, Option<Vec<PreviousExtension>>>> {
    #[derive(serde::Deserialize)]
    struct Registry {
        extensions: Vec<Registration>,
    }
    #[derive(serde::Deserialize)]
    struct Registration {
        id: zephium_webext::ExtensionId,
        #[serde(default)]
        name: String,
        #[serde(default)]
        sideloaded: bool,
    }
    let mut lists = BTreeMap::new();
    let base = source.join("webext");
    let profiles = base.join("profiles");
    for folder in [&base, &profiles] {
        if !folder.try_exists().map_err(|_| FAILED)? {
            return Ok(lists);
        }
        directory(folder)?;
    }
    for (n, file) in fs::read_dir(profiles).map_err(|_| FAILED)?.enumerate() {
        if n >= 1024 {
            return Err(LIMIT);
        }
        progress.tick()?;
        let file = file.map_err(|_| FAILED)?;
        let Some(id) = file
            .file_name()
            .to_str()
            .and_then(|s| s.strip_suffix(".json"))
            .and_then(ProfileId::parse)
        else {
            continue;
        };
        let list = read_file(&file.path(), 1 << 20)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Registry>(&bytes).ok())
            .filter(|r| {
                r.extensions.len() <= zephium_core::extensions::MAX_EXTENSION_INSTALLS_PER_PROFILE
            })
            .map(|registry| {
                let mut seen = std::collections::HashSet::new();
                registry
                    .extensions
                    .into_iter()
                    .filter(|e| seen.insert(e.id.clone()))
                    .map(|e| {
                        let name = e
                            .name
                            .chars()
                            .filter(|c| !c.is_control())
                            .take(80)
                            .collect();
                        PreviousExtension {
                            id: e.id,
                            name,
                            sideloaded: e.sideloaded,
                        }
                    })
                    .collect()
            });
        lists.insert(id, list);
    }
    Ok(lists)
}

pub(super) fn directory(path: &Path) -> Result<()> {
    let m = path.symlink_metadata().map_err(|_| FAILED)?;
    if !m.is_dir() {
        return Err(FAILED);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if m.file_attributes() & 0x400 != 0 {
            return Err(FAILED);
        }
    }
    Ok(())
}
fn open(path: &Path) -> Result<File> {
    let mut options = File::options();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.custom_flags(0x00200000);
    }
    let file = options.open(path).map_err(|_| FAILED)?;
    let m = file.metadata().map_err(|_| FAILED)?;
    if !m.is_file() {
        return Err(FAILED);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if m.nlink() != 1
            || m.uid()
                != fs::metadata(path.parent().ok_or(FAILED)?)
                    .map_err(|_| FAILED)?
                    .uid()
        {
            return Err(FAILED);
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::io::AsRawHandle;
        use windows::Win32::{
            Foundation::HANDLE,
            Storage::FileSystem::{
                GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION,
                FILE_ATTRIBUTE_REPARSE_POINT,
            },
        };
        let mut info = BY_HANDLE_FILE_INFORMATION::default();
        // SAFETY: the open file and the output buffer live through the call.
        unsafe { GetFileInformationByHandle(HANDLE(file.as_raw_handle()), &mut info) }
            .map_err(|_| FAILED)?;
        if info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 || info.nNumberOfLinks != 1 {
            return Err(FAILED);
        }
    }
    Ok(file)
}
fn read_file(path: &Path, limit: u64) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    open(path)?
        .take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| FAILED)?;
    if bytes.len() as u64 > limit {
        return Err(FAILED);
    }
    Ok(bytes)
}
fn import_notes(
    product: &mut ProductStore,
    state: &SessionState,
    id: ProfileId,
    root: &Path,
    report: &mut Migration,
    progress: &Progress,
) -> Result<()> {
    let day = zephium_workflows::Clock::local_minute()
        .map_err(|_| FAILED)?
        .0;
    let mut scope = Scope {
        profile: id,
        space: state
            .spaces
            .iter()
            .find(|s| s.profile == id)
            .map_or_else(SpaceId::generate, |s| s.id),
        workspace: None,
    };
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|_| FAILED)?
        .as_millis() as i64;
    let mut rev = 0;
    progress.show(MigrationPart::Notes, report.notes as u64, None)?;
    // Keep a screen of references on the canvas. Notes holds the full library.
    let mut cards = Vec::new();
    let mut imported = 0;
    let index = root
        .with_file_name("copy")
        .join("notes")
        .join(id.to_string())
        .join("index.sqlite");
    let mut last = Instant::now();
    let damaged =
        zephium_product::index_import(root, &index, id, now, |note, title, editable, trashed| {
            imported += 1;
            if !editable {
                report.read_only += 1;
            }
            if editable && !trashed && cards.len() < 32 {
                let title: String = title
                    .chars()
                    .filter(|c| !c.is_control())
                    .take(240)
                    .collect();
                if !title.trim().is_empty() {
                    cards.push((note, title));
                }
            }
            if last.elapsed() >= Duration::from_millis(100) {
                last = Instant::now();
                return progress
                    .show(MigrationPart::Notes, (report.notes + imported) as u64, None)
                    .is_ok();
            }
            progress.tick().is_ok()
        })
        .map_err(|_| FAILED)?;
    report.damaged_indexes += usize::from(damaged);
    for (note, title) in cards {
        progress.tick()?;
        if scope.workspace.is_none() {
            if !state.spaces.iter().any(|s| s.profile == id) {
                rev = product
                    .apply(
                        scope,
                        rev,
                        day,
                        now,
                        Intent::SaveSpace(Space {
                            id: scope.space,
                            name: "Personal".into(),
                            order: 0,
                            look: Default::default(),
                            context: String::new(),
                        }),
                    )
                    .map_err(|_| FAILED)?
                    .revision;
            }
            let op = product
                .apply(
                    scope,
                    rev,
                    day,
                    now,
                    Intent::CreateWorkspace("Imported notes".into()),
                )
                .map_err(|_| FAILED)?;
            scope.workspace = op.workspace;
            rev = op.revision;
        }
        match product.edit(
            scope,
            rev,
            day,
            now,
            CanvasEdit::FileNote(note, title, true),
        ) {
            Ok(op) => {
                rev = op.revision;
            }
            Err(Error::Invalid) => return Err(FAILED),
            // Capacity includes SQLITE_FULL. Never commit a partial import
            // and then refuse a second attempt after space is freed.
            Err(Error::Capacity) => return Err(SPACE),
            _ => return Err(FAILED),
        }
    }
    report.notes += imported;
    Ok(())
}

#[cfg(test)]
#[test]
fn legacy_snapshot_rejects_multiple_links_to_the_same_file() {
    let (dir, _keep) = ProfileDirectory::throwaway().unwrap();
    let original = dir.path.join("original");
    let alias = dir.path.join("meta.sqlite");
    fs::write(&original, b"unchanged").unwrap();
    fs::hard_link(&original, &alias).unwrap();
    assert!(open(&alias).is_err());
    assert_eq!(fs::read(&original).unwrap(), b"unchanged");
}

#[cfg(test)]
#[test]
fn the_locked_snapshot_refuses_a_source_that_grew_or_shrank_after_preflight() {
    let (dir, _keep) = ProfileDirectory::throwaway().unwrap();
    let source = dir.path.join("legacy");
    fs::create_dir(&source).unwrap();
    File::create_new(source.join(".store-lock")).unwrap();
    let progress = Progress {
        admission: Arc::new(Admission::default()),
        publish: watch::channel(Arc::new(MigrationState::Available)).0,
        last: Mutex::new(Instant::now()),
    };
    progress.admission.phase.store(COPYING, Ordering::Release);
    let meta = source.join("meta.sqlite");
    for changed in [b"new".as_slice(), b"longer than before"] {
        let copy = dir.path.join(changed.len().to_string());
        fs::create_dir(&copy).unwrap();
        fs::write(&meta, b"before").unwrap();
        let mut scan = Copy::new(&progress, None);
        scan.scan(&source, &copy).unwrap();

        fs::write(&meta, changed).unwrap();
        let _lock = zephium_store::lock_legacy_store(&source).unwrap();
        assert_eq!(
            Copy::new(&progress, Some(scan.bytes)).scan(&source, &copy),
            Err("The previous profile changed during the copy.")
        );
        assert_eq!(fs::read(&meta).unwrap(), changed);
    }
}

#[test]
fn a_full_destination_does_not_turn_into_a_skipped_note() {
    let (dir, _keep) = ProfileDirectory::throwaway().unwrap();
    let id = ProfileId::generate();
    let ready = dir.path.join("ready");
    let notes = ready.join("notes").join(id.to_string()).join("Notes");
    fs::create_dir_all(&notes).unwrap();
    fs::write(notes.join("one.md"), "bring me over").unwrap();
    let mut store = ProductStore::open(&dir.path, id, None).unwrap();
    let db = rusqlite::Connection::open(dir.path.join(format!("product-{id}.sqlite"))).unwrap();
    db.execute_batch(
        "CREATE TRIGGER full BEFORE INSERT ON user_resources
        BEGIN SELECT RAISE(ABORT,'capacity'); END;",
    )
    .unwrap();
    let progress = Progress {
        admission: Arc::new(Admission::default()),
        publish: watch::channel(Arc::new(MigrationState::Available)).0,
        last: Mutex::new(Instant::now()),
    };
    progress.admission.phase.store(COPYING, Ordering::Release);
    let mut report = Migration::default();
    assert_eq!(
        import_notes(
            &mut store,
            &SessionState::default(),
            id,
            &ready,
            &mut report,
            &progress
        ),
        Err(SPACE)
    );
    assert_eq!((report.notes, report.skipped_notes), (0, 0));
}
