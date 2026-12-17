use crate::{
    error::Failure,
    request::{Call, Request},
};
use clap::Subcommand;
use serde_json::{json, Value};

#[derive(Subcommand)]
pub enum Workspace {
    /// List spaces granted to this client
    Spaces,
    /// List workspaces in the selected space
    List,
    /// Create a workspace in this space
    Create { name: String },
    /// List cards, starting after an optional full card ID
    Cards {
        #[arg(long)]
        after: Option<String>,
    },
    /// Read a page by card ID
    Page { card: String },
    /// Add a page to this workspace
    Open { url: String, title: String },
    /// Read a note by card ID
    Note { card: String },
    /// Create a note
    Write { text: String },
    /// Connect two cards
    Connect { from: String, to: String },
    /// Read an answer by card ID
    Answer { card: String },
    /// List tasks and runs
    Tasks {
        #[arg(long)]
        after: Option<String>,
    },
    /// Add a task with selected cards and an optional YYYY-MM-DD date
    Add {
        title: String,
        #[arg(long)]
        notes: Option<String>,
        #[arg(long)]
        due: Option<String>,
        #[arg(long)]
        card: Vec<String>,
    },
    /// Find relevant knowledge
    Knowledge { query: Option<String> },
    /// Propose new knowledge from a source card for review
    Propose {
        source: String,
        text: String,
        #[arg(long)]
        link: Vec<String>,
    },
    /// Propose completion when the selected page element appears or matches
    Check {
        task: String,
        card: String,
        selector: String,
        #[arg(long)]
        quote: Option<String>,
        #[arg(long, conflicts_with = "below")]
        equals: Option<String>,
        #[arg(long)]
        below: Option<i64>,
    },
    /// List offered skills
    Skills,
    /// List offered workflows
    Workflows,
    /// Request a workflow run
    Run { workflow: String },
    /// Wait up to ten seconds for changes since a workspace revision
    Watch { after: i64 },
}

impl Workspace {
    pub fn request(
        self,
        space: Option<String>,
        workspace: Option<String>,
        revision: Option<i64>,
    ) -> Result<Request, Failure> {
        let inspect = |mut request: Value| {
            if request["op"] != "spaces" {
                request["space"] = json!(space);
            }
            if request["op"] != "spaces" && request["op"] != "workspaces" {
                request["workspace"] = json!(workspace);
            }
            ("workspace.inspect", json!({"request":request}))
        };
        let edit = |request: Value| {
            (
                "workspace.change",
                json!({"space":space,"workspace":workspace,"revision":revision,"request":request}),
            )
        };
        let (action, params) = match self {
            Self::Spaces => inspect(json!({"op":"spaces"})),
            Self::List => inspect(json!({"op":"workspaces"})),
            Self::Create { name } => edit(json!({"op":"create_workspace","name":name})),
            Self::Cards { after } => inspect(json!({"op":"cards","after":after})),
            Self::Page { card } => (
                "workspace.page",
                json!({"space":space,"workspace":workspace,"card":card}),
            ),
            Self::Open { url, title } => edit(json!({"op":"open_page","title":title,"url":url})),
            Self::Note { card } => inspect(json!({"op":"note","card":card})),
            Self::Write { text } => edit(json!({"op":"note","text":text})),
            Self::Connect { from, to } => edit(json!({"op":"connect","from":from,"to":to})),
            Self::Answer { card } => inspect(json!({"op":"answer","card":card})),
            Self::Tasks { after } => inspect(json!({"op":"tasks","after":after})),
            Self::Add {
                title,
                notes,
                due,
                card,
            } => edit(json!({"op":"task","title":title,"notes":notes,"due":due,"cards":card})),
            Self::Knowledge { query } => inspect(json!({"op":"knowledge","query":query})),
            Self::Propose { text, source, link } => {
                edit(json!({"op":"propose","text":text,"source":source,"links":link}))
            }
            Self::Check {
                task,
                card,
                selector,
                quote,
                equals,
                below,
            } => {
                let condition = if let Some(value) = equals {
                    json!({"kind":"equals","value":value})
                } else if let Some(value) = below {
                    json!({"kind":"below","value":value})
                } else {
                    json!({"kind":"appeared"})
                };
                edit(
                    json!({"op":"propose_check","task":task,"card":card,"selector":selector,"quote":quote,"condition":condition}),
                )
            }
            Self::Skills => inspect(json!({"op":"skills"})),
            Self::Workflows => inspect(json!({"op":"workflows"})),
            Self::Run { workflow } => edit(json!({"op":"run","workflow":workflow})),
            Self::Watch { after } => (
                "workspace.watch",
                json!({"space":space,"workspace":workspace,"after":after}),
            ),
        };
        zephium_control::catalog::Name::ALL
            .iter()
            .find(|n| n.wire() == action)
            .and_then(|n| n.parse(params.clone()).ok())
            .ok_or_else(|| {
                Failure::usage(
                    "Check --space, --workspace and the arguments. Changes require --revision.",
                )
            })?;
        Ok(Request::Call(Call { action, params }))
    }
}
