//! First installed launch only. The original is never passed to SQLite.
//! A single directory rename publishes all profiles and their product databases.
use crate::{
    owner::{Owner, Result},
    ProfileDirectory,
};
use std::{
    fs::{self, File},
    io::Read,
    path::{Path, PathBuf},
    time::Instant,
};
use zephium_core::{
    product::*,
    session::{PersistedKind, SessionState},
};
use zephium_store::{CanvasEdit, ProductStore};

#[derive(Default, Clone, serde::Serialize, serde::Deserialize)]
pub struct Migration {
    pub profiles: usize,
    pub visits: usize,
    pub bookmarks: usize,
    pub spaces: usize,
    pub pages: usize,
    pub notes: usize,
    pub skipped_notes: usize,
    pub skipped_pages: usize,
}
impl Migration {
    pub fn exclusions(&self) -> &'static str {
        "Passwords and passkeys stay with the system. Site sessions, system-managed permissions, extensions, downloads, internal pages, closed pages and split layouts stay in the previous version."
    }
}
pub enum MigrationAsk {
    FirstStart,
}
pub type MigrationOwner = Owner<MigrationAsk, Option<Migration>>;
const FAILED: &str = "Couldn’t bring over the previous profile. Your original data is unchanged.";
const BUSY: &str = "Close the previous version of Zephium before bringing over your profile.";
const REPORT: &str = "migration.json";

pub(crate) async fn installed(
    dir: ProfileDirectory,
) -> anyhow::Result<(ProfileDirectory, Option<Migration>)> {
    if dir.temporary
        || cfg!(debug_assertions)
        || dir.path.file_name() != Some(std::ffi::OsStr::new("app.zephium.two"))
    {
        return Ok((dir, None));
    }
    #[cfg(target_os = "macos")]
    let legacy = dir.path.with_file_name("app.zephium");
    #[cfg(windows)]
    let legacy = PathBuf::from(std::env::var_os("APPDATA").ok_or_else(|| anyhow::anyhow!(FAILED))?)
        .join("app.zephium");
    let owner = first_start(dir.path.clone(), legacy);
    owner
        .ask(MigrationAsk::FirstStart)
        .map_err(anyhow::Error::msg)?
        .await?
        .map_err(anyhow::Error::msg)?;
    let report = owner.latest().value.as_ref().clone();
    owner.drain().await;
    if report.is_some() {
        let path = dir.path.join("imported");
        return Ok((
            tokio::task::spawn_blocking(move || ProfileDirectory::open(path)).await??,
            report,
        ));
    }
    Ok((dir, None))
}
fn first_start(root: PathBuf, source: PathBuf) -> MigrationOwner {
    Owner::new(None, move |MigrationAsk::FirstStart, _| run(&root, &source))
}
fn run(root: &Path, source: &Path) -> Result<Option<Migration>> {
    let _destination = zephium_store::lock_import_destination(root)
        .map_err(|_| "Another window may be bringing over this profile.")?;
    let dest = root.join("imported");
    if root.join("meta.sqlite").try_exists().map_err(|_| FAILED)? {
        return Ok(None);
    }
    if dest.try_exists().map_err(|_| FAILED)? {
        directory(&dest)?;
        let bytes = read_file(&dest.join(REPORT), 4096)?;
        return serde_json::from_slice(&bytes).map(Some).map_err(|_| FAILED);
    }
    if !source.try_exists().map_err(|_| FAILED)? {
        return Ok(None);
    }
    directory(source)?;
    if !source
        .join("meta.sqlite")
        .try_exists()
        .map_err(|_| FAILED)?
    {
        return Ok(None);
    }
    let _lock = zephium_store::lock_legacy_store(source).map_err(|_| BUSY)?;
    let stage = root.join(".carry-stage");
    if stage.try_exists().map_err(|_| FAILED)? {
        directory(&stage)?;
        for entry in fs::read_dir(&stage).map_err(|_| FAILED)? {
            let item = entry.map_err(|_| FAILED)?;
            if item.file_name() != "copy" && item.file_name() != "ready" {
                return Err(FAILED);
            }
            directory(&item.path())?;
        }
        fs::remove_dir_all(&stage).map_err(|_| FAILED)?;
    }
    ProfileDirectory::private(stage.clone()).map_err(|_| FAILED)?;
    let result = build(source, &stage);
    let report = match result {
        Ok(report) => report,
        Err(e) => {
            let _ = fs::remove_dir_all(&stage);
            return Err(e);
        }
    };
    fs::rename(stage.join("ready"), dest).map_err(|_| FAILED)?;
    #[cfg(unix)]
    File::open(root)
        .and_then(|f| f.sync_all())
        .map_err(|_| FAILED)?;
    let _ = fs::remove_dir(&stage);
    Ok(Some(report))
}

