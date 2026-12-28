//! Only watch the current UI thread while a PDF surface is attached.
//! Plain text bypasses the controller's accelerator callbacks.
use super::*;
use windows::Win32::{
    Foundation::{LPARAM, LRESULT, WPARAM},
    System::Threading::GetCurrentThreadId,
    UI::Input::KeyboardAndMouse::{
        GetKeyState, VK_CONTROL, VK_DELETE, VK_INSERT, VK_MENU, VK_SHIFT,
    },
};

struct Queue(HHOOK);

impl Drop for Queue {
    fn drop(&mut self) {
        // SAFETY: the last surface releases the hook on its installing thread.
        unsafe {
            let _ = UnhookWindowsHookEx(self.0);
        }
    }
}

thread_local! {
    static QUEUE:RefCell<Weak<Queue>>=const{RefCell::new(Weak::new())};
}

pub(crate) struct PdfWatch {
    pub input: std::sync::Weak<zephium_engine::PdfInput>,
    _queue: Rc<Queue>,
}

impl Host {
    pub fn watch_pdf(&self, input: std::sync::Weak<zephium_engine::PdfInput>) -> Option<PdfWatch> {
        let page = self.page.as_ref()?;
        let queue = match QUEUE.with_borrow(Weak::upgrade) {
            Some(queue) => queue,
            None => {
                // SAFETY: no DLL or cross-process hook, only messages of this UI thread.
                let hook = unsafe {
                    SetWindowsHookExW(WH_GETMESSAGE, Some(message), None, GetCurrentThreadId())
                }
                .ok()?;
                let queue = Rc::new(Queue(hook));
                QUEUE.replace(Rc::downgrade(&queue));
                queue
            }
        };
        page.pdf.replace(input.clone());
        Some(PdfWatch {
            input,
            _queue: queue,
        })
    }
}

unsafe extern "system" fn message(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    if code >= 0 && w.0 == PM_REMOVE.0 as usize {
        // SAFETY: WH_GETMESSAGE supplies MSG for a nonnegative hook code.
        let msg = unsafe { &*(l.0 as *const MSG) };
        if matches!(msg.message, WM_CHAR | WM_KEYDOWN | WM_CUT | WM_PASTE) {
            // SAFETY: read-only focus and modifier queries on the dispatch thread.
            let (hwnd, focus) = unsafe { (GetForegroundWindow(), GetFocus()) };
            if msg.hwnd == focus
                && unsafe { IsChild(hwnd, focus) }.as_bool()
                && let Some(page) = pointer::pages(hwnd)
                    .into_iter()
                    .find(|p| p.keyboard.get() && p.shown.get())
                && let Ok(target) = page.pdf.try_borrow()
                && let Some(input) = target.upgrade()
                && edits(msg)
            {
                input.edit();
            }
        }
    }
    // SAFETY: preserve the entire message and the hook chain.
    unsafe { CallNextHookEx(None, code, w, l) }
}

fn edits(msg: &MSG) -> bool {
    let code = msg.wParam.0 as u32;
    match msg.message {
        WM_CUT | WM_PASTE => true,
        WM_CHAR => document_edit(code, false),
        WM_KEYDOWN => {
            // SAFETY: modifier state belongs to this queue.
            let down = |key: u16| unsafe { GetKeyState(key.into()) < 0 };
            !down(VK_MENU.0)
                && if down(VK_CONTROL.0) {
                    matches!(code, 0x56 | 0x58)
                } else {
                    code == u32::from(VK_DELETE.0)
                        || (code == u32::from(VK_INSERT.0) && down(VK_SHIFT.0))
                }
        }
        _ => false,
    }
}
