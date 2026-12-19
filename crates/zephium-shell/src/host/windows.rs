use std::time::{SystemTime, UNIX_EPOCH};
use zephium_core::{runtime_security::RuntimeSecurityAdvisories, webview2};

pub fn enforce_runtime_security_floor() -> Result<RuntimeSecurityAdvisories, String> {
    if webview2::first_present_environment_override(|key| std::env::var_os(key).is_some()).is_some()
    {
        return Err("WebView2 runtime override refused".into());
    }
    let version = wry::webview_version().map_err(|_| "WebView2 unavailable")?;
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |t| t.as_secs());
    webview2::assess_runtime(&version, now)
        .map(|(_, status)| status)
        .map_err(|_| "WebView2 runtime not supported".into())
}

pub fn hide_on_close(window: &gpui::Window) -> anyhow::Result<impl Fn() + use<>> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let RawWindowHandle::Win32(handle) = HasWindowHandle::window_handle(window)?.as_raw() else {
        anyhow::bail!("missing window")
    };
    #[link(name = "user32")]
    unsafe extern "system" {
        fn ShowWindowAsync(hwnd: isize, command: i32) -> i32;
    }
    Ok(move || {
        // SAFETY: the close handler belongs to this live HWND. Posting
        // SW_HIDE avoids re-entering GPUI during the close callback.
        unsafe {
            ShowWindowAsync(handle.hwnd.get(), 0);
        }
    })
}

pub fn runtime_required() {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn MessageBoxW(hwnd: isize, text: *const u16, title: *const u16, flags: u32) -> i32;
    }
    let text: Vec<_> = "Install or update the WebView2 Runtime, then open Zephium again.\0"
        .encode_utf16()
        .collect();
    let title: Vec<_> = "Zephium\0".encode_utf16().collect();
    // SAFETY: the two NUL-terminated strings stay live for the modal call.
    unsafe {
        MessageBoxW(0, text.as_ptr(), title.as_ptr(), 0x10);
    }
}
