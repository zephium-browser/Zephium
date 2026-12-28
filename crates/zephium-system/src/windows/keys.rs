//! The keyboard on a PC: what is written on its keys, and how a key is heard
//! that another program has.

use std::cell::RefCell;

use windows::Win32::Foundation::{HINSTANCE, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetKeyboardLayout, MapVirtualKeyExW, ToUnicodeEx, HKL, MAPVK_VK_TO_CHAR,
    MAPVK_VSC_TO_VK_EX, VK_CONTROL, VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetForegroundWindow, GetWindowThreadProcessId, SetWindowsHookExW,
    UnhookWindowsHookEx, HC_ACTION, HHOOK, KBDLLHOOKSTRUCT, LLKHF_EXTENDED, WH_KEYBOARD_LL,
    WM_KEYDOWN, WM_SYSKEYDOWN,
};

use crate::keyboard::{lies, name, Held};

fn layout() -> HKL {
    // SAFETY: only asks, for this thread.
    unsafe { GetKeyboardLayout(0) }
}

/// What the layout in use calls the key that lies there.
fn here(lies: u16) -> Option<u32> {
    // SAFETY: only asks.
    let key = unsafe { MapVirtualKeyExW(u32::from(lies), MAPVK_VSC_TO_VK_EX, Some(layout())) };
    (key != 0).then_some(key)
}

pub fn sign(lies: u16) -> Option<String> {
    // SAFETY: only asks. The highest bit says that an accent waits.
    let sign = unsafe { MapVirtualKeyExW(here(lies)?, MAPVK_VK_TO_CHAR, Some(layout())) };
    char::from_u32(sign & 0x7fff_ffff)
        .filter(|sign| !sign.is_control())
        .map(String::from)
}

/// The [`Ear`] says it instead.
pub fn pressed() -> Option<(u16, Held)> {
    None
}

/// The system refuses what it keeps, so nothing has to be known before.
pub fn is_kept(_: u16, _: Held) -> bool {
    false
}

/// Keys are taken here by what the layout calls them. This is the American
/// name of what lies under this place now.
pub fn named_here(key: &str) -> Option<&'static str> {
    if key.chars().count() != 1 {
        return crate::keyboard::keys().find(|known| *known == key);
    }
    let here = here(lies(key)?)?;
    let sign = match here {
        0x30..=0x39 | 0x41..=0x5a => char::from_u32(here)?,
        0xba => ';',
        0xbb => '=',
        0xbc => ',',
        0xbd => '-',
        0xbe => '.',
        0xbf => '/',
        0xc0 => '`',
        0xdb => '[',
        0xdc => '\\',
        0xdd => ']',
        0xde => '\'',
        _ => return None,
    };
    crate::keyboard::keys().find(|known| known.chars().eq([sign]))
}

/// Whether this key with Ctrl and Alt writes something in the layout in use,
/// as the euro sign on many.
pub fn writes(key: &str) -> bool {
    let Some(at) = lies(key) else { return false };
    let Some(key) = here(at) else { return false };
    let mut held = [0u8; 256];
    held[VK_CONTROL.0 as usize] = 0x80;
    held[VK_MENU.0 as usize] = 0x80;
    let mut out = [0u16; 8];
    // The keyboard stays as it is with this.
    const ONLY_ASKS: u32 = 1 << 2;
    // SAFETY: both tables live through the call and have the sizes it wants.
    let wrote = unsafe {
        ToUnicodeEx(
            key,
            u32::from(at),
            &held,
            &mut out,
            ONLY_ASKS,
            Some(layout()),
        )
    };
    wrote < 0 || wrote > 0 && out[0] >= 0x20
}

/// Nothing while another program is in front.
pub fn holding() -> Option<Held> {
    let mut whose = 0;
    // SAFETY: only asks, and writes one number that outlives the call.
    unsafe {
        GetWindowThreadProcessId(GetForegroundWindow(), Some(&raw mut whose));
        if whose != GetCurrentProcessId() {
            return None;
        }
    }
    // SAFETY: only asks.
    let down = |key: u16| unsafe { GetAsyncKeyState(i32::from(key)) } < 0;
    let own = down(VK_LWIN.0) || down(VK_RWIN.0);
    Some([own, down(VK_SHIFT.0), down(VK_MENU.0), down(VK_CONTROL.0)])
}

type Told = Box<dyn Fn(&'static str, Held)>;

thread_local! {
    /// Of the ear that was opened last, by its handle.
    static TOLD: RefCell<Option<(HHOOK, Told)>> = const { RefCell::new(None) };
}

/// Hears a key with others held before any program does, for the moment in
/// which a person chooses one. It ends when this is dropped. Only for the
/// thread of the windows.
pub struct Ear(HHOOK);

impl Ear {
    pub fn open(told: impl Fn(&'static str, Held) + 'static) -> Option<Self> {
        // SAFETY: the program's own handle, and a function that is there as
        // long as the program is.
        let hook = unsafe {
            let own = GetModuleHandleW(None).ok()?;
            SetWindowsHookExW(WH_KEYBOARD_LL, Some(hears), Some(HINSTANCE(own.0)), 0)
        }
        .ok()?;
        TOLD.with(|now| *now.borrow_mut() = Some((hook, Box::new(told))));
        Some(Self(hook))
    }
}

impl Drop for Ear {
    fn drop(&mut self) {
        TOLD.with(|now| now.borrow_mut().take_if(|(whose, _)| *whose == self.0));
        // SAFETY: it was given by the call above, and is given back once.
        let _ = unsafe { UnhookWindowsHookEx(self.0) };
    }
}

unsafe extern "system" fn hears(code: i32, message: WPARAM, what: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 && matches!(message.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN) {
        // SAFETY: the system says with this code and message what it points at.
        let press = unsafe { &*(what.0 as *const KBDLLHOOKSTRUCT) };
        let far = press.flags.contains(LLKHF_EXTENDED);
        let lies = press.scanCode as u16 | if far { 0xe000 } else { 0 };
        // Whatever is pressed in another program is that program's.
        let [own, shift, alt, ctrl] = holding().unwrap_or_default();
        let key = name(lies).filter(|key| !matches!(*key, "Tab" | "Escape" | "Delete"));
        if let Some(key) = key.filter(|_| !own && (alt || ctrl)) {
            let told = TOLD.with(|told| {
                let told = told.try_borrow().ok()?;
                told.as_ref()?.1(key, [false, shift, alt, ctrl]);
                Some(())
            });
            if told.is_some() {
                return LRESULT(1);
            }
        }
    }
    // SAFETY: handed on as it came.
    unsafe { CallNextHookEx(None, code, message, what) }
}
