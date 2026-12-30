//! What a search wants to know of a thing: when a shop is open, what is new,
//! what a word means. The answer to that comes before everything else that
//! was found.

use std::sync::LazyLock;

use regex::Regex;

use super::*;
use crate::answers::Spot;
use crate::hours::Hours;

/// Where a word comes from is told in a line or two.
const ORIGIN: usize = 110;
/// More than these are for who wants them all.
const ABOUT: usize = 4;
/// Something that is told by fewer papers is no news of the day.
const STORIES: usize = 3;

impl Sheet {
    /// Where it is and when it is open, for whoever wants to go there.
    pub(super) fn tell_way(&mut self, spot: &Spot, asks_hours: bool, person: crate::Person) {
        let mut facts = Vec::new();
        let mut tell = |name: &str, value: Option<String>| {
            if let Some(value) = value.filter(|value| !value.is_empty()) {
                facts.push((name.to_owned(), value));
            }
        };
        let hours = spot.hours.as_ref();
        let week = hours.map(|hours| hours.week_of(hours.read(), person));
        // Of a tower its height is asked first, of a shop where it is.
        let is_shop = asks_hours || self.facts.len() < 2;
        if is_shop {
            tell("Address", spot.address.clone());
            tell("Hours", week);
            tell("Phone", spot.phone.clone());
            // "Province: Alberta" under "Shop in Calgary, Alberta".
            let about = self.about.as_deref().unwrap_or_default();
            self.facts.retain(|(_, value)| !about.contains(&**value));
            facts.append(&mut self.facts);
        } else {
            let rest = self.facts.split_off(self.facts.len().min(known::FACTS - 1));
            tell("Hours", week);
            facts.extend(rest);
            facts.splice(0..0, std::mem::take(&mut self.facts));
        }
        self.facts = facts;
        self.keep_facts();
        if let Some(address) = &spot.address {
            let to = format!("{}, {address}", self.name);
            let way = Url::parse_with_params(
                "https://www.google.com/maps/dir/?api=1",
                [("destination", to)],
            );
            if let Ok(url) = way {
                let way = Jump {
                    id: "way".into(),
                    name: "Directions".into(),
                    note: None,
                    url,
                    at: Url::parse("https://maps.google.com/").ok(),
                };
                self.jumps.insert(0, way);
                self.jumps.truncate(MOST_JUMPS);
            }
        }
        self.hours.clone_from(&spot.hours);
        let address = spot.address.as_deref().filter(|_| is_shop);
        let here = address.map(|address| self.stay_here(address));
        // Those who only say again where it is and when it is open wait.
        if asks_hours && self.hours.is_some() {
            self.voices.clear();
            let own = usize::from(self.official);
            let rest = self.pages.split_off(self.pages.len() - self.behind);
            let pages = self.pages.split_off(own.min(self.pages.len()));
            let street = spot.address.as_deref();
            let street = street.and_then(|address| address.split(',').next());
            let (again, new): (Vec<_>, Vec<_>) = pages.into_iter().partition(|page| {
                let text = page.text.as_deref().unwrap_or_default();
                // Nor does a name alone tell who asks for the hours anything.
                let is_bare = page.good.words.is_none() && page.good.note.is_empty();
                is_bare
                    || page.hours.is_some()
                    || here.as_ref().is_some_and(|here| !here.contains(&page.url))
                    || street.is_some_and(|street| text.contains(street))
            });
            self.pages.extend(new);
            self.behind += again.len();
            self.pages.extend(again);
            self.pages.extend(rest);
        }
    }

