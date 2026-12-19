use crate::*;
use std::{collections::HashMap, time::Duration};
use tokio::{
    sync::{mpsc, watch},
    task::JoinSet,
};

pub enum Notice {
    Matched(ResourceId),
    Board(Outcome),
    Failed(ResourceId, Error),
}

/// One clock per profile. Local wall time is read again on every wake,
/// including a resume from sleep. Repeated local minutes run only once.
#[derive(Default)]
pub struct Clock {
    fired: HashMap<ResourceId, Date>,
}

impl Clock {
    /// The person's day and minute of a Unix time.
    pub fn local_at(seconds: i64) -> Option<(Date, u16)> {
        let then = jiff::Timestamp::from_second(seconds)
            .ok()?
            .to_zoned(jiff::tz::TimeZone::system());
        let day = then.date().to_string().parse().ok()?;
        Some((day, then.hour() as u16 * 60 + then.minute() as u16))
    }

    /// When the person's day began, as a Unix time.
    pub fn day_start() -> Option<i64> {
        let start = jiff::Zoned::now().start_of_day().ok()?;
        Some(start.timestamp().as_second())
    }

    pub fn local_minute() -> Result<(Date, u16), Error> {
        let now = jiff::Zoned::now();
        let today = now
            .date()
            .to_string()
            .parse::<Date>()
            .map_err(|_| Error::Unavailable)?;
        Ok((today, now.hour() as u16 * 60 + now.minute() as u16))
    }

    // At most one occurrence, even if a laptop slept through several weekdays.
    pub fn due_since(s: &Schedule, last: Option<(Date, u16)>, now: (Date, u16)) -> bool {
        let minute = u16::from(s.hour) * 60 + u16::from(s.minute);
        (0..=7).any(|days| {
            let Some(date) = now.0.add_days(-days) else {
                return false;
            };
            let when = (date, minute);
            when <= now
                && last.map_or(days == 0, |t| t < when)
                && (s.weekdays.is_empty() || s.weekdays.contains(&(date.weekday() + 1)))
        })
    }

    pub fn due(&mut self, w: &Workflow, today: Date, minute: u16) -> bool {
        let Some(s) = &w.schedule else { return false };
        if !Self::due_since(s, None, (today, minute))
            || self.fired.get(&w.id).is_some_and(|last| *last >= today)
        {
            return false;
        }
        self.fired.insert(w.id, today);
        true
    }

    /// The host may also signal wake immediately on system resume.
    pub async fn listen(
        &mut self,
        runner: Runner,
        mut wake: mpsc::Receiver<()>,
        mut stop: watch::Receiver<bool>,
        notices: mpsc::Sender<Notice>,
    ) -> Result<(), Error> {
        let mut jobs = JoinSet::new();
        let mut scans = JoinSet::new();
        let (shutdown, cancel) = watch::channel(false);
        let mut ticks = tokio::time::interval(Duration::from_secs(60));
        ticks.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let outcome = loop {
            tokio::select! {
                biased;
                _ = async { let _ = stop.wait_for(|b| *b).await; } => break Ok(()),
                Some(result) = jobs.join_next() => {
                    let Ok(notice) = result else { break Err(Error::Unavailable) };
                    tokio::select! {
                        _ = stop.wait_for(|b| *b) => break Ok(()),
                        sent = notices.send(notice) => if sent.is_err() { break Err(Error::Unavailable) },
                    }
                    continue;
                }
                Some(result) = scans.join_next() => {
                    if !matches!(result, Ok(Ok(()))) { break Err(Error::Unavailable) }
                    continue;
                }
                _ = ticks.tick() => {},
                Some(()) = wake.recv() => {},
            }
            let Ok((today, minute)) = Self::local_minute() else {
                break Err(Error::Unavailable);
            };
            let Ok(View::Workflows(flows)) =
                runner.store.read(runner.scope, Query::Workflows).await
            else {
                break Err(Error::Unavailable);
            };
            self.fired.retain(|id, _| flows.iter().any(|w| w.id == *id));
            for w in flows {
                if jobs.len() < 8 && self.due(&w, today, minute) {
                    let runner = runner.clone();
                    let cancel = cancel.clone();
                    jobs.spawn(async move {
                        match runner.run(w.id, &[], cancel).await {
                            Ok(board) => Notice::Board(board),
                            Err(e) => Notice::Failed(w.id, e),
                        }
                    });
                }
            }
            if scans.is_empty() {
                let runner = runner.clone();
                let mut cancel = cancel.clone();
                let notices = notices.clone();
                scans.spawn(async move { runner.watches(today, &notices, &mut cancel).await });
            }
        };
        shutdown.send_replace(true);
        while jobs.join_next().await.is_some() {}
        while scans.join_next().await.is_some() {}
        outcome
    }
}

