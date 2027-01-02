//! What is theirs in this profile, for the agent they talk to: it is looked
//! at and changed with what the app does anyway, in any workspace, and each
//! change can be taken back. Only what a window alone knows or shows is asked
//! of one, over the desk.

mod acts;
#[cfg(test)]
pub(super) mod tests;

use super::desk::{Desk, Order};
use super::*;
use crate::bookmarks::BookmarkAsk;
use crate::history::HistoryLine;
use crate::owner::{Feed, Line};
use acts::Back;
use p::TaskState;
use w::hands::{Is, Look, Shelf, Shown, Thing};
use zephium_core::bookmarks::{BookmarkNode, BookmarkReply, BookmarkRequest};
use zephium_core::notes::{NoteCall, NoteQuery, NoteResponse, NoteSummary};
use zephium_core::ports::store::{HistoryVisit, Store as _};
use zephium_core::product::{Date, FieldEntry, FieldTarget, TaskSummary, WorkspaceId};
use zephium_core::time::{TimeQuery, MAX_REPORT_BUCKETS};
use zephium_core::{notes::without_pictures, work::context::truncate};
use zephium_product::{Book as Notes, Clock};
use zephium_store::VisitSpan;

/// So many rows of a shelf are told at once.
const ROWS: usize = 80;
/// And so many of what is long ago or many times as much.
const FEW: usize = 40;
/// One thing that is read whole.
pub(super) const WHOLE: usize = 24 * 1024;
/// What a note says beside its name, where few were found.
const GLANCE: usize = 1600;

pub(crate) struct Hands {
    pub desk: Desk,
    profile: zephium_core::ids::ProfileId,
    pub(super) product: Product,
    pub(super) store: Arc<SqliteStore>,
    history: HistoryLine,
    bookmarks: (Line<BookmarkAsk>, Feed<crate::bookmarks::BookmarkList>),
    downloads: Feed<crate::downloads::Downloads>,
    looks: Line<crate::looks::LookAsk>,
    runs: std::sync::Weak<Book>,
    /// What was done lately and can be taken back, the last at the end, and
    /// how many receipts say so.
    done: Mutex<Vec<(Key, Vec<Back>, usize)>>,
}

impl Hands {
    pub fn new(profile: &super::super::Profile) -> Self {
        Self {
            desk: Desk::default(),
            profile: profile.id(),
            product: profile.product().by(zephium_core::product::Author::Chat),
            store: profile.store.clone(),
            history: profile.history.line(),
            bookmarks: (profile.bookmarks.line(), profile.bookmarks.feed()),
            downloads: profile.downloads.feed(),
            looks: profile.looks.line(),
            runs: Arc::downgrade(&profile.runs),
            done: Mutex::default(),
        }
    }

    #[cfg(test)]
    pub fn forget_undo(&self) {
        self.done.lock().unwrap().clear();
    }

    pub async fn look(&self, key: Key, look: Look) -> Result<Vec<Shown>> {
        let mut shown = vec![];
        for is in &look.read {
            let whole = self.whole(key, is).await;
            shown.push(whole.unwrap_or_else(|_| unread(is.clone(), false)));
        }
        for shelf in &look.at {
            // One that cannot be read hides none of the others.
            let missing = |_| {
                (
                    vec![plain("It can’t be read right now".into(), String::new())],
                    1,
                )
            };
            let (rows, all) = self.shelf(key, *shelf, &look).await.unwrap_or_else(missing);
            shown.push(Shown {
                shelf: Some(*shelf),
                rows,
                all,
                ..Shown::default()
            });
        }
        Ok(shown)
    }

