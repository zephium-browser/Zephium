//! A thing or a question in its own form. What it is made of is decided by
//! `zephium_search::form`, where that stands by the canvas's own geometry, and
//! here each part of it gets its content and its place.

use super::place::{within, Below, Beside, AIR};
use super::told::{Lead, Shared, HELD, SHARED};
use super::*;
use gpui::{div, AnyElement, App, IntoElement as _, ParentElement as _, Styled as _};
use url::Url;
use zephium_canvas::model::search::form::{
    self as model, wall, wall_row, ColumnPlan, FormPlan, Frame, Limb as Rows,
};
use zephium_canvas::model::search::{SheetPlace, BESIDE, PAD};
use zephium_host::cards::runs::regional;
use zephium_search::form::{At, Computer, Does, Form, Kind, Large, Seek, Sort, TIME};
use zephium_search::{Clip, Page};
use zephium_ui::parts::block::{Duel, Held, Measure, Measured, Val};
use zephium_ui::parts::found::{
    day_line, width, Best, Chip, ClipCard, Course, Crest, Facts, Fold, Foot, Goods, Limb, Line,
    Loud, Named, Part, Passage, Pick, Press, Price, Quote, Rate, Scale, Seen, SetPage, Shelf, Shot,
    Size, Social, Span, Standing, Standings, Still, Tile, VersusRow, Way, Words,
};
use zephium_ui::sign::{Glyph, Sign};
use zephium_ui::tokens::text;

/// Between two pictures, two tiles and two clips.
const NEAR: f32 = 12.;
/// How high a picture in a row is about.
const SHOT: (f32, f32) = (128., 96.);
/// How many rows of each there may be. The rest is where the branch leads.
const MOST_ROWS: usize = 6;
/// A wider picture than this shows less than half of what it could.
const SHAPES: (f32, f32) = (0.62, 2.2);
/// How high something that is sold stands at least, and how much of its own
/// size: past that one sees that it is a small picture.
const STAGE: f32 = 168.;
const OF_SIZE: f32 = 0.86;
/// So many of the best, of which the first is larger.
/// Under the best of them stand no more than so many others.
const OTHERS: usize = 3;
/// Between their cards, and the least that one of those is wide.
const CARDS: (f32, f32) = (10., 176.);
/// The least of the places that stand under what was asked.
const PLACES: usize = 3;

/// What stands for something that can be pressed.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum View {
    /// It fills its place.
    Large,
    Shot,
    Press(SharedString, Sign, bool),
    Social,
    Rate,
    Part,
    Clip,
    /// Only its still and its name.
    Seen,
    /// What a branch is called that goes on when it is pressed.
    Limb,
    Quote(SharedString),
    Line,
    /// The same with a few of its words.
    Page,
    Story,
    /// One of those that were asked for.
    Choice,
    Tile,
    /// The same, with its picture large.
    Goods,
    /// One of those a page names as the best.
    Best,
    /// One of the places that were asked for, large where there is room.
    Place(bool),
    /// One of the days of a forecast.
    Day,
    Chip,
    Set,
    Meet,
    Way,
    /// The same, for what is done first with what was found.
    Go(SharedString),
    Foot,
    /// What asks for two sentences of ours.
    Brief,
    /// The rest of what tells two apart.
    All,
    /// Who said what stands there, where that is not seen.
    By(SharedString),
}

/// What is only read.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Told {
    Name,
    /// What it is, in short facts.
    Line,
    Words(usize),
    /// What was asked, as it was understood, and what came of it.
    Asked,
    Answer,
    Note,
    Meaning(usize),
    /// One of the two sentences that are ours.
    Ours(usize),
    Facts,
    Price,
    Day,
    Table(usize),
    Limb(usize),
    /// Two that were asked for together, with what tells them apart.
    Duel,
    /// The sky hour by hour.
    Hours,
    /// A day of which no hours are known.
    Span(usize),
}

pub(super) struct Formed {
    pub form: Form,
    pub frame: Frame,
    pub spots: Vec<(Spot, Rect, View)>,
    pub told: Vec<(Told, Rect)>,
    /// The lines from the name to its branches, and those of the branches to
    /// what is on them.
    pub cables: Vec<Vec<Point>>,
    pub stems: Vec<Vec<Point>>,
    pub size: Point,
    /// The room over it in which a short one is seen first.
    pub over: f32,
    /// Where the thing begins, and how much less it says than it could.
    pub top: f32,
    cut: usize,
    /// So many of the spots and of the words are the thing itself. The others
    /// went out from it.
    pub own: (usize, usize),
    /// One of the goods has no room for its whole name.
    is_long: bool,
}

/// A part of the form with its content, from its own corner.
#[derive(Default)]
struct Block {
    air: f32,
    high: f32,
    spots: Vec<(Spot, Rect, View)>,
    told: Vec<(Told, Rect)>,
}

impl Block {
    fn told(air: f32, wide: f32, high: f32, what: Told) -> Self {
        Self {
            air,
            high,
            told: vec![(what, Rect::new(0., 0., wide, high))],
            ..Self::default()
        }
    }
    fn row(high: f32, spots: Vec<(Spot, Rect, View)>) -> Self {
        Self {
            high,
            spots,
            ..Self::default()
        }
    }
}

struct Limbed {
    rows: Vec<Block>,
    gap: f32,
    least: usize,
    /// Its rows hang on a stem of their own.
    stem: bool,
}

/// Something on a form, and how it is told there.
pub(super) struct Face {
    pub at: Rect,
    /// It is the thing itself and did not go out from it.
    pub own: bool,
    pub face: String,
}

/// How many lines of these words stand in a place this high.
fn said_in(words: &Words, high: f32) -> usize {
    ((high / f32::from(words.step.line)).round() as usize).max(1)
}

/// The place of a row with a ground of its own, around its words.
fn grounded(x: f32, wide: f32, high: f32) -> Rect {
    Rect::new(x - PAD, 0., wide + 2. * PAD, high)
}

fn passage(part: &zephium_search::Passage) -> Passage {
    use zephium_search::Passage as Of;
    match part {
        Of::Head(words) => Passage::Head(words.clone().into()),
        Of::Words(words) => Passage::Words(words.clone().into()),
        Of::Points(all) => Passage::Points(all.iter().map(|one| one.clone().into()).collect()),
        Of::Code(code) => {
            let line = |line: &str| line.replace('\t', "  ").into();
            Passage::Code(code.lines().map(line).collect())
        }
    }
}

/// "3,36T" and "0,10%" with the point the person's region has.
fn counted(value: &str) -> String {
    let own = if regional("1.5 km").contains(',') {
        ','
    } else {
        '.'
    };
    let is_part = value.split_once([',', '.']).is_some_and(|(whole, part)| {
        let digits = part.chars().take_while(char::is_ascii_digit).count();
        !whole.is_empty()
            && (1..=2).contains(&digits)
            && matches!(part[digits..].trim(), "%" | "T" | "B" | "M" | "K")
    });
    match is_part {
        true => value.replace([',', '.'], &own.to_string()),
        false => value.to_owned(),
    }
}

/// What a part of a place is about, by the words it goes by.
fn sign_of(name: &str) -> Sign {
    const SIGNS: [(&[&str], Sign); 27] = [
        (&["weather"], Sign::CloudSun),
        (&["restaurants", "menu", "food"], Sign::Cup),
        (&["hotels", "stay", "rooms"], Sign::Moon),
        (&["share", "stock", "investors"], Sign::Money),
        (&["download", "downloads", "install", "get"], Sign::Download),
        (
            &[
                "pricing", "price", "prices", "plans", "tickets", "cennik", "bilety",
            ],
            Sign::Money,
        ),
        (
            &["shop", "store", "buy", "products", "sklep", "merch"],
            Sign::Shopping,
        ),
        (
            &[
                "docs",
                "documentation",
                "guide",
                "help",
                "manual",
                "learn",
                "tutorials",
                "reference",
            ],
            Sign::Book,
        ),
        (
            &[
                "support",
                "contact",
                "forum",
                "community",
                "discussions",
                "chat",
            ],
            Sign::Comment,
        ),
        (
            &["login", "account", "sign", "profile", "members"],
            Sign::Person,
        ),
        (&["sync", "cloud", "backup", "publish"], Sign::Cloud),
        (
            &["extensions", "plugins", "addons", "integrations", "themes"],
            Sign::Extensions,
        ),
        (
            &["features", "about", "overview", "tour", "why"],
            Sign::Info,
        ),
        (
            &[
                "blog",
                "news",
                "changelog",
                "releases",
                "whats",
                "updates",
                "press",
            ],
            Sign::Answer,
        ),
        (
            &["careers", "jobs", "enterprise", "business", "teams"],
            Sign::Case,
        ),
        (
            &[
                "gallery",
                "photos",
                "images",
                "pictures",
                "wallpapers",
                "showcase",
                "templates",
            ],
            Sign::Picture,
        ),
        (
            &[
                "video", "videos", "watch", "demo", "trailers", "films", "tv",
            ],
            Sign::Film,
        ),
        (
            &["music", "songs", "albums", "discography", "listen"],
            Sign::Music,
        ),
        (&["time", "times", "hours", "opening"], Sign::Clock),
        (
            &["map", "directions", "locations", "way", "visit", "find"],
            Sign::Pin,
        ),
        (
            &[
                "schedule", "fixtures", "matches", "calendar", "events", "tour", "dates",
            ],
            Sign::Calendar,
        ),
        (
            &["table", "standings", "squad", "team", "players", "stats"],
            Sign::Table,
        ),
        (
            &["code", "source", "api", "developers", "components", "sdk"],
            Sign::Code,
        ),
        (&["search", "explore", "discover"], Sign::Search),
        (
            &["mac", "windows", "desktop", "computers", "laptops"],
            Sign::Monitor,
        ),
        (&["things", "sights"], Sign::Star),
        (&["education", "students", "school", "courses"], Sign::Study),
    ];
    let name = name.to_lowercase();
    let words: Vec<&str> = name.split(|c: char| !c.is_alphanumeric()).collect();
    let is = |all: &[&str]| words.iter().any(|word| all.contains(word));
    let mut signs = SIGNS.iter();
    signs
        .find(|(all, _)| is(all))
        .map_or(Sign::Page, |(_, sign)| *sign)
}

impl SearchLayer {
    /// Whether the open search stands in a form. What has a shape of its own,
    /// such as two searches that are held against each other, keeps it.
    fn has_form(&self) -> bool {
        let plain = |sheet: &Arc<Sheet>| {
            !sheet.wants_town
                && !sheet.is_chain
                && sheet.brought_by.is_none()
                && (sheet.meets.is_empty() || sheet.thing)
        };
        self.sheet().is_some_and(plain)
            && self.now.as_ref().is_some_and(|now| now.shown.is_some())
            && self
                .now
                .as_ref()
                .is_some_and(|now| now.row.search.mode == Mode::Everything)
    }

    /// Which pictures have a place, and how each of them is shaped.
    fn shape_shots(&mut self, sheet: &Sheet) {
        let late = self.is_late();
        let mut stands = std::mem::take(&mut self.laid.order);
        let mut band = Vec::new();
        let mut order = Vec::new();
        for (i, shot) in sheet.shots.iter().enumerate() {
            let url = &shot.picture.url;
            if !self.reads.awaits(url) {
                continue;
            }
            let there = self
                .reads
                .still(url)
                .map(|image| crate::media::aspect(&image));
            let told = shot.picture.width.zip(shot.picture.height);
            let told = told.filter(|(w, h)| *w > 0 && *h > 0);
            let told = told.map(|(w, h)| w as f32 / h as f32).or(there);
            let stood = stands.iter().position(|(u, _)| u == url);
            let stood = stood.map(|at| stands.swap_remove(at).1);
            let shape = stood.or(told);
            band.push(i);
            if let Some(shape) = shape.or(late.then_some(1.5)) {
                order.push((url.clone(), shape));
            }
        }
        self.laid.band = band;
        self.laid.order = order;
        self.laid.awaited = !late && self.laid.order.len() < self.laid.band.len();
    }

    fn shape_of(&self, sheet: &Sheet, shot: usize) -> f32 {
        let url = &sheet.shots[shot].picture.url;
        let known = self.laid.order.iter().find(|(u, _)| u == url);
        known.map_or(1.5, |(_, shape)| *shape)
    }

    /// Once its own page has said where it can be had for this computer, that
    /// is one of its parts.
    fn have_gets(&mut self) {
        let told = self.sheet().and_then(|sheet| {
            let own = Form::of(sheet, Computer::here()).own?;
            match self.lead(sheet.pages.get(own)?)? {
                Lead::Told { told, .. } => Some(told.clone()),
                _ => None,
            }
        });
        if let Some((told, now)) = told.zip(self.now.as_mut())
            && now.row.sheet.lacks_gets(&told, Computer::here())
        {
            Arc::make_mut(&mut now.row.sheet).take_gets(&told, Computer::here());
        }
    }

