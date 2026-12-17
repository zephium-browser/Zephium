use crate::Client;
use zephium_app::home::{HomeCommand, Reply};
// Media & Files: native import into the profile's media store, bounded
// serving of admitted images to privileged chrome, and OS open for the rest.
use std::time::Duration;
use zephium_core::ids::{ProfileId, ResourceId};
use zephium_core::resources::{
    MediaAssetV1, MediaImport, MediaKind, MediaOrigin, ResourceCall, ResourceContent,
    ResourceError, ResourceResponse, MAX_MEDIA_FILE_BYTES, MAX_MEDIA_IMAGE_BYTES,
};
use zephium_core::work::{desk::DeskPictureName, WorkEnvironmentId};
use zephium_ipc::MediaImportV1;
#[cfg(target_os = "windows")]
const ORIGIN: &str = "http://zephium-media.localhost";
#[cfg(not(target_os = "windows"))]
const ORIGIN: &str = "zephium-media://localhost";
const DESK_PREFIX: &str = "/desk/";
const LINK_PREFIX: &str = "/link/";
const FRAME_PREFIX: &str = "/frame/";
pub(crate) fn desk_picture_url(
    profile: ProfileId,
    desk: WorkEnvironmentId,
    picture: &DeskPictureName,
    revision: u64,
) -> String {
    format!(
        "{ORIGIN}{DESK_PREFIX}{profile}/{desk}/{}?v={revision}",
        picture.as_str()
    )
}

pub(crate) fn link_picture_url(profile: ProfileId, desk: WorkEnvironmentId, id: u64) -> String {
    format!("{ORIGIN}{LINK_PREFIX}{profile}/{desk}/{id}")
}

fn profile_of(value: &str) -> Option<ProfileId> {
    ProfileId::parse(value).filter(|id| id.to_string() == value)
}

pub async fn media_import(
    caller: &Client,
    expected_profile: String,
    path: std::path::PathBuf,
) -> Result<MediaImportV1, crate::Unavailable> {
    let app = caller.clone();
    let shell = caller.services.shell.clone();
    let refused = |error| Ok(MediaImportV1::Refused { error });
    if !caller.current() {
        return refused(ResourceError::Unavailable);
    }
    let Some(profile) =
        profile_of(&expected_profile).filter(|_| caller.scope().profile_id == expected_profile)
    else {
        return refused(ResourceError::Invalid);
    };
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "file".into());
    let read = tokio::task::spawn_blocking(move || -> Result<Vec<u8>, ResourceError> {
        let file = std::fs::File::open(&path).map_err(|_| ResourceError::NotFound)?;
        let metadata = file.metadata().map_err(|_| ResourceError::Unavailable)?;
        if !metadata.is_file() {
            return Err(ResourceError::Invalid);
        }
        if metadata.len() > u64::from(MAX_MEDIA_FILE_BYTES) {
            return Err(ResourceError::Capacity);
        }
        read_import_bytes(file, u64::from(MAX_MEDIA_FILE_BYTES))
    })
    .await
    .map_err(|_| crate::Unavailable)?;
    let bytes = match read {
        Ok(bytes) => bytes,
        Err(error) => return refused(error),
    };
    let receiver = shell.import_media(
        profile,
        MediaImport {
            request_id: format!("media-import-{}", ResourceId::generate()),
            name,
            origin: MediaOrigin::Imported,
            bytes: std::sync::Arc::new(bytes),
        },
    );
    let reply = tokio::task::spawn_blocking(move || receiver.recv_timeout(Duration::from_secs(30)))
        .await
        .map_err(|_| crate::Unavailable)?;
    let Ok(reply) = reply else {
        return refused(ResourceError::OutcomeUnknown);
    };
    match reply.response {
        ResourceResponse::Applied { record, .. } => {
            app.services
                .events
                .send(crate::Event::Resource(crate::system::ResourceChanged {
                    profile: profile.to_string(),
                    kind: crate::system::ResourceChangeKind::Media,
                    id: record.id.clone(),
                    revision: record.revision.clone(),
                }));
            Ok(MediaImportV1::Imported {
                record: Box::new(record),
            })
        }
        ResourceResponse::Error { error } => refused(error),
        _ => refused(ResourceError::Invalid),
    }
}

