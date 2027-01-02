//! One search in the column: what was asked and found, when, and what came
//! of it.

use super::*;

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
    /// It is from before, and only what was kept of it is there.
    pub(super) is_kept: bool,
    /// The way to do it, where that was asked for.
    pub(super) how: super::steps::How,
}

fn now() -> i64 {
    jiff::Timestamp::now().as_millisecond()
}

/// When a card was made is part of what it is called.
/// When this card came, in milliseconds.
pub(in crate::shell) fn made(card: CardId) -> i64 {
    let bytes = card.bytes();
    bytes[..6]
        .iter()
        .fold(0, |time, b| time << 8 | i64::from(*b))
}

/// When this card came, as it stands beside a name.
pub(in crate::shell) fn made_when(card: CardId) -> SharedString {
    when(made(card), jiff::Zoned::now().date())
}

/// The time of day today, and the day before that, by its name as long as
/// everybody knows which one is meant.
fn when(ms: i64, today: jiff::civil::Date) -> SharedString {
    let Ok(at) = jiff::Timestamp::from_millisecond(ms) else {
        return SharedString::default();
    };
    let at = at.to_zoned(jiff::tz::TimeZone::system());
    let ago = today
        .since(at.date())
        .map_or(i32::MAX, |ago| ago.get_days());
    let format = match ago {
        0 => "%-H:%M",
        1 => "Yesterday",
        2..=6 => "%A",
        _ => "%-d %b",
    };
    at.strftime(format).to_string().into()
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
            is_kept: false,
            how: Default::default(),
        }
    }

    /// A search from before this window was opened.
    pub fn stored(card: CardId, search: Search, subject: Arc<Subject>) -> Self {
        Self {
            subject: Some(subject.clone()),
            is_kept: true,
            ..Self::new(search, Some(card), Sheet::new(&subject))
        }
    }

    /// The same, for another one to stand beside it.
    pub(super) fn lent(&self) -> Self {
        Self {
            search: self.search.clone(),
            cards: self.cards.clone(),
            subject: self.subject.clone(),
            sheet: self.sheet.clone(),
            said: self.said.clone(),
            time: self.time,
            is_kept: self.is_kept,
            how: Default::default(),
        }
    }

    pub fn card(&self) -> Option<CardId> {
        self.cards.first().copied()
    }

    /// When it was, as it stands before its name.
    pub fn time(&self) -> SharedString {
        when(self.time, jiff::Zoned::now().date())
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
}

impl SearchLayer {
    /// A search in a few words and one picture, wherever it is spoken of.
    pub(in crate::shell) fn at_a_glance(&self) -> Option<(SharedString, Option<Arc<RenderImage>>)> {
        let row = &self.now.as_ref()?.row;
        let shots = row.sheet.shots.iter().map(|shot| &shot.picture);
        let pages = row.sheet.pages.iter().filter_map(|p| p.picture.as_ref());
        let mut pictures = shots.chain(pages);
        let picture = pictures.find_map(|picture| self.reads.still(&picture.url));
        Some((row.name(), picture))
    }
}

#[test]
fn a_card_says_when_it_was_made() {
    let before = now();
    let made = made(CardId::generate());
    assert!((before..=now()).contains(&made));
}
