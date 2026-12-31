//! Every command another program can give. The tool server, the command line
//! and the host all read this one table.
use crate::{ports::Caller, wire::Error};
use schemars::{schema_for, JsonSchema};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// How an answer may be written so that it is drawn as the person's own are.
pub const FORMS: &str = r##"An answer (put with pages) is Markdown and is drawn on the canvas. Begin with "# " and the outcome in one sentence. Tables, lists, quotes and code are drawn as such, and so are these fenced blocks:
```facts            lines "label: value [1]"
```chart unit       lines "label: number [1]"; ```line unit for a course over time
```days             "Friday 12 March: note [1]", under it stops "17:00 [name](address) @ place: why"
```day 2026-12-22   lines "09:00-10:30 what"
```costs €900       lines "what: 2 x €119 [1]"; the sum is worked out
```diagram Title    lines "Yeast -> Gas: breathes out"
```each             per thing "**Name** [1]", under it "for: " and "against: "
```parts            "0:20-1:10 | name | [1]", under it "said: " and "seen: "
```note Name        words they keep, whole
```message          "To:", "Subject:", a blank line, the text
"##;
// FINISHED BLOCKS (weather, comparison, map, tickets and so on) are listed here,
// and nowhere else, as they come to be: add their lines to FORMS above.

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
    Search, "search", [Changes], "Search the web.", "Open results by id, like 7k2q.3.";
    Open, "open", [Changes], "Open a result or address signed out.", "Returns page id and words.";
    Read, "read", [Reads AsThem], "Read by id. Signed-in pages need site permission.", "Use find for passages, from for more.";
    Use, "use", [Changes Leaves], "List controls on your page or press a number. Supply value to fill.", "Commitments and uncertain presses need approval.";
    Look, "look", [Reads], "List cards or other things in this space.", "Use the ids in other commands.";
    Put, "put", [Changes], "Leave a note, rewrite one with id, suggest knowledge with keep, or give pages for a Markdown answer that is drawn: tables, charts, days, diagrams.", "Cite pages in order [1], ![alt](1) for pictures. Tables take prices from cited pages. The server instructions list the fenced forms.";
    Arrange, "arrange", [Changes], "Create or name a workspace, connect cards, place, move or remove yours.", "Returns what changed.";
    Plan, "plan", [Reads], "Read the accepted workspace plan.", "Only tasks offered to you can be taken.";
    Take, "take", [Changes], "Take an offered task by id.", "Use the returned run id to report progress.";
    Report, "report", [Changes], "Report working, needs, ready or failed. Start with working without a run.", "Renew working within five minutes. Needs asks the person using line and up to four choices. Keep the question id for collect. No renewal while waiting.";
    Collect, "collect", [Changes], "Check your question by run and question id, or withdraw it before it is answered.", "Returns pending immediately or the person's answer once. Retry pending after a few seconds. An answer never grants permission.";
    Task, "task", [Changes], "Add a task.", "Returns its id.";
    Run, "run", [Changes Leaves], "Start an offered workflow.", "Returns a receipt.";
    Ask, "ask", [Changes], "Ask Zephium's agent a self-contained question.", "Returns its answer.";
    Time, "time", [Changes], "Time spent in this space today.", "By workspace.";

}

macro_rules! fields {
    ($name:ident { $($(#[$attr:meta])* $field:ident : $ty:ty),* $(,)? }) => {
        #[derive(Clone, Debug, Default, Serialize, Deserialize, JsonSchema)]
        #[serde(deny_unknown_fields)]
        pub struct $name { $($(#[$attr])* pub $field: $ty),* }
    };
}
fields!(Time {});
fields!(Ask {
    question: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    workspace: Option<String>,
});
fields!(Search {
    /// What to search for, in plain words.
    query: String,
    /// Id or exact name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    workspace: Option<String>,
});
fields!(Open {
    /// An https address, or the id of a result.
    what: String,
    /// Id or exact name.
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    value: Option<String>,
});
fields!(Look {
    /// What to see. Otherwise the cards on the workspace.
    #[serde(default)]
    at: At,
    /// Id or exact name.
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
    /// Ids of pages read, in citation order.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pages: Option<Vec<String>>,
    /// The card it is about.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    beside: Option<String>,
    /// A note you made, to write anew in place of adding another.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    id: Option<String>,
    /// Suggest this as something to remember. Needs beside: where you learned it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    keep: bool,
    /// Id or exact name.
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
    /// Put one card of yours beside another.
    Place,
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
    /// For place: the card to stand beside.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    beside: Option<String>,
    /// For place: how large, 240 to 1600. Left as it is when not given.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    width: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    height: Option<u16>,
    /// Id or exact name.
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
fields!(Plan {workspace:Option<String>});
fields!(Take { task:String,workspace:Option<String> });
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(inline)]
pub enum Progress {
    #[default]
    Working,
    Needs,
    Ready,
    Failed,
}
fields!(Report {
    state:Progress, line:String, run:Option<String>,workspace:Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    choices:Vec<String>,
});
fields!(Collect {
    run:String, question:String, workspace:Option<String>,
    #[serde(default)]
    withdraw:bool,
});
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
    /// Id or exact name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    workspace: Option<String>,
});
fields!(Run {
    /// The id or the command of the workflow, as look at workflows shows it.
    workflow: String,
    /// Id or exact name.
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
            Self::Plan(p) => p.workspace.as_deref(),
            Self::Take(p) => p.workspace.as_deref(),
            Self::Report(p) => p.workspace.as_deref(),
            Self::Collect(p) => p.workspace.as_deref(),
            Self::Task(p) => p.workspace.as_deref(),
            Self::Run(p) => p.workspace.as_deref(),
            Self::Ask(p) => p.workspace.as_deref(),
            Self::Read(_) | Self::Use(_) | Self::Time(_) => None,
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
            Self::Time(_) | Self::Plan(_) => Ok(()),
            Self::Take(p) => text("Task", &p.task, 64),
            Self::Collect(p) => {
                text("Run", &p.run, 64)?;
                text("Question id", &p.question, 64)
            }
            Self::Report(p) => {
                if p.choices.len() > 4
                    || (!p.choices.is_empty() && !matches!(p.state, Progress::Needs))
                {
                    return Err(Error::say("Only needs takes choices. Give at most four."));
                }
                for (i, c) in p.choices.iter().enumerate() {
                    text("Choice", c, 128)?;
                    if crate::reply::line(c, 128) != *c || p.choices[..i].contains(c) {
                        return Err(Error::say(
                            "Give distinct choices, each on one line with plain spacing.",
                        ));
                    }
                }
                text("Progress", &p.line, 512)?;
                if p.line.chars().any(char::is_control) {
                    return Err(Error::Invalid);
                }
                match &p.run {
                    Some(run) => text("Run", run, 64),
                    None if matches!(p.state, Progress::Working) => Ok(()),
                    _ => Err(Error::Invalid),
                }
            }
            Self::Ask(p) => text("Question", &p.question, 4096),
            Self::Use(p) => {
                text("The id", &p.id, 64)?;
                if let Some(value) = &p.value {
                    if p.press.is_none() {
                        return Err(Error::say("Choose a field number with press."));
                    }
                    text("Value", value, 1024)?;
                }
                Ok(())
            }
            Self::Look(_) => Ok(()),
            Self::Put(p) => {
                if let Some(id) = &p.id {
                    if p.keep || p.beside.is_some() || p.pages.is_some() {
                        return Err(Error::say(
                            "id rewrites a note: give no pages, beside or keep with it.",
                        ));
                    }
                    text("id", id, 64)?;
                    return text("The note", &p.text, 65_536);
                }
                if let Some(pages) = &p.pages {
                    if p.keep || p.beside.is_some() || pages.is_empty() || pages.len() > 8 {
                        return Err(Error::say(
                            "Give one to eight pages without keep or beside.",
                        ));
                    }
                    ids(pages)?;
                    return text("Answer", &p.text, 32768);
                }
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
                    Do::Place => {
                        need(p.ids.len() == 1, "place takes one card in ids.")?;
                        let sizes = [p.width, p.height];
                        need(
                            sizes.iter().flatten().all(|n| (240..=1600).contains(n)),
                            "A width or height is 240 to 1600.",
                        )?;
                        text("beside", p.beside.as_deref().unwrap_or_default(), 64)
                    }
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
        matches!(
            self,
            Self::Search | Self::Open | Self::Use | Self::Run | Self::Ask
        )
    }
}
