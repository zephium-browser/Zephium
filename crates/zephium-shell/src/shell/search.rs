//! One search as it stands on the canvas, in the row of what it is about:
//! what was found, in the form that fits it, and what the person does with it.
//! It is there only while its part of the canvas is near.
//!
//! [`SearchLayer`] holds what is known and what the person does with it.
//! Where things stand comes from `zephium_canvas_model::search`, what is said
//! from `zephium_search::Sheet`, and how it looks from
//! `zephium_ui::parts::found`.

mod draw;
mod form;
mod gallery;
mod hand;
mod ink;
mod kept;
mod keys;
pub(super) mod ours;
mod pair;
mod parts;
mod place;
pub(super) mod reads;
mod rows;
mod several;
mod steps;
mod told;
mod weather;
mod wonder;

pub(super) use gallery::Spread;
pub use ink::Picture;
pub(super) use ink::{picture, spark, Ink, Z};
#[cfg(all(debug_assertions, feature = "check-app"))]
pub(super) use kept::how_many_show;
pub(super) use kept::{pack, seen, to_keep, unpacked, Back, First, Found, Seen};
pub(super) use ours::Brief;
pub(super) use pair::{Compare, Lent, Paired, Toward, Unlike};
pub(super) use rows::{made, made_when, Row};
pub(super) use several::{Marked, Noted, Together, TooMany};
pub(super) use steps::{Alone, Learn};
pub(super) use wonder::{Told, Wonder};

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{Context, Entity, EventEmitter, RenderImage, SharedString, Subscription, Task};
use zephium_canvas::model::search::{Breadth, Spot};
use zephium_canvas::model::{Camera, Point, Rect};
use zephium_canvas::Canvas;
use zephium_host::product::CardId;
use zephium_search::{Error, Said, Sheet, Subject};
use zephium_ui::movement::Opening;
use zephium_ui::tokens::motion;

/// How the results are chosen and drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Mode {
    #[default]
    Everything,
    Shopping,
    Companies,
    People,
    Finance,
    Research,
    Pictures,
}

impl Mode {
    pub const ALL: [Mode; 7] = [
        Mode::Everything,
        Mode::Shopping,
        Mode::Companies,
        Mode::People,
        Mode::Finance,
        Mode::Research,
        Mode::Pictures,
    ];

    /// Those the field offers beside everything. Figures over time and papers
    /// are not among what a search gives yet, and without them these would
    /// only be the same pages again.
    pub const OFFERED: [Mode; 4] = [
        Mode::Shopping,
        Mode::Companies,
        Mode::People,
        Mode::Pictures,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Mode::Everything => "Everything",
            Mode::Shopping => "Shopping",
            Mode::Companies => "Companies",
            Mode::People => "People",
            Mode::Finance => "Finance",
            Mode::Research => "Research",
            Mode::Pictures => "Pictures",
        }
    }

    /// The mode the words lean toward, when they clearly lean.
    pub fn guess(words: &str) -> Option<Mode> {
        let w = words.to_lowercase();
        let has = |list: &[&str]| list.iter().any(|k| w.split_whitespace().any(|t| t == *k));
        let guess = if has(&[
            "stock", "shares", "ticker", "earnings", "nasdaq", "nyse", "filings",
        ]) {
            Some(Mode::Finance)
        } else if has(&["paper", "papers", "study", "studies", "survey", "arxiv"]) {
            Some(Mode::Research)
        } else if has(&["photos", "pictures", "images", "wallpaper", "inspiration"]) {
            Some(Mode::Pictures)
        } else if has(&[
            "buy", "price", "prices", "cheap", "cheapest", "deal", "deals", "sale",
        ]) || zephium_search::asked(&w, zephium_search::Mode::Shopping)
            .1
            .is_some()
        {
            Some(Mode::Shopping)
        } else if has(&["company", "companies", "funding", "headcount", "hiring"]) {
            Some(Mode::Companies)
        } else if has(&["ceo", "founder"]) || w.starts_with("who is ") {
            Some(Mode::People)
        } else {
            None
        };
        guess.filter(|m| Self::OFFERED.contains(m))
    }
}

/// What was asked, and how.
#[derive(Clone, Debug, PartialEq)]
pub struct Search {
    pub query: SharedString,
    pub mode: Mode,
}