pub(crate) fn read_import_bytes(
    reader: impl std::io::Read,
    limit: u64,
) -> Result<Vec<u8>, ResourceError> {
    use std::io::Read;
    // A selected file can grow after its metadata check. Bound the read itself
    // and keep the same open file, rather than reopening a replaceable path.
    let mut bytes = Vec::new();
    reader
        .take(limit.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|_| ResourceError::Unavailable)?;
    if bytes.len() as u64 > limit {
        return Err(ResourceError::Capacity);
    }
    Ok(bytes)
}

async fn media_asset(
    shell: &zephium_app::Handle,
    profile: ProfileId,
    id: &str,
) -> Result<MediaAssetV1, ResourceError> {
    if !zephium_core::resources::valid_id(id) {
        return Err(ResourceError::Invalid);
    }
    let receiver = shell.resource_call(profile, ResourceCall::Get { id: id.to_owned() });
    let reply = tokio::task::spawn_blocking(move || receiver.recv_timeout(Duration::from_secs(8)))
        .await
        .map_err(|_| ResourceError::Unavailable)?
        .map_err(|_| ResourceError::Unavailable)?;
    match reply.response {
        ResourceResponse::Record { record } => match record.draft.content {
            ResourceContent::Media { asset } if !record.trashed => Ok(asset),
            _ => Err(ResourceError::NotFound),
        },
        ResourceResponse::Error { error } => Err(error),
        _ => Err(ResourceError::Invalid),
    }
}

/// Opens a non-image asset with the OS default application. The blob is the
/// profile's own snapshot; nothing outside the media store is reachable.
pub async fn media_open(
    caller: &Client,
    expected_profile: String,
    id: String,
) -> Result<bool, crate::Unavailable> {
    let app = caller.clone();
    let shell = caller.services.shell.clone();
    if !caller.current() {
        return Ok(false);
    }
    let Some(profile) =
        profile_of(&expected_profile).filter(|_| caller.scope().profile_id == expected_profile)
    else {
        return Ok(false);
    };
    let Ok(asset) = media_asset(&shell, profile, &id).await else {
        return Ok(false);
    };
    let Some(path) = app.services.media.blob_path(profile, &asset.digest) else {
        return Ok(false);
    };
    if !caller.current() {
        return Ok(false);
    }
    let opened = tokio::task::spawn_blocking(move || path.is_file() && open_with_os(&path))
        .await
        .unwrap_or(false);
    Ok(opened)
}

#[cfg(not(target_os = "windows"))]
fn open_with_os(path: &std::path::Path) -> bool {
    #[cfg(target_os = "macos")]
    let mut command = {
        let mut command = std::process::Command::new("open");
        command.arg(path);
        command
    };
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let mut command = {
        let mut command = std::process::Command::new("xdg-open");
        command.arg(path);
        command
    };
    command
        .status()
        .map(|status| status.success())
        .unwrap_or(false)
}

#[cfg(target_os = "windows")]
fn open_with_os(path: &std::path::Path) -> bool {
    windows_shell_path(path, false)
}

#[cfg(target_os = "windows")]
fn windows_shell_path(path: &std::path::Path, reveal: bool) -> bool {
    use windows::core::{w, PCWSTR};
    use windows::Win32::Foundation::RPC_E_CHANGED_MODE;
    use windows::Win32::System::Com::{
        CoInitializeEx, CoTaskMemFree, CoUninitialize, COINIT_APARTMENTTHREADED,
    };
    use windows::Win32::UI::Shell::{
        SHOpenFolderAndSelectItems, SHParseDisplayName, ShellExecuteW,
    };
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    let Some(path) = windows_shell_wide(path) else {
        return false;
    };
    let initialized = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    if initialized.is_err() && initialized != RPC_E_CHANGED_MODE {
        return false;
    }
    let opened = if reveal {
        let mut item = std::ptr::null_mut();
        if unsafe { SHParseDisplayName(PCWSTR(path.as_ptr()), None, &mut item, 0, None) }.is_err() {
            false
        } else {
            let opened = unsafe { SHOpenFolderAndSelectItems(item, None, 0) }.is_ok();
            unsafe { CoTaskMemFree(Some(item.cast())) };
            opened
        }
    } else {
        let result = unsafe {
            ShellExecuteW(
                None,
                w!("open"),
                PCWSTR(path.as_ptr()),
                None,
                None,
                SW_SHOWNORMAL,
            )
        };
        result.0 as isize > 32
    };
    if initialized.is_ok() {
        unsafe { CoUninitialize() };
    }
    opened
}

