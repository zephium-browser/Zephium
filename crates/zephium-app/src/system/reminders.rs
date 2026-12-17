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

fn next_occurrence(
    reminders: &[Reminder],
    due: Option<Date>,
    time: Option<&str>,
    repeat: Option<&zephium_core::tasks::Repeat>,
    after: i64,
) -> Option<i64> {
    let scheduled = next(reminders, due, time, after);
    let recurring = reminders
        .iter()
        .filter_map(|r| {
            let Reminder::BeforeDue { minutes } = r else {
                return None;
            };
            let offset = i64::from(*minutes) * 60_000;
            let cutoff = jiff::Timestamp::from_millisecond(after.checked_add(offset)?)
                .ok()?
                .to_zoned(jiff::tz::TimeZone::system())
                .date()
                .to_string()
                .parse::<Date>()
                .ok()?;
            let rule = repeat?;
            let due = due?;
            let mut date = rule.next_after(due, cutoff.add_days(-1)?)?;
            let mut instant = local_instant(date, time?)?.checked_sub(offset)?;
            if instant <= after {
                date = rule.next_after(due, cutoff)?;
                instant = local_instant(date, time?)?.checked_sub(offset)?;
            }
            (instant > after).then_some(instant)
        })
        .min();
    scheduled.into_iter().chain(recurring).min()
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

impl super::ProfileSystem<'_> {
    pub(super) fn deliver_reminder_at(
        &self,
        now: i64,
        notify: &impl Fn(zephium_core::ids::ProfileId, zephium_core::ids::ResourceId, &str),
    ) -> Result<(), zephium_core::resources::ResourceError> {
        use zephium_core::{
            ports::store::{SystemStoreReply as Reply, TaskStoreCall as Call},
            resources::{ResourceContent, ResourceError},
            tasks::SystemEvent,
        };
        let Reply::Due(Some(p)) = self.task_store(Call::DueReminder { now })? else {
            return Ok(());
        };
        let row = self.record(&p.task.to_string())?;
        let ResourceContent::Task {
            due_date,
            due_time,
            reminders,
            repeat,
            ..
        } = &row.draft.content
        else {
            return Err(ResourceError::Invalid);
        };
        let due = due_date.as_deref().and_then(|s| s.parse().ok());
        let within_window = should_notify(p.at, now)
            || next_occurrence(
                reminders,
                due,
                due_time.as_deref(),
                repeat.as_ref(),
                now.saturating_sub(43_200_001).max(p.at.saturating_sub(1)),
            )
            .is_some_and(|at| at <= now);
        let next = next_occurrence(
            reminders,
            due_date.as_deref().and_then(|s| s.parse().ok()),
            due_time.as_deref(),
            repeat.as_ref(),
            now,
        );
        match self.task_store(Call::SettleReminder {
            task: p.task,
            revision: p.revision,
            at: p.at,
            next,
        }) {
            Ok(Reply::Applied) if within_window => {
                notify(self.profile, p.task, &row.draft.title);
                super::events::EVENTS.publish(self.profile, SystemEvent::TaskDue { task: p.task });
            }
            Ok(Reply::Applied) | Err(ResourceError::Conflict) => {}
            Err(e) => return Err(e),
            _ => return Err(ResourceError::Unavailable),
        }
        Ok(())
    }
}
