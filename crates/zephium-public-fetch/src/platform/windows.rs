use std::sync::atomic::{AtomicU64, Ordering};

use windows_sys::core::PWSTR;
use windows_sys::Win32::Foundation::{GetLastError, GlobalFree};
use windows_sys::Win32::Networking::WinHttp::{
    WinHttpCloseHandle, WinHttpDetectAutoProxyConfigUrl, WinHttpGetIEProxyConfigForCurrentUser,
    WinHttpGetProxyForUrl, WinHttpOpen, WinHttpSetTimeouts, ERROR_WINHTTP_AUTODETECTION_FAILED,
    ERROR_WINHTTP_AUTO_PROXY_SERVICE_ERROR, ERROR_WINHTTP_BAD_AUTO_PROXY_SCRIPT,
    ERROR_WINHTTP_CANNOT_CONNECT, ERROR_WINHTTP_CONNECTION_ERROR, ERROR_WINHTTP_LOGIN_FAILURE,
    ERROR_WINHTTP_NAME_NOT_RESOLVED, ERROR_WINHTTP_SECURE_FAILURE, ERROR_WINHTTP_TIMEOUT,
    ERROR_WINHTTP_UNABLE_TO_DOWNLOAD_SCRIPT, ERROR_WINHTTP_UNRECOGNIZED_SCHEME,
    WINHTTP_ACCESS_TYPE_NO_PROXY, WINHTTP_AUTOPROXY_AUTO_DETECT, WINHTTP_AUTOPROXY_CONFIG_URL,
    WINHTTP_AUTOPROXY_OPTIONS, WINHTTP_AUTOPROXY_RUN_OUTPROCESS_ONLY,
    WINHTTP_AUTO_DETECT_TYPE_DHCP, WINHTTP_AUTO_DETECT_TYPE_DNS_A,
    WINHTTP_CURRENT_USER_IE_PROXY_CONFIG, WINHTTP_PROXY_INFO,
};

use super::{revision_of, windows_answer, windows_manual, windows_route, Discovery, Script};
use crate::route::Route;

/// A proxy script that takes longer than this at any step is given up.
const SCRIPT_TIMEOUT_MS: i32 = 10_000;

pub(crate) fn system_route() -> Route {
    let Some(settings) = settings() else {
        return Route::Unsupported;
    };
    let discovery = Discovery::proved(
        Some(settings.auto_detect),
        settings.auto_detect.then(discovered).flatten(),
    );
    let route = windows_route(
        settings.auto_config.as_deref(),
        settings.proxy.as_deref(),
        discovery,
        revision_of(&settings),
    );
    // On a thread of its own: a script can take longer than this read may.
    static NOTED: AtomicU64 = AtomicU64::new(0);
    if let Route::System(revision) = route
        && (NOTED.swap(revision, Ordering::AcqRel) != revision || crate::sign_in::none_seen())
    {
        std::thread::spawn(move || note_proxies(&settings));
    }
    route
}

/// A page's proxy asks for a sign-in by its address alone, so the addresses
/// are learnt before any page asks: the listed ones, and what a script gives
/// for an ordinary address. Nothing is sent there.
fn note_proxies(settings: &Settings) {
    for entry in settings.proxy.iter().flat_map(|server| server.split(';')) {
        let address = entry.split_once('=').map_or(entry, |(_, address)| address);
        crate::sign_in::seen(&crate::route::http_proxy(address.trim()));
    }
    if (settings.auto_detect || settings.auto_config.is_some())
        && let Ok(ordinary) = url::Url::parse("http://www.example.com/")
    {
        crate::sign_in::seen(&resolve(&ordinary));
    }
}

/// In WinINET's order: discovery, then the script's address, then the manual
/// proxy and its exceptions.
pub(crate) fn resolve(url: &url::Url) -> Route {
    let Some(settings) = settings() else {
        return Route::Unsupported;
    };
    let discovery = || script(url, None);
    let address = settings
        .auto_config
        .as_deref()
        .filter(|address| !address.trim().is_empty());
    let configured = address.map(|address| move || script(url, Some(address)));
    windows_answer(
        settings
            .auto_detect
            .then_some(&discovery as &dyn Fn() -> Script),
        configured.as_ref().map(|ask| ask as &dyn Fn() -> Script),
        || match settings.proxy.as_deref() {
            Some(server) => windows_manual(server, settings.bypass.as_deref().unwrap_or(""), url),
            None => Route::Direct,
        },
    )
}

