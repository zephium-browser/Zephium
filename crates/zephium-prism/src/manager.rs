//! The Space-scoped Prism job manager: queue, concurrency limit, pause,
//! resume, cancel, progress projection and durable checkpoints.
//!
//! Locking: `Inner::jobs` is a std mutex held only for map edits, never
//! across an `.await`. Cookies and proxy credentials live only in memory, in
//! the job's start parameters; the store never sees them.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use prism_engine::{DownloadRequest, DownloadState, Engine, EngineConfig, ProgressSnapshot};
use prism_video::{CancellationToken, VideoService};
use url::Url;
use zephium_core::ids::ProfileId;
use zephium_store::PrismJobRecord;

use crate::media::{self, MediaStart};
use crate::policy::{media_site, safe_file_name, validate_url, MediaSite, UrlRefusal};
use crate::proxy::ProxyResolver;
use crate::settings::PrismSettings;
use crate::store::PrismStorePort;
use crate::view::{
    PrismErrorCode, PrismJobKind, PrismJobView, PrismSegmentStatus, PrismSegmentView, PrismStatus,
    MAX_VIEW_SEGMENTS,
};

/// Receives every job change; the desktop throttles and emits it.
pub type ProgressSink = Arc<dyn Fn(PrismJobView) + Send + Sync>;

const TICK: Duration = Duration::from_millis(250);
const CHECKPOINT_EVERY: Duration = Duration::from_secs(5);
/// Most jobs kept in memory per manager (all Spaces).
const MAX_LIVE_JOBS: usize = 4_096;

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum PrismRefusal {
    #[error(transparent)]
    Url(#[from] UrlRefusal),
    #[error("no such download")]
    Unknown,
    #[error("the download cannot do that now")]
    WrongState,
    #[error("too many downloads")]
    Capacity,
    #[error("the download could not be saved")]
    Store,
}

/// A browser or pasted file download to hand to Prism.
#[derive(Clone)]
pub struct FileStart {
    pub url: Url,
    pub dir: PathBuf,
    pub file_name: Option<String>,
    pub cookies: Option<String>,
    pub referer: Option<String>,
    pub user_agent: Option<String>,
}

impl std::fmt::Debug for FileStart {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FileStart")
            .field("has_cookies", &self.cookies.is_some())
            .finish_non_exhaustive()
    }
}

#[derive(Clone)]
pub(crate) enum Start {
    File(FileStart),
    Media(MediaStart),
}

enum Control {
    File(prism_engine::DownloadHandle),
    Media(CancellationToken),
}

struct Live {
    profile: ProfileId,
    record: PrismJobRecord,
    view: PrismJobView,
    start: Option<Start>,
    control: Option<Control>,
}

pub(crate) struct Inner {
    pub(crate) engine: Engine,
    pub(crate) video: VideoService,
    pub(crate) store: Arc<dyn PrismStorePort>,
    pub(crate) proxy: ProxyResolver,
    sink: ProgressSink,
    jobs: Mutex<HashMap<String, Live>>,
    loaded: Mutex<std::collections::HashSet<ProfileId>>,
    pub(crate) fallback: std::sync::OnceLock<crate::fallback::FallbackHook>,
}

/// Prism download manager for every Space of the running browser.
#[derive(Clone)]
pub struct PrismManager {
    pub(crate) inner: Arc<Inner>,
}

pub(crate) fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

fn segment_status(s: prism_engine::SegmentStatus) -> PrismSegmentStatus {
    use prism_engine::SegmentStatus as S;
    match s {
        S::Active => PrismSegmentStatus::Active,
        S::Idle => PrismSegmentStatus::Idle,
        S::Done => PrismSegmentStatus::Done,
        S::Retrying => PrismSegmentStatus::Retrying,
        S::Failed => PrismSegmentStatus::Failed,
    }
}

/// Spreads at most [`MAX_VIEW_SEGMENTS`] over a snapshot's segments.
fn view_segments(snapshot: &ProgressSnapshot) -> Vec<PrismSegmentView> {
    let all = &snapshot.segments;
    let step = all.len().div_ceil(MAX_VIEW_SEGMENTS).max(1);
    all.chunks(step)
        .map(|chunk| {
            let first = &chunk[0];
            let last = &chunk[chunk.len() - 1];
            let done: u64 = chunk.iter().map(|s| s.pos.saturating_sub(s.start)).sum();
            let status = chunk
                .iter()
                .map(|s| segment_status(s.status))
                .find(|s| *s == PrismSegmentStatus::Active)
                .unwrap_or_else(|| segment_status(last.status));
            PrismSegmentView {
                start: first.start as f64,
                end: last.end as f64,
                pos: (first.start + done) as f64,
                status,
            }
        })
        .collect()
}

