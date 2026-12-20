//! What a search found, told the way a person would: first the thing itself,
//! then what there is to see about it. Pure: the same results and the same
//! pages always tell the same story.

mod about;
mod goods;
mod media;
mod sort;
mod who;
mod words;

pub use about::price;
pub(crate) use goods::named;
pub use goods::Need;
pub use words::asked;
pub(crate) use words::head;
pub use words::{when, when_short};

use crate::{Detail, Kind, Mode, Money, Part, Picture, Subject};
use std::collections::{HashMap, HashSet};
use url::Url;

/// What the pages behind the results said about themselves. `None` is a page
/// that could not be read; a page that is missing has not answered yet.
#[derive(Clone, Default)]
pub struct Details(HashMap<Url, Option<Detail>>);

impl Details {
    pub fn insert(&mut self, url: Url, detail: Option<Detail>) {
        self.0.insert(url, detail);
    }
    pub fn get(&self, url: &Url) -> Option<&Detail> {
        self.0.get(url)?.as_ref()
    }
    pub fn answered(&self, url: &Url) -> bool {
        self.0.contains_key(url)
    }
}

pub(crate) fn shop_price(item: &crate::Item) -> Option<Money> {
    let said = item
        .text
        .as_deref()
        .filter(|_| sort::is_shop(&item.url) || goods::sells(&item.url))?;
    Some(goods::amount(said, &item.url)?.2)
}

/// One direction to look in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Topic {
    Products,
    Picks,
    Shops,
    Leaders,
    Money,
    Figures,
    Papers,
    People,
    Companies,
    Views,
    Discussions,
    Pictures,
    Videos,
    News,
    Filings,
    Related,
    /// Results that use the words for something else.
    Other,
}

impl Topic {
    pub fn name(self) -> &'static str {
        match self {
            Self::Shops => "Where to buy",
            Self::Products => "Products",
            Self::Picks => "What guides recommend",
            Self::Leaders => "Who leads it",
            Self::Money => "Funding and value",
            Self::Figures => "Over time",
            Self::Papers => "Papers",
            Self::People => "People",
            Self::Companies => "Companies",
            Self::Views => "Worth reading",
            Self::Discussions => "What people say",
            Self::Pictures => "Pictures",
            Self::Videos => "Videos",
            Self::News => "News",
            Self::Filings => "Filings",
            Self::Related => "Related",
            Self::Other => "Other meanings",
        }
    }
    /// How many are worth showing before "More".
    pub fn first(self) -> usize {
        match self {
            Self::Products => 8,
            Self::Picks | Self::Leaders => 6,
            Self::Money => 4,
            Self::Pictures | Self::News | Self::Papers | Self::Shops | Self::Filings => 5,
            Self::Views | Self::People | Self::Companies | Self::Related => 4,
            Self::Discussions | Self::Figures => 3,
            Self::Videos => 2,
            Self::Other => 0,
        }
    }
    /// Where it stands among the others when the search was for its kind: what
    /// was asked for first, the rest as it came.
    fn rank(self) -> u8 {
        match self {
            Self::Products => 0,
            Self::Picks => 1,
            Self::Shops => 2,
            Self::Leaders | Self::Figures | Self::Papers => 3,
            Self::Money => 4,
            Self::Pictures => 6,
            Self::Other => 7,
            _ => 5,
        }
    }
    /// What is read first stands beside the subject with its pictures, and
    /// what others show and say about it farther out.
    pub fn far(self) -> bool {
        matches!(
            self,
            Self::Discussions
                | Self::Videos
                | Self::News
                | Self::Filings
                | Self::Related
                | Self::Money
        )
    }
}

