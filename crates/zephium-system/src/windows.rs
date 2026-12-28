//! Windows: the shell, the windows of other apps and Windows Search.

mod apps;
mod board;
mod find;
mod icon;
mod keys;
mod picture;
mod power;
mod running;
mod words;

use std::path::PathBuf;

use windows::core::{GUID, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::{HWND, PROPERTYKEY};
use windows::Win32::Globalization::{GetLocaleInfoEx, LOCALE_SDECIMAL, LOCALE_STHOUSAND};
use windows::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
};
use windows::Win32::Graphics::Gdi::{
    MonitorFromPoint, MonitorFromWindow, MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::Storage::EnhancedStorage::PKEY_Link_TargetParsingPath;
use windows::Win32::System::Com::{
    CoInitializeEx, CoTaskMemFree, CoUninitialize, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE,
};
use windows::Win32::UI::Shell::{
    FOLDERID_AppsFolder, FOLDERID_CommonPrograms, FOLDERID_LocalAppData, FOLDERID_Programs, ILFree,
    IShellItem2, SHCreateItemFromParsingName, SHCreateItemInKnownFolder, SHGetIDListFromObject,
    SHGetKnownFolderPath, SHOpenFolderAndSelectItems, ShellExecuteExW, KF_FLAG_DONT_VERIFY,
    SEE_MASK_IDLIST, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, GetForegroundWindow, GetWindowThreadProcessId, IsWindow, SetForegroundWindow,
    SW_SHOWNORMAL,
};

pub use apps::read;
pub use board::{
    ask_to_paste, in_front, keep_out_of_backups, may_paste, named, paste, untouched, Board,
    NOT_FOR_HISTORY,
};
pub use find::find;
pub use icon::{icon, icon_of_kind};
pub use keys::{holding, is_kept, named_here, pressed, sign, writes, Ear};
pub use picture::{convert, shrink};
pub use power::{display_off, lock, on_mains, sleep};
pub use running::{hide, quit, running};
pub use words::words;

/// How the path of an app from the list of all apps begins.
const APPS: &str = "shell:AppsFolder\\";

/// COM on this thread for as long as this lives. What is made with it has to
/// be declared after it, so that it is gone first.
struct Com(bool);

impl Com {
    fn enter() -> Self {
        // SAFETY: no reserved pointer; a thread that already has another kind
        // of COM says no and is left as it is.
        let how =
            unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) };
        Self(how.is_ok())
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        if self.0 {
            // SAFETY: pairs the call above that succeeded, on the same thread.
            unsafe { CoUninitialize() };
        }
    }
}

/// A string the system made for us, taken over and freed.
fn take(text: PWSTR) -> Option<String> {
    if text.is_null() {
        return None;
    }
    // SAFETY: a string from the system ends with a zero, and is freed once,
    // after it was read.
    unsafe {
        let copy = text.to_string().ok();
        CoTaskMemFree(Some(text.0.cast()));
        copy
    }
}

fn known(folder: &GUID) -> Option<PathBuf> {
    // SAFETY: the system's own id; the string that comes back is freed.
    let path = unsafe { SHGetKnownFolderPath(folder, KF_FLAG_DONT_VERIFY, None) };
    take(path.ok()?).map(PathBuf::from)
}

/// A path or an app of the list of all apps, as the shell knows it. COM has
/// to be there.
fn item(path: &str) -> Option<IShellItem2> {
    // SAFETY: the strings live through the calls.
    unsafe {
        match path.strip_prefix(APPS) {
            Some(id) => SHCreateItemInKnownFolder(
                &FOLDERID_AppsFolder,
                KF_FLAG_DONT_VERIFY,
                &HSTRING::from(id),
            ),
            None => SHCreateItemFromParsingName(&HSTRING::from(path), None),
        }
        .ok()
    }
}

fn text(item: &IShellItem2, key: &PROPERTYKEY) -> Option<String> {
    // SAFETY: the key lives through the call; the string is freed.
    let value = unsafe { item.GetString(key) };
    take(value.ok()?).filter(|value| !value.is_empty())
}

pub fn places() -> Vec<PathBuf> {
    let mut places: Vec<PathBuf> = [&FOLDERID_Programs, &FOLDERID_CommonPrograms]
        .into_iter()
        .filter_map(known)
        .collect();
    // Apps from the Store have no shortcut; each brings a folder here.
    places.extend(known(&FOLDERID_LocalAppData).map(|data| data.join("Packages")));
    places
}

