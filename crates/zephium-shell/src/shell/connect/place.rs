//! The places' values from what is stored, and what the person did in them.
use super::*;
use places::{Fact, Known, Outside, PlaceIntent, Suggestion, TaskRow, TaskState, TasksView};
use zephium_host::product as records;

/// What the places wait for.
#[derive(Default)]
pub(in crate::shell) struct Waiting {
    clock: Option<Task<()>>,
    pub(super) review: Option<p::ResourceId>,
    zone: Option<jiff::tz::TimeZone>,
    loading: HashMap<p::ResourceId, Task<()>>,
    pictures: HashMap<p::ResourceId, Option<std::sync::Arc<gpui::RenderImage>>>,
    /// Suggestions whose answer is being stored.
    deciding: std::collections::HashSet<p::ResourceId>,
    /// An agent's task whose run has not begun yet.
    pub(super) starting: Option<p::ResourceId>,
}

impl Shell {
    pub(super) fn read_clock(&mut self, cx: &mut Context<Self>) {
        self.connected.place.clock = Some(cx.spawn(async move |this, cx| {
            let Ok(mut clock) = this.read_with(cx, |s, _| s.store.link.read_clock()) else {
                return;
            };
            loop {
                let mut next = None;
                if let Ok((Ok((today, minute)), zone)) = tokio::task::spawn_blocking(|| {
                    (wf::Clock::local_minute(), jiff::tz::TimeZone::system())
                })
                .await
                {
                    let Ok(check) = this.update(cx, |s, cx| {
                        if s.places.today != Some(today)
                            || s.connected.place.zone.as_ref() != Some(&zone)
                        {
                            s.connected.place.zone = Some(zone);
                            s.set_today(today, cx);
                            s.project_places(cx);
                        }
                        s.store.link.take_reminders(today, minute, None)
                    }) else {
                        break;
                    };
                    match check.await {
                        Ok(said) => {
                            next = said.next;
                            let _ = this.update(cx, |s, cx| s.rung(said, cx));
                        }
                        // The storage was busy. Midnight is waited for anyway.
                        Err(_) => next = Some((today, minute + 1)).filter(|(_, m)| *m < 1440),
                    }
                }
                if !clock.next(next).await {
                    break;
                }
            }
        }));
    }

    fn suggestion(&self, pending: &records::Pending) -> Option<Suggestion> {
        let state = &self.store.state;
        Some(match &pending.proposal {
            // It stands with the answer it belongs to, and is started there.
            records::Proposal::Plan(_) if pending.client.is_none() => return None,
            records::Proposal::Plan(steps) => Suggestion {
                id: pending.id,
                text: steps
                    .iter()
                    .map(|s| s.title.as_str())
                    .collect::<Vec<_>>()
                    .join(" · ")
                    .into(),
                from: "".into(),
                holds: "".into(),
                watches: false,
                steps: steps.clone(),
            },
            records::Proposal::Learn(l) => Suggestion {
                id: pending.id,
                text: l.text.clone().into(),
                from: self.origin(l.by, &l.source).into(),
                holds: match l.applies {
                    p::AppliesTo::Profile => "for everything you do".into(),
                    p::AppliesTo::Space(_) => "for this space".into(),
                    p::AppliesTo::Workspace(w) => self.name_of_workspace(w).map_or_else(
                        || "for one workspace".into(),
                        |name| format!("for “{name}” only").into(),
                    ),
                },
                watches: false,
                steps: vec![],
            },
            records::Proposal::Watch(start) => Suggestion {
                id: pending.id,
                text: start.description().into(),
                from: start.source_name().into(),
                holds: "Checks public pages only".into(),
                watches: true,
                steps: vec![],
            },
            records::Proposal::Check(check) => Suggestion {
                id: pending.id,
                text: state.attention.tasks.get(&check.task).map_or_else(
                    || "Ask me when a page suggests a task is done".into(),
                    |(task, _)| {
                        format!("Ask me when the page suggests “{}” is done", task.title).into()
                    },
                ),
                from: media::site(&check.watch.at.url)
                    .map(|site| format!("It would read {site}").into())
                    .unwrap_or_default(),
                holds: "".into(),
                watches: true,
                steps: vec![],
            },
        })
    }

