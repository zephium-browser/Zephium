//! The optional fallback REST API: the Space's key sealed with the OS
//! (DPAPI with its own entropy on Windows, a Keychain item on macOS), the
//! automatic answer to a failed TikTok or Instagram download, and the
//! Quality Picker's "Try via fallback API". The key is unsealed only for
//! one request, never logged, never returned to the frame; the service's
//! answer carries addresses, which are checked before anything is saved.

use serde::{Deserialize, Serialize};
use tauri::WebviewWindow;
use zephium_core::ids::ProfileId;
use zephium_credentials::dpapi::Zeroizing;
use zephium_prism::{FallbackRequest, FileStart, PrismJobView, PrismSettings};

use super::{
    allowed, destination_of, emit_notice, manager, note, post_base, settings_for, space_of,
    PrismNotice, PrismNoticeKind,
};

/// DPAPI entropy for the fallback key, apart from every other secret.
#[cfg(windows)]
const PURPOSE: &[u8] = b"prism-fallback-api";
#[cfg(windows)]
const DPAPI_PREFIX: &str = "dpapi:";
#[cfg(target_os = "macos")]
const KEYCHAIN_MARKER: &str = "keychain";

#[cfg(target_os = "macos")]
fn keychain_service(profile: ProfileId) -> String {
    format!("app.zephium.prism-fallback-api.{profile}")
}

/// Seals `key` for the Space; `None` when the OS cannot.
pub(super) fn seal(profile: ProfileId, key: &str) -> Option<String> {
    let key = zephium_prism::clean_fallback_key(key)?;
    #[cfg(windows)]
    {
        use base64::Engine as _;
        let _ = profile;
        let sealed =
            zephium_credentials::dpapi::protect_current_user(key.as_bytes(), PURPOSE).ok()?;
        Some(format!(
            "{DPAPI_PREFIX}{}",
            base64::engine::general_purpose::STANDARD.encode(sealed.as_bytes())
        ))
    }
    #[cfg(target_os = "macos")]
    {
        let _turn = zephium_credentials::turn().ok()?;
        zephium_credentials::write(&keychain_service(profile), key.as_bytes()).ok()?;
        Some(KEYCHAIN_MARKER.into())
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = (profile, key);
        None
    }
}

/// The Space's key, for one request.
fn unseal(profile: ProfileId, sealed: &str) -> Option<Zeroizing<Vec<u8>>> {
    #[cfg(windows)]
    {
        use base64::Engine as _;
        let _ = profile;
        let raw = base64::engine::general_purpose::STANDARD
            .decode(sealed.strip_prefix(DPAPI_PREFIX)?)
            .ok()?;
        let sealed = zephium_credentials::dpapi::EncryptedSecret::from_bytes(raw).ok()?;
        zephium_credentials::dpapi::unprotect_current_user(&sealed, PURPOSE).ok()
    }
    #[cfg(target_os = "macos")]
    {
        if sealed != KEYCHAIN_MARKER {
            return None;
        }
        let _turn = zephium_credentials::turn().ok()?;
        zephium_credentials::read(&keychain_service(profile)).ok()
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = (profile, sealed);
        None
    }
}

/// Forgets a sealed key the Space no longer keeps.
pub(super) fn forget(profile: ProfileId, sealed: Option<&str>) {
    #[cfg(target_os = "macos")]
    if sealed == Some(KEYCHAIN_MARKER) {
        if let Ok(_turn) = zephium_credentials::turn() {
            let _ = zephium_credentials::delete(&keychain_service(profile));
        }
    }
    let _ = (profile, sealed);
}

/// The sealed key a save keeps: a new one typed, the stored one when the
/// frame asks to keep it, else none.
pub(super) fn sealed_for_save(
    profile: ProfileId,
    previous: Option<String>,
    typed: Option<&str>,
    keep_existing: bool,
) -> Option<String> {
    match typed.map(str::trim).filter(|k| !k.is_empty()) {
        Some(key) => {
            let sealed = seal(profile, key);
            if sealed.is_none() {
                note("fallback key refused: sealing");
            }
            sealed.or(if keep_existing { previous } else { None })
        }
        None if keep_existing => previous,
        None => {
            forget(profile, previous.as_deref());
            None
        }
    }
}

/// Whether the Space lets the fallback answer, with its key.
fn ready(settings: &PrismSettings, profile: ProfileId) -> Option<Zeroizing<Vec<u8>>> {
    if !settings.fallback_api_enabled {
        return None;
    }
    unseal(profile, settings.fallback_api_key_sealed.as_deref()?)
}