pub(crate) fn view_of(profile: ProfileId, record: &PrismJobRecord) -> PrismJobView {
    PrismJobView {
        id: record.id.clone(),
        kind: if record.kind == "media" {
            PrismJobKind::Media
        } else {
            PrismJobKind::File
        },
        url: record.url.clone(),
        file_name: record.file_name.clone(),
        dir: record.dir.clone(),
        status: PrismStatus::parse(&record.state),
        bytes_done: record.bytes_done as f64,
        total_bytes: record.total_bytes.map(|t| t as f64),
        speed_bps: 0.0,
        eta_secs: None,
        active_connections: 0,
        segments: Vec::new(),
        storage_profile: profile.to_string(),
        media_site: record.media_site.as_deref().and_then(MediaSite::parse),
        thumbnail_url: record.thumbnail_url.clone(),
        page_title: record.page_title.clone(),
        format_preset: record.format_preset.clone(),
        error: record.error_code.as_deref().and_then(PrismErrorCode::parse),
        error_detail: None,
        via_fallback: record.kind == "fallback",
        created_at: record.created_at as f64,
    }
}

impl Inner {
    fn jobs(&self) -> MutexGuard<'_, HashMap<String, Live>> {
        self.jobs.lock().unwrap_or_else(|p| p.into_inner())
    }

    pub(crate) fn settings(&self, profile: ProfileId) -> PrismSettings {
        PrismSettings::from_stored(self.store.settings(profile).as_deref())
    }

    /// Loads a Space's stored jobs once; running ones come back paused.
    fn ensure_loaded(&self, profile: ProfileId) {
        {
            let mut loaded = self.loaded.lock().unwrap_or_else(|p| p.into_inner());
            if !loaded.insert(profile) {
                return;
            }
        }
        let records = self.store.list(profile);
        let mut jobs = self.jobs();
        for mut record in records {
            if jobs.contains_key(&record.id) || jobs.len() >= MAX_LIVE_JOBS {
                continue;
            }
            let status = PrismStatus::parse(&record.state);
            if status.is_running() || status == PrismStatus::Queued {
                record.state = PrismStatus::Paused.as_str().into();
            }
            let view = view_of(profile, &record);
            jobs.insert(
                record.id.clone(),
                Live {
                    profile,
                    record,
                    view,
                    start: None,
                    control: None,
                },
            );
        }
    }

    fn emit(&self, view: PrismJobView) {
        (self.sink)(view);
    }

    fn persist(&self, profile: ProfileId, record: &PrismJobRecord) -> bool {
        self.store.save(profile, record)
    }

    /// Applies `edit` to a job of `profile` and emits the result.
    fn update(
        &self,
        profile: ProfileId,
        id: &str,
        persist: bool,
        edit: impl FnOnce(&mut Live),
    ) -> Option<PrismJobView> {
        let (view, record) = {
            let mut jobs = self.jobs();
            let live = jobs.get_mut(id).filter(|l| l.profile == profile)?;
            edit(live);
            live.view.status = PrismStatus::parse(&live.record.state);
            live.view.error = live
                .record
                .error_code
                .as_deref()
                .and_then(PrismErrorCode::parse);
            if live.view.error.is_none() {
                live.view.error_detail = None;
            }
            live.view.file_name = live.record.file_name.clone();
            (live.view.clone(), persist.then(|| live.record.clone()))
        };
        if let Some(record) = record {
            self.persist(profile, &record);
        }
        self.emit(view.clone());
        Some(view)
    }

    fn running_in(&self, profile: ProfileId) -> usize {
        self.jobs()
            .values()
            .filter(|l| l.profile == profile && l.control.is_some())
            .count()
    }

    /// Starts queued jobs of `profile` while it has free slots.
    pub(crate) fn pump(self: &Arc<Self>, profile: ProfileId) {
        let limit = self.settings(profile).max_concurrent as usize;
        loop {
            if self.running_in(profile) >= limit {
                return;
            }
            let next = {
                let jobs = self.jobs();
                jobs.values()
                    .filter(|l| {
                        l.profile == profile
                            && l.control.is_none()
                            && l.start.is_some()
                            && l.record.state == PrismStatus::Queued.as_str()
                    })
                    .min_by_key(|l| (l.record.created_at, l.record.id.clone()))
                    .map(|l| l.record.id.clone())
            };
            let Some(id) = next else {
                return;
            };
            if !self.launch(profile, &id) {
                return;
            }
        }
    }

    fn launch(self: &Arc<Self>, profile: ProfileId, id: &str) -> bool {
        let (start, checkpoint) = {
            let jobs = self.jobs();
            let Some(live) = jobs.get(id).filter(|l| l.profile == profile) else {
                return false;
            };
            (live.start.clone(), live.record.checkpoint.clone())
        };
        match start {
            Some(Start::File(file)) => {
                self.launch_file(profile, id, file, checkpoint);
                true
            }
            Some(Start::Media(start)) => {
                let token = CancellationToken::new();
                self.update(profile, id, true, |l| {
                    l.control = Some(Control::Media(token.clone()));
                    l.record.state = PrismStatus::Probing.as_str().into();
                    l.record.error_code = None;
                });
                let inner = self.clone();
                let id = id.to_string();
                tokio::spawn(async move {
                    media::run(inner, profile, id, start, token).await;
                });
                true
            }
            None => false,
        }
    }

    fn launch_file(
        self: &Arc<Self>,
        profile: ProfileId,
        id: &str,
        file: FileStart,
        checkpoint: Option<String>,
    ) {
        let settings = self.settings(profile);
        let mut request = DownloadRequest::new(file.url.clone(), file.dir.clone());
        request.destination.file_name = file.file_name.as_deref().map(safe_file_name);
        request.cookies = file.cookies.clone();
        request.referer = file.referer.clone();
        request.user_agent = file.user_agent.clone();
        request.proxy = Some((self.proxy)(profile).engine_config_for(&file.url));
        request.connections = settings.max_connections.clamp(1, 32) as u8;
        request.speed_limit = settings.speed_limit_bytes();
        request.use_server_timestamp = true;
        let resume = checkpoint
            .as_deref()
            .and_then(|c| serde_json::from_str::<prism_engine::ResumeState>(c).ok());
        let handle = self.engine.start(request, resume, Vec::new());
        let monitor = handle.clone();
        self.update(profile, id, true, |l| {
            l.control = Some(Control::File(handle));
            l.record.state = PrismStatus::Downloading.as_str().into();
            l.record.error_code = None;
        });
        let inner = self.clone();
        let id = id.to_string();
        tokio::spawn(async move {
            inner.monitor_file(profile, id, monitor).await;
        });
    }

    async fn monitor_file(
        self: Arc<Self>,
        profile: ProfileId,
        id: String,
        handle: prism_engine::DownloadHandle,
    ) {
        let mut tick = tokio::time::interval(TICK);
        let mut checkpointed = Instant::now();
        while !handle.is_finished() {
            tick.tick().await;
            let snapshot = handle.snapshot();
            let checkpoint = if checkpointed.elapsed() >= CHECKPOINT_EVERY {
                checkpointed = Instant::now();
                handle
                    .checkpoint()
                    .await
                    .and_then(|s| serde_json::to_string(&s).ok())
            } else {
                None
            };
            let persist = checkpoint.is_some();
            self.update(profile, &id, persist, |l| {
                apply_snapshot(l, &snapshot);
                if let Some(c) = checkpoint {
                    l.record.checkpoint = Some(c);
                }
            });
        }
        let result = handle.wait().await;
        let snapshot = handle.snapshot();
        let resume = handle
            .resume_state()
            .and_then(|s| serde_json::to_string(&s).ok());
        self.update(profile, &id, true, |l| {
            apply_snapshot(l, &snapshot);
            l.control = None;
            l.view.speed_bps = 0.0;
            l.view.eta_secs = None;
            l.view.active_connections = 0;
            match &result {
                Ok(done) => {
                    l.record.state = PrismStatus::Completed.as_str().into();
                    l.record.bytes_done = done.size as i64;
                    l.record.total_bytes = Some(done.size as i64);
                    l.view.bytes_done = done.size as f64;
                    l.view.total_bytes = Some(done.size as f64);
                    if let Some(name) = done.path.file_name() {
                        l.record.file_name = name.to_string_lossy().into_owned();
                    }
                    l.record.checkpoint = None;
                    l.start = None;
                }
                Err(prism_engine::EngineError::Paused) => {
                    l.record.state = PrismStatus::Paused.as_str().into();
                    l.record.checkpoint = resume.clone();
                }
                Err(prism_engine::EngineError::Cancelled) => {
                    l.record.state = PrismStatus::Cancelled.as_str().into();
                    l.record.checkpoint = None;
                    l.start = None;
                }
                Err(error) => {
                    l.record.state = PrismStatus::Failed.as_str().into();
                    l.record.error_code = Some(PrismErrorCode::from_engine(error).as_str().into());
                    l.record.checkpoint = resume.clone();
                }
            }
        });
        self.pump(profile);
    }

    /// Records a media job's progress (called by the media runner).
    pub(crate) fn media_progress(
        &self,
        profile: ProfileId,
        id: &str,
        persist: bool,
        edit: impl FnOnce(&mut PrismJobRecord, &mut PrismJobView),
    ) {
        self.update(profile, id, persist, |l| edit(&mut l.record, &mut l.view));
    }

    pub(crate) fn media_finished(
        self: &Arc<Self>,
        profile: ProfileId,
        id: &str,
        outcome: Result<PathBuf, Option<(PrismErrorCode, Option<String>)>>,
    ) {
        self.update(profile, id, true, |l| {
            l.control = None;
            l.view.speed_bps = 0.0;
            l.view.eta_secs = None;
            match &outcome {
                Ok(path) => {
                    l.record.state = PrismStatus::Completed.as_str().into();
                    if let Some(name) = path.file_name() {
                        l.record.file_name = name.to_string_lossy().into_owned();
                    }
                    if let Ok(meta) = std::fs::metadata(path) {
                        l.record.bytes_done = meta.len() as i64;
                        l.record.total_bytes = Some(meta.len() as i64);
                        l.view.bytes_done = meta.len() as f64;
                        l.view.total_bytes = Some(meta.len() as f64);
                    }
                    l.start = None;
                }
                // Stopped: a pause keeps its state (yt-dlp resumes its parts).
                Err(None) => {
                    if l.record.state != PrismStatus::Paused.as_str() {
                        l.record.state = PrismStatus::Cancelled.as_str().into();
                    }
                }
                Err(Some((code, detail))) => {
                    l.record.state = PrismStatus::Failed.as_str().into();
                    l.record.error_code = Some(code.as_str().into());
                    l.view.error_detail = detail.clone();
                }
            }
        });
        self.pump(profile);
    }
}

