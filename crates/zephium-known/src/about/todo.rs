//! What to see in a town.

use super::{town::town, About, Asked};

const ASKING: [&str; 15] = [
    "co warto zobaczyc",
    "co zobaczyc",
    "atrakcje",
    "things to do",
    "what to see",
    "what to do",
    "top sights",
    "sights",
    "attractions",
    "sehenswurdigkeiten",
    "was sehen",
    "was ansehen",
    "zwiedzanie",
    "to see",
    "to visit",
];
const BESIDE: [&str; 6] = ["w", "we", "in", "the", "best", "top"];

pub(super) fn todo(words: &str) -> Option<About> {
    let mut asked = Asked::new(words);
    if !asked.take(&ASKING) {
        return None;
    }
    asked.take(&BESIDE);
    town(asked.rest()).map(|place| About::ThingsToDo { place })
}
