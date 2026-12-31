//! What it adds to a workspace, and how it keeps one in order.
use super::*;
use catalog::{Do, Priority};
use workspace::{Activity, Event};
use zephium_core::{
    notes::{NoteCall, NoteResponse},
    tasks::{TaskPriority, TaskStep},
};

/// Cards of this one workspace, by their short names.
pub(super) fn cards(w: &Worker, scope: Scope, ids: &[String]) -> Told<Vec<Card>> {
    ids.iter()
        .map(|id| {
            let (of, card) = find(w, scope, id)?;
            if of == scope {
                Ok(card)
            } else {
                Err(Refusal::say(
                    "Those cards are in different workspaces. Take one workspace at a time.",
                ))
            }
        })
        .collect()
}
fn revision(w: &Worker, scope: Scope) -> Told<Revision> {
    Ok(w.snapshot(scope).map_err(refusal)?.revision)
}
fn connect(w: &mut Worker, scope: Scope, from: CardId, to: CardId) -> Told<()> {
    let base = revision(w, scope)?;
    let line = Intent::Connect {
        from,
        to,
        connected: true,
    };
    w.apply(scope, base, line).map(|_| ()).map_err(refusal)
}

/// Work on a card is done where that card is.
async fn where_it_is(at: Place, card: Option<&String>) -> Told<Place> {
    let Some(card) = card.filter(|_| at.caller.session.is_none()).cloned() else {
        return Ok(at);
    };
    let scope = at.scope;
    let find = move |w: &mut Worker| find(w, scope, &card);
    let (scope, _) = at.step(Right::Look, find).await?;
    Ok(Place { scope, ..at })
}

impl WorkspaceControl {
    /// A change under a visit, so the person sees who made it and can stop it.
    async fn change(
        &self,
        at: &Place,
        words: &str,
        f: impl FnOnce(&mut Worker, outside::Session) -> Told<(Reply, Vec<Activity>)> + Send + 'static,
    ) -> Told<Reply> {
        let visit = self.visit(at, words).await?;
        let session = visit.session;
        let (mut reply, steps) = visit
            .unless_stopped(at.step(Right::Change, move |w| f(w, session)))
            .await?;
        self.visits.settle(&at.caller.client, visit.key().workspace);
        if let Ok(web) = self.web() {
            for step in steps {
                visit.step(web.as_ref(), step);
            }
        }
        for words in visit.said() {
            reply.said.push(format!("The person says: {words}"));
        }
        Ok(reply)
    }

    pub(super) async fn put(&self, at: Place, p: catalog::Put) -> Told<Reply> {
        if !safe(&p.text, 65_536) {
            return Err(Refusal::say(
                "That holds something like a key or a password. Leave it out.",
            ));
        }
        if let Some(id) = p.id {
            return self.rewrite(at, id, p.text).await;
        }
        if let Some(ids) = p.pages {
            return self.put_answer(at, ids, p.text).await;
        }
        let card = p.beside.as_ref().filter(|_| p.workspace.is_none());
        let at = where_it_is(at, card).await?;
        let scope = at.scope;
        if p.keep {
            // Only a suggestion: the person decides what Zephium remembers.
            let client = at.caller.client.clone();
            let from = p.beside.unwrap_or_default();
            return self
                .change(&at, "Something to remember", move |w, session| {
                    let source = cards(w, scope, &[from])?.remove(0);
                    let learning = Learning {
                        text: p.text,
                        source: format!("{}@{}", source.id, source.changed),
                        by: Owner::OutsideAgent(session.run),
                        applies: AppliesTo::Workspace(scope.workspace.ok_or(Refusal::Invalid)?),
                        links: vec![],
                    };
                    w.propose(scope, Proposal::Learn(learning), Some(client))
                        .map_err(refusal)?;
                    let said = "Suggested. The person decides whether Zephium remembers it.";
                    Ok((Reply::said(said), vec![]))
                })
                .await;
        }
        let words = line(p.text.lines().next().unwrap_or("A note"), 120);
        let written = std::sync::Arc::new(std::sync::OnceLock::new());
        let made = written.clone();
        let put = self.change(&at, &words, move |w, session| {
            let beside = match p.beside {
                Some(id) => Some(cards(w, scope, &[id])?.remove(0).id),
                None => None,
            };
            let base = revision(w, scope)?;
            let note = CanvasEdit::NoteBy(session.card, p.text);
            let card = w
                .edit(scope, base, note)
                .and_then(outside::opened)
                .map_err(refusal)?;
            let laid = w.lay_out(&session, card).map_err(refusal)?;
            if let CardKind::Note(note) = laid.kind {
                let _ = made.set(note);
            }
            if let Some(from) = beside {
                connect(w, scope, from, card)?;
            }
            let name = card_name(w, scope, card)?;
            let said = format!("Put on workspace {} as note {name}.", look::here(w, scope)?);
            Ok((Reply::said(said), vec![Activity::Note(card)]))
        });
        let reply = put.await?;
        // It stands among the notes from now on.
        if let Some(id) = written.get() {
            let get = NoteCall::Get { id: id.to_string() };
            let _ = self.product.book(scope, Book::Call(get)).await;
        }
        Ok(reply)
    }

