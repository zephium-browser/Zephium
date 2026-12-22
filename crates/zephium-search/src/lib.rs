#![forbid(unsafe_code)]
//! One search per owner. Poll sources on the host's runtime and drop the
//! future on cancellation. Only the folded representation is for storage.
pub mod answers;
pub mod calculation;
mod contract;
mod detail;
mod field;
pub mod formula;
mod instant;
pub use instant::{answer_at, currency_query, instant, InstantAnswer, Quick, Rates};
mod catalog;
mod pictures;
mod places;
mod sites;
pub use catalog::{sites_starting_with, SiteMatch};
pub use sites::{known_site, matches_site};
mod source;
mod story;
mod subject;
mod watching;
pub use watching::*;
pub use zephium_map::Wall;

pub use contract::*;
pub use detail::{detail, Detail, Named, Part, MAX_PARTS};
pub use field::*;
pub use pictures::*;
pub use places::SearchPlaces;
pub use source::*;
pub use story::{
    asked, price, search_name, when, when_short, About, Branch, Details, Entry, Need, Story, Topic,
    MAX_READS,
};
pub use subject::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    #[error("invalid search input")]
    Invalid,
    #[error("search limit exceeded")]
    Limit,
    #[error("unexpected search response")]
    Protocol,
    #[error("access refused")]
    Refused,
    #[error("cannot reach search")]
    Offline,
    #[error("search unavailable")]
    Unavailable,
    #[error("results page blocked")]
    Wall(zephium_map::Wall),
}

pub type Result<T> = std::result::Result<T, Error>;

/// Plain title for pages read through any transport.
pub use zephium_public_fetch::page_title;

#[cfg(feature = "check-pages")]
pub mod capture;
pub use zephium_map::results::is_result_redirect;
