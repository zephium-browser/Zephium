//! Media & Files: native import into the profile's media store, bounded
//! serving of admitted images to privileged chrome, and OS open for the rest.
use std::borrow::Cow;
use std::time::Duration;
use tauri::{AppHandle, Manager, State, WebviewWindow};
use tauri_plugin_dialog::DialogExt;
use zephium_core::ids::{ProfileId, ResourceId};
use zephium_core::resources::{
    MediaAssetV1, MediaImport, MediaKind, MediaOrigin, ResourceCall, ResourceContent,
    ResourceError, ResourceResponse, MAX_MEDIA_FILE_BYTES, MAX_MEDIA_IMAGE_BYTES,
};
use zephium_core::work::{desk::DeskPictureName, WorkEnvironmentId};
use zephium_ipc::MediaImportV1;

use super::home::LinkPicture;

pub(crate) const SCHEME: &str = "zephium-media";
#[cfg(target_os = "windows")]
const ORIGIN: &str = "http://zephium-media.localhost";
#[cfg(not(target_os = "windows"))]
const ORIGIN: &str = "zephium-media://localhost";
const DESK_PREFIX: &str = "/desk/";
const LINK_PREFIX: &str = "/link/";
// A 481×1 PNG, outside the 480-pixel picture bound. Image loads cannot read HTTP status.
const LINK_PICTURE_RETRY: &[u8] = b"\x89PNG\r\n\x1a\n\x00\x00\x00\x0dIHDR\x00\x00\x01\xe1\x00\x00\x00\x01\x08\x00\x00\x00\x00\xcc\x12I\xe4\x00\x00\x00\x0eIDATx\x9cc\x60\x18\x05\xc3\x1b\x00\x00\x01\xe2\x00\x01]\x12\xe3\xca\x00\x00\x00\x00IEND\xaeB\x60\x82";
const FRAME_PREFIX: &str = "/frame/";
const ROUTE_ID_BYTES: usize = 26;
const MAX_FRAME_GENERATION_BYTES: usize = 10;
const MAX_FRAME_ROUTE_PATH: usize =
    FRAME_PREFIX.len() + 2 * ROUTE_ID_BYTES + 2 + MAX_FRAME_GENERATION_BYTES;
const MAX_FRAME_WIDTH: u32 = 2560;
const MAX_FRAME_WIDTH_QUERY_BYTES: usize = 6;
const MAX_DESK_ROUTE_PATH: usize =
    DESK_PREFIX.len() + 2 * ROUTE_ID_BYTES + 2 + DeskPictureName::LEN;
const MAX_DESK_ROUTE_QUERY: usize = 22;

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

fn link_picture_key(
    label: &str,
    method: &tauri::http::Method,
    uri: &tauri::http::Uri,
) -> Option<(ProfileId, WorkEnvironmentId, u64)> {
    let path = uri.path();
    if !picture_request(label, method, uri)
        || uri.query().is_some()
        || path.len() > LINK_PREFIX.len() + 2 * ROUTE_ID_BYTES + 22
    {
        return None;
    }
    let (profile, rest) = path.strip_prefix(LINK_PREFIX)?.split_once('/')?;
    let (desk, raw) = rest.split_once('/')?;
    let id = raw.parse::<u64>().ok()?;
    let desk_id = WorkEnvironmentId::parse(desk)?;
    (id > 0 && id.to_string() == raw && desk_id.to_string() == desk).then_some((
        profile_of(profile)?,
        desk_id,
        id,
    ))
}

async fn link_scope(app: &AppHandle, profile: ProfileId, desk: WorkEnvironmentId) -> Option<()> {
    use zephium_app::home::{HomeCommand, Reply};
    if super::shutdown_started(app) {
        return None;
    }
    let shell = app.try_state::<zephium_app::Handle>()?;
    let (send, receive) = tokio::sync::oneshot::channel();
    if !shell.dispatch(zephium_app::Command::Home(Box::new(
        HomeCommand::DeskPictureScope {
            profile,
            desk,
            done: Reply::new(move |allowed| {
                let _ = send.send(allowed);
            }),
        },
    ))) {
        return None;
    }
    tokio::time::timeout(super::home::RECORDS_TIMEOUT, receive)
        .await
        .ok()?
        .ok()?
        .then_some(())
}

async fn link_picture_response(
    app: &AppHandle,
    (profile, desk, id): (ProfileId, WorkEnvironmentId, u64),
) -> LinkPicture {
    if link_scope(app, profile, desk).await.is_none() {
        return LinkPicture::Missing;
    }
    let Some(host) = app.try_state::<super::home::HomeHost>() else {
        return LinkPicture::Missing;
    };
    let picture = host.link_picture(profile, desk, id).await;
    if matches!(picture, LinkPicture::Ready(_)) && link_scope(app, profile, desk).await.is_none() {
        return LinkPicture::Missing;
    }
    picture
}

#[cfg(feature = "work-product")]
pub(crate) fn live_desk_picture_url(
    attempt: zephium_core::work::WorkAttemptId,
    step: zephium_core::work::WorkStepId,
    generation: u32,
) -> String {
    format!("{ORIGIN}{FRAME_PREFIX}{attempt}/{step}/{generation}")
}

fn picture_request(label: &str, method: &tauri::http::Method, uri: &tauri::http::Uri) -> bool {
    label == super::MAIN_LABEL
        && method == tauri::http::Method::GET
        && uri.scheme_str() == Some(SCHEME)
        && uri
            .authority()
            .is_some_and(|authority| authority.as_str() == "localhost")
}

fn desk_picture_key(
    label: &str,
    method: &tauri::http::Method,
    uri: &tauri::http::Uri,
) -> Option<(ProfileId, WorkEnvironmentId, DeskPictureName)> {
    let path = uri.path();
    if !picture_request(label, method, uri) || path.len() != MAX_DESK_ROUTE_PATH {
        return None;
    }
    let query = uri.query();
    if let Some(query) = query {
        let version = query
            .strip_prefix("v=")
            .filter(|_| query.len() <= MAX_DESK_ROUTE_QUERY)?;
        if version.parse::<u64>().ok()?.to_string() != version {
            return None;
        }
    }
    let (profile, rest) = path.strip_prefix(DESK_PREFIX)?.split_once('/')?;
    let (desk, picture) = rest.split_once('/')?;
    Some((
        profile_of(profile)?,
        WorkEnvironmentId::parse(desk)?,
        DeskPictureName::parse(picture)?,
    ))
}

fn desk_picture_response(
    app: &AppHandle,
    key: (ProfileId, WorkEnvironmentId, DeskPictureName),
) -> tauri::http::Response<Cow<'static, [u8]>> {
    let result = (|| {
        use zephium_app::home::{HomeCommand, Reply};
        if super::shutdown_started(app) {
            return None;
        }
        let shell = app.try_state::<zephium_app::Handle>()?;
        let (done, receive) = std::sync::mpsc::sync_channel(1);
        let (profile, desk, name) = key;
        if !shell.dispatch(zephium_app::Command::Home(Box::new(
            HomeCommand::DeskPicture {
                profile,
                desk,
                name,
                done: Reply::new(move |picture| {
                    let _ = done.try_send(picture);
                }),
            },
        ))) {
            return None;
        }
        receive.recv_timeout(super::home::RECORDS_TIMEOUT).ok()?
    })();
    match result {
        Some((mime, bytes)) => picture_response(200, bytes, mime.as_str()),
        None => picture_response(404, Vec::new(), "text/plain"),
    }
}

