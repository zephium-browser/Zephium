use crate::{
    compare,
    doc::DocLimits,
    passage::{self, Passage, MAX_PASSAGES, MAX_RESULT_PAGES},
    query::{Confidence, QueryError},
    results::{Link, Organic},
    robots::{Robots, RobotsOutcome},
    site::{read_site_with_stats, SiteInputs, Sitemap, MAX_SECTION_PAGES},
    *,
};
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    time::Duration,
};
use url::{Position, Url};
use zephium_core::search::SearchEngine;
mod memo;
mod types;
pub use memo::*;
pub use types::*;

const SEARCH_SLOTS: usize = 2;

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Work {
    Robots,
    Anonymous(usize, String),
    Entry(usize),
    Section(usize, PageMatch),
    Llms(usize),
    Sitemap(usize),
    Glance(usize),
    Passage(usize),
    Render(usize),
    /// A spread page as a stranger sees it: read cookieless, its links are the only ones read.
    Stranger,
}
impl Work {
    fn phase(&self) -> Phase {
        match self {
            Self::Robots => Phase::Robots,
            Self::Anonymous(..) => Phase::AnonymousResults,
            Self::Entry(_) => Phase::Entry,
            Self::Section(..) => Phase::Section,
            Self::Llms(_) => Phase::Llms,
            Self::Sitemap(_) => Phase::Sitemap,
            Self::Glance(_) => Phase::Glance,
            Self::Passage(_) => Phase::Passage,
            Self::Render(_) => Phase::Render,
            Self::Stranger => Phase::Entry,
        }
    }
    fn expect(&self) -> Expect {
        match self {
            Self::Robots | Self::Llms(_) => Expect::Text,
            Self::Sitemap(_) => Expect::Xml,
            _ => Expect::Html,
        }
    }
    fn byte_cap(&self, cfg: &Config) -> u32 {
        if matches!(self, Self::Glance(_)) {
            cfg.glance_bytes.min(cfg.html_bytes)
        } else if *self == Self::Robots && cfg.text_bytes == MAX_TEXT_BYTES as u32 {
            crate::robots::MAX_ROBOTS_BYTES as u32
        } else {
            cfg.bytes(self.expect())
        }
    }
    fn side(&self) -> Option<usize> {
        match self {
            Self::Entry(i)
            | Self::Section(i, _)
            | Self::Llms(i)
            | Self::Sitemap(i)
            | Self::Render(i) => Some(*i),
            _ => None,
        }
    }
}
#[derive(Clone)]
struct Job {
    work: Work,
    url: Url,
}
enum Pending {
    Results,
    TopUp,
    Cache(usize),
    Job(Job),
}
#[derive(Clone, Copy)]
enum Unseeded {
    Searching,
    Failed(Failure),
}
struct Seed {
    site: PlaceKey,
    result: Link,
    url: Url,
    links: Vec<Link>,
    confidence: Confidence,
}
impl Seed {
    fn new(hit: &Organic, confidence: Confidence) -> Option<Self> {
        let site = PlaceKey::from_url(&hit.url)?;
        Some(Self {
            url: site.root(&hit.url).ok()?.as_url().clone(),
            site,
            result: Link {
                url: hit.url.clone(),
                title: hit.title.clone(),
            },
            links: hit.sitelinks.clone(),
            confidence,
        })
    }
    fn official(layer: &FirstLayer) -> Option<Self> {
        layer
            .organic
            .iter()
            .find_map(|hit| Self::new(hit, hit.official.as_ref()?.confidence))
    }
}
struct SiteState {
    seed: Seed,
    shared_passage: Option<usize>,
    doc: Option<Doc>,
    pages: BTreeMap<PageKey, Doc>,
    maps: BTreeMap<PageKey, Sitemap>,
    llms: Option<String>,
    place: Option<Place>,
    denied: bool,
    cut: BTreeSet<Phase>,
    maps_wanted: usize,
    reads: BTreeMap<PageMatch, ReadState>,
    discovered: BTreeMap<site::EntryId, PageMatch>,
    entry_failure: Option<Failure>,
    complete: bool,
    section_hint: Option<Link>,
    requested: Option<site::Focus>,
    rendered: bool,
    clean: bool,
    stale: bool,
    external: BTreeMap<PageMatch, PageKey>,
    asked: BTreeSet<site::EntryId>,
    probed_section: bool,
    eager: Vec<site::SectionRead>,
    memo: Option<SiteMemo>,
}
impl SiteState {
    fn new(seed: Seed) -> Self {
        Self {
            seed,
            shared_passage: None,
            doc: None,
            pages: BTreeMap::new(),
            maps: BTreeMap::new(),
            llms: None,
            place: None,
            denied: false,
            cut: BTreeSet::new(),
            maps_wanted: 0,
            reads: Default::default(),
            discovered: Default::default(),
            entry_failure: None,
            complete: false,
            section_hint: None,
            requested: None,
            rendered: false,
            clean: true,
            stale: false,
            external: BTreeMap::new(),
            asked: BTreeSet::new(),
            probed_section: false,
            eager: Vec::new(),
            memo: None,
        }
    }
}
impl SiteState {
    fn payload_place(&self, robots: &BTreeMap<String, Robots>) -> Option<Place> {
        let doc = self.doc.as_ref()?;
        let inputs = SiteInputs {
            sitelinks: &[],
            result_section: None,
            robots: robots.get(&origin(doc.page())),
            llms: self.llms.as_deref(),
            sitemaps: self.maps.iter().map(|(k, v)| (k.clone(), v)).collect(),
            pages: self.pages.iter().map(|(k, v)| (k.clone(), v)).collect(),
        };
        let (mut place, _) = read_site_with_stats(doc, &inputs).ok()?;
        if let Some(previous) = &self.place {
            place.keep_discovery(previous);
        }
        Some(place)
    }
}
pub trait DestinationCache: Send + Sync {
    fn robots(&self, origin: &str) -> Option<(u64, Robots)>;
    fn remember_robots(&self, origin: &str, at: u64, rules: &Robots);
    fn glance(&self, key: &destinations::DestinationId) -> Option<(u64, glance::Glance)>;
    fn remember_glance(&self, key: &destinations::DestinationId, at: u64, glance: &glance::Glance);
}

pub struct Session {
    destination_cache: Option<std::sync::Arc<dyn DestinationCache>>,
    stale_glances: u32,
    successful_glances: u32,
    declared_pictures: u32,
    cfg: Config,
    query: Option<QueryRead>,
    opening: Option<Opening>,
    sequence: u32,
    elapsed: Duration,
    finished: bool,
    stats: Stats,
    pending: BTreeMap<Id, Pending>,
    queue: VecDeque<Job>,
    seen: BTreeSet<(Work, PageMatch)>,
    robots: BTreeMap<String, Robots>,
    landings: BTreeMap<String, Vec<(Job, FetchResult)>>,
    hosts: BTreeMap<String, u32>,
    results_url: Option<Url>,
    /// The page the person spread: its links are the map, read once from their screen.
    spread: Option<Url>,
    /// The links a stranger sees on the spread page, read cookieless; until then none is read.
    stranger: Option<BTreeSet<PageMatch>>,
    destinations: Vec<destinations::Destination>,
    stopped_hosts: BTreeSet<String>,
    reserved: BTreeMap<Id, u32>,
    started: u32,
    sections: u32,
    sites: [Option<SiteState>; SEARCH_SLOTS],
    unseeded: [Option<Unseeded>; SEARCH_SLOTS],
    articles: BTreeMap<usize, Doc>,
    first_passage: Option<Passage>,
    passages: Vec<Passage>,
}

