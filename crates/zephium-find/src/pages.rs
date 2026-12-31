//! What is known of the person's own pages: what is open, their apps, their
//! bookmarks and where they have been, and their workspaces. It is read once
//! and looked through for every letter, so all its words lie in one piece.
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash as _, Hasher as _};
use std::ops::Range;

use crate::fit::{self, Letters, Typed};
use zephium_core::{bookmarks::BookmarkEntry, product::*};

/// Visits to a site before its front page is offered without one of its own.
const KNOWN_SITE: f32 = 2.5;
/// A title longer than this is cut: nobody types so far.
const TITLE: usize = 300;

/// One page of the person, however many ways they know it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Known<'a> {
    pub title: &'a str,
    pub url: &'a str,
    /// The address as it is read: no scheme, no `www.`, no closing slash.
    pub address: &'a str,
    /// Where it is open, the last used first.
    pub open: &'a [(WorkspaceId, CardId)],
    pub app: Option<ResourceId>,
    pub kept: bool,
}

/// A workspace by its name, or by its day.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Room {
    pub id: WorkspaceId,
    pub space: SpaceId,
    pub name: String,
}

#[derive(Clone, Default)]
struct Row {
    at: u32,
    url: u16,
    title: u16,
    plain: u16,
    /// From the row's first byte: the address, and the same in small letters.
    address: (u16, u16),
    low: (u16, u16),
    known: u8,
    /// How often and how lately they were there.
    weight: f32,
    /// Which visit was the last one here, counted from the newest.
    last: Option<std::num::NonZeroU32>,
    letters: Letters,
    first: Letters,
}

const OPEN: u8 = 1;
const APP: u8 = 2;
const KEPT: u8 = 4;

#[derive(Default)]
pub struct Memory {
    text: String,
    rows: Vec<Row>,
    open: HashMap<u32, Vec<(WorkspaceId, CardId)>>,
    apps: HashMap<u32, ResourceId>,
    /// The last used first.
    pub rooms: Vec<Room>,
}

/// A page that fits the words.
pub struct Hit<'a> {
    pub page: Known<'a>,
    pub score: f32,
    /// Its address begins with what was typed, so Return may go there. A
    /// title is the page's own words and never decides that.
    pub goes: bool,
    /// Its title begins with it, and they know the page: it is open or kept, or
    /// they were there more than once or twice.
    pub named: bool,
}

/// The address as it is read, for a page of the web.
pub fn address(url: &str) -> Option<String> {
    let u = url::Url::parse(url).ok()?;
    let host = u.host_str()?;
    let host = host.strip_prefix("www.").unwrap_or(host);
    let port = u.port().map(|p| format!(":{p}")).unwrap_or_default();
    let path = u.path().trim_end_matches('/');
    let query = u.query().map(|q| format!("?{q}")).unwrap_or_default();
    Some(format!("{host}{port}{path}{query}"))
}

fn origin(url: &str) -> Option<String> {
    let origin = url::Url::parse(url).ok()?.origin();
    origin
        .is_tuple()
        .then(|| origin.ascii_serialization() + "/")
}

/// Takes in what the stores hold, a part at a time.
#[derive(Default)]
pub struct Reading {
    memory: Memory,
    at: HashMap<u64, u32>,
    sites: HashMap<String, f32>,
    visits: f32,
}

impl Reading {
    /// Rows as the store gives them: what is open last used first, visits
    /// newest first.
    pub fn take(&mut self, rows: impl IntoIterator<Item = FieldEntry>) {
        for row in rows {
            let weight = match row.target {
                FieldTarget::Workspace(space, id) => {
                    self.memory.rooms.push(Room {
                        id,
                        space,
                        name: row.title,
                    });
                    continue;
                }
                FieldTarget::History => {
                    self.visits += 1.;
                    1. / (1. + self.visits / 400.)
                }
                _ => 0.,
            };
            let Some(i) = self.page(&row.address, &row.title) else {
                continue;
            };
            let page = &mut self.memory.rows[i as usize];
            page.weight += weight;
            if matches!(row.target, FieldTarget::History) && page.last.is_none() {
                page.last = std::num::NonZeroU32::new(self.visits as u32);
            }
            match row.target {
                FieldTarget::App(id) => {
                    page.known |= APP;
                    self.memory.apps.insert(i, id);
                }
                FieldTarget::Card(_, workspace, card) => {
                    page.known |= OPEN;
                    let open = self.memory.open.entry(i).or_default();
                    open.push((workspace, card));
                }
                FieldTarget::History => {
                    if let Some(origin) = origin(&row.address) {
                        *self.sites.entry(origin).or_default() += weight;
                    }
                }
                FieldTarget::Workspace(..) => {}
            }
        }
    }