    async fn shelf(&self, key: Key, shelf: Shelf, look: &Look) -> Result<(Vec<Thing>, usize)> {
        let words = Words(look.find.iter().map(|w| w.to_lowercase()).collect());
        match shelf {
            Shelf::Pages => self.pages(key, &words).await,
            Shelf::Workspaces => self.workspaces(key).await,
            Shelf::Tasks => self.tasks(key, look).await,
            Shelf::Notes => self.notes(key, look).await,
            Shelf::Time => self.time(key, look.days).await,
            Shelf::Bookmarks => Ok(self.kept(look)),
            Shelf::History => Ok(self.visited(look)),
            Shelf::Downloads => Ok(self.downloaded(&words)),
            Shelf::Agents => Ok(self.agents(key)),
            Shelf::Settings => {
                let (reply, rows) = oneshot::channel();
                self.desk.give(key, Order::Settings(reply))?;
                let rows = rows.await.map_err(|_| Error::Unavailable)?;
                let all = rows.len();
                Ok((rows, all))
            }
        }
    }

    pub(super) async fn field(&self, key: Key) -> Result<Vec<FieldEntry>> {
        match self.product.read(key.scope(), Query::Field).await? {
            View::Field(rows) => Ok(rows),
            _ => Err(Error::Unavailable),
        }
    }

    /// Every open page, those of this workspace first. Where no title has the
    /// words the whole list is told: a trip has pages that do not say so.
    async fn pages(&self, key: Key, words: &Words) -> Result<(Vec<Thing>, usize)> {
        let field = self.field(key).await?;
        let rooms = rooms(&field);
        let front = self.front(key).await;
        let mut rows: Vec<(bool, Thing)> = vec![];
        for row in &field {
            let FieldTarget::Card(_, room, card) = row.target else {
                continue;
            };
            if row.address.is_empty() || !told(&row.title) {
                continue;
            }
            let here = room == key.workspace;
            let mut facts = match here {
                true => "here".to_owned(),
                false => format!("in {}", called(&rooms, room)),
            };
            if front.as_ref().is_some_and(|f| f.0 == card) {
                facts = "in front of them now".into();
            }
            rows.push((
                here,
                Thing {
                    is: Some(Is::Card(room, card)),
                    title: row.title.clone(),
                    facts,
                    url: Some(short(&row.address)),
                    text: String::new(),
                },
            ));
        }
        rows.sort_by_key(|(here, _)| !here);
        let fits = |thing: &Thing| words.fit(&[&thing.title, thing.url.as_deref().unwrap_or("")]);
        if !words.0.is_empty() && rows.iter().any(|(_, thing)| fits(thing)) {
            // A few that fit may not be all that were meant.
            rows.sort_by_key(|(here, thing)| (!fits(thing), !here));
        }
        let all = rows.len();
        let rows = rows.into_iter().map(|(_, thing)| thing).take(ROWS);
        Ok((rows.collect(), all))
    }

    async fn workspaces(&self, key: Key) -> Result<(Vec<Thing>, usize)> {
        let field = self.field(key).await?;
        let rooms = rooms(&field);
        let all = rooms.len();
        let rows = rooms.into_iter().take(ROWS).map(|(id, name)| {
            let of =
                |row: &&FieldEntry| matches!(row.target, FieldTarget::Card(_, r, _) if r == id);
            let pages = field
                .iter()
                .filter(of)
                .filter(|row| !row.address.is_empty());
            let pages = pages.count();
            let mut facts = format!("{pages} {}", if pages == 1 { "page" } else { "pages" });
            if id == key.workspace {
                facts.push_str(", the one they are in");
            }
            thing(Is::Workspace(id), name, facts)
        });
        Ok((rows.collect(), all))
    }

