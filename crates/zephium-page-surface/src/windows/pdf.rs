//! Only watch the current UI thread, while a page is drawn in a window of it.
//! Plain text bypasses the controller's accelerator callbacks.
use super::*;
use gpui::{MouseButton, PlatformInput};
use windows::Win32::{
    Foundation::{LPARAM, LRESULT, WPARAM},
    System::{SystemInformation::GetTickCount64, Threading::GetCurrentThreadId},
    UI::Input::{
        GetCurrentInputMessageSource,
        KeyboardAndMouse::{
            GetKeyState, VK_CONTROL, VK_DELETE, VK_INSERT, VK_MENU, VK_RETURN, VK_SHIFT, VK_SPACE,
        },
        IMO_HARDWARE, IMO_INJECTED, INPUT_MESSAGE_SOURCE,
    },
};

pub(super) struct Queue(HHOOK);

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
    Ready { start: u64, end: Button },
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
            self.0.set(Some(Gesture::Ready {
                start: key.at,
                end: key,
            }));
        }
    }

    pub(super) fn clear(&self) {
        self.0.set(None);
    }

    pub(super) fn down(&self, button: Option<Button>, point: POINT) {
        self.0.set(button.map(|b| Gesture::Down(b, point)));
    }

    pub(super) fn moved(&self, point: POINT) {
        // A hand rarely holds a pointer still. Beyond this it is a drag.
        if let Some(Gesture::Down(_, start)) = self.0.get()
            && (start.x.abs_diff(point.x) > 4 || start.y.abs_diff(point.y) > 4)
        {
            self.clear();
        }
    }

    pub(super) fn up(&self, button: Option<Button>, point: POINT) {
        if let (Some(Gesture::Down(down, start)), Some(up)) = (self.0.take(), button)
            && start.x.abs_diff(point.x) <= 4
            && start.y.abs_diff(point.y) <= 4
            && down.fresh(up.at, HOLD_MS)
        {
            self.0.set(Some(Gesture::Ready {
                start: down.at,
                end: up,
            }));
        }
    }

    fn take(&self, now: u64, loaded_at: Option<u64>) -> bool {
        // Use the original message time, including for input queued while
        // loading. Ordering within a single system tick is unknowable.
        matches!(self.0.take(), Some(Gesture::Ready { start, end })
            if loaded_at.is_some_and(|loaded| start > loaded) && end.fresh(now, LINK_MS))
    }
}

// The native viewer exposes no toolbar or scrollbar hit test. Reserve
// generous strips even when controls hide or zoom only affects the paper.
fn document_area(visible: Rect, dpi: f64, scale: f64, zoom: f64, point: POINT) -> bool {
    if !zoom.is_finite() || zoom <= 0. {
        return false;
    }
    let unit = dpi * scale.max(1.) * zoom.max(1.);
    let edge = 24. * unit;
    let toolbar = 72. * unit;
    let x = f64::from(point.x) - visible.x * dpi;
    let y = f64::from(point.y) - visible.y * dpi;
    x > edge && x < visible.width * dpi - edge && y > toolbar && y < visible.height * dpi - edge
}

fn single_click(button: MouseButton, count: usize, shift: bool) -> bool {
    button == MouseButton::Left && count == 1 && !shift
}

impl Page {
    pub(super) fn pdf_hit(&self, binding: &Binding, point: POINT) -> bool {
        let Some((p, dpi)) = self.geometry.get() else {
            return false;
        };
        let mut zoom = 0.;
        // SAFETY: the live controller belongs to this UI thread.
        unsafe { binding.controller.ZoomFactor(&mut zoom) }.is_ok()
            && p.visible()
                .is_some_and(|v| document_area(v, dpi, p.scale * p.stretch(), zoom, point))
            && pointer::at(self.hwnd, point).is_some_and(|front| std::ptr::eq(self, front.as_ref()))
    }

    // Sample in the native dispatch, before any controller call can pump messages.
    pub(super) fn pdf_button(&self, event: &PlatformInput) -> Option<Button> {
        let single = match event {
            PlatformInput::MouseDown(e) => single_click(e.button, e.click_count, e.modifiers.shift),
            PlatformInput::MouseUp(e) => single_click(e.button, e.click_count, e.modifiers.shift),
            _ => return None,
        };
        if !single || self.pdf.try_borrow().ok()?.upgrade().is_none() {
            return None;
        }
        // SAFETY: read-only queries for the message being dispatched on this thread.
        Self::by_device(self.hwnd)
            .then(|| unsafe { Button::from_message(GetMessageTime() as u32, GetTickCount64()) })?
    }

    /// Whether the message being dispatched is a device's, for this window in
    /// front.
    pub(super) fn by_device(hwnd: HWND) -> bool {
        let mut source = INPUT_MESSAGE_SOURCE::default();
        // SAFETY: as above.
        unsafe {
            GetCurrentInputMessageSource(&mut source).is_ok()
                // Touchpads, pens and tools that press for a person count as
                // well. A page has no way to make any of these.
                && matches!(source.originId, IMO_HARDWARE | IMO_INJECTED)
                && GetForegroundWindow() == hwnd
        }
    }

