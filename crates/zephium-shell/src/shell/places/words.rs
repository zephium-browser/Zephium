//! What a person writes about when: "Pay rent by Friday", "Water the plants
//! every Monday at 9". Read while it is typed, and said back the same way.

use super::lexicon::{canonical, duration};
use std::ops::Range;

use crate::model::ResourceId;
use zephium_core::tasks::{Date, Repeat, RepeatFrom, RepeatUnit, TaskPriority};

mod past;
pub(crate) use past::past;
pub(in crate::shell) use past::{say_past, span, LocalDays};

/// A task as it was understood.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Written {
    pub deadline: Option<Date>,
    pub labels: Vec<String>,
    pub priority: TaskPriority,
    pub duration: Option<u32>,
    pub marks: Vec<Range<usize>>,
    pub title: String,
    pub due: Option<Date>,
    /// "17:30".
    pub time: Option<String>,
    pub repeat: Option<Repeat>,
    /// Put off without a day.
    pub later: bool,
    /// The list it was written for, by its name.
    pub list: Option<ResourceId>,
}

const DAYS: [&str; 7] = [
    "monday",
    "tuesday",
    "wednesday",
    "thursday",
    "friday",
    "saturday",
    "sunday",
];
const MONTHS: [&str; 12] = [
    "january",
    "february",
    "march",
    "april",
    "may",
    "june",
    "july",
    "august",
    "september",
    "october",
    "november",
    "december",
];
pub(super) const WORKDAYS: u8 = 0b001_1111;

/// Where words about time were found, and what they said.
#[derive(Default)]
struct Found {
    deadline: Option<(Range<usize>, Date)>,
    extra: Written,
    due: Option<(Range<usize>, Date)>,
    time: Option<(Range<usize>, (u8, u8))>,
    repeat: Option<(Range<usize>, Repeat)>,
    later: Option<Range<usize>>,
}

/// How much it matters, in a word that could also be of its name.
fn weight(word: &str) -> Option<TaskPriority> {
    Some(match word {
        "urgent" => TaskPriority::Urgent,
        "high" | "important" => TaskPriority::High,
        "medium" => TaskPriority::Medium,
        "low" => TaskPriority::Low,
        _ => return None,
    })
}

impl Found {
    fn holds(&self, word: &Word) -> bool {
        let one = |at: &Range<usize>| at.start < word.at.end && word.at.start < at.end;
        self.extra.marks.iter().any(one)
            || self.due.as_ref().is_some_and(|f| one(&f.0))
            || self.deadline.as_ref().is_some_and(|f| one(&f.0))
            || self.time.as_ref().is_some_and(|f| one(&f.0))
            || self.repeat.as_ref().is_some_and(|f| one(&f.0))
            || self.later.as_ref().is_some_and(one)
    }

    /// "for Home" at the end, where there is a list of that name.
    fn list(&mut self, text: &str, words: &[Word], lists: &[(ResourceId, String)]) {
        let plain = |name: &str| name.to_lowercase();
        if let Some(at) = self.extra.labels.iter().position(|label| {
            let same = |name: &str| plain(name).replace(' ', "-") == plain(label);
            lists.iter().any(|(_, name)| same(name))
        }) {
            let label = plain(&self.extra.labels.remove(at));
            let mut named = lists.iter();
            let named = named.find(|(_, name)| plain(name).replace(' ', "-") == label);
            self.extra.list = named.map(|(id, _)| *id);
            return;
        }
        for (i, word) in words.iter().enumerate().skip(1) {
            if !matches!(word.text.as_str(), "for" | "in") || self.holds(word) {
                continue;
            }
            let mut best: Option<(usize, ResourceId)> = None;
            for (id, name) in lists {
                let long = name.split_whitespace().count();
                let Some(last) = words.get(i + long).filter(|_| long > 0) else {
                    continue;
                };
                let said = text.get(words[i + 1].at.start..last.at.end);
                let rest = words[i + long + 1..].iter();
                let ends = rest
                    .clone()
                    .all(|w| self.holds(w) || weight(&w.text).is_some());
                if ends
                    && said.is_some_and(|said| plain(said) == plain(name))
                    && best.is_none_or(|(n, _)| n < long)
                {
                    best = Some((long, *id));
                }
            }
            if let Some((long, id)) = best {
                self.extra.list = Some(id);
                self.extra.marks.push(word.at.start..words[i + long].at.end);
                return;
            }
        }
    }

