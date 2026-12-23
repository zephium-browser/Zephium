use super::{items, text, Value};

/// Words in another language.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Translation {
    pub asked: Option<String>,
    pub said: String,
    /// How that is spoken, where it is written in other letters.
    pub sound: Option<String>,
    pub language: Option<String>,
    /// What else can stand for it, and what each of them means.
    pub others: Vec<(String, String)>,
}

pub(super) fn read(row: &Value) -> Option<Translation> {
    let word = |raw: &String| raw.contains(|c: char| c.is_alphabetic());
    Some(Translation {
        said: text(row, "said", 1024).filter(word)?,
        asked: text(row, "asked", 1024).filter(word),
        sound: text(row, "sound", 1024).filter(word),
        language: text(row, "language", 48).filter(word),
        others: items(row, "others", 8, |one| {
            Some((text(one, "said", 128)?, text(one, "means", 256)?))
        }),
    })
}