fn apply_snapshot(live: &mut Live, snapshot: &ProgressSnapshot) {
    let state = match snapshot.state {
        DownloadState::Probing => PrismStatus::Probing,
        DownloadState::Downloading => PrismStatus::Downloading,
        DownloadState::Finalizing => PrismStatus::Finalizing,
        DownloadState::Merging => PrismStatus::Merging,
        // Terminal states are set from the job's result.
        _ => PrismStatus::parse(&live.record.state),
    };
    live.record.state = state.as_str().into();
    live.record.bytes_done = snapshot.downloaded as i64;
    live.record.total_bytes = snapshot.total.map(|t| t as i64);
    if let Some(name) = snapshot.file_name.as_deref().filter(|n| !n.is_empty()) {
        live.record.file_name = name.to_string();
    }
    live.view.bytes_done = snapshot.downloaded as f64;
    live.view.total_bytes = snapshot.total.map(|t| t as f64);
    live.view.speed_bps = snapshot.speed as f64;
    live.view.eta_secs = snapshot.eta.map(|e| e.as_secs_f64());
    live.view.active_connections = snapshot.active_connections;
    live.view.segments = view_segments(snapshot);
}

impl PrismManager {
    /// A manager whose yt-dlp/ffmpeg live in `tools_dir`.
    pub fn new(
        tools_dir: PathBuf,
        store: Arc<dyn PrismStorePort>,
        proxy: ProxyResolver,
        sink: ProgressSink,
    ) -> Self {
        let config = EngineConfig {
            user_agent: format!("Zephium/{}", env!("CARGO_PKG_VERSION")),
            temp_suffix: ".zephiumpart".into(),
            ..EngineConfig::default()
        };
        Self {
            inner: Arc::new(Inner {
                engine: Engine::new(config),
                video: VideoService::new(tools_dir, media::video_options(None)),
                store,
                proxy,
                sink,
                jobs: Mutex::new(HashMap::new()),
                loaded: Mutex::new(std::collections::HashSet::new()),
                fallback: std::sync::OnceLock::new(),
            }),
        }
    }