    /// "high" after what is known of it, or after a comma. Anywhere else it
    /// is a word like any other.
    fn weight(&mut self, text: &str, words: &[Word]) {
        if self.extra.priority != TaskPriority::None {
            return;
        }
        let comma = |w: &Word| text.get(w.at.end..).is_some_and(|t| t.starts_with(','));
        for (i, word) in words.iter().enumerate().skip(1) {
            let Some(priority) = weight(&word.text).filter(|_| !self.holds(word)) else {
                continue;
            };
            let named = |w: Option<&Word>| w.is_some_and(|w| w.text == "priority");
            let at = if named(words.get(i + 1)) {
                word.at.start..words[i + 1].at.end
            } else if named(words.get(i - 1)) {
                words[i - 1].at.start..word.at.end
            } else {
                let before = &words[i - 1];
                let ends = words[i + 1..].iter().all(|w| self.holds(w)) || comma(word);
                let alone = priority == TaskPriority::Urgent && i + 1 == words.len();
                if !ends || !(alone || comma(before) || self.holds(before)) {
                    continue;
                }
                word.at.clone()
            };
            self.extra.priority = priority;
            return self.extra.marks.push(at);
        }
    }
}

struct Word {
    at: Range<usize>,
    text: String,
}

/// Reads a task. Words in quotes are only its name.
pub fn read(text: &str, today: Date) -> Written {
    parse(text, today, 0, None)
}

pub fn parse(text: &str, today: Date, week_start: u8, literal: Option<Range<usize>>) -> Written {
    parse_for(text, today, week_start, literal, &[])
}

/// The same where there are `lists` it can be meant for.
pub fn parse_for(
    text: &str,
    today: Date,
    week_start: u8,
    literal: Option<Range<usize>>,
    lists: &[(ResourceId, String)],
) -> Written {
    if text.len() > 16384 {
        return Written {
            title: text.to_owned(),
            ..Default::default()
        };
    }
    let mut words = split(text);
    if let Some(range) = literal {
        for word in &mut words {
            if word.at.start < range.end && word.at.end > range.start {
                word.text.clear();
            }
        }
    }
    let mut found = Found::default();
    let mut i = 0;
    while i < words.len() {
        i += step(&words[i..], today, week_start % 7, &mut found).max(1);
    }
    found.list(text, &words, lists);
    found.weight(text, &words);
    let mut due = found.due.as_ref().map(|(_, date)| *date);
    let repeat = found.repeat.as_ref().map(|(_, repeat)| *repeat);
    if let Some(repeat) = &repeat
        && due.is_none()
    {
        due = Some(first_day(repeat, today));
    }
    if due.is_none() && found.time.is_some() {
        due = Some(today);
    }
    let mut cut: Vec<Range<usize>> = [
        found.due.map(|f| f.0),
        found.deadline.as_ref().map(|f| f.0.clone()),
        found.time.as_ref().map(|f| f.0.clone()),
        found.repeat.map(|f| f.0),
        found.later.clone(),
    ]
    .into_iter()
    .flatten()
    .collect();
    cut.append(&mut found.extra.marks);
    cut.sort_by_key(|r| r.start);
    let mut title = String::new();
    let mut from = 0;
    for r in &cut {
        title.push_str(text.get(from..r.start).unwrap_or_default());
        from = r.end.max(from);
    }
    title.push_str(text.get(from..).unwrap_or_default());
    let title = title.split_whitespace().collect::<Vec<_>>().join(" ");
    // What was between two commas can be gone.
    let title = title.replace(" ,", ",").replace(",,", ",");
    let title = title
        .trim_matches(|c: char| c == ',' || c.is_whitespace())
        .to_owned();
    if title.is_empty() {
        // "Friday" alone is a name, not a day without a task.
        return Written {
            title: text.trim().to_owned(),
            due: None,
            time: None,
            repeat: None,
            ..Default::default()
        };
    }
    Written {
        title,
        due,
        time: found.time.map(|(_, (h, m))| format!("{h:02}:{m:02}")),
        repeat,
        later: found.later.is_some() && due.is_none() && found.deadline.is_none(),
        deadline: found.deadline.map(|p| p.1),
        marks: cut,
        ..found.extra
    }
}

