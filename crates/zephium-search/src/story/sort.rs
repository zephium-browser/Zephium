//! Puts every result where it belongs: the subject's own pages aside, the
//! rest under what there is to see in them.

use super::words::{self, forwards, host, joined, label, names, tokens};
use super::{goods, pending, shopping, who, About, Branch, Details, Entry, Topic};
use super::{MAX_READS, SHOP_READS};
use crate::{Evidence, Hit, Item, Kind, Mode, Picture, Role, Subject, Value};
use std::collections::{HashMap, HashSet};
use url::Url;

/// Shops people know by name. Others are known by a price on the page.
const SHOPS: [&str; 34] = [
    "amazon",
    "walmart",
    "bestbuy",
    "target",
    "ebay",
    "newegg",
    "crutchfield",
    "bhphotovideo",
    "costco",
    "microcenter",
    "adorama",
    "etsy",
    "aliexpress",
    "mediamarkt",
    "saturn",
    "currys",
    "argos",
    "otto",
    "zalando",
    "ikea",
    "homedepot",
    "lowes",
    "wayfair",
    "macys",
    "nordstrom",
    "rei",
    "jbhifi",
    "fnac",
    "coolblue",
    "bol",
    "alza",
    "allegro",
    "rozetka",
    "kaufland",
];

const TALK: [&str; 8] = [
    "reddit.com",
    "news.ycombinator.com",
    "stackoverflow.com",
    "stackexchange.com",
    "quora.com",
    "lobste.rs",
    "lemmy.world",
    "superuser.com",
];

pub(super) fn is_shop(url: &Url) -> bool {
    SHOPS.contains(&label(url))
}

pub(super) fn is_talk(url: &Url) -> bool {
    let host = host(url);
    TALK.iter()
        .any(|t| host == *t || host.strip_suffix(t).is_some_and(|h| h.ends_with('.')))
        || ["forum.", "forums.", "community.", "discuss."]
            .iter()
            .any(|p| host.starts_with(p))
        || url
            .path_segments()
            .into_iter()
            .flatten()
            .any(|part| matches!(part, "forum" | "forums" | "threads" | "discussions"))
}

/// The film a page plays, if that is what it is for.
pub(super) fn film(url: &Url) -> Option<Picture> {
    let still = zephium_map::glance::video_still(url)?.picture?;
    Some(Picture {
        url: still,
        width: Some(480),
        height: Some(360),
        shape: None,
    })
}

pub(super) fn is_film(url: &Url) -> bool {
    film(url).is_some()
        || host(url) == "vimeo.com"
            && url
                .path()
                .trim_matches('/')
                .bytes()
                .all(|b| b.is_ascii_digit())
            && url.path().len() > 4
}

/// Where someone speaks for themselves: a profile, a channel.
fn place(url: &Url) -> Option<&'static str> {
    let path: Vec<&str> = url
        .path_segments()
        .map(|s| s.filter(|s| !s.is_empty()).collect())
        .unwrap_or_default();
    Some(match (host(url), path.as_slice()) {
        ("github.com", [_]) | ("github.com", [_, _]) => "GitHub",
        ("youtube.com", [name]) if name.starts_with('@') => "YouTube",
        ("youtube.com", ["c" | "channel" | "user", _]) => "YouTube",
        ("linkedin.com", ["company" | "in" | "school", _]) => "LinkedIn",
        ("x.com" | "twitter.com", [_]) => "X",
        ("instagram.com", [_]) => "Instagram",
        ("facebook.com", [_]) => "Facebook",
        ("tiktok.com", [name]) if name.starts_with('@') => "TikTok",
        ("discord.gg" | "discord.com", _) => "Discord",
        ("bsky.app", ["profile", _]) => "Bluesky",
        ("apps.apple.com", _) => "App Store",
        ("play.google.com", _) => "Google Play",
        ("apps.microsoft.com", _) => "Microsoft Store",
        ("chromewebstore.google.com", _) => "Chrome Web Store",
        _ => return None,
    })
}

/// A page that only lists other pages.
pub(super) fn is_listing(url: &Url) -> bool {
    let first = url
        .path_segments()
        .and_then(|mut s| s.next())
        .unwrap_or_default();
    matches!(
        first,
        "topics" | "tag" | "tags" | "search" | "category" | "s"
    ) || url.path().ends_with("/s")
        || url
            .query_pairs()
            .any(|(k, _)| matches!(&*k, "q" | "k" | "keywords"))
        || host(url).starts_with("maps.")
}

