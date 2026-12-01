//! Home's marks for a search: the icon of each place and result and the
//! picture each read place names for itself. Every read is anonymous, goes
//! through the map's own reader, keeps to the robots rules the map follows
//! and is bounded per search; what fails is simply absent.

use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{Mutex, PoisonError},
    time::Duration,
};

use url::{Position, Url};
use zephium_core::home::{HomeNode, HOME_PLACE_SLOTS, MAX_HOME_ALSO};
use zephium_map::{
    robots::{Robots, MAX_ROBOTS_BYTES},
    session::{Expect, Failure},
};

use crate::io::{FetchRequest, Fetcher, Raster, RasterFetcher, RasterRequest};

/// Hosts a search asks an icon of: one per node it can wear, its places
/// and its listed results. A node bound anew to another host past it is
/// refused.
pub const MAX_ICON_HOSTS_PER_SEARCH: usize = HOME_PLACE_SLOTS as usize + MAX_HOME_ALSO as usize;
const _: () = assert!(crate::wire::MAX_ALSO == MAX_HOME_ALSO as usize);
/// Pictures a search reads from the pages it read: one per place.
pub const MAX_PICTURES_PER_SEARCH: usize = 2;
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

/// What a search has already asked for, so each host and place is asked
/// once and never past the bounds.
#[derive(Default)]
pub struct MediaPlan {
    hosts: BTreeSet<String>,
    nodes: BTreeMap<HomeNode, String>,
    pictures: BTreeMap<u8, Url>,
}

impl MediaPlan {
    /// Whether `ask`'s node is bound to its host anew and whether that host
    /// is read: each host once, at most [`MAX_ICON_HOSTS_PER_SEARCH`].
    pub fn icon(&mut self, ask: &IconAsk) -> Result<Planned, MediaRefusal> {
        if ask.candidates.is_empty() {
            return Err(MediaRefusal::NotPublic);
        }
        if self.nodes.get(&ask.node) == Some(&ask.origin) {
            return Ok(Planned::default());
        }
        let fetch = !self.hosts.contains(&ask.origin);
        if fetch && self.hosts.len() >= MAX_ICON_HOSTS_PER_SEARCH {
            return Err(MediaRefusal::Bound);
        }
        self.hosts.insert(ask.origin.clone());
        self.nodes.insert(ask.node, ask.origin.clone());
        Ok(Planned { bind: true, fetch })
    }

    /// The picture a place names, once per place and address.
    pub fn picture(&mut self, slot: u8, url: &Url) -> Result<bool, MediaRefusal> {
        if !admitted(url) {
            return Err(MediaRefusal::NotPublic);
        }
        if self.pictures.get(&slot) == Some(url) {
            return Ok(false);
        }
        if !self.pictures.contains_key(&slot) && self.pictures.len() >= MAX_PICTURES_PER_SEARCH {
            return Err(MediaRefusal::Bound);
        }
        self.pictures.insert(slot, url.clone());
        Ok(true)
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
                let rules = read_robots(fetch, url).await;
                let mut known = self.known.lock().unwrap_or_else(PoisonError::into_inner);
                if known.len() >= MAX_ROBOTS_ORIGINS {
                    return false;
                }
                known.entry(origin).or_insert(rules).clone()
            }
        };
        rules.allows(&url[Position::BeforePath..Position::AfterQuery])
    }
}

async fn read_robots(fetch: &dyn Fetcher, url: &Url) -> Robots {
    let Ok(address) = url.join("/robots.txt") else {
        return Robots::unavailable(false);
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
        Ok(read) => Robots::from_sample(&read.bytes, read.truncated),
        Err(failure) => Robots::unavailable(matches!(failure, Failure::Missing | Failure::Client)),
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
    if !robots.allows(fetch, url).await {
        return Err(MediaRefusal::Robots);
    }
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
    if final_url != *url && !robots.allows(fetch, &final_url).await {
        return Err(MediaRefusal::Robots);
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests;
