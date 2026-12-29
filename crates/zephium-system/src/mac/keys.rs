//! A key that is heard over every app, by this program alone while it runs.
//! The usual way would share it with whoever else asked for it, and the same
//! press would open two things.

use std::ffi::c_void;
use std::ptr::NonNull;

use objc2::MainThreadMarker;
use objc2_app_kit::{NSApplication, NSEvent, NSEventModifierFlags, NSEventType};
use objc2_core_foundation::{
    CFArray, CFBoolean, CFData, CFDictionary, CFNumber, CFRetained, CFString, CFType,
};
use objc2_core_graphics::{CGDisplayIsAsleep, CGMainDisplayID};

use crate::keyboard::{lies, Held};

const ALONE: u32 = 1;
/// The first plane of a layout's answer: what the key shows, with no accents
/// waiting for a letter.
const SHOWS: u16 = 3;
const NO_ACCENTS: u32 = 1;
pub(super) const COMMAND: u32 = 1;

#[repr(C)]
struct Name {
    program: u32,
    id: u32,
}

#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    static kTISPropertyUnicodeKeyLayoutData: &'static CFString;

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
    fn CopySymbolicHotKeys(out: *mut *const CFArray) -> i32;
    fn TISCopyCurrentKeyboardLayoutInputSource() -> *mut CFType;
    fn TISCopyCurrentASCIICapableKeyboardLayoutInputSource() -> *mut CFType;
    fn TISGetInputSourceProperty(source: *const CFType, name: &CFString) -> *const CFData;
    fn LMGetKbdType() -> u8;
    fn UCKeyTranslate(
        layout: *const u8,
        key: u16,
        action: u16,
        with: u32,
        keyboard: u32,
        options: u32,
        accents: *mut u32,
        most: usize,
        length: *mut usize,
        out: *mut u16,
    ) -> i32;
}

/// As the older parts of the system count them.
fn bits([command, shift, option, control]: Held) -> u32 {
    u32::from(command) << 8
        | u32::from(shift) << 9
        | u32::from(option) << 11
        | u32::from(control) << 12
}

/// It is given back when this is dropped. Only for the main thread.
pub struct OwnKey(*mut c_void);

impl OwnKey {
    /// Nothing when another program keeps it for itself. The press is told to
    /// the program's own handler, under this number.
    pub fn take(key: &str, held: Held, id: u32) -> Option<Self> {
        MainThreadMarker::new()?;
        let lies = u32::from(lies(key)?);
        let name = Name {
            program: u32::from_be_bytes(*b"htrs"),
            id,
        };
        let mut key = std::ptr::null_mut();
        // SAFETY: every argument is a plain value, and what is written is one
        // pointer into `key`, which outlives the call.
        let failed = unsafe {
            RegisterEventHotKey(
                lies,
                bits(held),
                name,
                GetApplicationEventTarget(),
                ALONE,
                &raw mut key,
            )
        };
        (failed == 0 && !key.is_null()).then_some(Self(key))
    }
}

impl Drop for OwnKey {
    fn drop(&mut self) {
        // SAFETY: it was given by the call above, and is given back once.
        unsafe { UnregisterEventHotKey(self.0) };
    }
}

pub fn pressed() -> Option<(u16, Held)> {
    let app = NSApplication::sharedApplication(MainThreadMarker::new()?);
    let event = app.currentEvent()?;
    if event.r#type() != NSEventType::KeyDown {
        return None;
    }
    Some((event.keyCode(), held(event.modifierFlags())))
}

fn held(with: NSEventModifierFlags) -> Held {
    [
        NSEventModifierFlags::Command,
        NSEventModifierFlags::Shift,
        NSEventModifierFlags::Option,
        NSEventModifierFlags::Control,
    ]
    .map(|held| with.contains(held))
}

pub fn holding() -> Option<Held> {
    // A panel over another app has the keyboard while that app stays in front.
    NSApplication::sharedApplication(MainThreadMarker::new()?).keyWindow()?;
    if CGDisplayIsAsleep(CGMainDisplayID()) {
        return None;
    }
    Some(held(NSEvent::modifierFlags_class()))
}

/// Reads the layout in use. `latin` asks for one that writes our letters, if
/// the one in use doesn't.
pub(super) fn with_layout<R>(latin: bool, read: impl FnOnce(&CFData) -> R) -> Option<R> {
    // SAFETY: what is copied is ours and released with `source`; the layout
    // belongs to it and is only read while it is held.
    unsafe {
        let source = NonNull::new(if latin {
            TISCopyCurrentASCIICapableKeyboardLayoutInputSource()
        } else {
            TISCopyCurrentKeyboardLayoutInputSource()
        })?;
        let source = CFRetained::from_raw(source);
        let layout =
            TISGetInputSourceProperty(&raw const *source, kTISPropertyUnicodeKeyLayoutData);
        layout.as_ref().map(read)
    }
}

/// What this key writes there, held with the others.
pub(super) fn writes(layout: &CFData, lies: u16, with: u32) -> Option<String> {
    let (mut accents, mut length, mut out) = (0, 0, [0u16; 4]);
    // SAFETY: the layout is read as the system wrote it, and no more than the
    // four letters there is room for are written.
    let failed = unsafe {
        UCKeyTranslate(
            layout.byte_ptr(),
            lies,
            SHOWS,
            with,
            u32::from(LMGetKbdType()),
            NO_ACCENTS,
            &raw mut accents,
            out.len(),
            &raw mut length,
            out.as_mut_ptr(),
        )
    };
    (failed == 0).then(|| String::from_utf16_lossy(&out[..length.min(out.len())]))
}

pub fn sign(lies: u16) -> Option<String> {
    MainThreadMarker::new()?;
    with_layout(false, |layout| {
        let plain = writes(layout, lies, 0)?;
        // With Command another alphabet writes the letters shortcuts are
        // named by.
        let other = plain.chars().any(|c| c.is_alphabetic() && c > '\u{24f}');
        if other {
            writes(layout, lies, COMMAND)
        } else {
            Some(plain)
        }
    })?
}

/// Reads the keys in the system's own keyboard settings, and only reads them.
pub fn is_kept(lies: u16, held: Held) -> bool {
    if MainThreadMarker::new().is_none() {
        return false;
    }
    let mut all = std::ptr::null();
    // SAFETY: one pointer is written, to a list that is ours to release.
    let failed = unsafe { CopySymbolicHotKeys(&raw mut all) };
    let Some(all) = NonNull::new(all.cast_mut()).filter(|_| failed == 0) else {
        return false;
    };
    // SAFETY: as said above, and each of its entries is a dictionary with
    // names for keys.
    let all =
        unsafe { CFRetained::from_raw(all.cast::<CFArray<CFDictionary<CFString, CFType>>>()) };
    let all: &CFArray<CFDictionary<CFString, CFType>> = &all;
    all.iter().any(|one| {
        let of = |name: &'static str| one.get(&CFString::from_static_str(name));
        let number = |name| of(name)?.downcast_ref::<CFNumber>()?.as_i64();
        let on = of("kHISymbolicHotKeyEnabled").is_some_and(|on| {
            on.downcast_ref::<CFBoolean>()
                .is_some_and(|on| on.as_bool())
        });
        let four = i64::from(bits([true; 4]));
        on && number("kHISymbolicHotKeyCode") == Some(i64::from(lies))
            && number("kHISymbolicHotKeyModifiers").map(|with| with & four)
                == Some(i64::from(bits(held)))
    })
}