    /// The form of what is open. `beside` a page it is one column that ends
    /// with the page.
    pub(super) fn lay_form(&mut self, beside: bool, cx: &App) -> Option<SheetPlace> {
        if !self.has_form() {
            return None;
        }
        self.have_gets();
        self.take_answer();
        self.take_things();
        let sheet = self.sheet()?.clone();
        self.laid.below = self.below_form();
        self.laid.sides = Beside::every(&sheet);
        self.shape_shots(&sheet);
        let form = Form::of(&sheet, Computer::here());
        let wide = self.form_room();
        let mut frame = Frame::of(wide, form.sort.is_seen());
        if !form.sort.is_one() {
            frame = frame.read();
        }
        let mut formed = self.form_thing(form, frame, &sheet, cx);
        let mut place = SheetPlace::default();
        if beside {
            self.laid.slim = frame.slim().left;
            let size = self.page_size();
            formed = self.form_slim(formed, size.y, &sheet, cx);
            let x = self.laid.slim + BESIDE;
            place.beside = Rect::new(x, formed.top, size.x, size.y);
            formed.size.y = formed.size.y.max(place.beside.end().y);
        }
        place.size = formed.size;
        let is_long =
            |(name, wide): (&str, f32)| width(name, text::label(), cx) > Goods::room(wide);
        let is_long = self.seen_goods(Some(&formed), &sheet).any(is_long);
        formed.is_long = is_long;
        self.laid.form = Some(formed);
        self.laid.drawn = Some(sheet);
        Some(place)
    }

    /// The same with a page beside it: the thing where it stood, and under it
    /// in the same column what went out to the right.
    fn form_slim(&self, was: Formed, high: f32, sheet: &Sheet, cx: &App) -> Formed {
        let (form, frame, top) = (was.form, was.frame.slim(), was.top);
        let mut cut = was.cut;
        let blocks = loop {
            let blocks = self.form_blocks(&form, frame, sheet, self.form_height(), cut, cx);
            let all: f32 = blocks.iter().map(|b| b.air + b.high).sum();
            if all <= high || cut == 3 {
                break blocks;
            }
            cut += 1;
        };
        // All of the one that has grown is there.
        let branches = form.branches.iter().enumerate();
        let branches = branches.filter(|(_, branch)| !self.has_grown(branch.grows));
        let branches: Vec<_> = branches.collect();
        let limb = |(_, branch): &(usize, &_)| self.form_limb(&form, branch, frame, sheet, cx);
        let limbs: Vec<Limbed> = branches.iter().map(limb).collect();
        let branches: Vec<usize> = branches.iter().map(|(i, _)| *i).collect();
        let rows = |limb: &Limbed| Rows {
            rows: limb.rows.iter().map(|row| row.high).collect(),
            gap: limb.gap,
            least: limb.least,
            bare: false,
        };
        let (places, limb_places, end) = model::column(&ColumnPlan {
            wide: frame.left,
            top,
            high,
            blocks: blocks.iter().map(|b| (b.air, b.high)).collect(),
            limbs: limbs.iter().map(rows).collect(),
        });
        let mut out = Formed {
            form,
            frame,
            spots: Vec::new(),
            told: Vec::new(),
            cables: Vec::new(),
            stems: Vec::new(),
            size: Point::new(frame.left, end),
            over: was.over,
            top,
            cut,
            own: (0, 0),
            is_long: false,
        };
        for (block, at) in blocks.into_iter().zip(&places) {
            out.put(block, at.origin);
        }
        out.own = (out.spots.len(), out.told.len());
        for (i, (limb, at)) in limbs.into_iter().zip(&limb_places).enumerate() {
            if at.rows.is_empty() {
                continue;
            }
            self.name_limb(&mut out, branches[i], at.name, cx);
            for (row, at) in limb.rows.into_iter().zip(&at.rows) {
                out.put(row, at.origin);
            }
        }
        out
    }

    /// Over a branch stands what it is called. One of which there is more
    /// leads there.
    fn name_limb(&self, out: &mut Formed, i: usize, at: Rect, cx: &App) {
        let branch = &out.form.branches[i];
        if !branch.grows.is_some_and(|of| self.may_grow(of)) {
            return out.told.push((Told::Limb(i), at));
        }
        let limb = Limb {
            name: branch.name.clone().into(),
            grows: true,
            shelf: Shelf::default(),
            scale: Scale(1.),
        };
        let (x, y) = Limb::AROUND;
        let wide = limb.width(cx) + 2. * x;
        let at = Rect::new(at.origin.x - x, at.origin.y - y, wide, at.size.y + 2. * y);
        out.spots.push((Spot::Grow(i), at, View::Limb));
    }

    /// What a branch is called. Over the hours stands of which day they are.
    fn limb_name(&self, form: &Form, i: usize) -> Option<SharedString> {
        let branch = form.branches.get(i)?;
        let hours = (branch.kind == Kind::Hours).then(|| self.course(1., Scale(1.)));
        let day = hours.flatten().map(|hours| hours.name);
        Some(day.unwrap_or_else(|| branch.name.clone().into()))
    }

    fn form_room(&self) -> f32 {
        super::place::clear(self.room)
    }

    /// How high it may be.
    fn form_height(&self) -> f32 {
        self.room.y - AIR
    }

    /// What else can be done with it. All but the first of them wait behind
    /// one sign.
    fn below_form(&self) -> Vec<Below> {
        let mut all = self.below();
        all.retain(|below| !matches!(below, Below::More(_) | Below::Fewer));
        if let Some(at) = all.iter().position(|below| *below == Below::Agent) {
            all[..=at].rotate_right(1);
        }
        let first = usize::from(all.first() == Some(&Below::Agent));
        if all.len() > first + 1 {
            let rest = all.split_off(first);
            all.push(Below::Rest);
            if self.now.as_ref().is_some_and(|now| now.ways) {
                all.extend(rest);
            }
        }
        all
    }

    fn spot_of(&self, at: At) -> Option<Spot> {
        let side = |kind: Beside, i: usize| {
            let g = self.laid.sides.iter().position(|(k, _)| *k == kind)?;
            Some(Spot::Side(g, i))
        };
        match at {
            At::Page(i) => Some(Spot::Page(i)),
            At::Clip(i) => side(Beside::Clips, i),
            At::Voice(i) => side(Beside::Voices, i),
            At::Ware(i) => side(Beside::Wares, i),
            At::Offer(i) => side(Beside::Offers, i),
            At::Event(i) => side(Beside::About, i),
            At::Ask(i) => side(Beside::Asks, i),
            At::Near(i) => side(Beside::Near, i),
            At::Shot(i) => {
                let n = self.laid.band.iter().position(|at| *at == i)?;
                Some(Spot::Shot(n))
            }
            At::Jump(i) => Some(Spot::Jump(i)),
            At::Person(i) => Some(Spot::Cast(i)),
            At::Meet(i) => Some(Spot::Meet(i)),
            At::Turn(i) => Some(Spot::Turn(i)),
            At::Pick(i) => side(Beside::Picks, i),
            At::Table(_) | At::Thing(_) | At::Hours => None,
        }
    }

    fn form_thing(&self, form: Form, frame: Frame, sheet: &Sheet, cx: &App) -> Formed {
        let high = self.form_height();
        let one = Scale(1.);
        let mut cut = 0;
        let blocks = loop {
            let blocks = self.form_blocks(&form, frame, sheet, high, cut, cx);
            let all: f32 = blocks.iter().map(|b| b.air + b.high).sum();
            if all <= high || cut == 3 {
                break blocks;
            }
            cut += 1;
        };
        let mut blocks = blocks;
        let branches = form.branches.iter();
        let limbs = branches.map(|branch| self.form_limb(&form, branch, frame, sheet, cx));
        let mut limbs: Vec<Limbed> = limbs.collect();
        // The lines leave what it is called, or what the answer is.
        let is_name = |b: &Block| matches!(b.told[..], [(Told::Name | Told::Answer, _), ..]);
        let leaf = blocks.iter().position(is_name).unwrap_or(0);
        let answer = self.form_words(Told::Answer, &form, sheet, frame, 0, one);
        let has_answer = matches!(blocks[leaf].told[..], [(Told::Answer, _), ..]);
        let (end, middle) = match answer.filter(|_| has_answer) {
            Some(answer) => {
                let sky = if sheet.weather.is_some() {
                    f32::from(answer.step.size) + 16.
                } else {
                    0.
                };
                let end = (sky + width(&answer.words, answer.step, cx)).min(frame.left);
                (end, f32::from(answer.step.line) / 2.)
            }
            None if !form.sort.is_one() => self.asked_words(sheet, frame, one).end(cx),
            None => self.named(&form, sheet, frame, one).end(cx),
        };
        let rows = |limb: &Limbed| Rows {
            rows: limb.rows.iter().map(|row| row.high).collect(),
            gap: limb.gap,
            least: limb.least,
            bare: false,
        };
        let tell = |blocks: &[Block], limbs: &[Limbed]| FormPlan {
            frame,
            high,
            blocks: blocks.iter().map(|b| (b.air, b.high)).collect(),
            leaves: (leaf, (end + 16.).min(frame.left + 12.), middle),
            limbs: limbs.iter().map(rows).collect(),
        };
        let mut place = model::form(&tell(&blocks, &limbs));
        let left = high - blocks.iter().map(|b| b.air + b.high).sum::<f32>();
        if let Some((i, under)) = self.form_under(&form, frame, sheet, left, cx) {
            /// So much lower it all becomes by it.
            const WORTH: f32 = 60.;
            let whole = |place: &model::FormPlace| {
                let top = place.blocks.first().map_or(0., |at| at.origin.y);
                place.size.y - top
            };
            let there = std::mem::take(&mut limbs[i].rows);
            let most = blocks.len();
            blocks.extend(under);
            let other = model::form(&tell(&blocks, &limbs));
            if whole(&other) + WORTH <= whole(&place) {
                place = other;
            } else {
                blocks.truncate(most);
                limbs[i].rows = there;
            }
        }
        let mut out = Formed {
            form,
            frame,
            spots: Vec::new(),
            told: Vec::new(),
            cables: place.cables,
            stems: Vec::new(),
            size: place.size,
            over: place.over,
            top: place.blocks.first().map_or(0., |at| at.origin.y),
            cut,
            own: (0, 0),
            is_long: false,
        };
        for (block, at) in blocks.into_iter().zip(&place.blocks) {
            out.put(block, at.origin);
        }
        out.own = (out.spots.len(), out.told.len());
        for (i, (limb, at)) in limbs.into_iter().zip(&place.limbs).enumerate() {
            if at.rows.is_empty() {
                continue;
            }
            self.name_limb(&mut out, i, at.name, cx);
            if limb.stem {
                let x = at.name.origin.x + 5.;
                let end = |row: &Rect| Point::new(x + Part::STEM - 8., row.center().y);
                let from = Point::new(x, at.name.end().y + 2.);
                let stem = |row: &Rect| {
                    let to = end(row);
                    vec![from, Point::new(x, to.y), to]
                };
                out.stems.extend(at.rows.iter().rev().map(stem));
            }
            for (row, at) in limb.rows.into_iter().zip(&at.rows) {
                out.put(row, at.origin);
            }
        }
        out
    }

    /// What people ask besides stands under the answer where all of it has room
    /// there, so that one side is not empty while the other is full.
    fn form_under(
        &self,
        form: &Form,
        frame: Frame,
        sheet: &Sheet,
        left: f32,
        cx: &App,
    ) -> Option<(usize, Vec<Block>)> {
        const AIR: f32 = 40.;
        if frame.one || frame.slim || form.sort.is_one() || form.branches.len() < 2 {
            return None;
        }
        let mut branches = form.branches.iter();
        let i = branches.position(|branch| branch.kind == Kind::Asks)?;
        let branch = form.branches.get(i).filter(|of| of.grows.is_none())?;
        let wide = Frame {
            right: frame.left,
            ..frame
        };
        let limb = self.form_limb(form, branch, wide, sheet, cx);
        if limb.rows.is_empty() {
            return None;
        }
        let name = Block::told(AIR, frame.left, model::NAME, Told::Limb(i));
        let row = |(n, row): (usize, Block)| Block {
            air: if n == 0 { model::UNDER } else { limb.gap },
            ..row
        };
        let rows = limb.rows.into_iter().enumerate().map(row);
        let all: Vec<Block> = std::iter::once(name).chain(rows).collect();
        let high: f32 = all.iter().map(|block| block.air + block.high).sum();
        (high <= left).then_some((i, all))
    }

    fn named(&self, form: &Form, sheet: &Sheet, frame: Frame, scale: Scale) -> Named {
        let name = match &sheet.said {
            Some(said) if said.meanings.is_empty() => said.asked.clone().into(),
            _ => self.name_of_now(sheet),
        };
        Named {
            name,
            crest: self.crest(form, sheet),
            tight: frame.tight,
            wide: frame.left,
            scale,
        }
    }

    /// What the engine calls it, without what somebody typed with it.
    fn name_of_now(&self, sheet: &Sheet) -> SharedString {
        sheet.name.clone().into()
    }