    async fn tasks(&self, key: Key, look: &Look) -> Result<(Vec<Thing>, usize)> {
        let View::TaskProjects(projects) =
            self.product.read(key.scope(), Query::TaskProjects).await?
        else {
            return Err(Error::Unavailable);
        };
        let mut found: Vec<TaskSummary> = vec![];
        for words in some(&look.find) {
            let query = Query::TaskList(p::TaskList::All, 0, words.clone());
            let View::TaskList(page) = self.product.read(key.scope(), query).await? else {
                continue;
            };
            for task in page.rows {
                let closed = task.state.closed() && words.is_empty();
                if !closed && found.iter().all(|t| t.id != task.id) {
                    found.push(task);
                }
            }
        }
        found.sort_by(|a, b| {
            let when = |t: &TaskSummary| {
                let none = t.due.is_none();
                (
                    t.state.closed(),
                    none,
                    t.due,
                    t.time.is_none(),
                    t.time.clone(),
                )
            };
            when(a).cmp(&when(b))
        });
        let today = today();
        let all = found.len();
        let mut rows: Vec<Thing> = (found.into_iter().take(ROWS))
            .map(|task| {
                let project = task
                    .project
                    .and_then(|id| projects.iter().find(|p| p.id == id));
                let facts = facts(&task, today, project.map(|p| p.title.as_str()));
                thing(Is::Task(task.id), task.title, facts)
            })
            .collect();
        let words = Words(look.find.iter().map(|w| w.to_lowercase()).collect());
        let projects = projects.into_iter().filter(|p| words.fit(&[&p.title]));
        rows.extend(projects.map(|p| thing(Is::Project(p.id), p.title, "a project".into())));
        Ok((rows, all))
    }

    async fn notes(&self, key: Key, look: &Look) -> Result<(Vec<Thing>, usize)> {
        let mut found: Vec<NoteSummary> = vec![];
        for words in some(&look.find) {
            let query = NoteQuery {
                search: words,
                trashed: false,
                after: None,
                limit: zephium_core::notes::MAX_NOTE_PAGE,
            };
            let call = Notes::Call(NoteCall::List { query });
            if let NoteResponse::Page { items, .. } = self.product.book(key.scope(), call).await? {
                for note in items {
                    if found.iter().all(|n| n.id != note.id) {
                        found.push(note);
                    }
                }
            }
        }
        let all = found.len();
        // Few enough to say at once what is in them.
        let open = !look.find.is_empty() && all <= 5;
        let mut rows = vec![];
        for note in found.into_iter().take(FEW) {
            let Some(id) = ResourceId::parse(&note.id) else {
                continue;
            };
            let day = note.modified_at.parse().ok().and_then(day_of);
            let mut row = thing(Is::Note(id), note.title, String::new());
            row.facts = day.map(|day| format!("written {day}")).unwrap_or_default();
            if open {
                let text = self.note(key, id).await.map_or(String::new(), |r| r.0);
                row.text = truncate(&without_pictures(&text), GLANCE).0;
            } else if !note.preview.is_empty() {
                row.facts += " | ";
                row.facts += &truncate(&note.preview, 160).0;
            }
            rows.push(row);
        }
        Ok((rows, all))
    }

    /// A note as it is written, and what it was when it was read.
    pub(super) async fn note(&self, key: Key, id: ResourceId) -> Result<(String, NoteSummary)> {
        let call = Notes::Call(NoteCall::Get { id: id.to_string() });
        match self.product.book(key.scope(), call).await? {
            NoteResponse::Record { record } => Ok((record.markdown, record.summary)),
            _ => Err(Error::Missing),
        }
    }

    async fn time(&self, key: Key, days: Option<u16>) -> Result<(Vec<Thing>, usize)> {
        let days = days.unwrap_or(1).clamp(1, MAX_REPORT_BUCKETS as u16);
        let now = jiff::Zoned::now();
        let local = now.timestamp().as_second() + i64::from(now.offset().seconds());
        let report = Clock::Report(
            TimeQuery {
                from_hour: local.div_euclid(86400) * 24 - i64::from(days - 1) * 24,
                bucket_hours: 24,
                buckets: u32::from(days),
                site: None,
            },
            None,
        );
        let seen = self.product.clock(key.scope(), report).await?;
        let since = match days {
            1 => "today".to_owned(),
            days => format!("in {days} days"),
        };
        let mut rows = vec![];
        let spent: i64 = seen.report.sites.iter().map(|s| s.spent_ms).sum();
        rows.push(plain(format!("On sites {since}"), minutes(spent)));
        rows.push(plain("In focus today".into(), minutes(seen.focused_today)));
        for site in seen.report.sites.iter().take(20) {
            rows.push(plain(site.site.clone(), minutes(site.spent_ms)));
        }
        for (name, spent) in seen.workspaces.iter().take(12) {
            rows.push(plain(format!("Workspace {name}"), minutes(*spent)));
        }
        let all = rows.len();
        Ok((rows, all))
    }