impl Search {
    /// What it goes by in a list: two searches for the same words are told
    /// apart by what they looked for, where the words do not say so.
    pub fn name(&self) -> SharedString {
        self.label(zephium_search::search_name(&self.query, ""))
            .into()
    }

    pub(super) fn label(&self, title: String) -> String {
        match self.mode {
            Mode::Everything => title,
            // The words say it themselves.
            mode if Mode::guess(&self.query) == Some(mode) => title,
            mode => format!("{title} · {}", mode.name().to_lowercase()),
        }
    }
}

/// What the person wants of something a search found.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Wish {
    /// Beside the search, to read it there.
    Open,
    /// In the whole window.
    Whole,
    /// Beside others that were chosen with it.
    Beside,
    /// With the search, for later.
    Keep,
    /// Where it was let go.
    Lay(Point),
}

/// Something a search found was opened or kept.
#[derive(Clone)]
pub struct Chosen {
    /// Stands for the thing while the search is open.
    pub key: u64,
    pub url: String,
    pub title: SharedString,
    /// The result it is, when what is kept is its picture.
    pub picture: Option<String>,
    pub wish: Wish,
    /// The search it is from, where that is not this one.
    pub of: Option<CardId>,
}

/// The person went to something that may be out of view: a part of the search,
/// or all of it.
pub struct Reveal(pub Option<Rect>);

/// The person did something with this search: what they ask or say next is
/// about it.
pub struct Used;

/// Where things stand has changed.
pub(super) struct LaidOut;
impl EventEmitter<LaidOut> for SearchLayer {}

/// Start another search from this one.
pub struct Again(pub Search, pub zephium_search::Depth);

/// These words need one more, which only the person can write.
pub struct Complete(pub SharedString);
impl EventEmitter<Complete> for SearchLayer {}

/// What a search found is to be asked about, and what was searched for.
pub struct Handed(pub CardId, pub SharedString);
impl EventEmitter<Handed> for SearchLayer {}

impl EventEmitter<Chosen> for SearchLayer {}
impl EventEmitter<Reveal> for SearchLayer {}
impl EventEmitter<Used> for SearchLayer {}
impl EventEmitter<Again> for SearchLayer {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    Queued,
    Looking,
    /// It takes longer than usual.
    Slow,
    Done,
    Failed(Error),
}

/// What it shows.
struct Now {
    row: Row,
    state: State,
    /// It belongs to a run.
    run: bool,
    /// Everything it shows is there. Until then only its name is.
    shown: Option<Instant>,
    /// All the pages, not only the first few.
    more: bool,
    /// All the ways into it, not only those in one line.
    ways: bool,
    /// All that tells two apart stands there, and not only what decides.
    all: bool,
    /// Which of the days is looked at, where there are some.
    day: usize,
    /// It was drawn where the person could see it.
    presented: bool,
    /// The person has begun to use it. From then on nothing moves by itself.
    touched: bool,
    /// How the canvas lay when it was shown.
    sight: Option<Camera>,
    /// All of a kind was asked for, and goes out of its branch by itself.
    wants: Option<zephium_search::form::Grow>,
}

impl Now {
    fn of(row: Row) -> Self {
        Self {
            row,
            state: State::Done,
            run: false,
            shown: None,
            more: false,
            ways: false,
            all: false,
            day: 0,
            presented: false,
            touched: false,
            sight: None,
            wants: None,
        }
    }
    fn looking(&self) -> bool {
        matches!(self.state, State::Queued | State::Looking | State::Slow)
    }
    fn found(&self) -> bool {
        !self.row.sheet.is_empty()
    }
}

/// After this a search says that it takes longer than usual.
const SLOW: Duration = Duration::from_secs(4);

/// A search and its cover take each other's place where they lie on each
/// other, so this close to where it lies.
pub(super) const UNSEEN: f32 = 0.08;

