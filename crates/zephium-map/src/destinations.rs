use crate::{results::Link, FirstLayer, PageKey, SiteKey};
use std::collections::BTreeSet;
use url::Url;

/// The most destinations a map holds: a spread page's links at most.
pub const MAX_DESTINATIONS: usize = crate::spread::MAX_SPREAD;
/// The most a search keeps from its results pages.
pub const SEARCH_DESTINATIONS: usize = 20;
/// Every destination is read at once: each card shows what is inside its page.
pub const EAGER_GLANCES: usize = MAX_DESTINATIONS;
/// A first results page shorter than this reads the second one too.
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
    pub brand: crate::results::ResultBrand,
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
    ranked_sublinks: usize,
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

const VIDEO_SITES: &[&str] = &[
    "youtube.com",
    "youtu.be",
    "vimeo.com",
    "youtube-nocookie.com",
    "dailymotion.com",
];

/// Section names that name nothing a person would go to.
const GENERIC: &[&str] = &[
    "home",
    "homepage",
    "home page",
    "index",
    "main page",
    "start",
    "watch",
];
/// Sites where every page is someone's own: their pages never fold into one another.
const PLATFORMS: &[&str] = &[
    "youtube.com",
    "youtu.be",
    "vimeo.com",
    "reddit.com",
    "github.com",
    "gitlab.com",
    "medium.com",
    "x.com",
    "stackoverflow.com",
    "quora.com",
];

/// A title without the ellipsis an engine cut it with.
fn whole(title: &str) -> String {
    let cut = title.trim_end_matches(['…', '.', ' ']);
    if cut.len() + 2 < title.len() || title.ends_with('…') {
        cut.trim_end_matches([' ', '-', '|', '–', '—', ':'])
            .to_owned()
    } else {
        title.to_owned()
    }
}

/// The brand a site goes by: its registrable name without its suffix.
fn brand_of(site: &str) -> &str {
    site.split('.').next().unwrap_or(site)
}

/// What a section of a site is called: its title without the site's name, or
/// the page's own path when that title is a sentence.
pub(crate) fn section_label(title: &str, url: &Url, site: &str) -> String {
    let brand = brand_of(site).to_ascii_lowercase();
    let named = |part: &str| {
        let letters: String = part
            .chars()
            .filter(|c| c.is_alphanumeric())
            .flat_map(char::to_lowercase)
            .collect();
        letters == brand || letters == site.replace('.', "")
    };
    let part = title
        .split(['|', '·', '—', '–'])
        .flat_map(|part| part.split(" - "))
        .map(str::trim)
        .find(|part| !part.is_empty() && !named(part))
        .unwrap_or(title.trim());
    if part.split_whitespace().count() <= 3 {
        return part.to_owned();
    }
    url.path_segments()
        .into_iter()
        .flatten()
        .rev()
        .find(|segment| !segment.is_empty())
        .filter(|segment| {
            let words = segment.split(['-', '_']).filter(|w| !w.is_empty()).count();
            segment.len() <= 24
                && (1..=3).contains(&words)
                && segment
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b == b'-' || b == b'_')
                && !segment.contains("index")
                && !locale(segment)
        })
        .map(|segment| {
            let words = segment.replace(['-', '_'], " ");
            if words.len() <= 3 {
                return words.to_ascii_uppercase();
            }
            let mut chars = words.trim().chars();
            chars
                .next()
                .map(|first| first.to_uppercase().chain(chars).collect())
                .unwrap_or_default()
        })
        .unwrap_or_else(|| part.to_owned())
}

/// A path segment that names a language or a country, not a section.
fn locale(segment: &str) -> bool {
    let (language, country) = segment.split_once('-').unwrap_or((segment, "ab"));
    language.len() == 2 && country.len() == 2
}

