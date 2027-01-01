//! Decisions use facts supplied by the profile, never by the caller.
use crate::{
    workspace::{Effect, Key},
    App, CardId, Destination, Intent, Open, Origin, Owner, ResourceId, Revision, Scope, SpaceId,
    Task, WorkspaceId, MAX_SELECTION,
};
use std::time::Duration;
use zephium_control::catalog::Asks;
use zephium_core::ids::WindowId;

#[derive(Clone, Copy)]
pub enum Caller<'a> {
    Person(WindowId),
    Agent(Key),
    Outside {
        client: &'a str,
        grant: Option<Grant<'a>>,
    },
    Workflow(ResourceId),
}

#[derive(Clone, Copy)]
pub struct Grant<'a> {
    pub client: &'a str,
    pub space: SpaceId,
    pub change: bool,
    pub pages: bool,
    pub workflows: &'a [ResourceId],
}

/// Borrowed facts from the exact frame that issued a person's edit.
pub struct WindowFacts<'a> {
    pub space: SpaceId,
    pub apps: &'a [App],
    pub cards: &'a std::collections::BTreeMap<CardId, Revision>,
    pub pages: &'a std::collections::HashSet<CardId>,
    pub space_shown: &'a (dyn Fn(SpaceId) -> bool + Sync),
    pub active: &'a (dyn Fn(WorkspaceId) -> bool + Sync),
    pub search: &'a (dyn Fn(CardId) -> bool + Sync),
    pub known: &'a (dyn Fn(ResourceId) -> bool + Sync),
    pub task: &'a (dyn Fn(ResourceId) -> Option<&'a Task> + Sync),
}
impl WindowFacts<'_> {
    /// A person writes tasks of their own and changes the ones they see. Who
    /// does it, its pages and what it watches stay as they were, and a run is
    /// nobody's to rewrite.
    fn may_save(old: Option<&Task>, task: &Task) -> bool {
        let of = &task.context;
        !task.run
            && !task.review
            && match old {
                Some(old) => !old.run && old.context == *of,
                None => {
                    matches!(of.owner, Owner::Person | Owner::Agent)
                        && of.workspace.is_none()
                        && of.cards.is_empty()
                        && of.source.is_none()
                        && of.watch.is_none()
                }
            }
    }

    fn permits(&self, intent: &Intent) -> bool {
        let has = |id: &CardId| self.cards.contains_key(id);
        let page = |o: &Open| matches!(o, Open::Page { .. } | Open::Picture { .. });
        match intent {
            Intent::Open { origin, content } => match origin {
                Origin::Result(id, _) => {
                    (self.search)(*id)
                        && matches!(content,Open::Batch(items) if items.len()==1 && page(&items[0].0))
                }
                Origin::Search(id) => {
                    (self.search)(*id)
                        && matches!(content,Open::Batch(items) if items.len()<=MAX_SELECTION && items.iter().all(|(item,_)|page(item)))
                }
                Origin::App(id) => {
                    self.apps.iter().any(|app| app.id == *id)
                        && matches!(content, Open::Page { .. })
                }
                Origin::Card(id) => has(id) && matches!(content, Open::Page { .. }),
                Origin::External => matches!(content, Open::Page { .. }),
                Origin::Field => matches!(content, Open::Page { .. } | Open::Extension { .. }),
                Origin::Agent(_) => false,
            },
            Intent::Move { cards, to } => {
                cards.iter().all(has)
                    && match to {
                        Destination::Existing(id) => (self.active)(*id),
                        Destination::New { space, .. } => {
                            *space == self.space || (self.space_shown)(*space)
                        }
                    }
            }
            Intent::Split { cards, .. } => cards.iter().all(has),
            // The store looks for both in the workspace this window shows, and
            // for the days of a subject in its space.
            Intent::Merge { .. } | Intent::Gather { .. } => true,
            Intent::SetOpen(id, _) | Intent::PageChanged { card: id, .. } => {
                self.pages.contains(id) || matches!(intent, Intent::SetOpen(..)) && has(id)
            }
            Intent::SaveSpace(s) => s.id == self.space,
            // The store refuses an address that is not a page's.
            Intent::SaveApp(_) => true,
            Intent::RemoveApp(id) => self.apps.iter().any(|app| app.id == *id),
            Intent::Correct(id, _) | Intent::Forget(id) => (self.known)(*id),
            Intent::SaveTask(task) => Self::may_save((self.task)(task.id), task),
            Intent::Complete(id) => (self.task)(*id).is_some_and(|t| !t.run),
            Intent::Reviewed(id) => (self.task)(*id).is_some_and(|t| t.run),
            Intent::RenameWorkspace(_) | Intent::Camera(_) | Intent::CreateWorkspace(_) => true,
            _ => false,
        }
    }
}
#[derive(Clone, Copy)]
pub enum Ask<'a> {
    Edit {
        issued: WindowId,
        facts: &'a WindowFacts<'a>,
        intent: &'a Intent,
    },
    Window {
        issued: WindowId,
        in_scope: bool,
    },
    Identity,
    Read(SpaceId),
    Change(SpaceId),
    Page(SpaceId),
    Start(SpaceId, ResourceId),
    Run(Scope),
    Card {
        scope: Scope,
        revision_matches: bool,
    },
    Act {
        owner: ResourceId,
        effect: Effect,
        approved: bool,
    },
    Step {
        workflow: ResourceId,
        effect: Effect,
        approved: bool,
    },
}

