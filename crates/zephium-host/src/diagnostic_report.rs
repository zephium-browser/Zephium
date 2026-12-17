//! The text a person pastes into a bug report: what runs, on what, and the
//! recent log with everything private taken out. It is built when asked for,
//! shown and copied by the person, and goes nowhere on its own.

mod redact;

use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use zephium_ipc::{BlockerProtection, BlockerStatusView};

use crate::Client;
use redact::Redactor;
use zephium_core::ports::store::Store;

const LOG: &str = "zephium.log";
const OLDER_LOG: &str = "zephium.1.log";
const CRASH: &str = "last-crash.txt";
const LOG_LINES: usize = 300;
/// A GitHub issue holds 65,536 characters in all, so the log leaves room for
/// the rest of the form.
const LOG_BYTES: usize = 40 * 1024;
const READ_BYTES: u64 = 192 * 1024;
const CRASH_LINES: usize = 24;
const CRASH_BYTES: u64 = 8 * 1024;
const CRASH_AGE: Duration = Duration::from_secs(30 * 24 * 60 * 60);
const QUERY_TIMEOUT: Duration = Duration::from_secs(2);
const SETTINGS: &[(&str, &str)] = &[
    ("language", "ui.language"),
    ("appearance", "appearance"),
    ("material", "ui.material"),
    ("tabs", "ui.tab-layout"),
    ("memory", "performance.memory"),
];
const FEATURES: &[(&str, &str)] = &[
    ("AI", "ai"),
    ("Work", "work"),
    ("Notes", "notes"),
    ("Tasks", "tasks"),
    ("Time", "time"),
];

/// Collect version, system details and the redacted recent log on request.
pub async fn diagnostics_report(caller: &Client, displays: &[(u32, u32, f64)]) -> Option<String> {
    if !caller.current() {
        return None;
    }
    let status = caller.services.shell.focused_content_policy_status();
    let handle = caller.clone();
    let (protection, local, files) = tokio::join!(
        bounded(move || status.recv_timeout(QUERY_TIMEOUT)),
        bounded(move || local_facts(&handle)),
        bounded(recent_files)
    );
    let mut rows = vec![
        ("App", app_line()),
        (
            "Channel",
            channel(
                env!("CARGO_PKG_VERSION"),
                if caller.services.temporary {
                    "app.zephium.native.dev"
                } else {
                    "app.zephium"
                },
            ),
        ),
    ];
    if let Some(uptime) = crate::diagnostics::uptime() {
        rows.push(("Uptime", uptime_text(uptime.as_secs())));
    }
    rows.push((
        "System",
        format!(
            "{} ({})",
            crate::about::os_name(),
            crate::about::arch_name(std::env::consts::ARCH)
        ),
    ));
    rows.extend(local.unwrap_or_default());
    rows.push(("Displays", describe_displays(displays)));
    rows.push((
        "Ad blocking",
        protection.map_or_else(
            || "unavailable".into(),
            |status| describe_protection(&status),
        ),
    ));
    let (crash, log) = files.unwrap_or_default();
    Some(compose(&rows, crash, log))
}

async fn bounded<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    tokio::time::timeout(QUERY_TIMEOUT, tokio::task::spawn_blocking(work))
        .await
        .ok()?
        .ok()
}

/// What the store, the extension registry and the system answer; none of it
/// is private, and all of it is closed values.
fn local_facts(app: &Client) -> Vec<(&'static str, String)> {
    let stored = |key: &str| app.services.store.app_setting(key);
    let mut rows = Vec::new();
    if let Some((enabled, total)) = app.extension_counts() {
        rows.push((
            "Extensions",
            format!("{enabled} enabled, {total} installed"),
        ));
    }
    let features: Vec<String> = FEATURES
        .iter()
        .map(|(label, feature)| {
            let on = zephium_core::preferences::feature_enabled(stored, feature);
            format!("{label} {}", if on { "on" } else { "off" })
        })
        .collect();
    rows.push(("Features", features.join(", ")));
    let settings: Vec<String> = SETTINGS
        .iter()
        .map(|(label, key)| {
            let value = stored(key).map_or_else(|| "default".to_owned(), |value| fact(&value));
            format!("{label} {value}")
        })
        .collect();
    rows.push(("Settings", settings.join(", ")));
    rows
}