    pub fn keep(&mut self, kept: impl IntoIterator<Item = BookmarkEntry>) {
        for entry in kept {
            if let Some(url) = &entry.url
                && let Some(i) = self.page(url, &entry.title)
            {
                self.memory.rows[i as usize].known |= KEPT;
            }
        }
    }

    pub fn done(mut self) -> Memory {
        for (origin, weight) in std::mem::take(&mut self.sites) {
            // Someone who is often on a site goes to its front page, even
            // when every visit was somewhere inside it.
            if weight >= KNOWN_SITE
                && let Some(i) = self.page(&origin, "")
            {
                self.memory.rows[i as usize].weight += weight;
            }
        }
        self.memory.text.shrink_to_fit();
        self.memory.rows.shrink_to_fit();
        self.memory
    }

    fn page(&mut self, url: &str, title: &str) -> Option<u32> {
        if !zephium_core::navigation::is_allowed_str(url) {
            return None;
        }
        let address = address(url)?;
        let mut hash = DefaultHasher::new();
        address.hash(&mut hash);
        let hash = hash.finish();
        let title = title.trim();
        if let Some(&i) = self.at.get(&hash) {
            let there = self.memory.known(i);
            // It had no name of its own until now.
            if there.title == there.address && !title.is_empty() && title != address {
                let url = there.url.to_owned();
                let row = self.memory.write(&url, title, &address)?;
                let old = &mut self.memory.rows[i as usize];
                let (known, weight) = (old.known, old.weight);
                *old = Row {
                    known,
                    weight,
                    ..row
                };
            }
            return Some(i);
        }
        let row = self.memory.write(url, title, &address)?;
        let i = u32::try_from(self.memory.rows.len()).ok()?;
        self.memory.rows.push(row);
        self.at.insert(hash, i);
        Some(i)
    }
}

impl Memory {
    pub fn new(
        rows: impl IntoIterator<Item = FieldEntry>,
        kept: impl IntoIterator<Item = BookmarkEntry>,
    ) -> Self {
        let mut reading = Reading::default();
        reading.take(rows);
        reading.keep(kept);
        reading.done()
    }

    fn write(&mut self, url: &str, title: &str, address: &str) -> Option<Row> {
        let title = if title.is_empty() { address } else { title };
        let end = title
            .char_indices()
            .nth(TITLE)
            .map_or(title.len(), |(at, _)| at);
        let title = &title[..end];
        let plain = fit::fold(title);
        let at = u32::try_from(self.text.len()).ok()?;
        let long = |text: &str| u16::try_from(text.len()).ok();
        let mut row = Row {
            at,
            url: long(url)?,
            title: long(title)?,
            plain: long(&plain)?,
            ..Default::default()
        };
        self.text.push_str(url);
        self.text.push_str(title);
        self.text.push_str(&plain);
        let mut lay = |part: &str, within: Range<usize>| -> Option<(u16, u16)> {
            let from = self.text[at as usize..][within.clone()].find(part);
            let from = match from {
                Some(from) => within.start + from,
                None => {
                    let from = self.text.len() - at as usize;
                    self.text.push_str(part);
                    from
                }
            };
            Some((u16::try_from(from).ok()?, long(part)?))
        };
        row.address = lay(address, 0..url.len())?;
        let low = address.to_lowercase();
        row.low = if low == address {
            row.address
        } else {
            lay(&low, 0..0)?
        };
        let host = low.split(['/', '?']).next().unwrap_or_default();
        row.letters = Letters::of(&plain).with(Letters::of(&low));
        row.first = Letters::first(&plain).with(Letters::first(host));
        Some(row)
    }

