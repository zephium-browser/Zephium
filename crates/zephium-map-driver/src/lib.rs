#![forbid(unsafe_code)]

#[cfg(feature = "legacy-map")]
mod driver;
mod io;
pub mod media;
#[cfg(feature = "legacy-map")]
mod memo;
mod page;
mod public;
#[cfg(feature = "legacy-map")]
pub mod wire;
pub mod work_page;

#[cfg(feature = "legacy-map")]
pub use driver::{Counts, Driver, MapRequest, CHANGE_BUFFER, MAX_WAITING_OPENS, TICK};
#[cfg(feature = "legacy-map")]
pub use io::{Clock, Io, SystemClock};
pub use io::{
    FetchRequest, Fetcher, IllustratedPage, OpenResults, PagePictures, PageTile, Raster,
    RasterFetcher, RasterRequest, Reading, ResultsPage, ResultsSource,
};
#[cfg(feature = "legacy-map")]
pub use memo::{
    Memo, MemoryMemo, MAX_MEMO_BYTES, MAX_MEMO_PLACES, MAX_MEMO_PROFILES, MAX_PROFILE_KEY_BYTES,
};
pub use page::{
    awaits_results, inspect_results, parse as parse_results_page, ResultsInspection,
    MAX_RESULTS_PAGE_BYTES, MAX_RESULTS_SOURCE_BYTES,
};
pub use public::{failure as public_failure, PublicIo};
