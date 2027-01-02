//! Platform-independent WebView2 runtime admission policy.
//!
//! This is deliberately a reviewed security floor, not an API-compatibility
//! floor. Microsoft says the Evergreen WebView2 Runtime receives the same
//! Stable security updates listed in its Edge security release notes. The
//! CI/release review therefore expires quickly so a once-current floor cannot
//! silently become a permanent security claim. Runtime review age is advisory;
//! known-obsolete or non-Stable engines still fail closed.

use std::fmt;
use std::io;
use std::path::{Path, PathBuf};
use std::str::FromStr;

use crate::behind::{Behind, Part};
use crate::runtime_security::{
    overdue_review_advisory, RuntimeSecurityAdvisories, RuntimeSecurityAdvisory,
    RuntimeSecurityUpdateTarget,
};

#[cfg(target_os = "windows")]
#[path = "webview2_runtime.rs"]
mod runtime;
#[cfg(target_os = "windows")]
pub use runtime::{
    pin_runtime_directory, BrowserProcessRecord, GenerationReport, LeftoverProcesses,
    RecordedProcessState, RuntimeCleanupTicket, RuntimeGeneration, RuntimeGenerationKind,
    UnexpectedBrowser,
};

/// Windows Stable security release published by Microsoft on 2026-12-21.
pub const SECURITY_FLOOR: WebView2Version = WebView2Version::stable(159, 0, 4402, 78);
pub const SECURITY_FLOOR_TEXT: &str = "159.0.4402.78";
pub const SECURITY_FLOOR_PUBLISHED_ON: &str = "2026-12-21";
/// 2026-12-21T00:00:00Z. A wall clock before the reviewed release cannot
/// establish that the floor is current and must fail closed just like an
/// expired review.
pub const SECURITY_FLOOR_PUBLISHED_UNIX_SECONDS: u64 = 1_797_811_200;
pub const SECURITY_FLOOR_SOURCE_URL: &str =
    "https://learn.microsoft.com/en-us/deployedge/microsoft-edge-relnotes-security";
/// Microsoft's first-party update catalog proves the exact reviewed WebView2
/// Runtime build is available for x86, x64, and ARM64. Edge security notes
/// establish the security release; this independent source establishes that
/// the corresponding supported WebView2 artifacts actually exist.
pub const RUNTIME_AVAILABILITY_SOURCE_URL: &str =
    "https://www.catalog.update.microsoft.com/Search.aspx?q=Microsoft+WebView2+Runtime+159.0.4402.78";

/// Newest Stable security release included in this review. It is intentionally
/// separate from the hard floor: falling behind by one serviced patch produces
/// an actionable advisory rather than a wall-clock or latest-version kill
/// switch.
pub const LATEST_REVIEWED: WebView2Version = WebView2Version::stable(159, 0, 4402, 78);
pub const LATEST_REVIEWED_TEXT: &str = "159.0.4402.78";
pub const LATEST_REVIEWED_PUBLISHED_ON: &str = "2026-12-21";
/// 2026-12-21T00:00:00Z.
pub const LATEST_REVIEWED_PUBLISHED_UNIX_SECONDS: u64 = 1_797_811_200;
/// First-party Stable-channel release evidence for [`LATEST_REVIEWED`].
pub const LATEST_REVIEWED_SOURCE_URL: &str =
    "https://learn.microsoft.com/en-us/deployedge/microsoft-edge-relnote-stable-channel";
pub const REVIEWED_STABLE_MAJOR: u32 = 159;

/// On October 6 Microsoft posted that it is working on a security fix for
/// recent Chromium fixes, a day after Stable 154.0.4258.62. The October 24
/// review found no such notice on Microsoft's security page and Stable
/// security releases 155.0.4283.45 (October 8), 155.0.4283.60 (October 15),
/// 155.0.4283.62 (October 16) and 156.0.4314.42 (October 22), the last with
/// WebView2 packages for x86, x64 and ARM64. The previous notice (July 14) was
/// resolved the same way. Clearing the flag alone cannot establish release
/// proof: the reviewed release must also postdate the notice. The 2027-01-01
/// review found no new notice.
pub const PRODUCTION_RELEASE_BLOCKED_ON_OUTSTANDING_VENDOR_FIX: bool = false;
/// 2026-10-06T00:00:00Z, the date of Microsoft's pending-fix notice.
pub const OUTSTANDING_VENDOR_FIX_NOTICE_UNIX_SECONDS: u64 = 1_791_244_800;
pub const OUTSTANDING_VENDOR_FIX_NOTICE_ON: &str = "2026-10-06";
pub const OUTSTANDING_VENDOR_FIX_REVIEWED_ON: &str = "2027-01-01";
pub const OUTSTANDING_VENDOR_FIX_SOURCE_URL: &str = SECURITY_FLOOR_SOURCE_URL;