    fn part(&self, row: &Row, (from, long): (u16, u16)) -> &str {
        &self.text[row.at as usize + from as usize..][..long as usize]
    }

    fn known(&self, i: u32) -> Known<'_> {
        let row = &self.rows[i as usize];
        Known {
            url: self.part(row, (0, row.url)),
            title: self.part(row, (row.url, row.title)),
            address: self.part(row, row.address),
            open: self.open.get(&i).map_or(&[], Vec::as_slice),
            app: self.apps.get(&i).copied(),
            kept: row.known & KEPT != 0,
        }
    }

    pub fn len(&self) -> usize {
        self.rows.len()
    }
    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    /// The pages that fit the words, best first.
    pub fn find(&self, words: &str, many: usize) -> Vec<Hit<'_>> {
        let words = words.trim().to_lowercase();
        let typed = words
            .trim_start_matches("https://")
            .trim_start_matches("http://")
            .trim_start_matches("www.");
        let typed = Typed::new(typed);
        if typed.is_empty() || many == 0 {
            return Vec::new();
        }
        let one = !typed.plain.contains(char::is_whitespace);
        let destination = zephium_search::known_site(&words);
        let mut best: Vec<(f32, u32, [bool; 2])> = Vec::with_capacity(many + 1);
        for (i, row) in self.rows.iter().enumerate() {
            if !typed.may_fit(row.letters, row.first) {
                continue;
            }
            let low = self.part(row, row.low);
            let plain = self.part(row, (row.url + row.title, row.plain));
            let begins = one && low.starts_with(&typed.plain);
            let Some(fit) = fit::page(&typed.plain, plain, low).or_else(|| begins.then_some(90.))
            else {
                continue;
            };
            let front = !low.contains(['/', '?']);
            let used = (1. + row.weight).log2() * 7.;
            let known = if row.known & OPEN != 0 {
                22.
            } else if row.known & APP != 0 {
                20.
            } else if row.known & KEPT != 0 {
                12.
            } else {
                0.
            };
            let goes = match &destination {
                Some((_, home)) => {
                    (front || row.known & APP != 0)
                        && url::Url::parse(self.part(row, (0, row.url)))
                            .is_ok_and(|url| zephium_search::matches_site(&url, home))
                }
                None => begins && (known > 0. || row.weight >= KNOWN_SITE),
            };
            // The front of a site before the pages inside it.
            let front = if begins && front { 25. } else { 0. };
            let score = fit + known + used.min(45.) + front;
            let named =
                plain.starts_with(&typed.plain) && (row.known != 0 || row.weight >= KNOWN_SITE);
            let before = |other: &(f32, u32, [bool; 2])| {
                let address = |i: u32| {
                    let row = &self.rows[i as usize];
                    (row.address.1, self.part(row, row.address))
                };
                let order = other.0.total_cmp(&score).reverse();
                order
                    .then_with(|| address(other.1).cmp(&address(i as u32)))
                    .is_lt()
            };
            let at = best.partition_point(before);
            if at < many {
                best.insert(at, (score, i as u32, [goes, named]));
                best.truncate(many);
            }
        }
        best.into_iter()
            .map(|(score, i, [goes, named])| Hit {
                page: self.known(i),
                score,
                goes,
                named,
            })
            .collect()
    }

    /// The pages of one workspace, as they were read: the last used first.
    pub fn within(&self, room: WorkspaceId) -> impl Iterator<Item = Known<'_>> {
        let rows = 0..self.rows.len() as u32;
        let open = rows.filter(move |i| {
            let open = self.open.get(i);
            open.is_some_and(|open| open.iter().any(|(at, _)| *at == room))
        });
        open.map(|i| self.known(i))
    }

    /// Where one was, the last page first, as far as it has these words.
    pub fn lately(&self, words: &str, many: usize) -> Vec<Known<'_>> {
        let words = fit::fold(words);
        let has = |row: &Row| {
            let title = self.part(row, (row.url + row.title, row.plain));
            let address = self.part(row, row.low);
            let mut words = words.split_whitespace();
            words.all(|word| title.contains(word) || address.contains(word))
        };
        let there = (0..).zip(&self.rows).filter(|(_, row)| has(row));
        let mut there: Vec<_> = there.filter_map(|(i, row)| Some((row.last?, i))).collect();
        there.sort_unstable();
        there.truncate(many);
        there.into_iter().map(|(_, i)| self.known(i)).collect()
    }

    /// The page at this very address.
    pub fn at(&self, url: &str) -> Option<Known<'_>> {
        self.read_as(&address(url)?)
    }

    /// The page whose address is read like this.
    pub fn read_as(&self, address: &str) -> Option<Known<'_>> {
        let same = |row: &Row| self.part(row, row.address) == address;
        let i = self.rows.iter().position(same)?;
        Some(self.known(i as u32))
    }
    pub fn has(&self, address: &str) -> bool {
        self.read_as(address).is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn where_one_was_is_told_from_the_last_page_on() {
        let memory = Memory::new(
            [
                visit("https://b.example/", "Boats"),
                visit("https://a.example/", "Apples"),
                visit("https://b.example/", "Boats"),
                visit("https://c.example/", "Boat covers"),
            ],
            [],
        );
        let names = |words| {
            let pages = memory.lately(words, 9);
            pages.iter().map(|page| page.title).collect::<Vec<_>>()
        };
        assert_eq!(names(""), ["Boats", "Apples", "Boat covers"]);
        assert_eq!(names("Boat"), ["Boats", "Boat covers"]);
        assert_eq!(names("boat c.exa"), ["Boat covers"]);
        assert_eq!(memory.lately("", 1).len(), 1);
    }

    fn visit(url: &str, title: &str) -> FieldEntry {
        FieldEntry {
            title: title.into(),
            address: url.into(),
            target: FieldTarget::History,
        }
    }

    fn first<'a>(memory: &'a Memory, words: &str) -> Hit<'a> {
        memory.find(words, 5).into_iter().next().expect(words)
    }

    #[test]
    fn a_site_is_found_by_its_beginning_and_a_title_never_takes_its_place() {
        let mut rows: Vec<_> = (0..6)
            .map(|n| visit(&format!("https://www.video.example/watch?v={n}"), "A film"))
            .collect();
        rows.push(visit("https://bad.example/", "video.example sign in"));
        let memory = Memory::new(rows, Vec::new());
        let hit = first(&memory, "vid");
        assert_eq!(hit.page.url, "https://www.video.example/");
        assert!(hit.goes);
        let named = memory.find("video", 9);
        let bad = named.iter().find(|h| h.page.url.contains("bad.example"));
        assert!(!bad.expect("found by its title").goes);
        // Once is not a habit.
        assert!(!first(&memory, "bad").goes);
    }

    #[test]
    fn one_page_is_one_row_however_it_is_known() {
        let (workspace, card) = (WorkspaceId::generate(), CardId::generate());
        let space = SpaceId::generate();
        let rows = vec![
            FieldEntry {
                title: "".into(),
                address: "https://docs.example/Plans/".into(),
                target: FieldTarget::Card(space, workspace, card),
            },
            visit("http://www.docs.example/Plans", "Plans for Łódź"),
            visit("javascript:alert(1)", "Plans"),
        ];
        let kept = BookmarkEntry {
            id: 1,
            parent: None,
            index: 0,
            url: Some("https://docs.example/Plans".into()),
            title: "The plans".into(),
            added_at: 0,
        };
        let memory = Memory::new(rows, vec![kept]);
        let hits = memory.find("plans lodz", 9);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].page.title, "Plans for Łódź");
        assert_eq!(hits[0].page.address, "docs.example/Plans");
        assert_eq!(hits[0].page.open, [(workspace, card)]);
        assert!(hits[0].page.kept);
        assert!(memory.at("https://docs.example/Plans#two").is_some());
        assert!(memory.find("plans lisbon", 9).is_empty());
    }
}
