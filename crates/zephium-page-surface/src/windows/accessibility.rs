//! GPUI already answers WM_GETOBJECT for the frame. A transparent, input-free
//! automation site per document preserves that root and both document trees.
use super::*;
use windows::{
    core::w,
    Win32::{
        Foundation::{LPARAM, LRESULT, WPARAM},
        UI::{
            Accessibility::{NotifyWinEvent, UiaReturnRawElementProvider, UiaRootObjectId},
            Shell::{DefSubclassProc, GetWindowSubclass, SetWindowSubclass},
        },
    },
};

pub(super) struct Bridge {
    hwnd: HWND,
    identity: Box<u8>,
}

impl Bridge {
    pub fn new(parent: HWND) -> Result<Self> {
        unsafe {
            let hwnd = CreateWindowExW(
                WS_EX_NOREDIRECTIONBITMAP | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE,
                w!("STATIC"),
                w!(""),
                WS_CHILD,
                0,
                0,
                0,
                0,
                Some(parent),
                None,
                None,
                None,
            )?;
            let bridge = Self {
                hwnd,
                identity: Box::new(0),
            };
            if let Err(e) = SetWindowSubclass(hwnd, Some(provider), bridge.id(), 0).ok() {
                let _ = DestroyWindow(hwnd);
                return Err(e.into());
            }

            Ok(bridge)
        }
    }

    fn id(&self) -> usize {
        std::ptr::from_ref(&*self.identity) as usize
    }

    fn owned(&self) -> bool {
        unsafe { GetWindowSubclass(self.hwnd, Some(provider), self.id(), None).as_bool() }
    }

    pub fn place(&self, visible: Option<Rect>, dpi: f64) -> Result<()> {
        ensure!(self.owned());
        if let Some(r) = visible {
            unsafe {
                SetWindowPos(
                    self.hwnd,
                    None,
                    (r.x * dpi).round() as i32,
                    (r.y * dpi).round() as i32,
                    (r.width * dpi).round() as i32,
                    (r.height * dpi).round() as i32,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                )?;
            }
        }
        Ok(())
    }

    pub fn focused(&self) {
        if self.owned() && unsafe { IsWindowVisible(self.hwnd).as_bool() } {
            unsafe { NotifyWinEvent(EVENT_OBJECT_FOCUS, self.hwnd, OBJID_CLIENT.0, 0) };
        }
    }

    pub fn show(&self, visible: bool) {
        if self.owned() {
            unsafe {
                let was_visible =
                    ShowWindow(self.hwnd, if visible { SW_SHOWNA } else { SW_HIDE }).as_bool();
                if visible != was_visible
                    && let Ok(parent) = GetParent(self.hwnd)
                {
                    NotifyWinEvent(EVENT_OBJECT_REORDER, parent, OBJID_CLIENT.0, 0);
                }
            }
        }
    }
}

impl Drop for Bridge {
    fn drop(&mut self) {
        if self.owned() {
            unsafe {
                let _ = DestroyWindow(self.hwnd);
            }
        }
    }
}

unsafe extern "system" fn provider(
    hwnd: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    // Keep an ordinary visible automation site without painting over the
    // composition visual or intercepting pointer input.
    if msg == WM_PAINT {
        let _ = unsafe { windows::Win32::Graphics::Gdi::ValidateRect(Some(hwnd), None) };
        return LRESULT(0);
    }
    if matches!(msg, WM_ERASEBKGND | WM_PRINTCLIENT) {
        return LRESULT(1);
    }
    if msg == WM_NCHITTEST {
        return LRESULT(HTTRANSPARENT as isize);
    }
    if msg == WM_GETOBJECT && l.0 as i32 == UiaRootObjectId {
        if unsafe { IsWindowVisible(hwnd).as_bool() }
            && let Ok(parent) = unsafe { GetParent(hwnd) }
            && let Some(binding) = pointer::pages(parent)
                .into_iter()
                .filter_map(|p| p.live())
                .find(|b| b.accessibility.hwnd == hwnd)
        {
            return unsafe { UiaReturnRawElementProvider(hwnd, w, l, &binding.provider) };
        }
        return LRESULT(0);
    }
    unsafe { DefSubclassProc(hwnd, msg, w, l) }
}
