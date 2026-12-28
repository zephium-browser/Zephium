//! One search in the column: what was asked and found, when, and what came
//! of it.

use super::*;
use gpui::IntoElement as _;
use url::Url;
use zephium_ui::parts::found::{Scale, Shelf, Strip};

/// A page opened from a search, as its line tells of it.
#[derive(Clone)]
pub(in crate::shell) struct Opened {
    pub card: CardId,
    pub key: u64,
    pub title: SharedString,
    /// Where it is now.
    pub url: Option<SharedString>,
    pub mark: Option<Arc<RenderImage>>,
    /// The person put it somewhere, so it stays there.
    pub placed: bool,
}

impl PartialEq for Opened {
    fn eq(&self, other: &Self) -> bool {
        let mark = |o: &Self| o.mark.as_ref().map(|m| m.id);
        let told = |o: &Self| (o.card, o.key, o.placed, mark(o));
        told(self) == told(other) && (&self.title, &self.url) == (&other.title, &other.url)
    }
}

pub(in crate::shell) struct Row {
    pub search: Search,
    /// Its card, and those of the same search before it.
    pub cards: Vec<CardId>,
    pub subject: Option<Arc<Subject>>,
    pub sheet: Arc<Sheet>,
    /// What the app worked out by itself.
    pub said: Option<Said>,
    /// When it was, in milliseconds.
    pub time: i64,
    /// The marks of the first sites it found.
    pub marks: Vec<Arc<RenderImage>>,
    /// The way to do it, where that was asked for.
    pub(super) how: super::steps::How,
}

fn now() -> i64 {
    jiff::Timestamp::now().as_millisecond()
}

/// When a card was made is part of what it is called.
fn made(card: CardId) -> i64 {
    let bytes = card.bytes();
    bytes[..6]
        .iter()
        .fold(0, |time, b| time << 8 | i64::from(*b))
}

/// The time of day today, and the day before that.
fn when(ms: i64, today: jiff::civil::Date) -> SharedString {
    let Ok(at) = jiff::Timestamp::from_millisecond(ms) else {
        return SharedString::default();
    };
    let at = at.to_zoned(jiff::tz::TimeZone::system());
    let format = if at.date() == today {
        "%-H:%M"
    } else {
        "%-d %b"
    };
    at.strftime(format).to_string().into()
}

pub(super) fn today() -> jiff::civil::Date {
    jiff::Zoned::now().date()
}

impl Row {
    pub fn new(search: Search, card: Option<CardId>, sheet: Sheet) -> Self {
        let time = card.map_or_else(now, made);
        let said = jiff::Timestamp::from_millisecond(time)
            .ok()
            .filter(|_| search.mode == Mode::Everything)
            .and_then(|at| {
                let at = at.to_zoned(jiff::tz::TimeZone::system());
                Said::at_once(&search.query, &at)
            });
        Self {
            sheet: Arc::new(sheet.answered(said.clone())),
            said,
            time,
            cards: card.into_iter().collect(),
            search,
            subject: None,
            marks: Vec::new(),
            how: Default::default(),
        }
    }

    /// A search from before this window was opened.
    pub fn stored(card: CardId, search: Search, subject: Arc<Subject>) -> Self {
        Self {
            subject: Some(subject.clone()),
            ..Self::new(search, Some(card), Sheet::new(&subject))
        }
    }

    pub fn card(&self) -> Option<CardId> {
        self.cards.first().copied()
    }

    pub fn is_before(&self, today: jiff::civil::Date) -> bool {
        jiff::Timestamp::from_millisecond(self.time)
            .is_ok_and(|t| t.to_zoned(jiff::tz::TimeZone::system()).date() < today)
    }

    pub fn time(&self) -> SharedString {
        when(self.time, today())
    }

    /// What it is called: the words, or the thing they name.
    pub fn name(&self) -> SharedString {
        let name = if self.sheet.name.is_empty() {
            zephium_search::search_name(&self.search.query, "")
        } else {
            self.sheet.name.clone()
        };
        self.search.label(name).into()
    }

    /// The thing itself, where it is held against another: not what it costs.
    pub fn thing(&self) -> SharedString {
        zephium_search::thing_name(&self.name()).into()
    }

    /// The sites it found, the first of them by name.
    fn found(&self) -> String {
        let mut sites: Vec<&str> = Vec::new();
        for page in &self.sheet.pages {
            // "The Tide and 4 more" is one that others say again.
            let site = page.site.strip_suffix(" more").and_then(|site| {
                let (site, count) = site.rsplit_once(" and ")?;
                count.parse::<usize>().is_ok().then_some(site)
            });
            let site = site.unwrap_or(&page.site);
            if !site.is_empty() && !sites.contains(&site) {
                sites.push(site);
            }
        }
        let named = sites.len().min(3);
        let mut said = sites[..named].join(", ");
        if sites.len() > named {
            said.push_str(&format!(" and {} more", sites.len() - named));
        }
        if said.is_empty() && !self.sheet.pages.is_empty() {
            said = format!("{} posts", self.sheet.pages.len());
        }
        said
    }
}

/// A note about a search.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Note {
    pub card: CardId,
    /// The person laid it somewhere, so it is not laid with its search.
    pub placed: bool,
}

impl SearchLayer {
    /// The note about a search, where it lies with it.
    pub(super) fn note_of(&self, row: &Row) -> Option<CardId> {
        let mut notes = row.cards.iter().filter_map(|c| self.notes.get(c));
        notes.find(|note| !note.placed).map(|note| note.card)
    }

