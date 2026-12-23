//! When something is open, by the days of the week. A page writes that in
//! its own language and clock, and what comes of it for somebody who stands
//! there now is worked out here.

use std::sync::LazyLock;

use jiff::civil::{Date, DateTime, Weekday};
use jiff::{ToSpan as _, Zoned};
use regex::Regex;

use crate::Person;

/// From one minute of the day to another. One that goes past midnight ends on
/// a minute after the last of its day.
type Span = (u16, u16);
const DAY: u16 = 24 * 60;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Day {
    /// None of them, and it stays closed.
    spans: Vec<Span>,
    /// What is different about this one day: "Christmas Eve".
    note: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hours {
    /// Monday first.
    days: [Option<Day>; 7],
    /// When they were read. What is said of one day holds for the days after.
    read: Date,
    /// Its clocks are not known to be those of here.
    is_away: bool,
}

/// One day as a page tells it: its name, its hours, and what is special.
pub struct Row<'a> {
    pub name: &'a str,
    pub hours: &'a str,
    pub note: Option<&'a str>,
}

/// The days by name, in the languages pages are read in most.
const NAMES: [[&str; 18]; 7] = [
    [
        "monday",
        "mon",
        "montag",
        "lundi",
        "lun",
        "lunes",
        "lunedì",
        "maandag",
        "segunda",
        "poniedziałek",
        "pon",
        "pn",
        "понеділок",
        "пн",
        "poniedzialek",
        "ma",
        "segunda-feira",
        "lunedi",
    ],
    [
        "tuesday",
        "tue",
        "tues",
        "dienstag",
        "mardi",
        "martes",
        "martedì",
        "dinsdag",
        "terça",
        "wtorek",
        "wt",
        "вівторок",
        "вт",
        "mar",
        "di",
        "terça-feira",
        "martedi",
        "wto",
    ],
    [
        "wednesday",
        "wed",
        "mittwoch",
        "mercredi",
        "mer",
        "miércoles",
        "mercoledì",
        "woensdag",
        "quarta",
        "środa",
        "śr",
        "середа",
        "ср",
        "sroda",
        "mié",
        "quarta-feira",
        "mercoledi",
        "śro",
    ],
    [
        "thursday",
        "thu",
        "thur",
        "thurs",
        "donnerstag",
        "jeudi",
        "jeu",
        "jueves",
        "giovedì",
        "donderdag",
        "quinta",
        "czwartek",
        "czw",
        "четвер",
        "чт",
        "cz",
        "quinta-feira",
        "giovedi",
    ],
    [
        "friday",
        "fri",
        "freitag",
        "vendredi",
        "ven",
        "viernes",
        "venerdì",
        "vrijdag",
        "sexta",
        "piątek",
        "pt",
        "п’ятниця",
        "пт",
        "piatek",
        "pią",
        "sexta-feira",
        "venerdi",
        "vie",
    ],
    [
        "saturday",
        "sat",
        "samstag",
        "sonnabend",
        "samedi",
        "sam",
        "sábado",
        "sabato",
        "zaterdag",
        "sobota",
        "sob",
        "sb",
        "субота",
        "сб",
        "sáb",
        "sab",
        "za",
        "sabado",
    ],
    [
        "sunday",
        "sun",
        "sonntag",
        "dimanche",
        "dim",
        "domingo",
        "dom",
        "domenica",
        "zondag",
        "niedziela",
        "niedz",
        "nd",
        "неділя",
        "нд",
        "ndz",
        "nie",
        "zo",
        "son",
    ],
];

const CLOSED: &str = "closed|zamknięte|zamkniete|nieczynne|geschlossen|ruhetag|fermé|cerrado|chiuso|gesloten|fechado|зачинено";
/// "9:00", "9.00", "9h", "9 am", "9".
const CLOCK: &str = r"(\d{1,2})(?:[:.h](\d{2})|\s?h)?\s*(?:([ap])\.?\s?m\b\.?)?";
const TO: &str = r"\s*(?:[-–—]|to|do|bis|à|a|till|until)\s*";

fn weekday(name: &str) -> Option<usize> {
    let name = name.trim().trim_end_matches('.').to_lowercase();
    NAMES.iter().position(|day| day.contains(&&*name))
}

fn at(day: usize) -> Weekday {
    Weekday::from_monday_zero_offset((day % 7) as i8).unwrap_or(Weekday::Monday)
}