#[cfg(target_os = "windows")]
fn windows_shell_wide(path: &std::path::Path) -> Option<Vec<u16>> {
    use std::os::windows::ffi::OsStrExt;
    let mut wide: Vec<_> = path.as_os_str().encode_wide().collect();
    if wide.is_empty() || wide.len() > 32766 || wide.contains(&0) {
        return None;
    }
    if wide.starts_with(&[92, 92, 63, 92, 85, 78, 67, 92]) {
        wide.drain(..6);
        wide[0] = 92;
    } else if wide.starts_with(&[92, 92, 63, 92]) {
        wide.drain(..4);
    }
    wide.push(0);
    Some(wide)
}

fn sniff_image(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("image/jpeg")
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Some("image/gif")
    } else if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some("image/webp")
    } else {
        None
    }
}

pub(crate) fn live_desk_picture_url(
    attempt: zephium_core::work::WorkAttemptId,
    step: zephium_core::work::WorkStepId,
    generation: u32,
) -> String {
    format!("{ORIGIN}{FRAME_PREFIX}{attempt}/{step}/{generation}")
}

pub async fn image(client: &Client, id: &str) -> Option<Vec<u8>> {
    if !client.current() {
        return None;
    }
    let profile = profile_of(&client.scope().profile_id)?;
    let asset = media_asset(&client.services.shell, profile, id)
        .await
        .ok()?;
    if asset.kind != MediaKind::Image {
        return None;
    }
    let session = client.clone();
    let bytes = tokio::task::spawn_blocking(move || {
        session
            .services
            .media
            .read(profile, &asset.digest, MAX_MEDIA_IMAGE_BYTES as usize)
    })
    .await
    .ok()??;
    sniff_image(&bytes)?;
    client.current().then_some(bytes)
}
pub async fn desk_picture(
    client: &Client,
    desk: WorkEnvironmentId,
    name: DeskPictureName,
) -> Option<(String, Vec<u8>)> {
    if !client.current() {
        return None;
    }
    let profile = profile_of(&client.scope().profile_id)?;
    let (tx, rx) = tokio::sync::oneshot::channel();
    let done = Reply::new(move |value| {
        let _ = tx.send(value);
    });
    if !client
        .services
        .shell
        .dispatch(crate::Command::Home(Box::new(HomeCommand::DeskPicture {
            profile,
            desk,
            name,
            done,
        })))
    {
        return None;
    }
    let result = tokio::time::timeout(super::home::RECORDS_TIMEOUT, rx)
        .await
        .ok()?
        .ok()??;
    client
        .current()
        .then_some((result.0.as_str().into(), result.1))
}
pub async fn page_frame(
    client: &Client,
    attempt: zephium_core::work::WorkAttemptId,
    step: zephium_core::work::WorkStepId,
    generation: u32,
) -> Option<(String, Vec<u8>)> {
    use crate::work_activity::FrameSource;
    if !client.current() {
        return None;
    }
    let current = profile_of(&client.scope().profile_id)?;
    match client
        .services
        .providers
        .activity
        .frame(attempt, step, generation)?
    {
        FrameSource::Stored(profile, desk, name) if current == profile => {
            desk_picture(client, desk, name).await
        }
        FrameSource::Live(profile, work, bytes) if current == profile => {
            let (tx, rx) = tokio::sync::oneshot::channel();
            let done = Reply::new(move |value| {
                let _ = tx.send(value);
            });
            if !client
                .services
                .shell
                .dispatch(crate::Command::Home(Box::new(HomeCommand::DeliverFrame {
                    profile,
                    work,
                    bytes,
                    done,
                })))
            {
                return None;
            }
            let bytes = tokio::time::timeout(super::home::RECORDS_TIMEOUT, rx)
                .await
                .ok()?
                .ok()??;
            client
                .current()
                .then(|| ("image/png".into(), bytes.as_ref().clone()))
        }
        _ => None,
    }
}

fn civil_date_today() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let days = (secs / 86_400) as i64;
    // Howard Hinnant's civil-from-days.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!("{y:04}-{m:02}-{d:02}")
}

fn image_name(url: &url::Url) -> String {
    url.path_segments()
        .and_then(|mut segments| segments.rfind(|s| !s.is_empty()).map(str::to_owned))
        .filter(|name| name.len() <= 120)
        .unwrap_or_else(|| "image".into())
}

