//! One list of everything that fits, the likely thing first.

use zephium_core::product::{CardId, ResourceId, WorkspaceId};
use zephium_search::{Action, Quick, Suggestion};

use crate::fit::Typed;
use crate::habits::{Habits, Moment};
use crate::pages::{self, Known, Memory};
use crate::words::{self, Meant, Reader};
use crate::{Named, Thing};

/// What a row does. Which window does it, and how, is for whoever shows it.
#[derive(Clone, Debug, PartialEq)]
pub enum What {
    /// An app of this computer, by the name the system knows it by.
    App(String),
    /// A file or folder, by its path.
    File(String),
    /// A page that isn't open.
    Page(String),
    Card(WorkspaceId, CardId),
    /// A page kept as an app of its own.
    Own(ResourceId),
    Workspace(WorkspaceId),
    Note(ResourceId),
    Task(ResourceId),
    Workflow(ResourceId),
    Command(&'static str),
    /// A site everyone knows, or one searched by its key.
    Site(String),
    Search {
        url: String,
        words: String,
    },
    Answer(Box<Quick>),
    Focus(u16),
    NewTask(String),
}

impl What {
    /// What it is remembered by.
    pub fn key(&self) -> Option<String> {
        Some(match self {
            Self::App(id) => format!("app:{id}"),
            Self::File(path) => format!("file:{path}"),
            Self::Page(url) | Self::Site(url) => format!("page:{}", pages::address(url)?),
            Self::Own(id) => format!("own:{id}"),
            Self::Workspace(id) => format!("room:{id}"),
            Self::Note(id) => format!("note:{id}"),
            Self::Workflow(id) => format!("flow:{id}"),
            Self::Command(id) => format!("do:{id}"),
            Self::Card(..)
            | Self::Task(_)
            | Self::Search { .. }
            | Self::Answer(_)
            | Self::Focus(_)
            | Self::NewTask(_) => return None,
        })
    }
    pub(crate) fn is_key(&self, key: &str) -> bool {
        let Some((kind, rest)) = key.split_once(':') else {
            return false;
        };
        match (kind, self) {
            ("app", Self::App(id)) | ("file", Self::File(id)) => id == rest,
            ("do", Self::Command(id)) => *id == rest,
            ("room" | "note" | "flow" | "own", _) => self.key().as_deref() == Some(key),
            _ => false,
        }
    }
    /// What a person means when they type its name, rather than a search
    /// with the same words.
    fn is_place(&self) -> bool {
        matches!(
            self,
            Self::App(_) | Self::Card(..) | Self::Own(_) | Self::Workspace(_) | Self::Command(_)
        )
    }
    fn tag(&self) -> Option<&'static str> {
        Some(match self {
            Self::App(_) | Self::Own(_) => "App",
            Self::Card(..) => "Open",
            Self::Workspace(_) => "Workspace",
            Self::Note(_) => "Note",
            Self::Task(_) => "Task",
            Self::Workflow(_) => "Workflow",
            Self::Command(_) => "Command",
            Self::File(_) => "File",
            _ => return None,
        })
    }
}

/// One row of what was found.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub what: What,
    pub name: String,
    pub detail: String,
    /// How the person knows it.
    pub tag: Option<String>,
    /// The page's address, for its site's picture.
    pub url: Option<String>,
    pub key: Option<String>,
    pub score: f32,
    /// Its address begins with what was typed.
    pub goes: bool,
    /// Return may go there before the web is searched.
    pub leads: bool,
}

/// A thing by itself, without words that led to it.
impl From<&Thing> for Found {
    fn from(thing: &Thing) -> Self {
        Self {
            what: thing.what.clone(),
            name: thing.name.clone(),
            detail: thing.detail.clone(),
            tag: None,
            url: None,
            key: thing.what.key(),
            score: 0.,
            goes: false,
            leads: true,
        }
    }
}

/// Everything there is to look through.
pub struct Sources<'a> {
    pub memory: Option<&'a Memory>,
    pub named: &'a [&'a Named],
    pub habits: Option<&'a Habits>,
    pub now: Moment,
    /// The workspace that is shown and the page in front, where there is one.
    pub here: Option<WorkspaceId>,
    pub front: Option<CardId>,
    pub room: &'a dyn Fn(WorkspaceId) -> Option<String>,
}