fn index(day: Weekday) -> usize {
    day.to_monday_zero_offset().unsigned_abs().into()
}

/// The minute of the day, where "9" may be meant as "9 pm" by what follows.
fn minute(hour: &str, minutes: Option<&str>, half: Option<char>) -> Option<u16> {
    let hour: u16 = hour.parse().ok()?;
    let minutes: u16 = minutes.map_or(Some(0), |m| m.parse().ok())?;
    let hour = match half {
        Some(_) if !(1..=12).contains(&hour) => return None,
        Some('p') => hour % 12 + 12,
        Some(_) => hour % 12,
        None => hour,
    };
    (hour <= 24 && minutes < 60).then_some(hour * 60 + minutes)
}

/// Every "9 am–2 pm" in it. Bare figures are only believed where they cannot
/// be anything else.
fn spans(raw: &str, is_sure: bool) -> Vec<Span> {
    static SPAN: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(&format!("(?i){CLOCK}{TO}{CLOCK}")).expect("a pattern"));
    if raw.contains("24") && !raw.contains([':', '.', '–', '-']) {
        return vec![(0, DAY)];
    }
    let half = |raw: Option<regex::Match>| {
        raw.and_then(|m| m.as_str().chars().next())
            .map(|c| c.to_ascii_lowercase())
    };
    SPAN.captures_iter(raw)
        .filter_map(|c| {
            let (first, last) = (half(c.get(3)), half(c.get(6)));
            let part = |i: usize| c.get(i).map(|m| m.as_str());
            if !is_sure && last.is_none() && part(2).is_none() && part(5).is_none() {
                return None;
            }
            let end = minute(&c[4], part(5), last)?;
            // "10:30–06:30" is a day that lost its halves, and no night.
            let bare = |i: usize| minute(&c[i], part(i + 1), None);
            let is_lost = !is_sure && first.is_none() && last.is_none();
            if is_lost && bare(1)? < 13 * 60 && (5 * 60..=bare(1)?).contains(&end) {
                return None;
            }
            // "9–11 am" begins in the morning, and "10–6 pm" as well.
            let from = match (first, last) {
                (None, Some(last)) => {
                    let same = minute(&c[1], part(2), Some(last));
                    same.filter(|from| *from < end)
                        .or_else(|| minute(&c[1], part(2), Some('a')))
                }
                _ => minute(&c[1], part(2), first),
            }?;
            Some((from, if end <= from { end + DAY } else { end }))
        })
        .take(4)
        .collect()
}

