//! What there is: cards, workspaces, tasks and what the person taught Zephium.
use super::*;
use catalog::At;

const ROWS: usize = 50;

impl WorkspaceControl {
    pub(super) async fn look(&self, at: Place, p: catalog::Look) -> Told<Reply> {
        if matches!(p.at, At::Parts) {
            return Ok(super::show::list());
        }
        let scope = at.scope;
        let from = p.from.map_or(0, |n| n.saturating_sub(1)) as usize;
        let caller = at.caller.clone();
        let sites = at.grant()?.sites;
        let flows = at.grant()?.workflows;
        let what = p.at;
        let mut reply = at
            .step(Right::Look, move |w| {
                let rows = match what {
                    At::Skills | At::Knowledge | At::Workspaces if caller.session.is_some() => {
                        return Err(Refusal::Bound)
                    }
                    At::Cards => cards(w, scope, &caller, &sites)?,
                    At::Workspaces => workspaces(w, scope)?,
                    At::Tasks => tasks(w, scope, caller.session.is_some())?,
                    At::Knowledge => knowledge(w, scope)?,
                    At::Skills => skills(w, scope)?,
                    At::Workflows => workflows(w, scope, &flows)?,
                    At::Parts => vec![],
                };
                let name = here(w, scope)?;
                Ok(Reply {
                    said: vec![match what {
                        At::Cards => {
                            format!("Workspace {name}, {}.", count(rows.len(), "card"))
                        }
                        At::Workspaces => {
                            format!("{}. You work in {name}.", count(rows.len(), "workspace"))
                        }
                        At::Tasks => format!("{}.", count(rows.len(), "open task")),
                        At::Knowledge => format!("{} kept.", count(rows.len(), "thing")),
                        At::Skills => format!(
                            "{}. read takes the id for the whole text.",
                            count(rows.len(), "skill")
                        ),
                        At::Workflows => format!("{} you may run.", count(rows.len(), "workflow")),
                        At::Parts => String::new(),
                    }],
                    items: rows,
                    ..Reply::default()
                })
            })
            .await?;
        let all = reply.items.len();
        reply.items = reply.items.into_iter().skip(from).take(ROWS).collect();
        if from + ROWS < all {
            let at = serde_json::json!(what);
            let at = at.as_str().unwrap_or("cards");
            reply.more = Some(format!("look at {at} from {}", from + ROWS + 1));
        }
        Ok(reply)
    }
}

pub(super) fn count(n: usize, one: &str) -> String {
    if n == 1 {
        format!("1 {one}")
    } else {
        format!("{n} {one}s")
    }
}

/// The short name of the workspace itself.
pub(super) fn here(w: &Worker, scope: Scope) -> Told<String> {
    let snapshot = w.snapshot(scope).map_err(refusal)?;
    let ids: Vec<_> = snapshot
        .active
        .iter()
        .filter(|v| v.space == scope.space)
        .map(|v| v.id.to_string())
        .collect();
    let id = scope.workspace.ok_or(Refusal::NotFound)?;
    Ok(short(&id.to_string(), &ids))
}

pub(super) fn kind(kind: &CardKind) -> &'static str {
    match kind {
        CardKind::Page(_) => "page",
        CardKind::Note(_) => "note",
        CardKind::Answer(_) => "answer",
        CardKind::Calendar => "calendar",
        CardKind::Table(_) => "table",
        CardKind::Image(_) => "picture",
        CardKind::File(_) => "file",
        CardKind::Search(_) => "search",
        CardKind::AgentSession(_) | CardKind::Objective(_) => "agent",
        CardKind::Piece(_) => "piece",
        CardKind::WorkflowBoard(_) => "workflow",
        CardKind::Artifact { .. } => "result",
        CardKind::Task(_) => "task",
    }
}

