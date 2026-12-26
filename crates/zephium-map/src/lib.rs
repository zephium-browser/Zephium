#![forbid(unsafe_code)]

pub mod destinations;
pub mod doc;
pub mod glance;
pub mod reading;

/// Text on one line and within `limit`, without what cannot be seen.
pub(crate) fn line(raw: &str, limit: usize) -> String {
    let mut out = String::new();
    let mut space = false;
    for ch in raw.chars().filter(|&c| visible_char(c)) {
        if ch.is_whitespace() || ch.is_control() {
            space = !out.is_empty();
            continue;
        }
        if out.len() + usize::from(space) + ch.len_utf8() > limit {
            break;
        }
        if std::mem::take(&mut space) {
            out.push(' ');
        }
        out.push(ch);
    }
    out
}

/// The same for something that is shown as it is. One that looks like an
/// address is refused, for nobody checked where it leads.
pub fn shown(raw: &str, limit: usize) -> Option<String> {
    let out = line(raw, limit);
    let lower = out.to_ascii_lowercase();
    (!out.is_empty()
        && !lower.contains("://")
        && !lower.split_whitespace().any(|word| {
            word.starts_with("www.")
                || word.starts_with("https:")
                || word.starts_with("http:")
                || word
                    .split_once('/')
                    .is_some_and(|(host, _)| host.contains('.'))
        }))
    .then_some(out)
}
pub mod key;
pub mod locator;
pub mod query;
pub mod results;

pub use doc::{Doc, DocBuilder, DocError, DocLimits, Node};
pub use key::{Locator, PageKey, PageMatch, PlaceKey, SiteKey};
pub use query::{read_query, QueryKind, QueryRead, SectionRole};
pub use results::{read_results, FirstLayer, ResultsRead, Wall};

pub(crate) fn flatten(text: &str) -> String {
    text.split(|c: char| c.is_whitespace() || c.is_control())
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

pub mod compare;
mod linked;
pub mod passage;
pub mod robots;
pub mod session;
pub mod site;
pub mod spread;
pub use passage::Passage;
pub use session::{Config, Effect, Input, MapEvent, Session};
pub use site::{Entry, Place, PlaceNotes, Source, Tier};

fn ancestors(nodes: &[Node], at: usize) -> impl Iterator<Item = usize> + '_ {
    std::iter::successors(Some(at), |&i| nodes[i].parent_index())
}
fn visible(nodes: &[Node], at: usize) -> bool {
    ancestors(nodes, at).all(|i| {
        !nodes[i].hidden
            && !nodes[i].marks.has(doc::Marks::SPONSORED)
            && !nodes[i].marks.has(doc::Marks::GENERATED)
    })
}

fn visible_char(c: char) -> bool {
    !matches!(c, '\u{061c}' | '\u{180e}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}')
}
pub fn clean_text(text: &str) -> String {
    text.chars().filter(|&c| visible_char(c)).collect()
}
