//! When the person last pressed something, wherever it was.
use std::time::Duration;

#[cfg(target_os = "macos")]
pub fn last_press() -> Option<Duration> {
    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGEventSourceSecondsSinceLastEventType(state: i32, event_type: u32) -> f64;
    }
    const HARDWARE: i32 = 1;
    const LEFT_DOWN: u32 = 1;
    // SAFETY: a query without side effects over plain numbers.
    let seconds = unsafe { CGEventSourceSecondsSinceLastEventType(HARDWARE, LEFT_DOWN) };
    Duration::try_from_secs_f64(seconds).ok()
}

#[cfg(windows)]
thread_local! {
    static PRESSED: std::cell::Cell<Option<std::time::Instant>> = const { std::cell::Cell::new(None) };
}
#[cfg(windows)]
pub(crate) fn pressed() {
    PRESSED.set(Some(std::time::Instant::now()));
}
#[cfg(windows)]
pub fn last_press() -> Option<Duration> {
    PRESSED.get().map(|at| at.elapsed())
}

/// A button or finger that went down on a page.
#[cfg(any(windows, test))]
#[derive(Clone, Copy)]
pub(crate) struct Down {
    at: u64,
    x: i32,
    y: i32,
    /// Further than this it is a drag.
    still: u32,
    /// Held longer than this it asks for a menu.
    short: u64,
}

#[cfg(any(windows, test))]
impl Down {
    pub(crate) fn click(at: u64, x: i32, y: i32) -> Self {
        let (still, short) = (4, u64::MAX);
        Self {
            at,
            x,
            y,
            still,
            short,
        }
    }

    pub(crate) fn tap(at: u64, x: i32, y: i32) -> Self {
        let (still, short) = (16, 500);
        Self {
            at,
            x,
            y,
            still,
            short,
        }
    }

    fn stays(&self, x: i32, y: i32) -> bool {
        self.x.abs_diff(x) <= self.still && self.y.abs_diff(y) <= self.still
    }
}

/// What was last pressed on one page with a device: when it began and ended,
/// in system milliseconds. Handed out once.
#[cfg(any(windows, test))]
#[derive(Default)]
pub(crate) struct Presses {
    down: std::cell::Cell<Option<Down>>,
    // Mouse hover, leave and button messages can interleave with a contact.
    // Only that pointer's updates can turn its tap into a drag.
    contact: std::cell::Cell<Option<Down>>,
    done: std::cell::Cell<Option<(u64, u64)>>,
}

#[cfg(any(windows, test))]
impl Presses {
    /// Nothing when it was another button, or no device's.
    pub(crate) fn down(&self, down: Option<Down>) {
        self.down.set(down);
    }

    pub(crate) fn moved(&self, x: i32, y: i32) {
        self.down.set(self.down.get().filter(|d| d.stays(x, y)));
    }

    pub(crate) fn up(&self, at: Option<u64>, x: i32, y: i32) {
        self.finish(self.down.take(), at, x, y);
    }

    pub(crate) fn touch(&self, down: Option<Down>) {
        self.contact.set(down);
    }

    pub(crate) fn slide(&self, x: i32, y: i32) {
        self.contact
            .set(self.contact.get().filter(|d| d.stays(x, y)));
    }

    pub(crate) fn lift(&self, at: Option<u64>, x: i32, y: i32) {
        self.finish(self.contact.take(), at, x, y);
    }

    fn finish(&self, down: Option<Down>, at: Option<u64>, x: i32, y: i32) {
        if let (Some(down), Some(at)) = (down, at)
            && down.stays(x, y)
            && at.checked_sub(down.at).is_some_and(|t| t < down.short)
        {
            self.done.set(Some((down.at, at)));
        }
    }

    pub(crate) fn key(&self, at: u64) {
        self.done.set(Some((at, at)));
    }

    /// What is down comes to nothing. A press that ended before stands.
    pub(crate) fn abandon(&self) {
        self.leave_mouse();
        self.contact.take();
    }

    pub(crate) fn leave_mouse(&self) {
        self.down.take();
    }

    pub(crate) fn clear(&self) {
        self.abandon();
        self.done.take();
    }

    pub(crate) fn take(&self) -> Option<(u64, u64)> {
        self.done.take()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_finished_click_is_handed_out_once() {
        let page = Presses::default();
        assert_eq!(page.take(), None);
        page.down(Some(Down::click(10, 5, 5)));
        assert_eq!(page.take(), None);
        page.moved(8, 2);
        page.up(Some(900), 9, 5);
        assert_eq!(page.take(), Some((10, 900)));
        assert_eq!(page.take(), None);
        page.up(Some(950), 9, 5);
        assert_eq!(page.take(), None);
    }

    #[test]
    fn moving_dragging_and_letting_go_elsewhere_are_no_press() {
        let page = Presses::default();
        page.moved(5, 5);
        page.up(Some(20), 5, 5);
        // There and back again, as when words are selected.
        page.down(Some(Down::click(10, 5, 5)));
        page.moved(60, 5);
        page.moved(5, 5);
        page.up(Some(20), 5, 5);
        page.down(Some(Down::click(10, 5, 5)));
        page.up(Some(20), 5, 40);
        // Another button, or a press an agent sent.
        page.down(None);
        page.up(Some(20), 5, 5);
        page.down(Some(Down::click(10, 5, 5)));
        page.up(None, 5, 5);
        assert_eq!(page.take(), None);
    }

    #[test]
    fn mouse_messages_cannot_cancel_complete_or_rearm_a_contact() {
        let page = Presses::default();
        page.touch(Some(Down::tap(10, 5, 5)));
        page.moved(90, 90);
        page.leave_mouse();
        page.up(Some(20), 5, 5);
        assert_eq!(page.take(), None);
        page.lift(Some(60), 5, 5);
        assert_eq!(page.take(), Some((10, 60)));
        page.down(None);
        page.up(None, 5, 5);
        assert_eq!(page.take(), None);
        page.touch(Some(Down::tap(80, 5, 5)));
        page.slide(5, 40);
        page.lift(Some(120), 5, 5);
        assert_eq!(page.take(), None);
    }

    #[test]
    fn a_long_touch_and_a_scroll_are_no_tap() {
        let page = Presses::default();
        page.touch(Some(Down::tap(10, 5, 5)));
        page.lift(Some(510), 5, 5);
        page.touch(Some(Down::tap(10, 5, 5)));
        page.slide(5, 40);
        page.lift(Some(60), 5, 40);
        page.touch(Some(Down::tap(10, 5, 5)));
        page.abandon();
        page.lift(Some(60), 5, 5);
        assert_eq!(page.take(), None);
        page.touch(Some(Down::tap(10, 5, 5)));
        page.lift(Some(60), 12, 9);
        assert_eq!(page.take(), Some((10, 60)));
    }

    #[test]
    fn a_hidden_page_keeps_what_was_pressed_and_a_new_one_has_nothing() {
        let page = Presses::default();
        page.key(30);
        page.abandon();
        assert_eq!(page.take(), Some((30, 30)));
        page.key(40);
        page.clear();
        assert_eq!(page.take(), None);
    }
}
