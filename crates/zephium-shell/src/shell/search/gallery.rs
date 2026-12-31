//! All pictures or all videos of what was found. They go out to the right from
//! their branch, stand where a page would, and go on below as far as there are
//! any. What the branch had already moves there itself; the rest is asked for
//! once, when the person wants to see it. Closed, all of it folds back and its
//! memory is free.

use super::draw::{placed, Sight};
use super::form::View;
use super::place::{fades, when_settled, within, Beside};
use super::reads::Prepared;
use super::*;
use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, AnyElement, App, ClickEvent, InteractiveElement, IntoElement, MouseButton, ParentElement,
    Role, ScrollEvent, StatefulInteractiveElement, Styled, Window,
};
use url::Url;
use zephium_canvas::model::search::{next, wall, Way, PAD};
use zephium_canvas::{clock, settle};
use zephium_core::search::SearchEngine;
use zephium_host::cards::runs::regional;
use zephium_search::form::Grow;
use zephium_search::{Page, Piece};
use zephium_ui::parts::found::{
    say, ClipCard, Line, Pane, Press, Scale, Shelf, Shot, Still, WallButton, WallName, WallTold,
};
use zephium_ui::sign::Sign;
use zephium_ui::tokens::{radius, text};

/// The names of the walls stand over it, this far from the pictures.
const OVER: f32 = 12.;
/// Between films, across and down.
const FILMS: (f32, f32) = (24., 14.);
/// How wide a column of what is told is at least, and between its rows.
const TOLD: f32 = 300.;
const ROWS: f32 = 6.;
/// The side a picture is read at in the wall, and looked at large.
const SMALL: u32 = 480;
const WHOLE: u32 = 1800;
/// What is told of a large one stands beside it where there is this much room.
const ASIDE: f32 = 320.;
const APART: f32 = 28.;
/// Under the last one.
const ENDS: f32 = 48.;
/// Under the pictures of a wall that could not be read on.
const UNDER: f32 = 20.;
/// How many walls are known again without asking for them.
const KNOWN: usize = 4;
/// So many of the first pictures belong to the branch.
const FIRST: usize = 12;
/// A picture this small is still shown this wide.
const LEAST: f32 = 420.;

/// The rest of a branch is to be read.
pub(in crate::shell) struct Spread {
    pub subject: Arc<Subject>,
    pub of: Grow,
    pub ticket: u64,
}
impl EventEmitter<Spread> for SearchLayer {}

/// Something between two states that can be turned round on its way.
#[derive(Clone, Copy)]
struct Turn {
    from: f32,
    to: f32,
    at: Instant,
    takes: Duration,
}

impl Turn {
    fn still(value: f32) -> Self {
        Self {
            from: value,
            to: value,
            at: clock::now(),
            takes: Duration::ZERO,
        }
    }

    fn passed(&self) -> f32 {
        let passed = clock::now().saturating_duration_since(self.at);
        match self.takes.is_zero() {
            true => 1.,
            false => (passed.as_secs_f32() / self.takes.as_secs_f32()).min(1.),
        }
    }

    fn value(&self) -> f32 {
        self.from + (self.to - self.from) * settle(self.passed())
    }

    /// Turned round on its way, it goes back the way it came.
    fn turn(&mut self, to: f32, takes: Duration) {
        if self.to == to {
            return;
        }
        let now = clock::now();
        *self = match self.moves() && self.from == to {
            true => {
                let gone = takes.mul_f32(when_settled(1. - settle(self.passed())));
                Self {
                    from: self.to,
                    to,
                    at: now.checked_sub(gone).unwrap_or(now),
                    takes,
                }
            }
            false => Self {
                from: self.value(),
                to,
                at: now,
                takes,
            },
        };
    }

    /// The time until it is there.
    fn left(&self) -> Duration {
        self.takes.mul_f32(1. - self.passed())
    }

