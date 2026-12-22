use crate::{Item, ItemBody, ItemStatus};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Activity {
    Prompt,
    Thinking,
    Reply,
    Reading,
    Searching,
    Running,
    Editing(usize),
    Planning,
    Delegating,
    Tool,
    Notice,
}

impl Item {
    /// Keep provider strings out of the status line. The inspector uses body.
    pub fn activity(&self) -> Activity {
        use Activity::*;
        match &self.body {
            ItemBody::User { .. } => Prompt,
            ItemBody::Agent { .. } => Reply,
            ItemBody::Reasoning { .. } => Thinking,
            ItemBody::Command { .. } => Running,
            ItemBody::FileChange { files } => Editing(files.len()),
            ItemBody::Search { .. } => Searching,
            ItemBody::Plan { .. } => Planning,
            ItemBody::Subagent { .. } => Delegating,
            ItemBody::Notice { .. } => Notice,
            ItemBody::Tool { name, .. } => match name
                .rsplit("__")
                .next()
                .unwrap_or_default()
                .to_ascii_lowercase()
                .as_str()
            {
                "read" | "read_file" | "list_directory" | "look" | "webfetch" => Reading,
                "search" | "grep" | "glob" | "websearch" | "file_search" => Searching,
                "run_shell_command" | "bash" | "terminal" => Running,
                "update_plan" | "todowrite" => Planning,
                _ => Tool,
            },
        }
    }

    pub fn summary(&self) -> String {
        use Activity::*;
        match self.status {
            ItemStatus::Failed => return "Failed".into(),
            ItemStatus::Interrupted => return "Interrupted".into(),
            ItemStatus::Declined => return "Declined".into(),
            _ => {}
        }
        let done = self.status == ItemStatus::Done;
        let (working, finished) = match self.activity() {
            Prompt => ("Sending a message", "Sent a message"),
            Reply => ("Writing a reply", "Wrote a reply"),
            Thinking => ("Thinking", "Thought through the request"),
            Reading => ("Reading", "Read the material"),
            Searching => ("Searching", "Searched for sources"),
            Running => ("Running a command", "Ran a command"),
            Editing(n) => {
                let verb = if done { "Changed" } else { "Changing" };
                let noun = if n == 1 { "file" } else { "files" };
                return format!("{verb} {n} {noun}");
            }
            Planning => ("Updating the plan", "Updated the plan"),
            Delegating => ("Working with another agent", "Worked with another agent"),
            Tool => ("Using a tool", "Used a tool"),
            Notice => ("Notice", "Notice"),
        };
        if done { finished } else { working }.into()
    }
}
