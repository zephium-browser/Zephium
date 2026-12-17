use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use url::Url;
use zephium_map::{
    compare,
    query::{self, SectionRole},
    results::{self, FirstLayer, Profile},
    robots::Robots,
    session::{self, ReadState},
    site, PageKey, PlaceKey, SiteKey,
};

pub const MAX_TEXT_BYTES: usize = 300;
pub use site::MAX_PATH_CHARS;
pub const MAX_SECTIONS: usize = site::MAX_SECTIONS;
pub const MAX_CHILDREN: usize = 12;
pub const MAX_SOCIAL: usize = 10;
pub const MAX_ALSO: usize = 8;
pub use site::MAX_HOST_BYTES;
pub const MAX_ROWS: usize = 2 * MAX_SECTIONS;
pub const ID_BYTES: usize = 16;

pub type Role = MapRole;
pub type Network = MapNetwork;
pub type Tier = MapTier;
pub type Confidence = MapConfidence;
pub type StartRefusal = MapStartRefusal;
pub type OpenRefusal = MapOpenRefusal;
pub type Failure = MapFailure;
pub type Read = MapRead;
pub type Official = MapOfficial;
pub type AlsoKind = MapAlsoKind;
pub type Also = MapAlso;
pub type Entry = MapEntry;
pub type Notes = MapNotes;
pub type Place = MapPlace;
pub type Row = MapRow;
pub type Outcome = MapOutcome;
pub type OpenResult = MapOpenResult;
pub type Change = MapChange;
pub type Target = MapTarget;

macro_rules! mirror {
    ($name:ident from $engine:path { $($variant:ident),+ $(,)? }) => {
        #[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
        #[cfg_attr(feature = "ipc-types", derive(specta::Type))]
        #[serde(rename_all = "snake_case")]
        pub enum $name {
            $($variant),+
        }
        impl From<$name> for $engine {
            fn from(value: $name) -> Self {
                match value { $( $name::$variant => Self::$variant ),+ }
            }
        }
        impl From<$engine> for $name {
            fn from(value: $engine) -> Self {
                match value {
                    $(<$engine>::$variant => Self::$variant),+
                }
            }
        }
    };
}

pub(crate) mod destination;
pub(crate) use destination::destination;
pub use destination::{
    MapDateFact, MapDestination, MapFact, MapGlance, MapKind, MapSub, MapTextSource,
};