    pub fn settings(&self, profile: ProfileId) -> PrismSettings {
        self.inner.settings(profile)
    }

    pub fn save_settings(&self, profile: ProfileId, settings: PrismSettings) -> bool {
        let settings = settings.clamped();
        let Some(doc) = settings.to_stored() else {
            return false;
        };
        if !self.inner.store.save_settings(profile, &doc) {
            return false;
        }
        let rate = settings.speed_limit_bytes();
        let connections = settings.max_connections as u8;
        for live in self.inner.jobs().values() {
            if live.profile == profile {
                if let Some(Control::File(handle)) = &live.control {
                    handle.set_speed_limit(rate);
                    handle.set_connections(connections);
                }
            }
        }
        self.inner.pump(profile);
        true
    }

    /// Every job of the Space, newest first.
    pub fn list(&self, profile: ProfileId) -> Vec<PrismJobView> {
        self.inner.ensure_loaded(profile);
        let mut views: Vec<PrismJobView> = self
            .inner
            .jobs()
            .values()
            .filter(|l| l.profile == profile)
            .map(|l| l.view.clone())
            .collect();
        views.sort_by(|a, b| {
            b.created_at
                .total_cmp(&a.created_at)
                .then_with(|| a.id.cmp(&b.id))
        });
        views
    }

