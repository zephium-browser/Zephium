//! What a page about a thing is good for. Under its name everything found
//! tells the same story, so a page says what only that page has: how people
//! rate it there, how it is seen or bought, or what nobody has told yet.

use std::collections::HashSet;
use std::sync::LazyLock;

use regex::Regex;

use super::{names, same, Figure, Jump, Page, Sheet, FIRST_CARDS};
use crate::words;

/// What a handful of people think is no figure.
pub(super) const LEAST_VOTES: u64 = 25;
/// How much of a passage may have been said before.
const SAID: f32 = 0.4;
/// The same story in other words shares fewer of them.
const RETOLD: f32 = 0.35;
/// So many papers that tell of one event are named.
const PAPERS: usize = 3;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Good {
    /// The first thing to know of it. Never empty once it was weighed.
    pub title: String,
    /// One more short thing.
    pub note: String,
    /// What it says of itself, where nothing on the sheet says it yet.
    pub words: Option<String>,
}

/// Longer words that carry nothing.
const EMPTY: [&str; 40] = [
    "about", "after", "again", "also", "because", "before", "being", "between", "could", "every",
    "first", "other", "since", "their", "there", "these", "those", "through", "under", "until",
    "where", "which", "while", "would", "aussi", "autre", "après", "avant", "cette", "comme",
    "dans", "depuis", "entre", "leurs", "toute", "aber", "einer", "nicht", "werden", "wurde",
];

/// The words that carry a text, each by how it begins, so that "dreams" and
/// "dream-sharing" are one.
fn roots(text: &str) -> HashSet<String> {
    let words = text.split(|c: char| !c.is_alphanumeric());
    let root = |word: &str| {
        let word = word.to_lowercase();
        let long = word.chars().count();
        if word.bytes().all(|b| b.is_ascii_digit()) {
            return (long > 2).then_some(word);
        }
        (long > 4 && !EMPTY.contains(&&*word)).then(|| word.chars().take(5).collect())
    };
    words.filter_map(root).collect()
}

fn share(of: &HashSet<String>, there: &HashSet<String>) -> f32 {
    of.intersection(there).count() as f32 / of.len().max(1) as f32
}

/// "2.9M" of 2,900,709.
pub(super) fn many(count: u64) -> String {
    let short = |of: u64, sign: &str| {
        let tenths = (count * 10 + of / 2) / of;
        match tenths % 10 {
            0 => format!("{}{sign}", tenths / 10),
            part if tenths < 1000 => format!("{}.{part}{sign}", tenths / 10),
            _ => format!("{}{sign}", tenths / 10),
        }
    };
    match count {
        0..1_000 => count.to_string(),
        1_000..1_000_000 => short(1_000, "K"),
        _ => short(1_000_000, "M"),
    }
}

/// "12.781" and "12 781" are 12,781.
fn grouped(raw: &str) -> String {
    static GROUPS: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^\d{1,3}(?:[.\x{202f}\x{a0} ]\d{3})+\b").expect("a pattern"));
    GROUPS
        .replace(raw, |found: &regex::Captures| {
            found[0].replace(['.', '\u{202f}', '\u{a0}', ' '], ",")
        })
        .into_owned()
}

/// Who rates it, as the engine writes that: "502,536 Google reviews", or only
/// "(503 k)".
pub(super) fn raters(raw: &str) -> String {
    let raw = &grouped(raw.trim_matches(['(', ')', ' ']));
    let count = raw.trim_end_matches(['k', 'K', 'M']).trim_end();
    if count.is_empty() || !count.chars().all(|c| !c.is_alphabetic()) {
        return raw.clone();
    }
    format!(
        "{count}{} ratings",
        raw[count.len()..].trim().to_uppercase()
    )
}

/// How many "12,9K" are.
pub(super) fn votes(raw: &str) -> u64 {
    let count: String = raw.chars().filter(char::is_ascii_digit).collect();
    let of = match raw.ends_with(['K', 'k']) {
        true if raw.contains(['.', ',']) => 100,
        true => 1000,
        false => 1,
    };
    count.parse().unwrap_or(0) * of
}

/// How people rate it at `page`, by enough of them.
pub(super) fn rated(page: &Page) -> Option<(&str, u64)> {
    let (value, by) = page.rating.as_ref()?;
    (*by >= LEAST_VOTES).then_some((value, *by))
}

