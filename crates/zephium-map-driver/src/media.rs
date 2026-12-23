//! Home's marks for a search: the icon of each place and result and the
//! picture each read place names for itself. Every read is anonymous, goes
//! through the map's own reader, keeps to the robots rules the map follows
//! and is bounded per search; what fails is simply absent.

use std::{
    collections::BTreeMap,
    sync::{Mutex, PoisonError},
    time::Duration,
};

use url::{Position, Url};
use zephium_core::home::{HomeNode, HOME_PLACE_SLOTS, MAX_HOME_DESTINATIONS};
use zephium_map::{
    robots::{Robots, MAX_ROBOTS_BYTES},
    session::{Expect, Failure},
};

use crate::io::{FetchRequest, Fetcher, Raster, RasterFetcher, RasterRequest};

/// Hosts a search asks an icon of: one per node it can wear, its places
/// and its listed results. A node bound anew to another host past it is
/// refused.
pub const MAX_ICON_HOSTS_PER_SEARCH: usize =
    HOME_PLACE_SLOTS as usize + MAX_HOME_DESTINATIONS as usize;
pub const MAX_MEDIA_READS: usize = 6;
static MEDIA_READS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(MAX_MEDIA_READS);
/// Picture reads shared by the places and destinations in one search.
pub const MAX_PICTURES_PER_SEARCH: usize = 24;
/// Addresses tried for one host's icon: the link its page names, then
/// `/favicon.ico`.
pub const MAX_ICON_CANDIDATES: usize = 2;
pub const MAX_ICON_BYTES: usize = 256 * 1024;
pub const MAX_PICTURE_BYTES: usize =
    zephium_core::resources::MAX_MEDIA_FETCHED_IMAGE_BYTES as usize;
pub const ICON_READ_TIMEOUT: Duration = Duration::from_secs(5);
pub const PICTURE_READ_TIMEOUT: Duration = Duration::from_secs(8);
pub const ROBOTS_READ_TIMEOUT: Duration = Duration::from_secs(5);
/// Origins whose robots rules one search holds: each icon may come from its
/// page's host and a linked host, each picture from one more.
pub const MAX_ROBOTS_ORIGINS: usize =
    MAX_ICON_HOSTS_PER_SEARCH * MAX_ICON_CANDIDATES + MAX_PICTURES_PER_SEARCH;

/// What a read place offers for its marks, with the robots rules the map
/// already read for its site.
#[derive(Clone, Default)]
pub struct PlaceMedia {
    pub entry: Option<Url>,
    pub icon: Option<Url>,
    pub picture: Option<Url>,
    pub robots: BTreeMap<String, Robots>,
}

/// One host's icon to read, best address first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IconAsk {
    pub node: HomeNode,
    pub origin: String,
    pub candidates: Vec<Url>,
}

/// Why a mark is absent. Classes only, never an address.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaRefusal {
    NotPublic,
    Robots,
    Bound,
    Read(Failure),
}

/// An address an anonymous read may ask for: public HTTPS on its default
/// port, a named host with a known suffix, no credentials.
pub fn admitted(url: &Url) -> bool {
    url.as_str().len() <= zephium_map::key::MAX_URL_BYTES
        && zephium_public_fetch::guard::public_target(url)
}

/// The origin an icon is filed under, for an address that may be read.
pub fn icon_origin(url: &Url) -> Option<String> {
    admitted(url).then(|| url.origin().ascii_serialization())
}