    fn admit(
        &self,
        profile: ProfileId,
        record: PrismJobRecord,
        start: Start,
    ) -> Result<PrismJobView, PrismRefusal> {
        self.inner.ensure_loaded(profile);
        if self.inner.jobs().len() >= MAX_LIVE_JOBS {
            return Err(PrismRefusal::Capacity);
        }
        if !self.inner.persist(profile, &record) {
            return Err(PrismRefusal::Store);
        }
        let view = view_of(profile, &record);
        self.inner.jobs().insert(
            record.id.clone(),
            Live {
                profile,
                record,
                view: view.clone(),
                start: Some(start),
                control: None,
            },
        );
        self.inner.emit(view.clone());
        self.inner.pump(profile);
        Ok(self
            .inner
            .jobs()
            .get(&view.id)
            .map_or(view, |l| l.view.clone()))
    }

    /// Queues a file download for the Space.
    pub fn start_file(
        &self,
        profile: ProfileId,
        start: FileStart,
    ) -> Result<PrismJobView, PrismRefusal> {
        let url = validate_url(start.url.as_str())?;
        let name = start
            .file_name
            .as_deref()
            .map(safe_file_name)
            .unwrap_or_else(|| {
                safe_file_name(
                    url.path_segments()
                        .and_then(|mut s| s.next_back())
                        .filter(|s| !s.is_empty())
                        .unwrap_or("download"),
                )
            });
        let record = PrismJobRecord {
            id: ulid::Ulid::new().to_string(),
            kind: "file".into(),
            url: url.to_string(),
            file_name: name,
            dir: start.dir.to_string_lossy().into_owned(),
            state: PrismStatus::Queued.as_str().into(),
            bytes_done: 0,
            total_bytes: None,
            media_site: None,
            thumbnail_url: None,
            page_title: None,
            format_preset: None,
            error_code: None,
            checkpoint: None,
            created_at: now_secs(),
            updated_at: 0,
        };
        self.admit(profile, record, Start::File(FileStart { url, ..start }))
    }

