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
type Check<'a> = dyn Fn(bool) -> Job<'a, ()> + Send + Sync + 'a;

pub struct RunScope<'a> {
    attempt: &'a Attempt,
    check: &'a Check<'a>,
}
impl RunScope<'_> {
    pub fn automation(&self) -> &Automation {
        &self.attempt.automation
    }
    pub fn previous_output(&self) -> Option<&str> {
        self.attempt.previous_output.as_deref()
    }
    pub fn approved(&self) -> Option<&PendingStep> {
        self.attempt.approved.as_deref()
    }
    pub async fn current(&self) -> Result<(), AutomationRefusal> {
        (self.check)(false).await
    }
    pub async fn read(&self, url: &str, access: Access) -> Result<(), AutomationRefusal> {
        self.automation().draft.authorize(url, access)?;
        (self.check)(true).await
    }
}

pub enum Execution {
    Published {
        text: String,
        data: Option<zephium_core::work::artifact::WorkArtifactDataV1>,
    },
    Waiting(PendingStep),
}
pub trait AutomationExecutor: Send + Sync {
    fn execute<'a>(
        &'a self,
        scope: &'a RunScope<'_>,
        untrusted_page: Option<&'a str>,
    ) -> Job<'a, Execution>;
}
pub struct UnavailableExecutor;
impl AutomationExecutor for UnavailableExecutor {
    fn execute<'a>(&'a self, _: &'a RunScope<'_>, _: Option<&'a str>) -> Job<'a, Execution> {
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

/// Fills in when each listed automation runs next, as the scheduler would run it.
pub async fn with_next_runs(store: &SharedStore, profile: ProfileId, reply: &mut AutomationReply) {
    let AutomationReply::List { times, .. } = reply else {
        return;
    };
    if times.is_empty() {
        return;
    }
    let Ok(Response::Clocks(clocks)) = operation(store, profile, Operation::Clocks).await else {
        return;
    };
    fill_next_runs(times, &clocks, now(), &TimeZone::system());
}

fn fill_next_runs(times: &mut [AutomationTimes], clocks: &[Clock], now: i64, zone: &TimeZone) {
    for time in times {
        time.next_run = clocks
            .iter()
            .find(|c| c.id == time.automation)
            .and_then(|c| deadline(c, false, zone))
            .map(|at| at.max(now));
    }
}

async fn perform<'a>(
    attempt: &'a Attempt,
    reader: &impl WatchReader,
    executor: &impl AutomationExecutor,
    check: &'a Check<'a>,
    prior: impl Future<Output = Result<String, AutomationRefusal>>,
) -> Completion {
    let mut outcome = Completion::default();
    let a = &attempt.automation;
    let scope = RunScope { attempt, check };
    let work = async {
        if attempt.remaining_ms == 0 {
            return Err(AutomationRefusal::TimeLimit);
        }
        a.draft.runnable()?;
        if !attempt.authority.admits(a, &attempt.run) {
            return Err(AutomationRefusal::GrantRequired);
        }
        let mut resumed_watch = None;
        if let AutomationTrigger::V1(TriggerV1::PageChange {
            url,
            selector,
            threshold,
        }) = &a.draft.trigger
        {
            if attempt.approved.is_some() {
                scope.current().await?;
                resumed_watch = Some(prior.await?);
            } else {
                scope.read(url, Access::PublicRead).await?;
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
        }
        scope.current().await?;
        let watch = resumed_watch
            .as_deref()
            .or_else(|| outcome.sample.as_ref().map(PageSample::text));
        match executor.execute(&scope, watch).await? {
            Execution::Published { text, data } => {
                if !bounded(&text, MAX_TEXT) {
                    return Err(AutomationRefusal::Capacity);
                }
                outcome.output = Some(text);
                outcome.data = data;
            }
            Execution::Waiting(step) => {
                scope
                    .automation()
                    .draft
                    .authorize(&step.url, Access::SignedInRead)?;
                if !step.valid() {
                    return Err(AutomationRefusal::Invalid);
                }
                outcome.pending = Some(step);
                outcome.error = Some(AutomationRefusal::ApprovalRequired);
            }
        }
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
    changed: impl Fn(bool, Option<&Automation>),
) {
    run_with_clock(store, profile, signals, reader, executor, changed, now).await;
}

async fn run_with_clock(
    store: SharedStore,
    profile: ProfileId,
    mut signals: watch::Receiver<Environment>,
    reader: impl WatchReader,
    executor: impl AutomationExecutor,
    changed: impl Fn(bool, Option<&Automation>),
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
                changed(false, None);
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
                let check = |read| -> Job<'_, ()> {
                    let op = Operation::Check {
                        area: c.area,
                        authority: attempt.authority,
                        read,
                    };
                    let db = &store;
                    Box::pin(async move {
                        match operation(db, profile, op).await? {
                            Response::Applied => Ok(()),
                            Response::User(AutomationReply::Error { error }) => Err(error),
                            _ => Err(AutomationRefusal::Unavailable),
                        }
                    })
                };
                let started = tokio::time::Instant::now();
                let limit = Duration::from_millis(attempt.remaining_ms.min(MAX_RUN_SECONDS * 1000));
                let outcome = tokio::time::timeout(
                    limit,
                    perform(&attempt, &reader, &executor, &check, prior),
                )
                .await
                .unwrap_or_else(|_| Completion {
                    error: Some(AutomationRefusal::TimeLimit),
                    ..Default::default()
                });
                let op = Operation::Finish {
                    area: c.area,
                    id: c.id,
                    run: attempt.run.id,
                    revision: c.revision,
                    outcome: Box::new(outcome),
                    elapsed_ms: started
                        .elapsed()
                        .as_millis()
                        .min(u128::from(MAX_RUN_SECONDS) * 1000)
                        as u64,
                    now: now(),
                };
                match operation(&store, profile, op).await {
                    Ok(Response::Settled {
                        inbox,
                        notify_result,
                    }) => changed(inbox, notify_result.then_some(&attempt.automation)),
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
