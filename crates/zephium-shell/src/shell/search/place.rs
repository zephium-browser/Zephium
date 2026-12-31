//! Where everything of the column stands, and how it gets there: what has to
//! move slides, and what is new comes in where it stays.

use super::*;
use gpui::App;
use url::Url;
use zephium_canvas::model::search::{
    self as model, Breadth, Cards, Group, Line, SheetPlace, SheetPlan,
};
use zephium_canvas::{clock, settle};
use zephium_ui::movement::arrival;
use zephium_ui::parts::found::{
    width, Course, Mark, PageCard, Scale, Shelf, Span, Still, Versus, VersusRow,
};
use zephium_ui::tokens::{text, ActiveLook};

/// How wide the page last opened from a search is beside its list, in a
/// window with little room, and the least and most it is high.
const PAGE: f32 = 840.;
const PAGE_HIGH: (f32, f32) = (560., 1100.);
/// What is seen over it: the end of what lies before.
const OVER: f32 = 64.;
/// One of the others, and each of them once their search is folded.
const SEAT: Point = Point::new(112., 84.);
const SEAT_GAP: f32 = 8.;
/// The same in the line of a folded search.
const THUMB: Point = Point::new(60., 40.);
const THUMB_GAP: f32 = 6.;
/// A note has words, so it takes the place of two of them, and more under an
/// open search.
const OPEN_NOTE: Point = Point::new(320., 168.);
/// More than these lie on the last one.
const SEATS: usize = 3;
/// How far the plain ground reaches beyond the words.
const CLEAR: f32 = 48.;
/// How many other times two sides met are told of.
const MEETS: usize = 4;
/// The line that stands for the days before.
const EARLIER: f32 = 32.;

/// What stands beside the pages.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Beside {
    /// What was added from the service.
    Added(zephium_search::Extra),
    About,
    Offers,
    Wares,
    Voices,
    Clips,
    Asks,
    /// Its shops that are near.
    Near,
}

impl Beside {
    pub fn name(self) -> &'static str {
        match self {
            Self::Added(extra) => crate::shell::field::extra::name(extra),
            Self::About => "About it",
            Self::Offers => "Prices",
            Self::Wares => "In shops",
            Self::Voices => "People say",
            Self::Clips => "Videos",
            Self::Asks => "People ask",
            Self::Near => "Near you",
        }
    }
    /// The pages it stands for, where it does.
    pub fn pages(self, sheet: &Sheet) -> Option<&[zephium_search::Page]> {
        match self {
            Self::About => Some(&sheet.about_it),
            Self::Voices => Some(&sheet.voices),
            Self::Wares => Some(&sheet.wares),
            Self::Near => Some(&sheet.nearby),
            _ => None,
        }
    }
    /// What one of them goes by for good.
    fn id(self, sheet: &Sheet, i: usize) -> &str {
        match self {
            Self::Added(_) => &sheet.brought[i].page.id,
            Self::About => &sheet.about_it[i].id,
            Self::Offers => &sheet.offers[i].id,
            Self::Wares => &sheet.wares[i].id,
            Self::Voices => &sheet.voices[i].id,
            Self::Clips => &sheet.clips[i].id,
            Self::Asks => &sheet.asks[i],
            Self::Near => &sheet.nearby[i].id,
        }
    }
    fn most(self) -> usize {
        match self {
            Self::Offers => 5,
            Self::Added(_) => 6,
            Self::Voices | Self::Clips => 3,
            Self::About | Self::Wares | Self::Asks | Self::Near => 4,
        }
    }
    /// Everything there is beside the pages, all of it.
    pub fn every(sheet: &Sheet) -> Vec<(Self, usize)> {
        let all = [
            (Self::About, sheet.about_it.len()),
            (Self::Offers, sheet.offers.len()),
            (Self::Wares, sheet.wares.len()),
            (Self::Voices, sheet.voices.len()),
            (Self::Clips, sheet.clips.len()),
            (Self::Asks, sheet.asks.len()),
            (Self::Near, sheet.nearby.len()),
        ];
        all.into_iter().filter(|(_, count)| *count > 0).collect()
    }

    fn all(sheet: &Sheet) -> Vec<(Self, usize)> {
        // What others ask of a thing says nothing about it.
        let asks = if sheet.thing { 0 } else { sheet.asks.len() };
        let added = sheet
            .brought_by
            .map(|extra| (Self::Added(extra), sheet.brought.len()));
        let own = [
            (Self::About, sheet.about_it.len()),
            (Self::Offers, sheet.offers.len()),
            (Self::Wares, sheet.wares.len()),
            (Self::Voices, sheet.voices.len()),
            (Self::Clips, sheet.clips.len()),
            (Self::Asks, asks),
        ];
        // Someone paid for it, so it stands first.
        added
            .into_iter()
            .chain(own)
            .filter(|(_, count)| *count > 0)
            .map(|(kind, count)| (kind, count.min(kind.most())))
            .collect()
    }
}

/// What stands under the pages.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Below {
    More(usize),
    Fewer,
    Again,
    /// What is not needed often.
    Rest,
    Engine,
    Deeper,
    /// It reads what was found and goes on from there.
    Agent,
    /// Beside another answer.
    Compare,
    Apart,
    /// Written down with where it is from.
    Note,
    /// What can be done with this many that were chosen.
    Together(usize),
    Bookmark,
    Leave,
    /// One of the steps at a time.
    One,
    /// The page the steps are from.
    Page,
    /// The pages that were found, instead of the steps.
    Pages(usize),
}

impl Below {
    fn key(self) -> &'static str {
        match self {
            // The same place takes them back.
            Self::More(_) | Self::Fewer => "more",
            Self::Again => "again",
            Self::Rest => "rest",
            Self::Engine => "engine",
            Self::Deeper => "deeper",
            Self::Agent => "agent",
            Self::Compare | Self::Apart => "compare",
            Self::Note => "note",
            Self::Together(_) => "together",
            Self::Bookmark => "bookmark",
            Self::Leave => "leave",
            Self::One => "one",
            Self::Page => "page",
            Self::Pages(_) => "pages",
        }
    }
}

/// Which pictures of a sheet get a place.
#[derive(Default)]
pub(super) struct Places {
    /// By their place in the sheet.
    pub band: Vec<usize>,
    /// Their addresses, and the shape each is given.
    pub order: Vec<(Url, f32)>,
    /// How they are shaped is not known yet.
    pub awaited: bool,
}

/// A search that is folded, as it lies in the column.
pub(super) struct Folded {
    /// Which of the trail.
    pub at: usize,
    /// The first search about the same thing, which it lies under.
    pub follows: Option<usize>,
    /// The other one that is told of in the same line.
    pub twin: Option<usize>,
    pub rect: Rect,
}

struct Glide {
    at: Instant,
    /// How long it takes.
    takes: Duration,
    from: HashMap<u64, Rect>,
    /// The form as it stood before, where another one of the same search has
    /// taken its place.
    was: Option<Box<Was>>,
}

impl Glide {
    fn passed(&self) -> f32 {
        let passed = clock::now().saturating_duration_since(self.at);
        settle((passed.as_secs_f32() / self.takes.as_secs_f32().max(f32::EPSILON)).min(1.))
    }
}

/// A form that is on its way out, with all it takes to draw it.
pub(super) struct Was {
    pub sheet: Arc<Sheet>,
    pub form: super::form::Formed,
    pub corner: Point,
    pub sides: Vec<(Beside, usize)>,
    pub below: Vec<Below>,
    pub band: Vec<usize>,
    pub spots: Arc<[(Spot, u64, Rect)]>,
    /// What of it is still drawn, and what of the new one comes in only now.
    /// Some of both goes to where the other one stands.
    pub leaves: HashMap<u64, Option<Rect>>,
    pub comes: HashSet<u64>,
    /// A page came beside it, or went.
    pub folds: bool,
}

/// How far something that goes away is still seen, and how far what comes for
/// it is there already. The same way back shows the same.
pub(super) fn fades(passed: f32) -> (f32, f32) {
    const BY: f32 = 0.55;
    let out = arrival(passed / BY, 0.);
    let come = arrival((1. - passed) / BY, 0.);
    (1. - out, 1. - come)
}

