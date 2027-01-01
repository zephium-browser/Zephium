//! A copy of every database before a newer build changes one of them, for an
//! app that many builds go on with. The newest few stay.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::backup::{Backup, StepResult};
use zephium_core::ids::ProfileId;

use super::{filesystem, store_lock, StoreOpenError};
use crate::migrations::{self, Migration};

const COPIES: &str = "before-upgrade";
const PART: &str = ".part";
const KEPT: usize = 3;
/// A copy is for an upgrade that went wrong, which shows before long.
const DAYS: u128 = 14;
/// What stays free on the disk beside the copy.
const SPARE: u64 = 2 << 30;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BeforeUpgrade {
    /// This build changes none of them, or there are none yet.
    Nothing,
    Copied,
    /// They are as they were, and will be changed without a copy.
    NoRoom,
    /// A newer build wrote one of them. This one must not open any.
    Newer,
}

fn io(error: io::Error) -> StoreOpenError {
    StoreOpenError::Lock(error)
}

/// Every database there is below `root`, with the version this build makes it.
fn databases(root: &Path) -> io::Result<Vec<(PathBuf, i64)>> {
    let last = |steps: &[Migration]| steps.last().map_or(0, |step| step.version);
    let mut found = vec![(PathBuf::from("meta.sqlite"), last(migrations::META))];
    for (folder, kind, version) in [
        ("", "profile-", last(migrations::PROFILE)),
        ("product", "product-", migrations::LATEST),
    ] {
        let entries = match fs::read_dir(root.join(folder)) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            entries => entries?,
        };
        for entry in entries {
            let name = entry?.file_name();
            let id = name.to_str().and_then(|name| {
                let id = name.strip_prefix(kind)?.strip_suffix(".sqlite")?;
                ProfileId::parse(id)
            });
            if id.is_some() {
                found.push((Path::new(folder).join(name), version));
            }
        }
    }
    found.retain(|(path, _)| root.join(path).is_file());
    Ok(found)
}

/// Call it while nothing of `root` is open. `free` is what the disk has left.
pub fn copy_before_upgrade(root: &Path, free: u64) -> Result<BeforeUpgrade, StoreOpenError> {
    let root = fs::canonicalize(root).map_err(io)?;
    let _lock = store_lock::acquire(&root)?;
    let databases = databases(&root).map_err(io)?;
    let mut older = false;
    for (path, latest) in &databases {
        let db = filesystem::read_only(&root.join(path))?;
        let version: i64 = db.pragma_query_value(None, "user_version", |row| row.get(0))?;
        if version > *latest {
            return Ok(BeforeUpgrade::Newer);
        }
        older |= version < *latest;
    }
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    let now = now.map_or(0, |since| since.as_millis());
    let copies = root.join(COPIES);
    tidy(&copies, now);
    if !older {
        return Ok(BeforeUpgrade::Nothing);
    }
    let size = |path: PathBuf| fs::metadata(path).map_or(0, |file| file.len());
    let size: u64 = databases
        .iter()
        .map(|(path, _)| {
            let path = root.join(path);
            size(path.with_extension("sqlite-wal")) + size(path)
        })
        .sum();
    if free < size.saturating_add(SPARE) {
        return Ok(BeforeUpgrade::NoRoom);
    }
    folder(&copies).map_err(io)?;
    let part = copies.join(format!("{now}{PART}"));
    folder(&part).map_err(io)?;
    for (path, _) in &databases {
        let to = part.join(path);
        if let Some(parent) = to.parent() {
            folder(parent).map_err(io)?;
        }
        copy(&root.join(path), &to)?;
    }
    fs::rename(&part, part.with_extension("")).map_err(io)?;
    tidy(&copies, now);
    Ok(BeforeUpgrade::Copied)
}

/// With what still lies in its log, and able to stand alone.
fn copy(from: &Path, to: &Path) -> rusqlite::Result<()> {
    let from = filesystem::read_only(from)?;
    let mut to = filesystem::open_database(to)?;
    if !matches!(Backup::new(&from, &mut to)?.step(-1)?, StepResult::Done) {
        return Err(rusqlite::Error::InvalidQuery);
    }
    to.execute_batch("PRAGMA journal_mode=DELETE;")?;
    to.close().map_err(|(_, error)| error)
}

/// The newest few stay, for a while. What can't go now goes at a later start.
fn tidy(copies: &Path, now: u128) {
    if let Err(error) = keep_newest(copies, now) {
        eprintln!("store: an old copy before an upgrade stays: {error}");
    }
}

fn keep_newest(copies: &Path, now: u128) -> io::Result<()> {
    let mut whole = Vec::new();
    let entries = match fs::read_dir(copies) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        entries => entries?,
    };
    for entry in entries {
        let entry = entry?;
        let name = entry.file_name();
        let name = name.to_str().unwrap_or_default();
        if let Ok(when) = name.parse::<u128>() {
            whole.push((when, entry.path()));
        } else if name.ends_with(PART) {
            // Never finished.
            fs::remove_dir_all(entry.path())?;
        }
    }
    whole.sort_unstable();
    let many = whole.len().saturating_sub(KEPT);
    let old = |when: u128| now.saturating_sub(when) > DAYS * 24 * 60 * 60 * 1000;
    for (n, (when, path)) in whole.into_iter().enumerate() {
        if n < many || old(when) {
            fs::remove_dir_all(path)?;
        }
    }
    Ok(())
}

/// All of them, for what was erased here is still in there.
pub(crate) fn forget(root: &Path) -> bool {
    match fs::remove_dir_all(root.join(COPIES)) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => {
            eprintln!("store: the copies before an upgrade stay: {error}");
            false
        }
        _ => true,
    }
}

