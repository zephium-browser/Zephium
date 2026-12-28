//! Only the profile clock starts a scheduled workflow.
mod work;
use super::{
    runs::Book,
    workflows::{Clock, Decision, Jobs, Pause, Progress, Run, Workflows},
    Profile,
};
use crate::contract::Refusal;
use crate::{door::Product, moments};
use std::{
    collections::HashMap,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
};
use tokio::sync::watch;
use zephium_core::{ports::engine::Partition, product::*};
use zephium_engine::WebviewEngine;

#[derive(Clone)]
pub enum WorkflowAsk {
    Start(Arc<Workflow>),
    Stop(ResourceId),
    Decide(ResourceId, ResourceId, Choice),
}
#[derive(Clone, Copy)]
pub enum Choice {
    AllowOnce,
    Handled,
    Cancel,
}

#[derive(Clone)]
pub struct WorkflowView {
    pub scope: Scope,
    pub token: ResourceId,
    pub workflow: ResourceId,
    pub command: String,
    pub index: Option<usize>,
    pub question: Option<(ResourceId, Step)>,
    pub live: bool,
    pub failed: Option<super::workflows::Error>,
    pub scheduled: bool,
}
struct Active {
    run: Option<ResourceId>,
    scope: Scope,
    token: ResourceId,
    stop: watch::Sender<bool>,
    waiting: Option<(ResourceId, Pause)>,
}
#[derive(Default)]
pub(super) struct Playback(Mutex<Option<Active>>);
impl Playback {
    pub(super) fn answer(&self, scope: Scope, ask: WorkflowAsk) -> Result<(), Refusal> {
        let mut active = self.0.lock().map_err(|_| Refusal::Busy)?;
        let current = active
            .as_mut()
            .filter(|a| a.scope == scope)
            .ok_or(Refusal::Stale)?;
        match ask {
            WorkflowAsk::Stop(token) if token == current.token => {
                current.stop.send_replace(true);
                Ok(())
            }
            WorkflowAsk::Decide(token, id, choice) if token == current.token => {
                let Some((q, pause)) = current.waiting.as_ref() else {
                    return Err(Refusal::Stale);
                };
                if *q != id {
                    return Err(Refusal::Stale);
                }
                let answer = match choice {
                    Choice::AllowOnce if matches!(pause.step, Step::Action { .. }) => {
                        Decision::AllowOnce
                    }
                    Choice::Handled => Decision::HandledByPerson,
                    Choice::Cancel => Decision::Cancel,
                    _ => return Err(Refusal::Invalid),
                };
                let (_, pause) = current.waiting.take().ok_or(Refusal::Stale)?;
                pause.reply.send(answer).map_err(|_| Refusal::Stale)
            }
            _ => Err(Refusal::Stale),
        }
    }
}

impl Book {
    fn publish_flow(&self, row: WorkflowView) {
        self.views.send_modify(|old| {
            let next = Arc::make_mut(old);
            next.revision = next.revision.wrapping_add(1);
            next.workflow = Some(Arc::new(row));
        })
    }
    pub(super) fn play(
        self: &Arc<Self>,
        host: Workflows,
        flow: Workflow,
        scheduled: bool,
    ) -> Result<(), Refusal> {
        let mut active = self.playback.0.lock().map_err(|_| Refusal::Busy)?;
        if active.is_some() {
            return Err(Refusal::Busy);
        }
        let scope = host.scope;
        let token = ResourceId::generate();
        let mut row = WorkflowView {
            scope,
            token,
            workflow: flow.id,
            command: flow.command.clone(),
            index: None,
            question: None,
            live: true,
            failed: None,
            scheduled,
        };
        let book = self.clone();
        let (send, recv) = tokio::sync::oneshot::channel::<Run>();
        let initial = row.clone();
        host.jobs
            .spawn(async move {
                let Ok(mut run) = recv.await else { return };
                loop {
                    row.question = None;
                    let event = run.events.recv().await;
                    let Ok(mut locked) = book.playback.0.lock() else {
                        return;
                    };
                    let Some(a) = locked.as_mut().filter(|a| a.token == token) else {
                        return;
                    };
                    a.waiting = None;
                    match event {
                        Some(Progress::Step { index, run, .. }) => {
                            a.run = Some(run);
                            row.index = Some(index)
                        }
                        Some(Progress::Waiting(pause)) => {
                            a.run = Some(pause.run);
                            let id = ResourceId::generate();
                            row.question = Some((id, pause.step.clone()));
                            a.waiting = Some((id, pause));
                        }
                        terminal => {
                            row.live = false;
                            row.failed = match terminal {
                                Some(Progress::Failed { why, .. }) => Some(why),
                                None => Some(super::workflows::Error::Unavailable),
                                _ => None,
                            };
                            *locked = None;
                            book.publish_flow(row);
                            return;
                        }
                    }
                    book.publish_flow(row.clone());
                }
            })
            .map_err(|_| Refusal::Busy)?;
        let run = host.run_reviewed(flow).map_err(|_| Refusal::Busy)?;
        *active = Some(Active {
            run: None,
            scope,
            token,
            stop: run.cancellation(),
            waiting: None,
        });
        self.publish_flow(initial);
        send.send(run).map_err(|_| Refusal::Busy)
    }
}