/// Everything here is measured from the column's corner.
#[derive(Default)]
pub(super) struct Laid {
    pub folded: Vec<Folded>,
    /// The pages that lie small in their lines, and the notes there.
    pub tucked: Vec<CardId>,
    noted: Vec<CardId>,
    /// The line for the days before, and how many searches it stands for.
    pub earlier: Option<(Rect, usize)>,
    /// The open search: its corner and what stands around that.
    pub open: Option<(Point, SheetPlace)>,
    pub sides: Vec<(Beside, usize)>,
    pub below: Vec<Below>,
    /// How much of the open one has room in the window.
    fit: Option<model::Fit>,
    /// The thing or the question in its own form, where it stands in one.
    pub form: Option<super::form::Formed>,
    /// Two that stand beside each other, where they do.
    pub halves: Option<super::pair::Halves>,
    /// The names of their rows stand before the columns, or over them.
    pub before: bool,
    /// How the steps stand, where they do.
    pub steps: super::steps::Form,
    /// The pictures of the band by their place in the sheet, and after them
    /// those that can stand in for one that does not come.
    pub band: Vec<usize>,
    /// The addresses of the same and the shape each place was given, so that
    /// all of it stays as it was when more becomes known.
    pub order: Vec<(Url, f32)>,
    /// Pictures of the thing are on their way, and only they can tell how
    /// each is shaped. Their place is kept as it will be.
    pub awaited: bool,
    /// Since when they are, and for which search.
    since: Option<(u64, Instant)>,
    /// The pictures that have a place, there or not.
    pub kept: HashSet<Url>,
    pub spots: Arc<[(Spot, u64, Rect)]>,
    /// Where the cards of the searches and the pages opened from them lie.
    seats: Vec<(CardId, Rect)>,
    /// The page beside the list, and the result that leads to it.
    pub main: Option<(CardId, u64)>,
    /// How wide what stands beside that page is.
    pub slim: f32,
    /// What the form was made of.
    pub drawn: Option<Arc<Sheet>>,
    height: f32,
    glide: Option<Glide>,
    /// The page that has just come, and what on the canvas it comes out of.
    grows: Option<(CardId, Rect)>,
    /// The page that was closed, on its way back there.
    pub goes: Option<Goes>,
    /// It was closed just now.
    pub is_back: bool,
}

/// A closed page is whole until it is nearly back.
const GONE: (f32, f32) = (0.9, 0.97);

/// A page that was closed: from where it lay to what it was opened from.
pub(super) struct Goes {
    pub from: Rect,
    pub to: Rect,
    pub seen: Option<crate::shell::board::face::Seen>,
}

impl Laid {
    /// Something else is shown in the same search, whose pictures say anew
    /// how they are shaped.
    pub(super) fn restart(&mut self) {
        self.since = None;
        self.awaited = false;
        self.order.clear();
        self.band.clear();
        self.kept.clear();
    }

    /// The form that leaves, if one does.
    pub(super) fn leaves(&self) -> Option<&Was> {
        self.glide.as_ref()?.was.as_deref()
    }

    /// Where the page is that was closed, and how far it is still seen.
    pub(super) fn going(&self) -> Option<(Rect, f32)> {
        let (goes, passed) = (self.goes.as_ref()?, self.passed()?);
        let at = Rect {
            origin: goes.from.origin.lerp(goes.to.origin, passed),
            size: goes.from.size.lerp(goes.to.size, passed),
        };
        Some((
            at,
            1. - ((passed - GONE.0) / (GONE.1 - GONE.0)).clamp(0., 1.),
        ))
    }

    /// How much of the way has passed, while something is on it.
    pub(super) fn passed(&self) -> Option<f32> {
        let passed = self.glide.as_ref().map(Glide::passed);
        passed.filter(|passed| *passed < 1.)
    }

    /// How far it is seen, and how far what comes in for it.
    pub(super) fn fades(&self) -> (f32, f32) {
        self.glide.as_ref().map_or((0., 1.), |g| fades(g.passed()))
    }

    /// Hands it out to be drawn, with how much of the way has passed. It is
    /// given back with [`Self::keep_leaving`].
    pub(super) fn take_leaving(&mut self) -> Option<(f32, Box<Was>)> {
        let glide = self.glide.as_mut()?;
        Some((glide.passed(), glide.was.take()?))
    }

    pub(super) fn keep_leaving(&mut self, was: Box<Was>) {
        if let Some(glide) = &mut self.glide {
            glide.was = Some(was);
        }
    }

    pub(super) fn moving(&self) -> bool {
        self.glide
            .as_ref()
            .is_some_and(|g| clock::now().saturating_duration_since(g.at) < g.takes)
    }
}

/// What one of the searches is called for good, so its line can be followed
/// from where it was.
pub(super) fn row_key(row: &Row) -> u64 {
    // Its card comes a moment after it.
    key("search") ^ key(&row.search.query) ^ (row.time as u64)
}

pub(super) fn told_key(of: u64, told: super::form::Told) -> u64 {
    of.rotate_left(21) ^ key("told") ^ key(&format!("{told:?}")).rotate_left(7)
}

/// After which part of its time something has gone `part` of its way.
pub(super) fn when_settled(part: f32) -> f32 {
    let (mut from, mut to) = (0., 1.);
    for _ in 0..16 {
        let middle = (from + to) / 2.;
        match settle(middle) < part {
            true => from = middle,
            false => to = middle,
        }
    }
    to
}

/// Those of these, each from where it was to where it stands now, that would go
/// over others on their way. What goes the same way goes together, and the
/// largest of it is what the eye follows.
fn crossing(all: &[(u64, Rect, Rect)]) -> HashSet<u64> {
    type Way<'a> = &'a (u64, Rect, Rect);
    let mut together: HashMap<(i32, i32), Vec<Way>> = HashMap::new();
    for one in all {
        let by = one.2.origin - one.1.origin;
        let by = (by.x.round() as i32, by.y.round() as i32);
        together.entry(by).or_default().push(one);
    }
    let area = |of: &Vec<Way>| of.iter().map(|w| w.1.size.x * w.1.size.y).sum::<f32>();
    let mut together: Vec<_> = together.into_iter().collect();
    together.sort_by(|(a, x), (b, y)| area(y).total_cmp(&area(x)).then(a.cmp(b)));
    let meet = |one: Way, other: Way| {
        [0.2, 0.4, 0.6, 0.8].into_iter().any(|t| {
            let at = |way: Way| Rect {
                origin: way.1.origin.lerp(way.2.origin, t),
                size: way.1.size.lerp(way.2.size, t),
            };
            // Lines that only touch do not hide each other.
            at(one).expand(Point::new(-3., -3.)).overlaps(at(other))
        })
    };
    let (mut stays, mut out): (Vec<Way>, _) = (Vec::new(), HashSet::new());
    for (_, group) in together {
        let crosses = |one: &Way| stays.iter().any(|other| meet(one, other));
        match group.iter().any(crosses) {
            true => out.extend(group.iter().map(|way| way.0)),
            false => stays.extend(group),
        }
    }
    out
}

#[test]
fn what_would_go_over_others_fades_from_place_to_place() {
    let row = |x: f32, y: f32| Rect::new(x, y, 200., 40.);
    // Two rows trade their places, and a third goes on beside them.
    let all = [
        (1, row(0., 0.), row(0., 100.)),
        (2, row(0., 100.), row(0., 0.)),
        (3, row(300., 0.), row(300., 100.)),
    ];
    // The larger group stays on its way.
    assert_eq!(crossing(&all), HashSet::from([2]));
    let all = [
        (1, row(0., 0.), row(0., 60.)),
        (2, row(0., 60.), row(0., 120.)),
    ];
    assert!(crossing(&all).is_empty());
}

/// What is over the open search at the least.
pub(super) const AIR: f32 = 24.;

/// The room beside the column, where the hours stand.
fn around() -> f32 {
    zephium_ui::parts::found::MARGIN + model::PAD
}

/// The parts of a search that fill `room` across, with the hours beside them.
pub(super) fn breadth(room: Point) -> Breadth {
    // The room is already clear of the edges.
    Breadth::of(room.x - around())
}

/// How wide a form may be in this room.
pub(super) fn clear(room: Point) -> f32 {
    room.x - around()
}

pub(super) fn within(corner: Point, r: Rect) -> Rect {
    r.translated(corner)
}

