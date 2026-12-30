//! A thing or a question in its own form. What it is made of is decided by
//! `zephium_search::form`, where that stands by the canvas's own geometry, and
//! here each part of it gets its content and its place.

use super::place::{within, Below, Beside, AIR};
use super::told::{Lead, Shared, HELD, SHARED};
use super::*;
use gpui::{AnyElement, App, IntoElement as _};
use url::Url;
use zephium_canvas::model::search::form::{
    self as model, wall, wall_row, ColumnPlan, FormPlan, Frame, Limb as Rows, ShelfPlan,
};
use zephium_canvas::model::search::{SheetPlace, BESIDE, PAD};
use zephium_host::cards::runs::regional;
use zephium_search::form::{At, Computer, Does, Form, Kind, Large, Sort};
use zephium_search::{Clip, Page};
use zephium_ui::parts::found::{
    day_line, width, Chip, ClipCard, Crest, Facts, Foot, Goods, Limb, Line, Loud, Named, Part,
    Passage, Press, Price, Quote, Rate, Scale, Seen, SetPage, Shelf, Shot, Social, Standing,
    Standings, Still, Tile, VersusRow, Way, Words,
};
use zephium_ui::sign::Sign;
use zephium_ui::tokens::text;

/// Between two pictures, two tiles and two clips.
const NEAR: f32 = 12.;
/// How high a picture in a row is about.
const SHOT: (f32, f32) = (128., 96.);
/// How many rows of each there may be. The rest is where the branch leads.
const MOST_ROWS: usize = 6;
/// A wider picture than this shows less than half of what it could.
const SHAPES: (f32, f32) = (0.62, 2.2);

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
    Story,
    Tile,
    /// The same, with its picture large.
    Goods,
    Chip,
    Set,
    Meet,
    Way,
    /// The same, for what is done first with what was found.
    Go(SharedString),
    Foot,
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
    Facts,
    Price,
    Day,
    Table(usize),
    Limb(usize),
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
    /// Where the thing begins, and how much less it says than it could.
    pub top: f32,
    cut: usize,
    /// So many of the spots and of the words are the thing itself. The others
    /// went out from it.
    pub own: (usize, usize),
    /// How wide what was asked is told.
    asked: f32,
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
    /// They need no name over them.
    bare: bool,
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
    /// such as the weather or two that are held against each other, keeps it.
    fn has_form(&self) -> bool {
        let plain = |sheet: &Arc<Sheet>| {
            sheet.weather.is_none()
                && !sheet.wants_town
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
        let sheet = self.sheet()?.clone();
        self.laid.below = self.below_form();
        self.laid.sides = Beside::every(&sheet);
        self.shape_shots(&sheet);
        let form = Form::of(&sheet, Computer::here());
        let wide = self.form_room();
        let frame = Frame::of(wide, form.sort.is_seen());
        let mut formed = match form.sort.is_one() {
            true => self.form_thing(form, frame, &sheet, cx),
            false => self.form_question(form, frame, &sheet, cx),
        };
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
        self.laid.form = Some(formed);
        self.laid.drawn = Some(sheet);
        Some(place)
    }

    /// The same with a page beside it: the thing where it stood, and under it
    /// in the same column what went out to the right.
    fn form_slim(&self, was: Formed, high: f32, sheet: &Sheet, cx: &App) -> Formed {
        let (form, frame, top) = (was.form, was.frame.slim(), was.top);
        let mut limbs = Vec::new();
        let mut cut = was.cut;
        let blocks = if form.sort.is_one() {
            loop {
                let blocks = self.form_blocks(&form, frame, sheet, self.form_height(), cut, cx);
                let all: f32 = blocks.iter().map(|b| b.air + b.high).sum();
                if all <= high || cut == 3 {
                    break blocks;
                }
                cut += 1;
            }
        } else {
            let row = |i: &usize| {
                let spot = Spot::Page(*i);
                let (wide, still) = (frame.right, Shelf::default());
                let line = self.line(sheet, spot, &View::Story, wide, still, Scale(1.))?;
                let high = line.height(cx);
                let at = grounded(0., wide, high);
                Some(Block::row(high, vec![(spot, at, View::Story)]))
            };
            limbs.push(Limbed {
                rows: form.reads.iter().filter_map(row).collect(),
                gap: 4.,
                least: form.reads.len(),
                stem: false,
                bare: true,
            });
            let has_aside = was.frame.wide > was.asked + 1.;
            let wide = if has_aside { was.asked } else { frame.left };
            vec![self.question_head(&form, sheet, was.frame, wide, cx)]
        };
        // All of the one that has grown is there.
        let branches = form.branches.iter().enumerate();
        let branches = branches.filter(|(_, branch)| !self.has_grown(branch.grows));
        let first = limbs.len();
        let branches: Vec<_> = branches.collect();
        for (_, branch) in &branches {
            limbs.push(self.form_limb(&form, branch, frame, sheet, cx));
        }
        let branches: Vec<usize> = branches.iter().map(|(i, _)| *i).collect();
        if let Some((_, open)) = self.laid.main {
            for limb in &mut limbs {
                self.keep_seen(limb, open);
            }
        }
        let rows = |limb: &Limbed| Rows {
            rows: limb.rows.iter().map(|row| row.high).collect(),
            gap: limb.gap,
            least: limb.least,
            bare: limb.bare,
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
            top,
            cut,
            own: (0, 0),
            asked: was.asked,
        };
        for (block, at) in blocks.into_iter().zip(&places) {
            out.put(block, at.origin);
        }
        out.own = (out.spots.len(), out.told.len());
        for (i, (limb, at)) in limbs.into_iter().zip(&limb_places).enumerate() {
            if at.rows.is_empty() {
                continue;
            }
            if let Some(i) = i.checked_sub(first) {
                self.name_limb(&mut out, branches[i], at.name, cx);
            }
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

    /// What is open beside it is among the first of its branch.
    fn keep_seen(&self, limb: &mut Limbed, open: u64) {
        let is_open = |row: &Block| {
            let mut spots = row.spots.iter();
            spots.any(|(spot, ..)| self.thing(*spot).is_some_and(|thing| thing.0 == open))
        };
        if let Some(at) = limb.rows.iter().position(is_open)
            && at >= limb.least
        {
            let row = limb.rows.remove(at);
            limb.rows.insert(limb.least.saturating_sub(1), row);
        }
    }

    fn form_room(&self) -> f32 {
        super::place::clear(self.room)
    }

    /// How high it may be, with the line of the search before it over it.
    fn form_height(&self) -> f32 {
        self.room.y - AIR - self.line_over()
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
            At::Table(_) => None,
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
        let limbs: Vec<Limbed> = form
            .branches
            .iter()
            .map(|branch| self.form_limb(&form, branch, frame, sheet, cx))
            .collect();
        // The lines leave what it is called, or what the answer is.
        let is_name = |b: &Block| matches!(b.told[..], [(Told::Name | Told::Answer, _)]);
        let leaf = blocks.iter().position(is_name).unwrap_or(0);
        let answer = self.form_words(Told::Answer, &form, sheet, frame, 0, one);
        let has_answer = matches!(blocks[leaf].told[..], [(Told::Answer, _)]);
        let (end, middle) = match answer.filter(|_| has_answer) {
            Some(answer) => {
                let end = width(&answer.words, answer.step, cx).min(frame.left);
                (end, f32::from(answer.step.line) / 2.)
            }
            None => self.named(&form, sheet, frame, one).end(cx),
        };
        let rows = |limb: &Limbed| Rows {
            rows: limb.rows.iter().map(|row| row.high).collect(),
            gap: limb.gap,
            least: limb.least,
            bare: limb.bare,
        };
        let plan = FormPlan {
            frame,
            high,
            blocks: blocks.iter().map(|b| (b.air, b.high)).collect(),
            leaves: (leaf, (end + 16.).min(frame.left + 12.), middle),
            limbs: limbs.iter().map(rows).collect(),
        };
        let place = model::form(&plan);
        let mut out = Formed {
            form,
            frame,
            spots: Vec::new(),
            told: Vec::new(),
            cables: place.cables,
            stems: Vec::new(),
            size: place.size,
            top: place.blocks.first().map_or(0., |at| at.origin.y),
            cut,
            own: (0, 0),
            asked: frame.left,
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
        let mut out: Vec<Block> = Vec::new();
        let most = high * [0.46, 0.4, 0.34, 0.26][cut.min(3)];
        if let Some((spot, shape)) = self.form_large(form, sheet) {
            let shape = shape.clamp(SHAPES.0, SHAPES.1);
            let tall = (left / shape).min(most).round();
            let at = Rect::new(0., 0., (tall * shape).min(left), tall);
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

    /// What is seen large, and how it is shaped.
    fn form_large(&self, form: &Form, sheet: &Sheet) -> Option<(Spot, f32)> {
        match form.large {
            Large::None => None,
            Large::Own => match self.own_picture(form, sheet) {
                Some((_, shape)) => Some((Spot::Own, shape)),
                None => {
                    let i = form.instead?;
                    Some((self.spot_of(At::Shot(i))?, self.shape_of(sheet, i)))
                }
            },
            Large::Shot(i) => Some((self.spot_of(At::Shot(i))?, self.shape_of(sheet, i))),
            Large::Clip(i) => {
                let clip = sheet.clips.get(i)?;
                self.reads
                    .awaits(&clip.picture.as_ref()?.url)
                    .then_some((Spot::Own, 1.9))
            }
        }
    }

    /// The picture its own page gives of itself, and how it is shaped. Its
    /// place is there before the picture is.
    fn own_picture(&self, form: &Form, sheet: &Sheet) -> Option<(Option<Url>, f32)> {
        let page = sheet.pages.get(form.shared?)?;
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
        let instead = form.instead.filter(|_| form.own != form.shared);
        instead.map_or(SHARED, |i| self.shape_of(sheet, i))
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
                said?.note.clone(),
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
        let mut out = Limbed {
            rows: Vec::new(),
            gap: 0.,
            least: 1,
            stem: false,
            bare: false,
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
                    _ if frame.slim => SHOT.1,
                    (Sort::Film | Sort::Place, false) => SHOT.0 * 1.2,
                    (_, false) => SHOT.0,
                    (_, true) => SHOT.1,
                };
                let mut shots = shots.into_iter();
                let most = if frame.slim { 1 } else { 3 };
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
            Kind::Watch if frame.slim => {
                let across = branch.items.len().clamp(2, 3);
                let wide = (right - NEAR * (across as f32 - 1.)) / across as f32;
                let wide = wide.floor();
                let high = (wide * 9. / 16.).round() + model::CLIP_WORDS;
                let clips = branch.items.iter().take(across).filter_map(spot);
                let place = |(i, spot): (usize, Spot)| {
                    let at = Rect::new((wide + NEAR) * i as f32, 0., wide, high);
                    (spot, at, View::Seen)
                };
                let row = clips.enumerate().map(place).collect();
                out.rows.push(Block::row(high, row));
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
            Kind::Say | Kind::Read | Kind::News | Kind::Near | Kind::Asks | Kind::Wares => {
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
                let is_quoted = |at: &&At| quote.is_none_or(|(of, _)| of != *at);
                let view = match branch.kind {
                    Kind::News => View::Story,
                    _ => View::Line,
                };
                let line = |at: &At| {
                    let own = spot(at)?;
                    let line = self.line(sheet, own, &view, right, Shelf::default(), Scale(1.))?;
                    let high = line.height(cx);
                    let place = grounded(0., right, high);
                    Some(Block::row(high, vec![(own, place, view.clone())]))
                };
                let rest = branch.items.iter().filter(is_quoted).filter_map(line);
                let most = if frame.slim { 3 } else { MOST_ROWS };
                out.rows.extend(rest.take(most));
                out.gap = 2.;
                out.least = if frame.slim { 1 } else { 2 };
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

    fn form_question(&self, form: Form, frame: Frame, sheet: &Sheet, cx: &App) -> Formed {
        let one = Scale(1.);
        let still = Shelf::default();
        let clips: Vec<At> = form
            .branches
            .iter()
            .filter(|branch| branch.kind == Kind::Watch)
            .flat_map(|branch| branch.items.iter().copied())
            .take(2)
            .collect();
        let rest: Vec<Spot> = form
            .branches
            .iter()
            .filter(|branch| !matches!(branch.kind, Kind::Watch | Kind::Wares))
            .flat_map(|branch| branch.items.iter())
            .filter_map(|at| self.spot_of(*at))
            .collect();
        // What is sold is shown as it looks, or not at all.
        let sold = form.branches.iter().enumerate();
        let sold = sold.filter(|(_, branch)| branch.kind == Kind::Wares);
        let sold = sold.map(|(i, branch)| (i, self.seen_wares(branch, sheet)));
        let sold = sold.filter(|(_, seen)| seen.len() >= 2).next_back();
        let aside = !frame.one && (!clips.is_empty() || !rest.is_empty());
        let column = ((frame.wide - frame.gap * 2.) / 3.).floor();
        let across = match form.reads.len() {
            _ if frame.one => 1,
            n => n.clamp(1, 3),
        };
        let page = (frame.wide - frame.gap * (across as f32 - 1.)) / across as f32;
        let page = page.floor();
        let asked = if aside {
            column - model::LEAD
        } else {
            frame.wide
        };
        let head = self.question_head(&form, sheet, frame, asked, cx);
        let named = Frame {
            left: asked,
            ..frame
        };
        let end = self.asked_words(sheet, named, one).end(cx);
        let rows_wide = frame.wide - (column + frame.gap) * if clips.is_empty() { 1. } else { 2. };
        let line = |spot: &Spot| {
            let line = self.line(sheet, *spot, &View::Line, rows_wide, still, one)?;
            Some((*spot, line.height(cx)))
        };
        let rows: Vec<(Spot, f32)> = rest.iter().filter_map(line).take(MOST_ROWS).collect();
        let sets: Vec<(usize, f32)> = form
            .reads
            .iter()
            .filter_map(|i| {
                let set =
                    self.set_page(sheet, *i, Point::new(page, 0.), frame.tight, still, one)?;
                Some((*i, set.height(cx)))
            })
            .collect();
        let plan = ShelfPlan {
            frame,
            high: self.form_height(),
            title: Point::new(end.0, end.1),
            head: head.high,
            clips: clips.len(),
            rows: rows.iter().map(|(_, high)| *high).collect(),
            pages: sets.iter().map(|(_, high)| *high).collect(),
            least: 240.,
            goods: sold.as_ref().map(|(_, seen)| model::Goods {
                count: seen.len(),
                shape: Goods::shape(),
            }),
        };
        let place = model::shelf(&plan);
        let mut out = Formed {
            form,
            frame,
            spots: Vec::new(),
            told: Vec::new(),
            cables: place.cables,
            stems: Vec::new(),
            size: place.size,
            top: 0.,
            cut: 0,
            own: (0, 0),
            asked,
        };
        out.put(head, Point::default());
        out.own = (out.spots.len(), out.told.len());
        for (at, r) in clips.iter().zip(&place.clips) {
            if let Some(spot) = self.spot_of(*at) {
                out.spots.push((spot, *r, View::Seen));
            }
        }
        for ((spot, _), r) in rows.iter().zip(&place.rows) {
            let at = r.translated(Point::default());
            let at = Rect::new(
                at.origin.x - PAD,
                at.origin.y,
                at.size.x + 2. * PAD,
                at.size.y,
            );
            out.spots.push((*spot, at, View::Line));
        }
        for ((i, _), r) in sets.iter().zip(&place.pages) {
            out.spots.push((Spot::Page(*i), *r, View::Set));
        }
        if let Some(((i, seen), (name, row))) = sold.zip(place.goods) {
            out.told.push((Told::Limb(i), name));
            let row = seen.iter().zip(row);
            let row = row.filter_map(|(at, r)| Some((self.spot_of(*at)?, r, View::Goods)));
            out.spots.extend(row);
        }
        out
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
        y += 12.;
        out.high = y + FOOT;
        for (spot, at, view) in self.question_feet(form, wide, cx) {
            let at = at.translated(Point::new(0., y));
            out.high = out.high.max(at.end().y);
            out.spots.push((spot, at, view));
        }
        out
    }

    /// What can be done with a question, in as many lines as that takes.
    fn question_feet(&self, form: &Form, wide: f32, cx: &App) -> Vec<(Spot, Rect, View)> {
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
        for (spot, own, view) in acts.chain(steps) {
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
            icon: None,
            site: SharedString::default(),
            sign: None,
            end: SharedString::default(),
            picture: Still::None,
            most: if *view == View::Story { 2 } else { 1 },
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
            Some(by) if !by.is_empty() => format!("{}, {by}", page.site),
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
                        picture = self.picture(Some(of));
                    }
                    of_page(page, &page.title)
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
                let (picture, name) = self.large(formed, spot, sheet)?;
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
                let el = Shot {
                    picture: self.picture(Some(&shot.picture)),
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
                    Spot::Turn(i) => Self::part(formed.form.turns.get(i)?.0, words, shelf, scale),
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
            View::Line | View::Story => {
                let mut line = self.line(sheet, spot, view, words, shelf, scale)?;
                line.icon = line.icon.map(tuned);
                let name = line.title.clone();
                (line.into_any_element(), name)
            }
            View::Tile => {
                let mut tile = self.tile(sheet, spot, room.x, shelf, scale)?;
                tile.icon = tile.icon.map(tuned);
                let name = tile.name.clone();
                (tile.into_any_element(), name)
            }
            View::Goods => {
                let tile = self.tile(sheet, spot, room.x, shelf, scale)?;
                let name = tile.name.clone();
                (tile.shown().into_any_element(), name)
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

    fn large(&self, formed: &Formed, spot: Spot, sheet: &Sheet) -> Option<(Still, SharedString)> {
        match (formed.form.large, spot) {
            (Large::Clip(i), _) => {
                let clip = sheet.clips.get(i)?;
                Some((self.still_of(clip), clip.title.clone().into()))
            }
            (Large::Own, Spot::Own) => {
                // Its place is kept until the next time all of it is laid out.
                let url = self.own_picture(&formed.form, sheet);
                let url = url.and_then(|(url, _)| url);
                let picture = url.map_or(Still::Coming, |url| self.still_at(url));
                Some((picture, sheet.name.clone().into()))
            }
            (_, Spot::Shot(i)) => {
                let shot = sheet.shots.get(*self.laid.band.get(i)?)?;
                let leads = shot.page.as_ref().map_or(&shot.name, |(_, title)| title);
                Some((self.picture(Some(&shot.picture)), leads.clone().into()))
            }
            _ => None,
        }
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
            Told::Name => {
                let frame = Frame {
                    left: room.x,
                    ..frame
                };
                self.asked_words(sheet, frame, scale).into_any_element()
            }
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
            Told::Limb(i) => Limb {
                name: form.branches.get(i)?.name.clone().into(),
                grows: false,
                shelf: Shelf::default(),
                scale,
            }
            .into_any_element(),
            words => {
                let frame = match form.sort.is_one() {
                    true => frame,
                    false => Frame {
                        left: room.x,
                        ..frame
                    },
                };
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
            Told::Limb(i) => format!("{i}"),
            Told::Price | Told::Day | Told::Table(_) => format!("{} {}", size.x, size.y),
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
        let page = sheet.pages.get(form.own.or(form.shared)?)?;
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