    /// What is written of its shop in another town does not belong here, nor
    /// how people rate that one. Tells which pages say that they are about
    /// this one.
    fn stay_here(&mut self, address: &str) -> Vec<Url> {
        // "Decathlon - Harbour City, CA".
        static TOWN: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(r"((?:\p{Lu}[\p{L}'’-]+ ){0,2}\p{Lu}[\p{L}'’-]+), ?[A-Z]{2}\b")
                .expect("a pattern")
        });
        let told = |page: &Page| format!("{} {}", page.title, page.text.as_deref().unwrap_or(""));
        let is_town = |part: &&str| part.len() > 3 && !part.contains(|c: char| c.is_ascii_digit());
        let here: Vec<&str> = address.split(", ").filter(is_town).collect();
        let mut away: Vec<String> = Vec::new();
        for page in self.pages.iter().chain(&self.voices) {
            let towns = told(page);
            let towns = TOWN.captures_iter(&towns);
            away.extend(towns.map(|town| town[1].to_owned()));
        }
        away.retain(|town| !address.contains(&**town) && !same(town, &self.name));
        let is_away = |page: &Page| {
            let told = told(page);
            away.iter().any(|town| told.contains(&**town))
                && !here.iter().any(|town| told.contains(town))
        };
        let name = joined(&self.name);
        let is_here = |page: &Page| {
            let told = told(page);
            joined(&told).contains(&name) || here.iter().any(|town| told.contains(town))
        };
        let (known, others): (Vec<_>, Vec<_>) = self.pages.iter().partition(|page| is_here(page));
        let of_others = |figure: &Figure| {
            let of = figure.of.as_ref();
            of.is_some_and(|of| others.iter().any(|page| page.url == *of))
        };
        self.figures.retain(|figure| !of_others(figure));
        let known = known.into_iter().map(|page| page.url.clone()).collect();
        let own = usize::from(self.official).min(self.pages.len());
        for page in &mut self.pages[..own] {
            if is_away(page) {
                page.text = None;
            }
        }
        let front = self.pages.len() - self.behind;
        let mut at = 0;
        let mut kept = 0;
        self.pages.retain(|page| {
            let stays = at < own || !is_away(page);
            kept += usize::from(stays && at < front);
            at += 1;
            stays
        });
        self.behind = self.pages.len() - kept;
        self.voices.retain(|page| !is_away(page));
        known
    }

    /// A chain, and its shops as far as the pages tell of them. Which one is
    /// near is not guessed.
    pub(super) fn tell_chain(&mut self, query: &str, person: crate::Person) {
        let words = alike::thing(query);
        let name = words.join(" ");
        let site = self.pages.iter().map(|page| &page.site);
        let site = site.clone().find(|site| same(site, &name)).cloned();
        self.name = site.unwrap_or_else(|| {
            let titles = self.pages.iter().map(|page| &*page.title);
            let told = self.pages.iter().filter_map(|page| page.text.as_deref());
            crate::search_name(&words::spelled(&name, titles, told), "")
        });
        self.official = false;
        self.is_chain = true;
        self.jumps.clear();
        self.wants_town = words.len() == 1;
        if self.wants_town {
            let which = "Every shop has hours of its own. With a town, you see the one near you.";
            self.about = Some(which.to_owned());
        }
        for page in &mut self.pages {
            if let Some(hours) = &page.hours {
                let on = if hours.is_whole() { "" } else { "…" };
                page.text = Some(format!("{}{on}", hours.week(person)));
                // How old it is says nothing about today.
                page.when = None;
            }
            // Whose they all are stands over them.
            let more = names::more(&page.title, &self.name);
            if let Some(more) = more.filter(|more| more.len() < page.title.len()) {
                page.title = more;
            }
        }
        self.pages.sort_by_key(|page| page.hours.is_none());
    }

    /// Two pages about the shop at one door are one row.
    pub(super) fn know_doors(&mut self) {
        let rest = self.pages.split_off(self.pages.len() - self.behind);
        let mut doors = Vec::new();
        let (again, new): (Vec<_>, Vec<_>) =
            std::mem::take(&mut self.pages)
                .into_iter()
                .partition(|page| {
                    let Some(door) = door(&page.title) else {
                        return false;
                    };
                    let known = doors.contains(&door);
                    doors.push(door);
                    known
                });
        self.pages = new;
        self.behind += again.len();
        self.pages.extend(again);
        self.pages.extend(rest);
    }

    /// What it is at this moment.
    pub(super) fn at(mut self, now: &jiff::Zoned, person: crate::Person) -> Self {
        let says = |hours: &Option<Hours>| hours.as_ref()?.now(now, person);
        if let Some((value, note)) = says(&self.hours) {
            self.figures.retain(|figure| figure.note != "Rating");
            self.figures.insert(
                0,
                Figure {
                    value,
                    note,
                    ..Figure::default()
                },
            );
        }
        // A holiday of the week it was read in is over after it.
        let told = self.facts.iter_mut().find(|(name, _)| name == "Hours");
        if let Some(((_, week), hours)) = told.zip(self.hours.as_ref()) {
            *week = hours.week_of(now.date(), person);
        }
        for page in &mut self.pages {
            let passing = page.passing.as_ref();
            page.open = says(&page.hours)
                .map(|(value, _)| value)
                .or_else(|| passing?.now(now, person));
        }
        self.tell_near(now, person);
        self
    }

    /// What happened, the newest first, and beside it the pages about the
    /// thing itself.
    pub(super) fn tell_news(&mut self, query: &str) {
        let is_story = |page: &Page| page.is_story;
        if self.pages.iter().filter(|page| is_story(page)).count() < STORIES {
            return;
        }
        let pages = std::mem::take(&mut self.pages);
        let (all, about): (Vec<_>, Vec<_>) = pages.into_iter().partition(is_story);
        let mut stories: Vec<(Page, usize)> = Vec::new();
        for page in all {
            // The same report runs in many papers.
            let twin =
                |(there, _): &&mut (Page, usize)| joined(&there.title) == joined(&page.title);
            match stories.iter_mut().find(twin) {
                Some((there, papers)) => {
                    *papers += 1;
                    there.picture = there.picture.take().or(page.picture);
                }
                None => stories.push((page, 0)),
            }
        }
        stories.sort_by_key(|(page, _)| page.when.as_deref().map_or(Age::Unknown, age));
        let told = |(mut page, papers): (Page, usize)| {
            page.site = match papers {
                0 => page.site,
                1 => format!("{} and 1 more", page.site),
                n => format!("{} and {n} more", page.site),
            };
            page
        };
        self.pages = stories.into_iter().map(told).collect();
        // The words of a search are written small, and those of a title not.
        let titles = self.pages.iter().chain(&about).map(|page| &*page.title);
        let thing = words::spelled(&alike::thing(query).join(" "), titles, std::iter::empty());
        self.name = format!("{} news", crate::search_name(&thing, ""));
        self.about_it = about;
        self.about_it.truncate(ABOUT);
        self.official = false;
        self.jumps.clear();
    }

    /// A word: what it means, by the first book that says it. The others say
    /// the same, so they wait.
    pub(super) fn tell_word(&mut self, query: &str) -> bool {
        let word = alike::thing(query).join(" ");
        let means = |page: &Page| meaning(&word, page.text.as_deref()?);
        let Some(at) = self.pages.iter().position(|page| means(page).is_some()) else {
            return false;
        };
        let mut page = self.pages.remove(at);
        let said = means(&page).unwrap_or_default();
        page.text = Some(said.clone());
        let texts = || self.pages.iter().filter_map(|page| page.text.as_deref());
        let sound = texts().find_map(sound);
        let comes = texts().find_map(comes_from);
        self.about = Some(sound.unwrap_or_default());
        self.facts = comes
            .map(|from| ("Comes from".to_owned(), from))
            .into_iter()
            .collect();
        self.name = crate::search_name(&word, "");
        self.words = Some(said);
        self.official = false;
        self.jumps.clear();
        self.shots.clear();
        let pages = std::mem::take(&mut self.pages);
        let is_new = |page: &Page| names::is_book(&page.site) || means(page).is_none();
        let (new, again): (Vec<_>, Vec<_>) = pages.into_iter().partition(is_new);
        self.pages.push(page);
        self.pages.extend(new);
        self.tells = true;
        self.is_word = true;
        self.weigh();
        self.behind += again.len();
        self.pages.extend(again);
        true
    }
}