/// The script, or the system service that runs it, was not there to ask.
fn not_had(error: u32) -> bool {
    matches!(
        error,
        ERROR_WINHTTP_AUTODETECTION_FAILED
            | ERROR_WINHTTP_AUTO_PROXY_SERVICE_ERROR
            | ERROR_WINHTTP_UNABLE_TO_DOWNLOAD_SCRIPT
            | ERROR_WINHTTP_BAD_AUTO_PROXY_SCRIPT
            | ERROR_WINHTTP_UNRECOGNIZED_SCHEME
            | ERROR_WINHTTP_LOGIN_FAILURE
            | ERROR_WINHTTP_NAME_NOT_RESOLVED
            | ERROR_WINHTTP_CANNOT_CONNECT
            | ERROR_WINHTTP_CONNECTION_ERROR
            | ERROR_WINHTTP_SECURE_FAILURE
            | ERROR_WINHTTP_TIMEOUT
    )
}

/// Asks WinHTTP to fetch and run a proxy script: the one at `address`, or the
/// one the network names. The script is the network's, not ours, so only the
/// system's own service runs it, never this process. It never signs in to
/// fetch it.
fn script(url: &url::Url, address: Option<&str>) -> Script {
    let wide = |text: &str| text.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let target = wide(url.as_str());
    let address = address.map(wide);
    // SAFETY: null agent and names are allowed; the handle is closed below.
    let session = unsafe {
        WinHttpOpen(
            std::ptr::null(),
            WINHTTP_ACCESS_TYPE_NO_PROXY,
            std::ptr::null(),
            std::ptr::null(),
            0,
        )
    };
    if session.is_null() {
        return Script::Failed;
    }
    // SAFETY: `session` is open.
    unsafe {
        WinHttpSetTimeouts(
            session,
            SCRIPT_TIMEOUT_MS,
            SCRIPT_TIMEOUT_MS,
            SCRIPT_TIMEOUT_MS,
            SCRIPT_TIMEOUT_MS,
        )
    };
    let mut options = WINHTTP_AUTOPROXY_OPTIONS {
        dwFlags: WINHTTP_AUTOPROXY_RUN_OUTPROCESS_ONLY
            | match address {
                Some(_) => WINHTTP_AUTOPROXY_CONFIG_URL,
                None => WINHTTP_AUTOPROXY_AUTO_DETECT,
            },
        dwAutoDetectFlags: match address {
            Some(_) => 0,
            None => WINHTTP_AUTO_DETECT_TYPE_DHCP | WINHTTP_AUTO_DETECT_TYPE_DNS_A,
        },
        lpszAutoConfigUrl: address.as_ref().map_or(std::ptr::null(), Vec::as_ptr),
        fAutoLogonIfChallenged: 0,
        ..Default::default()
    };
    let mut info = WINHTTP_PROXY_INFO::default();
    // SAFETY: `target` and `address` are NUL-terminated and outlive the call;
    // `info` is writable.
    let answered =
        unsafe { WinHttpGetProxyForUrl(session, target.as_ptr(), &mut options, &mut info) } != 0;
    // SAFETY: read right after the call that may have failed.
    let error = unsafe { GetLastError() };
    // SAFETY: opened above and not used again.
    unsafe { WinHttpCloseHandle(session) };
    if !answered {
        return if not_had(error) {
            Script::NotHad
        } else {
            Script::Failed
        };
    }
    // SAFETY: on success each string is null or a NUL-terminated buffer the
    // caller owns.
    let proxies = unsafe { text(info.lpszProxy) };
    // SAFETY: as above; not used again.
    unsafe { free(info.lpszProxy) };
    // SAFETY: as above.
    unsafe { free(info.lpszProxyBypass) };
    if info.dwAccessType == WINHTTP_ACCESS_TYPE_NO_PROXY {
        return Script::Answered(Route::Direct);
    }
    // The script's list, first choice first.
    let first = proxies.flatten().and_then(|list| {
        list.split([';', ' '])
            .find(|entry| !entry.is_empty())
            .map(str::to_owned)
    });
    Script::Answered(first.map_or(Route::Unsupported, |entry| windows_manual(&entry, "", url)))
}