    fn moves(&self) -> bool {
        self.passed() < 1.
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Came {
    Asked,
    Whole,
    Consent,
    /// The rest of it could not be read.
    Not,
}

impl Came {
    fn has_message(self) -> bool {
        matches!(self, Self::Not | Self::Consent)
    }
}

/// The one that is looked at large.
struct Large {
    of: usize,
    /// It is not shown wider than it is.
    most: f32,
    /// From its place in the wall to the whole room.
    turn: Turn,
    /// The one before it, while it gives way.
    was: Option<(usize, f32, Turn)>,
}

/// The one that is open and the one that folds back into its branch.
#[derive(Default)]
pub(super) struct Walls {
    open: Option<Gallery>,
    folds: Option<Gallery>,
    /// What was read before, by the search and the branch it is of.
    known: Vec<(u64, Grow, Vec<Piece>, Arc<Subject>)>,
    tickets: u64,
    over: Option<Hold>,
}

impl Walls {
    /// A page comes over it.
    pub(super) fn under(&mut self) {
        if let Some(gallery) = &mut self.open {
            gallery.front = false;
        }
    }

    /// It lies over the pages that were opened before it.
    pub(super) fn is_front(&self) -> bool {
        self.open.as_ref().is_some_and(|gallery| gallery.front)
    }

    /// This picture did not come.
    pub(super) fn lacks(&mut self, url: &Url) {
        if let Some(gallery) = &mut self.open {
            let of = |piece: &Piece| piece.picture.as_ref().is_some_and(|p| p.url == *url);
            gallery.gaps |= gallery.pieces.iter().any(of);
        }
    }

    /// It is on its way from its branch to the wall or back, so the branch
    /// does not show it as well.
    pub(super) fn carry(&self, id: &str) -> bool {
        let mut walls = self.open.iter().chain(&self.folds);
        walls.any(|gallery| {
            let mut flying = gallery.flying.iter();
            gallery.here.moves() && flying.any(|i| gallery.pieces[*i].id == id)
        })
    }

    /// This one is there, and says how it is shaped.
    pub(super) fn knows(&mut self, url: &Url) {
        if let Some(gallery) = self.open.as_mut().filter(|gallery| !gallery.is_films()) {
            let mut pictures = gallery.pieces.iter().filter_map(|p| p.picture.as_ref());
            gallery.gaps |= pictures.any(|p| p.width.is_none() && p.url == *url);
        }
    }

    pub(super) fn moves(&self) -> bool {
        let mut walls = self.open.iter().chain(&self.folds);
        walls.any(Gallery::moves)
    }
}

pub(super) struct Gallery {
    of: Grow,
    ticket: u64,
    pieces: Vec<Piece>,
    /// Since when those from this one on are there.
    new: (usize, Turn),
    came: Came,
    /// Since when it says that the rest did not come.
    says: Turn,
    /// Each is told by its words, with a small picture beside them at most.
    told: bool,
    message_focused: bool,
    /// What was read while it was still on its way.
    waits: Option<(Vec<Piece>, Arc<Subject>)>,
    subject: Option<Arc<Subject>>,
    /// Where it stands, from the column's corner.
    at: Rect,
    /// How wide each piece is for its height, and where it is in the wall.
    shapes: Vec<f32>,
    places: Vec<Rect>,
    high: f32,
    scroll: f32,
    /// Other pages lie small under it, so it ends over them.
    ends: bool,
    /// Some of its pictures did not come, or are shaped otherwise.
    gaps: bool,
    here: Turn,
    /// Where pieces set out from and where they go home to, and how far they
    /// are. A film is told by its still.
    from: HashMap<usize, Rect>,
    home: HashMap<usize, Rect>,
    way: Turn,
    /// Those that go between the branch and the wall.
    flying: HashSet<usize>,
    /// It was asked for after the page that lies there.
    front: bool,
    covered: Turn,
    large: Option<Large>,
}

impl Gallery {
    /// Each is shown by a still and the words under it, as a film is.
    fn is_films(&self) -> bool {
        self.of != Grow::Images && !self.told
    }

    /// The picture of a piece at its place, scrolled as it is.
    fn rest(&self, i: usize) -> Rect {
        let place = self.places.get(i).copied().unwrap_or_default();
        let place = match self.is_films() {
            true => still_in(place),
            false => place,
        };
        place.translated(self.at.origin - Point::new(0., self.scroll))
    }

    /// Where the picture of a piece is now, from the column's corner.
    fn rect(&self, i: usize) -> Rect {
        let to = self.home.get(&i).copied().unwrap_or_else(|| self.rest(i));
        let Some(from) = self.from.get(&i).filter(|_| self.way.moves()) else {
            return to;
        };
        between(*from, to, self.way.value())
    }

    /// The part of the wall that is seen, in its own measure.
    fn view(&self) -> Rect {
        Rect::new(0., self.scroll, self.at.size.x, self.at.size.y)
    }

    fn closes(&self) -> bool {
        self.here.to == 0.
    }

    /// It is on its way between the branch and the wall.
    fn flies(&self, i: usize) -> bool {
        self.here.moves() && self.flying.contains(&i)
    }

    fn moves(&self) -> bool {
        let large = self.large.iter();
        let mut large = large.flat_map(|l| [Some(l.turn), l.was.map(|(.., turn)| turn)]);
        [self.here, self.way, self.covered, self.new.1, self.says]
            .iter()
            .any(Turn::moves)
            || large.any(|turn| turn.is_some_and(|turn| turn.moves()))
    }

    /// Everything that is seen sets out from where it is.
    fn set_off(&mut self, takes: Duration) {
        let near = self.view().expand(self.at.size);
        let seen = (0..self.places.len()).filter(|i| self.places[*i].overlaps(near));
        self.from = seen.map(|i| (i, self.rect(i))).collect();
        self.way = Turn::still(0.);
        self.way.turn(1., takes);
    }

    fn most(&self) -> f32 {
        let foot = if self.came.has_message() { 60. } else { 0. };
        // The last of them comes clear of what lies on the window.
        (self.high + foot + ENDS - self.at.size.y).max(0.)
    }

    fn scroll_to(&mut self, to: f32) -> bool {
        let to = to.clamp(0., self.most());
        std::mem::replace(&mut self.scroll, to) != to
    }

    /// Where a piece stands large, and whether what is told of it stands
    /// beside it.
    fn stage(&self, i: usize, most: f32) -> (Rect, bool) {
        let shape = self.shapes.get(i).copied().unwrap_or(1.5);
        let room = self.at.size;
        let under = WallTold::HEIGHT + OVER;
        let beside = (room.y * shape).min(most);
        let has_room = beside + APART + ASIDE <= room.x;
        let wide = match has_room {
            true => beside,
            false => ((room.y - under) * shape).min(room.x).min(most),
        };
        let at = self.at.origin;
        (
            Rect::new(at.x, at.y, wide.round(), (wide / shape).round()),
            has_room,
        )
    }

    /// Where the large one is now.
    fn staged(&self, large: &Large) -> Rect {
        between(
            self.rect(large.of),
            self.stage(large.of, large.most).0,
            large.turn.value(),
        )
    }

    fn urls(piece: &Piece) -> impl Iterator<Item = Url> {
        let clip = piece.clip.as_ref();
        let small = piece.picture.as_ref().map(|picture| picture.url.clone());
        let marks = clip.and_then(|clip| clip.icon.clone());
        let all = [small, piece.full.clone(), marks];
        all.into_iter()
            .flatten()
            .chain(clip.and_then(|clip| clip.sharper()))
    }
}

fn between(from: Rect, to: Rect, part: f32) -> Rect {
    Rect {
        origin: from.origin.lerp(to.origin, part),
        size: from.size.lerp(to.size, part),
    }
}

/// The still of a film in the place of its card.
fn still_in(card: Rect) -> Rect {
    let (x, y, wide, high) = ClipCard::still_in(card.size.x);
    Rect::new(card.origin.x + x, card.origin.y + y, wide, high)
}

/// What came goes on after what is there. What both have says where the whole
/// picture is.
fn merge(there: &mut Vec<Piece>, more: Vec<Piece>) {
    let first = there.len();
    for new in more {
        match there[..first].iter_mut().find(|old| old.is(&new)) {
            Some(old) if old.full.is_none() => {
                (old.full, old.wide) = (new.full, new.wide);
            }
            Some(_) => {}
            None => there.push(new),
        }
    }
    // A paper has the same mark wherever it is named.
    let clips = there.iter().filter_map(|piece| piece.clip.as_ref());
    let known = clips.filter_map(|clip| Some((clip.site.clone(), clip.icon.clone()?)));
    let known: HashMap<String, Url> = known.collect();
    let bare = there.iter_mut().filter_map(|piece| piece.clip.as_mut());
    for clip in bare.filter(|clip| clip.icon.is_none()) {
        if let Some(mark) = known.get(&clip.site) {
            Arc::make_mut(clip).icon = Some(mark.clone());
        }
    }
}

fn takes(this: &SearchLayer, cx: &App) -> Duration {
    match this.reads.calm {
        true => Duration::ZERO,
        false => this.canvas.read(cx).slides_for(),
    }
}

impl SearchLayer {
    /// Whether all there is of a branch can be shown beside it.
    pub(super) fn may_grow(&self, of: Grow) -> bool {
        let reader = self.reads.reader.as_ref();
        let engine = self.subject().and_then(|s| s.engine());
        let is_asked = match of {
            Grow::Images | Grow::Videos => engine.is_some(),
            // Only one of them has a page of news that can be read.
            Grow::News => engine == Some(SearchEngine::Google),
            // All of those came with the search, and none is asked for.
            Grow::Places | Grow::Shops => return self.has_room(),
        };
        self.has_room() && reader.is_some_and(|reader| reader.has_films()) && is_asked
    }

    /// The walls there are here, by whose names one goes from one to the next.
    pub(super) fn walls_of(&self) -> Vec<Grow> {
        let formed = self.laid.form.as_ref();
        let branches = || formed.iter().flat_map(|formed| &formed.form.branches);
        let is_there = |of: Grow| {
            matches!(of, Grow::Images | Grow::Videos)
                || self.has_grown(Some(of))
                || branches().any(|branch| branch.grows == Some(of))
        };
        let all = Grow::ALL.into_iter();
        all.filter(|of| is_there(*of) && self.may_grow(*of))
            .collect()
    }

    /// What was found of it with the search.
    fn found_of(sheet: &Sheet, of: Grow) -> Vec<Piece> {
        let stories = || sheet.pages.iter().filter(|page| page.is_story);
        let told = |page: &Page| {
            let mut page = page.clone();
            page.price = page.price.as_deref().map(regional);
            Piece::of_page(&page)
        };
        match of {
            Grow::Images => sheet.shots.iter().map(Piece::of_shot).collect(),
            Grow::Videos => sheet.clips.iter().map(Piece::of_clip).collect(),
            Grow::News => stories().map(Piece::of_page).collect(),
            Grow::Places => sheet.nearby.iter().map(told).collect(),
            Grow::Shops => sheet.wares.iter().map(told).collect(),
        }
    }

    /// Something can stand beside the search.
    fn has_room(&self) -> bool {
        !self.breadth.is_one() && self.both().is_none() && !self.has_steps()
    }

    pub(super) fn has_wall(&self) -> bool {
        self.walls.open.is_some() && self.has_room()
    }

    pub(super) fn has_grown(&self, of: Option<Grow>) -> bool {
        let open = self.walls.open.as_ref();
        open.is_some_and(|gallery| Some(gallery.of) == of)
    }

    /// It is what stands beside the search, with no page over it.
    pub(in crate::shell) fn is_spread(&self) -> bool {
        self.has_wall() && self.laid.main.is_none()
    }

    /// The pieces the branch has, and where the picture of each is in it.
    fn in_branch(&self, of: Grow) -> Vec<(String, Rect)> {
        let (Some(formed), Some((corner, _)), Some(sheet)) =
            (&self.laid.form, &self.laid.open, self.sheet())
        else {
            return Vec::new();
        };
        let spots = formed.spots.iter();
        let all = spots.filter_map(|(spot, at, view)| {
            let at = within(*corner, *at);
            match (of, spot, view) {
                (Grow::Images, Spot::Shot(n), View::Shot) => {
                    let shot = sheet.shots.get(*self.laid.band.get(*n)?)?;
                    Some((shot.id.clone(), at))
                }
                (Grow::Videos, Spot::Side(g, i), View::Clip | View::Seen)
                    if self.laid.sides.get(*g)?.0 == Beside::Clips =>
                {
                    let id = sheet.clips.get(*i)?.id.clone();
                    let still = match view {
                        View::Clip => still_in(at),
                        _ => Rect {
                            size: Point::new(at.size.x, ClipCard::still_high(at.size.x)),
                            ..at
                        },
                    };
                    Some((id, still))
                }
                _ => None,
            }
        });
        all.collect()
    }

    /// Shows all there is of a branch.
    pub(in crate::shell) fn grow(&mut self, of: Grow, cx: &mut Context<Self>) {
        if !self.may_grow(of) || self.laid.form.is_none() {
            return;
        }
        if let Some(gallery) = self.walls.open.as_mut().filter(|gallery| gallery.of == of) {
            if gallery.front || self.laid.main.is_none() {
                self.shrink(cx);
                return;
            }
            gallery.front = true;
            self.lay(cx);
            return cx.emit(Reveal(None));
        }
        if self.walls.open.is_none() && self.take_back_wall(of, cx) {
            return;
        }
        let (Some(sheet), Some(subject)) = (self.sheet().cloned(), self.subject().cloned()) else {
            return;
        };
        let branch = self.in_branch(of);
        let mut pieces = Self::found_of(&sheet, of);
        pieces.retain(|piece| !self.is_gap(piece));
        let place = |piece: &Piece| branch.iter().position(|(id, _)| *id == piece.id);
        pieces.sort_by_key(|piece| place(piece).unwrap_or(usize::MAX));
        // News are read, and a wall of things of which many have no picture
        // would be one of empty places.
        let bare = pieces.iter().filter(|piece| piece.picture.is_none());
        let told = match of {
            Grow::Images | Grow::Videos => false,
            Grow::News => true,
            Grow::Places | Grow::Shops => 4 * bare.count() > pieces.len(),
        };
        let from = pieces.iter().enumerate();
        let from = from.filter_map(|(i, piece)| Some((i, branch[place(piece)?].1)));
        let from: HashMap<usize, Rect> = from.collect();
        let takes = takes(self, cx);
        let mut here = Turn::still(0.);
        here.turn(1., takes);
        self.walls.tickets += 1;
        let ticket = self.walls.tickets;
        let known = self.known_wall(of);
        let is_known = known.is_some() || matches!(of, Grow::Places | Grow::Shops);
        let subject_of_wall = known.map(|(more, subject)| {
            merge(&mut pieces, more);
            subject
        });
        let old = self.walls.open.replace(Gallery {
            of,
            ticket,
            new: (from.len(), here),
            pieces,
            came: if is_known { Came::Whole } else { Came::Asked },
            says: Turn::still(0.),
            told,
            message_focused: false,
            waits: None,
            subject: subject_of_wall,
            at: Rect::default(),
            shapes: Vec::new(),
            places: Vec::new(),
            high: 0.,
            scroll: 0.,
            ends: false,
            gaps: false,
            here,
            flying: from.keys().copied().collect(),
            from,
            home: HashMap::new(),
            way: here,
            front: true,
            covered: Turn::still(0.),
            large: None,
        });
        self.cursor = None;
        self.over = None;
        self.lay(cx);
        if let Some(old) = old {
            self.fold_wall(old, cx);
        }
        cx.emit(Reveal(None));
        if !is_known {
            cx.emit(Spread {
                subject,
                of,
                ticket,
            });
        }
    }

    #[cfg(test)]
    pub(super) fn has_large(&self) -> bool {
        let large = self
            .walls
            .open
            .as_ref()
            .and_then(|wall| wall.large.as_ref());
        large.is_some_and(|large| large.turn.to == 1.)
    }

    /// Shows a picture of the branch large, where all of them are.
    pub(super) fn show_large(&mut self, i: usize, cx: &mut Context<Self>) {
        let shot = self.laid.band.get(i).copied();
        let shot = shot.and_then(|n| self.sheet()?.shots.get(n));
        let Some(id) = shot.map(|shot| shot.id.clone()) else {
            return;
        };
        if !self.has_grown(Some(Grow::Images)) || !self.is_spread() {
            self.grow(Grow::Images, cx);
        }
        let open = self.walls.open.as_ref();
        let at = open.and_then(|wall| wall.pieces.iter().position(|piece| piece.id == id));
        if let Some(at) = at.filter(|_| self.is_spread()) {
            self.enlarge(at, cx);
        }
    }

    fn known_wall(&self, of: Grow) -> Option<(Vec<Piece>, Arc<Subject>)> {
        let own = super::place::row_key(&self.now.as_ref()?.row);
        let mut known = self.walls.known.iter();
        let (.., pieces, subject) = known.find(|(row, kind, ..)| (*row, *kind) == (own, of))?;
        Some((pieces.clone(), subject.clone()))
    }

    /// Its picture was asked for and did not come.
    fn is_gap(&self, piece: &Piece) -> bool {
        let picture = piece.picture.as_ref().filter(|_| piece.clip.is_none());
        picture.is_some_and(|picture| self.reads.is_lost(&picture.url))
    }

    /// The rest of the branch, or that it cannot be read.
    pub(in crate::shell) fn fill_wall(
        &mut self,
        ticket: u64,
        came: zephium_search::Result<(Vec<Piece>, Prepared)>,
        cx: &mut Context<Self>,
    ) {
        let takes = takes(self, cx);
        let open = self.walls.open.as_mut();
        let Some(gallery) = open.filter(|gallery| gallery.ticket == ticket) else {
            return;
        };
        let consent =
            cfg!(windows) && matches!(came, Err(Error::Wall(zephium_search::Wall::Consent)));
        let Some((pieces, found)) = came.ok().filter(|(pieces, _)| !pieces.is_empty()) else {
            gallery.came = if consent { Came::Consent } else { Came::Not };
            // What is there still comes in, and then it says so.
            gallery.says = Turn {
                at: clock::now() + gallery.here.left(),
                ..Turn::still(0.)
            };
            (gallery.says.to, gallery.says.takes) = (1., takes);
            return cx.notify();
        };
        let of = gallery.of;
        let subject = self.reads.receive(found, cx);
        // The stills of films are only on the page they came with.
        if let Some(now) = self.now.as_ref().filter(|_| of == Grow::Images) {
            let own = super::place::row_key(&now.row);
            let known = (own, of, pieces.clone(), subject.clone());
            self.walls.known.truncate(KNOWN - 1);
            self.walls.known.insert(0, known);
        }
        if let Some(gallery) = &mut self.walls.open {
            gallery.waits = Some((pieces, subject));
        }
        self.settle_wall(cx);
        cx.notify();
    }

    /// Takes in what came and closes the gaps, once nothing is on its way.
    fn settle_wall(&mut self, cx: &mut Context<Self>) {
        let takes = takes(self, cx).mul_f32(0.6);
        let Some(mut gallery) = self.walls.open.take() else {
            return;
        };
        let has_gaps = gallery.gaps && gallery.large.is_none();
        if gallery.moves() || gallery.waits.is_none() && !has_gaps {
            self.walls.open = Some(gallery);
            return;
        }
        gallery.set_off(takes);
        if let Some((more, subject)) = gallery.waits.take() {
            gallery.new = (gallery.pieces.len(), Turn::still(0.));
            gallery.new.1.turn(1., takes);
            merge(&mut gallery.pieces, more);
            gallery.came = Came::Whole;
            gallery.subject = Some(subject);
        }
        if has_gaps {
            gallery.gaps = false;
            let at = match self.cursor {
                Some(Spot::Piece(i)) => gallery.pieces.get(i).map(|piece| piece.id.clone()),
                _ => None,
            };
            let old = std::mem::take(&mut gallery.pieces).into_iter().enumerate();
            let mut from = HashMap::new();
            let mut new = 0;
            for (i, piece) in old.filter(|(_, piece)| !self.is_gap(piece)) {
                if let Some(at) = gallery.from.get(&i) {
                    from.insert(gallery.pieces.len(), *at);
                }
                new += usize::from(i < gallery.new.0);
                gallery.pieces.push(piece);
            }
            (gallery.from, gallery.new.0) = (from, new);
            self.cursor = match at {
                Some(at) => {
                    let mut pieces = gallery.pieces.iter();
                    pieces.position(|piece| piece.id == at).map(Spot::Piece)
                }
                None => self.cursor,
            };
        }
        gallery.places.clear();
        self.walls.open = Some(gallery);
        self.arrange_wall(cx);
        cx.notify();
    }

    /// Finds the place of the wall and of each piece in it.
    pub(super) fn arrange_wall(&mut self, cx: &mut Context<Self>) {
        let takes = takes(self, cx);
        let Some(mut gallery) = self.walls.open.take() else {
            return;
        };
        let place = self.laid.open.as_ref().zip(self.laid.form.as_ref());
        let place = place.filter(|((_, place), _)| place.beside.size.y > 0. && self.has_room());
        let Some(((corner, place), _)) = place else {
            return self.free_wall(gallery, cx);
        };
        let at = within(*corner, place.beside);
        let is_as_wide = gallery.at.size.x == at.size.x;
        gallery.at = at;
        if !is_as_wide || gallery.places.len() != gallery.pieces.len() {
            let shapes = gallery
                .pieces
                .iter()
                .map(|piece| self.shape_of_piece(piece));
            gallery.shapes = shapes.collect();
            (gallery.places, gallery.high) = match (gallery.told, gallery.is_films()) {
                (true, _) => self.lay_lines(&gallery.pieces, at.size.x, cx),
                (_, true) => self.lay_films(&gallery.pieces, at.size.x, cx),
                _ => wall::pictures(&gallery.shapes, at.size.x),
            };
        }
        gallery.scroll_to(gallery.scroll);
        let is_covered = self.laid.main.is_some();
        let covered = if is_covered { 1. } else { 0. };
        gallery.covered.turn(covered, takes);
        gallery.ends = self.now.as_ref().is_some_and(|now| {
            let mut others = self.opened_from(&now.row);
            others.any(|page| !page.placed)
        });
        self.walls.open = Some(gallery);
    }

    /// One that came without its size says it once it is there.
    fn shape_of_piece(&self, piece: &Piece) -> f32 {
        let picture = piece.picture.as_ref();
        let picture = picture.filter(|picture| picture.width.is_none());
        let there = picture.and_then(|picture| self.reads.still(&picture.url));
        there.map_or_else(|| piece.shape(), |image| crate::media::aspect(&image))
    }

    fn lay_films(&self, pieces: &[Piece], wide: f32, cx: &App) -> (Vec<Rect>, f32) {
        let (across, each) = wall::films(wide, FILMS.0);
        let mut out = Vec::with_capacity(pieces.len());
        let mut y = -ClipCard::still_in(each).1;
        for row in pieces.chunks(across) {
            let highs = row.iter().filter_map(|piece| {
                let card = self.film(piece, Still::Coming, Shelf::default(), Scale(1.))?;
                Some(card.height(each, cx))
            });
            let high = highs.fold(0., f32::max);
            let places = (0..row.len()).map(|i| {
                let x = (each + FILMS.0) * i as f32;
                Rect::new(x - PAD, y, each + 2. * PAD, high)
            });
            out.extend(places);
            y += high + FILMS.1 - 8.;
        }
        (out, y)
    }

    /// In lines of a good length, and beside each other where there is room.
    fn lay_lines(&self, pieces: &[Piece], wide: f32, cx: &App) -> (Vec<Rect>, f32) {
        let across = if wide >= 2. * TOLD + FILMS.0 { 2 } else { 1 };
        let each = ((wide - FILMS.0 * (across - 1) as f32) / across as f32).floor();
        let each = each.min(2. * TOLD);
        let mut out = Vec::with_capacity(pieces.len());
        let mut y = 0.;
        for row in pieces.chunks(across) {
            let mut most = 0_f32;
            for (i, piece) in row.iter().enumerate() {
                let still = match piece.picture {
                    Some(_) => Still::Coming,
                    None => Still::None,
                };
                let line = self.line_of(piece, still, Shelf::default(), Scale(1.));
                let high = line.map_or(0., |line| Line { wide: each, ..line }.height(cx));
                let x = (each + FILMS.0) * i as f32;
                out.push(Rect::new(x - PAD, y, each + 2. * PAD, high));
                most = most.max(high);
            }
            y += most + ROWS;
        }
        (out, y)
    }

    /// One that is told by its words, as in its branch: whose they are and
    /// since when, or what it costs and how it is rated.
    fn line_of(&self, piece: &Piece, still: Still, shelf: Shelf, scale: Scale) -> Option<Line> {
        let clip = piece.clip.as_ref()?;
        let by = [Some(&clip.site), Some(&clip.by), clip.when.as_ref()];
        let by = by.into_iter().flatten().filter(|words| !words.is_empty());
        Some(Line {
            title: clip.title.clone().into(),
            by: by.map(|words| words.clone().into()).collect(),
            icon: self.place_icon(&clip.site, &clip.url, clip.icon.as_ref()),
            site: clip.site.clone().into(),
            sign: None,
            end: SharedString::default(),
            picture: still,
            most: 2,
            wide: 0.,
            shelf: Shelf {
                open: false,
                ..shelf
            },
            scale,
        })
    }

    fn film(&self, piece: &Piece, still: Still, shelf: Shelf, scale: Scale) -> Option<ClipCard> {
        let mut card = self.clip_card(piece.clip.as_ref()?, still, shelf, scale);
        card.shelf.open = false;
        Some(card)
    }

    /// One step back: from the large one to the wall, and from the wall to the
    /// search. False if there is no wall.
    pub(in crate::shell) fn step_out(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.is_spread() {
            return false;
        }
        if !self.shrink(cx) {
            self.close_wall(cx);
        }
        true
    }

    /// The large one goes back into its place.
    fn shrink(&mut self, cx: &mut Context<Self>) -> bool {
        let takes = takes(self, cx);
        let large = self.walls.open.as_mut().and_then(|g| g.large.as_mut());
        let Some(large) = large.filter(|large| large.turn.to == 1.) else {
            return false;
        };
        large.turn.turn(0., takes);
        large.was = None;
        cx.notify();
        true
    }

    pub(super) fn close_wall(&mut self, cx: &mut Context<Self>) {
        let Some(gallery) = self.walls.open.take() else {
            return;
        };
        self.cursor = None;
        self.over = None;
        self.lay(cx);
        self.laid.is_back = true;
        self.fold_wall(gallery, cx);
    }

    /// Lets a wall go back into its branch, as that stands now.
    fn fold_wall(&mut self, mut gallery: Gallery, cx: &mut Context<Self>) {
        let takes = takes(self, cx);
        let branch: HashMap<String, Rect> = self.in_branch(gallery.of).into_iter().collect();
        let view = gallery.view();
        let seen = |i: &usize| gallery.places.get(*i).is_some_and(|p| p.overlaps(view));
        let home = (0..gallery.pieces.len()).filter(seen).filter_map(|i| {
            let home = branch.get(&gallery.pieces[i].id)?;
            Some((i, *home))
        });
        let home: HashMap<usize, Rect> = home.collect();
        gallery.here.turn(0., takes);
        gallery.set_off(gallery.here.left());
        if let Some(large) = &mut gallery.large {
            // It goes home from where it is looked at.
            large.turn.turn(0., takes);
            large.was = None;
        }
        gallery.flying = home.keys().copied().collect();
        gallery.home = home;
        if let Some(old) = self.walls.folds.replace(gallery) {
            self.free_wall(old, cx);
        }
        cx.notify();
    }

    /// The one that was just closed comes back from where it is.
    fn take_back_wall(&mut self, of: Grow, cx: &mut Context<Self>) -> bool {
        let takes = takes(self, cx);
        let folds = &mut self.walls.folds;
        let Some(mut gallery) = folds.take_if(|gallery| gallery.of == of && gallery.moves()) else {
            return false;
        };
        gallery.here.turn(1., takes);
        gallery.set_off(gallery.here.left());
        gallery.home.clear();
        gallery.front = true;
        gallery.large = None;
        self.walls.tickets += 1;
        gallery.ticket = self.walls.tickets;
        let again = matches!(gallery.came, Came::Asked | Came::Not).then_some(gallery.ticket);
        self.walls.open = Some(gallery);
        self.lay(cx);
        cx.emit(Reveal(None));
        if let Some((ticket, subject)) = again.zip(self.subject().cloned()) {
            cx.emit(Spread {
                subject,
                of,
                ticket,
            });
        }
        true
    }

    /// Nothing of it is seen any more.
    fn free_wall(&mut self, gallery: Gallery, cx: &mut Context<Self>) {
        let open = self.walls.open.iter().chain(&self.walls.folds);
        let open = open.flat_map(|gallery| gallery.pieces.iter());
        let mut held: HashSet<Url> = open.flat_map(Gallery::urls).collect();
        if let Some(sheet) = self.sheet() {
            held.extend(sheet.clips.iter().filter_map(|clip| clip.icon.clone()));
            held.extend(sheet.pages.iter().filter_map(|page| page.icon.clone()));
            let first = |piece: &&Piece| {
                let of = |id: &String| *id == piece.id;
                sheet.clips.iter().any(|clip| of(&clip.id))
                    || sheet.shots.iter().take(FIRST).any(|shot| of(&shot.id))
            };
            // The large ones are not needed in the branch.
            let first = gallery.pieces.iter().filter(first);
            let small = first.flat_map(|piece| {
                let full = piece.full.clone();
                Gallery::urls(piece).filter(move |url| Some(url) != full.as_ref())
            });
            held.extend(small);
        }
        let urls = gallery.pieces.iter().flat_map(Gallery::urls);
        self.reads
            .forget(urls.filter(|url| !held.contains(url)), cx);
    }

    /// Both at once, where the search itself goes.
    pub(super) fn drop_walls(&mut self, cx: &mut Context<Self>) {
        let walls = [self.walls.open.take(), self.walls.folds.take()];
        for gallery in walls.into_iter().flatten() {
            self.free_wall(gallery, cx);
        }
    }

    pub(super) fn piece(&self, i: usize) -> Option<&Piece> {
        self.walls.open.as_ref()?.pieces.get(i)
    }

    /// Where a page is opened from that is one of these.
    pub(super) fn slot_in_wall(&self, wanted: u64) -> Option<Rect> {
        let gallery = self.walls.open.as_ref()?;
        let i = gallery.pieces.iter().position(|p| key(&p.id) == wanted)?;
        let large = gallery.large.as_ref().filter(|large| large.of == i);
        let at = large.map_or_else(|| gallery.rect(i), |large| gallery.staged(large));
        // One that was scrolled away comes from the edge it went over.
        let most = (gallery.at.end().y - at.size.y).max(gallery.at.origin.y);
        let y = at.origin.y.clamp(gallery.at.origin.y, most);
        Some(self.world(Rect::new(at.origin.x, y, at.size.x, at.size.y)))
    }

    /// The page of the subject a coded address is on.
    pub(in crate::shell) fn subject_for(
        &self,
        card: CardId,
        link: Option<&Url>,
    ) -> Option<&Arc<Subject>> {
        let own = self.subject_of(card)?;
        let wall = self.walls.open.as_ref().and_then(|g| g.subject.as_ref());
        match link {
            Some(link) if !own.contains_action(link) => {
                wall.filter(|wall| wall.contains_action(link))
            }
            _ => Some(own),
        }
    }

    /// What a press on one of them does.
    pub(in crate::shell) fn press_piece(&mut self, i: usize, cx: &mut Context<Self>) {
        let is_film = self.piece(i).is_some_and(|piece| piece.clip.is_some());
        if is_film {
            return self.choose(Spot::Piece(i), Wish::Open, cx);
        }
        self.enlarge(i, cx);
    }

    fn enlarge(&mut self, i: usize, cx: &mut Context<Self>) {
        let takes = takes(self, cx);
        let Some(piece) = self.piece(i) else { return };
        let full = piece.full.clone();
        // It is not shown larger than it is.
        let small = piece.picture.as_ref();
        let small = small.and_then(|picture| self.reads.still(&picture.url));
        let real = piece
            .wide
            .filter(|_| full.is_some())
            .map(|wide| wide as f32);
        let real = real.or(small.map(|image| image.size(0).width.0 as f32));
        let most = real.unwrap_or_default().max(LEAST);
        let Some(gallery) = &mut self.walls.open else {
            return;
        };
        gallery.message_focused = false;
        match gallery.large.as_mut().filter(|large| large.turn.to == 1.) {
            Some(large) if large.of == i => {
                self.shrink(cx);
                return;
            }
            Some(large) => {
                let mut was = Turn::still(1.);
                was.turn(0., takes.mul_f32(0.6));
                large.was = Some((large.of, large.most, was));
                (large.of, large.most) = (i, most);
            }
            None => {
                let mut turn = Turn::still(0.);
                turn.turn(1., takes);
                gallery.large = Some(Large {
                    of: i,
                    most,
                    turn,
                    was: None,
                });
            }
        }
        self.cursor = Some(Spot::Piece(i));
        self.over = None;
        if let Some(full) = full {
            self.load(&full, WHOLE, cx);
        }
        self.bring(i);
        cx.notify();
    }

    /// Scrolls so that it is seen in the wall.
    fn bring(&mut self, i: usize) {
        let Some(gallery) = &mut self.walls.open else {
            return;
        };
        let Some(at) = gallery.places.get(i).copied() else {
            return;
        };
        let view = gallery.view();
        let to = if at.origin.y < view.origin.y {
            at.origin.y - 16.
        } else if at.end().y > view.end().y {
            at.end().y + 16. - view.size.y
        } else {
            return;
        };
        gallery.scroll_to(to);
    }

    fn press_wall_message(&mut self, ticket: u64, cx: &mut Context<Self>) {
        let Some(subject) = self.subject().cloned() else {
            return;
        };
        let open = self.walls.open.as_mut();
        let Some(gallery) = open.filter(|g| g.ticket == ticket) else {
            return;
        };
        let of = gallery.of;
        match gallery.came {
            Came::Consent if gallery.large.is_none() => {
                let kind = match of {
                    Grow::Videos => zephium_search::Kind::Video,
                    _ => zephium_search::Kind::Image,
                };
                if let Some(page) = subject.spread_page(kind) {
                    self.open_engine(page, Wish::Whole, cx);
                }
            }
            Came::Not => {
                gallery.came = Came::Asked;
                cx.emit(Spread {
                    subject,
                    of,
                    ticket,
                });
                cx.notify();
            }
            _ => {}
        }
    }

    /// The keys of the wall. False for those that are not its own.
    pub(super) fn wall_key(&mut self, pressed: &str, whole: bool, cx: &mut Context<Self>) -> bool {
        if !self.is_spread() {
            return false;
        }
        let Some(gallery) = self.walls.open.as_mut() else {
            return false;
        };
        let count = gallery.pieces.len();
        let view = gallery.at.size.y;
        if let Some(large) = gallery.large.as_ref().filter(|large| large.turn.to == 1.) {
            let of = large.of;
            match pressed {
                "right" | "down" if of + 1 < count => self.enlarge(of + 1, cx),
                "left" | "up" if of > 0 => self.enlarge(of - 1, cx),
                "left" | "right" | "up" | "down" => {}
                "enter" if whole => self.choose(Spot::Piece(of), Wish::Whole, cx),
                "enter" => self.choose(Spot::Piece(of), Wish::Open, cx),
                "k" => self.choose(Spot::Piece(of), Wish::Keep, cx),
                "space" | "escape" => _ = self.shrink(cx),
                _ => return false,
            }
            return true;
        }
        if gallery.came == Came::Consent {
            let ticket = gallery.ticket;
            if gallery.message_focused && pressed == "enter" {
                self.press_wall_message(ticket, cx);
                return true;
            }
            if pressed == "tab" {
                gallery.message_focused = !gallery.message_focused;
                if gallery.message_focused {
                    gallery.scroll_to(f32::MAX);
                    self.cursor = None;
                }
                cx.notify();
                return true;
            }
            gallery.message_focused = false;
        }
        let at = match self.cursor {
            Some(Spot::Piece(i)) if i < count => Some(i),
            Some(Spot::Piece(_)) | None => None,
            Some(spot) => return self.enter_wall(spot, pressed, cx),
        };
        let way = match pressed {
            "left" => Some(Way::Left),
            "right" => Some(Way::Right),
            "up" => Some(Way::Up),
            "down" => Some(Way::Down),
            _ => None,
        };
        let scroll = |this: &mut Self, to: f32| {
            if let Some(gallery) = &mut this.walls.open {
                gallery.scroll_to(to);
            }
        };
        let from = gallery.scroll;
        match (way, pressed) {
            (Some(way), _) => {
                let first = || {
                    let mut places = gallery.places.iter();
                    let seen = places.position(|place| place.origin.y >= from - 1.);
                    seen.unwrap_or_default()
                };
                let to = match at {
                    None => Spot::Piece(first()),
                    Some(at) => {
                        let places = gallery.places.iter().enumerate();
                        let spots: Vec<_> = places.map(|(i, r)| (Spot::Piece(i), *r)).collect();
                        next(&spots, Spot::Piece(at), way)
                    }
                };
                // From its left edge the way leads back into the search.
                if way == Way::Left && Some(to) == self.cursor {
                    self.leave_wall(at.unwrap_or_default(), cx);
                    return true;
                }
                self.cursor = (count > 0).then_some(to);
                self.over = None;
                if let Spot::Piece(i) = to {
                    self.bring(i);
                }
            }
            (_, "enter") if at.is_some() && whole => {
                self.choose(Spot::Piece(at.unwrap_or_default()), Wish::Whole, cx);
            }
            (_, "enter") if at.is_some() => self.press_piece(at.unwrap_or_default(), cx),
            (_, "k") if at.is_some() => {
                self.choose(Spot::Piece(at.unwrap_or_default()), Wish::Keep, cx);
            }
            (_, "space" | "pagedown") => scroll(self, from + view * 0.85),
            (_, "pageup") => scroll(self, from - view * 0.85),
            (_, "home") => scroll(self, 0.),
            (_, "end") => scroll(self, f32::MAX),
            (_, "escape") => self.close_wall(cx),
            _ => return false,
        }
        cx.notify();
        true
    }

    /// From the right edge of the search the way leads into the wall.
    fn enter_wall(&mut self, from: Spot, pressed: &str, cx: &mut Context<Self>) -> bool {
        if pressed == "escape" {
            self.close_wall(cx);
            return true;
        }
        let spots: Vec<_> = self.laid.spots.iter().map(|(s, _, r)| (*s, *r)).collect();
        if pressed != "right" || next(&spots, from, Way::Right) != from {
            return false;
        }
        let y = self.rect(from).unwrap_or_default().center().y;
        let Some(gallery) = &self.walls.open else {
            return false;
        };
        let view = gallery.view();
        let seen = (0..gallery.places.len()).filter(|i| gallery.places[*i].overlaps(view));
        let off = |i: &usize| {
            let at = gallery.rest(*i);
            (at.center().y - y).abs() + at.origin.x - gallery.at.origin.x
        };
        let first = seen.min_by(|a, b| off(a).total_cmp(&off(b)));
        self.cursor = first.map(Spot::Piece).or(self.cursor);
        cx.notify();
        true
    }

    fn leave_wall(&mut self, at: usize, cx: &mut Context<Self>) {
        let Some(gallery) = &self.walls.open else {
            return;
        };
        let y = gallery.rest(at).center().y;
        let spots = self.laid.spots.iter();
        let spots = spots.filter(|(spot, ..)| !matches!(spot, Spot::Name | Spot::Past(_)));
        let off = |at: &Rect| (at.center().y - y).abs() - at.end().x * 0.2;
        let near = spots.min_by(|a, b| off(&a.2).total_cmp(&off(&b.2)));
        if let Some((spot, ..)) = near {
            self.go(*spot, cx);
        }
    }

    fn scroll_wall(&mut self, e: &ScrollEvent, window: &mut Window, cx: &mut Context<Self>) {
        let zoom = self.canvas.read(cx).camera().zoom();
        let line = text::body().line * 2.;
        let by = e
            .delta
            .pixel_delta_for_viewport(line, window.viewport_size());
        if e.modifiers.control || e.modifiers.platform {
            let at = Point::new(e.position.x.into(), e.position.y.into());
            let factor = (f32::from(by.y) * 0.004).exp();
            self.canvas
                .update(cx, |canvas, cx| canvas.zoom_at(at, factor, false, cx));
        } else if let Some(gallery) = &mut self.walls.open
            && gallery.large.is_none()
            && gallery.scroll_to(gallery.scroll - f32::from(by.y) / zoom)
        {
            gallery.message_focused = false;
            cx.notify();
        }
        cx.stop_propagation();
    }

    /// The walls, the one that goes under the one that is open.
    pub(super) fn wall_things(
        &mut self,
        sight: &Sight,
        out: &mut Vec<AnyElement>,
        cx: &mut Context<Self>,
    ) {
        self.settle_wall(cx);
        let is_open = self.walls.open.is_some();
        if let Some(folds) = self.walls.folds.take() {
            match folds.moves() {
                true => {
                    self.draw_wall(&folds, sight, out, cx);
                    if !is_open {
                        let seen = fades(folds.here.value()).1;
                        self.draw_names(&folds, seen, sight, out, cx);
                    }
                    self.walls.folds = Some(folds);
                }
                false => self.free_wall(folds, cx),
            }
        }
        if let Some(mut gallery) = self.walls.open.take() {
            if let Some(large) = &mut gallery.large {
                large.was.take_if(|(.., turn)| !turn.moves());
            }
            gallery
                .large
                .take_if(|large| large.turn.to == 0. && !large.turn.moves());
            self.want(&gallery, cx);
            self.draw_wall(&gallery, sight, out, cx);
            let bare = 1. - gallery.covered.value();
            let seen = match self.walls.folds.is_some() {
                // The names stay when the other one is pressed.
                true => bare,
                false => bare * fades(gallery.here.value()).1,
            };
            self.draw_names(&gallery, seen, sight, out, cx);
            self.walls.open = Some(gallery);
        }
    }

    /// Asks for the pictures that are seen or come next, and holds on to them.
    fn want(&mut self, gallery: &Gallery, cx: &mut Context<Self>) {
        if gallery.covered.value() >= 1. {
            return;
        }
        let near = Point::new(0., gallery.at.size.y / 2.);
        let near = gallery.view().expand(near);
        for (piece, _) in (gallery.pieces.iter().zip(&gallery.places)).filter(|(_, place)| {
            let place = place.origin.y..place.end().y;
            place.end > near.origin.y && place.start < near.end().y
        }) {
            if let Some(picture) = &piece.picture {
                self.load(&picture.url, SMALL, cx);
                self.reads.show(&picture.url);
            }
            if let Some(clip) = &piece.clip {
                if let Some(sharp) = clip.sharper().filter(|_| self.may_ask_films(false)) {
                    self.load(&sharp, SMALL, cx);
                    self.reads.show(&sharp);
                }
                if let Some(icon) = &clip.icon {
                    self.reads.show(icon);
                }
            }
        }
        if let Some(large) = &gallery.large {
            for i in [Some(large.of), large.was.map(|(i, ..)| i)]
                .into_iter()
                .flatten()
            {
                if let Some(full) = gallery.pieces.get(i).and_then(|piece| piece.full.as_ref()) {
                    self.reads.show(full);
                }
            }
        }
    }

    pub(super) fn still_of_piece(&self, piece: &Piece) -> Still {
        if let Some(clip) = &piece.clip {
            return match self.still_of(clip) {
                Still::None if clip.picture.is_some() => Still::Coming,
                still => still,
            };
        }
        let Some(picture) = &piece.picture else {
            return Still::None;
        };
        match self.still_at(picture.url.clone()) {
            Still::None if !self.reads.is_lost(&picture.url) => Still::Coming,
            still => still,
        }
    }

    fn draw_wall(
        &self,
        gallery: &Gallery,
        sight: &Sight,
        out: &mut Vec<AnyElement>,
        cx: &mut Context<Self>,
    ) {
        let (scale, look) = (sight.scale, &sight.look);
        let here = gallery.here.value();
        let bare = 1. - gallery.covered.value();
        let shown = bare
            * match gallery.closes() {
                true => fades(1. - here).0,
                // What stood there goes first.
                false => fades(here).1,
            };
        let large = gallery.large.as_ref();
        let grown = large.map_or(0., |large| large.turn.value());
        let around = 1. - zephium_ui::movement::arrival(grown / 0.6, 0.);
        let whole = self.world(Rect::new(
            gallery.at.origin.x - PAD,
            gallery.at.origin.y - 2.,
            gallery.at.size.x + 2. * PAD,
            gallery.at.size.y,
        ));
        if !sight.seen.overlaps(whole) || bare <= 0. {
            return;
        }
        // It goes on to the lower edge of the window.
        let end = sight.seen.end().y.max(whole.end().y);
        let whole = match gallery.ends {
            true => whole,
            false => Rect::new(
                whole.origin.x,
                whole.origin.y,
                whole.size.x,
                end - whole.origin.y,
            ),
        };
        let frame = sight.at(whole);
        let is_still = !gallery.closes() && grown <= 0. && bare >= 1.;
        let seen = Rect::new(-PAD, gallery.scroll - 2., whole.size.x, whole.size.y);
        let mut inside = Vec::new();
        let mut flying = Vec::new();
        for (i, piece) in gallery.pieces.iter().enumerate() {
            let Some(place) = gallery.places.get(i).copied() else {
                break;
            };
            let flies = gallery.flies(i);
            let is_seen = flies || place.overlaps(seen) && around > 0.;
            if !is_seen || large.is_some_and(|large| large.of == i) {
                continue;
            }
            let come = match i >= gallery.new.0 {
                true => gallery.new.1.value(),
                false => 1.,
            };
            let shelf = Shelf {
                open: false,
                over: is_still && self.over == Some(Spot::Piece(i)),
                focused: is_still && self.cursor == Some(Spot::Piece(i)),
            };
            let still = self.still_of_piece(piece);
            let at = gallery.rect(i);
            if flies {
                let corner = match gallery.is_films() {
                    true => radius::card(),
                    false => radius::groove(),
                };
                let pane = Pane {
                    still,
                    corner,
                    scale,
                };
                let el = placed(div(), sight.at(self.world(at))).opacity(bare);
                flying.push(el.child(pane).into_any_element());
                // The words of a film come in where they stay.
                if gallery.is_films() && !gallery.closes() {
                    let seen = fades(here).1;
                    let card = self.film(piece, Still::Away, shelf, scale);
                    let at = place.translated(gallery.at.origin - Point::new(0., gallery.scroll));
                    let at = sight.at(self.world(at));
                    let at = at.translated(Point::default() - frame.origin);
                    if let Some(mut card) = card {
                        card.wide = place.size.x - 2. * PAD;
                        let el = placed(div(), at).opacity(seen * bare).child(card);
                        inside.push(el.into_any_element());
                    }
                }
                continue;
            }
            // The place of its card moves as its still does.
            let at = match gallery.is_films() {
                true => {
                    let still = still_in(Rect::new(0., 0., place.size.x, place.size.y));
                    let corner = at.origin - still.origin;
                    Rect::new(corner.x, corner.y, place.size.x, place.size.y)
                }
                false => at,
            };
            let at = sight.at(self.world(at));
            let at = at.translated(Point::default() - frame.origin);
            let title: SharedString = piece.title.clone().into();
            let told = gallery
                .told
                .then(|| self.line_of(piece, still.clone(), shelf, scale));
            let film = self.film(piece, still.clone(), shelf, scale);
            let face = match (told.flatten(), film) {
                (Some(mut row), _) => {
                    row.wide = place.size.x - 2. * PAD;
                    row.icon = row.icon.map(|icon| self.icons.tune(icon, look.is_dark()));
                    row.into_any_element()
                }
                (None, Some(mut card)) => {
                    card.wide = place.size.x - 2. * PAD;
                    card.icon = card.icon.map(|icon| self.icons.tune(icon, look.is_dark()));
                    card.into_any_element()
                }
                (None, None) => {
                    let leads = match piece.site.is_empty() {
                        true => title.clone(),
                        false => piece.site.clone().into(),
                    };
                    let tint = piece.tint.filter(|_| matches!(still, Still::Coming));
                    let tint = tint.map(|[r, g, b]| gpui::Rgba {
                        r: f32::from(r) / 255.,
                        g: f32::from(g) / 255.,
                        b: f32::from(b) / 255.,
                        a: 0.22,
                    });
                    let shot = Shot {
                        picture: still,
                        leads,
                        shelf,
                        scale,
                    };
                    div()
                        .size_full()
                        .rounded(scale.of(radius::groove()))
                        .when_some(tint, |el, tint| el.bg(tint))
                        .child(shot)
                        .into_any_element()
                }
            };
            let tile = placed(div(), at).opacity(shown * around * come).child(face);
            let (spot, id) = (Spot::Piece(i), key(&piece.id));
            // What can be done with it stands on its picture.
            let acts = shelf.over && !gallery.told;
            let acts = acts && sight.scale.0 > 0.7 && self.has_hold(spot, place);
            inside.push(match is_still {
                true => self
                    .wire(tile, spot, id, title, cx)
                    .when(acts, |el| {
                        el.child(self.actions(spot, id, place.size.x, scale, cx))
                    })
                    .children(self.order(spot, scale))
                    .into_any_element(),
                false => tile.into_any_element(),
            });
        }
        if gallery.came.has_message() && !gallery.here.moves() {
            let seen = shown * around * gallery.says.value();
            inside.extend(self.not_whole(gallery, sight, frame, seen, cx));
        }
        let wall = placed(div(), frame)
            .id(("wall", gallery.ticket))
            .overflow_hidden();
        let wall = match gallery.closes() || bare < 1. {
            true => wall,
            false => wall
                .occlude()
                .on_scroll(cx.listener(Self::scroll_wall))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, window, cx| {
                        this.focus.focus(window, cx);
                        window.prevent_default();
                        cx.stop_propagation();
                    }),
                )
                // Beside the large one is the way back.
                .on_click(cx.listener(|this, _, _, cx| {
                    this.shrink(cx);
                })),
        };
        out.push(wall.children(inside).into_any_element());
        out.extend(flying);
        if let Some(large) = large {
            let seen = match gallery.flies(large.of) {
                true => bare,
                false => shown,
            };
            self.draw_large(gallery, large, seen, sight, out, cx);
        }
    }

