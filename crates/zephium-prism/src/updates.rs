//! Update checks: the newest yt-dlp against the managed one, a reinstall of
//! one tool on request, and the vendored Prism fork against its upstream's
//! latest release. Every check is an unauthenticated GitHub request through
//! the default Space's proxy; nothing is installed by a check.

use serde::{Deserialize, Serialize};

use crate::manager::PrismManager;
use crate::media::{ToolInstallPhase, ToolInstallProgress, ToolsView};

/// The fork's upstream, read from `vendor/prism/FORK.toml` at build time.
const FORK_TOML: &str = include_str!("../../../vendor/prism/FORK.toml");
const UPSTREAM_REPO: &str = "FortoGraphy/prism-download-manager";

/// The `[upstream]` table's field `key` of the fork manifest.
fn upstream_field(key: &str) -> &'static str {
    let mut upstream = false;
    for line in FORK_TOML.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            upstream = line == "[upstream]";
            continue;
        }
        if !upstream {
            continue;
        }
        if let Some((name, value)) = line.split_once('=') {
            if name.trim() == key {
                return value.trim().trim_matches('"');
            }
        }
    }
    ""
}

/// The upstream version the fork is pinned at.
pub static PINNED_PRISM_VERSION: std::sync::LazyLock<&'static str> =
    std::sync::LazyLock::new(|| upstream_field("version"));
/// The upstream commit the fork is pinned at.
pub static PINNED_PRISM_COMMIT: std::sync::LazyLock<&'static str> =
    std::sync::LazyLock::new(|| upstream_field("commit"));

/// The dotted numbers of a version or tag (`v1.4.2`, `2026.12.18.232715`).
fn numbers(version: &str) -> Vec<u64> {
    version
        .trim()
        .trim_start_matches(['v', 'V'])
        .split(['.', '-', '+'])
        .map_while(|part| part.parse::<u64>().ok())
        .collect()
}

/// Whether `latest` is a newer release than `current`.
pub fn is_newer(latest: &str, current: &str) -> bool {
    let (l, c) = (numbers(latest), numbers(current));
    !l.is_empty() && !c.is_empty() && l > c
}

/// A tool the person asks to update.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum ToolChoice {
    YtDlp,
    /// ffmpeg and ffprobe, which come together.
    Ffmpeg,
}

/// The vendored Prism fork against its upstream's latest release.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct UpstreamStatus {
    pub pinned_version: String,
    /// The pinned commit, shortened.
    pub pinned_commit: String,
    /// The latest release tag, when GitHub answered.
    pub latest_version: Option<String>,
    pub update_available: bool,
    /// The release's notes, on GitHub.
    pub release_notes_url: String,
    /// How the fork is brought up to a new release (see SYNC.md).
    pub sync_command: String,
}

impl PrismManager {
    /// The tools' status with yt-dlp's newest release, without installing.
    pub async fn check_tool_updates(&self) -> ToolsView {
        let mut view = self.tools_status().await;
        if let Ok(tag) = self.inner.video.latest_ytdlp_tag().await {
            let tag: String = tag.chars().take(64).collect();
            view.yt_dlp.update_available = view
                .yt_dlp
                .version
                .as_deref()
                .is_some_and(|current| is_newer(&tag, current));
            view.yt_dlp.latest_version = Some(tag);
        }
        view
    }

    /// Reinstalls one managed tool from its newest release, verified as a
    /// first install is.
    pub async fn update_tool(
        &self,
        tool: ToolChoice,
        progress: impl Fn(ToolInstallProgress) + Send + Sync,
    ) -> Result<ToolsView, ToolsView> {
        let report = |p: prism_video::ToolProgress| {
            progress(ToolInstallProgress {
                tool: p.tool.name().to_string(),
                phase: match p.phase {
                    prism_video::ToolPhase::Resolving => ToolInstallPhase::Resolving,
                    prism_video::ToolPhase::Downloading => ToolInstallPhase::Downloading,
                    prism_video::ToolPhase::Verifying => ToolInstallPhase::Verifying,
                    prism_video::ToolPhase::Extracting => ToolInstallPhase::Extracting,
                    prism_video::ToolPhase::Installed => ToolInstallPhase::Installed,
                },
                bytes_done: p.downloaded as f64,
                total_bytes: p.total.map(|t| t as f64),
            })
        };
        let done = match tool {
            ToolChoice::YtDlp => self.inner.video.update_ytdlp().await.is_ok(),
            ToolChoice::Ffmpeg => self
                .inner
                .video
                .install_tool(prism_video::Tool::Ffprobe, &report)
                .await
                .is_ok(),
        };
        let view = self.tools_status().await;
        if done {
            Ok(view)
        } else {
            Err(view)
        }
    }

    /// The fork's pin against upstream's latest release.
    pub async fn upstream_status(&self) -> UpstreamStatus {
        let pinned = PINNED_PRISM_VERSION.to_string();
        let latest = self
            .inner
            .video
            .latest_release_tag(UPSTREAM_REPO)
            .await
            .ok()
            .map(|t| t.chars().take(64).collect::<String>());
        let notes_tag = latest.clone().unwrap_or_else(|| format!("v{pinned}"));
        UpstreamStatus {
            update_available: latest.as_deref().is_some_and(|l| is_newer(l, &pinned)),
            pinned_commit: PINNED_PRISM_COMMIT.chars().take(8).collect(),
            release_notes_url: format!(
                "https://github.com/{UPSTREAM_REPO}/releases/tag/{}",
                notes_tag
                    .chars()
                    .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
                    .collect::<String>()
            ),
            sync_command: format!(
                "cargo xtask sync-prism {}",
                latest.as_deref().unwrap_or("<tag>")
            ),
            latest_version: latest,
            pinned_version: pinned,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pin_comes_from_the_fork_manifest() {
        assert_eq!(
            numbers(&PINNED_PRISM_VERSION).len(),
            3,
            "{}",
            *PINNED_PRISM_VERSION
        );
        assert_eq!(PINNED_PRISM_COMMIT.len(), 40);
        assert!(PINNED_PRISM_COMMIT.bytes().all(|b| b.is_ascii_hexdigit()));
        assert!(FORK_TOML.contains(&format!("version = \"{}\"", *PINNED_PRISM_VERSION)));
    }

    #[test]
    fn versions_compare_by_their_numbers() {
        assert!(is_newer("v1.4.2", "1.4.1"));
        assert!(is_newer("1.10.0", "1.9.9"));
        assert!(!is_newer("v1.4.1", "1.4.1"));
        assert!(!is_newer("1.4.0", "1.4.1"));
        assert!(is_newer("2026.12.20", "2026.12.18.232715"));
        assert!(!is_newer("2026.12.18", "2026.12.18.232715"));
        assert!(is_newer("2026.12.18.240000", "2026.12.18.232715"));
        assert!(!is_newer("latest", "1.0"));
        assert!(!is_newer("1.0", ""));
    }
}