/// Only this account can look into it.
fn folder(path: &Path) -> io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt as _;
        builder.mode(0o700);
    }
    builder.create(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::Connection;

    fn version(path: &Path) -> i64 {
        let db = Connection::open(path).unwrap();
        db.pragma_query_value(None, "user_version", |row| row.get(0))
            .unwrap()
    }
    fn copies(root: &Path) -> Vec<PathBuf> {
        let Ok(all) = fs::read_dir(root.join(COPIES)) else {
            return Vec::new();
        };
        let mut all: Vec<_> = all.map(|entry| entry.unwrap().path()).collect();
        all.sort();
        all
    }

    #[test]
    fn an_older_database_is_copied_whole_and_three_copies_stay() {
        let base = tempfile::tempdir().unwrap();
        let root = base.path().canonicalize().unwrap();
        assert_eq!(
            copy_before_upgrade(&root, u64::MAX).unwrap(),
            BeforeUpgrade::Nothing
        );
        let id = ProfileId::generate();
        let profile = PathBuf::from(format!("profile-{id}.sqlite"));
        let product = PathBuf::from(format!("product/product-{id}.sqlite"));
        fs::create_dir(root.join("product")).unwrap();
        let mut held = Vec::new();
        for path in [Path::new("meta.sqlite"), &profile, &product] {
            let db = Connection::open(root.join(path)).unwrap();
            db.execute_batch(
                "PRAGMA journal_mode=WAL; CREATE TABLE t(v); INSERT INTO t VALUES('kept');
                 PRAGMA user_version=1;",
            )
            .unwrap();
            // Left open, so that all of it still lies in the log.
            held.push(db);
        }
        assert_eq!(
            copy_before_upgrade(&root, 1 << 20).unwrap(),
            BeforeUpgrade::NoRoom
        );
        assert!(copies(&root).is_empty());
        for old in ["7.part", "7"] {
            fs::create_dir_all(root.join(COPIES).join(old)).unwrap();
        }
        assert_eq!(
            copy_before_upgrade(&root, 1 << 20).unwrap(),
            BeforeUpgrade::NoRoom
        );
        assert!(copies(&root).is_empty());
        for _ in 0..5 {
            assert_eq!(
                copy_before_upgrade(&root, u64::MAX).unwrap(),
                BeforeUpgrade::Copied
            );
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        let copies = copies(&root);
        assert_eq!(copies.len(), KEPT);
        for path in [Path::new("meta.sqlite"), &profile, &product] {
            let db = Connection::open(copies[2].join(path)).unwrap();
            let said: String = db.query_row("SELECT v FROM t", [], |r| r.get(0)).unwrap();
            assert_eq!(said, "kept");
            assert_eq!(version(&copies[2].join(path)), 1);
        }
        assert!(forget(&root) && forget(&root));
        assert!(!root.join(COPIES).exists() && root.join(&product).exists());
    }

    #[test]
    fn what_an_upgrade_changes_is_there_as_it_was() {
        let base = tempfile::tempdir().unwrap();
        let root = base.path().canonicalize().unwrap();
        let id = ProfileId::generate();
        drop(crate::SqliteStore::open(&root).unwrap());
        folder(&root.join("product")).unwrap();
        let path = PathBuf::from(format!("product/product-{id}.sqlite"));
        let mut db = filesystem::open_database(&root.join(&path)).unwrap();
        let tx = db.transaction().unwrap();
        crate::migrations::product_prefix(&tx).unwrap();
        tx.execute_batch(include_str!("product/schema.sql"))
            .unwrap();
        tx.execute("INSERT INTO product VALUES(?1,0)", [id.to_string()])
            .unwrap();
        tx.execute_batch(include_str!("product/retire.sql"))
            .unwrap();
        tx.pragma_update(None, "user_version", 56).unwrap();
        tx.commit().unwrap();
        drop(db);
        assert_eq!(
            copy_before_upgrade(&root, u64::MAX).unwrap(),
            BeforeUpgrade::Copied
        );
        drop(crate::ProductStore::open(&root.join("product"), id, None).unwrap());
        assert_eq!(version(&root.join(&path)), migrations::LATEST);
        assert_eq!(version(&copies(&root)[0].join(&path)), 56);
        assert_eq!(
            copy_before_upgrade(&root, u64::MAX).unwrap(),
            BeforeUpgrade::Nothing
        );
    }

    #[test]
    fn a_newer_database_is_told_and_nothing_changes() {
        let base = tempfile::tempdir().unwrap();
        let root = base.path().canonicalize().unwrap();
        let id = ProfileId::generate();
        drop(crate::SqliteStore::open(&root).unwrap());
        let path = root.join(format!("profile-{id}.sqlite"));
        let db = Connection::open(&path).unwrap();
        db.execute_batch("CREATE TABLE later(v); PRAGMA user_version=10000;")
            .unwrap();
        drop(db);
        let read = || {
            let files = ["meta.sqlite".into(), format!("profile-{id}.sqlite")];
            files.map(|file| fs::read(root.join(file)).unwrap())
        };
        let before = read();
        assert_eq!(
            copy_before_upgrade(&root, u64::MAX).unwrap(),
            BeforeUpgrade::Newer
        );
        assert_eq!(read(), before);
        assert!(copies(&root).is_empty());
    }

    #[test]
    fn what_is_open_is_left_alone() {
        let base = tempfile::tempdir().unwrap();
        let _open = crate::SqliteStore::open(base.path()).unwrap();
        assert!(matches!(
            copy_before_upgrade(base.path(), u64::MAX),
            Err(StoreOpenError::AlreadyOpen)
        ));
    }
}