fn cards(w: &Worker, scope: Scope, caller: &Caller, sites: &[String]) -> Told<Vec<Item>> {
    let canvas = w
        .snapshot(scope)
        .map_err(refusal)?
        .canvas
        .ok_or(Refusal::NotFound)?;
    let ids: Vec<_> = canvas.cards.iter().map(|c| c.id.to_string()).collect();
    let name = |id: CardId| short(&id.to_string(), &ids);
    let mut rows = Vec::new();
    for card in &canvas.cards {
        let mut facts = Vec::new();
        let mut title = open_words(&card.title);
        if let CardKind::AgentSession(run) = card.kind
            && let Some(row) = w.records.sessions.get(&run)
            && row.session.scope == scope
            && let Some(step) = row
                .steps
                .last()
                .filter(|s| safe(s, 512) && !s.contains("://"))
        {
            facts.push(step.clone())
        }
        let own = w.made_by(scope, card, caller);
        if let CardKind::Page(id) = card.kind {
            let View::Page { title: at, url, .. } =
                w.read(scope, Query::Page(id)).map_err(refusal)?
            else {
                return Err(Refusal::NotFound);
            };
            let public = canvas.pages.get(&card.id).is_some_and(|p| p.anonymous);
            match WorkContextTabV1::from_page(&at, &url) {
                Some(page) => {
                    title = page.title;
                    let known = sites::site_of(&url).is_some_and(|s| sites.contains(&s));
                    facts.push(page.host);
                    if !public && !known {
                        facts.push("the person's own page, reading it asks them".into());
                    }
                }
                // Not even its name.
                None => {
                    title = String::new();
                    facts.push("private".into());
                }
            }
        }
        if own {
            facts.push("yours".into());
        }
        let to: Vec<_> = canvas
            .connections
            .iter()
            .filter(|(from, _)| *from == card.id)
            .map(|(_, to)| name(*to))
            .take(8)
            .collect();
        if !to.is_empty() {
            facts.push(format!("leads to {}", to.join(" ")));
        }
        rows.push(Item {
            id: name(card.id),
            kind: kind(&card.kind).into(),
            title,
            facts: facts.join(", "),
            text: String::new(),
        });
    }
    Ok(rows)
}

/// A workspace as the person sees it named.
pub(super) fn called(v: &Workspace) -> String {
    if v.day.is_some() {
        "Today".into()
    } else if v.name.is_empty() {
        v.hint.as_deref().map(open_words).unwrap_or_default()
    } else {
        open_words(&v.name)
    }
}
fn workspaces(w: &Worker, scope: Scope) -> Told<Vec<Item>> {
    let snapshot = w.snapshot(scope).map_err(refusal)?;
    let active: Vec<_> = snapshot
        .active
        .iter()
        .filter(|v| v.space == scope.space)
        .collect();
    let ids: Vec<_> = active.iter().map(|v| v.id.to_string()).collect();
    let rows = active.iter().map(|v| Item {
        id: short(&v.id.to_string(), &ids),
        kind: "workspace".into(),
        title: called(v),
        facts: v.day.map(|d| d.to_string()).unwrap_or_default(),
        text: String::new(),
    });
    Ok(rows.collect())
}

/// Everything still to do in the space, not only in this workspace.
pub(super) fn open_tasks(w: &Worker, scope: Scope) -> Told<Vec<Task>> {
    let (mut all, mut after) = (Vec::new(), None);
    loop {
        let View::Tasks(rows) = w.read(scope, Query::Tasks { after }).map_err(refusal)? else {
            return Err(Refusal::Unavailable);
        };
        let last = rows.len() < 100;
        after = rows.last().map(|t| t.id);
        all.extend(rows.into_iter().filter(|t| !t.run && !t.state.closed()));
        if last || all.len() >= 1000 {
            return Ok(all);
        }
    }
}
fn tasks(w: &Worker, scope: Scope, bound: bool) -> Told<Vec<Item>> {
    let mut all = open_tasks(w, scope)?;
    if bound {
        all.retain(|t| t.context.workspace == scope.workspace)
    }
    let ids: Vec<_> = all.iter().map(|t| t.id.to_string()).collect();
    Ok(all
        .iter()
        .map(|t| Item {
            id: short(&t.id.to_string(), &ids),
            kind: "task".into(),
            title: open_words(&t.title),
            facts: task_facts(t),
            text: String::new(),
        })
        .collect())
}
pub(super) fn task_facts(t: &Task) -> String {
    use zephium_core::tasks::TaskPriority as P;
    let mut facts = Vec::new();
    if let Some(day) = t.due {
        let time = t.due_time.as_deref().unwrap_or_default();
        facts.push(format!("due {day} {time}").trim_end().to_owned());
    }
    match t.plan.priority {
        P::None => {}
        P::Low => facts.push("low priority".into()),
        P::Medium => facts.push("medium priority".into()),
        P::High => facts.push("high priority".into()),
        P::Urgent => facts.push("urgent".into()),
    }
    let steps = &t.plan.steps;
    if !steps.is_empty() {
        let done = steps.iter().filter(|s| s.completed).count();
        facts.push(format!("{done} of {} steps done", steps.len()));
    }
    facts.join(", ")
}

