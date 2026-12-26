use super::{link, text, Url, Value};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Video {
    pub title: String,
    pub url: Url,
    pub picture: Option<Url>,
    pub publisher: Option<String>,
    pub duration: Option<String>,
}

pub(super) fn read(row: &Value) -> Option<Video> {
    Some(Video {
        title: text(row, "title", 512)?,
        url: super::action(row)?,
        picture: link(row, "picture"),
        publisher: text(row, "publisher", 160),
        duration: text(row, "duration", 12).filter(|s| {
            let parts: Vec<_> = s.split(':').collect();
            (2..=3).contains(&parts.len())
                && parts.iter().all(|p| p.bytes().all(|b| b.is_ascii_digit()))
                && parts[0].len() <= 3
                && parts[0].parse::<u16>().is_ok()
                && parts[1..]
                    .iter()
                    .all(|p| p.len() == 2 && p.parse::<u8>().is_ok_and(|n| n < 60))
        }),
    })
}
