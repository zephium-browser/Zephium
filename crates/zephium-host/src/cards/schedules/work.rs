use super::*;
use crate::cards::{
    outside::{handed, Outside},
    runs::{Key, Request, RunAsk, Selection},
};
use std::collections::HashSet;
use zephium_core::work::context::MAX_CONTEXT_ITEMS;
use zephium_product::outside::{Message, Selected};

struct Brief {
    words: String,
    before: Vec<String>,
    cards: Vec<(CardId, Revision)>,
    revision: Revision,
}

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

    /// What a task brings to whoever does it: what they wrote about it, the
    /// cards that belong to it, and what the steps before it came to.
    async fn brief(&self, job: &Dispatch) -> Result<Brief, Refusal> {
        let stale = |_| Refusal::Stale;
        let task = async |id| match self.service.read(job.scope, Query::TaskDetail(id)).await {
            Ok(View::Task(task)) => Some(task),
            _ => None,
        };
        let own = task(job.item.task).await.ok_or(Refusal::Stale)?;
        // The person saw what goes to another agent, and left out what they wished.
        let without = &job.item.assignment.without;
        let another = matches!(job.item.assignment.doer, Doer::Coding { .. });
        let mut words = own.title.clone();
        if another {
            words = handed::words(&own, without);
        } else if !own.notes.trim().is_empty() {
            words.push_str("\n\n");
            words.push_str(own.notes.trim());
        }
        let mut before = vec![];
        if another {
            before.extend(handed::noted(&own, without));
        } else if let Some(from) = own.context.source.as_ref().filter(|p| !p.quote.is_empty()) {
            before.push(format!("Noted from {}: “{}”", from.url, from.quote));
        }
        let snapshot = self.service.snapshot(job.scope).await.map_err(stale)?;
        let canvas = snapshot.canvas.ok_or(Refusal::Stale)?;
        let mut cards = own.context.cards.clone();
        let done = match self.service.work(job.scope, WorkRead::Plan).await {
            Ok(WorkView::Plan(page, _)) => page.rows,
            _ => vec![],
        };
        let told = !without.contains(&Along::Before);
        let earlier = |s: &&WorkItem| told && job.item.after.contains(&s.task);
        for step in done.iter().filter(earlier) {
            let notes = task(step.task).await;
            cards.extend(notes.iter().flat_map(|t| t.context.cards.clone()));
            let notes = notes.map(|t| t.notes.trim().to_owned()).unwrap_or_default();
            let said = [step.line.trim(), &notes].join(" ");
            before.push(format!("“{}”: {}", step.title, said.trim()));
            // What it made stands on the canvas under its own name.
            let run = step.run.map(CardKind::AgentSession);
            let run = canvas.cards.iter().find(|c| Some(&c.kind) == run.as_ref());
            let made = |c: &&Card| {
                run.is_some_and(|run| c.origin == Origin::Agent(run.id))
                    && !matches!(c.kind, CardKind::Page(_) | CardKind::Search(_))
            };
            cards.extend(canvas.cards.iter().filter(made).map(|c| c.id));
        }
        for line in &mut before {
            *line = line.chars().take(320).collect();
        }
        before.retain(|line| !zephium_agents::contains_recognized_secret(line));
        before.truncate(MAX_CONTEXT_ITEMS);
        let mut seen = HashSet::new();
        let cards = cards
            .into_iter()
            .filter(|id| seen.insert(*id) && !without.contains(&Along::Card(*id)))
            .filter_map(|id| canvas.cards.iter().find(|c| c.id == id))
            .map(|c| (c.id, c.changed))
            .take(MAX_CONTEXT_ITEMS)
            .collect();
        Ok(Brief {
            words,
            before,
            cards,
            revision: snapshot.revision,
        })
    }

    async fn launch(&self, job: Dispatch, outside: Option<&Outside>) -> Result<(), Refusal> {
        let scope = job.scope;
        if !self.jobs.enabled(false) {
            return Err(Refusal::Off);
        }
        match job.item.assignment.doer {
            Doer::Zephium => {
                let brief = self.brief(&job).await?;
                let selected = brief.cards.into_iter();
                let selected = selected.map(|(card, changed)| Selection {
                    card,
                    changed,
                    quote: None,
                });
                let request = Request {
                    words: brief.words,
                    typed: false,
                    selected: selected.collect(),
                    beside: false,
                    workspace: true,
                    workflows: vec![],
                    before: brief.before,
                };
                let base = brief.revision;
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
                // The person pressed for this one task and saw what goes along.
                // Letting agents in from outside is another matter: this one
                // gets nothing by which it could reach the workspace.
                let outside = outside.ok_or(Refusal::NotSetUp)?;
                let brief = self.brief(&job).await?;
                let selected = brief.cards.into_iter();
                let selected = selected.map(|(card, changed)| Selected {
                    card,
                    changed,
                    quote: None,
                });
                let given = Message {
                    words: brief.words,
                    before: brief.before,
                    selected: selected.collect(),
                    ..Default::default()
                };
                outside
                    .assigned(job, given)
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
