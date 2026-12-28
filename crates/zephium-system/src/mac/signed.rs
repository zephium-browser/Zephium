//! Who this program is from.

use std::ffi::c_void;
use std::ptr;

use objc2_core_foundation::{CFDictionary, CFString};

const WHOLE: u32 = 1 << 1;

#[link(name = "Security", kind = "framework")]
unsafe extern "C" {
    static kSecCodeInfoTeamIdentifier: &'static CFString;
    fn SecCodeCopySelf(flags: u32, code: *mut *mut c_void) -> i32;
    fn SecCodeCopySigningInformation(
        code: *mut c_void,
        flags: u32,
        told: *mut *const CFDictionary,
    ) -> i32;
    fn CFRelease(what: *mut c_void);
}

/// It was signed by a team, not only for this computer. No keychain is asked.
pub fn signed() -> bool {
    // SAFETY: both answers live through the calls, are looked at while they
    // are held, and are released once.
    unsafe {
        let mut code = ptr::null_mut();
        if SecCodeCopySelf(0, &mut code) != 0 || code.is_null() {
            return false;
        }
        let mut told = ptr::null();
        let asked = SecCodeCopySigningInformation(code, WHOLE, &mut told);
        CFRelease(code);
        if asked != 0 || told.is_null() {
            return false;
        }
        let team = (*told).value(ptr::from_ref(kSecCodeInfoTeamIdentifier).cast());
        let there = !team.is_null();
        CFRelease(told.cast_mut().cast());
        there
    }
}