/// The street and the number in the name of a shop, and never a post code.
fn door(title: &str) -> Option<String> {
    static DOOR: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(\p{L}{3,}) (\d{1,4})(?:$|[^\d-])").expect("a pattern"));
    let found = DOOR.captures(title)?;
    Some(format!("{} {}", found[1].to_lowercase(), &found[2]))
}

#[test]
fn whoever_asks_for_the_hours_sees_no_card_with_only_a_name() {
    let spot = Spot {
        address: Some("Pier 9, Harbour City".into()),
        phone: None,
        hours: Hours::told("Mon-Fri 9:00 AM - 8:00 PM, Sat 10:00 AM - 6:00 PM"),
    };
    assert!(spot.hours.is_some());
    let guide = "The café on its roof has the best view of the harbour.";
    let mut sheet = Sheet {
        name: "Shore Shop".into(),
        about: Some("Boat shop in Harbour City".into()),
        pages: vec![
            good::found("Maps", "Shore Shop in Harbour City", ""),
            good::found("Harbour Guide", "The roof of the Shore Shop", guide),
        ],
        ..Sheet::default()
    };
    sheet.weigh();
    sheet.pages[1].good.words = Some(guide.into());
    sheet.behind = 0;
    sheet.tell_way(&spot, true, crate::Person::of("en-GB"));
    assert_eq!((&*sheet.pages[0].site, sheet.behind), ("Harbour Guide", 1));
    let short = sheet.in_short();
    assert_eq!(short.as_deref(), Some("Boat shop in Harbour City"));
}