    /// The name of any workspace, as the sidebar says it.
    pub(in crate::shell) fn name_of_workspace(&self, id: WorkspaceId) -> Option<String> {
        let state = &self.store.state;
        if let Some(row) = state.places.active.iter().find(|row| row.id == id) {
            return Some(self.name_of(row).to_string());
        }
        state
            .attention
            .tasks
            .values()
            .find_map(|(_, w)| w.as_ref().filter(|(w, _)| *w == id))
            .map(|(_, name)| name.clone())
    }

    /// Where something known came from, in words. Agents note the card they
    /// read as a number; a person is told its site.
    fn origin(&self, by: p::Owner, source: &str) -> String {
        let read = match source.split_once('@') {
            Some((card, rest)) if rest.starts_with(|c: char| c.is_ascii_digit()) => {
                p::CardId::parse(card)
                    .and_then(|card| self.card_url(card))
                    .and_then(|url| media::site(&url))
                    .map(|site| format!("Read on {site}"))
            }
            _ if source.trim().is_empty() || source == records::TOLD => None,
            _ => Some(source.to_owned()),
        };
        match by {
            p::Owner::Person => read.unwrap_or_else(|| "You said it".into()),
            p::Owner::Agent => read.unwrap_or_else(|| "Read on a page while it worked".into()),
            p::Owner::Workflow(_) => read.unwrap_or_else(|| "Read by a workflow".into()),
            p::Owner::OutsideAgent(_) => {
                read.unwrap_or_else(|| "From an agent outside Zephium".into())
            }
        }
    }

    fn outcome_pictures(&mut self, cx: &mut Context<Self>) {
        let state = &self.store.state;
        let wanted = state
            .attention
            .outcomes
            .iter()
            .filter(|_| state.canvas.workspace.day.is_some())
            // What was kept goes by its own name, what stands elsewhere by
            // that of the run.
            .filter_map(|(&run, outcome)| match outcome.picture {
                Some(picture) => Some((picture, (run, vec![]))),
                None if outcome.shows.is_empty() => None,
                None => Some((run, (run, outcome.shows.clone()))),
            })
            .collect::<HashMap<_, _>>();
        let place = &mut self.connected.place;
        place.loading.retain(|id, _| wanted.contains_key(id));
        place.pictures.retain(|id, image| {
            if wanted.contains_key(id) {
                return true;
            }
            if let Some(old) = image.take() {
                cx.drop_image(old, None);
            }
            false
        });
        for (picture, (run, shows)) in wanted {
            if place.loading.contains_key(&picture) || place.pictures.contains_key(&picture) {
                continue;
            }
            let kept = shows
                .is_empty()
                .then(|| self.store.link.outcome_picture(run));
            let reader = self.pages.borrow().search_pictures();
            let limit = self.read_limit.clone();
            let read = async move {
                let _permit = limit.acquire().await.ok()?;
                match kept {
                    Some(read) => media::decode(&read.await.ok()?, 256),
                    None => seen_at(&reader?, &shows).await,
                }
            };
            let decode = crate::shell::search::reads::beside(LOOKS, async move {
                read.await.map(std::sync::Arc::new)
            });
            place.loading.insert(
                picture,
                cx.spawn(async move |this, cx| {
                    let image = decode.await;
                    let _ = this.update(cx, |s, cx| {
                        let place = &mut s.connected.place;
                        if place.loading.remove(&picture).is_some() {
                            place.pictures.insert(picture, image.clone());
                            if let Some(image) = image {
                                let results = &s.store.state.attention.outcomes;
                                for task in &mut s.places.tasks.tasks {
                                    if results
                                        .get(&task.id)
                                        .is_some_and(|r| r.picture.unwrap_or(task.id) == picture)
                                        && let Some(row) = &mut task.outcome
                                    {
                                        row.picture = Some(image.clone());
                                    }
                                }
                                cx.notify();
                            }
                        }
                    });
                }),
            );
        }
    }

