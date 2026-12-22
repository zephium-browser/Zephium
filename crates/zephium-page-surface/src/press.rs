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
