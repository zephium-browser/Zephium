//! How the air is in a town.

use super::{town::town, About, Asked};

const ASKING: [&str; 12] = [
    "air quality",
    "air pollution",
    "jakosc powietrza",
    "zanieczyszczenie powietrza",
    "stan powietrza",
    "luftqualitat",
    "luftverschmutzung",
    "feinstaub",
    "smog",
    "powietrze",
    "pm2.5",
    "pm10",
];
const BESIDE: [&str; 16] = [
    "in", "w", "we", "the", "is", "today", "now", "dzis", "dzisiaj", "teraz", "heute", "jetzt",
    "jaka", "jakie", "jest", "wie",
];

pub(super) fn air(words: &str) -> Option<About> {
    let mut asked = Asked::new(words);
    if !asked.take(&ASKING) {
        return None;
    }
    asked.take(&BESIDE);
    town(asked.rest()).map(|place| About::Air { place })
}
