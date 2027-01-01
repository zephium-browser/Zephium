//! What was read of the history, as lines: by day, the pages found with one
//! search under it, and each page of a day once.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

use gpui::SharedString;
use zephium_core::ports::store::HistoryVisit;
use zephium_core::product::ClosedPage;
use zephium_core::tasks::Date;
use zephium_host::history::Visits;

use super::super::listed::key;
use super::super::words::LocalDays;
use super::clock;

/// So many closed pages are shown before the visits.
const CLOSED: usize = 3;
/// So many pages of one search, when there are more than one more.
const FOUND: usize = 3;
/// So many pages with the words in their name, before those that say them.
const NAMED: usize = 5;

/// Which visit it is: the part it was read in, and its place there.
type Which = (u32, u32);

#[derive(Clone, Debug, PartialEq)]
pub(in crate::shell::places) enum Line {
    ClosedHead,
    Closed(ClosedPage),
    MoreClosed(usize),
    Day(Date),
    /// Pages found by their names, or by what they say.
    Part {
        said: bool,
        count: usize,
    },
    /// Something was looked for, and the pages under it were found.
    Search {
        words: SharedString,
        minute: u16,
    },
    /// One page on one day, at its last time, and how often it was open.
    Visit {
        which: Which,
        date: Date,
        minute: u16,
        times: u32,
        /// It hangs on a search, and whether it is the last that does.
        hangs: Option<bool>,
    },
    More {
        group: u64,
        count: usize,
        /// Under a search.
        hangs: bool,
        last: bool,
        /// The first of them.
        next: Vec<Which>,
    },
    /// The collection one of the pages above was kept in.
    KeptIn {
        name: SharedString,
        last: bool,
    },
    /// When else that day, asked for.
    Again(SharedString),
    NotRead,
    Elsewhere,
}

impl Line {
    /// It belongs to the search above it.
    fn hangs(&self) -> bool {
        match self {
            Self::Visit { hangs, .. } => hangs.is_some(),
            Self::More { hangs, .. } => *hangs,
            Self::KeptIn { .. } | Self::Again(_) => true,
            _ => false,
        }
    }
}

#[derive(Default)]
struct Entry {
    words: Option<SharedString>,
    minute: u16,
    pages: Vec<(Which, u16, u32)>,
}

/// The lines of the visits read so far, made once for each reading.
#[derive(Default)]
pub(in crate::shell::places) struct Lines {
    visits: Visits,
    today: Option<Date>,
    /// Something is looked for in words, so days don't matter.
    found: bool,
    lines: Rc<Vec<Line>>,
    keys: Vec<u64>,
    /// The visit whose other times are shown.
    unfolded: Option<i64>,
    /// Groups that are shown whole.
    opened: HashSet<u64>,
    all_closed: bool,
    stale: bool,
    /// While the pointer is over them, what is visited now waits for it to
    /// leave: a row never moves from under a hand.
    floor: Option<(i64, i64)>,
    above: Vec<Line>,
    below: Option<Line>,
    /// The moments that were asked for how full their days were.
    pub(super) counted: Vec<i64>,
}

impl Lines {
    #[cfg(test)]
    pub fn again(&mut self) -> usize {
        self.read().len()
    }

    pub fn unfold(&mut self, visit: i64) {
        self.unfolded = (self.unfolded != Some(visit)).then_some(visit);
        self.stale = true;
    }

    pub fn open_group(&mut self, group: u64) {
        self.opened.insert(group);
        self.stale = true;
    }

    pub fn show_closed(&mut self) {
        self.all_closed = true;
    }

    /// The pointer came over them or left.
    pub fn hold(&mut self, over: bool) {
        let newest = self.visits.iter().next();
        let newest = newest.map(|v| (v.visited_at, v.id));
        self.floor = newest.filter(|_| over);
        self.stale = true;
    }

    /// Lets go of what was read.
    pub fn forget(&mut self) {
        *self = Self::default();
    }

    /// Whether anything is different from the last time.
    pub fn take(&mut self, visits: &Visits, today: Date, found: bool) -> bool {
        let (old, new) = (self.visits.parts(), visits.parts());
        let same = old.len() == new.len() && old.iter().zip(new).all(|(a, b)| Arc::ptr_eq(a, b));
        if same && self.today == Some(today) && self.found == found && !self.stale {
            return false;
        }
        self.visits = visits.clone();
        self.today = Some(today);
        self.found = found;
        self.stale = false;
        self.lines = Rc::new(self.read());
        self.keys = self.lines.iter().map(|line| self.key_of(line)).collect();
        true
    }