pub(super) struct Sorted<'a> {
    pub subject: &'a Subject,
    pub details: &'a Details,
    pub query: Vec<String>,
    /// Every result that is a page, best first, those off the subject left out.
    pub pages: Vec<&'a Hit>,
    /// Results about something else that shares the words.
    pub others: Vec<&'a Hit>,
    pub images: Vec<&'a Hit>,
    ambiguous: bool,
    /// Pages the subject itself took.
    pub taken: HashSet<String>,
}

fn dictionary(url: &Url) -> bool {
    let host = host(url);
    host.starts_with("dictionary.")
        || matches!(label(url), "merriam-webster" | "dictionary" | "wiktionary")
}

fn speaks(item: &Item, query: &[String]) -> bool {
    names(&item.title, query)
        || names(item.url.as_str(), query)
        || item.text.as_deref().is_some_and(|t| names(t, query))
}

impl<'a> Sorted<'a> {
    pub fn new(subject: &'a Subject, details: &'a Details) -> Self {
        let request = subject.request();
        let query = tokens(&words::asked(&request.query, request.mode).0);
        let of = |kind: fn(Kind) -> bool| {
            subject
                .hits()
                .iter()
                .filter(move |h| kind(h.first.item.kind))
        };
        let mut images: Vec<&Hit> = of(|k| k == Kind::Image)
            .filter(|h| h.first.item.picture.is_some())
            .collect();
        let web: Vec<&Hit> = of(|k| k == Kind::Web).collect();
        let mut taken = HashSet::new();
        if request.mode == Mode::Everything && request.parts.is_empty() {
            let consensus = super::media::Consensus::from(&web, &query);
            for hit in subject.hits() {
                let item = &hit.first.item;
                if !consensus.accepts(item) {
                    taken.insert(item.id.clone());
                }
            }
            images.retain(|h| !taken.contains(&h.first.item.id));
        }
        let on = web.iter().filter(|h| speaks(&h.first.item, &query)).count();
        let seen = images
            .iter()
            .filter(|h| speaks(&h.first.item, &query))
            .count();
        // The words were read as something else when no page says them but the
        // pictures' pages do. Then those pages are what was searched for.
        let astray = subject.engine().is_none()
            && query.len() <= 4
            && !web.is_empty()
            && on == 0
            && seen >= 2;
        let mut pages = Vec::new();
        let mut others = Vec::new();
        if astray {
            let mut hosts = HashSet::new();
            pages.extend(
                images
                    .iter()
                    .copied()
                    .filter(|h| hosts.insert(h.first.item.url.as_str())),
            );
            others = web;
        } else {
            pages = web;
        }
        Self {
            subject,
            details,
            query,
            pages,
            others,
            images,
            ambiguous: false,
            taken,
        }
    }

    pub fn looking(&self) -> bool {
        pending(self.subject, Kind::Web)
    }

    pub fn official(&self, hit: &Hit) -> bool {
        matches!(
            self.subject.recognition(hit),
            Some((
                Role::Official,
                Evidence::Catalog | Evidence::EntityLink | Evidence::Domain { .. }
            ))
        )
    }

    pub fn source(&self, item: &Item) -> Option<String> {
        if crate::is_result_redirect(&item.url) {
            let name = &item.site.name;
            let line = item.facts.iter().find_map(|fact| match &fact.value {
                crate::Value::Text(s) if fact.name == "address" => Some(s),
                _ => None,
            });
            return Some(match line {
                Some(s) if name == "Web result" || s == name => s.clone(),
                Some(s) => format!("{name} · {s}"),
                None => name.clone(),
            });
        }
        let detail = self.details.get(&item.url);
        let said = detail.and_then(|d| d.site.as_deref()).or_else(|| {
            Some(item.site.name.as_str()).filter(|s| !s.contains('.') || s.contains(' '))
        });
        words::source(self.really(item), said)
    }

    /// An address that only forwards does not say whose story it is, but the
    /// same story may have been found at its own.
    fn really<'b>(&'b self, item: &'b Item) -> &'b Url {
        if !forwards(&item.url) {
            return &item.url;
        }
        let told = joined(&item.title);
        let all = self.subject.hits().iter().flat_map(Hit::records);
        all.map(|r| &r.item)
            .find(|i| !forwards(&i.url) && told.len() > 20 && joined(&i.title).starts_with(&told))
            .map_or(&item.url, |i| &i.url)
    }