    /// The thing from above: its picture, its name, what it is, what can be
    /// done with it. With less room it says less.
    fn form_blocks(
        &self,
        form: &Form,
        frame: Frame,
        sheet: &Sheet,
        high: f32,
        cut: usize,
        cx: &App,
    ) -> Vec<Block> {
        let one = Scale(1.);
        let left = frame.left;
        if !form.sort.is_one() {
            return self.form_asked(form, frame, sheet, high, cx);
        }
        let mut out: Vec<Block> = Vec::new();
        let most = high * [0.46, 0.4, 0.34, 0.26][cut.min(3)];
        if let Some((spot, shape)) = self.form_large(form, sheet) {
            let shape = shape.clamp(SHAPES.0, SHAPES.1);
            let tall = (left / shape).min(most).round();
            let at = match self.stage(form, sheet) {
                Some(own) => Rect::new(0., 0., left, own.min(most).round()),
                None => Rect::new(0., 0., (tall * shape).min(left), tall),
            };
            let tall = at.size.y;
            out.push(Block::row(tall, vec![(spot, at, View::Large)]));
        }
        let air = |out: &Vec<Block>, air: f32| if out.is_empty() { 0. } else { air };
        let said = sheet.said.as_ref().filter(|said| said.meanings.is_empty());
        let words = |told: Told, scale| self.form_words(told, form, sheet, frame, cut, scale);
        let block = |out: &mut Vec<Block>, over: f32, told: Told| {
            if let Some(words) = words(told, one) {
                let high = words.height(cx);
                if high > 0. {
                    let air = air(out, over);
                    out.push(Block::told(air, left, high, told));
                }
            }
        };
        if said.is_some() {
            block(&mut out, 24., Told::Asked);
            block(&mut out, 2., Told::Answer);
            block(&mut out, 8., Told::Note);
        } else {
            let named = self.named(form, sheet, frame, one).height(cx);
            let over = air(&out, if frame.tight { 18. } else { 26. });
            out.push(Block::told(over, left, named, Told::Name));
        }
        if let Some(market) = &sheet.market {
            block(&mut out, 6., Told::Line);
            out.push(Block::told(18., left, Price::HEIGHT, Told::Price));
            if market.line.len() > 8 && cut < 2 {
                let day = if frame.tight { 84. } else { 120. };
                out.push(Block::told(14., left, day, Told::Day));
            }
        } else {
            block(&mut out, 10., Told::Line);
            block(&mut out, 14., Told::Words(0));
            out.extend(self.form_by(form.credits(sheet), 0, left, 6., cx));
        }
        if let Some(said) = &sheet.said {
            for i in 0..said.meanings.len().min(5 - cut.min(3)) {
                block(&mut out, 12., Told::Meaning(i));
            }
        }
        // The match that matters now.
        if !sheet.meets.is_empty()
            && let Some(row) = self.versus_row(0, Shelf::default(), one)
        {
            drop(row);
            let at = grounded(0., left, VersusRow::HEIGHT);
            let mut row = Block::row(VersusRow::HEIGHT, vec![(Spot::Meet(0), at, View::Meet)]);
            row.air = 18.;
            out.push(row);
        }
        if let Some(rates) = self.form_rates(form, frame, cx) {
            out.push(rates);
        }
        out.extend(self.form_days(sheet, left));
        let facts = self.form_facts(form, sheet, frame, one);
        if let Some(facts) = facts.filter(|_| cut < 3) {
            let high = facts.height(left, cx);
            out.push(Block::told(20., left, high, Told::Facts));
        }
        if let Some(acts) = self.form_acts(form, frame, cx) {
            out.push(acts);
        }
        if let Some(foot) = self.form_foot(form, frame, cx) {
            out.push(foot);
        }
        out
    }

    /// The days of a forecast, each of which shows its hours beside them.
    fn form_days(&self, sheet: &Sheet, wide: f32) -> Option<Block> {
        let weather = sheet.weather.as_ref()?;
        let row = |i: usize| {
            let at = grounded(0., wide, Span::HEIGHT);
            let at = at.translated(Point::new(0., Span::HEIGHT * i as f32));
            (i, at)
        };
        let days: Vec<_> = (0..weather.days.len()).map(row).collect();
        let (shown, told): (Vec<_>, Vec<_>) =
            days.into_iter().partition(|(i, _)| self.has_course(*i));
        // One whose hours are not known has nothing more to show.
        (weather.days.len() > 1).then(|| Block {
            air: 22.,
            high: Span::HEIGHT * weather.days.len() as f32,
            spots: shown
                .into_iter()
                .map(|(i, at)| (Spot::Day(i), at, View::Day))
                .collect(),
            told: told
                .into_iter()
                .map(|(i, at)| (Told::Span(i), at))
                .collect(),
        })
    }

    /// What is seen large, and how it is shaped.
    fn form_large(&self, form: &Form, sheet: &Sheet) -> Option<(Spot, f32)> {
        match form.large {
            Large::None => None,
            Large::Own => match self.own_picture(form, sheet) {
                Some((_, shape)) => Some((Spot::Own, shape)),
                None => match form.instead? {
                    At::Shot(i) => Some((self.spot_of(At::Shot(i))?, self.shape_of(sheet, i))),
                    at => Some((Spot::Own, self.shown(sheet, at)?.1)),
                },
            },
            Large::Ware(i) => Some((Spot::Own, self.shown(sheet, At::Ware(i))?.1)),
            Large::Shot(i) => Some((self.spot_of(At::Shot(i))?, self.shape_of(sheet, i))),
            Large::Clip(i) => {
                let clip = sheet.clips.get(i)?;
                self.reads
                    .awaits(&clip.picture.as_ref()?.url)
                    .then_some((Spot::Own, 1.9))
            }
        }
    }

    /// The picture of something that is sold, or of what is known of it, if it
    /// is there or may still come, and how it is shaped.
    fn shown(&self, sheet: &Sheet, at: At) -> Option<(Url, f32)> {
        let url = match at {
            At::Ware(i) => sheet.wares.get(i)?.picture.as_ref()?.url.clone(),
            At::Thing(i) => Url::parse(sheet.things.get(i)?.pictures.first()?).ok()?,
            _ => return None,
        };
        let there = self.reads.still(&url);
        let shape = there.map(|image| crate::media::aspect(&image));
        let may = shape.is_some() || self.reads.may_come(&url);
        may.then_some((url, shape.unwrap_or(1.4)))
    }

    /// How high what is sold stands by itself on its ground: as large as its
    /// picture is, and no larger.
    fn stage(&self, form: &Form, sheet: &Sheet) -> Option<f32> {
        if form.sort != Sort::Ware {
            return None;
        }
        let url = match form.large {
            Large::Ware(i) => &sheet.wares.get(i)?.picture.as_ref()?.url,
            Large::Shot(i) => &sheet.shots.get(i)?.picture.url,
            _ => return None,
        };
        let image = self.reads.alone(url, false);
        // Until it is there its place is as high as most of them are.
        let high = match (image, self.reads.still(url)) {
            (Some((image, _)), _) => image.size(0).height.0 as f32 * OF_SIZE,
            (None, Some(_)) => return None,
            (None, None) => 240.,
        };
        Some(high.max(STAGE))
    }

    /// The picture its own page gives of itself, and how it is shaped. Its
    /// place is there before the picture is.
    fn own_picture(&self, form: &Form, sheet: &Sheet) -> Option<(Option<Url>, f32)> {
        let all = form.shared.iter().filter_map(|i| sheet.pages.get(*i));
        all.filter_map(|page| self.picture_of(page, form, sheet))
            .next()
    }

    fn picture_of(&self, page: &Page, form: &Form, sheet: &Sheet) -> Option<(Option<Url>, f32)> {
        match self.lead(page)? {
            // It is most often the same one, only larger.
            Lead::Coming(since) if form.instead.is_none() || since.elapsed() < HELD => {
                Some((None, self.kept_shape(form, sheet)))
            }
            Lead::Told { picture, .. } => match picture {
                Shared::Coming => Some((None, self.kept_shape(form, sheet))),
                Shared::There(url, shape) if self.reads.awaits(url) => {
                    let is_near = (1.5..2.5).contains(shape);
                    Some((Some(url.clone()), if is_near { SHARED } else { *shape }))
                }
                _ => None,
            },
            _ => None,
        }
    }

    /// How the place is shaped until its picture is there.
    fn kept_shape(&self, form: &Form, sheet: &Sheet) -> f32 {
        match form
            .instead
            .filter(|_| form.own != form.shared.first().copied())
        {
            Some(At::Shot(i)) => self.shape_of(sheet, i),
            _ => SHARED,
        }
    }

    fn form_words(
        &self,
        told: Told,
        form: &Form,
        sheet: &Sheet,
        frame: Frame,
        cut: usize,
        scale: Scale,
    ) -> Option<Words> {
        let said = sheet.said.as_ref();
        let less = |most: usize| most.saturating_sub(cut).max(2);
        let (words, step, most, loud, told) = match told {
            Told::Line => {
                let line = regional(&form.line.join("  ·  "));
                let step = if frame.tight {
                    text::title()
                } else {
                    text::lead()
                };
                (line, step, 2, Loud::Secondary, false)
            }
            Told::Words(_) => {
                let words = form.words.clone()?;
                let is_long = form.sort == Sort::Word || form.large == Large::None;
                let most = less(if is_long { 6 } else { 4 });
                let step = match frame.tight {
                    true => text::reading(),
                    false if words.len() > 190 => text::lead(),
                    false => text::tale(),
                };
                (words, step, most, Loud::Secondary, true)
            }
            Told::Ours(i) => {
                let words = self.ours_words(i)?;
                let step = match frame.tight {
                    true => text::reading(),
                    false => text::lead(),
                };
                let loud = match (self.has_ours(), i) {
                    (true, 0) => Loud::Primary,
                    (true, _) => Loud::Secondary,
                    _ => Loud::Tertiary,
                };
                (words.to_string(), step, 6, loud, true)
            }
            Told::Asked => {
                let asked = Some(&said?.asked).filter(|asked| !asked.is_empty());
                let asked = asked.unwrap_or(&sheet.name).clone();
                (asked, text::lead(), 1, Loud::Tertiary, false)
            }
            Told::Answer => {
                let said = regional(&said?.said);
                let step = match frame.tight || said.chars().count() > 18 {
                    true => text::display(),
                    false => text::grand(),
                };
                (said, step, 3, Loud::Primary, false)
            }
            Told::Note => (
                match &sheet.weather {
                    Some(_) => sheet.about.clone()?,
                    None => said?.note.clone(),
                },
                text::reading(),
                2,
                Loud::Secondary,
                false,
            ),
            Told::Meaning(i) => {
                let step = if frame.tight {
                    text::reading()
                } else {
                    text::lead()
                };
                (said?.meanings.get(i)?.clone(), step, 3, Loud::Primary, true)
            }
            _ => return None,
        };
        (!words.is_empty()).then(|| Words {
            words: words.into(),
            step,
            most,
            loud,
            told,
            wide: frame.left,
            scale,
        })
    }

    fn rate(&self, i: usize, shelf: Shelf, scale: Scale) -> Option<Rate> {
        let mark = self.marks(scale).into_iter().nth(i)?;
        Some(Rate {
            value: mark.value,
            who: mark.note,
            icon: mark.whose.icon,
            shelf,
            scale,
        })
    }

    /// How good or how much it is, beside each other as far as there is room.
    fn form_rates(&self, form: &Form, frame: Frame, cx: &App) -> Option<Block> {
        const GAP: f32 = 32.;
        const APART: f32 = 12.;
        let (mut x, mut y) = (0., 0.);
        let mut spots = Vec::new();
        for i in &form.figures {
            let rate = self.rate(*i, Shelf::default(), Scale(1.))?;
            let wide = rate.width(cx).min(frame.left);
            if x > 0. && x + wide > frame.left {
                // One more line of them says no more than the first. Beside a
                // page none of the first may be missing.
                if !frame.slim {
                    break;
                }
                (x, y) = (0., y + Rate::HEIGHT + APART);
            }
            let at = Rect::new(x, y, wide, Rate::HEIGHT);
            spots.push((Spot::Mark(*i), at, View::Rate));
            x += wide + GAP;
        }
        (!spots.is_empty()).then(|| Block {
            air: 18.,
            high: y + Rate::HEIGHT,
            spots,
            ..Block::default()
        })
    }

    fn form_facts(&self, form: &Form, sheet: &Sheet, frame: Frame, scale: Scale) -> Option<Facts> {
        let market = sheet.market.as_ref().map(|market| &market.facts);
        let facts = match market.filter(|facts| !facts.is_empty()) {
            Some(facts) => &facts[..facts.len().min(6)],
            None => &form.facts[..],
        };
        let all = self.facts(scale);
        let mut out = all.unwrap_or(Facts {
            facts: Vec::new(),
            rows: true,
            lines: 1,
            open: None,
            trace: None,
            scale,
        });
        let fact = |(name, value): &(String, String)| zephium_ui::parts::found::Fact {
            name: name.clone().into(),
            value: match market {
                Some(_) => counted(&regional(value)).into(),
                None => regional(value).into(),
            },
            page: None,
        };
        out.facts = facts.iter().map(fact).collect();
        out.rows = market.is_none_or(Vec::is_empty) || frame.tight;
        out.lines = 1;
        (!out.facts.is_empty()).then_some(out)
    }

    fn form_acts(&self, form: &Form, frame: Frame, cx: &App) -> Option<Block> {
        let mut x = 0.;
        let mut spots = Vec::new();
        for (i, act) in form.acts.iter().enumerate() {
            let sign = match act.does {
                Does::Open => Sign::Open,
                Does::Get => Sign::Download,
                Does::Play => Sign::Play,
                Does::Go => Sign::Pin,
                Does::Buy => Sign::Shopping,
                Does::Listen => Sign::Music,
            };
            let press = Press {
                words: act.words.clone().into(),
                sign: Some(sign),
                main: i == 0,
                shelf: Shelf::default(),
                scale: Scale(1.),
            };
            let wide = press.width(cx);
            if x + wide > frame.left && x > 0. {
                break;
            }
            let at = Rect::new(x, 0., wide, Press::HEIGHT);
            spots.push((
                self.spot_of(act.at)?,
                at,
                View::Press(act.words.clone().into(), sign, i == 0),
            ));
            x += wide + 10.;
        }
        (!spots.is_empty()).then(|| Block {
            air: 24.,
            high: Press::HEIGHT,
            spots,
            ..Block::default()
        })
    }