/// The current user's settings for the active connection, as WinINET and
/// WebView2 read them. A manual proxy or PAC address is only present while
/// it is turned on.
#[derive(Hash)]
struct Settings {
    auto_detect: bool,
    auto_config: Option<String>,
    proxy: Option<String>,
    bypass: Option<String>,
}

/// `None` when the settings cannot be read or a string in them is not UTF-16.
fn settings() -> Option<Settings> {
    let mut config = WINHTTP_CURRENT_USER_IE_PROXY_CONFIG::default();
    // SAFETY: `config` is a writable struct for the call to fill.
    if unsafe { WinHttpGetIEProxyConfigForCurrentUser(&mut config) } == 0 {
        return None;
    }
    // SAFETY: on success each string is null or a NUL-terminated buffer the
    // caller owns, and none has been freed yet.
    let auto_config = unsafe { text(config.lpszAutoConfigUrl) };
    // SAFETY: as above.
    let proxy = unsafe { text(config.lpszProxy) };
    // SAFETY: as above.
    let bypass = unsafe { text(config.lpszProxyBypass) };
    // SAFETY: the call above handed this string to the caller; it was read
    // above if at all and is not used again.
    unsafe { free(config.lpszAutoConfigUrl) };
    // SAFETY: as above.
    unsafe { free(config.lpszProxy) };
    // SAFETY: as above.
    unsafe { free(config.lpszProxyBypass) };
    Some(Settings {
        auto_detect: config.fAutoDetect != 0,
        auto_config: auto_config?,
        proxy: proxy?,
        bypass: bypass?,
    })
}

/// Whether DHCP or DNS names a PAC address right now; `None` when detection
/// failed for any other reason. Blocks for as long as detection takes.
fn discovered() -> Option<bool> {
    let mut address: PWSTR = std::ptr::null_mut();
    // SAFETY: `address` is a writable out-pointer for the call to fill.
    let found = unsafe {
        WinHttpDetectAutoProxyConfigUrl(
            WINHTTP_AUTO_DETECT_TYPE_DHCP | WINHTTP_AUTO_DETECT_TYPE_DNS_A,
            &mut address,
        )
    } != 0;
    if found {
        // SAFETY: on success the call handed `address` to the caller; it is
        // never read and not used again.
        unsafe { free(address) };
        return Some(true);
    }
    let error = std::io::Error::last_os_error().raw_os_error();
    (error == i32::try_from(ERROR_WINHTTP_AUTODETECTION_FAILED).ok()).then_some(false)
}

/// A copy of `text`: `Some(None)` when it is null, `None` when it is not
/// UTF-16.
///
/// # Safety
/// `text` is null or a NUL-terminated buffer that stays valid for the call.
unsafe fn text(text: PWSTR) -> Option<Option<String>> {
    if text.is_null() {
        return Some(None);
    }
    let mut length = 0;
    // SAFETY: the buffer is NUL-terminated, so each unit up to the NUL is in it.
    while unsafe { *text.add(length) } != 0 {
        length += 1;
    }
    // SAFETY: the `length` units before the NUL were just read in place.
    let units = unsafe { std::slice::from_raw_parts(text, length) };
    String::from_utf16(units).ok().map(Some)
}

/// Frees a string WinHTTP handed to the caller.
///
/// # Safety
/// `text` is null or such a string, not yet freed and not used again.
unsafe fn free(text: PWSTR) {
    if !text.is_null() {
        // SAFETY: the caller's guarantee.
        unsafe { GlobalFree(text.cast()) };
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn reading_this_hosts_settings_in_one_call_returns() {
        let _ = super::settings();
    }
}