    /// Queues one file the fallback API named for a post of `site`: a file
    /// download, shown with the post's site, title and thumbnail and marked
    /// as the fallback's.
    pub fn start_fallback_file(
        &self,
        profile: ProfileId,
        start: FileStart,
        site: MediaSite,
        title: Option<String>,
        thumbnail: Option<String>,
    ) -> Result<PrismJobView, PrismRefusal> {
        let url = validate_url(start.url.as_str())?;
        let name = start
            .file_name
            .as_deref()
            .map(safe_file_name)
            .unwrap_or_else(|| safe_file_name("download"));
        let record = PrismJobRecord {
            id: ulid::Ulid::new().to_string(),
            kind: "fallback".into(),
            url: url.to_string(),
            file_name: name,
            dir: start.dir.to_string_lossy().into_owned(),
            state: PrismStatus::Queued.as_str().into(),
            bytes_done: 0,
            total_bytes: None,
            media_site: Some(site.as_str().into()),
            thumbnail_url: thumbnail.filter(|t| crate::thumbnail::thumbnail_url(t).is_some()),
            page_title: title.map(|t| t.chars().take(300).collect()),
            format_preset: None,
            error_code: None,
            checkpoint: None,
            created_at: now_secs(),
            updated_at: 0,
        };
        self.admit(profile, record, Start::File(FileStart { url, ..start }))
    }

    /// Queues a media download (yt-dlp) for the Space.
    pub fn start_media(
        &self,
        profile: ProfileId,
        start: MediaStart,
    ) -> Result<PrismJobView, PrismRefusal> {
        let url = validate_url(start.url.as_str())?;
        let title = start
            .page_title
            .as_deref()
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .map(|t| t.chars().take(300).collect::<String>());
        let record = PrismJobRecord {
            id: ulid::Ulid::new().to_string(),
            kind: "media".into(),
            url: url.to_string(),
            file_name: safe_file_name(title.as_deref().unwrap_or("video")),
            dir: start.dir.to_string_lossy().into_owned(),
            state: PrismStatus::Queued.as_str().into(),
            bytes_done: 0,
            total_bytes: None,
            media_site: Some(media_site(&url).as_str().into()),
            thumbnail_url: start.thumbnail_url.clone(),
            page_title: title,
            format_preset: Some(start.preset.as_str().into()),
            error_code: None,
            checkpoint: None,
            created_at: now_secs(),
            updated_at: 0,
        };
        self.admit(profile, record, Start::Media(MediaStart { url, ..start }))
    }

    pub fn pause(&self, profile: ProfileId, id: &str) -> Result<(), PrismRefusal> {
        self.inner.ensure_loaded(profile);
        let mut jobs = self.inner.jobs();
        let live = jobs
            .get_mut(id)
            .filter(|l| l.profile == profile)
            .ok_or(PrismRefusal::Unknown)?;
        match &live.control {
            Some(Control::File(handle)) => {
                handle.request_pause();
                Ok(())
            }
            // yt-dlp keeps its own `.part` files: cancelling it is a pause.
            Some(Control::Media(token)) => {
                token.cancel();
                live.record.state = PrismStatus::Paused.as_str().into();
                Ok(())
            }
            None if live.record.state == PrismStatus::Queued.as_str() => {
                live.record.state = PrismStatus::Paused.as_str().into();
                drop(jobs);
                self.inner.update(profile, id, true, |_| {});
                Ok(())
            }
            None => Err(PrismRefusal::WrongState),
        }
    }

    /// Puts a paused or failed job back in the queue.
    pub fn resume(&self, profile: ProfileId, id: &str) -> Result<(), PrismRefusal> {
        self.inner.ensure_loaded(profile);
        let refusal = {
            let mut jobs = self.inner.jobs();
            let live = jobs
                .get_mut(id)
                .filter(|l| l.profile == profile)
                .ok_or(PrismRefusal::Unknown)?;
            let status = PrismStatus::parse(&live.record.state);
            if live.control.is_some()
                || !matches!(status, PrismStatus::Paused | PrismStatus::Failed)
            {
                Some(PrismRefusal::WrongState)
            } else {
                if live.start.is_none() {
                    live.start = restart_of(&live.record);
                }
                if live.start.is_none() {
                    Some(PrismRefusal::WrongState)
                } else {
                    None
                }
            }
        };
        if let Some(refusal) = refusal {
            return Err(refusal);
        }
        self.inner.update(profile, id, true, |l| {
            l.record.state = PrismStatus::Queued.as_str().into();
            l.record.error_code = None;
        });
        self.inner.pump(profile);
        Ok(())
    }

