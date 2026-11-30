use super::{github_sync::Environment, now};
use crate::SharedStore;
use jiff::{tz::TimeZone, Timestamp};
use std::{future::Future, pin::Pin, time::Duration};
use tokio::sync::{oneshot, watch, Mutex};
use zephium_core::{
    automations::{port::*, *},
    ids::ProfileId,
    ports::store::{SystemStoreCall, SystemStoreReply},
};

pub type Job<'a, T> = Pin<Box<dyn Future<Output = Result<T, AutomationRefusal>> + Send + 'a>>;
pub trait WatchReader: Send + Sync {
    fn read<'a>(&'a self, url: &'a str, selector: Option<&'a str>) -> Job<'a, String>;
}
pub trait AutomationExecutor: Send + Sync {
    fn execute<'a>(
        &'a self,
        automation: &'a Automation,
        untrusted_page: Option<&'a str>,
    ) -> Job<'a, String>;
}
pub struct UnavailableExecutor;
impl AutomationExecutor for UnavailableExecutor {
    fn execute<'a>(&'a self, _: &'a Automation, _: Option<&'a str>) -> Job<'a, String> {
        Box::pin(async { Err(AutomationRefusal::ExecutorUnavailable) })
    }
}
pub async fn operation(
    store: &SharedStore,
    profile: ProfileId,
    op: Operation,
) -> Result<Response, AutomationRefusal> {
    let (tx, rx) = oneshot::channel();
    store.system_call(
        profile,
        SystemStoreCall::Automation(Box::new(op)),
        Box::new(move |result| {
            let _ = tx.send(result);
        }),
    );
    match rx.await.map_err(|_| AutomationRefusal::OutcomeUnknown)? {
        SystemStoreReply::Automation(r) => Ok(*r),
        SystemStoreReply::Error(e) => Err(e.into()),
        _ => Err(AutomationRefusal::Unavailable),
    }
}

fn next_tick(hour: u8, minute: u8, weekdays: &[u8], after: i64, zone: &TimeZone) -> Option<i64> {
    let mut date = Timestamp::from_millisecond(after)
        .ok()?
        .to_zoned(zone.clone())
        .date();
    for _ in 0..8 {
        if weekdays.is_empty() || weekdays.contains(&(date.weekday().to_monday_one_offset() as u8))
        {
            let at = date
                .at(hour as i8, minute as i8, 0, 0)
                .to_zoned(zone.clone())
                .ok()?
                .timestamp()
                .as_millisecond();
            if at > after {
                return Some(at);
            }
        }
        date = date.tomorrow().ok()?;
    }
    None
}

fn deadline(c: &Clock, low: bool, zone: &TimeZone) -> Option<i64> {
    if c.queued {
        return Some(0);
    }
    let AutomationTrigger::V1(trigger) = &c.trigger;
    let at = match trigger {
        TriggerV1::Schedule {
            hour,
            minute,
            weekdays,
        } => next_tick(*hour, *minute, weekdays, c.cursor, zone)?,
        TriggerV1::PageChange { .. } if !low => c.cursor.saturating_add(15 * 60_000),
        TriggerV1::TaskDue { .. } => {
            let (date, time) = c.task_date.as_ref()?;
            let at = format!("{date}T{time}")
                .parse::<jiff::civil::DateTime>()
                .ok()?
                .to_zoned(zone.clone())
                .ok()?
                .timestamp()
                .as_millisecond();
            (at > c.cursor).then_some(at)?
        }
        _ => return None,
    };
    Some(at.max(c.retry_at))
}

