//! Whether what it wrote has all they asked for: as many pages open as they
//! said, a price and a second choice for what they would buy, each place of a
//! plan once. It is asked of the finished words, once, before they are seen.
use super::speech::{Draft, UNSEEN};
use super::*;
use crate::workspace::answer::layout::Stands;
use std::collections::HashMap;

impl<H: Host + Checkpoints + 'static> Run<H> {
    pub(super) fn lacks(&self, draft: &Draft, words: &str, whole: bool) -> Option<String> {
        if self.state.request.beside || self.pages() == 0 {
            return None;
        }
        let mut lacks: Vec<_> = self.unopened().into_iter().collect();
        // It wrote it anew once already, for what weighs more.
        if !self.state.chat.filling {
            lacks.extend(self.unsettled(draft, words));
            lacks.extend(self.unplanned(draft, words, whole));
        }
        (!lacks.is_empty()).then(|| {
            let lacks = lacks.join("\n- ");
            format!("Before they see it:\n- {lacks}\nThen write the whole answer again. {UNSEEN}")
        })
    }

    /// It looked twice for what they want opened. More looking only finds what
    /// a page doesn't say.
    pub(super) fn enough(&self) -> Option<String> {
        let looked = |a: &&Activity| matches!(a, Activity::Search(_));
        let looked = self.state.record.iter().filter(looked).count();
        (looked > 1 && self.pages() > 0).then(|| self.unopened())?
    }

    /// The same for what is sent back for more anyway.
    pub(super) fn and_lacks(&self, draft: &Draft, words: &str, ask: String) -> String {
        match self.unsettled(draft, words).filter(|_| self.pages() > 0) {
            Some(more) => format!("{ask}\nAnd have in it then:\n- {more}"),
            None => ask,
        }
    }

    /// They told it to open what it finds, and less than that stands open.
    fn unopened(&self) -> Option<String> {
        let request = &self.state.request;
        if !self.host.has_hands() || !request.typed {
            return None;
        }
        fewer(&request.words, &self.state.did).map(|(wanted, open)| {
            format!("They told you to open what you find, {wanted} of it, and {open} stands open. Open the rest now with do_here, at the addresses you read: those that come nearest to what they said. A price or a day you could not read keeps none of them closed. Go by the figure the page does give, and say in half a sentence what is still open.")
        })
    }

    /// Something to buy without what it costs today, or without another one.
    fn unsettled(&self, draft: &Draft, words: &str) -> Option<String> {
        use crate::workspace::evidence::{asks_price, priced};
        let state = &self.state;
        let shops = state.guides.iter().any(|g| g == "Shop");
        let buys = shops || self.chooses() && self.queries.iter().any(|q| asks_price(q));
        if !buys || state.acted() || self.goes_on() {
            return None;
        }
        let several = match self.laid(draft) {
            Stands::Choice { things, .. } => things.len() > 1,
            _ => false,
        };
        let mut lacks = vec![];
        if !several {
            lacks.push("They would buy it, and you name nothing beside it. Put the two or three worth having into the table, a row each, with what each costs today and the page that sells it. Below it say for whom the second one is the better buy.");
        }
        if !priced(words) {
            lacks.push("No price of today stands in it. Take it from a shop of theirs that you read, or look once more, one search for each by its exact name. If none is found, say so in half a sentence and leave the column out.");
        }
        (!lacks.is_empty()).then(|| lacks.join("\n- "))
    }

    /// The same place for the same thing twice, or nothing to check before
    /// they go.
    fn unplanned(&self, draft: &Draft, words: &str, whole: bool) -> Option<String> {
        let blocks = draft.blocks().iter();
        let days: Vec<_> = blocks
            .filter_map(|b| match &b.part {
                Part::Written {
                    section: Section::Days { days },
                } => Some(days),
                _ => None,
            })
            .flatten()
            .collect();
        if days.is_empty() || self.goes_on() {
            return None;
        }
        let mut lacks = vec![];
        let twice = twice(&days);
        if !twice.is_empty() {
            let twice = twice.join(", ");
            lacks.push(format!("{twice}: that stands in the plan more than once. Unless it has to be the same one, put another place there."));
        }
        let end = words.rsplit("```").next().unwrap_or_default();
        let said = |line: &str| {
            let line = line.trim();
            !line.is_empty() && !line.starts_with('#') && !line.starts_with("by:")
        };
        if whole && !end.lines().any(said) {
            lacks.push("Nothing says what to look up again before they go. Add one line below the plan: what may be closed on their days or has to be booked, each with its page.".into());
        }
        (!lacks.is_empty()).then(|| lacks.join("\n- "))
    }
}

