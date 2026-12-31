//! Whether a short search is one of the questions that have a living answer,
//! and what it asks. Better to say no: a rule takes a search only where every
//! word of it is accounted for.

use serde::Serialize;

use crate::words::fold;

mod air;
mod code;
mod days_off;
mod food;
mod private;
mod release;
mod support;
mod team;
mod todo;
mod town;
mod weak;
mod word;

#[cfg(test)]
mod tests;

pub(crate) use food::barcode;
pub(crate) use private::sendable;
pub(crate) use release::part;
pub(crate) use team::{of as team, Team};

/// A question with a living answer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub enum About {
    /// Days off work. `region` is empty or a code as "DE-BY"; no `year`
    /// means the ones to come.
    Holidays {
        country: String,
        region: String,
        year: Option<i16>,
    },
    /// School holidays. `which` is "winter", "summer" or empty for the next.
    School {
        country: String,
        region: String,
        which: String,
    },
    /// The Sundays on which shops are open.
    Shops {
        country: String,
    },
    Word {
        word: String,
        language: String,
    },
    Food {
        name_or_code: String,
    },
    Air {
        place: String,
    },
    Match {
        team: String,
    },
    Support {
        product: String,
    },
    Trouble {
        words: String,
    },
    Release {
        repo_or_name: String,
    },
    Weak {
        package: String,
        version: String,
        /// "npm", "PyPI", "crates.io", or empty where the words name none.
        ecosystem: String,
    },
    ThingsToDo {
        place: String,
    },
}

/// One word of a search: as written, and folded.
struct Word {
    raw: String,
    plain: String,
    used: bool,
}

/// A search being read: each rule marks the words it understands, and takes
/// the search only where none, or only its subject, are left.
struct Asked {
    words: Vec<Word>,
}

impl Asked {
    fn new(text: &str) -> Self {
        let words = text
            .split_whitespace()
            .filter_map(|raw| {
                let raw = raw.trim_matches(|c: char| "?!.,;:\"'()[]{}„”“«»".contains(c));
                (!raw.is_empty()).then(|| Word {
                    raw: raw.to_owned(),
                    plain: fold(raw),
                    used: false,
                })
            })
            .collect();
        Self { words }
    }

    /// Marks every run of words that is one of the phrases, written folded;
    /// whether there was any.
    fn take(&mut self, phrases: &[&str]) -> bool {
        let mut any = false;
        for phrase in phrases {
            let long = phrase.split(' ').count();
            let mut at = 0;
            while at + long <= self.words.len() {
                let window = &mut self.words[at..at + long];
                let said: Vec<&str> = window.iter().map(|w| w.plain.as_str()).collect();
                if window.iter().all(|w| !w.used) && said.join(" ") == *phrase {
                    window.iter_mut().for_each(|w| w.used = true);
                    any = true;
                    at += long;
                } else {
                    at += 1;
                }
            }
        }
        any
    }

    /// The words no rule has accounted for.
    fn rest(&self) -> impl Iterator<Item = &Word> {
        self.words.iter().filter(|w| !w.used)
    }

    fn done(&self) -> bool {
        self.rest().next().is_none()
    }

    fn year(&mut self) -> Option<i16> {
        let mut year = None;
        for word in self.words.iter_mut().filter(|w| !w.used) {
            if let Ok(number @ 2024..=2035) = word.plain.parse::<i16>() {
                (year, word.used) = (Some(number), true);
            }
        }
        year
    }
}

/// The words, the person's country and the language they read.
type Rule = fn(&str, &str, &str) -> Option<About>;

/// `country` is the person's, as "PL"; `language` the one they read. None
/// where the search is not plainly one of these questions, or holds what is
/// not to be sent anywhere.
pub fn about(words: &str, country: &str, language: &str) -> Option<About> {
    // A bar code is the one long number that may be sent.
    let number = words.split_whitespace().any(barcode);
    if words.chars().count() > private::MAX_ASKED || !sendable(words) && !number {
        return None;
    }
    if number {
        return food::food(words);
    }
    let country = country.to_ascii_uppercase();
    let rules: [Rule; 12] = [
        |words, country, _| days_off::shops(Asked::new(words), country),
        |words, country, _| days_off::school(Asked::new(words), country),
        |words, country, _| days_off::holidays(Asked::new(words), country),
        |words, _, _| support::support(words),
        |words, _, _| release::release(words),
        |words, _, _| weak::weak(words),
        |words, _, _| air::air(words),
        |words, _, _| team::next(words),
        |words, _, _| todo::todo(words),
        |words, _, _| code::trouble(words),
        |words, _, _| word::meaning(words),
        |words, _, _| food::food(words),
    ];
    rules
        .iter()
        .find_map(|rule| rule(words, &country, language))
}
