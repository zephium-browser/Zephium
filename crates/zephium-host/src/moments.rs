//! Waiting for the next real moment. Nothing wakes up to find that nothing
//! happened: a wait ends when its time comes, or when the computer wakes, its
//! clock, time zone, power source or network changes.
#[cfg_attr(target_os = "macos", path = "moments/macos.rs")]
#[cfg_attr(windows, path = "moments/windows.rs")]
mod system;
use std::{
    sync::{LazyLock, Once},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
#[cfg(target_os = "macos")]
pub(crate) use system::pressure;
use tokio::{
    sync::{broadcast::error::RecvError, watch},
    time::Instant,
};
use zephium_core::{
    product::{Change, Operation},
    tasks::Date,
};

/// A report of waking can be missed, and sleep does not count in a wait. So no
/// wait is longer than this before it looks at the clock again.
const LONGEST: Duration = Duration::from_secs(15 * 60);

type Signal = LazyLock<watch::Sender<u64>>;
static CLOCK: Signal = LazyLock::new(|| watch::Sender::new(0));
static SUPPLY: Signal = LazyLock::new(|| watch::Sender::new(0));
#[cfg(target_os = "macos")]
static MEMORY: Signal = LazyLock::new(|| watch::Sender::new(0));
#[cfg(windows)]
static MEMORY: LazyLock<watch::Sender<(u64, bool)>> =
    LazyLock::new(|| watch::Sender::new((0, false)));
static LOOK: LazyLock<Look> = LazyLock::new(Look::new);

/// The time zone in use is remembered this long, so what depends on it looks
/// once more when that has passed.
const ZONE_KEPT: Duration = Duration::from_secs(5 * 60 + 2);

fn say(signal: &Signal) {
    signal.send_modify(|n| *n = n.wrapping_add(1));
}
fn listen() {
    static STARTED: Once = Once::new();
    STARTED.call_once(system::listen);
}

/// The computer woke, or its clock or time zone changed.
pub(crate) fn clock() -> watch::Receiver<u64> {
    listen();
    CLOCK.subscribe()
}
/// The computer woke, or its power source or network changed.
pub(crate) fn supply() -> watch::Receiver<u64> {
    listen();
    SUPPLY.subscribe()
}
/// Memory may have become short, or free again.
#[cfg(target_os = "macos")]
pub(crate) fn memory() -> watch::Receiver<u64> {
    listen();
    MEMORY.subscribe()
}
/// Count low-memory episodes as well as recording the current state. A
/// recovery before the receiver runs must not erase the warning.
#[cfg(windows)]
pub(crate) fn memory() -> watch::Receiver<(u64, bool)> {
    listen();
    MEMORY.subscribe()
}

pub(crate) fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64
}
/// Waits for a time on the wall clock, also across sleep and a changed clock.
pub async fn until(ms: i64) {
    let mut clock = clock();
    loop {
        let left = ms.saturating_sub(now_ms());
        if left <= 0 {
            return;
        }
        tokio::select! {
            _ = tokio::time::sleep(Duration::from_millis(left as u64).min(LONGEST)) => {}
            _ = clock.changed() => {}
        }
    }
}
/// When a coming minute of a day is reached here.
pub(crate) fn local_ms(day: Date, minute: u16) -> Option<i64> {
    let now = now_ms();
    let at = local_ms_in(day, minute, jiff::tz::TimeZone::system())?;
    // The hour that is repeated in autumn: its minutes are ahead of the clock
    // and behind the time, so look every minute until they come again.
    Some(if at > now { at } else { now + 60_000 })
}
// A minute that a clock change skips comes right after it.
fn local_ms_in(day: Date, minute: u16, zone: jiff::tz::TimeZone) -> Option<i64> {
    let day: jiff::civil::Date = day.to_string().parse().ok()?;
    let time = jiff::civil::Time::new((minute / 60) as i8, (minute % 60) as i8, 0, 0).ok()?;
    Some(
        day.to_datetime(time)
            .to_zoned(zone)
            .ok()?
            .timestamp()
            .as_millisecond(),
    )
}
/// The end of today.
pub(crate) fn midnight_ms() -> i64 {
    zephium_workflows::Clock::local_minute()
        .ok()
        .and_then(|(day, _)| local_ms(day.add_days(1)?, 0))
        .unwrap_or_else(|| now_ms() + 60_000)
}