    pub(in crate::shell) fn project_places(&mut self, cx: &mut Context<Self>) {
        self.refresh_today_badge(cx);
        self.refresh_work(cx);
        self.outcome_pictures(cx);
        self.ring_again(cx);
        let date = self.today();
        let zone = self.connected.place.zone.as_ref();
        let visits = self
            .store
            .state
            .places
            .visits
            .iter()
            .filter_map(|(&w, &ms)| Some((w, when(ms, date, zone?)?)))
            .collect();
        let state = &self.store.state;
        let connected: std::collections::HashSet<_> =
            self.connected.grants.iter().map(|g| g.id).collect();
        let tasks = state
            .attention
            .tasks
            .iter()
            .rev()
            // What a person removed stays away; a run that was stopped is
            // part of what happened.
            .filter(|(_, (t, _))| t.run || t.state != p::TaskState::Cancelled)
            .filter(|(id, _)| {
                !self
                    .connected
                    .watch
                    .rows
                    .iter()
                    .any(|(r, _)| r.plan.is_some() && r.key.task == **id)
            })
            .map(|(&id, (t, ws))| {
                use p::TaskState as T;
                let failed = state.attention.failed.get(&id);
                // One they look at that has no answer to show did not finish.
                let shown = self.connected.agent.projected.as_ref();
                let is_lost = shown.is_some_and(|r| r.key.run == id && r.error.is_some());
                let state_of = match t.state {
                    T::Waiting if failed.is_some() => TaskState::Failed,
                    T::Done if is_lost => TaskState::Failed,
                    T::Done => TaskState::Done,
                    T::Cancelled => TaskState::Stopped,
                    T::Running => TaskState::Running,
                    T::Waiting => TaskState::Paused,
                    T::NeedsYou => TaskState::Waiting,
                    T::Ready | T::Inbox => TaskState::Ready,
                };
                let detail = match t.state {
                    T::Waiting if let Some(why) = failed => why,
                    T::Cancelled => "Stopped",
                    T::Waiting => "Paused",
                    T::NeedsYou if !t.run => "Ready to tick off?",
                    T::Ready if t.run => "About to start",
                    _ => "",
                };
                TaskRow {
                    id,
                    title: t.title.clone().into(),
                    state: if t.run && state_of == TaskState::Ready {
                        TaskState::Running
                    } else {
                        state_of
                    },
                    detail: detail.into(),
                    workspace: ws.as_ref().map(|(id, name)| (*id, name.clone().into())),
                    by: match t.context.owner {
                        p::Owner::Person | p::Owner::Agent => None,
                        p::Owner::Workflow(w) => state
                            .attention
                            .workflows
                            .get(&w)
                            .map(|w| w.command.clone().into()),
                        p::Owner::OutsideAgent(_) => Some("Outside agent".into()),
                    },
                    due: t.due.into_iter().chain(t.deadline).min(),
                    time: t
                        .due_time
                        .clone()
                        .filter(|_| t.deadline.is_none() || t.due <= t.deadline)
                        .map(Into::into),
                    repeat: t
                        .repeat
                        .as_ref()
                        .map(|r| places::words::say_repeat(r).into()),
                    agent: t.context.owner != p::Owner::Person,
                    run: t.run,
                    fresh: state.attention.outcomes.contains_key(&id) && !connected.contains(&id),
                    outcome: state
                        .attention
                        .outcomes
                        .get(&id)
                        .map(|result| places::Outcome {
                            line: result.line.clone().into(),
                            picture: (self.connected.place.pictures)
                                .get(&result.picture.unwrap_or(id))
                                .cloned()
                                .flatten(),
                            ended_ms: result.finished_ms,
                            when: result.finished_ms.and_then(|ms| when(ms, date, zone?)),
                        }),
                    space: state.attention.spaces.get(&id).and_then(|(space, name)| {
                        (*space != state.places.space).then(|| name.clone().into())
                    }),
                }
            })
            .collect();
        let outside = self
            .connected
            .grants
            .iter()
            .filter(|g| g.space == state.canvas.scope.space)
            .filter_map(|g| {
                let id = g.id;
                let name = g
                    .label
                    .clone()
                    .or_else(|| state.attention.tasks.get(&id).map(|(t, _)| t.title.clone()))?;
                let mut may: Vec<SharedString> = vec![if g.change {
                    "Works in this space"
                } else {
                    "Looks at this space"
                }
                .into()];
                if g.pages {
                    may.push("reads open pages".into())
                } else if !g.sites.is_empty() {
                    may.push(format!("reads {} as you", g.sites.join(", ")).into())
                }
                for w in state
                    .attention
                    .workflows
                    .values()
                    .filter(|w| g.workflows.contains(&w.id))
                {
                    may.push(format!("runs {}", w.command).into())
                }
                Some(Outside {
                    id,
                    name: name.into(),
                    may,
                    seen: if g.label.is_some() {
                        "Connected"
                    } else {
                        "At work"
                    }
                    .into(),
                    works: g.label.is_some().then_some(g.change),
                    cut: false,
                })
            })
            .collect();
        let space = state
            .places
            .spaces
            .iter()
            .find(|s| s.id == state.canvas.scope.space)
            .map_or_else(|| "this space".into(), |s| s.name.clone());
        let mut areas = vec![
            (p::AppliesTo::Profile, "About you".to_owned()),
            (
                p::AppliesTo::Space(state.canvas.scope.space),
                format!("In {space}"),
            ),
        ];
        if let Some(workspace) = state.canvas.scope.workspace {
            let name = self.name_of_workspace(workspace);
            areas.push((
                p::AppliesTo::Workspace(workspace),
                name.map_or_else(|| "In this workspace".into(), |name| format!("In “{name}”")),
            ))
        }
        let today = self.today();
        let known = areas
            .into_iter()
            .filter_map(|(area, label)| {
                let facts: Vec<_> = state
                    .attention
                    .facts
                    .iter()
                    .filter(|(_, (f, _))| f.applies == area)
                    .map(|(&id, (f, workspace))| {
                        let from = self.origin(f.learned_by, &f.source);
                        Fact {
                            id,
                            text: f.text.clone().into(),
                            from: match day_of(f.learned_ms) {
                                Some(day) => {
                                    format!("{from} · {}", places::words::say_day(day, today))
                                        .into()
                                }
                                None => from.into(),
                            },
                            workspace: *workspace,
                        }
                    })
                    .collect();
                (!facts.is_empty()).then(|| Known {
                    space: label.into(),
                    facts,
                })
            })
            .collect();
        let list = state
            .attention
            .workflows
            .iter()
            .map(|(&id, w)| flow::WorkflowItem {
                id,
                name: w.name.clone().into(),
                command: w.command.clone().into(),
                when: w
                    .schedule
                    .as_ref()
                    .map(|s| format!("{:02}:{:02}", s.hour, s.minute).into()),
            })
            .collect();
        self.set_visits(visits, cx);
        self.set_workflows(list, cx);
        self.set_tasks(TasksView { tasks, outside }, cx);
        self.set_known(known, cx);
        let suggestions = self
            .store
            .state
            .attention
            .suggestions
            .values()
            .filter_map(|s| self.suggestion(s))
            .collect();
        self.set_suggestions(suggestions, cx);
    }

