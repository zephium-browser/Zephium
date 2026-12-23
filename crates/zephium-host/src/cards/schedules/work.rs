use super::*;
use crate::cards::{
    outside::Outside,
    runs::{Key, Request, RunAsk},
};

impl Schedules {
    pub(super) async fn assignments(&self, outside: Option<Outside>) {
        let mut stop = self.jobs.stopping.subscribe();
        let mut changes = self.service.subscribe();
        use tokio::time::Instant;
        let mut deadline = Some(Instant::now());
        loop {
            tokio::select! {
                biased;
                _=stop.wait_for(|b|*b)=>break,
                _=tokio::time::sleep_until(deadline.unwrap_or_else(Instant::now)),if deadline.is_some()=>{},
                event=changes.recv()=>match event{
                    Ok(op) if !op.changes.iter().any(|c|matches!(c,Change::Task(_)|Change::Space(_)|Change::Workflow(_)))=>continue,
                    Err(tokio::sync::broadcast::error::RecvError::Closed)=>break,
                    _=>{}
                }
            }
            deadline = Some(Instant::now() + Duration::from_secs(2));
            if !self.ready.load(Ordering::Acquire) {
                continue;
            }
            let Ok(queue) = self.service.queue().await else {
                continue;
            };
            if !queue.stop.is_empty() {
                for row in queue.stop {
                    if self.reclaim(&row, outside.as_ref()).await
                        && self.service.stopped(row.run).await.is_ok()
                    {
                        deadline = Some(Instant::now());
                    }
                }
                continue;
            }
            if let Some(job) = queue.next {
                let (scope, token) = (job.scope, job.token);
                match self.launch(job, outside.as_ref()).await {
                    Ok(()) => {}
                    Err(Refusal::Busy) => continue,
                    Err(e) => {
                        let why = match e {
                            Refusal::Off => "The agent is turned off",
                            Refusal::SignIn => "Sign in to start this task",
                            Refusal::NotSetUp => "Set up the agent to start this task",
                            Refusal::Said(s) => s,
                            _ => "Could not start this task",
                        };
                        let _ = self
                            .service
                            .report(scope, Drive::Failed(token, why.into()))
                            .await;
                    }
                }
            } else {
                deadline = queue.wake_ms.map(|t| {
                    let now = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .unwrap_or_default()
                        .as_millis() as i64;
                    Instant::now()
                        + Duration::from_millis(t.saturating_sub(now).clamp(100, 30000) as u64)
                });
            }
        }
    }

    async fn launch(&self, job: Dispatch, outside: Option<&Outside>) -> Result<(), Refusal> {
        let scope = job.scope;
        if !self.jobs.enabled(false) {
            return Err(Refusal::Off);
        }
        match job.item.assignment.doer {
            Doer::Zephium => {
                let request = Request {
                    words: job.item.title,
                    typed: false,
                    selected: vec![],
                    beside: false,
                    workspace: true,
                    workflows: vec![],
                };
                let base = self
                    .service
                    .snapshot(scope)
                    .await
                    .map_err(|_| Refusal::Stale)?
                    .revision;
                self.book
                    .clone()
                    .apply_for(scope, Some(base), RunAsk::Start(request), Some(job.token))
                    .await
                    .map(|_| ())
            }
            Doer::Workflow(id) => {
                let View::Workflow(detail) = self
                    .service
                    .read(scope, Query::Workflow(id))
                    .await
                    .map_err(|_| Refusal::Stale)?
                else {
                    return Err(Refusal::Stale);
                };
                let host = Workflows::new(
                    self.partition,
                    self.service.assigned(job.token),
                    self.jobs.clone(),
                    self.engine.clone(),
                    scope,
                    None,
                )
                .map_err(|_| Refusal::Busy)?;
                self.book.play(host, detail.workflow, false)
            }
            Doer::Coding { .. } => {
                if !self.jobs.guests() {
                    return Err(Refusal::Said("Outside agents are turned off in Settings"));
                }
                let outside = outside.ok_or(Refusal::NotSetUp)?;
                outside
                    .assigned(job)
                    .await
                    .map(|_| ())
                    .map_err(|e| match e {
                        Error::Capacity => Refusal::Busy,
                        Error::Conflict => {
                            Refusal::Said("There may be a key in its notes. Leave them out")
                        }
                        Error::Invalid => Refusal::Said("Check the agent and its working folder"),
                        _ => Refusal::Said("The coding agent could not start"),
                    })
            }
            _ => Err(Refusal::Invalid),
        }
    }

    async fn reclaim(&self, row: &StopWork, outside: Option<&Outside>) -> bool {
        let Scope {
            profile,
            space,
            workspace: Some(workspace),
        } = row.scope
        else {
            return true;
        };
        if row.workflow.is_some() {
            if let Ok(active) = self.book.playback.0.lock()
                && let Some(a) = active.as_ref()
                && a.scope == row.scope
            {
                if a.run.is_none() {
                    return false;
                }
                if a.run == Some(row.run) {
                    a.stop.send_replace(true);
                }
            }
            return true;
        }
        let key = Key {
            profile,
            space,
            workspace,
            run: row.run,
        };
        match self
            .book
            .clone()
            .apply(row.scope, None, RunAsk::Stop(key))
            .await
        {
            Ok(_) => true,
            Err(Refusal::Busy) => false,
            _ => match outside {
                Some(host) => matches!(host.reclaim(row.run).await, Ok(()) | Err(Error::Missing)),
                None => true,
            },
        }
    }
}
