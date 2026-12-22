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
fn free(root: &Path) -> Result<u64> {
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
fn free(root: &Path) -> Result<u64> {
    use windows::{core::HSTRING, Win32::Storage::FileSystem::GetDiskFreeSpaceExW};
    let mut available = 0;
    // SAFETY: valid directory and caller-owned output for this call.
    unsafe { GetDiskFreeSpaceExW(&HSTRING::from(root), Some(&mut available), None, None) }
        .map_err(|_| FAILED)?;
    Ok(available)
}

struct Copy<'a> {
    progress: &'a Progress,
    files: u64,
    bytes: u64,
    total: Option<u64>,
    last: Instant,
    skipped_notes: usize,
}
impl<'a> Copy<'a> {
    fn new(progress: &'a Progress, total: Option<u64>) -> Self {
        Self {
            progress,
            files: 0,
            bytes: 0,
            total,
            last: Instant::now(),
            skipped_notes: 0,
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
        let len = meta.len();
        if note && len > 64 << 10 {
            self.skipped_notes += 1;
            return Ok(());
        }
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
            out.write_all(&buf[..n]).map_err(|_| FAILED)?;
            if self.last.elapsed() >= Duration::from_millis(100) {
                self.progress
                    .show(MigrationPart::CopyBytes, self.bytes, Some(total))?;
                self.last = Instant::now();
            }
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
                if ProfileId::parse(&item.file_name().to_string_lossy()).is_none() {
                    continue;
                }
                directory(&item.path())?;
                let dir = target.join(item.file_name());
                if self.total.is_some() {
                    fs::create_dir(&dir).map_err(|_| FAILED)?;
                }
                if name == "notes" {
                    let notes = item.path().join("Notes");
                    if notes.try_exists().map_err(|_| FAILED)? {
                        self.notes(&notes, &dir, 0)?;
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

    // Only the text becomes a note. Numeric names keep untrusted paths out of staging.
    fn notes(&mut self, root: &Path, to: &Path, depth: u8) -> Result<()> {
        directory(root)?;
        if depth > 32 {
            return Err(LIMIT);
        }
        for item in fs::read_dir(root).map_err(|_| FAILED)? {
            self.tick()?;
            let item = item.map_err(|_| FAILED)?;
            if item.file_name().to_string_lossy().starts_with('.') {
                continue;
            }
            let path = item.path();
            if item.file_type().map_err(|_| FAILED)?.is_dir() {
                self.notes(&path, to, depth + 1)?;
            } else if path
                .extension()
                .is_some_and(|s| s.eq_ignore_ascii_case("md"))
            {
                self.file(&path, &to.join(format!("{}.md", self.files)), true)?;
            }
        }
        Ok(())
    }
}

pub(super) fn build(
    source: &Path,
    stage: &Path,
    progress: &Arc<Progress>,
) -> Result<(SavedMigration, zephium_store::StagedProfiles)> {
    directory(source)?;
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
    let extensions = {
        let _lock = zephium_store::lock_legacy_store(source).map_err(|e| match e {
            StoreOpenError::AlreadyOpen => BUSY,
            _ => "Open Zephium 1.0 once and close it so the copy can be checked.",
        })?;
        transfer.scan(source, &copy)?;
        extension_counts(source, progress)?
    };
    progress.show(MigrationPart::ReadProfiles, 0, None)?;
    let zephium_store::BrowserImport {
        display,
        staged,
        state,
        visits,
        bookmarks,
        notes,
    } = zephium_store::import_browser(&copy, &ready, progress.callback(), |i, n| {
        let _ = progress.show(MigrationPart::Browser, i as u64, Some(n as u64));
    })
    .map_err(|_| FAILED)?;
    let mut report = Migration {
        visits,
        bookmarks,
        notes,
        profiles: state.profiles.len(),
        spaces: state.spaces.len(),
        skipped_notes: transfer.skipped_notes,
        ..Default::default()
    };
    for item in &state.items {
        match item.kind {
            PersistedKind::Tab { .. } => report.pages += 1,
            PersistedKind::BrowserTab { .. } => report.skipped_pages += 1,
            PersistedKind::Folder { .. } => {}
        }
    }
    for (i, p) in state.profiles.iter().enumerate() {
        report.extensions_to_reinstall += extensions.get(&p.id).copied().unwrap_or_default();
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
            import_notes(&mut product, &state, p.id, &folder, &mut report, progress)?;
        }
    }
    // Discard the raw snapshot (including records deliberately not imported)
    // before making any profile visible.
    fs::remove_dir_all(copy).map_err(|_| FAILED)?;
    let saved = SavedMigration {
        report,
        imported: state.profiles.iter().map(|p| p.id).collect(),
        display,
    };
    Ok((saved, staged))
}

fn extension_counts(
    source: &Path,
    progress: &Progress,
) -> Result<std::collections::HashMap<ProfileId, usize>> {
    #[derive(serde::Deserialize)]
    struct Registry {
        extensions: Vec<Registration>,
    }
    #[derive(serde::Deserialize)]
    struct Registration {
        id: zephium_webext::ExtensionId,
    }
    let mut counts = std::collections::HashMap::new();
    let base = source.join("webext");
    let profiles = base.join("profiles");
    if directory(&base).is_err() || directory(&profiles).is_err() {
        return Ok(counts);
    }
    let Ok(files) = fs::read_dir(profiles) else {
        return Ok(counts);
    };
    for file in files
        .take(zephium_core::session::MAX_SESSION_PROFILES)
        .flatten()
    {
        progress.tick()?;
        let path = file.path();
        let Some(id) = path
            .file_name()
            .and_then(|f| f.to_str())
            .and_then(|s| s.strip_suffix(".json"))
            .and_then(ProfileId::parse)
        else {
            continue;
        };
        if let Ok(bytes) = read_file(&path, 1 << 20)
            && let Ok(registry) = serde_json::from_slice::<Registry>(&bytes)
            && registry.extensions.len()
                <= zephium_core::extensions::MAX_EXTENSION_INSTALLS_PER_PROFILE
        {
            let installed: std::collections::HashSet<_> =
                registry.extensions.into_iter().map(|e| e.id).collect();
            counts.insert(id, installed.len());
        }
    }
    Ok(counts)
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
    for (i, file) in fs::read_dir(root).map_err(|_| FAILED)?.enumerate() {
        progress.tick()?;
        if i % 32 == 0 {
            progress.show(MigrationPart::Notes, report.notes as u64, None)?;
        }
        let path = file.map_err(|_| FAILED)?.path();
        let Some(text) = String::from_utf8(read_file(&path, 64 << 10)?)
            .ok()
            .filter(|s| !s.contains('\0'))
        else {
            report.skipped_notes += 1;
            continue;
        };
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
        match product.edit(scope, rev, day, now, CanvasEdit::Note { note: None, text }) {
            Ok(op) => {
                rev = op.revision;
                report.notes += 1
            }
            Err(Error::Invalid) => report.skipped_notes += 1,
            // Capacity includes SQLITE_FULL. Never commit a partial import
            // and then refuse a second attempt after space is freed.
            Err(Error::Capacity) => return Err(SPACE),
            _ => return Err(FAILED),
        }
    }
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
    let notes = dir.path.join("notes");
    fs::create_dir(&notes).unwrap();
    fs::write(notes.join("one.md"), "bring me over").unwrap();
    let id = ProfileId::generate();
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
            &notes,
            &mut report,
            &progress
        ),
        Err(SPACE)
    );
    assert_eq!((report.notes, report.skipped_notes), (0, 0));
}