/// What can be had there: the best of what is known.
fn had(page: &Page, jumps: &[Jump], figures: &[Figure]) -> Option<String> {
    // Those that stand as figures beside the name are said, and lead there.
    let is_said = figures.iter().any(|f| f.of.as_ref() == Some(&page.url));
    if let Some((value, by)) = rated(page).filter(|_| !is_said) {
        return Some(format!("{value} · {} ratings", many(by)));
    }
    let site = names::service(&page.site);
    let seen = jumps.iter().filter(|j| same(&j.name, site));
    let seen = seen.filter_map(|j| j.note.clone()).next();
    // Without a price, how it is delivered or what parts an article has says
    // nothing about it.
    seen.or_else(|| page.price.clone())
        .or_else(|| is_wiki(page).then(|| "Fan wiki".to_owned()))
}

fn is_wiki(page: &Page) -> bool {
    let host = page.at.as_ref().and_then(|at| at.host_str());
    host.is_some_and(|host| {
        [".fandom.com", ".wiki.gg"]
            .iter()
            .any(|w| host.ends_with(w))
    })
}

impl Sheet {
    /// Says of each page around the thing what it is good for.
    pub(super) fn weigh(&mut self) {
        let from = self.apart().min(self.pages.len());
        let texts = [Some(&self.name), self.about.as_ref(), self.words.as_ref()];
        let texts = texts.into_iter().flatten().map(|t| &**t);
        let values = self.facts.iter().map(|(_, value)| &**value);
        let people = self.people.iter().map(String::as_str);
        let known: HashSet<String> = values.chain(people).flat_map(roots).collect();
        let mut said: HashSet<String> = texts.flat_map(roots).collect();
        said.extend(known.iter().cloned());
        let own = roots(&self.name);
        let told: Vec<_> = self
            .pages
            .iter()
            .map(|p| p.text.as_deref().map(roots).unwrap_or_default())
            .collect();
        let whole = self.words.is_some();
        self.pages.iter_mut().for_each(|p| p.good = Good::default());
        for i in from..self.pages.len() {
            let page = &self.pages[i];
            // A list of those who play in it is no title.
            let title = self.headline(page).filter(|title| {
                let words: HashSet<_> = roots(title).difference(&own).cloned().collect();
                words.is_empty() || share(&words, &known) < 0.5
            });
            let had = had(page, &self.jumps, &self.figures);
            let new = had.is_none() && page.text != page.offers && {
                let mine = &told[i];
                // The story stands under the name. Without one the first page
                // that can tells it.
                let mut others = (0..self.pages.len()).filter(|other| {
                    *other != i && (whole || self.pages[*other].good.words.is_some())
                });
                !mine.is_empty()
                    && share(mine, &said) < SAID
                    && !others.any(|other| share(mine, &told[other]) >= RETOLD)
            };
            let words = page.text.clone().filter(|_| new);
            let mut had = had;
            let title = title.or_else(|| had.take());
            let good = Good {
                note: had.or_else(|| page.when.clone()).unwrap_or_default(),
                title: title.unwrap_or_else(|| self.name.clone()),
                words,
            };
            self.pages[i].good = good;
        }
        self.arrange(from);
    }

