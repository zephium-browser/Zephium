use super::*;

impl Worker<'_> {
    pub(super) fn recover_work(&mut self, startup: bool) -> Result<bool, Error> {
        let rows = self.store.interruptions(self.now, startup)?;
        let more = rows.len() == 64;
        for (scope, run, state) in rows {
            let base = self.store.current_revision()?;
            self.apply(
                scope,
                base,
                Intent::SetRun {
                    run,
                    state,
                    result: None,
                },
            )?;
            if !startup {
                self.edit(
                    scope,
                    self.store.current_revision()?,
                    CanvasEdit::Drive(Drive::Report(
                        run,
                        WorkState::Failed,
                        "The agent stopped reporting progress".into(),
                    )),
                )?;
            }
        }
        Ok(more)
    }
    fn read_work(&self, scope: Scope, read: WorkRead) -> Result<WorkView, Error> {
        match read {
            WorkRead::Plan => Ok(WorkView::Plan(
                self.store.work_plan(scope)?,
                self.store.slots()?,
            )),
            WorkRead::Given(since) => Ok(WorkView::Plan(
                self.store.work_given(scope, since)?,
                self.store.slots()?,
            )),
            WorkRead::Time(start, end) => {
                Ok(WorkView::Time(self.store.work_time(scope, start, end)?))
            }
            WorkRead::Standing | WorkRead::Away(_) => {
                let (scope, since) = match read {
                    WorkRead::Away(t) if t >= 0 => (
                        Scope {
                            workspace: None,
                            ..scope
                        },
                        t,
                    ),
                    WorkRead::Standing if scope.workspace.is_some() => (scope, 0),
                    _ => return Err(Error::Invalid),
                };
                let mut page = self.store.standings(scope, since)?;
                for row in &mut page.rows {
                    for p in self.records.proposals.values().filter(|p| {
                        p.scope.space == scope.space && p.scope.workspace == Some(row.workspace)
                    }) {
                        if row.waits.len() >= 32 {
                            row.more = true;
                            break;
                        }
                        let line = match &p.proposal {
                            Proposal::Plan(steps) => {
                                format!("Start the plan of {} tasks?", steps.len())
                            }
                            Proposal::Learn(_) => "Remember this for later?".into(),
                            Proposal::Watch(_) | Proposal::Check(_) => {
                                "Start watching for a change?".into()
                            }
                        };
                        row.waits.push(WorkFact {
                            doer: None,
                            source: Proof::Decision(p.id),
                            at_ms: p.created_ms,
                            state: WorkState::NeedsYou,
                            line,
                        });
                    }
                }
                for watch in self
                    .records
                    .tasks
                    .values()
                    .filter_map(|t| t.watching.as_ref())
                    .filter(|w| w.scope.space == scope.space)
                {
                    let Some(row) = page
                        .rows
                        .iter_mut()
                        .find(|r| Some(r.workspace) == watch.scope.workspace)
                    else {
                        continue;
                    };
                    let Some(plan) = &watch.plan else { continue };
                    for f in plan.findings.iter().rev().filter(|f| !f.seen) {
                        if row.waits.len() >= 32 {
                            row.more = true;
                            break;
                        }
                        row.waits.push(WorkFact {
                            source: Proof::Watch(watch.key.task),
                            doer: None,
                            at_ms: f.at,
                            state: WorkState::NeedsYou,
                            line: format!("{} · {}", plan.options.words, f.after)
                                .chars()
                                .take(240)
                                .collect(),
                        });
                    }
                }
                page.rows.retain(|r| {
                    !r.happened.is_empty()
                        || !r.waits.is_empty()
                        || !r.moves.is_empty()
                        || !r.next.is_empty()
                        || matches!(read, WorkRead::Standing)
                });
                Ok(WorkView::Standing(page))
            }
        }
    }
}