pub(crate) fn desk_erased(
    app: &AppHandle,
    profile: ProfileId,
    erasure: zephium_core::work::desk::DeskErasure,
) {
    #[cfg(feature = "work-product")]
    if let Some(state) = app.try_state::<super::work_product::WorkProductState>() {
        state.forget_desks(profile, &erasure);
    }
    if !erasure.media.is_empty() {
        let app = app.clone();
        tauri::async_runtime::spawn_blocking(move || {
            thumb::forget(&app, &profile.to_string(), &erasure.media)
        });
    }
}

/// Blob paths for the custom scheme; bytes are admitted only through the
/// store actor.
pub(crate) struct MediaBlobs(pub(crate) zephium_store::MediaStore);

fn profile_of(value: &str) -> Option<ProfileId> {
    ProfileId::parse(value).filter(|id| id.to_string() == value)
}

#[tauri::command]
#[specta::specta]
pub(crate) async fn media_import(
    caller: WebviewWindow,
    app: AppHandle,
    shell: State<'_, zephium_app::Handle>,
    expected_profile: String,
) -> Result<MediaImportV1, ()> {
    let refused = |error| Ok(MediaImportV1::Refused { error });
    if !super::authorize(&caller, super::CallerPolicy::Main, "media_import")
        || super::shutdown_started(&app)
    {
        return refused(ResourceError::Unavailable);
    }
    let Some(profile) = profile_of(&expected_profile) else {
        return refused(ResourceError::Invalid);
    };
    let picker = app.clone();
    let picked = tokio::task::spawn_blocking(move || picker.dialog().file().blocking_pick_file())
        .await
        .map_err(|_| ())?;
    let Some(picked) = picked else {
        return Ok(MediaImportV1::Cancelled);
    };
    let path = match picked {
        tauri_plugin_dialog::FilePath::Path(path) => path,
        tauri_plugin_dialog::FilePath::Url(url) => match url.to_file_path() {
            Ok(path) => path,
            Err(()) => return refused(ResourceError::Invalid),
        },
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
    .map_err(|_| ())?;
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
        .map_err(|_| ())?;
    let Ok(reply) = reply else {
        return refused(ResourceError::OutcomeUnknown);
    };
    match reply.response {
        ResourceResponse::Applied { record, .. } => {
            super::emit_media_changed(&app, &profile.to_string(), &record.id, &record.revision);
            Ok(MediaImportV1::Imported {
                record: Box::new(record),
            })
        }
        ResourceResponse::Error { error } => refused(error),
        _ => refused(ResourceError::Invalid),
    }
}

fn read_import_bytes(reader: impl std::io::Read, limit: u64) -> Result<Vec<u8>, ResourceError> {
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
#[tauri::command]
#[specta::specta]
pub(crate) async fn media_open(
    caller: WebviewWindow,
    app: AppHandle,
    shell: State<'_, zephium_app::Handle>,
    expected_profile: String,
    id: String,
) -> Result<bool, ()> {
    if !super::authorize(&caller, super::CallerPolicy::Main, "media_open")
        || super::shutdown_started(&app)
    {
        return Ok(false);
    }
    let Some(profile) = profile_of(&expected_profile) else {
        return Ok(false);
    };
    let Ok(asset) = media_asset(&shell, profile, &id).await else {
        return Ok(false);
    };
    let Some(blobs) = app.try_state::<MediaBlobs>() else {
        return Ok(false);
    };
    let Some(path) = blobs.0.blob_path(profile, &asset.digest) else {
        return Ok(false);
    };
    if !path.is_file() {
        return Ok(false);
    }
    let opened = tokio::task::spawn_blocking(move || open_with_os(&path))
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

fn respond(
    status: u16,
    body: Vec<u8>,
    content_type: &str,
) -> tauri::http::Response<Cow<'static, [u8]>> {
    media_response(
        status,
        body,
        content_type,
        if status == 200 {
            "private, max-age=31536000, immutable"
        } else {
            "private, no-store"
        },
    )
}

fn picture_response(
    status: u16,
    body: Vec<u8>,
    content_type: &str,
) -> tauri::http::Response<Cow<'static, [u8]>> {
    // Each request must repeat the focused-profile authorization.
    media_response(status, body, content_type, "private, no-store")
}

fn media_response(
    status: u16,
    body: Vec<u8>,
    content_type: &str,
    cache: &'static str,
) -> tauri::http::Response<Cow<'static, [u8]>> {
    tauri::http::Response::builder()
        .status(status)
        .header("Content-Type", content_type)
        .header("X-Content-Type-Options", "nosniff")
        .header("Cache-Control", cache)
        .header("Content-Security-Policy", "default-src 'none'; sandbox")
        .body(Cow::Owned(body))
        .unwrap_or_else(|_| tauri::http::Response::new(Cow::Borrowed(b"" as &[u8])))
}

/// Privileged media scheme. Card URLs select a still image by longest edge.
pub(crate) fn serve(
    ctx: tauri::UriSchemeContext<'_, tauri::Wry>,
    request: tauri::http::Request<Vec<u8>>,
    responder: tauri::UriSchemeResponder,
) {
    if ctx.webview_label() != super::MAIN_LABEL {
        return responder.respond(respond(403, Vec::new(), "text/plain"));
    }
    let app = ctx.app_handle().clone();
    let uri = request.uri().clone();
    if uri.path().starts_with(FRAME_PREFIX) {
        let Some(key) = frame_picture_key(ctx.webview_label(), request.method(), &uri) else {
            return responder.respond(picture_response(404, Vec::new(), "text/plain"));
        };
        tauri::async_runtime::spawn_blocking(move || {
            responder.respond(serve_page_frame(&app, key));
        });
        return;
    }
    if uri.path().starts_with(LINK_PREFIX) {
        let Some(key) = link_picture_key(ctx.webview_label(), request.method(), &uri) else {
            return responder.respond(picture_response(404, Vec::new(), "text/plain"));
        };
        tauri::async_runtime::spawn(async move {
            let response = match link_picture_response(&app, key).await {
                LinkPicture::Ready(bytes) => picture_response(200, bytes.to_vec(), "image/jpeg"),
                LinkPicture::Missing => picture_response(404, Vec::new(), "text/plain"),
                LinkPicture::Retry => {
                    picture_response(200, LINK_PICTURE_RETRY.to_vec(), "image/png")
                }
            };
            responder.respond(response);
        });
        return;
    }
    if uri.path().starts_with(DESK_PREFIX) {
        let Some(key) = desk_picture_key(ctx.webview_label(), request.method(), &uri) else {
            return responder.respond(picture_response(404, Vec::new(), "text/plain"));
        };
        tauri::async_runtime::spawn_blocking(move || {
            responder.respond(desk_picture_response(&app, key));
        });
        return;
    }
    tauri::async_runtime::spawn_blocking(move || {
        responder.respond(resolve(&app, uri.path(), uri.query()));
    });
}