/// The last UTC date on which CI may accept this review without an update.
// Reviewed 2027-01-01, every Stable security release after November 5, up to
// 159.0.4402.78 (December 21), with no pending-fix notice. 157.0.4341.46
// (November 9) fixes CVE-2026-125350, reported as exploited in the wild; all
// later releases include it. Microsoft had not yet listed the CVEs of
// 159.0.4402.72 and .78. The Update Catalog has Runtime 159.0.4402.78 for x86,
// x64 and ARM64 (RUNTIME_AVAILABILITY_SOURCE_URL), so floor and recommendation
// are the same release.
// Security notes: SECURITY_FLOOR_SOURCE_URL.
// https://api.msrc.microsoft.com/cvrf/v3.0/cvrf/2026-Nov and .../2026-Dec
// https://learn.microsoft.com/en-us/microsoft-edge/webview2/release-notes/runtime/
pub const SECURITY_FLOOR_REVIEW_BY: &str = "2027-01-08";
/// 2027-01-09T00:00:00Z. The human-readable review date above is inclusive.
pub const SECURITY_FLOOR_REVIEW_DEADLINE_EXCLUSIVE_UNIX_SECONDS: u64 = 1_799_452_800;

/// Loader/debugger environment variables that can replace the selected
/// runtime or UDF, change channel selection, append browser flags (including
/// `--no-sandbox`), or expose targets to a debugger. Presence is rejected even
/// for an empty value so loader-version differences cannot weaken admission.
pub const SECURITY_RELEVANT_ENVIRONMENT_OVERRIDES: [&str; 8] = [
    "WEBVIEW2_BROWSER_EXECUTABLE_FOLDER",
    "WEBVIEW2_USER_DATA_FOLDER",
    "WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS",
    "WEBVIEW2_CHANNEL_SEARCH_KIND",
    "WEBVIEW2_RELEASE_CHANNELS",
    "WEBVIEW2_RELEASE_CHANNEL_PREFERENCE",
    "WEBVIEW2_WAIT_FOR_SCRIPT_DEBUGGER",
    "WEBVIEW2_PIPE_FOR_SCRIPT_DEBUGGER",
];

/// Returns the first security-relevant WebView2 environment override present
/// according to `is_present`. Keeping policy enumeration pure makes the
/// startup boundary testable without mutating the process environment.
pub fn first_present_environment_override(
    mut is_present: impl FnMut(&'static str) -> bool,
) -> Option<&'static str> {
    SECURITY_RELEVANT_ENVIRONMENT_OVERRIDES
        .into_iter()
        .find(|name| is_present(name))
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Channel {
    Beta,
    Dev,
    Canary,
}

impl Channel {
    fn parse(value: &str) -> Option<Self> {
        match value {
            "beta" => Some(Self::Beta),
            "dev" => Some(Self::Dev),
            "canary" => Some(Self::Canary),
            _ => None,
        }
    }
}

impl fmt::Display for Channel {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Beta => "beta",
            Self::Dev => "dev",
            Self::Canary => "canary",
        })
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct WebView2Version {
    components: [u32; 4],
    channel: Option<Channel>,
}

impl WebView2Version {
    pub const fn stable(major: u32, minor: u32, build: u32, patch: u32) -> Self {
        Self {
            components: [major, minor, build, patch],
            channel: None,
        }
    }

    pub const fn components(self) -> [u32; 4] {
        self.components
    }

    pub const fn channel(self) -> Option<Channel> {
        self.channel
    }

    pub fn is_at_least(self, required: Self) -> bool {
        self.components >= required.components
    }
}

impl fmt::Display for WebView2Version {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "{}.{}.{}.{}",
            self.components[0], self.components[1], self.components[2], self.components[3]
        )?;
        if let Some(channel) = self.channel {
            write!(formatter, " {channel}")?;
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum VersionParseError {
    Empty,
    TooLong,
    InvalidWhitespace,
    InvalidChannel,
    WrongComponentCount,
    InvalidComponent,
    ComponentOverflow,
}

impl fmt::Display for VersionParseError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Empty => "version is empty",
            Self::TooLong => "version is longer than 64 bytes",
            Self::InvalidWhitespace => "version contains unsupported whitespace",
            Self::InvalidChannel => "version has an unknown browser channel suffix",
            Self::WrongComponentCount => "version must contain exactly four numeric components",
            Self::InvalidComponent => "version component is not an unsigned ASCII integer",
            Self::ComponentOverflow => "version component exceeds u32",
        })
    }
}

impl std::error::Error for VersionParseError {}

impl FromStr for WebView2Version {
    type Err = VersionParseError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        if value.is_empty() {
            return Err(VersionParseError::Empty);
        }
        if value.len() > 64 {
            return Err(VersionParseError::TooLong);
        }
        if value.trim() != value
            || value
                .bytes()
                .any(|byte| byte.is_ascii_whitespace() && byte != b' ')
        {
            return Err(VersionParseError::InvalidWhitespace);
        }

        let mut fields = value.split(' ');
        let numeric = fields.next().ok_or(VersionParseError::Empty)?;
        let channel = match fields.next() {
            None => None,
            Some("") => return Err(VersionParseError::InvalidWhitespace),
            Some(channel) => {
                Some(Channel::parse(channel).ok_or(VersionParseError::InvalidChannel)?)
            }
        };
        if fields.next().is_some() {
            return Err(VersionParseError::InvalidWhitespace);
        }