fn split(text: &str) -> Vec<Word> {
    let mut words = Vec::new();
    let mut start = None;
    let mut quoted = false;
    for (at, c) in text.char_indices().chain([(text.len(), ' ')]) {
        let quote = matches!(c, '"' | '“' | '”');
        if quote {
            quoted = !quoted && c != '”';
        }
        if c.is_whitespace() || quote {
            if let Some(from) = start.take() {
                push(&mut words, text, from..at);
            }
        } else if start.is_none() && !quoted {
            start = Some(at);
        }
    }
    words
}

fn push(words: &mut Vec<Word>, text: &str, at: Range<usize>) {
    let Some(word) = text.get(at.clone()) else {
        return;
    };
    let word = word.trim_end_matches([',', '.', ';', '!', '?']);
    if !word.is_empty() {
        words.push(Word {
            at: at.start..at.start + word.len(),
            text: canonical(&word.to_lowercase()).into(),
        });
    }
}

/// Reads what starts at the first of `words`. Says how many it used.
fn step(words: &[Word], today: Date, week_start: u8, found: &mut Found) -> usize {
    let lead = usize::from(
        words.len() > 1
            && matches!(
                words[0].text.as_str(),
                "on" | "am" | "by" | "at" | "until" | "due"
            ),
    );
    let span = |n: usize| words[0].at.start..words[n - 1].at.end;
    let first = words[0].text.as_str();
    if let Some(label) = first.strip_prefix('#').filter(|l| {
        !l.is_empty()
            && l.len() <= 96
            && l.chars()
                .all(|c| c.is_alphanumeric() || matches!(c, '-' | '_'))
    }) {
        if !found.extra.labels.iter().any(|s| s == label) {
            found.extra.labels.push(label.into());
        }
        found.extra.marks.push(span(1));
        return 1;
    }
    let priority = match first {
        "!urgent" | "!dringend" | "!pilne" | "!4" => Some(TaskPriority::Urgent),
        "!high" | "!hoch" | "!wysoki" | "!wysoka" | "!3" => Some(TaskPriority::High),
        "!medium" | "!mittel" | "!średni" | "!średnia" | "!2" => Some(TaskPriority::Medium),
        "!low" | "!niedrig" | "!niski" | "!niska" | "!1" => Some(TaskPriority::Low),
        _ => None,
    };
    if let Some(priority) = priority
        && found.extra.priority == TaskPriority::None
    {
        found.extra.priority = priority;
        found.extra.marks.push(span(1));
        return 1;
    }
    if found.extra.duration.is_none()
        && let Some((n, minutes)) = length(words)
    {
        found.extra.duration = Some(minutes);
        found.extra.marks.push(span(n));
        return n;
    }
    if found.repeat.is_none()
        && let Some((n, repeat)) = repeat(words)
    {
        found.repeat = Some((span(n), repeat));
        return n;
    }
    let rest = &words[lead..];
    if words[0].text != "at"
        && let Some((n, date)) = day(rest, today, lead == 1, week_start)
    {
        let slot = if matches!(first, "by" | "until" | "due") {
            &mut found.deadline
        } else {
            &mut found.due
        };
        if slot.is_none() {
            *slot = Some((span(n + lead), date));
        }
        return n + lead;
    }
    if found.time.is_none()
        && let Some((n, time)) = time(rest, words[0].text == "at")
    {
        found.time = Some((span(n + lead), time));
        return n + lead;
    }
    if words[0].text == "someday" || words.len() == 1 && words[0].text == "later" {
        found.later = Some(span(1));
    }
    1
}

/// How long it takes: "30min", "30 min", "for an hour".
fn length(words: &[Word]) -> Option<(usize, u32)> {
    let told = words[0].text == "for";
    let words = words.get(usize::from(told)..)?;
    let first = words.first()?.text.as_str();
    let used = usize::from(told);
    if let Some(minutes) = duration(first) {
        return Some((used + 1, minutes));
    }
    let many = match first {
        "a" | "an" if told => "1",
        n => n,
    };
    let unit = &words.get(1)?.text;
    // "by dec 24 45min" says a day and then how long.
    if !unit.chars().all(char::is_alphabetic) {
        return None;
    }
    Some((used + 2, duration(&format!("{many}{unit}"))?))
}

fn weekday(word: &str, short: bool) -> Option<u8> {
    DAYS.iter()
        .position(|d| *d == word || short && word.len() >= 3 && d.starts_with(word))
        .map(|i| i as u8)
}