/// The recent crash report and log, read and cleaned.
fn recent_files() -> (Vec<String>, Vec<String>) {
    let Some(dir) = crate::diagnostics::log_dir() else {
        return (Vec::new(), Vec::new());
    };
    let mut redactor = redactor();
    (
        crash_lines(dir, &mut redactor, SystemTime::now()),
        recent_lines(dir, &mut redactor),
    )
}

fn redactor() -> Redactor {
    let mut homes: Vec<String> = ["HOME", "USERPROFILE"]
        .iter()
        .filter_map(std::env::var_os)
        .map(|home| home.to_string_lossy().into_owned())
        .collect();
    if let Some(home) = std::env::home_dir() {
        homes.push(home.to_string_lossy().into_owned());
    }
    let user = ["USER", "USERNAME", "LOGNAME"]
        .iter()
        .find_map(|name| std::env::var(name).ok())
        .filter(|user| !user.is_empty());
    let mut redactor = Redactor::new(homes, user);
    if let Some(revision) = option_env!("ZEPHIUM_BUILD_REVISION") {
        redactor.keep(revision);
        redactor.keep(revision.split('+').next().unwrap_or(revision));
    }
    redactor
}

fn app_line() -> String {
    let version = env!("CARGO_PKG_VERSION");
    let revision = option_env!("ZEPHIUM_BUILD_REVISION").unwrap_or("unknown");
    format!("Zephium {version}, {}", build_label(revision))
}

/// The commit and whether the tree was clean: `882c92d8f1a2`, `…+dirty`.
fn build_label(revision: &str) -> String {
    let (hash, flag) = revision
        .split_once('+')
        .map_or((revision, ""), |(hash, flag)| (hash, flag));
    if hash.len() < 7 || !hash.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return "build unknown".into();
    }
    let short = &hash[..hash.len().min(12)];
    if flag.is_empty() {
        format!("build {short}")
    } else {
        format!("build {short}+{}", fact(flag))
    }
}

fn channel(version: &str, identifier: &str) -> String {
    if cfg!(debug_assertions) || identifier.ends_with(".dev") {
        return "development build".into();
    }
    match version.split_once('-') {
        Some((_, pre)) => format!("pre-release ({})", fact(pre)),
        None => "stable".into(),
    }
}

fn uptime_text(seconds: u64) -> String {
    match seconds {
        0..=59 => format!("{seconds} s"),
        60..=3599 => format!("{} min", seconds / 60),
        3600..=86_399 => format!("{} h {} min", seconds / 3600, seconds % 3600 / 60),
        _ => format!("{} d {} h", seconds / 86_400, seconds % 86_400 / 3600),
    }
}

fn describe_displays(monitors: &[(u32, u32, f64)]) -> String {
    if monitors.is_empty() {
        return "none reported".into();
    }
    let each: Vec<String> = monitors
        .iter()
        .map(|(width, height, scale)| {
            let scale = format!("{scale:.2}");
            let scale = scale.trim_end_matches('0').trim_end_matches('.');
            format!("{width}x{height} at {scale}x")
        })
        .collect();
    format!("{} ({})", monitors.len(), each.join(", "))
}

fn describe_protection(status: &BlockerStatusView) -> String {
    let state = match status.protection {
        BlockerProtection::Active => "active",
        BlockerProtection::Disabled => "off",
        BlockerProtection::Pending => "starting",
        BlockerProtection::Degraded => "degraded",
        BlockerProtection::Unavailable => return "unavailable".into(),
    };
    match status.failure {
        Some(failure) => format!("{state} (failure {failure:?})"),
        None => state.into(),
    }
}

/// A short value from the system or the store, with nothing that could break
/// a line or run on.
fn fact(value: &str) -> String {
    value.chars().filter(|c| !c.is_control()).take(48).collect()
}