pub fn open(path: &str, app: bool) {
    let _com = Com::enter();
    if app && running::show(path) {
        return;
    }
    let file = HSTRING::from(path);
    let mut how = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOASYNC,
        lpFile: PCWSTR(file.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    let mut list = None;
    if path.starts_with(APPS) {
        // SAFETY: the item lives through the call; the list is freed below.
        let Some(found) = item(path).and_then(|i| unsafe { SHGetIDListFromObject(&i) }.ok()) else {
            return;
        };
        how.fMask |= SEE_MASK_IDLIST;
        how.lpIDList = found.cast();
        how.lpFile = PCWSTR::null();
        list = Some(found);
    }
    // SAFETY: the size is set, and the string and the list outlive the call.
    // A failure has already been shown to the person by the shell.
    let _ = unsafe { ShellExecuteExW(&mut how) };
    // SAFETY: the list came from the shell and is not used again.
    unsafe { ILFree(list.map(|list| list.cast_const())) };
}

pub fn open_address(address: &str) {
    open(address, false);
}

pub fn figures() -> (String, String) {
    (of_region(LOCALE_SDECIMAL), of_region(LOCALE_STHOUSAND))
}

/// One thing the person's region says; nothing if it cannot be asked.
fn of_region(which: u32) -> String {
    let mut text = [0u16; 8];
    // SAFETY: without a name it is the person's own region; the buffer says
    // how long it is.
    let length = unsafe { GetLocaleInfoEx(PCWSTR::null(), which, Some(&mut text)) };
    // The length counts the closing zero.
    String::from_utf16_lossy(&text[..usize::try_from(length - 1).unwrap_or(0)])
}

pub fn reveal(path: &str) {
    let _com = Com::enter();
    let Some(mut shown) = item(path) else {
        return;
    };
    // An app of the list lies where its program does, if it has one.
    if path.starts_with(APPS) {
        let target = text(&shown, &PKEY_Link_TargetParsingPath);
        if let Some(program) = target.and_then(|target| item(&target)) {
            shown = program;
        }
    }
    // SAFETY: the item lives through the calls, and the list made of it is
    // freed once, after its use.
    unsafe {
        if let Ok(list) = SHGetIDListFromObject(&shown) {
            let _ = SHOpenFolderAndSelectItems(list, None, 0);
            ILFree(Some(list));
        }
    }
}

/// The window the person was in.
pub struct Front(usize);

impl Front {
    pub fn now() -> Self {
        // SAFETY: only asks.
        Self(unsafe { GetForegroundWindow() }.0 as usize)
    }

    /// The screen that window is on, by the number the system gives it.
    pub fn screen(&self) -> Option<u64> {
        let window = HWND(self.0 as *mut _);
        // SAFETY: only asks; without a window it is the one the pointer is on.
        let screen = unsafe {
            if window.is_invalid() {
                let mut at = Default::default();
                GetCursorPos(&mut at).ok()?;
                MonitorFromPoint(at, MONITOR_DEFAULTTONEAREST)
            } else {
                MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST)
            }
        };
        (!screen.is_invalid()).then_some(screen.0 as u64)
    }

    pub fn give_back(self) {
        let window = HWND(self.0 as *mut _);
        // SAFETY: a handle is only a number to these calls; one whose window
        // is gone is refused.
        unsafe {
            if !window.is_invalid() && IsWindow(Some(window)).as_bool() {
                let _ = SetForegroundWindow(window);
            }
        }
    }
}

/// The window a person was in, to bring it forward again later. There is
/// none while they are in this program.
pub struct Before {
    window: usize,
    id: String,
}

impl Before {
    pub fn now() -> Option<Self> {
        // SAFETY: only asks.
        let window = unsafe { GetForegroundWindow() };
        let mut program = 0;
        // SAFETY: only asks, and writes one number.
        unsafe { GetWindowThreadProcessId(window, Some(&raw mut program)) };
        if program == std::process::id() {
            return None;
        }
        Some(Self {
            window: window.0 as usize,
            id: running::app_of(window)?,
        })
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    /// Whether it is still there to go back to.
    pub fn go_back(&self) -> bool {
        let window = HWND(self.window as *mut _);
        // SAFETY: only asks.
        let there = unsafe { IsWindow(Some(window)) }.as_bool()
            && running::app_of(window).as_deref() == Some(&self.id);
        if there {
            running::bring(window);
        }
        there
    }
}

/// Its installer puts it where only a signed one is taken from.
pub fn signed() -> bool {
    true
}

/// Gives a window of this program the round corners of the system.
pub fn round(window: isize) {
    let corner = DWMWCP_ROUND;
    // SAFETY: the value lives through the call and has the size it says; an
    // older Windows refuses it.
    unsafe {
        let _ = DwmSetWindowAttribute(
            HWND(window as *mut _),
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &corner as *const _ as *const _,
            size_of_val(&corner) as u32,
        );
    }
}
