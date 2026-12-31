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
        let done = self.status == ItemStatus::Done;
        let failed = self.status == ItemStatus::Failed;
        if matches!(self.status, ItemStatus::Interrupted | ItemStatus::Declined) {
            return if self.status == ItemStatus::Interrupted {
                "Interrupted"
            } else {
                "Declined"
            }
            .into();
        }
        let verb = |active, finished| if done { finished } else { active };
        let detail = match &self.body {
            ItemBody::Command {
                command,
                output_tail,
                ..
            } => {
                let words = command.split_ascii_whitespace().take(6).collect::<Vec<_>>();
                match words.as_slice() {
                    ["cargo", "test", ..] | ["cargo", "nextest", "run", ..] => {
                        if (done || failed)
                            && let Some(result) = test_count(output_tail)
                        {
                            return result;
                        }
                        Some(verb("Running tests", "Ran tests").to_owned())
                    }
                    ["cargo", "build", ..] => {
                        Some(verb("Building the project", "Built the project").into())
                    }
                    ["cargo", "check" | "clippy", ..] => {
                        Some(verb("Checking the project", "Checked the project").into())
                    }
                    ["rg" | "grep", pattern, ..] if !pattern.starts_with('-') => {
                        clean(pattern).map(|p| format!("{} for {p}", verb("Searching", "Searched")))
                    }
                    ["cat" | "head" | "tail", file] if !file.starts_with('-') => {
                        basename(file).map(|name| format!("{} {name}", verb("Reading", "Read")))
                    }
                    _ => None,
                }
            }
            ItemBody::FileChange { files } => {
                files.first().and_then(|f| basename(&f.path)).map(|name| {
                    let rest = match files.len() {
                        1 => String::new(),
                        2 => " and 1 other file".into(),
                        n => format!(" and {} other files", n - 1),
                    };
                    format!("{} {name}{rest}", verb("Changing", "Changed"))
                })
            }
            ItemBody::Search { query } => {
                clean(query).map(|q| format!("{} for {q}", verb("Searching", "Searched")))
            }
            ItemBody::Tool { input, .. } => {
                let data = serde_json::from_str::<serde_json::Value>(input).unwrap_or_default();
                match self.activity() {
                    Reading => {
                        let subject = ["file_path", "path"]
                            .iter()
                            .find_map(|k| basename(data[*k].as_str()?))
                            .or_else(|| {
                                url::Url::parse(data["url"].as_str()?)
                                    .ok()?
                                    .host_str()
                                    .and_then(clean)
                            })
                            .or_else(|| clean(data["id"].as_str()?));
                        subject.map(|s| format!("{} {s}", verb("Reading", "Read")))
                    }
                    Searching => ["query", "pattern"]
                        .iter()
                        .find_map(|k| clean(data[*k].as_str()?))
                        .map(|s| format!("{} for {s}", verb("Searching", "Searched"))),
                    _ => None,
                }
            }
            _ => None,
        };
        if let Some(line) = detail {
            return if failed {
                format!("{} failed", line)
            } else {
                line
            };
        }
        if failed {
            return "Action failed".into();
        }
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

impl crate::Request {
    /// What it is about in one line, wherever the person is. Nothing can be
    /// allowed by it: the whole request stays with the work itself, and what
    /// may hold a key or an address is only said in general.
    pub fn summary(&self) -> String {
        use crate::RequestKind::*;
        let short = |s: &String| {
            let line = clean(s)?;
            Some(match line.len() < s.trim().len() {
                true => format!("{line}…"),
                false => line,
            })
        };
        let said = |s: &String| {
            let plain = s.replace(['?', '#', '@'], "");
            clean(&plain).map(|_| crate::bounds::cap(s.trim(), 240))
        };
        let wants = |what: Option<String>, else_: &str| match what {
            Some(what) => format!("Wants to {what}"),
            None => else_.to_owned(),
        };
        match &self.kind {
            Command { command, .. } => wants(
                short(command).map(|command| format!("run {command}")),
                "Wants to run a command",
            ),
            Edit { files, .. } => match &files[..] {
                [file] => wants(
                    basename(file).map(|name| format!("change {name}")),
                    "Wants to change a file",
                ),
                [] => "Wants to change files".to_owned(),
                files => format!("Wants to change {} files", files.len()),
            },
            Permission { .. } => "Wants more than it may do".to_owned(),
            Tool { name, title, .. } => wants(
                short(title)
                    .or_else(|| short(name))
                    .map(|tool| format!("use {tool}")),
                "Wants to use a tool",
            ),
            Question { questions } => (questions.first())
                .and_then(|question| said(&question.text))
                .unwrap_or_else(|| "Has a question".to_owned()),
            Elicitation { message } => said(message).unwrap_or_else(|| "Has a question".to_owned()),
            Plan { .. } => "Has a plan for you to look at".to_owned(),
        }
    }
}