/// The next time it is this weekday, never today.
fn coming(today: Date, weekday: u8) -> Option<Date> {
    let ahead = (7 + i32::from(weekday) - i32::from(today.weekday())) % 7;
    today.add_days(if ahead == 0 { 7 } else { ahead })
}

fn count(word: &str) -> Option<u16> {
    Some(match word {
        "a" | "an" | "one" => 1,
        "two" => 2,
        "three" => 3,
        "four" => 4,
        "five" => 5,
        "six" => 6,
        n => n.parse().ok().filter(|n| (1..=365).contains(n))?,
    })
}

fn unit(word: &str) -> Option<RepeatUnit> {
    Some(match word.strip_suffix('s').unwrap_or(word) {
        "day" => RepeatUnit::Day,
        "week" => RepeatUnit::Week,
        "month" => RepeatUnit::Month,
        "year" => RepeatUnit::Year,
        _ => return None,
    })
}

fn after(today: Date, n: u16, unit: RepeatUnit) -> Option<Date> {
    let n = i32::from(n);
    match unit {
        RepeatUnit::Day => today.add_days(n),
        RepeatUnit::Week => today.add_days(n * 7),
        RepeatUnit::Month => today.add_months(n, today.day()),
        RepeatUnit::Year => today.add_months(n * 12, today.day()),
    }
}

/// `led`: a word like "by" stands before it, so a short name is a day.
fn day(words: &[Word], today: Date, led: bool, week_start: u8) -> Option<(usize, Date)> {
    let at = |i: usize| words.get(i).map_or("", |w| w.text.as_str());
    let first = at(0);
    match first {
        "today" | "tonight" => return Some((1, today)),
        "aftertomorrow" => return Some((1, today.add_days(2)?)),
        "tomorrow" => return Some((1, today.add_days(1)?)),
        "this" | "next" => {
            let (next, word) = (first == "next", at(1));
            let start = today.add_days(7 - i32::from((today.weekday() + 7 - week_start) % 7))?;
            if let Some(day) = weekday(word, true) {
                return Some((
                    2,
                    if next {
                        start.add_days(i32::from((day + 7 - week_start) % 7))?
                    } else {
                        coming(today, day)?
                    },
                ));
            }
            return Some((
                2,
                match word {
                    "weekend" if next => start.add_days(i32::from((12 - week_start) % 7))?,
                    "weekend" if today.weekday() >= 5 => today,
                    "weekend" => coming(today, 5)?,
                    "week" if next => start,
                    "month" if next => {
                        let same = today.add_months(1, 1)?;
                        Date::new(same.year(), same.month(), 1)?
                    }
                    _ => return None,
                },
            ));
        }
        "in" if unit(at(1)).is_some() => return Some((2, after(today, 1, unit(at(1))?)?)),
        "in" => return Some((3, after(today, count(at(1))?, unit(at(2))?)?)),
        _ => {}
    }
    if let Some(day) = weekday(first, led) {
        return Some((1, coming(today, day)?));
    }
    if let Ok(date) = first.parse::<Date>() {
        return Some((1, date));
    }
    let (n, day, month) = if let (Some(day), Some(month)) = (ordinal(first), month(at(1))) {
        (2, day, month)
    } else if let (Some(month), Some(day)) = (month(first), ordinal(at(1))) {
        (2, day, month)
    } else {
        return None;
    };
    if let Some(year) = at(n).parse().ok().filter(|y| (2000..2200).contains(y)) {
        return Some((n + 1, Date::new(year, month, day)?));
    }
    let date = Date::new(today.year(), month, day).filter(|d| *d >= today);
    Some((
        n,
        date.or_else(|| (1..=8).find_map(|y| Date::new(today.year() + y, month, day)))?,
    ))
}

fn ordinal(word: &str) -> Option<u8> {
    let word = ["st", "nd", "rd", "th"]
        .iter()
        .find_map(|end| word.strip_suffix(end))
        .unwrap_or(word);
    word.parse().ok().filter(|d| (1..=31).contains(d))
}

fn month(word: &str) -> Option<u8> {
    MONTHS
        .iter()
        .position(|m| *m == word || word.len() >= 3 && m.starts_with(word))
        .map(|i| i as u8 + 1)
}

