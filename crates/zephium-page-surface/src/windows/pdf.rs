//! Only watch the current UI thread while a PDF surface is attached.
//! Plain text bypasses the controller's accelerator callbacks.
use super::*;
use gpui::{MouseButton, PlatformInput};
use windows::Win32::{
    Foundation::{LPARAM, LRESULT, WPARAM},
    System::{SystemInformation::GetTickCount64, Threading::GetCurrentThreadId},
    UI::Input::{
        GetCurrentInputMessageSource,
        KeyboardAndMouse::{
            GetKeyState, VK_CONTROL, VK_DELETE, VK_INSERT, VK_MENU, VK_RETURN, VK_SHIFT,
        },
        IMO_HARDWARE, IMO_INJECTED, INPUT_MESSAGE_SOURCE,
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
    // Another action anywhere on this UI thread invalidates an unclaimed press.
    static ACTION: Cell<u64> = const { Cell::new(0) };
}

// Allow a renderer round trip after release or Enter, without extending the
// interval by time already spent queued on a busy UI thread.
const LINK_MS: u64 = 150;
const HOLD_MS: u64 = 500;

#[derive(Clone, Copy)]
pub(super) struct Button {
    at: u64,
    action: u64,
}

impl Button {
    fn from_message(time: u32, now: u64) -> Option<Self> {
        // MSG.time holds the low 32 bits of the system millisecond clock.
        let age = u64::from((now as u32).wrapping_sub(time));
        (age < LINK_MS).then_some(Self {
            at: now.saturating_sub(age),
            action: ACTION.get(),
        })
    }

    fn fresh(self, now: u64, limit: u64) -> bool {
        self.action == ACTION.get() && now.checked_sub(self.at).is_some_and(|age| age < limit)
    }
}

#[derive(Clone, Copy)]
enum Gesture {
    Down(Button, POINT),
    Ready(Button),
}

#[derive(Default)]
pub(super) struct Press(Cell<Option<Gesture>>);

impl Press {
    fn key(&self, msg: &MSG, down: bool, now: u64) {
        // Bit 30 means this is an auto-repeat. A held key gets one chance.
        if msg.wParam.0 == usize::from(VK_RETURN.0)
            && msg.lParam.0 & (1 << 30) == 0
            && down
            && let Some(key) = Button::from_message(msg.time, now)
        {
            self.0.set(Some(Gesture::Ready(key)));
        }
    }

    pub(super) fn clear(&self) {
        self.0.set(None);
    }

    pub(super) fn down(&self, button: Option<Button>, point: POINT) {
        self.0.set(button.map(|b| Gesture::Down(b, point)));
    }

    pub(super) fn moved(&self, point: POINT) {
        if let Some(Gesture::Down(_, start)) = self.0.get()
            && (start.x.abs_diff(point.x) > 4 || start.y.abs_diff(point.y) > 4)
        {
            self.clear();
        }
    }

    pub(super) fn up(&self, button: Option<Button>, point: POINT) {
        self.moved(point);
        if let (Some(Gesture::Down(down, _)), Some(up)) = (self.0.take(), button)
            && down.fresh(up.at, HOLD_MS)
        {
            self.0.set(Some(Gesture::Ready(up)));
        }
    }

    fn take(&self, now: u64, visible: bool) -> bool {
        matches!(self.0.take(), Some(Gesture::Ready(b)) if visible && b.fresh(now, LINK_MS))
    }
}

impl Page {
    // Sample in the native dispatch, before any controller call can pump messages.
    pub(super) fn pdf_button(&self, event: &PlatformInput) -> Option<Button> {
        let button = match event {
            PlatformInput::MouseDown(e) => e.button,
            PlatformInput::MouseUp(e) => e.button,
            _ => return None,
        };
        if button != MouseButton::Left || self.pdf.try_borrow().ok()?.upgrade().is_none() {
            return None;
        }
        let mut source = INPUT_MESSAGE_SOURCE::default();
        // SAFETY: read-only queries for the message being dispatched on this thread.
        unsafe {
            GetCurrentInputMessageSource(&mut source).ok()?;
            // Touchpads, pens and tools that press for a person count as well.
            // A page has no way to make any of these.
            if !matches!(source.originId, IMO_HARDWARE | IMO_INJECTED)
                || GetForegroundWindow() != self.hwnd
            {
                return None;
            }
            Button::from_message(GetMessageTime() as u32, GetTickCount64())
        }
    }
}

impl zephium_engine::PageVisual for Page {
    fn take_pdf_press(&self) -> bool {
        // SAFETY: these queries only sample this thread's native window state.
        let focused = unsafe {
            GetForegroundWindow() == self.hwnd && IsChild(self.hwnd, GetFocus()).as_bool()
        };
        self.pdf_press.take(
            unsafe { GetTickCount64() },
            focused
                && self.keyboard.get()
                && self.showing()
                && self.pdf.try_borrow().is_ok_and(|p| p.upgrade().is_some()),
        ) && self.live().is_some()
    }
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
        page.pdf_press.clear();
        page.pdf.replace(input.clone());
        Some(PdfWatch {
            input,
            _queue: queue,
        })
    }
}