    pub(super) fn nodes(&self, request: BookmarkRequest) -> Vec<BookmarkNode> {
        match self.store.bookmarks(self.profile, request) {
            BookmarkReply::Nodes(nodes) => nodes,
            _ => vec![],
        }
    }

    fn kept(&self, look: &Look) -> (Vec<Thing>, usize) {
        let mut found: Vec<BookmarkNode> = vec![];
        for query in some(&look.find) {
            let request = match query.is_empty() {
                true => BookmarkRequest::Children { parent: None },
                false => BookmarkRequest::Search { query },
            };
            for node in self.nodes(request) {
                if found.iter().all(|n| n.id != node.id) {
                    found.push(node);
                }
            }
        }
        let all = found.len();
        let rows = found.into_iter().take(ROWS).map(|node| match node.url {
            Some(url) => Thing {
                is: Some(Is::Bookmark(node.id, url.clone())),
                title: node.title,
                url: Some(short(&url)),
                ..blank()
            },
            None => {
                let facts = format!("a folder with {}", node.children);
                thing(Is::Folder(node.id), node.title, facts)
            }
        });
        (rows.collect(), all)
    }

    fn visited(&self, look: &Look) -> (Vec<Thing>, usize) {
        let now = jiff::Timestamp::now().as_second();
        let start = look
            .days
            .map_or(i64::MIN, |days| now - i64::from(days) * 86400);
        let mut found: Vec<HistoryVisit> = vec![];
        for query in some(&look.find) {
            let span = VisitSpan {
                query,
                start,
                end: i64::MAX,
                before: None,
                limit: 200,
            };
            let visits = self.store.visits_by_time(self.profile, span);
            for visit in visits.unwrap_or_default() {
                if told(&visit.title) && found.iter().all(|v| v.url != visit.url) {
                    found.push(visit);
                }
            }
        }
        found.sort_by_key(|visit| std::cmp::Reverse(visit.visited_at));
        let all = found.len();
        let rows = found.into_iter().take(FEW).map(|visit| Thing {
            is: Some(Is::Page(visit.url.clone())),
            title: visit.title,
            facts: moment(visit.visited_at).unwrap_or_default(),
            url: Some(short(&visit.url)),
            text: String::new(),
        });
        (rows.collect(), all)
    }

    fn downloaded(&self, words: &Words) -> (Vec<Thing>, usize) {
        let downloads = self.downloads.borrow().value.clone();
        let rows = downloads
            .rows
            .iter()
            .filter(|row| words.fit(&[&row.filename, &row.source]));
        let all = rows.clone().count();
        let rows = rows.take(FEW).map(|row| {
            use zephium_core::downloads::DownloadState as At;
            let state = match row.state {
                At::Completed => "is there",
                At::Held => "waits for a yes, it can harm the computer",
                At::Failed | At::Interrupted => "did not arrive",
                At::Cancelled | At::Cancelling => "was stopped",
                At::Paused | At::PausedRestart => "is held",
                At::Pending | At::Receiving | At::Finalizing => "is coming",
            };
            let day = row.created_at.parse().ok().and_then(day_of);
            let day = day.map(|day| format!(", {day}")).unwrap_or_default();
            let facts = format!("{state}{day}, from {}", row.source);
            thing(Is::Download(row.id.clone()), row.filename.clone(), facts)
        });
        (rows.collect(), all)
    }

    fn agents(&self, key: Key) -> (Vec<Thing>, usize) {
        let Some(book) = self.runs.upgrade() else {
            return (vec![], 0);
        };
        let runs = book.views.borrow().clone();
        let others = runs
            .entries
            .values()
            .rev()
            .filter(|run| run.key.run != key.run);
        let others = others.filter(|run| !run.aside || run.live);
        let rows: Vec<_> = others.map(|run| self.agent(run)).collect();
        let all = rows.len();
        (rows.into_iter().take(FEW).collect(), all)
    }