impl Sources<'_> {
    /// A page however it is known; nothing for the one it is typed over.
    fn page(&self, page: Known<'_>, score: f32, goes: bool) -> Option<Found> {
        if self
            .front
            .is_some_and(|id| page.open.iter().any(|(_, card)| *card == id))
        {
            return None;
        }
        let here = page.open.iter().find(|(room, _)| Some(*room) == self.here);
        let away = || {
            page.open.iter().find_map(|(room, card)| {
                let name = (self.room)(*room)?;
                let tag = if name.is_empty() {
                    "Open".to_owned()
                } else {
                    format!("Open in {name}")
                };
                Some((What::Card(*room, *card), tag))
            })
        };
        let (what, tag) = if let Some((room, card)) = here {
            (What::Card(*room, *card), "Open".to_owned())
        } else if let Some(there) = away() {
            there
        } else if let Some(app) = page.app {
            (What::Own(app), "App".into())
        } else {
            let tag = if page.kept { "Bookmark" } else { "History" };
            (What::Page(page.url.to_owned()), tag.into())
        };
        Some(Found {
            goes,
            leads: goes || what.is_place() && score >= 82.,
            what,
            name: page.title.to_owned(),
            detail: page.address.to_owned(),
            tag: Some(tag),
            url: Some(page.url.to_owned()),
            key: Some(format!("page:{}", page.address)),
            score,
        })
    }

    fn thing(&self, thing: &Thing, score: f32, leads: bool) -> Found {
        Found {
            what: thing.what.clone(),
            name: thing.name.clone(),
            detail: thing.detail.clone(),
            tag: thing.what.tag().map(Into::into),
            url: None,
            key: thing.what.key(),
            score,
            goes: false,
            leads,
        }
    }

    /// A thing remembered from before, if it is still there.
    fn remembered(&self, key: &str, score: f32) -> Option<Found> {
        if let Some(address) = key.strip_prefix("page:") {
            let page = self.memory?.read_as(address)?;
            return self.page(page, score, true);
        }
        let mut named = self.named.iter();
        if let Some(thing) = named.find_map(|all| all.at(key)) {
            return Some(self.thing(thing, score, true));
        }
        let path = key.strip_prefix("file:")?;
        let name = path.rsplit(['/', '\\']).next()?;
        let thing = Thing::new(What::File(path.to_owned()), name, 0.);
        Some(self.thing(&thing.detail(folder(path)), score, true))
    }

    /// The page at this address, as it would be found.
    pub fn place(&self, url: &str) -> Option<Found> {
        self.page(self.memory?.at(url)?, 0., true)
    }

    /// What is likely wanted at this hour.
    pub fn likely(&self, many: usize) -> Vec<Found> {
        let habits = self.habits.into_iter();
        habits
            .flat_map(|h| h.likely(self.now))
            .filter_map(|key| self.remembered(key, 0.))
            .take(many)
            .collect()
    }

    /// The person's own things that fit the words, best first.
    pub fn own(&self, words: &str, many: usize) -> Vec<Found> {
        let typed = Typed::new(words);
        if typed.is_empty() || many == 0 {
            return Vec::new();
        }
        let leaning = self.habits.map(|h| h.leaning(&typed.plain, self.now));
        let leans = |key: Option<&str>| -> f32 {
            leaning.as_ref().zip(key).map_or(0., |(l, key)| l.of(key))
        };
        let mut found: Vec<Found> = Vec::new();
        let mut near = Vec::new();
        for thing in self.named.iter().flat_map(|all| &all.0) {
            let Some(fit) = thing.fits(&typed) else {
                if thing.what.is_place() && thing.nearly(&typed) {
                    near.push(thing);
                }
                continue;
            };
            // Keys are only made for what can still be shown.
            let key = leaning.is_some().then(|| thing.what.key()).flatten();
            let learned = leans(key.as_deref());
            let score = fit + thing.worth + learned;
            let place = thing.what.is_place();
            let leads = learned >= 40. || if place { fit >= 60. } else { fit >= 82. };
            let at = found.partition_point(|f| f.score >= score);
            if at < many {
                found.insert(at, self.thing(thing, score, leads));
                found.truncate(many);
            }
        }
        if found.is_empty() {
            found.extend(
                near.iter()
                    .take(3)
                    .map(|t| self.thing(t, 50. + t.worth, true)),
            );
        }
        if let Some(memory) = self.memory {
            for hit in memory.find(words, many + 2) {
                let Some(mut page) = self.page(hit.page, hit.score, hit.goes) else {
                    continue;
                };
                let learned = leans(page.key.as_deref());
                page.score += learned;
                page.leads |= learned >= 40.;
                found.push(page);
            }
        }
        for key in leaning.iter().flat_map(|l| &l.meant) {
            if !found.iter().any(|f| f.key.as_deref() == Some(*key))
                && let Some(meant) = self.remembered(key, 70. + leans(Some(key)))
            {
                found.push(meant);
            }
        }
        found.sort_by(|a, b| b.score.total_cmp(&a.score));
        found.truncate(many);
        found
    }
}