#[derive(Clone, serde::Serialize)]
pub struct HeldSite {
    payload: SitePayload,
    memo: Option<SiteMemo>,
}

impl HeldSite {
    pub fn place(&self) -> &Place {
        &self.payload.place
    }

    pub fn robots(&self) -> &BTreeMap<String, Robots> {
        &self.payload.robots
    }

    pub fn check_open(&self, id: &str) -> Result<(), OpenRefusal> {
        self.open_index(id).map(|_| ())
    }

    fn open_index(&self, id: &str) -> Result<usize, OpenRefusal> {
        let place = self.place();
        if let Some(index) = place.sections.iter().position(|e| e.id.as_str() == id) {
            return place
                .entry_openable(&place.sections[index].id, self.robots())
                .then_some(index)
                .ok_or(OpenRefusal::NotOpenable);
        }
        if place
            .sections
            .iter()
            .flat_map(|e| &e.children)
            .any(|e| e.id.as_str() == id)
        {
            return Err(OpenRefusal::NotOpenable);
        }
        Err(OpenRefusal::UnknownEntry)
    }

    fn bounded(mut self) -> Option<Self> {
        let place = self.place();
        if place.sections.len() > site::MAX_SECTIONS
            || !place.sections.iter().all(|entry| {
                entry.children.len() <= site::MAX_CHILDREN
                    && entry.children.iter().all(|child| child.children.is_empty())
            })
            || place.check_ids().is_err()
        {
            return None;
        }
        if !self.fits() {
            self.memo = None;
            if !self.fits() {
                return None;
            }
        }
        Some(self)
    }

    fn fits(&mut self) -> bool {
        // Reserve space for the longest serialized read state on every top-level row.
        let state = ReadState::Skipped {
            budget: Budget::HostConcurrent,
        };
        let sections = &mut self.payload.place.sections;
        let reads: Vec<_> = sections
            .iter_mut()
            .map(|entry| entry.read.replace(state))
            .collect();
        let fits = memo::encode_bounded(self).is_ok();
        for (entry, read) in self.payload.place.sections.iter_mut().zip(reads) {
            entry.read = read;
        }
        fits
    }
}

struct Opening {
    held: HeldSite,
    slot: u8,
    index: usize,
    confidence: Confidence,
    stale: bool,
    clean: bool,
}

impl Session {
    pub fn start(cfg: Config, query_text: &str) -> Result<(Self, Vec<Effect>), QueryError> {
        let query = read_query(query_text)?;
        if cfg.custom_template.len() > crate::key::MAX_URL_BYTES {
            return Err(QueryError::Search);
        }
        let url = cfg
            .engine
            .configured_search(query_text, &cfg.custom_template)
            .ok_or(QueryError::Search)?;
        let kind = query.kind().clone();
        let mut s = Self::new(cfg, Some(query));
        let mut out = Vec::new();
        s.emit(MapEvent::Kind { kind }, &mut out);
        let id = s.id();
        s.results_url = Some(url.clone());
        s.pending.insert(id, Pending::Results);
        s.counts(Phase::Results).started += 1;
        out.push(Effect::LoadResults { id, url });
        Ok((s, out))
    }

    /// A map of the links a page shows: the page is read from the person's
    /// screen once, then only the links a stranger may open are read.
    pub fn spread(mut cfg: Config, page: Url) -> Result<(Self, Vec<Effect>), QueryError> {
        if page.scheme() != "https" || page.as_str().len() > crate::key::MAX_URL_BYTES {
            return Err(QueryError::Search);
        }
        cfg.destinations = true;
        cfg.sections = Sections::Asked;
        cfg.concurrent = cfg.concurrent.min(SPREAD_CONCURRENT);
        let mut s = Self::new(cfg, None);
        // Only a spread reads more of one site than a search may: its links share the page's site.
        s.cfg.host_fetches = MAX_SPREAD_HOST_FETCHES as u32;
        let mut out = Vec::new();
        let id = s.id();
        s.results_url = Some(page.clone());
        s.spread = Some(page.clone());
        s.pending.insert(id, Pending::Results);
        s.counts(Phase::Results).started += 1;
        out.push(Effect::LoadResults { id, url: page });
        Ok((s, out))
    }

    pub fn open(
        cfg: Config,
        held: HeldSite,
        slot: u8,
        id: &str,
        confidence: Confidence,
        stale: bool,
    ) -> Result<(Self, Vec<Effect>), OpenRefusal> {
        if usize::from(slot) >= SEARCH_SLOTS {
            return Err(OpenRefusal::NotOpenable);
        }
        let index = held.open_index(id)?;
        let url = held.place().sections[index].key.as_url().clone();
        let key = held.place().sections[index].key.page_match();
        let mut s = Self::new(cfg, None);
        s.robots = held.robots().clone();
        s.opening = Some(Opening {
            held,
            slot,
            index,
            confidence,
            stale,
            clean: true,
        });
        s.enqueue(Work::Section(usize::from(slot), key), url);
        let mut out = Vec::new();
        s.schedule(&mut out);
        Ok((s, out))
    }

    pub fn hold_place(&self, slot: u8, place: Place) -> Option<HeldSite> {
        if let Some(open) = self.opening.as_ref().filter(|open| open.slot == slot) {
            return Some(open.held.clone());
        }
        let memo = self
            .sites
            .get(usize::from(slot))
            .and_then(Option::as_ref)
            .and_then(|site| site.memo.clone());
        HeldSite {
            payload: SitePayload {
                robots: self.place_robots(&place),
                place,
            },
            memo,
        }
        .bounded()
    }

    pub fn set_destination_cache(&mut self, cache: Option<std::sync::Arc<dyn DestinationCache>>) {
        self.destination_cache = cache;
    }

    pub fn rules(&self, url: &Url) -> Option<&Robots> {
        self.robots.get(&origin(url))
    }

    pub fn result_stats(&self) -> &results::ResultStats {
        &self.stats.results
    }

    pub fn result_places(&self) -> impl Iterator<Item = (&PlaceKey, SiteKey)> {
        self.sites
            .iter()
            .flatten()
            .filter_map(|site| Some((&site.seed.site, SiteKey::from_url(&site.seed.url)?)))
    }

    pub fn section_fetch(&self, id: Id) -> Option<(u8, &site::EntryId)> {
        let Some(Pending::Job(Job {
            work: Work::Section(slot, key),
            ..
        })) = self.pending.get(&id)
        else {
            return None;
        };
        let site = self.sites.get(*slot)?.as_ref()?;
        let id = site
            .place
            .as_ref()?
            .sections
            .iter()
            .flat_map(|e| std::iter::once(e).chain(&e.children))
            .find(|entry| {
                entry.read == Some(ReadState::Queued) && site.discovered.get(&entry.id) == Some(key)
            })
            .map(|entry| &entry.id)
            .or_else(|| {
                site.discovered
                    .iter()
                    .find(|(_, discovered)| *discovered == key)
                    .map(|(id, _)| id)
            })?;
        Some((*slot as u8, id))
    }

