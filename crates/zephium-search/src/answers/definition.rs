use super::{items, text, Value};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Definition {
    pub word: String,
    pub part_of_speech: Option<String>,
    pub meanings: Vec<String>,
}

pub(super) fn read(row: &Value) -> Option<Definition> {
    let meanings = items(row, "meanings", 8, |sense| text(sense, "text", 1024));
    (!meanings.is_empty()).then_some(Definition {
        word: text(row, "word", 128)?,
        part_of_speech: text(row, "part", 64),
        meanings,
    })
}
