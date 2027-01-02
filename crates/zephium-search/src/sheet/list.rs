//! Where a list is what was asked for: places near by, flights between two
//! towns. It stands before every page about it.

use std::sync::LazyLock;

use regex::Regex;

use super::pair::money;
use super::*;
use crate::answers::{Flights, Place, Translation, Ware};
use crate::part::Part;
use crate::Person;

/// The most that whoever asks wants to pay: "under $300".
fn budget(query: &str) -> Option<(f32, Option<&'static str>)> {
    static MOST: LazyLock<Regex> = LazyLock::new(|| {
        let words = "under|below|max|up to|less than|cheaper than|unter|bis|do|poniżej|moins de";
        Regex::new(&format!(
            r"(?i)\b(?:{words}) ([$€£]?)([0-9]{{2,6}})\b ?(\S*)"
        ))
        .expect("a pattern")
    });
    let found = MOST.captures(query)?;
    let told = money(&format!("{}{}", &found[1], &found[2]));
    let told = told.or_else(|| money(&format!("{} {}", &found[2], &found[3])));
    Some((found[2].parse().ok()?, told.map(|(_, kind)| kind)))
}

/// The words in the other language, and what else those are said for.
pub(super) fn translated(t: &Translation) -> Said {
    let bare = |raw: &str| joined(raw.trim_end_matches(['!', '.', '?']));
    let asked = crate::words::capital(t.asked.as_deref().unwrap_or_default());
    let means = t
        .others
        .iter()
        .find(|(said, _)| bare(said) == bare(&t.said));
    let means = means.map(|(_, means)| means.split(',').map(|one| one.trim().to_lowercase()));
    let means = means.into_iter().flatten();
    let means = means.map(|one| one.trim_end_matches(['!', '.', '?']).to_owned());
    let also: Vec<String> = means
        .filter(|one| !one.is_empty() && bare(one) != bare(&asked))
        .take(3)
        .collect();
    let also = (!also.is_empty()).then(|| format!("Also means {}", also.join(", ")));
    let note = [t.sound.clone(), t.language.clone(), also];
    Said {
        asked,
        said: t.said.clone(),
        note: note.into_iter().flatten().collect::<Vec<_>>().join(" · "),
        ..Said::default()
    }
}

pub(crate) fn row(id: String, url: Url, title: String) -> Page {
    Page {
        door: None,
        id,
        at: Some(url.clone()),
        url,
        title,
        site: String::new(),
        by: None,
        icon: None,
        text: None,
        when: None,
        price: None,
        rating: None,
        offers: None,
        picture: None,
        good: Good::default(),
        hours: None,
        passing: None,
        open: None,
        ask: None,
        is_story: false,
    }
}

impl Sheet {
    pub(super) fn list_flights(&mut self, flights: &Flights) {
        self.days = flights.there.map(|there| (there, flights.back));
        self.list = flights
            .all
            .iter()
            .enumerate()
            .map(|(i, flight)| {
                let time = flight.time.as_ref().map(|time| format!("from {time}"));
                let told = [flight.stops.clone(), time].into_iter().flatten();
                Page {
                    site: flight.site.clone().unwrap_or("Google Flights".into()),
                    icon: flight.logo.clone(),
                    text: Some(told.collect::<Vec<_>>().join(", ")).filter(|told| !told.is_empty()),
                    price: Some(format!("from {}", flight.price)),
                    ..row(
                        format!("flight-{i}"),
                        flight.url.clone(),
                        flight.airline.clone(),
                    )
                }
            })
            .collect();
    }

    pub(super) fn list_places(&mut self, places: &[Place]) {
        self.near = places.first().cloned();
        self.list = places
            .iter()
            .enumerate()
            .map(|(i, place)| {
                let told = [&place.kind, &place.costs, &place.street];
                let told: Vec<String> = told.into_iter().flatten().cloned().collect();
                let raters = place.raters.as_deref().unwrap_or_default();
                Page {
                    at: None,
                    text: Some(told.join(" · ")).filter(|told| !told.is_empty()),
                    rating: place
                        .rating
                        .clone()
                        .map(|value| (value, good::votes(raters))),
                    picture: place.picture.as_ref().map(picture),
                    passing: place.open.clone(),
                    ask: Some(place.words.clone()),
                    ..row(format!("place-{i}"), place.url.clone(), place.name.clone())
                }
            })
            .collect();
    }

