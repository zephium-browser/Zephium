//! Typed projections of Prism jobs for the frame. Byte counts are `f64`:
//! TypeScript has no 64-bit integer, and `f64` is exact well past any file.

use serde::{Deserialize, Serialize};

use crate::policy::MediaSite;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum PrismJobKind {
    File,
    Media,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum PrismStatus {
    Queued,
    Probing,
    Downloading,
    DownloadingVideo,
    DownloadingAudio,
    Merging,
    Converting,
    Finalizing,
    Paused,
    Completed,
    Failed,
    Cancelled,
}

impl PrismStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Probing => "probing",
            Self::Downloading => "downloading",
            Self::DownloadingVideo => "downloading_video",
            Self::DownloadingAudio => "downloading_audio",
            Self::Merging => "merging",
            Self::Converting => "converting",
            Self::Finalizing => "finalizing",
            Self::Paused => "paused",
            Self::Completed => "completed",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
        }
    }

    pub fn parse(value: &str) -> Self {
        match value {
            "queued" => Self::Queued,
            "probing" => Self::Probing,
            "downloading" => Self::Downloading,
            "downloading_video" => Self::DownloadingVideo,
            "downloading_audio" => Self::DownloadingAudio,
            "merging" => Self::Merging,
            "converting" => Self::Converting,
            "finalizing" => Self::Finalizing,
            "completed" => Self::Completed,
            "cancelled" => Self::Cancelled,
            "failed" => Self::Failed,
            // A job that was running when the app stopped resumes as paused.
            _ => Self::Paused,
        }
    }

    pub fn is_finished(self) -> bool {
        matches!(self, Self::Completed | Self::Failed | Self::Cancelled)
    }

    pub fn is_running(self) -> bool {
        !self.is_finished() && !matches!(self, Self::Paused | Self::Queued)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum PrismSegmentStatus {
    Active,
    Idle,
    Done,
    Retrying,
    Failed,
}

/// One connection's share of a file, for the multi-segment bar.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
pub struct PrismSegmentView {
    pub start: f64,
    pub end: f64,
    pub pos: f64,
    pub status: PrismSegmentStatus,
}

/// Most segments sent to the frame per job.
pub const MAX_VIEW_SEGMENTS: usize = 32;

/// Why a job failed, as a fixed, non-identifying code.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum PrismErrorCode {
    Network,
    Server,
    Authentication,
    LinkExpired,
    NotAFile,
    Integrity,
    DiskFull,
    Storage,
    ToolsMissing,
    ToolFailed,
    Unsupported,
    Drm,
    Internal,
}

impl PrismErrorCode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Network => "network",
            Self::Server => "server",
            Self::Authentication => "authentication",
            Self::LinkExpired => "link_expired",
            Self::NotAFile => "not_a_file",
            Self::Integrity => "integrity",
            Self::DiskFull => "disk_full",
            Self::Storage => "storage",
            Self::ToolsMissing => "tools_missing",
            Self::ToolFailed => "tool_failed",
            Self::Unsupported => "unsupported",
            Self::Drm => "drm",
            Self::Internal => "internal",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        Some(match value {
            "network" => Self::Network,
            "server" => Self::Server,
            "authentication" => Self::Authentication,
            "link_expired" => Self::LinkExpired,
            "not_a_file" => Self::NotAFile,
            "integrity" => Self::Integrity,
            "disk_full" => Self::DiskFull,
            "storage" => Self::Storage,
            "tools_missing" => Self::ToolsMissing,
            "tool_failed" => Self::ToolFailed,
            "unsupported" => Self::Unsupported,
            "drm" => Self::Drm,
            "internal" => Self::Internal,
            _ => return None,
        })
    }

    pub(crate) fn from_engine(error: &prism_engine::EngineError) -> Self {
        use prism_engine::EngineError as E;
        match error {
            E::Http { .. } => Self::Server,
            E::Network { .. } | E::Timeout => Self::Network,
            E::NoSpace { .. } => Self::DiskFull,
            E::Io { .. } | E::FileExists { .. } => Self::Storage,
            E::ValidatorMismatch | E::ChecksumMismatch { .. } => Self::Integrity,
            E::AuthRequired => Self::Authentication,
            E::LinkExpired => Self::LinkExpired,
            E::BrowserCheck | E::WebPage => Self::NotAFile,
            E::InvalidUrl { .. } | E::RangeNotSupported => Self::Unsupported,
            _ => Self::Internal,
        }
    }

    /// A short, safe account of a video tool failure for the person; `None`
    /// for failures the code alone describes.
    pub(crate) fn detail_of_video(error: &prism_video::VideoError) -> Option<String> {
        match error {
            prism_video::VideoError::ToolFailed { message, .. } => error_detail(message),
            _ => None,
        }
    }

    pub(crate) fn from_video(error: &prism_video::VideoError) -> Self {
        use prism_video::VideoError as E;
        match error {
            E::ToolMissing(_) => Self::ToolsMissing,
            E::ToolFailed { .. } => Self::ToolFailed,
            E::Http(_) | E::HttpStatus { .. } => Self::Network,
            E::Io(_) => Self::Storage,
            E::ChecksumMismatch { .. } => Self::Integrity,
            _ => Self::Internal,
        }
    }
}

