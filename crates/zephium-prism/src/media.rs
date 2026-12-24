//! Media downloads through the managed yt-dlp/ffmpeg (`prism-video`):
//! probing, preset and picker choices, progress phases, and tool upkeep.
//!
//! yt-dlp always runs with `--ignore-config`, the URL after `--`, no console
//! window, and in a job object that dies with it. Browser cookie stores are
//! never read (`cookies_from_browser` stays unset): the Space's own cookies
//! for the page go through a per-job Netscape file that prism-video deletes
//! when the job ends.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use prism_video::{
    AudioFormat, CancellationToken, Choice, ChoiceKind, Container, OutputOptions, Probe,
    RequestContext, Stage, Tool, ToolInfo, ToolSource, VideoInfo, VideoOptions, VideoService,
    YtProgress,
};
use serde::{Deserialize, Serialize};
use url::Url;
use zephium_core::ids::ProfileId;

use crate::manager::{Inner, PrismManager};
use crate::policy::{media_site, tiktok_photo_post, validate_url, MediaSite};
use crate::settings::VideoPreset;
use crate::view::{PrismErrorCode, PrismStatus};

/// A media download to queue.
#[derive(Clone)]
pub struct MediaStart {
    pub url: Url,
    pub dir: PathBuf,
    pub preset: VideoPreset,
    pub page_title: Option<String>,
    pub thumbnail_url: Option<String>,
    /// `Cookie` header value of the Space for the page, when enabled.
    pub cookies: Option<String>,
    /// The tab's own browser User-Agent (TikTok and Instagram bind their
    /// session cookies to it).
    pub user_agent: Option<String>,
    pub subtitles: bool,
}

impl std::fmt::Debug for MediaStart {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MediaStart")
            .field("preset", &self.preset)
            .field("has_cookies", &self.cookies.is_some())
            .finish_non_exhaustive()
    }
}

/// How long reading a page's formats may take before the picker says so.
pub const PROBE_TIMEOUT_SECS: u64 = 40;

/// Most items one post (an Instagram carousel, a TikTok photo post) saves.
pub const MAX_SLIDES: usize = 30;

/// Why a TikTok photo post is not read by yt-dlp, shown on its row and in
/// the picker. It names yt-dlp's own refusal, so the fallback API (when the
/// Space turned it on) takes the post over, as for any URL yt-dlp rejects.
pub const TIKTOK_PHOTO_DETAIL: &str = "Unsupported URL: a TikTok photo post is saved with the \
     download button on the TikTok page, or through the fallback API (Settings \u{2192} Downloads)";

/// The browser yt-dlp presents itself as on TikTok and Instagram (curl_cffi).
const IMPERSONATE: &str = "chrome";

/// The site's own page, sent as Referer on TikTok and Instagram.
fn social_referer(site: MediaSite) -> Option<&'static str> {
    match site {
        MediaSite::Tiktok => Some("https://www.tiktok.com/"),
        MediaSite::Instagram => Some("https://www.instagram.com/"),
        _ => None,
    }
}

/// A browser User-Agent fit for a header: printable ASCII, bounded.
pub fn clean_user_agent(raw: &str) -> Option<String> {
    let ua = raw.trim();
    (ua.starts_with("Mozilla/") && ua.len() <= 512 && ua.bytes().all(|b| (0x20..0x7f).contains(&b)))
        .then(|| ua.to_string())
}

/// What yt-dlp is told about the request. TikTok and Instagram refuse yt-dlp's
/// own fingerprint: they get the tab's User-Agent, their Referer and
/// curl_cffi impersonation; Instagram posts are read as a whole carousel.
pub(crate) fn request_context(
    url: &Url,
    cookies: Option<String>,
    user_agent: Option<&str>,
) -> RequestContext {
    let site = media_site(url);
    let mut ctx = RequestContext {
        cookies,
        ..RequestContext::default()
    };
    if let Some(referer) = social_referer(site) {
        ctx.referer = Some(referer.to_string());
        ctx.user_agent = user_agent.and_then(clean_user_agent);
        ctx.impersonate = Some(IMPERSONATE.to_string());
        ctx.want_playlist = site == MediaSite::Instagram;
    }
    ctx
}

/// A refusal yt-dlp gives when the site turned the request away.
fn forbidden(message: &str) -> bool {
    message.contains("HTTP Error 403") || message.contains("403: Forbidden")
}

/// The next request to try after `message`, if any: without impersonation
/// when this yt-dlp cannot impersonate, and on TikTok without the Space's
/// cookies when they were refused (its `ttwid`/`msToken` are bound to the
/// browser that set them, and a public post needs none).
fn retry_context(site: MediaSite, ctx: &RequestContext, message: &str) -> Option<RequestContext> {
    let lower = message.to_ascii_lowercase();
    if ctx.impersonate.is_some() && lower.contains("impersonat") {
        return Some(RequestContext {
            impersonate: None,
            ..ctx.clone()
        });
    }
    if site == MediaSite::Tiktok && ctx.cookies.is_some() && forbidden(message) {
        return Some(RequestContext {
            cookies: None,
            ..ctx.clone()
        });
    }
    None
}