async fn environment_snapshot(
    shell: &zephium_app::Handle,
    profile: ProfileId,
    id: zephium_core::work::WorkEnvironmentId,
) -> Result<zephium_core::work::environment::WorkEnvironmentSnapshot, ResourceError> {
    use zephium_core::work::{environment::*, port::*};
    let request = shell
        .work_call(
            profile,
            zephium_ipc::work::WorkCallV1::Environment {
                version: 1,
                request: WorkEnvironmentCall::Read { id },
            },
        )
        .map_err(|_| ResourceError::Unavailable)?;
    let projection = tokio::time::timeout(Duration::from_secs(8), request)
        .await
        .map_err(|_| ResourceError::Unavailable)?
        .map_err(|_| ResourceError::NotFound)?;
    match projection.reply {
        WorkReply::Environment(WorkEnvironmentReply::Snapshot { snapshot })
            if projection.profile == profile =>
        {
            Ok(*snapshot)
        }
        _ => Err(ResourceError::NotFound),
    }
}

async fn environment_edit(
    shell: &zephium_app::Handle,
    profile: ProfileId,
    id: zephium_core::work::WorkEnvironmentId,
    expected: zephium_core::work::WorkRevision,
    edit: zephium_core::work::environment::WorkEnvironmentEdit,
) -> Result<zephium_core::work::environment::WorkEnvironmentSnapshot, ResourceError> {
    use zephium_core::work::{environment::*, port::*, WorkCommandId};
    let request = shell
        .work_call(
            profile,
            zephium_ipc::work::WorkCallV1::Environment {
                version: 1,
                request: WorkEnvironmentCall::Command {
                    command: WorkCommandId::generate(),
                    intent: WorkEnvironmentIntent::Edit { id, expected, edit },
                },
            },
        )
        .map_err(|_| ResourceError::Unavailable)?;
    let projection = tokio::time::timeout(Duration::from_secs(8), request)
        .await
        .map_err(|_| ResourceError::Unavailable)?
        .map_err(|_| ResourceError::Conflict)?;
    match projection.reply {
        WorkReply::Environment(WorkEnvironmentReply::Applied { snapshot, .. })
            if projection.profile == profile =>
        {
            Ok(*snapshot)
        }
        _ => Err(ResourceError::Conflict),
    }
}
pub async fn media_admit_remote(
    app: &Client,
    expected_profile: String,
    environment: String,
    element: String,
    url: String,
) -> Result<zephium_ipc::MediaAdmitV1, crate::Unavailable> {
    use zephium_ipc::MediaAdmitV1;
    let refused = |error| Ok(MediaAdmitV1::Refused { error });
    if !app.current()
        || app.scope().private
        || app.scope().profile_id != expected_profile
        || url.len() > 8192
    {
        return refused(ResourceError::Unavailable);
    }
    let Some(profile) = profile_of(&expected_profile) else {
        return refused(ResourceError::Invalid);
    };
    let started = std::time::Instant::now();
    let mut trace = MediaAdmitTrace::default();
    let result = admit_remote(
        app,
        &app.services.shell,
        profile,
        environment,
        element,
        url,
        &mut trace,
    )
    .await;
    let outcome = match &result {
        Ok(MediaAdmitV1::Admitted { .. }) => "admitted",
        Ok(MediaAdmitV1::Refused { .. }) => "refused",
        Err(_) => "unknown",
    };
    let error = match &result {
        Ok(MediaAdmitV1::Refused { error }) => Some(*error),
        _ => None,
    };
    use super::work_provider::record_diagnostic;

    record_diagnostic(format_args!(
        "work: phase=media_admit outcome={outcome} error={error:?} fetch={:?} bytes={} elapsed_ms={}",
        trace.fetch,
        trace.bytes,
        started.elapsed().as_millis()
    ));
    result
}
#[derive(Default)]
struct MediaAdmitTrace {
    bytes: usize,
    fetch: Option<zephium_agentic::public_asset::PublicAssetError>,
}

