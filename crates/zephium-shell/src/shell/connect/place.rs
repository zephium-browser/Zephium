//! The places' values from what is stored, and what the person did in them.
use super::*;
use places::{Fact, Known, Outside, PlaceIntent, Suggestion, TaskRow, TaskState, TasksView};
use zephium_host::product as records;

/// What the places wait for.
#[derive(Default)]
pub(in crate::shell) struct Waiting {
    /// Suggestions by the scope they were made in.
    suggested: HashMap<p::ResourceId, p::Scope>,
    asking: Option<Task<()>>,
    clock: Option<Task<()>>,
    deciding: Option<Task<()>>,
    /// The last task removed, to bring back.
    removed: Option<p::Task>,
    /// An agent's task whose run has not begun yet.
    starting: Option<p::ResourceId>,
}

impl Shell {
    pub(super) fn read_clock(&mut self, cx: &mut Context<Self>) {
        self.connected.place.clock = Some(cx.spawn(async move |this, cx| {
            if let Ok(Ok((today, _))) = tokio::task::spawn_blocking(wf::Clock::local_minute).await {
                let _ = this.update(cx, |s, cx| s.set_today(today, cx));
            }
        }));
    }

    /// Reads again what agents would like to remember.
    pub(in crate::shell) fn refresh_suggestions(&mut self, cx: &mut Context<Self>) {
        let Some(service) = self.pages.borrow().product() else {
            return;
        };
        let scope = self.store.scope().0;
        self.connected.place.asking = Some(cx.spawn(async move |this, cx| {
            let Ok(pending) = service.proposals_in_space(scope).await else {
                return;
            };
            let _ = this.update(cx, |s, cx| {
                if s.store.scope().0 != scope {
                    return;
                }
                let place = &mut s.connected.place;
                place.suggested = pending.iter().map(|p| (p.id, p.scope)).collect();
                let rows: Vec<_> = pending.into_iter().map(|p| s.suggestion(p)).collect();
                if rows != s.places.suggestions {
                    s.set_suggestions(rows, cx)
                }
            });
        }));
    }

    fn suggestion(&self, pending: records::Pending) -> Suggestion {
        let state = &self.store.state;
        match pending.proposal {
            records::Proposal::Learn(l) => Suggestion {
                id: pending.id,
                text: l.text.into(),
                from: self.origin(l.by, &l.source).into(),
                holds: match l.applies {
                    p::AppliesTo::Profile => "everywhere".into(),
                    p::AppliesTo::Space(_) => "in this space".into(),
                    p::AppliesTo::Workspace(w) => self.workspace_name(w).map_or_else(
                        || "in its workspace".into(),
                        |name| format!("in “{name}”").into(),
                    ),
                },
                watches: false,
            },
            records::Proposal::Check(check) => Suggestion {
                id: pending.id,
                text: state.tasks.get(&check.task).map_or_else(
                    || "Tick off a task when its page says so".into(),
                    |(task, _)| format!("Tick off “{}” when its page says so", task.title).into(),
                ),
                from: media::site(&check.watch.at.url)
                    .map(|site| format!("It would read {site}").into())
                    .unwrap_or_default(),
                holds: "".into(),
                watches: true,
            },
        }
    }