/// Asks the service and queues every file it names: `<title>_01.mp4` …
async fn fetch_and_save(
    profile: ProfileId,
    page: &zephium_prism::Url,
    title: Option<&str>,
) -> Result<PrismJobView, zephium_prism::FallbackError> {
    use zephium_prism::FallbackError as E;
    let site = zephium_prism::fallback_site(page).ok_or(E::Unsupported)?;
    let manager = manager().ok_or(E::Unreachable)?;
    let settings = settings_for(profile);
    let key = ready(&settings, profile).ok_or(E::Unauthorized)?;
    let key = std::str::from_utf8(&key).map_err(|_| E::Unauthorized)?;
    let media = manager
        .fetch_fallback(profile, page, &settings.fallback_api_base_url, key)
        .await?;
    let base = post_base(title.or(media.title.as_deref()), page.as_str());
    let dir = destination_of(profile).await.ok_or(E::Unreachable)?;
    let mut first = None;
    let mut saved = 0usize;
    for (index, item) in media.items.into_iter().enumerate() {
        let start = FileStart {
            url: item.url,
            dir: dir.clone(),
            file_name: Some(zephium_prism::slide_file_name(&base, index, &item.ext)),
            cookies: None,
            referer: None,
            user_agent: None,
        };
        match manager.start_fallback_file(
            profile,
            start,
            site,
            Some(base.clone()),
            media.thumbnail.clone(),
        ) {
            Ok(job) => {
                saved += 1;
                first.get_or_insert(job);
            }
            Err(_) => note("fallback item refused: queue"),
        }
    }
    let job = first.ok_or(E::Empty)?;
    emit_notice(PrismNotice {
        kind: PrismNoticeKind::FallbackStarted,
        site: Some(site),
        title: Some(if saved > 1 {
            format!("{base} ({saved})")
        } else {
            base
        }),
        job_id: Some(job.id.clone()),
    });
    Ok(job)
}

/// A failed TikTok or Instagram download: the fallback, if the Space turned
/// it on and holds a key; the failed row goes once the post is queued.
pub(super) async fn on_failure(request: FallbackRequest) {
    let settings = settings_for(request.profile);
    if !settings.fallback_api_enabled || !settings.has_fallback_api_key {
        // Say what would save it: the fallback API, or the page's button.
        emit_notice(PrismNotice {
            kind: PrismNoticeKind::FallbackOff,
            site: zephium_prism::fallback_site(&request.url),
            title: request.title,
            job_id: Some(request.job_id),
        });
        return;
    }
    match fetch_and_save(request.profile, &request.url, request.title.as_deref()).await {
        Ok(_) => {
            if let Some(manager) = manager() {
                let _ = manager.remove(request.profile, &request.job_id);
            }
        }
        Err(error) => {
            note(fallback_note(error));
            emit_notice(PrismNotice {
                kind: PrismNoticeKind::FallbackFailed,
                site: zephium_prism::fallback_site(&request.url),
                title: request.title,
                job_id: Some(request.job_id),
            });
        }
    }
}

fn fallback_note(error: zephium_prism::FallbackError) -> &'static str {
    use zephium_prism::FallbackError as E;
    match error {
        E::Unsupported => "fallback: unsupported site",
        E::InvalidBase => "fallback: invalid base",
        E::Unauthorized => "fallback: no key or refused",
        E::Unreachable => "fallback: unreachable",
        E::Timeout => "fallback: timeout",
        E::Empty => "fallback: nothing to save",
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, specta::Type)]
pub(crate) struct PrismFallbackInput {
    pub space_id: Option<String>,
    pub url: String,
    pub title: Option<String>,
}

/// Why the fallback found nothing, for the picker. No service text.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub(crate) enum PrismFallbackRefusal {
    Off,
    Unsupported,
    Unauthorized,
    Unreachable,
    Timeout,
    Empty,
}

#[derive(Clone, Debug, Serialize, Deserialize, specta::Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(crate) enum PrismFallbackResult {
    Started { job: Box<PrismJobView> },
    Refused { reason: PrismFallbackRefusal },
}

/// "Try via fallback API" from the Quality Picker.
#[tauri::command]
#[specta::specta]
pub(crate) async fn prism_fallback_download(
    caller: WebviewWindow,
    input: PrismFallbackInput,
) -> PrismFallbackResult {
    use zephium_prism::FallbackError as E;
    let refused = |reason| PrismFallbackResult::Refused { reason };
    if !allowed(&caller, "prism_fallback_download") {
        return refused(PrismFallbackRefusal::Off);
    }
    let Some(info) = space_of(&caller, input.space_id).await else {
        return refused(PrismFallbackRefusal::Off);
    };
    let Ok(page) = zephium_prism::validate_url(&input.url) else {
        return refused(PrismFallbackRefusal::Unsupported);
    };
    let settings = settings_for(info.storage_profile);
    if !settings.fallback_api_enabled || !settings.has_fallback_api_key {
        return refused(PrismFallbackRefusal::Off);
    }
    let title = input.title.map(|t| {
        t.chars()
            .filter(|c| !c.is_control())
            .take(300)
            .collect::<String>()
    });
    match fetch_and_save(info.storage_profile, &page, title.as_deref()).await {
        Ok(job) => PrismFallbackResult::Started { job: Box::new(job) },
        Err(error) => {
            note(fallback_note(error));
            refused(match error {
                E::Unsupported => PrismFallbackRefusal::Unsupported,
                E::InvalidBase | E::Unreachable => PrismFallbackRefusal::Unreachable,
                E::Unauthorized => PrismFallbackRefusal::Unauthorized,
                E::Timeout => PrismFallbackRefusal::Timeout,
                E::Empty => PrismFallbackRefusal::Empty,
            })
        }
    }
}