fn knowledge(w: &Worker, scope: Scope) -> Told<Vec<Item>> {
    let known = w.library(scope, "").map_err(refusal)?.knowledge;
    Ok(known
        .into_iter()
        .map(|k| Item {
            title: k.page.text,
            facts: if k.page.source == TOLD {
                "the person said it".into()
            } else {
                String::new()
            },
            ..Item::default()
        })
        .collect())
}
fn skills(w: &Worker, scope: Scope) -> Told<Vec<Item>> {
    let own = w.library(scope, "").map_err(refusal)?.skills;
    Ok(workspace::describe(&own)
        .into_iter()
        .filter(|s| safe(&s.body, 65_536))
        .map(|s| Item {
            id: skill(&s.name),
            title: s.name,
            text: s.hint,
            ..Item::default()
        })
        .collect())
}
/// The id of a skill: one word, so that it needs no quoting.
pub(super) fn skill(name: &str) -> String {
    let words = name.split(|c: char| !c.is_alphanumeric());
    let words: Vec<_> = words.filter(|w| !w.is_empty()).collect();
    format!("skill:{}", words.join("-").to_lowercase())
}
fn workflows(w: &Worker, scope: Scope, allowed: &[ResourceId]) -> Told<Vec<Item>> {
    let all = w.library(scope, "").map_err(refusal)?.workflows;
    let all: Vec<_> = all.iter().filter(|f| allowed.contains(&f.id)).collect();
    let ids: Vec<_> = all.iter().map(|f| f.id.to_string()).collect();
    Ok(all
        .iter()
        .map(|f| Item {
            id: short(&f.id.to_string(), &ids),
            kind: "workflow".into(),
            title: f.command.clone(),
            ..Item::default()
        })
        .collect())
}

impl WorkspaceControl {
    pub(super) async fn time(&self, at: Place) -> Told<Reply> {
        self.may_work(&at)?;
        if at.caller.session.is_some() {
            return Err(Refusal::Bound);
        }
        let scope = at.scope;
        at.step(Right::Change, move |w| {
            let rows = w
                .store
                .today_by_workspace(scope, hours::local_ms())
                .map_err(refusal)?;
            let mut reply = Reply::said(if rows.is_empty() {
                "No time recorded in this space today."
            } else {
                "Time recorded today in this space, busiest workspaces first."
            });
            for (name, ms) in rows {
                let minutes = ms / 60_000;
                let facts = match minutes {
                    0 => "Under a minute".into(),
                    1..60 => format!("{minutes} min"),
                    _ => format!("{} h {} min", minutes / 60, minutes % 60),
                };
                reply.items.push(Item {
                    title: open_words(&name),
                    facts,
                    ..Item::default()
                });
            }
            Ok(reply)
        })
        .await
    }

    pub(super) async fn question(&self, at: Place, p: catalog::Ask) -> Told<Reply> {
        if !safe(&p.question, 4096) {
            return Err(Refusal::Private);
        }
        let visit = self.visit(&at, &p.question).await?;
        let web = self.web()?;
        web.tell(
            visit.session.run,
            workspace::Event::Step(workspace::Activity::Writing),
        );
        let answer = visit
            .unless_stopped(async {
                web.question(visit.key(), p.question).await.map_err(|_| {
                    Refusal::say(
                        "Zephium could not answer. Check the agent in Settings or try again later.",
                    )
                })
            })
            .await?;
        at.still(Right::Change)?;
        if !safe(&answer, 32768) {
            return Err(Refusal::Private);
        }
        Ok(Reply {
            text: Some(answer),
            ..Reply::default()
        })
    }
}
