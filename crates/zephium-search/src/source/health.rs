//! Whether a results page was read as it is. An engine that changes how it
//! writes its page leaves rows without the words, the names or the addresses
//! that stand on every one of them, and such rows are worse than the page.

use zephium_map::results::{Organic, Row};
use zephium_map::FirstLayer;

use crate::is_result_redirect;

/// What is missing on most rows of a page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Broken {
    /// There is something on the page, and no list of pages.
    Rows,
    /// The passage under a title.
    Words,
    /// Whose page it is.
    Names,
    /// Where it lies.
    Addresses,
}

impl Broken {
    pub const ALL: [Self; 4] = [Self::Rows, Self::Words, Self::Names, Self::Addresses];

    /// All that is ever noted of it: neither what was asked nor any address.
    pub fn label(self) -> &'static str {
        match self {
            Self::Rows => "Search page without rows",
            Self::Words => "Search page without passages",
            Self::Names => "Search page without names",
            Self::Addresses => "Search page without addresses",
        }
    }
}

/// Of fewer rows than this nothing can be said.
const ENOUGH: usize = 3;

/// What a general results page of an engine lacks, if it was read badly.
pub(super) fn judge(layer: &FirstLayer) -> Option<Broken> {
    let rows = layer.organic.iter();
    let rows = rows.filter(|row| row.brand.row == Row::Page);
    // Links in a box of the engine's own have only a name. Where most rows are
    // like that, the page is read badly.
    let is_bare = |row: &&Organic| {
        let brand = &row.brand;
        let all = [&row.snippet, &brand.note, &brand.site, &brand.shown_address];
        all.iter()
            .all(|part| part.as_ref().is_none_or(|part| part.trim().is_empty()))
    };
    let (bare, mut rows): (Vec<_>, Vec<_>) = rows.partition(is_bare);
    if rows.len() < ENOUGH || bare.len() >= rows.len() {
        rows.extend(bare);
    }
    if rows.len() < ENOUGH {
        let others = layer.organic.len() - rows.len() + layer.video.len() + layer.images.len();
        return (rows.is_empty() && others > ENOUGH).then_some(Broken::Rows);
    }
    let few = |count: usize, of: usize| count * 2 < of;
    let told = |text: &Option<String>| text.as_ref().is_some_and(|text| !text.trim().is_empty());
    let words = rows
        .iter()
        .filter(|r| told(&r.snippet) || told(&r.brand.note));
    if few(words.count(), rows.len()) {
        return Some(Broken::Words);
    }
    // A link through the engine says neither whose page it is nor where.
    let hidden: Vec<_> = rows.iter().filter(|r| is_result_redirect(&r.url)).collect();
    let names = hidden.iter().filter(|r| told(&r.brand.site));
    if few(names.count(), hidden.len()) {
        return Some(Broken::Names);
    }
    let places = hidden.iter().filter(|r| told(&r.brand.shown_address));
    few(places.count(), hidden.len()).then_some(Broken::Addresses)
}