/// How many they want open and how many are, where that is less.
fn fewer(words: &str, did: &[hands::Receipt]) -> Option<(usize, usize)> {
    let wanted = opens(words)?;
    let open = did.iter().filter(|did| did.done && !did.undone);
    let open = open.filter(|did| did.does == Some(hands::Do::Open));
    let open = open.map(|did| did.things.len()).sum();
    (open < wanted).then_some((wanted, open))
}

/// How many they want opened of what is found, where they said so.
fn opens(words: &str) -> Option<usize> {
    const TELLS: [&str; 12] = [
        "öffne",
        "otwórz",
        "otworz",
        "ouvre",
        "ouvrez",
        "abre",
        "abra",
        "apri",
        "відкрий",
        "відкрийте",
        "открой",
        "откройте",
    ];
    const WHAT: [&str; 14] = [
        "them", "it", "both", "the", "those", "these", "each", "all", "one", "two", "three", "2",
        "3", "up",
    ];
    // What is counted there is no page.
    const OTHER: [&str; 13] = [
        "night", "day", "week", "month", "people", "person", "adult", "kid", "child", "star",
        "hour", "year", "euro",
    ];
    let words = words.to_lowercase();
    let words: Vec<_> = words
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    let tells = |(i, word): (usize, &&str)| {
        TELLS.contains(word)
            || *word == "open" && words.get(i + 1).is_some_and(|next| WHAT.contains(next))
    };
    if !words.iter().enumerate().any(tells) {
        return None;
    }
    let many = |(i, word): (usize, &&str)| {
        let many = match *word {
            "two" | "2" | "both" | "zwei" | "beide" | "dwa" | "dwie" | "oba" | "deux" | "dos"
            | "due" | "два" | "дві" | "две" => 2,
            "three" | "3" | "drei" | "trzy" | "trois" | "tres" | "tre" | "три" => 3,
            "four" | "4" | "vier" | "cztery" | "quatre" | "cuatro" | "quattro" | "чотири" => {
                4
            }
            _ => return None,
        };
        let next = words.get(i + 1);
        let other = next.is_some_and(|next| OTHER.iter().any(|of| next.starts_with(of)));
        (!other).then_some(many)
    };
    Some(words.iter().enumerate().find_map(many).unwrap_or(1))
}