    /// A person's task, for what is stored about it. Runs are not theirs to
    /// change.
    fn own_task(&self, id: p::ResourceId) -> Option<p::Task> {
        let (task, _) = self.store.state.attention.tasks.get(&id)?;
        (!task.run).then(|| p::Task {
            review: false,
            ..task.clone()
        })
    }

    pub(in crate::shell) fn written_task(&self, w: &places::Written, agent: bool) -> p::Task {
        written_task(w, self.today(), agent)
    }

    fn save_task(&self, task: p::Task) {
        self.enqueue(m::Ask::Edit(p::Intent::SaveTask(Box::new(task))));
    }

    fn can_start(&self) -> bool {
        self.connected.agent.start.is_none()
            && !self.connected.workflow.busy()
            && self.runs().is_some()
    }

    pub(in crate::shell) fn starting_task(
        &self,
    ) -> Option<(zephium_host::contract::Ticket, p::ResourceId)> {
        self.connected
            .agent
            .start
            .zip(self.connected.place.starting)
    }

    pub(super) fn hand_over(&mut self) {
        if let Some(task) = self.connected.place.starting.take()
            && let Some(key) = self.connected.agent.key
            && key.scope() == self.store.scope().0
        {
            self.enqueue(m::Ask::Planner(
                self.store.state.revision,
                p::PlannerEdit::LinkRun(task, key.run),
            ));
        }
    }

    fn start_task_run(
        &mut self,
        id: p::ResourceId,
        title: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.can_start() {
            return self.notice("Finish the current run first", cx);
        }
        self.connected.place.starting = Some(id);
        self.start_agent(title, None, window, cx);
        self.stay_in_place(cx);
    }