fn sublink(destination: &mut Destination, url: &Url, title: &str, ranked: bool) {
    let at = if ranked {
        destination.ranked_sublinks
    } else {
        destination.sublinks.len()
    };
    if at == MAX_SUBLINKS || crate::key::same_page(&destination.url, url) {
        return;
    }
    let Some(title) = crate::shown(title, 300)
        .map(|title| section_label(&title, url, &destination.site))
        .filter(|label| {
            !GENERIC
                .iter()
                .any(|generic| label.eq_ignore_ascii_case(generic))
        })
    else {
        return;
    };
    if let Some(i) = destination
        .sublinks
        .iter()
        .position(|link| crate::key::same_page(&link.url, url))
    {
        if !ranked || i < at {
            return;
        }
        destination.sublinks.remove(i);
    } else if destination.sublinks.len() == MAX_SUBLINKS {
        destination.sublinks.pop();
    }
    destination.sublinks.insert(
        at,
        Link {
            title,
            url: url.clone(),
        },
    );
    destination.ranked_sublinks += usize::from(ranked);
}

/// A spread page's links, each its own destination however many share a site.
pub fn spread(layer: &FirstLayer) -> Vec<Destination> {
    layer
        .organic
        .iter()
        .take(MAX_DESTINATIONS)
        .filter_map(|hit| {
            let site = SiteKey::from_url(&hit.url)?;
            let host = crate::site::display_hostname(&hit.url)
                .unwrap_or(site.as_str())
                .to_owned();
            Some(Destination {
                brand: Default::default(),
                id: DestinationId::from_key(&hit.key),
                rank: 0,
                kind: if VIDEO_SITES.contains(&site.as_str()) {
                    Kind::Video
                } else {
                    Kind::Page
                },
                key: hit.key.clone(),
                url: hit.url.clone(),
                title: hit.title.clone(),
                host,
                site: site.as_str().to_owned(),
                snippet: hit.snippet.clone(),
                official: false,
                sublinks: Vec::new(),
                ranked_sublinks: 0,
            })
        })
        .enumerate()
        .map(|(rank, mut item)| {
            item.rank = rank as u8;
            item
        })
        .collect()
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
        let (url, title, kind, snippet, links, brand) = if pack {
            let (_, video) = videos.next().expect("video pack");
            (
                &video.url,
                &video.title,
                Kind::Video,
                None,
                &[][..],
                Default::default(),
            )
        } else {
            let hit = organic.next().expect("organic result");
            count += 1;
            let kind = if hit.official.is_some() {
                Kind::Official
            } else if SiteKey::from_url(&hit.url)
                .is_some_and(|site| VIDEO_SITES.contains(&site.as_str()))
            {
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
                hit.brand.clone(),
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
        let own =
            matches!(kind, Kind::Video | Kind::Discussion) || PLATFORMS.contains(&site.as_str());
        if let Some(first) = list
            .iter_mut()
            .find(|item| !own && item.site == site.as_str())
        {
            sublink(first, url, title, true);
            continue;
        }
        // The same page of one brand in another country says nothing new.
        if list.iter().any(|item| {
            brand_of(&item.site) == brand_of(site.as_str())
                && item.title.eq_ignore_ascii_case(title.trim())
        }) {
            continue;
        }
        if list.len() == SEARCH_DESTINATIONS {
            continue;
        }
        let host = crate::site::display_hostname(url)
            .unwrap_or(site.as_str())
            .to_owned();
        let mut item = Destination {
            brand,
            id,
            rank: list.len() as u8,
            kind,
            key,
            url: url.clone(),
            title: crate::shown(title, 300)
                .map(|title| whole(&title))
                .unwrap_or_else(|| host.clone()),
            host,
            site: site.as_str().to_owned(),
            snippet: snippet.and_then(|s| crate::shown(s, 300)),
            official: kind == Kind::Official,
            sublinks: Vec::new(),
            ranked_sublinks: 0,
        };
        for link in links {
            if target_key(&link.url).is_some()
                && SiteKey::from_url(&link.url).as_ref() == Some(&site)
            {
                sublink(&mut item, &link.url, &link.title, false);
            }
        }
        list.push(item);
    }
}
