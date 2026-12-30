use std::{future::Future, pin::Pin, time::Duration};

use url::Url;
use zephium_map::session::{Expect, Failure, FetchResult};

pub type Reading<T> = Pin<Box<dyn Future<Output = T> + Send + 'static>>;

pub struct ResultsPage {
    /// The serialised live DOM of the committed results page.
    pub html: String,
    pub url: Url,
    pub truncated: bool,
}

/// Session pixels from a committed page. Never serialised with its links.
#[derive(Clone)]
pub struct PageTile {
    pub url: Url,
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}
pub type IllustratedPage = (ResultsPage, Vec<PageTile>);

/// What a page that is still open can show of its own pictures. Those it
/// cannot are left out, and it closes with the last one.
pub type PagePictures = Box<dyn FnOnce(Vec<Url>) -> Reading<Vec<PageTile>> + Send>;
/// A page of results and, while it stays open, its pictures.
pub type OpenResults = (IllustratedPage, Option<PagePictures>);

pub trait ResultsSource: Send + Sync {
    fn illustrated(
        &self,
        url: Url,
        _continuation: bool,
    ) -> Reading<Result<IllustratedPage, Failure>> {
        let page = self.load(url);
        Box::pin(async move { Ok((page.await?, vec![])) })
    }
    /// The same, and the page stays open for pictures that only it can show.
    fn open(&self, url: Url, continuation: bool) -> Reading<Result<OpenResults, Failure>> {
        let page = self.illustrated(url, continuation);
        Box::pin(async move { Ok((page.await?, None)) })
    }
    fn load(&self, url: Url) -> Reading<Result<ResultsPage, Failure>>;
    /// A page that was there could not be read as it is. `what` is one of a
    /// few fixed words, never a part of the page.
    fn misread(&self, _what: &'static str) {}
}

pub struct FetchRequest {
    pub url: Url,
    pub expect: Expect,
    pub max_bytes: u32,
    pub timeout: Duration,
}

pub trait Fetcher: Send + Sync {
    fn learn_robots(&self, _url: &Url, _rules: &zephium_map::robots::Robots) {}
    fn fetch(&self, request: FetchRequest) -> Reading<Result<FetchResult, Failure>>;
}

/// One raster image, read anonymously under its own type and size rules.
pub struct RasterRequest {
    pub url: Url,
    pub max_bytes: usize,
    pub timeout: Duration,
}

pub struct Raster {
    pub final_url: Url,
    pub bytes: Vec<u8>,
}

pub trait RasterFetcher: Send + Sync {
    fn raster(&self, request: RasterRequest) -> Reading<Result<Raster, Failure>>;
}

#[cfg(feature = "legacy-map")]
pub use legacy::*;

#[cfg(feature = "legacy-map")]
mod legacy {
    use super::*;
    use crate::memo::Memo;
    use std::{
        sync::Arc,
        time::{SystemTime, UNIX_EPOCH},
    };
    pub trait Clock: Send + Sync {
        /// Monotonic time since an arbitrary origin.
        fn now(&self) -> Duration;
        /// Wall-clock seconds, used only to judge a memo's age.
        fn unix(&self) -> u64;
    }

    pub struct SystemClock {
        origin: tokio::time::Instant,
    }

    impl SystemClock {
        pub fn new() -> Self {
            Self {
                origin: tokio::time::Instant::now(),
            }
        }
    }

    impl Default for SystemClock {
        fn default() -> Self {
            Self::new()
        }
    }

    impl Clock for SystemClock {
        fn now(&self) -> Duration {
            self.origin.elapsed()
        }

        fn unix(&self) -> u64 {
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |since| since.as_secs())
        }
    }

    #[derive(Clone)]
    pub struct Io {
        pub results: Arc<dyn ResultsSource>,
        pub fetch: Arc<dyn Fetcher>,
        pub memo: Arc<dyn Memo>,
        pub clock: Arc<dyn Clock>,
    }
}
