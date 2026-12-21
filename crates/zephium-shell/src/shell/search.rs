//! A search drawn on the canvas. The thing that was searched for stands
//! first and largest; what there is to see about it grows to its right along
//! cables, and what was searched before lies to its left.
//!
//! [`SearchLayer`] holds what is known and what the person does with it.
//! Where things stand comes from `zephium_canvas_model::search`, what is said
//! from `zephium_search::Story`, and how it looks from
//! `zephium_ui::parts::found`.

mod compare;
mod draw;
mod hand;
mod ink;
mod keys;
mod needs;
mod panels;
mod place;
pub(super) mod reads;
pub(super) mod timeline;
mod wires;

pub use ink::Picture;
pub(super) use ink::{picture, spark, Ink, Z};

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{Context, Entity, EventEmitter, RenderImage, SharedString, Subscription, Task};
use zephium_canvas::model::search::Spot;
use zephium_canvas::model::{Camera, Point, Rect};
use zephium_canvas::Canvas;
use zephium_host::cards::SearchPlaces;
use zephium_host::product::CardId;
use zephium_search::{Details, Error, Story, Subject, Topic};
use zephium_ui::movement::Opening;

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
    /// apart by what they looked for.
    pub fn name(&self) -> SharedString {
        self.label(zephium_search::search_name(&self.query, ""))
            .into()
    }

    pub(super) fn label(&self, title: String) -> String {
        match self.mode {
            Mode::Everything => title,
            mode => format!("{title} · {}", mode.name().to_lowercase()),
        }
    }
}

/// Something on the map was opened or kept.
pub struct Chosen {
    /// Stands for the thing on the map while the search is open.
    pub key: u64,
    pub url: String,
    pub title: SharedString,
    /// The result it is, when what is kept is its picture.
    pub picture: Option<String>,
    pub keep: bool,
    pub full: bool,
    pub drop_at: Option<Point>,
}

/// The person went to something that may be out of view.
pub struct Reveal(pub Rect);

/// A sheet `below` high lies over the lower edge, and this should stay in
/// sight over it.
pub struct Clear {
    pub rect: Rect,
    pub below: f32,
}

/// The sheet is gone, so the view goes back to where it was.
pub struct Return(pub Camera);

/// An earlier search was opened again and is the current one.
pub struct Reopened(pub Option<CardId>);

pub(super) struct LaidOut;
impl EventEmitter<LaidOut> for SearchLayer {}

/// Start another search from this map.
pub struct Again(pub Search, pub zephium_search::Depth);

pub struct OpenEngine(pub Option<url::Url>, pub SharedString);
impl EventEmitter<OpenEngine> for SearchLayer {}

impl EventEmitter<Chosen> for SearchLayer {}
impl EventEmitter<Reveal> for SearchLayer {}
impl EventEmitter<Clear> for SearchLayer {}
impl EventEmitter<Return> for SearchLayer {}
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

// Answers have the subject slot from the first measurement. Rich engine
// facts and descriptions already arrive through Story::about.
fn answer_for(search: &Search) -> Option<zephium_search::Quick> {
    (search.mode == Mode::Everything)
        .then(|| zephium_search::instant(&search.query, None))?
        .map(|a| a.quick(&search.query))
}

/// The search in front.
struct Now {
    /// Folds back onto its run instead of joining the field search history.
    run_search: bool,
    search: Search,
    answer: Option<zephium_search::Quick>,
    state: State,
    /// Where its subject stands on the canvas.
    origin: Point,
    card: Option<CardId>,
    subject: Option<Arc<Subject>>,
    details: Details,
    story: Story,
    places: SearchPlaces,
    /// The topics shown in full.
    unfolded: HashSet<Topic>,
    /// Which column each topic was given when it was first there.
    sides: HashMap<Topic, bool>,
    centered: Option<bool>,
    pinned: bool,
    media_pending: bool,
    remeasure: bool,
    /// When each thing was first on the map.
    born: HashMap<u64, Instant>,
}

