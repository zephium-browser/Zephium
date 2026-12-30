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
enum Event<'a> {
    Started,
    Interrupted,
    CleanQuit,
    MissedPositions(usize),
    Unsaved,
    Panic,
    Timing(&'a str),
    /// What was missing on a page of results.
    Misread(&'static str),
    /// The system would not open the audio, and its number for that.
    Voice(zephium_voice::Trouble, i64),
}

fn record(dir: &Path, event: Event<'_>) -> std::io::Result<()> {
    use std::{fs, io::Write, time::SystemTime};
    let now = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let line = match event {
        Event::MissedPositions(count) => format!("{now} Missed positions {count}\n"),
        Event::Timing(timing) => format!("{now} {timing}\n"),
        Event::Misread(what) => format!("{now} {what}\n"),
        Event::Voice(trouble, number) => format!("{now} Voice {trouble:?} {number}\n"),
        _ => format!("{now} {event:?}\n"),
    };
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
                    && (matches!(
                        event,
                        "Started" | "Interrupted" | "CleanQuit" | "Unsaved" | "Panic"
                    ) || event
                        .strip_prefix("Missed positions ")
                        .is_some_and(|count| {
                            count
                                .parse::<usize>()
                                .is_ok_and(|n| n > 0 && n.to_string() == count)
                        })
                        || misreading(event)
                        || valid_voice(event)
                        || valid_timing(event))
            })
        })
    })
}

fn misreading(what: &str) -> bool {
    zephium_search::Broken::ALL
        .iter()
        .any(|b| b.label() == what)
}

fn valid_voice(line: &str) -> bool {
    line.strip_prefix("Voice ")
        .and_then(|rest| rest.split_once(' '))
        .is_some_and(|(trouble, number)| {
            matches!(trouble, "Input" | "Processing" | "Engine") && number.parse::<i64>().is_ok()
        })
}

/// Writes down what the system refuses of the audio. A temporary profile keeps
/// no log, so there it is only said.
pub(crate) fn hear_voice() {
    zephium_voice::report_to(voice);
}

fn voice(trouble: zephium_voice::Trouble, number: i64) {
    eprintln!("voice: {trouble:?} refused, {number}");
    if let Some(dir) = log_dir() {
        let _ = record(dir, Event::Voice(trouble, number));
    }
}

/// The person got the engine's own page, and this is why.
pub(crate) fn misread(what: &'static str) {
    if let Some(dir) = log_dir().filter(|_| misreading(what)) {
        let _ = record(dir, Event::Misread(what));
    }
}

fn valid_timing(line: &str) -> bool {
    let Some(rest) = line.strip_prefix("Browser shutdown ") else {
        return false;
    };
    let mut fields = rest.split(' ');
    for label in
        std::iter::once("total").chain(crate::cards::ShutdownStep::ALL.iter().map(|s| s.label()))
    {
        if !label.split(' ').all(|word| fields.next() == Some(word)) {
            return false;
        }
        let Some(ms) = fields.next().and_then(|s| s.strip_suffix("ms")) else {
            return false;
        };
        if ms.is_empty() || ms.len() > 10 || !ms.bytes().all(|b| b.is_ascii_digit()) {
            return false;
        }
    }
    fields.next().is_none()
}

/// The check owns its stdout. Installed profiles retain only slow or failed drains.
pub fn shutdown_timing(progress: &crate::cards::ShutdownProgress, clean: bool, checking: bool) {
    if let Some(line) = progress.take_timing(clean, checking) {
        if checking {
            println!("{line}");
        } else if let Some(dir) = log_dir() {
            let _ = record(dir, Event::Timing(&line));
        }
    }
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
pub fn finish(clean: bool, missed_positions: usize) {
    if let Some(dir) = log_dir() {
        if missed_positions > 0 {
            let _ = record(dir, Event::MissedPositions(missed_positions));
        }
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
fn missed_positions_are_only_a_count_and_leave_exit_counts_intact() {
    let tmp = tempfile::tempdir().unwrap();
    record(tmp.path(), Event::Started).unwrap();
    record(tmp.path(), Event::MissedPositions(3)).unwrap();
    record(tmp.path(), Event::CleanQuit).unwrap();
    assert_eq!(counts(tmp.path()), Some((1, 0, 0, 0)));
    let log = std::fs::read_to_string(tmp.path().join("session.log")).unwrap();
    assert!(log.lines().nth(1).unwrap().ends_with(" Missed positions 3"));
    assert!(!valid(b"1 Missed positions 3 page text"));
    assert!(!valid(b"1 Missed positions -1"));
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
    for broken in zephium_search::Broken::ALL {
        record(tmp.path(), Event::Misread(broken.label())).unwrap();
        assert!(valid(&std::fs::read(&file).unwrap()));
    }
    for trouble in [
        zephium_voice::Trouble::Input,
        zephium_voice::Trouble::Processing,
        zephium_voice::Trouble::Engine,
    ] {
        record(tmp.path(), Event::Voice(trouble, -10875)).unwrap();
        assert!(valid(&std::fs::read(&file).unwrap()));
    }
    assert!(!valid(b"1 Voice Engine turn the lights on"));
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

#[cfg(windows)]
#[test]
fn shutdown_timing_preserves_counts_and_rejects_injected_text() {
    use crate::cards::ShutdownProgress;
    let tmp = tempfile::tempdir().unwrap();
    let progress = ShutdownProgress::watch();
    assert!(progress.take_timing(true, false).is_none());
    let line = progress.take_timing(false, false).unwrap();
    assert!(progress.take_timing(false, true).is_none());
    record(tmp.path(), Event::Timing(&line)).unwrap();
    record(tmp.path(), Event::Unsaved).unwrap();
    assert_eq!(counts(tmp.path()), Some((0, 0, 0, 1)));
    assert!(std::fs::read_to_string(tmp.path().join("session.log"))
        .unwrap()
        .contains(&line));
    assert!(!valid_timing(&line.replace("pages", "secret")));
    assert!(!valid_timing(&line.replacen("ms", "private ms", 1)));
    assert!(!valid_timing(&format!("{line} more")));
}