/// `told`: "at" stands before it, so a bare number is an hour.
fn time(words: &[Word], told: bool) -> Option<(usize, (u8, u8))> {
    let first = words.first()?.text.as_str();
    let half = words.get(1).map(|w| w.text.as_str());
    if matches!(half, Some("am" | "pm"))
        && let Some(time) = super::super::flow::clock(&format!("{first} {}", half?))
    {
        return Some((2, time));
    }
    match first {
        "noon" if told => return Some((1, (12, 0))),
        "midnight" if told => return Some((1, (0, 0))),
        _ => {}
    }
    let digit = first.starts_with(|c: char| c.is_ascii_digit());
    let sure = told
        || first.contains(':') && first.len() >= 4
        || first.ends_with("am")
        || first.ends_with("pm");
    if !digit || !sure {
        return None;
    }
    let (hour, minute) = super::super::flow::clock(first)?;
    // Nobody means three in the night by "at 3".
    let day = told && first.len() == 1 && (1..=7).contains(&hour);
    Some((1, (hour + if day { 12 } else { 0 }, minute)))
}

fn repeat(words: &[Word]) -> Option<(usize, Repeat)> {
    let at = |i: usize| words.get(i).map_or("", |w| w.text.as_str());
    let every = |every, unit, weekdays| Repeat {
        every,
        unit,
        weekdays,
        month_day: None,
        from: RepeatFrom::Due,
        until: None,
    };
    match at(0) {
        "daily" => return Some((1, every(1, RepeatUnit::Day, 0))),
        "every" => {}
        _ => return None,
    }
    if matches!(at(1), "weekday" | "workday") {
        return Some((2, every(1, RepeatUnit::Week, WORKDAYS)));
    }
    let (n, skip) = if at(1) == "other" {
        (2, 2)
    } else if let Some(n) = count(at(1)) {
        (n, 2)
    } else {
        (1, 1)
    };
    if let Some(unit) = unit(at(skip)) {
        return Some((skip + 1, every(n, unit, 0)));
    }
    // "every Monday and Thursday", "every mon, wed, fri".
    let mut days = 0;
    let mut used = skip;
    let mut i = skip;
    while let Some(day) = weekday(at(i).strip_suffix('s').unwrap_or(at(i)), true) {
        days |= 1 << day;
        used = i + 1;
        i = used + usize::from(matches!(at(used), "and" | "&"));
    }
    (days != 0).then(|| (used, every(n, RepeatUnit::Week, days)))
}

/// The first day a repeat falls on, from `day` on.
fn first_day(repeat: &Repeat, day: Date) -> Date {
    if repeat.weekdays == 0 {
        return day;
    }
    (0..7)
        .filter_map(|n| day.add_days(n))
        .find(|d| repeat.weekdays & (1 << d.weekday()) != 0)
        .unwrap_or(day)
}

fn short(names: &[&str], i: usize) -> String {
    let mut name: String = names
        .get(i)
        .copied()
        .unwrap_or_default()
        .chars()
        .take(3)
        .collect();
    if let Some(first) = name.get_mut(..1) {
        first.make_ascii_uppercase();
    }
    name
}

fn long(names: &[&str], i: usize) -> String {
    let mut name = names.get(i).copied().unwrap_or_default().to_owned();
    if let Some(first) = name.get_mut(..1) {
        first.make_ascii_uppercase();
    }
    name
}

pub(in crate::shell) fn local_date(t: &jiff::Zoned) -> Option<Date> {
    Date::new(t.year() as u16, t.month() as u8, t.day() as u8)
}

pub(in crate::shell) fn clock(m: u16) -> String {
    format!("{:02}:{:02}", m / 60, m % 60)
}

/// A day the way a person says it from today.
pub fn say_day(date: Date, today: Date) -> String {
    let near = |n: i32| today.add_days(n) == Some(date);
    if near(0) {
        return "Today".into();
    } else if near(1) {
        return "Tomorrow".into();
    } else if near(-1) {
        return "Yesterday".into();
    } else if (2..7).any(near) {
        return short(&DAYS, date.weekday().into());
    }
    let month = short(&MONTHS, usize::from(date.month()).saturating_sub(1));
    // Far enough away, a month alone could be last year's or the next's.
    let close = today.add_days(300).is_some_and(|far| date < far)
        && today.add_days(-60).is_some_and(|past| date > past);
    if close {
        format!("{} {month}", date.day())
    } else {
        format!("{} {month} {}", date.day(), date.year())
    }
}

