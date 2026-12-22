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
        self.say(at, move |client| Drive::Take(client, task)).await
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
        self.say(at, move |client| match run {
            Some(run) => Drive::Say {
                client,
                run,
                state,
                line: p.line,
            },
            None => Drive::Announce(client, p.line),
        })
        .await
    }
    async fn say(&self, at: Place, action: impl FnOnce(ResourceId) -> Drive) -> Told<Reply> {
        self.may_work(&at)?;
        let scope = at.scope;
        let command = action(ResourceId::parse(&at.caller.client).ok_or(Refusal::Scope)?);
        at.step(Right::Change, move |w| {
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