fn observe_action(message: u32) {
    if matches!(
        message,
        WM_KEYDOWN
            | WM_SYSKEYDOWN
            | WM_LBUTTONDOWN
            | WM_LBUTTONDBLCLK
            | WM_RBUTTONDOWN
            | WM_MBUTTONDOWN
            | WM_XBUTTONDOWN
            | WM_MOUSEWHEEL
            | WM_MOUSEHWHEEL
            | WM_POINTERDOWN
            | WM_POINTERWHEEL
            | WM_POINTERHWHEEL
            | WM_NCLBUTTONDOWN
    ) {
        ACTION.set(ACTION.get().wrapping_add(1));
    }
}

unsafe extern "system" fn message(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    if code >= 0 && w.0 == PM_REMOVE.0 as usize {
        // SAFETY: WH_GETMESSAGE supplies MSG for a nonnegative hook code.
        let msg = unsafe { &*(l.0 as *const MSG) };
        observe_action(msg.message);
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
            {
                if msg.message == WM_KEYDOWN && page.showing() {
                    let (down, now) =
                        unsafe { (GetKeyState(VK_RETURN.0.into()) < 0, GetTickCount64()) };
                    page.pdf_press.key(msg, down, now);
                }
                if edits(msg) {
                    input.edit();
                }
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

#[cfg(test)]
mod tests {
    use super::*;

    fn at(time: u64) -> Option<Button> {
        Button::from_message(time as u32, time)
    }

    fn click(page: &Press) {
        page.down(at(10), POINT::default());
        page.up(at(90), POINT { x: 1, y: 0 });
    }

    #[test]
    fn a_completed_click_belongs_to_one_view_and_one_request() {
        let page = Press::default();
        let other = Press::default();
        assert!(!page.take(1, true));
        click(&page);
        assert!(!other.take(100, true));
        assert!(page.take(100, true));
        assert!(!page.take(101, true));
        page.up(at(102), POINT::default());
        assert!(!page.take(103, true));
    }

    #[test]
    fn expired_hidden_and_interrupted_clicks_cannot_be_reused() {
        let page = Press::default();
        click(&page);
        assert!(!page.take(90 + LINK_MS, true));
        click(&page);
        assert!(!page.take(100, false));
        assert!(!page.take(101, true));
        click(&page);
        observe_action(WM_MOUSEWHEEL);
        assert!(!page.take(100, true));
        click(&page);
        observe_action(WM_LBUTTONDOWN);
        assert!(!page.take(100, true));
    }

    #[test]
    fn queued_release_expires_from_input_even_across_tick_wrap() {
        let page = Press::default();
        let wrap = 1u64 << 32;
        page.down(at(wrap - 80), POINT::default());
        page.up(Button::from_message(u32::MAX, wrap + 90), POINT::default());
        assert!(!page.take(wrap + 150, true));
        page.down(at(wrap - 80), POINT::default());
        page.up(Button::from_message(u32::MAX, wrap + 90), POINT::default());
        assert!(page.take(wrap + 100, true));
    }

    #[test]
    fn enter_requires_a_pressed_key_and_never_arms_on_repeat() {
        let page = Press::default();
        let mut msg = MSG {
            message: WM_KEYDOWN,
            wParam: WPARAM(usize::from(VK_RETURN.0)),
            time: 100,
            ..Default::default()
        };
        page.key(&msg, false, 110);
        assert!(!page.take(120, true));
        page.key(&msg, true, 110);
        assert!(page.take(120, true));
        assert!(!page.take(121, true));
        msg.lParam = LPARAM(1 << 30);
        page.key(&msg, true, 130);
        assert!(!page.take(140, true));
    }

    #[test]
    fn dragging_holding_or_releasing_outside_is_not_a_click() {
        let page = Press::default();
        page.down(at(10), POINT::default());
        page.moved(POINT { x: 30, y: 0 });
        page.up(at(80), POINT::default());
        assert!(!page.take(100, true));
        page.down(at(10), POINT::default());
        page.up(at(10 + HOLD_MS), POINT::default());
        assert!(!page.take(11 + HOLD_MS, true));
        page.down(at(10), POINT::default());
        page.up(None, POINT::default());
        assert!(!page.take(100, true));
        page.down(at(10), POINT::default());
        assert!(!page.take(30, true));
    }
}