    pub fn frame(&mut self, mut closed: Vec<ClosedPage>, below: Option<Line>) {
        let more = closed.len().saturating_sub(CLOSED);
        let folds = more > 1 && !self.all_closed;
        if folds {
            closed.truncate(CLOSED);
        }
        let mut above: Vec<_> = closed.into_iter().map(Line::Closed).collect();
        if folds {
            above.push(Line::MoreClosed(more));
        }
        if !above.is_empty() {
            above.insert(0, Line::ClosedHead);
        }
        (self.above, self.below) = (above, below);
    }

    /// What tells each of them apart, in their order.
    pub fn keys(&self) -> Vec<u64> {
        let above = self.above.iter().map(|line| self.key_of(line));
        let below = self.below.iter().map(|line| self.key_of(line));
        above
            .chain(self.keys.iter().copied())
            .chain(below)
            .collect()
    }

    fn key_of(&self, line: &Line) -> u64 {
        match line {
            Line::ClosedHead => key("closed"),
            Line::Closed(page) => key((1, page.card.bytes(), format!("{:?}", page.revision))),
            Line::MoreClosed(_) => key("more-closed"),
            Line::Day(date) => key((2, date.epoch_days())),
            Line::Part { said, .. } => key((3, said)),
            Line::Search { words, minute } => key((4, words, minute)),
            Line::Visit { which, hangs, .. } => {
                let visit = self.visit_at(*which);
                key((5, visit.map(|v| (v.id, v.found.is_some())), hangs.is_some()))
            }
            Line::More { group, count, .. } => key((6, group, count)),
            Line::KeptIn { name, .. } => key((7, name)),
            Line::Again(words) => key((8, words)),
            Line::NotRead => key("not-read"),
            Line::Elsewhere => key("elsewhere"),
        }
    }

    fn read(&self) -> Vec<Line> {
        if self.found {
            self.read_found()
        } else {
            self.read_days()
        }
    }

    fn all(&self) -> impl Iterator<Item = (Which, &HistoryVisit)> {
        let parts = self.visits.parts().iter().enumerate();
        parts
            .flat_map(|(part, visits)| {
                let visits = visits.iter().enumerate();
                visits.map(move |(at, visit)| ((part as u32, at as u32), visit))
            })
            .filter(|(_, visit)| {
                let when = (visit.visited_at, visit.id);
                self.floor.is_none_or(|floor| when <= floor)
            })
    }

    /// Each page once, the last time it was open.
    fn read_found(&self) -> Vec<Line> {
        let mut days = LocalDays::default();
        let mut seen = HashSet::new();
        let (mut named, mut said) = (Vec::new(), Vec::new());
        for (which, visit) in self.all() {
            if !seen.insert(visit.url.as_str()) {
                continue;
            }
            let Some((date, minute)) = days.at(visit.visited_at) else {
                continue;
            };
            let line = Line::Visit {
                which,
                date,
                minute,
                times: 1,
                hangs: None,
            };
            match visit.found {
                Some(_) => said.push(line),
                None => named.push(line),
            }
        }
        let mut lines = Vec::with_capacity(named.len() + said.len() + 3);
        let group = key("named");
        let count = named.len();
        let folds = !said.is_empty() && count > NAMED + 1 && !self.opened.contains(&group);
        if count > 0 {
            lines.push(Line::Part { said: false, count });
            let shown = if folds { NAMED } else { count };
            lines.extend(named.into_iter().take(shown));
            if folds {
                lines.push(Line::More {
                    group,
                    count: count - NAMED,
                    hangs: false,
                    last: true,
                    next: Vec::new(),
                });
            }
        }
        if !said.is_empty() {
            lines.push(Line::Part {
                said: true,
                count: said.len(),
            });
            lines.extend(said);
        }
        lines
    }