/// The newest lines of the log, from the one before it when this one is new.
fn recent_lines(dir: &Path, redactor: &mut Redactor) -> Vec<String> {
    let mut lines = tail_lines(&dir.join(LOG));
    if lines.len() < LOG_LINES {
        let mut older = tail_lines(&dir.join(OLDER_LOG));
        let keep = LOG_LINES - lines.len();
        older.drain(..older.len().saturating_sub(keep));
        older.append(&mut lines);
        lines = older;
    }
    lines.drain(..lines.len().saturating_sub(LOG_LINES));
    let mut cleaned: Vec<String> = lines.iter().map(|line| redactor.line(line)).collect();
    let mut bytes: usize = cleaned.iter().map(|line| line.len() + 1).sum();
    let mut drop = 0;
    while bytes > LOG_BYTES && drop < cleaned.len() {
        bytes -= cleaned[drop].len() + 1;
        drop += 1;
    }
    cleaned.drain(..drop);
    cleaned
}

/// The first lines of the last crash report, when it is recent.
fn crash_lines(dir: &Path, redactor: &mut Redactor, now: SystemTime) -> Vec<String> {
    let path = dir.join(CRASH);
    let Some(modified) = std::fs::symlink_metadata(&path)
        .ok()
        .filter(|metadata| metadata.is_file())
        .and_then(|metadata| metadata.modified().ok())
        .filter(|modified| {
            now.duration_since(*modified)
                .is_ok_and(|age| age <= CRASH_AGE)
        })
    else {
        return Vec::new();
    };
    let Some(text) = read_head(&path, CRASH_BYTES) else {
        return Vec::new();
    };
    let secs = modified
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs());
    std::iter::once(format!("Last crash, {}:", utc(secs)))
        .chain(
            text.lines()
                .filter(|line| !line.trim().is_empty())
                .take(CRASH_LINES)
                .map(|line| redactor.line(line)),
        )
        .collect()
}

fn read_head(path: &Path, limit: u64) -> Option<String> {
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .ok()?
        .take(limit)
        .read_to_end(&mut bytes)
        .ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// The whole lines in the last stretch of a plain file; a link or a folder
/// by that name reads as empty.
fn tail_lines(path: &Path) -> Vec<String> {
    let Some(metadata) = std::fs::symlink_metadata(path)
        .ok()
        .filter(|metadata| metadata.is_file())
    else {
        return Vec::new();
    };
    let start = metadata.len().saturating_sub(READ_BYTES);
    let Ok(mut file) = std::fs::File::open(path) else {
        return Vec::new();
    };
    let mut bytes = Vec::new();
    if file.seek(SeekFrom::Start(start)).is_err()
        || file.take(READ_BYTES).read_to_end(&mut bytes).is_err()
    {
        return Vec::new();
    }
    let text = String::from_utf8_lossy(&bytes);
    let mut lines = text.lines();
    if start > 0 {
        lines.next();
    }
    lines
        .filter(|line| !line.trim().is_empty())
        .map(str::to_owned)
        .collect()
}

fn compose(rows: &[(&str, String)], crash: Vec<String>, log: Vec<String>) -> String {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs());
    let mut text = format!("Zephium diagnostics\nCreated: {}\n", utc(now));
    for (label, value) in rows {
        text.push_str(&format!("{label}: {value}\n"));
    }
    text.push_str(
        "Removed from the log: web addresses, searches, page titles, emails, keys and tokens, names, and where files are on your disk.\n",
    );
    if !crash.is_empty() {
        text.push('\n');
        text.push_str(&crash.join("\n"));
        text.push('\n');
    }
    text.push('\n');
    if log.is_empty() {
        text.push_str("Log: empty or unavailable.\n");
    } else {
        text.push_str(&format!(
            "Log, last {} lines (timestamps are Unix milliseconds):\n",
            log.len()
        ));
        text.push_str(&log.join("\n"));
        text.push('\n');
    }
    text
}

/// `2026-10-25 14:03:21 UTC`, from Unix seconds.
fn utc(seconds: u64) -> String {
    let days = (seconds / 86_400) as i64;
    let of_day = seconds % 86_400;
    // Howard Hinnant's civil-from-days.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02}:{:02} UTC",
        of_day / 3600,
        of_day % 3600 / 60,
        of_day % 60
    )
}