impl Hours {
    /// From one row for each day, the first of them today. `said` is how the
    /// page puts it: "Open · Closes 9 pm".
    pub fn of_days(rows: &[Row], said: Option<&str>, now: &Zoned) -> Option<Self> {
        static ONE: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(&format!("(?i){CLOCK}")).expect("a pattern"));
        let first = weekday(rows.first()?.name).unwrap_or_else(|| index(now.weekday()));
        let mut days: [Option<Day>; 7] = Default::default();
        for (i, row) in rows.iter().take(7).enumerate() {
            let note = row.note.map(|note| note.trim_matches(['(', ')', ' ']));
            days[(first + i) % 7] = Some(Day {
                spans: spans(row.hours, true),
                note: note.filter(|note| !note.is_empty()).map(str::to_owned),
            });
        }
        // A holiday on which it is open as ever is like any other day.
        let usual = |spans: &[Span]| {
            let days = days.iter().flatten().filter(|day| day.note.is_none());
            days.filter(|day| day.spans == spans).count() >= 3
        };
        let same = days.each_ref().map(|day: &Option<Day>| {
            day.as_ref()
                .is_some_and(|day| !day.spans.is_empty() && usual(&day.spans))
        });
        for (day, same) in days.iter_mut().zip(same) {
            if let Some(day) = day.as_mut().filter(|_| same) {
                day.note = None;
            }
        }
        let mut hours = Self {
            days,
            read: now.date(),
            is_away: false,
        };
        // What the page says of this moment shows whose clock it goes by.
        let said = said.unwrap_or_default().to_lowercase();
        let said = ONE.captures_iter(&said).filter_map(|c| {
            let part = |i: usize| c.get(i).map(|m| m.as_str());
            minute(&c[1], part(2), part(3).and_then(|half| half.chars().next()))
        });
        let said: Vec<u16> = said.map(|minute| minute % DAY).collect();
        if !said.is_empty() {
            let next = match hours.state(now) {
                State::Until(end) => Some(end % DAY),
                State::From(_, from) => Some(from),
                State::Always | State::Shut => None,
            };
            hours.is_away = !next.is_some_and(|next| said.contains(&next));
        }
        Some(hours)
    }

    /// What a page tells in its own words, if that is a week of it.
    pub fn told(text: &str) -> Option<Self> {
        static LINE: LazyLock<Regex> = LazyLock::new(|| {
            let mut names: Vec<&str> = NAMES.iter().flatten().copied().collect();
            names.sort_by_key(|name| std::cmp::Reverse(name.len()));
            let names = names.join("|");
            let span = format!("{CLOCK}{TO}{CLOCK}");
            // The pairs of a span are read again from the whole of them.
            let span = span.replace("([ap])", "[ap]").replace(r"(\d", r"(?:\d");
            Regex::new(&format!(
                r"(?i)({names})\.?(?:{TO}({names})\.?)?[\s:,;|()]{{0,4}}(?:({span}(?:\s*(?:,|i|and|&|und|et|y|e)?\s*{span}){{0,2}})|({CLOSED}))"
            ))
            .expect("a pattern")
        });
        let mut days: [Option<Day>; 7] = Default::default();
        for c in LINE.captures_iter(text) {
            let whole = c.get(0)?;
            // The end of another word is no day.
            if text[..whole.start()]
                .chars()
                .next_back()
                .is_some_and(char::is_alphabetic)
            {
                continue;
            }
            let Some(from) = weekday(&c[1]) else { continue };
            let to = c.get(2).and_then(|m| weekday(m.as_str())).unwrap_or(from);
            let spans = c.get(3).map_or(Vec::new(), |m| spans(m.as_str(), false));
            if spans.is_empty() && c.get(4).is_none() {
                continue;
            }
            for i in 0..=(to + 7 - from) % 7 {
                // The first one told is the one of the place itself.
                days[(from + i) % 7].get_or_insert_with(|| Day {
                    spans: spans.clone(),
                    note: None,
                });
            }
        }
        let known = days.iter().flatten().count();
        let is_open = days.iter().flatten().any(|day| !day.spans.is_empty());
        (known >= 3 && is_open).then_some(Self {
            days,
            read: Date::default(),
            is_away: false,
        })
    }

    /// What holds on that day. A holiday is over after its week.
    fn on(&self, date: Date) -> Option<&Day> {
        let day = self.days[index(date.weekday())].as_ref()?;
        let is_near = || (0..7).contains(&(date - self.read).get_days());
        (day.note.is_none() || is_near()).then_some(day)
    }

    fn state(&self, now: &Zoned) -> State {
        let minute = now.hour().unsigned_abs() as u16 * 60 + now.minute().unsigned_abs() as u16;
        let today = now.date();
        let spans = |date: Date| self.on(date).map_or(&[][..], |day| &day.spans);
        if spans(today).contains(&(0, DAY)) {
            return State::Always;
        }
        // One that began yesterday may not be over.
        let before = today.yesterday().map_or(&[][..], spans);
        if let Some((_, end)) = before.iter().find(|(_, end)| *end > DAY + minute) {
            return State::Until(end - DAY);
        }
        let open = |(from, end): &&Span| (*from..*end).contains(&minute);
        if let Some((_, end)) = spans(today).iter().find(open) {
            return State::Until(*end);
        }
        for after in 0..7u8 {
            let Ok(date) = today.checked_add(i32::from(after).days()) else {
                break;
            };
            let next = spans(date).iter().map(|(from, _)| *from);
            if let Some(from) = next.filter(|from| after > 0 || *from > minute).min() {
                return State::From(after, from);
            }
        }
        State::Shut
    }

    /// What it is now, in a few words, and one more line on the day.
    pub fn now(&self, now: &Zoned, person: Person) -> Option<(String, String)> {
        let clock = |minute: u16| person.minutes(minute % DAY);
        let day = self.on(now.date());
        let today = day.map(|day| {
            let hours = match &day.spans[..] {
                [] => "Closed".to_owned(),
                spans => told(spans, person),
            };
            (hours, day.note.clone())
        });
        if self.is_away {
            let (hours, note) = today?;
            let note = note.map_or_else(|| "Today".to_owned(), |note| format!("Today, {note}"));
            let value = match hours.starts_with(|c: char| c.is_ascii_digit()) {
                true => format!("Open {hours}"),
                false => hours,
            };
            return Some((value, format!("{note}, their time")));
        }
        let line = |front: &str| match &today {
            Some((hours, Some(note))) => format!("{front}{hours}, {note}"),
            Some((hours, None)) => format!("{front}{hours}"),
            None => String::new(),
        };
        let state = self.state(now);
        // Of a day nobody told of, it is not known that it is closed.
        if day.is_none() && !matches!(state, State::Until(_)) {
            return None;
        }
        Some(match state {
            State::Always => ("Open".to_owned(), "Day and night".to_owned()),
            State::Until(end) => (format!("Open until {}", clock(end)), line("Today ")),
            State::From(0, from) => (format!("Closed until {}", clock(from)), line("Today ")),
            State::From(after, from) => {
                let next = now.date().checked_add(i32::from(after).days()).ok()?;
                let next = match after {
                    1 => "tomorrow".to_owned(),
                    _ => next.strftime("%A").to_string(),
                };
                let note = day.and_then(|day| day.note.as_deref());
                let note = note.map_or(String::new(), |note| format!("{note}. "));
                (
                    "Closed now".to_owned(),
                    format!("{note}Opens {next} at {}", clock(from)),
                )
            }
            State::Shut => return None,
        })
    }

    /// The usual week in one line: "Mon–Sat 09:00–21:00, Sun closed".
    pub fn week(&self, person: Person) -> String {
        let mut runs: Vec<Run> = Vec::new();
        for (i, day) in self.days.iter().enumerate() {
            if let Some(day) = day.as_ref().filter(|day| day.note.is_none()) {
                Run::add(&mut runs, i, day);
            }
        }
        let hours = runs.iter().map(|run| run.told(person));
        hours.collect::<Vec<_>>().join(", ")
    }

    /// Whether every day of a week is told of.
    pub fn is_whole(&self) -> bool {
        self.days.iter().all(Option::is_some)
    }

    /// The seven days from `today` on, in their order: "Today 10:00–21:00 ·
    /// Thu 09:00–14:00, Christmas Eve · Fri, Sat closed, Christmas".
    pub fn week_of(&self, today: Date, person: Person) -> String {
        let first = index(today.weekday());
        let mut runs: Vec<Run> = Vec::new();
        for i in 0..7usize {
            let date = today.checked_add((i as i32).days());
            if let Some(day) = date.ok().and_then(|date| self.on(date)) {
                Run::add(&mut runs, first + i, day);
            }
        }
        let told = runs.iter().map(|run| {
            let hours = run.told(person);
            match run.days {
                (from, end) if from == first && end == first => {
                    hours.replacen(&short(at(first)), "Today", 1)
                }
                _ => hours,
            }
        });
        told.collect::<Vec<_>>().join(" · ")
    }

    pub fn read(&self) -> Date {
        self.read
    }
}