/// One item of a post with several, as a direct file address.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PostSlide {
    pub url: Url,
    pub ext: String,
    pub video: bool,
}

/// What a post holds: one video for yt-dlp, or its items as files.
#[derive(Debug, Clone, PartialEq)]
pub enum PostMedia {
    Single,
    Slides {
        title: Option<String>,
        slides: Vec<PostSlide>,
    },
}

/// An extension fit for a file name: short and alphanumeric, else `fallback`.
fn slide_ext(raw: &str, video: bool) -> String {
    let ext = raw.trim_start_matches('.').to_ascii_lowercase();
    if !ext.is_empty() && ext.len() <= 5 && ext.bytes().all(|b| b.is_ascii_alphanumeric()) {
        ext
    } else if video {
        "mp4".into()
    } else {
        "jpg".into()
    }
}

/// The slides of a playlist yt-dlp resolved, deduplicated and bounded.
pub(crate) fn slides_of(entries: &[prism_video::PlaylistEntry]) -> Vec<PostSlide> {
    let mut out: Vec<PostSlide> = Vec::new();
    for media in entries.iter().filter_map(|e| e.media.as_ref()) {
        let Ok(url) = validate_url(&media.url) else {
            continue;
        };
        if url.scheme() != "https" || out.iter().any(|s| s.url == url) {
            continue;
        }
        out.push(PostSlide {
            url,
            ext: slide_ext(&media.ext, media.video),
            video: media.video,
        });
        if out.len() >= MAX_SLIDES {
            break;
        }
    }
    out
}

/// `<title>_01.jpg`, `<title>_02.mp4` …
pub fn slide_file_name(title: &str, index: usize, ext: &str) -> String {
    // A title is text, not a path: its slashes would drop all before them.
    let title = title.trim().replace(['/', '\\'], "_");
    crate::policy::safe_file_name(&format!("{title}_{:02}.{ext}", index + 1))
}

pub(crate) fn video_options(proxy: Option<String>) -> VideoOptions {
    VideoOptions {
        // Zephium manages its own copies in the tools folder: a yt-dlp found
        // on PATH (a pip or package install) is replaced, since a stale one
        // stops downloading from YouTube while still starting fine.
        prefer_system_ffmpeg: false,
        prefer_managed_ytdlp: true,
        // YouTube's challenge solver, run by the JavaScript runtime.
        ejs_remote_components: true,
        probe_timeout_secs: PROBE_TIMEOUT_SECS,
        cookies_from_browser: None,
        proxy,
        extra_ytdlp_args: Vec::new(),
        ..VideoOptions::default()
    }
}

/// One quality the picker offers.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
pub struct MediaChoiceView {
    pub id: String,
    pub audio: bool,
    pub label: String,
    pub detail: String,
    pub height: Option<u32>,
    pub est_bytes: Option<f64>,
    pub container: String,
}

/// What a probe found, for the Quality Picker.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
pub struct MediaProbeView {
    pub url: String,
    pub title: String,
    pub site: MediaSite,
    pub uploader: Option<String>,
    pub duration_secs: Option<f64>,
    pub thumbnail_url: Option<String>,
    pub has_subtitles: bool,
    pub choices: Vec<MediaChoiceView>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum MediaRefusal {
    InvalidUrl,
    ToolsMissing,
    Unsupported,
    Drm,
    Failed,
}

/// A probe that found nothing to offer, with what the video tool said.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProbeFailure {
    pub reason: MediaRefusal,
    /// A safe one-line account (see [`crate::view::error_detail`]).
    pub detail: Option<String>,
}

impl From<MediaRefusal> for ProbeFailure {
    fn from(reason: MediaRefusal) -> Self {
        Self {
            reason,
            detail: None,
        }
    }
}

