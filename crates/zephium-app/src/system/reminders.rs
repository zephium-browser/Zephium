use std::time::Duration;
use tokio::sync::watch;
use zephium_core::tasks::{Date, Reminder};

pub fn local_instant(date: Date, time: &str) -> Option<i64> {
    let instant = format!("{date}T{time}")
        .parse::<jiff::civil::DateTime>()
        .ok()?;
    Some(
        instant
            .to_zoned(jiff::tz::TimeZone::system())
            .ok()?
            .timestamp()
            .as_millisecond(),
    )
}

pub fn next(
    reminders: &[Reminder],
    due: Option<Date>,
    time: Option<&str>,
    after: i64,
) -> Option<i64> {
    reminders
        .iter()
        .filter_map(|reminder| match reminder {
            Reminder::At { date, time } => local_instant(*date, time),
            Reminder::BeforeDue { minutes } => {
                local_instant(due?, time?)?.checked_sub(i64::from(*minutes) * 60_000)
            }
        })
        .filter(|t| *t > after)
        .min()
}

pub fn should_notify(at: i64, now: i64) -> bool {
    (0..=12 * 60 * 60 * 1000).contains(&now.saturating_sub(at))
}

pub async fn run<Next, Fire>(
    mut changes: watch::Receiver<()>,
    mut earliest: impl FnMut() -> Next,
    mut fire: impl FnMut(i64) -> Fire,
) where
    Next: std::future::Future<Output = Option<i64>>,
    Fire: std::future::Future<Output = ()>,
{
    loop {
        let _ = changes.borrow_and_update();
        let Some(at) = earliest().await else {
            if changes.changed().await.is_err() {
                return;
            }
            continue;
        };
        let wait = Duration::from_millis(at.saturating_sub(super::now()).max(0) as u64);
        tokio::select! {
            biased;
            result = changes.changed() => if result.is_err() { return },
            _ = tokio::time::sleep(wait) => fire(at).await,
        }
    }
}
