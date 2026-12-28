//! Sleep, the lock and dark screens.

use std::ffi::{c_char, c_int, c_void, CStr};
use std::process::{Command, Stdio};

const LOGIN: &CStr = c"/System/Library/PrivateFrameworks/login.framework/login";
const RTLD_LAZY: c_int = 1;

unsafe extern "C" {
    fn dlopen(path: *const c_char, mode: c_int) -> *mut c_void;
    fn dlsym(library: *mut c_void, name: *const c_char) -> *mut c_void;
}

#[link(name = "IOKit", kind = "framework")]
unsafe extern "C" {
    fn IOPSGetTimeRemainingEstimate() -> f64;
}

/// The system answers that no time runs out while it is plugged in.
pub fn on_mains() -> bool {
    const UNLIMITED: f64 = -2.;
    // SAFETY: it takes nothing and only looks.
    unsafe { IOPSGetTimeRemainingEstimate() == UNLIMITED }
}

pub fn sleep() -> bool {
    power("sleepnow")
}

pub fn display_off() -> bool {
    power("displaysleepnow")
}

/// The system's own tool, which needs no special right for these two.
fn power(what: &str) -> bool {
    let started = Command::new("/usr/bin/pmset")
        .arg(what)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    // It is waited for, so that nothing of it is left over.
    started
        .map(|mut child| std::thread::spawn(move || child.wait()))
        .is_ok()
}

pub fn lock() -> bool {
    let Some(call) = lock_call() else {
        return false;
    };
    // SAFETY: it takes nothing, and what it may give back is not read.
    unsafe { call() };
    true
}

/// There is no public call that locks at once, so this one is looked up, and
/// a later system may not have it.
fn lock_call() -> Option<unsafe extern "C" fn()> {
    // SAFETY: both strings end with a zero; the library is never closed, so
    // what is found in it stays.
    let found = unsafe {
        let library = dlopen(LOGIN.as_ptr(), RTLD_LAZY);
        if library.is_null() {
            return None;
        }
        dlsym(library, c"SACLockScreenImmediate".as_ptr())
    };
    // SAFETY: what lies under this name is a function without arguments.
    (!found.is_null())
        .then(|| unsafe { std::mem::transmute::<*mut c_void, unsafe extern "C" fn()>(found) })
}

#[cfg(test)]
mod tests {
    /// Only looked for: calling it would lock this Mac.
    #[test]
    fn the_system_still_has_the_lock() {
        assert!(super::lock_call().is_some());
    }
}
