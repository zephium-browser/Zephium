//! What a search found, ready to be laid out: the answer itself where there
//! is one, the pages in the engine's order, and what else the page shows.
//! Pure: the same results always make the same sheet.

mod alike;
mod asked;
mod brought;
mod door;
mod film;
mod good;
mod guide;
mod known;
mod list;
mod names;
mod pair;
mod seen;

pub use alike::{about, alike, beyond, thing_name, wants};
pub(crate) use alike::{asks, Asks};
pub use asked::day_of;
pub use brought::Brought;
pub use door::Door;
pub use film::{may_sharpen, still_of};
pub use good::Good;
pub use guide::guide;
pub use known::{Figure, Known};
pub(crate) use names::{is_book, is_posts};
pub(crate) use pair::cost;
pub use pair::{times, without_length, Held, Pair, Shop};

/// Whether two names say the same.
pub fn same(a: &str, b: &str) -> bool {
    joined(a) == joined(b)
}

pub(crate) use list::row;
use list::translated;

use crate::answers::{Answer, ConversionKind, PanelKind, TemperatureUnit, Weather};
use crate::calculation::Clock;
use crate::words::{self, joined};
use crate::{Evidence, Hit, InstantAnswer, Kind, Picture, Subject};
use url::Url;

/// An answer that needs no page.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Said {
    /// What it answers, in front of it: "17 × 23 =".
    pub asked: String,
    pub said: String,
    /// Where or when it holds.
    pub note: String,
    /// The meanings of a word, the first one first.
    pub meanings: Vec<String>,
}

impl Said {
    /// What the app works out by itself, before anything was looked up. It
    /// holds for the moment `at` which it was asked.
    pub fn at_once(query: &str, at: &jiff::Zoned) -> Option<Self> {
        crate::answer_at(query, None, at).map(|answer| Self::of(&answer, query))
    }

    pub fn of(answer: &InstantAnswer, query: &str) -> Self {
        let quick = answer.quick(query);
        let (mut asked, mut said, mut note) = (String::new(), quick.value, quick.label);
        match (answer, quick.from) {
            (InstantAnswer::Sum(_), _) => asked = format!("{} =", sum_of(query)),
            (
                InstantAnswer::Time {
                    origin,
                    destination,
                    ..
                },
                _,
            ) if is_here(answer) => {
                note = origin.as_ref().map_or(note, |here| away(here, destination));
            }
            (_, None) => {}
            (InstantAnswer::Time { .. }, Some((place, time))) => {
                asked = format!("{time} {place} =");
                let (place, day) = note.split_once(" · ").unwrap_or((&note, ""));
                said = format!("{said} {place}");
                note = day.to_owned();
            }
            (answer, Some((_, from))) => {
                asked = format!("{from} =");
                if matches!(answer, InstantAnswer::Measure { .. }) {
                    note.clear();
                }
            }
        }
        Self {
            asked,
            said,
            note,
            meanings: Vec::new(),
        }
    }
}

/// The weather now, and what comes of it.
fn weather_of(w: &Weather) -> Said {
    let sign = match w.unit {
        TemperatureUnit::Celsius => "°C",
        TemperatureUnit::Fahrenheit => "°F",
    };
    let sky = Some(w.condition.trim_end_matches('.')).filter(|sky| !sky.is_empty());
    let sky = sky.map(|sky| format!("{sky}."));
    let note = [sky, w.outlook()].into_iter().flatten();
    Said {
        said: format!("{}{sign}", w.temperature),
        note: note.collect::<Vec<_>>().join(" "),
        ..Said::default()
    }
}

fn measured(w: &Weather) -> Vec<Figure> {
    let part = |part: Option<u8>| part.map(|part| format!("{part}%"));
    let all = [
        (part(w.rain), "Rain"),
        (w.wind.clone(), "Wind"),
        (part(w.humidity), "Humidity"),
    ];
    let figure = |(value, note): (Option<String>, &str)| {
        Some(Figure {
            value: value?,
            note: note.into(),
            ..Figure::default()
        })
    };
    all.into_iter().filter_map(figure).collect()
}

fn is_here(answer: &InstantAnswer) -> bool {
    matches!(answer, InstantAnswer::Time { from: None, .. })
}

/// "Tuesday, 8 hours ahead": the day there, and how far its clocks are.
fn away(here: &Clock, there: &Clock) -> String {
    let read = |clock: &Clock| {
        let at = clock.local.replace(' ', "T");
        at.parse::<jiff::civil::DateTime>().ok()
    };
    let (Some(here), Some(there)) = (read(here), read(there)) else {
        return String::new();
    };
    let day = there.strftime("%A");
    let minutes = here.duration_until(there).as_mins();
    let (hours, rest) = (minutes.abs() / 60, minutes.abs() % 60);
    let side = if minutes < 0 { "behind" } else { "ahead" };
    match (hours, rest) {
        (0, 0) => format!("{day}, the same time as here"),
        (1, 0) => format!("{day}, an hour {side}"),
        (_, 0) => format!("{day}, {hours} hours {side}"),
        _ => format!("{day}, {hours} h {rest} min {side}"),
    }
}

