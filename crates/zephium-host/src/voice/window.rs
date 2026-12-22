//! Remember loss of the foreground synchronously. A deferred activation
//! observer can already see the window in front again.
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{
    cell::Cell,
    rc::Rc,
    sync::{Arc, Weak},
    time::Instant,
};
use windows::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, WPARAM},
    System::RemoteDesktop::{
        WTSRegisterSessionNotification, WTSUnRegisterSessionNotification, NOTIFY_FOR_THIS_SESSION,
    },
    UI::{
        Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
        WindowsAndMessaging::*,
    },
};

pub struct VoiceWindow {
    hwnd: HWND,
    lost: Cell<Option<Instant>>,
    locked: Cell<bool>,
    input: Cell<Weak<super::Control>>,
    wake: async_channel::Sender<()>,
}

impl VoiceWindow {
    pub fn observe(
        window: &impl HasWindowHandle,
    ) -> Option<(Rc<Self>, async_channel::Receiver<()>)> {
        let RawWindowHandle::Win32(handle) = window.window_handle().ok()?.as_raw() else {
            return None;
        };
        let hwnd = HWND(handle.hwnd.get() as _);
        let (wake, rx) = async_channel::bounded(1);
        let state = Rc::new(Self {
            hwnd,
            lost: Cell::default(),
            locked: Cell::default(),
            input: Cell::default(),
            wake,
        });
        // SAFETY: installed on the owning UI thread. The subclass owns one
        // reference until destruction and never calls into the shell directly.
        unsafe {
            // A tap or button can leave the mic open with no keys down.
            // Switching to the lock desktop need not deactivate this HWND.
            WTSRegisterSessionNotification(hwnd, NOTIFY_FOR_THIS_SESSION).ok()?;
            let data = Rc::into_raw(state.clone());
            if !SetWindowSubclass(hwnd, Some(changed), 1, data as usize).as_bool() {
                drop(Rc::from_raw(data));
                let _ = WTSUnRegisterSessionNotification(hwnd);
                return None;
            }
        }
        Some((state, rx))
    }

    pub fn recording(&self, control: &Arc<super::Control>) {
        self.input.set(Arc::downgrade(control));
    }

    pub fn active_since(&self, start: Instant) -> bool {
        !self.locked.get() && self.lost.get().is_none_or(|lost| lost < start)
            // SAFETY: read-only queries for the window on its own thread.
            && unsafe { GetForegroundWindow() == self.hwnd && !IsIconic(self.hwnd).as_bool() }
    }

    fn message(&self, msg: u32, w: WPARAM) {
        match msg {
            WM_KEYUP | WM_SYSKEYUP | WM_KEYDOWN | WM_SYSKEYDOWN => {
                return super::VoiceChord::key_event(
                    w.0 as u32,
                    matches!(msg, WM_KEYUP | WM_SYSKEYUP),
                );
            }
            WM_WTSSESSION_CHANGE if w.0 == WTS_SESSION_UNLOCK as usize => {
                return self.locked.set(false);
            }
            WM_WTSSESSION_CHANGE if w.0 == WTS_SESSION_LOCK as usize => self.locked.set(true),
            WM_POWERBROADCAST if w.0 == PBT_APMSUSPEND as usize => {}
            WM_ACTIVATE if w.0 as u16 == 0 => {}
            WM_SIZE if w.0 == SIZE_MINIMIZED as usize => {}
            WM_SHOWWINDOW if w.0 == 0 => {}
            WM_NCDESTROY => {}
            _ => return,
        }
        self.lost.set(Some(Instant::now()));
        // Interrupt capture even if the UI task cannot run until unlock.
        if let Some(control) = self.input.take().upgrade() {
            control.signal(super::Stop::Interrupt);
        }
        let _ = self.wake.try_send(());
    }
}

unsafe extern "system" fn changed(
    hwnd: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    id: usize,
    data: usize,
) -> LRESULT {
    // SAFETY: WM_NCDESTROY removes the callback before releasing its reference.
    unsafe {
        let ptr = data as *const VoiceWindow;
        (*ptr).message(msg, w);
        if msg == WM_NCDESTROY {
            let _ = RemoveWindowSubclass(hwnd, Some(changed), id);
            let _ = WTSUnRegisterSessionNotification(hwnd);
            drop(Rc::from_raw(ptr));
        }
        DefSubclassProc(hwnd, msg, w, l)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::voice::{Control, Stop};

    #[test]
    fn lock_interrupts_without_deactivation_even_if_already_unlocked_at_dispatch() {
        let (wake, rx) = async_channel::bounded(1);
        let window = VoiceWindow {
            hwnd: HWND::default(),
            lost: Cell::default(),
            locked: Cell::default(),
            input: Cell::default(),
            wake,
        };
        let start = Instant::now();
        let control = Arc::new(Control::default());
        window.recording(&control);
        window.message(WM_WTSSESSION_CHANGE, WPARAM(WTS_SESSION_LOCK as usize));
        assert!(control.wait(std::time::Duration::ZERO) == Some(Stop::Interrupt));
        window.message(WM_WTSSESSION_CHANGE, WPARAM(WTS_SESSION_UNLOCK as usize));
        assert!(rx.try_recv().is_ok());
        assert!(!window.active_since(start));
    }
}
