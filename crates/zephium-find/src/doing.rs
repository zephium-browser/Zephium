//! What can be done with one thing, besides opening it. It is a list like the
//! first one: typing narrows it, and words that name nothing in it go to the
//! thing itself, a line into a note, another day for a task.

use zephium_core::tasks::Date;

use crate::fit::Typed;
use crate::list::{Found, What};
use crate::Thing;

#[derive(Clone, Debug, PartialEq)]
pub enum Doing {
    /// What Return does with it anyway.
    Open,
    /// Opens it and leaves the person where they are.
    Behind,
    Beside,
    NewWindow,
    Close,
    Copy(String),
    Bookmark(bool),
    /// Takes its page out of history.
    Forget,
    Done,
    /// Moves a task to a day.
    Day(Date),
    /// Waits for the words, or has them. In a workspace they are a new note.
    Write(String),
    /// A task in this workspace.
    Task(String),
    Hide,
    Quit,
    Reveal,
    /// Puts a file on the workspace that was used last.
    Place,
    /// A search of this site.
    Search {
        url: String,
        words: String,
    },
    /// The person's own short word for it; empty takes it away.
    Word(String),
    AskWord,
    /// One of the values a setting can have, and whether it has it.
    Choose(String, bool),
    /// A key that opens it from any app. It has this one.
    Keys(Option<String>),
    NoKeys,
    /// What was copied, without how it looked.
    Plain,
    /// Puts it on the clipboard and nothing more.
    Take,
    /// Opens the link it is.
    Follow,
    /// Goes to the page it is from.
    Page,
    MakeNote,
    MakeTask,
    /// Adds it to the note that is open.
    ToNote,
    Ask,
    /// Shows what looks like a secret.
    Show,
    /// Makes an ordinary thing of it.
    Keep,
    Pin(bool),
    Remove,
    /// Nothing is kept from its app any more.
    Never,
}

/// What is known of something that was copied.
#[derive(Clone, Copy, Debug, Default)]
pub struct Piece<'a> {
    pub secret: bool,
    /// It has words that can go somewhere else.
    pub words: bool,
    /// It looks like something as well.
    pub dressed: bool,
    /// It is a picture with words in it that were read.
    pub written: bool,
    pub link: bool,
    pub file: bool,
    pub pinned: bool,
    /// The title of its page.
    pub page: bool,
    pub app: Option<&'a str>,
    /// The name of the note that is open.
    pub note: Option<&'a str>,
    /// Other ways to write a colour.
    pub ways: &'a [String],
}

/// The thing, and what is known of it now.
pub struct With<'a> {
    pub of: &'a Found,
    pub running: bool,
    pub bookmarked: bool,
    /// The person's own word for it.
    pub word: Option<&'a str>,
    pub today: Date,
    /// What the words say about a day, for a task.
    pub day: Option<(Date, String)>,
    /// Where the words are searched on this site, if it can be.
    pub search: Option<String>,
    pub piece: Option<Piece<'a>>,
    /// Whether it can have a key of its own, and the one it has.
    pub keys: Option<Option<String>>,
}

fn row(does: Doing, name: impl Into<String>, also: &[&str]) -> Thing {
    let thing = Thing::new(What::Do(does), name, 0.);
    also.iter().fold(thing, |thing, name| thing.also(name))
}

/// The beginning of long words is enough to say which.
fn said(words: &str) -> String {
    let mut said: String = words.chars().take(60).collect();
    if said.len() < words.len() {
        said.push('…');
    }
    said
}

