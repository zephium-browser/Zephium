use super::*;

impl Worker<'_> {
    pub(super) fn completion(
        &self,
        scope: Scope,
        id: ResourceId,
        card: CardId,
    ) -> Result<(Task, String), Error> {
        let task = self.task(scope, id).or_else(|_| {
            self.task(
                Scope {
                    workspace: None,
                    ..scope
                },
                id,
            )
        })?;
        let View::Resource(resource) = self.read(scope, Query::Resource(id))? else {
            return Err(Error::Missing);
        };
        if task.context.owner != Owner::Person
            || task.run
            || task.review
            || task.repeat.is_some()
            || task.state.closed()
            || task.context.watch.is_some()
            || (!task.context.cards.is_empty() && !task.context.cards.contains(&card))
        {
            return Err(Error::Conflict);
        }
        Ok((task, resource.revision))
    }

    pub(super) fn update_plan(
        &mut self,
        mut row: Watching,
        mut task: Task,
        ask: WatchAsk,
        base: Revision,
    ) -> Result<Operation, Error> {
        let plan = row.plan.as_mut().ok_or(Error::Invalid)?;
        let mut remove = false;
        if plan.remote.as_ref().is_some_and(|r| r.removing) {
            return Err(Error::Conflict);
        }
        match ask {
            WatchAsk::Edit(_, options) => {
                let old = &plan.options;
                if options.card != old.card
                    || options.at != old.at
                    || options.account != old.account
                    || options.complete != old.complete
                    || options.until.is_some_and(|t| t <= self.now)
                {
                    return Err(Error::Invalid);
                }
                let target = options.target().ok_or(Error::Invalid)?;
                let reset = options.words != old.words || options.signed != old.signed;
                if reset {
                    row.history.clear();
                    row.last_look_ms = None;
                    plan.muted = false;
                    plan.lines.clear();
                    plan.mark = None;
                }
                row.target = target;
                row.minutes = options.minutes;
                row.signed_in = options.signed;
                row.next_ms = self.now;
                row.paused = false;
                plan.options = *options;
                if let Some(r) = &mut plan.remote {
                    r.reset |= reset;
                    r.dirty = true;
                }
            }
            WatchAsk::Pause(_, pause) => {
                if !pause && plan.options.until.is_some_and(|at| at <= self.now) {
                    return Err(Error::Invalid);
                }
                row.paused = pause;
                if let Some(r) = &mut plan.remote {
                    r.dirty = true;
                    row.next_ms = self.now;
                }
            }
            WatchAsk::Stop(_) => {
                if let Some(r) = &mut plan.remote {
                    r.removing = true;
                    row.paused = true;
                    row.next_ms = self.now;
                    plan.findings.clear();
                    row.history.clear();
                } else {
                    remove = true
                }
            }
            WatchAsk::UndoSeen(_, id) => {
                let f = plan
                    .findings
                    .iter_mut()
                    .find(|f| f.id == id && f.seen && f.task.is_none())
                    .ok_or(Error::Conflict)?;
                f.seen = false;
                // Restore the local inbox even if the server already received its receipt.
                if let Some(remote) = &mut plan.remote {
                    remote.feedback.retain(|(key, muted)| *muted || *key != id);
                }
            }
            WatchAsk::Seen(_, id, ignore) => {
                let f = plan
                    .findings
                    .iter_mut()
                    .find(|f| f.id == id)
                    .ok_or(Error::Missing)?;
                f.seen = true;
                plan.muted |= ignore;
                if let Some(r) = &mut plan.remote {
                    if r.feedback.len() >= HISTORY {
                        return Err(Error::Capacity);
                    }
                    r.feedback.push((id, ignore));
                    row.next_ms = self.now;
                }
            }
            WatchAsk::MakeTask(_, id) => {
                let f = plan
                    .findings
                    .iter_mut()
                    .find(|f| f.id == id)
                    .ok_or(Error::Missing)?;
                if f.task.is_some() {
                    return Err(Error::Conflict);
                }
                task.id = ResourceId::generate();
                f.task = Some(task.id);
                if !f.seen
                    && let Some(remote) = &mut plan.remote
                {
                    if remote.feedback.len() >= HISTORY {
                        return Err(Error::Capacity);
                    }
                    remote.feedback.push((id, false));
                    row.next_ms = self.now;
                }
                f.seen = true;
                task.title = worker::short(&format!("Review {}", f.after));
                task.notes = evidence(f, &plan.options.at.url);
                task.context.source = Some(plan.options.at.clone());
                if self.card(row.scope, plan.options.card).is_ok() {
                    task.context.cards = vec![plan.options.card];
                }
                task.state = TaskState::Inbox;
                let scope = row.scope;
                row.key.generation = ResourceId::generate();
                let watch = row.key.task;
                self.records.tasks.entry(watch).or_default().watching = Some(row);
                return self.apply(scope, base, Intent::SaveTask(Box::new(task)));
            }
            _ => return Err(Error::Invalid),
        }
        row.key.generation = ResourceId::generate();
        self.commit_plan(row, task, base, remove)
    }
    fn commit_plan(
        &mut self,
        row: Watching,
        mut task: Task,
        base: Revision,
        remove: bool,
    ) -> Result<Operation, Error> {
        let scope = row.scope;
        if remove {
            task.state = TaskState::Cancelled;
        } else if !row.valid(scope.profile, task.id) {
            return Err(Error::Invalid);
        }
        self.records.tasks.entry(task.id).or_default().watching = (!remove).then_some(row);
        self.apply(scope, base, Intent::SaveTask(Box::new(task)))
    }

    pub(super) fn finish_plan(
        &mut self,
        mut row: Watching,
        task: Task,
        reading: Result<Reading, Problem>,
    ) -> Result<(), Error> {
        let scope = row.scope;
        let mut base = self
            .snapshot(Scope {
                workspace: None,
                ..scope
            })?
            .revision;
        let mut remove = false;
        let mut hit = false;
        match reading {
            Ok(Reading::Sync(sync)) if row.remote().is_some() => {
                remove = sync.deleted;
                row.last_error = sync.problem;
                row.failures = 0;
                if let Some(sample) = sync.last {
                    row.last_look_ms = Some(sample.captured_ms);
                    row.history = vec![sample];
                }
                let plan = row.plan.as_mut().ok_or(Error::Invalid)?;
                plan.remote = Some(sync.remote);
                for f in sync.findings {
                    hit |= plan.add(f)?;
                }
                let next = plan
                    .remote
                    .as_ref()
                    .and_then(|r| r.next)
                    .unwrap_or(self.now);
                let wait = next
                    .saturating_sub(self.now)
                    .saturating_add(60_000)
                    .clamp(300_000, 3_600_000);
                row.next_ms = self.now.saturating_add(if sync.more { 5000 } else { wait });
                if !sync.more && row.ended(self.now) {
                    row.paused = true;
                }
            }
            Err(problem) if row.remote().is_some() => {
                row.failures = row.failures.saturating_add(1);
                row.last_error = Some(problem.words().into());
                row.next_ms = self.now.saturating_add(60_000 << row.failures.min(5));
            }
            _ if row.remote().is_some() => return Err(Error::Invalid),
            _ if row.ended(self.now) => row.paused = true,
            reading => {
                let reading = match reading {
                    Ok(Reading::Passages(lines)) => row.excerpt(lines),
                    other => other,
                };
                let before = row.last_value().map(|s| s.value.clone());
                let sample = reading.and_then(|r| row.sample(self.now, r));
                let edge = row.record(self.now, sample);
                let plan = row.plan.as_mut().ok_or(Error::Invalid)?;
                if let Some(until) = plan.options.until {
                    row.next_ms = row.next_ms.min(until);
                }
                if let Some(last) = row.history.last()
                    && row.last_error.is_none()
                    && before.is_some()
                    && (edge
                        || last.matched && Rule::parse(&plan.options.words) == Some(Rule::Change))
                {
                    hit = plan.add(Finding {
                        id: ResourceId::generate().to_string(),
                        before,
                        after: last.value.clone(),
                        at: self.now,
                        seen: false,
                        task: None,
                    })?;
                }
            }
        }
        let plan = row.plan.as_mut().ok_or(Error::Invalid)?;
        if hit
            && scope.workspace.is_some()
            && let Some(f) = plan.findings.iter().rev().find(|f| !f.seen)
        {
            self.store.record_fact(
                scope,
                WorkFact {
                    source: Proof::Watch(task.id),
                    doer: None,
                    at_ms: f.at,
                    state: WorkState::NeedsYou,
                    line: format!("{} · {}", task.title, f.after)
                        .chars()
                        .take(240)
                        .collect(),
                },
            )?;
        }
        if hit && let Some(id) = plan.options.complete {
            if let Ok((mut bound, version)) = self.completion(scope, id, plan.options.card)
                && Some(&version) == plan.task_revision.as_ref()
                && let Some(f) = plan.findings.iter().rev().find(|f| !f.seen)
            {
                let note = evidence(f, &plan.options.at.url);
                if bound.notes.len() + note.len() < 8192 {
                    bound.notes.push('\n');
                    bound.notes.push_str(&note);
                    bound.complete(self.day);
                    plan.options.complete = None;
                    plan.task_revision = None;
                    base = self
                        .apply(
                            Scope {
                                workspace: bound.context.workspace,
                                ..scope
                            },
                            base,
                            Intent::SaveTask(Box::new(bound)),
                        )?
                        .revision;
                } else {
                    row.last_error =
                        Some("The task notes are full. Review the finding here.".into());
                }
            } else {
                row.last_error = Some("The task changed. Review the finding here.".into());
            }
            row.paused = true;
            if let Some(r) = &mut plan.remote {
                r.dirty = true;
                row.next_ms = self.now;
            }
        }
        if remove {
            self.commit_plan(row, task, base, true)?;
        } else {
            // The profile status feed refreshes the window after a look. A
            // sample alone must not create a new revision of a person's work.
            if !row.valid(scope.profile, task.id) {
                return Err(Error::Invalid);
            }
            self.records.tasks.entry(task.id).or_default().watching = Some(row);
        }
        Ok(())
    }
}
fn evidence(f: &Finding, url: &str) -> String {
    format!(
        "{} → {} · {}\n{}",
        f.before.as_deref().unwrap_or("No previous value"),
        f.after,
        timestamp(f.at).unwrap_or_default(),
        url
    )
}
