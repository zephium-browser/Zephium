//! Steps shared by HTTP and FTP downloads: choosing the destination, creating the part file,
//! and finalizing (fsync, size check, checksum, atomic rename).

use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use crate::checksum;
use crate::encoding;
use crate::error::EngineError;
use crate::filename::{self, numbered_name, part_path_for};
use crate::job::{JobShared, StopReason};
use crate::progress::{Completed, DownloadEvent, DownloadState};
use crate::request::{ConflictPolicy, Destination, DownloadRequest, ExpectedChecksum};
use crate::resume::ResumeState;
use crate::segmented::supervisor::Outcome;
use crate::segmented::writer::Writer;
use crate::storage;

/// The chosen paths and the created part file.
pub(crate) struct Prepared {
    pub final_path: PathBuf,
    pub part_path: PathBuf,
    pub file: File,
}

/// Picks the final path for `name` according to the conflict policy, checks free space and
/// creates (and pre-allocates) the part file. With `fixed` the paths of a previous run are
/// reused (restart of a non-resumable download).
pub(crate) fn prepare_destination(
    dest: &Destination,
    suggested_name: &str,
    suffix: &str,
    size: Option<u64>,
    fixed: Option<&Path>,
) -> Result<Prepared, EngineError> {
    let io_err = |e: std::io::Error| EngineError::from_io(&e, size.unwrap_or(0));
    if let Some(final_path) = fixed {
        let dir = final_path
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_default();
        std::fs::create_dir_all(&dir).map_err(io_err)?;
        storage::check_free_space(&dir, size.unwrap_or(0))?;
        let part_path = part_path_for(final_path, suffix);
        let file = storage::create_part_file(&part_path, size, false).map_err(io_err)?;
        return Ok(Prepared {
            final_path: final_path.to_path_buf(),
            part_path,
            file,
        });
    }
    std::fs::create_dir_all(&dest.dir).map_err(io_err)?;
    storage::check_free_space(&dest.dir, size.unwrap_or(0))?;
    let name = match &dest.file_name {
        Some(n) if !n.trim().is_empty() => filename::sanitize(n),
        _ => suggested_name.to_string(),
    };
    match dest.conflict {
        ConflictPolicy::Overwrite => {
            let final_path = dest.dir.join(&name);
            let part_path = part_path_for(&final_path, suffix);
            let file = storage::create_part_file(&part_path, size, false).map_err(io_err)?;
            Ok(Prepared {
                final_path,
                part_path,
                file,
            })
        }
        ConflictPolicy::Fail => {
            let final_path = dest.dir.join(&name);
            let part_path = part_path_for(&final_path, suffix);
            if final_path.exists() {
                return Err(EngineError::FileExists { path: final_path });
            }
            let file = storage::create_part_file(&part_path, size, true).map_err(|e| {
                if e.kind() == std::io::ErrorKind::AlreadyExists {
                    EngineError::FileExists {
                        path: part_path.clone(),
                    }
                } else {
                    io_err(e)
                }
            })?;
            Ok(Prepared {
                final_path,
                part_path,
                file,
            })
        }
        ConflictPolicy::Rename => {
            // `create_new` on the part file claims the name atomically even when several
            // downloads pick the same name at the same moment.
            for _ in 0..64 {
                let final_path = filename::unique_path(&dest.dir, &name, suffix, false)
                    .ok_or_else(|| EngineError::FileExists {
                        path: dest.dir.join(&name),
                    })?;
                let part_path = part_path_for(&final_path, suffix);
                match storage::create_part_file(&part_path, size, true) {
                    Ok(file) => {
                        return Ok(Prepared {
                            final_path,
                            part_path,
                            file,
                        });
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                    Err(e) => return Err(io_err(e)),
                }
            }
            Err(EngineError::FileExists {
                path: dest.dir.join(&name),
            })
        }
    }
}

/// Moves the finished part file into place according to the conflict policy. Returns the path
/// actually used.
fn place_file(
    part: &Path,
    final_path: &Path,
    conflict: ConflictPolicy,
) -> Result<PathBuf, EngineError> {
    let io = |e: std::io::Error| EngineError::Io {
        message: format!("cannot rename {}: {e}", part.display()),
    };
    match conflict {
        ConflictPolicy::Overwrite => {
            storage::rename_replace(part, final_path).map_err(io)?;
            Ok(final_path.to_path_buf())
        }
        ConflictPolicy::Fail => {
            if storage::rename_no_replace(part, final_path).map_err(io)? {
                Ok(final_path.to_path_buf())
            } else {
                Err(EngineError::FileExists {
                    path: final_path.to_path_buf(),
                })
            }
        }
        ConflictPolicy::Rename => {
            let dir = final_path.parent().unwrap_or(Path::new(""));
            let name = final_path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            for n in 0..10_000u32 {
                let candidate = if n == 0 {
                    final_path.to_path_buf()
                } else {
                    dir.join(numbered_name(&name, n))
                };
                if storage::rename_no_replace(part, &candidate).map_err(io)? {
                    return Ok(candidate);
                }
            }
            Err(EngineError::FileExists {
                path: final_path.to_path_buf(),
            })
        }
    }
}
// Zephium patch: std-only parsing (chrono removed, see ZEPHIUM_PATCHES.md).
fn parse_server_timestamp(s: &str) -> Option<std::time::SystemTime> {
    let s = s.trim();
    let secs = parse_rfc2822(s).or_else(|| parse_mdtm(s))?;
    let secs = u64::try_from(secs).ok()?;
    std::time::UNIX_EPOCH.checked_add(std::time::Duration::from_secs(secs))
}

/// Days since 1970-01-01 for a proleptic Gregorian date (Howard Hinnant's algorithm).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn civil_secs(y: i64, mo: i64, d: i64, h: i64, mi: i64, se: i64) -> Option<i64> {
    let leap = (y % 4 == 0 && y % 100 != 0) || y % 400 == 0;
    let dim = [
        31,
        if leap { 29 } else { 28 },
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ];
    if !(1..=12).contains(&mo) || d < 1 || d > dim[(mo - 1) as usize] {
        return None;
    }
    if !(0..24).contains(&h) || !(0..60).contains(&mi) || !(0..=60).contains(&se) {
        return None;
    }
    Some(days_from_civil(y, mo, d) * 86_400 + h * 3600 + mi * 60 + se)
}