    fn place_robots(&self, place: &Place) -> BTreeMap<String, Robots> {
        self.robots
            .iter()
            .filter(|(host, _)| {
                Url::parse(host)
                    .ok()
                    .and_then(|url| SiteKey::from_url(&url))
                    .as_ref()
                    == Some(&place.site)
            })
            .map(|(host, rules)| (host.clone(), rules.clone()))
            .collect()
    }

    fn new(mut cfg: Config, query: Option<QueryRead>) -> Self {
        cfg.tighten();
        Self {
            cfg,
            query,
            opening: None,
            sequence: 0,
            elapsed: Duration::ZERO,
            finished: false,
            stats: Stats::default(),
            pending: BTreeMap::new(),
            queue: VecDeque::new(),
            seen: BTreeSet::new(),
            robots: BTreeMap::new(),
            landings: BTreeMap::new(),
            hosts: BTreeMap::new(),
            destination_cache: None,
            stale_glances: 0,
            successful_glances: 0,
            declared_pictures: 0,
            results_url: None,
            spread: None,
            stranger: None,
            destinations: Vec::new(),
            stopped_hosts: BTreeSet::new(),
            reserved: BTreeMap::new(),
            started: 0,
            sections: 0,
            sites: [None, None],
            unseeded: [None, None],
            articles: BTreeMap::new(),
            first_passage: None,
            passages: Vec::new(),
        }
    }
    fn id(&mut self) -> Id {
        self.sequence += 1;
        Id {
            session: self.cfg.session_id,
            sequence: self.sequence,
        }
    }
    fn emit(&mut self, event: MapEvent, out: &mut Vec<Effect>) {
        out.push(Effect::Emit {
            id: self.id(),
            event,
        });
    }
    fn counts(&mut self, p: Phase) -> &mut Counts {
        self.stats.phases.entry(p).or_default()
    }
    fn refused(&mut self, p: Phase, f: Failure) {
        *self.counts(p).refused.entry(f).or_default() += 1;
    }
    fn budget(&mut self, b: Budget) {
        self.stats.budgets.insert(b);
    }
    fn enqueue(&mut self, work: Work, url: Url) {
        let Ok(key) = PageKey::from_url(&url).map(|key| key.page_match()) else {
            return;
        };
        if self.seen.contains(&(work.clone(), key.clone())) {
            return;
        }
        if let Work::Sitemap(i) = work {
            let Some(site) = self.sites[i].as_mut() else {
                return;
            };
            if site.maps_wanted >= MAX_SITEMAP_READS
                || SiteKey::from_url(&url) != SiteKey::from_url(&site.seed.url)
            {
                return;
            }
            site.maps_wanted += 1;
        }
        self.seen.insert((work.clone(), key));
        self.queue.push_back(Job { work, url });
    }
    fn lookup(&mut self, side: usize, seed: Seed, out: &mut Vec<Effect>) {
        let Some(query) = &self.query else { return };
        self.unseeded[side] = None;
        if self.elapsed >= self.cfg.last_start {
            self.budget(Budget::LastStart);
            self.emit(
                MapEvent::PlaceFailed {
                    slot: side as u8,
                    failure: Failure::Limit,
                },
                out,
            );
            return;
        }
        let site = seed.site.clone();
        let role = match query.kind() {
            QueryKind::Place { section, .. } => section.map(|s| s.role),
            QueryKind::Compare { shared, .. } => shared.map(|s| s.role),
            _ => None,
        };
        let mut state = SiteState::new(seed);
        state.requested = role.map(|role| {
            let mut modifiers = Vec::new();
            let mut fresh = false;
            if let QueryKind::Place {
                entity,
                fresh: is_fresh,
                ..
            } = query.kind()
            {
                fresh = *is_fresh;
                if let Some((brand, rest)) = entity.split_first() {
                    let domain = SiteKey::from_url(&state.seed.url);
                    if !fresh
                        && domain.as_ref().and_then(|s| s.as_str().split('.').next())
                            == Some(brand.as_str())
                    {
                        modifiers = rest.to_vec();
                    }
                }
            }
            site::Focus {
                role,
                modifiers,
                fresh,
            }
        });
        if role.is_some()
            && role == site::section_role(&state.seed.result.title, &state.seed.result.url)
            && !key::same_page(&state.seed.url, &state.seed.result.url)
        {
            state.section_hint = Some(state.seed.result.clone());
        }
        if let Some(at) = self.queue.iter().position(|j| {
            matches!(j.work, Work::Passage(_)) && key::same_page(&j.url, &state.seed.url)
        }) {
            if let Some(Job {
                work: Work::Passage(pos),
                ..
            }) = self.queue.remove(at)
            {
                state.shared_passage = Some(pos);
            }
        }
        self.sites[side] = Some(state);
        let id = self.id();
        self.pending.insert(id, Pending::Cache(side));
        out.push(Effect::LookupSite { id, site });
    }
    fn read(&self, doc: &Doc, q: &QueryRead) -> Result<FirstLayer, Failure> {
        match read_results(self.cfg.engine, None, q, doc) {
            ResultsRead::Wall { wall: w } => Err(w.into()),
            ResultsRead::FirstLayer { layer: l } => Ok(l),
        }
    }
    fn side_seed(&self, doc: &Doc, text: &str) -> Option<Seed> {
        let read = read_query(text).ok()?;
        Seed::official(&self.read(doc, &read).ok()?)
    }
    fn results(&mut self, doc: Doc, out: &mut Vec<Effect>) -> Result<(), Failure> {
        if let Some(page) = self.spread.clone() {
            let page = &page;
            let layer = crate::spread::links(&doc, page);
            self.destinations = destinations::spread(&layer);
            self.emit(MapEvent::FirstLayer { layer }, out);
            self.publish_destinations(0, false, out);
            // Its links are read only once a stranger is seen to get the same page.
            if crate::spread::public(page) {
                let page = page.clone();
                if let Ok(rules) = page.join("/robots.txt") {
                    self.enqueue(Work::Robots, rules);
                }
                self.enqueue(Work::Stranger, page);
            }
            return Ok(());
        }
        let query = self.query.as_ref().ok_or(Failure::Unreadable)?;
        let layer = match results::read_results_with_stats(
            self.cfg.engine,
            None,
            query,
            &doc,
            &mut self.stats.results,
        ) {
            ResultsRead::Wall { wall } => return Err(wall.into()),
            ResultsRead::FirstLayer { layer } => layer,
        };
        let mut seeds = Vec::new();
        let mut missing = Vec::new();
        match query.kind() {
            QueryKind::Instant => {}
            QueryKind::List | QueryKind::Passage { .. } if self.cfg.destinations => {
                if let Some(seed) =
                    Seed::official(&layer).filter(|s| s.confidence == Confidence::High)
                {
                    seeds.push((0, seed));
                }
            }
            QueryKind::List => {}
            QueryKind::Place { .. } => {
                let seed = Seed::official(&layer).or_else(|| {
                    let hit = layer.organic.first()?;
                    (query.confidence() == Confidence::High && !hit.sitelinks.is_empty())
                        .then(|| Seed::new(hit, Confidence::Low))
                        .flatten()
                });
                if let Some(seed) = seed {
                    seeds.push((0, seed));
                }
            }
            QueryKind::Compare { left, right, .. } => {
                for (side, words) in [left, right].iter().enumerate() {
                    let text = words.join(" ");
                    if let Some(seed) = self.side_seed(&doc, &text) {
                        seeds.push((side, seed));
                    } else {
                        missing.push((side, text));
                    }
                }
            }
            QueryKind::Passage { kind: _ } => {
                if let Some(f) = &layer.featured {
                    self.first_passage = layer
                        .organic
                        .iter()
                        .find(|hit| hit.key.page_match() == f.cites.page_match())
                        .and_then(|r| passage::featured(query, f, r));
                }
                let count = self.cfg.result_pages as usize;
                if let Some(hit) = layer.organic.first() {
                    if let Some(site) = SiteKey::from_url(&hit.url) {
                        let name = site.as_str().split('.').next().unwrap_or_default();
                        if query.terms().iter().any(|w| {
                            w.trim_end_matches('?') == site.as_str()
                                || !hit.sitelinks.is_empty() && w == name
                        }) {
                            if let Some(seed) = self.side_seed(&doc, site.as_str()) {
                                seeds.push((0, seed));
                            }
                        }
                    }
                }
                if layer.organic.len() > count {
                    self.budget(Budget::ResultPages);
                }
                for (i, r) in layer.organic.iter().take(count).enumerate() {
                    self.enqueue(Work::Passage(i), r.url.clone());
                }
            }
        }
        let mapped = self.cfg.destinations
            && !matches!(
                self.query.as_ref().map(QueryRead::kind),
                Some(QueryKind::Instant)
            );
        if mapped {
            self.destinations = destinations::destinations(&layer, None);
        }
        let shown = layer.organic.len();
        self.emit(MapEvent::FirstLayer { layer }, out);
        if mapped {
            let next = (self.destinations.len() < destinations::TOP_UP_BELOW
                && self.elapsed < self.cfg.last_start)
                .then(|| self.next_results(&doc, shown))
                .flatten();
            self.publish_destinations(0, next.is_some(), out);
            if let Some(url) = next {
                let id = self.id();
                self.pending.insert(id, Pending::TopUp);
                self.counts(Phase::Results).started += 1;
                out.push(Effect::LoadResults { id, url });
            }
        }
        if self.first_passage.is_some() {
            self.update_passages(out);
        }
        for (side, seed) in seeds {
            self.lookup(side, seed, out);
        }
        for (side, query) in missing {
            self.unseeded[side] = Some(Unseeded::Failed(Failure::Missing));
            if let Some(url) = self
                .cfg
                .engine
                .configured_search(&query, &self.cfg.custom_template)
            {
                let queued = self.queue.len();
                self.enqueue(Work::Anonymous(side, query), url);
                if self.queue.len() > queued {
                    self.unseeded[side] = Some(Unseeded::Searching);
                }
            }
        }
        Ok(())
    }
    /// The engine's next page of results. DuckDuckGo's own page names where it
    /// goes on; one read without that form goes on after the results it showed.
    fn next_results(&self, doc: &Doc, shown: usize) -> Option<Url> {
        let query = self
            .results_url
            .as_ref()?
            .query_pairs()
            .find(|(key, _)| key == "q")?
            .1;
        let offset = doc.next_offset.or_else(|| {
            (self.cfg.engine == SearchEngine::DuckDuckGo)
                .then(|| u32::try_from(shown).ok())
                .flatten()
                .filter(|&n| n > 0)
        });
        self.cfg
            .engine
            .next_results(&query, offset.and_then(|n| n.try_into().ok()))
    }

