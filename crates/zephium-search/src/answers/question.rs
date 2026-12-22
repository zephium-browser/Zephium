use super::{text, Value};

pub(super) fn read(row: &Value) -> Option<String> {
    let question = text(row, "question", 512)?;
    (question.ends_with(['?', '？', '؟']) && question.chars().any(char::is_alphabetic))
        .then_some(question)
}