impl With<'_> {
    fn all(&self) -> Vec<Thing> {
        let mut all = Vec::with_capacity(10);
        let of = self.of;
        let open = match &of.what {
            What::App(_) if self.running => "Switch to it",
            What::Card(..) | What::Workspace(_) => "Go there",
            What::Workflow(_) => "Start it",
            What::Command(_) | What::Turn(..) => "Do it",
            What::Search { .. } => "Search",
            What::Copied(_) => "Paste it",
            _ => "Open",
        };
        all.push(row(Doing::Open, open, &["open", "go"]));
        if let Some(piece) = &self.piece {
            self.copied(piece, &mut all);
            return all;
        }
        match &of.what {
            What::Page(_) | What::Site(_) | What::Card(..) | What::Own(_) | What::Search { .. } => {
                self.page(&mut all);
            }
            What::Workspace(_) => {
                all.push(row(Doing::NewWindow, "Open in a new window", &[]));
                all.push(row(
                    Doing::Task(String::new()),
                    "Add a task to it",
                    &["new task"],
                ));
                all.push(row(
                    Doing::Write(String::new()),
                    "Add a note to it",
                    &["new note", "write"],
                ));
            }
            What::Note(_) => all.push(row(
                Doing::Write(String::new()),
                "Add words to it",
                &["write", "append"],
            )),
            What::Task(_) => {
                let day = |days| self.today.add_days(days);
                all.push(row(
                    Doing::Done,
                    "Done",
                    &["complete", "finish", "tick off"],
                ));
                all.push(row(Doing::Day(self.today), "Today", &["move to today"]));
                all.extend(day(1).map(|d| row(Doing::Day(d), "Tomorrow", &["later"])));
                let monday = 7 - i32::from(self.today.weekday());
                all.extend(day(monday).map(|d| row(Doing::Day(d), "Next Monday", &["next week"])));
            }
            What::App(_) => {
                if self.running {
                    all.push(row(Doing::Hide, "Hide", &[]));
                    all.push(row(Doing::Quit, "Quit", &["close", "exit", "stop"]));
                }
                all.push(self.reveal());
            }
            What::File(path) => {
                all.push(self.reveal());
                all.push(row(
                    Doing::Place,
                    "Put on the workspace",
                    &["add to canvas"],
                ));
                all.push(row(Doing::Copy(path.clone()), "Copy its path", &[]));
            }
            _ => {}
        }
        if let Some(key) = &self.keys {
            let also = &["key", "hotkey", "keyboard"];
            let does = Doing::Keys(key.clone());
            if let Some(key) = key {
                all.push(row(does, "Change its shortcut", also).detail(key.clone()));
                all.push(row(
                    Doing::NoKeys,
                    "Remove its shortcut",
                    &["take away key hotkey"],
                ));
            } else {
                all.push(row(does, "Give it a shortcut", also));
            }
        }
        if of.key.is_some() {
            all.push(match self.word {
                Some(word) => row(
                    Doing::Word(String::new()),
                    format!("Forget the word “{word}”"),
                    &["remove short word"],
                ),
                None => row(
                    Doing::AskWord,
                    "Give it a short word",
                    &["alias", "nickname", "name"],
                ),
            });
        }
        all
    }

    fn copied(&self, piece: &Piece, all: &mut Vec<Thing>) {
        if piece.dressed {
            all.push(row(
                Doing::Plain,
                "Paste as plain text",
                &["without its look", "unformatted"],
            ));
        }
        if piece.written {
            all.push(row(
                Doing::Plain,
                "Paste the words in it",
                &["text", "plain", "read"],
            ));
        }
        all.push(row(Doing::Take, "Only copy it", &["clipboard", "again"]));
        for way in piece.ways {
            all.push(row(Doing::Copy(way.clone()), format!("Copy {way}"), &[]));
        }
        if piece.secret {
            all.push(row(Doing::Show, "Show it", &["reveal", "see"]));
            all.push(row(
                Doing::Keep,
                "Keep it like the others",
                &["save", "not a secret"],
            ));
        }
        if piece.link {
            all.push(row(Doing::Follow, "Open the link", &["visit", "go"]));
        }
        if piece.file {
            all.push(self.reveal());
        }
        if piece.page {
            let also = &["page", "source", "where"];
            all.push(row(Doing::Page, "Go back to its page", also));
        }
        if piece.words && !piece.secret {
            all.push(row(Doing::MakeNote, "Make a note of it", &["new note"]));
            all.push(row(Doing::MakeTask, "Make a task of it", &["to do"]));
            if let Some(note) = piece.note {
                let name = format!("Add it to “{}”", said(note));
                all.push(row(Doing::ToNote, name, &["note", "append"]));
            }
            all.push(row(Doing::Ask, "Ask about it", &["agent", "explain"]));
        }
        if !piece.secret {
            all.push(if piece.pinned {
                row(Doing::Pin(false), "Let it go in time", &["unpin"])
            } else {
                row(Doing::Pin(true), "Keep it for good", &["pin", "favourite"])
            });
        }
        all.push(row(Doing::Remove, "Take it out", &["delete", "remove"]));
        if let Some(app) = piece.app {
            all.push(row(
                Doing::Never,
                format!("Never keep from {app}"),
                &["exclude", "ignore"],
            ));
        }
    }

    fn reveal(&self) -> Thing {
        let name = if cfg!(target_os = "windows") {
            "Show in its folder"
        } else {
            "Show in Finder"
        };
        row(Doing::Reveal, name, &["folder", "reveal", "where"])
    }

    fn page(&self, all: &mut Vec<Thing>) {
        let Some(url) = &self.of.url else {
            return;
        };
        let open = matches!(self.of.what, What::Card(..));
        if !open {
            all.push(row(
                Doing::Behind,
                "Keep for later",
                &["open behind", "background"],
            ));
        }
        all.push(row(
            Doing::Beside,
            "Open beside",
            &["split", "side by side"],
        ));
        all.push(row(
            Doing::Copy(url.clone()),
            "Copy its address",
            &["link", "url"],
        ));
        all.push(if self.bookmarked {
            row(
                Doing::Bookmark(false),
                "Take out of bookmarks",
                &["remove bookmark"],
            )
        } else {
            row(Doing::Bookmark(true), "Bookmark it", &["save", "keep"])
        });
        if open {
            all.push(row(Doing::Close, "Close it", &[]));
        } else if self.of.tag.as_deref() == Some("History") {
            all.push(row(
                Doing::Forget,
                "Take out of history",
                &["delete", "forget", "remove"],
            ));
        }
    }

    /// What can be done with it, as far as the words say.
    pub fn list(&self, words: &str) -> Vec<Found> {
        let words = words.trim();
        let all = self.all();
        let typed = Typed::new(words);
        if typed.is_empty() {
            return all.iter().map(Found::from).collect();
        }
        let mut fits: Vec<_> = all
            .iter()
            .filter_map(|thing| Some((thing.fits(&typed)?, thing)))
            .collect();
        fits.sort_by(|a, b| b.0.total_cmp(&a.0));
        let mut rows: Vec<Found> = fits.into_iter().map(|(_, thing)| thing.into()).collect();
        rows.extend(self.goes_to_it(words).iter().map(Found::from));
        rows
    }

    /// The words themselves, where the thing takes any.
    fn goes_to_it(&self, words: &str) -> Vec<Thing> {
        let own = || words.to_owned();
        let said = |before: &str| format!("{before} “{}”", said(words));
        match &self.of.what {
            What::Note(_) => vec![row(Doing::Write(own()), said("Add"), &[])],
            What::Workspace(_) => vec![
                row(Doing::Task(own()), said("Add the task"), &[]),
                row(Doing::Write(own()), said("Add the note"), &[]),
            ],
            What::Task(_) => {
                let day = self.day.clone().into_iter();
                day.map(|(day, name)| row(Doing::Day(day), format!("Move to {name}"), &[]))
                    .collect()
            }
            _ => {
                let search = self.search.clone().into_iter();
                search
                    .map(|url| {
                        let words = own();
                        row(Doing::Search { url, words }, said("Search it for"), &[])
                    })
                    .collect()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zephium_core::product::ResourceId;

    #[test]
    fn words_that_name_nothing_go_to_the_thing() {
        let note = Found::from(&Thing::new(
            What::Note(ResourceId::generate()),
            "Lisbon",
            0.,
        ));
        let with = |of| With {
            of,
            running: false,
            bookmarked: false,
            word: None,
            today: Date::new(2026, 12, 30).unwrap(),
            day: None,
            search: None,
            piece: None,
            keys: None,
        };
        let rows = with(&note).list("ask about the ferry");
        assert_eq!(rows.len(), 1);
        assert_eq!(
            rows[0].what,
            What::Do(Doing::Write("ask about the ferry".into()))
        );
        // A thing without room for words says nothing instead of guessing.
        let app = Found::from(&Thing::new(What::App("a".into()), "Music", 0.));
        assert!(with(&app).list("friday").is_empty());
        assert_eq!(with(&app).list("fold")[0].what, What::Do(Doing::Reveal));
        let task = Found::from(&Thing::new(What::Task(ResourceId::generate()), "Pay", 0.));
        let monday = with(&task).list("next week");
        assert_eq!(
            monday[0].what,
            What::Do(Doing::Day(Date::new(2027, 1, 4).unwrap()))
        );
    }
}