struct Schedules {
    service: Product,
    partition: Partition,
    jobs: Arc<Jobs>,
    engine: Arc<WebviewEngine>,
    book: Arc<Book>,
    ready: Arc<AtomicBool>,
}
pub(super) fn start(
    profile: &Profile,
    engine: Arc<WebviewEngine>,
    ready: Arc<AtomicBool>,
    outside: Option<super::outside::Outside>,
) -> tokio::task::JoinHandle<()> {
    let schedules = Schedules {
        service: profile.product(),
        partition: profile.partition,
        jobs: profile.jobs.clone(),
        engine,
        book: profile.runs.clone(),
        ready,
    };
    tokio::spawn(async move {
        tokio::join!(schedules.run(), schedules.assignments(outside));
    })
}

impl Schedules {
    async fn run(&self) {
        let mut last_seen = HashMap::new();
        use tokio::sync::broadcast::error::RecvError;
        let mut stop = self.jobs.stopping.subscribe();
        let mut changes = self.service.subscribe();
        let mut clock = moments::clock();
        let mut due = Some(0);
        let mut dirty = true;
        let mut schedules = Vec::new();
        loop {
            tokio::select! {
                biased;
                _ = stop.wait_for(|b| *b) => break,
                _ = moments::until(due.unwrap_or_default()), if due.is_some() => {}
                // What was missed is caught up with, and the next time can be another.
                _ = clock.changed() => {}
                op = changes.recv() => {
                    match op {
                        Ok(op) => dirty |= op.changes.iter().any(|c| {
                            matches!(c, Change::Workflow(_) | Change::Space(_))
                        }),
                        Err(RecvError::Lagged(_)) => dirty = true,
                        Err(RecvError::Closed) => break,
                    }
                    if dirty {
                        // Changes come in groups.
                        let soon = moments::now_ms() + 1000;
                        due = Some(due.map_or(soon, |at| at.min(soon)));
                    }
                    continue;
                }
            }
            due = Some(moments::now_ms() + AGAIN_MS);
            if dirty {
                let Ok(next) = self.list().await else {
                    continue;
                };
                schedules = next;
                dirty = false;
                last_seen.retain(|id, _| schedules.iter().any(|(_, key, _)| key == id));
            }
            if schedules.is_empty() {
                due = None;
            } else if self.ready.load(Ordering::Acquire)
                && let Ok(Ok(now)) = tokio::task::spawn_blocking(Clock::local_minute).await
            {
                due = schedules
                    .iter()
                    .filter_map(|(_, _, schedule)| following(schedule, now))
                    .min()
                    .and_then(|(day, minute)| moments::local_ms(day, minute));
                for (scope, id, schedule) in &schedules {
                    let last = last_seen.get(id).copied();
                    if last.is_some_and(|t| t >= now) {
                        continue;
                    }
                    if let Some(when) = occurrence(schedule, last, now)
                        && self.start(*scope, *id, schedule, when).await.is_err()
                    {
                        // Keep the occurrence due across midnight if another workflow owns the slot.
                        if let Some(yesterday) = now.0.add_days(-1) {
                            last_seen.entry(*id).or_insert((yesterday, 1439));
                        }
                        let again = moments::now_ms() + AGAIN_MS;
                        due = Some(due.map_or(again, |at| at.min(again)));
                        continue;
                    }
                    last_seen.insert(*id, now);
                }
            }
        }
    }
    async fn list(&self) -> Result<Vec<(Scope, ResourceId, Schedule)>, Error> {
        let mut scope = Scope {
            profile: self.partition.profile(),
            space: SpaceId::generate(),
            workspace: None,
        };
        let mut out = Vec::new();
        for space in self.service.snapshot(scope).await?.spaces {
            scope.space = space.id;
            let View::Workflows(flows) = self.service.read(scope, Query::Workflows).await? else {
                return Err(Error::Unavailable);
            };
            out.extend(
                flows
                    .into_iter()
                    .filter_map(|flow| Some((scope, flow.id, flow.schedule?))),
            );
        }
        Ok(out)
    }
    async fn start(
        &self,
        scope: Scope,
        id: ResourceId,
        schedule: &Schedule,
        (day, minute): (Date, u16),
    ) -> Result<(), Error> {
        if !self.jobs.enabled(false) || self.book.playback.0.lock().is_ok_and(|a| a.is_some()) {
            return Err(Error::Capacity);
        }
        let View::Workflow(detail) = self.service.read(scope, Query::Workflow(id)).await? else {
            return Err(Error::Missing);
        };
        if detail.workflow.schedule.as_ref() != Some(schedule) {
            return Err(Error::Conflict);
        }
        let place = self
            .destination(scope, detail.runs.first().copied())
            .await?;
        let host = Workflows::new(
            self.partition,
            self.service.clone(),
            self.jobs.clone(),
            self.engine.clone(),
            place,
            None,
        )
        .map_err(|_| Error::Unavailable)?;
        let rev = self.service.snapshot(scope).await?.revision;
        let claim = self
            .service
            .edit(
                place,
                rev,
                zephium_product::CanvasEdit::ClaimWorkflow {
                    workflow: detail.workflow.clone(),
                    day,
                    minute,
                },
            )
            .await?;
        if claim.changes.is_empty() {
            return Ok(());
        }
        self.book
            .play(host, detail.workflow, true)
            .map_err(|_| Error::Capacity)
    }
    async fn destination(&self, mut scope: Scope, run: Option<ResourceId>) -> Result<Scope, Error> {
        let snapshot = self.service.snapshot(scope).await?;
        if let Some(run) = run
            && let View::Task(task) = self.service.read(scope, Query::Task(run)).await?
            && let Some(ws) = task.context.workspace
            && snapshot
                .active
                .iter()
                .any(|w| w.id == ws && w.day.is_none())
        {
            scope.workspace = Some(ws);
            return Ok(scope);
        }
        scope.workspace = self
            .service
            .submit(scope, snapshot.revision, Intent::Today)
            .await?
            .workspace;
        Ok(scope)
    }
}
/// How soon a schedule that could not start is tried again.
const AGAIN_MS: i64 = 30_000;