/// Whether the picker may offer the fallback for a refused probe of `url`.
pub(super) fn offered(
    settings: &PrismSettings,
    url: &zephium_prism::Url,
    detail: Option<&str>,
) -> bool {
    settings.fallback_api_enabled
        && settings.has_fallback_api_key
        && zephium_prism::fallback_site(url).is_some()
        && detail.is_none_or(zephium_prism::fallback_triggers)
}

/// Lets a failed TikTok or Instagram download ask the fallback.
pub(super) fn install(manager: &zephium_prism::PrismManager) {
    manager.set_fallback_hook(std::sync::Arc::new(|request| {
        tauri::async_runtime::spawn(on_failure(request));
    }));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn the_key_round_trips_through_dpapi_with_its_own_entropy() {
        let profile = ProfileId::generate();
        let sealed = seal(profile, "  test-key-123 ").expect("sealed");
        assert!(sealed.starts_with(DPAPI_PREFIX));
        assert!(!sealed.contains("test-key-123"));
        let key = unseal(profile, &sealed).expect("unsealed");
        assert_eq!(&key[..], b"test-key-123");
        // Another purpose's entropy cannot open it.
        use base64::Engine as _;
        let raw = base64::engine::general_purpose::STANDARD
            .decode(sealed.strip_prefix(DPAPI_PREFIX).unwrap())
            .unwrap();
        let other = zephium_credentials::dpapi::EncryptedSecret::from_bytes(raw).unwrap();
        assert!(zephium_credentials::dpapi::unprotect_current_user(&other, b"proxy-auth").is_err());
        assert!(unseal(profile, "dpapi:not-base64!").is_none());
        assert!(unseal(profile, "plain").is_none());
    }

    #[test]
    fn a_save_keeps_replaces_or_forgets_the_key_as_asked() {
        let profile = ProfileId::generate();
        let old = Some("dpapi:b2xk".to_string());
        assert_eq!(sealed_for_save(profile, old.clone(), None, true), old);
        assert_eq!(sealed_for_save(profile, old.clone(), Some("  "), true), old);
        assert_eq!(sealed_for_save(profile, old.clone(), None, false), None);
        // A key no OS could take (a newline) is refused; the old one stays.
        assert_eq!(
            sealed_for_save(profile, old.clone(), Some("a\nb"), true),
            old
        );
        #[cfg(windows)]
        {
            let new = sealed_for_save(profile, old.clone(), Some("fresh"), true).unwrap();
            assert_ne!(Some(new.clone()), old);
            assert_eq!(&unseal(profile, &new).unwrap()[..], b"fresh");
        }
    }

    #[test]
    fn the_picker_offers_the_fallback_only_when_the_space_allows_it() {
        let tiktok = zephium_prism::Url::parse("https://www.tiktok.com/@a/video/1").unwrap();
        let refused = Some("ERROR: HTTP Error 403: Forbidden");
        // Off by default, and with no key.
        assert!(!offered(&PrismSettings::default(), &tiktok, refused));
        let keyless = PrismSettings {
            fallback_api_enabled: true,
            ..PrismSettings::default()
        }
        .clamped();
        assert!(!offered(&keyless, &tiktok, refused));
        let on = PrismSettings {
            fallback_api_enabled: true,
            fallback_api_key_sealed: Some("dpapi:a2V5".into()),
            ..PrismSettings::default()
        }
        .clamped();
        assert!(offered(&on, &tiktok, refused));
        // yt-dlp reads no TikTok photo post: the fallback is offered for it.
        let photo = zephium_prism::Url::parse(
            "https://www.tiktok.com/@maartenfaez/photo/7692396581202513160",
        )
        .unwrap();
        assert!(offered(&on, &photo, Some("ERROR: Unsupported URL")));
        assert!(offered(
            &on,
            &photo,
            Some(zephium_prism::TIKTOK_PHOTO_DETAIL)
        ));
        assert!(!offered(
            &on,
            &tiktok,
            Some("ERROR: HTTP Error 404: Not Found")
        ));
        let yt = zephium_prism::Url::parse("https://www.youtube.com/watch?v=x").unwrap();
        assert!(!offered(&on, &yt, refused));
    }

    #[test]
    fn notes_never_carry_the_services_words() {
        use zephium_prism::FallbackError as E;
        for e in [
            E::Unsupported,
            E::InvalidBase,
            E::Unauthorized,
            E::Unreachable,
            E::Timeout,
            E::Empty,
        ] {
            assert!(fallback_note(e).starts_with("fallback: "));
        }
    }
}