/// A sum the way it is written by hand.
fn sum_of(query: &str) -> String {
    let query = query.trim().trim_end_matches(['=', '?', ' ']);
    let spaced = query
        .replace('*', " × ")
        .replace('/', " ÷ ")
        .replace('+', " + ");
    spaced.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[derive(Clone)]
pub struct Page {
    pub id: String,
    pub url: Url,
    /// Where it really is, as far as the engine tells: its links are coded.
    pub at: Option<Url>,
    /// Where it can be read before it is opened.
    pub door: Option<Door>,
    pub title: String,
    pub site: String,
    /// Who writes there, where many do.
    pub by: Option<String>,
    pub icon: Option<Url>,
    pub text: Option<String>,
    pub when: Option<String>,
    pub price: Option<String>,
    /// How people rate the thing there, and how many of them.
    pub rating: Option<(String, u64)>,
    /// How it is bought there.
    pub offers: Option<String>,
    pub picture: Option<Picture>,
    /// What it is good for, where it stands around a thing.
    pub good: Good,
    /// When the place it is about is open, and whether that is now.
    pub hours: Option<crate::hours::Hours>,
    pub passing: Option<crate::hours::Passing>,
    pub open: Option<String>,
    /// It is a place and no page: these words find it.
    pub ask: Option<String>,
    /// It tells what happened, not what something is.
    pub is_story: bool,
}

impl Page {
    /// How people rate it, and how many of them: "4.6 (1.3K)".
    pub fn rated(&self) -> Option<String> {
        let (value, by) = self.rating.as_ref()?;
        Some(match by {
            0 => value.clone(),
            by => format!("{value} ({})", good::many(*by)),
        })
    }

    /// It is where one looks up what something is.
    pub(crate) fn is_known_there(&self) -> bool {
        names::is_book(&self.site)
    }
}

/// A way straight into a part of the place that was searched for.
#[derive(Clone, Debug, PartialEq)]
pub struct Jump {
    pub id: String,
    pub name: String,
    /// What it costs there, where that is told.
    pub note: Option<String>,
    pub url: Url,
    /// The other site it leads to, where it is not a part of this one.
    pub at: Option<Url>,
}

#[derive(Clone)]
pub struct Shot {
    pub id: String,
    pub name: String,
    pub picture: Picture,
    /// The page it belongs to: its address and title.
    pub page: Option<(Url, String)>,
}

#[derive(Clone)]
pub struct Clip {
    pub id: String,
    pub url: Url,
    pub title: String,
    pub by: String,
    /// Where it is shown, and that site's mark where a page gave one.
    pub site: String,
    pub icon: Option<Url>,
    pub when: Option<String>,
    pub length: Option<String>,
    pub picture: Option<Picture>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Offer {
    pub id: String,
    pub shop: String,
    pub price: String,
    pub url: Url,
}

#[derive(Clone, Default)]
pub struct Sheet {
    pub name: String,
    /// What to know of all of it: that it answers other words than those.
    pub note: Option<String>,
    pub said: Option<Said>,
    /// It is about one thing: a place of its own, or something with a face.
    /// The thing is what is looked at, and pages are ways to more of it.
    pub thing: bool,
    /// What the engine takes it for.
    pub panel: Option<PanelKind>,
    /// One line on what it is, such as "2010 film".
    pub about: Option<String>,
    /// A few lines more, in the words of its own page.
    pub words: Option<String>,
    /// What the person who asked reads.
    pub language: String,
    /// Where it is at home.
    pub home: Option<Url>,
    pub figures: Vec<Figure>,
    pub facts: Vec<(String, String)>,
    /// What is known beside those, for whoever holds it against another.
    pub more_facts: Vec<(String, String)>,
    /// How the weather is, and how it goes on.
    pub weather: Option<Weather>,
    /// Everyone who is named with it.
    pub people: Vec<String>,
    pub pages: Vec<Page>,
    /// How many of the pages at the end say nothing that is not said before
    /// them. They wait until more is asked for.
    pub behind: usize,
    /// The first page is the place that was searched for.
    pub official: bool,
    /// The words are those of the page after it, which stands with them.
    pub tells: bool,
    pub jumps: Vec<Jump>,
    pub shots: Vec<Shot>,
    pub clips: Vec<Clip>,
    /// The engine put something to watch among its first, so the films are
    /// much of what was asked for and stand over the pages.
    pub films_lead: bool,
    /// What people say of the thing.
    pub voices: Vec<Page>,
    pub offers: Vec<Offer>,
    pub asks: Vec<String>,
    /// Two sides that met or will, the one that matters now first.
    pub meets: Vec<crate::answers::Meet>,
    pub market: Option<crate::answers::Market>,
    pub tables: Vec<crate::answers::Table>,
    /// When it is open.
    pub hours: Option<crate::hours::Hours>,
    /// It is a word, and its words say what that means.
    pub is_word: bool,
    /// Which of many shops is meant only the person knows.
    pub wants_town: bool,
    /// It has many places, and the pages are those.
    pub is_chain: bool,
    /// Pages about the thing itself, where what happened to it stands first.
    pub about_it: Vec<Page>,
    /// What its pages are read for.
    pub seek: crate::form::Seek,
    /// What open sources know of it, in the order it was asked.
    pub things: Vec<zephium_core::thing::Thing>,
    /// Where its clocks are set, of a town: "Europe/Warsaw".
    pub zone: Option<String>,
    /// The page of them that answers what it was read for.
    pub answered_by: Option<usize>,
    /// What tells the two apart that were asked for, and who says so where that
    /// is not one of these pages.
    pub held: Vec<crate::Row>,
    pub held_by: Vec<crate::form::By>,
    /// What a price comes to in the money the person pays with, for those in
    /// another one.
    pub sums: Vec<(String, String)>,
    /// Those that are named as the best.
    pub picks: Vec<Page>,
    /// What is sold under these words, each with its price and no page.
    pub wares: Vec<Page>,
    /// What the service added to the free results, and which source did.
    pub brought: Vec<Brought>,
    pub brought_by: Option<crate::Extra>,
    /// What was asked for itself, such as places near by or flights, before
    /// any page about it. So many of the pages are that.
    pub led: usize,
    pub list: Vec<Page>,
    /// When those flights are, there and back.
    pub days: Option<(jiff::civil::Date, Option<jiff::civil::Date>)>,
    /// The shops of what was asked by its name that are near.
    pub nearby: Vec<Page>,
    /// The one of its places that is near.
    pub near: Option<crate::answers::Place>,
}

/// Pages shown before the rest is asked for.
pub const FIRST_PAGES: usize = 5;
/// The same of a thing, where they are cards in a row.
const FIRST_CARDS: usize = 4;
const MOST_PAGES: usize = 40;
/// With fewer pages in front, none of them waits.
const FEW: usize = 3;
/// How many pages stand under a long list of what was asked for.
const AFTER_LIST: usize = 2;
/// Fewer pictures than this are chance, not what a search is about.
const LEAST_SHOTS: usize = 4;
const MOST_JUMPS: usize = 10;

pub(crate) fn picture(url: &Url) -> Picture {
    Picture {
        url: url.clone(),
        width: None,
        height: None,
        shape: None,
    }
}

impl crate::Item {
    /// The place it is from, where that is known: itself, or its site as the
    /// engine tells it.
    pub fn home(&self) -> Option<Url> {
        if crate::is_hidden(&self.url) {
            self.facts.iter().find_map(told)
        } else {
            Some(self.url.clone())
        }
    }
}

/// The address the engine writes under a title, "https://a.org › guide › one".
/// What it leaves out is not guessed.
fn told(fact: &crate::Fact) -> Option<Url> {
    let crate::Value::Text(line) = &fact.value else {
        return None;
    };
    let line = line.trim().strip_prefix("https://").unwrap_or(line.trim());
    let host = line.split([' ', '/']).next().filter(|h| h.contains('.'))?;
    // "15.8M+ followers" can stand there as well.
    let named = |c: char| c.is_alphanumeric() || matches!(c, '.' | '-' | ':');
    if fact.name != "address" || !host.chars().all(named) {
        return None;
    }
    let url = Url::parse(&format!("https://{host}/")).ok()?;
    crate::address(&url).then_some(url)
}

/// What a picture shows: "Image of Inception - Wikipedia" is of that page.
fn shows(alt: &str) -> &str {
    [
        "Image of ",
        "Photo of ",
        "Video of ",
        "Image de ",
        "Photo de ",
    ]
    .iter()
    .find_map(|before| alt.strip_prefix(before))
    .unwrap_or(alt)
}

impl Subject {
    /// What a stored search is called where only its name is shown.
    pub fn display_name(&self) -> String {
        Sheet::new(self).name
    }
}

/// The words that were answered, and what to say where they are not those that
/// were typed.
fn answered(subject: &Subject) -> (&str, Option<String>) {
    let typed = subject.request().query.trim();
    let instead = subject.answers().iter().find_map(|answer| match answer {
        Answer::Instead(words) => Some(words.as_str()),
        _ => None,
    });
    match instead {
        None => (typed, None),
        Some(words) if words::tokens(words) == words::tokens(typed) => {
            let close = "Nothing has exactly these words. This comes close.";
            (typed, Some(close.to_owned()))
        }
        Some(words) => (words, Some(format!("You typed “{typed}”."))),
    }
}

impl Sheet {
    /// The marks of all who meet.
    pub fn badges(&self) -> impl Iterator<Item = &Url> {
        let sides = self.meets.iter().flat_map(|meet| &meet.sides);
        sides.filter_map(|side| side.badge.as_ref())
    }

    /// As it is at this moment, for whoever sits here.
    pub fn new(subject: &Subject) -> Self {
        let here = crate::Person::here();
        let person = here.unwrap_or_else(|| crate::Person::of(""));
        Self::told_to(subject, here).at(&jiff::Zoned::now(), person)
    }

    /// What happened, as a page of news tells it.
    pub(crate) fn stories(answers: &[Answer]) -> Vec<Page> {
        let mut sheet = Self::default();
        sheet.read_answers(answers);
        sheet.pages.retain(|page| page.is_story);
        sheet.pages
    }

    /// The same for somebody with their own measures and dates.
    pub fn told_to(subject: &Subject, person: Option<crate::Person>) -> Self {
        let (query, note) = answered(subject);
        let mut sheet = Self {
            name: crate::search_name(query, ""),
            note,
            language: subject.request().language.clone(),
            ..Self::default()
        };
        sheet.read_answers(subject.answers());
        for answer in subject.answers() {
            if let Answer::Wares(all) = answer {
                sheet.tell_wares(all, query);
            }
        }
        sheet.look_at(subject);
        let official = subject.hits().iter().find(|hit| {
            let role = subject.recognition(hit).map(|(role, _)| role);
            role == Some(crate::Role::Official)
        });
        let official = official.map(|hit| hit.first.item.id.as_str());
        let mut nameless = Vec::new();
        sheet.tell_brought(subject);
        for hit in subject.hits() {
            if sheet.is_brought(&hit.first.item) {
                continue;
            }
            let picture = hit.first.item.picture.as_ref();
            // What the page shows without a link is read below.
            let shown = picture.is_some_and(|p| {
                let mut shown = subject.shown().iter();
                shown.any(|s| s.of.is_none() && s.picture == p.url)
            });
            sheet.read_hit(hit, query, shown, &mut nameless);
        }
        // A person or a film whose page the engine does not know has none, and
        // one that only bears the name is not it.
        let homeless = subject.answers().iter().any(|answer| match answer {
            Answer::Panel(p) => {
                p.official_site.is_none()
                    && !matches!(p.kind, PanelKind::Company | PanelKind::Other)
            }
            _ => false,
        });
        let spot = subject.answers().iter().find_map(|answer| match answer {
            Answer::Panel(panel) => panel.spot.as_ref(),
            _ => None,
        });
        // What an encyclopedia tells of has no home, unless somebody gave it
        // one: a shop that took the name of a drink is not the drink.
        let told = |answer: &Answer| matches!(answer, Answer::Panel(p) if p.text.is_some() || !p.facts.is_empty());
        let is_in_book = |p: &Page| names::is_book(&p.site) && same(&p.title, query);
        let is_common = sheet.panel == Some(PanelKind::Other)
            && (subject.answers().iter().any(told) || sheet.pages.iter().any(is_in_book))
            && sheet.home.is_none()
            && spot.is_none()
            && crate::catalog::exact(query).is_empty();
        if (!homeless || spot.is_some()) && !is_common {
            sheet.lead_with_official(query, official, spot.is_some());
        }
        sheet.jumps.truncate(MOST_JUMPS);
        sheet.read_shown(subject, &mut nameless);
        // Rows without a site are posts and shorts. They only stand in where
        // there is nothing else.
        if sheet.pages.is_empty() && sheet.said.is_none() && sheet.shots.is_empty() {
            sheet.pages = nameless;
        }
        sheet.pages.truncate(MOST_PAGES);
        if sheet.about.is_none() && !query.contains('?') && words::tokens(query).len() <= 4 {
            // An address is always written small.
            let site = |p: &Page| Some(p.site.clone()).filter(|s| !s.contains('.'));
            let sites: Vec<_> = sheet.pages.iter().filter_map(site).collect();
            let titles = sheet.pages.iter().map(|p| &*p.title);
            let titles = titles.chain(sites.iter().map(|s| &**s));
            let told = sheet.pages.iter().filter_map(|p| p.text.as_deref());
            let name = words::spelled(query.trim(), titles, told);
            // Its pictures say that it is a film.
            let name = if sheet.shots.is_empty() {
                name
            } else {
                alike::bare(&name)
            };
            sheet.name = crate::search_name(&name, "");
        }
        if let Some(meet) = sheet.meets.first() {
            let [one, other] = &meet.sides;
            let asked = words::tokens(query);
            let named = |side: &crate::answers::Side| {
                words::tokens(&side.name).iter().any(|w| asked.contains(w))
            };
            if named(one) && named(other) {
                sheet.name = format!("{} – {}", one.name, other.name);
            }
        }
        let asks = asks(query);
        let known = person.unwrap_or_else(|| crate::Person::of(""));
        // What only comes close is not the thing that was meant.
        let is_close = sheet.note.is_some() && query == subject.request().query.trim();
        if is_close {
            let quoted = query.strip_prefix('"').and_then(|q| q.strip_suffix('"'));
            sheet.name = match quoted {
                Some(words) => format!("“{}”", crate::search_name(words, "")),
                None => crate::search_name(query, ""),
            };
            sheet.shots.clear();
        }
        let is_chain = asks == Some(Asks::Hours) && spot.is_none() && sheet.about.is_none();
        if is_chain {
            sheet.tell_chain(query, known);
        } else if asks == Some(Asks::News) {
            sheet.tell_news(query);
        }
        // A price is looked for in a list of shops, not in the thing.
        let faced = sheet.official || sheet.about.is_some() || !sheet.shots.is_empty();
        sheet.know_near(query, asks);
        let is_told = is_chain
            || !sheet.meets.is_empty() && !sheet.is_known(query)
            || !sheet.about_it.is_empty()
            || !sheet.list.is_empty();
        sheet.thing = faced && !is_told && sheet.said.is_none() && !alike::costs(query);
        let asks_word = asks == Some(Asks::Meaning) && sheet.said.is_none();
        if asks_word && sheet.tell_word(query) {
            sheet.thing = true;
        } else if sheet.thing {
            sheet.tell_of_it();
        } else {
            if alike::costs(query) {
                sheet.lead_with_prices();
            }
            sheet.set_behind();
            if is_chain {
                sheet.know_doors();
            }
        }
        sheet.lead_with_list();
        sheet.tell_days(known);
        if let Some(spot) = spot.filter(|_| sheet.thing) {
            sheet.tell_way(spot, asks == Some(Asks::Hours), known);
        }
        sheet.tell_map();
        sheet.know_fronts();
        sheet.name_parts();
        if let Some(person) = person {
            sheet.tell_to(person);
        }
        sheet.asks = words::asks_more(query, &sheet.asks);
        sheet.seek = crate::form::Seek::of(query, &sheet);
        sheet.name_best();
        // A film without its picture stands beside those that have one.
        if sheet.clips.iter().filter(|c| c.picture.is_some()).count() > 1 {
            sheet.clips.retain(|c| c.picture.is_some());
        }
        let watched = subject.hits().iter().take(2);
        let watched = watched.filter(|hit| hit.first.item.kind == Kind::Video);
        let pictured = sheet.clips.iter().filter(|c| c.picture.is_some());
        sheet.films_lead = watched.count() > 0 && pictured.count() > 1;
        // Where people talk, more is said than where they show themselves.
        sheet.voices.sort_by_key(|p| names::is_posts(&p.site));
        sheet
    }

    /// The engine tells of one thing that is called just what was asked.
    fn is_known(&self, query: &str) -> bool {
        self.panel.is_some() && words::tokens(&self.name) == words::tokens(query)
    }

    fn tell_to(&mut self, person: crate::Person) {
        for (_, value) in self.facts.iter_mut().chain(&mut self.more_facts) {
            *value = person.value(value);
        }
        if let Some(weather) = &mut self.weather {
            *weather = weather.told_to(person);
            self.figures = measured(weather);
            self.said = Some(weather_of(weather));
        }
        for meet in &mut self.meets {
            meet.day = meet.day.take().map(|day| person.date(&day));
            meet.time = meet.time.take().map(|time| person.clock(&time));
        }
        let pages = self.pages.iter_mut().chain(&mut self.voices);
        let pages = pages.chain(&mut self.about_it);
        let dates = pages.flat_map(|p| [p.when.as_mut(), Some(&mut p.good.note)]);
        let dates = dates.chain(self.clips.iter_mut().map(|c| c.when.as_mut()));
        for date in dates.flatten() {
            *date = person.date(date);
        }
    }

    /// What its own page or an encyclopedia says stands under its name, and
    /// what people say of it stands apart.
    fn tell_of_it(&mut self) {
        let own = usize::from(self.official);
        let (voices, pages) = std::mem::take(&mut self.pages)
            .into_iter()
            .enumerate()
            .partition::<Vec<_>, _>(|(i, p)| *i >= own && names::is_talk(&p.site));
        let pages_of = |all: Vec<(usize, Page)>| all.into_iter().map(|(_, p)| p);
        self.pages = pages_of(pages).collect();
        self.voices.splice(0..0, pages_of(voices));
        // A page of which nothing is known but its name comes after those
        // that say what they are good for.
        let name = &self.name;
        let own = own.min(self.pages.len());
        self.pages[own..].sort_by_key(|page| {
            page.text.is_none()
                && page.picture.is_none()
                && names::more(&page.title, name).is_none()
        });
        // What an encyclopedia says of it stands with its name, and is not
        // told again among the pages.
        let book = |p: &Page| names::is_book(&p.site) && p.text.is_some();
        let at = self.pages[own..].iter().position(book).map(|at| at + own);
        let at = at.filter(|at| {
            let text = self.pages[*at].text.as_deref().unwrap_or_default();
            self.words.as_deref().is_none_or(|w| names::alike(w, text))
        });
        self.tells = at.is_some();
        let words = match at {
            Some(at) => {
                let page = self.pages.remove(at);
                self.pages.insert(own, page);
                self.pages[own].text.clone()
            }
            None => {
                let text = self.pages[..own].first().and_then(|p| p.text.clone());
                text.filter(|text| !names::is_form(text))
            }
        };
        // How people rate it is worth more than any page about it.
        let figures = self.pages.iter().filter_map(|page| {
            good::rated(page).map(|(value, _)| Figure {
                value: value.to_owned(),
                note: page.site.clone(),
                of: Some(page.url.clone()),
                ask: None,
            })
        });
        let figures = figures.collect();
        // "Krakow" is Kraków where it is written about.
        let books = self.pages.iter().filter(|page| names::is_book(&page.site));
        let mut titles = books.map(|page| page.title.as_str());
        if let Some(title) = titles.find(|title| names::is_accented(title, &self.name)) {
            self.name = title.to_owned();
        }
        self.know(Known {
            words,
            figures,
            ..Known::default()
        });
        self.weigh();
    }

    /// A row with nothing but a name, and another one of the same shop, say
    /// nothing. They come after those that do.
    fn set_behind(&mut self) {
        let mut shops: Vec<String> = Vec::new();
        let mut nameless = false;
        let says = |page: &Page| {
            let bare = page.text.is_none()
                && page.price.is_none()
                && page.rating.is_none()
                && page.picture.is_none()
                && page.when.is_none();
            let shop = page.price.is_some() && !page.site.is_empty();
            let again = shop && shops.contains(&page.site);
            if shop {
                shops.push(page.site.clone());
            }
            // Not even a name of its own, but its address.
            nameless |= bare && joined(&page.title) == joined(&page.site);
            !bare && !again
        };
        let says: Vec<bool> = self.pages.iter().map(says).collect();
        let behind = says.iter().filter(|says| !**says).count();
        // Where most say no more there is nothing to choose, and a single one
        // that waits is quicker read than asked for.
        let is_few = says.len() - behind < if nameless { FEW - 1 } else { FEW };
        if behind == 0 || behind * 2 > says.len() || is_few {
            return;
        }
        let pages = std::mem::take(&mut self.pages).into_iter().zip(says);
        let (mut first, rest): (Vec<_>, Vec<_>) = pages.partition(|(_, says)| *says);
        first.extend(rest);
        self.pages = first.into_iter().map(|(page, _)| page).collect();
        self.behind = behind;
    }

    /// What a page about the thing is good for, where its title says more
    /// than the name everything here has.
    fn headline(&self, page: &Page) -> Option<String> {
        let more = names::more(&page.title, &self.name)?;
        // Its site is named beside it already.
        (joined(&more) != joined(&page.site)).then_some(more)
    }

    /// The same with what the app knew by itself, which stays as it was said
    /// first.
    pub fn answered(mut self, said: Option<Said>) -> Self {
        self.said = said.or(self.said);
        self
    }

    /// Whether anything can be shown at all.
    pub fn is_empty(&self) -> bool {
        self.said.is_none()
            && self.pages.is_empty()
            && self.shots.is_empty()
            && self.clips.is_empty()
            && self.meets.is_empty()
            && self.market.is_none()
            && self.tables.is_empty()
            && self.about.is_none()
    }

    /// How many pages stand there before more are asked for. An answer that
    /// says it all needs none.
    pub fn first_pages(&self) -> usize {
        let first = match &self.said {
            // With a few pages after what was asked for.
            _ if self.led > 0 => {
                let rest = FIRST_PAGES.saturating_sub(self.led).max(AFTER_LIST);
                return (self.led + rest).min(self.pages.len() - self.behind);
            }
            Some(said) if said.meanings.is_empty() => 0,
            // Its own page is the way to it, and the others stand in a row.
            _ if self.thing => {
                let first = FIRST_CARDS + self.apart();
                return first.min(self.pages.len() - self.behind.min(self.pages.len()));
            }
            _ => FIRST_PAGES.min(self.pages.len() - self.behind.min(self.pages.len())),
        };
        // One more takes no more room than the line that would hide it.
        if first > 0 && self.behind == 0 && self.pages.len() <= first + 1 {
            self.pages.len()
        } else {
            first.min(self.pages.len())
        }
    }

    /// How many of the first pages do not stand among the others: its own,
    /// and the one that tells of it.
    pub fn apart(&self) -> usize {
        usize::from(self.official) + usize::from(self.tells)
    }

    /// The answer in one line, for a search that is folded.
    pub fn in_short(&self) -> Option<String> {
        if let Some(meet) = self.meets.first() {
            let score = |i: usize| meet.sides[i].score.as_deref();
            let score = score(0).zip(score(1)).map(|(a, b)| format!("{a} : {b}"));
            let all = [score.as_ref(), meet.day.as_ref()];
            return Some(
                all.into_iter()
                    .flatten()
                    .cloned()
                    .collect::<Vec<_>>()
                    .join(", "),
            );
        }
        if self.led > 0 {
            let first = &self.pages[..self.led.min(3)];
            let names: Vec<&str> = first.iter().map(|page| &*page.title).collect();
            let price = first.first().and_then(|page| page.price.clone());
            let price = price.map(|price| format!(", {price}")).unwrap_or_default();
            return Some(match price.is_empty() {
                true => names.join(", "),
                false => format!("{}{price}", names[0]),
            });
        }
        if let Some(hours) = &self.hours {
            // It is read later, when what is open now has changed.
            let person = crate::Person::here().unwrap_or_else(|| crate::Person::of(""));
            return self.about.clone().or_else(|| Some(hours.week(person)));
        }
        let said = self.said.as_ref()?;
        Some(match said.meanings.first() {
            Some(meaning) => meaning.clone(),
            None if let Some(w) = self.weather.as_ref().filter(|w| !w.condition.is_empty()) => {
                format!("{}, {}", said.said, w.condition.to_lowercase())
            }
            None if said.note.is_empty() => said.said.clone(),
            None => format!("{}, {}", said.said, said.note),
        })
    }

    fn read_answers(&mut self, answers: &[Answer]) {
        for (i, answer) in answers.iter().enumerate() {
            let id = format!("answer-{i}");
            let said = match answer {
                Answer::Calculation(c) => Said {
                    asked: c.expression.replace('*', "×").replace('/', "÷"),
                    said: c.result.clone(),
                    ..Said::default()
                },
                Answer::Conversion(c) => {
                    let money = c.kind == ConversionKind::Currency;
                    let unit = |u: &str| {
                        if money {
                            u.to_owned()
                        } else {
                            u.to_lowercase()
                        }
                    };
                    Said {
                        asked: format!("{} {} =", c.from, unit(&c.from_unit)),
                        said: format!("{} {}", c.to, unit(&c.to_unit)),
                        ..Said::default()
                    }
                }
                Answer::Time(t) => Said {
                    said: t.clock.clone(),
                    note: [Some(&t.place), t.date.as_ref()]
                        .into_iter()
                        .flatten()
                        .cloned()
                        .collect::<Vec<_>>()
                        .join(", "),
                    ..Said::default()
                },
                Answer::Weather(w) => {
                    self.weather = Some(w.clone());
                    self.figures = measured(w);
                    weather_of(w)
                }
                Answer::Definition(d) => Said {
                    note: d.part_of_speech.clone().unwrap_or_default(),
                    meanings: d.meanings.iter().take(4).cloned().collect(),
                    ..Said::default()
                },
                Answer::Translation(t) => translated(t),
                Answer::Flights(f) => {
                    self.list_flights(f);
                    continue;
                }
                Answer::Places(all) => {
                    self.list_places(all);
                    continue;
                }
                Answer::Wares(_) => continue,
                Answer::Market(market) => {
                    self.market.get_or_insert_with(|| market.clone());
                    continue;
                }
                Answer::Table(table) => {
                    if self.tables.len() < 2 {
                        self.tables.push(table.clone());
                    }
                    continue;
                }
                Answer::Panel(p) => {
                    self.panel = Some(p.kind);
                    self.name.clone_from(&p.name);
                    // Those who speak for themselves have a voice worth going
                    // to. A tower has none.
                    let speaks = matches!(
                        p.kind,
                        PanelKind::Person | PanelKind::Company | PanelKind::Music
                    );
                    let profiles = p.profiles.iter().filter(|_| speaks);
                    let places = p.watch.iter().chain(profiles).enumerate();
                    let jumps = places.map(|(n, watch)| Jump {
                        id: format!("{id}-{n}"),
                        name: names::service(&watch.service).to_owned(),
                        // "Subscription (needs an add-on)" is a subscription.
                        note: watch
                            .terms
                            .as_deref()
                            .and_then(|t| t.split(" (").next())
                            .map(str::to_owned),
                        url: watch.url.clone(),
                        at: crate::catalog::home(&watch.service),
                    });
                    let rating = p.rating.iter().map(|value| Figure {
                        value: value.clone(),
                        note: p
                            .raters
                            .as_deref()
                            .map_or_else(|| "Rating".to_owned(), good::raters),
                        ..Figure::default()
                    });
                    let label = |label: &str| {
                        // "First episode date": the day beside it says so.
                        let long = label.split(' ').count() > 2;
                        let short = label.strip_suffix(" date").filter(|_| long);
                        short.unwrap_or(label).to_owned()
                    };
                    let facts = p.facts.iter().map(|f| (label(&f.label), f.value.clone()));
                    let mut facts: Vec<_> = facts.collect();
                    let people = p.people.iter().map(|one| one.name.clone());
                    self.people = people.collect();
                    let people = self.people[..self.people.len().min(3)].join(", ");
                    if !people.is_empty() {
                        let label = names::playing(facts.iter().map(|(label, _)| &**label));
                        facts.insert(facts.len().min(1), (label.to_owned(), people));
                    }
                    self.know(Known {
                        home: p.official_site.clone(),
                        // "Company" alone says nothing of one.
                        about: Some(
                            p.subtitle
                                .clone()
                                .filter(|it| p.kind != PanelKind::Company || it.contains(' '))
                                .unwrap_or_default(),
                        ),
                        words: p
                            .text
                            .clone()
                            .map(|text| names::unnoted(&names::unsigned(text))),
                        figures: rating.collect(),
                        facts,
                        jumps: jumps.collect(),
                        ..Known::default()
                    });
                    continue;
                }
                Answer::Product(p) => {
                    for (n, offer) in p.offers.iter().enumerate() {
                        self.offers.push(Offer {
                            id: format!("{id}-{n}"),
                            shop: offer.shop.clone(),
                            price: offer.price.clone(),
                            url: offer.url.clone(),
                        });
                    }
                    continue;
                }
                Answer::Video(v) => {
                    let glued = names::glued(&v.title);
                    let (site, by) = names::site(v.publisher.as_deref().unwrap_or_default());
                    self.add_clip(Clip {
                        id,
                        url: v.url.clone(),
                        by: glued
                            .as_ref()
                            .map(|g| g.by.clone())
                            .or(by)
                            .unwrap_or_else(|| site.clone()),
                        site: site.clone(),
                        icon: None,
                        when: glued.as_ref().map(|g| g.when.clone()),
                        title: glued.map_or_else(|| names::title(&v.title, &site), |g| g.title),
                        length: v.duration.clone(),
                        picture: v.picture.as_ref().map(picture),
                    });
                    continue;
                }
                Answer::TopStory(s) => {
                    self.pages.push(Page {
                        door: None,
                        id,
                        url: s.url.clone(),
                        at: Some(s.url.clone()).filter(|u| !crate::is_result_redirect(u)),
                        title: names::title(&s.title, &s.publisher),
                        site: s.publisher.clone(),
                        by: None,
                        icon: None,
                        text: s.text.as_deref().and_then(names::passage),
                        when: s.published.as_deref().and_then(words::when),
                        price: None,
                        rating: None,
                        offers: None,
                        picture: s.picture.as_ref().map(picture),
                        good: Good::default(),
                        hours: None,
                        passing: None,
                        open: None,
                        ask: None,
                        is_story: true,
                    });
                    continue;
                }
                Answer::Pictures(_) => continue,
                Answer::Meets(all) => {
                    self.meets.clone_from(all);
                    // What is today or was last, then what comes, then what
                    // was before.
                    let at = self.meets.iter().position(|meet| {
                        let day = meet.day.as_deref().unwrap_or_default();
                        !meet.has_begun() && ["Today", "Tomorrow"].contains(&day)
                    });
                    let at = at.or_else(|| self.meets.iter().position(|m| m.has_begun()));
                    if let Some(at) = at {
                        self.meets[..=at].rotate_right(1);
                        self.meets[1..].sort_by_key(|meet| meet.has_begun());
                    }
                    continue;
                }
                Answer::RelatedQuestion(q) => {
                    self.asks.push(q.clone());
                    continue;
                }
                Answer::Instead(_) => continue,
            };
            self.said.get_or_insert(said);
        }
    }

    fn add_clip(&mut self, clip: Clip) {
        let same = |c: &Clip| c.url == clip.url || joined(&c.title) == joined(&clip.title);
        if let Some(there) = self.clips.iter_mut().find(|c| same(c)) {
            // The same one, told twice: each knows something.
            if crate::is_result_redirect(&there.url) {
                there.url = clip.url;
            }
            there.picture = there.picture.take().or(clip.picture);
            there.length = there.length.take().or(clip.length);
            there.when = there.when.take().or(clip.when);
            if there.by.is_empty() {
                there.by = clip.by;
            }
            if there.site.is_empty() {
                there.site = clip.site;
            }
            there.icon = there.icon.take().or(clip.icon);
        } else if !clip.title.is_empty() {
            self.clips.push(clip);
        }
    }

    fn read_hit(&mut self, hit: &Hit, query: &str, is_shown: bool, nameless: &mut Vec<Page>) {
        let record = &hit.first;
        let item = &record.item;
        let known = item.site.name != "Web result";
        let (site, by) = if known {
            names::site(&item.site.name)
        } else {
            Default::default()
        };
        let when = item.published.as_deref().and_then(words::when);
        if item.kind == Kind::Image {
            // One that is not named for what was asked may show anything.
            let named = words::names(&item.title, &alike::thing(query));
            if let Some(picture) = item.picture.as_ref().filter(|_| !is_shown && named) {
                self.shots.push(Shot {
                    id: item.id.clone(),
                    name: item.title.clone(),
                    picture: picture.clone(),
                    page: Some((item.url.clone(), item.title.clone())),
                });
            }
            return;
        }
        let said = |name: &str| {
            let fact = item.facts.iter().find(|f| f.name == name)?;
            match &fact.value {
                crate::Value::Text(text) => Some(text.clone()),
                _ => None,
            }
        };
        let glued = names::glued(&item.title);
        let post = item.kind == Kind::Discussion;
        // A channel is a page, not something to watch.
        let is_channel = by.as_deref().is_some_and(|by| same(&item.title, by));
        if (item.kind == Kind::Video || site == "YouTube" || !known && glued.is_some())
            && !is_channel
        {
            let length = said("duration");
            let (title, by, when) = match glued {
                Some(g) => (g.title, g.by, Some(g.when)),
                None => (
                    names::title(&item.title, &site),
                    by.unwrap_or_else(|| site.clone()),
                    when,
                ),
            };
            self.add_clip(Clip {
                id: item.id.clone(),
                url: item.url.clone(),
                title,
                by,
                site: site.clone(),
                icon: item.site.icon.clone(),
                when,
                length,
                picture: item.picture.clone(),
            });
            return;
        }
        if record.evidence == Evidence::SiteLink {
            self.jumps.push(Jump {
                id: item.id.clone(),
                name: names::part(&item.title, &site),
                note: None,
                url: item.url.clone(),
                at: None,
            });
            return;
        }
        // Where the one searched for writes itself.
        if known
            && !post
            && names::is_posts(&site)
            && by.as_deref().is_some_and(|by| {
                let (by, query) = (joined(by), joined(query));
                by.starts_with(&query) || query.starts_with(&by)
            })
        {
            if !self.jumps.iter().any(|j| j.name == site) {
                self.jumps.push(Jump {
                    id: item.id.clone(),
                    at: crate::catalog::home(&site),
                    name: site,
                    note: None,
                    url: item.url.clone(),
                });
            }
            return;
        }
        let title = names::title(&item.title, &site);
        let text = item.text.as_deref().and_then(names::passage);
        let text = text.map(|text| names::untailed(text, &title));
        let text = match names::is_book(&site) {
            true => text.map(|text| names::unnoted(&text)),
            false => text,
        };
        let page = Page {
            door: Door::of(&item.url, &item.facts, &title),
            id: item.id.clone(),
            url: item.url.clone(),
            at: item.home(),
            by,
            icon: item.site.icon.clone(),
            // With no words of its own, what the engine notes of it.
            text: text
                .filter(|t| joined(t) != joined(&title))
                .or_else(|| said("offers")),
            offers: said("offers"),
            good: Good::default(),
            hours: item
                .text
                .as_deref()
                .filter(|_| asks(query) == Some(Asks::Hours))
                .and_then(crate::hours::Hours::told),
            passing: None,
            open: None,
            ask: None,
            is_story: item.kind == Kind::News,
            when,
            price: hit
                .price()
                .map(|(money, _)| crate::price(money))
                .or_else(|| said("costs"))
                .or_else(|| {
                    let text = item.text.as_deref().filter(|_| alike::costs(query))?;
                    crate::price::told(text)
                }),
            rating: said("rating")
                .map(|value| (value, good::votes(&said("votes").unwrap_or_default()))),
            picture: item.picture.clone(),
            title,
            site,
        };
        let twice = |p: &Page| p.site == page.site && joined(&p.title) == joined(&page.title);
        if !known {
            if !words::junk(&page.title) && !nameless.iter().any(twice) {
                nameless.push(page);
            }
        } else if post {
            if !page.title.is_empty() && !self.voices.iter().any(twice) {
                self.voices.push(page);
            }
        } else if !page.title.is_empty()
            && !self.pages.iter().any(twice)
            && !self.clips.iter().any(|c| c.url == page.url)
        {
            self.pages.push(page);
        }
    }

    /// The place that was searched for stands first, with the ways into it.
    fn lead_with_official(&mut self, query: &str, official: Option<&str>, is_place: bool) {
        let wanted = joined(query);
        // "ikea.com" of "IKEA Harbour City", and "harbourmuseum.org" of the
        // "Old Harbour Museum".
        let whole = joined(&self.name);
        let first = self.name.split(' ').next().map(joined);
        let is_home = |at: &Url| {
            let label = joined(words::label(at));
            let is_long = label.len() >= 8 && whole.contains(&label);
            is_place && (is_long || label.len() > 2 && first.as_ref() == Some(&label))
        };
        let at = self.pages.iter().position(|p| {
            alike(&p.site, query) && !names::is_posts(&p.site)
                || Some(p.id.as_str()) == official
                || p.at
                    .as_ref()
                    .is_some_and(|at| joined(words::label(at)) == wanted || is_home(at))
        });
        self.official = at.is_some();
        match at {
            Some(at) => {
                let page = self.pages.remove(at);
                self.pages.insert(0, page);
                // A part that only bears its name leads where the name does.
                let is_own =
                    |jump: &Jump, name: &str| same(&jump.name, name) || same(&jump.name, query);
                let name = self.name.clone();
                self.jumps.retain(|jump| !is_own(jump, &name));
                self.jumps.truncate(MOST_JUMPS);
                self.add_known(query);
            }
            // Without the place itself they are parts of something else.
            None if self.about.is_none() => self.jumps.clear(),
            None => self.jumps.truncate(MOST_JUMPS),
        }
    }

    /// Where else the place speaks for itself: its code, its videos, the
    /// people who talk about it.
    fn add_known(&mut self, query: &str) {
        let mut known = crate::catalog::exact(query);
        match self.pages.first().and_then(|p| p.at.as_ref()) {
            Some(at) => known.retain(|site| {
                let home = site.url();
                home.is_some_and(|home| crate::matches_site(at, &home))
            }),
            // By its name alone only where no other has it.
            None if known.len() > 1 => return,
            None => known.retain(|site| same(site.name, query)),
        }
        if let Some(site) = known.first() {
            // The engine told of something else of this name, which has no
            // place of its own: of the rock, and not of the program.
            if self.home.is_none() && self.panel == Some(PanelKind::Other) {
                (self.about, self.words) = (None, None);
                self.facts.clear();
                self.more_facts.clear();
                self.figures.clear();
            }
            site.name.clone_into(&mut self.name);
            self.know(Known {
                home: site.url(),
                about: Some(site.kind.to_owned()).filter(|kind| !kind.is_empty()),
                jumps: site.accounts().collect(),
                ..Known::default()
            });
        }
    }

    fn read_shown(&mut self, subject: &Subject, nameless: &mut [Page]) {
        let (query, _) = answered(subject);
        let thing = alike::thing(query);
        let mut about = 0;
        let mut loose = Vec::new();
        for (i, shown) in subject.shown().iter().enumerate() {
            if let Some(of) = &shown.of {
                let mut pages = self.pages.iter_mut().chain(&mut self.voices);
                let mut pages = pages.by_ref().chain(&mut *nameless);
                if let Some(page) = pages.find(|p| p.url == *of) {
                    page.picture.get_or_insert_with(|| picture(&shown.picture));
                } else if let Some(clip) = self.clips.iter_mut().find(|c| c.url == *of) {
                    clip.picture.get_or_insert_with(|| picture(&shown.picture));
                }
                continue;
            }
            let name = shows(&shown.name);
            about += usize::from(words::names(name, &thing));
            let said = joined(name.trim_end_matches(['.', '…', ' ']));
            let page = self.pages.iter().find(|p| {
                let whole = joined(&p.title);
                said.starts_with(&whole) && (whole.len() > 12 || said.contains(&joined(&p.site)))
                    || words::clipped(name) && said.len() > 12 && whole.starts_with(&said)
            });
            loose.push(Shot {
                id: format!("shown-{i}"),
                name: names::title(name, page.map_or("", |p| &p.site)),
                picture: picture(&shown.picture),
                page: page.map(|p| (p.url.clone(), p.title.clone())),
            });
        }
        // Pictures of all sorts of things are not of this one.
        let is_of_it =
            loose.len() >= LEAST_SHOTS && about * 2 >= loose.len() && alike::pictured(query);
        if self.shots.is_empty() && (is_of_it || subject.is_kept) {
            self.shots.extend(loose);
        }
    }
}

#[test]
fn what_the_app_works_out_needs_no_page() {
    let at: jiff::Zoned = "2026-12-22T11:00:00+01:00[Europe/Warsaw]".parse().unwrap();
    for (query, asked, said) in [
        ("17*23", "17 × 23 =", "391"),
        ("2(3+4)", "2(3 + 4) =", "14"),
        ("(1+2) (3+4)", "(1 + 2) (3 + 4) =", "21"),
        ("(1+2)3", "(1 + 2)3 =", "9"),
        ("15% of 80", "15% of 80 =", "12"),
        ("5 miles in km", "5 miles =", "8.05 km"),
        ("100 f to c", "100 °F =", "37.78 °C"),
        ("time in tokyo", "", "19:00"),
        ("3pm cet to est", "15:00 CET =", "09:00 EST"),
    ] {
        let answer = Said::at_once(query, &at).unwrap_or_default();
        assert_eq!((&*answer.asked, &*answer.said), (asked, said), "{query}");
    }
    for number in ["(555)123-4567", "1(800)555-1234", "(555) 123-4567"] {
        assert!(Said::at_once(number, &at).is_none(), "{number}");
    }
    let note = |query| Said::at_once(query, &at).map(|said| said.note);
    assert_eq!(
        note("time in tokyo").as_deref(),
        Some("Tuesday, 8 hours ahead")
    );
    assert_eq!(
        note("time in london").as_deref(),
        Some("Tuesday, an hour behind")
    );
    assert_eq!(note("rust e0502"), None);
}