    /// Pictures the search itself found on the page at `url`.
    pub fn pictures_of<'b>(&'b self, url: &'b Url) -> impl Iterator<Item = Picture> + 'b {
        self.images
            .iter()
            .filter(move |h| same(&h.first.item.url, url))
            .filter_map(|h| h.first.item.picture.clone())
    }

    /// Whether most of what was found sells one thing.
    pub fn is_product(&self) -> bool {
        let shops = self
            .pages
            .iter()
            .filter(|h| is_shop(&h.first.item.url))
            .count();
        shops >= 3 && shops * 2 >= self.pages.len().min(10)
    }

    pub(super) fn entry(&self, hit: &Hit) -> Entry {
        let item = &hit.first.item;
        let detail = self.details.get(&item.url);
        let source = self.source(item);
        let mut pictures: Vec<Picture> = hit
            .records()
            .filter_map(|r| r.item.picture.clone())
            .collect();
        if item.kind != Kind::Image {
            pictures.extend(self.pictures_of(&item.url));
            // A site's mark says nothing about the page.
            let mark = |p: &Picture| {
                let file = p.url.path().rsplit('/').next().unwrap_or_default();
                let file = file.to_lowercase();
                ["logo", "icon", "avatar", "placeholder"]
                    .iter()
                    .any(|w| file.contains(w))
            };
            let own = detail.and_then(|d| d.picture.clone());
            pictures.extend(own.filter(|p| !mark(p)));
            // A thumbnail of unknown size only stands in once nothing better
            // can come.
            let waiting = !self.details.answered(&item.url);
            pictures.retain(|p| p.width.is_some() || !waiting || self.subject.engine().is_some());
            pictures.sort_by_key(|p| host(&p.url).ends_with("gstatic.com"));
        }
        let text = item
            .text
            .as_deref()
            .or(detail.and_then(|d| d.text.as_deref()))
            .map(|t| words::brief(t, 150));
        let facts = hit.records().flat_map(|r| &r.item.facts);
        let mut entry = Entry {
            id: item.id.clone(),
            title: words::title(&item.title, &item.url, source.as_deref()),
            url: Some(item.url.clone()),
            icon: item
                .site
                .icon
                .clone()
                .or_else(|| detail.and_then(|d| d.icon.clone())),
            source,
            text,
            pictures,
            when: item
                .published
                .as_deref()
                .or(detail.and_then(|d| d.published.as_deref()))
                .and_then(words::when),
            price: hit
                .price()
                .map(|(p, _)| p.clone())
                .or_else(|| detail.and_then(|d| d.price.clone()))
                .or_else(|| super::shop_price(item)),
            stock: detail.and_then(|d| d.in_stock),
            rating: detail.and_then(|d| d.rating),
            seconds: detail.and_then(|d| d.seconds),
            waiting: !forwards(&item.url) && !self.details.answered(&item.url),
            ..Default::default()
        };
        for fact in facts {
            let name = fact.name.to_lowercase();
            match &fact.value {
                Value::Series { points } => {
                    entry.points = points
                        .iter()
                        .filter_map(|(date, v)| Some((date.clone(), v.parse().ok()?)))
                        .collect();
                    entry.unit.clone_from(&fact.unit);
                }
                Value::Text(t) if matches!(name.as_str(), "length" | "duration") => {
                    entry.seconds = entry.seconds.or_else(|| clock(t));
                }
                Value::Text(t) if name == "views" => entry.views = Some(t.clone()),
                Value::Number(n) if name == "rating" => {
                    entry.rating = entry.rating.or_else(|| {
                        let of_five = n.as_f64().filter(|n| (0. ..=5.).contains(n))?;
                        Some(((of_five * 10.).round() as u8, None))
                    });
                }
                _ => {}
            }
        }
        entry
    }

    fn topic(&self, item: &Item) -> Topic {
        match item.kind {
            Kind::Video => Topic::Videos,
            Kind::News => Topic::News,
            Kind::Discussion => Topic::Discussions,
            Kind::Product => Topic::Products,
            Kind::Offer => Topic::Shops,
            Kind::Organization => Topic::Companies,
            Kind::Person => Topic::People,
            Kind::Paper => Topic::Papers,
            Kind::Filing => Topic::Filings,
            Kind::Series => Topic::Figures,
            Kind::Web | Kind::Place | Kind::Image => {
                let priced = self
                    .details
                    .get(&item.url)
                    .is_some_and(|d| d.price.is_some());
                if is_film(&item.url) {
                    Topic::Videos
                } else if is_talk(&item.url) {
                    Topic::Discussions
                } else if is_shop(&item.url)
                    || (self.is_product() || shopping(self.subject))
                        && (priced || goods::sells(&item.url))
                {
                    Topic::Shops
                } else {
                    Topic::Views
                }
            }
        }
    }