fn clean(s: &str) -> Option<String> {
    if s.trim().is_empty()
        || s.len() > 4096
        || s.contains("://")
        || s.contains("zph1_")
        || s.contains(['@', '?', '#'])
        || crate::contains_recognized_secret(s)
        || s.chars()
            .any(|c| c.is_control() || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
    {
        return None;
    }
    Some(crate::bounds::cap(s.trim(), 96))
}
fn basename(s: &str) -> Option<String> {
    if s.contains("://") || s.contains("zph1_") || crate::contains_recognized_secret(s) {
        return None;
    }
    clean(s.rsplit(['/', '\\']).next()?)
}
fn test_count(output: &str) -> Option<String> {
    let (mut ran, mut failed) = (0u32, 0u32);
    for line in output
        .lines()
        .filter_map(|s| s.strip_prefix("test result: "))
    {
        let mut words = line.split_ascii_whitespace();
        if !matches!(words.next()?, "ok." | "FAILED.") {
            return None;
        }
        let n = words.next()?.parse::<u32>().ok()?;
        if words.next()? != "passed;" {
            return None;
        }
        let f = words.next()?.parse::<u32>().ok()?;
        if words.next()? != "failed;" {
            return None;
        }
        ran = ran.checked_add(n)?.checked_add(f)?;
        failed = failed.checked_add(f)?;
    }
    (ran > 0).then(|| {
        format!(
            "{} test{} ran, {failed} failed",
            ran,
            if ran == 1 { "" } else { "s" }
        )
    })
}

/// Compact one turn. Keep the sequence numbers so expanding a line can
/// retrieve individual entries without copying their output into the view.
pub struct ActivityLine {
    pub text: String,
    pub entries: Vec<u64>,
}
pub fn grouped(items: &[Item], turn: &crate::TurnId) -> Vec<ActivityLine> {
    use Activity::*;
    let mut groups: [Vec<&Item>; 5] = Default::default();
    for item in items
        .iter()
        .rev()
        .take(crate::bounds::ITEMS)
        .filter(|i| &i.turn == turn)
    {
        let index = match item.activity() {
            Prompt | Thinking | Notice => continue,
            Reading | Searching => 0,
            Editing(_) => 1,
            Running | Tool => 2,
            Planning | Delegating => 3,
            Reply => 4,
        };
        groups[index].push(item);
    }
    let mut lines = vec![];
    for group in groups {
        if let Some(latest) = group.first() {
            let mut text = latest.summary();
            let failed = group
                .iter()
                .filter(|i| i.status == ItemStatus::Failed)
                .count();
            if group.len() > 1 {
                text.push_str(&format!(" · {} actions", group.len()));
                if failed > 0 {
                    text.push_str(&format!(", {failed} failed"))
                }
            }
            lines.push(ActivityLine {
                text,
                entries: group.iter().rev().map(|i| i.seq).collect(),
            });
        }
    }
    lines.sort_by_key(|l| l.entries.last().copied());
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn uses_only_complete_test_totals_and_keeps_private_data_out() {
        assert_eq!(
            test_count(
                "test result: ok. 2 passed; 0 failed;\ntest result: FAILED. 1 passed; 1 failed;"
            )
            .unwrap(),
            "4 tests ran, 1 failed"
        );
        assert!(test_count("test result: FAILED. 10 passed; ").is_none());
        assert!(basename("https://example.invalid/path/private").is_none());
        assert!(clean("ok\u{202e}txt").is_none());
    }
}
