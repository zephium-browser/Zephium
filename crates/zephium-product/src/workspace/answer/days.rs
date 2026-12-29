//! Days one after the other, stop by stop, and what they come to in money.
//! What a stop costs or when it opens stands on a page. When to be where, and
//! what to set aside, is the plan itself.
use super::known::{Amount, Place};
use super::written::{line, named, unmarked, Pages};
use super::*;

#[derive(Clone, Default, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Day {
    pub name: String,
    /// What the day hangs on, such as when they land.
    pub note: Words,
    pub stops: Vec<Stop>,
}

#[derive(Clone, Default, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Stop {
    pub at: String,
    pub name: String,
    /// Its own page, where one was seen.
    pub url: String,
    /// Where it is, as a map finds it.
    pub place: String,
    pub why: Words,
    pub page: Citation,
}

/// What it comes to, in one currency.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Costs {
    pub unit: String,
    /// What there is to spend, in millionths like every other amount here.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<i64>,
    pub items: Vec<Cost>,
}

#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Cost {
    pub name: String,
    pub value: i64,
    /// How many of it, at the price the page names.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub times: Option<u8>,
    /// The page that asks this much. Without one it is only set aside.
    pub page: Citation,
}

const DAYS: usize = 14;
const STOPS: usize = 12;
const COSTS: usize = 8;

pub(super) fn time(text: &str) -> Option<(&str, &str)> {
    let (at, rest) = text.split_once(char::is_whitespace)?;
    let clock = |t: &str| t.parse::<jiff::civil::Time>().is_ok();
    let clock = |t: &str| t.contains(':') && (clock(t) || clock(&format!("0{t}")));
    at.split(['-', '–']).all(clock).then_some((at, rest.trim()))
}

fn stop(at: &str, text: &str, pages: &Pages) -> Option<Stop> {
    // Without a name of its own, the first sentence is it.
    let (name, why) = named(text)
        .or_else(|| text.split_once(". "))
        .unwrap_or((text, ""));
    // "Lunch @ Alfama, then back for the bags" goes on after the place.
    let goes_on = |rest: &str| rest.starts_with(char::is_lowercase);
    let (name, why) = match name.split_once(", ") {
        Some((name, rest)) if why.is_empty() && name.contains("@ ") && goes_on(rest) => {
            (name, rest)
        }
        _ => (name, why),
    };
    let name = name.strip_suffix('.').unwrap_or(name);
    let (name, place) = match name.strip_prefix("@ ") {
        // Only where it is was given, and that is what it is called.
        Some(place) => (place.split(',').next().unwrap_or(place), place),
        None => name.rsplit_once(" @ ").unwrap_or((name, "")),
    };
    let words = line(name, pages);
    let url = words.iter().find_map(|s| match s {
        Span::Link { url, .. } => Some(url.clone()),
        _ => None,
    });
    let (mut at, mut name) = (at.to_owned(), truncate(&spoken(&words), 120).0);
    // "Morning @ Alfama, Lisbon" says when, and the place is what it is.
    let head = place.split(',').next().unwrap_or(place).trim();
    let shares = |word: &str| head.to_lowercase().contains(&word.to_lowercase());
    if at.is_empty()
        && url.is_none()
        && !head.is_empty()
        && name.chars().count() <= 16
        && name.split_whitespace().count() <= 3
        && !name.split_whitespace().any(shares)
    {
        at = std::mem::replace(&mut name, truncate(head, 120).0);
    }
    let why = line(why, pages);
    let own = url.as_deref().and_then(|url| pages.of(url));
    let page = own.or_else(|| words.iter().chain(&why).find_map(Span::page));
    (!name.is_empty()).then(|| Stop {
        at,
        name,
        url: url.unwrap_or_default(),
        place: truncate(place.trim(), 120).0,
        page: page.unwrap_or(0),
        why,
    })
}