impl Runner {
    async fn watches(
        &self,
        today: Date,
        notices: &mpsc::Sender<Notice>,
        stop: &mut watch::Receiver<bool>,
    ) -> Result<(), Error> {
        let mut after = None;
        loop {
            let base = self.store.snapshot(self.scope).await?.revision;
            let View::Tasks(tasks) = self.store.read(self.scope, Query::Tasks { after }).await?
            else {
                return Err(Error::Unavailable);
            };
            if tasks.is_empty() {
                return Ok(());
            }
            for task in tasks {
                after = Some(task.id);
                if task.state.closed()
                    || task.run
                    || (task.repeat.is_some() && task.due.is_some_and(|d| d > today))
                    || task
                        .context
                        .workspace
                        .is_some_and(|w| Some(w) != self.scope.workspace)
                {
                    continue;
                }
                let Some(watch) = task.context.watch else {
                    continue;
                };
                let read = async {
                    let page = self.browser.visit(&watch.at.url).await?;
                    self.browser.reread(&page, &watch.at).await
                };
                let grab = tokio::select! {
                    _ = stop.wait_for(|b| *b) => return Ok(()),
                    result = read => result,
                };
                let grab = match grab {
                    Ok(grab) => grab,
                    Err(error) => {
                        tokio::select! {
                            _ = stop.wait_for(|b| *b) => return Ok(()),
                            sent = notices.send(Notice::Failed(task.id,error)) => sent.map_err(|_| Error::Unavailable)?,
                        }
                        continue;
                    }
                };
                if let Some(value) = grab.value.observation(&watch.condition, &grab.display)
                    && watch.satisfied(&grab.at, &value)
                {
                    let permit = tokio::select! {
                        _ = stop.wait_for(|b| *b) => return Ok(()),
                        p = notices.reserve() => p.map_err(|_| Error::Unavailable)?,
                    };
                    if self
                        .store
                        .submit(
                            self.scope,
                            base,
                            Intent::Observe {
                                task: task.id,
                                at: grab.at,
                                value,
                            },
                        )
                        .await
                        .is_ok()
                    {
                        permit.send(Notice::Matched(task.id));
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_missed_minute_fires_once_on_resume_even_if_the_wall_clock_goes_back() {
        let w = Workflow {
            id: ResourceId::generate(),
            name: "Prices".into(),
            command: "/prices".into(),
            steps: vec![Step::Visit("https://fruit.example/".into())],
            collects: vec![],
            schedule: Some(Schedule {
                hour: 8,
                minute: 15,
                weekdays: vec![1],
            }),
        };
        let mon = Date::new(2026, 12, 14).unwrap();
        let mut clock = Clock::default();
        assert!(!clock.due(&w, mon, 490));
        assert!(clock.due(&w, mon, 600));
        assert!(!clock.due(&w, mon, 495));
        assert!(!clock.due(&w, mon.add_days(1).unwrap(), 510));
        assert!(clock.due(&w, mon.add_days(7).unwrap(), 495));
    }
}