    /// Where else it speaks for itself, and what can be done with the search.
    fn form_foot(&self, form: &Form, frame: Frame, cx: &App) -> Option<Block> {
        const HIGH: f32 = Social::SIDE;
        let mut spots = Vec::new();
        // Their marks begin where the words do.
        let mut x = -8.;
        for i in form.marks.iter().take(6) {
            let at = Rect::new(x, 0., Social::SIDE, HIGH);
            spots.push((Spot::Jump(*i), at, View::Social));
            x += Social::SIDE + 2.;
        }
        let feet = self.feet(cx);
        let wide: f32 = feet.iter().take(2).map(|(_, wide)| wide + 4.).sum();
        let mut y = 0.;
        let mut x = match spots.is_empty() {
            true => -PAD,
            false if x + wide > frame.left => {
                y = HIGH + 4.;
                -PAD
            }
            false => (frame.left - wide + PAD).max(x),
        };
        for (n, (spot, wide)) in feet.into_iter().enumerate() {
            if n == 2 || x + wide > frame.left + PAD {
                (x, y) = (-PAD, y + HIGH);
            }
            let at = Rect::new(x, y + (HIGH - FOOT) / 2., wide, FOOT);
            spots.push((spot, at, View::Foot));
            x += wide + 4.;
        }
        (!spots.is_empty()).then(|| Block {
            air: 16.,
            high: y + HIGH,
            spots,
            ..Block::default()
        })
    }

    fn feet(&self, cx: &App) -> Vec<(Spot, f32)> {
        let (still, one) = (Shelf::default(), Scale(1.));
        let foot = |(i, below): (usize, &Below)| {
            let foot: Foot = self.foot(*below, still, one);
            (Spot::Foot(i), foot.width(cx))
        };
        self.laid.below.iter().enumerate().map(foot).collect()
    }

    /// What of it is sold can be shown.
    fn seen_wares(&self, branch: &zephium_search::form::Branch, sheet: &Sheet) -> Vec<At> {
        let is_seen = |at: &&At| {
            let At::Ware(i) = at else { return false };
            let ware = sheet.wares.get(*i).and_then(|ware| ware.picture.as_ref());
            ware.is_some_and(|picture| self.reads.may_come(&picture.url))
        };
        branch.items.iter().filter(is_seen).copied().collect()
    }

    /// What a thing among others is called. Where one of them has no room for
    /// its whole name, they all go without the words they begin with alike.
    fn name_ware(&self, sheet: &Sheet, ware: &Page) -> String {
        let is_long = self.laid.form.as_ref().is_some_and(|form| form.is_long);
        if !is_long {
            return ware.title.clone();
        }
        let seen = self.seen_goods(self.laid.form.as_ref(), sheet);
        let names: Vec<&str> = seen.map(|(name, _)| name).collect();
        zephium_search::form::apart(&ware.title, &names).to_owned()
    }

