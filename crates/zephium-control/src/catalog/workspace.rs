//! The native workspace catalog uses exact IDs. No prefix matching across spaces.
use super::types::*;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

macro_rules! record {
    ($name:ident { $($field:ident : $ty:ty),* $(,)? }) => {
        #[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
        #[serde(deny_unknown_fields)]
        pub struct $name { $(pub $field: $ty),* }
    };
}
record!(TaskFields {
    time: Option<String>,
    deadline: Option<Date>,
    priority: Option<Priority>,
    duration: Option<u32>,
    someday: Option<bool>,
    labels: Option<Vec<String>>,
    steps: Option<Vec<Step>>,
    repeat: Option<CaptureRepeat>,
    project: Option<Id>,
    heading: Option<String>,
});

record!(Inspect { request: Read });
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Read {
    Spaces,
    Workspaces {
        space: Id,
    },
    Cards {
        space: Id,
        workspace: Id,
        after: Option<Id>,
    },
    Note {
        space: Id,
        workspace: Id,
        card: Id,
    },
    Answer {
        space: Id,
        workspace: Id,
        card: Id,
    },
    Tasks {
        space: Id,
        workspace: Id,
        after: Option<Id>,
    },
    Knowledge {
        space: Id,
        workspace: Id,
        query: Option<Title>,
    },
    Skills {
        space: Id,
        workspace: Id,
    },
    Workflows {
        space: Id,
        workspace: Id,
    },
}
record!(Page {
    space: Id,
    workspace: Id,
    card: Id
});
record!(Watch {
    space: Id,
    workspace: Id,
    after: i64
});
record!(Change {
    space: Id,
    workspace: Option<Id>,
    revision: i64,
    request: Edit,
});

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Match {
    Appeared,
    Below { value: i64 },
    Equals { value: PageText },
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Edit {
    CreateWorkspace {
        name: Title,
    },
    OpenPage {
        url: LinkUrl,
        title: Title,
    },
    Note {
        text: NoteText,
    },
    Connect {
        from: Id,
        to: Id,
    },
    Task {
        title: TaskTitle,
        notes: Option<TaskNotes>,
        due: Option<Date>,
        plan: Option<Box<TaskFields>>,
        cards: Option<Vec<Id>>,
    },
    Propose {
        text: CaptureText,
        source: Id,
        links: Option<Vec<Id>>,
    },
    ProposeCheck {
        task: Id,
        card: Id,
        selector: PageText,
        quote: Option<PageText>,
        condition: Match,
    },
    Run {
        workflow: Id,
    },
}
record!(Reply {
    revision:i64,
    rows:Vec<Row>,
    more:bool,
    untrusted:True,
});
record!(Row {
    kind:String,
    id:Option<Id>,
    title:Option<TaskTitle>,
    text:Option<NoteText>,
    state:Option<String>,
    changed:Option<i64>,
    links:Option<Vec<Id>>,
    owner:Option<String>,
    applies:Option<String>,
    source:Option<NoteText>,
    order:Option<i64>,
    plan:Option<TaskFields>,
});