async fn admit_remote(
    app: &Client,
    shell: &zephium_app::Handle,
    profile: ProfileId,
    environment: String,
    element: String,
    url: String,
    trace: &mut MediaAdmitTrace,
) -> Result<zephium_ipc::MediaAdmitV1, crate::Unavailable> {
    use zephium_ipc::MediaAdmitV1;
    let refused = |error| Ok(MediaAdmitV1::Refused { error });
    {
        use zephium_core::work::{WorkElementId, WorkEnvironmentId};
        let (Some(environment), Some(element)) = (
            WorkEnvironmentId::parse(&environment),
            WorkElementId::parse(&element),
        ) else {
            return refused(ResourceError::Invalid);
        };
        let Ok(parsed) = url::Url::parse(&url) else {
            return refused(ResourceError::Invalid);
        };
        if !zephium_agentic::public_asset::public_https(&parsed) {
            return refused(ResourceError::Invalid);
        }
        let snapshot = match environment_snapshot(shell, profile, environment).await {
            Ok(snapshot) => snapshot,
            Err(error) => return refused(error),
        };
        let Some(subject) = snapshot
            .elements
            .iter()
            .find(|candidate| candidate.id == element)
        else {
            return refused(ResourceError::NotFound);
        };
        if !remote_image_target(&subject.reference) {
            return refused(ResourceError::Invalid);
        }
        let desk_asset = matches!(
            subject.reference,
            zephium_core::work::environment::WorkEnvironmentReference::Subject { .. }
        );
        let canvas = ShellCanvas {
            shell,
            profile,
            environment,
        };
        let routes = &app.services.routes;
        if !app.current() {
            return refused(ResourceError::Unavailable);
        }
        let resource = {
            let bytes =
                match zephium_agentic::public_asset::fetch_public_image(routes, parsed.as_str())
                    .await
                {
                    Ok(bytes) => bytes,
                    Err(error) => {
                        trace.fetch = Some(error);
                        return refused(match error {
                            zephium_agentic::public_asset::PublicAssetError::TooLarge => {
                                ResourceError::Capacity
                            }
                            _ => ResourceError::Unavailable,
                        });
                    }
                };
            if desk_asset {
                use zephium_core::work::{
                    desk::{DeskPictureNode, DeskReply},
                    port::WorkReply,
                    WorkError,
                };
                let digest = DeskPictureNode::asset_digest(&bytes);
                let bytes =
                    match tokio::task::spawn_blocking(move || super::raster::picture(&bytes)).await
                    {
                        Ok(Some(bytes)) => bytes,
                        _ => return refused(ResourceError::Capacity),
                    };
                trace.bytes = bytes.len();
                if !app.current() {
                    return refused(ResourceError::Unavailable);
                }
                let request =
                    match shell.store_desk_asset(profile, environment, element, digest, bytes) {
                        Ok(request) => request,
                        Err(_) => return refused(ResourceError::Unavailable),
                    };
                return match tokio::time::timeout(Duration::from_secs(8), request).await {
                    Ok(Ok(reply))
                        if reply.profile == profile
                            && matches!(
                                reply.reply,
                                WorkReply::Desk(DeskReply::PictureStored { .. })
                            ) =>
                    {
                        Ok(MediaAdmitV1::Admitted { element })
                    }
                    Ok(Err(WorkError::NotFound)) => refused(ResourceError::NotFound),
                    Ok(Err(WorkError::Capacity)) => refused(ResourceError::Capacity),
                    Ok(Err(WorkError::Conflict)) => refused(ResourceError::Conflict),
                    Ok(Err(WorkError::OutcomeUnknown)) | Err(_) => {
                        refused(ResourceError::OutcomeUnknown)
                    }
                    _ => refused(ResourceError::Unavailable),
                };
            }
            let bytes = match tokio::task::spawn_blocking(move || fit_for_display(bytes)).await {
                Ok(Some(bytes)) => bytes,
                _ => return refused(ResourceError::Capacity),
            };
            trace.bytes = bytes.len();
            if !app.current() {
                return refused(ResourceError::Unavailable);
            }
            let store = app.services.store.clone();
            let request_id =
                tokio::task::spawn_blocking(move || store.issue_fetched_request(profile))
                    .await
                    .map_err(|_| crate::Unavailable)?;
            let Some(request_id) = request_id else {
                return refused(ResourceError::Unavailable);
            };
            let receiver = shell.import_media(
                profile,
                MediaImport {
                    request_id,
                    name: image_name(&parsed),
                    origin: MediaOrigin::Fetched {
                        url: parsed.to_string(),
                        observed_at: civil_date_today(),
                    },
                    bytes: std::sync::Arc::new(bytes),
                },
            );
            let reply =
                tokio::task::spawn_blocking(move || receiver.recv_timeout(Duration::from_secs(30)))
                    .await
                    .map_err(|_| crate::Unavailable)?;
            let record = match reply.map(|reply| reply.response) {
                Ok(ResourceResponse::Applied { record, .. }) => record,
                Ok(ResourceResponse::Error { error }) => return refused(error),
                _ => return refused(ResourceError::OutcomeUnknown),
            };
            app.services
                .events
                .send(crate::Event::Resource(crate::system::ResourceChanged {
                    profile: profile.to_string(),
                    kind: crate::system::ResourceChangeKind::Media,
                    id: record.id.clone(),
                    revision: record.revision.clone(),
                }));
            let Some(resource) = ResourceId::parse(&record.id) else {
                return refused(ResourceError::Invalid);
            };
            resource
        };
        match attach_picture(&canvas, element, resource).await {
            Ok(media) => Ok(MediaAdmitV1::Admitted { element: media }),
            Err(error) => refused(error),
        }
    }
}