fn resolve(
    app: &AppHandle,
    path: &str,
    query: Option<&str>,
) -> tauri::http::Response<Cow<'static, [u8]>> {
    let Some(path) = path.strip_prefix('/') else {
        return respond(404, Vec::new(), "text/plain");
    };
    if let Some(rest) = path.strip_prefix("record/") {
        return serve_record_media(app, rest);
    }
    if let Some(rest) = path.strip_prefix("avatar/") {
        return super::profiles::serve_avatar(app, rest);
    }
    if let Some(rest) = path.strip_prefix("account-avatar/") {
        return super::account::avatar::serve(rest);
    }
    let Some((path, width)) = thumb::rendition(path, query) else {
        return respond(404, Vec::new(), "text/plain");
    };
    let Some((profile_text, digest)) = path.split_once('/') else {
        return respond(404, Vec::new(), "text/plain");
    };
    let Some(profile) = profile_of(profile_text) else {
        return respond(404, Vec::new(), "text/plain");
    };
    let Some(blobs) = app.try_state::<MediaBlobs>() else {
        return respond(503, Vec::new(), "text/plain");
    };
    if let Some(width) = width {
        if let Some(hit) = thumb::cached(app, profile_text, digest, width) {
            return respond(200, hit.0, hit.1);
        }
    }
    static CARD_BUILD: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _card_build = width.map(|_| CARD_BUILD.lock().unwrap_or_else(|e| e.into_inner()));
    let Some(bytes) = blobs
        .0
        .read(profile, digest, MAX_MEDIA_IMAGE_BYTES as usize)
    else {
        return respond(404, Vec::new(), "text/plain");
    };
    let Some(mime) = sniff_image(&bytes) else {
        return respond(404, Vec::new(), "text/plain");
    };
    if let Some(width) = width {
        if let Some((small, small_mime)) = thumb::scaled(&bytes, width) {
            thumb::keep(app, profile_text, digest, width, &small, small_mime);
            return respond(200, small, small_mime);
        }
        return respond(404, Vec::new(), "text/plain");
    }
    respond(200, bytes, mime)
}

/// Immutable native record bytes, served only through the authenticated active
/// profile. No URL or fetch is derived from this descriptive reference.
fn serve_record_media(app: &AppHandle, encoded: &str) -> tauri::http::Response<Cow<'static, [u8]>> {
    use base64::Engine as _;
    use zephium_core::work::{media::WorkRecordMediaRefV1, port::WorkReply};
    if encoded.len() > 3072 || super::shutdown_started(app) {
        return respond(404, Vec::new(), "text/plain");
    }
    let media = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(encoded)
        .ok()
        .filter(|bytes| bytes.len() <= 2048)
        .and_then(|bytes| serde_json::from_slice::<WorkRecordMediaRefV1>(&bytes).ok())
        .filter(|media| media.validate().is_ok());
    let (Some(media), Some(shell)) = (media, app.try_state::<zephium_app::Handle>()) else {
        return respond(404, Vec::new(), "text/plain");
    };
    let profile = media.profile;
    let Some(reply) = shell.read_work_record_media(media).ok() else {
        return respond(404, Vec::new(), "text/plain");
    };
    let response = tauri::async_runtime::block_on(async {
        tokio::time::timeout(Duration::from_secs(3), reply).await
    });
    let Ok(Ok(response)) = response else {
        return respond(404, Vec::new(), "text/plain");
    };
    if response.profile != profile {
        return respond(404, Vec::new(), "text/plain");
    }
    let WorkReply::RecordMedia(bytes) = response.reply else {
        return respond(404, Vec::new(), "text/plain");
    };
    let mut reply = respond(200, bytes.0, "image/png");
    // Each request is actor-checked again after the Store callback; never
    // bypass that check by reusing a response from another active profile.
    reply.headers_mut().insert(
        "Cache-Control",
        tauri::http::HeaderValue::from_static("private, no-store"),
    );
    reply
}

type FramePictureKey = (
    zephium_core::work::WorkAttemptId,
    zephium_core::work::WorkStepId,
    u32,
);

fn frame_picture_key(
    label: &str,
    method: &tauri::http::Method,
    uri: &tauri::http::Uri,
) -> Option<FramePictureKey> {
    use zephium_core::work::{WorkAttemptId, WorkStepId};
    if !picture_request(label, method, uri) || uri.path().len() > MAX_FRAME_ROUTE_PATH {
        return None;
    }
    if let Some(query) = uri.query() {
        let raw = query
            .strip_prefix("w=")
            .filter(|_| query.len() <= MAX_FRAME_WIDTH_QUERY_BYTES)?;
        let width = raw.parse::<u32>().ok()?;
        if !(1..=MAX_FRAME_WIDTH).contains(&width) || width.to_string() != raw {
            return None;
        }
    }
    let (attempt, rest) = uri.path().strip_prefix(FRAME_PREFIX)?.split_once('/')?;
    let (step, version) = rest.split_once('/')?;
    let generation = version.parse::<u32>().ok()?;
    if generation.to_string() != version {
        return None;
    }
    Some((
        WorkAttemptId::parse(attempt)?,
        WorkStepId::parse(step)?,
        generation,
    ))
}

/// Compatibility address used by older Work views.
fn serve_page_frame(
    app: &AppHandle,
    key: FramePictureKey,
) -> tauri::http::Response<Cow<'static, [u8]>> {
    let unavailable = || picture_response(404, Vec::new(), "text/plain");
    #[cfg(feature = "work-product")]
    {
        use super::work_activity::FrameSource;
        use zephium_app::home::{HomeCommand, Reply};
        if super::shutdown_started(app) {
            return unavailable();
        }
        let (attempt, step, generation) = key;
        let Some(state) = app.try_state::<super::work_product::WorkProductState>() else {
            return unavailable();
        };
        match state.page_frame(attempt, step, generation) {
            Some(FrameSource::Stored(profile, desk, name)) => {
                desk_picture_response(app, (profile, desk, name))
            }
            Some(FrameSource::Live(profile, work, bytes)) => {
                let Some(shell) = app.try_state::<zephium_app::Handle>() else {
                    return unavailable();
                };
                let (done, receive) = std::sync::mpsc::sync_channel(1);
                if !shell.dispatch(zephium_app::Command::Home(Box::new(
                    HomeCommand::DeliverFrame {
                        profile,
                        work,
                        bytes,
                        done: Reply::new(move |result| {
                            let _ = done.try_send(result);
                        }),
                    },
                ))) {
                    return unavailable();
                }
                let Ok(Some(bytes)) = receive.recv_timeout(super::home::RECORDS_TIMEOUT) else {
                    return unavailable();
                };
                picture_response(200, bytes.as_ref().clone(), "image/png")
            }
            None => unavailable(),
        }
    }
    #[cfg(not(feature = "work-product"))]
    {
        let _ = (app, key);
        unavailable()
    }
}

