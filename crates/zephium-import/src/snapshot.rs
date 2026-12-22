//! Only SQLite's private copy can replay journals. Refuse a live snapshot
//! if the database or either recovery file changed during the transfer.

use std::{fs, io::Read, path::Path};

use rusqlite::{Connection, OpenFlags};
use tempfile::TempDir;

use crate::ImportError;

pub(crate) struct Snapshot {
    pub(crate) conn: Connection,
    _dir: TempDir,
}

fn stamp(path: &Path) -> Result<Option<(u64, std::time::SystemTime)>, ImportError> {
    let meta = match path.symlink_metadata() {
        Ok(meta) => meta,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    fingerprint(&meta).map(Some)
}

fn fingerprint(meta: &fs::Metadata) -> Result<(u64, std::time::SystemTime), ImportError> {
    if !meta.is_file() {
        return Err(ImportError::Unreadable);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return Err(ImportError::Unreadable);
        }
    }
    Ok((meta.len(), meta.modified()?))
}

pub(crate) fn open(path: &Path) -> Result<Snapshot, ImportError> {
    let mut builder = tempfile::Builder::new();
    builder.prefix("zephium-import-");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        builder.permissions(fs::Permissions::from_mode(0o700));
    }
    let dir = builder.tempdir()?;
    let files = ["", "-wal", "-journal"].map(|suffix| {
        let mut source = path.as_os_str().to_owned();
        source.push(suffix);
        (
            std::path::PathBuf::from(source),
            dir.path().join(format!("snapshot.sqlite{suffix}")),
        )
    });
    let before = files
        .iter()
        .map(|(p, _)| stamp(p))
        .collect::<Result<Vec<_>, _>>()?;
    if before[0].is_none() {
        return Err(ImportError::Missing);
    }
    let mut left = 8_u64 << 30;
    for ((source, target), stamp) in files.iter().zip(&before) {
        let Some((size, _)) = *stamp else { continue };
        left = left.checked_sub(size).ok_or(ImportError::Unreadable)?;
        let mut options = fs::File::options();
        options.read(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            options.custom_flags(0x0020_0000); // FILE_FLAG_OPEN_REPARSE_POINT
        }
        let source = options.open(source)?;
        if Some(fingerprint(&source.metadata()?)?) != *stamp {
            return Err(ImportError::Busy);
        }
        let mut input = source.take(size + 1);
        let mut out = fs::File::create_new(target)?;
        if std::io::copy(&mut input, &mut out)? != size {
            return Err(ImportError::Busy);
        }
    }
    for ((source, _), old) in files.iter().zip(before) {
        if stamp(source)? != old {
            return Err(ImportError::Busy);
        }
    }
    let conn = Connection::open_with_flags(
        &files[0].1,
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    conn.execute_batch("PRAGMA trusted_schema=OFF; PRAGMA query_only=ON;")?;
    Ok(Snapshot { conn, _dir: dir })
}

#[test]
fn snapshot_reads_committed_wal_without_changing_the_source() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("History");
    let source = Connection::open(&path).unwrap();
    source
        .execute_batch(
            "PRAGMA journal_mode=WAL; CREATE TABLE visits(id); INSERT INTO visits VALUES(1);",
        )
        .unwrap();
    let bytes = || ["History", "History-wal"].map(|p| fs::read(dir.path().join(p)).unwrap());
    let before = bytes();
    let snapshot = open(&path).unwrap();
    assert_eq!(
        snapshot
            .conn
            .query_row("SELECT id FROM visits", [], |row| row.get::<_, i64>(0))
            .unwrap(),
        1
    );
    assert!(snapshot.conn.execute("DELETE FROM visits", []).is_err());
    drop(snapshot);
    assert!(bytes() == before);
    drop(source);
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&path, dir.path().join("History-wal")).unwrap();
        assert!(matches!(open(&path), Err(ImportError::Unreadable)));
    }
}