    fn read_days(&self) -> Vec<Line> {
        let mut days = LocalDays::default();
        let mut lines = Vec::with_capacity(self.visits.len() + 16);
        let mut day: Option<Date> = None;
        let mut entries: Vec<Entry> = Vec::new();
        // Where each page and each search of the day stands among them.
        let mut pages: HashMap<&str, (usize, usize)> = HashMap::new();
        let mut searches: HashMap<&str, usize> = HashMap::new();
        let mut again: Option<Vec<u16>> = None;
        let mut unfolded: Option<&str> = None;
        for (which, visit) in self.all() {
            let Some((date, minute)) = days.at(visit.visited_at) else {
                continue;
            };
            if day != Some(date) {
                if let Some(day) = day {
                    self.tell(day, std::mem::take(&mut entries), again.take(), &mut lines);
                }
                day = Some(date);
                pages.clear();
                searches.clear();
                unfolded = None;
            }
            if let Some((entry, page)) = pages.get(visit.url.as_str()) {
                entries[*entry].pages[*page].2 += 1;
                if unfolded == Some(&visit.url) {
                    again.get_or_insert_default().push(minute);
                }
                continue;
            }
            if self.unfolded == Some(visit.id) {
                unfolded = Some(&visit.url);
            }
            let words = visit.search.as_deref().filter(|words| !words.is_empty());
            let entry = words.and_then(|words| searches.get(words).copied());
            let entry = entry.unwrap_or_else(|| {
                entries.push(Entry {
                    words: words.map(|words| words.to_owned().into()),
                    minute,
                    pages: Vec::new(),
                });
                let at = entries.len() - 1;
                if let Some(words) = words {
                    searches.insert(words, at);
                }
                at
            });
            let into = &mut entries[entry];
            // The search was made before the first page of it was opened.
            into.minute = minute;
            pages.insert(&visit.url, (entry, into.pages.len()));
            into.pages.push((which, minute, 1));
        }
        if let Some(day) = day {
            self.tell(day, entries, again, &mut lines);
        }
        lines
    }

    /// One day, as lines.
    fn tell(&self, date: Date, entries: Vec<Entry>, again: Option<Vec<u16>>, out: &mut Vec<Line>) {
        out.push(Line::Day(date));
        let unfolds = |which: Which| {
            let visit = self.visit_at(which);
            visit.is_some_and(|v| self.unfolded == Some(v.id))
        };
        let mut again = again.map(|times| Line::Again(other_times(&times)));
        for entry in entries {
            let Some(words) = entry.words else {
                for (which, minute, times) in entry.pages {
                    out.push(Line::Visit {
                        which,
                        date,
                        minute,
                        times,
                        hangs: None,
                    });
                    out.extend(again.take_if(|_| unfolds(which)));
                }
                continue;
            };
            let group = key((date.epoch_days(), &words));
            out.push(Line::Search {
                words,
                minute: entry.minute,
            });
            let count = entry.pages.len();
            let shown = match count > FOUND + 1 && !self.opened.contains(&group) {
                true => FOUND,
                false => count,
            };
            let mut kept: Vec<SharedString> = Vec::new();
            for (which, ..) in &entry.pages {
                let name = self.visit_at(*which).and_then(|v| v.kept.as_deref());
                let name = name.filter(|name| !name.is_empty());
                if let Some(name) = name.filter(|name| !kept.iter().any(|k| k == name)) {
                    kept.push(name.to_owned().into());
                }
            }
            let more = shown < count;
            let next = entry.pages.iter().skip(shown).take(FOUND);
            let next: Vec<_> = next.map(|(which, ..)| *which).collect();
            for (n, (which, minute, times)) in entry.pages.into_iter().take(shown).enumerate() {
                out.push(Line::Visit {
                    which,
                    date,
                    minute,
                    times,
                    hangs: Some(n + 1 == shown && !more && kept.is_empty()),
                });
                out.extend(again.take_if(|_| unfolds(which)));
            }
            if more {
                out.push(Line::More {
                    group,
                    count: count - shown,
                    hangs: true,
                    last: kept.is_empty(),
                    next,
                });
            }
            let last = kept.len();
            for (n, name) in kept.into_iter().enumerate() {
                out.push(Line::KeptIn {
                    name,
                    last: n + 1 == last,
                });
            }
        }
    }

