//! Every command another program can give. The tool server, the command line
//! and the host all read this one table.
use crate::{ports::Caller, wire::Error};
use schemars::{schema_for, JsonSchema};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

macro_rules! commands {
    ($( $name:ident, $wire:literal, [$($reach:ident)+], $words:literal, $back:literal; )*) => {
        #[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
        #[serde(rename_all = "snake_case")]
        pub enum Name { $($name),* }
        #[derive(Clone, Debug)]
        pub enum Action { $($name($name)),* }
        impl Name {
            pub const ALL: &'static [Self] = &[$(Self::$name),*];
            pub const fn wire(self) -> &'static str { match self { $(Self::$name => $wire),* } }
            /// The steps it may go, the least first.
            pub const fn reach(self) -> &'static [Reach] { match self { $(Self::$name => &[$(Reach::$reach),+]),* } }
            /// What it does, what comes back.
            pub const fn words(self) -> &'static str { match self { $(Self::$name => concat!($words, " ", $back)),* } }
            pub fn schema(self) -> Map<String, Value> {
                plain(match self { $(Self::$name => schema_for!($name)),* }.to_value())
            }
            pub fn parse(self, params: Value) -> Result<Action, Error> {
                let action = match self { $(Self::$name => serde_json::from_value(params).map(Action::$name)),* }
                    .map_err(|e| Error::say(format!("{} doesn't take that: {}.", $crate::catalog::Name::wire(self), sentence(&e))))?;
                action.check()?;
                Ok(action)
            }
        }
        impl Action {
            pub const fn name(&self) -> Name { match self { $(Self::$name(_) => Name::$name),* } }
        }
    }
}

/// How far an ability goes. What the person is asked follows from this, never
/// from the name of a command.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Reach {
    /// Reads what is public, or what is in the space it was let into.
    Reads,
    /// Reads a site as the person.
    AsThem,
    /// Adds to the space or tidies it, and can be undone.
    Changes,
    /// Leaves the person's hands.
    Leaves,
}
/// When the person is asked.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Asks {
    /// When the program connects.
    Once,
    /// Once for each site.
    EachSite,
    Always,
}
impl Reach {
    pub const fn asks(self) -> Asks {
        match self {
            Self::Reads | Self::Changes => Asks::Once,
            Self::AsThem => Asks::EachSite,
            Self::Leaves => Asks::Always,
        }
    }
}

commands! {
    Search, "search", [Changes], "Search the web in the person's Zephium and leave a search card on their canvas.", "Returns results as short lines: the thing's own pages first, with price, rating and date when known. Open one with open and its id, like 7k2q.3.";
    Open, "open", [Changes], "Open a page of your own next to your work. Takes an address or the id of a result, like 7k2q.3. Signed out: it never sees the person's accounts.", "Returns its words.";
    Read, "read", [Reads AsThem], "Read a page, search, note, answer, task or skill by id. find gives only the passages about something; from continues where the last part ended. A page the person is signed in to is read only when they allow that site.", "Returns a part of the words, and how to get the next.";
    Use, "use", [Changes Leaves], "Press something on a page you opened. The person is asked before anything that sends, pays, publishes, deletes or can't be undone.", "Without press it returns what can be pressed, afterwards the page as it is then.";
    Look, "look", [Reads], "See what is here: the cards on the workspace, or at: workspaces, tasks, knowledge, skills, workflows.", "Every line starts with the id the other commands take.";
    Put, "put", [Changes], "Leave a note on the canvas for the person, beside what it is about. With keep, suggest something Zephium should remember from now on; the person decides.", "Returns its id.";
    Arrange, "arrange", [Changes], "Tidy the canvas: new makes a workspace and works there from now on, name renames the workspace, connect draws lines from the first id to the others, move takes cards to another workspace, remove takes away cards you added.", "Returns what changed.";
    Task, "task", [Changes], "Add a task to the person's list, with a date, steps and the cards it is about.", "Returns its id.";
    Run, "run", [Changes Leaves], "Start a workflow the person offers you. It runs in Zephium and shows them its steps.", "Returns once it has started.";
}