/// The canvas as the admission sees it, so the retry logic is testable
/// without a running shell.
trait Canvas {
    async fn read(
        &self,
    ) -> Result<zephium_core::work::environment::WorkEnvironmentSnapshot, ResourceError>;
    async fn edit(
        &self,
        expected: zephium_core::work::WorkRevision,
        edit: zephium_core::work::environment::WorkEnvironmentEdit,
    ) -> Result<zephium_core::work::environment::WorkEnvironmentSnapshot, ResourceError>;
}

struct ShellCanvas<'a> {
    shell: &'a zephium_app::Handle,
    profile: ProfileId,
    environment: zephium_core::work::WorkEnvironmentId,
}

impl Canvas for ShellCanvas<'_> {
    async fn read(
        &self,
    ) -> Result<zephium_core::work::environment::WorkEnvironmentSnapshot, ResourceError> {
        environment_snapshot(self.shell, self.profile, self.environment).await
    }
    async fn edit(
        &self,
        expected: zephium_core::work::WorkRevision,
        edit: zephium_core::work::environment::WorkEnvironmentEdit,
    ) -> Result<zephium_core::work::environment::WorkEnvironmentSnapshot, ResourceError> {
        environment_edit(self.shell, self.profile, self.environment, expected, edit).await
    }
}

/// Puts the picture on the canvas and relates the subject to it. Each step
/// is checked against a fresh read, so a lost compare-and-set race, or an
/// earlier attempt that added the element but not the relation, completes
/// instead of duplicating or failing.
async fn attach_picture(
    canvas: &impl Canvas,
    subject: zephium_core::work::WorkElementId,
    resource: ResourceId,
) -> Result<zephium_core::work::WorkElementId, ResourceError> {
    use zephium_core::work::environment::*;
    const ATTEMPTS: usize = 3;
    let reference = WorkEnvironmentReference::Resource { resource };
    for _ in 0..ATTEMPTS {
        let mut snapshot = canvas.read().await?;
        let Some(area) = snapshot
            .elements
            .iter()
            .find(|candidate| candidate.id == subject)
            .map(|candidate| candidate.area)
        else {
            return Err(ResourceError::NotFound);
        };
        let media = match snapshot
            .elements
            .iter()
            .find(|candidate| candidate.reference == reference)
        {
            Some(existing) => existing.id,
            None => {
                let added = match canvas
                    .edit(
                        snapshot.revision,
                        WorkEnvironmentEdit::Add {
                            reference: reference.clone(),
                            area,
                        },
                    )
                    .await
                {
                    Ok(added) => added,
                    Err(ResourceError::Conflict) => continue,
                    Err(error) => return Err(error),
                };
                let Some(media) = added
                    .elements
                    .iter()
                    .find(|candidate| candidate.reference == reference)
                    .map(|candidate| candidate.id)
                else {
                    return Err(ResourceError::OutcomeUnknown);
                };
                snapshot = added;
                media
            }
        };
        if snapshot.relations.iter().any(|relation| {
            relation.from == subject
                && relation.to == media
                && relation.kind == WorkRelationKind::Uses
        }) {
            return Ok(media);
        }
        match canvas
            .edit(
                snapshot.revision,
                WorkEnvironmentEdit::Relate {
                    from: subject,
                    to: media,
                    relation: WorkRelationKind::Uses,
                },
            )
            .await
        {
            Ok(_) => return Ok(media),
            Err(ResourceError::Conflict) => continue,
            Err(error) => return Err(error),
        }
    }
    Err(ResourceError::Conflict)
}