    pub fn branches(&self, about: &About) -> Vec<Branch> {
        let mut order: Vec<Topic> = Vec::new();
        let mut by: HashMap<Topic, Vec<Entry>> = HashMap::new();
        let mut titles = HashSet::new();
        let mut put = |topic: Topic, entry: Entry| {
            // Shops often use identical product titles.
            let known = if entry.url.as_ref().is_some_and(crate::is_result_redirect)
                || matches!(topic, Topic::Pictures | Topic::Shops | Topic::Videos)
            {
                entry.id.clone()
            } else {
                joined(&entry.title)
            };
            if known.is_empty() || !titles.insert(known) {
                return;
            }
            if !by.contains_key(&topic) {
                order.push(topic);
            }
            by.entry(topic).or_default().push(entry);
        };
        // Pages the pictures lead to take the place of the pages found.
        let stand_in = self
            .pages
            .first()
            .is_some_and(|h| h.first.item.kind == Kind::Image);
        let in_order = self.subject.hits().iter().filter(|h| {
            !matches!(h.first.item.kind, Kind::Web | Kind::Image) || {
                h.first.item.kind == Kind::Web && !stand_in
            }
        });
        let stand_ins = self.pages.iter().copied().filter(|_| stand_in);
        for hit in stand_ins.chain(in_order) {
            let item = &hit.first.item;
            if self.taken.contains(&item.id)
                || about.places.iter().any(|p| p.url == item.url)
                || item.kind == Kind::Web
                    && is_listing(&item.url)
                    && !is_shop(&item.url)
                    && !is_talk(&item.url)
                || item.kind == Kind::Image && is_listing(&item.url)
            {
                continue;
            }
            let mut entry = self.entry(hit);
            let mut topic = self.topic(item);
            if self.other_meaning(about, item) {
                entry.pictures.clear();
                entry.waiting = false;
                put(Topic::Other, entry);
                continue;
            }
            if matches!(self.mode(), Mode::Companies)
                && matches!(topic, Topic::News | Topic::Views)
                && who::money(&item.title)
            {
                topic = Topic::Money;
            }
            // Where people say what they do, it stands under their name.
            if matches!(self.mode(), Mode::Companies | Mode::People)
                && place(&item.url) == Some("LinkedIn")
                && item.url.path().starts_with("/in/")
            {
                let title = words::title(&item.title, &item.url, None);
                let name = words::head(&title);
                entry.text = who::role(&title, name);
                entry.title = name.to_owned();
                entry.waiting = false;
                topic = Topic::People;
            }
            // What is for sale is gathered with the rest of it below.
            if shopping(self.subject) && matches!(topic, Topic::Products) {
                continue;
            }
            match topic {
                Topic::Discussions => {
                    let said = item
                        .text
                        .as_deref()
                        .and_then(|t| words::remark(t, &self.query));
                    entry.text = said;
                    entry.waiting = false;
                    if item.kind == Kind::Image {
                        entry.id = format!("page-{}", item.id);
                    }
                    put(topic, entry);
                    continue;
                }
                Topic::News | Topic::Money => {
                    if words::junk(&entry.title) {
                        continue;
                    }
                    entry.waiting = false;
                }
                Topic::Videos if self.subject.engine().is_none() => {
                    entry.pictures.extend(film(&item.url));
                }
                // A shop's words are the same everywhere; the name is enough.
                Topic::Shops => entry.text = None,
                _ => {}
            }
            if item.kind == Kind::Image {
                // The same result may also hang among the pictures.
                entry.id = format!("page-{}", item.id);
                entry.text = self
                    .details
                    .get(&item.url)
                    .and_then(|d| d.text.as_deref())
                    .map(|t| words::brief(t, 150));
            }
            put(topic, entry);
        }
        let mut goods = Vec::new();
        if shopping(self.subject) {
            goods = self.goods();
            // With something to choose from, a guide's word is for reading.
            if goods.len() < 4 {
                for pick in self.picks() {
                    put(Topic::Picks, pick);
                }
            }
            // One thing is not a choice.
            if goods.len() >= 2 {
                for entry in &goods {
                    put(Topic::Products, entry.clone());
                }
            }
        }
        if self.mode() == Mode::Companies {
            for leader in &about.leaders {
                put(Topic::Leaders, leader.clone());
            }
        }
        for hit in &self.others {
            let mut entry = self.entry(hit);
            entry.pictures.clear();
            entry.waiting = false;
            put(Topic::Other, entry);
        }
        let sold: HashSet<&Url> = goods.iter().filter_map(|e| e.url.as_ref()).collect();
        for entry in self.mosaic(about) {
            if entry.url.as_ref().is_some_and(|u| sold.contains(u)) {
                continue;
            }
            put(Topic::Pictures, entry);
        }
        if let Some(entity) = self.subject.entity() {
            for related in &entity.related {
                put(
                    Topic::Related,
                    Entry {
                        id: format!("related-{}", related.id),
                        title: related.name.clone(),
                        text: Some(related.why.clone()),
                        pictures: related.picture.clone().into_iter().collect(),
                        ..Default::default()
                    },
                );
            }
        }
        // A picture that already stands beside its page is not shown again.
        let beside: HashSet<Url> = by
            .get(&Topic::Views)
            .into_iter()
            .flat_map(|v| v.iter().take(Topic::Views.first()))
            .filter_map(|e| Some(e.pictures.first()?.url.clone()))
            .collect();
        if let Some(pictures) = by.get_mut(&Topic::Pictures) {
            pictures.retain(|e| !e.pictures.iter().any(|p| beside.contains(&p.url)));
        }
        // Those that speak of the subject by name come first, and a story
        // whose paper is known before one whose paper is not.
        if let Some(news) = by.get_mut(&Topic::News) {
            news.sort_by_key(|e| (!names(&e.title, &self.query), e.source.is_none()));
        }
        if let Some(shops) = by.get_mut(&Topic::Shops) {
            *shops = self.shops(&goods, std::mem::take(shops));
            shops.sort_by_key(|e| e.price.is_none());
        } else if goods.iter().any(|e| e.price.is_some()) {
            let shops = self.shops(&goods, Vec::new());
            if shops.len() >= 2 {
                order.push(Topic::Shops);
                by.insert(Topic::Shops, shops);
            }
        }
        order
            .into_iter()
            .filter_map(|topic| {
                let entries = by.remove(&topic).filter(|e| !e.is_empty())?;
                Some(Branch { topic, entries })
            })
            .collect()
    }

