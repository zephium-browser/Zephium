//! The windows of other apps: which apps they are, and asking them.

use windows::core::{BOOL, PWSTR};
use windows::Win32::Foundation::{CloseHandle, ERROR_SUCCESS, HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows::Win32::Storage::EnhancedStorage::{PKEY_AppUserModel_ID, PKEY_Link_TargetParsingPath};
use windows::Win32::Storage::Packaging::Appx::GetApplicationUserModelId;
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetForegroundWindow, GetShellWindow, GetWindow, GetWindowLongPtrW,
    GetWindowThreadProcessId, InternalGetWindowText, IsIconic, IsWindowVisible, PostMessageW,
    SetForegroundWindow, ShowWindowAsync, GWL_EXSTYLE, GW_OWNER, SW_MINIMIZE, SW_RESTORE, WM_CLOSE,
    WS_EX_APPWINDOW, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
};

use super::apps::KNOWN;
use super::{item, text, Com, APPS};

struct Window {
    handle: HWND,
    id: String,
}

pub fn running() -> Vec<String> {
    let _com = Com::enter();
    // SAFETY: only asks.
    let front = unsafe { GetForegroundWindow() };
    let mut windows = windows();
    // Those that stay on top come first in the order of the screen without
    // being where the person is.
    windows.sort_by_key(|w| (w.handle != front, style(w.handle) & WS_EX_TOPMOST.0 != 0));
    let mut ids: Vec<String> = Vec::new();
    for window in windows {
        if !ids.contains(&window.id) {
            ids.push(window.id);
        }
    }
    ids
}

/// The app in front, and what its program calls itself.
pub fn in_front() -> Option<(String, String)> {
    let _com = Com::enter();
    // SAFETY: only asks.
    let front = unsafe { GetForegroundWindow() };
    if front.is_invalid() {
        return None;
    }
    let id = id(front)?;
    let name = named(&id);
    Some((id, name))
}

/// What this app is called.
pub fn named(id: &str) -> String {
    let known = KNOWN.lock().ok();
    let known = known.as_ref().and_then(|known| known.as_ref());
    known
        .and_then(|known| known.names.get(id).cloned())
        .unwrap_or_else(|| {
            let file = id.rsplit('\\').next().unwrap_or(id);
            file.strip_suffix(".exe").unwrap_or(file).to_owned()
        })
}

/// Brings an app's window to the front, if it has one. COM has to be there.
pub(super) fn show(path: &str) -> bool {
    let id = match path.strip_prefix(APPS) {
        Some(id) => id.to_owned(),
        None => item(path)
            .and_then(|i| {
                text(&i, &PKEY_AppUserModel_ID).or_else(|| text(&i, &PKEY_Link_TargetParsingPath))
            })
            .unwrap_or_else(|| path.to_owned()),
    };
    let Some(window) = of(&id).into_iter().next() else {
        return false;
    };
    bring(window);
    true
}

/// Puts this window in front of the others.
pub(super) fn bring(window: HWND) {
    // SAFETY: a handle whose window has gone is refused.
    unsafe {
        if IsIconic(window).as_bool() {
            let _ = ShowWindowAsync(window, SW_RESTORE);
        }
        // Refused, Windows flashes its button; a second copy would be worse.
        let _ = SetForegroundWindow(window);
    }
}

pub fn hide(id: &str) {
    let _com = Com::enter();
    for window in of(id) {
        // SAFETY: asks without waiting; a window that has gone is refused.
        let _ = unsafe { ShowWindowAsync(window, SW_MINIMIZE) };
    }
}

/// Each window is asked to close, as its own button would. Nothing is ended
/// by force.
pub fn quit(id: &str) {
    let _com = Com::enter();
    for window in of(id) {
        // SAFETY: a message without pointers, not waited for.
        let _ = unsafe { PostMessageW(Some(window), WM_CLOSE, WPARAM(0), LPARAM(0)) };
    }
}

/// An app's windows, the front one first.
fn of(id: &str) -> Vec<HWND> {
    let theirs = windows()
        .into_iter()
        .filter(|w| w.id.eq_ignore_ascii_case(id));
    theirs.map(|w| w.handle).collect()
}

unsafe extern "system" fn collect(window: HWND, into: LPARAM) -> BOOL {
    // SAFETY: `into` is the list that `windows` holds while the system calls
    // this, on the same thread.
    unsafe { (*(into.0 as *mut Vec<HWND>)).push(window) };
    true.into()
}

/// The windows a person would call an app's, in the order of the screen.
fn windows() -> Vec<Window> {
    let mut all: Vec<HWND> = Vec::new();
    // SAFETY: the list outlives the call, and only `collect` writes to it.
    let _ = unsafe { EnumWindows(Some(collect), LPARAM((&raw mut all) as isize)) };
    all.into_iter()
        .filter(|window| shown(*window))
        .filter_map(|handle| {
            Some(Window {
                handle,
                id: id(handle)?,
            })
        })
        .collect()
}

