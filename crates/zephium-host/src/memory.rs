//! What is known of the person's own things: what is open, their apps, their
//! bookmarks, where they have been, their notes and tasks, and what they pick
//! for which words. It is read once and looked through where it is typed, so
//! Return never waits for an answer.
use crate::{door::Product, owner::Owner};
use std::{sync::Arc, time::Duration};
use zephium_core::{bookmarks::*, notes::*, ports::store::Store, product::*};
use zephium_find::{
    habits::{Given, Moment},
    pages::Reading,
    Habits, Named, Thing, What,
};
use zephium_product::Book;
use zephium_store::{SqliteStore, VisitSpan};

pub use zephium_find::pages::Memory;

/// Bookmarks beyond this many, newest first, are found in their own place.
const BOOKMARKS: u32 = 4000;
/// Visits beyond this many, newest first, are found in history.
const VISITS: usize = 20_000;
/// They are read in parts, so none of them needs a large piece of memory.
const PART: u32 = 1000;
/// Notes and open tasks beyond this many are found in their own places.
const THINGS: usize = 2000;
const WAIT: Duration = Duration::from_secs(4);
/// The places to come back to.
const PLACES: usize = 8;

#[derive(Clone, Debug)]
pub enum MemoryAsk {
    /// Reads everything again, for this window's workspace.
    Read(Scope),
    /// The person typed this and picked that. Never sent from a private window.
    Picked { typed: String, key: String },
    /// A short word of the person's own for something, or none any more.
    Give {
        word: String,
        key: String,
        name: String,
    },
    /// What they had elsewhere: their own words for things, and what was at
    /// hand there, first things first.
    Bring {
        given: Vec<Given>,
        at_hand: Vec<String>,
    },
    /// They worked this out, and it came to that. Never sent from a private
    /// window.
    WorkedOut { words: String, value: String },
    /// Their history is gone, and what they picked from it goes with it.
    Forget,
}

#[derive(Clone, Default)]
pub struct Mind {
    pub pages: Arc<Memory>,
    pub named: Arc<Named>,
    /// What lies in the workspaces besides pages, only looked through there.
    pub inside: Arc<Named>,
    pub habits: Arc<Habits>,
    pub now: Arc<Now>,
}

/// What a person comes back to, for when no window is there to say it.
#[derive(Debug, Default)]
pub struct Now {
    /// The pages they had last, the last one first.
    pub places: Vec<String>,
    /// Everything that is open to be done, whenever it is.
    pub tasks: Vec<TaskSummary>,
    /// Their own open tasks for today, the late ones first.
    pub due: Vec<TaskSummary>,
    /// Work that waits for their answer, or for a look at it.
    pub waits: Vec<(Attention, String)>,
}
pub type Memories = Owner<MemoryAsk, Mind>;

fn is_page(key: &str) -> bool {
    key.starts_with("page:")
}

/// Where the person has been, newest first, and the last of it.
fn visits(store: &SqliteStore, profile: ProfileId, into: &mut Reading) -> Vec<String> {
    let mut last: Vec<String> = Vec::new();
    let mut before = None;
    let mut left = VISITS;
    while left > 0 {
        let span = VisitSpan {
            query: String::new(),
            start: i64::MIN,
            end: i64::MAX,
            before,
            limit: PART,
        };
        let part = store.visits_by_time(profile, span).unwrap_or_default();
        let Some(oldest) = part.last() else { break };
        before = Some((oldest.visited_at, oldest.id));
        for visit in &part {
            if last.len() < PLACES && !last.contains(&visit.url) {
                last.push(visit.url.clone());
            }
        }
        let full = part.len() == PART as usize;
        left = left.saturating_sub(part.len());
        into.take(part.into_iter().map(|v| FieldEntry {
            title: v.title,
            address: v.url,
            target: FieldTarget::History,
        }));
        if !full {
            break;
        }
    }
    last
}

/// A workspace by its name, or a day by what people call it.
fn room(room: &zephium_find::pages::Room, today: jiff::civil::Date) -> Option<Thing> {
    let day = room.name.parse::<jiff::civil::Date>().ok();
    let name = match day {
        Some(day) if day == today => "Today".to_owned(),
        Some(day) => day.strftime("%-d %B").to_string(),
        None if room.name.is_empty() => return None,
        None => room.name.clone(),
    };
    Some(Thing::new(What::Workspace(room.id), name, 30.))
}