macro_rules! fields {
    ($name:ident { $($(#[$attr:meta])* $field:ident : $ty:ty),* $(,)? }) => {
        #[derive(Clone, Debug, Default, Serialize, Deserialize, JsonSchema)]
        #[serde(deny_unknown_fields)]
        pub struct $name { $($(#[$attr])* pub $field: $ty),* }
    };
}
fields!(Search {
    /// What to search for, in plain words.
    query: String,
    /// Workspace by id or exact name. Otherwise the one you work in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    workspace: Option<String>,
});
fields!(Open {
    /// An https address, or the id of a result.
    what: String,
    /// Workspace by id or exact name. Otherwise the one you work in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    workspace: Option<String>,
});
fields!(Read {
    /// The id of a card or task.
    id: String,
    /// Return only the passages about this.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    find: Option<String>,
    /// Continue from here, as the last part said.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    from: Option<u32>,
});
fields!(Use {
    /// The id of a page you opened.
    id: String,
    /// The number in the list of what can be pressed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    press: Option<u16>,
});
fields!(Look {
    /// What to see. Otherwise the cards on the workspace.
    #[serde(default)]
    at: At,
    /// Workspace by id or exact name. Otherwise the one you work in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    workspace: Option<String>,
    /// Continue from here, as the last part said.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    from: Option<u32>,
});
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(inline)]
pub enum At {
    #[default]
    Cards,
    Workspaces,
    Tasks,
    Knowledge,
    Skills,
    Workflows,
}
fields!(Put {
    /// The words of the note, first line as its title.
    text: String,
    /// The card it is about. It gets a line to the note.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    beside: Option<String>,
    /// Suggest this as something to remember. Needs beside: where you learned it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    keep: bool,
    /// Workspace by id or exact name. Otherwise the one you work in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    workspace: Option<String>,
});
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(inline)]
pub enum Do {
    New,
    Name,
    #[default]
    Connect,
    Move,
    Remove,
}
fields!(Arrange {
    r#do: Do,
    /// The cards.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    ids: Vec<String>,
    /// The name, for new and name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    name: Option<String>,
    /// The workspace to move to, by id or exact name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    to: Option<String>,
    /// Workspace by id or exact name. Otherwise the one you work in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    workspace: Option<String>,
});
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(inline)]
pub enum Priority {
    Low,
    Medium,
    High,
}
fields!(Task {
    /// What has to be done, in one line.
    title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    notes: Option<String>,
    /// The day, as YYYY-MM-DD.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    due: Option<String>,
    /// The time on that day, as HH:MM.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    time: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    priority: Option<Priority>,
    /// Smaller steps, in order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    steps: Vec<String>,
    /// The cards it is about.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    ids: Vec<String>,
    /// Workspace by id or exact name. Otherwise the one you work in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    workspace: Option<String>,
});
fields!(Run {
    /// The id or the command of the workflow, as look at workflows shows it.
    workflow: String,
    /// Workspace by id or exact name. Otherwise the one you work in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    workspace: Option<String>,
});

/// A schema goes into every conversation of the other model, so it says each thing once.
fn plain(schema: Value) -> Map<String, Value> {
    fn trim(v: &mut Value) {
        match v {
            Value::Object(map) => {
                for key in ["$schema", "title", "format", "minimum", "maximum"] {
                    if map.get(key).is_some_and(|v| !v.is_object()) {
                        map.remove(key);
                    }
                }
                if let Some(Value::Array(kinds)) = map.get("type")
                    && let [kind, Value::Null | Value::String(_)] = kinds.as_slice()
                    && kinds[1] == "null"
                {
                    let kind = kind.clone();
                    map.insert("type".into(), kind);
                }
                // A field left out is all that null could say.
                if let Some(Value::Array(kinds)) = map.get_mut("anyOf")
                    && kinds.len() == 2
                    && kinds[1]["type"] == "null"
                    && let Value::Object(kind) = kinds[0].take()
                {
                    map.remove("anyOf");
                    map.extend(kind);
                }
                if map.get("default").is_some_and(Value::is_null) {
                    map.remove("default");
                }
                map.values_mut().for_each(trim);
            }
            Value::Array(rows) => rows.iter_mut().for_each(trim),
            _ => {}
        }
    }
    let mut schema = schema;
    trim(&mut schema);
    match schema {
        Value::Object(map) => map,
        _ => Map::new(),
    }
}

// The words of the parser name only what the caller itself sent.
fn sentence(e: &serde_json::Error) -> String {
    let words = e.to_string();
    let words = words.split(" at line ").next().unwrap_or_default();
    crate::reply::line(words, 200)
}

impl Action {
    /// The workspace the caller named, if any.
    pub fn workspace(&self) -> Option<&str> {
        match self {
            Self::Search(p) => p.workspace.as_deref(),
            Self::Open(p) => p.workspace.as_deref(),
            Self::Look(p) => p.workspace.as_deref(),
            Self::Put(p) => p.workspace.as_deref(),
            Self::Arrange(p) => p.workspace.as_deref(),
            Self::Task(p) => p.workspace.as_deref(),
            Self::Run(p) => p.workspace.as_deref(),
            Self::Read(_) | Self::Use(_) => None,
        }
    }

    fn check(&self) -> Result<(), Error> {
        let text = |what: &str, s: &str, most: usize| {
            if s.trim().is_empty() {
                Err(Error::say(format!("{what} is empty.")))
            } else if s.len() > most {
                Err(Error::say(format!("{what} is longer than {most} bytes.")))
            } else if s.contains('\0') {
                Err(Error::Invalid)
            } else {
                Ok(())
            }
        };
        let ids = |ids: &[String]| {
            if ids.len() > 64 {
                return Err(Error::say("At most 64 ids at once."));
            }
            ids.iter().try_for_each(|id| text("An id", id, 64))
        };
        if let Some(workspace) = self.workspace() {
            text("The workspace", workspace, 200)?;
        }
        match self {
            Self::Search(p) => text("The search", &p.query, 1024),
            Self::Open(p) => text("What to open", &p.what, 4096),
            Self::Read(p) => {
                text("The id", &p.id, 64)?;
                p.find.iter().try_for_each(|s| text("find", s, 400))
            }
            Self::Use(p) => text("The id", &p.id, 64),
            Self::Look(_) => Ok(()),
            Self::Put(p) => {
                text("The note", &p.text, if p.keep { 2000 } else { 65_536 })?;
                if p.keep && p.beside.is_none() {
                    return Err(Error::say(
                        "Say where you learned it: beside takes the id of that card.",
                    ));
                }
                p.beside.iter().try_for_each(|s| text("beside", s, 64))
            }
            Self::Arrange(p) => {
                ids(&p.ids)?;
                let need = |yes: bool, words: &str| {
                    if yes {
                        Ok(())
                    } else {
                        Err(Error::say(words))
                    }
                };
                match p.r#do {
                    Do::New | Do::Name => {
                        need(p.name.is_some(), "Give it a name with name.")?;
                        text("The name", p.name.as_deref().unwrap_or_default(), 200)
                    }
                    Do::Connect => need(
                        p.ids.len() > 1,
                        "connect takes the first card and at least one other in ids.",
                    ),
                    Do::Move => {
                        need(!p.ids.is_empty(), "Say which cards with ids.")?;
                        text("to", p.to.as_deref().unwrap_or_default(), 200)
                    }
                    Do::Remove => need(!p.ids.is_empty(), "Say which cards with ids."),
                }
            }
            Self::Task(p) => {
                text("The title", &p.title, 1024)?;
                ids(&p.ids)?;
                if p.steps.len() > 64 {
                    return Err(Error::say("At most 64 steps."));
                }
                p.steps.iter().try_for_each(|s| text("A step", s, 1024))?;
                p.notes.iter().try_for_each(|s| text("notes", s, 16_384))?;
                if p.due.as_deref().is_some_and(|d| !day(d)) {
                    return Err(Error::say("due is a day like 2026-12-24."));
                }
                if p.time.as_deref().is_some_and(|t| !clock(t)) {
                    return Err(Error::say("time is a time like 09:30."));
                }
                if p.time.is_some() && p.due.is_none() {
                    return Err(Error::say("A time needs a day: add due."));
                }
                Ok(())
            }
            Self::Run(p) => text("The workflow", &p.workflow, 200),
        }
    }
}
fn day(s: &str) -> bool {
    s.len() == 10
        && time::Date::parse(s, time::macros::format_description!("[year]-[month]-[day]")).is_ok()
}
fn clock(s: &str) -> bool {
    s.len() == 5
        && time::Time::parse(s, time::macros::format_description!("[hour]:[minute]")).is_ok()
}

impl Name {
    pub fn from_wire(name: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|n| n.wire() == name)
    }
    /// Enough for a program the person only lets look.
    pub const fn only_reads(self) -> bool {
        matches!(self.reach()[0], Reach::Reads)
    }
    pub fn goes(self, reach: Reach) -> bool {
        self.reach().contains(&reach)
    }
    pub fn admit(self, caller: &Caller) -> Result<(), Error> {
        if !self.only_reads() && !caller.work {
            Err(Error::Scope)
        } else {
            Ok(())
        }
    }
    /// It reads or writes something that is not on this computer.
    pub const fn reaches_out(self) -> bool {
        matches!(self, Self::Search | Self::Open | Self::Use | Self::Run)
    }
}
