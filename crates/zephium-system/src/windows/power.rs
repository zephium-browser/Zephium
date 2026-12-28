//! Sleep, the lock and dark screens.

use windows::Win32::Foundation::{CloseHandle, HANDLE, LPARAM, WPARAM};
use windows::Win32::Security::{
    AdjustTokenPrivileges, LookupPrivilegeValueW, LUID_AND_ATTRIBUTES, SE_PRIVILEGE_ENABLED,
    SE_SHUTDOWN_NAME, TOKEN_ADJUST_PRIVILEGES, TOKEN_PRIVILEGES,
};
use windows::Win32::System::Power::{GetSystemPowerStatus, SetSuspendState, SYSTEM_POWER_STATUS};
use windows::Win32::System::Shutdown::LockWorkStation;
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows::Win32::UI::WindowsAndMessaging::{
    PostMessageW, HWND_BROADCAST, SC_MONITORPOWER, WM_SYSCOMMAND,
};

/// Plugged in, or the system can't tell, as without a battery.
pub fn on_mains() -> bool {
    let mut power = SYSTEM_POWER_STATUS::default();
    // SAFETY: the answer lives through the call.
    let asked = unsafe { GetSystemPowerStatus(&mut power) };
    // 0 is the only answer that says it runs off its battery.
    asked.is_err() || power.ACLineStatus != 0
}

/// Comes back only when the computer wakes again.
pub fn sleep() -> bool {
    // SAFETY: the three values only say how to sleep.
    may_sleep().is_ok() && unsafe { SetSuspendState(false, false, false) }
}

/// Every person may put their computer to sleep, but a program has to switch
/// that right on for itself first.
fn may_sleep() -> windows::core::Result<()> {
    let mut token = HANDLE::default();
    let mut right = TOKEN_PRIVILEGES {
        PrivilegeCount: 1,
        Privileges: [LUID_AND_ATTRIBUTES {
            Attributes: SE_PRIVILEGE_ENABLED,
            ..Default::default()
        }],
    };
    // SAFETY: everything pointed to lives through the calls, and the token
    // that was opened is closed once.
    unsafe {
        OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_PRIVILEGES, &mut token)?;
        let done = LookupPrivilegeValueW(None, SE_SHUTDOWN_NAME, &mut right.Privileges[0].Luid)
            .and_then(|()| AdjustTokenPrivileges(token, false, Some(&right), 0, None, None));
        let _ = CloseHandle(token);
        done
    }
}

pub fn lock() -> bool {
    // SAFETY: takes nothing.
    unsafe { LockWorkStation() }.is_ok()
}

pub fn display_off() -> bool {
    // SAFETY: the message carries numbers only. It is posted, so that a
    // window that hangs holds nobody up; 2 means off.
    unsafe {
        PostMessageW(
            Some(HWND_BROADCAST),
            WM_SYSCOMMAND,
            WPARAM(SC_MONITORPOWER as usize),
            LPARAM(2),
        )
    }
    .is_ok()
}
