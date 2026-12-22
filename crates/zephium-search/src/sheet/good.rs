//! What a page about a thing is good for. Under its name everything found
//! tells the same story, so a page says what only that page has: how people
//! rate it there, how it is seen or bought, or what nobody has told yet.

use std::collections::HashSet;

use super::{names, same, Jump, Page, Sheet, FIRST_CARDS};
use crate::words::joined;

/// What a handful of people think is no figure.
pub(super) const LEAST_VOTES: u64 = 25;
/// How much of a passage may have been said before.
const SAID: f32 = 0.4;
/// The same story in other words shares fewer of them.
const RETOLD: f32 = 0.35;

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
fn many(count: u64) -> String {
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

/// Who rates it, as the engine writes that: "502,536 Google reviews", or only
/// "(503 k)".
pub(super) fn raters(raw: &str) -> String {
    let raw = raw.trim_matches(['(', ')', ' ']);
    let count = raw.trim_end_matches(['k', 'K', 'M']).trim_end();
    if count.is_empty() || !count.chars().all(|c| !c.is_alphabetic()) {
        return raw.to_owned();
    }
    format!(
        "{count}{} ratings",
        raw[count.len()..].trim().to_uppercase()
    )
}

/// How people rate it at `page`, by enough of them.
pub(super) fn rated(page: &Page) -> Option<(&str, u64)> {
    let (value, by) = page.rating.as_ref()?;
    (*by >= LEAST_VOTES).then_some((value, *by))
}

/// What can be had there: the best of what is known.
fn had(page: &Page, jumps: &[Jump]) -> Option<String> {
    if let Some((value, by)) = rated(page) {
        return Some(format!("{value} · {} ratings", many(by)));
    }
    let site = names::service(&page.site);
    let seen = jumps.iter().filter(|j| same(&j.name, site));
    let seen = seen.filter_map(|j| j.note.clone()).next();
    seen.or_else(|| page.price.clone())
        .or_else(|| page.offers.clone())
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

/// What kind of site it is.
fn kind(page: &Page) -> Option<String> {
    let kind = crate::catalog::kind(&page.site, page.at.as_ref()?)?;
    (!joined(&page.site).contains(&joined(kind))).then(|| kind.to_owned())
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
            let had = had(page, &self.jumps);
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
            let title = title
                .or_else(|| had.take())
                .or_else(|| kind(page).filter(|_| words.is_none()));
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
        let around = self.pages.split_off(from);
        let (mut all, rest): (Vec<_>, Vec<_>) = around.into_iter().partition(|page| {
            page.good.words.is_some() || !page.good.note.is_empty() || !named(page)
        });
        // One or two of them make no row.
        self.behind = if all.len() > 2 { rest.len() } else { 0 };
        let end = all.len();
        all.extend(rest);
        // A long card among short ones stands in a row of holes. What it is
        // good for stands in its title.
        let row = all.len().min(FIRST_CARDS);
        let long = all[..row].iter().filter(|p| p.good.words.is_some()).count();
        if long > 0 && long * 2 < row {
            all[..end].sort_by_key(|page| named(page));
            let others = all[..end].iter().filter(|page| !named(page)).count();
            if others > 2 {
                self.behind = all.len() - others;
            }
            for page in all[..row].iter_mut().filter(|page| !named(page)) {
                page.good.words = None;
            }
        }
        self.pages.extend(all);
    }
}

#[cfg(test)]
fn found(site: &str, title: &str, text: &str) -> Page {
    let url = url::Url::parse(&format!("https://{}.example/", site.len())).unwrap();
    Page {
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
    shop.offers = Some("Free delivery".into());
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
        want("Free delivery", "", false),
        want("Why The Long Shore ends in the rain", "Dec 3, 2026", false),
        want("Watch The Long Shore", "Subscription", false),
        want("The Long Shore", "", true),
        want("The Long Shore", "", false),
    ];
    assert_eq!(told(&sheet), kept);
    // The one that says nothing waits.
    assert_eq!((sheet.behind, &*sheet.pages[5].site), (1, "Reels"));
    // Where nobody tells the story, the first page that has it does.
    sheet.words = None;
    sheet.weigh();
    let words: Vec<_> = told(&sheet)
        .into_iter()
        .map(|(_, _, words)| words)
        .collect();
    assert_eq!(words, [false, false, false, false, true, true]);
    assert_eq!(sheet.behind, 0);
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
    sheet.pages.truncate(0);
    sheet.behind = 0;
    sheet.pages = ["a", "b", "c"].map(|title| row(title, title, None)).into();
    sheet.pages[2].price = Some("$1".into());
    sheet.set_behind();
    assert_eq!((sheet.behind, &*sheet.pages[0].title), (0, "a"));
}