/// What a window waits for between two readings of the clock.
pub struct Reading {
    changes: tokio::sync::broadcast::Receiver<Operation>,
    clock: watch::Receiver<u64>,
}
impl Reading {
    pub(crate) fn new(changes: tokio::sync::broadcast::Receiver<Operation>) -> Self {
        Self {
            changes,
            clock: clock(),
        }
    }
    /// Ends at the next reminder, at midnight, or when a task or the clock
    /// changed. False once there is nothing left to wait for.
    pub async fn next(&mut self, reminder: Option<(Date, u16)>) -> bool {
        let midnight = midnight_ms();
        let at = reminder
            .and_then(|(day, minute)| local_ms(day, minute))
            .map_or(midnight, |at| at.min(midnight));
        let wait = until(at);
        tokio::pin!(wait);
        loop {
            tokio::select! {
                _ = &mut wait => return true,
                _ = self.clock.changed() => return true,
                op = self.changes.recv() => match op {
                    Ok(op) if !op.changes.iter().any(|c| matches!(c, Change::Task(_) | Change::Space(_))) => {}
                    Err(RecvError::Closed) => return false,
                    _ => {
                        // Changes come in groups.
                        tokio::time::sleep(Duration::from_secs(1)).await;
                        self.changes = self.changes.resubscribe();
                        return true;
                    }
                }
            }
        }
    }
}

/// Asks for one look at what pages hold and what was asked, this much later at
/// the latest. An earlier look that was asked for stands.
pub fn look_again(after: Duration) {
    LOOK.again(after)
}
/// Ends when a look is due, and forgets it: whoever looks asks for the next.
pub(crate) async fn look() {
    LOOK.due().await
}

struct Look(watch::Sender<Option<Instant>>);
impl Look {
    fn new() -> Self {
        Self(watch::Sender::new(None))
    }
    fn again(&self, after: Duration) {
        let Some(at) = Instant::now().checked_add(after) else {
            return;
        };
        self.0.send_if_modified(|due| {
            let sooner = due.is_none_or(|d| at < d);
            if sooner {
                *due = Some(at);
            }
            sooner
        });
    }
    async fn due(&self) {
        let mut due = self.0.subscribe();
        loop {
            let at = *due.borrow_and_update();
            tokio::select! {
                _ = tokio::time::sleep_until(at.unwrap_or_else(Instant::now)), if at.is_some() => {
                    self.0.send_replace(None);
                    return;
                }
                _ = due.changed() => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_minute_keeps_its_place_when_the_clocks_change() {
        let zone = jiff::tz::TimeZone::posix("CET-1CEST,M3.5.0,M10.5.0/3").unwrap();
        let hour = |day: &str, minute| {
            local_ms_in(day.parse().unwrap(), minute, zone.clone()).unwrap() / 3_600_000
        };
        // The nights that are 23 and 25 hours long.
        assert_eq!(hour("2027-03-29", 0) - hour("2027-03-28", 0), 23);
        assert_eq!(hour("2027-11-01", 0) - hour("2027-10-31", 0), 25);
        // 02:30 does not exist, so it comes at 03:30.
        assert_eq!(
            local_ms_in("2027-03-28".parse().unwrap(), 150, zone.clone()),
            local_ms_in("2027-03-28".parse().unwrap(), 210, zone.clone())
        );
    }

    #[tokio::test]
    async fn a_wait_ends_on_time_and_the_past_at_once() {
        let begun = Instant::now();
        until(now_ms() - 1).await;
        assert!(begun.elapsed() < Duration::from_millis(50));
        let at = now_ms() + 80;
        until(at).await;
        assert!(now_ms() >= at);
    }

    #[tokio::test(start_paused = true)]
    async fn only_the_soonest_look_is_waited_for() {
        let begun = Instant::now();
        let look = Look::new();
        look.again(Duration::from_secs(900));
        look.again(Duration::from_secs(5));
        look.again(Duration::from_secs(60));
        look.due().await;
        assert_eq!(begun.elapsed().as_secs(), 5);
        // It is forgotten until someone asks again.
        assert!(tokio::time::timeout(Duration::from_secs(7200), look.due())
            .await
            .is_err());
    }
}