fn build(source: &Path, stage: &Path) -> Result<Migration> {
    let copy = stage.join("copy");
    let ready = stage.join("ready");
    for path in [&copy, &ready, &ready.join("product")] {
        ProfileDirectory::private(path.to_owned()).map_err(|_| FAILED)?;
    }
    let mut budget = Budget {
        files: 100_000,
        bytes: 8 << 30,
        start: Instant::now(),
    };
    let mut meta = false;
    for entry in fs::read_dir(source).map_err(|_| FAILED)?.take(100_001) {
        budget.tick()?;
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
            budget.copy(&path, &copy.join(name))?;
            meta |= name == "meta.sqlite";
        }
    }
    if !meta {
        return Err(FAILED);
    }
    let media = source.join("media");
    if media.try_exists().map_err(|_| FAILED)? {
        copy_media(&media, &copy.join("media"), &mut budget)?
    }
    let zephium_store::BrowserImport {
        state,
        visits,
        bookmarks,
        notes,
    } = zephium_store::import_browser(&copy, &ready).map_err(|_| FAILED)?;
    let mut report = Migration {
        visits,
        bookmarks,
        notes,
        profiles: state.profiles.len(),
        spaces: state.spaces.len(),
        ..Default::default()
    };
    for item in &state.items {
        match item.kind {
            PersistedKind::Tab { .. } => report.pages += 1,
            PersistedKind::BrowserTab { .. } => report.skipped_pages += 1,
            PersistedKind::Folder { .. } => {}
        }
    }
    for p in &state.profiles {
        budget.tick()?;
        let mut product =
            ProductStore::open(&ready.join("product"), p.id, Some(&copy)).map_err(|_| FAILED)?;
        let folder = source.join("notes");
        let profile = folder.join(p.id.to_string());
        let notes = profile.join("Notes");
        for path in [&folder, &profile, &notes] {
            if !path.try_exists().map_err(|_| FAILED)? {
                break;
            }
            directory(path)?;
        }
        if notes.try_exists().map_err(|_| FAILED)? {
            import_notes(&mut product, &state, p.id, &notes, &mut report, &mut budget)?;
        }
    }
    fs::remove_dir_all(copy).map_err(|_| FAILED)?;
    let file = File::create_new(ready.join(REPORT)).map_err(|_| FAILED)?;
    serde_json::to_writer(&file, &report).map_err(|_| FAILED)?;
    file.sync_all().map_err(|_| FAILED)?;
    Ok(report)
}

fn directory(path: &Path) -> Result<()> {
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
        use std::os::windows::fs::MetadataExt;
        if m.file_attributes() & 0x400 != 0 {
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
struct Budget {
    files: usize,
    bytes: u64,
    start: Instant,
}
impl Budget {
    fn tick(&mut self) -> Result<()> {
        self.files = self.files.checked_sub(1).ok_or(FAILED)?;
        if self.start.elapsed().as_secs() > 300 {
            return Err("The import took too long. Your original profile is unchanged.");
        }
        Ok(())
    }
    fn copy(&mut self, from: &Path, to: &Path) -> Result<()> {
        let file = open(from)?;
        let length = file.metadata().map_err(|_| FAILED)?.len();
        self.bytes = self.bytes.checked_sub(length).ok_or(FAILED)?;
        let mut out = File::create_new(to).map_err(|_| FAILED)?;
        if std::io::copy(&mut file.take(length + 1), &mut out).map_err(|_| FAILED)? != length {
            return Err(FAILED);
        }
        out.sync_all().map_err(|_| FAILED)
    }
}
fn copy_media(root: &Path, dest: &Path, budget: &mut Budget) -> Result<()> {
    directory(root)?;
    fs::create_dir(dest).map_err(|_| FAILED)?;
    for item in fs::read_dir(root).map_err(|_| FAILED)? {
        budget.tick()?;
        let item = item.map_err(|_| FAILED)?;
        if ProfileId::parse(&item.file_name().to_string_lossy()).is_none() {
            continue;
        }
        directory(&item.path())?;
        let dir = dest.join(item.file_name());
        fs::create_dir(&dir).map_err(|_| FAILED)?;
        for blob in fs::read_dir(item.path()).map_err(|_| FAILED)? {
            budget.tick()?;
            let blob = blob.map_err(|_| FAILED)?;
            let name = blob.file_name();
            if name.len() == 64
                && name
                    .to_string_lossy()
                    .bytes()
                    .all(|b| b.is_ascii_hexdigit())
            {
                budget.copy(&blob.path(), &dir.join(name))?
            }
        }
    }
    Ok(())
}

fn import_notes(
    product: &mut ProductStore,
    state: &SessionState,
    id: ProfileId,
    root: &Path,
    report: &mut Migration,
    budget: &mut Budget,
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
    let mut dirs = vec![(root.to_owned(), 0)];
    while let Some((folder, depth)) = dirs.pop() {
        for file in fs::read_dir(folder).map_err(|_| FAILED)? {
            budget.tick()?;
            let path = file.map_err(|_| FAILED)?.path();
            if path
                .file_name()
                .is_none_or(|s| s.to_string_lossy().starts_with('.'))
            {
                continue;
            }
            if directory(&path).is_ok() {
                if depth >= 32 {
                    return Err(FAILED);
                }
                dirs.push((path, depth + 1));
                continue;
            }
            if !path
                .extension()
                .is_some_and(|s| s.eq_ignore_ascii_case("md"))
            {
                continue;
            }
            let Some(text) = read_file(&path, 64 << 10)
                .ok()
                .and_then(|bytes| String::from_utf8(bytes).ok())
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
                Err(Error::Invalid | Error::Capacity) => report.skipped_notes += 1,
                _ => return Err(FAILED),
            }
        }
    }
    Ok(())
}
#[cfg(test)]
mod tests;