    /// Those that say something come first, and the others wait behind them.
    fn arrange(&mut self, from: usize) {
        let name = &self.name;
        let named = |page: &Page| page.good.title == *name;
        // How it is to be had there stands among the ways, under the name.
        let has_way = |page: &Page| {
            let site = names::service(&page.site);
            let ways = self.jumps.iter().filter(|jump| jump.note.is_some());
            page.good.words.is_none() && ways.into_iter().any(|jump| same(&jump.name, site))
        };
        let mut around = self.pages.split_off(from);
        let retold = match self.official {
            true => gather(&mut around, &self.name),
            false => Vec::new(),
        };
        // A second page of a site says little that its first does not.
        let mut sites: Vec<_> = self.pages.iter().map(|page| page.site.clone()).collect();
        let (mut all, mut rest): (Vec<_>, Vec<_>) = around.into_iter().partition(|page| {
            let again = !page.site.is_empty() && sites.contains(&page.site);
            sites.push(page.site.clone());
            // A word has its meaning, and a list of dictionaries says no more.
            let is_book = self.is_word && (self.words.is_some() || page.good.words.is_none());
            // The day it was written says nothing of the thing.
            let says = page.when.as_ref() != Some(&page.good.note);
            !again
                && !is_book
                && !has_way(page)
                && (page.good.words.is_some()
                    || (says && !page.good.note.is_empty())
                    || !named(page))
        });
        rest.splice(0..0, retold);
        // Two make a row where both have something to read, and one alone only
        // where nothing else tells the story.
        if all.len() < 3 {
            let (told, bare): (Vec<_>, _) =
                all.into_iter().partition(|page| page.good.words.is_some());
            all = told;
            rest.splice(0..0, bare);
            let is_new = |page: &Page| self.official && page.is_story;
            if all.len() == 1 && self.words.is_some() && !is_new(&all[0]) {
                rest.splice(0..0, all.drain(..));
            }
        }
        // A card that has nothing to say is not drawn, so long as something
        // else is there.
        let is_told = self.words.is_some()
            || !self.facts.is_empty()
            || !self.figures.is_empty()
            || !self.shots.is_empty();
        self.behind = if all.is_empty() && !is_told {
            0
        } else {
            rest.len()
        };
        // Whoever looks for a place by its name knows it, and wants to know
        // what is new there.
        if self.official {
            all.sort_by_key(|page| !page.is_story);
        }
        let end = all.len();
        all.extend(rest);
        // A long card among short ones stands in a row of holes. What it is
        // good for stands in its title.
        let row = (all.len() - self.behind).min(FIRST_CARDS);
        let long = all[..row].iter().filter(|p| p.good.words.is_some()).count();
        if long > 0 && long * 2 < row {
            all[..end].sort_by_key(|page| named(page));
            let others = all[..end].iter().filter(|page| !named(page)).count();
            // Unless one of them is the only one to tell the story. One or
            // two short ones are no row.
            if self.words.is_some() {
                self.behind = all.len() - if others > 2 { others } else { 0 };
            }
            for page in all[..row].iter_mut().filter(|page| !named(page)) {
                page.good.words = None;
            }
        } else if long * 2 >= row {
            // An empty card among those is a hole. It says what it has, though
            // some of that was told.
            for page in all[..row].iter_mut() {
                let is_bare =
                    page.good.note.is_empty() || page.when.as_ref() == Some(&page.good.note);
                if is_bare && page.good.words.is_none() && page.text != page.offers {
                    page.good.words = page.text.clone();
                }
            }
        }
        self.pages.extend(all);
    }
}

/// Whether two titles about `thing` tell of one event: two more words of any
/// weight are in both, whatever their endings.
fn one_event(a: &str, b: &str, thing: &[String]) -> bool {
    let told = |title: &str| -> Vec<String> {
        let mut words = words::tokens(title);
        words.retain(|w| w.chars().count() > 3 && !thing.iter().any(|t| w.starts_with(&**t)));
        words
    };
    let b = told(b);
    let alike = |a: &str, b: &str| {
        let shared = a.chars().zip(b.chars()).take_while(|(a, b)| a == b).count();
        let least = a.chars().count().min(b.chars().count());
        shared >= least.saturating_sub(2).max(3)
    };
    let shared = told(a)
        .iter()
        .filter(|a| b.iter().any(|b| alike(a, b)))
        .count();
    shared > 1
}

/// What several papers tell of one event is told once, with their names. The
/// others are handed back.
fn gather(pages: &mut Vec<Page>, name: &str) -> Vec<Page> {
    let thing = words::tokens(name);
    let mut events: Vec<(Page, Vec<Page>)> = Vec::new();
    for page in std::mem::take(pages) {
        let mut before = events.iter_mut().filter(|_| page.is_story);
        let same = before
            .find(|(first, _)| first.is_story && one_event(&first.title, &page.title, &thing));
        match same {
            Some((_, others)) => others.push(page),
            None => events.push((page, Vec::new())),
        }
    }
    let mut retold = Vec::new();
    for (mut page, mut others) in events {
        // The plainest title says what happened.
        let long = |page: &Page| page.title.chars().count();
        let plain = others
            .iter_mut()
            .filter(|page| words::names(&page.title, &thing))
            .min_by_key(|page| long(page));
        if let Some(plain) = plain.filter(|plain| long(plain) < long(&page)) {
            std::mem::swap(plain, &mut page);
        }
        let mut sites: Vec<&str> = others.iter().map(|page| &*page.site).collect();
        sites.dedup();
        let more = sites.len().saturating_sub(PAPERS);
        let last = match more {
            0 => sites.pop().map(str::to_owned),
            n => Some(format!("{n} more")),
        };
        sites.truncate(PAPERS);
        if let Some(last) = last {
            let named = match sites.is_empty() {
                true => last,
                false => format!("{} and {last}", sites.join(", ")),
            };
            page.good.words = Some(format!("Also in {named}."));
        }
        pages.push(page);
        retold.extend(others);
    }
    retold
}

