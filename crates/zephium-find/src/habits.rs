//! What a person picks, for which words, and at which hour. It stays on this
//! computer, is small, and forgets what is no longer done.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

/// The most things and the most words it remembers.
const USES: usize = 200;
const WORDS: usize = 300;
/// And the most words of their own.
const GIVEN: usize = 100;
/// The most room it takes where it is kept, and the longest thing it keeps.
const ROOM: usize = 60_000;
const KEY: usize = 512;
/// Longer than this nobody types to open something.
const TYPED: usize = 24;
/// A habit is half as strong after two weeks without it.
const HALF: f32 = 14. * 24.;
/// The most sums and currencies, and the longest sum.
const SUMS: usize = 6;
const MONEY: usize = 6;
const SUM: usize = 40;
/// The day in parts of three hours.
const PARTS: usize = 8;

/// When something happened: the hour since 1970, and the hour of the day.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Moment {
    pub hour: i64,
    pub of_day: u8,
}

impl Moment {
    pub fn now() -> Self {
        let now = jiff::Zoned::now();
        Self {
            hour: now.timestamp().as_second() / 3600,
            of_day: now.hour() as u8,
        }
    }
    fn part(self) -> usize {
        usize::from(self.of_day) * PARTS / 24 % PARTS
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Use {
    key: String,
    count: f32,
    last: i64,
    parts: [f32; PARTS],
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Word {
    typed: String,
    key: String,
    count: f32,
    last: i64,
}

fn faded(count: f32, last: i64, now: Moment) -> f32 {
    count * 0.5f32.powf((now.hour - last).max(0) as f32 / HALF)
}

/// A short word the person gave to something themselves.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Given {
    pub word: String,
    pub key: String,
    /// What it was called then.
    pub name: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Habits {
    #[serde(default)]
    given: Vec<Given>,
    #[serde(default)]
    uses: Vec<Use>,
    #[serde(default)]
    words: Vec<Word>,
    /// Sums as they were typed, each with what it came to, the last one first.
    #[serde(default)]
    sums: Vec<(String, String)>,
    /// Currencies they asked for, the last one first.
    #[serde(default)]
    money: Vec<String>,
}

/// What these words led to before.
pub struct Leaning<'a> {
    by_key: HashMap<&'a str, f32>,
    /// Picked for exactly these words, whatever its name is.
    pub meant: Vec<&'a str>,
    /// Picked while these words were typed, further or not so far.
    pub used: Vec<&'a str>,
}

impl Leaning<'_> {
    pub fn of(&self, key: &str) -> f32 {
        self.by_key.get(key).copied().unwrap_or_default()
    }
}

impl Habits {
    pub fn read(bytes: &[u8]) -> Self {
        let mut habits: Self = serde_json::from_slice(bytes).unwrap_or_default();
        habits.uses.truncate(USES);
        habits.words.truncate(WORDS);
        habits
    }
    /// What was not done for longest is dropped where there is no room.
    pub fn write(&self) -> Vec<u8> {
        let mut kept = self.clone();
        loop {
            let bytes = serde_json::to_vec(&kept).unwrap_or_default();
            if bytes.len() <= ROOM {
                return bytes;
            }
            kept.uses.sort_by_key(|u| std::cmp::Reverse(u.last));
            kept.words.sort_by_key(|w| std::cmp::Reverse(w.last));
            kept.uses.truncate(kept.uses.len() * 3 / 4);
            kept.words.truncate(kept.words.len() * 3 / 4);
        }
    }
    pub fn is_empty(&self) -> bool {
        self.uses.is_empty()
    }

    /// The person's own word for something. It means one thing, and a thing
    /// has one; an empty word takes it away.
    pub fn give(&mut self, word: &str, key: &str, name: &str) -> bool {
        let word = crate::fit::fold(word.trim());
        if key.is_empty() || key.len() > KEY || word.chars().count() > TYPED {
            return false;
        }
        self.given.retain(|g| g.key != key && g.word != word);
        if word.is_empty() {
            return true;
        }
        let room = self.given.len() < GIVEN;
        if room {
            self.given.push(Given {
                word,
                key: key.to_owned(),
                name: name.chars().take(TYPED * 4).collect(),
            });
        }
        room
    }
    pub fn given_to(&self, words: &str) -> Option<&Given> {
        let word = crate::fit::fold(words.trim());
        self.given.iter().find(|g| g.word == word)
    }
    pub fn word_of(&self, key: &str) -> Option<&str> {
        let given = self.given.iter().find(|g| g.key == key)?;
        Some(&given.word)
    }