/// Scaled copies of pictures at the width the canvas draws them: a picture
/// decoded at 1600 px costs six megabytes of the interface's memory to show
/// at 300, so the interface asks for the small one. Made once, kept on disk.
pub(crate) fn retire_profile_thumbnails(
    app: &AppHandle,
    profile: zephium_core::ids::ProfileId,
) -> std::io::Result<()> {
    thumb::retire(app, &profile.to_string())
}

mod thumb {
    use super::{AppHandle, Manager};
    use std::path::PathBuf;

    static LIFECYCLE: std::sync::LazyLock<std::sync::Mutex<std::collections::HashSet<String>>> =
        std::sync::LazyLock::new(Default::default);

    pub(super) fn retire(app: &AppHandle, profile: &str) -> std::io::Result<()> {
        let mut retired = LIFECYCLE.lock().unwrap_or_else(|p| p.into_inner());
        retired.insert(profile.into());
        let dir = app
            .path()
            .app_cache_dir()
            .map_err(std::io::Error::other)?
            .join("media-thumbs")
            .join(profile);
        let root = dir
            .parent()
            .ok_or_else(|| std::io::Error::from(std::io::ErrorKind::InvalidInput))?;
        match std::fs::symlink_metadata(root) {
            Ok(meta) if meta.file_type().is_dir() => {}
            Ok(_) => return Err(std::io::Error::from(std::io::ErrorKind::InvalidInput)),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(error) => return Err(error),
        }
        match std::fs::symlink_metadata(&dir) {
            Ok(meta) if meta.file_type().is_dir() => std::fs::remove_dir_all(&dir),
            Ok(_) => std::fs::remove_file(&dir),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(error),
        }?;
        #[cfg(unix)]
        std::fs::File::open(root)?.sync_all()?;
        match std::fs::symlink_metadata(dir) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            _ => Err(std::io::Error::other("profile thumbnails remain")),
        }
    }

    pub(super) fn forget(app: &AppHandle, profile: &str, digests: &[String]) {
        let _guard = LIFECYCLE.lock().unwrap_or_else(|p| p.into_inner());
        for digest in digests {
            for width in WIDTHS {
                if let Some(base) = path(app, profile, digest, width) {
                    if !base.ancestors().skip(1).take(2).all(|dir| {
                        std::fs::symlink_metadata(dir).is_ok_and(|meta| meta.file_type().is_dir())
                    }) {
                        continue;
                    }
                    for extension in ["jpg", "png"] {
                        let _ = std::fs::remove_file(base.with_extension(extension));
                        let legacy = base.with_file_name(format!("{digest}-{width}"));
                        let _ = std::fs::remove_file(legacy.with_extension(extension));
                    }
                }
            }
        }
    }

    /// The widths a copy is made at, so a few variants exist per picture.
    const WIDTHS: [u32; 9] = [160, 240, 360, 540, 720, 800, 1200, 1600, 2560];
    /// What the copies may hold on disk before the oldest go.
    const CACHE_BYTES: u64 = 96 * 1024 * 1024;

    pub(super) fn rendition<'a>(
        path: &'a str,
        query: Option<&str>,
    ) -> Option<(&'a str, Option<u32>)> {
        if let Some(card) = path.strip_prefix(zephium_core::resources::MEDIA_CARD_PATH) {
            return Some((card, Some(width(query)?)));
        }
        match query {
            Some("full=1") => Some((path, None)),
            _ => Some((path, Some(width(query)?))),
        }
    }

    pub(super) fn width(query: Option<&str>) -> Option<u32> {
        let asked = query
            .unwrap_or("w=720")
            .strip_prefix("w=")?
            .parse::<u32>()
            .ok()?;
        if !(1..=2560).contains(&asked) {
            return None;
        }
        Some(
            WIDTHS
                .into_iter()
                .rev()
                .find(|step| *step <= asked)
                .unwrap_or(asked),
        )
    }

    fn path(app: &AppHandle, profile: &str, digest: &str, width: u32) -> Option<PathBuf> {
        let plain = digest.len() == 64 && digest.bytes().all(|b| b.is_ascii_hexdigit());
        if !plain || !WIDTHS.contains(&width) {
            return None;
        }
        let dir = app.path().app_cache_dir().ok()?.join("media-thumbs");
        Some(dir.join(profile).join(format!("{digest}-still-{width}")))
    }

    pub(super) fn cached(
        app: &AppHandle,
        profile: &str,
        digest: &str,
        width: u32,
    ) -> Option<(Vec<u8>, &'static str)> {
        let retired = LIFECYCLE.lock().unwrap_or_else(|p| p.into_inner());
        if retired.contains(profile) {
            return None;
        }
        let base = path(app, profile, digest, width)?;
        for (extension, mime) in [("jpg", "image/jpeg"), ("png", "image/png")] {
            let Ok(file) = std::fs::File::open(base.with_extension(extension)) else {
                continue;
            };
            let limit = u64::from(width) * u64::from(width) * 5 + 4096;
            if let Ok(bytes) = super::read_import_bytes(file, limit) {
                if valid_still(&bytes, mime, width) {
                    return Some((bytes, mime));
                }
            }
        }
        None
    }

    fn valid_still(bytes: &[u8], mime: &str, width: u32) -> bool {
        use image::{ImageDecoder, ImageFormat, ImageReader};
        use std::io::Cursor;
        let dimensions = match (mime, image::guess_format(bytes)) {
            ("image/png", Ok(ImageFormat::Png)) => {
                let mut limits = image::Limits::default();
                limits.max_image_width = Some(width);
                limits.max_image_height = Some(width);
                limits.max_alloc = Some(8 << 20);
                let Ok(png) =
                    image::codecs::png::PngDecoder::with_limits(Cursor::new(bytes), limits)
                else {
                    return false;
                };
                if png.is_apng().ok() != Some(false) {
                    return false;
                }
                Some(png.dimensions())
            }
            ("image/jpeg", Ok(ImageFormat::Jpeg)) => {
                ImageReader::with_format(Cursor::new(bytes), ImageFormat::Jpeg)
                    .into_dimensions()
                    .ok()
            }
            _ => None,
        };
        dimensions.is_some_and(|(w, h)| {
            zephium_core::resources::media_card_size(w, h, width) == Some((w, h))
        })
    }

    pub(super) fn keep(
        app: &AppHandle,
        profile: &str,
        digest: &str,
        width: u32,
        bytes: &[u8],
        mime: &str,
    ) {
        let retired = LIFECYCLE.lock().unwrap_or_else(|p| p.into_inner());
        if retired.contains(profile) {
            return;
        }
        use std::sync::atomic::{AtomicU32, Ordering};
        static WRITES: AtomicU32 = AtomicU32::new(0);
        let Some(base) = path(app, profile, digest, width) else {
            return;
        };
        let file = base.with_extension(if mime == "image/png" { "png" } else { "jpg" });
        let Some(dir) = file.parent() else { return };
        if std::fs::create_dir_all(dir).is_err() {
            return;
        }
        let temporary = file.with_extension("tmp");
        if std::fs::write(&temporary, bytes).is_ok() && std::fs::rename(&temporary, &file).is_err()
        {
            let _ = std::fs::remove_file(&temporary);
        }
        if WRITES.fetch_add(1, Ordering::Relaxed).is_multiple_of(32) {
            if let Some(root) = dir.parent() {
                prune(root);
            }
        }
    }

    /// The oldest copies go until what is kept fits the cache.
    fn prune(root: &std::path::Path) {
        let mut files: Vec<(std::time::SystemTime, u64, PathBuf)> = Vec::new();
        for profile in std::fs::read_dir(root).into_iter().flatten().flatten() {
            for entry in std::fs::read_dir(profile.path())
                .into_iter()
                .flatten()
                .flatten()
            {
                if let Ok(meta) = entry.metadata() {
                    let stamp = meta
                        .accessed()
                        .or_else(|_| meta.modified())
                        .unwrap_or(std::time::UNIX_EPOCH);
                    files.push((stamp, meta.len(), entry.path()));
                }
            }
        }
        let mut total: u64 = files.iter().map(|file| file.1).sum();
        files.sort_by_key(|file| file.0);
        for (_, size, path) in files {
            if total <= CACHE_BYTES {
                break;
            }
            if std::fs::remove_file(path).is_ok() {
                total -= size;
            }
        }
    }

    /// Card responses are always a single frame, bounded along both axes.
    pub(super) fn scaled(bytes: &[u8], width: u32) -> Option<(Vec<u8>, &'static str)> {
        use image::{GenericImageView, ImageFormat, ImageReader};
        use std::io::Cursor;
        let format = image::guess_format(bytes).ok()?;
        if !matches!(
            format,
            ImageFormat::Png | ImageFormat::Gif | ImageFormat::WebP | ImageFormat::Jpeg
        ) {
            return None;
        }
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(zephium_core::resources::MAX_MEDIA_DIMENSION);
        limits.max_image_height = Some(zephium_core::resources::MAX_MEDIA_DIMENSION);
        limits.max_alloc = Some(256 * 1024 * 1024);
        let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
        reader.limits(limits.clone());
        let (natural, height) = reader.into_dimensions().ok()?;
        let (w, h) = zephium_core::resources::media_card_size(natural, height, width)?;
        let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
        reader.limits(limits);
        let decoded = reader.decode().ok()?;
        if decoded.dimensions() != (natural, height) {
            return None;
        }
        let small = if (natural, height) == (w, h) {
            decoded
        } else {
            decoded.resize_exact(w, h, image::imageops::FilterType::Triangle)
        };
        let alpha =
            small.color().has_alpha() && small.pixels().any(|(_, _, pixel)| pixel.0[3] < 255);
        let mut out = Vec::new();
        if alpha {
            small
                .to_rgba8()
                .write_to(&mut Cursor::new(&mut out), ImageFormat::Png)
                .ok()?;
            Some((out, "image/png"))
        } else {
            image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 82)
                .encode_image(&small.to_rgb8())
                .ok()?;
            Some((out, "image/jpeg"))
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn the_card_namespace_never_admits_an_original() {
            assert_eq!(rendition("card-v2/id/blob", Some("full=1")), None);
            assert_eq!(
                rendition("card-v2/id/blob", Some("w=160")),
                Some(("id/blob", Some(160)))
            );
            assert_eq!(rendition("id/blob", None), Some(("id/blob", Some(720))));
            assert_eq!(
                rendition("id/blob", Some("full=1")),
                Some(("id/blob", None))
            );
        }

        #[test]
        fn a_width_is_asked_in_steps() {
            assert_eq!(width(Some("w=100")), Some(100));
            assert_eq!(width(Some("x=1&w=300")), None);
            assert_eq!(width(Some("w=1600")), Some(1600));
            assert_eq!(width(Some("w=2000")), Some(1600));
            assert_eq!(width(Some("w=2560")), Some(2560));
            assert_eq!(width(Some("w=2561")), None);
            assert_eq!(width(Some("w=abc")), None);
            assert_eq!(width(None), Some(720));
        }

        #[cfg(feature = "work-product")]
        #[test]
        fn a_wide_picture_is_scaled_and_a_narrow_one_left_alone() {
            let png = |width: u32, height: u32, alpha: u8| {
                let mut out = Vec::new();
                image::RgbaImage::from_pixel(width, height, image::Rgba([10, 20, 30, alpha]))
                    .write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)
                    .unwrap();
                out
            };
            let (small, mime) = scaled(&png(1600, 900, 255), 360).unwrap();
            let decoded = image::load_from_memory(&small).unwrap();
            assert_eq!((decoded.width(), decoded.height()), (360, 203));
            assert_eq!(mime, "image/jpeg");
            let (clear, mime) = scaled(&png(1600, 900, 128), 360).unwrap();
            assert_eq!(image::load_from_memory(&clear).unwrap().width(), 360);
            assert_eq!(mime, "image/png");
            assert!(scaled(&png(300, 200, 255), 360).is_some());
            let tall = scaled(&png(10, 8000, 255), 160).unwrap().0;
            assert_eq!(image::load_from_memory(&tall).unwrap().height(), 160);
            assert!(scaled(b"not a picture", 360).is_none());
        }

        #[test]
        fn animation_becomes_one_bounded_still() {
            let mut gif = Vec::new();
            {
                let mut encoder = image::codecs::gif::GifEncoder::new(&mut gif);
                for color in [0, 255] {
                    encoder
                        .encode_frame(image::Frame::new(image::RgbaImage::from_pixel(
                            20,
                            40,
                            image::Rgba([color, 0, 0, 255]),
                        )))
                        .unwrap();
                }
            }
            let (still, mime) = scaled(&gif, 10).unwrap();
            assert_eq!(mime, "image/jpeg");
            assert!(valid_still(&still, mime, 10));
            assert!(!valid_still(&still, mime, 9));
            assert!(!valid_still(&gif, "image/png", 40));
            let decoded = image::load_from_memory(&still).unwrap();
            assert_eq!((decoded.width(), decoded.height()), (5, 10));
        }

        #[cfg(feature = "work-product")]
        #[test]
        fn thumbnail_alpha_is_examined_only_at_display_size() {
            let mut pixels =
                image::RgbaImage::from_pixel(1600, 900, image::Rgba([10, 20, 30, 255]));
            pixels.put_pixel(0, 0, image::Rgba([10, 20, 30, 254]));
            let mut bytes = Vec::new();
            pixels
                .write_to(
                    &mut std::io::Cursor::new(&mut bytes),
                    image::ImageFormat::Png,
                )
                .unwrap();
            let (_, mime) = scaled(&bytes, 160).unwrap();
            assert_eq!(
                mime, "image/jpeg",
                "an opaque thumbnail needs no alpha copy or PNG encoding"
            );
        }
    }
}