/// A fetched picture as the canvas shows it: at most 1600 px on its long
/// edge and within the store's fetched-image limit. A picture already that
/// size passes unchanged; a larger one is scaled down and stored as JPEG, or
/// as PNG when it has transparency. None when it cannot be made to fit.
fn fit_for_display(bytes: Vec<u8>) -> Option<Vec<u8>> {
    use image::{ImageFormat, ImageReader};
    use std::io::Cursor;
    const EDGE: u32 = zephium_agentic::public_asset::DISPLAY_EDGE;
    let limit = zephium_core::resources::MAX_MEDIA_FETCHED_IMAGE_BYTES as usize;
    let format = image::guess_format(&bytes).ok()?;
    let mut reader = ImageReader::with_format(Cursor::new(bytes.as_slice()), format);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(zephium_core::resources::MAX_MEDIA_DIMENSION);
    limits.max_image_height = Some(zephium_core::resources::MAX_MEDIA_DIMENSION);
    limits.max_alloc = Some(256 * 1024 * 1024);
    reader.limits(limits.clone());
    let (width, height) = reader.into_dimensions().ok()?;
    if width.max(height) <= EDGE && bytes.len() <= limit {
        return Some(bytes);
    }
    if format == ImageFormat::Gif {
        return None;
    }
    let mut reader = ImageReader::with_format(Cursor::new(bytes.as_slice()), format);
    reader.limits(limits);
    let decoded = reader.decode().ok()?;
    let alpha =
        decoded.color().has_alpha() && decoded.to_rgba8().pixels().any(|pixel| pixel.0[3] < 255);
    for edge in [EDGE, 1200, 900] {
        let scaled = if decoded.width().max(decoded.height()) > edge {
            decoded.resize(edge, edge, image::imageops::FilterType::CatmullRom)
        } else {
            decoded.clone()
        };
        let mut out = Vec::new();
        let written = if alpha {
            scaled
                .to_rgba8()
                .write_to(&mut Cursor::new(&mut out), ImageFormat::Png)
        } else {
            image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 84)
                .encode_image(&scaled.to_rgb8())
        };
        if written.is_ok() && !out.is_empty() && out.len() <= limit {
            return Some(out);
        }
    }
    None
}

fn remote_image_target(
    reference: &zephium_core::work::environment::WorkEnvironmentReference,
) -> bool {
    use zephium_core::work::environment::WorkEnvironmentReference;
    // A lead's picks object is one artifact element whose items each name
    // their own pictures; each admitted picture relates to that element.
    matches!(
        reference,
        WorkEnvironmentReference::Subject { .. }
            | WorkEnvironmentReference::Link { .. }
            | WorkEnvironmentReference::Artifact { .. }
    )
}

#[cfg(test)]
mod display_tests {
    use super::fit_for_display;

    fn png(width: u32, height: u32, alpha: u8) -> Vec<u8> {
        let image = image::RgbaImage::from_fn(width, height, |x, y| {
            image::Rgba([(x / 13) as u8, (y / 10) as u8, 120, alpha])
        });
        let mut bytes = Vec::new();
        image::DynamicImage::ImageRgba8(image)
            .write_to(
                &mut std::io::Cursor::new(&mut bytes),
                image::ImageFormat::Png,
            )
            .unwrap();
        bytes
    }

    #[test]
    fn a_large_product_photo_is_scaled_to_display_size_instead_of_refused() {
        let small = png(800, 600, 255);
        assert_eq!(fit_for_display(small.clone()), Some(small));
        for alpha in [255, 128] {
            let fitted = fit_for_display(png(3200, 2400, alpha)).unwrap();
            let decoded = image::load_from_memory(&fitted).unwrap();
            assert_eq!((decoded.width(), decoded.height()), (1600, 1200));
            assert!(
                fitted.len() <= zephium_core::resources::MAX_MEDIA_FETCHED_IMAGE_BYTES as usize
            );
            assert_eq!(
                image::guess_format(&fitted).unwrap(),
                if alpha == 255 {
                    image::ImageFormat::Jpeg
                } else {
                    image::ImageFormat::Png
                }
            );
        }
    }
}

#[cfg(test)]
mod attach_tests {
    use super::{attach_picture, Canvas, ResourceError};
    use std::sync::Mutex;
    use zephium_core::ids::ResourceId;
    use zephium_core::work::environment::*;
    use zephium_core::work::{WorkElementId, WorkRevision};

    /// A canvas that applies the real pure edit and can lose the next
    /// compare-and-set to a concurrent writer.
    struct Fake {
        snapshot: Mutex<WorkEnvironmentSnapshot>,
        lose: Mutex<usize>,
        fail_relate: Mutex<usize>,
        edits: Mutex<usize>,
        next: Mutex<u128>,
    }