    fn publish_destinations(&mut self, start: usize, more: bool, out: &mut Vec<Effect>) {
        self.emit(
            MapEvent::Destinations {
                list: self.destinations.clone(),
                more,
            },
            out,
        );
        self.stats.destination.destinations = self.destinations.len() as u8;
        if !self.destinations.is_empty() {
            self.stats
                .destination
                .first_destination
                .get_or_insert(self.elapsed);
        }
        self.plan_glances(start, out);
    }

    fn plan_glances(&mut self, start: usize, out: &mut Vec<Effect>) {
        for index in start..self.destinations.len() {
            let url = self.destinations[index].url.clone();
            let host = origin(&url);
            if let Some(still) = glance::video_still(&url) {
                self.glanced(index, still, out);
                continue;
            }
            // A spread page's links may carry the person's session: only a public link a
            // stranger also sees on the page is read.
            if self.spread.is_some() && !self.stranger_sees(&url) {
                continue;
            }
            let id = &self.destinations[index].id;
            let cache = self.destination_cache.as_ref();
            if !self.robots.contains_key(&host) {
                if let Some((_, rules)) = cache.and_then(|c| c.robots(&host)).filter(|(at, r)| {
                    self.cfg
                        .now
                        .checked_sub(*at)
                        .is_some_and(|age| age < MEMO_TTL)
                        && r.valid()
                }) {
                    self.robots.insert(host.clone(), rules);
                }
            }
            if let Some((age, glance)) = cache
                .and_then(|c| c.glance(id))
                .and_then(|(at, g)| Some((self.cfg.now.checked_sub(at)?, g)))
                .filter(|(age, _)| {
                    *age < (if index < destinations::EAGER_GLANCES {
                        7 * MEMO_TTL
                    } else {
                        MEMO_TTL
                    }) && self
                        .robots
                        .get(&host)
                        .is_none_or(|r| r.allows(&url[Position::BeforePath..Position::AfterQuery]))
                })
                .and_then(|(age, g)| Some((age, g.into_cached_preview()?)))
            {
                self.glanced(index, glance, out);
                if age < MEMO_TTL {
                    continue;
                }
                self.stale_glances |= 1 << index;
            }
            if index >= destinations::EAGER_GLANCES {
                continue;
            }
            if !self.robots.contains_key(&host) {
                if let Ok(rules) = url.join("/robots.txt") {
                    self.enqueue(Work::Robots, rules);
                }
            }
            self.enqueue(Work::Glance(index), url);
        }
    }

    fn stranger_sees(&self, url: &Url) -> bool {
        crate::spread::public(url)
            && self.stranger.as_ref().is_some_and(|seen| {
                PageKey::from_url(url).is_ok_and(|key| seen.contains(&key.page_match()))
            })
    }

    /// The spread page as a stranger got it: its links, and only those, are read now.
    fn strangers_page(&mut self, doc: &Doc, out: &mut Vec<Effect>) -> Result<(), Failure> {
        let page = self.spread.clone().ok_or(Failure::Unreadable)?;
        if !key::same_page(doc.page(), &page) {
            return Err(Failure::External);
        }
        let seen = crate::spread::links(doc, &page)
            .organic
            .into_iter()
            .map(|hit| hit.key.page_match().clone())
            .collect();
        self.stranger = Some(seen);
        self.plan_glances(0, out);
        Ok(())
    }