    /// Everything that is shown as in a shop, and how wide it is shown.
    fn seen_goods<'a>(
        &'a self,
        formed: Option<&'a Formed>,
        sheet: &'a Sheet,
    ) -> impl Iterator<Item = (&'a str, f32)> {
        let spots = formed.into_iter().flat_map(|formed| &formed.spots);
        spots.filter_map(|(spot, at, view)| match (spot, view) {
            (Spot::Side(g, i), View::Goods) => {
                let kind = self.laid.sides.get(*g)?.0;
                Some((&*kind.pages(sheet)?.get(*i)?.title, at.size.x))
            }
            _ => None,
        })
    }

    /// One branch with all its rows. How many of them stand is decided with
    /// the others.
    fn form_limb(
        &self,
        form: &Form,
        branch: &zephium_search::form::Branch,
        frame: Frame,
        sheet: &Sheet,
        cx: &App,
    ) -> Limbed {
        let right = frame.right;
        let half = frame.half;
        let is_read = !form.sort.is_one();
        let read = self.read_here(form, sheet).filter(|_| !frame.slim);
        let seen = self.seen_here(form, sheet).filter(|_| !frame.slim);
        let read = read.filter(|_| seen.is_none());
        let mut out = Limbed {
            rows: Vec::new(),
            gap: 0.,
            least: 1,
            stem: false,
        };
        let spot = |at: &At| self.spot_of(*at);
        let cells = |across: usize, high: f32| {
            let mut row = frame.cells(Rect::new(0., 0., right, high), across);
            // Closer than the columns of the form are.
            let wide = ((right - NEAR * (across as f32 - 1.)) / across as f32).floor();
            for (i, cell) in row.iter_mut().enumerate() {
                *cell = Rect::new((wide + NEAR) * i as f32, 0., wide, high);
            }
            row
        };
        match branch.kind {
            Kind::Pictures => {
                let shots: Vec<usize> = branch
                    .items
                    .iter()
                    .filter(|at| spot(at).is_some())
                    .filter_map(|at| match at {
                        At::Shot(i) => Some(*i),
                        _ => None,
                    })
                    .collect();
                let shapes: Vec<f32> = shots.iter().map(|i| self.shape_of(sheet, *i)).collect();
                let high = match (form.sort, frame.tight) {
                    _ if frame.slim || is_read => SHOT.1,
                    (Sort::Film | Sort::Place, false) => SHOT.0 * 1.2,
                    (_, false) => SHOT.0,
                    (_, true) => SHOT.1,
                };
                let mut shots = shots.into_iter();
                let most = if frame.slim || is_read { 1 } else { 3 };
                for row in wall(&shapes, right, high, NEAR).into_iter().take(most) {
                    let (high, places) = wall_row(&row, right, high * 1.6, NEAR);
                    let place = |(x, wide): (f32, f32)| {
                        let at = Rect::new(x, 0., wide, high);
                        Some((self.spot_of(At::Shot(shots.next()?))?, at, View::Shot))
                    };
                    let row = places.into_iter().filter_map(place).collect();
                    out.rows.push(Block::row(high, row));
                }
                out.gap = NEAR;
            }
            Kind::Watch if frame.slim || is_read => {
                let is_free = |at: &&At| seen.is_none_or(|i| **at != At::Clip(i));
                let clips = branch.items.iter().filter(is_free);
                let across = clips.clone().count().clamp(2, 3);
                let wide = (right - NEAR * (across as f32 - 1.)) / across as f32;
                let wide = wide.floor();
                let high = (wide * 9. / 16.).round() + model::CLIP_WORDS;
                let clips = clips.take(across).filter_map(spot);
                let place = |(i, spot): (usize, Spot)| {
                    let at = Rect::new((wide + NEAR) * i as f32, 0., wide, high);
                    (spot, at, View::Seen)
                };
                let row: Vec<_> = clips.enumerate().map(place).collect();
                if !row.is_empty() {
                    out.rows.push(Block::row(high, row));
                }
            }
            Kind::Parts | Kind::Turns if frame.slim => {
                for row in branch.items.chunks(2).take(3) {
                    let at = |i: usize| {
                        let wide = frame.half + NEAR / 2.;
                        grounded((wide + NEAR) * i as f32, wide - PAD, Part::HEIGHT)
                    };
                    let spots = row.iter().filter_map(spot).enumerate();
                    let row = spots.map(|(i, spot)| (spot, at(i), View::Part)).collect();
                    out.rows.push(Block::row(Part::HEIGHT, row));
                }
            }
            Kind::Watch => {
                let across = if frame.one && right < 420. { 1 } else { 2 };
                for row in branch.items.chunks(across).take(3) {
                    let wide = ((right - frame.gap * (across as f32 - 1.)) / across as f32).floor();
                    let clips = row.iter().filter_map(|at| {
                        let Some(Spot::Side(g, i)) = spot(at) else {
                            return None;
                        };
                        Some((Spot::Side(g, i), sheet.clips.get(i)?))
                    });
                    let clips: Vec<(Spot, &Clip)> = clips.collect();
                    let still = (Still::Coming, Shelf::default(), Scale(1.));
                    let card = |clip| self.clip_card(clip, still.0.clone(), still.1, still.2);
                    let highs = clips.iter().map(|(_, clip)| card(clip).height(wide, cx));
                    let high = highs.fold(0., f32::max);
                    let place = |(i, (spot, _)): (usize, &(Spot, &Clip))| {
                        let at = grounded((wide + frame.gap) * i as f32, wide, high);
                        (*spot, at, View::Clip)
                    };
                    let row = clips.iter().enumerate().map(place).collect();
                    out.rows.push(Block::row(high - 8., row));
                }
                // Their grounds begin over them.
                for row in &mut out.rows {
                    for (_, at, _) in &mut row.spots {
                        at.origin.y -= 8.;
                    }
                }
                out.gap = 12.;
            }
            Kind::Parts | Kind::Turns => {
                let wide = if right > 420. { half.max(260.) } else { right };
                let part = |at: &At| {
                    let place = grounded(Part::STEM + 4., wide - Part::STEM, Part::HEIGHT);
                    Some(Block::row(
                        Part::HEIGHT,
                        vec![(spot(at)?, place, View::Part)],
                    ))
                };
                out.rows = branch
                    .items
                    .iter()
                    .filter_map(part)
                    .take(MOST_ROWS)
                    .collect();
                out.stem = true;
                out.least = 3;
            }
            Kind::Wares if !frame.slim && self.seen_wares(branch, sheet).len() >= 2 => {
                let across = if right > 420. { 3 } else { 2 };
                let wide = cells(across, 1.)[0].size.x;
                let high = Goods::height(wide);
                let seen = self.seen_wares(branch, sheet).into_iter();
                let place = |(at, place): (At, Rect)| Some((spot(&at)?, place, View::Goods));
                let row = seen.zip(cells(across, high)).filter_map(place).collect();
                out.rows.push(Block::row(high, row));
            }
            Kind::Where => {
                let across = match right {
                    _ if right > 520. => 3,
                    _ if right > 340. => 2,
                    _ => 1,
                };
                let most = if frame.slim { 1 } else { 3 };
                for row in branch.items.chunks(across).take(most) {
                    let places = cells(across, Tile::HEIGHT);
                    let place = |(at, place): (&At, Rect)| Some((spot(at)?, place, View::Tile));
                    let row = row.iter().zip(places).filter_map(place).collect();
                    out.rows.push(Block::row(Tile::HEIGHT, row));
                }
                out.gap = NEAR;
            }
            Kind::Cast => {
                let (mut x, mut row) = (0., Vec::new());
                for at in &branch.items {
                    let Some(Spot::Cast(i)) = spot(at) else {
                        continue;
                    };
                    let wide = self.chip(sheet, i, Shelf::default(), Scale(1.));
                    let wide = wide.map_or(0., |chip| chip.width(cx));
                    if x + wide > right && !row.is_empty() {
                        out.rows
                            .push(Block::row(Chip::HEIGHT, std::mem::take(&mut row)));
                        x = 0.;
                    }
                    let at = Rect::new(x, 0., wide, Chip::HEIGHT);
                    row.push((Spot::Cast(i), at, View::Chip));
                    x += wide + 8.;
                }
                if !row.is_empty() {
                    out.rows.push(Block::row(Chip::HEIGHT, row));
                }
                out.gap = 8.;
            }
            // Without their pictures things are told in rows, like all else.
            Kind::Say
            | Kind::Read
            | Kind::News
            | Kind::Near
            | Kind::Asks
            | Kind::Choice
            | Kind::Wares => {
                let quote = branch.quote.as_ref();
                if let Some((at, words)) = quote
                    && let Some(own) = spot(at)
                    && let Some(quote) =
                        self.quote(sheet, *at, words, right, Shelf::default(), Scale(1.))
                {
                    let high = quote.height(cx);
                    let place = grounded(0., right, high);
                    let view = View::Quote(words.clone().into());
                    out.rows.push(Block::row(high, vec![(own, place, view)]));
                }
                let is_quoted = |at: &&At| {
                    let is_open = |i: usize| **at == At::Page(i);
                    quote.is_none_or(|(of, _)| of != *at) && !read.is_some_and(is_open)
                };
                let view = match branch.kind {
                    Kind::News => View::Story,
                    Kind::Choice => View::Choice,
                    Kind::Read | Kind::Say if is_read => View::Page,
                    _ => View::Line,
                };
                let line = |at: &At| {
                    let own = spot(at)?;
                    let line = self.line(sheet, own, &view, right, Shelf::default(), Scale(1.))?;
                    let high = line.height(cx);
                    let place = grounded(0., right, high);
                    Some(Block::row(high, vec![(own, place, view.clone())]))
                };
                // Those that stand under the question do not stand here too.
                let taken = match branch.kind == Kind::Choice && !frame.slim {
                    true => self.places_left(form, frame, sheet, cx),
                    false => 0,
                };
                let rest = branch.items.iter().filter(is_quoted).skip(taken);
                let rest = rest.filter_map(line);
                let most = match branch.kind {
                    Kind::Read | Kind::Choice if is_read => 2 * MOST_ROWS,
                    _ if frame.slim => 3,
                    _ => MOST_ROWS,
                };
                out.rows.extend(rest.take(most));
                out.gap = 2.;
                out.least = match branch.kind {
                    Kind::Choice => 4,
                    Kind::Read if is_read => 3,
                    _ if frame.slim => 1,
                    _ => 2,
                };
            }
            Kind::Table => {
                for at in &branch.items {
                    let At::Table(i) = at else { continue };
                    let rows = sheet.tables[*i].rows.len().min(10);
                    let high = Standings::height(rows);
                    out.rows.push(Block::told(0., right, high, Told::Table(*i)));
                }
                out.gap = 20.;
            }
            Kind::Hours => {
                if self.course(right, Scale(1.)).is_some() {
                    let mut hours = Block::told(0., right, Course::HEIGHT, Told::Hours);
                    hours.high -= Course::BARE;
                    hours.told[0].1.origin.y -= Course::BARE;
                    out.rows.push(hours);
                }
            }
            Kind::Meets => {
                let row = |at: &At| {
                    let place = grounded(0., right, VersusRow::HEIGHT);
                    Some(Block::row(
                        VersusRow::HEIGHT,
                        vec![(spot(at)?, place, View::Meet)],
                    ))
                };
                out.rows = branch.items.iter().filter_map(row).take(5).collect();
                out.gap = 2.;
                out.least = 2;
            }
        }
        out
    }

    fn places_left(&self, form: &Form, frame: Frame, sheet: &Sheet, cx: &App) -> usize {
        let room = self.asked_room(form, frame, sheet, self.form_height(), cx) - ASKED_AIR;
        self.form_places(form, frame, sheet, room, cx)
            .map_or(0, |rows| rows.len())
    }

    /// How much is left under what was asked.
    fn asked_room(&self, form: &Form, frame: Frame, sheet: &Sheet, high: f32, cx: &App) -> f32 {
        let head = self.question_head(form, sheet, frame, frame.left, cx);
        let room = high - head.high - ASKED_AIR;
        if frame.one {
            room * 0.5
        } else {
            room
        }
    }

    /// What was asked, and under it the page that answers it.
    fn form_asked(
        &self,
        form: &Form,
        frame: Frame,
        sheet: &Sheet,
        high: f32,
        cx: &App,
    ) -> Vec<Block> {
        const AIR: f32 = ASKED_AIR;
        let room = self.asked_room(form, frame, sheet, high, cx);
        let mut out = vec![self.question_head(form, sheet, frame, frame.left, cx)];
        // Beside a page that was opened every page is only a row.
        let read = self.read_here(form, sheet).filter(|_| !frame.slim);
        if let Some(i) = self.seen_here(form, sheet).filter(|_| !frame.slim)
            && let Some(clip) = sheet.clips.get(i)
            && let Some(spot) = self.spot_of(At::Clip(i))
        {
            let still = (Still::Coming, Shelf::default(), Scale(1.));
            let card = self.clip_card(clip, still.0, still.1, still.2);
            let tall = card.height(frame.left, cx).min(room);
            let at = grounded(0., frame.left, tall);
            let mut film = Block::row(tall, vec![(spot, at, View::Clip)]);
            film.air = AIR - 8.;
            out.push(film);
            return out;
        }
        let one = (Shelf::default(), Scale(1.));
        if let Some(blocks) = self.form_answer(form, frame, sheet, room, cx) {
            out.extend(blocks);
            return out;
        }
        if let Some(i) = read
            && let Some(set) = self.set_page(
                sheet,
                i,
                Point::new(frame.left, 0.),
                frame.tight,
                one.0,
                one.1,
            )
        {
            let tall = set.height(cx).min(room.max(240.));
            let at = Rect::new(0., 0., frame.left, tall);
            let mut set = Block::row(tall, vec![(Spot::Page(i), at, View::Set)]);
            set.air = AIR;
            out.push(set);
        }
        out
    }

    /// What one of the pages has of what was asked, where it was read for more
    /// than its words: two that are held against each other, or the best of
    /// their kind. Its place is there while they are asked.
    fn form_answer(
        &self,
        form: &Form,
        frame: Frame,
        sheet: &Sheet,
        room: f32,
        cx: &App,
    ) -> Option<Vec<Block>> {
        const AIR: f32 = ASKED_AIR;
        if form.sort == Sort::List {
            return self.form_places(form, frame, sheet, room - AIR, cx);
        }
        let may = self.may_answer(form, sheet);
        let best = Self::told_as_best(sheet);
        let is_there = !sheet.held.is_empty() || !sheet.picks.is_empty() && !best.is_empty();
        if frame.slim || !is_there && !may {
            return None;
        }
        // Where it is from stands under it, and can be opened there.
        let from = sheet.answered_by.and_then(|i| {
            let (spot, still) = (Spot::Page(i), (Shelf::default(), Scale(1.)));
            let line = self.line(sheet, spot, &View::Line, frame.left, still.0, still.1)?;
            let high = line.height(cx);
            let place = grounded(0., frame.left, high);
            Some(Block::row(high, vec![(spot, place, View::Line)]))
        });
        let mut left = room - AIR - from.as_ref().map_or(0., |from| from.high + AIR);
        let mut out = Vec::new();
        match &sheet.seek {
            Seek::Two(_) => {
                let duel = self.duel(sheet, may, frame.left, false, Scale(1.))?;
                let duel = self.duel_within(duel, left, cx);
                out.push(Block::told(AIR, frame.left, duel.height(cx), Told::Duel));
                if sheet.held.iter().any(|row| row.rest) {
                    let place = grounded(0., frame.left, Fold::HEIGHT);
                    let fold = vec![(Spot::All, place, View::All)];
                    let fold = Block::row(Fold::HEIGHT, fold);
                    out.push(Block { air: 0., ..fold });
                }
                out.extend(self.form_by(form.credits(sheet), 0, frame.left, 8., cx));
            }
            Seek::Best(_) => {
                let card = |i: usize, x: f32, wide: f32| {
                    let best = self.best(sheet, i, wide, false, Scale(1.))?;
                    let spot = self.spot_of(At::Pick(i));
                    let spot = spot.unwrap_or(Spot::Side(usize::MAX, i));
                    let high = best.height(cx);
                    Some((spot, Rect::new(x, 0., wide, high), View::Best))
                };
                let (first, others) = best.split_first()?;
                let first = card(*first, 0., frame.left)?;
                left -= first.1.size.y;
                out.push(Block {
                    air: AIR,
                    ..Block::row(first.1.size.y, vec![first])
                });
                let (gap, least) = CARDS;
                let fit = ((frame.left + gap) / (least + gap)) as usize;
                let others = &others[..others.len().min(fit)];
                let wide = (frame.left + gap) / others.len().max(1) as f32 - gap;
                let places = (0..).map(|n| n as f32 * (wide + gap));
                let row = others.iter().zip(places);
                let row: Option<Vec<_>> = row.map(|(i, x)| card(*i, x, wide)).collect();
                let mut row = row.unwrap_or_default();
                let high = row.iter().map(|one| one.1.size.y).fold(0., f32::max);
                row.iter_mut().for_each(|one| one.1.size.y = high);
                if !row.is_empty() && high + gap <= left {
                    let row = Block::row(high, row);
                    out.push(Block { air: gap, ..row });
                }
                out.extend(self.form_by(form.credits(sheet), 0, frame.left, 8., cx));
            }
            Seek::Words | Seek::Code => return None,
        }
        out.extend(from.map(|from| Block { air: 14., ..from }));
        Some(out)
    }

    /// The places that were asked for stand under the question, as many as have
    /// room, and the pages about them beside it. Each of them is as good an
    /// answer as the others.
    fn form_places(
        &self,
        form: &Form,
        frame: Frame,
        sheet: &Sheet,
        room: f32,
        cx: &App,
    ) -> Option<Vec<Block>> {
        let mut left = room;
        let mut out = Vec::new();
        let all = Self::places_of(form, sheet);
        let of = |at: &At| match at {
            At::Page(i) => sheet.pages.get(*i),
            _ => None,
        };
        // A few of them are seen as large as there is room for.
        let high = |page| {
            let large = self.place(page, true, frame.left, false, Scale(1.));
            large.height(cx)
        };
        let large = all.iter().filter_map(of).map(high).sum::<f32>() <= left;
        for at in &all[..] {
            let Some(page) = of(at) else { continue };
            let pick = self.place(page, large, frame.left, false, Scale(1.));
            let high = pick.height(cx);
            if high > left && out.len() >= PLACES {
                break;
            }
            left -= high;
            let place = grounded(0., frame.left, high);
            let mut row = Block::row(high, vec![(self.spot_of(*at)?, place, View::Place(large))]);
            row.air = if out.is_empty() { 12. } else { 0. };
            out.push(row);
        }
        (!out.is_empty()).then_some(out)
    }

    /// The places among what was found, where it is a list of such.
    fn places_of(form: &Form, sheet: &Sheet) -> Vec<At> {
        let of = form
            .branches
            .iter()
            .find(|branch| branch.kind == Kind::Choice);
        let of = of.filter(|_| form.sort == Sort::List && sheet.days.is_none());
        let is_place = |at: &&At| matches!(at, At::Page(i) if sheet.pages[*i].ask.is_some());
        let all = of.map_or(&[][..], |branch| &branch.items[..]).iter();
        all.filter(is_place).copied().collect()
    }

    /// One of the places that were asked for: how good it is, what it costs,
    /// where it is, and whether one can go there now.
    fn place(&self, page: &Page, large: bool, wide: f32, dark: bool, scale: Scale) -> Pick {
        let text = page.text.as_deref().unwrap_or_default();
        let parts: Vec<&str> = text.split(" · ").filter(|part| !part.is_empty()).collect();
        // What is to be had there and what it costs, and then where it is.
        let (what, street) = match &parts[..] {
            [what @ .., street] if !what.is_empty() => (what, Some(regional(street))),
            what => (what, None),
        };
        let price = page.price.as_deref().map(regional);
        let what = what.iter().map(|part| regional(part));
        let role: Vec<String> = what.chain(price).collect();
        let why: Vec<String> = [street, page.open.clone()].into_iter().flatten().collect();
        let rated = page.rated().map(|rated| regional(&rated));
        let rated = rated.unwrap_or_default();
        let (good, by) = rated.split_once(" (").unwrap_or((&rated, ""));
        Pick {
            role: role.join("  ·  ").into(),
            name: page.title.clone().into(),
            why: why.join(if large { "\n" } else { "  ·  " }).into(),
            good: good.to_owned().into(),
            of: match by.trim_end_matches(')') {
                "" => SharedString::default(),
                by => format!("{by} ratings").into(),
            },
            picture: self.goods(page.picture.as_ref(), dark),
            size: match large {
                true => Size::Place,
                false => Size::Other,
            },
            wide,
            shelf: Shelf::default(),
            scale,
        }
    }

    /// Who said what stands there and where that can be read, in one line.
    /// The first of them is the one that goes by `first`.
    fn form_by<'a>(
        &self,
        all: impl IntoIterator<Item = &'a zephium_search::form::By>,
        first: usize,
        wide: f32,
        air: f32,
        cx: &App,
    ) -> Option<Block> {
        let all: Vec<_> = all.into_iter().collect();
        let is_one = all.iter().all(|(name, _)| *name == all[0].0);
        let asked: &[String] = match self.sheet().map(|sheet| &sheet.seek) {
            Some(Seek::Two(two)) => two,
            _ => &[],
        };
        let mut out = Block {
            air,
            ..Block::default()
        };
        let mut x = 0.;
        for (i, (name, url)) in all.iter().enumerate() {
            let is_first = i == 0 || all[i - 1].0 != *name;
            let of = zephium_search::form::titled(url, asked).filter(|_| all.len() > 1 && is_one);
            let said: SharedString = match (is_first, of) {
                (true, Some(of)) => format!("From {name}: {of}").into(),
                (true, None) if i == 0 => format!("From {name}").into(),
                (_, of) => of.unwrap_or_else(|| name.clone()).into(),
            };
            let own = self.by_words(said.clone(), false, Scale(1.));
            let (end, high) = (own.end(cx).0.ceil() + 2., own.height(cx));
            if x + end > wide {
                break;
            }
            out.high = high;
            out.spots.push((
                Spot::By(first + i),
                Rect::new(x, 0., end, high),
                View::By(said),
            ));
            x += end + 10.;
        }
        (!out.spots.is_empty()).then_some(out)
    }

    fn by_words(&self, words: SharedString, over: bool, scale: Scale) -> Words {
        Words {
            words,
            step: text::small(),
            most: 1,
            loud: if over { Loud::Primary } else { Loud::Tertiary },
            told: false,
            wide: 2000.,
            scale,
        }
    }

    fn shows_all(&self) -> bool {
        self.now.as_ref().is_some_and(|now| now.all)
    }

    /// As many rows as have room, or every one where they asked for that.
    fn duel_within(&self, duel: Duel, room: f32, cx: &App) -> Duel {
        match self.shows_all() {
            true => duel,
            false => duel.within(room, cx),
        }
    }

    /// Two that were asked for together. Until one of the pages tells them
    /// apart, what they are called stands there and what may still come.
    fn duel(&self, sheet: &Sheet, may: bool, wide: f32, dark: bool, scale: Scale) -> Option<Duel> {
        const WAITS: usize = 5;
        let Seek::Two(two) = &sheet.seek else {
            return None;
        };
        let held = |n: usize| {
            let ware = sheet.wares.iter().position(|ware| {
                ware.picture.is_some() && zephium_search::form::is_same(&two[n], &ware.title)
            });
            let known = sheet
                .things
                .get(n)
                .filter(|thing| !thing.pictures.is_empty());
            let known = known.and_then(|_| self.shown(sheet, At::Thing(n)));
            let own = ware.and_then(|i| self.shown(sheet, At::Ware(i)));
            let picture = match own.or(known) {
                Some((url, _)) => match self.goods(Some(&at(url)), dark) {
                    Still::None => Still::Coming,
                    there => there,
                },
                None if self.wonders_still() => Still::Coming,
                None => Still::None,
            };
            Held {
                name: two[n].clone().into(),
                picture,
                ..Held::default()
            }
        };
        let mut of = [held(0), held(1)];
        // A hole beside a picture says that something is missing.
        if of.iter().any(|held| held.picture.is_none()) {
            of.iter_mut().for_each(|held| held.picture = Still::None);
        }
        let cell = |value: &String| Measured {
            value: match value.is_empty() {
                true => Val::None,
                // The boxes they are from are written in English.
                false => zephium_host::cards::runs::regional_english(value).into(),
            },
            ..Measured::default()
        };
        // "19.0" is a version and no figure.
        let told = |row: &zephium_search::Row, value: &String| match row
            .name
            .to_lowercase()
            .contains("version")
        {
            true => Measured {
                value: Val::Is(value.clone().into()),
                ..Measured::default()
            },
            false => cell(value),
        };
        let row = |row: &zephium_search::Row| {
            let cells = row.of.iter().enumerate().map(|(i, value)| Measured {
                best: row.better == Some(i),
                ..told(row, value)
            });
            Measure {
                name: row.name.clone().into(),
                cells: cells.collect(),
                loud: false,
            }
        };
        let all = self.shows_all();
        let shown = sheet.held.iter().filter(|row| all || !row.rest);
        let by: Vec<Measure> = match sheet.held.is_empty() {
            false => shown.map(row).collect(),
            true if may => (0..WAITS)
                .map(|_| Measure {
                    cells: vec![
                        Measured {
                            value: Val::Coming,
                            ..Measured::default()
                        };
                        2
                    ],
                    ..Measure::default()
                })
                .collect(),
            true => return None,
        };
        Some(Duel {
            name: SharedString::default(),
            of,
            by,
            per: SharedString::default(),
            taken: None,
            does: None,
            wide,
            scale,
        })
    }

    /// Those that are seen of them, or as many places as they will take.
    fn told_as_best(sheet: &Sheet) -> Vec<usize> {
        match sheet.picks.is_empty() {
            true => (0..OTHERS).collect(),
            false => sheet.best().take(1 + OTHERS).collect(),
        }
    }

    /// One of those a page names as the best, or a place for it.
    fn best(&self, sheet: &Sheet, i: usize, wide: f32, dark: bool, scale: Scale) -> Option<Best> {
        let is_shown = |pick: &Page| {
            let picture = pick.picture.as_ref();
            picture.is_some_and(|picture| self.reads.may_come(&picture.url))
        };
        let coming = sheet.picks.is_empty();
        // The one they would take is seen, where somebody shows it.
        let first = Self::told_as_best(sheet).first() == Some(&i);
        let best = Best {
            role: SharedString::default(),
            name: SharedString::default(),
            why: SharedString::default(),
            by: SharedString::default(),
            price: SharedString::default(),
            costs: SharedString::default(),
            picture: Still::Coming,
            coming,
            first,
            marks: Vec::new(),
            seen: first && sheet.picks.get(i).is_none_or(is_shown),
            wide,
            shelf: Shelf::default(),
            scale,
        };
        if coming {
            return Some(best);
        }
        let of = sheet.picks.get(i)?;
        // Whoever names it, by their signs, as far as all of them have one.
        let sites = of.site.split(", ").filter(|site| !site.is_empty());
        let mark = |site: &str| {
            let page = sheet.pages.iter().find(|page| page.site == site)?;
            self.place_icon(&page.site, &page.url, page.icon.as_ref())
        };
        let marks: Option<Vec<_>> = sites.map(mark).collect();
        let price = regional(of.price.as_deref().unwrap_or_default());
        let sum = sheet
            .sums
            .iter()
            .find(|(of_, _)| Some(of_) == of.price.as_ref());
        let (price, costs) = match sum {
            Some((_, sum)) => (format!("about {sum}"), price),
            None => (price, String::new()),
        };
        Some(Best {
            marks: marks.unwrap_or_default(),
            role: of.by.clone().unwrap_or_default().into(),
            name: of.title.clone().into(),
            why: regional(of.text.as_deref().unwrap_or_default()).into(),
            by: of.site.clone().into(),
            price: price.into(),
            costs: costs.into(),
            picture: match self.goods(of.picture.as_ref(), dark) {
                Still::None if is_shown(of) => Still::Coming,
                picture => picture,
            },
            ..best
        })
    }

    /// What was asked, and what can be done with it.
    fn question_head(
        &self,
        form: &Form,
        sheet: &Sheet,
        frame: Frame,
        wide: f32,
        cx: &App,
    ) -> Block {
        let one = Scale(1.);
        let named = Frame {
            left: wide,
            ..frame
        };
        let high = self.asked_words(sheet, named, one).height(cx);
        let mut out = Block::told(0., wide, high, Told::Name);
        let mut y = high;
        // For which days, where it is about some.
        if let Some(about) = self.form_words(Told::Line, form, sheet, named, 0, one) {
            let high = about.height(cx);
            out.told
                .push((Told::Line, Rect::new(0., y + 8., wide, high)));
            y += 8. + high;
        }
        for i in 0..self.ours_count() {
            let Some(words) = self.form_words(Told::Ours(i), form, sheet, named, 0, one) else {
                break;
            };
            y += if i == 0 { 16. } else { 8. };
            // What is waited for has its place at once.
            let lines = if self.ours_come() { 3. } else { 0. };
            let high = words.height(cx);
            let line = f32::from(words.step.line);
            out.told.push((Told::Ours(i), Rect::new(0., y, wide, high)));
            y += high.max(lines * line);
        }
        let first = form.credits(sheet).count();
        if let Some(by) = self.form_by(self.ours_by(), first, wide, 0., cx) {
            y += 10.;
            let here = |(spot, at, view): (Spot, Rect, View)| {
                (spot, at.translated(Point::new(0., y)), view)
            };
            out.spots.extend(by.spots.into_iter().map(here));
            y += by.high;
        }
        y += 12.;
        out.high = y + FOOT;
        for (spot, at, view) in self.question_feet(form, sheet, wide, cx) {
            let at = at.translated(Point::new(0., y));
            out.high = out.high.max(at.end().y);
            out.spots.push((spot, at, view));
        }
        out
    }

    /// What can be done with a question, in as many lines as that takes.
    fn question_feet(
        &self,
        form: &Form,
        sheet: &Sheet,
        wide: f32,
        cx: &App,
    ) -> Vec<(Spot, Rect, View)> {
        const LINE: f32 = FOOT + 2.;
        let (still, one) = (Shelf::default(), Scale(1.));
        let mut out = Vec::new();
        let (mut x, mut y) = (0., 0.);
        let acts = form.acts.iter().filter_map(|act| {
            let view = View::Go(act.words.clone().into());
            Some((self.spot_of(act.at)?, act.words.clone(), view))
        });
        let acts = acts.map(|(spot, words, view)| {
            (spot, self.go_way(words.into(), still, one).width(cx), view)
        });
        let steps = self.steps_way(still, one);
        let steps = steps.map(|way| (Spot::Steps, way.width(cx), View::Way));
        let brief = self.brief_way(form, sheet, still, one);
        let brief = brief.map(|way| (Spot::Brief, way.width(cx), View::Brief));
        for (spot, own, view) in acts.chain(brief).chain(steps) {
            if x + own > wide && x > 0. {
                (x, y) = (0., y + LINE);
            }
            out.push((spot, Rect::new(x, y, own, FOOT), view));
            x += own + 8.;
        }
        if x == 0. {
            x = -PAD;
        }
        for (spot, own) in self.feet(cx) {
            if x + own > wide + PAD && x > 0. {
                (x, y) = (-PAD, y + LINE);
            }
            out.push((spot, Rect::new(x, y, own, FOOT), View::Foot));
            x += own + 4.;
        }
        out
    }

    fn go_way(&self, name: SharedString, shelf: Shelf, scale: Scale) -> Way {
        Way {
            name,
            note: SharedString::default(),
            icon: None,
            main: true,
            shelf,
            scale,
        }
    }

    /// The question itself, or what is looked for a list of.
    fn asked_words(&self, sheet: &Sheet, frame: Frame, scale: Scale) -> Words {
        let name = self.name_of_now(sheet);
        let fits = name.chars().count() <= 26;
        Words {
            words: name,
            step: match (frame.tight, fits) {
                (true, _) => text::large(),
                (false, true) => text::display(),
                (false, false) => text::large(),
            },
            most: 3,
            loud: Loud::Primary,
            told: false,
            wide: frame.left,
            scale,
        }
    }

    fn set_page(
        &self,
        sheet: &Sheet,
        i: usize,
        size: Point,
        tight: bool,
        shelf: Shelf,
        scale: Scale,
    ) -> Option<SetPage> {
        let page = sheet.pages.get(i)?;
        let is_place = page.ask.is_some();
        // A list of places or flights is chosen from by these.
        let price = page.price.as_deref().map(regional);
        let rated = page.rated().map(|rated| regional(&rated));
        let is_flight = page.price.is_some() && sheet.days.is_some();
        let (figure, facts) = match (is_place, is_flight) {
            (true, _) => (
                String::new(),
                [rated, price, page.open.clone()]
                    .into_iter()
                    .flatten()
                    .collect(),
            ),
            (_, true) => (price.unwrap_or_default(), Vec::new()),
            _ => (String::new(), Vec::new()),
        };
        let facts: Vec<String> = facts;
        let mut words: Vec<Passage> = Vec::new();
        let mut by = page.by.clone();
        let mut when = page.when.clone();
        let (mut picture, mut shape) = (Still::None, SHARED);
        let mut aside = Still::None;
        if let Some(Lead::Told {
            told,
            picture: shared,
            ..
        }) = self.lead(page)
        {
            words = told.words.iter().map(passage).collect();
            by = by.or_else(|| told.by.clone().filter(|by| by.chars().count() < 32));
            by = by.filter(|by| !zephium_search::same(by, &page.site));
            when = when.or_else(|| told.when.as_deref().map(regional));
            picture = match shared {
                Shared::Coming => Still::Coming,
                Shared::There(url, _) if self.reads.awaits(url) => self.still_at(url.clone()),
                _ => Still::None,
            };
        }
        if picture.is_none() {
            // The small pictures of an engine are only blown up in a large
            // place.
            let small = page.picture.as_ref();
            let there = small.and_then(|small| self.reads.still(&small.url));
            match there {
                Some(image) if image.size(0).width.0 >= 320 => {
                    picture = self.picture(small);
                    shape = crate::media::aspect(&image);
                }
                Some(image) if is_place && image.size(0).width.0 >= 64 => {
                    aside = self.picture(small);
                }
                _ => {}
            }
        }
        let mut by: Vec<SharedString> = [by, when].into_iter().flatten().map(Into::into).collect();
        let mut icon = self.place_icon(&page.site, &page.url, page.icon.as_ref());
        if is_place {
            // What kind of place it is stands under its name, and where it is
            // under that.
            let text = page.text.as_deref().unwrap_or_default();
            let mut all: Vec<SharedString> = text
                .split(" · ")
                .map(|part| regional(part).into())
                .collect();
            let street = all.pop().filter(|_| !all.is_empty());
            by = all;
            words = street.into_iter().map(Passage::Words).collect();
            icon = None;
        }
        if words.is_empty() {
            let own = page.text.iter();
            let own = own.flat_map(|text| zephium_search::Passage::of(text));
            words = own.map(|part| passage(&part)).collect();
        }
        Some(SetPage {
            title: page.title.clone().into(),
            site: page.site.clone().into(),
            by,
            icon,
            picture,
            shape,
            aside,
            figure: figure.into(),
            facts: facts.join("  ·  ").into(),
            words,
            came: self.told_seen(page),
            wide: size.x,
            high: size.y,
            tight,
            shelf,
            scale,
        })
    }

    /// The page, story or question at `spot` in a line.
    fn line(
        &self,
        sheet: &Sheet,
        spot: Spot,
        view: &View,
        wide: f32,
        shelf: Shelf,
        scale: Scale,
    ) -> Option<Line> {
        let mut line = Line {
            title: SharedString::default(),
            by: Vec::new(),
            said: SharedString::default(),
            says: 1,
            icon: None,
            site: SharedString::default(),
            sign: None,
            end: SharedString::default(),
            picture: Still::None,
            most: 2,
            story: *view == View::Story,
            wide,
            shelf,
            scale,
        };
        let page = match spot {
            Spot::Page(i) => sheet.pages.get(i)?,
            Spot::Side(g, i) => match self.laid.sides.get(g)?.0 {
                Beside::Asks => {
                    line.title = sheet.asks.get(i)?.clone().into();
                    line.sign = Some(Sign::Search);
                    return Some(line);
                }
                Beside::Near => {
                    let page = sheet.nearby.get(i)?;
                    line.title = page.title.clone().into();
                    let rated = page.rated().map(|rated| regional(&rated));
                    let all = [page.open.clone(), rated, page.by.clone()];
                    line.by = all.into_iter().flatten().map(Into::into).collect();
                    line.sign = Some(Sign::Pin);
                    return Some(line);
                }
                Beside::Wares => {
                    let page = sheet.wares.get(i)?;
                    line.title = page.title.clone().into();
                    let rated = page.rated().map(|rated| regional(&rated));
                    line.by = rated.into_iter().map(Into::into).collect();
                    line.sign = Some(Sign::Shopping);
                    line.end = regional(page.price.as_deref().unwrap_or_default()).into();
                    return Some(line);
                }
                kind => kind.pages(sheet)?.get(i)?,
            },
            _ => return None,
        };
        let is_named = zephium_search::same(&page.title, &sheet.name);
        line.title = match is_named {
            true if !page.good.title.is_empty() => page.good.title.clone().into(),
            _ => page.title.clone().into(),
        };
        let of = match &page.by {
            Some(by) if !by.is_empty() && !zephium_search::same(by, &page.site) => {
                format!("{}, {by}", page.site)
            }
            _ => page.site.clone(),
        };
        // A site that is called as its page is says so only once.
        let of = Some(of).filter(|of| *of != line.title);
        line.by = [of, page.when.clone()]
            .into_iter()
            .flatten()
            .filter(|w| !w.is_empty())
            .map(Into::into)
            .collect();
        match page.ask {
            Some(_) => line.sign = Some(Sign::Pin),
            None => line.icon = self.place_icon(&page.site, &page.url, page.icon.as_ref()),
        }
        line.site = page.site.clone().into();
        line.end = regional(page.price.as_deref().unwrap_or_default()).into();
        if *view == View::Page {
            line.said = page.text.clone().unwrap_or_default().into();
        }
        if *view == View::Choice {
            self.choice(sheet, page, &mut line);
        }
        if *view == View::Story {
            let own = page.picture.as_ref();
            let own = own.filter(|picture| self.reads.awaits(&picture.url));
            line.picture = match (self.lead(page), own) {
                (
                    Some(Lead::Told {
                        picture: Shared::There(url, _),
                        ..
                    }),
                    _,
                ) if self.reads.awaits(url) => self.still_at(url.clone()),
                (
                    Some(Lead::Told {
                        picture: Shared::Coming,
                        ..
                    }),
                    None,
                ) => Still::Coming,
                (_, Some(picture)) => self.picture(Some(picture)),
                _ => Still::None,
            };
        }
        Some(line)
    }

    /// What one of those that were asked for is chosen by: how good it is, what
    /// it costs, and whether one can go there now.
    fn choice(&self, sheet: &Sheet, page: &Page, line: &mut Line) {
        let text = page.text.as_deref().unwrap_or_default();
        let mut parts = text.split(" · ").filter(|part| !part.is_empty());
        let told: Vec<SharedString> = match sheet.days.is_some() {
            true => parts.map(|part| regional(part).into()).collect(),
            false => {
                let price = page.price.as_deref().map(regional);
                let kind = parts.next().map(regional);
                let all = [kind, price, page.open.clone()];
                all.into_iter().flatten().map(Into::into).collect()
            }
        };
        line.by = told;
        if let Some(rated) = page.rated().filter(|_| sheet.days.is_none()) {
            line.end = regional(&rated).into();
        }
        let own = page.picture.as_ref();
        let own = own.filter(|picture| self.reads.awaits(&picture.url));
        if let Some(picture) = own {
            line.picture = self.picture(Some(picture));
        }
    }

    fn quote(
        &self,
        sheet: &Sheet,
        at: At,
        words: &str,
        wide: f32,
        shelf: Shelf,
        scale: Scale,
    ) -> Option<Quote> {
        let page = match at {
            At::Voice(i) => sheet.voices.get(i)?,
            At::Page(i) => sheet.pages.get(i)?,
            _ => return None,
        };
        let by = [page.by.clone(), Some(page.site.clone()), page.when.clone()];
        Some(Quote {
            words: format!("“{words}”").into(),
            by: by
                .into_iter()
                .flatten()
                .filter(|w| !w.is_empty())
                .map(Into::into)
                .collect(),
            icon: self.place_icon(&page.site, &page.url, page.icon.as_ref()),
            site: page.site.clone().into(),
            wide,
            shelf,
            scale,
        })
    }

    fn chip(&self, sheet: &Sheet, i: usize, shelf: Shelf, scale: Scale) -> Option<Chip> {
        Some(Chip {
            name: sheet.people.get(i)?.clone().into(),
            shelf,
            scale,
        })
    }

    fn part(name: &str, wide: f32, shelf: Shelf, scale: Scale) -> Part {
        Part {
            name: name.to_owned().into(),
            note: SharedString::default(),
            sign: sign_of(name),
            wide,
            shelf,
            scale,
        }
    }

    fn tile(
        &self,
        sheet: &Sheet,
        spot: Spot,
        wide: f32,
        dark: bool,
        shelf: Shelf,
        scale: Scale,
    ) -> Option<Tile> {
        let of_page = |page: &Page, name: &str| {
            let price = page.price.as_deref().map(regional);
            let rated = page.rated().map(|rated| regional(&rated));
            let note: Vec<String> = price.into_iter().chain(rated).collect();
            (name.to_owned(), note.join("  ·  "))
        };
        let mut picture = Still::None;
        let mut icon = None;
        let (name, note) = match spot {
            Spot::Jump(i) => {
                let jump = sheet.jumps.get(i)?;
                let at = jump.at.as_ref().unwrap_or(&jump.url);
                // One of its pages is often among what was found.
                let of = |page: &&Page| {
                    let host = page.at.as_ref().and_then(Url::host_str);
                    host.is_some() && host == at.host_str()
                };
                let page = sheet.pages.iter().find(of);
                icon = self
                    .site_icon(at, None)
                    .or_else(|| self.site_icon(at, page?.icon.as_ref()))
                    .or_else(|| self.named_icon(&jump.name));
                (
                    jump.name.clone(),
                    regional(jump.note.as_deref().unwrap_or_default()),
                )
            }
            Spot::Page(i) => {
                let page = sheet.pages.get(i)?;
                icon = self.place_icon(&page.site, &page.url, page.icon.as_ref());
                of_page(page, &page.site)
            }
            Spot::Side(g, i) => match self.laid.sides.get(g)?.0 {
                Beside::Offers => {
                    let offer = sheet.offers.get(i)?;
                    icon = self.site_icon(&offer.url, None);
                    icon = icon.or_else(|| self.named_icon(&offer.shop));
                    (offer.shop.clone(), regional(&offer.price))
                }
                kind => {
                    let page = kind.pages(sheet)?.get(i)?;
                    if let Some(of) = page.picture.as_ref().filter(|p| self.reads.awaits(&p.url)) {
                        picture = self.goods(Some(of), dark);
                    }
                    // What stands among the shops is told by its shop.
                    let is_shop = kind == Beside::Wares
                        && !page.site.is_empty()
                        && zephium_search::form::is_same(&sheet.name, &page.title);
                    let name = match is_shop {
                        true => page.site.clone(),
                        false => self.name_ware(sheet, page),
                    };
                    of_page(page, &name)
                }
            },
            _ => return None,
        };
        Some(Tile {
            name: name.into(),
            note: note.into(),
            icon,
            picture,
            wide,
            shelf,
            scale,
        })
    }

    /// What is drawn at `spot` of the form, and what it is called.
    pub(super) fn form_face(
        &self,
        spot: Spot,
        room: Point,
        scale: Scale,
        dark: bool,
    ) -> Option<(AnyElement, SharedString)> {
        let formed = self.laid.form.as_ref()?;
        let (.., view) = formed.spots.iter().find(|(own, ..)| *own == spot)?;
        let sheet = self.sheet()?;
        let shelf = self.shelf(spot);
        let tuned = |icon: Arc<RenderImage>| self.icons.tune(icon, dark);
        let words = room.x - 2. * PAD;
        Some(match view {
            View::Large => {
                let (picture, name) = self.large(formed, spot, sheet, dark)?;
                let picture = match self.is_on_cover(spot) {
                    true => Still::Away,
                    false => picture,
                };
                let el = Shot {
                    picture,
                    leads: name.clone(),
                    shelf,
                    scale,
                };
                (el.into_any_element(), name)
            }
            View::Shot => {
                let Spot::Shot(i) = spot else { return None };
                let shot = sheet.shots.get(*self.laid.band.get(i)?)?;
                if self.walls.carry(&shot.id) {
                    return None;
                }
                let leads = shot.page.as_ref().map_or(&shot.name, |(_, title)| title);
                let picture = match self.is_on_cover(spot) {
                    true => Still::Away,
                    false => self.picture(Some(&shot.picture)),
                };
                let el = Shot {
                    picture,
                    leads: leads.clone().into(),
                    shelf,
                    scale,
                };
                (el.into_any_element(), shot.name.clone().into())
            }
            View::Limb => {
                let Spot::Grow(i) = spot else { return None };
                let name: SharedString = formed.form.branches.get(i)?.name.clone().into();
                let el = Limb {
                    name: name.clone(),
                    grows: true,
                    shelf,
                    scale,
                };
                (el.into_any_element(), format!("All {name}").into())
            }
            View::By(words) => {
                let over = shelf.over || shelf.focused;
                let el = self.by_words(words.clone(), over, scale);
                (el.into_any_element(), words.clone())
            }
            View::All => {
                let open = self.shows_all();
                let words: SharedString = match open {
                    true => "Only what decides".into(),
                    false => "All the rest".into(),
                };
                let el = Fold {
                    words: words.clone(),
                    open,
                    shelf,
                    wide: room.x,
                    scale,
                };
                (el.into_any_element(), words)
            }
            View::Press(words, sign, main) => {
                let el = Press {
                    words: words.clone(),
                    sign: Some(*sign),
                    main: *main,
                    shelf,
                    scale,
                };
                (el.into_any_element(), words.clone())
            }
            View::Social => {
                let Spot::Jump(i) = spot else { return None };
                let jump = sheet.jumps.get(i)?;
                let name: SharedString = jump.name.clone().into();
                let at = jump.at.as_ref().unwrap_or(&jump.url);
                let icon = self.place_icon(&jump.name, at, None).map(tuned);
                let el = Social {
                    name: name.clone(),
                    icon,
                    shelf,
                    scale,
                };
                (el.into_any_element(), name)
            }
            View::Rate => {
                let Spot::Mark(i) = spot else { return None };
                let mut rate = self.rate(i, shelf, scale)?;
                rate.icon = rate.icon.map(tuned);
                let name = format!("{}, {}", rate.value, rate.who).into();
                (rate.into_any_element(), name)
            }
            View::Part => {
                let part = match spot {
                    Spot::Jump(i) => Self::part(&sheet.jumps.get(i)?.name, words, shelf, scale),
                    Spot::Turn(i) => {
                        let name = formed.form.turns.get(i)?.0;
                        let time = sheet.zone.as_deref().filter(|_| name == TIME);
                        let time = time.and_then(super::wonder::time_in);
                        Part {
                            note: time.unwrap_or_default(),
                            ..Self::part(name, words, shelf, scale)
                        }
                    }
                    _ => return None,
                };
                let name = part.name.clone();
                (part.into_any_element(), name)
            }
            View::Clip => {
                let Spot::Side(_, i) = spot else { return None };
                let clip = sheet.clips.get(i)?;
                let mut card: ClipCard = self.clip_card(clip, self.still_here(clip), shelf, scale);
                card.wide = words;
                card.icon = card.icon.map(tuned);
                let name = card.title.clone();
                (card.into_any_element(), name)
            }
            View::Seen => {
                let Spot::Side(_, i) = spot else { return None };
                let clip = sheet.clips.get(i)?;
                let card = self.clip_card(clip, self.still_here(clip), shelf, scale);
                let el = Seen {
                    title: card.title.clone(),
                    length: card.length,
                    picture: card.picture,
                    icon: card.icon.map(tuned),
                    site: card.site,
                    wide: room.x,
                    shelf,
                    scale,
                };
                (el.into_any_element(), card.title)
            }
            View::Quote(said) => {
                let quoted = formed.form.branches.iter();
                let mut quoted = quoted.filter_map(|branch| branch.quote.as_ref());
                let (at, _) = quoted.find(|(at, _)| self.spot_of(*at) == Some(spot))?;
                let mut quote = self.quote(sheet, *at, said, words, shelf, scale)?;
                quote.icon = quote.icon.map(tuned);
                (quote.into_any_element(), said.clone())
            }
            View::Line | View::Page | View::Story | View::Choice => {
                let mut line = self.line(sheet, spot, view, words, shelf, scale)?;
                line.icon = line.icon.map(tuned);
                let name = line.title.clone();
                (line.into_any_element(), name)
            }
            View::Tile => {
                let mut tile = self.tile(sheet, spot, room.x, dark, shelf, scale)?;
                tile.icon = tile.icon.map(tuned);
                let name = tile.name.clone();
                (tile.into_any_element(), name)
            }
            View::Goods => {
                let tile = self.tile(sheet, spot, room.x, dark, shelf, scale)?;
                let name = tile.name.clone();
                (tile.shown().into_any_element(), name)
            }
            View::Place(large) => {
                let Spot::Page(i) = spot else { return None };
                let mut place = self.place(sheet.pages.get(i)?, *large, words, dark, scale);
                place.shelf = shelf;
                let name = place.name.clone();
                (place.into_any_element(), name)
            }
            View::Best => {
                let Spot::Side(_, i) = spot else { return None };
                let mut best = self.best(sheet, i, room.x, dark, scale)?;
                best.marks = best.marks.into_iter().map(tuned).collect();
                best.shelf = shelf;
                let name = best.name.clone();
                (best.into_any_element(), name)
            }
            View::Chip => {
                let Spot::Cast(i) = spot else { return None };
                let chip = self.chip(sheet, i, shelf, scale)?;
                let name = chip.name.clone();
                (chip.into_any_element(), name)
            }
            View::Set => {
                let Spot::Page(i) = spot else { return None };
                let mut set = self.set_page(sheet, i, room, formed.frame.tight, shelf, scale)?;
                set.icon = set.icon.map(tuned);
                let name = set.title.clone();
                (set.into_any_element(), name)
            }
            View::Day => {
                let Spot::Day(i) = spot else { return None };
                let span = self.span(i, shelf, scale)?;
                (span.into_any_element(), self.span_name(i)?)
            }
            View::Meet => {
                let Spot::Meet(i) = spot else { return None };
                let mut row = self.versus_row(i, shelf, scale)?;
                row.wide = words;
                let day = row.day.clone();
                (row.into_any_element(), day)
            }
            View::Way => {
                let mut way: Way = self.steps_way(shelf, scale)?;
                way.icon = way.icon.map(tuned);
                let name = format!("{} {}", way.name, way.note).into();
                (way.into_any_element(), name)
            }
            View::Brief => {
                let form = &self.laid.form.as_ref()?.form;
                let way = self.brief_way(form, sheet, shelf, scale)?;
                let name = format!("{} {}", way.name, way.note).into();
                (way.into_any_element(), name)
            }
            View::Go(words) => {
                let way = self.go_way(words.clone(), shelf, scale);
                (way.into_any_element(), words.clone())
            }
            View::Foot => return None,
        })
    }

    /// The still of a clip in its branch, unless it is on its way.
    fn still_here(&self, clip: &Clip) -> Still {
        match self.walls.carry(&clip.id) {
            true => Still::Away,
            false => self.still_of(clip),
        }
    }

    fn large(
        &self,
        formed: &Formed,
        spot: Spot,
        sheet: &Sheet,
        dark: bool,
    ) -> Option<(Still, SharedString)> {
        let form = &formed.form;
        let known = |of: At| {
            let (url, _) = self.shown(sheet, of)?;
            let picture = match self.goods(Some(&at(url)), dark) {
                Still::None => Still::Coming,
                there => there,
            };
            Some((picture, SharedString::from(sheet.name.clone())))
        };
        match (form.large, spot) {
            (Large::Ware(i), _) => known(At::Ware(i)),
            (Large::Clip(i), _) => {
                let clip = sheet.clips.get(i)?;
                Some((self.still_of(clip), clip.title.clone().into()))
            }
            (Large::Own, Spot::Own) => {
                // Its place is kept until the next time all of it is laid out.
                let own = self.own_picture(form, sheet);
                if let Some(of @ (At::Ware(_) | At::Thing(_))) = form.instead
                    && own.is_none()
                {
                    return known(of);
                }
                let url = own.and_then(|(url, _)| url);
                let picture = url.map_or(Still::Coming, |url| self.still_at(url));
                Some((picture, sheet.name.clone().into()))
            }
            (_, Spot::Shot(i)) => {
                let shot = sheet.shots.get(*self.laid.band.get(i)?)?;
                let leads = shot.page.as_ref().map_or(&shot.name, |(_, title)| title);
                let picture = match form.sort {
                    Sort::Ware => self.goods(Some(&shot.picture), dark),
                    _ => self.picture(Some(&shot.picture)),
                };
                Some((picture, leads.clone().into()))
            }
            _ => None,
        }
    }

    /// The picture of the thing itself, as it is known by it.
    pub(super) fn large_picture(&self) -> Option<Url> {
        let (form, sheet) = (&self.laid.form.as_ref()?.form, self.sheet()?);
        let url = match form.large {
            Large::None | Large::Clip(_) => None,
            Large::Ware(i) => self.shown(sheet, At::Ware(i)).map(|(url, _)| url),
            Large::Shot(i) => Some(sheet.shots.get(i)?.picture.url.clone()),
            Large::Own => match (self.own_picture(form, sheet), form.instead) {
                (Some((url, _)), _) => url,
                (None, Some(At::Shot(i))) => Some(sheet.shots.get(i)?.picture.url.clone()),
                (None, Some(at)) => self.shown(sheet, at).map(|(url, _)| url),
                (None, None) => None,
            },
        };
        url.filter(|url| self.reads.still(url).is_some())
    }

    /// What is only read at a place of the form.
    pub(super) fn form_told(
        &self,
        told: Told,
        room: Point,
        scale: Scale,
        look: &zephium_ui::tokens::Look,
        cx: &App,
    ) -> Option<AnyElement> {
        let formed = self.laid.form.as_ref()?;
        let sheet = self.sheet()?;
        let (form, frame) = (&formed.form, formed.frame);
        Some(match told {
            Told::Name if form.sort.is_one() => {
                let mut named = self.named(form, sheet, frame, scale);
                named.crest = named.crest.map(|crest| {
                    let tuned = |icon| self.icons.tune(icon, look.is_dark());
                    match crest {
                        Crest::Whole(icon, seen) => Crest::Whole(tuned(icon), seen),
                        Crest::Small(icon) => Crest::Small(tuned(icon)),
                        Crest::Coming => Crest::Coming,
                    }
                });
                named.into_any_element()
            }
            Told::Name => self.asked_words(sheet, frame, scale).into_any_element(),
            Told::Facts => {
                let facts = self.form_facts(form, sheet, frame, scale)?;
                facts.fitted(room.x, cx).into_any_element()
            }
            Told::Price => {
                let market = sheet.market.as_ref()?;
                let percent = market.percent.trim_start_matches(['+', '-', '−', '–']);
                Price {
                    price: regional(&market.price).into(),
                    unit: market.unit.clone().into(),
                    change: format!("{}  {}", regional(&market.change), counted(percent)).into(),
                    up: market.up,
                    when: market.when.clone().unwrap_or_default().into(),
                    scale,
                }
                .into_any_element()
            }
            Told::Day => {
                let market = sheet.market.as_ref()?;
                day_line(market.line.clone(), market.up, look, scale).into_any_element()
            }
            Told::Table(i) => {
                let table = sheet.tables.get(i)?;
                let row = |row: &zephium_search::answers::TableRow| Standing {
                    place: row.place.clone().into(),
                    name: row.name.clone().into(),
                    values: row.values.iter().map(|v| v.clone().into()).collect(),
                    own: row.own,
                };
                Standings {
                    columns: table.columns.iter().map(|c| c.clone().into()).collect(),
                    rows: table.rows.iter().take(10).map(row).collect(),
                    wide: room.x,
                    scale,
                }
                .into_any_element()
            }
            Told::Duel => {
                let may = self.may_answer(form, sheet);
                let duel = self.duel(sheet, may, room.x, look.is_dark(), scale)?;
                self.duel_within(duel, room.y, cx).into_any_element()
            }
            Told::Hours => Course {
                bare: true,
                ..self.course(room.x, scale)?
            }
            .into_any_element(),
            Told::Span(i) => self.span(i, Shelf::default(), scale)?.into_any_element(),
            Told::Answer if sheet.weather.is_some() => {
                let words = self.form_words(told, form, sheet, frame, 0, scale)?;
                let sky = self.sky().map(|sky| {
                    let sign = Glyph::new(sky).size(scale.of(words.step.size));
                    sign.color(look.ink.primary)
                });
                let row = div().flex().items_center().gap(scale.at(16.));
                row.children(sky).child(words).into_any_element()
            }
            Told::Limb(i) => Limb {
                name: self.limb_name(form, i)?,
                grows: false,
                shelf: Shelf::default(),
                scale,
            }
            .into_any_element(),
            words => {
                // It said as much as had room when it was laid out.
                let mut words = self.form_words(words, form, sheet, frame, 0, scale)?;
                words.most = said_in(&words, room.y);
                words.into_any_element()
            }
        })
    }

    /// Everything on a form by what it goes by, and how each is told. What
    /// is told the same in two places only moves between them.
    pub(super) fn faces(
        &self,
        formed: &Formed,
        corner: Point,
        sheet: &Sheet,
        named: &[(Spot, u64, Rect)],
        of: u64,
        cx: &App,
    ) -> HashMap<u64, Face> {
        let ids: HashMap<Spot, u64> = named.iter().map(|(spot, id, _)| (*spot, *id)).collect();
        let spots = formed.spots.iter().enumerate();
        let spots = spots.filter_map(|(i, (spot, at, view))| {
            let face = match view {
                // They fill whatever place they have.
                View::Large | View::Shot => String::new(),
                View::Press(..)
                | View::Social
                | View::Rate
                | View::Part
                | View::Chip
                | View::Limb
                | View::Way
                | View::Go(_)
                | View::Brief
                | View::All
                | View::By(_)
                | View::Foot => format!("{view:?} {}", at.size.y),
                _ => format!("{view:?} {} {}", at.size.x, at.size.y),
            };
            let own = i < formed.own.0;
            let at = within(corner, *at);
            Some((*ids.get(spot)?, Face { at, own, face }))
        });
        let told = formed.told.iter().enumerate().map(|(i, (told, at))| {
            let face = self.told_face(formed, *told, at.size, sheet, cx);
            let own = i < formed.own.1;
            let at = within(corner, *at);
            (super::place::told_key(of, *told), Face { at, own, face })
        });
        spots.chain(told).collect()
    }

    fn told_face(
        &self,
        formed: &Formed,
        told: Told,
        size: Point,
        sheet: &Sheet,
        cx: &App,
    ) -> String {
        let (form, frame, one) = (&formed.form, formed.frame, Scale(1.));
        let framed = Frame {
            left: size.x,
            ..frame
        };
        match told {
            Told::Name if form.sort.is_one() => {
                let named = self.named(form, sheet, frame, one);
                format!("{} {}", named.set(cx), size.y)
            }
            Told::Name => {
                let words = self.asked_words(sheet, framed, one);
                format!("{} {}", words.fitted(cx), size.y)
            }
            Told::Facts => {
                let facts = self.form_facts(form, sheet, frame, one);
                facts.map_or_else(String::new, |facts| {
                    let facts = facts.fitted(size.x, cx);
                    let values = facts.facts.iter().map(|fact| fact.value.as_ref());
                    values.collect::<Vec<_>>().join("\n")
                })
            }
            Told::Limb(i) => self.limb_name(form, i).unwrap_or_default().to_string(),
            Told::Price | Told::Day | Told::Table(_) | Told::Duel | Told::Hours | Told::Span(_) => {
                format!("{} {}", size.x, size.y)
            }
            _ => {
                let words = self.form_words(told, form, sheet, framed, 0, one);
                words.map_or_else(String::new, |mut words| {
                    words.most = said_in(&words, size.y);
                    words.fitted(cx).to_string()
                })
            }
        }
    }

    /// Which results stand there now, in their order.
    pub(super) fn shown_pages(&self) -> Vec<usize> {
        let mut all: Vec<usize> = self
            .laid
            .spots
            .iter()
            .filter_map(|(spot, ..)| match spot {
                Spot::Page(i) => Some(*i),
                _ => None,
            })
            .collect();
        all.sort_unstable();
        all
    }

    /// The page its large picture stands for.
    pub(super) fn own_thing<'a>(&self, sheet: &'a Sheet) -> Option<(u64, &'a Url, SharedString)> {
        let form = &self.laid.form.as_ref()?.form;
        if let Large::Clip(i) = form.large {
            let clip = sheet.clips.get(i)?;
            return Some((key(&clip.id), &clip.url, clip.title.clone().into()));
        }
        // What is sold is had where it costs the least.
        let shop = form
            .branches
            .iter()
            .find(|branch| branch.kind == Kind::Where);
        let shop = shop.and_then(|branch| match branch.items.first()? {
            At::Page(i) => Some(*i),
            _ => None,
        });
        let own = form.own.or(form.shared.first().copied());
        let page = sheet.pages.get(own.or(shop)?)?;
        Some((key(&page.id), &page.url, page.title.clone().into()))
    }

    /// Where its name stands, which folds it.
    pub(super) fn form_name(&self) -> Rect {
        let told = self.laid.form.iter().flat_map(|formed| &formed.told);
        let is_name = |(told, _): &&(Told, Rect)| matches!(told, Told::Name | Told::Asked);
        told.into_iter()
            .find(is_name)
            .map_or(Rect::default(), |(_, at)| *at)
    }

    /// The parts of the form that can be pressed, from the corner of the
    /// column.
    pub(super) fn name_form(&self, corner: Point) -> Vec<(Spot, Rect)> {
        let formed = self.laid.form.iter();
        let spots = formed.flat_map(|formed| &formed.spots);
        spots
            .map(|(spot, at, _)| (*spot, within(corner, *at)))
            .collect()
    }
}

/// A picture by where it is.
fn at(url: Url) -> zephium_search::Picture {
    zephium_search::Picture {
        url,
        width: None,
        height: None,
        shape: None,
    }
}

/// Between what was asked and what answers it.
const ASKED_AIR: f32 = 22.;
/// The line of what else can be done.
const FOOT: f32 = 32.;

impl Formed {
    fn put(&mut self, block: Block, at: Point) {
        let spots = block.spots.into_iter();
        self.spots
            .extend(spots.map(|(spot, r, view)| (spot, within(at, r), view)));
        let told = block.told.into_iter();
        self.told
            .extend(told.map(|(told, r)| (told, within(at, r))));
    }
}