        let mut components = [0_u32; 4];
        let mut parsed = numeric.split('.');
        for component in &mut components {
            let raw = parsed
                .next()
                .ok_or(VersionParseError::WrongComponentCount)?;
            if raw.is_empty() || !raw.bytes().all(|byte| byte.is_ascii_digit()) {
                return Err(VersionParseError::InvalidComponent);
            }
            *component = raw
                .parse()
                .map_err(|_| VersionParseError::ComponentOverflow)?;
        }
        if parsed.next().is_some() {
            return Err(VersionParseError::WrongComponentCount);
        }

        Ok(Self {
            components,
            channel,
        })
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AdmissionError {
    InvalidVersion(VersionParseError),
    PreviewChannel(Channel),
}

impl fmt::Display for AdmissionError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidVersion(error) => write!(formatter, "invalid reported version: {error}"),
            Self::PreviewChannel(channel) => write!(
                formatter,
                "the {channel} browser channel is not an Evergreen WebView2 Runtime"
            ),
        }
    }
}

impl std::error::Error for AdmissionError {}

/// Admit any well-formed Evergreen stable runtime. An outdated one is reported
/// by [`assess_runtime`] as an update advisory rather than refused.
pub fn admit_runtime(reported: &str) -> Result<WebView2Version, AdmissionError> {
    let version = reported
        .parse::<WebView2Version>()
        .map_err(AdmissionError::InvalidVersion)?;
    if let Some(channel) = version.channel() {
        return Err(AdmissionError::PreviewChannel(channel));
    }
    Ok(version)
}

/// Admit the runtime and report an outdated version or maintenance state as
/// non-fatal advisories.
pub fn assess_runtime(
    reported: &str,
    unix_seconds: u64,
) -> Result<(WebView2Version, RuntimeSecurityAdvisories), AdmissionError> {
    let version = admit_runtime(reported)?;
    let mut advisories = RuntimeSecurityAdvisories::new().with_optional(overdue_review_advisory(
        unix_seconds,
        SECURITY_FLOOR_REVIEW_DEADLINE_EXCLUSIVE_UNIX_SECONDS,
    ));
    if version.components()[0] > REVIEWED_STABLE_MAJOR {
        advisories.insert(RuntimeSecurityAdvisory::unreviewed_runtime());
    } else if !version.is_at_least(LATEST_REVIEWED) || !version.is_at_least(SECURITY_FLOOR) {
        advisories.insert(RuntimeSecurityAdvisory::update_recommended(
            RuntimeSecurityUpdateTarget::BrowserRuntime,
        ));
    }
    Ok((version, advisories))
}

/// What to tell the person about the version [`assess_runtime`] admitted.
pub fn behind(version: WebView2Version, advisories: RuntimeSecurityAdvisories) -> Option<Behind> {
    advisories
        .contains(RuntimeSecurityAdvisory::update_recommended(
            RuntimeSecurityUpdateTarget::BrowserRuntime,
        ))
        .then(|| Behind::Update {
            part: Part::WebView2,
            has: version.to_string(),
            needs: LATEST_REVIEWED_TEXT,
        })
}

/// Resolve a WebView2 user-data directory to the filesystem object used for
/// security comparisons. A symlink is never an acceptable boundary, even if
/// it currently resolves inside the expected root: another process could
/// retarget it after admission.
pub fn canonical_user_data_directory(path: &Path) -> io::Result<PathBuf> {
    if !path.is_absolute() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "WebView2 user-data path must be absolute",
        ));
    }
    if path.components().any(|component| {
        matches!(
            component,
            std::path::Component::CurDir | std::path::Component::ParentDir
        )
    }) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "WebView2 user-data path contains relative traversal components",
        ));
    }
    // Checking only the leaf misses `<junction>/ordinary-child`. Walk every
    // existing component through the drive/UNC root so a retargetable ancestor
    // cannot canonicalize to the expected directory and pass equality.
    for ancestor in path.ancestors() {
        let metadata = std::fs::symlink_metadata(ancestor)?;
        #[cfg(target_os = "windows")]
        let is_reparse_point = {
            use std::os::windows::fs::MetadataExt;
            // FILE_ATTRIBUTE_REPARSE_POINT. FileType::is_symlink does not
            // cover junctions, mount points, and other redirectors.
            metadata.file_attributes() & 0x400 != 0
        };
        #[cfg(not(target_os = "windows"))]
        let is_reparse_point = false;
        if metadata.file_type().is_symlink() || is_reparse_point || !metadata.is_dir() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!(
                    "WebView2 user-data path has a redirecting/non-directory component: {}",
                    ancestor.display()
                ),
            ));
        }
    }
    path.canonicalize()
}