impl Now {
    fn looking(&self) -> bool {
        matches!(self.state, State::Queued | State::Looking | State::Slow)
    }
}

/// An earlier search, folded to its name.
pub(super) struct Folded {
    search: Search,
    pub(super) card: Option<CardId>,
    subject: Arc<Subject>,
    places: SearchPlaces,
    details: Details,
    name: SharedString,
    count: usize,
    /// Its picture among the kept faces.
    face: Option<u64>,
}

impl Folded {
    /// A search from before this window was opened.
    pub(super) fn stored(
        card: CardId,
        search: Search,
        subject: Arc<Subject>,
        places: SearchPlaces,
    ) -> Self {
        Self {
            name: search.query.clone(),
            count: subject.hits().len(),
            search,
            card: Some(card),
            subject,
            places,
            details: Details::default(),
            face: None,
        }
    }
}

/// The most earlier searches that stand beside the current one; the rest are
/// one card that unfolds.
const PAST_SHOWN: usize = 3;
/// Kept at all, with what was read about them.
const PAST_KEPT: usize = 40;
/// Most things that can be marked to be compared.
const MARKED: usize = 4;
/// After this a search says that it takes longer than usual.
const SLOW: Duration = Duration::from_secs(4);

pub struct SearchLayer {
    #[cfg(feature = "check-app")]
    pub(super) first_results: Option<Instant>,
    #[cfg(feature = "check-app")]
    pub(super) finished_map: Option<Instant>,
    pub(super) offers_deeper: bool,
    pub(super) spine: timeline::Spine,
    frame: Entity<(Camera, Rect)>,
    canvas: Entity<Canvas>,
    _keys: Subscription,
    focus: gpui::FocusHandle,
    now: Option<Now>,
    /// Retained across workspace changes, scoped to this window.
    presented: std::collections::VecDeque<CardId>,
    /// Earlier searches, the oldest first.
    trail: Vec<Folded>,
    /// The earlier searches that do not stand beside the map are listed.
    listed: bool,
    reads: reads::Reads,
    laid: place::Laid,
    /// The window has room for one column only.
    narrow: bool,
    pub(super) room: Point,
    over: Option<Spot>,
    cursor: Option<Spot>,
    /// What was pointed at last, whose path stays bright while the rest
    /// steps back by as much as `back` says.
    path: Option<Spot>,
    back: Opening,
    marked: Vec<u64>,
    comparing: bool,
    /// How high the sheet that compares is, and the view before it came and
    /// the one it made.
    sheet: f32,
    aside: Option<(Camera, Camera)>,
    /// What is looked at without being opened, and since when.
    look: Option<Spot>,
    looked: Instant,
    /// What a thing may cost.
    budget: Option<f32>,
    /// What it should be: the values wanted of each thing to choose by.
    wanted: HashMap<String, HashSet<String>>,
    slow: Option<Task<()>>,
    icons: super::icons::Icons,
    /// What was kept from this search as cards, and where those are.
    pulled: HashMap<u64, (CardId, Rect)>,
}