    pub(super) fn handle_place(
        &mut self,
        i: &PlaceIntent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use PlaceIntent::*;
        match i {
            Write { task: w, agent } => {
                if *agent && w.due.is_none() && !w.later && self.can_start() {
                    self.start_agent(w.title.clone(), None, window, cx);
                    self.stay_in_place(cx);
                    return;
                }
                self.save_task(self.written_task(w, *agent));
            }
            Complete(id) => {
                self.enqueue(m::Ask::Edit(p::Intent::Complete(*id)));
            }
            Reopen(id) => {
                if let Some(mut task) = self.own_task(*id) {
                    task.state = p::TaskState::Ready;
                    self.save_task(task);
                }
            }
            Start(id, title, workspace) => {
                let (id, title) = (*id, title.clone());
                if let Some(target) = *workspace
                    && Some(target) != self.workspace()
                {
                    self.show_panel(None, cx);
                    self.leave_workspace(window, cx);
                    self.then(m::Ask::Enter(target), move |s, done, w, cx| {
                        Self::switched(s, done, w, cx);
                        if s.workspace() == Some(target) {
                            s.start_task_run(id, title, w, cx);
                        }
                    });
                } else {
                    self.start_task_run(id, title, window, cx);
                }
            }
            Correct { fact: id, text } => {
                if self.store.state.attention.facts.contains_key(id) {
                    self.enqueue(m::Ask::Edit(p::Intent::Correct(*id, text.clone())));
                }
            }
            Forget(id) => {
                if self.store.state.attention.facts.contains_key(id) {
                    self.enqueue(m::Ask::Edit(p::Intent::Forget(*id)));
                }
            }
            Teach(words) => self.teach_fact(words.clone()),
            Decide { suggestion, keep } => {
                self.work.drafts.remove(suggestion);
                self.decide(*suggestion, *keep)
            }
            OpenTask(id) => {
                let Some((_, workspace)) = self.store.state.attention.tasks.get(id) else {
                    return;
                };
                if let Some((w, _)) = workspace
                    && Some(*w) != self.workspace()
                {
                    self.connected.open_task = Some(*id);
                    self.switch_workspace(*w, window, cx);
                } else {
                    self.open_task(*id, window, cx)
                }
            }
            OpenWorkspace(_) => {}
            CutAccess(id) | LetWork(id, _) => {
                let state = &self.store.state;

                let Some(grant) = self
                    .connected
                    .grants
                    .iter()
                    .find(|g| g.id == *id && g.space == state.canvas.scope.space)
                    .cloned()
                else {
                    return;
                };
                let Some(host) = self.connected.outside.clone() else {
                    return;
                };
                let work = match i {
                    LetWork(_, work) => Some(*work),
                    _ => None,
                };
                self.connected.cut = Some(cx.spawn(async move |this, cx| {
                    let changed = match work {
                        Some(work) => host.let_work(&grant, work).await,
                        None => host.cut(&grant).await,
                    };
                    if changed.is_err() {
                        let _ = this.update(cx, |s, cx| s.notice("Couldn’t change its access", cx));
                    }
                }));
            }
        }
    }

    /// Keeps or refuses a suggestion. It stays where it is until that is
    /// stored.
    fn decide(&mut self, suggestion: p::ResourceId, keep: bool) {
        if !self.connected.place.deciding.insert(suggestion) {
            return;
        }
        self.then(
            m::Ask::Decide { suggestion, keep },
            move |s, done, _, cx| {
                s.connected.place.deciding.remove(&suggestion);
                if done.is_none() {
                    s.notice("This suggestion could not be answered", cx);
                }
            },
        );
    }

    fn teach_fact(&mut self, text: String) {
        self.then(m::Ask::Remember(text), |s, done, _, cx| {
            if done.is_none() {
                s.notice(
                    "It can’t remember this. It never keeps passwords or keys.",
                    cx,
                );
            }
        });
    }

    pub(in crate::shell) fn open_task(
        &mut self,
        id: p::ResourceId,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.place != Place::Canvas {
            self.go_back(w, cx)
        }
        let state = &self.store.state;
        let Some((t, _)) = state.attention.tasks.get(&id) else {
            return;
        };
        if t.context.workspace.is_some() && t.context.workspace != state.canvas.scope.workspace {
            return;
        }
        let review = t.run && t.review;
        if t.context.owner == p::Owner::Agent {
            if self.connected.agent.start.is_some() {
                return self.notice("Finish the current run first", cx);
            }
            if self.connected.workflow.busy() {
                return self.notice("Finish the current workflow first", cx);
            }
            self.connected.place.review = review.then_some(id);
            return self.view_agent(id, w, cx);
        } else if self.working.card_of(id).is_some() || self.works_outside(id) {
            self.view_agent(id, w, cx)
        } else if let p::Owner::Workflow(flow) = t.context.owner {
            if self.connected.workflow.busy() {
                return self.frame_board(cx);
            }
            self.connected.workflow.problems.clear();
            self.connected.workflow.board = Some(flow);
            self.project_pieces(cx);
            self.frame_board(cx);
        } else if let Some(card) =
            t.context
                .cards
                .first()
                .copied()
                .filter(|id| state.canvas.bindings.cards.contains_key(id))
                .or_else(|| {
                    state.canvas.run_cards.iter().find_map(|(id, c)| {
                        (c.kind == p::CardKind::AgentSession(t.id)).then_some(*id)
                    })
                })
        {
            self.open_card(card, w, cx)
        } else {
            self.show_all(cx)
        }
        if review {
            self.enqueue(m::Ask::Edit(p::Intent::Reviewed(id)));
        }
    }
}

