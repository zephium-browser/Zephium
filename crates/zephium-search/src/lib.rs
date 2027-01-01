#![forbid(unsafe_code)]
//! One search per owner. Poll sources on the host's runtime and drop the
//! future on cancellation. Only the folded representation is for storage.
mod added;
pub mod answers;
pub use answers::only_page_shows;
pub mod calculation;
mod contract;
mod field;
pub mod formula;
pub mod hours;
mod instant;
mod named;
pub use instant::{
    answer_at, currency_query, foreign, instant, money, neighbours, write_figures_as,
    InstantAnswer, Quick, Rates,
};
mod catalog;
pub mod form;
pub mod part;
mod person;
mod pictures;
mod price;
mod sites;
mod told;
pub use catalog::{sites_starting_with, SiteMatch};
pub use named::{named, Named, Says};
pub use sites::{known_site, matches_site, place_to_use, used_for};
pub use told::{Passage, Told};
mod picks;
mod sheet;
mod source;
mod spread;
mod subject;
mod tongue;
pub use picks::{asks_best, picks, Pick};
mod versus;
pub use versus::{rows, two, Row};
mod watching;
mod words;
pub use watching::*;
pub use words::{asked, search_name};
pub use zephium_map::Wall;

pub use added::{Extra, Offers};
pub use contract::*;
pub use field::*;
pub use person::{Home, Person};
pub use pictures::*;
pub use price::price;
pub use sheet::*;
pub use source::*;
pub use spread::{Piece, Spread};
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

/// How something is done, as a page tells it.
pub use zephium_map::doc::steps;

/// Plain title for pages read through any transport.
pub use zephium_public_fetch::page_title;

#[cfg(feature = "check-pages")]
pub mod capture;
pub use zephium_map::results::is_result_redirect;

/// Behind this address is the engine that found a page, and not the page.
pub fn is_hidden(url: &url::Url) -> bool {
    let engine = zephium_core::search::SearchEngine::of_results_url(url);
    is_result_redirect(url) || engine.is_some()
}
