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

pub fn hwnd(window: &gpui::Window) -> anyhow::Result<isize> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let RawWindowHandle::Win32(handle) = HasWindowHandle::window_handle(window)?.as_raw() else {
        anyhow::bail!("missing window")
    };
    Ok(handle.hwnd.get())
}

pub fn hide_on_quit(window: gpui::AnyWindowHandle, cx: &mut gpui::AsyncApp) {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn ShowWindow(hwnd: isize, command: i32) -> i32;
    }
    if let Ok(Ok(handle)) = window.update(cx, |_, window, _| hwnd(window)) {
        // SAFETY: still on the owning thread, with no await since resolving
        // the live window. Release GPUI's borrow first: hiding synchronously
        // can deliver activation and focus messages before it returns.
        unsafe {
            ShowWindow(handle, 0); // SW_HIDE
        }
    }
}

pub fn hide_on_close(window: &gpui::Window) -> anyhow::Result<impl Fn() + use<>> {
    let handle = hwnd(window)?;
    #[link(name = "user32")]
    unsafe extern "system" {
        fn ShowWindowAsync(hwnd: isize, command: i32) -> i32;
    }
    Ok(move || {
        // SAFETY: the close handler belongs to this live HWND. Posting
        // SW_HIDE avoids re-entering GPUI during the close callback.
        unsafe {
            ShowWindowAsync(handle, 0);
        }
    })
}

/// The UI may be stuck inside a library holding a lock needed on detach.
/// Do not run process detach handlers or wait for crash reporting.
pub fn stop_after_private_timeout() -> ! {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentProcess() -> isize;
        fn TerminateProcess(process: isize, code: u32) -> i32;
    }
    // SAFETY: this pseudo-handle always denotes the calling desktop process.
    unsafe {
        TerminateProcess(GetCurrentProcess(), 1);
    }
    std::process::abort()
}

pub fn runtime_required() {
    startup_error("Install or update the WebView2 Runtime, then open Zephium again.");
}

pub fn startup_error(message: &str) {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn MessageBoxW(hwnd: isize, text: *const u16, title: *const u16, flags: u32) -> i32;
    }
    let text: Vec<_> = message.encode_utf16().chain([0]).collect();
    let title: Vec<_> = "Zephium\0".encode_utf16().collect();
    // SAFETY: the two NUL-terminated strings stay live for the modal call.
    unsafe {
        MessageBoxW(0, text.as_ptr(), title.as_ptr(), 0x10);
    }
}

pub fn rescue_question(message: &str, discard: bool) -> bool {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn MessageBoxW(hwnd: isize, text: *const u16, title: *const u16, flags: u32) -> i32;
    }
    let question = if discard {
        "Keep trying? Choose No to discard the text."
    } else {
        "Copy the text to the clipboard?"
    };
    let text: Vec<_> = format!("{message}\n\n{question}\0")
        .encode_utf16()
        .collect();
    let title: Vec<_> = "Zephium couldn’t save your note\0".encode_utf16().collect();
    // SAFETY: both strings live through the modal call. MB_YESNO |
    // MB_ICONWARNING | MB_SETFOREGROUND. Only an explicit No discards.
    unsafe { MessageBoxW(0, text.as_ptr(), title.as_ptr(), 0x10034) != 7 }
}