    fn agent(&self, run: &RunView) -> Thing {
        let state = if run.permission.is_some() || run.waits_for().is_some() {
            "waits for their answer"
        } else if run.live {
            "at work"
        } else if run.error.is_some() {
            "stopped with a fault"
        } else if run.state == TaskState::Done {
            "done"
        } else {
            "stopped"
        };
        let by = run
            .by
            .as_ref()
            .map(|by| format!(", {by}"))
            .unwrap_or_default();
        let name = run.words.lines().next().unwrap_or_default().to_owned();
        let doing = match run.live && !run.status.is_empty() {
            true => format!(": {}", run.status),
            false => String::new(),
        };
        thing(Is::Agent(run.key.run), name, format!("{state}{by}{doing}"))
    }

    /// The page in front of them, with its card, address and title.
    pub(super) async fn front(&self, key: Key) -> Option<(CardId, WorkspaceId, String, String)> {
        let (reply, front) = oneshot::channel();
        self.desk.give(key, Order::Front(reply)).ok()?;
        front.await.ok()?
    }

    /// The address and the title of an open page.
    pub(super) async fn address(&self, key: Key, card: CardId) -> Result<(String, String)> {
        let field = self.field(key).await?;
        let mut rows = field.into_iter();
        let row = rows.find(|row| matches!(row.target, FieldTarget::Card(_, _, id) if id == card));
        let row = row.filter(|row| !row.address.is_empty());
        row.map(|row| (row.address, row.title))
            .ok_or(Error::Missing)
    }

    /// One thing as it stands. A page is read by whoever can see it.
    async fn whole(&self, key: Key, is: &Is) -> Result<Shown> {
        let row = match is {
            Is::Note(id) => {
                let (text, note) = self.note(key, *id).await?;
                let mut row = thing(is.clone(), note.title, String::new());
                row.text = without_pictures(&text).into_owned();
                row
            }
            Is::Task(id) => {
                let task = self.task(key, *id).await?;
                let mut row = thing(is.clone(), task.title.clone(), String::new());
                let steps = task.plan.steps.iter().map(|step| {
                    let mark = if step.completed { "x" } else { " " };
                    format!("- [{mark}] {}", step.title)
                });
                let steps = steps.collect::<Vec<_>>().join("\n");
                row.text = format!("{}\n{steps}", task.notes).trim().to_owned();
                row
            }
            Is::Agent(run) => {
                let book = self.runs.upgrade().ok_or(Error::Unavailable)?;
                let views = book.views.borrow().clone();
                let run = views.entries.get(run).ok_or(Error::Missing)?;
                let mut row = self.agent(run);
                row.text = match (book.template(), run.live) {
                    (Ok(runs), false) => {
                        let talk = runs.talk(run.key).await;
                        talk.map(|talk| talk.page).unwrap_or_default()
                    }
                    _ => run.streaming.to_string(),
                };
                row
            }
            _ => return Err(Error::Invalid),
        };
        let mut row = row;
        row.text = truncate(&row.text, WHOLE).0;
        Ok(Shown {
            all: 1,
            rows: vec![row],
            ..Shown::default()
        })
    }

    pub(super) async fn task(&self, key: Key, id: ResourceId) -> Result<p::Task> {
        match self
            .product
            .read(key.scope(), Query::TaskDetail(id))
            .await?
        {
            View::Task(task) => Ok(*task),
            _ => Err(Error::Missing),
        }
    }
}

/// One that has nothing to read, or can't be read now, hides none of the
/// others.
pub(super) fn unread(is: Is, others: bool) -> Shown {
    let why = match is {
        Is::Workspace(_) => "Read its pages, each by its id",
        _ => "It can’t be read right now",
    };
    Shown {
        others,
        all: 1,
        rows: vec![thing(is, String::new(), why.into())],
        ..Shown::default()
    }
}

/// Words that are looked for. Each stands for itself.
struct Words(Vec<String>);

impl Words {
    fn fit(&self, texts: &[&str]) -> bool {
        self.0.is_empty()
            || self.0.iter().any(|words| {
                let texts = texts.iter().map(|text| text.to_lowercase());
                let texts: Vec<_> = texts.collect();
                let mut words = words.split_whitespace();
                words.all(|word| texts.iter().any(|text| text.contains(word)))
            })
    }
}