fn style(window: HWND) -> u32 {
    // SAFETY: only asks; nothing for a window that has gone.
    unsafe { GetWindowLongPtrW(window, GWL_EXSTYLE) as u32 }
}

fn shown(window: HWND) -> bool {
    // SAFETY: these only ask, and none of them waits for the window's app.
    // The answers have the sizes that are said.
    unsafe {
        if !IsWindowVisible(window).as_bool() || window == GetShellWindow() {
            return false;
        }
        let style = style(window);
        if style & WS_EX_TOOLWINDOW.0 != 0 {
            return false;
        }
        // A dialog belongs to a window that is counted already.
        let owned = GetWindow(window, GW_OWNER).is_ok_and(|o| IsWindowVisible(o).as_bool());
        if owned && style & WS_EX_APPWINDOW.0 == 0 {
            return false;
        }
        let mut title = [0u16; 2];
        if InternalGetWindowText(window, &mut title) == 0 {
            return false;
        }
        let mut cloaked = 0u32;
        let asked = DwmGetWindowAttribute(
            window,
            DWMWA_CLOAKED,
            (&raw mut cloaked).cast(),
            size_of::<u32>() as u32,
        );
        asked.is_err() || cloaked == 0
    }
}

/// The app this window belongs to.
pub(super) fn app_of(window: HWND) -> Option<String> {
    let _com = Com::enter();
    id(window)
}

/// The id of the app a window is of, the same as [`crate::App::id`] has.
fn id(window: HWND) -> Option<String> {
    // SAFETY: the key lives through the call; the value frees itself.
    let own = unsafe {
        SHGetPropertyStoreForWindow::<IPropertyStore>(window)
            .and_then(|store| store.GetValue(&PKEY_AppUserModel_ID))
    };
    let own = own
        .ok()
        .map(|value| value.to_string())
        .filter(|id| !id.is_empty());
    let (packaged, program) = process(window);
    let id = own.or(packaged);
    let known = KNOWN.lock().ok();
    let known = known.as_ref().and_then(|known| known.as_ref());
    if let Some(id) = &id
        && known.is_none_or(|known| known.ids.contains(id))
    {
        return Some(id.clone());
    }
    let Some(program) = program else {
        return id;
    };
    let small = program.to_lowercase();
    if let Some(listed) = known.and_then(|known| known.programs.get(&small)) {
        return Some(listed.clone());
    }
    match small.rsplit('\\').next() {
        _ if id.is_some() => id,
        // The frame around a Store app is not an app.
        Some("applicationframehost.exe") => None,
        Some("explorer.exe") => Some("Microsoft.Windows.Explorer".to_owned()),
        _ => Some(program),
    }
}

/// Whether this window is of a program that takes pictures of the screen.
pub(super) fn takes_shots(window: HWND) -> bool {
    let program = process(window).1.unwrap_or_default().to_lowercase();
    let file = program.rsplit('\\').next().unwrap_or_default();
    matches!(
        file,
        "snippingtool.exe" | "screenclippinghost.exe" | "screensketch.exe"
    )
}

/// The package id of a window's process, and its program.
fn process(window: HWND) -> (Option<String>, Option<String>) {
    let mut number = 0;
    // SAFETY: the number lives through the call.
    unsafe { GetWindowThreadProcessId(window, Some(&mut number)) };
    // SAFETY: asks for no more than to be told about it; closed below.
    let Ok(process) = (unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, number) })
    else {
        return (None, None);
    };
    let mut buffer = [0u16; 1024];
    let read = |buffer: &[u16], length: u32| {
        let written = &buffer[..(length as usize).min(buffer.len())];
        let end = written
            .iter()
            .position(|c| *c == 0)
            .unwrap_or(written.len());
        String::from_utf16(&written[..end]).ok()
    };
    let mut length = buffer.len() as u32;
    // SAFETY: the buffer is as long as is said.
    let packaged = unsafe {
        GetApplicationUserModelId(process, &mut length, Some(PWSTR(buffer.as_mut_ptr())))
    };
    let packaged = (packaged == ERROR_SUCCESS)
        .then(|| read(&buffer, length))
        .flatten();
    let mut length = buffer.len() as u32;
    // SAFETY: as above.
    let program = unsafe {
        QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_WIN32,
            PWSTR(buffer.as_mut_ptr()),
            &mut length,
        )
    };
    let program = program.ok().and_then(|()| read(&buffer, length));
    // SAFETY: opened above, closed once.
    let _ = unsafe { CloseHandle(process) };
    (packaged, program)
}
