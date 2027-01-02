//! Whether a line is the whole of what somebody wants, or work. It is asked
//! before one of the two models begins, so that none begins for nothing.
use super::*;

const RULES: &str = "Somebody said something to their assistant. Say which it is, in one word. line: a sentence or two is the whole of it, such as a greeting, thanks, a sum, one fact, a day, a word in another language, or something about what was just said. work: they want to see, choose, compare, plan, find, understand, write, buy or do something, or it takes looking up more than one thing. If it could be either, it is work.";

pub(in crate::workspace) fn of(model: &LeadModel, words: &str, before: &str) -> WorkModelRequest {
    /// So much tells it, however long it is.
    const MOST: usize = 600;
    let cut = |text: &str| text[..text.floor_char_boundary(MOST)].to_owned();
    let said = match before.is_empty() {
        true => cut(words),
        false => format!(
            "Before that they said: {}\n\nNow: {}",
            cut(before),
            cut(words)
        ),
    };
    let said = WorkModelMessage::User(vec![WorkModelPart::Text(said)]);
    WorkModelRequest {
        model: model.entry.model.clone(),
        cache_key: None,
        system: vec![WorkModelSystemBlock {
            text: RULES.into(),
            cache: false,
        }],
        tools: vec![],
        messages: vec![said],
        max_output_tokens: 16.min(model.entry.max_output),
        reasoning: None,
        native_search: false,
        parallel_tools: false,
        tool_choice: WorkModelToolChoice::Auto,
        volatile_tail: 0,
        image_fence: None,
    }
}

/// Whatever is no plain word for a line is work.
pub(in crate::workspace) fn is_line(said: &str) -> bool {
    let said = said.trim_matches(|c: char| !c.is_alphabetic());
    said.eq_ignore_ascii_case("line")
}