    fn glanced(&mut self, index: usize, glance: glance::Glance, out: &mut Vec<Effect>) {
        let mask = 1 << index;
        self.successful_glances &= !mask;
        self.declared_pictures &= !mask;
        if glance.title.is_some() && glance.text.is_some() {
            self.successful_glances |= mask;
        }
        if glance.picture.is_some() {
            self.declared_pictures |= mask;
        }
        self.stats.destination.glance_success = self.successful_glances.count_ones() as u8;
        self.stats.destination.declared_pictures = self.declared_pictures.count_ones() as u8;
        self.emit(
            MapEvent::Glance {
                id: self.destinations[index].id.clone(),
                glance,
            },
            out,
        );
    }
    fn cache(&mut self, i: usize, raw: Option<Vec<u8>>, out: &mut Vec<Effect>) {
        let Some(state) = self.sites[i].as_mut() else {
            return;
        };
        let url = state.seed.url.clone();
        let shared_passage = state.shared_passage;
        let supplied = raw.is_some();
        if let Some(m) = raw
            .and_then(|bytes| SiteMemo::decode(&bytes, &state.seed.site).ok())
            .filter(|m| m.read_at <= self.cfg.now)
        {
            let stale = self.cfg.now - m.read_at >= MEMO_TTL;
            let confidence = state.seed.confidence;
            if stale {
                self.stats.stale_memos += 1;
            } else {
                self.stats.fresh_memos += 1;
            }
            state.stale = stale;
            let Ok(place) = site::with_results(
                m.payload.place.clone(),
                &state.seed.links,
                state.section_hint.as_ref(),
                state.requested.as_ref(),
            ) else {
                self.stats.rejected_memos += 1;
                self.enqueue(Work::Entry(i), url);
                return;
            };
            state.place = Some(place.clone());
            let complete = !stale
                && (self.cfg.sections == Sections::Asked || m.eager)
                && state.section_hint.is_none()
                && state.requested.is_none();
            state.complete = complete;
            if complete {
                if let Some(pos) = shared_passage {
                    self.queue.push_back(Job {
                        work: Work::Passage(pos),
                        url: url.clone(),
                    });
                }
                for (host, rules) in &m.payload.robots {
                    if !self.pending.values().any(|p|matches!(p,Pending::Job(j) if j.work==Work::Robots && origin(&j.url)==*host)){
                        self.robots.entry(host.clone()).or_insert_with(|| rules.clone());
                    }
                }
                state.memo = Some(m);
            }
            self.emit_place(i, place, stale, confidence, complete, out);
            if complete {
                return;
            }
        } else if supplied {
            self.stats.rejected_memos += 1;
        }
        self.enqueue(Work::Entry(i), url);
    }
    pub fn accepted_passage_pages(&self) -> usize {
        self.articles.len()
            + self
                .sites
                .iter()
                .flatten()
                .filter(|site| {
                    site.shared_passage.is_some()
                        && site.doc.is_some()
                        && site.place.as_ref().is_some_and(|place| !place.notes.wall)
                })
                .count()
    }

