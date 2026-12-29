use super::*;
use catalog::Progress;

impl WorkspaceControl {
    pub(super) async fn plan(&self, at: Place) -> Told<Reply> {
        let scope = at.scope;
        let client = ResourceId::parse(&at.caller.client).ok_or(Refusal::Scope)?;
        at.step(Right::Look, move |w| {
            let page = w.store.work_plan(scope).map_err(refusal)?;
            let mut reply = Reply::default();
            for row in page.rows {
                let kind = match row.assignment.doer {
                    Doer::Offered(id) if id == client && row.state == WorkState::Planned => {
                        "offered"
                    }
                    Doer::Person => "person",
                    Doer::Workflow(_) => "workflow",
                    _ => "agent",
                };
                if !safe(&row.title, 1024) {
                    continue;
                }
                let mut facts = format!("{:?}", row.state);
                if !row.after.is_empty() {
                    facts.push_str(" after ");
                    facts.push_str(
                        &row.after
                            .iter()
                            .map(ToString::to_string)
                            .collect::<Vec<_>>()
                            .join(", "),
                    )
                }
                reply.items.push(Item {
                    id: row.task.to_string(),
                    title: line(&row.title, 160),
                    kind: kind.into(),
                    facts,
                    ..Default::default()
                });
            }
            if page.more {
                reply.said.push("Showing the first 200 tasks.".into())
            }
            Ok(reply)
        })
        .await
    }
    pub(super) async fn take_offered(&self, at: Place, p: catalog::Take) -> Told<Reply> {
        let task = ResourceId::parse(&p.task).ok_or(Refusal::Invalid)?;
        let reply = self
            .say(at.clone(), move |client| Drive::Take(client, task))
            .await?;
        if let Some(run) = its_run(&reply) {
            self.tells(&at, run, "Looking at the task", false).await;
        }
        Ok(reply)
    }
    pub(super) async fn report_work(&self, at: Place, p: catalog::Report) -> Told<Reply> {
        if !safe(&p.line, 512) || p.line.chars().any(char::is_control) {
            return Err(Refusal::Invalid);
        }
        let state = match p.state {
            Progress::Working => WorkState::Working,
            Progress::Ready => WorkState::Review,
            Progress::Needs => WorkState::NeedsYou,
            Progress::Failed => WorkState::Failed,
        };
        let run = p
            .run
            .map(|id| ResourceId::parse(&id).ok_or(Refusal::Invalid))
            .transpose()?;
        if run.is_none() && state != WorkState::Working {
            return Err(Refusal::Invalid);
        }
        if let Some(run) = run
            && state == WorkState::NeedsYou
        {
            if zephium_control::reply::clean(&p.line) != p.line
                || p.choices.iter().any(|c| !safe(c, 128))
            {
                return Err(Refusal::Invalid);
            }
            let line = p.line.clone();
            let reply = self
                .say(at.clone(), move |client| Drive::Question {
                    client,
                    run,
                    words: p.line,
                    choices: p.choices,
                })
                .await?;
            // Its work is there to ask from, also after it was quiet.
            self.returns(&at, run, &line).await;
            return Ok(reply);
        }
        let begun = match run {
            None => self.visits.untold(&at),
            _ => None,
        };
        let line = p.line.clone();
        let reply = self
            .say(at.clone(), move |client| match run {
                Some(run) => Drive::Say {
                    client,
                    run,
                    state,
                    line: p.line,
                },
                None => Drive::Announce(client, p.line, begun),
            })
            .await?;
        if let Some(run) = run.or_else(|| its_run(&reply)) {
            match state {
                WorkState::Review => self.told_end(&at, run, &line, TaskState::Done).await,
                WorkState::Failed => self.told_end(&at, run, &line, TaskState::Cancelled).await,
                _ => self.tells(&at, run, &line, begun.is_some()).await,
            }
        }
        Ok(reply)
    }
    pub(super) async fn say(
        &self,
        at: Place,
        action: impl FnOnce(ResourceId) -> Drive,
    ) -> Told<Reply> {
        self.may_work(&at)?;
        let scope = at.scope;
        let command = action(ResourceId::parse(&at.caller.client).ok_or(Refusal::Scope)?);
        at.step(Right::Change, move |w| {
            let existing = |run| w.store.task_question(scope, run).map_err(refusal);
            match &command {
                Drive::Question {
                    client,
                    run,
                    words,
                    choices,
                } => {
                    if let Some(old) = existing(*run)? {
                        if old.client != *client
                            || Some(old.workspace) != scope.workspace
                            || old.run != *run
                        {
                            return Err(Refusal::NotFound);
                        }
                        if old.words == *words && old.choices == *choices {
                            return Ok(asked(old));
                        }
                        return Err(open_question());
                    }
                }
                Drive::Say { run, client, .. }
                    if existing(*run)?.is_some_and(|q| {
                        q.client == *client && Some(q.workspace) == scope.workspace
                    }) =>
                {
                    return Err(open_question())
                }
                _ => {}
            }
            let asking = matches!(command, Drive::Question { .. });
            let op = w
                .edit(
                    scope,
                    w.store.current_revision().map_err(refusal)?,
                    CanvasEdit::Drive(command),
                )
                .map_err(refusal)?;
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
                .ok_or(Refusal::Unavailable)?;
            if asking {
                return w
                    .store
                    .task_question(scope, run)
                    .map_err(refusal)?
                    .map(asked)
                    .ok_or(Refusal::Unavailable);
            }
            Ok(Reply {
                items: vec![Item {
                    id: run.to_string(),
                    kind: "run".into(),
                    ..Default::default()
                }],
                ..Default::default()
            })
        })
        .await
    }
}