/// Without words it is looked for once, for everything.
fn some(find: &[String]) -> Vec<String> {
    match find.is_empty() {
        true => vec![String::new()],
        false => find.to_vec(),
    }
}

fn blank() -> Thing {
    plain(String::new(), String::new())
}

fn plain(title: String, facts: String) -> Thing {
    Thing {
        is: None,
        title,
        facts,
        url: None,
        text: String::new(),
    }
}

pub(super) fn thing(is: Is, title: String, facts: String) -> Thing {
    Thing {
        is: Some(is),
        ..plain(title, facts)
    }
}

/// Every workspace with its name, a day by what people call it.
pub(super) fn rooms(field: &[FieldEntry]) -> Vec<(WorkspaceId, String)> {
    let today = jiff::Zoned::now().date();
    let rooms = field.iter().filter_map(|row| match row.target {
        FieldTarget::Workspace(_, id) => Some((id, &row.title)),
        _ => None,
    });
    let name = |title: &String| match title.parse::<jiff::civil::Date>() {
        Ok(day) if day == today => "Today".to_owned(),
        Ok(day) => day.strftime("%-d %B").to_string(),
        Err(_) if title.is_empty() => "a workspace without a name".to_owned(),
        Err(_) => title.clone(),
    };
    rooms.map(|(id, title)| (id, name(title))).collect()
}

pub(super) fn called(rooms: &[(WorkspaceId, String)], id: WorkspaceId) -> &str {
    let room = rooms.iter().find(|(room, _)| *room == id);
    room.map_or("another workspace", |(_, name)| name)
}

/// A day by its name, so that nobody has to work out which one it is.
pub(super) fn said_day(day: Date) -> String {
    let said = day.to_string().parse::<jiff::civil::Date>();
    said.map_or_else(
        |_| day.to_string(),
        |day| day.strftime("%a %-d %b %Y").to_string(),
    )
}

pub(super) fn facts(task: &TaskSummary, today: Date, project: Option<&str>) -> String {
    let mut facts = vec![];
    if task.state.closed() {
        facts.push("done".to_owned());
    } else if let Some(due) = task.due {
        let late = if due < today { "late, was for " } else { "" };
        let day = if due == today {
            "today".into()
        } else {
            said_day(due)
        };
        facts.push(format!("{late}{day}"));
    }
    facts.extend(task.time.clone());
    facts.extend(
        task.deadline
            .map(|day| format!("has to be done by {}", said_day(day))),
    );
    facts.extend(project.map(|name| format!("in {name}")));
    let agent = task.agent.then(|| "an agent does it".to_owned());
    facts.extend(agent);
    facts.join(", ")
}

pub(super) fn today() -> Date {
    let now = jiff::Zoned::now().date().to_string();
    now.parse()
        .unwrap_or_else(|_| unreachable!("today is a day"))
}

fn minutes(ms: i64) -> String {
    match ms / 60_000 {
        m if m < 60 => format!("{m} min"),
        m => format!("{} h {} min", m / 60, m % 60),
    }
}

/// The local day of a moment in milliseconds.
fn day_of(ms: i64) -> Option<String> {
    let at = jiff::Timestamp::from_millisecond(ms).ok()?;
    let at = at.to_zoned(jiff::tz::TimeZone::system());
    Some(at.date().to_string())
}

fn moment(seconds: i64) -> Option<String> {
    let at = jiff::Timestamp::from_second(seconds).ok()?;
    let at = at.to_zoned(jiff::tz::TimeZone::system());
    Some(at.strftime("%Y-%m-%d %H:%M").to_string())
}

/// An address as far as one knows the page by it. What stands behind a
/// question mark is long, says little and can be a key.
fn short(url: &str) -> String {
    let plain = url.split(['?', '#']).next().unwrap_or(url);
    truncate(plain, 160).0
}

fn told(title: &str) -> bool {
    !zephium_agents::contains_recognized_secret(title)
}