    fn workspace_name(&self, id: WorkspaceId) -> Option<String> {
        let state = &self.store.state;
        if state.native.workspace == Some(id) {
            return state
                .snapshot
                .canvas
                .as_ref()
                .map(|c| c.workspace.title().to_string());
        }
        state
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
            _ if source.trim().is_empty() || source == TOLD => None,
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

    pub(super) fn project_places(&mut self, cx: &mut Context<Self>) {
        self.hand_over(cx);
        let state = &self.store.state;
        let connected: std::collections::HashSet<_> = self
            .connected
            .grants
            .iter()
            .map(|g| g.session.run)
            .collect();
        let tasks = state
            .tasks
            .iter()
            .rev()
            // What a person removed stays away; a run that was stopped is
            // part of what happened.
            .filter(|(_, (t, _))| t.run || t.state != p::TaskState::Cancelled)
            .map(|(&id, (t, ws))| {
                use p::TaskState as T;
                let state_of = match t.state {
                    T::Done => TaskState::Done,
                    T::Cancelled => TaskState::Stopped,
                    T::Running => TaskState::Running,
                    T::Waiting => TaskState::Paused,
                    T::NeedsYou => TaskState::Waiting,
                    T::Ready | T::Inbox => TaskState::Ready,
                };
                let detail = match t.state {
                    T::Cancelled => "Stopped",
                    T::Waiting => "Paused",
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
                        p::Owner::Workflow(w) => {
                            state.workflows.get(&w).map(|w| w.command.clone().into())
                        }
                        p::Owner::OutsideAgent(_) => Some("Outside agent".into()),
                    },
                    due: t.due,
                    time: t.due_time.clone().map(Into::into),
                    repeat: t
                        .repeat
                        .as_ref()
                        .map(|r| places::words::say_repeat(r).into()),
                    agent: t.context.owner != p::Owner::Person,
                    run: t.run,
                    fresh: t.run && t.review && t.state == T::Done && !connected.contains(&id),
                }
            })
            .collect();
        let outside = self
            .connected
            .grants
            .iter()
            .filter(|g| g.session.scope.space == state.native.space)
            .filter_map(|g| {
                let id = g.session.run;
                let (t, _) = state.tasks.get(&id)?;
                let mut may = vec!["Read this space".into()];
                if g.pages {
                    may.push("Use browser pages".into())
                }
                if g.change {
                    may.push("Change this space".into())
                }
                for w in state
                    .workflows
                    .values()
                    .filter(|w| g.workflows.contains(&w.id))
                {
                    may.push(format!("Run {}", w.command).into())
                }
                Some(Outside {
                    id,
                    name: t.title.clone().into(),
                    may,
                    seen: "Connected".into(),
                    cut: false,
                })
            })
            .collect();
        let space = state
            .snapshot
            .spaces
            .iter()
            .find(|s| s.id == state.scope.space)
            .map_or_else(|| "this space".into(), |s| s.name.clone());
        let mut areas = vec![
            (p::AppliesTo::Profile, "About you".to_owned()),
            (
                p::AppliesTo::Space(state.native.space),
                format!("In {space}"),
            ),
        ];
        if let Some(workspace) = state.native.workspace {
            let name = self.workspace_name(workspace);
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
        self.set_workflows(list, cx);
        self.set_tasks(TasksView { tasks, outside }, cx);
        self.set_known(known, cx);
    }

    /// A person's task, for what is stored about it. Runs are not theirs to
    /// change.
    fn own_task(&self, id: p::ResourceId) -> Option<p::Task> {
        let (task, _) = self.store.state.tasks.get(&id)?;
        (!task.run).then(|| p::Task {
            review: false,
            ..task.clone()
        })
    }

    fn save_task(&self, task: p::Task) {
        self.enqueue(
            self.store.state.scope,
            m::Job::Native(p::Intent::SaveTask(Box::new(task))),
            m::After::Sync,
        );
    }

    fn can_start(&self) -> bool {
        self.connected.agent.driver.is_none()
            && !self.connected.workflow.busy()
            && self.runs().is_some()
    }

    /// Once the run of an agent's task has begun, the run stands for it: a
    /// task that repeats goes on to its next day, another is over.
    fn hand_over(&mut self, _: &mut Context<Self>) {
        let Some(id) = self.connected.place.starting else {
            return;
        };
        let agent = &self.connected.agent;
        if agent.key.is_none() && agent.driver.is_some() {
            return;
        }
        let began = agent.key.is_some();
        self.connected.place.starting = None;
        if let Some(mut task) = self.own_task(id).filter(|_| began) {
            if task.repeat.is_some() {
                self.enqueue(
                    self.store.state.scope,
                    m::Job::Native(p::Intent::Complete(id)),
                    m::After::Sync,
                );
            } else {
                task.state = p::TaskState::Cancelled;
                self.save_task(task);
            }
        }
    }

    pub(super) fn handle_place(
        &mut self,
        i: &PlaceIntent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use PlaceIntent::*;
        let scope = self.store.state.scope;
        match i {
            Write { task: w, agent } => {
                if *agent && w.due.is_none() && !w.later && self.can_start() {
                    self.start_agent(w.title.clone(), None, window, cx);
                    self.stay_in_place(cx);
                    return;
                }
                self.save_task(p::Task {
                    id: p::ResourceId::generate(),
                    title: w.title.clone(),
                    notes: String::new(),
                    due: if w.later {
                        None
                    } else {
                        w.due.or(Some(self.today()))
                    },
                    due_time: w.time.clone(),
                    deadline: None,
                    repeat: w.repeat,
                    project: None,
                    state: p::TaskState::Ready,
                    run: false,
                    review: false,
                    context: p::TaskContext {
                        owner: if *agent {
                            p::Owner::Agent
                        } else {
                            p::Owner::Person
                        },
                        workspace: None,
                        cards: vec![],
                        source: None,
                        watch: None,
                    },
                });
            }
            Rewrite { id, task: w } => {
                let Some(mut task) = self.own_task(*id) else {
                    return;
                };
                task.title = w.title.clone();
                if w.later {
                    (task.due, task.due_time, task.repeat) = (None, None, None);
                } else if w.due.is_some() {
                    (task.due, task.due_time) = (w.due, w.time.clone().or(task.due_time));
                    task.repeat = w.repeat.or(task.repeat);
                }
                self.save_task(task);
            }
            Complete(id) => self.enqueue(
                scope,
                m::Job::Native(p::Intent::Complete(*id)),
                m::After::Sync,
            ),
            Reopen(id) => {
                if let Some(mut task) = self.own_task(*id) {
                    task.state = p::TaskState::Ready;
                    self.save_task(task);
                }
            }
            Postpone(id) => {
                if let Some(mut task) = self.own_task(*id) {
                    task.due = self.today().add_days(1);
                    self.save_task(task);
                }
            }
            Remove(id) => {
                if let Some(mut task) = self.own_task(*id) {
                    self.connected.place.removed = Some(task.clone());
                    task.state = p::TaskState::Cancelled;
                    self.save_task(task);
                }
            }
            Restore => {
                if let Some(task) = self.connected.place.removed.take() {
                    self.save_task(task);
                }
            }
            Start(id) => {
                let Some(task) = self.own_task(*id) else {
                    return;
                };
                if !self.can_start() {
                    return self.notice("Finish the current run first", cx);
                }
                self.connected.place.starting = Some(*id);
                self.start_agent(task.title, None, window, cx);
                self.stay_in_place(cx);
            }
            Correct { fact: id, text } => {
                if self.store.state.facts.contains_key(id) {
                    self.enqueue(
                        scope,
                        m::Job::Native(p::Intent::Correct(*id, text.clone())),
                        m::After::Sync,
                    );
                }
            }
            Forget(id) => {
                if self.store.state.facts.contains_key(id) {
                    self.enqueue(
                        scope,
                        m::Job::Native(p::Intent::Forget(*id)),
                        m::After::Sync,
                    );
                }
            }
            Teach(words) => self.teach_fact(words.clone(), cx),
            Decide { suggestion, keep } => self.decide(*suggestion, *keep, cx),
            OpenTask(id) => {
                let Some((task, workspace)) = self.store.state.tasks.get(id) else {
                    return;
                };
                if task.run && task.review {
                    self.enqueue(
                        scope,
                        m::Job::Native(p::Intent::Reviewed(*id)),
                        m::After::Sync,
                    );
                }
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
            CutAccess(id) => {
                let state = &self.store.state;
                let Some((t, _)) = state.tasks.get(id) else {
                    return;
                };
                let Some(grant) = self
                    .connected
                    .grants
                    .iter()
                    .find(|g| g.session.run == t.id && g.session.scope.space == state.native.space)
                    .cloned()
                else {
                    return;
                };
                let Some(host) = self.connected.outside.clone() else {
                    return;
                };
                self.connected.cut = Some(cx.spawn(async move |this, cx| {
                    if host.cut(&grant).await.is_err() {
                        let _ = this.update(cx, |s, cx| s.notice("Could not cut access", cx));
                    }
                }));
            }
        }
    }

    /// Keeps or refuses a suggestion. It stays where it is until that is
    /// stored.
    fn decide(&mut self, id: p::ResourceId, keep: bool, cx: &mut Context<Self>) {
        let place = &self.connected.place;
        if place.deciding.is_some() {
            return;
        }
        let (Some(scope), Some(service)) = (
            place.suggested.get(&id).copied(),
            self.pages.borrow().product(),
        ) else {
            return;
        };
        self.connected.place.deciding = Some(cx.spawn(async move |this, cx| {
            let result = service.decide(scope, id, keep).await;
            let _ = this.update(cx, |s, cx| {
                s.connected.place.deciding = None;
                if result.is_err() {
                    s.notice("This suggestion could not be answered", cx);
                }
                s.refresh_suggestions(cx);
            });
        }));
    }

    /// What a person says about themselves goes the way of a suggestion they
    /// accepted at once, so it meets the same checks.
    fn teach_fact(&mut self, text: String, cx: &mut Context<Self>) {
        let Some(service) = self.pages.borrow().product() else {
            return;
        };
        let scope = self.store.scope().0;
        self.connected.place.deciding = Some(cx.spawn(async move |this, cx| {
            let learning = records::Learning {
                text,
                source: TOLD.into(),
                by: p::Owner::Person,
                applies: p::AppliesTo::Profile,
                links: vec![],
            };
            let kept = match service
                .propose(scope, records::Proposal::Learn(learning))
                .await
            {
                Ok(id) => service.decide(scope, id, true).await.map(|_| ()),
                Err(error) => Err(error),
            };
            let _ = this.update(cx, |s, cx| {
                s.connected.place.deciding = None;
                if kept.is_err() {
                    s.notice(
                        "It can’t remember this. It never keeps passwords or keys.",
                        cx,
                    );
                }
            });
        }));
    }

    pub(super) fn open_task(&mut self, id: p::ResourceId, w: &mut Window, cx: &mut Context<Self>) {
        if self.place != Place::Canvas {
            self.go_back(w, cx)
        }
        let state = &self.store.state;
        let Some((t, _)) = state.tasks.get(&id) else {
            return;
        };
        if t.context.workspace.is_some() && t.context.workspace != state.native.workspace {
            return;
        }
        if t.context.owner == p::Owner::Agent {
            if self.connected.workflow.busy() {
                return self.notice("Finish the current workflow first", cx);
            }
            self.view_agent(id, w, cx);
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
                .filter(|id| state.bindings.cards.contains_key(id))
                .or_else(|| {
                    state.run_cards.iter().find_map(|(id, c)| {
                        (c.kind == p::CardKind::AgentSession(t.id)).then_some(*id)
                    })
                })
        {
            self.open_card(card, w, cx)
        } else {
            self.show_all(cx)
        }
    }
}

/// The source of what a person told it.
const TOLD: &str = "You said it";

pub(super) fn day_of(ms: i64) -> Option<p::Date> {
    let (y, m, d) = civil(ms.div_euclid(86_400_000));
    (ms > 0)
        .then(|| p::Date::new(y.try_into().ok()?, m.try_into().ok()?, d.try_into().ok()?))
        .flatten()
}
