use crate::*;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use url::Url;
use zephium_core::{
    home::normalized,
    product::{Bounds, CardId, Intent, Open, Origin},
};
use zephium_map::{key::PageMatch, PageKey, SiteKey};

pub const MAX_ITEMS: usize = 512;
pub(crate) const MAX_BYTES: usize = 4 * 1024 * 1024;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum FromSource {
    Page,
    Server,
    SavedLink,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum Evidence {
    Ranked,
    Catalog,
    Domain {
        first: bool,
        sitelinks: bool,
        panel: bool,
    },
    SiteLink,
    Media,
    Discussion,
    EntityLink,
    OtherSite,
    Related,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Record {
    pub item: Item,
    pub source: FromSource,
    pub part: Kind,
    pub rank: usize,
    pub evidence: Evidence,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Official,
    Part,
    Independent,
    Media,
    Discussion,
    Related,
}

#[derive(Clone)]
pub struct Hit {
    pub first: Record,
    pub also: Vec<Record>,
}

impl Hit {
    pub fn records(&self) -> impl Iterator<Item = &Record> {
        std::iter::once(&self.first).chain(&self.also)
    }

    pub fn price(&self) -> Option<(&Money, &Url)> {
        self.records().find_map(|r| {
            r.item.facts.iter().find_map(|f| match &f.value {
                Value::Money(p)
                    if matches!(
                        normalized(&f.name).as_str(),
                        "price" | "sale price" | "list price"
                    ) =>
                {
                    Some((p, f.source.as_ref()?))
                }
                _ => None,
            })
        })
    }
}

#[derive(Clone, Default)]
struct Index {
    pages: HashMap<(Kind, PageMatch), usize>,
    stories: HashMap<(Kind, String), usize>,
    ids: HashMap<String, usize>,
    bytes: usize,
}

fn story(item: &Item) -> Option<String> {
    if crate::is_result_redirect(&item.url) {
        return None;
    }
    if !matches!(item.kind, Kind::Web | Kind::News | Kind::Paper) {
        return None;
    }
    let words = |s: &str| {
        s.split(|c: char| !c.is_alphanumeric())
            .filter(|s| !s.is_empty())
            .map(str::to_lowercase)
            .collect::<Vec<_>>()
            .join(" ")
    };
    let title = words(item.title.split(" | ").next()?);
    let text = words(item.text.as_deref()?);
    if title.len() < 18 || text.len() < 60 {
        return None;
    }
    Some(format!(
        "{title}\n{}",
        &text[..text.floor_char_boundary(120.min(text.len()))]
    ))
}

/// Append order is also card identity. Enrichment may add evidence, never
/// replace the first record used to place the card.
#[derive(Clone)]
pub struct Subject {
    pub(crate) request: Request,
    pub(crate) engine: Option<zephium_core::search::SearchEngine>,
    pub(crate) session: Option<Session>,
    pub(crate) entity: Option<Entity>,
    pub(crate) entity_at: usize,
    pub(crate) tiles: Vec<std::sync::Arc<PageTile>>,
    pub(crate) stills: Vec<Still>,
    pub(crate) awaits: Vec<Url>,
    pub(crate) answers: std::sync::Arc<[answers::Answer]>,
    pub(crate) shown: std::sync::Arc<[Shown]>,
    /// Those are what was left of more, and were looked at before.
    pub(crate) is_kept: bool,
    hits: Vec<Hit>,
    index: Index,
    folded: bool,
    pub(crate) expected: Vec<Kind>,
    pub(crate) failed: BTreeMap<Kind, bool>,
    pub(crate) cursors: BTreeMap<Kind, String>,
    pub(crate) cost: Option<serde_json::Value>,
}

impl Subject {
    pub(crate) fn new(request: Request) -> Result<Self> {
        request.check()?;
        Ok(Self {
            request,
            engine: None,
            session: None,
            entity: None,
            entity_at: 0,
            tiles: vec![],
            stills: vec![],
            awaits: vec![],
            answers: Default::default(),
            shown: Default::default(),
            is_kept: false,
            hits: vec![],
            index: Index::default(),
            folded: false,
            expected: vec![],
            failed: BTreeMap::new(),
            cursors: BTreeMap::new(),
            cost: None,
        })
    }
    pub fn take_tiles(&mut self) -> Vec<std::sync::Arc<PageTile>> {
        std::mem::take(&mut self.tiles)
    }
    /// The pictures that came with the page itself.
    pub fn take_stills(&mut self) -> Vec<Still> {
        std::mem::take(&mut self.stills)
    }
    /// Pictures that the page itself is about to show.
    pub fn awaits(&self) -> &[Url] {
        &self.awaits
    }
    pub fn contains_action(&self, url: &url::Url) -> bool {
        use answers::Answer;
        self.hits()
            .iter()
            .flat_map(Hit::records)
            .any(|r| r.item.url == *url)
            || self.answers().iter().any(|answer| match answer {
                Answer::Video(v) => v.url == *url,
                Answer::TopStory(s) => s.url == *url,
                Answer::Product(p) => p.offers.iter().any(|o| o.url == *url),
                Answer::Flights(f) => f.all.iter().any(|f| f.url == *url),
                _ => false,
            })
    }

    pub fn answers(&self) -> &[answers::Answer] {
        &self.answers
    }
    /// The pictures the results page shows of what was searched for.
    pub fn shown(&self) -> &[Shown] {
        &self.shown
    }
    /// The first of them as they were kept, where the page itself is gone.
    pub fn show_kept(&mut self, kept: Vec<Shown>) {
        if self.shown.is_empty() {
            (self.shown, self.is_kept) = (kept.into(), true);
        }
    }
    /// Results without a picture show what was seen of their page.
    pub fn show_seen(&mut self, seen: impl Fn(&Url) -> Option<Picture>) {
        let hits = self.hits.iter_mut();
        let records = hits.flat_map(|hit| std::iter::once(&mut hit.first).chain(&mut hit.also));
        for record in records.filter(|r| r.item.picture.is_none()) {
            record.item.picture = seen(&record.item.url);
        }
    }

    pub fn page_pictures(&self) -> impl Iterator<Item = &Url> {
        self.hits
            .iter()
            .flat_map(Hit::records)
            .filter(|r| r.source == FromSource::Page)
            .filter_map(|r| r.item.picture.as_ref().map(|p| &p.url))
    }
    pub fn request(&self) -> &Request {
        &self.request
    }
    pub fn engine(&self) -> Option<zephium_core::search::SearchEngine> {
        self.engine
    }
    pub fn entity(&self) -> Option<&Entity> {
        self.entity.as_ref()
    }
    pub fn hits(&self) -> &[Hit] {
        &self.hits
    }
    /// It wants to know what happened, and not everything there is.
    pub fn asks_for_news(&self) -> bool {
        self.request.parts.is_empty()
            && crate::sheet::asks(&self.request.query) == Some(crate::sheet::Asks::News)
    }

    pub fn expected(&self) -> &[Kind] {
        &self.expected
    }
    pub fn failures(&self) -> &BTreeMap<Kind, bool> {
        &self.failed
    }
    pub fn has_more(&self, kind: Kind) -> bool {
        self.cursors.contains_key(&kind)
    }
    pub fn cost(&self) -> Option<&serde_json::Value> {
        self.cost.as_ref()
    }
    pub fn charge(&self) -> Option<String> {
        let cost = self.cost()?;
        if cost.get("usage")?.as_str()? == "pending" {
            return Some("Cost pending".into());
        }
        let amount = cost.get("charged")?.as_str()?.parse::<u64>().ok()?;
        if amount == 0 {
            return Some("No charge".into());
        }
        let units = cost.get("credit_units")?.as_str()?.parse::<u64>().ok()?;
        if units == 0 || 10_u64.pow(units.ilog10()) != units {
            return None;
        }
        let whole = amount / units;
        let fraction = format!(
            "{:0width$}",
            amount % units,
            width = units.ilog10() as usize
        );
        let fraction = fraction.trim_end_matches('0');
        Some(if amount == units {
            "1 credit".into()
        } else if fraction.is_empty() {
            format!("{whole} credits")
        } else {
            format!("{whole}.{fraction} credits")
        })
    }

    pub fn folded(&self) -> bool {
        self.folded
    }
    pub fn fold(&mut self, folded: bool) {
        self.folded = folded;
    }
    pub fn find(&self, id: &str) -> Option<&Hit> {
        self.hits.get(*self.index.ids.get(id)?)
    }

    pub(crate) fn append(&mut self, records: Vec<Record>) -> Result<()> {
        if records.len() + self.index.ids.len() > MAX_ITEMS {
            return Err(Error::Limit);
        }
        let mut bytes = self.index.bytes;
        let mut batch = HashSet::new();
        for r in &records {
            if !r.item.valid()
                || !self.request.accepts(r.item.kind)
                || !batch.insert(&r.item.id)
                || self.index.ids.contains_key(&r.item.id)
            {
                return Err(Error::Protocol);
            }
            bytes += serde_json::to_vec(r).map_err(|_| Error::Protocol)?.len();
            if bytes > MAX_BYTES {
                return Err(Error::Limit);
            }
        }
        self.index.bytes = bytes;
        for mut r in records {
            r.item.clean_title();
            r.item.text = r.item.text.filter(|t| !crate::words::withheld(t));
            let item = &r.item;
            let key_url = if item.kind == Kind::Image {
                item.picture.as_ref().map_or(&item.url, |p| &p.url)
            } else {
                &item.url
            };
            // The same published page may also arrive in a specialist part.
            let family = match item.kind {
                Kind::News | Kind::Discussion | Kind::Paper | Kind::Filing => Kind::Web,
                kind => kind,
            };
            let key = (
                family,
                PageKey::from_url(key_url)
                    .map_err(|_| Error::Protocol)?
                    .page_match(),
            );
            let story = story(item).map(|s| (family, s));
            let slot = if family == Kind::Person {
                self.hits.len()
            } else {
                self.index
                    .pages
                    .get(&key)
                    .or_else(|| story.as_ref().and_then(|s| self.index.stories.get(s)))
                    .copied()
                    .unwrap_or(self.hits.len())
            };
            self.index.pages.insert(key, slot);
            if let Some(s) = story {
                self.index.stories.insert(s, slot);
            }
            self.index.ids.insert(item.id.clone(), slot);
            if let Some(hit) = self.hits.get_mut(slot) {
                hit.also.push(r);
            } else {
                self.hits.push(Hit {
                    first: r,
                    also: vec![],
                });
            }
        }
        Ok(())
    }

    pub(crate) fn official(&self) -> Option<(&Url, Evidence)> {
        let candidates = crate::catalog::exact(&self.request.query);
        if !candidates.is_empty()
            && let Some(result) = self.hits.iter().map(|h| &h.first.item).find(|item| {
                item.kind == Kind::Web
                    && candidates
                        .iter()
                        .any(|s| crate::catalog::agrees(*s, &item.url))
            })
        {
            return Some((&result.url, Evidence::Catalog));
        }
        let known = crate::known_site(&self.request.query);
        let agrees = |url: &Url| {
            crate::catalog::compatible(&candidates, &self.request.query, url)
                && known
                    .as_ref()
                    .is_none_or(|(_, home)| crate::matches_site(url, home))
        };
        if let Some(link) = self.entity.as_ref().and_then(|e| {
            e.links.iter().find(|l| {
                agrees(&l.url)
                    && matches!(
                        normalized(&l.name).as_str(),
                        "official" | "official website" | "official site" | "website" | "homepage"
                    )
            })
        }) {
            return Some((&link.url, Evidence::EntityLink));
        }
        self.hits
            .iter()
            .flat_map(Hit::records)
            .find_map(|r| match r.evidence {
                Evidence::Domain { .. } if agrees(&r.item.url) => Some((&r.item.url, r.evidence)),
                _ => None,
            })
    }

    pub fn recognition(&self, hit: &Hit) -> Option<(Role, Evidence)> {
        let r = &hit.first;
        let item = &r.item;
        if hit.records().any(|r| r.item.kind == Kind::Discussion) {
            return Some((Role::Discussion, Evidence::Discussion));
        }
        match item.kind {
            Kind::Image | Kind::Video => return Some((Role::Media, Evidence::Media)),
            _ => {}
        }
        if let Some(e) = &self.entity
            && item
                .about
                .iter()
                .any(|id| e.related.iter().any(|rel| &rel.id == id))
        {
            return Some((Role::Related, Evidence::Related));
        }
        let (home, proof) = self.official()?;
        if PageKey::from_url(home).ok()?.page_match()
            == PageKey::from_url(&item.url).ok()?.page_match()
        {
            return Some((Role::Official, proof));
        }
        if SiteKey::from_url(home)? == SiteKey::from_url(&item.url)? {
            return Some((
                Role::Part,
                if r.evidence == Evidence::SiteLink {
                    r.evidence
                } else {
                    proof
                },
            ));
        }
        if matches!(item.kind, Kind::News | Kind::Web | Kind::Paper)
            && self
                .hits
                .iter()
                .take_while(|h| h.first.item.id != item.id)
                .all(|h| SiteKey::from_url(&h.first.item.url) != SiteKey::from_url(&item.url))
        {
            return Some((Role::Independent, Evidence::OtherSite));
        }
        None
    }

    /// Submit this as one operation. Fold only when the owner receives its receipt.
    pub fn keep(&self, search: CardId, chosen: &[(&str, Option<Bounds>)]) -> Result<Intent> {
        if chosen.is_empty() || chosen.len() > self.hits.len() {
            return Err(Error::Invalid);
        }
        let mut batch = Vec::new();
        let mut seen = HashSet::new();
        for (id, bounds) in chosen {
            let slot = *self.index.ids.get(*id).ok_or(Error::Invalid)?;
            if !seen.insert(slot) {
                return Err(Error::Invalid);
            }
            let item = &self.hits[slot]
                .records()
                .find(|r| r.item.id == *id)
                .ok_or(Error::Invalid)?
                .item;
            if crate::is_result_redirect(&item.url) {
                return Err(Error::Refused);
            }
            batch.push((
                Open::Page {
                    url: item.url.to_string(),
                    title: item.title.clone(),
                },
                *bounds,
            ));
        }
        Ok(Intent::Open {
            content: Open::Batch(batch),
            origin: Origin::Search(search),
        })
    }

    /// A session picture keeps its source page. Its thumbnail can expire.
    pub fn image_link(&self, id: &str) -> Result<Open> {
        let hit = self.find(id).ok_or(Error::Invalid)?;
        let item = &hit.first.item;
        if crate::is_result_redirect(&item.url)
            || item.kind != Kind::Image
            || item.id != id
            || item.picture.is_none()
        {
            return Err(Error::Invalid);
        }
        Ok(Open::Page {
            url: item.url.to_string(),
            title: item.title.clone(),
        })
    }

    /// Session results have no persistable metadata beyond their title, URL and
    /// site. Search handles, continuation tokens and unlicensed entity data stay
    /// in RAM: of a result behind an engine's own link only its names remain.
    pub fn archive(&self, card: CardId) -> Result<Intent> {
        let records = self
            .hits
            .iter()
            .flat_map(Hit::records)
            .map(|r| match r.item.keep {
                _ if crate::is_hidden(&r.item.url) => Saved::Named {
                    title: r.item.title.clone(),
                    site: r.item.site.name.clone(),
                    address: r.item.facts.iter().find(|f| f.name == "address").cloned(),
                },
                Keep::Always => Saved::Full(Box::new(r.clone())),
                Keep::Session => Saved::Link {
                    title: r.item.title.clone(),
                    url: r.item.url.clone(),
                },
            })
            .collect();
        let body = serde_json::to_string(&Archive {
            v: 2,
            engine: self.engine,
            mode: self.request.mode,
            pictures: self.request.parts == [Kind::Image],
            request: Some(self.request.clone()),
            records,
        })
        .map_err(|_| Error::Invalid)?;
        if body.len() > zephium_core::work::desk::MAX_DESK_SEARCH_BODY_BYTES {
            return Err(Error::Limit);
        }
        Ok(Intent::SearchFinished {
            card,
            results: body,
        })
    }

    pub fn restore(query: &str, body: &str) -> Result<Self> {
        if body.len() > zephium_core::work::desk::MAX_DESK_SEARCH_BODY_BYTES {
            return Err(Error::Limit);
        }
        let saved: Archive = serde_json::from_str(body).map_err(|_| Error::Invalid)?;
        if saved.v != 2 || saved.records.len() > MAX_ITEMS {
            return Err(Error::Invalid);
        }
        let request = saved
            .request
            .unwrap_or_else(|| Request::new(query, saved.mode));
        if request.query != query || request.mode != saved.mode {
            return Err(Error::Invalid);
        }
        let mut subject = Self::new(request)?;
        subject.engine = saved.engine;
        let mut records = Vec::new();
        for (i, r) in saved.records.into_iter().enumerate() {
            let (title, name, url, facts) = match r {
                Saved::Full(r) if r.item.keep == Keep::Always => {
                    records.push(*r);
                    continue;
                }
                Saved::Full(_) => return Err(Error::Invalid),
                Saved::Link { title, url } => {
                    let name = url.host_str().unwrap_or_default().to_owned();
                    (title, name, url, vec![])
                }
                // The engine still finds it by its name.
                Saved::Named {
                    title,
                    site,
                    address,
                } => {
                    let engine = saved.engine.unwrap_or_default();
                    let Some(url) = engine.search(&format!("{title} {site}")) else {
                        continue;
                    };
                    (title, site, url, address.into_iter().collect())
                }
            };
            records.push(Record {
                source: FromSource::SavedLink,
                rank: i + 1,
                part: Kind::Web,
                evidence: Evidence::Ranked,
                item: Item {
                    id: format!("restored-{i}"),
                    kind: Kind::Web,
                    title,
                    site: Site { name, icon: None },
                    url,
                    keep: Keep::Session,
                    picture: None,
                    text: None,
                    published: None,
                    about: vec![],
                    facts,
                },
            });
        }
        // Session links lose their kind on disk. Check full records against
        // the saved filter, then restore the filter for the next search.
        if records
            .iter()
            .any(|r| r.source != FromSource::SavedLink && !subject.request.accepts(r.item.kind))
        {
            return Err(Error::Invalid);
        }
        let parts = std::mem::take(&mut subject.request.parts);
        subject.append(records)?;
        subject.request.parts = parts;
        if saved.pictures {
            subject.request.parts = vec![Kind::Image];
        }
        subject.fold(true);
        Ok(subject)
    }
}

#[derive(Serialize, Deserialize)]
struct Archive {
    v: u8,
    // Preserve the five-page read limit when an engine map is reopened.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    engine: Option<zephium_core::search::SearchEngine>,
    mode: Mode,
    #[serde(default)]
    pictures: bool,
    #[serde(default)]
    request: Option<Request>,
    records: Vec<Saved>,
}
#[derive(Serialize, Deserialize)]
enum Saved {
    Full(Box<Record>),
    Link {
        title: String,
        url: Url,
    },
    /// Where it lies was only known to the engine, which wrote it in words.
    Named {
        title: String,
        site: String,
        address: Option<Fact>,
    },
}
