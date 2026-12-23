use super::{items, link, text, Url, Value};
use crate::source::shown;
use zephium_core::search::SearchEngine;

/// A picture of what was searched for, as the page has it at its head.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Seen {
    /// What its page says of it. The engine's own picture has none.
    pub name: Option<String>,
    pub picture: Url,
    /// Where that is not known, it is told by the picture itself.
    pub size: Option<(u32, u32)>,
    pub page: Option<Url>,
}

/// How large a picture is asked for where its server makes any size.
const LARGE: u32 = 1280;

/// The engine cuts the pictures people took of a place to small squares. The
/// same address gives them whole, and as large as they are asked for.
fn whole(mut url: Url) -> (Url, bool) {
    let cut = url
        .path()
        .rsplit_once("=w")
        .filter(|(_, size)| size.ends_with("-n-k-no"))
        .map(|(path, _)| format!("{path}=w{LARGE}-h{LARGE}-k-no-rj"));
    let is_cut = cut.is_some();
    if let Some(path) = cut {
        url.set_path(&path);
    }
    (url, is_cut)
}

/// The engine keeps them itself, so nobody else learns that they were looked
/// at. An address anywhere else is not asked for.
pub(super) fn kept(row: &Value, key: &str) -> Option<Url> {
    let raw = row.get(key)?.as_str().filter(|raw| raw.len() <= 2048)?;
    let url = Url::parse(raw).ok()?;
    let plain = url.port().is_none() && url.username().is_empty() && url.password().is_none();
    (plain && shown::own(SearchEngine::Google, &url)).then_some(url)
}

pub(super) fn read(row: &Value) -> Option<Vec<Seen>> {
    let mut out: Vec<Seen> = Vec::new();
    let one = |row: &Value| {
        let (picture, is_cut) = whole(kept(row, "picture")?);
        let side = |key| {
            let side = row.get(key)?.as_u64()?;
            (16..=20_000).contains(&side).then_some(side as u32)
        };
        let is_own = kept(row, "url").is_some();
        Some(Seen {
            name: text(row, "name", 300).filter(|_| !is_own),
            picture,
            size: side("width").zip(side("height")).filter(|_| !is_cut),
            page: link(row, "url"),
        })
    };
    for seen in items(row, "all", 24, one) {
        // One page shows the same one large and small.
        let same =
            |s: &Seen| s.picture == seen.picture || (s.page.is_some() && s.page == seen.page);
        if !out.iter().any(same) {
            out.push(seen);
        }
    }
    (!out.is_empty()).then_some(out)
}