/// "19 December".
pub fn say_date_only(date: Date) -> String {
    let month = long(&MONTHS, usize::from(date.month()).saturating_sub(1));
    format!("{} {month}", date.day())
}

/// "Saturday, 19 December".
pub fn say_whole_day(date: Date) -> String {
    let month = long(&MONTHS, usize::from(date.month()).saturating_sub(1));
    let weekday = long(&DAYS, date.weekday().into());
    format!("{weekday}, {} {month}", date.day())
}

/// "21 – 27 December", with the year where it is not this one.
pub(super) fn say_week(first: Date, last: Date, today: Date) -> String {
    let month = |d: Date| long(&MONTHS, usize::from(d.month()).saturating_sub(1));
    let from = if first.month() == last.month() {
        first.day().to_string()
    } else {
        format!("{} {}", first.day(), month(first))
    };
    let year = if last.year() == today.year() || first.year() == today.year() {
        String::new()
    } else {
        format!(" {}", last.year())
    };
    format!("{from} – {} {}{year}", last.day(), month(last))
}

/// "19 Dec".
pub(super) fn say_date(date: Date) -> String {
    let month = short(&MONTHS, usize::from(date.month()).saturating_sub(1));
    format!("{} {month}", date.day())
}

/// "Fri".
pub(super) fn say_weekday(date: Date) -> String {
    short(&DAYS, date.weekday().into())
}

/// The first letter of a day of the week, Monday being 0.
pub(super) fn weekday_letter(day: u8) -> String {
    short(&DAYS, day.into()).chars().take(1).collect()
}

/// "December 2026".
pub(in crate::shell) fn say_month(date: Date) -> String {
    let month = long(&MONTHS, usize::from(date.month()).saturating_sub(1));
    format!("{month} {}", date.year())
}