    /// The person typed this and picked that. Without a key they searched for
    /// the words, so whatever these led to counts for less.
    pub fn learn(&mut self, typed: &str, key: &str, now: Moment) {
        if key.len() > KEY {
            return;
        }
        if !key.is_empty() {
            self.used(key, now);
        }
        let typed = crate::fit::fold(typed.trim());
        if typed.is_empty() || typed.chars().count() > TYPED {
            return;
        }
        for word in self.words.iter_mut().filter(|w| w.typed == typed) {
            if word.key != key {
                word.count *= 0.6;
            }
        }
        if key.is_empty() {
            return;
        }
        let known = |w: &&mut Word| w.typed == typed && w.key == key;
        if let Some(word) = self.words.iter_mut().find(known) {
            word.count = faded(word.count, word.last, now) + 1.;
            word.last = now.hour;
            return;
        }
        self.words.push(Word {
            typed,
            key: key.to_owned(),
            count: 1.,
            last: now.hour,
        });
        if self.words.len() > WORDS {
            drop_least(&mut self.words, |w| faded(w.count, w.last, now));
        }
    }

    fn used(&mut self, key: &str, now: Moment) {
        if let Some(known) = self.uses.iter_mut().find(|u| u.key == key) {
            let less = faded(1., known.last, now);
            known.count = known.count * less + 1.;
            known.parts.iter_mut().for_each(|part| *part *= less);
            known.parts[now.part()] += 1.;
            known.last = now.hour;
            return;
        }
        let mut parts = [0.; PARTS];
        parts[now.part()] = 1.;
        self.uses.push(Use {
            key: key.to_owned(),
            count: 1.,
            last: now.hour,
            parts,
        });
        if self.uses.len() > USES {
            drop_least(&mut self.uses, |u| faded(u.count, u.last, now));
        }
    }

    /// These are at hand from the first day, in this order, until what the
    /// person really opens is known better.
    pub fn at_hand(&mut self, keys: &[String], now: Moment) {
        const SOME: f32 = 3.;
        let new = keys
            .iter()
            .filter(|key| !key.is_empty() && key.len() <= KEY);
        for (n, key) in new.enumerate() {
            if self.uses.len() >= USES || self.uses.iter().any(|u| u.key == *key) {
                continue;
            }
            let count = SOME - n as f32 / USES as f32;
            self.uses.push(Use {
                key: key.clone(),
                count,
                last: now.hour,
                parts: [count / PARTS as f32; PARTS],
            });
        }
    }

    /// How often this is opened, of late more than long ago.
    pub fn often(&self, key: &str, now: Moment) -> f32 {
        let known = self.uses.iter().find(|u| u.key == key);
        known.map_or(0., |u| faded(u.count, u.last, now))
    }

    /// They worked this out here, and it came to that.
    pub fn worked_out(&mut self, words: &str, value: &str) {
        let words = words.trim();
        if let Some((_, from, to)) = zephium_search::money(words) {
            for code in [from, to] {
                self.money.retain(|known| *known != code);
                self.money.insert(0, code);
            }
            self.money.truncate(MONEY);
        } else if words.len() <= SUM {
            self.sums.retain(|(known, _)| known != words);
            self.sums.insert(0, (words.to_owned(), value.to_owned()));
            self.sums.truncate(SUMS);
        }
    }
    pub fn sums(&self) -> &[(String, String)] {
        &self.sums
    }
    pub fn money(&self) -> &[String] {
        &self.money
    }

    /// What was worked out goes with the rest of their history.
    pub fn forget_figures(&mut self) -> bool {
        let any = !self.sums.is_empty() || !self.money.is_empty();
        self.sums.clear();
        self.money.clear();
        any
    }

    /// Drops everything that is no longer to be remembered, and says whether
    /// there was any.
    pub fn forget(&mut self, gone: impl Fn(&str) -> bool) -> bool {
        let before = self.uses.len() + self.words.len();
        self.uses.retain(|u| !gone(&u.key));
        self.words.retain(|w| !gone(&w.key));
        before != self.uses.len() + self.words.len()
    }