    /// The pages opened from a search, the last one first.
    pub(super) fn opened_from<'a>(&'a self, row: &'a Row) -> impl Iterator<Item = &'a Opened> {
        row.cards
            .iter()
            .filter_map(|c| self.opened.get(c))
            .flatten()
    }

    /// Something came of it, so it was not only looked at.
    pub(super) fn has_opened(&self, row: &Row) -> bool {
        let is_noted = row.cards.iter().any(|c| self.notes.contains_key(c));
        is_noted || self.opened_from(row).next().is_some()
    }

    /// A folded search as it is drawn.
    pub(super) fn strip(&self, i: usize, follows: Option<usize>, scale: Scale) -> Option<Strip> {
        let row = self.trail.get(i)?;
        let twin = self.twin(i);
        let name = match follows.and_then(|first| self.query_of(first)) {
            // Under the first of its kind only what is new about it is said.
            Some(first) if row.search.mode == Mode::Everything => {
                zephium_search::beyond(&row.search.query, first).into()
            }
            _ => row.name(),
        };
        let mut opened: Vec<(SharedString, Option<Arc<RenderImage>>)> = Vec::new();
        let both = || std::iter::once(row).chain(twin.and_then(|i| self.trail.get(i)));
        for page in both().flat_map(|row| self.opened_from(row)) {
            let mut title = page.title.clone();
            let url = page.url.as_ref().and_then(|url| Url::parse(url).ok());
            if let Some(host) = url.as_ref().and_then(Url::host_str) {
                let own = zephium_core::item::title_without_site(&title, host);
                if own.len() < title.len() {
                    title = own.to_owned().into();
                }
            }
            if zephium_search::same(&title, &name)
                && let Some(found) = row.sheet.pages.iter().find(|p| key(&p.id) == page.key)
                && !found.site.is_empty()
            {
                title = found.site.clone().into();
            }
            if !opened.iter().any(|(there, _)| *there == title) {
                opened.push((title, page.mark.clone()));
            }
        }
        let seated = both()
            .any(|row| self.note_of(row).is_some() || self.opened_from(row).any(|p| !p.placed));
        let noted = both().any(|row| row.cards.iter().any(|c| self.notes.contains_key(c)));
        let said = row.sheet.in_short().unwrap_or_default();
        let (name, said) = match twin.and_then(|twin| self.names_of(i, twin)) {
            Some(names) => (names.into(), "Compared".to_owned()),
            None => (name, said),
        };
        Some(Strip {
            name,
            found: if said.is_empty() {
                row.found().into()
            } else {
                SharedString::default()
            },
            said: said.into(),
            marks: row.marks.clone(),
            opened,
            noted: if noted {
                "In a note".into()
            } else {
                SharedString::default()
            },
            time: row.time(),
            follows: follows.is_some(),
            taken: if seated { self.seats_width() } else { 0. },
            shelf: Shelf {
                open: false,
                over: self.over == Some(Spot::Past(i)),
                focused: self.cursor == Some(Spot::Past(i)),
            },
            scale,
        })
    }

    /// The marks of the first sites of the open search, which stay with it
    /// when it folds.
    pub(super) fn marks_of_now(&self) -> Vec<Arc<RenderImage>> {
        let Some(now) = &self.now else {
            return Vec::new();
        };
        let mut marks: Vec<Arc<RenderImage>> = Vec::new();
        let mut sites = HashSet::new();
        for page in &now.row.sheet.pages {
            if marks.len() == 4 {
                break;
            }
            // Two names of one house have one mark.
            if sites.insert(&page.site)
                && let Some(mark) = self.site_icon(&page.url, page.icon.as_ref())
                && !marks.iter().any(|m| m.as_bytes(0) == mark.as_bytes(0))
            {
                marks.push(mark);
            }
        }
        marks
    }

    /// A search in a few words and one picture, wherever it is spoken of.
    pub(in crate::shell) fn at_a_glance(
        &self,
        card: CardId,
    ) -> Option<(SharedString, Option<Arc<RenderImage>>)> {
        let open = self.now.iter().map(|now| &now.row);
        let row = open
            .chain(&self.trail)
            .find(|row| row.cards.contains(&card))?;
        let shots = row.sheet.shots.iter().map(|shot| &shot.picture);
        let pages = row.sheet.pages.iter().filter_map(|p| p.picture.as_ref());
        let mut pictures = shots.chain(pages);
        let picture = pictures.find_map(|picture| self.reads.still(&picture.url));
        Some((row.name(), picture))
    }

    /// Those from before today, as the one line they share.
    pub(super) fn earlier_line(&self, count: usize, scale: Scale) -> gpui::AnyElement {
        let spot = Spot::Past(self.trail.len());
        let words = match (self.earlier, count) {
            (true, _) => "Fold the days before".to_owned(),
            (_, 1) => "1 search before today".to_owned(),
            (_, n) => format!("{n} searches before today"),
        };
        zephium_ui::parts::found::Foot {
            words: words.into(),
            sign: Some(if self.earlier {
                zephium_ui::sign::Sign::Up
            } else {
                zephium_ui::sign::Sign::Clock
            }),
            mark: None,
            shelf: Shelf {
                open: false,
                over: self.over == Some(spot),
                focused: self.cursor == Some(spot),
            },
            scale,
        }
        .into_any_element()
    }
}

#[test]
fn a_card_says_when_it_was_made() {
    let before = now();
    let made = made(CardId::generate());
    assert!((before..=now()).contains(&made));
}