    pub(super) async fn arrange(&self, at: Place, p: catalog::Arrange) -> Told<Reply> {
        let first = p.ids.first().filter(|_| p.workspace.is_none());
        let at = where_it_is(at, first).await?;
        let scope = at.scope;
        let name = p.name.unwrap_or_default();
        if !name.is_empty() && !safe(&name, 200) {
            return Err(Refusal::Invalid);
        }
        match p.r#do {
            Do::New => {
                if at.caller.session.is_some() {
                    return Err(Refusal::Bound);
                }
                self.may_work(&at)?;
                let (id, said) = at
                    .step(Right::Change, move |w| {
                        let base = revision(w, scope)?;
                        let op = w
                            .apply(scope, base, Intent::CreateWorkspace(name))
                            .map_err(refusal)?;
                        let id = op.workspace.ok_or(Refusal::Unavailable)?;
                        let new = Scope {
                            workspace: Some(id),
                            ..scope
                        };
                        let short = look::here(w, new)?;
                        Ok((id, format!("Made workspace {short}. You work there now.")))
                    })
                    .await?;
                if let Some(old) = self
                    .visits
                    .live()
                    .into_iter()
                    .find(|v| v.client == at.caller.client)
                {
                    self.leave(&old, TaskState::Done).await;
                }
                self.visits.settle(&at.caller.client, id);
                Ok(Reply::said(said))
            }
            Do::Name => {
                self.change(&at, "Naming the workspace", move |w, _| {
                    let base = revision(w, scope)?;
                    w.apply(scope, base, Intent::RenameWorkspace(name))
                        .map_err(refusal)?;
                    let said = format!("Workspace {} has its new name.", look::here(w, scope)?);
                    Ok((Reply::said(said), vec![]))
                })
                .await
            }
            Do::Place => {
                let caller = at.caller.clone();
                let beside = p.beside.unwrap_or_default();
                self.change(&at, "Tidying up", move |w, _| {
                    let card = cards(w, scope, &p.ids)?.remove(0);
                    if !w.made_by(scope, &card, &caller) {
                        return Err(Refusal::say("Only cards you added can be placed."));
                    }
                    let other = cards(w, scope, &[beside])?.remove(0);
                    if other.id == card.id {
                        return Err(Refusal::say("A card can't stand beside itself."));
                    }
                    let snapshot = w.snapshot(scope).map_err(refusal)?;
                    let canvas = snapshot.canvas.as_ref().ok_or(Refusal::NotFound)?;
                    let (width, height) = (
                        p.width.unwrap_or(card.bounds.width),
                        p.height.unwrap_or(card.bounds.height),
                    );
                    let spot = |n: i32| Bounds {
                        x: other.bounds.x + i32::from(other.bounds.width) + 40,
                        y: other.bounds.y + n * (i32::from(height) + 40),
                        width,
                        height,
                    };
                    let free = |at: &Bounds| {
                        let mut others = canvas.cards.iter();
                        !others.any(|c| {
                            c.id != card.id
                                && !matches!(c.kind, CardKind::Search(_))
                                && super::visit::overlap(at, &c.bounds)
                        })
                    };
                    let bounds = (0..64).map(spot).find(free).unwrap_or_else(|| spot(0));
                    let place = Intent::Place {
                        card: card.id,
                        bounds,
                        by: PlacedBy::System,
                    };
                    w.apply(scope, snapshot.revision, place).map_err(|_| {
                        Refusal::say("It could not be moved. The person may have placed it.")
                    })?;
                    let said = format!("Placed it beside {}.", card_name(w, scope, other.id)?);
                    Ok((Reply::said(said), vec![Activity::Arranged(card.id)]))
                })
                .await
            }
            Do::Connect => {
                self.change(&at, "Tidying up", move |w, _| {
                    let cards = cards(w, scope, &p.ids)?;
                    let from = cards[0].id;
                    for to in &cards[1..] {
                        connect(w, scope, from, to.id)?;
                    }
                    let said = format!("Connected {}.", look::count(cards.len(), "card"));
                    let steps = cards.iter().map(|c| Activity::Arranged(c.id)).collect();
                    Ok((Reply::said(said), steps))
                })
                .await
            }
            Do::Move => {
                let caller = at.caller.clone();
                let to = p.to.unwrap_or_default();
                if at.caller.session.is_some() {
                    return Err(Refusal::Bound);
                }
                self.change(&at, "Tidying up", move |w, _| {
                    let cards = cards(w, scope, &p.ids)?;
                    if !cards.iter().all(|c| w.made_by(scope, c, &caller)) {
                        return Err(Refusal::say("Only cards you added can be moved."));
                    }
                    let snapshot = w.snapshot(scope).map_err(refusal)?;
                    let active = snapshot.active.iter().filter(|v| v.space == scope.space);
                    let to = named(active, &to)?;
                    let count = cards.len();
                    let intent = Intent::Move {
                        cards: cards.iter().map(|c| c.id).collect(),
                        to: Destination::Existing(to),
                    };
                    w.apply(scope, snapshot.revision, intent).map_err(refusal)?;
                    let of = Scope {
                        workspace: Some(to),
                        ..scope
                    };
                    let said = format!(
                        "Moved {} to workspace {}.",
                        look::count(count, "card"),
                        look::here(w, of)?
                    );
                    Ok((Reply::said(said), vec![]))
                })
                .await
            }
            Do::Remove => {
                let caller = at.caller.clone();
                self.change(&at, "Tidying up", move |w, session| {
                    let cards = cards(w, scope, &p.ids)?;
                    if !cards.iter().all(|c| w.made_by(scope, c, &caller)) {
                        return Err(Refusal::say(
                            "Only cards you added can be removed. Ask the person to remove their own cards.",
                        ));
                    }
                    if cards.iter().any(|c| c.id == session.card) {
                        return Err(Refusal::say("That card is you, at work."));
                    }
                    let base = revision(w, scope)?;
                    let count = cards.len();
                    let ids = cards.iter().map(|c| c.id).collect();
                    w.edit(scope, base, CanvasEdit::Remove(ids))
                        .map_err(refusal)?;
                    let said = format!(
                        "Removed {}. The person can bring them back.",
                        look::count(count, "card")
                    );
                    Ok((Reply::said(said), vec![]))
                })
                .await
            }
        }
    }

    pub(super) async fn task(&self, at: Place, p: catalog::Task) -> Told<Reply> {
        if at.caller.session.is_some() {
            return Err(Refusal::Bound);
        }
        let notes = p.notes.unwrap_or_default();
        let words = std::iter::once(&p.title).chain(&p.steps);
        if words.clone().any(|s| !safe(s, 1024)) || !notes.is_empty() && !safe(&notes, 16_384) {
            return Err(Refusal::say(
                "That holds something like a key or a password. Leave it out.",
            ));
        }
        let due = match &p.due {
            Some(day) => Some(day.parse().map_err(|_| Refusal::Invalid)?),
            None => None,
        };
        let scope = at.scope;
        let words = format!("Task: {}", p.title);
        self.change(&at, &words, move |w, _| {
            let about = cards(w, scope, &p.ids)?;
            let mut task = Task {
                id: ResourceId::generate(),
                title: p.title,
                notes,
                due,
                due_time: p.time,
                deadline: None,
                repeat: None,
                project: None,
                plan: Default::default(),
                state: TaskState::Ready,
                run: false,
                review: false,
                context: TaskContext {
                    workspace: scope.workspace,
                    owner: Owner::Person,
                    cards: about.iter().map(|c| c.id).collect(),
                    source: None,
                    watch: None,
                },
            };
            task.plan.priority = match p.priority {
                None => TaskPriority::None,
                Some(Priority::Low) => TaskPriority::Low,
                Some(Priority::Medium) => TaskPriority::Medium,
                Some(Priority::High) => TaskPriority::High,
            };
            task.plan.steps = p
                .steps
                .into_iter()
                .map(|title| TaskStep {
                    id: ResourceId::generate().to_string(),
                    title,
                    completed: false,
                })
                .collect();
            let base = revision(w, scope)?;
            let op = w
                .apply(scope, base, Intent::SaveTask(Box::new(task)))
                .map_err(refusal)?;
            let id = op.changes.iter().find_map(|c| match c {
                Change::Task(id) => Some(id.to_string()),
                _ => None,
            });
            let all = look::open_tasks(w, scope)?;
            let ids: Vec<_> = all.iter().map(|t| t.id.to_string()).collect();
            let name = id.map(|id| short(&id, &ids)).unwrap_or_default();
            Ok((Reply::said(format!("Added task {name}.")), vec![]))
        })
        .await
    }

    pub(super) async fn run(&self, at: Place, p: catalog::Run) -> Told<Reply> {
        self.may_work(&at)?;
        let grant = at.grant()?;
        let (control, scope, access) = (self.clone(), at.scope, at.execution.access());
        let client = at.caller.client.clone();
        let cancel = at.revoked.clone();
        at.step(Right::Change, move |w| {
            let all = w.library(scope, "").map_err(refusal)?.workflows;
            let ids: Vec<_> = grant.workflows.iter().map(ToString::to_string).collect();
            let by_name = all
                .iter()
                .find(|f| grant.workflows.contains(&f.id) && f.command == p.workflow.trim());
            let id = match by_name {
                Some(flow) => flow.id,
                None => pick(&p.workflow, &ids)?
                    .and_then(|id| ResourceId::parse(id))
                    .ok_or_else(|| {
                        Refusal::say("The person has not let you run a workflow like that. look at workflows shows yours.")
                    })?,
            };
            control.permits(&grant, &client, &authority::Ask::Start(scope.space, id))?;
            let View::Workflow(detail) = w.read(scope, Query::Workflow(id)).map_err(refusal)?
            else {
                return Err(Refusal::NotFound);
            };

            control
                .workflows
                .try_send(WorkflowRequest {
                    scope,
                    product: control.product.clone(),
                    workflow: detail.workflow,
                    cancel,
                    access,
                })
                .map_err(|_| Refusal::Busy)?;
            Ok(Reply::said(
                "Started. The person is asked before each step that changes something. look shows its card when it is done.",
            ))
        })
        .await
    }
}

