use super::*;

impl Worker<'_> {
    fn check_space(&self, scope: Scope) -> Result<(), Error> {
        if scope.profile != self.records.profile || !self.watches_allowed {
            return Err(Error::Invalid);
        }
        if let Some(id) = scope.workspace
            && !matches!(self.read(scope,Query::Workspace(id))?, View::Workspace(w) if w.space==scope.space)
        {
            return Err(Error::Missing);
        }
        Ok(())
    }

    pub(crate) fn prepare_watch(
        &self,
        scope: Scope,
        start: &Start,
    ) -> Result<(Watching, String), Error> {
        self.check_space(scope)?;
        let minutes = start.minutes.unwrap_or(HOURLY);
        if minutes < 10 || scope.workspace.is_none() || !start.target.valid() {
            return Err(Error::Invalid);
        }
        if self
            .records
            .tasks
            .values()
            .filter_map(|d| d.watching.as_ref())
            .filter(|w| self.current_watch(w.key).is_ok())
            .count()
            >= MAX_WATCHES
        {
            return Err(Error::Capacity);
        }
        let card = self.card(scope, start.card)?;
        if card.changed != start.changed {
            return Err(Error::Conflict);
        }
        let mut row = Watching::new(
            scope,
            ResourceId::generate(),
            start.target.clone(),
            minutes,
            self.now,
        );
        let mut title = card.title;
        let address = match card.kind {
            CardKind::Page(page) => {
                let View::Page { url, .. } = self.read(scope, Query::Page(page))? else {
                    return Err(Error::Missing);
                };
                url
            }
            CardKind::Piece(id) => {
                let View::Workflows(flows) = self.read(scope, Query::Workflows)? else {
                    return Err(Error::Missing);
                };
                flows
                    .into_iter()
                    .flat_map(|f| f.collects)
                    .find(|c| c.id == id)
                    .ok_or(Error::Missing)?
                    .at
                    .url
            }
            CardKind::Search(id) => {
                let View::Search {
                    query,
                    results: Some(body),
                } = self.read(scope, Query::Search(id))?
                else {
                    return Err(Error::Missing);
                };
                if !safe(&query, 2048) {
                    return Err(Error::Invalid);
                }
                let subject = Subject::restore(&query, &body).map_err(|_| Error::Invalid)?;
                row.request = Some(subject.request().clone());
                match &start.target {
                    Target::Search { query: expected } if expected == &query => {
                        row.seen = results(&subject, true).map(|(key, _)| key).collect();
                        return Ok((row, format!("New results for {}", short(&query))));
                    }
                    Target::Price { url, .. } => {
                        let hit = subject.at_address(url).ok_or(Error::Missing)?;
                        title = hit.first.item.title.clone();
                        url.clone()
                    }
                    _ => return Err(Error::Invalid),
                }
            }
            _ => return Err(Error::Invalid),
        };
        let title = match &start.target {
            Target::Place(w) if w.at.url == address && address.starts_with("https://") => {
                format!("Watching {}", short(&title))
            }
            Target::Price { url, product, .. } if *url == address => {
                format!("Price of {}", short(product.as_ref().unwrap_or(&title)))
            }
            _ => return Err(Error::Invalid),
        };
        if !safe(&title, 256) {
            return Err(Error::Invalid);
        }
        Ok((row, title))
    }

    pub(crate) fn start_watch(
        &mut self,
        scope: Scope,
        start: Start,
        base: Revision,
    ) -> Result<Operation, Error> {
        let (row, title) = self.prepare_watch(scope, &start)?;
        self.save_watch(row, title, base)
    }

    fn save_watch(
        &mut self,
        row: Watching,
        title: String,
        base: Revision,
    ) -> Result<Operation, Error> {
        let scope = row.scope;
        let id = row.key.task;
        let task = Task {
            id,
            title,
            notes: String::new(),
            due: None,
            due_time: None,
            deadline: None,
            repeat: None,
            project: None,
            plan: Default::default(),
            state: TaskState::Waiting,
            run: false,
            review: false,
            context: TaskContext {
                owner: Owner::Person,
                workspace: scope.workspace,
                cards: vec![],
                source: None,
                watch: None,
            },
        };
        let op = self.apply(scope, base, Intent::SaveTask(Box::new(task)))?;
        self.records.tasks.entry(id).or_default().watching = Some(row);
        Ok(op)
    }

    fn change_watch(&mut self, scope: Scope, ask: WatchAsk) -> Result<Operation, Error> {
        self.check_space(scope)?;
        let revision = self
            .snapshot(Scope {
                workspace: None,
                ..scope
            })?
            .revision;
        let key = match ask {
            WatchAsk::Start(start) => return self.start_watch(scope, start, revision),
            WatchAsk::Pin(changed, options) => {
                let target = options.target().ok_or(Error::Invalid)?;
                if options.until.is_some_and(|t| t <= self.now) {
                    return Err(Error::Invalid);
                }
                if options.account.is_none()
                    && self
                        .records
                        .tasks
                        .values()
                        .filter_map(|t| t.watching.as_ref())
                        .filter(|w| w.remote().is_none())
                        .count()
                        >= LOCAL_LIMIT
                {
                    return Err(Error::Capacity);
                }
                let task_revision = options
                    .complete
                    .map(|id| {
                        self.completion(scope, id, options.card)
                            .map(|(_, version)| version)
                    })
                    .transpose()?;
                let (mut row, title) = self.prepare_watch(
                    scope,
                    &Start {
                        card: options.card,
                        changed,
                        target,
                        minutes: Some(options.minutes),
                    },
                )?;
                row.next_ms = self.now;
                row.signed_in = options.signed;
                let mut plan = Plan::new(*options);
                plan.task_revision = task_revision;
                row.plan = Some(plan);
                return self.save_watch(row, title, revision);
            }
            WatchAsk::Seen(k, ..)
            | WatchAsk::UndoSeen(k, _)
            | WatchAsk::Edit(k, _)
            | WatchAsk::MakeTask(k, ..)
            | WatchAsk::Pause(k, _)
            | WatchAsk::Limit(k, _)
            | WatchAsk::Interval(k, _)
            | WatchAsk::UseSignIn(k, _)
            | WatchAsk::Stop(k) => k,
        };
        let (mut row, mut task) = self.current_watch(key)?;
        if scope.space != row.scope.space {
            return Err(Error::Missing);
        }
        if row.plan.is_some() {
            return self.update_plan(row, task, ask, revision);
        }
        let details = self
            .records
            .tasks
            .get_mut(&key.task)
            .ok_or(Error::Missing)?;
        match ask {
            WatchAsk::Pause(_, pause) => row.paused = pause,
            WatchAsk::UseSignIn(_, allow) if matches!(row.target, Target::Place(_)) => {
                row.signed_in = allow
            }
            WatchAsk::Interval(_, minutes) if minutes >= 10 => {
                row.minutes = minutes;
                if let Some(last) = row.last_look_ms {
                    row.next_ms = last.saturating_add(row.delay());
                }
            }
            WatchAsk::Limit(_, limit) => match &mut row.target {
                Target::Price { below, .. } if limit > 0 => *below = limit,
                Target::Place(w) if matches!(w.condition, Condition::Below(_)) => {
                    w.condition = Condition::Below(limit);
                    if let Some(check) = &mut details.check {
                        check.watch = w.clone();
                        task.context.watch = Some(w.clone());
                    }
                }
                _ => return Err(Error::Invalid),
            },
            WatchAsk::Stop(_) => {
                if details.check.take().is_some() {
                    task.context.watch = None;
                } else {
                    task.state = TaskState::Cancelled;
                }
                details.watching = None;
                return self.apply(row.scope, revision, Intent::SaveTask(Box::new(task)));
            }
            _ => return Err(Error::Invalid),
        }
        row.key.generation = ResourceId::generate();
        let place = row.scope;
        details.watching = Some(row);
        self.apply(place, revision, Intent::SaveTask(Box::new(task)))
    }

    fn current_watch(&self, key: Key) -> Result<(Watching, Task), Error> {
        let details = self.records.tasks.get(&key.task).ok_or(Error::Missing)?;
        let mut row = details
            .watching
            .as_ref()
            .filter(|w| w.key == key)
            .ok_or(Error::Conflict)?
            .clone();
        let View::Task(task) = self.read(row.scope, Query::Task(key.task))? else {
            return Err(Error::Missing);
        };
        if task.run
            || task.state.closed()
            || task.state == TaskState::NeedsYou
            || task.context.watch.as_ref() != details.check.as_ref().map(|c| &c.watch)
        {
            return Err(Error::Conflict);
        }
        // A running task in Today follows the day.
        row.scope.workspace = task.context.workspace;
        self.check_space(row.scope)?;
        Ok((row, *task))
    }

    // Existing accepted checks did not store their scope or a deadline.
    fn adopt_checks(&mut self) -> Result<(), Error> {
        let profile = self.records.profile;
        let old = self
            .records
            .tasks
            .values()
            .filter(|t| t.watching.is_none())
            .filter_map(|t| t.check.clone())
            .collect::<Vec<_>>();
        if old.is_empty() {
            return Ok(());
        }
        let mut scope = Scope {
            profile,
            space: SpaceId::generate(),
            workspace: None,
        };
        let spaces = self.snapshot(scope)?.spaces;
        for check in old {
            scope.workspace = None;
            let Ok(View::Task(task)) = self.read(scope, Query::Task(check.task)) else {
                continue;
            };
            if task.state.closed()
                || task.context.watch.as_ref() != Some(&check.watch)
                || !valid_place(&check.watch)
            {
                continue;
            }
            scope.workspace = task.context.workspace;
            let Some(found) = spaces.iter().find(|s| {
                scope.space = s.id;
                self.check_space(scope).is_ok() && self.task(scope, check.task).is_ok()
            }) else {
                continue;
            };
            scope.space = found.id;
            let at = self.records.tasks[&check.task].accepted_ms;
            self.records.tasks.entry(check.task).or_default().watching = Some(Watching::new(
                scope,
                check.task,
                Target::Place(check.watch),
                HOURLY,
                at,
            ));
        }
        Ok(())
    }

    pub(super) fn watches(&mut self, space: Option<SpaceId>) -> Result<Vec<Watching>, Error> {
        if !self.watches_allowed {
            return Ok(vec![]);
        }
        self.adopt_checks()?;
        let mut rows = Vec::new();
        for row in self
            .records
            .tasks
            .values()
            .filter_map(|d| d.watching.as_ref())
        {
            if space.is_some_and(|s| s != row.scope.space) || space.is_none() && !row.scheduled() {
                continue;
            }
            rows.push(row);
        }
        rows.sort_by_key(|r| (r.next_ms, r.key.task));
        let mut current = Vec::new();
        for row in rows {
            match self.current_watch(row.key) {
                Ok((row, _)) => {
                    current.push(row);
                    if space.is_none() {
                        break;
                    }
                }
                Err(Error::Conflict | Error::Missing) => continue,
                Err(error) => return Err(error),
            }
        }
        Ok(current)
    }

    pub(super) fn finish_look(
        &mut self,
        key: Key,
        deadline: i64,
        reading: Result<Reading, Problem>,
    ) -> Result<(), Error> {
        let (mut row, task) = self.current_watch(key)?;
        if !row.scheduled() || row.next_ms != deadline || self.now < deadline {
            return Err(Error::Conflict);
        }
        if row.plan.is_some() {
            return self.finish_plan(row, task, reading);
        }
        let check = self.records.tasks[&key.task].check.clone();
        let observation = match &reading {
            Ok(Reading::Place(value, _)) => Some(value.clone()),
            _ => None,
        };
        let sample = if check.as_ref().is_some_and(|check| {
            !matches!(&row.target,Target::Place(w) if w == &check.watch)
                || self.validate_check(row.scope, check).is_err()
        }) {
            Err(Problem::Changed)
        } else {
            reading.and_then(|r| row.sample(self.now, r))
        };
        let notify = row.record(self.now, sample);
        if row.scope.workspace.is_some() && (notify || row.last_error.is_some()) {
            let line = row
                .last_error
                .clone()
                .or_else(|| row.last_value().map(|s| s.value.clone()))
                .unwrap_or_default();
            self.store.record_fact(
                row.scope,
                WorkFact {
                    doer: None,
                    source: Proof::Watch(key.task),
                    state: if notify {
                        WorkState::NeedsYou
                    } else {
                        WorkState::Failed
                    },
                    at_ms: self.now,
                    line: format!("{} · {}", task.title, line)
                        .chars()
                        .take(240)
                        .collect(),
                },
            )?;
        }
        if notify && !(task.repeat.is_some() && task.due.is_some_and(|day| day > self.day)) {
            let sample = row.last_value().ok_or(Error::Invalid)?;
            if let Some(check) = check {
                let value = observation.ok_or(Error::Invalid)?;
                self.record_match(row.scope, check, value, &sample.value)?;
            }
            self.notice(row.scope, task.title, sample)?;
        }
        self.records.tasks.entry(key.task).or_default().watching = Some(row);
        Ok(())
    }

    fn record_match(
        &mut self,
        scope: Scope,
        check: Check,
        value: Observation,
        display: &str,
    ) -> Result<(), Error> {
        let revision = self
            .snapshot(Scope {
                workspace: None,
                ..scope
            })?
            .revision;
        self.record_evidence(
            scope,
            revision,
            Evidence {
                check,
                value,
                display: Some(display.into()),
                picture: None,
                captured_ms: self.now,
            },
        )?;
        Ok(())
    }

    fn notice(&mut self, mut scope: Scope, title: String, sample: &Sample) -> Result<(), Error> {
        scope.workspace = None;
        let revision = self.snapshot(scope)?.revision;
        let today = self.apply(scope, revision, Intent::Today)?;
        let id = today.workspace.ok_or(Error::Missing)?;
        let View::Workspace(place) = self.read(scope, Query::Workspace(id))? else {
            return Err(Error::Missing);
        };
        scope.workspace = Some(id);
        scope.space = place.space;
        let op = self.apply(
            scope,
            today.revision,
            Intent::StartRun {
                owner: Owner::Agent,
                title: short(&title),
                cards: vec![],
            },
        )?;
        let run = op
            .changes
            .iter()
            .find_map(|c| {
                if let Change::Task(id) = c {
                    Some(*id)
                } else {
                    None
                }
            })
            .ok_or(Error::Missing)?;
        let site = sample
            .url
            .as_deref()
            .and_then(sites::host_of)
            .unwrap_or_default();
        let summary = format!(
            "{} · {} · {}",
            short(&sample.value),
            sample.method.description(),
            site
        );
        self.apply(
            scope,
            op.revision,
            Intent::SetRun {
                run,
                state: TaskState::Done,
                result: Some(ResultBoard {
                    shows: vec![],
                    came: None,
                    summary,
                    pieces: vec![],
                    picture: None,
                }),
            },
        )?;
        Ok(())
    }
}

pub(super) fn short(text: &str) -> String {
    text[..text.floor_char_boundary(180.min(text.len()))].to_owned()
}

impl ProductService {
    pub async fn change_watch(&self, scope: Scope, ask: WatchAsk) -> Result<Operation, Error> {
        self.on_worker(move |w| w.change_watch(scope, ask)).await
    }
    pub async fn watches(&self, scope: Scope) -> Result<Vec<Watching>, Error> {
        self.on_worker(move |w| {
            w.check_space(scope)?;
            w.watches(Some(scope.space))
        })
        .await
    }
    pub async fn next_watch(&self) -> Result<Option<Watching>, Error> {
        self.on_worker(|w| Ok(w.watches(None)?.into_iter().next()))
            .await
    }
    pub async fn finish_look(
        &self,
        key: Key,
        deadline: i64,
        reading: Result<Reading, Problem>,
    ) -> Result<(), Error> {
        self.on_worker(move |w| w.finish_look(key, deadline, reading))
            .await
    }
}