async fn things(product: &Product, scope: Scope, into: &mut Vec<Thing>) -> Vec<TaskSummary> {
    let mut tasks = Vec::new();
    let mut after = None;
    for _ in 0..THINGS / usize::from(MAX_NOTE_PAGE) {
        let query = NoteQuery {
            search: String::new(),
            trashed: false,
            after,
            limit: MAX_NOTE_PAGE,
        };
        let call = Book::Call(NoteCall::List { query });
        let Ok(NoteResponse::Page { items, next }) = product.book(scope, call).await else {
            break;
        };
        into.extend(items.into_iter().filter_map(|note| {
            let id = ResourceId::parse(&note.id)?;
            let thing = Thing::new(What::Note(id), note.title, 14.);
            Some(thing.detail(note.preview.chars().take(120).collect::<String>()))
        }));
        after = next;
        if after.is_none() {
            break;
        }
    }
    for part in 0..THINGS / TASK_PAGE {
        let query = Query::TaskList(TaskList::All, (part * TASK_PAGE) as u32, String::new());
        let Ok(View::TaskList(page)) = product.read(scope, query).await else {
            break;
        };
        let open = page.rows.into_iter().filter(|task| !task.state.closed());
        for task in open {
            let due = task.due.map(|day| day.to_string()).unwrap_or_default();
            let thing = Thing::new(What::Task(task.id), task.title.clone(), 12.);
            into.push(thing.detail(due).within(task.workspace));
            tasks.push(task);
        }
        if !page.more {
            break;
        }
    }
    tasks
}

async fn now(product: &Product, scope: Scope, places: Vec<String>, tasks: Vec<TaskSummary>) -> Now {
    let mut now = Now {
        places,
        tasks,
        ..Now::default()
    };
    let today = jiff::Zoned::now().date().to_string();
    let query = Query::TaskList(TaskList::Today, 0, String::new());
    if let Ok(View::TaskList(page)) = product.read(scope, query).await {
        let due = |task: &TaskSummary| {
            !task.state.closed() && task.due.is_some_and(|day| day.to_string() <= today)
        };
        now.due = page.rows.into_iter().filter(due).collect();
        now.due.sort_by(|a, b| {
            let when = |t: &TaskSummary| (t.due, t.time.is_none(), t.time.clone());
            when(a).cmp(&when(b))
        });
    }
    if let Ok(View::NeedsMe(needs)) = product.read(scope, Query::NeedsMe).await {
        for need in needs {
            let id = match &need {
                Attention::Decision(id) | Attention::Review(id) => *id,
                Attention::Due(_) | Attention::Inbox(_) => continue,
            };
            if let Ok(View::Task(task)) = product.read(scope, Query::Task(id)).await {
                now.waits.push((need, task.title.clone()));
            }
        }
    }
    now
}

/// The pages as they were read, and what was written then.
struct Pages {
    scope: Scope,
    written: Option<i64>,
    pages: Arc<Memory>,
    inside: Arc<Named>,
    places: Vec<String>,
}

/// Reads what changed. All that the person has read is many times the rest,
/// and most of the time none of it is new.
struct Reads {
    store: Arc<SqliteStore>,
    product: Product,
    changes: tokio::sync::broadcast::Receiver<Operation>,
    kept: Option<Pages>,
}