#[allow(dead_code)]
fn kind_is_image(asset: &MediaAssetV1) -> bool {
    asset.kind == MediaKind::Image
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_desk_route_accepts_only_canonical_requests_from_main() {
        let profile = ProfileId::from(1);
        let desk = WorkEnvironmentId::from(2);
        let name = DeskPictureName::parse("0123456789abcdef0123456789abcdef").unwrap();
        let url = desk_picture_url(profile, desk, &name, u64::MAX).replacen(
            ORIGIN,
            "zephium-media://localhost",
            1,
        );
        let uri = url.parse().unwrap();
        let get = tauri::http::Method::GET;
        let main = super::super::MAIN_LABEL;
        assert_eq!(
            desk_picture_key(main, &get, &uri),
            Some((profile, desk, name))
        );
        assert!(desk_picture_key("panel", &get, &uri).is_none());
        assert!(desk_picture_key(main, &tauri::http::Method::POST, &uri).is_none());
        let (path, _) = url.split_once('?').unwrap();
        let invalid = [
            path.replace("localhost", "other"),
            path.replace("localhost", "localhost:80"),
            path.replace("localhost", "user@localhost"),
            path.replace("zephium-media:", "https:"),
            format!("{path}/"),
            path.replace("abcdef", "ABCDEF"),
            format!("{path}?v=00"),
            format!("{path}?v=184467440737095516160"),
            format!("{path}?v=1&x=1"),
        ];
        for url in invalid {
            assert!(desk_picture_key(main, &get, &url.parse().unwrap()).is_none());
        }
    }

    #[test]
    fn link_pictures_require_a_canonical_ticket_from_main() {
        let profile = ProfileId::from(1);
        let desk = WorkEnvironmentId::from(2);
        let url =
            link_picture_url(profile, desk, 12).replacen(ORIGIN, "zephium-media://localhost", 1);
        let uri = url.parse().unwrap();
        let get = tauri::http::Method::GET;
        let main = super::super::MAIN_LABEL;
        assert_eq!(
            link_picture_key(main, &get, &uri),
            Some((profile, desk, 12))
        );
        assert!(link_picture_key("panel", &get, &uri).is_none());
        assert!(link_picture_key(main, &tauri::http::Method::POST, &uri).is_none());
        for invalid in [
            format!("{url}?w=480"),
            format!("{url}/"),
            url.replace("/12", "/012"),
            url.replace("/12", "/0"),
            url.replace("localhost", "remote.example"),
        ] {
            assert!(link_picture_key(main, &get, &invalid.parse().unwrap()).is_none());
        }
    }

    #[test]
    fn link_picture_retry_raster_cannot_match_a_preview() {
        let marker = image::load_from_memory(LINK_PICTURE_RETRY).unwrap();
        assert_eq!(marker.width(), crate::raster::PICTURE_SIDE + 1);
        assert_eq!(marker.height(), 1);
        assert_eq!(LINK_PICTURE_RETRY.len(), 71);
    }

    #[test]
    fn compatibility_frames_require_canonical_origin_path_and_query() {
        use zephium_core::work::{WorkAttemptId, WorkStepId};
        let attempt = WorkAttemptId::from(0xabc);
        let step = WorkStepId::from(0xdef);
        let path = format!(
            "zephium-media://localhost/frame/{attempt}/{step}/{}",
            u32::MAX
        );
        let get = tauri::http::Method::GET;
        let main = super::super::MAIN_LABEL;
        for url in [path.clone(), format!("{path}?w={MAX_FRAME_WIDTH}")] {
            let uri = url.parse().unwrap();
            assert_eq!(
                frame_picture_key(main, &get, &uri),
                Some((attempt, step, u32::MAX))
            );
            assert!(frame_picture_key("panel", &get, &uri).is_none());
            assert!(frame_picture_key(main, &tauri::http::Method::POST, &uri).is_none());
        }
        let invalid = [
            path.replace("localhost", "other"),
            path.replace("localhost", "localhost:80"),
            path.replace(
                &attempt.to_string(),
                &attempt.to_string().to_ascii_lowercase(),
            ),
            format!("{path}0"),
            format!("{path}/"),
            format!("{path}?w=02560"),
            format!("{path}?w=2561"),
            format!("{path}?w=0"),
            format!("{path}?w=1&w=1"),
            format!("{path}?v=1"),
        ];
        for url in invalid {
            assert!(frame_picture_key(main, &get, &url.parse().unwrap()).is_none());
        }
        for status in [200, 403, 404, 503] {
            let response = picture_response(status, Vec::new(), "text/plain");
            assert_eq!(response.headers()["Cache-Control"], "private, no-store");
        }
    }

    #[test]
    fn early_media_refusals_use_no_store_before_picture_dispatch() {
        for status in [403, 404, 503] {
            let refused = respond(status, Vec::new(), "text/plain");
            assert_eq!(refused.status().as_u16(), status);
            assert_eq!(refused.headers()["Cache-Control"], "private, no-store");
        }
    }

    #[test]
    fn every_desktop_fetched_media_import_uses_a_store_issued_id() {
        let module = include_str!("media.rs");
        let fetched = module.rsplit_once("\nasync fn admit_remote(").unwrap().1;
        let fetched = fetched.split("\nfn fit_for_display(").next().unwrap();
        assert_eq!(fetched.matches("MediaOrigin::Fetched {").count(), 1);
        let issuance = fetched.find(".issue_fetched_request(profile)").unwrap();
        let import = fetched.find("shell.import_media(").unwrap();
        assert!(issuance < import);
        assert!(fetched[import..].contains("request_id,"));
        let forbidden = ["media", "-admit-"].concat();
        assert!(!module.contains(&forbidden));
    }

    #[test]
    fn import_read_stops_when_a_file_outgrows_its_admitted_size() {
        assert_eq!(read_import_bytes(&b"data"[..], 4).unwrap(), b"data");
        assert!(matches!(
            read_import_bytes(std::io::repeat(b'x'), 4),
            Err(ResourceError::Capacity)
        ));
        assert!(read_import_bytes(std::io::empty(), 4).unwrap().is_empty());
    }

    #[test]
    fn image_sniffing_recognizes_only_admitted_raster_formats() {
        assert_eq!(sniff_image(b"\x89PNG\r\n\x1a\nrest"), Some("image/png"));
        assert_eq!(sniff_image(&[0xFF, 0xD8, 0xFF, 0xE0]), Some("image/jpeg"));
        assert_eq!(sniff_image(b"GIF89a...."), Some("image/gif"));
        assert_eq!(
            sniff_image(b"RIFF\x00\x00\x00\x00WEBPVP8 "),
            Some("image/webp")
        );
        assert_eq!(
            sniff_image(b"<svg xmlns='http://www.w3.org/2000/svg'/>"),
            None
        );
        assert_eq!(sniff_image(b"%PDF-1.7"), None);
        assert_eq!(sniff_image(b""), None);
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

fn image_name(url: &tauri::Url) -> String {
    url.path_segments()
        .and_then(|mut segments| segments.rfind(|s| !s.is_empty()).map(str::to_owned))
        .filter(|name| name.len() <= 120)
        .unwrap_or_else(|| "image".into())
}

#[cfg(feature = "work-product")]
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

#[cfg(feature = "work-product")]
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

/// Admits one public image for a subject already on the canvas: fetch
/// without cookies, bound and decode in the store, mint the Media resource,
/// add it next to the subject, and relate subject → media.
/// Admits a folder the person dropped or chose so the canvas can hold it
/// and later runs can read inside it. The same policy governs the run.
#[tauri::command]
#[specta::specta]
pub(crate) async fn work_admit_folder(
    caller: WebviewWindow,
    app: AppHandle,
    expected_profile: String,
    path: String,
) -> Result<zephium_ipc::WorkFolderAdmitV1, ()> {
    use zephium_ipc::WorkFolderAdmitV1;
    if !super::authorize(&caller, super::CallerPolicy::Main, "work_admit_folder")
        || super::shutdown_started(&app)
        || profile_of(&expected_profile).is_none()
    {
        return Ok(WorkFolderAdmitV1::Refused {
            not_a_folder: false,
        });
    }
    Ok(admit_folder(path))
}

/// Opens the folder picker and admits the choice under the run's policy.
#[tauri::command]
#[specta::specta]
pub(crate) async fn work_pick_folder(
    caller: WebviewWindow,
    app: AppHandle,
    expected_profile: String,
) -> Result<Option<zephium_ipc::WorkFolderAdmitV1>, ()> {
    if !super::authorize(&caller, super::CallerPolicy::Main, "work_pick_folder")
        || super::shutdown_started(&app)
        || profile_of(&expected_profile).is_none()
    {
        return Ok(None);
    }
    let picker = app.clone();
    let picked = tokio::task::spawn_blocking(move || {
        picker
            .dialog()
            .file()
            .set_title("Add a folder to Work")
            .blocking_pick_folder()
    })
    .await
    .map_err(|_| ())?;
    let Some(picked) = picked else {
        return Ok(None);
    };
    let path = match picked {
        tauri_plugin_dialog::FilePath::Path(path) => path,
        tauri_plugin_dialog::FilePath::Url(url) => match url.to_file_path() {
            Ok(path) => path,
            Err(()) => return Ok(None),
        },
    };
    Ok(Some(admit_folder(path.to_string_lossy().into_owned())))
}

/// Reveals an admitted folder, or a file inside one, in the native file manager.
#[tauri::command]
#[specta::specta]
pub(crate) async fn work_reveal_path(
    caller: WebviewWindow,
    app: AppHandle,
    expected_profile: String,
    path: String,
) -> Result<bool, ()> {
    if !super::authorize(&caller, super::CallerPolicy::Main, "work_reveal_path")
        || super::shutdown_started(&app)
        || profile_of(&expected_profile).is_none()
    {
        return Ok(false);
    }
    #[cfg(not(all(
        feature = "work-product",
        any(target_os = "macos", target_os = "windows")
    )))]
    {
        let _ = path;
        Ok(false)
    }
    #[cfg(all(
        feature = "work-product",
        any(target_os = "macos", target_os = "windows")
    ))]
    {
        let target = std::path::PathBuf::from(&path);
        let folder = if target.is_dir() {
            target.clone()
        } else {
            match target.parent() {
                Some(parent) => parent.to_path_buf(),
                None => return Ok(false),
            }
        };
        let (grant, _) =
            zephium_app::work_files::WorkFileGrant::admit(&[folder.to_string_lossy().into_owned()]);
        if grant.is_empty() {
            return Ok(false);
        }
        #[cfg(target_os = "windows")]
        {
            tokio::task::spawn_blocking(move || windows_shell_path(&target, true))
                .await
                .map_err(|_| ())
        }
        #[cfg(target_os = "macos")]
        Ok(std::process::Command::new("/usr/bin/open")
            .arg("-R")
            .arg(&target)
            .spawn()
            .is_ok())
    }
}