/// Each day on a line of its own, and under it its stops, which begin with a
/// time or a dash, name where they are, or stand further in. Where days stand
/// apart, everything under the first line of one belongs to it.
pub(super) fn read(body: &str, pages: &Pages) -> Vec<Day> {
    let mut days: Vec<Day> = vec![];
    let body = body.trim();
    let blank = |l: &str| l.trim().is_empty();
    let apart = body.lines().any(blank);
    let mut first = true;
    for given in body.lines() {
        if blank(given) {
            first = true;
            continue;
        }
        let under = apart && !std::mem::take(&mut first);
        let raw = given.trim();
        let inside = under || raw.contains(" @ ") || given.starts_with([' ', '\t']);
        let text = unmarked(raw);
        let own = match time(text) {
            Some((at, rest)) => stop(at, rest, pages),
            None if inside && !days.is_empty() => stop("", text, pages),
            None if text.len() < raw.len() && !raw.starts_with("**") => stop("", text, pages),
            None => {
                let text = raw.trim_start_matches('#').trim().replace("**", "");
                let (name, note) = named(&text).unwrap_or((&text, ""));
                let mut note = line(note, pages);
                if let Place::Empty = pages.place(&note, 0) {
                    note.clear();
                }
                if days.len() < DAYS {
                    days.push(Day {
                        name: truncate(name.trim_end_matches(':'), 64).0,
                        note,
                        stops: vec![],
                    });
                }
                continue;
            }
        };
        if days.is_empty() {
            days.push(Day::default());
        }
        if let (Some(day), Some(own)) = (days.last_mut(), own)
            && day.stops.len() < STOPS
        {
            day.stops.push(own);
        }
    }
    days.retain(|day| !day.stops.is_empty());
    days
}

pub(super) fn hold(days: &[Day], pages: &Pages) -> bool {
    let line = |w: &Words| w.is_empty() || super::written::holds_line(w, pages);
    let local = |n: Citation| n == 0 || pages.get(n).is_some();
    (1..=DAYS).contains(&days.len())
        && days.iter().all(|day| {
            maybe(&day.name, 96)
                && line(&day.note)
                && (1..=STOPS).contains(&day.stops.len())
                && day.stops.iter().all(|stop| {
                    maybe(&stop.at, 16)
                        && safe(&stop.name, 256)
                        && (stop.url.is_empty() || valid_url(&stop.url))
                        && maybe(&stop.place, 256)
                        && line(&stop.why)
                        && local(stop.page)
                })
        })
}

impl Day {
    pub(super) fn plain(&self) -> String {
        let mut out = format!("{} {}", self.name, plainly(&self.note));
        for stop in &self.stops {
            let (at, name, why) = (&stop.at, &stop.name, plainly(&stop.why));
            out.push_str(&format!("\n{at} {name} {} {why}", stop.url));
        }
        out
    }
}

/// What stands before and after the first sign of "so many times".
fn by(text: &str) -> Option<(&str, &str)> {
    let open = |c: Option<char>| c.is_none_or(|c| !c.is_alphabetic());
    text.char_indices().find_map(|(at, c)| {
        let (before, after) = (&text[..at], &text[at + c.len_utf8()..]);
        let apart = || open(before.chars().next_back()) && open(after.chars().next());
        (matches!(c, '×' | '*') || c == 'x' && apart()).then_some((before, after))
    })
}

/// "2 x 3 days x €7.55 = €45.30" is six times €7.55.
fn times(said: &str) -> (u32, &str) {
    let mut each = said.split('=').next().unwrap_or(said).trim();
    let mut times = 1;
    while let Some((before, after)) = by(each) {
        let count = before.split_whitespace().next();
        let Some(count) = count.and_then(|n| n.parse::<u32>().ok()) else {
            break;
        };
        if !(1..=99).contains(&count) || times * count > 999 {
            break;
        }
        times *= count;
        each = after.trim();
    }
    (times, each)
}

/// The "852 zł" of "Fare (852 zł each)", where that is not the money counted in.
pub(super) fn other_money<'a>(name: &'a str, unit: &str) -> Option<&'a str> {
    let (_, inner) = name.split_once('(')?;
    let inner = inner.split([')', ';']).next()?.split(", ").next()?;
    let (_, inner) = times(inner);
    let amount = Amount::of(inner)?;
    (amount.unit != unit && super::super::money::currency(&amount.unit)).then_some(inner)
}

