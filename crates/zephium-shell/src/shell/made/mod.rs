//! A piece of work as it stands on the canvas: the blocks it is made of, from
//! the left to the right, with the lines between what belongs together. It is
//! one thing of its row and draws itself in the room it asked for.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{
    div, AnyElement, App, Context, EventEmitter, InteractiveElement as _, IntoElement,
    ParentElement, Render, RenderImage, SharedString, Styled, Window,
};
use zephium_canvas::model::rows::Wants;
use zephium_canvas::model::{Point, Rect};
use zephium_canvas::{Front, Seen, Stands, Weight};
use zephium_host::cards::runs::blocks::{self, Board, Got, Made, Planned, Turn, Want, What};
use zephium_ui::parts::block::{Crown, Deed, Does};
use zephium_ui::parts::found::{cables, width, Cable, Scale, Still, Whose};
use zephium_ui::tokens::{motion, text, ActiveLook as _};

use super::answer::Source;
use crate::shell::icons::Icons;

mod draw;
mod ground;
mod lay;
mod looks;
use lay::Wish;
use looks::{From, Looks};

/// What somebody wants of a piece of work that only the rest of the window
/// or the product can do.
#[derive(Clone, Debug)]
pub enum MadeIntent {
    /// Something in a block was changed by hand.
    Turned { block: String, turn: Turn },
    /// A page behind it.
    Open(String),
}

/// What stands over all of it: what they are told in one breath, or while
/// the work goes on, what is being done.
#[derive(Clone, Default)]
pub struct Head {
    pub says: SharedString,
    pub why: SharedString,
    /// What nobody found of it, as we say it ourselves.
    pub open: SharedString,
}

/// From the head to the first block.
const UNDER: f32 = 44.;
/// How long a letter says that it was copied.
const COPIED: Duration = Duration::from_secs(2);
/// The least room for what is said over it.
pub(in crate::shell) const CROWN: f32 = 760.;
pub(in crate::shell) use lay::BESIDE;
/// How much larger the block is that they came for.
const GRAND: f32 = 1.25;

pub struct MadeView {
    head: Head,
    made: Vec<Made>,
    got: Vec<(Want, Got)>,
    /// What is announced and not there yet.
    planned: Vec<Planned>,
    /// In which order all of it stands.
    order: Vec<Planned>,
    /// Where the columns of what stands apart begin.
    apart: HashMap<String, f32>,
    sources: Vec<Source>,
    works: bool,
    language: String,
    looks: Looks,
    grounds: ground::Grounds,
    /// Marks of sites, as they can be seen on this ground.
    icons: Icons,
    dark: bool,
    seen: Seen,
    /// When each was first there.
    came: HashMap<String, Instant>,
    /// Where one is in a case that is followed, and since when.
    steps: HashMap<String, (usize, Instant)>,
    /// When the last word over it was there, if that was seen to come.
    ended: Option<Instant>,
    /// The part of a drawing that is open.
    open: HashMap<String, usize>,
    /// The column a table is ordered by, and whether from the most down.
    sorted: HashMap<String, (usize, bool)>,
    /// The letter that was copied a moment ago, until that is no more said.
    copied: Option<(String, gpui::Task<()>)>,
    /// As it was last laid out. What waits for something has no place yet.
    laid: Vec<Option<Rect>>,
    /// Itself, for what is moved by hand.
    mover: Option<gpui::WeakEntity<Self>>,
}

impl EventEmitter<MadeIntent> for MadeView {}

/// How far something has come into its place.
fn rises(since: Duration, still: bool) -> f32 {
    let part = (since.as_secs_f32() / motion::open().as_secs_f32()).min(1.);
    match still {
        true => 1.,
        false => 1. - (1. - part).powi(3),
    }
}

/// What the place kept for a part is called, beside the part itself.
fn kept(planned: &Planned) -> String {
    format!("{} to come", planned.id)
}

/// How long one takes to go from one part of a drawing to the next.
fn follows() -> Duration {
    motion::open() * 2
}

