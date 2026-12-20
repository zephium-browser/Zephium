//! A shortcut can start in a WebView and end in its parent, or vice versa.
//! They share the UI thread's keyboard queue. After the first release, only
//! native key messages are needed to distinguish a re-press from a new chord.
use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};
use std::time::Instant;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_CONTROL, VK_MENU, VK_SHIFT};
use zephium_core::accelerator::Accelerator;

thread_local! {
    static CURRENT: RefCell<Weak<VoiceChord>> = const { RefCell::new(Weak::new()) };
}

pub struct VoiceChord {
    key: Accelerator,
    first_up: Cell<Option<Instant>>,
    all_up: Cell<bool>,
}

impl VoiceChord {
    pub fn track(key: Accelerator) -> Rc<Self> {
        let chord = Rc::new(Self {
            key,
            first_up: Cell::new(None),
            all_up: Cell::new(false),
        });
        CURRENT.replace(Rc::downgrade(&chord));
        chord
    }

    pub fn first_up(&self) -> Option<Instant> {
        self.first_up.get()
    }

    pub fn all_up(&self) -> bool {
        self.all_up.get()
    }

    pub fn key_event(vk: u32, up: bool) {
        let Some(chord) = CURRENT.with_borrow(Weak::upgrade) else {
            return;
        };
        if chord.all_up() {
            return;
        }
        // GetKeyState follows the message queue, even when the next physical
        // press has already happened. WebView2 can omit a plain key-up once
        // modifiers are gone, so also recognize the next lone modifier down.
        chord.observe(vk, up, |key| unsafe { GetKeyState(key as i32) < 0 });
    }

    pub fn observe(&self, vk: u32, up: bool, down: impl Fn(u32) -> bool) {
        let main = self.key.key.virtual_key();
        let keys = [
            (true, main),
            (self.key.ctrl, u32::from(VK_CONTROL.0)),
            (self.key.shift, u32::from(VK_SHIFT.0)),
            (self.key.alt, u32::from(VK_MENU.0)),
        ];
        if !keys.contains(&(true, vk)) || (!up && vk == main) {
            return;
        }
        if up && self.first_up.get().is_none() {
            self.first_up.set(Some(Instant::now()));
        }
        if keys
            .iter()
            .all(|&(needed, key)| !needed || key == vk || !down(key))
        {
            self.all_up.set(true);
        }
    }
}