/// The first time after this minute.
fn following(schedule: &Schedule, now: (Date, u16)) -> Option<(Date, u16)> {
    let minute = u16::from(schedule.hour) * 60 + u16::from(schedule.minute);
    (0..=7)
        .filter_map(|days| now.0.add_days(days))
        .map(|day| (day, minute))
        .find(|&at| at > now && Clock::due_since(schedule, None, at))
}
fn occurrence(
    schedule: &Schedule,
    last: Option<(Date, u16)>,
    now: (Date, u16),
) -> Option<(Date, u16)> {
    if !Clock::due_since(schedule, last, now) {
        return None;
    }
    let minute = u16::from(schedule.hour) * 60 + u16::from(schedule.minute);
    (0..=7)
        .filter_map(|days| now.0.add_days(-days))
        .map(|day| (day, minute))
        .find(|&at| at <= now && Clock::due_since(schedule, None, at))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn one_catch_up_after_sleep_even_across_a_week() {
        let monday = Date::new(2026, 12, 14).unwrap();
        let schedule = Schedule {
            hour: 8,
            minute: 0,
            weekdays: vec![1, 3, 5],
        };
        assert_eq!(following(&schedule, (monday, 479)), Some((monday, 480)));
        assert_eq!(
            following(&schedule, (monday, 480)),
            Some((monday.add_days(2).unwrap(), 480))
        );
        let once = Schedule {
            weekdays: vec![1],
            ..schedule.clone()
        };
        assert_eq!(
            following(&once, (monday, 480)),
            Some((monday.add_days(7).unwrap(), 480))
        );
        let wake = (monday.add_days(8).unwrap(), 5);
        assert_eq!(
            occurrence(&schedule, Some((monday, 479)), wake),
            Some((monday.add_days(7).unwrap(), 480))
        );
        assert!(Clock::due_since(&schedule, Some((monday, 479)), wake));
        assert!(!Clock::due_since(&schedule, Some(wake), wake));
        assert!(!Clock::due_since(&schedule, None, wake));
        assert!(!Clock::due_since(&schedule, Some(wake), (monday, 490)));
        assert!(Clock::due_since(
            &schedule,
            Some(wake),
            (monday.add_days(9).unwrap(), 480)
        ));
    }
}