/// Status of one managed tool.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
pub struct ToolView {
    pub available: bool,
    pub managed: bool,
    pub version: Option<String>,
    /// The newest release, once checked; `None` before a check or for a
    /// build that names no version (ffmpeg's rolling builds).
    #[serde(default)]
    pub latest_version: Option<String>,
    /// A newer release than the managed one is out.
    #[serde(default)]
    pub update_available: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
pub struct ToolsView {
    pub ready: bool,
    pub yt_dlp: ToolView,
    pub ffmpeg: ToolView,
    pub ffprobe: ToolView,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum ToolInstallPhase {
    Resolving,
    Downloading,
    Verifying,
    Extracting,
    Installed,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
pub struct ToolInstallProgress {
    pub tool: String,
    pub phase: ToolInstallPhase,
    pub bytes_done: f64,
    pub total_bytes: Option<f64>,
}

fn tool_view(info: &ToolInfo) -> ToolView {
    ToolView {
        available: info.is_available(),
        managed: info.source == ToolSource::Managed,
        version: info.version.clone(),
        latest_version: None,
        update_available: false,
    }
}

fn container_name(c: Container) -> &'static str {
    c.ext()
}

fn choice_view(c: &Choice) -> MediaChoiceView {
    let audio = c.kind == ChoiceKind::Audio;
    MediaChoiceView {
        id: c.id.clone(),
        audio,
        label: c.label.clone(),
        detail: c.sub_label.clone(),
        height: c.height,
        est_bytes: c.est_size.map(|s| s as f64),
        container: if audio {
            c.audio_format.map_or("audio", |f| f.ext()).to_string()
        } else {
            container_name(c.container).to_string()
        },
    }
}

/// The choice a preset resolves to among `choices`.
pub fn pick_choice(choices: &[Choice], preset: VideoPreset) -> Option<&Choice> {
    if preset.is_audio() {
        let want = match preset {
            VideoPreset::M4a => AudioFormat::M4a,
            _ => AudioFormat::Mp3,
        };
        let kbps = match preset {
            VideoPreset::Mp3_320k => Some(320),
            VideoPreset::Mp3_192k => Some(192),
            _ => None,
        };
        let audio: Vec<&Choice> = choices
            .iter()
            .filter(|c| c.kind == ChoiceKind::Audio && c.audio_format == Some(want))
            .collect();
        return audio
            .iter()
            .find(|c| kbps.is_none() || c.audio_bitrate_kbps == kbps)
            .or_else(|| audio.first())
            .copied()
            .or_else(|| choices.iter().find(|c| c.kind == ChoiceKind::Audio));
    }
    let limit = preset.max_height().unwrap_or(u32::MAX);
    let videos = choices.iter().filter(|c| c.kind == ChoiceKind::Video);
    videos
        .clone()
        .filter(|c| c.height.is_none_or(|h| h <= limit))
        .max_by_key(|c| (c.height.unwrap_or(0), c.est_size.unwrap_or(0)))
        .or_else(|| videos.min_by_key(|c| c.height.unwrap_or(u32::MAX)))
}

fn output_for(choice: &Choice, start: &MediaStart) -> OutputOptions {
    OutputOptions {
        container: Container::Mp4,
        audio_format: choice.audio_format.unwrap_or(AudioFormat::Mp3),
        mp3_bitrate_kbps: choice.audio_bitrate_kbps.unwrap_or(320),
        embed_subtitles: start.subtitles,
        output_dir: start.dir.clone(),
        // A plain .mp4 or .mp3: yt-dlp writes the cover image before the
        // streams, so embedding it leaves a lone .jpg whenever a download
        // fails.
        embed_thumbnail: false,
        write_thumbnail: false,
        ..OutputOptions::default()
    }
}

/// Files yt-dlp left for video `id` in `dir` after a job that did not
/// finish: cover images always, and on a failure its partial streams too
/// (`.part`, `.ytdl`, `name.f137.mp4`). Only plain files directly in `dir`
/// named `... [id].…` and written since `since` are touched; a pause keeps
/// its parts for resuming.
pub(crate) fn leftovers(dir: &Path, id: &str, since: SystemTime, failed: bool) -> Vec<PathBuf> {
    let safe_id = !id.is_empty()
        && id.len() <= 64
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
    if !safe_id {
        return Vec::new();
    }
    let tag = format!("[{id}]");
    let since = since - Duration::from_secs(2);
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    entries
        .filter_map(Result::ok)
        .filter(|e| {
            let Ok(meta) = std::fs::symlink_metadata(e.path()) else {
                return false;
            };
            meta.file_type().is_file() && meta.modified().is_ok_and(|m| m >= since)
        })
        .map(|e| e.path())
        .filter(|path| {
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                return false;
            };
            let Some(after) = name.find(&tag).map(|i| &name[i + tag.len()..]) else {
                return false;
            };
            let lower = after.to_ascii_lowercase();
            let image = [".jpg", ".jpeg", ".png", ".webp"]
                .iter()
                .any(|ext| lower == *ext);
            let partial = lower.ends_with(".part")
                || lower.ends_with(".ytdl")
                || lower.contains(".part-frag")
                || lower.ends_with(".temp")
                || lower.strip_prefix(".f").is_some_and(|rest| {
                    rest.split('.')
                        .next()
                        .is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
                });
            image || (failed && partial)
        })
        .collect()
}

async fn remove_leftovers(dir: PathBuf, id: String, since: SystemTime, failed: bool) {
    let _ = tokio::task::spawn_blocking(move || {
        for path in leftovers(&dir, &id, since, failed) {
            let _ = std::fs::remove_file(path);
        }
    })
    .await;
}

fn stage_status(stage: Stage, audio_only: bool, second_file: bool) -> PrismStatus {
    match stage {
        Stage::Starting => PrismStatus::Probing,
        Stage::Downloading if audio_only || second_file => PrismStatus::DownloadingAudio,
        Stage::Downloading => PrismStatus::DownloadingVideo,
        Stage::Merging => PrismStatus::Merging,
        Stage::ExtractingAudio | Stage::Converting => PrismStatus::Converting,
        _ => PrismStatus::Finalizing,
    }
}

impl Inner {
    /// The yt-dlp service of a Space, set to its current proxy.
    fn video_for(&self, profile: ProfileId) -> VideoService {
        static SERVICES: Mutex<Option<HashMap<ProfileId, VideoService>>> = Mutex::new(None);
        let proxy = (self.proxy)(profile).ytdlp_value();
        let service = {
            let mut all = SERVICES.lock().unwrap_or_else(|p| p.into_inner());
            all.get_or_insert_with(HashMap::new)
                .entry(profile)
                .or_insert_with(|| {
                    VideoService::new(self.video.tools_dir().to_path_buf(), video_options(None))
                })
                .clone()
        };
        service.set_options(video_options(proxy));
        service
    }
}

/// Probes `url`, retrying with a lighter request (see [`retry_context`]);
/// answers with the request that worked, for the download to repeat.
async fn probe_any(
    service: &VideoService,
    url: &Url,
    mut ctx: RequestContext,
) -> Result<(Probe, RequestContext), ProbeFailure> {
    if service.needs_probe_tools().await {
        return Err(MediaRefusal::ToolsMissing.into());
    }
    let site = media_site(url);
    for _ in 0..3 {
        match service.probe(url.as_str(), &ctx).await {
            Ok(probe) => return Ok((probe, ctx)),
            Err(prism_video::VideoError::ToolMissing(_)) => {
                return Err(MediaRefusal::ToolsMissing.into())
            }
            Err(error) => match retry_context(site, &ctx, &error.to_string()) {
                Some(next) => ctx = next,
                None => {
                    return Err(ProbeFailure {
                        reason: MediaRefusal::Failed,
                        detail: PrismErrorCode::detail_of_video(&error),
                    })
                }
            },
        }
    }
    Err(MediaRefusal::Failed.into())
}

async fn probe_info(
    service: &VideoService,
    url: &Url,
    ctx: RequestContext,
) -> Result<(VideoInfo, RequestContext), ProbeFailure> {
    match probe_any(service, url, ctx).await? {
        (Probe::Video(info), _) if info.has_drm => Err(MediaRefusal::Drm.into()),
        (Probe::Video(info), ctx) => Ok((*info, ctx)),
        (Probe::Playlist(list), _) => Err(ProbeFailure {
            reason: MediaRefusal::Unsupported,
            detail: (!slides_of(&list.entries).is_empty()).then(|| {
                "This post has several items: use its Download button to save them all".to_string()
            }),
        }),
    }
}

/// The thumbnail a row shows: a medium one (at most 720p) before the largest.
fn row_thumbnail(info: &VideoInfo) -> Option<String> {
    info.medium_thumbnail
        .clone()
        .or_else(|| info.thumbnail.clone())
        .filter(|t| validate_url(t).is_ok())
}

pub(crate) async fn run(
    inner: Arc<Inner>,
    profile: ProfileId,
    id: String,
    start: MediaStart,
    token: CancellationToken,
) {
    // yt-dlp has no reader for a TikTok photo post: asking it only fails.
    if tiktok_photo_post(&start.url) {
        let cancelled = token.is_cancelled();
        inner.media_finished(
            profile,
            &id,
            if cancelled {
                Err(None)
            } else {
                Err(Some((
                    PrismErrorCode::Unsupported,
                    Some(TIKTOK_PHOTO_DETAIL.to_string()),
                )))
            },
        );
        if !cancelled {
            ask_fallback(&inner, profile, &id, &start, TIKTOK_PHOTO_DETAIL);
        }
        return;
    }
    let service = inner.video_for(profile);
    let ctx = request_context(
        &start.url,
        start.cookies.clone(),
        start.user_agent.as_deref(),
    );
    let (info, mut ctx) = match probe_info(&service, &start.url, ctx).await {
        Ok(found) => found,
        Err(failure) => {
            let code = match failure.reason {
                MediaRefusal::ToolsMissing => PrismErrorCode::ToolsMissing,
                MediaRefusal::Drm => PrismErrorCode::Drm,
                MediaRefusal::Unsupported | MediaRefusal::InvalidUrl => PrismErrorCode::Unsupported,
                MediaRefusal::Failed => PrismErrorCode::ToolFailed,
            };
            let cancelled = token.is_cancelled();
            let message = failure.detail.clone().unwrap_or_default();
            let outcome = if cancelled {
                Err(None)
            } else {
                Err(Some((code, failure.detail)))
            };
            inner.media_finished(profile, &id, outcome);
            if !cancelled {
                ask_fallback(&inner, profile, &id, &start, &message);
            }
            return;
        }
    };
    let choices = service.choices(&info, Container::Mp4);
    let Some(choice) = pick_choice(&choices, start.preset).cloned() else {
        inner.media_finished(profile, &id, Err(Some((PrismErrorCode::Unsupported, None))));
        return;
    };
    let audio_only = choice.kind == ChoiceKind::Audio;
    let title: String = info.title.chars().take(300).collect();
    let thumbnail = row_thumbnail(&info);
    inner.media_progress(profile, &id, true, |record, view| {
        record.page_title = Some(title.clone());
        view.page_title = Some(title);
        if record.thumbnail_url.is_none() {
            record.thumbnail_url = thumbnail.clone();
            view.thumbnail_url = thumbnail;
        }
        record.total_bytes = choice.est_size.map(|s| s as i64);
        view.total_bytes = choice.est_size.map(|s| s as f64);
    });
    let started = SystemTime::now();
    let site = media_site(&start.url);
    let mut attempts = 0;
    let result = loop {
        attempts += 1;
        let job = service.plan_ytdlp_forced(&info, &choice, &output_for(&choice, &start), &ctx);
        let result = run_job(&inner, profile, &id, &service, &job, audio_only, &token).await;
        match &result {
            Err(error) if !token.is_cancelled() && attempts < 3 => {
                match retry_context(site, &ctx, &error.to_string()) {
                    Some(next) => ctx = next,
                    None => break result,
                }
            }
            _ => break result,
        }
    };
    let message = match &result {
        Err(error) if !token.is_cancelled() => Some(error.to_string()),
        _ => None,
    };
    let outcome = match result {
        Ok(path) => Ok(path),
        Err(_) if token.is_cancelled() => Err(None),
        Err(error) => Err(Some((
            PrismErrorCode::from_video(&error),
            PrismErrorCode::detail_of_video(&error),
        ))),
    };
    if outcome.is_err() {
        let failed = matches!(outcome, Err(Some(_)));
        remove_leftovers(start.dir.clone(), info.id.clone(), started, failed).await;
    }
    inner.media_finished(profile, &id, outcome);
    if let Some(message) = message {
        ask_fallback(&inner, profile, &id, &start, &message);
    }
}

/// Hands a TikTok or Instagram failure the fallback may answer to the
/// host, after the row shows it failed; the host checks the Space's switch
/// and key. The message itself is not passed on.
fn ask_fallback(
    inner: &Arc<Inner>,
    profile: ProfileId,
    id: &str,
    start: &MediaStart,
    message: &str,
) {
    if crate::fallback::fallback_site(&start.url).is_none()
        || !crate::fallback::fallback_triggers(message)
    {
        return;
    }
    if let Some(hook) = inner.fallback.get() {
        hook(crate::fallback::FallbackRequest {
            profile,
            job_id: id.to_string(),
            url: start.url.clone(),
            title: start.page_title.clone(),
        });
    }
}

/// Runs one yt-dlp job, reporting its progress on the row.
async fn run_job(
    inner: &Arc<Inner>,
    profile: ProfileId,
    id: &str,
    service: &VideoService,
    job: &prism_video::YtDlpJob,
    audio_only: bool,
    token: &CancellationToken,
) -> prism_video::Result<PathBuf> {
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<YtProgress>();
    let reporter = {
        let inner = inner.clone();
        let id = id.to_string();
        tokio::spawn(async move {
            let mut last = Instant::now() - Duration::from_secs(1);
            let mut first_name: Option<String> = None;
            let mut second = false;
            while let Some(p) = rx.recv().await {
                if let Some(name) = p.filename.as_ref() {
                    match &first_name {
                        None => first_name = Some(name.clone()),
                        Some(first) if first != name && p.stage == Stage::Downloading => {
                            second = true;
                        }
                        _ => {}
                    }
                }
                if last.elapsed() < Duration::from_millis(250) && p.stage == Stage::Downloading {
                    continue;
                }
                last = Instant::now();
                let status = stage_status(p.stage, audio_only, second);
                inner.media_progress(profile, &id, false, |record, view| {
                    record.state = status.as_str().into();
                    if let Some(done) = p.downloaded {
                        record.bytes_done = done as i64;
                        view.bytes_done = done as f64;
                    }
                    if let Some(total) = p.total {
                        record.total_bytes = Some(total as i64);
                        view.total_bytes = Some(total as f64);
                    }
                    view.speed_bps = p.speed.unwrap_or(0.0).max(0.0);
                    view.eta_secs = p.eta.map(|e| e as f64);
                    view.active_connections = u32::from(status.is_running());
                });
            }
        })
    };
    let result = service.run_ytdlp(job, tx, token.clone()).await;
    let _ = reporter.await;
    result
}

impl PrismManager {
    /// What a post holds: one video (for [`Self::start_media`]), or every
    /// item of a carousel as direct files, at most [`MAX_SLIDES`].
    pub async fn resolve_post(
        &self,
        profile: ProfileId,
        url: &str,
        cookies: Option<String>,
        user_agent: Option<&str>,
    ) -> Result<PostMedia, ProbeFailure> {
        let url = validate_url(url).map_err(|_| ProbeFailure::from(MediaRefusal::InvalidUrl))?;
        if tiktok_photo_post(&url) {
            return Err(ProbeFailure {
                reason: MediaRefusal::Unsupported,
                detail: Some(TIKTOK_PHOTO_DETAIL.to_string()),
            });
        }
        let service = self.inner.video_for(profile);
        let ctx = request_context(&url, cookies, user_agent);
        match probe_any(&service, &url, ctx).await? {
            (Probe::Video(_), _) => Ok(PostMedia::Single),
            (Probe::Playlist(list), _) => {
                let slides = slides_of(&list.entries);
                if slides.is_empty() {
                    return Err(MediaRefusal::Unsupported.into());
                }
                Ok(PostMedia::Slides {
                    title: list
                        .title
                        .map(|t| t.trim().chars().take(120).collect::<String>())
                        .filter(|t| !t.is_empty()),
                    slides,
                })
            }
        }
    }