impl SearchLayer {
    /// How many pages stand there now.
    fn pages_shown(&self, sheet: &Sheet) -> usize {
        if self.now.as_ref().is_some_and(|n| n.more) {
            sheet.pages.len()
        } else {
            let first = sheet.first_pages();
            self.laid
                .fit
                .as_ref()
                .map_or(first, |fit| first.min(fit.pages))
        }
    }

    /// The open search down to its last row, with as much of it as has room in
    /// the window. Beside a page and once more was asked for all of it stands.
    fn fitted(&mut self, beside: bool, cx: &App) -> SheetPlace {
        let mut plan = self.plan(beside, cx);
        let more = self.now.as_ref().is_some_and(|now| now.more);
        if beside || more || self.is_wall() || self.sheet().is_none() {
            return model::sheet(&plan);
        }
        let fit = model::fit(&plan, self.room.y - AIR);
        let had = std::mem::take(&mut self.laid.sides);
        self.laid.sides = had
            .into_iter()
            .zip(&fit.side)
            .map(|((kind, _), rows)| (kind, *rows))
            .filter(|(_, rows)| *rows > 0)
            .collect();
        self.laid.fit = Some(fit);
        self.laid.below = self.below();
        plan = self.plan(beside, cx);
        model::sheet(&plan)
    }

    pub(super) fn below(&self) -> Vec<Below> {
        let Some(now) = &self.now else {
            return Vec::new();
        };
        if !self.picked.is_empty() {
            return self.below_picked();
        }
        if self.has_steps() {
            return self.below_steps();
        }
        let mut out = Vec::new();
        if let Some(sheet) = self.sheet() {
            // What stands beside the pages is only told of with them.
            let beside = |of: &[(Beside, usize)]| of.iter().map(|(_, rows)| rows).sum::<usize>();
            let less = match sheet.first_pages() {
                0 => 0,
                _ => beside(&Beside::all(sheet)) - beside(&self.laid.sides),
            };
            let hidden = sheet.pages.len() - self.pages_shown(sheet) + less;
            if hidden > 0 {
                out.push(Below::More(hidden));
            } else if now.more {
                out.push(Below::Fewer);
            }
        } else if matches!(now.state, State::Failed(_)) && self.wall().is_none() {
            out.push(Below::Again);
        }
        if self.can_compare() {
            out.push(Below::Compare);
        }
        if self.can_note() {
            out.push(Below::Note);
        }
        if self.offers_agent
            && now.state == State::Done
            && self.card().is_some()
            && self.sheet().is_some_and(|sheet| !sheet.pages.is_empty())
        {
            out.push(Below::Agent);
        }
        if !now.looking() && self.engine_page().is_some() {
            out.push(Below::Engine);
        }
        if self.can_deepen() {
            out.push(Below::Deeper);
        }
        out
    }

    /// While some are chosen, only what can be done with them.
    pub(super) fn below_picked(&self) -> Vec<Below> {
        let mut out = vec![Below::Together(self.picked.len())];
        if self.can_note() {
            out.push(Below::Note);
        }
        out.extend([Below::Bookmark, Below::Leave]);
        out
    }

    /// Its pages stand as cards around the thing.
    pub(super) fn in_cards(&self) -> bool {
        self.sheet().is_some_and(|sheet| sheet.thing) && !self.is_beside()
    }

    /// A page lies open beside the list.
    pub(super) fn is_beside(&self) -> bool {
        self.laid.main.is_some() || self.has_wall()
    }

    /// The page beside the list is laid out for its place there, and not made
    /// smaller.
    pub fn seated(&self) -> Option<(CardId, f32)> {
        let (card, _) = self.laid.main?;
        Some((card, self.page_size().x))
    }

    /// The size of a page beside the list, so that both fill the window and
    /// can be read.
    pub(super) fn page_size(&self) -> Point {
        let (around, room) = (around() + self.laid.slim + model::BESIDE, self.room);
        let zoom = (room.x / (around + PAGE)).clamp(0.8, 1.);
        let air = f32::from(zephium_ui::tokens::space::s24());
        Point::new(
            (room.x / zoom - around).max(PAGE_HIGH.0),
            ((room.y - air) / zoom - OVER).clamp(PAGE_HIGH.0, PAGE_HIGH.1),
        )
    }

    /// Pictures are what is searched for.
    fn is_wall(&self) -> bool {
        let now = self.now.as_ref();
        now.is_some_and(|now| now.row.search.mode == Mode::Pictures)
    }

    /// Decides which pictures get a place: those that are there or coming.
    fn keep_places(&mut self) {
        let Some(sheet) = self.sheet().cloned() else {
            self.laid.band.clear();
            self.laid.order.clear();
            self.laid.kept.clear();
            return;
        };
        let late = self.is_late();
        let places = self.settle(&sheet, &self.laid.order, self.is_wall(), late);
        let awaits = |p: &zephium_search::Picture| self.reads.awaits(&p.url);
        let shots = sheet.shots.iter().map(|s| &s.picture);
        let pages = sheet.pages.iter().filter_map(|p| p.picture.as_ref());
        let clips = sheet.clips.iter().filter_map(|c| c.picture.as_ref());
        let all = shots.chain(pages).chain(clips).filter(|p| awaits(p));
        let kept = all.map(|p| p.url.clone()).collect();
        self.laid.awaited = places.awaited;
        self.laid.order = places.order;
        self.laid.band = places.band;
        self.laid.kept = kept;
    }

    /// Pictures that say only now how they are shaped come too late. Their
    /// place would move what is read already.
    pub(super) fn is_late(&mut self) -> bool {
        let Some(now) = &self.now else { return false };
        let other = self.other_at().map(|i| row_key(&self.trail[i]));
        let of = row_key(&now.row) ^ other.unwrap_or_default().rotate_left(3);
        let since = self.laid.since.filter(|(there, _)| *there == of);
        let since = since.unwrap_or_else(|| (of, Instant::now()));
        self.laid.since = Some(since);
        since.1.elapsed() >= zephium_ui::motion::SHAPES
    }

    /// Those that are there or coming, where they stood before.
    pub(super) fn settle(
        &self,
        sheet: &Sheet,
        stands: &[(Url, f32)],
        is_wall: bool,
        late: bool,
    ) -> Places {
        let awaits = |p: &zephium_search::Picture| self.reads.awaits(&p.url);
        let band = (0..sheet.shots.len()).filter(|i| awaits(&sheet.shots[*i].picture));
        let mut band: Vec<usize> = band.collect();
        let stood = |i: &usize| {
            let url = &sheet.shots[*i].picture.url;
            stands.iter().position(|(u, _)| u == url)
        };
        let told = |i: &usize| {
            let picture = &sheet.shots[*i].picture;
            picture.width.is_some() || self.reads.still(&picture.url).is_some()
        };
        let mut awaited = false;
        if is_wall || !sheet.thing {
            // Each finds its place when it comes.
        } else if band.iter().any(|i| stood(i).is_some()) {
            // Where they stand is decided, and one that comes later is not
            // pressed between them.
            band.retain(|i| stood(i).is_some());
        } else {
            awaited = !late && !band.iter().all(told);
            band.retain(|i| !awaited && told(i));
        }
        band.sort_by_key(|i| stood(i).unwrap_or(usize::MAX));
        let shape = |i: &usize| {
            let picture = &sheet.shots[*i].picture;
            match (stood(i), picture.width, picture.height) {
                (Some(at), ..) => stands[at].1,
                (_, Some(w), Some(h)) if w > 0 && h > 0 => w as f32 / h as f32,
                // One that is there tells it itself. An engine's own small
                // pictures are square.
                _ => self
                    .reads
                    .still(&picture.url)
                    .map_or(1., |image| crate::media::aspect(&image)),
            }
        };
        let order = band
            .iter()
            .map(|i| (sheet.shots[*i].picture.url.clone(), shape(i)))
            .collect();
        Places {
            band,
            order,
            awaited,
        }
    }