#[test]
fn an_event_is_told_once_with_the_papers_that_have_it() {
    let story = |site: &str, title: &str| Page {
        is_story: true,
        ..found(site, title, "")
    };
    let mut pages = vec![
        story("Harbour Post", "Nordhem potwierdza wyciek danych klientów"),
        story("Coast Daily", "Wyciekły dane w sieci Nordhem"),
        found("Shore Guide", "Nordhem: dane i wyciek", ""),
        story("Pier News", "Nordhem opens a shop by the sea"),
        story("Tide", "Polacy mają problem: wyciek danych z Nordhem"),
    ];
    let retold = gather(&mut pages, "Nordhem");
    let sites = |pages: &[Page]| pages.iter().map(|p| p.site.clone()).collect::<Vec<_>>();
    // The plainest title leads.
    assert_eq!(sites(&pages), ["Coast Daily", "Shore Guide", "Pier News"]);
    assert_eq!(sites(&retold), ["Harbour Post", "Tide"]);
    let words = pages[0].good.words.as_deref();
    assert_eq!(words, Some("Also in Harbour Post and Tide."));
    assert_eq!(pages[2].good.words, None);
}

#[cfg(test)]
pub(super) fn found(site: &str, title: &str, text: &str) -> Page {
    let url = url::Url::parse(&format!("https://{}.example/", site.len())).unwrap();
    Page {
        door: None,
        id: site.into(),
        at: Some(url.clone()),
        url,
        title: title.into(),
        site: site.into(),
        by: None,
        icon: None,
        text: Some(text.to_owned()).filter(|t| !t.is_empty()),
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

#[test]
fn a_page_says_what_only_it_has() {
    let story = "Two sisters walk the whole coast in one summer after their father dies.";
    let again = "Two sisters set out along the coast one summer when their father dies.";
    let mut rated = found("Shore Films", "The Long Shore (2010)", again);
    rated.rating = Some(("8.1/10".into(), 12_900));
    let mut few = found("Reels", "The Long Shore", again);
    few.rating = Some(("1/10".into(), 2));
    let mut shop = found(
        "Corner Shop",
        "The Long Shore : Ada Marsh, Ben Holloway",
        again,
    );
    shop.price = Some("$12".into());
    let mut paper = found("The Tide", "Why The Long Shore ends in the rain", "");
    paper.when = Some("Dec 3, 2026".into());
    let place = "A guide to every beach, harbour and lighthouse where scenes were filmed.";
    let mut sheet = Sheet {
        name: "The Long Shore".into(),
        words: Some(story.into()),
        people: vec!["Ada Marsh".into(), "Ben Holloway".into()],
        jumps: vec![Jump {
            id: "0".into(),
            name: "Tide TV".into(),
            note: Some("Subscription".into()),
            url: url::Url::parse("https://tide.example/").unwrap(),
            at: None,
        }],
        pages: vec![
            rated,
            few,
            shop,
            paper,
            found("Tide TV", "Watch The Long Shore", again),
            found("Coast Paths", "The Long Shore", place),
        ],
        ..Sheet::default()
    };
    sheet.weigh();
    let told = |sheet: &Sheet| -> Vec<(String, String, bool)> {
        let good = sheet.pages.iter().map(|p| p.good.clone());
        good.map(|g| (g.title, g.note, g.words.is_some())).collect()
    };
    let want = |title: &str, note: &str, words| (title.to_owned(), note.to_owned(), words);
    let kept = [
        want("8.1/10 · 12.9K ratings", "", false),
        want("$12", "", false),
        want("Why The Long Shore ends in the rain", "Dec 3, 2026", false),
        want("The Long Shore", "", true),
        want("The Long Shore", "", false),
        want("Watch The Long Shore", "Subscription", false),
    ];
    assert_eq!(told(&sheet), kept);
    // The one that says nothing waits, one that stands among the ways, and a
    // long one in a row of short ones.
    let behind: Vec<_> = sheet.pages[3..].iter().map(|p| &*p.site).collect();
    assert_eq!(behind, ["Coast Paths", "Reels", "Tide TV"]);
    assert_eq!(sheet.behind, 3);
    // Where nobody tells the story, the first page that has it does.
    sheet.words = None;
    sheet.weigh();
    let words: Vec<_> = told(&sheet)
        .into_iter()
        .map(|(_, _, words)| words)
        .collect();
    assert_eq!(words, [false, false, false, true, true, false]);
    assert_eq!(sheet.behind, 1);
    // What stands beside the name is not said again on a card.
    let shore = sheet.pages.iter().find(|p| p.site == "Shore Films");
    let of = shore.map(|page| page.url.clone());
    sheet.figures = vec![Figure {
        value: "8.1/10".into(),
        note: "Shore Films".into(),
        of,
        ask: None,
    }];
    sheet.words = Some(story.into());
    sheet.weigh();
    let titles = |sheet: &Sheet| sheet.pages.iter().map(|p| p.good.title.clone()).collect();
    let told: Vec<String> = titles(&sheet);
    assert!(!told.iter().any(|title| title.contains("ratings")));
}

#[test]
fn a_card_among_full_ones_is_no_hole() {
    let story = "Two sisters walk the whole coast in one summer after their father dies.";
    let mut sheet = Sheet {
        name: "The Long Shore".into(),
        words: Some(story.into()),
        pages: vec![
            found(
                "Paths",
                "Coast paths",
                "Every beach, harbour and lighthouse on one map.",
            ),
            found(
                "Songs",
                "Its songs",
                "Fourteen pieces for piano, written within a week.",
            ),
            found("Tide", "How it was made", story),
        ],
        ..Sheet::default()
    };
    sheet.weigh();
    assert_eq!(sheet.behind, 0);
    assert!(sheet.pages.iter().all(|page| page.good.words.is_some()));
}

#[test]
fn many_people_are_told_in_short() {
    for (count, want) in [
        (364, "364"),
        (1_000, "1K"),
        (8_100, "8.1K"),
        (119_251, "119K"),
        (2_900_709, "2.9M"),
        (4_000_000, "4M"),
    ] {
        assert_eq!(many(count), want);
    }
    assert_eq!(raters("(503 k)"), "503K ratings");
    assert_eq!(raters("502,536 Google reviews"), "502,536 Google reviews");
    assert_eq!(raters("12.781 reviews"), "12,781 reviews");
}

#[test]
fn a_bare_row_and_a_shop_that_comes_again_wait_behind_the_others() {
    let row = |site: &str, title: &str, price: Option<&str>| Page {
        price: price.map(str::to_owned),
        ..found(site, title, "")
    };
    let mut sheet = Sheet {
        pages: vec![
            row("Shore Shop", "The lamp", Some("$20")),
            row("Shore Shop", "The lamp in green", Some("$20")),
            row("Harbour", "Lamp", None),
            row("Corner", "The lamp, used", Some("$12")),
            found("Tide", "How to choose a lamp", "Look at the switch first."),
        ],
        ..Sheet::default()
    };
    sheet.set_behind();
    let titles: Vec<_> = sheet.pages.iter().map(|p| &*p.title).collect();
    assert_eq!(
        titles,
        [
            "The lamp",
            "The lamp, used",
            "How to choose a lamp",
            "The lamp in green",
            "Lamp"
        ]
    );
    assert_eq!((sheet.behind, sheet.first_pages()), (2, 3));
    // An engine that says nothing of any page keeps its order.
    sheet.pages.clear();
    sheet.behind = 0;
    sheet.pages = ["a", "b", "c"].map(|title| row(title, title, None)).into();
    sheet.pages[2].price = Some("$1".into());
    sheet.set_behind();
    assert_eq!((sheet.behind, &*sheet.pages[0].title), (0, "a"));
}