    /// What is sold under these words. Whoever asks what one thing costs is
    /// not shown another.
    pub(super) fn tell_wares(&mut self, wares: &[Ware], query: &str) {
        let wanted = alike::thing(query);
        let most = budget(query);
        let is_it = |ware: &&Ware| {
            let name = words::tokens(&ware.name);
            let is_named = wanted.iter().all(|word| name.contains(word));
            let is_paid = most.is_none_or(|(most, kind)| {
                let price = money(&ware.price);
                price.is_some_and(|(much, own)| much <= most && kind.is_none_or(|k| k == own))
            });
            is_paid && (is_named || !alike::costs(query))
        };
        let wares = wares.iter().filter(is_it).enumerate();
        let wares = wares.map(|(i, ware)| {
            let raters = ware.raters.as_deref().unwrap_or_default();
            Page {
                price: Some(ware.price.clone()),
                rating: ware
                    .rating
                    .clone()
                    .map(|value| (value, good::votes(raters))),
                picture: ware.picture.as_ref().map(picture),
                offers: ware.used.then(|| crate::form::USED.to_owned()),
                ask: Some(ware.name.clone()),
                ..row(format!("ware-{i}"), ware.url.clone(), ware.name.clone())
            }
        });
        self.wares = wares.collect();
    }

    /// Whoever looks for a name wants the place itself, and beside it the one
    /// of its shops that is near. Whoever asks for a kind of place, or when
    /// they are open, wants the list.
    pub(super) fn know_near(&mut self, query: &str, asks: Option<Asks>) {
        // A "Tesla Supercharger" is one of many that a company has, and not
        // the company.
        let is_house = match self.panel {
            Some(kind) => kind == crate::answers::PanelKind::Company,
            None => self.about.as_deref().is_some_and(crate::answers::is_house),
        };
        let is_its = |place: &Place| {
            let (name, query) = (words::tokens(&place.name), words::tokens(query));
            name.starts_with(&query) && (!is_house || name.len() == query.len())
        };
        // The engine knows who that is by exactly this name.
        let is_known = self.is_known(query) || is_house && self.official;
        let is_known = is_known && asks.is_none();
        let its = self.near.as_ref().is_some_and(is_its);
        if is_known && !its && !self.list.is_empty() {
            self.nearby = std::mem::take(&mut self.list);
            self.near = None;
        } else if self.official && asks.is_none() && its {
            self.nearby = std::mem::take(&mut self.list);
            // Whoever looks for a shop does not look for one thing in it.
            self.wares.clear();
        } else {
            self.near = None;
        }
    }

    /// The list stands before all pages.
    pub(super) fn lead_with_list(&mut self) {
        if self.list.is_empty() {
            return;
        }
        // Only its own page says more than when it is open, though not in
        // what the engine read there: a row of other towns.
        if self.is_chain {
            let own = self.pages.len() - self.behind;
            let rest = self.pages.split_off(own);
            let pages = std::mem::take(&mut self.pages).into_iter();
            let is_new = |page: &Page| same(&page.site, &self.name) && page.hours.is_none();
            let (mut own, again): (Vec<_>, Vec<_>) = pages.partition(is_new);
            own.iter_mut().for_each(|page| page.text = None);
            self.behind += again.len();
            self.pages = own.into_iter().chain(again).chain(rest).collect();
        }
        self.led = self.list.len();
        self.pages.splice(0..0, std::mem::take(&mut self.list));
        self.official = false;
        // One of these is near, so nobody has to say where.
        self.wants_town = false;
        self.about = None;
        self.shots.clear();
        self.jumps.clear();
        self.clips.clear();
    }