fn when(ms: i64, today: p::Date, zone: &jiff::tz::TimeZone) -> Option<SharedString> {
    let time = jiff::Timestamp::from_millisecond(ms)
        .ok()?
        .to_zoned(zone.clone());
    let day = p::Date::new(
        time.year().try_into().ok()?,
        time.month() as u8,
        time.day() as u8,
    )?;
    Some(if day == today {
        format!("{:02}:{:02}", time.hour(), time.minute()).into()
    } else if day > today {
        day.to_string().into()
    } else {
        places::words::say_day(day, today).into()
    })
}

pub(super) fn day_of(ms: i64) -> Option<p::Date> {
    let (y, m, d) = civil(ms.div_euclid(86_400_000));
    (ms > 0)
        .then(|| p::Date::new(y.try_into().ok()?, m.try_into().ok()?, d.try_into().ok()?))
        .flatten()
}

#[test]
fn finish_times_use_local_midnight_and_do_not_describe_the_future_as_recent() {
    let zone = jiff::tz::TimeZone::fixed(jiff::tz::Offset::constant(1));
    let today = "2026-12-19".parse().unwrap();
    let stamp = |s: &str| s.parse::<jiff::Timestamp>().unwrap().as_millisecond();
    assert_eq!(
        when(stamp("2026-12-18T22:59:59Z"), today, &zone)
            .unwrap()
            .as_ref(),
        "Yesterday"
    );
    assert_eq!(
        when(stamp("2026-12-18T23:00:00Z"), today, &zone)
            .unwrap()
            .as_ref(),
        "00:00"
    );
    assert_eq!(
        when(stamp("2026-12-20T01:00:00Z"), today, &zone)
            .unwrap()
            .as_ref(),
        "2026-12-20"
    );
    assert!(when(i64::MAX, today, &zone).is_none());
}

/// A task as it was written, for this day where it names none.
pub(in crate::shell) fn written_task(
    w: &places::Written,
    today: zephium_core::tasks::Date,
    agent: bool,
) -> p::Task {
    p::Task {
        id: p::ResourceId::generate(),
        title: w.title.clone(),
        notes: String::new(),
        due: if w.later { None } else { w.due.or(Some(today)) },
        due_time: w.time.clone(),
        deadline: w.deadline,
        repeat: w.repeat,
        project: None,
        plan: Box::new(p::TaskPlan {
            priority: w.priority,
            duration: w.duration,
            labels: w.labels.clone(),
            someday: w.later,
            ..Default::default()
        }),
        state: p::TaskState::Ready,
        run: false,
        review: false,
        context: p::TaskContext {
            owner: if agent {
                p::Owner::Agent
            } else {
                p::Owner::Person
            },
            workspace: None,
            cards: vec![],
            source: None,
            watch: None,
        },
    }
}

/// How long the picture of something that was found is waited for.
const LOOKS: std::time::Duration = std::time::Duration::from_secs(12);

/// The first of these places that shows it.
async fn seen_at(
    reader: &zephium_search::Pictures,
    shows: &[p::ShownAt],
) -> Option<gpui::RenderImage> {
    for at in shows {
        let Ok(url) = at.url.parse() else { continue };
        let picture = match at.page {
            true => reader.of_page(&url).await.ok(),
            false => Some(zephium_search::Picture {
                url,
                width: None,
                height: None,
                shape: None,
            }),
        };
        let Some(picture) = picture else { continue };
        if let Ok(fetched) = reader.fetch(&picture).await
            && let Some(image) = media::decode(&fetched.image().bytes, 256)
        {
            return Some(image);
        }
    }
    None
}