    /// When the main button went down or up, if a device moved it.
    pub(super) fn button_time(&self, event: &PlatformInput) -> Option<u64> {
        let main = match event {
            PlatformInput::MouseDown(e) => e.button == MouseButton::Left,
            PlatformInput::MouseUp(e) => e.button == MouseButton::Left,
            _ => false,
        };
        // Windows marks compatibility mouse messages from both touch and
        // pen with MI_WP_SIGNATURE. Their pointer already owns the gesture.
        // SAFETY: as above.
        (main
            && Self::by_device(self.hwnd)
            && unsafe { GetMessageExtraInfo() }.0 as u32 & 0xffff_ff00 != 0xff51_5700)
            .then(|| unsafe { ticks(GetMessageTime() as u32, GetTickCount64()) })
    }
}

/// A message's own time on the clock that never wraps.
pub(super) fn ticks(time: u32, now: u64) -> u64 {
    now.saturating_sub(u64::from((now as u32).wrapping_sub(time)))
}

impl zephium_engine::PageVisual for Page {
    fn take_press(&self) -> Option<zephium_engine::PagePress> {
        self.press
            .take()
            .map(|(began, ended)| zephium_engine::PagePress { began, ended })
    }

    fn take_pdf_press(&self, loaded_at: Option<u64>) -> bool {
        // SAFETY: these queries only sample this thread's native window state.
        let focused = unsafe {
            GetForegroundWindow() == self.hwnd && IsChild(self.hwnd, GetFocus()).as_bool()
        };
        self.pdf_press.take(
            unsafe { GetTickCount64() },
            loaded_at.filter(|_| {
                focused
                    && self.keyboard.get()
                    && self.showing()
                    && self.pdf.try_borrow().is_ok_and(|p| p.upgrade().is_some())
            }),
        ) && self.live().is_some()
    }
}

pub(crate) struct PdfWatch {
    pub input: std::sync::Weak<zephium_engine::PdfInput>,
    _queue: Rc<Queue>,
}

/// The one watch of this thread's messages, kept by whoever needs it.
pub(super) fn queue() -> Option<Rc<Queue>> {
    if let Some(queue) = QUEUE.with_borrow(Weak::upgrade) {
        return Some(queue);
    }
    // SAFETY: no DLL or cross-process hook, only messages of this UI thread.
    let hook =
        unsafe { SetWindowsHookExW(WH_GETMESSAGE, Some(message), None, GetCurrentThreadId()) }
            .ok()?;
    let queue = Rc::new(Queue(hook));
    QUEUE.replace(Rc::downgrade(&queue));
    Some(queue)
}