    /// Probes a media page for the Quality Picker.
    pub async fn probe_media(
        &self,
        profile: ProfileId,
        url: &str,
        cookies: Option<String>,
        user_agent: Option<&str>,
    ) -> Result<MediaProbeView, ProbeFailure> {
        let url = validate_url(url).map_err(|_| ProbeFailure::from(MediaRefusal::InvalidUrl))?;
        if tiktok_photo_post(&url) {
            return Err(ProbeFailure {
                reason: MediaRefusal::Unsupported,
                detail: Some(TIKTOK_PHOTO_DETAIL.to_string()),
            });
        }
        let service = self.inner.video_for(profile);
        let ctx = request_context(&url, cookies, user_agent);
        let (info, _) = probe_info(&service, &url, ctx).await?;
        let mut choices = service.choices(&info, Container::Mp4);
        choices.truncate(64);
        Ok(MediaProbeView {
            url: url.to_string(),
            title: info.title.chars().take(300).collect(),
            site: media_site(&url),
            uploader: info.uploader.clone().map(|u| u.chars().take(120).collect()),
            duration_secs: info.duration,
            thumbnail_url: row_thumbnail(&info),
            has_subtitles: !info.subtitles.is_empty(),
            choices: choices.iter().map(choice_view).collect(),
        })
    }