    /// The picture at `url` does not come. Another one takes its place in the
    /// band, where there is another. Its place closes only while nobody has
    /// begun to look around.
    pub(super) fn lacks(&mut self, url: &Url, cx: &mut Context<Self>) {
        self.walls.lacks(url);
        if self.laid.awaited {
            return self.lay(cx);
        }
        if self.laid.form.is_some() {
            if self.now.as_ref().is_some_and(|now| !now.touched) {
                self.lay(cx);
            }
            return cx.notify();
        }
        if let Some(halves) = &mut self.laid.halves {
            let mut is_seen = false;
            for order in &mut halves.order {
                let before = order.len();
                order.retain(|(there, _)| there != url);
                is_seen |= order.len() < before;
            }
            if is_seen {
                self.lay(cx);
            }
            return;
        }
        let Some(sheet) = self.sheet().cloned() else {
            return;
        };
        let is = |i: &usize| sheet.shots[*i].picture.url == *url;
        let shown = self.laid.open.as_ref().map_or(0, |(_, p)| p.shots.len());
        if let Some(at) = self.laid.band.iter().position(is) {
            let spare = self.laid.band.len() > shown.max(at + 1);
            if at >= shown || spare {
                // The next one behind the row stands in.
                let last = if at < shown { shown } else { at };
                self.laid.band.swap(at, last);
                self.laid.band.remove(last);
                let (other, _) = self.laid.order.remove(last);
                if let Some((stood, _)) = self.laid.order.get_mut(at).filter(|_| at < last) {
                    *stood = other;
                }
                self.laid.kept.remove(url);
                self.name_spots();
                cx.notify();
                return;
            }
        }
        if self.laid.kept.contains(url) && self.now.as_ref().is_some_and(|now| !now.touched) {
            if let Some(at) = self.laid.band.iter().position(is) {
                if self.is_wall() {
                    self.close(at);
                } else {
                    self.laid.order.remove(at);
                }
            }
            self.lay(cx);
        }
        cx.notify();
    }

    /// The others in its row share the place of a picture that does not come,
    /// so the row is as high and as wide as it was and nothing under it moves.
    fn close(&mut self, at: usize) {
        let Some((_, place)) = &self.laid.open else {
            return;
        };
        let Some(lost) = place.shots.get(at).copied() else {
            return;
        };
        let row = |r: &Rect| r.origin.y == lost.origin.y;
        let ends = place.shots.iter().filter(|r| row(r)).map(|r| r.end().x);
        if ends.fold(0., f32::max) < self.breadth.whole - 1. {
            return;
        }
        let others = || (0..place.shots.len()).filter(|i| *i != at && row(&place.shots[*i]));
        let wide: f32 = others().map(|i| place.shots[i].size.x).sum();
        for i in others() {
            self.laid.order[i].1 *= (wide + lost.size.x + model::NEAR) / wide;
        }
    }

    fn plan(&self, beside: bool, cx: &App) -> SheetPlan {
        let (one, still) = (Scale(1.), Shelf::default());
        let Breadth {
            whole, list, side, ..
        } = self.breadth;
        let mut plan = SheetPlan {
            breadth: self.breadth,
            name: self
                .head(still, one)
                .map_or(0., |head| head.height(whole, cx)),
            foot: self
                .laid
                .below
                .iter()
                .map(|below| self.foot(*below, still, one).width(cx))
                .collect(),
            ..SheetPlan::default()
        };
        if beside {
            plan.beside = self.page_size();
        }
        let Some(sheet) = self.sheet() else {
            return plan;
        };
        let told = if beside { model::SLIM } else { list };
        let known = match self.breadth.known() {
            _ if beside => told,
            known => known.unwrap_or(whole),
        };
        if let Some(weather) = &sheet.weather {
            plan.course = self.course(one).map_or(0., |_| Course::HEIGHT);
            plan.days = Group {
                rows: vec![Span::HEIGHT; weather.days.len()],
                ..Group::default()
            };
            plan.short = true;
            if let Some(head) = self.head(still, one).filter(|_| !beside) {
                let marks = self.marks(one).into_iter();
                plan.marks = marks.map(|mark| mark.width(cx)).collect();
                plan.level = head.level(cx) - Mark::HEIGHT / 2. - 4.;
                plan.named = head.answered(cx).max(width(&sheet.name, text::title(), cx));
            }
        }
        if let Some(others) = sheet.meets.len().checked_sub(1) {
            plan.course = Versus::height();
            plan.days = Group {
                rows: vec![VersusRow::HEIGHT; others.min(MEETS)],
                ..Group::default()
            };
        }
        plan.words = self.told(one).map_or(0., |words| words.height(told, cx));
        plan.facts = self.facts(one).map_or(0., |facts| {
            let wide = if facts.rows { known } else { whole };
            facts.height(wide, cx)
        });
        plan.shots = self.laid.order.iter().map(|(_, shape)| *shape).collect();
        let large = |i: &&usize| sheet.shots.get(**i).is_some_and(|s| !s.is_small());
        plan.large = self.laid.band.iter().take_while(large).count();
        plan.wall = self.is_wall();
        plan.awaited = self.laid.awaited;
        plan.low = self.laid.fit.as_ref().map_or(0., |fit| fit.low);
        plan.own = sheet.official;
        let way = |j| self.way(j, still, one).width(cx);
        let steps = self.steps_way(still, one).map(|way| way.width(cx));
        plan.jumps = steps
            .into_iter()
            .chain(sheet.jumps.iter().map(way))
            .collect();
        let missing = sheet
            .wants_town
            .then(|| Self::missing(still, one).width(cx));
        plan.jumps.extend(missing);
        plan.all_jumps = self.now.as_ref().is_some_and(|now| now.ways);
        plan.rest = Self::rest(8, still, one).width(cx);
        let shown = &sheet.pages[..self.pages_shown(sheet)];
        // Beside an open page there is only room for a list.
        if sheet.thing && !beside {
            let own = self.own_way(sheet, still, one);
            let first = sheet.first_pages().saturating_sub(sheet.apart());
            let (across, wide) = self.breadth.cards(first);
            // The way to its own page and the one that tells what it is stand
            // over the cards.
            let over = usize::from(own.is_some()) + usize::from(sheet.tells);
            let (over, cards) = shown.split_at(over.min(shown.len()));
            let tells = |(i, page): (usize, &zephium_search::Page)| match self.tells(sheet, i) {
                true => self.teller(page, None, still, one).height(list, cx),
                false => 0.,
            };
            plan.pages = over.iter().enumerate().map(tells).collect();
            let card = |page| self.page_card(page, None, still, one);
            for row in cards.chunks(across) {
                let row: Vec<PageCard> = row.iter().map(card).collect();
                let high = PageCard::row(&row, wide, cx);
                plan.pages.extend(row.iter().map(|_| high));
            }
            plan.cards = Some(Cards {
                first,
                own: own.map_or(0., |way| way.width(cx)),
                tells: sheet.tells,
            });
            let mark = |m: Mark| m.width(cx);
            plan.marks = self.marks(one).into_iter().map(mark).collect();
            // It may still come.
            let icon = if sheet.official { 60. } else { 0. };
            plan.named = icon + width(&sheet.name, text::display(), cx);
        } else {
            let row = |(i, page): (usize, &zephium_search::Page)| {
                let picture = self.picture(page.picture.as_ref());
                let row = self.page_row(i, page, None, picture, still, one);
                row.height(list, cx)
            };
            plan.pages = shown.iter().enumerate().map(row).collect();
        }
        // Films the engine put first stand over the pages, in all the width.
        let films_lead = sheet.films_lead && !beside && !self.is_wall();
        // Where there is no column beside the pages, and under a thing, films
        // stand beside each other.
        let under_thing = plan.cards.is_some();
        let films_across = films_lead || under_thing || beside || self.breadth.is_one();
        let columns = self.laid.sides.iter();
        let columns = columns.filter(|(kind, _)| !(films_across && *kind == Beside::Clips));
        let side = match plan.cards {
            Some(_) => self.breadth.column(columns.count()),
            None => side,
        };
        let film = if !films_across {
            side.min(model::WATCH)
        } else if films_lead || under_thing {
            model::watched(whole).1
        } else {
            model::watched(if beside { model::SLIM } else { list }).1
        };
        plan.side = self
            .laid
            .sides
            .iter()
            .map(|(kind, count)| Group {
                across: *kind == Beside::Clips && films_across,
                leads: *kind == Beside::Clips && films_lead,
                cards: *kind == Beside::Clips,
                rows: (0..*count)
                    .filter_map(|i| match kind {
                        Beside::Clips => {
                            let clip = sheet.clips.get(i)?;
                            let card = self.clip_card(clip, Still::None, still, one);
                            Some(card.height(film, cx))
                        }
                        Beside::Added(_) => {
                            let it = sheet.brought.get(i)?;
                            let picture = self.picture(it.page.picture.as_ref());
                            Some(Self::added_row(it, picture, still, one).height(side, cx))
                        }
                        Beside::Wares => {
                            let ware = sheet.wares.get(i)?;
                            let picture = self.picture(ware.picture.as_ref());
                            Some(Self::ware_row(ware, picture, still, one).height(side, cx))
                        }
                        Beside::Voices | Beside::About | Beside::Near => {
                            let row = Self::voice_row(kind.pages(sheet)?.get(i)?, still, one);
                            Some(row.height(side, cx))
                        }
                        _ => Some(Self::short(sheet, *kind, i, still, one)?.height(side, cx)),
                    })
                    .collect(),
            })
            .collect();
        plan
    }

