#![forbid(unsafe_code)]
//! One search per owner. Poll sources on the host's runtime and drop the
//! future on cancellation. Only the folded representation is for storage.
mod contract;
mod field;
mod layout;
mod pictures;
mod places;
mod source;
mod subject;

pub use contract::*;
pub use field::*;
pub use layout::*;
pub use pictures::*;
pub use places::SearchPlaces;
pub use source::*;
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