    impl Fake {
        fn new(lose: usize, fail_relate: usize) -> Self {
            let mut snapshot =
                WorkEnvironmentSnapshot::create(1.into(), 2.into(), 3.into(), "Workspace".into())
                    .unwrap();
            snapshot.elements.push(WorkEnvironmentElement {
                id: 10.into(),
                reference: WorkEnvironmentReference::Link {
                    url: "https://example.com/a".into(),
                    title: "a".into(),
                },
                area: None,
            });
            Self {
                snapshot: Mutex::new(snapshot),
                lose: Mutex::new(lose),
                fail_relate: Mutex::new(fail_relate),
                edits: Mutex::new(0),
                next: Mutex::new(100),
            }
        }
    }

    impl Canvas for Fake {
        async fn read(&self) -> Result<WorkEnvironmentSnapshot, ResourceError> {
            Ok(self.snapshot.lock().unwrap().clone())
        }
        async fn edit(
            &self,
            expected: WorkRevision,
            edit: WorkEnvironmentEdit,
        ) -> Result<WorkEnvironmentSnapshot, ResourceError> {
            let mut snapshot = self.snapshot.lock().unwrap();
            {
                let mut lose = self.lose.lock().unwrap();
                if *lose > 0 {
                    *lose -= 1;
                    snapshot.revision = snapshot.revision.next().unwrap();
                    return Err(ResourceError::Conflict);
                }
            }
            if matches!(edit, WorkEnvironmentEdit::Relate { .. }) {
                let mut fail = self.fail_relate.lock().unwrap();
                if *fail > 0 {
                    *fail -= 1;
                    return Err(ResourceError::Conflict);
                }
            }
            if snapshot.revision != expected {
                return Err(ResourceError::Conflict);
            }
            let id = {
                let mut next = self.next.lock().unwrap();
                *next += 1;
                *next
            };
            let mut applied = snapshot
                .edit(edit, WorkElementId::from(id), id.into(), id.into())
                .map_err(|_| ResourceError::Conflict)?;
            applied.revision = applied.revision.next().unwrap();
            *snapshot = applied.clone();
            *self.edits.lock().unwrap() += 1;
            Ok(applied)
        }
    }

    fn uses(fake: &Fake) -> usize {
        fake.snapshot.lock().unwrap().relations.len()
    }
    fn pictures(fake: &Fake) -> usize {
        fake.snapshot
            .lock()
            .unwrap()
            .elements
            .iter()
            .filter(|e| matches!(e.reference, WorkEnvironmentReference::Resource { .. }))
            .count()
    }

    #[tokio::test]
    async fn a_revision_miss_rereads_and_completes() {
        let fake = Fake::new(1, 0);
        assert!(attach_picture(&fake, 10.into(), ResourceId::from(7))
            .await
            .is_ok());
        assert_eq!((pictures(&fake), uses(&fake)), (1, 1));
    }

    #[tokio::test]
    async fn a_relate_that_failed_after_the_add_completes_without_a_duplicate() {
        let fake = Fake::new(0, 1);
        let media = attach_picture(&fake, 10.into(), ResourceId::from(7))
            .await
            .unwrap();
        assert_eq!((pictures(&fake), uses(&fake)), (1, 1));
        let again = attach_picture(&fake, 10.into(), ResourceId::from(7))
            .await
            .unwrap();
        assert_eq!(again, media);
        assert_eq!((pictures(&fake), uses(&fake)), (1, 1));
    }

    #[tokio::test]
    async fn an_existing_relation_is_success_without_edits() {
        let fake = Fake::new(0, 0);
        attach_picture(&fake, 10.into(), ResourceId::from(7))
            .await
            .unwrap();
        let before = *fake.edits.lock().unwrap();
        attach_picture(&fake, 10.into(), ResourceId::from(7))
            .await
            .unwrap();
        assert_eq!(*fake.edits.lock().unwrap(), before);
    }

    #[tokio::test]
    async fn persistent_conflict_gives_up_after_bounded_attempts() {
        let fake = Fake::new(10, 0);
        let result = attach_picture(&fake, 10.into(), ResourceId::from(7)).await;
        assert_eq!(result, Err(ResourceError::Conflict));
        assert_eq!(*fake.lose.lock().unwrap(), 7);
    }

    #[tokio::test]
    async fn a_missing_subject_is_not_found() {
        let fake = Fake::new(0, 0);
        let result = attach_picture(&fake, 99.into(), ResourceId::from(7)).await;
        assert_eq!(result, Err(ResourceError::NotFound));
    }
}
