use serde_json::Value;
use std::io::{self, Write};

#[derive(Debug)]
pub struct Failure {
    pub code: u8,
    pub wire: Option<zephium_control::wire::Error>,
    message: String,
    candidates: Vec<String>,
}

impl Failure {
    pub fn new(code: u8, message: impl Into<String>) -> Self {
        Self {
            code,
            wire: None,
            message: message.into(),
            candidates: Vec::new(),
        }
    }

    pub fn usage(message: impl Into<String>) -> Self {
        Self::new(2, message)
    }

    pub fn offline(command: &str) -> Self {
        Self::new(
            3,
            format!("Zephium isn't running. `{command} open` starts it."),
        )
    }

    pub fn refusal(reason: &str, data: &Value) -> Self {
        let (code, message) = match reason {
            "unauthorized" => (4, "Access was refused. Check connected clients in Zephium Settings and pair again if needed."),
            "scope" => (4, "This client doesn't have access. Review its permissions in Zephium Settings."),
            "bound" => (4, "This session grant is limited to its own task."),
            "confirm_declined" => (5, "Declined in Zephium."),
            "confirm_timeout" => (5, "Confirmation expired. Try again and respond in Zephium."),
            "not_found" => (6, "Zephium couldn't find that item. List current items and check the ID."),
            "ambiguous" => (2, "More than one item matches. Use a longer ID or the full name."),
            "invalid" => (2, "Zephium couldn't use that input. Check the command's --help and try again."),
            "conflict" => (1, "The item changed. Read it again before retrying."),
            "taken_over" => (4, "The person took over this tab."),
            "rate_limited" => {
                let message = data["retry_ms"].as_u64().map_or_else(
                    || "Too many requests. Wait a moment and try again.".into(),
                    |ms| format!("Too many requests. Try again in {ms} ms."),
                );
                return Self::new(7, message);
            }
            "too_large" => (1, "The request or result was too large. Use less text or narrow the list."),
            "busy" => (1, "Zephium is busy. Try again in a moment."),
            "unavailable" => (1, "This action is unavailable. Check the corresponding feature in Zephium."),
            "private" => (1, "Use a regular Zephium window for this command."),
            "profile_closed" => (1, "Open a window for this profile in Zephium and try again."),
            "upgrade" => (1, "The app and command line use different protocols. Update Zephium and reinstall its command."),
            _ => (1, "Zephium couldn't complete the request. Try again."),
        };
        let mut failure = Self::new(code, message);
        if reason == "ambiguous" {
            failure.candidates = data["candidates"]
                .as_array()
                .into_iter()
                .flatten()
                .take(20)
                .filter_map(|candidate| {
                    let name = candidate["title"]
                        .as_str()
                        .or_else(|| candidate["name"].as_str());
                    let label = match (
                        candidate.as_str().or_else(|| candidate["id"].as_str()),
                        name,
                    ) {
                        (Some(id), Some(name)) => format!("{id}  {name}"),
                        (Some(id), None) => id.to_owned(),
                        (None, Some(name)) => name.to_owned(),
                        _ => return None,
                    };
                    Some(crate::render::fit(&crate::render::clean(&label), 72))
                })
                .collect();
        }
        failure
    }

    pub fn write(&self, out: &mut impl Write) -> io::Result<()> {
        if !self.message.is_empty() {
            writeln!(out, "{}", self.message)?;
        }
        for candidate in &self.candidates {
            writeln!(out, "  {candidate}")?;
        }
        Ok(())
    }
}

impl From<io::Error> for Failure {
    fn from(error: io::Error) -> Self {
        if error.kind() == io::ErrorKind::BrokenPipe {
            Self::new(0, "")
        } else {
            Self::new(1, "Could not write command output.")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn refusal_exit_codes_and_next_steps() {
        for (reason, code) in [
            ("invalid", 2),
            ("ambiguous", 2),
            ("unauthorized", 4),
            ("scope", 4),
            ("bound", 4),
            ("confirm_declined", 5),
            ("confirm_timeout", 5),
            ("not_found", 6),
            ("rate_limited", 7),
            ("conflict", 1),
            ("upgrade", 1),
            ("private", 1),
        ] {
            assert_eq!(
                Failure::refusal(reason, &Value::Null).code,
                code,
                "{reason}"
            );
        }
        assert_eq!(Failure::offline("zephium-dev").code, 3);
        assert_eq!(
            Failure::offline("zephium").message,
            "Zephium isn't running. `zephium open` starts it."
        );
        assert!(Failure::refusal("rate_limited", &json!({"retry_ms":123}))
            .message
            .contains("123 ms"));
    }

    #[test]
    fn ambiguity_lists_candidates_without_terminal_controls() {
        let failure = Failure::refusal(
            "ambiguous",
            &json!({"candidates":[
                {"id":"7K2Q0123","title":"Draft\u{1b}[2J"}, "7K2Q7890"
            ]}),
        );
        let mut out = Vec::new();
        failure.write(&mut out).unwrap();
        assert_eq!(String::from_utf8(out).unwrap(),
            "More than one item matches. Use a longer ID or the full name.\n  7K2Q0123  Draft�[2J\n  7K2Q7890\n");
    }
}