/// The addresses to try for the icon of `page`'s host: the icon its page
/// linked first, then the host's `/favicon.ico`, each admitted.
pub fn icon_candidates(page: &Url, linked: Option<&Url>) -> Vec<Url> {
    let fallback = icon_origin(page).and_then(|origin| {
        Url::parse(&origin)
            .ok()
            .and_then(|base| base.join("/favicon.ico").ok())
    });
    let mut candidates: Vec<Url> = Vec::new();
    for url in linked.cloned().into_iter().chain(fallback) {
        if admitted(&url) && !candidates.contains(&url) {
            candidates.push(url);
        }
    }
    candidates.truncate(MAX_ICON_CANDIDATES);
    candidates
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Planned {
    pub bind: bool,
    pub fetch: bool,
}

/// Bounds host, candidate and picture reads across a search.
#[derive(Default)]
pub struct MediaPlan {
    hosts: BTreeMap<String, Vec<Url>>,
    nodes: BTreeMap<HomeNode, String>,
    pictures: BTreeMap<HomeNode, Url>,
    picture_reads: usize,
}

impl MediaPlan {
    /// Binds the node to its host and leaves only previously untried candidates.
    pub fn icon(&mut self, ask: &mut IconAsk) -> Result<Planned, MediaRefusal> {
        if ask.candidates.is_empty() {
            return Err(MediaRefusal::NotPublic);
        }
        let bind = self.bind_icon(ask)?;
        let tried = self.hosts.entry(ask.origin.clone()).or_default();
        ask.candidates.retain(|url| {
            if tried.len() == MAX_ICON_CANDIDATES || tried.contains(url) {
                return false;
            }
            tried.push(url.clone());
            true
        });
        Ok(Planned {
            bind,
            fetch: !ask.candidates.is_empty(),
        })
    }

    pub fn bind_icon(&mut self, ask: &IconAsk) -> Result<bool, MediaRefusal> {
        if !self.hosts.contains_key(&ask.origin) && self.hosts.len() >= MAX_ICON_HOSTS_PER_SEARCH {
            return Err(MediaRefusal::Bound);
        }
        self.hosts.entry(ask.origin.clone()).or_default();
        let bind = self.nodes.get(&ask.node) != Some(&ask.origin);
        if bind {
            self.nodes.insert(ask.node, ask.origin.clone());
        }
        Ok(bind)
    }

    /// The picture a place names, once per place and address.
    pub fn picture(&mut self, slot: u8, url: &Url) -> Result<bool, MediaRefusal> {
        self.node_picture(HomeNode::Place(slot), url)
    }

    pub fn node_picture(&mut self, node: HomeNode, url: &Url) -> Result<bool, MediaRefusal> {
        if !admitted(url) {
            return Err(MediaRefusal::NotPublic);
        }
        if self.pictures.get(&node) == Some(url) {
            return Ok(false);
        }
        if self.picture_reads >= MAX_PICTURES_PER_SEARCH {
            return Err(MediaRefusal::Bound);
        }
        self.picture_reads += 1;
        self.pictures.insert(node, url.clone());
        Ok(true)
    }

    pub fn release_inline_icons(&mut self) {
        for tried in self.hosts.values_mut() {
            tried.retain(|url| url.scheme() != "data");
        }
    }

    pub fn hosts(&self) -> usize {
        self.hosts.len()
    }
}

/// The robots rules of each origin a search's marks are read from, each
/// read once and kept for the search.
#[derive(Default)]
pub struct RobotsBook {
    known: Mutex<BTreeMap<String, Robots>>,
}

impl RobotsBook {
    /// Rules the map already read; they are kept as read.
    pub fn learn(&self, robots: &BTreeMap<String, Robots>) {
        let mut known = self.known.lock().unwrap_or_else(PoisonError::into_inner);
        for (origin, rules) in robots {
            if known.len() >= MAX_ROBOTS_ORIGINS {
                break;
            }
            known.entry(origin.clone()).or_insert_with(|| rules.clone());
        }
    }

    pub(crate) fn learn_origin(&self, url: &Url, rules: &Robots) {
        let origin = url.origin().ascii_serialization();
        let mut known = self.known.lock().unwrap_or_else(PoisonError::into_inner);
        if known.len() < MAX_ROBOTS_ORIGINS {
            known.entry(origin).or_insert_with(|| rules.clone());
        }
    }

    pub(crate) fn permits_redirect(&self, url: &Url) -> bool {
        self.known
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&url.origin().ascii_serialization())
            .is_some_and(|r| r.allows(&url[Position::BeforePath..Position::AfterQuery]))
    }

    fn held(&self, origin: &str) -> Option<Robots> {
        self.known
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(origin)
            .cloned()
    }

    /// Whether `url` may be read, reading its origin's rules first when they
    /// are not held. A missing file allows; one that cannot be read refuses.
    pub async fn allows(&self, fetch: &dyn Fetcher, url: &Url) -> bool {
        if !admitted(url) {
            return false;
        }
        let origin = url.origin().ascii_serialization();
        let rules = match self.held(&origin) {
            Some(rules) => rules,
            None => {
                if self
                    .known
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .len()
                    >= MAX_ROBOTS_ORIGINS
                {
                    return false;
                }
                let rules = read_robots(fetch, url)
                    .await
                    .unwrap_or_else(|_| Robots::unavailable(false));
                let mut known = self.known.lock().unwrap_or_else(PoisonError::into_inner);
                if known.len() >= MAX_ROBOTS_ORIGINS {
                    return false;
                }
                known.entry(origin).or_insert(rules).clone()
            }
        };
        fetch.learn_robots(url, &rules);
        rules.allows(&url[Position::BeforePath..Position::AfterQuery])
    }
}

pub async fn read_robots(fetch: &dyn Fetcher, url: &Url) -> Result<Robots, Failure> {
    let Ok(address) = url.join("/robots.txt") else {
        return Err(Failure::External);
    };
    let read = fetch
        .fetch(FetchRequest {
            url: address,
            expect: Expect::Text,
            max_bytes: u32::try_from(MAX_ROBOTS_BYTES).unwrap_or(u32::MAX),
            timeout: ROBOTS_READ_TIMEOUT,
        })
        .await;
    match read {
        Ok(read) => Ok(Robots::from_sample(&read.bytes, read.truncated)),
        Err(Failure::Missing | Failure::Client) => Ok(Robots::unavailable(true)),
        Err(failure) => Err(failure),
    }
}