    pub fn leaning(&self, typed: &str, now: Moment) -> Leaning<'_> {
        let mut by_key: HashMap<&str, f32> = HashMap::new();
        let mut meant: Vec<(&str, f32)> = Vec::new();
        let mut used = Vec::new();
        for known in &self.uses {
            let often = (1. + faded(known.count, known.last, now)).log2() * 9.;
            by_key.insert(&known.key, often.min(35.));
        }
        for word in &self.words {
            let exact = word.typed == typed;
            if !exact && !word.typed.starts_with(typed) && !typed.starts_with(&word.typed) {
                continue;
            }
            let count = faded(word.count, word.last, now);
            let strong = 90. * count / (count + 1.) * if exact { 1. } else { 0.5 };
            let all = by_key.entry(&word.key).or_default();
            // The best word counts, not every beginning of it.
            *all = all.max(strong + (*all).min(35.));
            if count > 0.4 {
                used.push(word.key.as_str());
                if exact {
                    meant.push((&word.key, count));
                }
            }
        }
        meant.sort_by(|a, b| b.1.total_cmp(&a.1));
        Leaning {
            by_key,
            meant: meant.into_iter().map(|(key, _)| key).collect(),
            used,
        }
    }

    /// What is likely wanted at this hour, the likeliest first.
    pub fn likely(&self, now: Moment) -> Vec<&str> {
        let mut all: Vec<_> = self
            .uses
            .iter()
            .map(|u| {
                let fresh = faded(1., u.last, now);
                let (part, all) = (u.parts[now.part()], u.parts.iter().sum::<f32>());
                let near =
                    u.parts[(now.part() + 1) % PARTS] + u.parts[(now.part() + PARTS - 1) % PARTS];
                let hour = (part + near * 0.4) / all.max(1.);
                (u.key.as_str(), u.count * fresh * (0.3 + hour))
            })
            .collect();
        all.sort_by(|a, b| b.1.total_cmp(&a.1));
        all.into_iter().map(|(key, _)| key).collect()
    }
}

fn drop_least<T>(all: &mut Vec<T>, worth: impl Fn(&T) -> f32) {
    let least = all
        .iter()
        .enumerate()
        .min_by(|a, b| worth(a.1).total_cmp(&worth(b.1)));
    if let Some((i, _)) = least {
        all.swap_remove(i);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_learns_the_word_and_the_hour_and_forgets() {
        let at = |day: i64, of_day: u8| Moment {
            hour: day * 24 + i64::from(of_day),
            of_day,
        };
        let mut habits = Habits::default();
        for day in 0..6 {
            habits.learn("", "app:mail", at(day, 8));
            habits.learn("m", "app:music", at(day, 20));
        }
        assert_eq!(habits.likely(at(6, 8))[0], "app:mail");
        assert_eq!(habits.likely(at(6, 21))[0], "app:music");
        assert!(
            habits.leaning("m", at(6, 8)).of("app:music")
                > habits.leaning("x", at(6, 8)).of("app:music")
        );
        // The same word for something else soon means that.
        habits.learn("m", "app:mail", at(6, 9));
        habits.learn("m", "app:mail", at(6, 9));
        habits.learn("m", "app:mail", at(6, 9));
        let now = habits.leaning("m", at(6, 9));
        assert!(now.of("app:mail") > now.of("app:music"));
        let kept = Habits::read(&habits.write());
        assert_eq!(kept.likely(at(6, 8)), habits.likely(at(6, 8)));
        habits.forget(|key| key.starts_with("app:mu"));
        assert!(!habits.likely(at(6, 8)).contains(&"app:music"));
        for words in ["2 * 3", "20 usd in eur", "2 * 3", "5 gbp in usd", "7 + 1"] {
            habits.worked_out(words, "");
        }
        let sums: Vec<_> = habits.sums().iter().map(|sum| sum.0.as_str()).collect();
        assert_eq!(sums, ["7 + 1", "2 * 3"]);
        assert_eq!(habits.money(), ["USD", "GBP", "EUR"]);
        // What was at hand elsewhere is so here, in its order, and not before
        // what is done every day.
        let hand = ["app:maps", "app:mail", "app:chess"].map(String::from);
        habits.at_hand(&hand, at(6, 8));
        let likely = habits.likely(at(6, 8));
        assert_eq!(likely[0], "app:mail");
        assert_eq!(likely[1..], ["app:maps", "app:chess"]);
        // A long text is never kept as a word.
        habits.learn(&"secret ".repeat(9), "app:mail", at(7, 1));
        assert!(!String::from_utf8(habits.write())
            .unwrap()
            .contains("secret"));
    }
}
