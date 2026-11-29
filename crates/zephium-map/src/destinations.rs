use crate::{results::Link, FirstLayer, PageKey, SiteKey};
use std::collections::BTreeSet;
use url::Url;

pub const MAX_DESTINATIONS: usize = 20;
pub const TOP_UP_BELOW: usize = 12;
pub const MAX_SUBLINKS: usize = 4;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct DestinationId(String);

impl DestinationId {
    pub fn from_key(key: &PageKey) -> Self {
        let hash = key
            .page_match()
            .as_str()
            .bytes()
            .fold(0xcbf29ce484222325u64, |hash, byte| {
                (hash ^ u64::from(byte)).wrapping_mul(0x100000001b3)
            });
        Self(format!("{hash:016x}"))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Page,
    Article,
    Video,
    Discussion,
    Product,
    Recipe,
    Event,
    Place,
    Software,
    Official,
}

#[derive(Clone)]
pub struct Destination {
    pub id: DestinationId,
    pub rank: u8,
    pub kind: Kind,
    pub key: PageKey,
    pub url: Url,
    pub title: String,
    pub host: String,
    pub site: String,
    pub snippet: Option<String>,
    pub sublinks: Vec<Link>,
    pub official: bool,
}

pub(crate) fn target_key(url: &Url) -> Option<PageKey> {
    let host = crate::site::display_hostname(url)?;
    if url.scheme() != "https"
        || url.port().is_some()
        || matches!(host.rsplit('.').next(), Some("onion" | "arpa" | "alt"))
        || !psl::domain(host.as_bytes())?.suffix().is_known()
    {
        return None;
    }
    PageKey::from_url(url).ok()
}

fn sublink(destination: &mut Destination, url: &Url, title: &str) {
    if destination.sublinks.len() == MAX_SUBLINKS {
        return;
    }
    let Some(key) = target_key(url) else { return };
    if key.page_match() == destination.key.page_match()
        || destination
            .sublinks
            .iter()
            .any(|link| crate::key::same_page(&link.url, url))
    {
        return;
    }
    if let Some(title) = crate::shown(title, 300) {
        destination.sublinks.push(Link {
            title,
            url: url.clone(),
        });
    }
}

pub fn destinations(layer: &FirstLayer, page2: Option<&FirstLayer>) -> Vec<Destination> {
    let mut list = Vec::new();
    append(&mut list, layer);
    if let Some(next) = page2 {
        append(&mut list, next);
    }
    list
}

pub(crate) fn append(list: &mut Vec<Destination>, layer: &FirstLayer) {
    let mut seen: BTreeSet<_> = list.iter().map(|item| item.id.clone()).collect();
    let mut organic = layer
        .organic
        .iter()
        .take(crate::results::MAX_RESULTS)
        .peekable();
    let mut videos = layer
        .video
        .iter()
        .take(crate::results::MAX_VIDEO)
        .enumerate()
        .peekable();
    let mut count = 0;
    while organic.peek().is_some() || videos.peek().is_some() {
        let pack = videos.peek().is_some_and(|(index, _)| {
            organic.peek().is_none() || layer.video_after.get(*index).copied().unwrap_or(3) <= count
        });
        let (url, title, kind, snippet, links) = if pack {
            let (_, video) = videos.next().expect("video pack");
            (&video.url, &video.title, Kind::Video, None, &[][..])
        } else {
            let hit = organic.next().expect("organic result");
            count += 1;
            let kind = if hit.official.is_some() {
                Kind::Official
            } else if SiteKey::from_url(&hit.url).is_some_and(|site| {
                matches!(
                    site.as_str(),
                    "youtube.com"
                        | "youtu.be"
                        | "vimeo.com"
                        | "youtube-nocookie.com"
                        | "dailymotion.com"
                )
            }) {
                Kind::Video
            } else if hit.discussion {
                Kind::Discussion
            } else {
                Kind::Page
            };
            (
                &hit.url,
                &hit.title,
                kind,
                hit.snippet.as_deref(),
                hit.sitelinks.as_slice(),
            )
        };
        let Some(key) = target_key(url) else { continue };
        let id = DestinationId::from_key(&key);
        if !seen.insert(id.clone()) {
            continue;
        }
        let Some(site) = SiteKey::from_url(url) else {
            continue;
        };
        let mut same_site = list.iter_mut().filter(|item| item.site == site.as_str());
        if let Some(first) = same_site.next() {
            if same_site.next().is_some() {
                sublink(first, url, title);
                continue;
            }
        }
        if list.len() == MAX_DESTINATIONS {
            continue;
        }
        let host = crate::site::display_hostname(url)
            .unwrap_or(site.as_str())
            .to_owned();
        let mut item = Destination {
            id,
            rank: list.len() as u8,
            kind,
            key,
            url: url.clone(),
            title: crate::shown(title, 300).unwrap_or_else(|| host.clone()),
            host,
            site: site.as_str().to_owned(),
            snippet: snippet.and_then(|s| crate::shown(s, 300)),
            official: kind == Kind::Official,
            sublinks: Vec::new(),
        };
        for link in links {
            sublink(&mut item, &link.url, &link.title);
        }
        list.push(item);
    }
}