    /// Says that there may be more, where it could not be read.
    fn not_whole(
        &self,
        gallery: &Gallery,
        sight: &Sight,
        frame: Rect,
        seen: f32,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let scale = sight.scale;
        let consent = gallery.came == Came::Consent;
        let action = if consent {
            "Open the page"
        } else {
            "Try again"
        };
        let again = Press {
            words: action.into(),
            sign: None,
            main: false,
            shelf: Shelf {
                focused: gallery.message_focused,
                ..Shelf::default()
            },
            scale,
        };
        let wide = again.width(cx);
        let y = gallery.high + if gallery.high > 0. { UNDER } else { 0. } - gallery.scroll;
        let at = Rect::new(0., y, gallery.at.size.x, Press::HEIGHT);
        let at = sight.at(self.world(at.translated(gallery.at.origin)));
        let at = at.translated(Point::default() - frame.origin);
        let words = match (gallery.of, gallery.pieces.is_empty()) {
            _ if consent => Self::CONSENT,
            (Grow::Videos, false) => "The other videos didn’t come.",
            (Grow::Videos, true) => "The videos didn’t come.",
            (Grow::News, false) => "The other news didn’t come.",
            (Grow::News, true) => "The news didn’t come.",
            (_, false) => "The other pictures didn’t come.",
            (_, true) => "The pictures didn’t come.",
        };
        let ticket = gallery.ticket;
        let press = div()
            .id("wall-again")
            .role(Role::Button)
            .aria_label(action)
            .cursor_pointer()
            .flex_none()
            .w(scale.at(wide))
            .h(scale.at(Press::HEIGHT))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.press_wall_message(ticket, cx);
            }))
            .child(again);
        let row = placed(div(), at)
            .opacity(seen)
            .flex()
            .items_center()
            .gap(scale.at(16.))
            .child(say(
                words,
                text::body(),
                if consent { 2 } else { 1 },
                sight.look.ink.secondary,
                scale,
            ))
            .child(press);
        Some(row.into_any_element())
    }

    /// The one that is looked at, with what is known of it and the way to its
    /// page.
    fn draw_large(
        &self,
        gallery: &Gallery,
        large: &Large,
        seen: f32,
        sight: &Sight,
        out: &mut Vec<AnyElement>,
        cx: &mut Context<Self>,
    ) {
        let scale = sight.scale;
        let grown = large.turn.value();
        let pane = |still: Still| Pane {
            still,
            corner: radius::groove(),
            scale,
        };
        let picture = |i: usize, at: Rect, seen: f32| {
            let piece = gallery.pieces.get(i)?;
            let full = piece.full.as_ref();
            let full = full.map(|full| self.still_at(full.clone()));
            let full = full.filter(|full| matches!(full, Still::Ready { .. }));
            let el = placed(div(), sight.at(self.world(at))).opacity(seen);
            let el = el.child(pane(self.still_of_piece(piece)));
            Some(el.children(full.map(|full| {
                let over = div().absolute().top_0().left_0().size_full();
                over.child(pane(full))
            })))
        };
        if let Some((was, most, turn)) = large.was {
            let at = gallery.stage(was, most).0;
            out.extend(picture(was, at, seen * turn.value()).map(IntoElement::into_any_element));
        }
        let new = large.was.map_or(1., |(.., turn)| 1. - turn.value());
        let is_open = large.turn.to == 1. && !gallery.closes();
        let of = large.of;
        let back = cx.listener(move |this, e: &ClickEvent, _, cx| {
            if e.click_count() == 1 {
                this.shrink(cx);
            }
        });
        out.extend(picture(of, gallery.staged(large), seen * new).map(|el| {
            let el = el.id("large").occlude();
            match is_open {
                true => el.cursor_pointer().on_click(back).into_any_element(),
                false => el.into_any_element(),
            }
        }));
        let Some(piece) = gallery.pieces.get(of) else {
            return;
        };
        // What is told comes once the picture has its place.
        let told = zephium_ui::movement::arrival((grown - 0.55) / 0.45, 0.);
        let told = told * seen * if is_open { new } else { 1. };
        if told <= 0. {
            return;
        }
        let (stage, beside) = gallery.stage(of, large.most);
        let site = match piece.site.is_empty() {
            true => piece.url.as_ref().and_then(|url| url.host_str()),
            false => Some(piece.site.as_str()),
        };
        let icon = piece.url.as_ref().and_then(|url| self.site_icon(url, None));
        let words = WallTold {
            title: piece.title.clone().into(),
            site: site.unwrap_or_default().to_owned().into(),
            icon: icon.map(|icon| self.icons.tune(icon, sight.look.is_dark())),
            most: if beside { 4 } else { 1 },
            scale,
        };
        let open = |shelf| Press {
            words: "Open page".into(),
            sign: None,
            main: false,
            shelf,
            scale,
        };
        let has_page = piece.url.is_some();
        let page = if has_page {
            open(Shelf::default()).width(cx)
        } else {
            0.
        };
        let row = page + 16. + 2. * WallButton::SIDE + 4.;
        let end = gallery.at.end().x;
        let (told_at, y, x) = match beside {
            true => {
                let x = stage.end().x + APART;
                let high = words.height(end - x, cx);
                let at = Rect::new(x, stage.origin.y, end - x, high);
                (at, at.end().y + 20., x)
            }
            false => {
                let y = stage.end().y + OVER;
                let x = stage.end().x.max(stage.origin.x + 460.).min(end) - row;
                let at = Rect::new(
                    stage.origin.x,
                    y,
                    x - stage.origin.x - 24.,
                    WallTold::HEIGHT,
                );
                (at, y + (WallTold::HEIGHT - Press::HEIGHT) / 2., x)
            }
        };
        let el = placed(div(), sight.at(self.world(told_at)));
        out.push(el.opacity(told).child(words).into_any_element());
        let mut buttons = Vec::new();
        // The way to its page stands first where one reads on from its words.
        let steps = if beside { x + page + 16. } else { x };
        let first = if beside { x } else { x + row - page };
        if has_page {
            let at = Rect::new(first, y, page, Press::HEIGHT);
            buttons.push((Hold::Page, at, "Open page"));
        }
        let y = y + (Press::HEIGHT - WallButton::SIDE) / 2.;
        let step = |n: f32| {
            let x = steps + n * (WallButton::SIDE + 4.);
            Rect::new(x, y, WallButton::SIDE, WallButton::SIDE)
        };
        if of > 0 {
            buttons.push((Hold::Before, step(0.), "Previous picture"));
        }
        if of + 1 < gallery.pieces.len() {
            buttons.push((Hold::After, step(1.), "Next picture"));
        }
        for (hold, at, name) in buttons {
            let shelf = Shelf {
                over: self.walls.over == Some(hold),
                ..Shelf::default()
            };
            let face = match hold {
                Hold::Page => open(shelf).into_any_element(),
                _ => WallButton {
                    sign: match hold {
                        Hold::Before => Sign::Previous,
                        _ => Sign::Next,
                    },
                    shelf,
                    scale,
                }
                .into_any_element(),
            };
            let el = placed(div(), sight.at(self.world(at)))
                .opacity(told)
                .child(face);
            out.push(self.wire_hold(el, hold, name.into(), cx));
        }
    }

    /// What the wall is of, the other one there is, and the way out.
    fn draw_names(
        &self,
        gallery: &Gallery,
        seen: f32,
        sight: &Sight,
        out: &mut Vec<AnyElement>,
        cx: &mut Context<Self>,
    ) {
        if seen <= 0. {
            return;
        }
        let scale = sight.scale;
        let y = gallery.at.origin.y - OVER - WallName::HEIGHT;
        let mut x = gallery.at.origin.x - 10.;
        for of in self.walls_of() {
            let hold = Hold::Wall(of);
            let name = WallName {
                name: of.name().into(),
                on: gallery.of == of,
                shelf: Shelf {
                    over: self.walls.over == Some(hold),
                    ..Shelf::default()
                },
                scale,
            };
            let wide = name.width(cx);
            let at = Rect::new(x, y, wide, WallName::HEIGHT);
            x += wide + 2.;
            let el = placed(div(), sight.at(self.world(at)))
                .opacity(seen)
                .child(name);
            out.push(self.wire_hold(el, hold, of.name().into(), cx));
        }
        let side = WallButton::SIDE;
        let at = Rect::new(gallery.at.end().x - side + 8., y, side, side);
        let close = WallButton {
            sign: Sign::Close,
            shelf: Shelf {
                over: self.walls.over == Some(Hold::Out),
                ..Shelf::default()
            },
            scale,
        };
        let el = placed(div(), sight.at(self.world(at)))
            .opacity(seen)
            .child(close);
        out.push(self.wire_hold(el, Hold::Out, "Close".into(), cx));
    }

    fn wire_hold(
        &self,
        el: gpui::Div,
        hold: Hold,
        name: SharedString,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id: SharedString = format!("wall-{hold:?}").into();
        el.id(id)
            .role(Role::Button)
            .aria_label(name)
            .cursor_pointer()
            .occlude()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    this.focus.focus(window, cx);
                    window.prevent_default();
                    cx.stop_propagation();
                }),
            )
            .on_hover(cx.listener(move |this, inside: &bool, _, cx| {
                let next = inside.then_some(hold);
                if this.walls.over != next && (*inside || this.walls.over == Some(hold)) {
                    this.walls.over = next;
                    cx.notify();
                }
            }))
            .on_click(cx.listener(move |this, _, _, cx| {
                let Some(gallery) = &this.walls.open else {
                    return;
                };
                let large = gallery.large.as_ref();
                let large = large.map(|large| large.of);
                match (hold, large) {
                    (Hold::Wall(of), _) => this.grow(of, cx),
                    (Hold::Out, _) => _ = this.step_out(cx),
                    (Hold::Page, Some(i)) => this.choose(Spot::Piece(i), Wish::Open, cx),
                    (Hold::Before, Some(i)) => this.enlarge(i.saturating_sub(1), cx),
                    (Hold::After, Some(i)) => this.enlarge(i + 1, cx),
                    _ => {}
                }
            }))
            .into_any_element()
    }

    /// Whether the rest of it came, once that is known.
    #[cfg(any(test, feature = "check-app"))]
    pub(in crate::shell) fn wall_came(&self) -> Option<bool> {
        let gallery = self.walls.open.as_ref()?;
        (gallery.came != Came::Asked).then_some(gallery.came == Came::Whole)
    }

    /// What the open one was asked for with, and how many are in it.
    #[cfg(any(test, feature = "check-app"))]
    pub(in crate::shell) fn wall_state(&self) -> Option<(u64, usize)> {
        let open = self.walls.open.as_ref();
        open.map(|gallery| (gallery.ticket, gallery.pieces.len()))
    }
}

/// What can be pressed around the pictures.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Hold {
    Wall(Grow),
    Out,
    Page,
    Before,
    After,
}