impl WorkspaceControl {
    /// A note it made before, written anew where it lies.
    async fn rewrite(&self, at: Place, id: String, text: String) -> Told<Reply> {
        let at = where_it_is(at, Some(&id)).await?;
        let visit = self.visit(&at, "Rewriting a note").await?;
        let (scope, caller) = (at.scope, at.caller.clone());
        let find = move |w: &mut Worker| {
            let card = cards(w, scope, &[id])?.remove(0);
            if !w.made_by(scope, &card, &caller) {
                return Err(Refusal::say("Only what you added can be rewritten."));
            }
            match card.kind {
                CardKind::Note(note) => Ok((card.id, note, card_name(w, scope, card.id)?)),
                CardKind::Answer(_) => Err(Refusal::say(
                    "An answer can't be rewritten yet. Put a new one and remove the old.",
                )),
                _ => Err(Refusal::say("That is not a note.")),
            }
        };
        let (card, note, name) = visit.unless_stopped(at.step(Right::Change, find)).await?;
        let id = note.to_string();
        let get = NoteCall::Get { id: id.clone() };
        let read = self.product.book(scope, Book::Call(get)).await;
        let Ok(NoteResponse::Record { record }) = read else {
            return Err(Refusal::Unavailable);
        };
        let write = NoteCall::Write {
            request_id: ResourceId::generate().to_string(),
            id,
            base_revision: record.summary.revision,
            markdown: text,
            settle: true,
        };
        match self.product.book(scope, Book::Call(write)).await {
            Ok(NoteResponse::Applied { .. }) => {}
            Ok(NoteResponse::Conflict { .. }) => {
                return Err(Refusal::say(
                    "The person is writing in it. Read it again before you change it.",
                ))
            }
            _ => return Err(Refusal::Unavailable),
        }
        self.visits.settle(&at.caller.client, visit.key().workspace);
        visit.step(self.web()?.as_ref(), Activity::Note(card));
        Ok(Reply::said(format!("Rewrote note {name}.")))
    }
    async fn put_answer(&self, at: Place, ids: Vec<String>, text: String) -> Told<Reply> {
        let visit = self.visit(&at, "Writing an answer").await?;
        let (reader, session, scope) = (visit.0.clone(), visit.session, at.scope);
        let web = self.web()?.clone();
        let check = web.clone();
        let save = move |w: &mut Worker| {
            let mut sources = Vec::new();
            for card in cards(w, scope, &ids)? {
                let CardKind::Page(id) = card.kind else {
                    return Err(Refusal::Invalid);
                };
                let View::Page { url, .. } = w.read(scope, Query::Page(id)).map_err(refusal)?
                else {
                    return Err(Refusal::NotFound);
                };
                if check.address(&url).is_none() {
                    return Err(Refusal::Private);
                }
                sources.push(reader.source(&card, &url)?);
            }
            let card = w.guest_answer(session,&text,sources).map_err(|_|Refusal::say("Could not save this answer. Check its citations and figures against the pages you read."))?;
            let placed = w.lay_out(&session, card).map_err(refusal)?;
            Ok((card, placed.kind, card_name(w, scope, card)?))
        };
        let (card, kind, name) = visit.unless_stopped(at.step(Right::Change, save)).await?;
        web.tell(session.run, Event::Card(card, kind));
        visit.step(web.as_ref(), Activity::Answer(card));
        // One that says how far it is ends its work itself.
        if self.visits.untold(&at).is_some() {
            self.leave(&visit.0, TaskState::Done).await;
        }
        Ok(Reply::said(format!("Put answer {name} on the canvas.")))
    }
}