#[test]
fn another_shop_of_the_same_name_is_no_part_of_this_one() {
    let spot = Spot {
        address: Some("Pier 9, Harbour City, HC 12".into()),
        phone: None,
        hours: Hours::told("Mon-Fri 9:00 AM - 8:00 PM, Sat 10:00 AM - 6:00 PM"),
    };
    let far = "Shore Shop opens at 11 AM and has boats for the whole family.";
    let mut rated = good::found("Boat Critics", "SHORE SHOP - 31 Reviews", far);
    rated.rating = Some(("3.3".into(), 31));
    let mut sheet = Sheet {
        name: "Shore Shop Pier".into(),
        about: Some("Boat shop in Harbour City".into()),
        pages: vec![
            good::found("Boats Daily", "The Shore Shop, Dune Hill, DH", far),
            rated,
            good::found(
                "Harbour Guide",
                "Boats in Harbour City",
                "Rent one by the hour.",
            ),
        ],
        thing: true,
        ..Sheet::default()
    };
    sheet.tell_of_it();
    assert_eq!(sheet.figures.len(), 1);
    sheet.tell_way(&spot, true, crate::Person::of("en-GB"));
    let front = &sheet.pages[..sheet.pages.len() - sheet.behind];
    let sites: Vec<_> = front.iter().map(|page| &*page.site).collect();
    assert!(!sites.contains(&"Boat Critics"), "{sites:?}");
    assert!(sheet.pages.iter().all(|page| page.site != "Boats Daily"));
    assert!(sheet.figures.is_empty());
}

#[test]
fn a_door_is_known_by_its_street_and_number() {
    let same = Some("pier 9".to_owned());
    assert_eq!(door("Pier 9, Harbour City"), same);
    assert_eq!(door("Shore Shop - Pharmacy, Pier 9…"), same);
    assert_eq!(door("Shore Shop, Harbour 93-570"), None);
}

/// How long ago something was, the newest first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Age {
    Minutes(u32),
    Since(std::cmp::Reverse<u32>),
    Unknown,
}

/// The day of "3 days ago", for words that are read again much later. The
/// longer ago it is, the less of the date is known.
pub fn day_of(when: &str, now: &jiff::Zoned) -> String {
    let told = day(when, now);
    crate::Person::here().map_or(told.clone(), |person| person.date(&told))
}