impl Reads {
    fn pages(&mut self, scope: Scope) -> crate::owner::Result<&Pages> {
        const READ: &str = "Couldn’t read what you have open.";
        use tokio::sync::broadcast::error::TryRecvError;
        // Nobody waits here, so more may have changed than it holds.
        let mut same = true;
        while !matches!(
            self.changes.try_recv(),
            Err(TryRecvError::Empty | TryRecvError::Closed)
        ) {
            same = false;
        }
        let written = self.store.written(scope.profile);
        let fits =
            |kept: &Pages| written.is_some() && (kept.scope, kept.written) == (scope, written);
        if !same || !self.kept.as_ref().is_some_and(fits) {
            let rows = tokio::runtime::Handle::current().block_on(async {
                tokio::time::timeout(WAIT, self.product.read(scope, Query::Field)).await
            });
            let Ok(Ok(View::Field(rows))) = rows else {
                self.kept = None;
                return Err(READ);
            };
            let mut pages = Reading::default();
            // The workspaces' own rows hold no history; its store does. Without
            // it, the bookmarks or the notes the rest is still worth having.
            let inside = rows.iter().filter_map(|row| match row.target {
                FieldTarget::Card(_, room, card) if row.address.is_empty() => {
                    let thing = Thing::new(What::Card(room, card), row.title.clone(), 12.);
                    (!row.title.is_empty()).then(|| thing.within(Some(room)))
                }
                _ => None,
            });
            let inside = Arc::new(Named(inside.collect()));
            pages.take(
                rows.into_iter()
                    .filter(|row| row.target != FieldTarget::History),
            );
            let places = visits(&self.store, scope.profile, &mut pages);
            let recent = BookmarkRequest::Recent { limit: BOOKMARKS };
            if let BookmarkReply::Entries(rows) = self.store.bookmarks(scope.profile, recent) {
                pages.keep(rows);
            }
            self.kept = Some(Pages {
                scope,
                written,
                pages: Arc::new(pages.done()),
                inside,
                places,
            });
        }
        self.kept.as_ref().ok_or(READ)
    }

    fn mind(&mut self, scope: Scope) -> crate::owner::Result<Mind> {
        let kept = self.pages(scope)?;
        let (pages, places) = (kept.pages.clone(), kept.places.clone());
        let inside = kept.inside.clone();
        let today = jiff::Zoned::now().date();
        let rooms = pages.rooms.iter();
        let mut named: Vec<Thing> = rooms.filter_map(|r| room(r, today)).collect();
        let product = &self.product;
        let now = tokio::runtime::Handle::current().block_on(async {
            tokio::time::timeout(WAIT, async {
                let tasks = things(product, scope, &mut named).await;
                now(product, scope, places, tasks).await
            })
            .await
        });
        Ok(Mind {
            pages,
            named: Arc::new(Named(named)),
            inside,
            habits: Arc::default(),
            now: Arc::new(now.unwrap_or_default()),
        })
    }
}

const PICKED: &str = "picked";

/// A profile that is removed leaves nothing of what was picked in it.
pub(crate) fn erase(store: &SqliteStore, profile: ProfileId) {
    let id = profile.to_string();
    let first = store.app_setting("profile.original").as_ref() == Some(&id);
    let name = if first {
        PICKED.to_owned()
    } else {
        format!("{id}.{PICKED}")
    };
    if store.app_setting(&name).is_some() {
        store.set_app_setting(name, String::new());
    }
}