    fn update_passages(&mut self, out: &mut Vec<Effect>) {
        let Some(query) = self.query.as_ref() else {
            return;
        };
        let mut ordered: BTreeMap<_, _> =
            self.articles.iter().map(|(pos, doc)| (*pos, doc)).collect();
        for site in self.sites.iter().flatten() {
            if let Some((pos, doc)) = site.shared_passage.zip(site.doc.as_ref()) {
                ordered.insert(pos, doc);
            }
        }
        let pages: Vec<_> = ordered.into_values().collect();
        let mut passages: Vec<_> = self.first_passage.clone().into_iter().collect();
        for p in passage::read_passages(query, &pages) {
            if !passages
                .iter()
                .any(|f| f.source.page_match() == p.source.page_match())
            {
                passages.push(p);
            }
        }
        passages.truncate(MAX_PASSAGES);
        if self.passages != passages {
            self.passages = passages.clone();
            self.emit(MapEvent::Passages { passages }, out);
        }
    }
    fn emit_place(
        &mut self,
        i: usize,
        place: Place,
        stale: bool,
        confidence: Confidence,
        complete: bool,
        out: &mut Vec<Effect>,
    ) {
        for section in &place.sections {
            for e in std::iter::once(section).chain(&section.children) {
                self.stats.sources.extend(&e.sources);
            }
        }
        self.emit(
            MapEvent::Place {
                slot: i as u8,
                complete,
                place,
                stale,
                confidence,
            },
            out,
        );
    }
    fn rebuild(&mut self, i: usize, out: &mut Vec<Effect>) {
        let probe_available = !self.sites.iter().flatten().any(|s| s.probed_section);
        let Some(state) = self.sites[i].as_mut() else {
            return;
        };
        let Some(doc) = &state.doc else { return };
        let inputs = SiteInputs {
            sitelinks: &state.seed.links,
            result_section: state.section_hint.as_ref(),
            robots: self.robots.get(&origin(doc.page())),
            llms: state.llms.as_deref(),
            sitemaps: state.maps.iter().map(|(k, v)| (k.clone(), v)).collect(),
            pages: state.pages.iter().map(|(k, v)| (k.clone(), v)).collect(),
        };
        let Ok((mut place, mut detail, eager)) =
            site::read_site_for(doc, &inputs, state.requested.as_ref())
        else {
            state.entry_failure = Some(Failure::Unreadable);
            state.clean = false;
            return;
        };
        place.notes.robots_disallowed |= state.denied;
        detail.entry_truncated |= state.cut.contains(&Phase::Entry);
        detail.section_page_truncated |= state.cut.contains(&Phase::Section);
        detail.sitemap_truncated |= state.cut.contains(&Phase::Sitemap);
        detail.llms_truncated |= state.cut.contains(&Phase::Llms);
        place.notes.truncated |= detail.truncated();

        if let Some(previous) = &state.place {
            place.keep_discovery(previous);
            if place.check_ids().is_err() {
                state.entry_failure = Some(Failure::Unreadable);
                state.clean = false;
                return;
            }
        }
        let candidates: BTreeSet<_> = match self.cfg.sections {
            Sections::All => {
                for read in &eager {
                    state
                        .discovered
                        .entry(read.id.clone())
                        .or_insert_with(|| read.key.page_match());
                }
                state.eager = eager;
                state.eager.iter().map(|e| e.id.clone()).collect()
            }
            Sections::Asked => {
                state
                    .asked
                    .extend(place.asked_sections(doc.page()).map(|e| e.id.clone()));
                if place.focus.is_none() && state.asked.is_empty() && probe_available {
                    if let Some(entry) = state
                        .requested
                        .as_ref()
                        .and_then(|role| place.likely_section(role, doc.page()))
                    {
                        state.asked.insert(entry.id.clone());
                        state.probed_section = true;
                    }
                }
                state.asked.clone()
            }
        };
        detail.probed_section = state.probed_section;
        self.stats.places.insert(i as u8, detail);
        let mut update_read = |entry: &mut site::Entry| {
            if entry.menu_only
                || self.cfg.sections == Sections::Asked && !candidates.contains(&entry.id)
            {
                return;
            }
            let discovered = state
                .discovered
                .entry(entry.id.clone())
                .or_insert_with(|| entry.key.page_match());
            entry.read = state.reads.get(discovered).copied();
            if entry.read.is_none() && candidates.contains(&entry.id) {
                state.reads.insert(discovered.clone(), ReadState::Queued);
                entry.read = Some(ReadState::Queued);
            }
            if let Some(key) = state.external.get(discovered) {
                entry.off_site = SiteKey::from_url(key.as_url()).as_ref() != Some(&place.site);
                entry.key = key.clone();
                entry.localized = false;
                entry.locator = Locator::default();
            }
        };
        for entry in &mut place.sections {
            update_read(entry);
            if self.cfg.sections == Sections::Asked {
                entry.children.iter_mut().for_each(&mut update_read);
            }
        }
        if !std::mem::take(&mut state.stale) && state.place.as_ref() == Some(&place) {
            return;
        }
        let confidence = state.seed.confidence;
        state.place = Some(place.clone());
        self.emit_place(i, place, false, confidence, false, out);
    }
    fn plan_sections(&mut self, i: usize) {
        let Some(state) = self.sites[i].as_ref() else {
            return;
        };
        let Some(place) = state.place.as_ref() else {
            return;
        };
        let keys: Vec<_> = match self.cfg.sections {
            Sections::All => state
                .eager
                .iter()
                .filter(|r| {
                    state
                        .discovered
                        .get(&r.id)
                        .and_then(|key| state.reads.get(key))
                        .is_none_or(|s| *s == ReadState::Queued)
                })
                .map(|r| r.key.clone())
                .collect(),
            Sections::Asked => place
                .sections
                .iter()
                .flat_map(|e| std::iter::once(e).chain(&e.children))
                .filter(|e| e.read == Some(ReadState::Queued))
                .map(|e| e.key.clone())
                .collect(),
        };
        for key in keys {
            self.enqueue(Work::Section(i, key.page_match()), key.as_url().clone());
        }
    }
    fn entry(&mut self, i: usize, doc: Doc, out: &mut Vec<Effect>) {
        let url = doc.page().clone();
        let Some(state) = self.sites[i].as_mut() else {
            return;
        };
        state.doc = Some(doc);
        self.rebuild(i, out);
        let Some(state) = self.sites[i].as_mut() else {
            return;
        };
        let Some(place) = &state.place else { return };
        if place.notes.wall {
            self.stats.walls += 1;
            state.clean = false;
        }
        if place.notes.shell && !state.rendered {
            self.stats.shells += 1;
            state.rendered = true;
            self.enqueue(Work::Render(i), url.clone());
        }
        self.plan_sections(i);
        if let Ok(llms) = url.join("/llms.txt") {
            self.enqueue(Work::Llms(i), llms);
        }
    }
    fn next_sitemap(&mut self) -> bool {
        for i in 0..self.sites.len() {
            let Some(state) = &self.sites[i] else {
                continue;
            };
            let Some(doc) = &state.doc else { continue };
            if state.maps_wanted >= MAX_SITEMAP_READS
                || self
                    .stats
                    .places
                    .get(&(i as u8))
                    .is_some_and(|p| p.navigation_sections >= SITEMAP_SECTION_THRESHOLD)
            {
                continue;
            }
            let mut candidates: Vec<_> = state
                .maps
                .values()
                .flat_map(|map| map.index.iter().cloned().map(|u| (false, u)))
                .collect();
            let roots = self
                .robots
                .get(&origin(doc.page()))
                .map(|r| r.sitemaps.as_slice())
                .unwrap_or_default();
            if roots.is_empty() {
                candidates.extend(doc.page().join("/sitemap.xml").map(|u| (true, u)));
            } else {
                candidates.extend(roots.iter().cloned().map(|u| (true, u)));
            }
            candidates.sort_by_cached_key(|(root, u)| {
                (*root, site::sitemap_priority(u, doc.page()), u.clone())
            });
            for (_, url) in candidates {
                self.enqueue(Work::Sitemap(i), url);
                if !self.queue.is_empty() {
                    return true;
                }
            }
        }
        false
    }
    pub fn handle(&mut self, input: Input) -> Vec<Effect> {
        let mut out = Vec::new();
        if self.finished {
            return out;
        }
        match input {
            Input::Cancel => {
                self.stats.cancelled = true;
                if self.opening.is_some() {
                    self.done(&mut out);
                    return out;
                }
                for i in 0..self.sites.len() {
                    let Some(state) = self.sites[i].as_mut() else {
                        self.close_slot(i, Failure::Cancelled, &mut out);
                        continue;
                    };
                    if state.complete {
                        continue;
                    }
                    for read in state.reads.values_mut() {
                        if *read == ReadState::Queued {
                            *read = ReadState::Refused {
                                failure: Failure::Cancelled,
                            };
                        }
                    }
                    self.rebuild(i, &mut out);
                    self.close_slot(i, Failure::Cancelled, &mut out);
                }
                self.done(&mut out);
                return out;
            }
            Input::Elapsed { time } => {
                self.elapsed = self.elapsed.max(time);
                if self.elapsed >= self.cfg.elapsed {
                    self.budget(Budget::Elapsed);
                    if self
                        .pending
                        .values()
                        .any(|pending| matches!(pending, Pending::Results))
                    {
                        self.fail_initial_results(Failure::Timeout, &mut out);
                    } else {
                        self.finish(&mut out);
                    }
                    return out;
                }
            }
            Input::Results { id, result } => {
                if !matches!(
                    self.pending.get(&id),
                    Some(
                        Pending::Results
                            | Pending::TopUp
                            | Pending::Job(Job {
                                work: Work::Anonymous(..),
                                ..
                            })
                    )
                ) {
                    return out;
                }
                match self.pending.remove(&id) {
                    Some(Pending::TopUp) => {
                        self.counts(Phase::Results).completed += 1;
                        let start = self.destinations.len();
                        match result.and_then(|doc| {
                            self.read(&doc, self.query.as_ref().ok_or(Failure::Unreadable)?)
                        }) {
                            Ok(layer) => destinations::append(&mut self.destinations, &layer),
                            Err(failure) => self.refused(Phase::Results, failure),
                        }
                        self.publish_destinations(start, false, &mut out);
                    }
                    Some(Pending::Results) => {
                        self.counts(Phase::Results).completed += 1;
                        if let Err(f) = result.and_then(|doc| self.results(doc, &mut out)) {
                            self.fail_initial_results(f, &mut out);
                            return out;
                        }
                    }
                    Some(Pending::Job(Job {
                        work: Work::Anonymous(i, text),
                        ..
                    })) => {
                        self.counts(Phase::AnonymousResults).completed += 1;
                        match result {
                            Ok(doc) => {
                                if let Some(seed) = self.side_seed(&doc, &text) {
                                    self.lookup(i, seed, &mut out);
                                } else {
                                    self.unseeded[i] = None;
                                    self.emit(
                                        MapEvent::PlaceFailed {
                                            slot: i as u8,
                                            failure: Failure::Missing,
                                        },
                                        &mut out,
                                    );
                                }
                            }
                            Err(failure) => {
                                self.unseeded[i] = None;
                                self.refused(Phase::AnonymousResults, failure);
                                self.emit(
                                    MapEvent::PlaceFailed {
                                        slot: i as u8,
                                        failure,
                                    },
                                    &mut out,
                                );
                            }
                        }
                    }
                    _ => {}
                }
            }
            Input::Cache { id, memo } => {
                if !matches!(self.pending.get(&id), Some(Pending::Cache(_))) {
                    return out;
                }
                if let Some(Pending::Cache(i)) = self.pending.remove(&id) {
                    self.cache(i, memo, &mut out);
                }
            }
            Input::Fetch { id, result } => {
                if !matches!(self.pending.get(&id),Some(Pending::Job(j)) if !matches!(j.work,Work::Render(_)|Work::Anonymous(..)))
                {
                    return out;
                }
                if let Some(Pending::Job(job)) = self.pending.remove(&id) {
                    let cap = self.reserved.remove(&id).unwrap_or_default() as usize;
                    let result = result.map(|mut reply| {
                        if reply.bytes.len() > cap {
                            reply.bytes.truncate(cap);
                            reply.truncated = true;
                        }
                        reply
                    });
                    self.receive(job, result, &mut out);
                }
            }
            Input::Render { id, result } => {
                if !matches!(
                    self.pending.get(&id),
                    Some(Pending::Job(Job {
                        work: Work::Render(_),
                        ..
                    }))
                ) {
                    return out;
                }
                if let Some(Pending::Job(Job {
                    work: Work::Render(i),
                    url,
                })) = self.pending.remove(&id)
                {
                    self.counts(Phase::Render).completed += 1;
                    match result {
                        Ok(doc)
                            if doc.page().origin() == url.origin()
                                && key::same_page(doc.page(), &url) =>
                        {
                            self.entry(i, doc, &mut out)
                        }
                        Ok(_) => self.refused(Phase::Render, Failure::External),
                        Err(f) => self.refused(Phase::Render, f),
                    }
                }
            }
        }
        self.schedule(&mut out);
        out
    }
    fn fail_initial_results(&mut self, failure: Failure, out: &mut Vec<Effect>) {
        self.stats.destination.settled = self.elapsed;
        self.finished = true;
        self.pending.clear();
        self.refused(Phase::Results, failure);
        self.emit(
            MapEvent::End {
                outcome: EndOutcome::Failed { failure },
                stats: self.stats.clone(),
            },
            out,
        );
    }