/// What a list says of a place in passing: whether it is open, and when that
/// ends. It holds until then and no longer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Passing {
    is_open: bool,
    ends: Ends,
    read: DateTime,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Ends {
    Never,
    /// From one minute to another on the day it was read.
    Day(Span),
    At(u16),
    /// On another day than the one it was read on, or at a time nobody told.
    Later,
}

impl Passing {
    /// From the parts of a line that begins with it: "Closed", "Opens 10 am".
    pub fn told(parts: &[&str], now: &Zoned) -> Option<Self> {
        static STATE: LazyLock<Regex> = LazyLock::new(|| {
            // What opens is closed, and what closes is open.
            let shut = "opens|otwarcie|öffnet|ouvre|abre|apre|opent";
            let open = "open|closes|otwarte|zamknięcie|geöffnet|schließt|ouvert|ferme|abierto|cierra|aperto|chiude|geopend|sluit|aberto|fecha|відчинено";
            Regex::new(&format!(
                r"(?i)^(?:({CLOSED}|temporarily closed|{shut})|({open}))\b"
            ))
            .expect("a pattern")
        });
        static ONE: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(&format!("(?i){CLOCK}")).expect("a pattern"));
        static WHOLE: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(&format!("(?i)^{CLOCK}{TO}{CLOCK}$")).expect("a pattern"));
        let first = *parts.first()?;
        if WHOLE.is_match(first) {
            let span = *spans(first, false).first()?;
            return Some(Self {
                is_open: true,
                ends: Ends::Day(span),
                read: now.datetime(),
            });
        }
        let is_open = STATE.captures(first)?.get(2).is_some();
        let said = parts.join(" ");
        let read = now.datetime();
        let clock = ONE.captures(&said).and_then(|c| {
            let part = |i: usize| c.get(i).map(|m| m.as_str());
            minute(&c[1], part(2), part(3).and_then(|half| half.chars().next()))
        });
        let mut days = said.split(' ').filter_map(weekday);
        let ends = match clock {
            _ if is_open && said.contains("24") && !said.contains([':', '.']) => Ends::Never,
            _ if days.any(|day| day != index(now.weekday())) => Ends::Later,
            Some(minute) => Ends::At(minute % DAY),
            None => Ends::Later,
        };
        Some(Self {
            is_open,
            ends,
            read,
        })
    }

    pub fn now(&self, now: &Zoned, person: Person) -> Option<String> {
        let word = if self.is_open { "Open" } else { "Closed" };
        let (end, said) = match self.ends {
            Ends::Never => return Some(word.to_owned()),
            Ends::Day((from, end)) => {
                let minute = now.hour() as u16 * 60 + now.minute() as u16;
                let said = match minute {
                    _ if (from, end) == (0, DAY) => "Open".to_owned(),
                    _ if minute < from => format!("Closed until {}", person.minutes(from)),
                    _ if minute < end => format!("Open until {}", person.minutes(end % DAY)),
                    _ => "Closed now".to_owned(),
                };
                return (now.date() == self.read.date()).then_some(said);
            }
            Ends::At(minute) => {
                let (hour, rest) = ((minute / 60) as i8, (minute % 60) as i8);
                let at = self.read.date().at(hour, rest, 0, 0);
                // A time that is over today is one of tomorrow.
                let is_over = at <= self.read;
                let end = if is_over { at.tomorrow().ok()? } else { at };
                (end, format!("{word} until {}", person.minutes(minute)))
            }
            Ends::Later => {
                let end = self.read.checked_add(1.hour()).ok()?;
                (end, format!("{word} now"))
            }
        };
        (self.read..end).contains(&now.datetime()).then_some(said)
    }
}