fn hms(t: &str) -> Option<(i64, i64, i64)> {
    let mut it = t.split(':');
    let h = it.next()?.parse().ok()?;
    let m = it.next()?.parse().ok()?;
    let s = it.next().map_or(Some(0), |v| v.parse().ok())?;
    it.next().is_none().then_some((h, m, s))
}

/// HTTP Last-Modified (RFC 2822, e.g. "Wed, 21 Oct 2015 07:28:00 GMT" or "+0100").
fn parse_rfc2822(s: &str) -> Option<i64> {
    let s = s.split_once(',').map_or(s, |(_, rest)| rest).trim();
    let p: Vec<&str> = s.split_whitespace().collect();
    if p.len() != 5 {
        return None;
    }
    let d: i64 = p[0].parse().ok()?;
    const MONTHS: [&str; 12] = [
        "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
    ];
    let mo = MONTHS.iter().position(|m| p[1].eq_ignore_ascii_case(m))? as i64 + 1;
    let mut y: i64 = p[2].parse().ok()?;
    if p[2].len() == 2 {
        y += if y < 50 { 2000 } else { 1900 };
    }
    let (h, mi, se) = hms(p[3])?;
    let off = match p[4].to_ascii_uppercase().as_str() {
        "GMT" | "UT" | "UTC" | "Z" => 0,
        "EDT" => -4 * 3600,
        "EST" | "CDT" => -5 * 3600,
        "CST" | "MDT" => -6 * 3600,
        "MST" | "PDT" => -7 * 3600,
        "PST" => -8 * 3600,
        z if z.len() == 5 && (z.starts_with('+') || z.starts_with('-')) => {
            let n: i64 = z[1..].parse().ok()?;
            let v = (n / 100) * 3600 + (n % 100) * 60;
            if z.starts_with('-') { -v } else { v }
        }
        _ => return None,
    };
    Some(civil_secs(y, mo, d, h, mi, se)? - off)
}