impl Costs {
    /// "Flights: 2 x €119 [3]", a line each. Amounts in several currencies
    /// have no sum, so there is nothing to draw of them.
    pub(super) fn read(limit: &str, body: &str, pages: &Pages) -> Option<Self> {
        let limit = Amount::of(limit);
        let mut unit = limit.as_ref().map(|l| l.unit.clone());
        let mut items: Vec<Cost> = vec![];
        // The sum is worked out here. One that was written as well, and what
        // is left after it, would count twice.
        let mut summed = false;
        for (label, value) in body.lines().filter_map(|l| named(unmarked(l))) {
            let words = line(value, pages);
            let said = spoken(&words);
            let (times, each) = times(&said);
            let Some(amount) = Amount::of(each) else {
                continue;
            };
            if unit.get_or_insert_with(|| amount.unit.clone()) != &amount.unit {
                return None;
            }
            let mut own: Words = vec![Span::Plain(each.to_owned())];
            own.extend(words.iter().filter_map(Span::page).map(Span::Cite));
            let found = |words: &Words| match pages.place(words, 0) {
                Place::Known(known) => known.page().unwrap_or(0),
                _ => 0,
            };
            let mut page = found(&own);
            // The page has it in another money, and that is what the name says.
            if page == 0
                && let Some(other) = other_money(label, &amount.unit)
            {
                own[0] = Span::Plain(other.to_owned());
                page = found(&own);
            }
            let value = amount.value * i128::from(times);
            let times = u8::try_from(times).ok().filter(|n| (2..=99).contains(n));
            let sum: i128 = items.iter().map(|i| i128::from(i.value)).sum();
            let left = limit.as_ref().map(|l| l.value - sum);
            if times.is_none() && (items.len() > 1 && value == sum || summed && Some(value) == left)
            {
                summed = true;
                continue;
            }
            let mut name = spoken(&line(label, pages));
            super::short(&mut name, 96);
            items.push(Cost {
                name,
                value: i64::try_from(value).ok().filter(|v| *v > 0)?,
                times,
                page,
            });
        }
        items.truncate(COSTS);
        (!items.is_empty()).then(|| Self {
            unit: unit.unwrap_or_default(),
            limit: limit.and_then(|l| i64::try_from(l.value).ok()),
            items,
        })
    }

    pub(super) fn hold(&self, pages: &Pages) -> bool {
        maybe(&self.unit, 16)
            && self.limit.is_none_or(|l| l > 0)
            && (1..=COSTS).contains(&self.items.len())
            && self.items.iter().all(|i| {
                safe(&i.name, 96) && i.value > 0 && (i.page == 0 || pages.get(i.page).is_some())
            })
    }

    pub fn sum(&self) -> i64 {
        let all = self.items.iter().map(|i| i.value);
        all.fold(0, i64::saturating_add)
    }

    /// What is over once all of it is paid, or how much is missing.
    pub fn left(&self) -> Option<i64> {
        Some(self.limit?.saturating_sub(self.sum()))
    }

    /// An amount as the answer writes it.
    pub fn say(&self, value: i64) -> String {
        let cents = (value.unsigned_abs() + 5_000) / 10_000;
        let (whole, cents) = (cents / 100, cents % 100);
        let digits = whole.to_string();
        let mut out = String::new();
        for (i, digit) in digits.chars().enumerate() {
            if i > 0 && (digits.len() - i) % 3 == 0 {
                out.push(',');
            }
            out.push(digit);
        }
        if cents > 0 {
            out.push_str(&format!(".{cents:02}"));
        }
        match self.unit.as_str() {
            sign @ ("$" | "€" | "£" | "¥") => format!("{sign}{out}"),
            unit => format!("{out} {}", unit.to_uppercase().replace("ZŁ", "zł"))
                .trim_end()
                .to_owned(),
        }
    }

    pub(super) fn plain(&self) -> String {
        let one = |i: &Cost| {
            let how = match i.page {
                0 => " (set aside, no page names it)".to_owned(),
                n => format!(" [{n}]"),
            };
            format!("{}: {}{how}", i.name, self.say(i.value))
        };
        let mut out: Vec<String> = self.items.iter().map(one).collect();
        out.push(format!("Together: {}", self.say(self.sum())));
        if let (Some(limit), Some(left)) = (self.limit, self.left()) {
            let word = if left < 0 { "Missing" } else { "Left" };
            out.push(format!("{word} of {}: {}", self.say(limit), self.say(left)));
        }
        out.join("\n")
    }
}

#[cfg(test)]
mod tests {
    use super::super::written::tests::page;
    use super::*;