    /// The words of the search that others lie under.
    pub(super) fn query_of(&self, first: usize) -> Option<&str> {
        let row = match self.trail.get(first) {
            Some(row) => row,
            None => &self.now.as_ref()?.row,
        };
        Some(&row.search.query)
    }

    /// Every search in the order it lies in, each with the first one about
    /// the same thing. The open one is numbered after the trail.
    fn in_order(&self) -> Vec<(usize, Option<usize>)> {
        let open = self.trail.len();
        let mut all: Vec<(i64, usize, &Row)> = self
            .trail
            .iter()
            .enumerate()
            .map(|(i, row)| (row.time, i, row))
            .collect();
        if let Some(now) = &self.now {
            all.push((now.row.time, open, &now.row));
        }
        all.sort_by_key(|(time, i, _)| (*time, *i));
        let run = |i: usize| i == open && self.now.as_ref().is_some_and(|n| n.run);
        let mut groups: Vec<(&Row, Vec<usize>)> = Vec::new();
        for (_, i, row) in all {
            let kin = groups.iter_mut().find(|(first, _)| {
                !run(i)
                    && first.search.mode == row.search.mode
                    && zephium_search::alike(&first.search.query, &row.search.query)
            });
            match kin {
                Some((_, rows)) => rows.push(i),
                None => groups.push((row, vec![i])),
            }
        }
        groups
            .into_iter()
            .flat_map(|(_, rows)| {
                let first = rows[0];
                rows.into_iter()
                    .map(move |i| (i, (i != first).then_some(first)))
            })
            .collect()
    }

    /// Lays everything out for what is known now. Whatever was there before
    /// and stands elsewhere slides.
    pub(super) fn lay(&mut self, cx: &mut Context<Self>) {
        let before = self.here();
        self.lay_from(before, cx);
    }

    /// The page that lies beside what is open, and the result that leads to it.
    fn page_beside(&self) -> Option<(CardId, u64)> {
        let now = self.now.as_ref()?;
        if self.breadth.is_one() || self.both().is_some() || self.has_steps() {
            return None;
        }
        let pages = || self.opened_from(&now.row).filter(|p| !p.placed);
        let front = pages().find(|p| Some(p.card) == self.front);
        let page = match self.has_wall() {
            // It lies under the one that was opened last, or over all of them.
            true => front.filter(|_| !self.walls.is_front())?,
            false => front.or_else(|| pages().next())?,
        };
        Some((page.card, page.key))
    }

    pub(super) fn lay_from(&mut self, before: HashMap<u64, Rect>, cx: &mut Context<Self>) {
        let open_at = self.trail.len();
        let today = rows::today();
        let width = self.breadth.whole;
        let main = self.page_beside();
        let stood = self.laid.main;
        let is_new = |(card, _): &(CardId, u64)| stood.is_none_or(|(old, _)| old != *card);
        let comes = main.filter(is_new);
        let comes = comes.and_then(|(card, key)| Some((card, self.slot_of(key)?)));
        let was = self.leave_form();
        // An answer stands alone until its pages are asked for.
        let more = self.now.as_ref().is_some_and(|n| n.more);
        let sheet = self.sheet().filter(|s| more || s.first_pages() > 0);
        self.laid.sides = sheet.map_or_else(Vec::new, |sheet| Beside::all(sheet));
        self.laid.fit = None;
        let is_both = self.both().is_some();
        let has_steps = self.has_steps();
        if is_both {
            self.laid.sides.clear();
            self.laid.band.clear();
            self.laid.order.clear();
            self.laid.below = self.below_both();
        } else if has_steps {
            self.laid.halves = None;
            self.laid.sides.clear();
            self.laid.below = self.below();
            self.laid.awaited = !self.is_late() && self.awaits_steps();
        } else {
            self.laid.halves = None;
            self.laid.below = self.below();
            self.keep_places();
        }
        self.laid.main = main;
        let main = main.map(|(card, _)| card);
        let mut place = match is_both {
            true => self.lay_both(cx),
            false if self.now.is_none() => None,
            false if has_steps => self.lay_steps(cx),
            false => match self.lay_form(main.is_some() || self.has_wall(), cx) {
                Some(place) => Some(place),
                None => {
                    self.laid.slim = model::SLIM;
                    Some(self.fitted(main.is_some(), cx))
                }
            },
        };
        let open = self.now.iter().map(|now| &now.row);
        let open = open.chain(self.other_at().and_then(|i| self.trail.get(i)));
        let note = open.clone().find_map(|row| self.note_of(row));
        let pages = open.flat_map(|row| self.opened_from(row));
        let pages = pages.filter(|p| !p.placed).map(|p| p.card);
        let others: Vec<CardId> = pages.filter(|c| Some(*c) != main).collect();
        // The other pages lie under it, small.
        let under = place.as_mut().map_or(Point::default(), |place| {
            let under = match place.beside.size.y > 0. {
                true => Point::new(place.beside.origin.x, place.beside.end().y + 2. * SEAT_GAP),
                false => Point::new(0., place.size.y + 2. * SEAT_GAP),
            };
            let high = match note {
                Some(_) => OPEN_NOTE.y,
                None if others.is_empty() => return under,
                None => SEAT.y,
            };
            place.size.y = place.size.y.max(under.y + high);
            under
        });

        // What was only looked at on an earlier day shares one line. What
        // was opened then still lies there.
        let mut order = self.in_order();
        order.retain(|(i, _)| !self.is_told_of(*i));
        for (i, first) in &mut order {
            // It lies under nothing that is told of elsewhere.
            if first.is_some_and(|first| self.is_told_of(first)) || self.twin(*i).is_some() {
                *first = None;
            }
        }
        let old = |i: usize| {
            self.trail
                .get(i)
                .is_some_and(|row| row.is_before(today) && !self.has_opened(row))
        };
        let hidden: HashSet<usize> = order
            .iter()
            .filter(|(i, _)| {
                // Nothing that something newer lies under.
                old(*i)
                    && order
                        .iter()
                        .all(|(other, first)| *first != Some(*i) || old(*other))
            })
            .map(|(i, _)| *i)
            .collect();
        let count = hidden.len();
        let shown: Vec<(usize, Option<usize>)> = order
            .into_iter()
            .filter(|(i, _)| self.earlier || !hidden.contains(i))
            .collect();
        let mut lines = Vec::new();
        if count > 0 {
            lines.push(Line {
                height: EARLIER,
                open: false,
                follows: false,
            });
        }
        for &(i, follows) in &shown {
            let height = if i == open_at {
                place.as_ref().map_or(0., |p| p.size.y)
            } else {
                self.strip(i, follows, Scale(1.))
                    .map_or(0., |strip| strip.height())
            };
            lines.push(Line {
                height,
                open: i == open_at,
                follows: follows.is_some(),
            });
        }
        let taken: Vec<Rect> = self
            .taken
            .iter()
            .map(|r| r.translated(Point::default() - self.origin))
            .collect();
        let mut tops = model::stack(&lines, width, &taken).into_iter();
        self.laid.earlier = (count > 0).then(|| {
            let top = tops.next().unwrap_or_default();
            (Rect::new(-model::PAD, top, 320., EARLIER), count)
        });
        self.laid.folded.clear();
        self.laid.tucked.clear();
        self.laid.noted.clear();
        self.laid.open = None;
        self.laid.seats.clear();
        let mut heights = lines[usize::from(count > 0)..].iter().map(|l| l.height);
        for (i, follows) in shown {
            let top = tops.next().unwrap_or_default();
            let height = heights.next().unwrap_or_default();
            if i == open_at {
                if let Some(place) = place.clone() {
                    self.laid.open = Some((Point::new(0., top), place));
                }
                continue;
            }
            let rect = Rect::new(-model::PAD, top, width + 2. * model::PAD, height);
            let twin = self.twin(i);
            let rows = || {
                let rows = [Some(i), twin].into_iter().flatten();
                rows.map(|i| &self.trail[i])
            };
            let left = self.strip(i, follows, Scale(1.));
            let left = rect.origin.x + left.map_or(0., |strip| strip.pages(cx));
            let y = top + (height - THUMB.y) / 2.;
            let pages = rows().flat_map(|row| self.opened_from(row));
            let pages = pages.filter(|p| !p.placed).enumerate().map(|(n, page)| {
                let x = left + (THUMB.x + THUMB_GAP) * n.min(SEATS - 1) as f32;
                (page.card, Rect::new(x, y, THUMB.x, THUMB.y))
            });
            let pages: Vec<(CardId, Rect)> = pages.collect();
            // A note is told of in words.
            let note = rows().find_map(|row| self.note_of(row));
            let note = note.map(|card| (card, Rect::new(left, y, THUMB.x, THUMB.y)));
            self.laid.tucked.extend(pages.iter().map(|(card, _)| *card));
            self.laid.noted.extend(note.iter().map(|(card, _)| *card));
            self.laid.seats.extend(note);
            self.laid.seats.extend(pages);
            self.laid.folded.push(Folded {
                at: i,
                follows,
                twin,
                rect,
            });
        }
        if let Some((corner, place)) = &self.laid.open {
            let main = main.map(|main| (main, within(*corner, place.beside)));
            let first = note.map_or(under.x, |_| under.x + OPEN_NOTE.x + 2. * SEAT_GAP);
            let note = note.map(|card| {
                let at = Rect::new(under.x, under.y, OPEN_NOTE.x, OPEN_NOTE.y);
                (card, within(*corner, at))
            });
            let small = others.into_iter().enumerate().map(|(n, card)| {
                let x = first + (SEAT.x + SEAT_GAP) * n as f32;
                (card, within(*corner, Rect::new(x, under.y, SEAT.x, SEAT.y)))
            });
            let seats = main.into_iter().chain(note).chain(small);
            self.laid.seats.extend(seats);
        }
        self.seat_searches();
        let at = |r: &Rect| r.end().y;
        self.laid.height = self
            .laid
            .folded
            .iter()
            .map(|f| at(&f.rect))
            .chain(
                self.laid
                    .open
                    .iter()
                    .map(|(corner, place)| corner.y + place.size.y),
            )
            .chain(self.laid.earlier.iter().map(|(r, _)| at(r)))
            .fold(0., f32::max);
        self.name_spots();
        self.arrange_wall(cx);
        let is_same = was.is_some() && self.laid.form.is_some();
        self.set_off(before, was, cx);
        if main.is_some() {
            self.laid.goes = None;
        }
        if comes.is_some() {
            self.laid.grows = comes;
        }
        let closes = main.is_none() && is_same && !self.walls.is_front();
        if let Some((card, key)) = stood.filter(|_| closes) {
            self.laid.is_back = true;
            let from = self.canvas.read(cx).shown(crate::shell::canvas_id(card));
            let ways = from.zip(self.slot_of(key));
            self.laid.goes = ways.map(|(from, to)| Goes {
                from,
                to,
                seen: self.page_seen.take(),
            });
        }
        cx.emit(LaidOut);
        cx.notify();
    }