fn admit_folder(path: String) -> zephium_ipc::WorkFolderAdmitV1 {
    use zephium_ipc::WorkFolderAdmitV1;
    let not_a_folder = std::path::Path::new(&path).is_file();
    #[cfg(not(feature = "work-product"))]
    {
        WorkFolderAdmitV1::Refused { not_a_folder }
    }
    #[cfg(feature = "work-product")]
    {
        let (grant, _) = zephium_app::work_files::WorkFileGrant::admit(&[path]);
        let Some(root) = grant.roots().first() else {
            return WorkFolderAdmitV1::Refused { not_a_folder };
        };
        let name = root
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        if name.is_empty() {
            return WorkFolderAdmitV1::Refused { not_a_folder };
        }
        WorkFolderAdmitV1::Admitted {
            path: root.to_string_lossy().into_owned(),
            name,
        }
    }
}

#[tauri::command]
#[specta::specta]
pub(crate) async fn media_admit_remote(
    caller: WebviewWindow,
    app: AppHandle,
    shell: State<'_, zephium_app::Handle>,
    expected_profile: String,
    environment: String,
    element: String,
    url: String,
) -> Result<zephium_ipc::MediaAdmitV1, ()> {
    use zephium_ipc::MediaAdmitV1;
    let refused = |error| Ok(MediaAdmitV1::Refused { error });
    if !super::authorize(&caller, super::CallerPolicy::Main, "media_admit_remote")
        || super::shutdown_started(&app)
    {
        return refused(ResourceError::Unavailable);
    }
    let Some(profile) = profile_of(&expected_profile) else {
        return refused(ResourceError::Invalid);
    };
    let started = std::time::Instant::now();
    let mut trace = MediaAdmitTrace::default();
    let result = admit_remote(&app, &shell, profile, environment, element, url, &mut trace).await;
    let outcome = match &result {
        Ok(MediaAdmitV1::Admitted { .. }) => "admitted",
        Ok(MediaAdmitV1::Refused { .. }) => "refused",
        Err(()) => "unknown",
    };
    let error = match &result {
        Ok(MediaAdmitV1::Refused { error }) => Some(*error),
        _ => None,
    };
    #[cfg(feature = "work-product")]
    use super::work_provider::record_diagnostic;
    #[cfg(not(feature = "work-product"))]
    use super::write_diagnostic as record_diagnostic;
    record_diagnostic(format_args!(
        "work: phase=media_admit outcome={outcome} error={error:?} fetch={:?} bytes={} elapsed_ms={}",
        trace.fetch,
        trace.bytes,
        started.elapsed().as_millis()
    ));
    result
}

