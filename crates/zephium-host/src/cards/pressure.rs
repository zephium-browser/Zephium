use super::*;
use crate::moments;

/// Tells the windows when memory is short, and when something they keep or
/// asked is due to end.
#[cfg(target_os = "macos")]
pub(super) async fn monitor(tx: async_channel::Sender<Event>) {
    let mut memory = moments::memory();
    let mut previous = MemoryPressure::Normal;
    loop {
        if let Some(level) = moments::pressure()
            && level != previous
        {
            emit(&tx, Event::Pressure(level));
            previous = level;
        }
        tokio::select! {
            _ = moments::look() => emit(&tx, Event::Expire),
            _ = memory.changed() => {}
            // Its end is not always reported.
            _ = tokio::time::sleep(Duration::from_secs(5)), if previous != MemoryPressure::Normal => {}
        }
    }
}

#[cfg(windows)]
pub(super) async fn monitor(tx: async_channel::Sender<Event>) {
    let mut memory = moments::memory();
    let mut previous = (0, false);
    loop {
        let current = *memory.borrow_and_update();
        report(&tx, previous, current);
        previous = current;
        tokio::select! {
            _ = moments::look() => emit(&tx, Event::Expire),
            _ = memory.changed() => {}
        }
    }
}

#[cfg(windows)]
fn report(
    tx: &async_channel::Sender<Event>,
    (seen, was_low): (u64, bool),
    (warnings, low): (u64, bool),
) {
    if warnings != seen {
        emit(tx, Event::Pressure(MemoryPressure::Warning));
    }
    if !low && (was_low || warnings != seen) {
        emit(tx, Event::Pressure(MemoryPressure::Normal));
    }
}

#[cfg(windows)]
#[test]
fn recovery_before_delivery_keeps_the_warning_and_the_next_episode() {
    let (tx, rx) = async_channel::bounded(4);
    report(&tx, (0, false), (1, false));
    report(&tx, (1, false), (1, false));
    report(&tx, (1, false), (2, true));
    report(&tx, (2, true), (2, false));
    for level in [MemoryPressure::Warning, MemoryPressure::Normal].repeat(2) {
        assert!(matches!(rx.try_recv(), Ok(Event::Pressure(actual)) if actual == level));
    }
    assert!(rx.is_empty() && !rx.is_closed());
}