    fn done(&mut self, out: &mut Vec<Effect>) {
        self.stats.destination.settled = self.elapsed;
        self.finished = true;
        self.pending.clear();
        self.queue.clear();
        self.landings.clear();
        self.emit(
            MapEvent::End {
                outcome: if self.stats.cancelled {
                    EndOutcome::Cancelled
                } else {
                    EndOutcome::Done
                },
                stats: self.stats.clone(),
            },
            out,
        );
    }
    fn close_slot(&mut self, i: usize, missing: Failure, out: &mut Vec<Effect>) {
        let Some(s) = &self.sites[i] else {
            if let Some(unseeded) = self.unseeded[i].take() {
                let failure = match unseeded {
                    Unseeded::Searching => missing,
                    Unseeded::Failed(failure) => failure,
                };
                self.emit(
                    MapEvent::PlaceFailed {
                        slot: i as u8,
                        failure,
                    },
                    out,
                );
            }
            return;
        };
        if s.complete {
            return;
        }
        if let Some(failure) = s
            .entry_failure
            .or_else(|| s.place.is_none().then_some(missing))
        {
            self.emit(
                MapEvent::PlaceFailed {
                    slot: i as u8,
                    failure,
                },
                out,
            );
        } else if let Some(place) = s.place.clone() {
            self.emit_place(i, place, s.stale, s.seed.confidence, true, out);
        }
    }

    fn finish_open(&mut self, out: &mut Vec<Effect>) {
        let Some(open) = self.opening.as_ref() else {
            return;
        };
        let robots = self.place_robots(open.held.place());
        let Some(open) = self.opening.as_mut() else {
            return;
        };
        let mut updated = open.held.clone();
        updated.payload.robots = robots;
        if let Some(updated) = updated.bounded() {
            open.held = updated;
        }
        let remember = if open.clean && self.stats.budgets.is_empty() {
            open.held.memo.clone().and_then(|mut memo| {
                let mut updated = open.held.clone();
                memo.payload.robots.clone_from(&open.held.payload.robots);
                let bytes = memo.encode().ok()?;
                let site = memo.payload.place.key.clone();
                updated.memo = Some(memo);
                let retained = updated.bounded()?;
                retained.memo.as_ref()?;
                open.held = retained;
                Some((site, bytes))
            })
        } else {
            None
        };
        let (slot, place, stale, confidence) = (
            open.slot,
            open.held.place().clone(),
            open.stale,
            open.confidence,
        );
        self.emit_place(usize::from(slot), place, stale, confidence, true, out);
        if let Some((site, memo)) = remember {
            let id = self.id();
            out.push(Effect::RememberSite { id, site, memo });
        }
        self.done(out);
    }
    fn finish(&mut self, out: &mut Vec<Effect>) {
        if self.elapsed >= self.cfg.elapsed {
            if self.pending.values().any(|p| matches!(p, Pending::TopUp)) {
                self.publish_destinations(self.destinations.len(), false, out);
            }
            let waiting = std::mem::take(&mut self.landings)
                .into_values()
                .flatten()
                .map(|(job, _)| job);
            let jobs: Vec<_> = self
                .pending
                .values()
                .filter_map(|v| match v {
                    Pending::Job(j) => Some(j.clone()),
                    _ => None,
                })
                .chain(self.queue.drain(..))
                .chain(waiting)
                .collect();
            for job in jobs {
                if self.opening.is_some() && matches!(job.work, Work::Section(..)) {
                    self.refused(Phase::Section, Failure::Timeout);
                }
                self.set_read(
                    &job,
                    ReadState::Skipped {
                        budget: Budget::Elapsed,
                    },
                    out,
                );
            }
        }
        if self.opening.is_some() {
            self.finish_open(out);
            return;
        }
        let kind = self.query.as_ref().map(|q| q.kind().clone());
        if matches!(kind, Some(QueryKind::Passage { .. })) && self.sites.iter().any(Option::is_some)
        {
            self.update_passages(out);
        }
        if !self.cfg.destinations
            && matches!(kind, Some(QueryKind::Passage { .. }))
            && self.passages.is_empty()
            && self
                .stats
                .phases
                .get(&Phase::Results)
                .is_some_and(|c| c.completed > 0)
        {
            self.emit(
                MapEvent::Passages {
                    passages: Vec::new(),
                },
                out,
            );
        }
        for i in 0..self.sites.len() {
            self.close_slot(i, Failure::Limit, out);
            let Some(s) = &mut self.sites[i] else {
                continue;
            };
            if s.clean
                && self.stats.budgets.is_empty()
                && s.place
                    .as_ref()
                    .is_some_and(|p| p.key == s.seed.site && !p.notes.shell && !p.notes.wall)
            {
                let Some(place) = s.payload_place(&self.robots) else {
                    continue;
                };
                let mut origins =
                    BTreeSet::from([origin(&s.seed.url), origin(place.entry.as_url())]);
                for section in &place.sections {
                    for entry in std::iter::once(section)
                        .chain(&section.children)
                        .filter(|e| !e.off_site)
                    {
                        origins.insert(origin(entry.key.as_url()));
                    }
                }
                let robots = origins
                    .into_iter()
                    .filter_map(|o| Some((o.clone(), self.robots.get(&o)?.clone())))
                    .collect();
                let site = s.seed.site.clone();
                let memo = SiteMemo {
                    version: MEMO_VERSION,
                    eager: self.cfg.sections == Sections::All,
                    read_at: self.cfg.now,
                    payload: SitePayload { place, robots },
                };
                if let Ok(bytes) = memo.encode() {
                    s.memo = Some(memo);
                    let id = self.id();
                    out.push(Effect::RememberSite {
                        id,
                        site,
                        memo: bytes,
                    });
                }
            }
        }
        if let Some(QueryKind::Compare { shared, .. }) = kind {
            let place = |i: usize| self.sites[i].as_ref()?.place.as_ref();
            if let Some((l, r)) = place(0).zip(place(1)) {
                self.emit(
                    MapEvent::Compare {
                        rows: compare::compare(l, r, shared.map(|s| s.role)),
                    },
                    out,
                );
            }
        }
        self.done(out);
    }
}
pub(crate) fn origin(url: &Url) -> String {
    url.origin().ascii_serialization()
}
mod scheduler;