    /// Which lines stand beside each other where there is room for so many
    /// pictures, by the first of each row. A search keeps its pages together.
    pub fn grid(&self, across: usize) -> Vec<usize> {
        let mut grid: Vec<usize> = (0..self.len()).collect();
        // The row that is being filled, and how much of it is.
        let (mut row, mut used) = (0, 0);
        let mut n = 0;
        while n < grid.len() {
            let from = n;
            n += 1;
            let wide = match self.get(from) {
                Some(Line::Closed(_)) => {
                    while matches!(self.get(n), Some(Line::Closed(_) | Line::MoreClosed(_))) {
                        n += 1;
                    }
                    grid[from..n].fill(from);
                    used = 0;
                    continue;
                }
                Some(Line::Search { .. }) => {
                    let mut pages = 0;
                    while let Some(line) = self.get(n).filter(|line| line.hangs()) {
                        pages += usize::from(!matches!(line, Line::KeptIn { .. } | Line::Again(_)));
                        n += 1;
                    }
                    pages.clamp(1, across)
                }
                Some(Line::Visit { .. } | Line::More { .. }) => {
                    n += usize::from(matches!(self.get(n), Some(Line::Again(_))));
                    1
                }
                _ => {
                    used = 0;
                    continue;
                }
            };
            if used == 0 || used + wide > across {
                (row, used) = (from, 0);
            }
            used += wide;
            grid[from..n].fill(row);
        }
        grid
    }

    /// The same for the keyboard: the lines it goes to, as they stand.
    pub fn across(&self, grid: &[usize], across: usize) -> Vec<Vec<usize>> {
        let mut rows: Vec<Vec<usize>> = Vec::new();
        let mut last = None;
        for n in self.chosen() {
            let first = grid.get(n).copied().unwrap_or(n);
            let line = self.get(n);
            if matches!(line, Some(Line::Search { .. } | Line::KeptIn { .. })) {
                continue;
            }
            let pills = matches!(line, Some(Line::Closed(_) | Line::MoreClosed(_)));
            match rows.last_mut() {
                Some(row) if last == Some(first) && (pills || row.len() < across) => row.push(n),
                _ => rows.push(vec![n]),
            }
            last = Some(first);
        }
        rows
    }

    pub fn len(&self) -> usize {
        self.above.len() + self.lines.len() + usize::from(self.below.is_some())
    }

    pub fn get(&self, row: usize) -> Option<&Line> {
        let above = self.above.len();
        let below = above + self.lines.len();
        match row {
            _ if row < above => self.above.get(row),
            _ if row < below => self.lines.get(row - above),
            _ if row == below => self.below.as_ref(),
            _ => None,
        }
    }

    fn visit_at(&self, (part, at): Which) -> Option<&HistoryVisit> {
        self.visits.parts().get(part as usize)?.get(at as usize)
    }

    pub fn visit(&self, row: usize) -> Option<&HistoryVisit> {
        match self.get(row) {
            Some(Line::Visit { which, .. }) => self.visit_at(*which),
            _ => None,
        }
    }

    /// The first pages of those that are not shown.
    pub fn next(&self, row: usize) -> Vec<String> {
        let Some(Line::More { next, .. }) = self.get(row) else {
            return Vec::new();
        };
        let next = next.iter().filter_map(|which| self.visit_at(*which));
        next.map(|visit| visit.url.clone()).collect()
    }

    /// How often this one was open that day.
    pub fn times(&self, row: usize) -> u32 {
        match self.get(row) {
            Some(Line::Visit { times, .. }) => *times,
            _ => 0,
        }
    }

    pub fn is_bare(&self) -> bool {
        self.above.is_empty() && self.lines.is_empty()
    }

    /// The rows a key goes to.
    pub fn chosen(&self) -> Vec<usize> {
        let chosen = |line: &Line| {
            matches!(
                line,
                Line::Visit { .. }
                    | Line::Closed(_)
                    | Line::MoreClosed(_)
                    | Line::Search { .. }
                    | Line::More { .. }
                    | Line::KeptIn { .. }
            )
        };
        (0..self.len())
            .filter(|row| self.get(*row).is_some_and(chosen))
            .collect()
    }
}