/// One raster under its bounds, read only where robots allow it and kept
/// only when where it landed is allowed too.
pub async fn read_raster(
    fetch: &dyn Fetcher,
    rasters: &dyn RasterFetcher,
    robots: &RobotsBook,
    url: &Url,
    max_bytes: usize,
    timeout: Duration,
) -> Result<Vec<u8>, MediaRefusal> {
    if !admitted(url) {
        return Err(MediaRefusal::NotPublic);
    }
    let _permit = MEDIA_READS
        .acquire()
        .await
        .map_err(|_| MediaRefusal::Bound)?;
    if !robots.allows(fetch, url).await {
        return Err(MediaRefusal::Robots);
    }
    let (final_url, bytes) = raster(rasters, url, max_bytes, timeout).await?;
    if final_url != *url && !robots.allows(fetch, &final_url).await {
        return Err(MediaRefusal::Robots);
    }
    Ok(bytes)
}

/// One raster of a page that a person opened, under the same bounds. Rules for
/// robots are not asked: any browser that shows the page loads it.
pub async fn read_visited(
    rasters: &dyn RasterFetcher,
    url: &Url,
    max_bytes: usize,
    timeout: Duration,
) -> Result<Vec<u8>, MediaRefusal> {
    if !admitted(url) {
        return Err(MediaRefusal::NotPublic);
    }
    let _permit = MEDIA_READS
        .acquire()
        .await
        .map_err(|_| MediaRefusal::Bound)?;
    let (_, bytes) = raster(rasters, url, max_bytes, timeout).await?;
    Ok(bytes)
}

async fn raster(
    rasters: &dyn RasterFetcher,
    url: &Url,
    max_bytes: usize,
    timeout: Duration,
) -> Result<(Url, Vec<u8>), MediaRefusal> {
    let read = tokio::time::timeout(
        timeout,
        rasters.raster(RasterRequest {
            url: url.clone(),
            max_bytes,
            timeout,
        }),
    )
    .await
    .unwrap_or(Err(Failure::Timeout));
    let Raster { final_url, bytes } = read.map_err(MediaRefusal::Read)?;
    if bytes.len() > max_bytes {
        return Err(MediaRefusal::Read(Failure::Limit));
    }
    if !admitted(&final_url) {
        return Err(MediaRefusal::NotPublic);
    }
    Ok((final_url, bytes))
}

pub async fn read_article(
    fetch: &dyn Fetcher,
    robots: &RobotsBook,
    url: &Url,
) -> Result<zephium_map::reading::Reading, Failure> {
    read_destination(fetch, robots, url, zephium_map::DocLimits::ARTICLE, |doc| {
        zephium_map::reading::reading(doc).ok_or(Failure::Unreadable)
    })
    .await
}

pub async fn read_destination<T: Send + 'static>(
    fetch: &dyn Fetcher,
    robots: &RobotsBook,
    url: &Url,
    limits: zephium_map::DocLimits,
    extract: impl FnOnce(&zephium_map::Doc) -> Result<T, Failure> + Send + 'static,
) -> Result<T, Failure> {
    if !admitted(url) {
        return Err(Failure::External);
    }
    if !robots.allows(fetch, url).await {
        return Err(Failure::Robots);
    }
    let reply = tokio::time::timeout(
        zephium_map::session::FETCH_TIMEOUT,
        fetch.fetch(FetchRequest {
            url: url.clone(),
            expect: Expect::Html,
            max_bytes: limits.input_bytes,
            timeout: zephium_map::session::FETCH_TIMEOUT,
        }),
    )
    .await
    .map_err(|_| Failure::Timeout)??;
    if !reply.media(Expect::Html) {
        return Err(Failure::ContentType);
    }
    if !admitted(&reply.final_url) || !robots.allows(fetch, &reply.final_url).await {
        return Err(Failure::Robots);
    }
    tokio::task::spawn_blocking(move || {
        let mut doc = zephium_map::Doc::from_html(
            &reply.final_url,
            &reply.bytes,
            reply.charset.as_deref(),
            limits,
        )
        .map_err(|_| Failure::Unreadable)?;
        if reply.truncated {
            doc.record_body_truncation(zephium_map::doc::Truncation::InputBytes);
        }
        drop(reply);
        if let Some(wall) = zephium_map::site::access_wall(&doc) {
            return Err(wall.into());
        }
        extract(&doc)
    })
    .await
    .map_err(|_| Failure::Unavailable)?
}

pub async fn read_article_image(
    fetch: &dyn Fetcher,
    rasters: &dyn RasterFetcher,
    robots: &RobotsBook,
    reading: &zephium_map::reading::Reading,
    index: u16,
) -> Result<Vec<u8>, MediaRefusal> {
    static IMAGES: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(4);
    let url = reading.image(index).ok_or(MediaRefusal::Bound)?;
    let _permit = IMAGES.acquire().await.map_err(|_| MediaRefusal::Bound)?;
    read_raster(
        fetch,
        rasters,
        robots,
        url,
        MAX_PICTURE_BYTES,
        PICTURE_READ_TIMEOUT,
    )
    .await
}

#[cfg(test)]
mod tests;