fn day(when: &str, now: &jiff::Zoned) -> String {
    let Age::Minutes(ago) = age(when) else {
        return when.to_owned();
    };
    let then = now.checked_sub(jiff::Span::new().minutes(i64::from(ago)));
    let Ok(then) = then else {
        return when.to_owned();
    };
    let form = match ago {
        0..10_080 => "%B %-d, %Y",
        10_080..525_600 => "%B %Y",
        _ => "%Y",
    };
    then.strftime(form).to_string()
}

#[test]
fn an_age_becomes_the_day_it_was() {
    let now = "2026-12-23T10:00[UTC]".parse::<jiff::Zoned>().unwrap();
    let day = |when: &str| day(when, &now);
    assert_eq!(day("3 days ago"), "December 20, 2026");
    assert_eq!(day("il y a 2 semaines"), "December 2026");
    assert_eq!(day("2 years ago"), "2024");
    assert_eq!(day("12 Jul 2026"), "12 Jul 2026");
}

fn age(when: &str) -> Age {
    static AGO: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(concat!(
            r"(?i)(\d{1,3})\s+(?:(sec|min)|(hour|heure|stund|hora|godz)|(day|jour|tag|día|dzień|dni)",
            r"|(week|semain|woch|seman|tyg)|(month|mois|monat|mes|mies)|(year|ans?\b|jahr|año|rok|lat))"
        ))
        .expect("a pattern")
    });
    if let Some(c) = AGO.captures(when) {
        let count: u32 = c[1].parse().unwrap_or(0);
        let unit = [1, 60, 1440, 10_080, 43_200, 525_600];
        let of = (2..=7).find(|i| c.get(*i).is_some());
        return Age::Minutes(count * of.map_or(0, |i| unit[i - 2]));
    }
    let date = |form: &str| jiff::civil::Date::strptime(form, when).ok();
    let date = ["%b %d, %Y", "%d %b %Y", "%B %d, %Y", "%d %B %Y"]
        .into_iter()
        .find_map(date);
    date.map_or(Age::Unknown, |date| {
        let day = date.year() as u32 * 400 + date.day_of_year() as u32;
        Age::Since(std::cmp::Reverse(day))
    })
}

/// What a page says that a word means, without its own name for that.
fn meaning(word: &str, text: &str) -> Option<String> {
    let lower = text.to_lowercase();
    let word = word.to_lowercase();
    // Lower case may be longer, and then it is not cut by it.
    if lower.len() != text.len() || word.is_empty() {
        return None;
    }
    let after = |before: &str| lower.find(before).map(|at| at + before.len());
    let from = after(&format!("the meaning of {word} is "))
        .or_else(|| after(&format!("{word} definition: ")))
        .or_else(|| after(&format!("{word} meaning: ")))
        .or_else(|| {
            [
                " means ",
                " is when ",
                " is ",
                " est ",
                " bedeutet ",
                " ist ",
                " oznacza ",
                " to ",
            ]
            .iter()
            .find_map(|verb| {
                let begins = lower.find(&word).filter(|at| *at <= 4)?;
                let rest = lower[begins + word.len()..].strip_prefix(verb)?;
                Some(lower.len() - rest.len())
            })
        })?;
    let said = text[from..].trim_start_matches(|c: char| c.is_ascii_digit() || ". ".contains(c));
    // The next meaning, or an advertisement for more of the book.
    static NEXT: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"\s\d\.\s|; also|\. ?(?:See|Learn|Voir|Siehe|How to)\b|…|\.\.\.")
            .expect("a pattern")
    });
    let end = NEXT.find(said).map_or(said.len(), |m| m.start());
    let said = said[..end]
        .trim()
        .trim_end_matches(['.', ';', ':', ',', ' ']);
    // One sentence is what it means, and the rest is talk.
    let said = said.split(". ").next().unwrap_or(said);
    let mut letters = said.chars();
    let first = letters.next()?;
    let count = said.split_whitespace().count();
    (3..=48)
        .contains(&count)
        .then(|| format!("{}{}.", first.to_uppercase(), letters.as_str()))
}