/// The places that stand there on more than one day and are neither where they
/// sleep nor where they arrive. A day in one part of town names it often.
fn twice(days: &[&crate::workspace::Day]) -> Vec<String> {
    const COMES_BACK: [&str; 22] = [
        "hotel",
        "hostel",
        "apart",
        "airport",
        "station",
        "check",
        "lotnisko",
        "dworzec",
        "flughafen",
        "bahnhof",
        "gare",
        "aéroport",
        "aeropuerto",
        "aeroporto",
        "estación",
        "estação",
        "stazione",
        "аеропорт",
        "вокзал",
        "готель",
        "аэропорт",
        "отель",
    ];
    let mut seen: HashMap<String, (usize, bool)> = HashMap::new();
    let mut twice = vec![];
    let stops = days.iter().enumerate();
    for (day, stop) in stops.flat_map(|(n, day)| day.stops.iter().map(move |s| (n, s))) {
        let name = stop.name.to_lowercase();
        if name.is_empty() || COMES_BACK.iter().any(|word| name.contains(word)) {
            continue;
        }
        let (first, told) = seen.entry(name).or_insert((day, false));
        if *first != day && !std::mem::replace(told, true) {
            twice.push(stop.name.clone());
        }
    }
    twice
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_knows_how_many_they_want_open() {
        for (words, many) in [
            ("two more hotels under 300 euro, and open them", Some(2)),
            ("find a hotel for 3 nights and open it", Some(1)),
            ("znajdź trzy hotele i otwórz je", Some(3)),
            ("Is the museum open on Monday?", None),
            ("opening hours of the Louvre", None),
        ] {
            assert_eq!(opens(words), many, "{words}");
        }
    }

    #[test]
    fn one_open_page_is_not_the_two_they_asked_for() {
        let said =
            "find me two more hotels like these under 300 euro and open them in the trip workspace";
        let page = || hands::Thing {
            is: Some(hands::Is::Page("https://numastays.com/".into())),
            title: "Numa Baixa Chiado".into(),
            facts: String::new(),
            url: None,
            text: String::new(),
        };
        let open = |many: usize| hands::Receipt {
            does: Some(hands::Do::Open),
            ..hands::Receipt::done("Opened", (0..many).map(|_| page()).collect())
        };
        assert_eq!(fewer(said, &[]), Some((2, 0)));
        assert_eq!(fewer(said, &[open(1)]), Some((2, 1)));
        assert_eq!(fewer(said, &[open(1), open(1)]), None);
        let back = hands::Receipt {
            undone: true,
            ..open(2)
        };
        assert_eq!(fewer(said, &[back]), Some((2, 0)));
    }

    /// Two plans as they were written: one sends them to the same kitchen on
    /// both days, the other spends a day in one town.
    #[test]
    fn a_place_stands_in_a_plan_once() {
        use crate::workspace::answer::written::{read, Pages};
        let plan = |words: &str| {
            let parts = read(&format!("```days\n{words}\n```"), &Pages::new(&[], ""));
            let days = parts.into_iter().find_map(|part| match part {
                Part::Written {
                    section: Section::Days { days },
                } => Some(days),
                _ => None,
            });
            let days = days.unwrap();
            assert_eq!(days.len(), 2);
            twice(&days.iter().collect::<Vec<_>>())
        };
        let kitchen = "Day 1: Historic streets and the waterfront\nMorning @ Golden Gate → Długa → Długi Targ: a leisurely first walk, with breakfast along the way.\nLunch @ Granary Island: take a proper sit-down break.\nDinner @ Mandu, Elżbietańska 4/8: pierogi night; this is its central branch.\n\nDay 2: Oliwa, with an indoor alternative\nMorning @ Oliwa Park → Oliwa Cathedral: take public transport out, then explore on foot.\nLunch @ Mandu, Kaprów 19D: use this Oliwa branch instead if you ate elsewhere on day one.";
        assert_eq!(plan(kitchen), ["Mandu"]);
        let town = "Day 1: Main Town and the waterfront\nLunch @ Gdański Bowke, Długie Pobrzeże 11: my pick for a traditional Polish meal beside the river.\nEvening @ Piwna: dinner, then a short walk.\n\nDay 2: A winter beach walk, weather permitting\nMorning @ Sopot: take an SKM suburban train from Gdańsk Główny, then walk down Monte Cassino towards the sea.\nLunch @ Sopot: make this a leisurely sit-down meal.\nAfternoon @ Gdańsk: train back for coffee.";
        assert!(plan(town).is_empty());
        let sleeps = "Friday\nEvening @ Hotel Gotyk: check in.\n\nSaturday\nMorning @ Hotel Gotyk: breakfast.";
        assert!(plan(sleeps).is_empty());
    }
}
