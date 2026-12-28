//! A key with Space that is heard over every app, by this program alone while
//! it runs. The usual way would share it with whoever else asked for it, and
//! the same press would open two things.

use std::ffi::c_void;

/// Where Space lies on every keyboard.
const SPACE: u32 = 49;
const ALONE: u32 = 1;

#[repr(C)]
struct Name {
    program: u32,
    id: u32,
}

#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    fn GetApplicationEventTarget() -> *mut c_void;
    fn RegisterEventHotKey(
        key: u32,
        with: u32,
        name: Name,
        target: *mut c_void,
        options: u32,
        out: *mut *mut c_void,
    ) -> i32;
    fn UnregisterEventHotKey(key: *mut c_void) -> i32;
}

/// It is given back when this is dropped. Only for the main thread.
pub struct SpaceKey(*mut c_void);

impl SpaceKey {
    /// Nothing when another program keeps it for itself. The press is told to
    /// the program's own handler, under this number.
    pub fn take([command, shift, option, control]: [bool; 4], id: u32) -> Option<Self> {
        let with = u32::from(command) << 8
            | u32::from(shift) << 9
            | u32::from(option) << 11
            | u32::from(control) << 12;
        let name = Name {
            program: u32::from_be_bytes(*b"htrs"),
            id,
        };
        let mut key = std::ptr::null_mut();
        // SAFETY: every argument is a plain value, and what is written is one
        // pointer into `key`, which outlives the call.
        let failed = unsafe {
            RegisterEventHotKey(
                SPACE,
                with,
                name,
                GetApplicationEventTarget(),
                ALONE,
                &raw mut key,
            )
        };
        (failed == 0 && !key.is_null()).then_some(Self(key))
    }
}

impl Drop for SpaceKey {
    fn drop(&mut self) {
        // SAFETY: it was given by the call above, and is given back once.
        unsafe { UnregisterEventHotKey(self.0) };
    }
}