    pub fn cancel(&self, profile: ProfileId, id: &str) -> Result<(), PrismRefusal> {
        self.inner.ensure_loaded(profile);
        let running = {
            let jobs = self.inner.jobs();
            let live = jobs
                .get(id)
                .filter(|l| l.profile == profile)
                .ok_or(PrismRefusal::Unknown)?;
            match &live.control {
                Some(Control::File(handle)) => {
                    handle.cancel(true);
                    true
                }
                Some(Control::Media(token)) => {
                    token.cancel();
                    true
                }
                None => false,
            }
        };
        if !running {
            self.inner.update(profile, id, true, |l| {
                if !PrismStatus::parse(&l.record.state).is_finished() {
                    l.record.state = PrismStatus::Cancelled.as_str().into();
                }
                l.record.checkpoint = None;
                l.start = None;
            });
        }
        Ok(())
    }

    /// Forgets a finished job (the file stays where it is).
    pub fn remove(&self, profile: ProfileId, id: &str) -> Result<(), PrismRefusal> {
        self.inner.ensure_loaded(profile);
        {
            let jobs = self.inner.jobs();
            let live = jobs
                .get(id)
                .filter(|l| l.profile == profile)
                .ok_or(PrismRefusal::Unknown)?;
            if live.control.is_some() {
                return Err(PrismRefusal::WrongState);
            }
        }
        self.inner.store.delete(profile, id);
        self.inner.jobs().remove(id);
        Ok(())
    }

    pub fn clear_finished(&self, profile: ProfileId) -> usize {
        self.inner.ensure_loaded(profile);
        self.inner.jobs().retain(|_, l| {
            l.profile != profile || !PrismStatus::parse(&l.record.state).is_finished()
        });
        self.inner.store.clear_finished(profile)
    }

    pub fn pause_all(&self, profile: ProfileId) {
        for id in self.ids(profile) {
            let _ = self.pause(profile, &id);
        }
    }

    pub fn resume_all(&self, profile: ProfileId) {
        for id in self.ids(profile) {
            let _ = self.resume(profile, &id);
        }
    }

    fn ids(&self, profile: ProfileId) -> Vec<String> {
        self.inner.ensure_loaded(profile);
        self.inner
            .jobs()
            .values()
            .filter(|l| l.profile == profile)
            .map(|l| l.record.id.clone())
            .collect()
    }

    /// The job's file, when it completed.
    pub fn completed_path(&self, profile: ProfileId, id: &str) -> Option<PathBuf> {
        let jobs = self.inner.jobs();
        let live = jobs.get(id).filter(|l| l.profile == profile)?;
        (live.record.state == PrismStatus::Completed.as_str())
            .then(|| PathBuf::from(&live.record.dir).join(&live.record.file_name))
    }

    /// Drops every in-memory job of a Space that is being deleted, stopping
    /// running ones; the store purges the rows with the Space.
    pub fn forget_space(&self, profile: ProfileId) {
        let mut jobs = self.inner.jobs();
        for live in jobs.values().filter(|l| l.profile == profile) {
            match &live.control {
                Some(Control::File(handle)) => handle.cancel(false),
                Some(Control::Media(token)) => token.cancel(),
                None => {}
            }
        }
        jobs.retain(|_, l| l.profile != profile);
        self.inner
            .loaded
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .remove(&profile);
    }

    /// Stops every running job, keeping checkpoints, before the app exits.
    pub fn shutdown(&self) {
        for live in self.inner.jobs().values() {
            match &live.control {
                Some(Control::File(handle)) => handle.request_pause(),
                Some(Control::Media(token)) => token.cancel(),
                None => {}
            }
        }
    }
}

/// Start parameters rebuilt from a stored record (after a restart there are
/// no cookies; the Space's proxy is resolved again at launch).
fn restart_of(record: &PrismJobRecord) -> Option<Start> {
    let url = validate_url(&record.url).ok()?;
    let dir = PathBuf::from(&record.dir);
    if record.kind == "media" {
        let preset = record
            .format_preset
            .as_deref()
            .and_then(|p| serde_json::from_value(serde_json::Value::String(p.into())).ok())
            .unwrap_or_default();
        Some(Start::Media(MediaStart {
            url,
            dir,
            preset,
            page_title: record.page_title.clone(),
            thumbnail_url: record.thumbnail_url.clone(),
            cookies: None,
            user_agent: None,
            subtitles: false,
        }))
    } else {
        Some(Start::File(FileStart {
            url,
            dir,
            file_name: Some(record.file_name.clone()),
            cookies: None,
            referer: None,
            user_agent: None,
        }))
    }
}