/// `prefix` is how this profile's own settings begin.
pub(crate) fn new(
    store: Arc<SqliteStore>,
    product: Product,
    prefix: &str,
    private: bool,
) -> Memories {
    let name = format!("{prefix}{PICKED}");
    let mut kept: Option<Habits> = private.then(Habits::default);
    let mut reads = Reads {
        store: store.clone(),
        changes: product.subscribe(),
        product,
        kept: None,
    };
    Owner::new(Mind::default(), move |ask, old: &Mind| {
        let known = kept.get_or_insert_with(|| {
            let text = store.app_setting(&name).unwrap_or_default();
            Habits::read(text.as_bytes())
        });
        let mut save = false;
        let mut mind = match ask {
            MemoryAsk::Read(scope) => {
                let mind = reads.mind(scope)?;
                // What is gone from history is no longer remembered here.
                save = known.forget(|key| is_page(key) && !mind.pages.has(&key["page:".len()..]));
                mind
            }
            MemoryAsk::Picked { typed, key } if !private => {
                known.learn(&typed, &key, Moment::now());
                save = true;
                old.clone()
            }
            MemoryAsk::WorkedOut { words, value } if !private => {
                known.worked_out(&words, &value);
                save = true;
                old.clone()
            }
            MemoryAsk::Picked { .. } | MemoryAsk::WorkedOut { .. } => old.clone(),
            MemoryAsk::Give { word, key, name } => {
                if private || !known.give(&word, &key, &name) {
                    return Err("This word can’t be kept.");
                }
                save = true;
                old.clone()
            }
            MemoryAsk::Bring { given, at_hand } => {
                let mut next = known.clone();
                if private
                    || !given
                        .iter()
                        .all(|one| next.give(&one.word, &one.key, &one.name))
                {
                    return Err("These words can’t be kept.");
                }
                next.at_hand(&at_hand, Moment::now());
                *known = next;
                save = true;
                old.clone()
            }
            MemoryAsk::Forget => {
                save = known.forget(is_page) | known.forget_figures();
                old.clone()
            }
        };
        if save && !private {
            let text = String::from_utf8(known.write()).unwrap_or_default();
            if !store.set_app_setting(name.clone(), text) {
                return Err("Couldn’t save what you pick.");
            }
        }
        mind.habits = Arc::new(known.clone());
        Ok(mind)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn the_field_knows_where_the_person_has_been() {
        use crate::contract::{Ask, Outcome, Window};
        let (dir, temp) = crate::ProfileDirectory::throwaway().unwrap();
        let root = temp.path().to_owned();
        drop(dir);
        let profile = crate::cards::Profile::prepare(crate::ProfileDirectory::open(root).unwrap())
            .await
            .unwrap();
        let visit = zephium_core::ports::store::ImportedVisit {
            url: "https://walks.example/murals".into(),
            title: "Murals of Lisbon".into(),
            visited_at: 100,
        };
        profile
            .fixture_store()
            .import_history(profile.id(), vec![visit])
            .unwrap();
        let (window, writer) = Window::connect(&profile).await.unwrap();
        let scope = window.latest().canvas.scope;
        let asked = window.ask(Ask::Memory(MemoryAsk::Read(scope)));
        assert!(matches!(asked.settled.await.unwrap(), Outcome::Done(_)));
        let memory = profile.memory.feed().borrow().value.clone();
        let hits = memory.pages.find("mur", 5);
        assert_eq!(hits[0].page.title, "Murals of Lisbon");
        // What is picked is remembered until history goes.
        let key = "page:walks.example/murals";
        let picked = MemoryAsk::Picked {
            typed: "mu".into(),
            key: key.into(),
        };
        let likely = || {
            let mind = profile.memory.feed().borrow().value.clone();
            let likely = mind.habits.likely(Moment::now());
            likely.contains(&key)
        };
        let asked = window.ask(Ask::Memory(picked));
        assert!(matches!(asked.settled.await.unwrap(), Outcome::Done(_)));
        assert!(likely());
        let asked = window.ask(Ask::History(crate::history::HistoryAsk::Clear));
        assert!(matches!(asked.settled.await.unwrap(), Outcome::Done(_)));
        let asked = window.ask(Ask::Memory(MemoryAsk::Read(scope)));
        assert!(matches!(asked.settled.await.unwrap(), Outcome::Done(_)));
        assert!(!likely());
        let stored = profile.fixture_store().app_setting("picked");
        assert!(!stored.unwrap_or_default().contains("murals"));
        drop(window);
        assert!(writer.finish().await);
        assert!(profile.close().await);
    }
    /// `cargo test --profile app -p zephium-host --lib cost_of_reading -- --ignored --nocapture`
    #[tokio::test]
    #[ignore = "measures"]
    async fn cost_of_reading() {
        use crate::contract::{Ask, Outcome, Window};
        let (dir, temp) = crate::ProfileDirectory::throwaway().unwrap();
        let root = temp.path().to_owned();
        drop(dir);
        let profile = crate::cards::Profile::prepare(crate::ProfileDirectory::open(root).unwrap())
            .await
            .unwrap();
        let visits = (0..VISITS as i64).map(|i| zephium_core::ports::store::ImportedVisit {
            url: format!("https://site-{}.example/pages/{i}", i % 811),
            title: format!("Page {i} about walks, murals and trains"),
            visited_at: 100 + i,
        });
        let visits: Vec<_> = visits.collect();
        for part in visits.chunks(1000) {
            let store = profile.fixture_store();
            store.import_history(profile.id(), part.to_vec()).unwrap();
        }
        let (window, writer) = Window::connect(&profile).await.unwrap();
        let scope = window.latest().canvas.scope;
        for _ in 0..5 {
            let began = std::time::Instant::now();
            let asked = window.ask(Ask::Memory(MemoryAsk::Read(scope)));
            assert!(matches!(asked.settled.await.unwrap(), Outcome::Done(_)));
            println!("read everything again in {:?}", began.elapsed());
        }
        println!("{} pages", profile.memory.latest().value.pages.len());
        drop(window);
        assert!(writer.finish().await);
        assert!(profile.close().await);
    }
}
