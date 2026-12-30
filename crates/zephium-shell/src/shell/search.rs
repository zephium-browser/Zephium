//! The searches of a canvas. Each lies under the last in one column, in the
//! order of time: one is open, and the others are folded to a line that says
//! what came of them. A search about the same thing lies right under the
//! first of its kind.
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
mod keys;
mod pair;
mod parts;
mod place;
pub(super) mod reads;
mod rows;
mod several;
mod steps;
mod told;
mod weather;

pub(super) use gallery::Spread;
pub use ink::Picture;
pub(super) use ink::{picture, spark, Ink, Z};
pub(super) use pair::{Compare, Paired, Unlike};
pub(super) use rows::{Note, Opened, Row};
pub(super) use several::{Marked, Noted, Together, TooMany};
pub(super) use steps::{Alone, Learn};

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{Context, Entity, EventEmitter, RenderImage, SharedString, Subscription, Task};
use zephium_canvas::model::search::{Breadth, Spot};
use zephium_canvas::model::{Camera, Point, Rect};
use zephium_canvas::Canvas;
use zephium_host::product::CardId;
use zephium_search::{Error, Said, Sheet, Subject};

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

/// What was found is seen for this long before all of a kind goes out of it.
const STANDS: Duration = Duration::from_millis(600);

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
pub struct Chosen {
    /// Stands for the thing while the search is open.
    pub key: u64,
    pub url: String,
    pub title: SharedString,
    /// The result it is, when what is kept is its picture.
    pub picture: Option<String>,
    pub wish: Wish,
    /// The search it is from, where that is not the open one.
    pub of: Option<CardId>,
}

/// The person went to something that may be out of view: a part of the search,
/// or all of it.
pub struct Reveal(pub Option<Rect>);

/// An earlier search was opened again and is the current one, or none is.
pub struct Reopened(pub Option<CardId>);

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
impl EventEmitter<Reopened> for SearchLayer {}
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

/// The search that is open.
struct Now {
    row: Row,
    state: State,
    /// It belongs to a run, and folds back into it instead of into the column.
    run: bool,
    /// Everything it shows is there. Until then only its name is.
    shown: Option<Instant>,
    /// All the pages, not only the first few.
    more: bool,
    /// All the ways into it, not only those in one line.
    ways: bool,
    /// Which of the days is looked at, where there are some.
    day: usize,
    /// It stands beside another one.
    with: Option<pair::With>,
    /// It was pressed there, and goes back there.
    alone: bool,
    /// The person has begun to use it. From then on nothing moves by itself.
    touched: bool,
    /// How the canvas lay when it was shown.
    sight: Option<Camera>,
    /// All of a kind was asked for, and goes out of its branch by itself.
    wants: Option<zephium_search::form::Grow>,
}

/// A search that was open when the person left its workspace. One that was
/// still looking had no card yet.
pub(super) struct LeftOpen {
    search: Search,
    card: Option<CardId>,
    pub with: Option<pair::With>,
}

impl LeftOpen {
    /// Which of these it is.
    pub fn among(&self, rows: &[Row]) -> Option<CardId> {
        let is = |row: &&Row| match self.card {
            Some(card) => row.card() == Some(card),
            None => row.search == self.search,
        };
        rows.iter().filter(is).max_by_key(|row| row.time)?.card()
    }
}

impl Now {
    fn looking(&self) -> bool {
        matches!(self.state, State::Queued | State::Looking | State::Slow)
    }
    fn found(&self) -> bool {
        !self.row.sheet.is_empty()
    }
}