    /// The front page of its own site, where the engine cut the address short.
    /// It shows what the thing is just as well.
    pub(super) fn know_fronts(&mut self) {
        if !self.thing {
            return;
        }
        for page in self.pages.iter_mut().filter(|page| page.door.is_none()) {
            let host = page.at.as_ref().and_then(Url::host_str);
            let front = host.and_then(|host| Url::parse(&format!("https://{host}/")).ok());
            if let Some(url) = front.filter(|_| crate::form::is_official(&page.title)) {
                page.door = Some(super::Door { url, is_sure: true });
            }
        }
    }

    /// The parts of its site, each by one short name of its own.
    pub(super) fn name_parts(&mut self) {
        let is_place = crate::form::Sort::of(self) == crate::form::Sort::Place;
        let mut said = std::collections::HashSet::new();
        for jump in &mut self.jumps {
            if jump.at.is_some() || jump.note.is_some() {
                continue;
            }
            let short = match crate::part::short(&jump.name, &self.name) {
                price if is_place && price == Part::Pricing.name() => "Prices".to_owned(),
                short => short,
            };
            // Two of one kind are told apart by their own names.
            if said.insert(short.clone()) {
                jump.name = short;
            }
        }
    }

    /// Where a place is, or all that were found at once.
    pub(super) fn tell_map(&mut self) {
        let is_list = self.led > 1 && self.pages[..self.led].iter().all(|page| page.ask.is_some());
        let on_map = |jump: &super::Jump| {
            let host = jump.at.as_ref().and_then(Url::host_str);
            host.is_some_and(|host| host.starts_with("maps."))
        };
        let is_place = crate::form::Sort::of(self) == crate::form::Sort::Place;
        if !is_list && !is_place || self.jumps.iter().any(on_map) {
            return;
        }
        let map = Url::parse_with_params(
            "https://www.google.com/maps/search/?api=1",
            [("query", &self.name)],
        );
        if let Ok(url) = map {
            let map = super::Jump {
                id: "map".into(),
                name: "Open the map".into(),
                note: None,
                url,
                at: Url::parse("https://maps.google.com/").ok(),
            };
            self.jumps.insert(0, map);
        }
    }

    /// In a list of shops those come first that say what it costs, in the
    /// money most of them ask for.
    pub(super) fn lead_with_prices(&mut self) {
        let told = |page: &Page| Some(money(page.price.as_ref()?)?.1);
        let all: Vec<_> = self
            .pages
            .iter()
            .chain(&self.wares)
            .filter_map(told)
            .collect();
        let many = |kind: &&str| all.iter().filter(|other| *other == kind).count();
        let own = all.iter().max_by_key(|kind| many(kind)).copied();
        self.pages.sort_by_key(|page| match told(page) {
            None => 2,
            kind => u8::from(kind != own),
        });
    }

    /// The days the flights are on.
    pub(super) fn tell_days(&mut self, person: Person) {
        let Some((there, back)) = self.days.filter(|_| self.led > 0) else {
            return;
        };
        let day =
            |date: jiff::civil::Date, form: &str| person.date(&date.strftime(form).to_string());
        let whole = "%B %-d, %Y";
        self.about = Some(match back {
            None => format!("One way, {}", day(there, whole)),
            Some(back) => format!(
                "There on {}, back on {}",
                day(there, whole),
                day(back, whole)
            ),
        });
    }

    /// When the shop near by is open, beside the name of all of them.
    pub(super) fn tell_near(&mut self, now: &jiff::Zoned, person: Person) {
        let Some(place) = self.near.as_ref().filter(|_| self.led == 0) else {
            return;
        };
        let Some(value) = place.open.as_ref().and_then(|open| open.now(now, person)) else {
            return;
        };
        let note = [Some(&place.name), place.street.as_ref()];
        self.figures.insert(
            0,
            Figure {
                value,
                note: note
                    .into_iter()
                    .flatten()
                    .cloned()
                    .collect::<Vec<_>>()
                    .join(", "),
                of: None,
                ask: Some(place.words.clone()),
            },
        );
    }
}