/// Where a file lies, as people say it.
pub fn folder(path: &str) -> String {
    let parts: Vec<_> = path.split(['/', '\\']).collect();
    let end = parts.len().saturating_sub(1);
    // Neither the disk nor the person's own folder says anything.
    let home = match parts.as_slice() {
        ["", "Users" | "home", _, ..] | [_, "Users", _, ..] => 3,
        _ => 1,
    };
    let within = parts.get(home.min(end)..end).unwrap_or_default();
    let from = within.len().saturating_sub(3);
    within[from..].join(" › ")
}

/// What the words lead to, in one order.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct List {
    pub rows: Vec<Found>,
    /// Where the web is searched for the words, if it isn't a row.
    pub web: Option<String>,
}

fn plain(what: What, name: impl Into<String>, detail: impl Into<String>) -> Found {
    Found {
        what,
        name: name.into(),
        detail: detail.into(),
        tag: None,
        url: None,
        key: None,
        score: f32::MAX,
        goes: false,
        leads: true,
    }
}

/// How far below the best fit what Return can lead to may stand.
const NEAR: f32 = 25.;

/// Everything the words lead to, for one who types them over any app.
pub fn everywhere(input: &str, reader: &Reader, sources: &Sources, many: usize) -> List {
    let words = input.trim();
    if words.is_empty() || words.len() > 4096 {
        return List::default();
    }
    let sites = reader.sites(input).unwrap_or_default();
    let web = reader.web(words);
    if let Some(meant) = reader.meant(input, &sites) {
        let row = match meant {
            Meant::Address(url) => {
                let mut rows = sources.own(words, many.min(6));
                let address = pages::address(&url);
                let there = rows
                    .iter()
                    .position(|r| Some(&r.detail) == address.as_ref());
                let row = there.map(|at| rows.remove(at)).unwrap_or_else(|| Found {
                    url: Some(url.clone()),
                    ..plain(
                        What::Page(url),
                        address.unwrap_or_else(|| words.to_owned()),
                        "Open page",
                    )
                });
                rows.insert(0, row);
                return List { rows, web };
            }
            Meant::Site { url, name, words } => {
                let (name, detail) = if words.is_empty() {
                    (format!("Open {name}"), "Type to search this site".into())
                } else {
                    (format!("Search {name}"), words)
                };
                Found {
                    url: Some(url.clone()),
                    ..plain(What::Site(url), name, detail)
                }
            }
            Meant::Answer(answer) => {
                let quick = answer.quick(words);
                let (name, detail) = (quick.value.clone(), quick.label.clone());
                plain(What::Answer(Box::new(quick)), name, detail)
            }
            Meant::Focus(minutes) => plain(
                What::Focus(minutes),
                format!("Focus for {minutes} minutes"),
                "",
            ),
            Meant::Task(title) => plain(What::NewTask(title.clone()), title, "New task"),
        };
        return List {
            rows: vec![row],
            web,
        };
    }
    if reader.refuses(input) {
        return List::default();
    }
    let mut rows = sources.own(words, many);
    let site = words::site(&sites);
    for site in &sites {
        add_site(site, &mut rows);
    }
    rows.sort_by(|a, b| b.score.total_cmp(&a.score));
    // A site named first and searched with the rest comes after the search
    // of everything.
    if let Some(Meant::Site { url, name, words }) = site
        && !words.is_empty()
    {
        rows.insert(
            0,
            Found {
                url: Some(url.clone()),
                leads: false,
                ..plain(What::Site(url), format!("Search {name}"), words)
            },
        );
    }
    // What is open or plainly meant comes before a page read more often.
    let near = rows.first().map_or(0., |r| r.score - NEAR);
    let meant = |r: &Found| r.leads && r.score >= near;
    if let Some(at) = rows.iter().position(meant) {
        rows[..=at].rotate_right(1);
    }
    let leads = rows.first().is_some_and(|r| r.leads);
    match web {
        Some(url) if !leads => {
            let search = What::Search {
                url,
                words: words.to_owned(),
            };
            rows.insert(0, plain(search, words, "Search the web"));
            rows.truncate(many);
            List { rows, web: None }
        }
        web => {
            rows.truncate(many);
            List { rows, web }
        }
    }
}

fn add_site(site: &Suggestion, rows: &mut Vec<Found>) {
    let (Action::Address(url), None) = (&site.action, &site.shortcut_query) else {
        return;
    };
    let url = url.to_string();
    let Some(address) = pages::address(&url) else {
        return;
    };
    let known = |r: &Found| r.url.is_some() && r.detail.split(['/', '?']).next() == Some(&address);
    if rows.iter().any(known) {
        return;
    }
    rows.push(Found {
        what: What::Site(url.clone()),
        name: site.title.clone(),
        detail: address.clone(),
        tag: site.kind.map(Into::into),
        key: Some(format!("page:{address}")),
        url: Some(url),
        score: 96.,
        goes: true,
        leads: true,
    });
}