pub fn say_repeat(repeat: &Repeat) -> String {
    let unit = match repeat.unit {
        RepeatUnit::Day => "day",
        RepeatUnit::Week => "week",
        RepeatUnit::Month => "month",
        RepeatUnit::Year => "year",
    };
    let days: Vec<usize> = (0..7).filter(|d| repeat.weekdays & (1 << d) != 0).collect();
    let each = match days.as_slice() {
        [] => None,
        _ if repeat.weekdays == WORKDAYS => Some("weekday".to_owned()),
        [one] => Some(long(&DAYS, *one)),
        many => Some(
            many.iter()
                .map(|d| short(&DAYS, *d))
                .collect::<Vec<_>>()
                .join(", "),
        ),
    };
    match (repeat.every, each) {
        (1, Some(each)) => format!("Every {each}"),
        (1, None) => format!("Every {unit}"),
        (n, Some(each)) => format!("Every {n} {unit}s, {each}"),
        (n, None) => format!("Every {n} {unit}s"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // A Saturday.
    fn today() -> Date {
        "2026-12-19".parse().unwrap()
    }

    fn line(text: &str) -> String {
        let w = read(text, today());
        let mut line = w.title;
        for part in [
            w.due.map(|d| d.to_string()),
            w.deadline.map(|d| format!("by {d}")),
            w.time,
            w.repeat.map(|r| say_repeat(&r)),
            w.later.then(|| "later".to_owned()),
            (w.priority != TaskPriority::None).then(|| format!("{:?}", w.priority)),
            w.duration.map(|m| format!("{m}min")),
            (!w.labels.is_empty()).then(|| w.labels.join(",")),
        ]
        .into_iter()
        .flatten()
        {
            line.push_str(" | ");
            line.push_str(&part);
        }
        line
    }

    #[test]
    fn line_table_and_literal_correction() {
        for row in include_str!("lines.tsv").lines() {
            let (text, want) = row.split_once('\t').unwrap();
            assert_eq!(line(text), want, "{text}");
            for range in read(text, today()).marks {
                let corrected = parse(text, today(), 0, Some(range.clone()));
                assert!(corrected.title.contains(&text[range]), "{text}");
            }
        }
        let sunday = parse("Shop next week", today(), 6, None);
        assert_eq!(sunday.due, today().add_days(1));
    }

    #[test]
    fn natural_dates_are_read_out_of_the_name() {
        for (text, want) in [
            ("Buy milk", "Buy milk"),
            ("Pay rent by Friday", "Pay rent | by 2026-12-25"),
            ("Friday pay rent", "pay rent | 2026-12-25"),
            (
                "Call Anna saturday at 5pm",
                "Call Anna | 2026-12-26 | 17:00",
            ),
            ("Call Anna at 17:30 today", "Call Anna | 2026-12-19 | 17:30"),
            ("Stand-up 9:15", "Stand-up | 2026-12-19 | 09:15"),
            ("Book the flat in 2 weeks", "Book the flat | 2027-01-02"),
            ("Passport next month", "Passport | 2027-01-01"),
            ("Review next tuesday", "Review | 2026-12-22"),
            (
                "Dentist on 12 Jan, bring card",
                "Dentist, bring card | 2027-01-12",
            ),
            ("Taxes March 3rd 2028", "Taxes | 2028-03-03"),
            (
                "Plants every Monday at 9",
                "Plants | 2026-12-21 | 09:00 | Every Monday",
            ),
            (
                "Gym every mon, wed and fri",
                "Gym | 2026-12-21 | Every Mon, Wed, Fri",
            ),
            ("Inbox every weekday", "Inbox | 2026-12-21 | Every weekday"),
            (
                "Backup every 2 weeks",
                "Backup | 2026-12-19 | Every 2 weeks",
            ),
            ("Learn the piano someday", "Learn the piano | later"),
            ("Call Anna for 30 min", "Call Anna | 30min"),
            ("Read for an hour", "Read | 60min"),
            ("Clean 2 hours tomorrow", "Clean | 2026-12-20 | 120min"),
        ] {
            assert_eq!(line(text), want, "{text}");
        }
    }

    #[test]
    fn what_matters_and_where_it_belongs_is_read_at_the_end() {
        let lists = [
            (1, "Zephium"),
            (2, "Home"),
            (3, "Home office"),
            (4, "To read"),
        ]
        .map(|(n, name): (u128, _)| (ResourceId::from(n), name.to_owned()));
        for (text, title, list, priority) in [
            (
                "Send the invoice to Maya tomorrow at 3, high, for Zephium",
                "Send the invoice to Maya",
                1,
                "High",
            ),
            (
                "Paint the hall for home urgent",
                "Paint the hall",
                2,
                "Urgent",
            ),
            ("Fix the lamp in Home office", "Fix the lamp", 3, "None"),
            ("Dune #to-read", "Dune", 4, "None"),
            ("Call Ada, low", "Call Ada", 0, "Low"),
            ("Call Ada high priority", "Call Ada", 0, "High"),
            ("Buy paint for Home today", "Buy paint", 2, "None"),
            // Words like any other.
            ("Aim high", "Aim high", 0, "None"),
            (
                "Set the bar high for Leon",
                "Set the bar high for Leon",
                0,
                "None",
            ),
            (
                "Look for home insurance",
                "Look for home insurance",
                0,
                "None",
            ),
            ("Read about low tides", "Read about low tides", 0, "None"),
        ] {
            let w = parse_for(text, today(), 0, None, &lists);
            let list = (list > 0).then(|| ResourceId::from(list));
            assert_eq!(
                (w.title.as_str(), w.list, format!("{:?}", w.priority)),
                (title, list, priority.to_owned()),
                "{text}"
            );
            assert!(w.labels.is_empty());
        }
        let w = parse_for("Tea at 3 tomorrow", today(), 0, None, &lists);
        assert_eq!(w.time.as_deref(), Some("15:00"));
    }

    #[test]
    fn words_that_only_look_like_dates_stay_in_the_name() {
        for text in [
            "Friday",
            "Read about the sun",
            "March for the planet",
            "Meet at the station",
            "Buy 12 eggs",
            "Wait for an answer",
            "Room for 12",
            "Plan \"Good Friday\" menu",
            "Explain why every test is slow",
            "Later is better than never",
            "Order 30 February pins",
            "in 9999999999 days",
            "",
            "ünter “Montag” öffnen",
        ] {
            assert_eq!(line(text), text, "{text}");
        }
    }

    #[test]
    fn days_are_said_from_today() {
        let say = |n: i32| say_day(today().add_days(n).unwrap(), today());
        assert_eq!(
            [-90, -30, -1, 0, 1, 2, 6, 7, 20, 400].map(say),
            [
                "20 Sep 2026",
                "19 Nov",
                "Yesterday",
                "Today",
                "Tomorrow",
                "Mon",
                "Fri",
                "26 Dec",
                "8 Jan",
                "23 Jan 2028"
            ]
        );
    }
}
