use std::time::{SystemTime, UNIX_EPOCH};
use zephium_core::{behind::Behind, runtime_security::RuntimeSecurityAdvisories, webview2};

/// Whether Zephium runs on this system, and what the system lacks. Where it
/// doesn't, the words are for the person.
pub fn enforce_runtime_security_floor(
) -> Result<(RuntimeSecurityAdvisories, Option<Behind>), String> {
    if let Some(name) =
        webview2::first_present_environment_override(|key| std::env::var_os(key).is_some())
    {
        return Err(format!(
            "Something on this PC gives Zephium another WebView2 than the one of Windows.\n\nRemove the environment variable {name}, then open Zephium again."
        ));
    }
    let version = wry::webview_version().map_err(|_| {
        "It shows pages with Microsoft’s WebView2 Runtime, and couldn’t find it on this PC.\n\nInstall it from developer.microsoft.com/microsoft-edge/webview2/consumer, then open Zephium again."
    })?;
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |t| t.as_secs());
    webview2::assess_runtime(&version, now)
        .map(|(version, status)| (status, webview2::behind(version, status)))
        .map_err(|error| {
            eprintln!("This system was refused: {error}");
            "It can’t use the WebView2 of this PC.\n\nInstall the WebView2 Runtime from developer.microsoft.com/microsoft-edge/webview2/consumer, then open Zephium again.".into()
        })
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

/// Says why nothing opens, before or without a window of ours.
pub fn startup_error(message: &str, _updates: bool) {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn MessageBoxW(hwnd: isize, text: *const u16, title: *const u16, flags: u32) -> i32;
    }
    let text: Vec<_> = message.encode_utf16().chain([0]).collect();
    let title: Vec<_> = "Zephium can’t open\0".encode_utf16().collect();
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