mirror!(MapRole from SectionRole {
    News, Product, Features, Solutions, Enterprise, Customers, Community, Security, Legal,
    Contact, SignUp, Learn, Examples, Playground, Integrations, Home, Pricing, Documentation,
    Api, Reference, Changelog, Releases, Status, Download, Install, Login, Blog, About, Careers,
    Support,
});
mirror!(MapNetwork from results::Network {
    Twitter, GitHub, YouTube, LinkedIn, Discord, Reddit, Mastodon, Bluesky, Instagram, Facebook,
});
mirror!(MapTier from site::Tier { Primary, Secondary, Action });
mirror!(MapConfidence from query::Confidence { Low, High });

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum MapStartRefusal {
    NotAMap,
    UnsupportedEngine,
    Invalid,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum MapOpenRefusal {
    NoPlace,
    UnknownEntry,
    NotOpenable,
    TooManyWaiting,
    Cancelled,
}

impl From<session::OpenRefusal> for OpenRefusal {
    fn from(refusal: session::OpenRefusal) -> Self {
        match refusal {
            session::OpenRefusal::UnknownEntry => Self::UnknownEntry,
            session::OpenRefusal::NotOpenable => Self::NotOpenable,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum MapFailure {
    Offline,
    Cancelled,
    Blocked,
    Challenge,
    Consent,
    LoginRequired,
    RateLimited,
    Denied,
    NoResults,
    Unreadable,
    Unavailable,
    Timeout,
    Limit,
    Missing,
}

impl From<session::Failure> for Failure {
    fn from(failure: session::Failure) -> Self {
        use session::Failure as F;
        match failure {
            F::Offline => Self::Offline,
            F::Backoff => Self::RateLimited,
            F::Cancelled => Self::Cancelled,
            F::Missing | F::Client => Self::Missing,
            F::Server | F::Unavailable => Self::Unavailable,
            F::Unreadable | F::ContentType => Self::Unreadable,
            F::Timeout => Self::Timeout,
            F::External | F::Robots => Self::Blocked,
            F::Challenge => Self::Challenge,
            F::Consent => Self::Consent,
            F::Denied => Self::Denied,
            F::LoginRequired => Self::LoginRequired,
            F::NoResults => Self::NoResults,
            F::Limit => Self::Limit,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum MapRead {
    Queued,
    Read,
    Refused,
    Skipped,
}

impl From<ReadState> for Read {
    fn from(state: ReadState) -> Self {
        match state {
            ReadState::Queued => Self::Queued,
            ReadState::Read => Self::Read,
            ReadState::Refused { .. } => Self::Refused,
            ReadState::Skipped { .. } => Self::Skipped,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
pub struct MapOfficial {
    pub title: String,
    pub site: String,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum MapAlsoKind {
    Page,
    Discussion,
    Video,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
pub struct MapAlso {
    pub title: String,
    pub host: String,
    pub kind: AlsoKind,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
pub struct MapEntry {
    pub id: String,
    pub tier: Tier,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<Role>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    pub off_site: bool,
    #[serde(default)]
    pub menu_only: bool,
    pub open: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host: Option<String>,
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub read: Option<Read>,
    pub children: Vec<Entry>,
    pub more: bool,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
pub struct MapNotes {
    #[serde(default)]
    pub thin: bool,
    pub shell: bool,
    pub wall: bool,
    pub robots_disallowed: bool,
    pub truncated: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
pub struct MapPlace {
    pub title: String,
    pub site: String,
    pub host: String,
    pub sections: Vec<Entry>,
    pub focus: Option<String>,
    pub social: Vec<Network>,
    pub notes: Notes,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
pub struct MapRow {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<Role>,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub left: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub right: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum MapOutcome {
    Done,
    Cancelled,
    Failed { failure: Failure },
}

impl From<session::EndOutcome> for Outcome {
    fn from(outcome: session::EndOutcome) -> Self {
        match outcome {
            session::EndOutcome::Done => Self::Done,
            session::EndOutcome::Cancelled => Self::Cancelled,
            session::EndOutcome::Failed { failure } => Self::Failed {
                failure: failure.into(),
            },
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum MapOpenResult {
    Read,
    Refused { failure: Failure },
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum MapChange {
    Destinations {
        seq: u32,
        destinations: Vec<MapDestination>,
        more: bool,
    },
    Glance {
        seq: u32,
        id: String,
        glance: MapGlance,
    },
    GlanceFailed {
        seq: u32,
        id: String,
        failure: Failure,
    },
    FirstLayer {
        seq: u32,
        official: Option<Official>,
        social: Vec<Network>,
        organic: u8,
        also: Vec<Also>,
    },
    Place {
        seq: u32,
        slot: u8,
        place: Place,
        stale: bool,
        confidence: Confidence,
        complete: bool,
    },
    PlaceFailed {
        seq: u32,
        slot: u8,
        failure: Failure,
    },
    Compare {
        seq: u32,
        rows: Vec<Row>,
    },
    End {
        seq: u32,
        outcome: Outcome,
        elapsed_ms: u32,
    },
    Opened {
        seq: u32,
        slot: u8,
        id: String,
        result: OpenResult,
    },
}

impl Change {
    pub fn seq(&self) -> u32 {
        match self {
            Self::Destinations { seq, .. }
            | Self::Glance { seq, .. }
            | Self::GlanceFailed { seq, .. }
            | Self::FirstLayer { seq, .. }
            | Self::Place { seq, .. }
            | Self::PlaceFailed { seq, .. }
            | Self::Compare { seq, .. }
            | Self::End { seq, .. }
            | Self::Opened { seq, .. } => *seq,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum MapTarget {
    Destination { id: String },
    Sub { id: String, sub: String },
    Entry { id: String },
    Site,
    Social { network: Network },
    Also { index: u8 },
}

#[derive(Default)]
pub(crate) struct Targets {
    entries: BTreeMap<String, Option<Url>>,
    site: Option<Url>,
    social: BTreeMap<Network, Url>,
}

impl Targets {
    pub(crate) fn resolve(&self, target: &Target) -> Option<Url> {
        let url = match target {
            Target::Entry { id } => self.entries.get(id)?.as_ref(),
            Target::Site => self.site.as_ref(),
            Target::Social { network } => self.social.get(network),
            Target::Also { .. } | Target::Destination { .. } | Target::Sub { .. } => None,
        }?;
        (url.scheme() == "https").then(|| url.clone())
    }

    pub(crate) fn has(&self, id: &str) -> bool {
        self.entries.contains_key(id)
    }
}

/// Page text as the wire shows it: cleaned, one line, at most `MAX_TEXT_BYTES`.
pub fn text(raw: &str) -> String {
    let mut out = String::new();
    let mut space = false;
    for c in zephium_map::clean_text(raw).chars() {
        if c.is_whitespace() || c.is_control() {
            space = !out.is_empty();
            continue;
        }
        if out.len() + c.len_utf8() + usize::from(space) > MAX_TEXT_BYTES {
            break;
        }
        if std::mem::take(&mut space) {
            out.push(' ');
        }
        out.push(c);
    }
    out
}

fn address_shaped(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    lower.contains("://")
        || lower.split(' ').any(|word| {
            ["http:", "https:", "www."]
                .iter()
                .any(|prefix| word.starts_with(prefix))
        })
}

/// `text`, or nothing when that is empty or reads as an address.
pub fn shown(raw: &str) -> Option<String> {
    zephium_map::shown(raw, MAX_TEXT_BYTES)
}

fn valid_id(id: &str) -> bool {
    id.len() == ID_BYTES && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

pub(crate) use site::display_path as path;

fn address(entry: &site::Entry) -> Url {
    let mut url = entry.key.as_url().clone();
    if url.fragment().is_none() {
        if let Some(fragment) = entry.locator.fragment() {
            url.set_fragment(fragment.strip_prefix('#'));
        }
    }
    url
}

fn hostname(url: &Url) -> Option<String> {
    site::display_hostname(url).map(str::to_owned)
}

fn networks(profiles: &[Profile], social: &mut BTreeMap<Network, Url>) -> Vec<Network> {
    let mut out = Vec::new();
    for profile in profiles {
        let network = Network::from(profile.network);
        if out.len() >= MAX_SOCIAL {
            break;
        }
        if !out.contains(&network) {
            out.push(network);
            social.insert(network, profile.url.clone());
        }
    }
    out
}

fn entry(
    source: &site::Entry,
    child: bool,
    place_host: Option<&str>,
    open: bool,
    seen: &mut BTreeSet<String>,
    targets: &mut BTreeMap<String, Option<Url>>,
) -> Option<Entry> {
    let id = source.id.as_str();
    if !valid_id(id) || seen.contains(id) {
        return None;
    }
    let path = if source.menu_only {
        String::new()
    } else {
        path(source.key.as_url())
    };
    let label = text(&source.label);
    let label = if label.is_empty() {
        return None;
    } else if !address_shaped(&label) {
        label
    } else if !path.is_empty() && path != "/" {
        path.clone()
    } else {
        return None;
    };
    seen.insert(id.to_owned());
    targets.insert(id.to_owned(), (!source.menu_only).then(|| address(source)));
    let mut children = Vec::new();
    let mut more = source.more > 0;
    if child {
        more |= !source.children.is_empty();
    } else {
        let mut rest = source.children.iter();
        for next in rest.by_ref() {
            if let Some(projected) = entry(next, true, place_host, false, seen, targets) {
                children.push(projected);
                if children.len() == MAX_CHILDREN {
                    break;
                }
            }
        }
        more |= rest.next().is_some();
    }
    Some(Entry {
        id: id.to_owned(),
        tier: source.tier.into(),
        label,
        role: source.role.map(Role::from),
        group: source.group.as_deref().and_then(shown),
        off_site: source.off_site,
        menu_only: source.menu_only,
        open,
        host: hostname(source.key.as_url()).filter(|host| Some(host.as_str()) != place_host),
        path,
        read: source.read.map(Read::from),
        children,
        more,
    })
}

pub(crate) fn place(
    source: &site::Place,
    robots: Option<&BTreeMap<String, Robots>>,
) -> (Place, Targets) {
    let mut targets = Targets {
        site: Some(source.entry.as_url().clone()),
        ..Targets::default()
    };
    let mut seen = BTreeSet::new();
    let mut ordered: Vec<_> = source.sections.iter().collect();
    ordered.sort_by_key(|e| e.tier);
    let mut sections = Vec::new();
    let host = hostname(source.entry.as_url());
    let mut actions = 0;
    for section in ordered {
        if section.tier == site::Tier::Action && actions == site::MAX_ACTIONS {
            continue;
        }
        if sections.len() == MAX_SECTIONS {
            break;
        }
        let open = robots.is_some_and(|rules| source.entry_openable(&section.id, rules));
        if let Some(projected) = entry(
            section,
            false,
            host.as_deref(),
            open,
            &mut seen,
            &mut targets.entries,
        ) {
            actions += usize::from(projected.tier == Tier::Action);
            sections.push(projected);
        }
    }
    let site = text(source.site.as_str());
    let place = Place {
        title: shown(&source.title).unwrap_or_else(|| site.clone()),
        host: text(&source.key.host),
        site,
        sections,
        focus: source
            .focus
            .as_ref()
            .map(|id| id.as_str())
            .filter(|id| seen.contains(*id))
            .map(str::to_owned),
        social: networks(&source.social, &mut targets.social),
        notes: Notes {
            thin: source.notes.thin,
            shell: source.notes.shell,
            wall: source.notes.wall,
            robots_disallowed: source.notes.robots_disallowed,
            truncated: source.notes.truncated,
        },
    };
    (place, targets)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ResultDelivery {
    pub found: usize,
    pub sent: usize,
    pub official_site: usize,
    pub social: usize,
    pub repeat: usize,
    pub limit: usize,
    pub invalid: usize,
}

pub(crate) struct Layer {
    pub official: Option<Official>,
    pub social: Vec<Network>,
    pub social_targets: BTreeMap<Network, Url>,
    pub organic: u8,
    pub also: Vec<Also>,
    pub targets: Vec<Url>,
    pub delivery: ResultDelivery,
}

pub(crate) fn first_layer(layer: &FirstLayer, places: &[(&PlaceKey, SiteKey)]) -> Layer {
    let official = layer.organic.iter().find_map(|hit| {
        let site = text(hit.official.as_ref()?.site.as_str());
        Some(Official {
            title: shown(&hit.title).unwrap_or_else(|| site.clone()),
            site,
        })
    });
    let mut social_targets = BTreeMap::new();
    let social = networks(&layer.social, &mut social_targets);
    let organic = u8::try_from(layer.organic.len()).unwrap_or(u8::MAX);
    let social_keys: BTreeSet<_> = social_targets
        .values()
        .filter_map(|url| Some(PageKey::from_url(url).ok()?.page_match()))
        .collect();
    let mut seen = BTreeSet::new();
    let mut delivery = ResultDelivery {
        found: layer.organic.len() + layer.video.len(),
        ..ResultDelivery::default()
    };
    let mut also = Vec::new();
    let mut targets = Vec::new();
    let hits = layer.organic.iter().map(|hit| {
        let kind = if hit.discussion {
            AlsoKind::Discussion
        } else {
            AlsoKind::Page
        };
        (&hit.url, &hit.title, kind, hit.official.is_some())
    });
    let videos = layer
        .video
        .iter()
        .map(|hit| (&hit.url, &hit.title, AlsoKind::Video, false));
    for (url, title, kind, official) in hits.chain(videos) {
        if official {
            delivery.official_site += 1;
            continue;
        }
        let (Some(host), Ok(key)) = (hostname(url), PageKey::from_url(url)) else {
            delivery.invalid += 1;
            continue;
        };
        if places.iter().any(|(place, site)| {
            if place.tenant.is_some() {
                PlaceKey::from_url(url).as_ref() == Some(*place)
            } else {
                SiteKey::from_url(url).as_ref() == Some(site)
            }
        }) {
            delivery.official_site += 1;
            continue;
        }
        let key = key.page_match();
        if social_keys.contains(&key) {
            delivery.social += 1;
            continue;
        }
        if !seen.insert(key) {
            delivery.repeat += 1;
            continue;
        }
        if also.len() >= MAX_ALSO {
            delivery.limit += 1;
            continue;
        }
        let title = shown(title)
            .filter(|text| {
                !text.split_whitespace().any(|word| {
                    word.starts_with('/')
                        || word
                            .split_once('/')
                            .is_some_and(|(head, _)| head.contains('.'))
                })
            })
            .unwrap_or_else(|| host.clone());
        also.push(Also { title, host, kind });
        targets.push(url.clone());
    }
    delivery.sent = also.len();
    Layer {
        official,
        social,
        social_targets,
        organic,
        also,
        targets,
        delivery,
    }
}

pub(crate) fn also_target(urls: &[Url], index: u8) -> Option<Url> {
    let url = urls.get(usize::from(index))?;
    (url.scheme() == "https").then(|| url.clone())
}

pub(crate) fn rows(source: &[compare::Row], left: &Targets, right: &Targets) -> Vec<Row> {
    source
        .iter()
        .filter_map(|row| {
            let side = |id: &Option<site::EntryId>, targets: &Targets| {
                id.as_ref()
                    .map(|id| id.as_str())
                    .filter(|id| valid_id(id) && targets.has(id))
                    .map(str::to_owned)
            };
            let (l, r) = (side(&row.left, left), side(&row.right, right));
            if l.is_none() && r.is_none() {
                return None;
            }
            Some(Row {
                role: row.role.map(Role::from),
                label: shown(&row.label)?,
                left: l,
                right: r,
            })
        })
        .take(MAX_ROWS)
        .collect()
}

#[cfg(test)]
mod tests;