/// How it is said: "/ˌser.ənˈdɪp.ə.ti/".
fn sound(text: &str) -> Option<String> {
    static SOUND: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"[/\[]([^/\[\]\d]{3,40})[/\]]").expect("a pattern"));
    let is_sound = |said: &str| said.contains(|c: char| "ˈˌəɪʊʌɔæɑɛθðŋʃʒː".contains(c));
    SOUND
        .captures_iter(text)
        .map(|c| c[1].trim().to_owned())
        .find(|said| is_sound(said))
        .map(|said| format!("/{said}/"))
}

/// "coined by Horace Walpole in 1754", "from Old French", as a page says it.
fn comes_from(text: &str) -> Option<String> {
    static FROM: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(concat!(
            r"(?i)\b(coined (?:by|in|from) [^.;…]{4,240}|",
            r"(?:comes|derived|derives|borrowed|stems) from (?:the )?[^.;…]{4,240}|",
            r"from (?:Old|Middle|Late|Medieval)? ?(?:Latin|Greek|French|English|German|Norse|Italian|Arabic|Persian)\b[^.;…]{0,240}|",
            r"emprunt (?:de|à|au) [^.;…]{4,240})"
        ))
        .expect("a pattern")
    });
    let said = FROM.captures(text)?.get(1)?.as_str().trim();
    let said = [
        "comes from ",
        "derived from ",
        "derives from ",
        "stems from ",
    ]
    .iter()
    .find_map(|front| said.strip_prefix(front))
    .unwrap_or(said);
    // It is one value among others, so it ends where it has said enough.
    let mut short = said;
    while short.chars().count() > ORIGIN {
        let at = short.rfind([',', '(']).or_else(|| short.rfind(' '))?;
        short = short[..at].trim_end_matches([',', ' ', '(']);
    }
    Some(crate::search_name(short, ""))
}

#[test]
fn a_word_means_what_the_first_book_says() {
    for (text, want) in [
        (
            "The meaning of QUOKKA is a small animal of the coast that is not afraid; also : a warm coat like its fur.",
            Some("A small animal of the coast that is not afraid."),
        ),
        (
            "QUOKKA definition: a small animal with a friendly face. See examples of quokka used in a sentence.",
            Some("A small animal with a friendly face."),
        ),
        (
            "QUOKKA meaning: 1. a small animal that hops 2. a warm coat. Learn more.",
            Some("A small animal that hops."),
        ),
        ("Quokka is an animal", None),
        ("If you meet one without looking for it, that is a quokka.", None),
        ("La quokka est un petit animal qui saute. Voir aussi", Some("Un petit animal qui saute.")),
    ] {
        assert_eq!(meaning("quokka", text).as_deref(), want, "{text}");
    }
    assert_eq!(
        sound("uk /ˈkwɒk.ə/ us /ˈkwɑː.kə/ noun and/or").as_deref(),
        Some("/ˈkwɒk.ə/")
    );
    assert_eq!(sound("yes and/or no and/or maybe"), None);
    assert_eq!(
        comes_from("The word comes from the Nyungar name of the animal. It is old.").as_deref(),
        Some("The Nyungar name of the animal")
    );
    assert_eq!(comes_from("Shipped from a French shop"), None);
}

#[test]
fn news_are_told_from_the_newest_on() {
    let mut all = [
        "Dec 3, 2026",
        "2 weeks ago",
        "",
        "1 day ago",
        "19 hours ago",
        "4 days ago",
        "Dec 18, 2026",
        "3 hours ago",
        "vor 2 Tagen",
    ];
    all.sort_by_key(|when| age(when));
    assert_eq!(
        all,
        [
            "3 hours ago",
            "19 hours ago",
            "1 day ago",
            "vor 2 Tagen",
            "4 days ago",
            "2 weeks ago",
            "Dec 18, 2026",
            "Dec 3, 2026",
            "",
        ]
    );
}
