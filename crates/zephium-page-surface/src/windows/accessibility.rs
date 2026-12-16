//! GPUI already answers WM_GETOBJECT for the frame. A transparent, input-free
//! automation site per document preserves that root and both document trees.
use super::*;
use windows::{
    core::w,
    Win32::{
        Foundation::{LPARAM, LRESULT, WPARAM},
        UI::{
            Accessibility::{UiaReturnRawElementProvider, UiaRootObjectId},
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
                WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE,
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
            SetLayeredWindowAttributes(hwnd, Default::default(), 0, LWA_ALPHA)?;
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

    pub fn show(&self, visible: bool) {
        if self.owned() {
            unsafe {
                let _ = ShowWindow(self.hwnd, if visible { SW_SHOWNA } else { SW_HIDE });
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
    if msg == WM_NCHITTEST {
        return LRESULT(HTTRANSPARENT as isize);
    }
    if msg == WM_GETOBJECT && l.0 as i32 == UiaRootObjectId {
        if let Ok(parent) = unsafe { GetParent(hwnd) }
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