pub struct SearchLayer {
    #[cfg(feature = "check-app")]
    pub(super) first_results: Option<Instant>,
    #[cfg(feature = "check-app")]
    pub(super) finished_map: Option<Instant>,
    pub(super) offers_deeper: bool,
    /// Somebody here can read on from what was found.
    pub(super) offers_agent: bool,
    frame: Entity<(Camera, Rect)>,
    canvas: Entity<Canvas>,
    _keys: Subscription,
    focus: gpui::FocusHandle,
    /// Its top left corner on the canvas.
    corner: Point,
    now: Option<Now>,
    /// The search it is held against, as that was when they were put beside
    /// each other.
    other: Option<pair::Other>,
    /// The one in somebody's hand would come to stand beside it.
    takes: bool,
    /// How far its cover stands for it, while it is carried. Both go the same
    /// way at the same pace.
    away: Opening,
    reads: reads::Reads,
    leads: told::Leads,
    wonders: wonder::Wonders,
    ours: ours::Ours,
    /// Runs while the time of a town is shown.
    ticks: Option<Task<()>>,
    laid: place::Laid,
    /// The canvas it stands on, clear of everything over it.
    pub(super) room: Point,
    breadth: Breadth,
    over: Option<Spot>,
    cursor: Option<Spot>,
    slow: Option<Task<()>>,
    icons: super::icons::Icons,
    /// The pages that were opened from it, and where each really is.
    opened: HashMap<u64, Option<String>>,
    /// What was chosen of the open one, in this order.
    picked: Vec<several::Picked>,
    /// What was chosen here lies in a note.
    noted: bool,
    walls: gallery::Walls,
    /// Its pictures come back from where they were kept.
    unpacks: Option<Task<()>>,
}

/// What stands for a result here, and for its card on the canvas.
pub(super) fn key(id: &str) -> u64 {
    // FNV-1a: the same in every run, unlike the standard hasher.
    id.bytes().fold(0xcbf29ce484222325, |hash, b| {
        (hash ^ u64::from(b)).wrapping_mul(0x100000001b3)
    })
}

impl SearchLayer {
    pub fn new(canvas: Entity<Canvas>, cx: &mut Context<Self>) -> Self {
        let keys = Self::listen(cx);
        Self {
            frame: canvas.read(cx).projection.frame.clone(),
            canvas,
            #[cfg(feature = "check-app")]
            first_results: None,
            #[cfg(feature = "check-app")]
            finished_map: None,
            offers_deeper: false,
            offers_agent: true,
            _keys: keys,
            focus: cx.focus_handle().tab_stop(true),
            corner: Point::default(),
            now: None,
            other: None,
            takes: false,
            away: Opening::new(motion::fold(), motion::open()),
            reads: Default::default(),
            leads: Default::default(),
            wonders: Default::default(),
            ours: Default::default(),
            ticks: None,
            laid: Default::default(),
            room: Point::default(),
            breadth: Breadth::default(),
            over: None,
            cursor: None,
            slow: None,
            icons: Default::default(),
            opened: HashMap::new(),
            picked: Vec::new(),
            noted: false,
            walls: Default::default(),
            unpacks: None,
        }
    }

    /// Where its corner is on the canvas.
    pub fn stand_at(&mut self, corner: Point, cx: &mut Context<Self>) {
        if self.corner != corner {
            self.corner = corner;
            cx.notify();
        }
    }