    /// The cards of the searches lie where their lines are.
    fn seat_searches(&mut self) {
        let folded = self.laid.folded.iter().flat_map(|f| {
            let rows = [Some(f.at), f.twin].into_iter().flatten();
            rows.map(|i| (&self.trail[i], f.rect))
        });
        let other = self.other_at().map(|i| &self.trail[i]);
        let open = self.laid.open.iter().zip(&self.now);
        let open = open.flat_map(|((corner, place), now)| {
            let all = Rect::new(0., 0., place.size.x, place.size.y);
            let all = within(*corner, all);
            let rows = std::iter::once(&now.row).chain(other);
            rows.map(move |row| (row, all))
        });
        let shown: Vec<(CardId, Rect)> = folded
            .chain(open)
            .flat_map(|(row, r)| row.cards.iter().map(move |card| (*card, r)))
            .collect();
        let line = self.laid.earlier.map(|(r, _)| r).into_iter();
        let hidden = line.flat_map(|r| {
            let cards = self.trail.iter().flat_map(|row| &row.cards);
            let there = |card: &CardId| shown.iter().any(|(c, _)| c == card);
            let away = cards.filter(move |c| !there(c));
            away.map(move |c| (*c, r)).collect::<Vec<_>>()
        });
        let hidden: Vec<(CardId, Rect)> = hidden.collect();
        self.laid.seats.extend(shown);
        self.laid.seats.extend(hidden);
    }

    /// How much room `many` pages take in the line of a folded search.
    pub(super) fn thumbs(many: usize) -> f32 {
        match many.min(SEATS) {
            0 => 0.,
            many => many as f32 * (THUMB.x + THUMB_GAP) - THUMB_GAP,
        }
    }