impl ProductService {
    pub async fn work(&self, scope: Scope, read: WorkRead) -> Result<WorkView, Error> {
        self.on_worker(move |w| w.read_work(scope, read)).await
    }
    pub fn assignment(&self) -> Option<ResourceId> {
        self.assignment
    }
    pub fn assigned(&self, token: ResourceId) -> Self {
        Self {
            assignment: Some(token),
            ..self.clone()
        }
    }
    pub async fn work_queue(&self) -> Result<WorkQueue, Error> {
        self.on_worker(|w| {
            w.recover_work(false)?;
            Ok(WorkQueue {
                next: w.store.dispatch(w.now)?,
                wake_ms: w.store.wake_at(w.now)?,
                stop: w.store.stops()?,
            })
        })
        .await
    }
    pub async fn stopped(&self, run: ResourceId) -> Result<(), Error> {
        self.on_worker(move |w| w.store.stopped(run)).await
    }
    pub async fn report(&self, scope: Scope, action: Drive) -> Result<Operation, Error> {
        self.on_worker(move |w| {
            w.edit(
                scope,
                w.store.current_revision()?,
                CanvasEdit::Drive(action),
            )
        })
        .await
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnswerError {
    Closed,
    AlreadyAnswered,
    Invalid,
    Unavailable,
}

impl AnswerError {
    pub fn message(self) -> &'static str {
        match self {
            Self::Closed => "This question is no longer open.",
            Self::AlreadyAnswered => "This question has already been answered.",
            Self::Invalid => "Choose an option or write a short answer without secrets.",
            Self::Unavailable => "Couldn’t save your answer. Try again.",
        }
    }
}

impl ProductService {
    pub async fn task_question(
        &self,
        scope: Scope,
        task: ResourceId,
    ) -> Result<Option<TaskQuestion>, Error> {
        self.on_worker(move |w| w.store.task_question(scope, task))
            .await
    }

