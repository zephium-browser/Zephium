//! Where a key over every app leads.

use gpui::{Context, Window};
use zephium_core::product::{ResourceId, WorkspaceId};
use zephium_find::What;
use zephium_host::own_keys::{self, OwnKey};

use super::{commands, At, Launcher};

/// A place in the launcher.
#[derive(Clone, Debug, PartialEq)]
pub enum To {
    Start,
    Copied,
    Notes,
    Tasks,
    NewNote,
    NewTask,
    Ask,
    Note(ResourceId),
    /// The row of a command that is only done where it is seen.
    Command(&'static str),
    /// What the key opened isn't there any more.
    Gone(String),
}

impl To {
    /// Nothing for what is opened somewhere else.
    pub fn of(own: &OwnKey) -> Option<Self> {
        if let Some(note) = own.of.strip_prefix("note:") {
            return ResourceId::parse(note).map(Self::Note);
        }
        Some(match own.of.as_str() {
            own_keys::LAUNCHER => Self::Start,
            own_keys::CLIPBOARD => Self::Copied,
            of => match of.strip_prefix("do:")? {
                "tool.notes" => Self::Notes,
                "tool.tasks" => Self::Tasks,
                "note.new" => Self::NewNote,
                "task.new" => Self::NewTask,
                "tool.ai" => Self::Ask,
                id => Self::Command(commands::known(id).filter(|id| !commands::at_once(id))?),
            },
        })
    }
}

/// What such a key opens, wherever that is.
pub fn thing(own: &OwnKey) -> Option<What> {
    let (kind, rest) = own.of.split_once(':')?;
    Some(match kind {
        "app" => What::App(rest.to_owned()),
        "file" => What::File(rest.to_owned()),
        "page" => What::Page(own.url.clone()?),
        "room" => What::Workspace(WorkspaceId::parse(rest)?),
        "note" => What::Note(ResourceId::parse(rest)?),
        "do" => What::Command(commands::known(rest)?),
        _ => return None,
    })
}

impl Launcher {
    fn is_at(&self, to: &To) -> bool {
        if self.with.is_some() && !matches!(to, To::Command(_)) {
            return false;
        }
        match to {
            To::Start | To::Gone(_) => false,
            To::Copied => self.copied.level.is_some(),
            To::Notes => self.notes.is_open() && !self.notes.is_wide(),
            To::NewNote => self.notes.is_new(),
            To::Note(id) => self.notes.is_wide() && self.notes.note.id() == Some(*id),
            To::Tasks => self.tasks.is_open() && !self.tasks.is_new(),
            To::NewTask => self.tasks.is_new(),
            To::Ask => self.talk.is_some(),
            To::Command(id) => {
                let about = self.with.as_ref().map(|with| &with.of);
                about.or_else(|| self.chosen()).is_some_and(|found| {
                    matches!(found.what, What::Command(it) | What::Turn(it, _) if it == *id)
                })
            }
        }
    }

    /// Turns to this place. False when it is there already.
    pub(super) fn go_to(&mut self, to: &To, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.is_at(to) {
            return false;
        }
        // What was said was about where they were.
        self.said = None;
        match to {
            To::Start => return true,
            To::Copied => self.open_copied(None, window, cx),
            To::Notes => self.open_notes(window, cx),
            To::Tasks => self.open_tasks(window, cx),
            To::NewNote => {
                // Not in the one that is open: a new one was asked for.
                self.put_away(false, cx);
                self.begin_note("", window, cx);
                self.notes.is_new_now();
            }
            To::NewTask => self.begin_task(window, cx),
            To::Ask => self.begin_talk(window, cx),
            To::Note(id) => self.open_note(*id, window, cx),
            To::Command(id) => self.show_command(id, window, cx),
            To::Gone(name) => {
                self.said = Some((
                    false,
                    format!("{name} isn’t there any more. Its shortcut is free.").into(),
                ));
            }
        }
        cx.notify();
        true
    }

    fn show_command(&mut self, id: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        let named = self
            .commands
            .0
            .iter()
            .find(|one| one.what == What::Command(id));
        let Some(name) = named.map(|one| one.name.clone()) else {
            return;
        };
        self.up_from_here(cx);
        self.write(&name, window, cx);
        self.answer(cx);
        let is = |row: &zephium_find::Found| row.what == What::Command(id);
        let mut all = (0..self.many()).filter_map(|i| self.row(i));
        let Some(at) = all.position(is) else {
            return;
        };
        self.at = At::Row(at);
        if !commands::choices(id, &self.here).is_empty() {
            self.more(window, cx);
        }
        self.scroll_to_chosen();
    }
}