    pub(super) fn separate_images(&mut self, about: &About) {
        if !about.official {
            return;
        }
        // When an ordinary word also names an app, a picture or a
        // reference article needs more evidence than the word alone.
        self.ambiguous = self.query.len() == 1
            && about.kind.is_some()
            && self.pages.iter().any(|h| dictionary(&h.first.item.url));
        let mut images = std::mem::take(&mut self.images);
        images.retain(|hit| {
            if self.other_meaning(about, &hit.first.item) {
                self.others.push(hit);
                false
            } else {
                true
            }
        });
        self.images = images;
    }

    fn other_meaning(&self, about: &About, item: &Item) -> bool {
        if !about.official
            || about
                .url
                .as_ref()
                .is_some_and(|u| crate::matches_site(&item.url, u))
        {
            return false;
        }
        let host = host(&item.url);
        let title = item.title.to_lowercase();
        if about.model
            && (is_shop(&item.url) || matches!(item.kind, Kind::Image | Kind::Video))
            && title.chars().any(|c| c.is_ascii_digit())
            && !names(&title, &self.query)
        {
            return true;
        }
        if about.kind.is_none() {
            return false;
        }
        if dictionary(&item.url)
            || [
                "definition & meaning",
                "dictionary",
                "english meaning",
                " (band)",
                " (group)",
            ]
            .iter()
            .any(|p| title.contains(p))
        {
            return true;
        }
        let software = about.kind.is_some_and(|kind| {
            kind.contains("software") || kind.contains("platform") || kind.contains("service")
        });
        if !software {
            return false;
        }
        let text = item.text.as_deref().unwrap_or_default().to_lowercase();
        if [
            "algebra",
            "equation",
            "polynomial",
            "regression",
            "mathematics",
            "linear function",
            "pop group",
        ]
        .iter()
        .any(|w| title.contains(w) || text.contains(w))
        {
            return true;
        }
        if self.ambiguous
            && (matches!(item.kind, Kind::Image | Kind::Video)
                || host.ends_with(".wikipedia.org")
                || label(&item.url).starts_with(&self.query[0]))
        {
            return ![
                "software",
                "app",
                "project",
                "issue",
                "workspace",
                "workflow",
                "product development",
                "integration",
                "tutorial",
                "team",
                "roadmap",
                "sprint",
                "bug tracking",
            ]
            .iter()
            .any(|w| title.contains(w) || text.contains(w));
        }
        self.query.len() == 1
            && joined(label(&item.url)) == self.query[0]
            && about.url.as_ref().is_some_and(|home| {
                zephium_map::SiteKey::from_url(home) != zephium_map::SiteKey::from_url(&item.url)
            })
    }