/// The thing the search is about.
#[derive(Clone, Default)]
pub struct About {
    pub official: bool,
    /// A named model with corroborating offers.
    pub model: bool,
    pub kind: Option<&'static str>,
    /// The result it was taken from, when there is one.
    pub id: Option<String>,
    pub name: String,
    pub url: Option<Url>,
    pub source: Option<String>,
    pub icon: Option<Url>,
    pub text: Option<String>,
    pub end: Option<String>,
    pub pictures: Vec<Picture>,
    pub facts: Vec<(String, String)>,
    pub parts: Vec<Part>,
    /// Where else it speaks for itself, such as a channel or a profile.
    pub places: Vec<Part>,
    /// Pages that may still add a picture, words or facts.
    pub waiting: bool,
    /// Who leads it, where it is a company.
    pub(crate) leaders: Vec<Entry>,
}

#[derive(Clone, Default)]
pub struct Entry {
    pub id: String,
    pub title: String,
    pub url: Option<Url>,
    pub source: Option<String>,
    pub icon: Option<Url>,
    pub text: Option<String>,
    /// The first that can be had is shown.
    pub pictures: Vec<Picture>,
    pub when: Option<String>,
    pub price: Option<Money>,
    pub stock: Option<bool>,
    /// What sets it apart from others of its kind: "Colour", "Silver".
    pub traits: Vec<(String, String)>,
    /// The same in a few words, where the name would be that of all.
    pub short: Option<String>,
    /// What to search for when it is pressed, as it has no page.
    pub asks: Option<String>,
    pub rating: Option<(u8, Option<u32>)>,
    pub seconds: Option<u32>,
    pub views: Option<String>,
    pub points: Vec<(String, f32)>,
    pub unit: Option<String>,
    /// Its page may still add a picture.
    pub waiting: bool,
}

#[derive(Clone)]
pub struct Branch {
    pub topic: Topic,
    pub entries: Vec<Entry>,
}

#[derive(Clone, Default)]
pub struct Story {
    pub about: About,
    pub branches: Vec<Branch>,
    /// Pages worth reading for more, the most wanted first.
    pub wants: Vec<Url>,
    /// What people choose by among what is for sale.
    pub needs: Vec<Need>,
    /// The search was for one kind of thing.
    special: bool,
    /// Results that now speak for the subject itself.
    taken: HashSet<String>,
}

/// The most pages read for one search.
pub const MAX_READS: usize = 12;
const ENGINE_READS: usize = 5;
/// Prices stand on the pages, so more of them are worth reading.
const SHOP_READS: usize = 18;

impl Subject {
    /// Resolve the title once when projecting a stored search, without
    /// building the map's branches or reading any pages.
    pub fn display_name(&self) -> String {
        let about = about::about(&mut sort::Sorted::new(self, &Details::default()));
        search_name(&self.request().query, &about.name)
    }
}

/// Borrow the subject's spelling only when it names the same thing.
/// A question or a filtered search keeps all the words the person typed.
pub fn search_name(query: &str, subject: &str) -> String {
    let query = query.trim();
    let title = if !subject.is_empty()
        && !query.contains(['?', '¿', '？'])
        && words::joined(query) == words::joined(subject)
    {
        subject.trim()
    } else {
        query
    };
    let Some((at, first)) = title.char_indices().find(|(_, c)| c.is_alphabetic()) else {
        return title.to_owned();
    };
    let end = at + first.len_utf8();
    if title[end..]
        .chars()
        .take_while(|c| c.is_alphanumeric())
        .any(char::is_uppercase)
    {
        return title.to_owned();
    }
    let mut name = title[..at].to_owned();
    name.extend(first.to_uppercase());
    name.push_str(&title[end..]);
    name
}

impl About {
    fn add_links(&mut self, detail: &Detail) {
        let Some(home) = self.url.as_ref().filter(|_| self.official) else {
            return;
        };
        let Some(site) = zephium_map::SiteKey::from_url(home) else {
            return;
        };
        let Some(actual) = detail.url.as_ref() else {
            return;
        };
        if actual.scheme() != "https"
            || actual.port().is_some()
            || zephium_map::SiteKey::from_url(actual).as_ref() != Some(&site)
        {
            return;
        }
        let Some(landing) = zephium_map::PlaceKey::from_url(home) else {
            return;
        };
        let Some(final_page) = zephium_map::PlaceKey::from_url(actual) else {
            return;
        };
        if (landing.tenant.is_some() || final_page.tenant.is_some()) && landing != final_page {
            return;
        }
        self.parts.extend(
            detail
                .parts
                .iter()
                .filter(|p| zephium_map::SiteKey::from_url(&p.url).as_ref() == Some(&site))
                .cloned(),
        );
        crate::detail::organize(&mut self.parts);
        for account in &detail.accounts {
            if let Some(known) = self.places.iter_mut().find(|p| p.name == account.name) {
                known.clone_from(account)
            } else {
                self.places.push(account.clone())
            }
        }
    }
}