/// One job as the Downloads page and the indicator see it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
pub struct PrismJobView {
    pub id: String,
    pub kind: PrismJobKind,
    pub url: String,
    pub file_name: String,
    pub dir: String,
    pub status: PrismStatus,
    pub bytes_done: f64,
    pub total_bytes: Option<f64>,
    pub speed_bps: f64,
    pub eta_secs: Option<f64>,
    pub active_connections: u32,
    pub segments: Vec<PrismSegmentView>,
    pub storage_profile: String,
    pub media_site: Option<MediaSite>,
    pub thumbnail_url: Option<String>,
    pub page_title: Option<String>,
    pub format_preset: Option<String>,
    pub error: Option<PrismErrorCode>,
    /// What the video tool said when it stopped, cleaned of addresses'
    /// query strings, secrets and local paths ([`error_detail`]). Kept for
    /// the session only, never stored.
    #[serde(default)]
    pub error_detail: Option<String>,
    /// Saved from an address the fallback REST API gave, not by yt-dlp.
    #[serde(default)]
    pub via_fallback: bool,
    pub created_at: f64,
}

/// Longest error detail shown, in characters.
pub const MAX_ERROR_DETAIL: usize = 240;

/// Words whose value is a secret wherever they appear as `name=value`.
const SECRET_KEYS: &[&str] = &[
    "cookie",
    "cookies",
    "token",
    "auth",
    "authorization",
    "session",
    "sessionid",
    "sid",
    "password",
    "passwd",
    "pass",
    "key",
    "apikey",
    "api_key",
    "signature",
    "sig",
    "secret",
    "bearer",
    "access_token",
    "csrftoken",
    "ds_user_id",
];

/// One line of a yt-dlp error, safe to show: control characters removed,
/// web addresses cut to scheme, host and path (their query strings carry
/// signatures and tokens), `name=value` secrets and `Bearer`/`Cookie:`
/// values hidden, local paths under a user folder replaced, and the whole
/// cut to [`MAX_ERROR_DETAIL`] characters.
pub fn error_detail(raw: &str) -> Option<String> {
    let line = raw.lines().map(str::trim).find(|l| !l.is_empty())?;
    let mut out: Vec<String> = Vec::new();
    let mut hide_next = false;
    for word in line.split_whitespace() {
        let word: String = word.chars().filter(|c| !c.is_control()).collect();
        if hide_next {
            out.push("[hidden]".into());
            hide_next = false;
            continue;
        }
        let lower = word.to_ascii_lowercase();
        if matches!(
            lower.trim_end_matches(':'),
            "bearer" | "cookie" | "cookies" | "authorization" | "set-cookie"
        ) {
            out.push(word);
            hide_next = true;
            continue;
        }
        let trimmed = word.trim_matches(|c: char| matches!(c, '"' | '\'' | '(' | ')' | ',' | ';'));
        if let Ok(mut url) = url::Url::parse(trimmed) {
            if matches!(url.scheme(), "http" | "https") {
                url.set_query(None);
                url.set_fragment(None);
                let _ = url.set_username("");
                let _ = url.set_password(None);
                out.push(word.replace(trimmed, url.as_str()));
                continue;
            }
            if url.scheme() == "file" {
                out.push("[path]".into());
                continue;
            }
        }
        let user_path = lower.contains(":\\users\\")
            || lower.contains(":/users/")
            || lower.starts_with("/users/")
            || lower.starts_with("/home/")
            || lower.contains("\\appdata\\");
        if user_path {
            out.push("[path]".into());
            continue;
        }
        if let Some((name, _)) = word.split_once('=') {
            let name = name
                .trim_start_matches(['-', '&', '?'])
                .to_ascii_lowercase();
            if SECRET_KEYS.contains(&name.as_str()) {
                out.push(format!("{name}=[hidden]"));
                continue;
            }
        }
        out.push(word);
    }
    let text = out.join(" ");
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    let mut cut: String = text.chars().take(MAX_ERROR_DETAIL).collect();
    if text.chars().count() > MAX_ERROR_DETAIL {
        cut.push('…');
    }
    Some(cut)
}

#[cfg(test)]
mod error_detail_tests {
    use super::*;

    #[test]
    fn a_ytdlp_failure_keeps_its_reason_and_loses_its_secrets() {
        let e = prism_video::VideoError::ToolFailed {
            tool: prism_video::Tool::YtDlp,
            code: Some(1),
            message: "[youtube] dQw4w9WgXcQ: Requested format is not available. Use --list-formats"
                .into(),
        };
        assert_eq!(PrismErrorCode::from_video(&e), PrismErrorCode::ToolFailed);
        assert_eq!(
            PrismErrorCode::detail_of_video(&e).as_deref(),
            Some("[youtube] dQw4w9WgXcQ: Requested format is not available. Use --list-formats")
        );
        let leaky = "unable to download https://rr1.googlevideo.com/videoplayback?sig=AAA&pot=BBB \
                     token=abc sessionid=xyz Cookie: SID=secret; C:\\Users\\me\\AppData\\x.txt";
        let shown = error_detail(leaky).unwrap();
        for secret in [
            "AAA",
            "BBB",
            "abc",
            "xyz",
            "SID=secret",
            "Users",
            "AppData",
            "me\\",
        ] {
            assert!(!shown.contains(secret), "{secret} leaked in {shown}");
        }
        assert!(shown.contains("https://rr1.googlevideo.com/videoplayback"));
        assert!(shown.contains("token=[hidden]"));
    }

    #[test]
    fn details_are_one_short_line() {
        assert_eq!(error_detail("\n  \n"), None);
        assert_eq!(error_detail("first\nsecond").as_deref(), Some("first"));
        let long = "x ".repeat(400);
        assert!(error_detail(&long).unwrap().chars().count() <= MAX_ERROR_DETAIL + 1);
        assert_eq!(
            error_detail("bad\u{1b}[31mred").as_deref(),
            Some("bad[31mred")
        );
        let missing = prism_video::VideoError::ToolMissing(prism_video::Tool::YtDlp);
        assert_eq!(PrismErrorCode::detail_of_video(&missing), None);
    }
}