/// FTP MDTM (UTC without timezone, "2015-10-21 07:28:00" or "2015-10-21T07:28:00").
fn parse_mdtm(s: &str) -> Option<i64> {
    let (date, time) = s.split_once([' ', 'T'])?;
    let mut it = date.split('-');
    let y = it.next()?.parse().ok()?;
    let mo = it.next()?.parse().ok()?;
    let d = it.next()?.parse().ok()?;
    if it.next().is_some() || time.matches(':').count() != 2 {
        return None;
    }
    let (h, mi, se) = hms(time)?;
    civil_secs(y, mo, d, h, mi, se)
}

fn apply_server_timestamp(path: &Path, raw: &str) -> std::io::Result<()> {
    let Some(ts) = parse_server_timestamp(raw) else {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!("unrecognized timestamp format: {raw}"),
        ));
    };
    let times = std::fs::FileTimes::new().set_modified(ts);
    #[cfg(windows)]
    let times = {
        use std::os::windows::fs::FileTimesExt;
        times.set_created(ts)
    };
    std::fs::File::options()
        .write(true)
        .open(path)?
        .set_times(times)
}

/// Finishes a segmented download: closes the writer (flush + fsync), checks the size, undoes a
/// `Content-Encoding` the server applied (#290), verifies the checksum and renames the part file.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn finalize(
    job: &Arc<JobShared>,
    writer: &Writer,
    part_path: &Path,
    final_path: &Path,
    expected_size: Option<u64>,
    conflict: ConflictPolicy,
    checksum: Option<&ExpectedChecksum>,
    use_server_timestamp: bool,
    transferred: u64,
    run_started: Instant,
) -> Result<Completed, EngineError> {
    job.set_state(DownloadState::Finalizing);
    writer.close(true).await?;
    let size = std::fs::metadata(part_path)
        .map_err(|e| EngineError::from_io(&e, 0))?
        .len();
    if let Some(expected) = expected_size
        && size != expected
    {
        return Err(EngineError::internal(format!(
            "file has {size} bytes, expected {expected}"
        )));
    }
    // The size above counts the bytes as sent; the checksum and the file are the decoded ones.
    // The decoded copy is what gets placed; the part file stays until that worked.
    let coding = job
        .meta()
        .content_encoding
        .as_deref()
        .and_then(encoding::Coding::parse);
    let decoded = match coding {
        Some(c) if !encoding::stays_encoded(final_path) => {
            let p = part_path.to_path_buf();
            match tokio::task::spawn_blocking(move || encoding::decode_copy(&p, c))
                .await
                .map_err(EngineError::internal)?
                .map_err(|e| EngineError::from_io(&e, 0))?
            {
                encoding::Decoded::Copy { path, size } => Some((path, size)),
                encoding::Decoded::AsIs => None,
            }
        }
        _ => None,
    };
    let (source, size) = match &decoded {
        Some((path, size)) => (path.as_path(), *size),
        None => (part_path, size),
    };
    let actual = match checksum {
        Some(c) => {
            let (p, algo, hashing) = (source.to_path_buf(), c.algo, job.clone());
            let digest = tokio::task::spawn_blocking(move || {
                checksum::hash_file(&p, algo, || {
                    matches!(hashing.stop_reason(), Some(StopReason::Cancel { .. }))
                })
            })
            .await;
            let digest = check_cancelled(job, part_path).and_then(|()| {
                digest
                    .map_err(EngineError::internal)?
                    .map_err(|e| EngineError::from_io(&e, 0))
            });
            match digest {
                Ok(digest) => Some((checksum::normalize_hex(&c.hex), digest)),
                Err(e) => {
                    discard_copy(&decoded);
                    return Err(e);
                }
            }
        }
        None => None,
    };
    // Compare before placing the file: with Overwrite a corrupt download must not replace the
    // existing file. The rejected bytes stay under the part file's name.
    if let Some((expected, actual)) = actual
        && expected != actual
    {
        discard_copy(&decoded);
        return Err(EngineError::ChecksumMismatch {
            expected,
            actual,
            path: part_path.to_path_buf(),
        });
    }
    // Moving the file into place is the commit point: a cancel before it keeps the
    // destination as it was.
    let placed =
        check_cancelled(job, part_path).and_then(|()| place_file(source, final_path, conflict));
    let path = match placed {
        Ok(path) => path,
        Err(e) => {
            discard_copy(&decoded);
            return Err(e);
        }
    };
    if decoded.is_some() {
        let _ = std::fs::remove_file(part_path);
    }
    {
        let mut m = job.meta();
        m.final_path = Some(path.clone());
        m.total = Some(size);
    }
    if use_server_timestamp {
        let last_modified = job.meta().last_modified.clone();
        if let Some(lm) = last_modified
            && let Err(e) = apply_server_timestamp(&path, &lm)
        {
            tracing::warn!("could not apply server timestamp ({lm}): {e}");
        }
    }
    Ok(Completed {
        path,
        size,
        checksum_ok: checksum.map(|_| true),
        elapsed: run_started.elapsed(),
        transferred,
        extra_files: Vec::new(),
        warning: None,
    })
}

