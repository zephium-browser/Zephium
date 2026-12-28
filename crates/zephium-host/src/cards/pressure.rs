use super::*;
use crate::moments;

/// Tells the windows when memory is short, and when something they keep or
/// asked is due to end.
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