/// Days in a row with the same hours, a holiday among others like it.
struct Run<'a> {
    /// The first and the last, counted on past Sunday.
    days: (usize, usize),
    spans: &'a [Span],
    notes: Vec<&'a str>,
}

impl<'a> Run<'a> {
    fn add(all: &mut Vec<Self>, at: usize, day: &'a Day) {
        let note = day.note.as_deref();
        match all.last_mut() {
            Some(run)
                if run.days.1 + 1 == at
                    && run.spans == day.spans
                    && run.notes.is_empty() == note.is_none() =>
            {
                run.days.1 = at;
                run.notes.extend(note);
            }
            _ => all.push(Self {
                days: (at, at),
                spans: &day.spans,
                notes: note.into_iter().collect(),
            }),
        }
    }

    fn told(&self, person: Person) -> String {
        let (from, end) = self.days;
        let days = match end - from {
            6 => "Every day".to_owned(),
            0 => short(at(from)),
            1 => format!("{}, {}", short(at(from)), short(at(end))),
            _ => format!("{}–{}", short(at(from)), short(at(end))),
        };
        let hours = told(self.spans, person);
        match self.notes.is_empty() {
            true => format!("{days} {hours}"),
            false => format!("{days} {hours}, {}", occasion(&self.notes)),
        }
    }
}

fn short(day: Weekday) -> String {
    format!("{day:?}")[..3].to_owned()
}

/// What some days in a row are called together: Christmas Eve and Christmas
/// Day are Christmas.
fn occasion(notes: &[&str]) -> String {
    let [first, rest @ ..] = notes else {
        return String::new();
    };
    let has = |note: &&str, word: &str| note.split(' ').any(|there| there == word);
    let shared = first.split(' ').filter(|word| {
        let is_name = word.chars().any(char::is_uppercase) && !matches!(*word, "Day" | "Eve");
        is_name && rest.iter().all(|note| has(note, word))
    });
    match shared.collect::<Vec<_>>().join(" ") {
        _ if rest.is_empty() => (*first).to_owned(),
        shared if shared.is_empty() => "holidays".to_owned(),
        shared => shared,
    }
}

enum State {
    Always,
    Until(u16),
    /// How many days from now, and at which minute.
    From(u8, u16),
    Shut,
}