    /// What lies in a folded search and is drawn with it.
    pub(in crate::shell) fn tucked(&self) -> impl Iterator<Item = CardId> + '_ {
        self.laid.tucked.iter().chain(&self.laid.noted).copied()
    }

    /// Where the ground of the canvas is plain, so that nothing stands between
    /// the letters.
    pub(in crate::shell) fn clearing(&self) -> Option<Rect> {
        let width = self.breadth.whole;
        let margin = around();
        let all = Rect::new(-margin, 0., margin + width + model::PAD, self.laid.height);
        self.is_shown()
            .then(|| self.world(all.expand(Point::new(CLEAR, CLEAR))))
    }

    /// Where each search and each page opened from one is on the canvas.
    pub(in crate::shell) fn seats(&self) -> Vec<(CardId, Rect)> {
        self.laid
            .seats
            .iter()
            .map(|(card, r)| (*card, self.world(*r)))
            .collect()
    }

    fn name_spots(&mut self) {
        let mut out: Vec<(Spot, u64, Rect)> = Vec::new();
        // Two searches number what they found alike.
        let open = self.now.as_ref().map_or(0, |now| row_key(&now.row));
        let salted =
            |kind: &str, id: &str| open.rotate_left(21) ^ key(kind) ^ key(id).rotate_left(7);
        if let Some((rect, _)) = self.laid.earlier {
            out.push((Spot::Past(self.trail.len()), key("earlier"), rect));
        }
        for folded in &self.laid.folded {
            let row = &self.trail[folded.at];
            out.push((Spot::Past(folded.at), row_key(row), folded.rect));
        }
        if let (Some((corner, place)), Some(_)) = (&self.laid.open, self.both()) {
            let all = self.name_both().into_iter();
            out.extend(all.map(|(spot, id, r)| (spot, id, within(*corner, r))));
            for (i, (below, r)) in self.laid.below.iter().zip(&place.foot).enumerate() {
                let id = salted("foot", below.key());
                out.push((Spot::Foot(i), id, within(*corner, *r)));
            }
        } else if let (Some((corner, place)), true) = (&self.laid.open, self.has_steps()) {
            out.extend(self.name_steps(*corner, place));
            for (i, (below, r)) in self.laid.below.iter().zip(&place.foot).enumerate() {
                let id = salted("foot", below.key());
                out.push((Spot::Foot(i), id, within(*corner, *r)));
            }
        } else if let (Some((corner, _)), Some(now), Some(_)) =
            (&self.laid.open, &self.now, &self.laid.form)
        {
            out.push((
                Spot::Name,
                row_key(&now.row),
                within(*corner, self.form_name()),
            ));
            let sheet = &now.row.sheet;
            for (spot, r) in self.name_form(*corner) {
                let id = match spot {
                    Spot::Page(i) => salted("page", &sheet.pages[i].id),
                    Spot::Shot(n) => salted("shot", &sheet.shots[self.laid.band[n]].id),
                    Spot::Jump(i) => salted("jump", &sheet.jumps[i].id),
                    Spot::Side(g, i) => {
                        let kind = self.laid.sides[g].0;
                        salted(kind.name(), kind.id(sheet, i))
                    }
                    Spot::Mark(i) => salted("mark", &i.to_string()),
                    Spot::Meet(i) => salted("meet", &i.to_string()),
                    Spot::Cast(i) => salted("cast", &i.to_string()),
                    Spot::Turn(i) => salted("turn", &i.to_string()),
                    Spot::Grow(i) => salted("grow", &i.to_string()),
                    Spot::Foot(i) => salted("foot", self.laid.below[i].key()),
                    Spot::Steps => salted("steps", ""),
                    Spot::Own => salted("own", ""),
                    _ => continue,
                };
                out.push((spot, id, r));
            }
        } else if let (Some((corner, place)), Some(now)) = (&self.laid.open, &self.now) {
            let here = |r: &Rect| within(*corner, *r);
            let sheet = &now.row.sheet;
            out.push((Spot::Name, row_key(&now.row), here(&place.name)));
            for ((n, &i), r) in self.laid.band.iter().enumerate().zip(&place.shots) {
                out.push((Spot::Shot(n), salted("shot", &sheet.shots[i].id), here(r)));
            }
            for (i, (page, r)) in sheet.pages.iter().zip(&place.pages).enumerate() {
                out.push((Spot::Page(i), salted("page", &page.id), here(r)));
            }
            let leads = self.steps_way(Shelf::default(), Scale(1.)).is_some();
            if let Some(r) = place.jumps.first().filter(|_| leads) {
                out.push((Spot::Steps, salted("steps", ""), here(r)));
            }
            let jumps = place.jumps.iter().skip(usize::from(leads));
            for (i, (jump, r)) in sheet.jumps.iter().zip(jumps).enumerate() {
                out.push((Spot::Jump(i), salted("jump", &jump.id), here(r)));
            }
            if let Some(r) = &place.rest {
                out.push((Spot::Rest, salted("rest", ""), here(r)));
            }
            for (i, (figure, r)) in sheet.figures.iter().zip(&place.marks).enumerate() {
                let id = figure.of.as_ref().map(url::Url::as_str);
                if let Some(id) = id.or(figure.ask.as_deref()) {
                    out.push((Spot::Mark(i), salted("mark", id), here(r)));
                }
            }
            if sheet.wants_town
                && let Some(r) = place.jumps.last()
            {
                out.push((Spot::Missing, salted("missing", ""), here(r)));
            }
            let meets = std::iter::once(&place.course).chain(&place.days.1);
            for (i, (_, r)) in sheet.meets.iter().zip(meets).enumerate() {
                out.push((Spot::Meet(i), salted("meet", &i.to_string()), here(r)));
            }
            // One whose hours are not known has nothing more to show.
            let days = place.days.1.iter().enumerate();
            for (i, r) in days.filter(|(i, _)| self.has_course(*i)) {
                out.push((Spot::Day(i), salted("day", &i.to_string()), here(r)));
            }
            for (g, ((kind, _), (_, rows))) in self.laid.sides.iter().zip(&place.side).enumerate() {
                for (i, r) in rows.iter().enumerate() {
                    let id = kind.id(sheet, i);
                    out.push((Spot::Side(g, i), salted(kind.name(), id), here(r)));
                }
            }
            for (i, (below, r)) in self.laid.below.iter().zip(&place.foot).enumerate() {
                out.push((Spot::Foot(i), salted("foot", below.key()), here(r)));
            }
        }
        self.laid.spots = out.into();
    }

    pub(in crate::shell) fn here(&self) -> HashMap<u64, Rect> {
        let spots = self.laid.spots.iter().map(|(_, id, rect)| (*id, *rect));
        let told = self.told_places();
        let all = spots.chain(told);
        all.map(|(id, rect)| (id, self.gliding(id, rect))).collect()
    }

    /// The page that sets out from what was pressed for it, once.
    pub(in crate::shell) fn take_growing(&mut self) -> Option<(CardId, Rect)> {
        self.laid.grows.take()
    }

    /// The page beside it was closed, told once.
    pub(in crate::shell) fn take_back(&mut self) -> bool {
        std::mem::take(&mut self.laid.is_back)
    }

    /// Where the words of the form stand, from the column's corner.
    fn told_places(&self) -> Vec<(u64, Rect)> {
        let formed = self.laid.open.as_ref().zip(self.laid.form.as_ref());
        formed.map_or_else(Vec::new, |((corner, _), formed)| {
            self.told_in(formed, *corner)
        })
    }

    fn told_in(&self, formed: &super::form::Formed, corner: Point) -> Vec<(u64, Rect)> {
        let all = self.told_of(formed, corner).into_iter();
        all.map(|(id, _, at)| (id, at)).collect()
    }

    /// The words of a form, what each goes by and where it stands.
    pub(super) fn told_of(
        &self,
        formed: &super::form::Formed,
        corner: Point,
    ) -> Vec<(u64, super::form::Told, Rect)> {
        let Some(now) = &self.now else {
            return Vec::new();
        };
        let of = row_key(&now.row);
        let told = formed.told.iter();
        told.map(|(told, at)| (told_key(of, *told), *told, within(corner, *at)))
            .collect()
    }

    /// Lets what stood here before stand here again, or takes it back.
    pub(super) fn turn_to(&mut self, was: &mut Was) {
        if let Some(form) = &mut self.laid.form {
            std::mem::swap(form, &mut was.form);
        }
        std::mem::swap(&mut self.laid.sides, &mut was.sides);
        std::mem::swap(&mut self.laid.below, &mut was.below);
        std::mem::swap(&mut self.laid.band, &mut was.band);
    }

    /// What is drawn there is as large as its place.
    pub(super) fn fills(&self, spot: Spot) -> bool {
        let Some(formed) = &self.laid.form else {
            // A line of the column grows and shrinks with it.
            return true;
        };
        let mut spots = formed.spots.iter();
        let is_solid = |view: &super::form::View| {
            matches!(view, super::form::View::Large | super::form::View::Shot)
        };
        match spots.find(|(own, ..)| *own == spot) {
            Some((.., view)) => is_solid(view),
            None => true,
        }
    }

    /// Takes the form out, so that it can still be drawn while it leaves.
    fn leave_form(&mut self) -> Option<Was> {
        let (form, sheet) = (self.laid.form.take()?, self.laid.drawn.take()?);
        let (corner, _) = self.laid.open.as_ref()?;
        Some(Was {
            sheet,
            form,
            corner: *corner,
            sides: std::mem::take(&mut self.laid.sides),
            below: std::mem::take(&mut self.laid.below),
            band: self.laid.band.clone(),
            spots: self.laid.spots.clone(),
            leaves: HashMap::new(),
            comes: HashSet::new(),
            folds: false,
        })
    }

    /// Everything goes from where it was `before` to where it stands now.
    fn set_off(&mut self, mut before: HashMap<u64, Rect>, was: Option<Was>, cx: &App) {
        let last = self.laid.glide.take();
        let takes = self.canvas.read(cx).slides_for();
        if cx.look().reduce_motion || takes.is_zero() {
            return;
        }
        let mut last = last.filter(|last| last.passed() < 1.);
        let slim = self.laid.form.as_ref().map(|formed| formed.frame.slim);
        let first = |last: &Glide| Some(last.was.as_ref()?.form.frame.slim);
        // It is laid out once more on its way: that way goes on.
        if let Some(mut last) =
            last.take_if(|last| slim.is_some() && first(last) == slim.map(|s| !s))
            && let Some(was) = last.was.take()
        {
            last.was = self.set_apart(*was, cx).map(Box::new);
            self.laid.glide = Some(last);
            return;
        }
        let was = was.and_then(|was| self.set_apart(was, cx));
        let mut at = clock::now();
        if let Some(was) = &was {
            // Turned round, it goes back the way it came.
            if let Some(last) = last.filter(|last| {
                was.form.frame.slim != slim.unwrap_or_default() && first(last) == slim
            }) {
                before.extend(was.spots.iter().map(|(_, id, rect)| (*id, *rect)));
                before.extend(self.told_in(&was.form, was.corner));
                let gone = takes.mul_f32(when_settled(1. - last.passed()));
                at = at.checked_sub(gone).unwrap_or(at);
            }
            // What comes in where it stays has no way to go.
            before.retain(|id, _| {
                !was.comes.contains(id) || matches!(was.leaves.get(id), Some(Some(_)))
            });
        }
        let there = self.laid.spots.iter().map(|(_, id, rect)| (*id, *rect));
        let mut there = there.chain(self.told_places());
        if was.is_some() || there.any(|(id, to)| before.get(&id).is_some_and(|from| *from != to)) {
            self.laid.glide = Some(Glide {
                at,
                takes,
                from: before,
                was: was.map(Box::new),
            });
        }
    }

    /// What of the old form leaves, and what of the new one comes in. None
    /// where all of it only moves.
    fn set_apart(&self, mut was: Was, cx: &App) -> Option<Was> {
        let (formed, now) = (self.laid.form.as_ref()?, self.now.as_ref()?);
        let (corner, _) = self.laid.open.as_ref()?;
        let sheet = &now.row.sheet;
        if !Arc::ptr_eq(sheet, &was.sheet) {
            return None;
        }
        let of = row_key(&now.row);
        let new = self.faces(formed, *corner, sheet, &self.laid.spots, of, cx);
        let old = self.faces(&was.form, was.corner, sheet, &was.spots, of, cx);
        let folds = was.form.frame.slim != formed.frame.slim;
        was.folds = folds;
        was.leaves.clear();
        was.comes.clear();
        let both = new.iter().filter(|_| !folds);
        let both = both.filter_map(|(id, one)| Some((*id, old.get(id)?.at, one.at)));
        let crossing = crossing(&both.collect::<Vec<_>>());
        for (id, one) in &new {
            let Some(before) = old.get(id) else {
                was.comes.insert(*id);
                continue;
            };
            let to = match folds && !(before.own && one.own) {
                // A straight way there would lead over the thing.
                true => None,
                // Nor may it lead over what goes elsewhere.
                false if crossing.contains(id) => None,
                false if before.face == one.face => continue,
                false => Some(one.at),
            };
            was.leaves.insert(*id, to);
            was.comes.insert(*id);
        }
        let gone = old.keys().filter(|id| !new.contains_key(id));
        was.leaves.extend(gone.map(|id| (*id, None)));
        (!was.leaves.is_empty() || !was.comes.is_empty()).then_some(was)
    }

    /// Where something is now, from the column's corner.
    pub(super) fn gliding(&self, key: u64, to: Rect) -> Rect {
        let Some((glide, from)) = self
            .laid
            .glide
            .as_ref()
            .and_then(|g| Some((g, g.from.get(&key)?)))
        else {
            return to;
        };
        let t = glide.passed();
        Rect {
            origin: from.origin.lerp(to.origin, t),
            size: from.size.lerp(to.size, t),
        }
    }

    /// Where something is once everything lies still.
    pub(super) fn rect(&self, spot: Spot) -> Option<Rect> {
        let mut spots = self.laid.spots.iter();
        spots.find(|(s, ..)| *s == spot).map(|(_, _, r)| *r)
    }

    pub(super) fn is_there(&self, spot: Spot, id: u64) -> bool {
        self.laid
            .spots
            .iter()
            .any(|(s, i, _)| (*s, *i) == (spot, id))
            || matches!(spot, Spot::Piece(i) if self.piece(i).is_some_and(|p| key(&p.id) == id))
    }

    /// Whether something still glides. Forgets where it came from once it is
    /// there.
    pub(super) fn glides(&mut self) -> bool {
        let moving = self.laid.moving();
        if !moving {
            self.laid.glide = None;
        }
        moving
    }

    /// The same place on the canvas.
    pub(super) fn world(&self, rect: Rect) -> Rect {
        rect.translated(self.origin)
    }

    /// The part of the canvas the column covers.
    pub fn bounds(&self) -> Option<Rect> {
        let width = self.breadth.whole;
        self.is_shown()
            .then(|| self.world(Rect::new(0., 0., width, self.laid.height)))
    }

    /// Every part of the canvas a search stands on.
    pub fn taken(&self) -> Vec<Rect> {
        let open = self.laid.open.iter();
        let open = open.map(|(corner, place)| {
            let all = Rect::new(0., 0., place.size.x, place.size.y);
            within(*corner, all.union(place.beside))
        });
        let folded = self.laid.folded.iter().map(|f| f.rect);
        let all = open.chain(folded).chain(self.laid.earlier.map(|(r, _)| r));
        all.map(|r| self.world(r)).collect()
    }

    /// An arrival only counts once the result has actually been drawn.
    pub(in crate::shell) fn unseen(&self) -> bool {
        self.now.is_some() && self.card().is_none_or(|id| !self.presented.contains(&id))
    }

    pub(super) fn open_in(&self, view: Rect) -> bool {
        self.open_bounds()
            .is_some_and(|r| view.overlaps(Rect::new(r.origin.x, r.origin.y, 1., 1.)))
    }

    /// The search that is open, with the page beside it.
    pub(in crate::shell) fn open_bounds(&self) -> Option<Rect> {
        let (corner, place) = self.laid.open.as_ref()?;
        let mut size = place.size;
        if place.beside.size.y > 0. {
            size.x = size.x.max(place.beside.end().x);
        }
        Some(self.world(Rect::new(corner.x, corner.y, size.x, size.y)))
    }

    /// What is looked at when a search opens: all of its width, down to its
    /// last row. With a page beside it, the list and the page.
    pub fn first_view(&self) -> Option<Rect> {
        let open = self.open_bounds()?;
        if let Some((_, place)) = self.laid.open.as_ref().filter(|_| self.is_beside()) {
            let top = place.beside.origin.y - OVER;
            let width = around() + place.beside.end().x;
            let height = place.beside.size.y + OVER;
            let corner = open.origin + Point::new(-around(), top);
            return Some(Rect::new(corner.x, corner.y, width, height));
        }
        let over = Point::new(around(), 0.);
        Some(Rect::new(
            open.origin.x - over.x,
            open.origin.y,
            open.size.x + over.x,
            open.size.y,
        ))
    }

    /// The room that takes over what is asked now.
    pub(super) fn line_over(&self) -> f32 {
        let (open, today) = (self.trail.len(), rows::today());
        let order = self.in_order();
        let end = order.iter().position(|(i, _)| *i == open).unwrap_or(0);
        let strip = order[..end].iter().rev().find_map(|&(i, first)| {
            let row = self.trail.get(i)?;
            let shown = !self.is_told_of(i) && (!row.is_before(today) || self.has_opened(row));
            self.strip(i, first, Scale(1.)).filter(|_| shown)
        });
        strip.map_or(0., |strip| strip.height() + model::AROUND)
    }

    /// How far over the open one the line before it begins, so it is clear
    /// that the last search is still there.
    pub(in crate::shell) fn line_before(&self) -> Option<f32> {
        if self.is_beside() {
            return None;
        }
        let top = self.open_bounds()?.origin.y - self.origin.y;
        let line = self
            .laid
            .folded
            .iter()
            .map(|f| f.rect)
            .filter(|r| r.end().y <= top)
            .map(|r| r.origin.y)
            .reduce(f32::max)?;
        // One that lies further off is not of this day.
        Some(top - line).filter(|over| *over <= 90.)
    }

    /// The person has begun to look around in it.
    pub(in crate::shell) fn is_used(&self) -> bool {
        self.now.as_ref().is_some_and(|now| now.touched)
    }

    /// What is looked at when none is open: the folded ones, down to the last
    /// where not all of them have room in `high`.
    pub(in crate::shell) fn folded_view(&self, high: f32) -> Option<Rect> {
        if self.laid.open.is_some() || !self.is_shown() {
            return None;
        }
        let rects = self.laid.folded.iter().map(|f| f.rect);
        let all = rects.reduce(|a, b| a.union(b))?;
        let top = all.origin.y.max(all.end().y - high);
        let size = Point::new(around() + self.breadth.whole, all.end().y - top);
        Some(self.world(Rect::new(-around(), top, size.x, size.y)))
    }

    pub fn slot_of(&self, wanted: u64) -> Option<Rect> {
        let spots = self.laid.spots.iter();
        let mut spots = spots.filter(|(spot, ..)| self.thing(*spot).is_some_and(|t| t.0 == wanted));
        let slot = spots.next().map(|(_, _, r)| self.world(*r));
        slot.or_else(|| self.slot_in_wall(wanted))
    }
}