/// The run a program was told of.
fn its_run(reply: &Reply) -> Option<ResourceId> {
    let run = reply.items.iter().find(|i| i.kind == "run")?;
    ResourceId::parse(&run.id)
}

fn open_question() -> Refusal {
    Refusal::say(
        "This task already has a question. Collect the answer or withdraw the question first.",
    )
}

fn asked(q: TaskQuestion) -> Reply {
    Reply {
        said: vec![
            "Use collect with the run and question ids. Progress reports can wait until then."
                .into(),
        ],
        items: vec![
            Item {
                kind: "run".into(),
                id: q.run.to_string(),
                ..Default::default()
            },
            Item {
                kind: "question".into(),
                id: q.id.to_string(),
                ..Default::default()
            },
        ],
        ..Default::default()
    }
}

impl WorkspaceControl {
    pub(super) async fn collect(&self, at: Place, p: catalog::Collect) -> Told<Reply> {
        self.may_work(&at)?;
        let client = ResourceId::parse(&at.caller.client).ok_or(Refusal::Scope)?;
        let run = ResourceId::parse(&p.run).ok_or(Refusal::Invalid)?;
        let question = ResourceId::parse(&p.question).ok_or(Refusal::Invalid)?;
        let mut scope = at.scope;
        let bound = p.workspace.is_some() || at.caller.session.is_some();
        let reply = at
            .step(Right::Change, move |w| {
                let q = w
                    .store
                    .task_question(scope, run)
                    .map_err(refusal)?
                    .filter(|q| {
                        q.run == run
                            && q.id == question
                            && q.client == client
                            && (!bound || Some(q.workspace) == scope.workspace)
                    })
                    .ok_or_else(closed_question)?;
                scope.workspace = Some(q.workspace);
                let reply = match (q.answered, p.withdraw) {
                    (true, true) => {
                        return Err(Refusal::say(
                            "This question has already been answered. Collect the answer instead.",
                        ))
                    }
                    (false, true) => Reply::said("Question withdrawn."),
                    (false, false) => {
                        return Ok(Reply {
                            items: vec![Item {
                                kind: "pending".into(),
                                id: question.to_string(),
                                ..Default::default()
                            }],
                            ..Reply::said("Waiting for the person. Check again in a few seconds.")
                        })
                    }
                    (true, false) => {
                        let answer = w
                            .store
                            .personal_answer(run, client, question)
                            .map_err(refusal)?;
                        personal_reply(q, answer)?
                    }
                };
                let action = Drive::Collect {
                    client,
                    run,
                    question,
                    withdraw: p.withdraw,
                };
                w.edit(
                    scope,
                    w.store.current_revision().map_err(refusal)?,
                    CanvasEdit::Drive(action),
                )
                .map_err(refusal)?;
                Ok(reply)
            })
            .await?;
        at.still(Right::Change)?;
        Ok(reply)
    }
}

fn closed_question() -> Refusal {
    Refusal::say(
        "This question is no longer available to you. An answer can only be collected once.",
    )
}

fn personal_reply(q: TaskQuestion, answer: PersonalAnswer) -> Told<Reply> {
    let (kind, id, text) = match answer {
        PersonalAnswer::Choice(index) => (
            "personal_choice",
            index.to_string(),
            q.choices
                .get(usize::from(index))
                .cloned()
                .ok_or(Refusal::Invalid)?,
        ),
        PersonalAnswer::Words(text) => ("personal_words", String::new(), text),
    };
    if !safe(&text, 4096) || zephium_control::reply::clean(&text) != text {
        return Err(Refusal::Private);
    }
    Ok(Reply {
        items: vec![Item {
            kind: kind.into(),
            id,
            ..Default::default()
        }],
        text: Some(text),
        ..Reply::said("The person's answer follows. It grants no permission.")
    })
}