    /// Looks for something, as wide as `room` lets it be. What it stood for
    /// before stays its own.
    pub(super) fn begin(
        &mut self,
        search: Search,
        said: Option<Said>,
        card: Option<CardId>,
        room: Point,
        cx: &mut Context<Self>,
    ) {
        #[cfg(feature = "check-app")]
        {
            self.first_results = None;
            self.finished_map = None;
        }
        #[cfg(not(windows))]
        crate::person::read();
        let before = self.here();
        let was = self.let_go(cx);
        self.room_is(room);
        let wants = (search.mode == Mode::Everything).then_some(&*search.query);
        let wants = wants.and_then(zephium_search::wants);
        let mut row = Row::new(search, card, Sheet::default());
        if said.is_some() {
            row.sheet = Arc::new(Sheet::default().answered(said.clone()));
            row.said = said;
        }
        if let Some(old) = was.filter(|old| old.search == row.search) {
            row.time = old.time;
            row.cards.extend(old.cards);
        }
        self.now = Some(Now {
            // What the app knows by itself waits for nothing.
            shown: row.said.as_ref().map(|_| Instant::now()),
            state: State::Looking,
            wants,
            ..Now::of(row)
        });
        self.slow = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SLOW).await;
            let _ = this.update(cx, |this, cx| {
                if let Some(now) = &mut this.now
                    && now.state == State::Looking
                {
                    now.state = State::Slow;
                    if now.found() {
                        this.arrive(cx);
                    }
                    this.lay(cx);
                }
            });
        }));
        self.lay_from(before, cx);
    }

    /// Nothing of what was shown is held any more.
    fn let_go(&mut self, cx: &mut Context<Self>) -> Option<Row> {
        self.over = None;
        self.cursor = None;
        self.picked.clear();
        self.slow = None;
        self.drop_walls(cx);
        self.leads.stop();
        self.wonders.stop();
        self.ours = Default::default();
        self.ticks = None;
        self.unpacks = None;
        self.reads.clear(cx);
        Some(self.now.take()?.row)
    }

    /// Shows what was found before.
    pub(super) fn show(&mut self, row: Row, run: bool, room: Point, cx: &mut Context<Self>) {
        self.let_go(cx);
        self.room_is(room);
        if let Some(subject) = &row.subject {
            self.reads.only_captured(subject);
        }
        let row = Row {
            how: Default::default(),
            ..row
        };
        self.now = Some(Now {
            run,
            ..Now::of(row)
        });
        self.arrive(cx);
        self.lay(cx);
    }

    /// Whether pictures are still on their way.
    pub fn reading(&self) -> bool {
        self.reads.reading()
            || self.leads.is_coming()
            || self.wonders_still()
            || self.laid.moving()
            || self
                .now
                .as_ref()
                .is_some_and(|n| n.found() && n.shown.is_none())
    }

    /// The keyboard's place here.
    pub fn focus(&self) -> gpui::FocusHandle {
        self.focus.clone()
    }

    /// What reads the pictures.
    pub fn set_reader(&mut self, reader: Option<zephium_search::Pictures>) {
        self.reads.reader = reader.map(Arc::new);
    }

    /// Takes what has been found so far. An engine's page has all of it, and
    /// that is shown at once. Other searches are shown at their end.
    pub fn fill(&mut self, card: Option<CardId>, subject: Arc<Subject>, cx: &mut Context<Self>) {
        let Some(now) = &mut self.now else { return };
        if now
            .row
            .subject
            .as_ref()
            .is_some_and(|old| Arc::ptr_eq(old, &subject))
        {
            return;
        }
        if let Some(card) = card.filter(|c| !now.row.cards.contains(c)) {
            now.row.cards.insert(0, card);
        }
        now.row.sheet = Arc::new(Sheet::new(&subject).answered(now.row.said.clone()));
        self.reads.only_captured(&subject);
        self.reads.wait_for_page(subject.awaits());
        let whole = subject.engine().is_some() && now.found();
        now.row.subject = Some(subject);
        self.meet(whole, cx);
        if whole {
            self.arrive(cx);
        }
        // Late results of a slow search come under what is there already.
        if self.now.as_ref().is_some_and(|now| now.shown.is_some()) {
            self.lay(cx);
        }
        cx.notify();
    }

    pub(super) fn queued(&mut self, waiting: bool, cx: &mut Context<Self>) {
        if let Some(now) = &mut self.now
            && waiting != (now.state == State::Queued)
        {
            now.state = if waiting {
                State::Queued
            } else {
                State::Looking
            };
            self.lay(cx);
        }
    }

    pub fn finish(&mut self, problem: Option<Error>, cx: &mut Context<Self>) {
        self.slow = None;
        self.reads.wait_for_page(&[]);
        let Some(now) = &mut self.now else { return };
        now.state = problem.map_or(State::Done, State::Failed);
        self.meet(true, cx);
        self.arrive(cx);
        self.lay(cx);
        self.show_what_was_asked(cx);
    }

    /// "obsidian images": all of them go out of their branch, once what was
    /// found stands there and nobody went on to something else.
    fn show_what_was_asked(&mut self, cx: &mut Context<Self>) {
        let is_done = |now: &&mut Now| now.state == State::Done && now.shown.is_some();
        let now = self.now.as_mut().filter(is_done);
        let Some(of) = now.and_then(|now| now.wants.take()) else {
            return;
        };
        let has_some = self.sheet().is_some_and(|sheet| match of {
            zephium_search::form::Grow::Videos => !sheet.clips.is_empty(),
            _ => !sheet.shots.is_empty(),
        });
        if !has_some {
            return;
        }
        let row = self.now.as_ref().map(|now| now.row.search.clone());
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(zephium_ui::motion::FOUND_STANDS)
                .await;
            let _ = this.update(cx, |this, cx| {
                let is_there = this
                    .now
                    .as_ref()
                    .is_some_and(|now| !now.touched && Some(&now.row.search) == row.as_ref());
                if is_there && this.other.is_none() && !this.has_wall() {
                    this.grow(of, cx);
                }
            });
        })
        .detach();
    }

    /// Shows what was found and asks for its pictures. The words wait for
    /// nothing, and each picture comes into the place that is kept for it.
    fn arrive(&mut self, cx: &mut Context<Self>) {
        self.ask_for_pictures(cx);
        if let Some(now) = &mut self.now
            && now.shown.is_none()
            && now.found()
        {
            now.shown = Some(Instant::now());
            self.lay(cx);
        }
        self.wait_for_shapes(cx);
    }

    /// The place of pictures that say too late how they are shaped closes.
    fn wait_for_shapes(&mut self, cx: &mut Context<Self>) {
        if self.laid.awaited {
            cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(zephium_ui::motion::SHAPES)
                    .await;
                let _ = this.update(cx, |this, cx| {
                    if this.laid.awaited {
                        this.lay(cx);
                    }
                });
            })
            .detach();
        }
    }

    pub(super) fn receive_tiles(
        &mut self,
        prepared: reads::Prepared,
        cx: &mut Context<Self>,
    ) -> Arc<Subject> {
        self.reads.receive(prepared, cx)
    }

    /// Everything it holds goes with it.
    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.let_go(cx);
        self.other = None;
        self.laid = Default::default();
        self.opened.clear();
        cx.notify();
    }

    pub fn is_shown(&self) -> bool {
        self.now.is_some()
    }

    /// It has nothing to show: it found nothing, or it never got that far.
    pub(super) fn is_empty(&self) -> bool {
        self.now
            .as_ref()
            .is_none_or(|now| !now.looking() && !now.found() && self.opened.is_empty())
    }

    pub(super) fn engine_page(&self) -> Option<url::Url> {
        let subject = self.subject()?;
        subject.request().engine_page(subject.engine()?)
    }

    fn can_deepen(&self) -> bool {
        self.offers_deeper
            && self.now.as_ref().is_some_and(|n| n.state == State::Done)
            && self
                .subject()
                .is_some_and(|s| s.engine().is_some() && !s.hits().is_empty())
    }

    /// The current search could not reach anything.
    pub fn offline(&self) -> bool {
        self.now
            .as_ref()
            .is_some_and(|n| n.state == State::Failed(Error::Offline))
    }

    /// The card of the current search.
    pub fn card(&self) -> Option<CardId> {
        self.now.as_ref()?.row.card()
    }

    pub(super) fn subject(&self) -> Option<&Arc<Subject>> {
        self.now.as_ref()?.row.subject.as_ref()
    }

    /// What was found by the open search, or by the one beside it.
    pub(super) fn subject_of(&self, card: CardId) -> Option<&Arc<Subject>> {
        let other = self.other.as_ref().map(|other| &other.row);
        let mut rows = self.now.iter().map(|now| &now.row).chain(other);
        let row = rows.find(|row| row.cards.contains(&card))?;
        row.subject.as_ref()
    }

    /// What was asked, for the sidebar.
    pub fn asked(&self) -> Option<&Search> {
        self.now.as_ref().map(|n| &n.row.search)
    }

    /// Whether `card` is this search.
    pub(super) fn has(&self, card: CardId) -> bool {
        self.cards().any(|c| c == card)
    }

    /// Its card, and those of the same search before it.
    pub(super) fn cards(&self) -> impl Iterator<Item = CardId> + '_ {
        self.now.iter().flat_map(|n| &n.row.cards).copied()
    }

    /// The pages that were opened from it, and whether a note tells of it.
    pub(super) fn set_opened(
        &mut self,
        opened: HashMap<u64, Option<String>>,
        noted: bool,
        cx: &mut Context<Self>,
    ) {
        if noted != self.noted || opened != self.opened {
            self.opened = opened;
            self.noted = noted;
            self.lay(cx);
        }
    }

    /// There is only room for one column.
    pub fn is_narrow(&self) -> bool {
        self.breadth.is_one()
    }

    fn room_is(&mut self, room: Point) {
        self.room = room;
        self.breadth = place::breadth(room);
    }

    /// Fits what was found to a canvas that became narrower or wider.
    pub fn set_room(&mut self, room: Point, cx: &mut Context<Self>) {
        if self.room != room {
            self.room_is(room);
            self.lay(cx);
        }
    }
}

#[cfg(test)]
pub(super) mod tests;
