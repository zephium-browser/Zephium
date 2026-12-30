//! Things found by their name alone: apps, workspaces, notes, tasks,
//! commands. Few enough to be read for every letter.

use zephium_core::product::WorkspaceId;

use crate::fit::{self, Letters, Sure, Typed};
use crate::list::What;

/// One thing with a name.
#[derive(Clone, Debug, PartialEq)]
pub struct Thing {
    pub what: What,
    pub name: String,
    /// What it is about, or where it is.
    pub detail: String,
    /// How likely it is meant before anything is known of the person.
    pub worth: f32,
    /// It is on or off, and words may say which.
    pub turns: bool,
    /// The workspace it belongs to, where that is known.
    pub room: Option<WorkspaceId>,
    /// The name and its other names, folded, one after the other.
    plain: Vec<String>,
    letters: Letters,
    first: Letters,
}

impl Thing {
    pub fn new(what: What, name: impl Into<String>, worth: f32) -> Self {
        let name = name.into();
        let mut thing = Self {
            what,
            detail: String::new(),
            worth,
            turns: false,
            room: None,
            plain: Vec::with_capacity(1),
            letters: Letters::default(),
            first: Letters::default(),
            name: String::new(),
        };
        thing.call(&name);
        let apart = apart(&name);
        if apart != name {
            thing.call(&apart);
        }
        thing.name = name;
        thing
    }
    pub fn detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = detail.into();
        self
    }
    /// Another name people know it by.
    pub fn also(mut self, name: &str) -> Self {
        self.call(name);
        self
    }
    pub fn within(mut self, room: Option<WorkspaceId>) -> Self {
        self.room = room;
        self
    }
    pub fn turns(mut self, turns: bool) -> Self {
        self.turns = turns;
        self
    }
    pub(crate) fn names(&self) -> &[String] {
        &self.plain
    }
    /// Whether this is one of its names.
    pub(crate) fn is_called(&self, name: &str) -> bool {
        self.plain.contains(&fit::fold(name))
    }
    /// How sure it is that this one is meant.
    pub(crate) fn sure(&self, typed: &Typed) -> Sure {
        let names = self.plain.iter().map(|name| fit::sure(&typed.plain, name));
        names.max().unwrap_or(Sure::No)
    }
    fn call(&mut self, name: &str) {
        let plain = fit::fold(name);
        if plain.is_empty() || self.plain.contains(&plain) {
            return;
        }
        self.letters = self.letters.with(Letters::of(&plain));
        self.first = self.first.with(Letters::first(&plain));
        self.plain.push(plain);
    }

    pub fn fits(&self, typed: &Typed) -> Option<f32> {
        if !typed.may_fit(self.letters, self.first) {
            return None;
        }
        let mut names = self.plain.iter().enumerate();
        // What it is called here comes before what else it is called.
        let fit = |(i, name): (usize, &String)| {
            Some(fit::name(&typed.plain, name)? - if i > 0 { 2. } else { 0. })
        };
        names.by_ref().filter_map(fit).max_by(f32::total_cmp)
    }
    /// Its own name begins with what was typed.
    pub(crate) fn begins(&self, typed: &Typed) -> bool {
        let own = self.plain.first();
        own.is_some_and(|name| name.starts_with(&typed.plain))
    }
    /// It begins with a slip of what was typed. A command is only meant like
    /// this by its own name: the others are too many.
    pub(crate) fn nearly(&self, typed: &Typed) -> bool {
        let many = match self.what {
            What::Command(_) => 1,
            _ => usize::MAX,
        };
        let mut names = self.plain.iter().take(many);
        names.any(|name| fit::nearly(&typed.plain, name))
    }
}

/// "TextEdit" is also "Text Edit".
fn apart(name: &str) -> String {
    let mut out = String::with_capacity(name.len() + 2);
    let mut small = false;
    for c in name.chars() {
        if c.is_uppercase() && small {
            out.push(' ');
        }
        small = c.is_lowercase();
        out.push(c);
    }
    out
}

#[derive(Clone, Default, PartialEq)]
pub struct Named(pub Vec<Thing>);

impl Named {
    pub fn find<'a>(&'a self, typed: &'a Typed) -> impl Iterator<Item = (f32, &'a Thing)> {
        let fits = |thing: &'a Thing| Some((thing.fits(typed)?, thing));
        self.0.iter().filter_map(fits)
    }
    pub fn at(&self, key: &str) -> Option<&Thing> {
        self.0.iter().find(|t| t.what.is_key(key))
    }
}