#[tauri::command]
#[specta::specta]
pub(crate) async fn link_describe(
    caller: WebviewWindow,
    app: AppHandle,
    shell: State<'_, zephium_app::Handle>,
    expected_profile: String,
    environment: String,
    element: String,
) -> Result<bool, ()> {
    if !super::authorize(&caller, super::CallerPolicy::Main, "link_describe")
        || super::shutdown_started(&app)
    {
        return Ok(false);
    }
    let Some(profile) = profile_of(&expected_profile) else {
        return Ok(false);
    };
    #[cfg(not(feature = "work-product"))]
    {
        let _ = (shell, profile, environment, element);
        Ok(false)
    }
    #[cfg(feature = "work-product")]
    {
        use zephium_core::work::environment::{WorkEnvironmentEdit, WorkEnvironmentReference};
        use zephium_core::work::{WorkElementId, WorkEnvironmentId};
        let (Some(environment), Some(element)) = (
            WorkEnvironmentId::parse(&environment),
            WorkElementId::parse(&element),
        ) else {
            return Ok(false);
        };
        let Ok(snapshot) = environment_snapshot(&shell, profile, environment).await else {
            return Ok(false);
        };
        let Some(WorkEnvironmentReference::Link { url, title }) = snapshot
            .elements
            .iter()
            .find(|candidate| candidate.id == element)
            .map(|candidate| &candidate.reference)
        else {
            return Ok(false);
        };
        let host = tauri::Url::parse(url)
            .ok()
            .and_then(|parsed| parsed.host_str().map(str::to_owned))
            .unwrap_or_default();
        let bare = title.trim_start_matches("www.") == host.trim_start_matches("www.");
        let original = title;
        let title = if zephium_agentic::youtube_oembed::video_id(url).is_some() {
            if !bare {
                return Ok(false);
            }
            let Some(routes) = app.try_state::<zephium_agentic::public_asset::RouteSource>() else {
                return Ok(false);
            };
            let Ok(details) = zephium_agentic::youtube_oembed::fetch(&routes, url).await else {
                return Ok(false);
            };
            format!("{}\n{}", details.title, details.channel)
        } else {
            let Some(home) = app.try_state::<super::home::HomeHost>() else {
                return Ok(false);
            };
            let description = home.link_description(profile, environment, url).await;
            let Some(title) = description.title.filter(|title| bare && title != original) else {
                return Ok(description.has_picture
                    && environment_snapshot(&shell, profile, environment)
                        .await
                        .is_ok_and(|fresh| {
                            fresh.elements.iter().any(|e| {
                                e.id == element
                                    && matches!(&e.reference,
                            WorkEnvironmentReference::Link { url: current, .. } if current == url)
                            })
                        }));
            };
            title
        };
        // The first read may be stale by now; one fresh read settles it.
        for attempt in 0..2 {
            let revision = if attempt == 0 {
                snapshot.revision
            } else {
                match environment_snapshot(&shell, profile, environment).await {
                    Ok(fresh) if fresh.elements.iter().any(|e| e.id == element && matches!(&e.reference, WorkEnvironmentReference::Link { url: current, title } if current == url && title == original)) => fresh.revision,
                    Ok(_) => return Ok(false),
                    Err(_) => return Ok(false),
                }
            };
            match environment_edit(
                &shell,
                profile,
                environment,
                revision,
                WorkEnvironmentEdit::NameLink {
                    element,
                    title: title.clone(),
                },
            )
            .await
            {
                Ok(_) => return Ok(true),
                Err(ResourceError::Conflict) => continue,
                Err(_) => return Ok(false),
            }
        }
        Ok(false)
    }
}