    pub async fn answer_task(
        &self,
        scope: Scope,
        task: ResourceId,
        question: ResourceId,
        answer: PersonalAnswer,
    ) -> Result<(), AnswerError> {
        self.on_worker(move |w| {
            let q = w
                .store
                .task_question(scope, task)?
                .filter(|q| q.id == question)
                .ok_or(Error::Missing)?;
            if q.answered {
                return Err(Error::Conflict);
            }
            if let PersonalAnswer::Words(text) = &answer
                && (!safe(text, 4096) || zephium_control::reply::clean(text) != *text)
            {
                return Err(Error::Invalid);
            }
            if matches!(answer,PersonalAnswer::Choice(index) if usize::from(index)>=q.choices.len())
            {
                return Err(Error::Invalid);
            }
            w.edit(
                Scope {
                    workspace: Some(q.workspace),
                    ..scope
                },
                w.store.current_revision()?,
                CanvasEdit::Drive(Drive::Answer {
                    run: q.run,
                    question,
                    answer,
                }),
            )?;
            Ok(())
        })
        .await
        .map_err(|e| match e {
            Error::Missing => AnswerError::Closed,
            Error::Conflict => AnswerError::AlreadyAnswered,
            Error::Invalid => AnswerError::Invalid,
            _ => AnswerError::Unavailable,
        })
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::tests::{reopen, setup};
    pub(crate) fn step(doer: Doer, after: Vec<u8>) -> PlanStep {
        PlanStep {
            title: "Check the edit".into(),
            assignment: Assignment {
                doer,
                review: true,
                start_ms: None,
                without: vec![],
            },
            after,
            due: None,
        }
    }
    async fn edit(p: &ProductService, s: Scope, e: PlannerEdit) -> Result<Operation, Error> {
        p.edit(s, p.snapshot(s).await?.revision, CanvasEdit::Planner(e))
            .await
    }
    async fn rows(p: &ProductService, s: Scope) -> Vec<WorkItem> {
        let WorkView::Plan(page, _) = p.work(s, WorkRead::Plan).await.unwrap() else {
            panic!()
        };
        page.rows
    }
    async fn start(p: &ProductService, job: Dispatch) -> Result<ResourceId, Error> {
        let op = p
            .assigned(job.token)
            .submit(
                job.scope,
                p.snapshot(job.scope).await?.revision,
                Intent::StartRun {
                    owner: Owner::Agent,
                    title: job.item.title,
                    cards: vec![],
                },
            )
            .await?;
        let Change::Task(id) = op.changes[0] else {
            panic!()
        };
        Ok(id)
    }
    #[tokio::test]
    async fn coding_completion_advances_the_plan_once_and_keeps_a_conversation() {
        let (dir, p, s) = setup().await;
        let mut agents = outside::Sessions::new(p.clone(), zephium_agents::HostConfig::Fake);
        let mut task = step(
            outside::coding(&zephium_agents::Provider::Codex, dir.path().to_owned()).unwrap(),
            vec![],
        );
        task.assignment.review = false;
        edit(
            &p,
            s,
            PlannerEdit::Accept(vec![task, step(Doer::Zephium, vec![0])]),
        )
        .await
        .unwrap();
        let job = p.work_queue().await.unwrap().next.unwrap();
        let given = outside::Message {
            words: job.item.title.clone(),
            ..Default::default()
        };
        let key = agents.assigned(job, given).await.unwrap();
        // The press gives it this task and no way to anything else.
        assert!(agents.connected().is_empty());
        crate::tests::drain_turns(&mut agents, 1).await;
        let next = p.work_queue().await.unwrap().next.unwrap().token;
        agents
            .message(
                key,
                outside::Message {
                    words: "Explain the change".into(),
                    ..Default::default()
                },
            )
            .await
            .unwrap();
        crate::tests::drain_turns(&mut agents, 1).await;
        assert_eq!(p.work_queue().await.unwrap().next.unwrap().token, next);
        agents.finish(key).await.unwrap();
        agents.shutdown().await.unwrap();
        let p = reopen(&dir, p, s).await;
        assert_eq!(p.session_log(key, None).await.unwrap().len(), 4);
        assert_eq!(rows(&p, s).await[0].state, WorkState::Done);
        p.close().await.unwrap()
    }
    #[tokio::test]
    async fn coding_assignment_obeys_the_limit_and_taking_it_back_revokes_the_generation() {
        use zephium_agents::HostConfig;
        let given = || outside::Message {
            words: "Check the edit".into(),
            ..Default::default()
        };
        let (dir, p, s) = setup().await;
        let mut agents = outside::Sessions::new(p.clone(), HostConfig::Fake);
        let agent = zephium_agents::Provider::Acp {
            preset_or_custom: "local".into(),
        };
        let coding = outside::coding(&agent, dir.path().to_owned()).unwrap();
        let code = step(coding, vec![]);
        assert!(p
            .propose(s, Proposal::Plan(vec![code.clone()]))
            .await
            .is_err());
        edit(&p, s, PlannerEdit::Limit(1)).await.unwrap();
        edit(
            &p,
            s,
            PlannerEdit::Accept(vec![code, step(Doer::Zephium, vec![])]),
        )
        .await
        .unwrap();
        let job = p.work_queue().await.unwrap().next.unwrap();
        let session = agents.assigned(job.clone(), given()).await.unwrap();
        assert_eq!(rows(&p, s).await[0].run, Some(session.run));
        assert!(p.work_queue().await.unwrap().next.is_none());
        edit(
            &p,
            s,
            PlannerEdit::Assign(job.item.task, step(Doer::Person, vec![]).assignment),
        )
        .await
        .unwrap();
        let queue = p.work_queue().await.unwrap();
        assert_eq!(queue.stop[0].run, session.run);
        agents.stop_run(session.run).await.unwrap();
        p.stopped(session.run).await.unwrap();
        assert!(agents.assigned(job, given()).await.is_err());
        agents.shutdown().await.unwrap();
        let run = start(&p, p.work_queue().await.unwrap().next.unwrap())
            .await
            .unwrap();
        assert_ne!(session.run, run);
    }

    #[tokio::test]
    async fn a_late_start_cannot_claim_a_new_assignment_or_cross_workspaces() {
        let (_dir, p, s) = setup().await;
        let mut step = step(Doer::Zephium, vec![]);
        step.assignment.start_ms = Some(jiff::Timestamp::now().as_millisecond() + 86_400_000);
        edit(&p, s, PlannerEdit::Accept(vec![step.clone()]))
            .await
            .unwrap();
        let queue = p.work_queue().await.unwrap();
        assert_eq!(queue.wake_ms, step.assignment.start_ms);
        assert!(queue.next.is_none());
        let id = rows(&p, s).await[0].task;
        step.assignment.start_ms = None;
        step.assignment.review = false;
        edit(&p, s, PlannerEdit::Assign(id, step.assignment.clone()))
            .await
            .unwrap();
        let old = p.work_queue().await.unwrap().next.unwrap();
        edit(&p, s, PlannerEdit::Assign(id, step.assignment))
            .await
            .unwrap();
        assert!(start(&p, old).await.is_err());
        let mut job = p.work_queue().await.unwrap().next.unwrap();
        job.scope.workspace = p
            .submit(
                s,
                p.snapshot(s).await.unwrap().revision,
                Intent::CreateWorkspace("Other".into()),
            )
            .await
            .unwrap()
            .workspace;
        assert!(start(&p, job).await.is_err());
        let run = start(&p, p.work_queue().await.unwrap().next.unwrap())
            .await
            .unwrap();
        p.submit(
            s,
            p.snapshot(s).await.unwrap().revision,
            Intent::SetRun {
                run,
                state: TaskState::Done,
                result: None,
            },
        )
        .await
        .unwrap();
        assert_eq!(rows(&p, s).await[0].state, WorkState::Done);
    }
    #[tokio::test]
    async fn approval_review_and_undo_cover_the_whole_plan() {
        let (_dir, p, s) = setup().await;
        let steps = vec![step(Doer::Zephium, vec![]), step(Doer::Zephium, vec![0])];
        let id = p.propose(s, Proposal::Plan(steps.clone())).await.unwrap();
        assert!(p.work_queue().await.unwrap().next.is_none());
        assert!(p.decide(s, id, false).await.unwrap().is_none());
        assert!(p.decide(s, id, true).await.is_err());
        assert!(edit(
            &p,
            s,
            PlannerEdit::Accept(vec![
                step(Doer::Person, vec![]),
                step(Doer::Workflow(ResourceId::generate()), vec![])
            ])
        )
        .await
        .is_err());
        assert!(rows(&p, s).await.is_empty());
        assert!(edit(&p, s, PlannerEdit::Limit(0)).await.is_err());
        edit(&p, s, PlannerEdit::Limit(1)).await.unwrap();
        let id = p.propose(s, Proposal::Plan(steps.clone())).await.unwrap();
        assert!(edit(
            &p,
            s,
            PlannerEdit::Approve(id, vec![step(Doer::Person, vec![0])])
        )
        .await
        .is_err());
        edit(&p, s, PlannerEdit::Approve(id, steps)).await.unwrap();
        let job = p.work_queue().await.unwrap().next.unwrap();
        let run = start(&p, job.clone()).await.unwrap();
        assert!(start(&p, job.clone()).await.is_err());
        let next = rows(&p, s).await[1].task;
        assert!(edit(&p, s, PlannerEdit::LinkRun(next, run)).await.is_err());
        assert!(edit(&p, s, PlannerEdit::FromRun(run)).await.is_err());
        assert!(edit(
            &p,
            s,
            PlannerEdit::Change(vec![job.item.task], TaskChange::Complete)
        )
        .await
        .is_err());
        p.submit(
            s,
            p.snapshot(s).await.unwrap().revision,
            Intent::SetRun {
                run,
                state: TaskState::Done,
                result: Some(ResultBoard {
                    shows: vec![],
                    came: None,
                    summary: "Compare the last two frames".into(),
                    pieces: vec![],
                    picture: None,
                }),
            },
        )
        .await
        .unwrap();
        assert!(p.work_queue().await.unwrap().next.is_none());
        let WorkView::Standing(page) = p.work(s, WorkRead::Standing).await.unwrap() else {
            panic!()
        };
        assert!(page.rows[0].sentence().contains("last two frames"));
        assert_eq!(page.rows[0].waits[0].state, WorkState::Review);
        assert!(page.rows[0].next.is_empty());
        p.submit(
            s,
            p.snapshot(s).await.unwrap().revision,
            Intent::Complete(job.item.task),
        )
        .await
        .unwrap();
        let other = p.work_queue().await.unwrap().next.unwrap();
        assert_eq!(other.item.task, next);
        let live = start(&p, other).await.unwrap();
        edit(&p, s, PlannerEdit::Undo).await.unwrap();
        assert!(rows(&p, s).await.is_empty());
        assert_eq!(p.work_queue().await.unwrap().stop[0].run, live);
        assert!(p
            .submit(
                s,
                p.snapshot(s).await.unwrap().revision,
                Intent::SetRun {
                    run: live,
                    state: TaskState::Done,
                    result: None
                }
            )
            .await
            .is_err());
    }
    #[tokio::test]
    async fn a_sleep_past_the_lease_releases_the_slot_and_rejects_late_reports() {
        let (_dir, p, s) = setup().await;
        let client = ResourceId::generate();
        edit(&p, s, PlannerEdit::Limit(1)).await.unwrap();
        edit(
            &p,
            s,
            PlannerEdit::Accept(vec![
                step(Doer::Offered(client), vec![]),
                step(Doer::Zephium, vec![]),
            ]),
        )
        .await
        .unwrap();
        let id = rows(&p, s).await[0].task;
        let receipt = p.report(s, Drive::Take(client, id)).await.unwrap();
        let Change::Task(run) = receipt.changes[0] else {
            panic!()
        };
        let queue = p.work_queue().await.unwrap();
        assert!(queue.next.is_none());
        let expiry = queue.wake_ms.unwrap();
        p.on_worker(move |w| {
            w.now = expiry + 1;
            w.recover_work(false)?;
            Ok(())
        })
        .await
        .unwrap();
        assert!(p.work_queue().await.unwrap().next.is_some());
        assert_eq!(rows(&p, s).await[0].state, WorkState::Failed);
        assert!(p
            .report(
                s,
                Drive::Say {
                    client,
                    run,
                    state: WorkState::Review,
                    line: "Too late".into()
                }
            )
            .await
            .is_err());
    }

    #[tokio::test]
    async fn recovery_never_restarts_a_claim_and_preserves_a_question() {
        let (dir, p, s) = setup().await;
        let client = ResourceId::generate();
        edit(
            &p,
            s,
            PlannerEdit::Accept(vec![
                step(Doer::Zephium, vec![]),
                step(Doer::Offered(client), vec![]),
            ]),
        )
        .await
        .unwrap();
        let job = p.work_queue().await.unwrap().next.unwrap();
        start(&p, job).await.unwrap();
        let id = rows(&p, s).await[1].task;
        let op = p.report(s, Drive::Take(client, id)).await.unwrap();
        let Change::Task(run) = op.changes[0] else {
            panic!()
        };
        p.report(
            s,
            Drive::Say {
                client,
                run,
                state: WorkState::NeedsYou,
                line: "Which version?".into(),
            },
        )
        .await
        .unwrap();
        let now = jiff::Timestamp::now().as_millisecond();
        let WorkView::Time(page) = p
            .work(s, WorkRead::Time(now - 60000, now + 60000))
            .await
            .unwrap()
        else {
            panic!()
        };
        assert_eq!(page.rows.len(), 2);
        let p = reopen(&dir, p, s).await;
        let items = rows(&p, s).await;
        assert_eq!(items[0].state, WorkState::Paused);
        assert_eq!(items[1].state, WorkState::Failed);
        assert!(p.work_queue().await.unwrap().next.is_none());
        let WorkView::Standing(page) = p.work(s, WorkRead::Away(now - 60000)).await.unwrap() else {
            panic!()
        };
        assert!(page.rows[0].moves.is_empty());
        assert!(page.rows[0]
            .happened
            .iter()
            .any(|f| f.line.contains("Which version?")));
        assert!(p
            .report(
                s,
                Drive::Say {
                    client,
                    run,
                    state: WorkState::Review,
                    line: "Ready".into()
                }
            )
            .await
            .is_err());
    }
    #[tokio::test]
    async fn a_question_and_its_uncollected_answer_survive_restart_and_lease_expiry() {
        let (dir, p, s) = setup().await;
        let client = ResourceId::generate();
        p.edit(
            s,
            p.snapshot(s).await.unwrap().revision,
            CanvasEdit::Planner(PlannerEdit::Accept(vec![PlanStep {
                title: "Choose a route".into(),
                assignment: Assignment {
                    doer: Doer::Offered(client),
                    start_ms: None,
                    without: vec![],
                    review: true,
                },
                after: vec![],
                due: None,
            }])),
        )
        .await
        .unwrap();
        let WorkView::Plan(items, _) = p.work(s, WorkRead::Plan).await.unwrap() else {
            panic!()
        };
        let task = items.rows[0].task;
        let op = p.report(s, Drive::Take(client, task)).await.unwrap();
        let Change::Task(run) = op.changes[0] else {
            panic!()
        };
        p.report(
            s,
            Drive::Question {
                client,
                run,
                words: "Which train?".into(),
                choices: vec!["Early".into(), "Late".into()],
            },
        )
        .await
        .unwrap();
        let p = reopen(&dir, p, s).await;
        let q = p.task_question(s, task).await.unwrap().unwrap();
        assert_eq!(q.choices, ["Early", "Late"]);
        p.on_worker(|w| {
            w.now += 600_000;
            w.recover_work(false)?;
            Ok(())
        })
        .await
        .unwrap();
        p.answer_task(s, task, q.id, PersonalAnswer::Choice(1))
            .await
            .unwrap();
        let p = reopen(&dir, p, s).await;
        assert!(p.task_question(s, run).await.unwrap().unwrap().answered);
        let question = q.id;
        p.on_worker(move |w| {
            assert_eq!(
                w.store.personal_answer(run, client, question)?,
                PersonalAnswer::Choice(1)
            );
            w.edit(
                s,
                w.store.current_revision()?,
                CanvasEdit::Drive(Drive::Collect {
                    client,
                    run,
                    question,
                    withdraw: false,
                }),
            )?;
            Ok(())
        })
        .await
        .unwrap();
        assert!(p.task_question(s, task).await.unwrap().is_none());
        p.report(
            s,
            Drive::Say {
                client,
                run,
                state: WorkState::Review,
                line: "Ready".into(),
            },
        )
        .await
        .unwrap();
    }
}
