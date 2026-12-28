//! A new find term replaces the previous native session. Suppressing its
//! dialog does not reserve the keyboard. GotFocus is already too late to
//! protect the next character, so veto the transfer before it takes place.

use super::*;
use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};

thread_local! {
    static EDITING: Cell<Option<HWND>> = const { Cell::new(None) };
}

/// Lives with the find editor, only while it has the keyboard.
pub struct FindFocus {
    owner: HWND,
    hook: HHOOK,
}

impl FindFocus {
    pub fn resume(&self) {
        EDITING.set(Some(self.owner));
    }

    pub fn hold(window: &Window) -> Result<Option<Self>> {
        // A test window has no native children.
        let handle = match HasWindowHandle::window_handle(window) {
            Ok(handle) => handle,
            Err(raw_window_handle::HandleError::NotSupported) => return Ok(None),
            Err(error) => return Err(error.into()),
        };
        let RawWindowHandle::Win32(handle) = handle.as_raw() else {
            bail!("Win32 window required");
        };
        let owner = HWND(handle.hwnd.get() as _);
        // SAFETY: this live window belongs to the calling UI thread. Never
        // pass zero, which would request a desktop-wide hook.
        let thread = unsafe { GetWindowThreadProcessId(owner, None) };
        ensure!(thread != 0, "missing window thread");
        let hook = unsafe { SetWindowsHookExW(WH_CBT, Some(before_focus), None, thread)? };
        let focus = Self { owner, hook };
        focus.resume();
        Ok(Some(focus))
    }

    pub(super) fn held(owner: HWND) -> bool {
        EDITING.get() == Some(owner)
    }

    pub(super) fn release(owner: HWND) {
        if Self::held(owner) {
            EDITING.set(None);
        }
    }
}

impl Drop for FindFocus {
    fn drop(&mut self) {
        Self::release(self.owner);
        // SAFETY: this instance owns the registration on this thread.
        unsafe {
            let _ = UnhookWindowsHookEx(self.hook);
        }
    }
}

unsafe extern "system" fn before_focus(code: i32, new: WPARAM, old: LPARAM) -> LRESULT {
    // No application borrows or controller calls from inside SetFocus.
    // Only the transition from this editor's window to its own children.
    if code == HCBT_SETFOCUS as i32
        && let Some(owner) = EDITING.get()
        && old.0 == owner.0 as isize
        && unsafe { IsChild(owner, HWND(new.0 as _)).as_bool() }
    {
        return LRESULT(1);
    }
    unsafe { CallNextHookEx(None, code, new, old) }
}
