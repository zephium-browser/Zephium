use super::{link, pictures::kept, text, Url, Value};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TopStory {
    pub title: String,
    pub publisher: String,
    pub url: Url,
    pub picture: Option<Url>,
    pub published: Option<String>,
    /// How it begins.
    pub text: Option<String>,
}

pub(super) fn read(row: &Value) -> Option<TopStory> {
    Some(TopStory {
        title: text(row, "title", 512)?,
        publisher: text(row, "publisher", 160)?,
        url: super::action(row)?,
        picture: link(row, "picture").or_else(|| kept(row, "picture")),
        // "Video16 minutes ago": what kind it is stands glued before.
        published: text(row, "published", 80)
            .map(|told| told.trim_start_matches("Video").trim_start().to_owned()),
        text: text(row, "text", 1024),
    })
}
