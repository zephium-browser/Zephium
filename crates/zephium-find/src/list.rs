//! One list of everything that fits, the likely thing first.

use zephium_core::item::title_without_site;
use zephium_core::product::{CardId, ResourceId, WorkspaceId};
use zephium_search::Quick;

use crate::doing::Doing;
use crate::everywhere::few;
use crate::fit::{self, Sure, Typed};
use crate::habits::{Habits, Leaning, Moment};
use crate::pages::{self, Known, Memory};
use crate::{Named, Thing};

/// What a row does. Which window does it, and how, is for whoever shows it.
#[derive(Clone, Debug, PartialEq)]
pub enum What {
    /// An app of this computer, by the name the system knows it by.
    App(String),
    /// A file or folder, by its path.
    File(String),
    /// All files that fit the words.
    Files,
    /// Something that came down, by the number the engine gave it.
    Download(String),
    /// Something that was copied, by its number.
    Copied(u64),
    /// A page that isn't open.
    Page(String),
    Card(WorkspaceId, CardId),
    /// A page kept as an app of its own.
    Own(ResourceId),
    Workspace(WorkspaceId),
    Note(ResourceId),
    Task(ResourceId),
    Workflow(ResourceId),
    /// Work of an agent, and what came of it.
    Run(ResourceId),
    Command(&'static str),
    /// A command that is on or off, put the way the words say.
    Turn(&'static str, bool),
    /// What is done with the thing that was chosen before.
    Do(Doing),
    /// A site everyone knows, or one searched by its key.
    Site(String),
    Search {
        url: String,
        words: String,
    },
    Answer(Box<Quick>),
    /// The words as a question to an agent.
    Ask(String),
    Focus(u16),
    NewTask(String),
    NewNote(String),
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
            Self::Command(id) | Self::Turn(id, _) => format!("do:{id}"),
            Self::Card(..)
            | Self::Copied(_)
            | Self::Files
            | Self::Download(_)
            | Self::Do(_)
            | Self::Task(_)
            | Self::Search { .. }
            | Self::Answer(_)
            | Self::Ask(_)
            | Self::Focus(_)
            | Self::NewTask(_)
            | Self::NewNote(_)
            | Self::Run(_) => return None,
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
    pub(crate) fn is_place(&self) -> bool {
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
            Self::Command(_) | Self::Turn(..) => "Command",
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

/// Its title, without the name of its site behind it: that stands beside it.
fn title<'a>(page: Known<'a>) -> &'a str {
    let host = page.address.split(['/', '?', ':']).next();
    title_without_site(page.title, host.unwrap_or_default())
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
            name: title(page).to_owned(),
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

    pub(crate) fn leaning(&self, words: &str) -> Option<Leaning<'_>> {
        Some(self.habits?.leaning(&Typed::new(words).plain, self.now))
    }
    /// A program and our own place of the same name stand under each other. The
    /// one that is opened more is first, and the program while none is.
    pub fn beside(&self, mut rows: Vec<Found>) -> Vec<Found> {
        let named = self.named.iter().flat_map(|all| &all.0);
        let called = |place: &What, name: &str| {
            let thing = named.clone().find(|thing| thing.what == *place);
            thing.is_some_and(|thing| thing.is_called(name))
        };
        let often = |row: &Found| {
            let key = row.key.as_deref();
            let habits = self.habits.zip(key);
            habits.map_or(0., |(habits, key)| habits.often(key, self.now))
        };
        let programs: Vec<_> = rows
            .iter()
            .filter(|row| matches!(row.what, What::App(_)))
            .map(|row| (row.what.clone(), row.name.clone()))
            .collect();
        for (program, name) in programs {
            let place =
                |row: &Found| matches!(row.what, What::Command(_)) && called(&row.what, &name);
            let Some(ours) = rows.iter().position(place) else {
                continue;
            };
            let Some(its) = rows.iter().position(|row| row.what == program) else {
                continue;
            };
            // A word that the person gave to one of them says which.
            let given = rows[ours.min(its)].score == f32::MAX;
            let ours_first = if given {
                ours < its
            } else {
                often(&rows[ours]) > often(&rows[its])
            };
            let (at, below) = (ours.min(its), ours.max(its));
            let other = rows.remove(below);
            rows.insert(at + 1, other);
            if ours_first != (ours < its) {
                rows.swap(at, at + 1);
            }
        }
        rows
    }

    fn known(&self, what: &What) -> Option<&Thing> {
        let mut all = self.named.iter().flat_map(|all| &all.0);
        all.find(|thing| thing.what == *what)
    }

    /// Every name it has, as names are compared.
    pub(crate) fn names(&self, what: &What) -> &[String] {
        self.known(what).map_or(&[], Thing::names)
    }

    pub(crate) fn worth(&self, what: &What) -> f32 {
        self.known(what).map_or(0., |thing| thing.worth)
    }

    /// Whether this command is one that is on or off.
    pub(crate) fn turns(&self, id: &str) -> bool {
        let mut all = self.named.iter().flat_map(|all| &all.0);
        all.any(|thing| thing.turns && matches!(thing.what, What::Command(own) if own == id))
    }

    /// What the person gave this very word to.
    pub(crate) fn given(&self, words: &str) -> Option<Found> {
        let given = self.habits?.given_to(words)?;
        let mut found = self.remembered(&given.key, 0.).or_else(|| {
            // Its page may be gone from history: the word still says where.
            let address = given.key.strip_prefix("page:")?;
            Some(Found {
                url: Some(format!("https://{address}")),
                detail: address.to_owned(),
                key: Some(given.key.clone()),
                leads: true,
                ..Found::from(&Thing::new(
                    What::Page(format!("https://{address}")),
                    given.name.clone(),
                    0.,
                ))
            })
        })?;
        (found.goes, found.leads) = (false, true);
        Some(found)
    }

    /// What is in this workspace. Without words the last used comes first.
    pub fn within(&self, room: WorkspaceId, words: &str, many: usize) -> Vec<Found> {
        if words.trim().is_empty() {
            let pages = self.memory.into_iter().flat_map(|m| m.within(room));
            let pages = pages.filter_map(|page| self.page(page, 0., false));
            let named = self.named.iter().flat_map(|all| &all.0);
            let named = named.filter(|thing| thing.room == Some(room));
            let named = named.map(|thing| self.thing(thing, 0., true));
            return pages.chain(named).take(many).collect();
        }
        let here = |row: &Found| match row.what {
            What::Card(at, _) => at == room,
            _ => true,
        };
        let mut rows = self.ranked(
            words,
            many * 4,
            |thing, fit, _| (thing.room == Some(room)).then_some(fit + thing.worth),
            |page, _| here(page),
        );
        // What was picked for these words may be from anywhere.
        rows.retain(|row| match &row.what {
            What::Card(..) => here(row),
            what => {
                let mut named = self.named.iter().flat_map(|all| &all.0);
                named.any(|thing| thing.room == Some(room) && thing.what == *what)
            }
        });
        rows.truncate(many);
        rows
    }

    /// The person's own things that fit the words, best first.
    pub fn own(&self, words: &str, many: usize) -> Vec<Found> {
        self.ranked(
            words,
            many,
            |thing, fit, _| Some(fit + thing.worth),
            |_, _| true,
        )
    }

    /// `worth` weighs a thing by how it fits and how sure that is; `known`
    /// weighs a page again. Both may say that it isn't meant, which only counts
    /// while nobody picked it for these words.
    pub(crate) fn ranked(
        &self,
        words: &str,
        many: usize,
        worth: impl Fn(&Thing, f32, Sure) -> Option<f32>,
        known: impl Fn(&mut Found, &Typed) -> bool,
    ) -> Vec<Found> {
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
        // Those that have the words only inside of theirs: "ads" in Downloads.
        let mut inside = Vec::new();
        let mut begins = false;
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
            let sure = thing.sure(&typed);
            let score = match worth(thing, fit, sure) {
                Some(worth) => worth + learned,
                None if learned > 0. => fit + thing.worth + learned,
                None => continue,
            };
            if fit < fit::BEGINS {
                inside.push(&thing.what);
            } else {
                begins = true;
            }
            let place = thing.what.is_place();
            let leads = learned >= 40.
                || match thing.what {
                    // One they never opened is not what a search was for.
                    What::File(_) => sure == Sure::Whole || fit >= 82. && thing.worth > 0.,
                    _ => sure > Sure::No || if place { fit >= 60. } else { fit >= 82. },
                };
            let at = found.partition_point(|f| f.score >= score);
            if at < many {
                found.insert(at, self.thing(thing, score, leads));
                found.truncate(many);
            }
        }
        if let Some(memory) = self.memory {
            for hit in memory.find(words, many + 2) {
                let Some(mut page) = self.page(hit.page, hit.score, hit.goes) else {
                    continue;
                };
                let learned = leans(page.key.as_deref());
                if !known(&mut page, &typed) && learned <= 0. {
                    continue;
                }
                page.score += learned;
                page.leads |= learned >= 40. || hit.named && !few(&typed);
                found.push(page);
            }
        }
        // It is read as a slip only when nothing has the words as they are.
        if found.is_empty() {
            found.extend(
                near.iter()
                    .take(3)
                    .map(|t| self.thing(t, 50. + t.worth, true)),
            );
        }
        // Nobody means them while something begins with the words.
        if begins
            || found
                .iter()
                .any(|f| f.url.is_some() && f.score >= fit::BEGINS)
        {
            found.retain(|f| !inside.contains(&&f.what));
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
    let within = crate::files::within(path);
    within[within.len().saturating_sub(3)..].join(" › ")
}