impl MadeView {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            head: Head::default(),
            made: vec![],
            got: vec![],
            planned: vec![],
            order: vec![],
            apart: HashMap::new(),
            sources: vec![],
            works: false,
            language: "en".into(),
            looks: Looks::default(),
            grounds: ground::Grounds::default(),
            icons: Icons::default(),
            dark: false,
            seen: Seen {
                zoom: 1.,
                near: true,
                ..Seen::default()
            },
            came: HashMap::new(),
            steps: HashMap::new(),
            ended: None,
            open: HashMap::new(),
            sorted: HashMap::new(),
            copied: None,
            laid: vec![],
            mover: Some(cx.entity().downgrade()),
        }
    }

    pub fn set_reader(&mut self, reader: Option<Arc<zephium_search::Pictures>>) {
        self.looks.set_reader(reader);
    }

    /// Who draws its maps, if anybody may.
    pub fn set_atlas(&mut self, atlas: Option<Arc<zephium_host::maps::Atlas>>) {
        self.grounds.atlas = atlas;
    }

    /// What is still to come, as it was announced. It is seen with what is
    /// shown next.
    pub fn announce(&mut self, planned: Vec<Planned>, order: Vec<Planned>) {
        (self.planned, self.order) = (planned, order);
    }

    /// Where a part stands among all that was announced.
    fn rank(&self, id: &str) -> Option<usize> {
        self.order.iter().position(|one| one.id == id)
    }

    /// Shows this from now on. What was there before stays where it is.
    pub fn show(
        &mut self,
        head: Head,
        made: Vec<Made>,
        got: Vec<(Want, Got)>,
        sources: Vec<Source>,
        works: bool,
        cx: &mut Context<Self>,
    ) {
        let now = Instant::now();
        for block in &made {
            // What was announced has kept its place and is only now there.
            if !self.made.iter().any(|m| m.id == block.id) {
                self.came.insert(block.id.clone(), now);
            }
        }
        for one in &self.planned {
            self.came.entry(kept(one)).or_insert(now);
        }
        for (made, place) in self.made.iter().zip(&self.laid) {
            if let (Some(_), Some(place)) = (self.is_apart(&made.id), place) {
                self.apart.insert(made.id.clone(), place.origin.x);
            }
        }
        if self.works && !works && !self.made.is_empty() {
            self.ended = Some(now);
        }
        (self.head, self.works) = (head, works);
        (self.made, self.got, self.sources) = (made, got, sources);
        self.laid = self.places(cx);
        cx.notify();
    }

    #[cfg(test)]
    pub fn picture(&mut self, page: bool, url: &str, image: image::RgbaImage, dark: bool) {
        let url = url.to_owned();
        let from = if page {
            From::Page(url)
        } else {
            From::Picture(url)
        };
        self.looks.show(from, image, dark);
    }

    #[cfg(test)]
    pub fn stand_at(&mut self, block: &str, step: usize) {
        let past = Instant::now() - follows();
        self.steps.insert(block.to_owned(), (step, past));
    }

    fn board(&self) -> Board<'_> {
        Board {
            made: &self.made,
            got: &self.got,
            language: &self.language,
            works: self.works,
        }
    }

    fn whose(&self, page: Option<u16>) -> Whose {
        let source = page.and_then(|n| self.sources.get(usize::from(n).checked_sub(1)?));
        source.map_or_else(Whose::default, |s| Whose {
            name: s.site.clone(),
            icon: (s.icon.clone()).map(|icon| self.icons.tune(icon, self.dark)),
        })
    }

    /// The one block they came for. It is larger than what supports it.
    fn grand(&self, made: &Made) -> bool {
        let loud = |m: &&Made| {
            !matches!(
                m.what,
                What::Control(_) | What::Weather(_) | What::Map(_) | What::Chart(_)
            )
        };
        let first = self.made.iter().find(loud);
        first.is_some_and(|m| m.id == made.id) && self.grand_to_come().is_none()
    }

    /// The same where it is announced and not there yet. What is there before
    /// it doesn't take its place.
    fn grand_to_come(&self) -> Option<usize> {
        let quiet = |p: &Planned| matches!(&*p.block, "weather" | "map" | "chart");
        let (at, one) = { self.planned.iter().enumerate() }.find(|(_, p)| !quiet(p))?;
        let own = self.rank(&one.id);
        let loud = |m: &&Made| !matches!(m.what, What::Control(_));
        let mut before = self.made.iter().filter(loud);
        let is_first = match own {
            Some(_) => !before.any(|m| self.rank(&m.id) < own),
            None => before.next().is_none(),
        };
        is_first.then_some(at)
    }

    /// How large a block is drawn beside the others.
    fn by(&self, made: &Made) -> f32 {
        // What is moved by hand is read with what it moves.
        let moves = matches!(made.what, What::Control(_)).then(|| {
            let moved = |m: &Made| m.hangs_on(&made.id) && self.grand(m);
            self.made.iter().any(moved)
        });
        match moves.unwrap_or_else(|| self.grand(made)) {
            true => GRAND,
            false => 1.,
        }
    }

    /// The order they stand in: as they came, but what is moved by hand after
    /// what it moves, and not at all while nothing hangs on it.
    fn order(&self) -> Vec<usize> {
        let mut out: Vec<usize> = vec![];
        let control = |m: &Made| matches!(m.what, What::Control(_));
        for (at, made) in self.made.iter().enumerate() {
            if matches!(made.what, What::Map(_)) && !self.mapped(made) {
                continue;
            }
            // It stands once something is there to see, and else not at all.
            if !self.is_shown(made) {
                continue;
            }
            let hangs = |m: &&Made| m.hangs_on(&made.id);
            if control(made) {
                if self.made[..at].iter().any(|m| hangs(&m)) {
                    out.push(at);
                }
                continue;
            }
            out.push(at);
            let before = self.made[..at].iter().enumerate();
            out.extend(before.filter_map(|(n, m)| {
                let first = !self.made[..at].iter().any(|other| other.hangs_on(&m.id));
                (control(m) && first && made.hangs_on(&m.id)).then_some(n)
            }));
        }
        out
    }

    /// Whether there is anything to see in it: a film, a picture that comes,
    /// a line.
    fn is_shown(&self, made: &Made) -> bool {
        if !matches!(made.what, What::Films(_) | What::Pictures(_)) {
            return !matches!(made.what, What::Curve(_)) || self.board().course(made).is_some();
        }
        let clips = self.board().shown(made).unwrap_or_default();
        let comes = |clip: &blocks::Clip| {
            let all: Vec<_> = clip.pictures.iter().map(From::of).collect();
            self.may_show(&all)
        };
        match made.what {
            What::Films(_) => !clips.is_empty(),
            _ => clips.iter().any(comes),
        }
    }

    /// What was there before the one they came for stands in a column of its
    /// own, so that it stays where it is when that one comes.
    fn is_apart(&self, id: &str) -> Option<f32> {
        let at = self.rank(id).filter(|at| *at > 0)?;
        let begins = || self.apart.get(id).copied().unwrap_or_default();
        self.order[at].known.then(begins)
    }

    fn places(&self, cx: &App) -> Vec<Option<Rect>> {
        let order = self.order();
        let wish = |n: usize| {
            let made = &self.made[order[n]];
            let by = self.by(made);
            let (wide, high) = self.size(made, cx);
            let of = made.of.split('.').next().unwrap_or("");
            let before = order.iter().position(|at| self.made[*at].id == of);
            Wish {
                wide: wide * by,
                high: high * by,
                small: matches!(made.what, What::Control(_)),
                // What says more of the one right over it stays under it.
                begins: before.is_some_and(|of| of + 1 != n),
                apart: self.is_apart(&made.id),
            }
        };
        let grand = self.grand_to_come();
        let to_come = |n: usize| {
            let planned = &self.planned[n];
            let grand = grand == Some(n);
            let part = draw::to_come(planned, grand, Scale(1.));
            let by = if grand { GRAND } else { 1. };
            Wish {
                wide: part.wide * by,
                high: part.height() * by,
                small: false,
                begins: !planned.of.is_empty(),
                apart: self.is_apart(&planned.id),
            }
        };
        // What is announced keeps its place before what comes after it, and
        // else stands after all that is there.
        let many = self.made.len();
        let mut all: Vec<(usize, Wish)> = { order.iter().enumerate() }
            .map(|(n, at)| (*at, wish(n)))
            .collect();
        for n in 0..self.planned.len() {
            let own = self.rank(&self.planned[n].id);
            let rank = |at: usize| match at.checked_sub(many) {
                Some(n) => self.rank(&self.planned[n].id),
                None => self.rank(&self.made[at].id),
            };
            let after = |(at, _): &(usize, Wish)| own.is_some() && rank(*at) > own;
            let at = all.iter().position(after).unwrap_or(all.len());
            all.insert(at, (many + n, to_come(n)));
        }
        let over = match self.works {
            true => Crown::height(),
            false => self.crown(Scale(1.)).own(cx),
        };
        let (places, wishes): (Vec<_>, Vec<_>) = all.into_iter().unzip();
        let mut out = vec![None; many + self.planned.len()];
        for (at, place) in places.into_iter().zip(lay::lay(&wishes)) {
            let origin = Point::new(place.origin.x, place.origin.y + over + UNDER);
            out[at] = Some(Rect { origin, ..place });
        }
        out
    }

    fn crown(&self, s: Scale) -> Crown {
        let first = self
            .made
            .iter()
            .zip(&self.laid)
            .find(|(m, _)| self.grand(m));
        let wide = first.and_then(|(_, place)| Some(place.as_ref()?.size.x));
        Crown {
            says: self.head.says.clone(),
            why: self.head.why.clone(),
            open: self.head.open.clone(),
            works: self.works,
            wide: wide.unwrap_or(0.).max(CROWN),
            scale: s,
        }
    }

    /// The lines from what something belongs to.
    /// Each goes on from the name of that, along its line.
    fn lines(&self, s: Scale, ink: gpui::Hsla, cx: &App) -> Vec<Cable> {
        /// How far down a block its line comes in, which is at its name.
        const NAME: f32 = 9.;
        let line = |(made, to): (&Made, &Option<Rect>)| {
            let to = to.as_ref()?;
            let of = made.of.split('.').next()?;
            let at = self.made.iter().position(|m| m.id == of)?;
            let from = self.laid.get(at)?.as_ref()?;
            if from.end().x > to.origin.x {
                return None;
            }
            let title = &self.made[at].title;
            let out = match title.is_empty() {
                true => from.end().x,
                false => {
                    let by = self.by(&self.made[at]);
                    from.origin.x + width(title, text::label(), cx) * by
                }
            };
            let level = from.origin.y + NAME * self.by(&self.made[at]);
            // All that leave one name leave it on one line.
            let ends = self.made.iter().zip(&self.laid);
            let ends = ends.filter(|(m, _)| m.of.split('.').next() == Some(of));
            let ends = ends.filter_map(|(_, to)| Some(to.as_ref()?.origin.y + NAME));
            let mut ends = ends.filter(|y| (y - level).abs() <= 6.);
            let start = Point::new(out + 14., ends.next().unwrap_or(level));
            let end = Point::new(to.origin.x - 12., to.origin.y + NAME);
            // It never runs through something else.
            let runs = Rect {
                origin: Point::new(start.x, start.y - 1.),
                size: Point::new((end.x - start.x).max(0.), 2.),
            };
            let own = [from, to];
            let mut others = self.laid.iter().flatten().filter(|o| !own.contains(o));
            if others.any(|o| o.overlaps(runs)) {
                return None;
            }
            let turn = end.x - lay::BESIDE / 2. + 12.;
            let mut points = vec![start, end];
            if (start.y - end.y).abs() <= 6. {
                points[0].y = end.y;
            } else {
                points = vec![
                    start,
                    Point::new(turn, start.y),
                    Point::new(turn, end.y),
                    end,
                ];
            }
            let points = points.into_iter();
            Some(Cable {
                points: points.map(|p| gpui::point(s.at(p.x), s.at(p.y))).collect(),
                ink,
                dot: true,
            })
        };
        self.made.iter().zip(&self.laid).filter_map(line).collect()
    }

    fn does(&self, block: &str, cx: &Context<Self>) -> Option<Does> {
        let (view, block) = (cx.entity().downgrade(), block.to_owned());
        Some(Rc::new(move |deed, _, cx| {
            let _ = view.update(cx, |this, cx| this.deed(&block, deed, cx));
        }))
    }

    fn turn(&mut self, block: &str, turn: Turn, cx: &mut Context<Self>) {
        let Some(made) = self.made.iter_mut().find(|m| m.id == block) else {
            return;
        };
        // It is seen at once and kept when the product says so.
        if made.turn(&turn).is_some() {
            let block = block.to_owned();
            cx.emit(MadeIntent::Turned { block, turn });
            cx.notify();
        }
    }

    fn deed(&mut self, block: &str, deed: Deed, cx: &mut Context<Self>) {
        let Some(at) = self.made.iter().position(|m| m.id == block) else {
            return;
        };
        if matches!(self.made[at].what, What::Map(_)) {
            let place = match deed {
                Deed::Open(n) => self.board().places(&self.made[at]).into_iter().nth(n),
                _ => None,
            };
            let Some(place) = place else {
                return;
            };
            let of = self.made.iter().position(|m| m.id == place.block);
            match of.map(|of| (of, &self.made[of].what)) {
                // One of several to choose from is taken where it stands.
                Some((_, What::Choose(_))) => self.turn(&place.block, Turn::Take(place.nth), cx),
                Some((of, _)) => {
                    if let Some(url) = self.address(of, place.nth) {
                        cx.emit(MadeIntent::Open(url));
                    }
                }
                None => {}
            }
            return;
        }
        if let What::Letter(letter) = &self.made[at].what {
            let words = gpui::ClipboardItem::new_string(letter.body.clone());
            cx.write_to_clipboard(words);
            let said = cx.spawn(async move |this, cx| {
                cx.background_executor().timer(COPIED).await;
                let _ = this.update(cx, |this, cx| {
                    this.copied = None;
                    cx.notify();
                });
            });
            self.copied = Some((block.to_owned(), said));
            cx.notify();
            return;
        }
        match deed {
            Deed::Swap { part, by } => {
                let Some(item) = self.made[at].items().get(part) else {
                    return;
                };
                let many = item.others.len() as isize + 1;
                let now = (item.now as isize + by).rem_euclid(many) as usize;
                self.turn(block, Turn::Swap { item: part, now }, cx);
            }
            Deed::Take(n) => self.turn(block, Turn::Take(n), cx),
            Deed::Say(n) => self.turn(block, Turn::Say(n), cx),
            Deed::Back => {}
            Deed::Step(n) => match &self.made[at].what {
                What::FindOut(_) => self.turn(block, Turn::Back(n), cx),
                What::Table(table) => {
                    // What costs or takes the least is looked for first, and
                    // of anything else that is counted the most.
                    let down = match self.sorted.get(block) {
                        Some((by, down)) if *by == n => !down,
                        _ => draw::is_of_figures(table, n) && !draw::is_spent(table, n),
                    };
                    self.sorted.insert(block.to_owned(), (n, down));
                    cx.notify();
                }
                _ => {
                    self.open.remove(block);
                    self.steps.insert(block.to_owned(), (n, Instant::now()));
                    cx.notify();
                }
            },
            Deed::Look(n) => {
                self.steps.remove(block);
                if self.open.get(block) == Some(&n) {
                    self.open.remove(block);
                } else {
                    self.open.insert(block.to_owned(), n);
                }
                cx.notify();
            }
            Deed::Open(n) => {
                if let Some(url) = self.address(at, n) {
                    cx.emit(MadeIntent::Open(url));
                }
            }
        }
    }

    fn address_of(&self, page: Option<u16>) -> Option<String> {
        let source = self.sources.get(usize::from(page?).checked_sub(1)?)?;
        Some(source.url.as_ref()?.to_string())
    }

    /// The rows of a table as they are wanted. Those that say nothing in that
    /// column stand last, whichever way round.
    fn ordered(&self, table: &blocks::Table, by: Option<(usize, bool)>) -> Vec<usize> {
        let mut all: Vec<usize> = (0..table.rows.len()).collect();
        let Some((column, down)) = by else {
            return all;
        };
        let said = |at: usize| match column.checked_sub(1) {
            None => table.rows[at].name.clone(),
            Some(cell) => {
                let cell = table.rows[at].cells.get(cell);
                let cell = cell.map(|cell| self.board().value(cell, None, None));
                cell.and_then(|cell| cell.text().map(str::to_owned))
                    .unwrap_or_default()
            }
        };
        let keys: Vec<_> = all.iter().map(|at| said(*at)).collect();
        all.sort_by(|a, b| {
            let (a, b) = (&keys[*a], &keys[*b]);
            let order = blocks::in_order(a, b);
            let order = if down { order.reverse() } else { order };
            a.is_empty().cmp(&b.is_empty()).then(order)
        });
        all
    }

    /// Where one reads more of the thing at `n` of a block.
    fn address(&self, at: usize, n: usize) -> Option<String> {
        let made = self.made.get(at)?;
        let page = |page: Option<u16>| self.address_of(page);
        match &made.what {
            What::Journey(journey) => page(journey.ways.get(n)?.page),
            What::Table(table) => page(table.rows.get(n)?.page),
            What::Due(due) => page(due.then.get(n.checked_sub(usize::from(!due.open))?)?.page),
            What::Films(_) | What::Pictures(_) => {
                Some(self.board().shown(made)?.get(n)?.url.clone())
            }
            What::Days(days) => {
                let stop = days.days.iter().flat_map(|d| &d.stops).nth(n)?;
                page(stop.page)
            }
            _ => {
                let item = made.items().get(n)?.is();
                page(item.page).or_else(|| {
                    let thing = self.board().thing(item)?;
                    let home = Some(&thing.home).filter(|h| !h.is_empty());
                    let said = || thing.from.first().map(|f| &f.url);
                    home.or_else(said).cloned()
                })
            }
        }
    }

    /// Where one can stop looking without a block being cut through: how far
    /// to the right each reaches that has nothing beside it there.
    pub(in crate::shell) fn ends(&self) -> Vec<f32> {
        let all: Vec<_> = self.laid.iter().flatten().collect();
        let ends = all.iter().map(|r| r.end().x);
        let mut ends: Vec<_> = ends
            .filter(|x| !all.iter().any(|r| r.origin.x < *x && *x < r.end().x))
            .collect();
        ends.sort_by(f32::total_cmp);
        ends.dedup();
        ends
    }

    /// Where each of them ends, whatever stands over it or under it, and how
    /// large its words are beside the smallest there are. What they say stands
    /// over all, and what is moved by hand comes after what it moves.
    pub(in crate::shell) fn parts(&self) -> Vec<(Point, f32)> {
        let part = |(made, r): (&Made, &Option<Rect>)| Some((r.as_ref()?.end(), self.by(made)));
        let all = || self.made.iter().zip(&self.laid);
        let moved = |(made, _): &(&Made, &Option<Rect>)| !matches!(made.what, What::Control(_));
        let parts = all().filter(moved).filter_map(part);
        let parts = parts.chain(all().filter(|of| !moved(of)).filter_map(part));
        let says = f32::from(text::lead().size) / f32::from(text::small().size);
        std::iter::once((Point::new(CROWN, 0.), says))
            .chain(parts)
            .collect()
    }

    /// Something in it is on its way, so it has to be drawn again.
    fn moves(&self) -> bool {
        self.looks.arriving()
            || self.grounds.arriving()
            || self.came.values().any(|at| at.elapsed() < motion::open())
            || self.ended.is_some_and(|at| at.elapsed() < motion::open())
            || self.steps.values().any(|(_, at)| at.elapsed() < follows())
    }
}

