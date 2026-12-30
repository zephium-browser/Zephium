//! The hour everything that moves on the canvas goes by. A check can hold it
//! still and look at one moment of a movement.

use std::cell::Cell;
use std::time::Instant;

thread_local! {
    static HELD: Cell<Option<Instant>> = const { Cell::new(None) };
}

pub fn now() -> Instant {
    HELD.get().unwrap_or_else(Instant::now)
}

/// Stops it at `at`, or lets it run again.
#[doc(hidden)]
pub fn hold(at: Option<Instant>) {
    HELD.set(at);
}

pub(crate) fn since(at: Instant) -> std::time::Duration {
    now().saturating_duration_since(at)
}