    pub async fn tools_status(&self) -> ToolsView {
        let status = self.inner.video.tool_status().await;
        // Ready means Zephium's own yt-dlp is in place: one only found on
        // PATH is offered for replacement first.
        let ready = status.ready() && !self.inner.video.needs_probe_tools().await;
        ToolsView {
            ready,
            yt_dlp: tool_view(status.get(Tool::YtDlp)),
            ffmpeg: tool_view(status.get(Tool::Ffmpeg)),
            ffprobe: tool_view(status.get(Tool::Ffprobe)),
        }
    }

    /// Installs or updates yt-dlp, ffmpeg and ffprobe in the tools folder,
    /// each verified against its release's SHA-256 before it is moved in.
    pub async fn install_tools(
        &self,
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
        let installed = self.inner.video.ensure_tools(&report).await.is_ok();
        let updated = installed && self.inner.video.update_ytdlp().await.is_ok();
        let view = self.tools_status().await;
        if updated && view.ready {
            Ok(view)
        } else {
            Err(view)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn video(h: u32, size: u64) -> Choice {
        Choice {
            id: format!("v{h}"),
            kind: ChoiceKind::Video,
            height: Some(h),
            est_size: Some(size),
            ..Choice::default()
        }
    }

    fn audio(fmt: AudioFormat, kbps: u32) -> Choice {
        Choice {
            id: format!("a{}{kbps}", fmt.ext()),
            kind: ChoiceKind::Audio,
            audio_format: Some(fmt),
            audio_bitrate_kbps: Some(kbps),
            ..Choice::default()
        }
    }

    #[test]
    fn presets_resolve_to_the_best_fitting_choice() {
        let choices = vec![
            video(2160, 900),
            video(1080, 300),
            video(720, 120),
            video(360, 40),
            audio(AudioFormat::Mp3, 320),
            audio(AudioFormat::Mp3, 192),
            audio(AudioFormat::M4a, 128),
        ];
        let pick = |p| pick_choice(&choices, p).map(|c| c.id.clone());
        assert_eq!(pick(VideoPreset::BestMp4_1080p).as_deref(), Some("v1080"));
        assert_eq!(pick(VideoPreset::BestMp4_2160p).as_deref(), Some("v2160"));
        assert_eq!(pick(VideoPreset::Mp4_720p).as_deref(), Some("v720"));
        assert_eq!(pick(VideoPreset::Mp4_480p).as_deref(), Some("v360"));
        assert_eq!(pick(VideoPreset::Mp3_320k).as_deref(), Some("amp3320"));
        assert_eq!(pick(VideoPreset::Mp3_192k).as_deref(), Some("amp3192"));
        assert_eq!(pick(VideoPreset::M4a).as_deref(), Some("am4a128"));
        // Only taller videos: the smallest one rather than nothing.
        let tall = vec![video(2160, 1), video(1440, 1)];
        assert_eq!(
            pick_choice(&tall, VideoPreset::Mp4_720p).map(|c| c.id.as_str()),
            Some("v1440")
        );
        assert!(pick_choice(&[], VideoPreset::BestMp4_1080p).is_none());
    }

    #[test]
    fn options_never_read_other_browsers_cookies() {
        let o = video_options(Some("http://p:1".into()));
        assert!(o.cookies_from_browser.is_none());
        assert!(o.extra_ytdlp_args.is_empty());
        assert!(!o.prefer_system_ffmpeg);
    }

    #[test]
    fn zephium_keeps_its_own_ytdlp_with_the_youtube_solver_and_a_short_probe() {
        let o = video_options(None);
        assert!(o.prefer_managed_ytdlp);
        assert!(o.ejs_remote_components);
        assert_eq!(o.probe_timeout(), Duration::from_secs(PROBE_TIMEOUT_SECS));
        assert!(o.probe_timeout() <= Duration::from_secs(45));
    }

    #[test]
    fn downloads_are_plain_files_without_a_cover_written_first() {
        let start = MediaStart {
            url: Url::parse("https://www.youtube.com/watch?v=x").unwrap(),
            dir: PathBuf::from("C:/d"),
            preset: VideoPreset::BestMp4_1080p,
            page_title: None,
            thumbnail_url: None,
            cookies: None,
            user_agent: None,
            subtitles: false,
        };
        let o = output_for(&video(1080, 1), &start);
        assert!(!o.embed_thumbnail && !o.write_thumbnail);
        let o = output_for(&audio(AudioFormat::Mp3, 320), &start);
        assert!(!o.embed_thumbnail && !o.write_thumbnail);
    }

    #[test]
    fn a_failed_download_leaves_no_lone_cover_or_parts_behind() {
        let dir = tempfile::tempdir().unwrap();
        let before = SystemTime::now() - Duration::from_secs(60);
        let touch = |name: &str| std::fs::write(dir.path().join(name), b"x").unwrap();
        touch("The 1975 - About You [tGv7CUutzqU].jpg");
        touch("The 1975 - About You [tGv7CUutzqU].webp");
        touch("The 1975 - About You [tGv7CUutzqU].f137.mp4.part");
        touch("The 1975 - About You [tGv7CUutzqU].f251.webm");
        touch("The 1975 - About You [tGv7CUutzqU].mp4.ytdl");
        // Not this job's: another video, a finished file, an unrelated photo.
        touch("Other [AAAAAAAAAAA].jpg");
        touch("Song [tGv7CUutzqU].mp3");
        touch("holiday.jpg");
        let names = |failed| {
            let mut n: Vec<String> = leftovers(dir.path(), "tGv7CUutzqU", before, failed)
                .iter()
                .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
                .collect();
            n.sort();
            n
        };
        assert_eq!(
            names(false),
            [
                "The 1975 - About You [tGv7CUutzqU].jpg",
                "The 1975 - About You [tGv7CUutzqU].webp"
            ]
        );
        assert_eq!(
            names(true),
            [
                "The 1975 - About You [tGv7CUutzqU].f137.mp4.part",
                "The 1975 - About You [tGv7CUutzqU].f251.webm",
                "The 1975 - About You [tGv7CUutzqU].jpg",
                "The 1975 - About You [tGv7CUutzqU].mp4.ytdl",
                "The 1975 - About You [tGv7CUutzqU].webp",
            ]
        );
        // Files from before the job, and ids that could name a path, are left alone.
        assert!(leftovers(
            dir.path(),
            "tGv7CUutzqU",
            SystemTime::now() + Duration::from_secs(60),
            true
        )
        .is_empty());
        assert!(leftovers(dir.path(), "../x", before, true).is_empty());
        assert!(leftovers(dir.path(), "", before, true).is_empty());
    }

    #[test]
    fn stages_map_to_phases() {
        assert_eq!(
            stage_status(Stage::Downloading, false, false),
            PrismStatus::DownloadingVideo
        );
        assert_eq!(
            stage_status(Stage::Downloading, false, true),
            PrismStatus::DownloadingAudio
        );
        assert_eq!(
            stage_status(Stage::Downloading, true, false),
            PrismStatus::DownloadingAudio
        );
        assert_eq!(
            stage_status(Stage::Merging, false, true),
            PrismStatus::Merging
        );
        assert_eq!(
            stage_status(Stage::ExtractingAudio, true, false),
            PrismStatus::Converting
        );
    }

    const UA: &str =
        "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/159.0.0.0 Safari/537.36 Edg/159.0.0.0";

    #[test]
    fn tiktok_and_instagram_look_like_the_tab_that_found_them() {
        let tiktok = Url::parse("https://www.tiktok.com/@a/video/7350000000000000123").unwrap();
        let ctx = request_context(&tiktok, Some("ttwid=1".into()), Some(UA));
        assert_eq!(ctx.impersonate.as_deref(), Some("chrome"));
        assert_eq!(ctx.referer.as_deref(), Some("https://www.tiktok.com/"));
        assert_eq!(ctx.user_agent.as_deref(), Some(UA));
        assert!(!ctx.want_playlist);
        let post = Url::parse("https://www.instagram.com/p/C1abcDEF234/").unwrap();
        let ctx = request_context(&post, None, Some(UA));
        assert_eq!(ctx.referer.as_deref(), Some("https://www.instagram.com/"));
        assert!(ctx.want_playlist, "a carousel is read whole");
        // YouTube keeps yt-dlp's own per-client agents and fingerprint.
        let yt = Url::parse("https://www.youtube.com/watch?v=x").unwrap();
        let ctx = request_context(&yt, None, Some(UA));
        assert_eq!(ctx.impersonate, None);
        assert_eq!(ctx.user_agent, None);
        assert_eq!(ctx.referer, None);
        // A forged agent never reaches a header.
        assert_eq!(clean_user_agent("Mozilla/5.0\r\nX-Evil: 1"), None);
        assert_eq!(clean_user_agent("curl/8"), None);
    }

    #[test]
    fn a_refused_tiktok_request_is_retried_once_without_its_cookies() {
        let tiktok = Url::parse("https://www.tiktok.com/@a/video/1").unwrap();
        let ctx = request_context(&tiktok, Some("msToken=x".into()), Some(UA));
        let msg = "ERROR: [TikTok] 7350: Unable to download webpage: HTTP Error 403: Forbidden";
        let next = retry_context(MediaSite::Tiktok, &ctx, msg).expect("retried");
        assert_eq!(next.cookies, None);
        assert_eq!(next.impersonate.as_deref(), Some("chrome"));
        assert_eq!(next.referer.as_deref(), Some("https://www.tiktok.com/"));
        // Without cookies there is nothing lighter to try.
        assert_eq!(retry_context(MediaSite::Tiktok, &next, msg), None);
        // Other refusals and other sites are final.
        assert_eq!(
            retry_context(MediaSite::Tiktok, &ctx, "ERROR: Unsupported URL"),
            None
        );
        let ig = request_context(
            &Url::parse("https://www.instagram.com/p/C1/").unwrap(),
            Some("sessionid=x".into()),
            Some(UA),
        );
        assert_eq!(retry_context(MediaSite::Instagram, &ig, msg), None);
    }

    #[test]
    fn a_tiktok_photo_post_is_handed_to_the_fallback_with_a_safe_reason() {
        // The reason is what the fallback hook and the picker test.
        assert!(crate::fallback::fallback_triggers(TIKTOK_PHOTO_DETAIL));
        let shown = crate::view::error_detail(TIKTOK_PHOTO_DETAIL).expect("shown");
        assert!(shown.starts_with("Unsupported URL"));
        assert!(!TIKTOK_PHOTO_DETAIL.contains("http"));
        let photo =
            Url::parse("https://www.tiktok.com/@maartenfaez/photo/7692396581202513160").unwrap();
        assert!(tiktok_photo_post(&photo));
        assert!(crate::fallback::fallback_site(&photo).is_some());
    }

    #[test]
    fn a_ytdlp_that_cannot_impersonate_is_asked_again_without_it() {
        let ctx = request_context(
            &Url::parse("https://www.instagram.com/reel/C9/").unwrap(),
            Some("sessionid=x".into()),
            Some(UA),
        );
        let msg = "ERROR: Impersonate target \"chrome\" is not available";
        let next = retry_context(MediaSite::Instagram, &ctx, msg).expect("retried");
        assert_eq!(next.impersonate, None);
        assert_eq!(next.cookies.as_deref(), Some("sessionid=x"));
    }

    #[test]
    fn carousel_slides_are_https_files_deduplicated_bounded_and_named_in_order() {
        use prism_video::{PlaylistEntry, SlideMedia};
        let entry = |url: &str, ext: &str, video: bool| PlaylistEntry {
            media: Some(SlideMedia {
                url: url.into(),
                ext: ext.into(),
                video,
            }),
            ..PlaylistEntry::default()
        };
        let mut entries = vec![
            entry("https://scontent.cdninstagram.com/1.jpg", "jpg", false),
            entry("https://scontent.cdninstagram.com/2.mp4", "mp4", true),
            entry("https://scontent.cdninstagram.com/1.jpg", "jpg", false),
            entry("http://scontent.cdninstagram.com/3.jpg", "jpg", false),
            entry("https://scontent.cdninstagram.com/4.webp", "../exe", false),
            PlaylistEntry::default(),
        ];
        let slides = slides_of(&entries);
        assert_eq!(slides.len(), 3);
        assert!(slides[1].video);
        assert_eq!(slides[2].ext, "jpg");
        for i in 0..40 {
            entries.push(entry(
                &format!("https://scontent.cdninstagram.com/x{i}.jpg"),
                "jpg",
                false,
            ));
        }
        assert_eq!(slides_of(&entries).len(), MAX_SLIDES);
        assert_eq!(
            slide_file_name("Sunset: day/1", 0, "jpg"),
            "Sunset_ day_1_01.jpg"
        );
        assert_eq!(slide_file_name("Post", 9, "mp4"), "Post_10.mp4");
    }
}