/// Every time but the last one, as a sentence.
fn other_times(times: &[u16]) -> SharedString {
    const SAID: usize = 8;
    let said: Vec<_> = times.iter().take(SAID).map(|m| clock(*m)).collect();
    let mut words = format!("Also at {}", said.join(", "));
    if times.len() > SAID {
        words.push_str(&format!(" and {} times before", times.len() - SAID));
    }
    words.into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn visit(id: i64, url: &str, search: Option<&str>, kept: Option<&str>) -> HistoryVisit {
        HistoryVisit {
            id,
            url: url.into(),
            title: url.into(),
            // Within one hour, the later ones first.
            visited_at: 1_780_000_000 + id,
            search: search.map(Into::into),
            kept: kept.map(Into::into),
            found: None,
        }
    }

    fn told(lines: &Lines) -> Vec<String> {
        (0..lines.len())
            .map(|n| match lines.get(n).unwrap() {
                Line::Day(_) => "day".into(),
                Line::Search { words, .. } => format!("search {words}"),
                Line::Visit { hangs, times, .. } => {
                    let url = &lines.visit(n).unwrap().url;
                    format!("{url} {times} {hangs:?}")
                }
                Line::More { count, last, .. } => format!("{count} more {last}"),
                Line::KeptIn { name, last } => format!("in {name} {last}"),
                Line::Part { said, count } => format!("part {said} {count}"),
                Line::Again(_) => "again".into(),
                other => format!("{other:?}"),
            })
            .collect()
    }

    /// The rows as pictures: a search with its pages is one piece, and what
    /// has no room beside it goes to the next row.
    #[test]
    fn a_search_keeps_its_pages_beside_each_other_among_pictures() {
        let today = Date::new(2026, 12, 30).unwrap();
        let (walks, cake) = (Some("walks"), Some("cake"));
        let all = vec![
            visit(9, "mail", None, None),
            visit(8, "a", walks, Some("Trip")),
            visit(7, "b", walks, None),
            visit(6, "news", None, None),
            visit(5, "c", cake, None),
            visit(4, "d", cake, None),
        ];
        let mut lines = Lines::default();
        lines.take(&Visits::of(all), today, false);
        // day, mail, walks a b (Trip), news, cake c d
        assert_eq!(lines.grid(4), [0, 1, 1, 1, 1, 1, 1, 7, 7, 7]);
        assert_eq!(lines.grid(3), [0, 1, 1, 1, 1, 1, 6, 6, 6, 6]);
        assert_eq!(lines.grid(2), [0, 1, 2, 2, 2, 2, 6, 7, 7, 7]);
        // The keyboard goes from page to page; what they hang on is no stop.
        let across = |n| lines.across(&lines.grid(n), n);
        assert_eq!(across(4), [vec![1, 3, 4, 6], vec![8, 9]]);
        assert_eq!(across(2), [vec![1], vec![3, 4], vec![6], vec![8, 9]]);
    }

    #[test]
    fn pages_found_with_one_search_stand_under_it_also_when_others_came_between() {
        let today = Date::new(2026, 12, 30).unwrap();
        let words = Some("headphones");
        let mut all = vec![
            visit(9, "a", words, None),
            visit(8, "mail", None, None),
            visit(7, "b", words, Some("Trip")),
            visit(6, "a", words, None),
            visit(5, "c", words, Some("")),
        ];
        let mut lines = Lines::default();
        lines.take(&Visits::of(all.clone()), today, false);
        assert_eq!(
            told(&lines),
            [
                "day",
                "search headphones",
                "a 2 Some(false)",
                "b 1 Some(false)",
                "c 1 Some(false)",
                "in Trip true",
                "mail 1 None",
            ]
        );
        // The other times stand under the page they are of.
        lines.unfold(9);
        lines.take(&Visits::of(all.clone()), today, false);
        assert_eq!(told(&lines)[3], "again");
        lines.unfold(9);

        all.push(visit(4, "d", words, None));
        all.push(visit(3, "e", words, None));
        lines.take(&Visits::of(all.clone()), today, false);
        assert_eq!(told(&lines)[5..7], ["2 more false", "in Trip true"]);
        let Some(Line::More { group, .. }) = lines.get(5).cloned() else {
            panic!()
        };
        lines.open_group(group);
        lines.take(&Visits::of(all.clone()), today, false);
        assert_eq!(told(&lines)[5], "d 1 Some(false)");

        // Looked for in words, each page stands once, those that say them
        // after those called so.
        all[1].found = Some("the headphones".into());
        lines.take(&Visits::of(all), today, true);
        assert_eq!(told(&lines)[0], "part false 5");
        assert_eq!(told(&lines)[6..], ["part true 1", "mail 1 None"]);
    }
}