/// Closed facts about one admission, never the URL.
#[derive(Default)]
struct MediaAdmitTrace {
    bytes: usize,
    #[cfg(feature = "work-product")]
    fetch: Option<zephium_agentic::public_asset::PublicAssetError>,
    #[cfg(not(feature = "work-product"))]
    fetch: Option<()>,
}

async fn admit_remote(
    app: &AppHandle,
    shell: &zephium_app::Handle,
    profile: ProfileId,
    environment: String,
    element: String,
    url: String,
    trace: &mut MediaAdmitTrace,
) -> Result<zephium_ipc::MediaAdmitV1, ()> {
    use zephium_ipc::MediaAdmitV1;
    let refused = |error| Ok(MediaAdmitV1::Refused { error });
    #[cfg(not(feature = "work-product"))]
    {
        let _ = (app, shell, profile, environment, element, url, trace);
        refused(ResourceError::Unavailable)
    }
    #[cfg(feature = "work-product")]
    {
        use zephium_core::work::{WorkElementId, WorkEnvironmentId};
        let (Some(environment), Some(element)) = (
            WorkEnvironmentId::parse(&environment),
            WorkElementId::parse(&element),
        ) else {
            return refused(ResourceError::Invalid);
        };
        let Ok(parsed) = tauri::Url::parse(&url) else {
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
        let Some(routes) = app.try_state::<zephium_agentic::public_asset::RouteSource>() else {
            return refused(ResourceError::Unavailable);
        };
        let resource = {
            let bytes =
                match zephium_agentic::public_asset::fetch_public_image(&routes, parsed.as_str())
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
            let request_id = tokio::task::spawn_blocking(move || {
                super::APP_STORE.get()?.issue_fetched_request(profile)
            })
            .await
            .map_err(|_| ())?;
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
                    .map_err(|_| ())?;
            let record = match reply.map(|reply| reply.response) {
                Ok(ResourceResponse::Applied { record, .. }) => record,
                Ok(ResourceResponse::Error { error }) => return refused(error),
                _ => return refused(ResourceError::OutcomeUnknown),
            };
            super::emit_media_changed(app, &profile.to_string(), &record.id, &record.revision);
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
#[cfg(feature = "work-product")]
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

#[cfg(feature = "work-product")]
struct ShellCanvas<'a> {
    shell: &'a zephium_app::Handle,
    profile: ProfileId,
    environment: zephium_core::work::WorkEnvironmentId,
}

#[cfg(feature = "work-product")]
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
#[cfg(feature = "work-product")]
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
#[cfg(feature = "work-product")]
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

#[cfg(feature = "work-product")]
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

#[cfg(all(test, feature = "work-product"))]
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
mod date_tests {
    #[cfg(feature = "work-product")]
    #[test]
    fn remote_thumbnails_accept_subjects_links_and_placed_objects_only() {
        use zephium_core::work::environment::WorkEnvironmentReference;
        assert!(super::remote_image_target(
            &WorkEnvironmentReference::Link {
                url: "https://example.com/video".into(),
                title: "example.com".into(),
            }
        ));
        assert!(super::remote_image_target(
            &WorkEnvironmentReference::Subject {
                objective: 1.into(),
                execution: 2.into(),
                artifact: 3.into(),
                index: 0,
            }
        ));
        assert!(super::remote_image_target(
            &WorkEnvironmentReference::Artifact {
                objective: 1.into(),
                execution: 2.into(),
                artifact: 3.into(),
            }
        ));
        assert!(!super::remote_image_target(
            &WorkEnvironmentReference::Resource { resource: 4.into() }
        ));
    }
    #[test]
    fn civil_date_is_iso_shaped() {
        let today = super::civil_date_today();
        assert_eq!(today.len(), 10);
        assert!(today.starts_with("20"));
        assert_eq!(&today[4..5], "-");
        assert_eq!(&today[7..8], "-");
    }
}

#[cfg(all(test, feature = "work-product"))]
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