#[derive(Debug, PartialEq, Eq)]
pub enum Refusal {
    Scope,
    Stale,
}
#[derive(Debug, PartialEq, Eq)]
pub enum Decision {
    Allowed,
    Refused(Refusal),
    NeedsYou(Effect),
}

pub fn admit(caller: Caller<'_>, ask: &Ask) -> Decision {
    use Caller::*;
    use Decision::*;
    match (caller, *ask) {
        (
            Person(id),
            Ask::Edit {
                issued,
                facts,
                intent,
            },
        ) if id == issued && facts.permits(intent) => Allowed,
        (
            Person(id),
            Ask::Window {
                issued,
                in_scope: true,
            },
        ) if id == issued => Allowed,
        (Agent(key), Ask::Run(scope)) if scope == key.scope() => Allowed,
        (
            Agent(key),
            Ask::Card {
                scope,
                revision_matches,
            },
        ) if scope == key.scope() => {
            if revision_matches {
                Allowed
            } else {
                Refused(Refusal::Stale)
            }
        }
        (
            Agent(Key { run: id, .. }),
            Ask::Act {
                owner,
                effect,
                approved,
            },
        )
        | (
            Workflow(id),
            Ask::Step {
                workflow: owner,
                effect,
                approved,
            },
        ) if owner == id => {
            if approved || effect.reach().asks() == Asks::Once {
                Allowed
            } else {
                NeedsYou(effect)
            }
        }
        (Outside { client, .. }, Ask::Identity) if ResourceId::parse(client).is_some() => Allowed,
        (
            Outside {
                client,
                grant: Some(g),
            },
            request,
        ) if client == g.client => {
            let yes = match request {
                Ask::Read(s) => s == g.space,
                Ask::Page(s) => s == g.space && g.pages,
                Ask::Change(s) => s == g.space && g.change,
                Ask::Start(s, id) => s == g.space && g.change && g.workflows.contains(&id),
                _ => false,
            };
            if yes {
                Allowed
            } else {
                Refused(Refusal::Scope)
            }
        }
        _ => Refused(Refusal::Scope),
    }
}

pub fn current(age: Duration, same_document: bool, shown: bool, untouched: bool) -> bool {
    age < Duration::from_secs(120) && same_document && shown && untouched
}

#[test]
fn callers_and_requests() {
    use Ask::*;
    use Decision::*;
    let id = ResourceId::generate();
    let key = Key {
        profile: 1.into(),
        space: 2.into(),
        workspace: 3.into(),
        run: id,
    };
    let scope = key.scope();
    let client = id.to_string();
    let grant = Some(Grant {
        client: &client,
        space: key.space,
        change: true,
        pages: true,
        workflows: &[id],
    });
    let callers = [
        Caller::Person(1),
        Caller::Agent(key),
        Caller::Outside {
            client: &client,
            grant,
        },
        Caller::Workflow(id),
    ];
    let facts = WindowFacts {
        space: key.space,
        apps: &[],
        cards: &Default::default(),
        pages: &Default::default(),
        space_shown: &|_| false,
        active: &|_| false,
        search: &|_| false,
        known: &|_| false,
        task: &|_| None,
    };
    let rename = Intent::RenameWorkspace("Report".into());
    let no = || Refused(Refusal::Scope);
    for (ask, expected) in [
        (
            Window {
                issued: 1,
                in_scope: true,
            },
            [Allowed, no(), no(), no()],
        ),
        (
            Edit {
                issued: 1,
                facts: &facts,
                intent: &rename,
            },
            [Allowed, no(), no(), no()],
        ),
        (
            Edit {
                issued: 2,
                facts: &facts,
                intent: &rename,
            },
            [no(), no(), no(), no()],
        ),
        (
            Edit {
                issued: 1,
                facts: &facts,
                intent: &Intent::Today,
            },
            [no(), no(), no(), no()],
        ),
        (Identity, [no(), no(), Allowed, no()]),
        (Read(key.space), [no(), no(), Allowed, no()]),
        (Change(key.space), [no(), no(), Allowed, no()]),
        (Page(key.space), [no(), no(), Allowed, no()]),
        (Start(key.space, id), [no(), no(), Allowed, no()]),
        (Run(scope), [no(), Allowed, no(), no()]),
        (
            Card {
                scope,
                revision_matches: true,
            },
            [no(), Allowed, no(), no()],
        ),
        (
            Act {
                owner: id,
                effect: Effect::Send,
                approved: false,
            },
            [no(), NeedsYou(Effect::Send), no(), no()],
        ),
        (
            Step {
                workflow: id,
                effect: Effect::Delete,
                approved: false,
            },
            [no(), no(), no(), NeedsYou(Effect::Delete)],
        ),
        (Read(4.into()), [no(), no(), no(), no()]),
        (
            Start(key.space, ResourceId::generate()),
            [no(), no(), no(), no()],
        ),
    ] {
        for (caller, outcome) in callers.into_iter().zip(expected) {
            assert_eq!(admit(caller, &ask), outcome)
        }
    }
    assert_eq!(
        admit(Caller::Outside { client: "b", grant }, &Read(key.space)),
        no()
    );
    assert_eq!(
        admit(
            Caller::Agent(key),
            &Card {
                scope,
                revision_matches: false
            }
        ),
        Refused(Refusal::Stale)
    );
}