/// What stands for a result on the map, and for its card beside the map.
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
            spine: Default::default(),
            frame: canvas.read(cx).projection.frame.clone(),
            canvas,
            #[cfg(feature = "check-app")]
            first_results: None,
            #[cfg(feature = "check-app")]
            finished_map: None,
            offers_deeper: false,
            _keys: keys,
            focus: cx.focus_handle().tab_stop(true),
            now: None,
            presented: Default::default(),
            trail: Vec::new(),
            listed: false,
            reads: Default::default(),
            laid: Default::default(),
            narrow: false,
            room: Point::default(),
            over: None,
            cursor: None,
            path: None,
            back: Opening::warmth(),
            marked: Vec::new(),
            comparing: false,
            sheet: 0.,
            aside: None,
            look: None,
            looked: Instant::now(),
            budget: None,
            wanted: HashMap::new(),
            slow: None,
            icons: Default::default(),
            pulled: HashMap::new(),
        }
    }

    /// Where the next search stands: in the place of the current one, which
    /// folds to a small card over it.
    pub fn next_origin(&self) -> Option<Point> {
        Some(self.now.as_ref()?.origin)
    }

    /// How many earlier searches stand there by themselves.
    pub(super) fn past_shown(&self) -> usize {
        if self.narrow {
            PAST_SHOWN - 1
        } else {
            PAST_SHOWN
        }
    }

    /// Starts a search with its subject at `origin`. `narrow` gives it one
    /// column instead of two.
    pub fn begin(&mut self, search: Search, origin: Point, narrow: bool, cx: &mut Context<Self>) {
        self.resume(search, None, origin, narrow, cx);
    }

    pub(super) fn resume(
        &mut self,
        search: Search,
        card: Option<CardId>,
        origin: Point,
        narrow: bool,
        cx: &mut Context<Self>,
    ) {
        #[cfg(feature = "check-app")]
        {
            self.first_results = None;
            self.finished_map = None;
        }
        // What was open shrinks to the first card of the row.
        let found = self.now.as_ref().and_then(|n| n.subject.as_ref());
        let folds = found.is_some_and(|s| !s.hits().is_empty())
            && self
                .now
                .as_ref()
                .is_some_and(|n| !n.run_search && n.origin == origin);
        let before: Vec<Rect> = if folds {
            let past = self.laid.map.past.iter().map(|p| p.0);
            // At its small size at once: shrinking, it would sweep over what
            // takes its place.
            let subject = Rect {
                size: zephium_canvas::model::search::PAST,
                ..self.laid.map.subject
            };
            std::iter::once(subject).chain(past).collect()
        } else {
            Vec::new()
        };
        self.fold_now(cx);
        self.reads.until = Some(Instant::now() + zephium_search::MAP_READ_BUDGET);
        self.narrow = narrow;
        if search.mode == Mode::Shopping {
            self.budget = zephium_search::asked(&search.query, zephium_search::Mode::Shopping).1;
        }
        self.now = Some(Now {
            run_search: false,
            answer: answer_for(&search),
            search,
            state: State::Looking,
            origin,
            card,
            subject: None,
            details: Details::default(),
            story: Story::default(),
            places: SearchPlaces::default(),
            unfolded: HashSet::new(),
            sides: HashMap::new(),
            centered: None,
            pinned: false,
            media_pending: false,
            remeasure: false,
            born: HashMap::new(),
        });
        self.slow = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SLOW).await;
            let _ = this.update(cx, |this, cx| {
                if let Some(now) = &mut this.now
                    && now.state == State::Looking
                {
                    now.state = State::Slow;
                    this.lay(cx);
                }
            });
        }));
        self.tell(cx);
        self.fold_from(before, cx);
    }

    /// Folds the current search to a card on the trail, if it found anything.
    pub(super) fn fold_now(&mut self, cx: &mut Context<Self>) {
        self.rest();
        self.slow = None;
        self.budget = None;
        self.wanted.clear();
        self.pulled.clear();
        self.laid = Default::default();
        let face = self.cover().or_else(|| {
            self.now.as_ref().and_then(|now| {
                let about = &now.story.about;
                let mark = about
                    .icon
                    .as_ref()
                    .and_then(|icon| self.reads.ready(icon))
                    .map(|r| r.0.clone());
                mark.or_else(|| {
                    self.icons
                        .bundled(about.url.as_ref()?.host_str()?.trim_start_matches("www."))
                })
            })
        });
        self.reads.leave(self.card(), cx);
        self.reads.clear(face.as_ref(), cx);
        let Some(now) = self.now.take() else { return };
        let Some(subject) = now
            .subject
            .filter(|s| !now.run_search && !s.hits().is_empty())
        else {
            if let Some(face) = face {
                cx.drop_image(face, None);
            }
            return;
        };
        let face = face.map(|face| self.reads.keep_face(face, cx));
        self.trail.push(Folded {
            name: now.story.about.name.clone().into(),
            count: subject.hits().len(),
            search: now.search,
            card: now.card,
            details: now.details,
            places: now.places,
            subject,
            face,
        });
        self.trim(cx);
    }

    /// Lets go of the oldest searches, and of pictures nobody sees.
    fn trim(&mut self, cx: &mut Context<Self>) {
        let over = self.trail.len().saturating_sub(PAST_KEPT);
        for old in self.trail.drain(..over) {
            if let Some(face) = old.face {
                self.reads.drop_face(face, cx);
            }
        }
    }

    /// Puts the searches kept here back, the oldest first. The last one is
    /// opened.
    pub(super) fn restore(
        &mut self,
        searches: Vec<Folded>,
        origin: Point,
        narrow: bool,
        cx: &mut Context<Self>,
    ) {
        self.clear(cx);
        self.narrow = narrow;
        self.trail = searches;
        if let Some(last) = self.trail.pop() {
            self.open(last, origin, cx);
        }
    }

    pub(super) fn open_run(
        &mut self,
        saved: Folded,
        origin: Point,
        narrow: bool,
        cx: &mut Context<Self>,
    ) {
        self.fold_now(cx);
        self.listed = false;
        self.narrow = narrow;
        self.open(saved, origin, cx);
        if let Some(now) = &mut self.now {
            now.run_search = true;
        }
    }

    pub(super) fn open(&mut self, past: Folded, origin: Point, cx: &mut Context<Self>) {
        if let Some(face) = past.face {
            self.reads.drop_face(face, cx);
        }
        self.now = Some(Now {
            run_search: false,
            answer: answer_for(&past.search),
            search: past.search,
            state: State::Done,
            origin,
            card: past.card,
            subject: Some(past.subject),
            details: past.details,
            story: Story::default(),
            places: past.places,
            unfolded: HashSet::new(),
            sides: HashMap::new(),
            centered: None,
            pinned: false,
            media_pending: false,
            remeasure: false,
            born: HashMap::new(),
        });
        self.tell(cx);
    }

    /// Opens the `i`th search before this one; what was open takes its place
    /// on the trail.
    fn reopen(&mut self, i: usize, cx: &mut Context<Self>) {
        let Some(at) = self.trail.len().checked_sub(i + 1) else {
            return;
        };
        let origin = self.trail[at]
            .card
            .and_then(|id| self.spine.origin(id))
            .or_else(|| self.next_origin())
            .unwrap_or_default();
        let past = self.trail.remove(at);
        let card = past.card;
        self.fold_now(cx);
        self.listed = false;
        self.open(past, origin, cx);
        cx.emit(Reopened(card));
        if self.spine.rows.is_empty()
            && let Some(bounds) = self.first_view()
        {
            cx.emit(Reveal(bounds));
        }
    }

    /// Whether the map still reads pages or pictures.
    pub fn reading(&self) -> bool {
        self.reads.reading()
            || self.now.as_ref().is_some_and(|n| n.remeasure && !n.pinned)
            || self.laid.moving()
    }

    /// Whether one thing is looked at without being opened.
    #[cfg(feature = "check-app")]
    pub fn peeking(&self) -> bool {
        self.look.is_some()
    }

    /// The keyboard's place on the map.
    pub fn focus(&self) -> gpui::FocusHandle {
        self.focus.clone()
    }

    /// What reads the pages and pictures behind the results.
    pub fn set_reader(&mut self, reader: Option<zephium_search::Pictures>) {
        self.reads.reader = reader.map(Arc::new);
    }

    /// Takes what has been found so far. What was shown keeps its place.
    pub fn fill(
        &mut self,
        card: Option<CardId>,
        subject: Arc<Subject>,
        places: SearchPlaces,
        cx: &mut Context<Self>,
    ) {
        let Some(now) = &mut self.now else { return };
        if now
            .subject
            .as_ref()
            .is_some_and(|old| Arc::ptr_eq(old, &subject))
        {
            return;
        }
        if let Some(origin) = card.and_then(|id| self.spine.origin(id)) {
            now.origin = origin;
        }
        now.card = card;
        now.places = places;
        now.subject = Some(subject);
        self.tell(cx);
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
            self.tell(cx);
        }
    }
    pub fn finish(&mut self, problem: Option<Error>, cx: &mut Context<Self>) {
        self.slow = None;
        if let Some(now) = &mut self.now {
            now.state = problem.map_or(State::Done, State::Failed);
            if problem.is_none()
                && now
                    .subject
                    .as_ref()
                    .is_some_and(|s| s.engine().is_some() && !s.hits().is_empty())
            {
                cx.notify();
                return;
            }
        }
        self.tell(cx);
    }

    pub(super) fn receive_tiles(
        &mut self,
        prepared: reads::Prepared,
        cx: &mut Context<Self>,
    ) -> Arc<Subject> {
        self.reads.receive(prepared, cx)
    }

    #[cfg(feature = "check-app")]
    pub(super) fn media_counts(&self, kind: zephium_search::Kind) -> (usize, usize) {
        let Some(subject) = self.subject() else {
            return (0, 0);
        };
        let hits = subject.hits().iter().filter(|h| h.first.item.kind == kind);
        let drawn = hits
            .clone()
            .filter(|h| {
                h.records().any(|r| {
                    r.item
                        .picture
                        .as_ref()
                        .is_some_and(|p| self.reads.drawn(&p.url))
                })
            })
            .count();
        (hits.count(), drawn)
    }

    pub(super) fn media_started(&mut self) {
        if let Some(now) = &mut self.now {
            now.media_pending = true;
        }
    }

    pub(super) fn add_media(&mut self, subject: Arc<Subject>, cx: &mut Context<Self>) {
        let Some(now) = &mut self.now else { return };
        now.subject = Some(subject);
        if !now.pinned {
            self.tell(cx);
        }
    }

    pub(super) fn media_done(&mut self, cx: &mut Context<Self>) {
        if let Some(now) = &mut self.now {
            now.media_pending = false;
            now.remeasure = true;
            cx.notify();
        }
    }

    pub(super) fn resume_reads(&mut self, cx: &mut Context<Self>) {
        if let Some(now) = &mut self.now {
            now.pinned = false;
            now.remeasure = false;
            cx.notify();
        }
    }

    pub(super) fn revisit(&mut self, cx: &mut Context<Self>) {
        if let Some(now) = &mut self.now
            && now.subject.as_ref().is_some_and(|s| s.engine().is_some())
        {
            now.pinned = false;
            now.remeasure = false;
            self.tell(cx);
        }
    }

    fn pin(&mut self) {
        if let Some(now) = &mut self.now
            && !now.story.branches.is_empty()
        {
            now.pinned = true;
        }
    }

    /// Tells the story of what is known now, and reads on where that helps.
    fn tell(&mut self, cx: &mut Context<Self>) {
        let Some(now) = &mut self.now else { return };
        if let Some(subject) = &now.subject {
            if let Some(card) = now.card {
                self.reads.restore(card);
            }
            self.reads.page_pictures(subject);
            let mut story = Story::with_pending(subject, &now.details, self.reads.pages.keys());
            if subject.engine().is_none() {
                story.follow(&now.story);
            } else if !self.laid.arms.is_empty() {
                // Append the second tab after the branches already on screen.
                story.branches.sort_by_key(|branch| {
                    self.laid
                        .arms
                        .iter()
                        .position(|arm| arm.topic == branch.topic)
                        .unwrap_or(usize::MAX)
                });
            }
            if now.story.branches.is_empty()
                && now.search.mode == Mode::Everything
                && !story.about.model
            {
                story.branches.sort_by_key(|b| b.topic != Topic::Views);
            }
            if let Some(other) = story.branches.iter().position(|b| b.topic == Topic::Other)
                && story.branch(Topic::Views).is_some()
            {
                let other = story.branches.remove(other);
                if let Some(reading) = story.branches.iter().position(|b| b.topic == Topic::Views) {
                    story.branches.insert(reading + 1, other);
                }
            }
            story.select_pictures(subject, &now.details);
            if !subject.hits().is_empty() {
                now.centered
                    .get_or_insert((story.about.official || story.about.model) && !story.compact());
            }
            now.story = story;
        } else {
            now.story.about.name = now.search.query.to_string();
            now.story.about.waiting = now.looking();
        }
        self.reads.assign(&now.story);
        self.lay(cx);
    }

    pub(super) fn leave(&mut self, cx: &mut Context<Self>) {
        self.reads.leave(self.card(), cx);
        self.clear(cx);
    }

    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.reads.clear(None, cx);
        for past in self.trail.drain(..) {
            if let Some(face) = past.face {
                self.reads.drop_face(face, cx);
            }
        }
        self.rest();
        self.now = None;
        self.budget = None;
        self.wanted.clear();
        self.slow = None;
        self.listed = false;
        self.laid = Default::default();
        self.pulled.clear();
        cx.notify();
    }

    /// Nothing is pointed at, marked or looked at.
    fn rest(&mut self) {
        self.spine.cursor = None;
        self.over = None;
        self.cursor = None;
        self.path = None;
        self.look = None;
        self.marked.clear();
        self.comparing = false;
        self.sheet = 0.;
        self.aside = None;
    }

    pub fn is_shown(&self) -> bool {
        self.now.is_some() || !self.spine.rows.is_empty()
    }

    pub(super) fn engine_page(&self) -> Option<url::Url> {
        let subject = self.subject()?;
        subject.request().engine_page(subject.engine()?)
    }

    fn open_engine(&mut self, cx: &mut Context<Self>) {
        if let Some(search) = self.asked() {
            cx.emit(OpenEngine(self.engine_page(), search.query.clone()));
        }
    }

    fn can_deepen(&self) -> bool {
        self.offers_deeper
            && self.now.as_ref().is_some_and(|n| n.state == State::Done)
            && self
                .subject()
                .is_some_and(|s| s.engine().is_some() && !s.hits().is_empty())
    }

    fn deepen(&mut self, cx: &mut Context<Self>) {
        if self.can_deepen()
            && let Some(now) = &self.now
        {
            cx.emit(Again(now.search.clone(), zephium_search::Depth::Deeper));
        }
    }

    /// The current search could not reach anything.
    pub fn offline(&self) -> bool {
        self.now
            .as_ref()
            .is_some_and(|n| n.state == State::Failed(Error::Offline))
    }

    /// The card of the current search.
    pub fn card(&self) -> Option<CardId> {
        self.now.as_ref()?.card
    }

    pub(super) fn subject(&self) -> Option<&Arc<Subject>> {
        self.now.as_ref()?.subject.as_ref()
    }

    /// What was asked, for the sidebar.
    pub fn asked(&self) -> Option<&Search> {
        self.now.as_ref().map(|n| &n.search)
    }

    /// Whether `card` is an earlier search.
    pub fn folded(&self, card: CardId) -> bool {
        self.trail.iter().any(|f| f.card == Some(card))
    }

    /// Opens an earlier search by its card. False if it is not one of them.
    pub fn reopen_card(&mut self, card: CardId, cx: &mut Context<Self>) -> bool {
        let at = self.trail.iter().rev().position(|f| f.card == Some(card));
        if let Some(i) = at {
            self.reopen(i, cx);
        }
        at.is_some()
    }

    /// The cards kept from this search, and where they are now.
    pub fn set_pulled(&mut self, pulled: HashMap<u64, (CardId, Rect)>, cx: &mut Context<Self>) {
        if pulled != self.pulled {
            self.pulled = pulled;
            cx.notify();
        }
    }

    pub fn is_narrow(&self) -> bool {
        self.narrow
    }

    /// A window that became narrower or wider gives the map its columns.
    pub fn set_room(&mut self, narrow: bool, room: Point, cx: &mut Context<Self>) {
        if self.narrow != narrow || self.room != room {
            self.room = room;
            self.narrow = narrow;
            self.lay(cx);
        }
    }
}

#[cfg(test)]
mod tests;