/// Resolve the app's data root once, at startup, to the directory it really is.
///
/// Windows lets a person's profile live on another drive behind a junction
/// (`C:\Users\name` → `D:\Users\name`). Every WebView2 user-data path is built
/// under this root, and [`canonical_user_data_directory`] refuses any
/// redirecting component, so the root is resolved through what redirects
/// above it here, once, and everything below is built on the resolved
/// directory: a junction retargeted later no longer leads anywhere Zephium
/// uses. The root itself is Zephium's own directory and must not redirect,
/// and the resolved root passes the same walk as every user-data path, so
/// nothing at or below it can redirect either.
///
/// The result keeps the ordinary Win32 spelling (`D:\…`) where that names the
/// same directory: WebView2 refuses some extensions given a `\\?\` path.
pub fn resolve_data_root(path: &Path) -> io::Result<PathBuf> {
    if !path.is_absolute() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "data root must be absolute",
        ));
    }
    if path.components().any(|component| {
        matches!(
            component,
            std::path::Component::CurDir | std::path::Component::ParentDir
        )
    }) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "data root contains relative traversal components",
        ));
    }
    let metadata = std::fs::symlink_metadata(path)?;
    #[cfg(target_os = "windows")]
    let is_reparse_point = {
        use std::os::windows::fs::MetadataExt;
        metadata.file_attributes() & 0x400 != 0
    };
    #[cfg(not(target_os = "windows"))]
    let is_reparse_point = false;
    if metadata.file_type().is_symlink() || is_reparse_point || !metadata.is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!(
                "data root is itself a redirecting/non-directory path: {}",
                path.display()
            ),
        ));
    }
    let resolved = canonical_user_data_directory(&path.canonicalize()?)?;
    Ok(win32_spelling(&resolved)
        .filter(|plain| plain.canonicalize().is_ok_and(|again| again == resolved))
        .unwrap_or(resolved))
}

/// `\\?\D:\rest` as `D:\rest`; other spellings have no plain form here.
fn win32_spelling(path: &Path) -> Option<PathBuf> {
    use std::path::{Component, Prefix};
    let mut components = path.components();
    let Some(Component::Prefix(prefix)) = components.next() else {
        return None;
    };
    let Prefix::VerbatimDisk(drive) = prefix.kind() else {
        return None;
    };
    let mut plain = PathBuf::from(format!("{}:\\", char::from(drive)));
    for component in components {
        match component {
            Component::RootDir => {}
            Component::Normal(part) => plain.push(part),
            _ => return None,
        }
    }
    Some(plain)
}

/// Compare the actual directory reported by `ICoreWebView2Environment7`
/// against the directory Zephium assigned to the environment. Both operands
/// are resolved independently so spelling, relative components, and Windows
/// long-path prefixes cannot make different filesystem objects appear equal.
pub fn user_data_directory_matches(expected: &Path, actual: &Path) -> io::Result<bool> {
    Ok(canonical_user_data_directory(expected)? == canonical_user_data_directory(actual)?)
}

#[cfg(any(target_os = "windows", test))]
fn acquire_lifecycle_lock<T>(
    operation: &str,
    mut open: impl FnMut() -> io::Result<T>,
    mut elapsed: impl FnMut() -> std::time::Duration,
    mut sleep: impl FnMut(std::time::Duration),
) -> io::Result<T> {
    use std::time::Duration;

    let timeout = Duration::from_secs(10);
    let backoff = Duration::from_millis(100);
    loop {
        let error = match open() {
            Ok(lease) => return Ok(lease),
            Err(error) => error,
        };
        let remaining = timeout.saturating_sub(elapsed());
        // ERROR_SHARING_VIOLATION / ERROR_LOCK_VIOLATION: another handle may
        // outlive the single-instance notification window during shutdown.
        if !matches!(error.raw_os_error(), Some(32 | 33)) || remaining.is_zero() {
            return Err(io::Error::new(
                error.kind(),
                format!("{operation}: {error}"),
            ));
        }
        sleep(backoff.min(remaining));
    }
}

pub const fn security_floor_review_is_current(unix_seconds: u64) -> bool {
    unix_seconds >= LATEST_REVIEWED_PUBLISHED_UNIX_SECONDS
        && unix_seconds < SECURITY_FLOOR_REVIEW_DEADLINE_EXCLUSIVE_UNIX_SECONDS
}