    #[test]
    fn a_plan_keeps_what_pages_say_apart_from_what_is_set_aside() {
        let pages = [
            page(
                "https://air.example/lis",
                "Berlin to Lisbon, return from €119. Lands at 15:40.",
                false,
            ),
            page(
                "https://carmo.example/",
                "Carmo ruins, open until 19:00",
                false,
            ),
        ];
        let of = Pages::new(&pages, "two nights in Lisbon for €900");
        let days = read(
            "Friday 12 March: lands 15:40 [1]\n17:00 Leave the bags @ Rossio, Lisbon\n9:30-10:15 [Carmo ruins](https://carmo.example/) @ Largo do Carmo, Lisbon: open until 19:00 [2]\n**Saturday**: rain at 04:17\n- The castle: before the buses come.\nSunday\n",
            &of,
        );
        assert_eq!(days.len(), 2);
        assert_eq!(spoken(&days[0].note), "lands 15:40");
        let [bags, ruins] = &days[0].stops[..] else {
            panic!("{days:?}")
        };
        assert_eq!((&bags.at[..], &bags.place[..]), ("17:00", "Rossio, Lisbon"));
        assert_eq!((&ruins.at[..], ruins.page), ("9:30-10:15", 2));
        assert_eq!(ruins.url, "https://carmo.example/");
        // Nobody gave that hour.
        assert!(days[1].note.is_empty() && days[1].stops[0].at.is_empty());
        assert!(hold(&days, &of));
        let told = read(
            "Friday 12 March: Berlin to Lisbon\n  Walk to the river. Have dinner nearby.\n  Stay in Baixa\nSaturday\n  Alfama",
            &of,
        );
        let stops: Vec<_> = told.iter().map(|d| d.stops.len()).collect();
        assert_eq!(stops, [2, 1]);
        assert_eq!(told[0].stops[0].name, "Walk to the river");
        let apart = read(
            "Friday 12 March: arrive\nLate afternoon @ Alfama, Lisbon: walk uphill\nAirport: leave early\n\nSaturday\nLunch @ Rossio",
            &of,
        );
        let stops: Vec<_> = apart.iter().map(|d| d.stops.len()).collect();
        assert_eq!(stops, [2, 1]);
        let alfama = &apart[0].stops[0];
        assert_eq!(
            (&alfama.at[..], &alfama.name[..]),
            ("Late afternoon", "Alfama")
        );

        let named = read("Friday\n18:30 @ Starka, Józefa 14: dinner", &of);
        let starka = &named[0].stops[0];
        assert_eq!(
            (&starka.name[..], &starka.place[..]),
            ("Starka", "Starka, Józefa 14")
        );
        let on = read(
            "Saturday\nLunch @ Alfama, then back for the bags.\nDinner @ Time Out Market.",
            &of,
        );
        let [lunch, dinner] = &on[0].stops[..] else {
            panic!("{on:?}")
        };
        assert_eq!((&lunch.name[..], &lunch.place[..]), ("Alfama", "Alfama"));
        assert_eq!(spoken(&lunch.why), "then back for the bags.");
        assert_eq!(dinner.name, "Time Out Market");

        let costs = Costs::read(
            "€900",
            "Flights: 2 x €119 [1]\nFood: €290\nRoom: €250 [2]",
            &of,
        );
        let costs = costs.unwrap();
        let twice = "Flights: €320\nRoom: €240\nFood: €290\nTotal: €850\nUnspent: €50";
        let twice = Costs::read("€900", twice, &of).unwrap();
        assert_eq!(
            (twice.items.len(), twice.left()),
            (3, Some(50 * ONE as i64))
        );
        let got: Vec<_> = costs
            .items
            .iter()
            .map(|i| (i.value / ONE as i64, i.page))
            .collect();
        assert_eq!(got, [(238, 1), (290, 0), (250, 0)]);
        assert_eq!(costs.left().map(|l| costs.say(l)), Some("€122".into()));
        assert_eq!(costs.say(1_234_500_000), "€1,234.50");
        assert!(Costs::read("€900", "Flights: $119", &of).is_none());

        // The page has złoty, and the sum is in euro.
        let fare = [page(
            "https://air.example/lisbon",
            "Warsaw to Lisbon, 4 to 8 March, from 852 PLN",
            false,
        )];
        let of = Pages::new(&fare, "");
        let kept = |name: &str| {
            let costs = Costs::read("€900", &format!("{name}: 2 x €200 [1]"), &of);
            costs.unwrap().items[0].page
        };
        assert_eq!(kept("Fare (852 zł each), 4 to 8 March"), 1);
        assert_eq!(kept("Fare for two (2 x 852 PLN)"), 1);
        assert_eq!(kept("Fare (850 zł each)"), 0);
        assert_eq!(kept("Fare (4 March)"), 0);

        assert_eq!(times("2 × 3 days × €7.55 = €45.30"), (6, "€7.55"));
        assert_eq!(times("2 x €119"), (2, "€119"));
        assert_eq!(times("2 extra beds €30"), (1, "2 extra beds €30"));
        assert_eq!(times("about €228 for two"), (1, "about €228 for two"));
    }
}
