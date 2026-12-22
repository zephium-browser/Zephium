use super::{link, text, Url, Value};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TopStory {
    pub title: String,
    pub publisher: String,
    pub url: Url,
    pub picture: Option<Url>,
    pub published: Option<String>,
}

pub(super) fn read(row: &Value) -> Option<TopStory> {
    Some(TopStory {
        title: text(row, "title", 512)?,
        publisher: text(row, "publisher", 160)?,
        url: super::action(row)?,
        picture: link(row, "picture"),
        published: text(row, "published", 80),
    })
}