/// Production release additionally requires the vendor to have published all
/// security fixes it has publicly declared pending for the Stable channel.
pub const fn production_release_security_is_current(unix_seconds: u64) -> bool {
    security_floor_review_is_current(unix_seconds)
        && !PRODUCTION_RELEASE_BLOCKED_ON_OUTSTANDING_VENDOR_FIX
        // Merely flipping the blocker is insufficient: the admitted floor
        // must name a Stable release published after the vendor's notice.
        && LATEST_REVIEWED_PUBLISHED_UNIX_SECONDS > OUTSTANDING_VENDOR_FIX_NOTICE_UNIX_SECONDS
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::time::Duration;

    #[test]
    fn lifecycle_lock_retries_contention_until_open_succeeds() {
        for code in [32, 33] {
            let elapsed = Cell::new(Duration::ZERO);
            let mut attempts = 0;
            let lease = acquire_lifecycle_lock(
                "privileged runtime lifecycle lock",
                || {
                    attempts += 1;
                    if attempts <= 3 {
                        Err(io::Error::from_raw_os_error(code))
                    } else {
                        Ok("lease")
                    }
                },
                || elapsed.get(),
                |delay| {
                    assert_eq!(delay, Duration::from_millis(100));
                    elapsed.set(elapsed.get() + delay);
                },
            )
            .unwrap();
            assert_eq!(lease, "lease");
            assert_eq!(attempts, 4);
            assert_eq!(elapsed.get(), Duration::from_millis(300));
        }
    }

    #[test]
    fn lifecycle_lock_stops_after_ten_seconds_with_operation_and_os_error() {
        for operation in [
            "privileged runtime lifecycle lock",
            "private runtime lifecycle lock",
        ] {
            for code in [32, 33] {
                let elapsed = Cell::new(Duration::ZERO);
                let mut attempts = 0;
                let error = acquire_lifecycle_lock::<()>(
                    operation,
                    || {
                        attempts += 1;
                        Err(io::Error::from_raw_os_error(code))
                    },
                    || elapsed.get(),
                    |delay| elapsed.set(elapsed.get() + delay),
                )
                .unwrap_err();
                assert_eq!(attempts, 101);
                assert_eq!(elapsed.get(), Duration::from_secs(10));
                assert_eq!(error.kind(), io::Error::from_raw_os_error(code).kind());
                assert_eq!(
                    error.to_string(),
                    format!("{operation}: {}", io::Error::from_raw_os_error(code))
                );
            }
        }
    }

    #[test]
    fn lifecycle_lock_does_not_retry_other_errors() {
        for code in [2, 5, 112] {
            let mut attempts = 0;
            let error = acquire_lifecycle_lock::<()>(
                "private runtime lifecycle lock",
                || {
                    attempts += 1;
                    Err(io::Error::from_raw_os_error(code))
                },
                || Duration::ZERO,
                |_| panic!("unrelated errors must not wait"),
            )
            .unwrap_err();
            assert_eq!(attempts, 1);
            assert_eq!(
                error.to_string(),
                format!(
                    "private runtime lifecycle lock: {}",
                    io::Error::from_raw_os_error(code)
                )
            );
        }
    }

    #[test]
    fn lifecycle_lock_bounds_backoff_by_remaining_time() {
        let elapsed = Cell::new(Duration::ZERO);
        let mut attempts = 0;
        let error = acquire_lifecycle_lock::<()>(
            "privileged runtime lifecycle lock",
            || {
                attempts += 1;
                // Time spent opening the file counts against the deadline.
                elapsed.set(elapsed.get() + Duration::from_millis(9990));
                Err(io::Error::from_raw_os_error(32))
            },
            || elapsed.get(),
            |delay| {
                assert_eq!(delay, Duration::from_millis(10));
                elapsed.set(elapsed.get() + delay);
            },
        )
        .unwrap_err();
        assert_eq!(attempts, 2);
        assert!(error
            .to_string()
            .starts_with("privileged runtime lifecycle lock:"));
    }

    const OVERDUE: u64 = SECURITY_FLOOR_REVIEW_DEADLINE_EXCLUSIVE_UNIX_SECONDS
        + crate::runtime_security::RUNTIME_REVIEW_GRACE_SECONDS;

    #[test]
    fn parses_every_documented_channel_and_stable_runtime() {
        let stable: WebView2Version = "151.0.4129.59".parse().unwrap();
        assert_eq!(stable.components(), [151, 0, 4129, 59]);
        assert_eq!(stable.channel(), None);
        assert_eq!(stable.to_string(), "151.0.4129.59");

        for (suffix, expected) in [
            ("beta", Channel::Beta),
            ("dev", Channel::Dev),
            ("canary", Channel::Canary),
        ] {
            let version: WebView2Version = format!("151.0.4129.59 {suffix}").parse().unwrap();
            assert_eq!(version.channel(), Some(expected));
            assert_eq!(version.to_string(), format!("151.0.4129.59 {suffix}"));
        }
    }

    #[test]
    fn parser_rejects_malformed_and_ambiguous_versions() {
        let cases = [
            "",
            "151",
            "151.0.4129",
            "151.0.4129.59.1",
            ".0.4129.59",
            "151..4129.59",
            "151.0.4129.",
            "+151.0.4129.59",
            "-151.0.4129.59",
            "１５１.0.4129.59",
            "151.0.4129.59 ",
            " 151.0.4129.59",
            "151.0.4129.59  beta",
            "151.0.4129.59\tbeta",
            "151.0.4129.59 stable",
            "151.0.4129.59 Beta",
            "151.0.4129.59 beta extra",
            "4294967296.0.0.0",
        ];
        for value in cases {
            assert!(
                value.parse::<WebView2Version>().is_err(),
                "unexpectedly accepted {value:?}"
            );
        }
        assert_eq!(
            "1".repeat(65).parse::<WebView2Version>(),
            Err(VersionParseError::TooLong)
        );
    }

    #[test]
    fn numeric_order_compares_all_four_components() {
        let required = WebView2Version::stable(151, 0, 4129, 86);
        for older in [
            WebView2Version::stable(150, u32::MAX, u32::MAX, u32::MAX),
            WebView2Version::stable(151, 0, 4128, u32::MAX),
            WebView2Version::stable(151, 0, 4129, 85),
        ] {
            assert!(!older.is_at_least(required), "{older} must be older");
        }
        for accepted in [
            required,
            WebView2Version::stable(151, 0, 4129, 87),
            WebView2Version::stable(151, 0, 4130, 0),
            WebView2Version::stable(152, 0, 0, 0),
        ] {
            assert!(
                accepted.is_at_least(required),
                "{accepted} must satisfy floor"
            );
        }
    }

    #[test]
    fn admission_rejects_only_invalid_and_preview_runtimes() {
        assert_eq!(admit_runtime(SECURITY_FLOOR_TEXT), Ok(SECURITY_FLOOR));
        assert!(admit_runtime(LATEST_REVIEWED_TEXT).is_ok());
        assert_eq!(
            assess_runtime("120.0.2210.91", LATEST_REVIEWED_PUBLISHED_UNIX_SECONDS),
            Ok((
                WebView2Version::stable(120, 0, 2210, 91),
                RuntimeSecurityAdvisories::from_advisory(
                    RuntimeSecurityAdvisory::update_recommended(
                        RuntimeSecurityUpdateTarget::BrowserRuntime,
                    ),
                ),
            ))
        );
        assert_eq!(
            admit_runtime("156.0.4314.42 beta"),
            Err(AdmissionError::PreviewChannel(Channel::Beta))
        );
        assert!(matches!(
            admit_runtime("not-a-version"),
            Err(AdmissionError::InvalidVersion(_))
        ));
    }

    #[test]
    fn maintenance_deadline_is_an_exclusive_utc_boundary() {
        assert!(!security_floor_review_is_current(0));
        assert!(!security_floor_review_is_current(
            LATEST_REVIEWED_PUBLISHED_UNIX_SECONDS - 1
        ));
        assert!(security_floor_review_is_current(
            LATEST_REVIEWED_PUBLISHED_UNIX_SECONDS
        ));
        assert!(security_floor_review_is_current(
            SECURITY_FLOOR_REVIEW_DEADLINE_EXCLUSIVE_UNIX_SECONDS - 1
        ));
        assert!(!security_floor_review_is_current(
            SECURITY_FLOOR_REVIEW_DEADLINE_EXCLUSIVE_UNIX_SECONDS
        ));
        assert!(!security_floor_review_is_current(u64::MAX));
    }

    #[test]
    fn january_security_review_covers_release_and_recommends_stable_159() {
        let reviewed_at = 1_798_761_600; // 2027-01-01T00:00:00Z.
        assert!(production_release_security_is_current(reviewed_at));
        assert!(security_floor_review_is_current(1_799_452_799));
        assert!(!security_floor_review_is_current(1_799_452_800));
        assert_eq!(
            assess_runtime("159.0.4402.78", reviewed_at),
            Ok((
                WebView2Version::stable(159, 0, 4402, 78),
                RuntimeSecurityAdvisories::new(),
            ))
        );
        for previous in ["159.0.4402.72", "158.0.4370.61", "157.0.4341.46"] {
            let (_, advisories) = assess_runtime(previous, reviewed_at).unwrap();
            assert_eq!(
                advisories,
                RuntimeSecurityAdvisories::from_advisory(
                    RuntimeSecurityAdvisory::update_recommended(
                        RuntimeSecurityUpdateTarget::BrowserRuntime,
                    )
                ),
                "{previous} must recommend the December security release"
            );
        }
    }

    #[test]
    fn assessment_separates_floor_recommendation_review_age_and_future_stable_line() {
        let floor_advisories = if SECURITY_FLOOR != LATEST_REVIEWED {
            RuntimeSecurityAdvisories::from_advisory(RuntimeSecurityAdvisory::update_recommended(
                RuntimeSecurityUpdateTarget::BrowserRuntime,
            ))
        } else {
            RuntimeSecurityAdvisories::new()
        };
        assert_eq!(
            assess_runtime(SECURITY_FLOOR_TEXT, LATEST_REVIEWED_PUBLISHED_UNIX_SECONDS),
            Ok((SECURITY_FLOOR, floor_advisories))
        );
        assert_eq!(
            assess_runtime(LATEST_REVIEWED_TEXT, LATEST_REVIEWED_PUBLISHED_UNIX_SECONDS),
            Ok((LATEST_REVIEWED, RuntimeSecurityAdvisories::new()))
        );
        assert_eq!(
            assess_runtime("160.0.0.0", LATEST_REVIEWED_PUBLISHED_UNIX_SECONDS),
            Ok((
                WebView2Version::stable(160, 0, 0, 0),
                RuntimeSecurityAdvisories::from_advisory(
                    RuntimeSecurityAdvisory::unreviewed_runtime(),
                )
            ))
        );
        assert_eq!(
            assess_runtime(LATEST_REVIEWED_TEXT, OVERDUE),
            Ok((
                LATEST_REVIEWED,
                RuntimeSecurityAdvisories::from_advisory(RuntimeSecurityAdvisory::review_overdue(),)
            ))
        );

        let (_, combined) = assess_runtime("160.0.0.0", OVERDUE).unwrap();
        assert!(combined.contains(RuntimeSecurityAdvisory::review_overdue()));
        assert!(combined.contains(RuntimeSecurityAdvisory::unreviewed_runtime()));
    }

    #[test]
    fn post_notice_stable_floor_resolves_the_vendor_release_blocker() {
        let production_release_blocked =
            std::hint::black_box(PRODUCTION_RELEASE_BLOCKED_ON_OUTSTANDING_VENDOR_FIX);
        let latest_published = std::hint::black_box(LATEST_REVIEWED_PUBLISHED_UNIX_SECONDS);
        let vendor_notice = std::hint::black_box(OUTSTANDING_VENDOR_FIX_NOTICE_UNIX_SECONDS);

        assert_eq!(admit_runtime(SECURITY_FLOOR_TEXT), Ok(SECURITY_FLOOR));
        assert!(security_floor_review_is_current(latest_published));
        assert!(!production_release_blocked);
        assert!(latest_published > vendor_notice);
        assert!(production_release_security_is_current(latest_published));
    }

    #[test]
    fn the_previous_stable_release_recommends_an_update() {
        assert_eq!(
            assess_runtime("155.0.4283.62", LATEST_REVIEWED_PUBLISHED_UNIX_SECONDS),
            Ok((
                WebView2Version::stable(155, 0, 4283, 62),
                RuntimeSecurityAdvisories::from_advisory(
                    RuntimeSecurityAdvisory::update_recommended(
                        RuntimeSecurityUpdateTarget::BrowserRuntime,
                    ),
                )
            ))
        );
    }

    #[test]
    fn every_security_relevant_environment_override_is_rejected_by_presence() {
        for expected in SECURITY_RELEVANT_ENVIRONMENT_OVERRIDES {
            assert_eq!(
                first_present_environment_override(|name| name == expected),
                Some(expected)
            );
        }
        assert_eq!(first_present_environment_override(|_| false), None);
    }

    #[test]
    fn user_data_directory_match_uses_canonical_directory_identity() {
        let temp = tempfile::tempdir().unwrap();
        let temp_root = temp.path().canonicalize().unwrap();
        let expected = temp_root.join("expected");
        let other = temp_root.join("other");
        std::fs::create_dir(&expected).unwrap();
        std::fs::create_dir(&other).unwrap();
        std::fs::create_dir(expected.join("child")).unwrap();

        assert!(user_data_directory_matches(&expected, &expected).unwrap());
        // `Path::components` intentionally normalizes a harmless trailing `.`.
        assert!(user_data_directory_matches(&expected, &expected.join(".")).unwrap());
        assert!(!user_data_directory_matches(&expected, &other).unwrap());
        // PathBuf::join normalizes `..` on Windows verbatim paths. Preserve the
        // actual rejected input rather than testing an already-normalized path.
        let mut parent_input = expected.as_os_str().to_os_string();
        parent_input.push(format!("{0}child{0}..", std::path::MAIN_SEPARATOR));
        assert_eq!(
            user_data_directory_matches(&expected, Path::new(&parent_input))
                .unwrap_err()
                .kind(),
            io::ErrorKind::InvalidInput
        );
    }

    #[cfg(unix)]
    #[test]
    fn user_data_directory_match_rejects_symlink_aliases() {
        use std::os::unix::fs::symlink;

        let temp = tempfile::tempdir().unwrap();
        let temp_root = temp.path().canonicalize().unwrap();
        let expected = temp_root.join("expected");
        let alias = temp_root.join("alias");
        std::fs::create_dir(&expected).unwrap();
        symlink(&expected, &alias).unwrap();

        assert_eq!(
            user_data_directory_matches(&expected, &alias)
                .unwrap_err()
                .kind(),
            io::ErrorKind::InvalidData
        );
    }

    #[cfg(unix)]
    #[test]
    fn user_data_directory_match_rejects_redirecting_ancestor() {
        use std::os::unix::fs::symlink;

        let temp = tempfile::tempdir().unwrap();
        let temp_root = temp.path().canonicalize().unwrap();
        let expected_parent = temp_root.join("expected-parent");
        let expected = expected_parent.join("profile");
        std::fs::create_dir_all(&expected).unwrap();
        let alias_parent = temp_root.join("alias-parent");
        symlink(&expected_parent, &alias_parent).unwrap();
        let alias = alias_parent.join("profile");

        assert_eq!(
            user_data_directory_matches(&expected, &alias)
                .unwrap_err()
                .kind(),
            io::ErrorKind::InvalidData
        );
    }

    /// A directory junction, as Windows makes one for a moved profile.
    #[cfg(windows)]
    fn junction(link: &Path, target: &Path) {
        let status = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(link)
            .arg(target)
            .stdout(std::process::Stdio::null())
            .status()
            .unwrap();
        assert!(status.success(), "mklink /J {}", link.display());
    }

    #[cfg(windows)]
    #[test]
    fn a_profile_behind_a_junction_is_resolved_once_and_nothing_below_may_redirect() {
        let temp = tempfile::tempdir().unwrap();
        let temp_root = temp.path().canonicalize().unwrap();
        // `C:\Users\name` → `D:\Users\name`, as in #447.
        let real = temp_root.join("moved").join("name");
        let real_root = real.join("AppData").join("Roaming").join("app.zephium");
        std::fs::create_dir_all(&real_root).unwrap();
        let profile = temp_root.join("name");
        junction(&profile, &real);
        let root = profile.join("AppData").join("Roaming").join("app.zephium");

        // The user-data walk still refuses the junction: that is the report.
        assert_eq!(
            canonical_user_data_directory(&root).unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );

        let resolved = resolve_data_root(&root).unwrap();
        assert!(
            !resolved.as_os_str().to_string_lossy().starts_with(r"\\?\"),
            "kept the ordinary spelling: {}",
            resolved.display()
        );
        assert_eq!(
            resolved.canonicalize().unwrap(),
            real_root.canonicalize().unwrap()
        );
        // What is built on the resolved root passes the strict walk.
        let main = resolved.join("privileged-runtime");
        std::fs::create_dir(&main).unwrap();
        assert!(user_data_directory_matches(&main, &main).unwrap());

        // Retargeting the profile junction afterwards changes nothing in use.
        let other = temp_root.join("other").join("name");
        std::fs::create_dir_all(other.join("AppData").join("Roaming").join("app.zephium")).unwrap();
        std::fs::remove_dir(&profile).unwrap();
        junction(&profile, &other);
        assert_eq!(
            main.canonicalize().unwrap(),
            real_root.canonicalize().unwrap().join("privileged-runtime")
        );

        // A junction at or below the resolved root is still refused.
        let elsewhere = temp_root.join("elsewhere");
        std::fs::create_dir(&elsewhere).unwrap();
        std::fs::create_dir(elsewhere.join("profile")).unwrap();
        let below = resolved.join("web-content");
        junction(&below, &elsewhere);
        assert_eq!(
            canonical_user_data_directory(&below.join("profile"))
                .unwrap_err()
                .kind(),
            io::ErrorKind::InvalidData
        );
    }

    #[cfg(windows)]
    #[test]
    fn a_data_root_that_is_itself_a_junction_is_refused() {
        let temp = tempfile::tempdir().unwrap();
        let temp_root = temp.path().canonicalize().unwrap();
        let elsewhere = temp_root.join("elsewhere");
        std::fs::create_dir(&elsewhere).unwrap();
        let root = temp_root.join("app.zephium");
        junction(&root, &elsewhere);
        assert_eq!(
            resolve_data_root(&root).unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
    }

    #[test]
    fn a_malformed_or_missing_data_root_is_refused() {
        let temp = tempfile::tempdir().unwrap();
        let temp_root = temp.path().canonicalize().unwrap();
        assert_eq!(
            resolve_data_root(Path::new("relative-root"))
                .unwrap_err()
                .kind(),
            io::ErrorKind::InvalidInput
        );
        let mut traversal = temp_root.join("root").into_os_string();
        traversal.push(format!("{0}child{0}..", std::path::MAIN_SEPARATOR));
        assert_eq!(
            resolve_data_root(Path::new(&traversal)).unwrap_err().kind(),
            io::ErrorKind::InvalidInput
        );
        assert_eq!(
            resolve_data_root(&temp_root.join("missing"))
                .unwrap_err()
                .kind(),
            io::ErrorKind::NotFound
        );
        let file = temp_root.join("a-file");
        std::fs::write(&file, b"").unwrap();
        assert_eq!(
            resolve_data_root(&file).unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
        let direct = temp_root.join("direct");
        std::fs::create_dir(&direct).unwrap();
        assert_eq!(
            resolve_data_root(&direct).unwrap().canonicalize().unwrap(),
            direct.canonicalize().unwrap()
        );
    }

    #[cfg(windows)]
    #[test]
    fn only_a_verbatim_drive_path_has_a_plain_spelling() {
        assert_eq!(
            win32_spelling(Path::new(r"\\?\D:\Users\name\AppData")),
            Some(PathBuf::from(r"D:\Users\name\AppData"))
        );
        assert_eq!(win32_spelling(Path::new(r"\\?\UNC\server\share\x")), None);
        assert_eq!(win32_spelling(Path::new(r"D:\already\plain")), None);
    }

    #[cfg(unix)]
    #[test]
    fn a_symlinked_data_root_is_refused() {
        use std::os::unix::fs::symlink;
        let temp = tempfile::tempdir().unwrap();
        let temp_root = temp.path().canonicalize().unwrap();
        let real = temp_root.join("real");
        std::fs::create_dir(&real).unwrap();
        let root = temp_root.join("root");
        symlink(&real, &root).unwrap();
        assert_eq!(
            resolve_data_root(&root).unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
    }
}