    /// Pictures with something to see: large enough, not the subject's own
    /// again, and no more than two from one page.
    fn mosaic(&self, about: &About) -> Vec<Entry> {
        let mut pages: HashMap<&str, usize> = HashMap::new();
        let shown = about.pictures.first().map(|p| &p.url);
        let mark = |item: &Item| {
            item.title
                .split(|c: char| !c.is_alphanumeric())
                .any(|word| {
                    ["logo", "logos", "icon", "wordmark", "logotype"]
                        .iter()
                        .any(|w| word.eq_ignore_ascii_case(w))
                })
                || item
                    .picture
                    .as_ref()
                    .is_some_and(|p| p.url.path().to_lowercase().contains("logo"))
        };
        let mut logo = shown.is_some_and(|url| {
            url.path().to_lowercase().contains("logo")
                || self.images.iter().any(|hit| {
                    let item = &hit.first.item;
                    item.picture.as_ref().is_some_and(|p| &p.url == url) && mark(item)
                })
        });
        let mut all: Vec<Entry> = self
            .images
            .iter()
            .filter(|h| {
                let picture = h.first.item.picture.as_ref();
                let large = picture.is_some_and(|p| {
                    p.width.is_none_or(|w| w >= 240) && p.height.is_none_or(|h| h >= 160)
                });
                large && picture.map(|p| &p.url) != shown
            })
            .filter(|h| {
                if mark(&h.first.item) && std::mem::replace(&mut logo, true) {
                    return false;
                }
                let from = pages.entry(h.first.item.url.as_str()).or_default();
                *from += 1;
                *from <= 2
            })
            .map(|h| Entry {
                waiting: false,
                ..self.entry(h)
            })
            .collect();
        // Those of the thing itself first.
        all.sort_by_key(|e: &Entry| !names(&e.title, &self.query));
        all
    }

    /// What is worth reading, the subject first.
    pub fn wants(&self, about: &About, branches: &[Branch]) -> Vec<Url> {
        let mut wants: Vec<Url> = Vec::new();
        let engine = self.subject.engine().is_some();
        let most = if engine {
            super::ENGINE_READS
        } else if shopping(self.subject) {
            SHOP_READS
        } else {
            MAX_READS
        };
        let mut want = |url: &Url| {
            if !forwards(url) && !wants.contains(url) && wants.len() < most {
                wants.push(url.clone());
            }
        };
        for hit in &self.pages {
            if !engine && self.taken.contains(&hit.first.item.id) {
                want(&hit.first.item.url);
            }
        }
        about.url.iter().for_each(&mut want);
        for topic in [
            Topic::Products,
            Topic::Shops,
            Topic::Views,
            Topic::Videos,
            Topic::Money,
        ] {
            if engine && topic == Topic::Videos {
                continue;
            }
            let Some(branch) = branches.iter().find(|b| b.topic == topic) else {
                continue;
            };
            let shown = if engine && branch.entries.len() > topic.first() + 1 {
                topic.first()
            } else {
                topic.first() + 1
            };
            for entry in branch.entries.iter().take(shown) {
                entry.url.iter().for_each(&mut want);
            }
        }
        wants
    }

    pub fn mode(&self) -> Mode {
        self.subject.request().mode
    }
}

/// "12:34" or "1:02:03", in seconds.
fn clock(text: &str) -> Option<u32> {
    let mut seconds = 0u32;
    let mut parts = 0;
    for part in text.trim().split(':') {
        let value = part.parse::<u32>().ok()?;
        if !part.bytes().all(|b| b.is_ascii_digit())
            || value >= 1000
            || parts > 0 && (part.len() != 2 || value >= 60)
        {
            return None;
        }
        seconds = seconds.checked_mul(60)?.checked_add(value)?;
        parts += 1;
    }
    (2..=3).contains(&parts).then_some(seconds)
}

/// The same page, whatever was added to its address to count visitors.
pub(super) fn same(a: &Url, b: &Url) -> bool {
    host(a) == host(b) && a.path().trim_end_matches('/') == b.path().trim_end_matches('/')
}