impl Host {
    pub fn watch_pdf(&self, input: std::sync::Weak<zephium_engine::PdfInput>) -> Option<PdfWatch> {
        let page = self.page.as_ref()?;
        let queue = queue()?;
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
            let mut owners = pointer::pages(hwnd)
                .into_iter()
                .filter(|p| p.keyboard.get() && p.shown.get());
            if msg.hwnd == focus
                && unsafe { IsChild(hwnd, focus) }.as_bool()
                && let Some(page) = owners.next()
            {
                let alone = page.showing() && owners.next().is_none();
                if msg.message == WM_KEYDOWN && alone {
                    // SAFETY: read-only queries on the dispatch thread.
                    let (held, now) =
                        unsafe { (|key: u16| GetKeyState(key.into()) < 0, GetTickCount64()) };
                    if presses(msg, held) {
                        page.press.key(ticks(msg.time, now));
                    }
                }
                if let Ok(target) = page.pdf.try_borrow()
                    && let Some(input) = target.upgrade()
                {
                    if msg.message == WM_KEYDOWN && alone {
                        // SAFETY: as above.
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
    }
    // SAFETY: preserve the entire message and the hook chain.
    unsafe { CallNextHookEx(None, code, w, l) }
}

/// Return or Space going down by itself, once, on a keyboard. A message that
/// somebody only sent finds the key up.
fn presses(msg: &MSG, held: impl Fn(u16) -> bool) -> bool {
    [VK_RETURN.0, VK_SPACE.0]
        .into_iter()
        .any(|key| msg.wParam.0 == usize::from(key) && held(key))
        && msg.lParam.0 & (1 << 30) == 0
        && !held(VK_CONTROL.0)
        && !held(VK_MENU.0)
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

    #[test]
    fn only_return_and_space_struck_once_are_a_press() {
        let msg = |key: u16, lparam| MSG {
            message: WM_KEYDOWN,
            wParam: WPARAM(usize::from(key)),
            lParam: LPARAM(lparam),
            ..Default::default()
        };
        for key in [VK_RETURN.0, VK_SPACE.0] {
            assert!(presses(&msg(key, 1), |k| k == key));
            // Held down, sent by someone, or part of a shortcut.
            assert!(!presses(&msg(key, 1 << 30), |k| k == key));
            assert!(!presses(&msg(key, 1), |_| false));
            for with in [VK_CONTROL.0, VK_MENU.0] {
                assert!(!presses(&msg(key, 1), |k| k == key || k == with));
            }
        }
        for letter in [0x41, 0x33, VK_DELETE.0] {
            assert!(!presses(&msg(letter, 1), |k| k == letter));
        }
    }

    #[test]
    fn a_messages_time_survives_the_wrap_of_its_clock() {
        let wrap = 1u64 << 32;
        assert_eq!(ticks(u32::MAX, wrap + 9), wrap - 1);
        assert_eq!(ticks(5, wrap + 9), wrap + 5);
    }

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
        assert!(!page.take(1, Some(0)));
        click(&page);
        assert!(!other.take(100, Some(0)));
        assert!(page.take(100, Some(0)));
        assert!(!page.take(101, Some(0)));
        page.up(at(102), POINT::default());
        assert!(!page.take(103, Some(0)));
    }

    #[test]
    fn loading_never_promotes_an_earlier_press() {
        let page = Press::default();
        for loaded in [None, Some(10), Some(50), Some(90), Some(95)] {
            click(&page);
            assert!(!page.take(100, loaded));
            assert!(!page.take(101, Some(1)));
        }
        click(&page);
        assert!(page.take(100, Some(9)));
    }

    #[test]
    fn selection_clicks_do_not_count() {
        assert!(single_click(MouseButton::Left, 1, false));
        assert!(!single_click(MouseButton::Left, 1, true));
        for count in [2, 3] {
            assert!(!single_click(MouseButton::Left, count, false));
        }
        assert!(!single_click(MouseButton::Right, 1, false));
    }

    #[test]
    fn viewer_controls_are_excluded_inside_the_visible_clip() {
        let visible = Rect::new(100., 50., 400., 400.);
        // At double DPI the clip runs from (200, 100) to (1000, 900).
        let paper = |x, y| document_area(visible, 2., 1.25, 1.2, POINT { x, y });
        assert!(paper(500, 500));
        assert!(!paper(500, 300));
        assert!(!paper(940, 500));
        assert!(!paper(260, 500));
        assert!(!paper(500, 840));
        assert!(!document_area(
            visible,
            2.,
            0.5,
            0.5,
            POINT { x: 500, y: 210 }
        ));
    }

    #[test]
    fn expired_hidden_and_interrupted_clicks_cannot_be_reused() {
        let page = Press::default();
        click(&page);
        assert!(!page.take(90 + LINK_MS, Some(0)));
        click(&page);
        assert!(!page.take(100, None));
        assert!(!page.take(101, Some(0)));
        click(&page);
        observe_action(WM_MOUSEWHEEL);
        assert!(!page.take(100, Some(0)));
        click(&page);
        observe_action(WM_LBUTTONDOWN);
        assert!(!page.take(100, Some(0)));
    }

    #[test]
    fn queued_release_expires_from_input_even_across_tick_wrap() {
        let page = Press::default();
        let wrap = 1u64 << 32;
        page.down(at(wrap - 80), POINT::default());
        page.up(Button::from_message(u32::MAX, wrap + 90), POINT::default());
        assert!(!page.take(wrap + 150, Some(0)));
        page.down(at(wrap - 80), POINT::default());
        page.up(Button::from_message(u32::MAX, wrap + 90), POINT::default());
        assert!(page.take(wrap + 100, Some(0)));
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
        assert!(!page.take(120, Some(0)));
        page.key(&msg, true, 110);
        assert!(!page.take(120, Some(105)));
        page.key(&msg, true, 110);
        assert!(page.take(120, Some(0)));
        assert!(!page.take(121, Some(0)));
        msg.lParam = LPARAM(1 << 30);
        page.key(&msg, true, 130);
        assert!(!page.take(140, Some(0)));
    }

    #[test]
    fn dragging_holding_or_releasing_outside_is_not_a_click() {
        let page = Press::default();
        page.down(at(10), POINT::default());
        page.moved(POINT { x: 30, y: 0 });
        page.up(at(80), POINT::default());
        assert!(!page.take(100, Some(0)));
        page.down(at(10), POINT::default());
        page.up(at(80), POINT { x: 20, y: 0 });
        assert!(!page.take(100, Some(0)));
        page.down(at(10), POINT::default());
        page.up(at(10 + HOLD_MS), POINT::default());
        assert!(!page.take(11 + HOLD_MS, Some(0)));
        page.down(at(10), POINT::default());
        page.up(None, POINT::default());
        assert!(!page.take(100, Some(0)));
        page.down(at(10), POINT::default());
        assert!(!page.take(30, Some(0)));
    }
}