/// Kept at all, with what was found.
const PAST_KEPT: usize = 40;
/// After this a search says that it takes longer than usual.
const SLOW: Duration = Duration::from_secs(4);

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
    /// The top left corner of the column.
    origin: Point,
    now: Option<Now>,
    /// The folded searches, the oldest first.
    trail: Vec<Row>,
    /// Those from before today are there too, not only counted.
    earlier: bool,
    /// Retained across workspace changes, scoped to this window.
    presented: std::collections::VecDeque<CardId>,
    reads: reads::Reads,
    leads: told::Leads,
    laid: place::Laid,
    /// The canvas it stands on, clear of everything over it.
    pub(super) room: Point,
    breadth: Breadth,
    over: Option<Spot>,
    cursor: Option<Spot>,
    slow: Option<Task<()>>,
    icons: super::icons::Icons,
    /// The pages opened from each search.
    opened: HashMap<CardId, Vec<Opened>>,
    /// The one that was looked at last lies beside the list.
    front: Option<CardId>,
    /// What the cards of the canvas show.
    pub(super) board: Option<std::rc::Rc<std::cell::RefCell<super::board::Board>>>,
    /// How it was seen last, for its way back.
    pub(super) page_seen: Option<super::board::face::Seen>,
    /// The same of one that has just come.
    pub(super) page_comes: Option<super::board::face::Seen>,
    /// What else lies on the canvas, for the column to go around.
    taken: Vec<Rect>,
    /// Those that are held against each other, as they stand from the left.
    pairs: Vec<[CardId; 2]>,
    /// What was done to them that the workspace does not tell of yet.
    tied: Vec<([CardId; 2], bool)>,
    /// The next search is held against this one.
    next_to: Option<CardId>,
    /// What was chosen of the open one, in this order.
    picked: Vec<several::Picked>,
    /// The notes about them.
    notes: HashMap<CardId, Note>,
    walls: gallery::Walls,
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
            origin: Point::default(),
            now: None,
            trail: Vec::new(),
            earlier: false,
            presented: Default::default(),
            reads: Default::default(),
            leads: Default::default(),
            laid: Default::default(),
            room: Point::default(),
            breadth: Breadth::default(),
            over: None,
            cursor: None,
            slow: None,
            icons: Default::default(),
            opened: HashMap::new(),
            front: None,
            board: None,
            page_seen: None,
            page_comes: None,
            taken: Vec::new(),
            pairs: Vec::new(),
            tied: Vec::new(),
            next_to: None,
            picked: Vec::new(),
            notes: HashMap::new(),
            walls: Default::default(),
        }
    }

    /// Where the column stands, once there is one. The next search goes on
    /// in it.
    pub fn column(&self) -> Option<Point> {
        self.is_shown().then_some(self.origin)
    }

    /// Starts a search in the column at `origin`, as wide as `room` lets it be.
    pub fn begin(&mut self, search: Search, origin: Point, room: Point, cx: &mut Context<Self>) {
        self.resume(search, None, None, origin, room, cx);
    }

    pub(super) fn resume(
        &mut self,
        search: Search,
        said: Option<Said>,
        card: Option<CardId>,
        origin: Point,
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
        self.fold_now(cx);
        self.origin = origin;
        self.room_is(room);
        let wants = Some(&*search.query).filter(|_| search.mode == Mode::Everything);
        let wants = wants.and_then(zephium_search::wants);
        let mut row = Row::new(search, card, Sheet::default());
        if said.is_some() {
            row.sheet = Arc::new(Sheet::default().answered(said.clone()));
            row.said = said;
        }
        // The same words again, with nothing left of the first time: this is
        // that search, in its place.
        if let Some(at) = self
            .trail
            .iter()
            .position(|old| old.search == row.search && old.sheet.is_empty())
        {
            let old = self.trail.remove(at);
            row.time = old.time;
            row.cards.extend(old.cards);
        }
        self.now = Some(Now {
            // What the app knows by itself waits for nothing.
            shown: row.said.as_ref().map(|_| Instant::now()),
            row,
            run: false,
            state: State::Looking,
            more: false,
            ways: false,
            day: 0,
            with: None,
            alone: false,
            touched: false,
            sight: None,
            wants,
        });
        self.join_next(cx);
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

    /// Folds the open search to its line in the column, if it found anything.
    fn fold_now(&mut self, cx: &mut Context<Self>) {
        self.over = None;
        self.cursor = None;
        self.picked.clear();
        self.slow = None;
        let marks = self.marks_of_now();
        self.drop_walls(cx);
        self.leave_other(cx);
        self.leads.stop();
        self.reads.leave(self.card(), cx);
        self.reads.clear(&marks, cx);
        let Some(Now { mut row, run, .. }) = self.now.take() else {
            return;
        };
        if run || row.sheet.is_empty() && !self.has_opened(&row) {
            return;
        }
        row.marks = marks;
        row.how.rest();
        let at = self.trail.partition_point(|r| r.time <= row.time);
        self.trail.insert(at, row);
        let over = self.trail.len().saturating_sub(PAST_KEPT);
        for old in self.trail.drain(..over) {
            for mark in old.marks {
                cx.drop_image(mark, None);
            }
        }
    }

    /// Folds what is open and leaves nothing open.
    pub(super) fn fold(&mut self, cx: &mut Context<Self>) {
        let before = self.here();
        self.fold_now(cx);
        self.lay_from(before, cx);
        cx.emit(Reopened(None));
    }

    /// Puts the searches kept here back, all of them folded.
    pub(super) fn restore(
        &mut self,
        rows: Vec<Row>,
        origin: Point,
        room: Point,
        cx: &mut Context<Self>,
    ) {
        self.origin = origin;
        self.room_is(room);
        self.trail.extend(rows);
        self.trail.sort_by_key(|r| r.time);
        let over = self.trail.len().saturating_sub(PAST_KEPT);
        self.trail.drain(..over);
        self.lay(cx);
    }

    /// Opens one of those that were put back, as it was before.
    pub(super) fn open_again(
        &mut self,
        card: CardId,
        with: Option<pair::With>,
        cx: &mut Context<Self>,
    ) {
        let at = self.trail.iter().position(|r| r.card() == Some(card));
        let Some(at) = at.filter(|_| self.now.is_none()) else {
            return;
        };
        let row = self.trail.remove(at);
        self.open(row, cx);
        self.stand_with(with, cx);
        self.lay(cx);
    }

    /// What is open here, to find it again.
    pub(super) fn left_open(&self) -> Option<LeftOpen> {
        let now = self.now.as_ref().filter(|now| !now.run)?;
        Some(LeftOpen {
            search: now.row.search.clone(),
            card: now.row.card(),
            with: now.with,
        })
    }

    pub(super) fn open_run(
        &mut self,
        row: Row,
        origin: Point,
        room: Point,
        cx: &mut Context<Self>,
    ) {
        self.fold_now(cx);
        self.origin = origin;
        self.room_is(room);
        self.open(row, cx);
        if let Some(now) = &mut self.now {
            now.run = true;
        }
        self.lay(cx);
    }

    fn open(&mut self, mut row: Row, cx: &mut Context<Self>) {
        for mark in row.marks.drain(..) {
            cx.drop_image(mark, None);
        }
        if let Some(card) = row.card() {
            self.reads.restore(card);
        }
        row.how.wake(|url| self.reads.still(url).is_some());
        self.now = Some(Now {
            row,
            run: false,
            state: State::Done,
            shown: None,
            more: false,
            ways: false,
            day: 0,
            with: None,
            alone: false,
            touched: false,
            sight: None,
            wants: None,
        });
        self.arrive(cx);
    }

    /// Opens a folded search where it lies. What was open folds.
    fn reopen(&mut self, i: usize, cx: &mut Context<Self>) {
        let Some(card) = self.trail.get(i).map(|r| r.card()) else {
            return;
        };
        let before = self.here();
        if self.trail[i].sheet.is_empty() {
            // Its results did not outlive the last time the app was open.
            let search = self.trail[i].search.clone();
            cx.emit(Again(search, zephium_search::Depth::Engine));
            return;
        }
        let row = self.trail.remove(i);
        self.fold_now(cx);
        self.open(row, cx);
        self.stand_with(self.partner(card), cx);
        self.lay_from(before, cx);
        cx.emit(Reopened(card));
        cx.emit(Reveal(None));
    }

    /// Whether pictures are still on their way.
    pub fn reading(&self) -> bool {
        self.reads.reading()
            || self.leads.is_coming()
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
            self.trail.retain(|row| !row.cards.contains(&card));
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

    /// Hand an unreadable search to its page without leaving an empty
    /// completed search behind when the person goes back.
    pub(super) fn return_to_previous(&mut self, cx: &mut Context<Self>) {
        self.fold_now(cx);
        self.lay(cx);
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
            cx.background_executor().timer(STANDS).await;
            let _ = this.update(cx, |this, cx| {
                let is_there = this.now.as_ref().is_some_and(|now| {
                    !now.touched && !now.alone && Some(&now.row.search) == row.as_ref()
                });
                if is_there && this.laid.main.is_none() && !this.has_wall() {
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

    pub(super) fn leave(&mut self, cx: &mut Context<Self>) {
        self.drop_walls(cx);
        self.reads.leave(self.card(), cx);
        self.clear(cx);
    }

    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.drop_walls(cx);
        self.reads.clear(&[], cx);
        for mark in self.trail.drain(..).flat_map(|row| row.marks) {
            cx.drop_image(mark, None);
        }
        self.over = None;
        self.cursor = None;
        self.now = None;
        self.slow = None;
        self.earlier = false;
        self.laid = Default::default();
        self.opened.clear();
        self.pairs.clear();
        self.tied.clear();
        self.next_to = None;
        cx.notify();
    }

    pub fn is_shown(&self) -> bool {
        self.now.is_some() || !self.trail.is_empty()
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
        let row = match self.both() {
            Some(both) => both.into_iter().find(|row| row.cards.contains(&card)),
            None => self.now.as_ref().map(|now| &now.row),
        };
        let row = row.filter(|row| row.cards.contains(&card))?;
        row.subject.as_ref()
    }

    /// What was asked, for the sidebar.
    pub fn asked(&self) -> Option<&Search> {
        self.now.as_ref().map(|n| &n.row.search)
    }

    /// Whether `card` is an earlier search.
    pub fn folded(&self, card: CardId) -> bool {
        self.trail.iter().any(|r| r.cards.contains(&card))
    }

    /// Opens an earlier search by its card. False if it is not one of them.
    pub fn reopen_card(&mut self, card: CardId, cx: &mut Context<Self>) -> bool {
        let at = self.trail.iter().position(|r| r.cards.contains(&card));
        if let Some(i) = at {
            self.reopen(i, cx);
        }
        at.is_some()
    }

    /// Whether `card` is one of the searches here.
    pub(super) fn has(&self, card: CardId) -> bool {
        let mut cards = self.cards();
        cards.any(|c| c == card)
    }

    /// Lets go of the searches whose cards are gone.
    pub(super) fn keep_only(&mut self, there: impl Fn(&CardId) -> bool, cx: &mut Context<Self>) {
        let gone = |row: &Row| !row.cards.is_empty() && !row.cards.iter().any(&there);
        let before = self.here();
        let open = self.now.as_ref().is_some_and(|n| gone(&n.row));
        if !open && !self.trail.iter().any(gone) {
            return;
        }
        if open {
            self.drop_walls(cx);
            self.reads.clear(&[], cx);
            self.now = None;
            self.slow = None;
            self.picked.clear();
        }
        for row in self.trail.extract_if(.., |row| gone(row)) {
            for mark in row.marks {
                cx.drop_image(mark, None);
            }
        }
        self.lay_from(before, cx);
    }

    /// Puts a page of the open search beside its list, in front of others.
    pub(super) fn put_beside(&mut self, page: CardId, cx: &mut Context<Self>) {
        self.front = Some(page);
        self.walls.under();
        self.lay(cx);
    }

    /// The pages opened from each search, and what else lies on the canvas.
    pub(super) fn set_cards(
        &mut self,
        opened: HashMap<CardId, Vec<Opened>>,
        taken: Vec<Rect>,
        pairs: Vec<[CardId; 2]>,
        notes: HashMap<CardId, Note>,
        cx: &mut Context<Self>,
    ) {
        let is_tied = self.set_pairs(pairs);
        let is_noted = std::mem::replace(&mut self.notes, notes) != self.notes;
        if is_tied || is_noted || opened != self.opened || taken != self.taken {
            let before = self.here();
            self.opened = opened;
            self.taken = taken;
            self.lay_from(before, cx);
        }
    }

    /// Every search in the column, by its card.
    pub(super) fn cards(&self) -> impl Iterator<Item = CardId> + '_ {
        let now = self.now.iter().flat_map(|n| &n.row.cards);
        now.chain(self.trail.iter().flat_map(|r| &r.cards)).copied()
    }

    /// There is no room for a page beside its list.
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