/// `Err(Cancelled)` once the job was cancelled (removing the part file when asked to).
fn check_cancelled(job: &JobShared, part_path: &Path) -> Result<(), EngineError> {
    if let Some(StopReason::Cancel { delete_file }) = job.stop_reason() {
        if delete_file {
            let _ = std::fs::remove_file(part_path);
        }
        return Err(EngineError::Cancelled);
    }
    Ok(())
}

/// Removes a decoded copy that won't be placed; the part file it came from is kept.
fn discard_copy(decoded: &Option<(PathBuf, u64)>) {
    if let Some((path, _)) = decoded {
        let _ = std::fs::remove_file(path);
    }
}

/// Paths of the part and final file.
pub(crate) struct Paths {
    pub part: std::path::PathBuf,
    pub final_path: std::path::PathBuf,
}

/// Turns the supervisor outcome into the job result (shared with FTP).
pub(crate) async fn end_job(
    job: &Arc<JobShared>,
    writer: &Arc<Writer>,
    paths: &Paths,
    outcome: Result<Outcome, EngineError>,
    req: &DownloadRequest,
    transferred: u64,
    run_started: Instant,
) -> (Result<Completed, EngineError>, Option<ResumeState>) {
    let total = job.meta().total;
    // The supervisor's outcome is a snapshot: a cancel requested since then wins over a
    // pause, an error or a completion that is not in place yet.
    let outcome = match job.stop_reason() {
        Some(cancel @ StopReason::Cancel { .. }) => Ok(Outcome::Stopped(cancel)),
        _ => outcome,
    };
    let error = match outcome {
        Ok(Outcome::Completed) => {
            let r = finalize(
                job,
                writer,
                &paths.part,
                &paths.final_path,
                total,
                req.destination.conflict,
                req.checksum.as_ref(),
                req.use_server_timestamp,
                transferred,
                run_started,
            )
            .await;
            if let Ok(c) = &r
                && req.mark_of_the_web
            {
                // After a redirect the file came from where it ended up, which is what
                // SmartScreen should judge.
                let host = job.meta().final_url.clone();
                let host = host.as_ref().unwrap_or(&req.url);
                crate::zone::mark(&c.path, host, req.referer.as_deref());
            }
            // Cancelled while finalizing without deleting: the part file stays resumable.
            let state = match (&r, job.stop_reason()) {
                (Err(EngineError::Cancelled), Some(StopReason::Cancel { delete_file: false })) => {
                    job.resume_state()
                }
                _ => None,
            };
            return (r, state);
        }
        Ok(Outcome::Stopped(StopReason::Cancel { delete_file: true })) => {
            // Nothing to keep: no flush or fsync of data that is deleted right away.
            writer.discard().await;
            let _ = std::fs::remove_file(&paths.part);
            return (Err(EngineError::Cancelled), None);
        }
        Ok(Outcome::Stopped(StopReason::Pause)) => EngineError::Paused,
        Ok(Outcome::Stopped(StopReason::Cancel { delete_file: false })) => EngineError::Cancelled,
        Err(e) => {
            if e == EngineError::LinkExpired {
                job.emit(DownloadEvent::LinkExpired);
            }
            e
        }
    };
    // Keep what we have so the download can be resumed (after a pause, or e.g. after
    // refreshing the link).
    let state = writer
        .flush(true)
        .await
        .ok()
        .and_then(|segs| job.build_resume(segs));
    let closed = writer.close(false).await;
    // A cancel can also arrive while the writer flushes.
    match job.stop_reason() {
        Some(StopReason::Cancel { delete_file: true }) => {
            let _ = std::fs::remove_file(&paths.part);
            (Err(EngineError::Cancelled), None)
        }
        Some(StopReason::Cancel { delete_file: false }) => (Err(EngineError::Cancelled), state),
        _ => match (error, closed) {
            (EngineError::Paused, Err(e)) => (Err(e), state),
            (error, _) => (Err(error), state),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::segmented::table::SegmentTable;

    fn job_and_writer(part: &Path) -> (Arc<JobShared>, Arc<Writer>) {
        let file = storage::create_part_file(part, Some(1024), true).unwrap();
        let table = Arc::new(SegmentTable::new(Some(1024), 1024, true));
        let budget = Arc::new(tokio::sync::Semaphore::new(1 << 20));
        let writer = Writer::spawn(file, table, budget, 1 << 20, 64 << 10).unwrap();
        let url = url::Url::parse("http://example.test/file").unwrap();
        let (job, _) = JobShared::new(url, crate::resume::ResumeKind::Http, 0);
        (job, writer)
    }

    #[tokio::test]
    async fn cancel_wins_over_an_already_captured_pause() {
        let dir = tempfile::tempdir().unwrap();
        let part = dir.path().join("test.bin.prismpart");
        let paths = Paths {
            part: part.clone(),
            final_path: dir.path().join("test.bin"),
        };
        let (job, writer) = job_and_writer(&part);
        let req = DownloadRequest::new(job.meta().url.clone(), dir.path());
        job.request_stop(StopReason::Pause);
        let outcome = Ok(Outcome::Stopped(StopReason::Pause));
        job.request_stop(StopReason::Cancel { delete_file: true });
        let (result, state) =
            end_job(&job, &writer, &paths, outcome, &req, 0, Instant::now()).await;
        assert_eq!(result.unwrap_err(), EngineError::Cancelled);
        assert!(state.is_none());
        assert!(!part.exists(), "cancel after pause deletes the part file");
    }

    #[tokio::test]
    async fn a_cancel_before_the_rename_keeps_the_existing_destination() {
        for delete_file in [false, true] {
            let dir = tempfile::tempdir().unwrap();
            let part = dir.path().join("file.bin.prismpart");
            let target = dir.path().join("file.bin");
            std::fs::write(&target, b"previous file").unwrap();
            let (job, writer) = job_and_writer(&part);
            job.request_stop(StopReason::Cancel { delete_file });
            let result = finalize(
                &job,
                &writer,
                &part,
                &target,
                Some(1024),
                ConflictPolicy::Overwrite,
                None,
                false,
                0,
                Instant::now(),
            )
            .await;
            assert_eq!(result.unwrap_err(), EngineError::Cancelled);
            assert_eq!(std::fs::read(&target).unwrap(), b"previous file");
            assert_eq!(part.exists(), !delete_file);
        }
    }

    #[test]
    fn destination_policies() {
        let dir = tempfile::tempdir().unwrap();
        let dest = |conflict| Destination {
            dir: dir.path().to_path_buf(),
            file_name: None,
            conflict,
        };
        let p = prepare_destination(
            &dest(ConflictPolicy::Rename),
            "a.bin",
            ".prismpart",
            Some(10),
            None,
        )
        .unwrap();
        assert_eq!(p.final_path, dir.path().join("a.bin"));
        assert_eq!(p.file.metadata().unwrap().len(), 10);
        // The part file now claims the name.
        let p2 = prepare_destination(
            &dest(ConflictPolicy::Rename),
            "a.bin",
            ".prismpart",
            None,
            None,
        )
        .unwrap();
        assert_eq!(p2.final_path, dir.path().join("a (1).bin"));
        drop((p.file, p2.file));
        std::fs::write(dir.path().join("b.bin"), b"x").unwrap();
        assert!(matches!(
            prepare_destination(
                &dest(ConflictPolicy::Fail),
                "b.bin",
                ".prismpart",
                None,
                None
            ),
            Err(EngineError::FileExists { .. })
        ));
        let o = prepare_destination(
            &dest(ConflictPolicy::Overwrite),
            "b.bin",
            ".prismpart",
            None,
            None,
        )
        .unwrap();
        drop(o.file);
        assert_eq!(
            place_file(&o.part_path, &o.final_path, ConflictPolicy::Overwrite).unwrap(),
            o.final_path
        );
        // Rename at completion when the final name appeared meanwhile.
        let r = prepare_destination(
            &dest(ConflictPolicy::Rename),
            "c.bin",
            ".prismpart",
            None,
            None,
        )
        .unwrap();
        drop(r.file);
        std::fs::write(dir.path().join("c.bin"), b"late").unwrap();
        assert_eq!(
            place_file(&r.part_path, &r.final_path, ConflictPolicy::Rename).unwrap(),
            dir.path().join("c (1).bin")
        );
        // Explicit file names are sanitized.
        let mut d = dest(ConflictPolicy::Rename);
        d.file_name = Some("x:y?.txt".into());
        let s = prepare_destination(&d, "ignored", ".prismpart", None, None).unwrap();
        assert_eq!(s.final_path, dir.path().join("x_y_.txt"));
    }

    #[test]
    fn server_timestamps_are_read() {
        // #116: HTTP Last-Modified and FTP MDTM.
        let t = |s: &str| {
            parse_server_timestamp(s)
                .map(|t| t.duration_since(std::time::UNIX_EPOCH).unwrap().as_secs())
        };
        assert_eq!(t("Wed, 21 Oct 2015 07:28:00 GMT"), Some(1_445_412_480));
        assert_eq!(t("2015-10-21 07:28:00"), Some(1_445_412_480));
        assert_eq!(t("2015-10-21T07:28:00"), Some(1_445_412_480));
        assert_eq!(t("Wed, 21 Oct 2015 08:28:00 +0100"), Some(1_445_412_480));
        assert_eq!(t("Wed, 21 Oct 2015 00:28:00 PDT"), Some(1_445_412_480));
        assert_eq!(t("Thu, 29 Feb 2024 00:00:00 GMT"), Some(1_709_164_800));
        assert_eq!(t("Thu, 30 Feb 2024 00:00:00 GMT"), None);
        assert_eq!(t("yesterday"), None);
    }

    #[test]
    fn a_server_timestamp_goes_on_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let f = dir.path().join("a.bin");
        std::fs::write(&f, b"x").unwrap();
        apply_server_timestamp(&f, "Wed, 21 Oct 2015 07:28:00 GMT").unwrap();
        let m = std::fs::metadata(&f).unwrap().modified().unwrap();
        assert_eq!(
            m.duration_since(std::time::UNIX_EPOCH).unwrap().as_secs(),
            1_445_412_480
        );
        assert!(apply_server_timestamp(&f, "nonsense").is_err());
    }
}