fn difference(old: &str, new: &str, threshold: u8) -> Option<AutomationDiff> {
    if old == new {
        return None;
    }
    let left: Vec<_> = old.split_whitespace().collect();
    let right: Vec<_> = new.split_whitespace().collect();
    let front = left.iter().zip(&right).take_while(|(a, b)| a == b).count();
    let back = left[front..]
        .iter()
        .rev()
        .zip(right[front..].iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    let removed = &left[front..left.len() - back];
    let added = &right[front..right.len() - back];
    let total = left.len().max(right.len());
    if threshold > 0 {
        let mut counts = std::collections::HashMap::new();
        for word in removed {
            *counts.entry(*word).or_insert(0usize) += 1;
        }
        let mut common = 0;
        for word in added {
            if let Some(n) = counts.get_mut(word) {
                if *n > 0 {
                    *n -= 1;
                    common += 1;
                }
            }
        }
        let changed = (removed.len().max(added.len()) - common).max(1);
        if changed * 100 < usize::from(threshold) * total {
            return None;
        }
    }
    let excerpt = |words: &[&str]| {
        let mut s = String::new();
        for word in words {
            if !s.is_empty() && s.len() < MAX_TEXT {
                s.push(' ');
            }
            let room = MAX_TEXT - s.len();
            s.push_str(&word[..word.floor_char_boundary(room.min(word.len()))]);
            if s.len() == MAX_TEXT || room < word.len() {
                break;
            }
        }
        s
    };
    Some(AutomationDiff {
        removed: excerpt(removed),
        added: excerpt(added),
    })
}

async fn perform(
    attempt: &Attempt,
    reader: &impl WatchReader,
    executor: &impl AutomationExecutor,
    prior: impl Future<Output = Result<String, AutomationRefusal>>,
) -> Completion {
    let mut outcome = Completion::default();
    let a = &attempt.automation;
    let work = async {
        a.draft.runnable()?;
        if let AutomationTrigger::V1(TriggerV1::PageChange {
            url,
            selector,
            threshold,
        }) = &a.draft.trigger
        {
            a.draft.authorize(url, Access::PublicRead)?;
            let sample = PageSample::new(reader.read(url, selector.as_deref()).await?)?;
            if let Some(digest) = attempt.baseline {
                if sample.digest() == digest {
                    return Ok(());
                }
                let old = prior.await?;
                let Some(diff) = difference(&old, sample.text(), *threshold) else {
                    return Ok(());
                };
                outcome.diff = Some(diff);
            } else {
                outcome.sample = Some(sample);
                return Ok(());
            }
            outcome.sample = Some(sample);
        }
        let output = executor
            .execute(a, outcome.sample.as_ref().map(PageSample::text))
            .await?;
        if !bounded(&output, MAX_TEXT) {
            return Err(AutomationRefusal::Capacity);
        }
        outcome.output = Some(output);
        Ok(())
    }
    .await;
    if let Err(e) = work {
        outcome.error = Some(e);
        outcome.sample = None;
    }
    outcome
}

static SLOT: Mutex<()> = Mutex::const_new(());
pub async fn run(
    store: SharedStore,
    profile: ProfileId,
    signals: watch::Receiver<Environment>,
    reader: impl WatchReader,
    executor: impl AutomationExecutor,
    changed: impl Fn(bool),
) {
    run_with_clock(store, profile, signals, reader, executor, changed, now).await;
}

async fn run_with_clock(
    store: SharedStore,
    profile: ProfileId,
    mut signals: watch::Receiver<Environment>,
    reader: impl WatchReader,
    executor: impl AutomationExecutor,
    changed: impl Fn(bool),
    now: impl Fn() -> i64,
) {
    let mut recover = true;
    let mut failures = 0u32;
    loop {
        if signals.has_changed().is_err() {
            return;
        }
        let low = signals.borrow_and_update().low_power;
        let pass = async {
            if recover {
                operation(&store, profile, Operation::Recover).await?;
                recover = false;
            }
            let Response::Clocks(clocks) = operation(&store, profile, Operation::Clocks).await?
            else {
                return Err(AutomationRefusal::Unavailable);
            };
            let zone = TimeZone::system();
            let Some((at, c)) = clocks
                .into_iter()
                .filter_map(|c| Some((deadline(&c, low, &zone)?, c)))
                .min_by_key(|(at, c)| (*at, c.cursor, c.id))
            else {
                return Ok(None);
            };
            if at > now() {
                return Ok(Some(at));
            }
            let _slot = tokio::select! {biased;
                _=signals.changed()=>return Ok(Some(0)),
                guard=SLOT.lock()=>guard,
            };
            let op = Operation::Claim {
                area: c.area,
                id: c.id,
                revision: c.revision,
                cursor: c.cursor,
                now: now(),
                task_date: c.task_date,
            };
            if let Response::Attempt(attempt) = operation(&store, profile, op).await? {
                changed(false);
                let prior = async {
                    match operation(
                        &store,
                        profile,
                        Operation::Baseline {
                            area: c.area,
                            id: c.id,
                            revision: c.revision,
                            run: attempt.run.id,
                        },
                    )
                    .await?
                    {
                        Response::Baseline(s) => Ok(s),
                        _ => Err(AutomationRefusal::Conflict),
                    }
                };
                let outcome = perform(&attempt, &reader, &executor, prior).await;
                let op = Operation::Finish {
                    area: c.area,
                    id: c.id,
                    run: attempt.run.id,
                    revision: c.revision,
                    outcome,
                    now: now(),
                };
                match operation(&store, profile, op).await {
                    Ok(Response::Settled { inbox }) => changed(inbox),
                    Err(e) => {
                        recover = true;
                        return Err(e);
                    }
                    _ => {}
                }
            }
            Ok(Some(0))
        }
        .await;
        let at = match pass {
            Ok(at) => {
                failures = 0;
                at
            }
            Err(_) => {
                failures = (failures + 1).min(6);
                (failures < 6).then(|| now().saturating_add(1000i64 << failures))
            }
        };
        match at {
            Some(at) if at <= now() => continue,
            Some(at) => tokio::select! {
                _=tokio::time::sleep(Duration::from_millis(at.saturating_sub(now()).max(0) as u64))=>{},
                r=signals.changed()=>if r.is_err(){return}
            },
            None => {
                if signals.changed().await.is_err() {
                    return;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests;