impl Stands for MadeView {
    fn wants(&self, _: &App) -> Wants {
        let all = self.laid.iter().flatten().copied().reduce(Rect::union);
        let least = Wants::new(CROWN, Crown::height());
        all.map_or(least, |all| Wants::new(all.end().x.max(CROWN), all.end().y))
    }

    fn front(&self, _: &App) -> Front {
        let says = (!self.works).then(|| self.head.says.clone());
        let mut front = Front {
            weight: Weight::Made,
            came: says.filter(|s| !s.is_empty()),
            ..Front::default()
        };
        for made in &self.made {
            let kit = self.board().kit(made);
            if front.came.is_none()
                && let Some(total) = kit.total.text()
            {
                front.came = Some(total.to_owned().into());
            }
        }
        front
    }

    fn seen(&mut self, seen: Seen, cx: &mut Context<Self>) {
        if self.seen.near && !seen.near {
            self.looks.drop_all(cx);
            self.grounds.drop_all(cx);
        }
        self.seen = seen;
    }
}

impl Render for MadeView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = cx.look();
        let s = Scale(self.seen.zoom);
        self.dark = look.is_dark();
        self.laid = self.places(cx);
        if self.moves() && !look.reduce_motion {
            window.request_animation_frame();
        }
        let crown = self.crown(s);
        // What was kept for words that never came closes once.
        let closes = self.ended.map_or(0., |at| {
            let part = rises(at.elapsed(), look.reduce_motion);
            (Crown::height() - crown.own(cx)) * (1. - part)
        });
        let lines = cables(self.lines(s, look.link, cx), s);
        let under = div().absolute().size_full().top(s.at(closes));
        let mut kids: Vec<AnyElement> = vec![
            under.child(lines).into_any_element(),
            crown.into_any_element(),
        ];
        for at in 0..self.made.len() {
            let Some(place) = self.laid[at] else {
                continue;
            };
            let id = self.made[at].id.clone();
            let by = Scale(s.0 * self.by(&self.made[at]));
            let drawn = self.draw(at, by, cx);
            // It rises into its place once, and never again.
            let came = self.came.get(&id).map_or(motion::open(), |at| at.elapsed());
            let part = rises(came, look.reduce_motion);
            let rise = match self.came.contains_key(&format!("{id} to come")) {
                true => 0.,
                false => 10. * (1. - part),
            };
            kids.push(
                div()
                    .id(("made", at))
                    .absolute()
                    .left(s.at(place.origin.x))
                    .top(s.at(place.origin.y + closes + rise))
                    .opacity(part)
                    .child(drawn)
                    .into_any_element(),
            );
        }
        for (n, planned) in self.planned.iter().enumerate() {
            let Some(place) = self.laid.get(self.made.len() + n).copied().flatten() else {
                continue;
            };
            let grand = self.grand_to_come() == Some(n);
            let mut part = draw::to_come(planned, grand, s);
            part.scale = Scale(s.0 * place.size.x / part.wide);
            let came = self.came.get(&kept(planned));
            let there = came.map_or(1., |at| rises(at.elapsed(), look.reduce_motion));
            kids.push(
                div()
                    .absolute()
                    .left(s.at(place.origin.x))
                    .top(s.at(place.origin.y + closes))
                    .opacity(there)
                    .child(part)
                    .into_any_element(),
            );
        }
        div().relative().size_full().children(kids)
    }
}
