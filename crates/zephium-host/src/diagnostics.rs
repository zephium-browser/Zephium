//! Local diagnostics: where the log lives, a crash report written before the
//! process aborts, and showing that folder to the person. Nothing here sends
//! anything anywhere; a report leaves the device only if someone attaches it.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

const CRASH_REPORT: &str = "last-crash.txt";

static LOG_DIR: OnceLock<PathBuf> = OnceLock::new();
static STARTED: OnceLock<Instant> = OnceLock::new();

const LIMIT: u64 = 64 * 1024;
#[derive(Clone, Copy, Debug)]
enum Event {
    Started,
    Interrupted,
    CleanQuit,
    Unsaved,
    Panic,
}

fn record(dir: &Path, event: Event) -> std::io::Result<()> {
    use std::{fs, io::Write, time::SystemTime};
    let now = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let line = format!("{now} {event:?}\n");
    if matches!(event, Event::Interrupted) && !dir.join(CRASH_REPORT).exists() {
        write_private(&dir.join(CRASH_REPORT), line.as_bytes())?;
    }
    let file = dir.join("session.log");
    let mut log = vec![];
    if fs::symlink_metadata(&file)
        .is_ok_and(|m| m.is_file() && m.len() + line.len() as u64 <= LIMIT)
    {
        use std::io::Read;
        fs::File::open(&file)?.take(LIMIT).read_to_end(&mut log)?;
        // Never propagate free-form text left by another writer.
        if !valid(&log) || log.len() + line.len() > LIMIT as usize {
            log.clear()
        }
    }
    log.write_all(line.as_bytes())?;
    write_private(&file, &log)
}

fn valid(log: &[u8]) -> bool {
    std::str::from_utf8(log).is_ok_and(|text| {
        text.lines().all(|s| {
            s.split_once(' ').is_some_and(|(stamp, event)| {
                stamp.parse::<u64>().is_ok()
                    && matches!(
                        event,
                        "Started" | "Interrupted" | "CleanQuit" | "Unsaved" | "Panic"
                    )
            })
        })
    })
}

pub fn install(root: PathBuf, version: &'static str) {
    let Ok(dir) = crate::ProfileDirectory::private(root.join("Logs")) else {
        return;
    };
    if LOG_DIR.set(dir.path.clone()).is_err() {
        return;
    }
    let _ = STARTED.set(Instant::now());
    std::panic::set_hook(Box::new(move |info| {
        // A panic payload, thread name, backtrace and source paths can all contain secrets.
        let line = info.location().map_or(0, |l| l.line());
        let report = format!(
            "Zephium {version} stopped at line {line} after {} seconds\n",
            uptime().unwrap_or_default().as_secs()
        );
        if let Some(dir) = log_dir() {
            let _ = record(dir, Event::Panic);
            let _ = write_private(&dir.join(CRASH_REPORT), report.as_bytes());
        }
    }));
    let _ = record(&dir.path, Event::Started);
}

pub fn interrupted() {
    if let Some(dir) = log_dir() {
        let _ = record(dir, Event::Interrupted);
    }
}
pub fn finish(clean: bool) {
    if let Some(dir) = log_dir() {
        let _ = record(
            dir,
            if clean {
                Event::CleanQuit
            } else {
                Event::Unsaved
            },
        );
    }
}

/// The folder holding the log and the crash report, once the log is set up.
pub fn log_dir() -> Option<&'static Path> {
    LOG_DIR.get().map(PathBuf::as_path)
}

/// How long this run has been going, once the log is set up.
pub fn uptime() -> Option<Duration> {
    STARTED.get().map(Instant::elapsed)
}

fn write_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let mut file =
        tempfile::NamedTempFile::new_in(path.parent().ok_or(std::io::ErrorKind::InvalidInput)?)?;
    file.write_all(bytes)?;
    file.persist(path).map_err(|e| e.error)?;
    Ok(())
}

#[test]
fn diagnostics_reject_free_text_and_rotate() {
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("session.log");
    std::fs::write(&file, b"1 https://example.test/secret?token=key page text").unwrap();
    assert!(counts(tmp.path()).is_none());
    record(tmp.path(), Event::Interrupted).unwrap();
    assert_eq!(counts(tmp.path()), Some((0, 1, 0, 0)));
    for p in [&file, &tmp.path().join(CRASH_REPORT)] {
        assert!(valid(&std::fs::read(p).unwrap()));
    }
    std::fs::File::create(&file)
        .unwrap()
        .set_len(LIMIT)
        .unwrap();
    record(tmp.path(), Event::CleanQuit).unwrap();
    assert!(std::fs::metadata(file).unwrap().len() < LIMIT);
}

/// Opens the log folder in Finder or Explorer.
pub fn reveal() -> bool {
    let Some(dir) = LOG_DIR.get() else {
        return false;
    };
    #[cfg(target_os = "macos")]
    {
        use objc2_app_kit::NSWorkspace;
        use objc2_foundation::{NSString, NSURL};
        let Some(path) = dir.to_str() else {
            return false;
        };
        let url = NSURL::fileURLWithPath(&NSString::from_str(path));
        NSWorkspace::sharedWorkspace().openURL(&url)
    }
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows::core::PCWSTR;
        use windows::Win32::UI::Shell::ShellExecuteW;
        use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
        let wide: Vec<u16> = dir.as_os_str().encode_wide().chain([0]).collect();
        // SAFETY: a NUL-terminated folder path for the plain "open" verb;
        // ShellExecute reports success as any value above 32.
        let result = unsafe {
            ShellExecuteW(
                None,
                windows::core::w!("open"),
                PCWSTR(wide.as_ptr()),
                None,
                None,
                SW_SHOWNORMAL,
            )
        };
        result.0 as isize > 32
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        let _ = dir;
        false
    }
}

/// A summary that can leave the computer. Even a modified log can only
/// contribute counts, never strings, paths, times or a panic payload.
pub fn summary(version: &'static str) -> String {
    let mut report = format!(
        "Zephium {version} · {} · {}",
        std::env::consts::OS,
        std::env::consts::ARCH
    );
    if let Some(duration) = uptime() {
        report.push_str(&format!("\nRunning for {} min", duration.as_secs() / 60));
    }
    if let Some((started, interrupted, panic, unsaved)) = log_dir().and_then(counts) {
        report.push_str(&format!("\nRecent launches {started} · Interruptions {interrupted}\nCrashes {panic} · Unsaved exits {unsaved}"));
    } else {
        report.push_str("\nSession history unavailable.");
    }
    report
}

fn counts(dir: &Path) -> Option<(usize, usize, usize, usize)> {
    use std::{fs, io::Read};
    let path = dir.join("session.log");
    let meta = fs::symlink_metadata(&path).ok()?;
    if !meta.is_file() || meta.len() > LIMIT {
        return None;
    }
    let mut bytes = Vec::new();
    fs::File::open(path)
        .ok()?
        .take(LIMIT + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() > LIMIT as usize || !valid(&bytes) {
        return None;
    }
    let log = std::str::from_utf8(&bytes).ok()?;
    let count = |event: &str| log.lines().filter(|line| line.ends_with(event)).count();
    Some((
        count("Started"),
        count("Interrupted"),
        count("Panic"),
        count("Unsaved"),
    ))
}