fn told(spans: &[Span], person: Person) -> String {
    if spans.is_empty() {
        return "closed".to_owned();
    }
    let one = |(from, end): &Span| match (from, end) {
        (0, &DAY) => "day and night".to_owned(),
        _ => format!("{}–{}", person.minutes(*from), person.minutes(*end % DAY)),
    };
    spans.iter().map(one).collect::<Vec<_>>().join(" and ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn moment(at: &str) -> Zoned {
        format!("{at}[Europe/Warsaw]").parse().unwrap()
    }

    fn week() -> Vec<Row<'static>> {
        let row = |name, hours, note| Row { name, hours, note };
        vec![
            row("Tuesday", "10 am–9 pm", None),
            row("Wednesday", "10 am–9 pm", None),
            row("Thursday", "9 am–2 pm", Some("(Christmas Eve)")),
            row("Friday", "Closed", Some("(Christmas Day)")),
            row("Saturday", "Closed", Some("(2nd Day of Christmas)")),
            row("Sunday", "10 am–8 pm", None),
            row("Monday", "10 am–9 pm", None),
        ]
    }

    #[test]
    fn a_shop_says_how_long_it_is_open_and_when_it_opens() {
        let (de, us) = (Person::of("de-DE"), Person::of("en-US"));
        let read = moment("2026-12-22T19:00:00");
        let hours = Hours::of_days(&week(), Some("Open · Closes 9 pm"), &read).unwrap();
        let says = |at: &str| hours.now(&moment(at), de).unwrap();
        for (at, value, note) in [
            (
                "2026-12-22T19:00:00",
                "Open until 21:00",
                "Today 10:00–21:00",
            ),
            (
                "2026-12-22T08:00:00",
                "Closed until 10:00",
                "Today 10:00–21:00",
            ),
            (
                "2026-12-22T22:00:00",
                "Closed now",
                "Opens tomorrow at 10:00",
            ),
            (
                "2026-12-24T09:30:00",
                "Open until 14:00",
                "Today 09:00–14:00, Christmas Eve",
            ),
            (
                "2026-12-25T12:00:00",
                "Closed now",
                "Christmas Day. Opens Sunday at 10:00",
            ),
            // The week after, only what is usual is known.
            ("2026-12-30T22:00:00", "Closed now", "Opens Sunday at 10:00"),
        ] {
            assert_eq!(says(at), (value.to_owned(), note.to_owned()), "{at}");
        }
        assert_eq!(hours.now(&moment("2026-12-31T12:00:00"), de), None);
        assert_eq!(hours.week(de), "Mon–Wed 10:00–21:00, Sun 10:00–20:00");
        assert_eq!(hours.week(us), "Mon–Wed 10 AM–9 PM, Sun 10 AM–8 PM");
        let from = |at: &str| hours.week_of(moment(at).date(), de);
        assert_eq!(
            from("2026-12-22T12:00:00"),
            "Tue, Wed 10:00–21:00 · Thu 09:00–14:00, Christmas Eve · Fri, Sat closed, Christmas · Sun 10:00–20:00 · Mon 10:00–21:00"
        );
        // What is over is not said any more.
        assert_eq!(
            from("2026-12-27T12:00:00"),
            "Today 10:00–20:00 · Mon–Wed 10:00–21:00"
        );
        let shut = ["Christmas Eve", "Christmas Day", "2nd Day of Christmas"];
        assert_eq!(occasion(&shut), "Christmas");
        assert_eq!(occasion(&["Wigilia", "Boże Narodzenie"]), "holidays");
        // Where the page speaks of another hour, its clocks are elsewhere.
        let away = Hours::of_days(&week(), Some("Closed · Opens 10 am"), &read).unwrap();
        assert_eq!(
            away.now(&read, de).unwrap(),
            (
                "Open 10:00–21:00".to_owned(),
                "Today, their time".to_owned()
            )
        );
    }

    #[test]
    fn what_a_list_says_holds_until_it_ends() {
        let de = Person::of("de-DE");
        let read = moment("2026-12-22T05:20:00");
        for (said, after, want) in [
            (
                &["Closed", "Opens 10 am"][..],
                1,
                Some("Closed until 10:00"),
            ),
            (&["Closed", "Opens 10 am"], 5, None),
            (&["Open", "Closes 9 pm"], 9, Some("Open until 21:00")),
            (&["Open", "Closes 1 am"], 9, Some("Open until 01:00")),
            (&["Closes soon", "6 am"], 0, Some("Open until 06:00")),
            (&["Opens soon", "6 am"], 0, Some("Closed until 06:00")),
            (&["Open 24 hours"], 30, Some("Open")),
            (&["Closed", "Opens 10 am Thu"], 0, Some("Closed now")),
            (&["Temporarily closed"], 0, Some("Closed now")),
            (
                &["Zamknięte", "Otwarcie o 10:00"],
                0,
                Some("Closed until 10:00"),
            ),
            (
                &["Otwarte", "Zamknięcie o 21:30"],
                0,
                Some("Open until 21:30"),
            ),
            (&["9 am–9 pm"], 0, Some("Closed until 09:00")),
            (&["9 am–9 pm"], 5, Some("Open until 21:00")),
            (&["09:00–21:00"], 17, Some("Closed now")),
            (&["9 am–9 pm"], 24, None),
        ] {
            let passing = Passing::told(said, &read).unwrap();
            let now = read.checked_add(i64::from(after).hours()).unwrap();
            assert_eq!(passing.now(&now, de).as_deref(), want, "{said:?}");
        }
        for street in ["Openlaan 3", "Bridge Street 24", "93-570 Harbour City"] {
            assert!(Passing::told(&[street], &read).is_none(), "{street}");
        }
    }

    #[test]
    fn a_tower_is_open_past_midnight() {
        let de = Person::of("de-DE");
        let row = |name| Row {
            name,
            hours: "09:00–00:45",
            note: None,
        };
        let rows: Vec<Row> = ["mardi", "mercredi", "jeudi"]
            .into_iter()
            .map(row)
            .collect();
        let read = moment("2026-12-22T03:00:00");
        let hours = Hours::of_days(&rows, Some("Fermé · Ouvre à 09:00"), &read).unwrap();
        let says = |at: &str| hours.now(&moment(at), de).unwrap().0;
        assert_eq!(says("2026-12-22T23:50:00"), "Open until 00:45");
        assert_eq!(says("2026-12-23T00:30:00"), "Open until 00:45");
        assert_eq!(says("2026-12-23T01:00:00"), "Closed until 09:00");
        let all = [Row {
            name: "Monday",
            hours: "Open 24 hours",
            note: None,
        }];
        let all = Hours::of_days(&all, None, &moment("2026-12-21T03:00:00")).unwrap();
        assert_eq!(
            all.now(&moment("2026-12-21T04:00:00"), de).unwrap().0,
            "Open"
        );
    }

    #[test]
    fn a_page_tells_its_week_in_its_own_words() {
        let de = Person::of("de-DE");
        for (text, want) in [
            (
                "Opens at 09:00 poniedziałek10:00-22:00 wtorek10:00-22:00 środa10:00-22:00 … 6 stycznia",
                Some("Mon–Wed 10:00–22:00"),
            ),
            (
                "Open: 08:30-20:30 Poniedziałek 08:30-20:30 Wtorek 08:30-20:30 Środa 08:30-20:30 Czwartek 08:30-20:30 Piątek 08:30-20:30 Sobota 09:00-18:00 Niedziela Zamknięte",
                Some("Mon–Fri 08:30–20:30, Sat 09:00–18:00, Sun closed"),
            ),
            (
                "poniedziałek-sobota: 10.00-21.00; niedziela: 10.00-20.00",
                Some("Mon–Sat 10:00–21:00, Sun 10:00–20:00"),
            ),
            (
                "Mon - Fri: 9 am - 5:30 pm, Sat 10-2 pm",
                Some("Mon–Fri 09:00–17:30, Sat 10:00–14:00"),
            ),
            ("Monday 9-10 players meet, Tuesday 3-1 win, Friday off", None),
            ("Open on Sunday 10:00-18:00", None),
            // Half of the day is lost here, and a bar is open at night.
            ("Mon - Tue: 10:30 - 06:30, Wed - Fri: 10:30 - 07:30", None),
            (
                "Mon - Wed: 18:00 - 02:00, Thu 12:00 - 02:00",
                Some("Mon–Wed 18:00–02:00, Thu 12:00–02:00"),
            ),
        ] {
            let hours = Hours::told(text);
            assert_eq!(hours.map(|hours| hours.week(de)).as_deref(), want, "{text}");
        }
    }
}
