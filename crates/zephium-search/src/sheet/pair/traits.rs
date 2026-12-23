//! What the pages of a thing say makes it different from others of its kind:
//! how long it runs, and what it weighs.

use super::super::{Page, Sheet};
use regex::Regex;
use std::sync::LazyLock;

struct Trait {
    name: &'static str,
    /// The figure, with the words that tell what it is of, on either side.
    said: Regex,
    unit: fn(&str) -> &'static str,
    /// The most that is said of it counts: "5 hours after ten minutes" is not
    /// how long it runs.
    most: bool,
}

impl Trait {
    /// All that `words` say of it.
    fn read<'a>(&'a self, words: &'a str) -> impl Iterator<Item = (f32, String)> + 'a {
        self.said.captures_iter(words).filter_map(|found| {
            let part = |a: &str, b: &str| found.name(a).or(found.name(b)).map(|m| m.as_str());
            let much = part("much", "much2")?.replace(',', ".");
            let unit = (self.unit)(part("unit", "unit2")?);
            Some((much.parse().ok()?, format!("{much} {unit}")))
        })
    }
}

/// Between a figure and its words there are no more than a few others.
const NEAR: &str = r"[^.!?|;\d]{0,24}";

fn hours(_: &str) -> &'static str {
    "hours"
}

fn weight(unit: &str) -> &'static str {
    match unit.to_lowercase().as_str() {
        "kg" => "kg",
        "oz" | "ounces" => "oz",
        "lb" | "lbs" | "pounds" => "lb",
        _ => "g",
    }
}

fn all() -> &'static [Trait] {
    static ALL: LazyLock<Vec<Trait>> = LazyLock::new(|| {
        let said = |figure: &str, words: &str| {
            let pattern = format!(
                r"(?i)\b(?:{figure}\b{NEAR}\b(?:{words})|(?:{words})\w*{NEAR}\b{})",
                figure
                    .replace("<much>", "<much2>")
                    .replace("<unit>", "<unit2>")
            );
            Regex::new(&pattern).expect("a pattern")
        };
        let trait_of = |name, figure: &str, words: &str, unit, most| Trait {
            name,
            said: said(figure, words),
            unit,
            most,
        };
        vec![
            trait_of(
                "Battery",
                r"(?P<much>\d{1,3})[\s\u{a0}-]?(?P<unit>h|hrs?|hours?|godz(?:in|iny)?|std|stunden|heures|horas|ore)",
                "battery|playtime|play time|playback|bateri|akumulator|odtwarzani|akku|laufzeit|autonomi|batteri",
                hours,
                true,
            ),
            trait_of(
                "Weight",
                r"(?P<much>\d{1,4}(?:[.,]\d{1,2})?)[\s\u{a0}]?(?P<unit>g|grams?|gram(?:ów|y)?|gramm|kg|oz|ounces|lbs?|pounds)",
                "weigh|waga|waży|gewicht|wiegt|poids|pèse|peso|pesa",
                weight,
                false,
            ),
        ]
    });
    &ALL
}

/// Each with the page that says it. What only one of two things has is left
/// out later, as nothing can be held against it.
pub(super) fn of(sheet: &Sheet) -> impl Iterator<Item = (&'static str, String, &Page)> {
    let pages = || sheet.pages.iter().filter(|page| !page.is_story);
    all().iter().filter_map(move |kind| {
        let said = pages().flat_map(|page| {
            let words = [Some(&page.title), page.text.as_ref()]
                .into_iter()
                .flatten();
            words
                .flat_map(|words| kind.read(words))
                .map(move |it| (it, page))
        });
        let ((_, value), page) = said.reduce(|best, one| {
            // The first of those that say the same.
            let is_more = kind.most && one.0 .0 > best.0 .0;
            if is_more {
                one
            } else {
                best
            }
        })?;
        Some((kind.name, value, page))
    })
}

#[test]
fn what_a_page_says_of_it_is_read_from_its_words() {
    let read = |words: &str| {
        let told = |kind: &'static Trait| {
            let all: Vec<String> = kind.read(words).map(|(_, value)| value).collect();
            all.into_iter()
                .map(|value| format!("{} {value}", kind.name))
        };
        all().iter().flat_map(told).collect::<Vec<_>>()
    };
    assert_eq!(read("Up to 30 Hrs of Battery, black"), ["Battery 30 hours"]);
    assert_eq!(read("Up to 24 hours of playtime"), ["Battery 24 hours"]);
    assert_eq!(
        read("Czas pracy baterii do 30 godzin, waga 250 g"),
        ["Battery 30 hours", "Weight 250 g"]
    );
    assert_eq!(read("It weighs only 1.2 kg"), ["Weight 1.2 kg"]);
    assert_eq!(
        read("Ten minutes give 5 hours of playback; 40 hours of battery"),
        ["Battery 5 hours", "Battery 40 hours"]
    );
    // How fast it is charged, when it comes, and how old it is.
    assert!(read("Delivery in 24 hours. Battery included").is_empty());
    assert!(read("A battery with 3 000 mAh").is_empty());
    assert!(read("Reviewed 3 hours ago").is_empty());
}