impl Entry {
    /// An address-derived poster belongs only to its own video row.
    pub fn video_still(&self) -> Option<Picture> {
        sort::film(self.url.as_ref()?)
    }
}

impl Story {
    /// Count only visible destinations. A lone result or a small group
    /// fits beside the question without laying out a full map.
    pub fn compact(&self) -> bool {
        self.about.parts.len()
            + self.about.places.len()
            + self
                .branches
                .iter()
                .filter(|b| b.topic != Topic::Other)
                .map(|b| b.entries.len())
                .sum::<usize>()
            <= 3
    }
    pub fn topics(&self) -> impl Iterator<Item = (Topic, usize)> + '_ {
        self.branches.iter().map(|b| (b.topic, b.entries.len()))
    }

    pub fn new(subject: &Subject, details: &Details) -> Self {
        Self::with_pending(subject, details, std::iter::empty())
    }

    /// The two extra tabs share the first page's budget for reading links.
    pub fn with_pending<'a>(
        subject: &Subject,
        details: &'a Details,
        pending: impl Iterator<Item = &'a Url>,
    ) -> Self {
        // Decide what stands where from results alone, including when
        // reopening a map with cached details.
        let empty = Details::default();
        let engine = subject.engine().is_some();
        let mut sorted = sort::Sorted::new(subject, if engine { &empty } else { details });
        let mut about = about::about(&mut sorted);
        let mut branches = sorted.branches(&about);
        if about.model {
            if let Some(reading) = branches.iter_mut().find(|b| b.topic == Topic::Views) {
                reading
                    .entries
                    .sort_by_key(|e| !words::names(&e.title, &sorted.query));
            }
            branches.sort_by_key(|b| match b.topic {
                Topic::Shops => 0,
                Topic::Views => 1,
                Topic::Videos => 2,
                _ => 3,
            });
        }
        let mut wants = sorted.wants(&about, &branches);
        if engine {
            let used: HashSet<_> = details.0.keys().chain(pending).collect();
            let mut left = ENGINE_READS.saturating_sub(used.len());
            wants.retain(|url| {
                if used.contains(url) {
                    return true;
                }
                if left == 0 {
                    return false;
                }
                left -= 1;
                true
            });
            about.waiting = about.url.as_ref().is_some_and(|u| wants.contains(u));
        }
        // Nobody waits for a page that will not be read.
        for entry in branches.iter_mut().flat_map(|b| &mut b.entries) {
            entry.waiting &= entry.url.as_ref().is_some_and(|u| wants.contains(u));
        }
        let mut story = Self {
            about,
            branches,
            wants,
            needs: Vec::new(),
            special: subject.request().mode != Mode::Everything,
            taken: sorted.taken,
        };
        story.choose();
        story.model_prices();
        if engine {
            for (url, detail) in &details.0 {
                story.fill_page(url, detail.as_ref());
            }
        }
        story
    }

    /// A review or still is evidence only for the model it actually names.
    pub fn model_media(&self) -> impl Iterator<Item = (Topic, &Entry)> {
        let model = words::tokens(&self.about.name);
        [Topic::Views, Topic::Videos]
            .into_iter()
            .filter_map(|topic| self.branch(topic))
            .flat_map(|branch| branch.entries.iter().map(|e| (branch.topic, e)))
            .filter(move |(_, entry)| words::names(&entry.title, &model))
    }

    /// Candidates can be useful for identifying a subject without being safe
    /// illustrations. Only display those vouched for by a matching page.
    pub fn select_pictures(&mut self, subject: &Subject, details: &Details) {
        let request = subject.request();
        let query = words::tokens(&words::asked(&request.query, request.mode).0);
        let home = self.about.url.as_ref().filter(|_| self.about.official);
        let mut allowed = HashSet::new();
        for record in subject.hits().iter().flat_map(|hit| hit.records()) {
            let item = &record.item;
            let own = home.is_some_and(|url| {
                crate::matches_site(&item.url, url)
                    && (url.path() == "/" || sort::same(&item.url, url))
            });
            if item.kind == Kind::Video && item.picture.as_ref().is_some_and(|p| p.url == item.url)
            {
                // A captured frame belongs to this video even when its
                // title omits a word of the query.
                allowed.insert(&item.url);
            }
            if own || words::names(&item.title, &query) {
                allowed.extend(item.picture.iter().map(|p| &p.url));
                if let Some(detail) = details.get(&item.url) {
                    allowed.extend(detail.picture.iter().map(|p| &p.url));
                }
            }
        }
        let keep = |picture: &Picture| allowed.contains(&picture.url);
        self.about.pictures.retain(keep);
        for entry in self.branches.iter_mut().flat_map(|b| &mut b.entries) {
            entry.pictures.retain(keep);
        }
    }

    /// A delayed read can fill a row, never move it or add another.
    pub fn fill_page(&mut self, url: &Url, detail: Option<&Detail>) {
        if !self.wants.contains(url) {
            return;
        }
        let about = &mut self.about;
        let detail = detail.filter(|d| {
            if about.model
                && let Some(name) = &d.title
                && (about.url.as_ref() == Some(url) || sort::is_shop(url))
            {
                let model: Vec<_> = words::tokens(&about.name).into_iter().skip(1).collect();
                if !model.is_empty() && !words::names(name, &model) {
                    return false;
                }
            }
            d.url
                .as_ref()
                .is_none_or(|actual| crate::matches_site(actual, url))
        });
        if about.url.as_ref() == Some(url) {
            about.waiting = false;
            if let Some(d) = detail {
                about.add_links(d);
                if about.official && about.text.is_none() {
                    about.text = d
                        .text
                        .as_deref()
                        .or(d.lead.as_deref())
                        .map(|s| words::brief(s, 120));
                }
                if d.site.is_some() {
                    about.source = words::source(url, d.site.as_deref());
                }
                if let Some(icon) = &d.icon {
                    about.icon = Some(icon.clone());
                }
                if let Some(picture) = &d.picture {
                    about.pictures.retain(|p| p.url != picture.url);
                    about.pictures.insert(0, picture.clone());
                }
                let price = d.price.as_ref().map(|amount| {
                    let price = price(amount);
                    if about.model
                        && let Some(site) = url.host_str()
                    {
                        format!("{price} at {}", site.trim_start_matches("www."))
                    } else {
                        price
                    }
                });
                let rating = d.rating.map(|(n, _)| format!("{}.{} of 5", n / 10, n % 10));
                let date = d.published.as_deref().and_then(words::when);
                let facts = [price, rating, date]
                    .into_iter()
                    .flatten()
                    .collect::<Vec<_>>();
                if !facts.is_empty() {
                    about.end = Some(facts.join(" · "));
                }
            }
        }
        for (topic, entry) in self
            .branches
            .iter_mut()
            .filter(|b| b.topic != Topic::Pictures)
            .flat_map(|b| b.entries.iter_mut().map(|e| (b.topic, e)))
            .filter(|(_, e)| e.url.as_ref() == Some(url))
        {
            entry.waiting = false;
            if let Some(d) = detail {
                if words::clipped(&entry.title)
                    && let Some(name) = d
                        .title
                        .as_deref()
                        .filter(|name| !words::clipped(name) && !name.trim().is_empty())
                {
                    entry.title = words::title(name, url, d.site.as_deref());
                }
                // A video host's own name must not replace the channel.
                if d.site.is_some() && (topic != Topic::Videos || entry.source.is_none()) {
                    entry.source = words::source(url, d.site.as_deref());
                }
                if let Some(icon) = &d.icon {
                    entry.icon = Some(icon.clone());
                }
                entry.pictures.extend(d.picture.clone());
                entry.price = d.price.clone().or(entry.price.take());
                entry.stock = d.in_stock.or(entry.stock);
                entry.rating = d.rating.or(entry.rating);
                entry.seconds = d.seconds.or(entry.seconds);
                entry.when = d
                    .published
                    .as_deref()
                    .and_then(words::when)
                    .or(entry.when.take());
            }
        }
        self.model_prices();
    }

    fn model_prices(&mut self) {
        if !self.about.model {
            return;
        }
        let Some(shops) = self.branches.iter().find(|b| b.topic == Topic::Shops) else {
            return;
        };
        let query = words::tokens(&self.about.name);
        let matching: Vec<_> = shops
            .entries
            .iter()
            .filter(|e| words::names(&e.title, &query))
            .filter_map(|e| Some((e, e.source.as_deref().or_else(|| e.url.as_ref()?.domain())?)))
            .collect();
        // Keep alternatives when the maker's or the first seller's image
        // is inaccessible. Reads try one candidate at a time.
        for picture in matching.iter().flat_map(|(e, _)| &e.pictures) {
            if !self.about.pictures.iter().any(|p| p.url == picture.url) {
                self.about.pictures.push(picture.clone());
            }
        }
        let rating = matching.iter().find_map(|(e, shop)| {
            let (n, _) = e.rating?;
            Some(format!("{}.{} of 5 · {shop}", n / 10, n % 10))
        });
        let mut offers: Vec<_> = matching
            .iter()
            .filter_map(|&(entry, shop)| {
                let cost = entry.price.as_ref()?;
                let number = cost.amount.parse::<f64>().ok()?;
                (number.is_finite() && number > 0.).then_some((number, cost, shop))
            })
            .collect();
        self.about.facts.retain(|(name, _)| {
            !matches!(
                name.as_str(),
                "Price" | "Sold by" | "From" | "Sold at" | "Rated"
            )
        });
        if let Some(&(_, first, _)) = offers.first() {
            // Compare only prices in the leading offer's currency.
            offers.retain(|(_, cost, _)| cost.currency == first.currency);
            offers.sort_by(|a, b| a.0.total_cmp(&b.0));
            if let (Some(&(low, a, seller)), Some(&(high, b, last))) =
                (offers.first(), offers.last())
            {
                let (range, shops) = if high > low {
                    (
                        format!("{} – {}", price(a), price(b)),
                        format!("{seller}, {last}"),
                    )
                } else {
                    (price(a), seller.to_owned())
                };
                self.about.facts.push(("Price".into(), range));
                self.about.facts.push(("Sold by".into(), shops));
            }
        } else if !matching.is_empty() {
            let sellers = matching
                .iter()
                .map(|(_, seller)| *seller)
                .take(3)
                .collect::<Vec<_>>();
            self.about
                .facts
                .push(("Sold by".into(), sellers.join(", ")));
        }
        if let Some(value) = rating
            && !self
                .about
                .end
                .as_deref()
                .is_some_and(|s| s.contains(" of 5"))
        {
            self.about.facts.push(("Rated".into(), value));
        }
    }

    /// What is for sale and what differs among it.
    fn choose(&mut self) {
        let goods = |b: &&Branch| b.topic == Topic::Products;
        let goods: Vec<&Entry> = self
            .branches
            .iter()
            .filter(goods)
            .flat_map(|b| &b.entries)
            .collect();
        self.needs = goods::needs(&goods);
    }

    pub fn branch(&self, topic: Topic) -> Option<&Branch> {
        self.branches.iter().find(|b| b.topic == topic)
    }

    pub fn entry(&self, id: &str) -> Option<&Entry> {
        self.branches
            .iter()
            .flat_map(|b| &b.entries)
            .find(|e| e.id == id)
    }

    /// Keeps everything that was already shown in its place: what is new goes
    /// after it, and nothing changes its topic.
    pub fn follow(&mut self, before: &Story) {
        let mut branches: Vec<Branch> = Vec::new();
        for old in &before.branches {
            let mut entries = Vec::new();
            // What the subject took since is not shown beside it as well.
            for was in old.entries.iter().filter(|e| !self.taken.contains(&e.id)) {
                let now = self.branches.iter_mut().find_map(|b| {
                    let at = b.entries.iter().position(|e| e.id == was.id)?;
                    Some(b.entries.remove(at))
                });
                // Nothing more comes for what is no longer told.
                entries.push(now.unwrap_or_else(|| Entry {
                    waiting: false,
                    ..was.clone()
                }));
            }
            if !entries.is_empty() {
                branches.push(Branch {
                    topic: old.topic,
                    entries,
                });
            }
        }
        for new in std::mem::take(&mut self.branches) {
            if new.entries.is_empty() {
                continue;
            }
            match branches.iter_mut().find(|b| b.topic == new.topic) {
                Some(branch) => branch.entries.extend(new.entries),
                None => branches.push(new),
            }
        }
        // What there is to read comes first, however late it came in.
        branches.sort_by_key(|b| match b.topic {
            Topic::Other => 7,
            Topic::Pictures => 6,
            topic if self.special => topic.rank(),
            _ => 0,
        });
        // The cheapest first, once every price that can come is there.
        for branch in &mut branches {
            let sold = matches!(branch.topic, Topic::Products | Topic::Shops);
            if sold && !branch.entries.iter().any(|e| e.waiting) {
                let cost = |e: &Entry| {
                    let amount = e.price.as_ref().and_then(|p| p.amount.parse::<f64>().ok());
                    amount.unwrap_or(f64::MAX)
                };
                branch.entries.sort_by(|a, b| cost(a).total_cmp(&cost(b)));
            }
        }
        self.branches = branches;
        self.choose();
    }

    /// The prices a budget can run between, when there are enough to choose by.
    pub fn prices(&self) -> Option<(f32, f32, String)> {
        let mut prices = self
            .branches
            .iter()
            .flat_map(|b| &b.entries)
            .filter_map(|e| e.price.as_ref());
        let first = prices.next()?;
        let mut low = first.amount.parse::<f32>().ok()?;
        let mut high = low;
        let mut count = 1;
        for price in prices.filter(|p| p.currency == first.currency) {
            let Ok(amount) = price.amount.parse::<f32>() else {
                continue;
            };
            low = low.min(amount);
            high = high.max(amount);
            count += 1;
        }
        (count >= 3 && high > low).then(|| (low, high, first.currency.clone()))
    }
}

/// Whether a search still waits for a part of this kind.
pub(crate) fn pending(subject: &Subject, kind: Kind) -> bool {
    subject.cost().is_none()
        && subject.expected().contains(&kind)
        && !subject.failures().contains_key(&kind)
        && !subject
            .hits()
            .iter()
            .flat_map(|h| h.records())
            .any(|r| r.part == kind)
}

pub(crate) fn shopping(subject: &Subject) -> bool {
    subject.request().mode == Mode::Shopping
}

#[cfg(test)]
mod tests {
    use super::*;

    fn told(id: &str) -> Story {
        let entry = Entry {
            id: id.into(),
            waiting: true,
            ..Default::default()
        };
        Story {
            branches: vec![Branch {
                topic: Topic::Views,
                entries: vec![entry],
            }],
            ..Default::default()
        }
    }

    #[test]
    fn nothing_waits_once_it_is_no_longer_told() {
        let before = told("article");
        let mut gone = Story::default();
        gone.follow(&before);
        assert!(!gone.entry("article").unwrap().waiting);

        let mut taken = Story {
            taken: HashSet::from(["article".to_owned()]),
            ..Default::default()
        };
        taken.follow(&before);
        assert!(taken.branches.is_empty());
    }
}