#[cfg(test)]
mod slot_tests {
    use super::*;
    const RESULT: &str =
        "<main><article><h2><a href='https://acme.com/'>Acme workshop</a></h2></article></main>";
    fn doc(url: &str, markup: &str) -> Doc {
        Doc::from_html(
            &Url::parse(url).unwrap(),
            markup.as_bytes(),
            None,
            DocLimits::RESULTS,
        )
        .unwrap()
    }
    fn closing(
        anonymous: Option<Result<&str, Failure>>,
        cancel_at_anonymous: bool,
        engine_robots: Option<&str>,
    ) -> Vec<String> {
        let (mut session, effects) = Session::start(Config::default(), "acme vs other").unwrap();
        let mut queue: VecDeque<_> = effects.into();
        let mut last: [Option<String>; 2] = [None, None];
        let mut ended = false;
        while let Some(effect) = queue.pop_front() {
            assert!(!ended);
            let input = match effect {
                Effect::LoadResults { id, .. } => Some(Input::Results {
                    id,
                    result: Ok(doc("https://duckduckgo.com/", RESULT)),
                }),
                Effect::Fetch { id, url, .. } => Some(Input::Fetch {
                    id,
                    result: match (url.host_str(), url.path(), engine_robots) {
                        (_, "/", _) => Ok(FetchResult {
                            final_url: url,
                            content_type: "text/html".into(),
                            charset: None,
                            bytes: b"<nav><a href='/about'>About</a></nav>".to_vec(),
                            truncated: false,
                        }),
                        (Some("duckduckgo.com"), "/robots.txt", Some(rules)) => Ok(FetchResult {
                            final_url: url,
                            content_type: "text/plain".into(),
                            charset: None,
                            bytes: rules.as_bytes().to_vec(),
                            truncated: false,
                        }),
                        _ => Err(Failure::Missing),
                    },
                }),
                Effect::ReadResultsAnonymously { id, .. } => {
                    if cancel_at_anonymous {
                        Some(Input::Cancel)
                    } else {
                        anonymous.map(|answer| Input::Results {
                            id,
                            result: answer.map(|markup| doc("https://duckduckgo.com/", markup)),
                        })
                    }
                }
                Effect::LookupSite { id, .. } => Some(Input::Cache { id, memo: None }),
                Effect::Emit { event, .. } => {
                    match event {
                        MapEvent::Place { slot, complete, .. } => {
                            last[slot as usize] = Some(format!("place {complete}"))
                        }
                        MapEvent::PlaceFailed { slot, failure } => {
                            last[slot as usize] = Some(format!("failed {failure:?}"))
                        }
                        MapEvent::End { .. } => ended = true,
                        _ => {}
                    }
                    None
                }
                Effect::Render { id, .. } => Some(Input::Render {
                    id,
                    result: Err(Failure::Unavailable),
                }),
                Effect::RememberSite { .. } => None,
            };
            if let Some(input) = input {
                queue.extend(session.handle(input));
            }
            if queue.is_empty() && !ended {
                queue.extend(session.handle(Input::Elapsed { time: MAX_ELAPSED }));
            }
        }
        assert!(ended);
        last.into_iter().map(Option::unwrap_or_default).collect()
    }
    #[test]
    fn every_opened_comparison_side_closes_before_the_end() {
        let other = RESULT.replace("acme.com", "other.com");
        assert_eq!(
            closing(Some(Ok(&other)), false, None),
            ["place true", "place true"]
        );
        assert_eq!(
            closing(Some(Err(Failure::Unavailable)), false, None),
            ["place true", "failed Unavailable"]
        );
        assert_eq!(
            closing(Some(Ok("<main></main>")), false, None),
            ["place true", "failed Missing"]
        );
        assert_eq!(closing(None, false, None), ["place true", "failed Limit"]);
        assert_eq!(
            closing(None, true, None),
            ["failed Cancelled", "failed Cancelled"]
        );
    }
    #[test]
    fn a_refused_comparison_search_reports_its_own_reason() {
        let other = RESULT.replace("acme.com", "other.com");
        assert_eq!(
            closing(Some(Ok(&other)), false, Some("User-agent: *\nDisallow: /")),
            ["place true", "failed Robots"]
        );
    }
}

#[cfg(test)]
mod arrival_tests {
    use super::*;
    use proptest::prelude::*;
    fn page(path: &str, markup: &str) -> Doc {
        Doc::from_html(
            &Url::parse(&format!("https://example.com/{path}")).unwrap(),
            markup.as_bytes(),
            None,
            DocLimits::SITE_PAGE,
        )
        .unwrap()
    }
    proptest! {
        #[test]
        fn place_updates_keep_discovery_across_arrival_orders(weights in any::<[u32;5]>()){
            let (mut session,_)=Session::start(Config::default(),"example").unwrap();
            let root=page("","<nav><a href='/docs'>Docs</a><a href='/pricing'>Prices</a></nav><footer><a href='/news'>News</a></footer>");
            let seed=Seed{site:PlaceKey::from_url(root.page()).unwrap(),url:root.page().clone(),result:Link{url:root.page().clone(),title:"Example".into()},links:Vec::new(),confidence:Confidence::High};
            let mut state=SiteState::new(seed);
            state.doc=Some(root);
            session.sites[0]=Some(state);
            let mut effects=Vec::new();
            session.rebuild(0,&mut effects);
            let mut order=[0,1,2,3,4];
            order.sort_by_key(|&i|weights[i]);
            for part in order{
                let state=session.sites[0].as_mut().unwrap();
                match part{
                    0|1=>{
                        let (requested,landed)=if part==0{("docs","guide")}else{("pricing","plans")};
                        let doc=page(landed,"<h2 id='tiers'>Tiers</h2>");
                        let request=state.seed.url.join(requested).unwrap();
                        state.pages.insert(PageKey::from_url(&request).unwrap(),doc);
                    }
                    2=>state.llms=Some("## Library\n- [Books](/books)".into()),
                    _=>{
                        let urls=if part==3{["/learn/reference","/learn/introduction"]}else{["/learn","/learn/guide"]};
                        let xml=format!("<urlset>{}</urlset>",urls.map(|path|format!("<url><loc>https://example.com{path}</loc></url>")).join(""));
                        let url=state.seed.url.join(&format!("map-{part}.xml")).unwrap();
                        state.maps.insert(PageKey::from_url(&url).unwrap(),Sitemap::parse(xml.as_bytes(),&url).unwrap());
                    }
                }
                session.rebuild(0,&mut effects);
            }
            let mut ids=BTreeMap::new();
            let mut previous=Vec::new();
            for effect in effects{
                let Effect::Emit{event:MapEvent::Place{slot:0,place,..},..}=effect else{panic!("expected slot zero")};
                let current:Vec<_>=place.sections.iter().map(|e|e.id.clone()).collect();
                let surviving:Vec<_>=previous.iter().filter(|id|current.contains(id)).collect();
                let observed:Vec<_>=current.iter().filter(|id|previous.contains(id)).collect();
                prop_assert_eq!(surviving,observed);
                let mut distinct=BTreeSet::new();
                for e in &place.sections{
                    if let Some(prior)=ids.insert(e.label.clone(),e.id.clone()){prop_assert_eq!(&prior,&e.id);}
                    for item in std::iter::once(e).chain(&e.children){prop_assert!(distinct.insert(item.id.clone()));}
                }
                previous=current;
            }
        }
    }
}
