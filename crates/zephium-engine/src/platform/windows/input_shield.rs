use std::cell::Cell;
use windows::{
    core::w,
    Win32::{
        Foundation::{COLORREF, HWND, LPARAM, LRESULT, WPARAM},
        Graphics::Gdi::{GetStockObject, BLACK_BRUSH, HBRUSH},
        System::LibraryLoader::GetModuleHandleW,
        UI::WindowsAndMessaging::*,
    },
};

type Outside = Option<Box<dyn FnOnce()>>;
pub(super) struct Shield {
    hwnd: HWND,
    outside: Box<Cell<Outside>>,
}

impl Shield {
    pub(super) fn new(parent: HWND, outside: Box<dyn FnOnce()>) -> Option<Self> {
        let instance = unsafe { GetModuleHandleW(None) }.ok()?.into();
        let name = w!("ZephiumChromeInputShield");
        static REGISTERED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        if !REGISTERED.get_or_init(|| unsafe {
            RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(procedure),
                lpszClassName: name,
                hInstance: instance,
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                hbrBackground: HBRUSH(GetStockObject(BLACK_BRUSH).0),
                ..Default::default()
            }) != 0
        }) {
            return None;
        }
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_LAYERED | WS_EX_NOACTIVATE,
                name,
                None,
                WS_CHILD | WS_CLIPSIBLINGS,
                0,
                0,
                0,
                0,
                Some(parent),
                None,
                Some(instance),
                None,
            )
        }
        .ok()?;
        let shield = Self {
            hwnd,
            outside: Box::new(Cell::new(Some(outside))),
        };
        let pointer = std::ptr::from_ref(&*shield.outside) as isize;
        unsafe {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, pointer);
            if GetWindowLongPtrW(hwnd, GWLP_USERDATA) != pointer {
                let _ = DestroyWindow(hwnd);
                return None;
            }
            SetLayeredWindowAttributes(hwnd, COLORREF(0), 1, LWA_ALPHA).ok()?;
        }
        Some(shield)
    }
    pub(super) fn hwnd(&self) -> HWND {
        self.hwnd
    }
}

impl Drop for Shield {
    fn drop(&mut self) {
        unsafe {
            if GetWindowLongPtrW(self.hwnd, GWLP_USERDATA)
                == std::ptr::from_ref(&*self.outside) as isize
            {
                SetWindowLongPtrW(self.hwnd, GWLP_USERDATA, 0);
                let _ = DestroyWindow(self.hwnd);
            }
        }
    }
}

unsafe extern "system" fn procedure(hwnd: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match message {
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_NCHITTEST => LRESULT(HTCLIENT as isize),
        WM_NCDESTROY => unsafe {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            DefWindowProcW(hwnd, message, w, l)
        },
        _ => {
            let pointer = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *const Cell<Outside>;
            if let Some(notify) =
                unsafe { pointer.as_ref() }.and_then(|outside| take_press(outside, message))
            {
                notify();
                LRESULT(0)
            } else {
                unsafe { DefWindowProcW(hwnd, message, w, l) }
            }
        }
    }
}

fn take_press(outside: &Cell<Outside>, message: u32) -> Outside {
    match message {
        WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_XBUTTONDOWN | WM_POINTERDOWN => {
            outside.take()
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn movement_and_release_leave_the_first_mouse_or_pointer_press_armed() {
        for first in [
            WM_POINTERDOWN,
            WM_LBUTTONDOWN,
            WM_RBUTTONDOWN,
            WM_MBUTTONDOWN,
            WM_XBUTTONDOWN,
        ] {
            let outside: Cell<Outside> = Cell::new(Some(Box::new(|| {})));
            assert!(take_press(&outside, WM_MOUSEMOVE).is_none());
            assert!(take_press(&outside, WM_POINTERUP).is_none());
            assert!(take_press(&outside, first).is_some());
            assert!(take_press(&outside, WM_LBUTTONDOWN).is_none());
        }
    }
}
