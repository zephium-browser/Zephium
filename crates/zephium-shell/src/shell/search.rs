//! A search drawn on the canvas. In Everything it is a map: the subject at
//! the centre, what was found gathered around it by what it means to the
//! subject, with relations drawn. Other modes have their own shapes. Every
//! result has a place decided by its kind and by what came before it, never
//! by what comes after, so results arrive one by one and nothing moves.

mod actions;
use actions::{DragResult, Previews};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;

use gpui::prelude::FluentBuilder as _;
use gpui::StyledImage as _;
use gpui::{
    canvas, div, point, px, AnyElement, Context, Entity, EventEmitter, FontWeight, Hsla,
    InteractiveElement, IntoElement, ParentElement, Pixels, Render, RenderImage, SharedString,
    StatefulInteractiveElement as _, Styled, Window,
};
use zephium_canvas::model::{Camera, Point, Rect};
use zephium_canvas::Canvas;
use zephium_ui::look::{radius, size, space, text, Elevation, Look, TextStep};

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
        if has(&[
            "stock", "shares", "ticker", "earnings", "nasdaq", "nyse", "filings",
        ]) {
            Some(Mode::Finance)
        } else if has(&["paper", "papers", "study", "studies", "survey", "arxiv"]) {
            Some(Mode::Research)
        } else if has(&["photos", "pictures", "images", "wallpaper", "inspiration"]) {
            Some(Mode::Pictures)
        } else if has(&["buy", "price", "cheap", "deal", "deals", "under"]) {
            Some(Mode::Shopping)
        } else if has(&["company", "companies", "funding", "headcount", "hiring"]) {
            Some(Mode::Companies)
        } else if has(&["ceo", "founder", "who"]) {
            Some(Mode::People)
        } else {
            None
        }
    }
}

/// A picture with its own proportions.
#[derive(Clone)]
pub struct Picture {
    pub image: Option<Arc<RenderImage>>,
    pub width: u32,
    pub height: u32,
}

impl Picture {
    pub(super) fn aspect(&self) -> f32 {
        if self.height == 0 {
            1.
        } else {
            (self.width as f32 / self.height as f32).clamp(0.4, 3.)
        }
    }
}

/// One named figure: "Revenue" and "$391 B".
pub type Figure = (SharedString, SharedString);

/// What a result is, and so how it looks.
#[derive(Clone)]
pub enum Face {
    Web {
        title: SharedString,
        text: SharedString,
    },
    Product {
        title: SharedString,
        price: SharedString,
        was: Option<SharedString>,
        rating: Option<(f32, u32)>,
        picture: Picture,
        offers: Vec<Figure>,
    },
    Person {
        name: SharedString,
        role: SharedString,
        place: SharedString,
        picture: Option<Picture>,
    },
    Company {
        name: SharedString,
        line: SharedString,
        ticker: Option<SharedString>,
        figures: Vec<Figure>,
        series: Vec<f32>,
    },
    Quote {
        name: SharedString,
        ticker: SharedString,
        price: SharedString,
        change: Option<f32>,
        series: Vec<f32>,
        figures: Vec<Figure>,
    },
    Paper {
        title: SharedString,
        authors: SharedString,
        venue: SharedString,
        cited: Option<u32>,
        text: SharedString,
    },
    Video {
        title: SharedString,
        channel: SharedString,
        length: SharedString,
        picture: Picture,
    },
    Discussion {
        title: SharedString,
        replies: Option<u32>,
        quote: SharedString,
    },
    News {
        title: SharedString,
        age: SharedString,
        picture: Option<Picture>,
    },
    Image {
        title: SharedString,
        picture: Picture,
    },
}

/// What a result is to the subject, in Everything.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Topic {
    Sources,
    Documents,
    Independent,
    Related,
    News,
    People,
    Watch,
    Discussions,
    Disagree,
    Pictures,
}

impl Topic {
    pub fn name(self) -> &'static str {
        match self {
            Topic::Sources => "What it is",
            Topic::Documents => "Documents",
            Topic::Independent => "Other perspectives",
            Topic::Related => "Related",
            Topic::News => "News",
            Topic::People => "People",
            Topic::Watch => "To watch",
            Topic::Discussions => "Discussed",
            Topic::Disagree => "Where sources disagree",
            Topic::Pictures => "Pictures",
        }
    }

    fn of(face: &Face) -> Topic {
        match face {
            Face::Person { .. } => Topic::People,
            Face::Video { .. } => Topic::Watch,
            Face::Discussion { .. } => Topic::Discussions,
            Face::Image { .. } => Topic::Pictures,
            _ => Topic::Sources,
        }
    }
}

#[derive(Clone)]
pub struct Found {
    pub id: u64,
    pub url: String,
    pub site: SharedString,
    pub icon: Option<Arc<RenderImage>>,
    pub face: Face,
    /// From 0 to 1: how much this result matters. It decides its size.
    pub weight: f32,
    /// What it is to the subject; by default it follows the face.
    pub topic: Option<Topic>,
    /// A picture of the page, for results that carry weight.
    pub picture: Option<Picture>,
    /// Other results this one is about, drawn as relations.
    pub related: Vec<u64>,
    /// For results that take a side: the side, in a few words.
    pub stance: Option<SharedString>,
    /// Why it does not meet a limit stated in the question. Set by the layer.
    breaks: Option<SharedString>,
    /// The question's price limit, so shops over it read as secondary.
    cap: Option<f64>,
}

impl Found {
    pub fn new(
        id: u64,
        url: impl Into<String>,
        site: impl Into<SharedString>,
        icon: Option<Arc<RenderImage>>,
        face: Face,
    ) -> Self {
        Self {
            id,
            url: url.into(),
            site: site.into(),
            icon,
            face,
            weight: 0.5,
            topic: None,
            picture: None,
            related: Vec::new(),
            stance: None,
            breaks: None,
            cap: None,
        }
    }

    pub fn weight(mut self, weight: f32) -> Self {
        self.weight = weight.clamp(0., 1.);
        self
    }

    pub fn topic(mut self, topic: Topic) -> Self {
        self.topic = Some(topic);
        self
    }

    pub fn picture(mut self, picture: Picture) -> Self {
        self.picture = Some(picture);
        self
    }

    pub fn related(mut self, ids: impl IntoIterator<Item = u64>) -> Self {
        self.related = ids.into_iter().collect();
        self
    }

    pub fn stance(mut self, stance: impl Into<SharedString>) -> Self {
        self.stance = Some(stance.into());
        self
    }

    fn topic_or_face(&self) -> Topic {
        self.topic.unwrap_or_else(|| Topic::of(&self.face))
    }
}

/// The highest price the words allow: "under 300", "below $1,200", "max 80".
pub fn limit(words: &str) -> Option<f64> {
    let lower = words.to_lowercase();
    let tokens: Vec<&str> = lower.split_whitespace().collect();
    tokens.windows(2).find_map(|w| {
        let cue = matches!(w[0], "under" | "below" | "max" | "<" | "cheaper" | "within");
        cue.then(|| amount(w[1])).flatten()
    })
}

fn amount(text: &str) -> Option<f64> {
    let digits: String = text
        .chars()
        .filter(|c| c.is_ascii_digit() || *c == '.')
        .collect();
    let v: f64 = digits.parse().ok()?;
    let k = text.trim_end().ends_with('k');
    Some(if k { v * 1000. } else { v })
}

/// What the search is about, when it is about one thing.
#[derive(Clone)]
pub struct About {
    pub name: SharedString,
    pub kind: SharedString,
    pub text: SharedString,
    pub picture: Option<Picture>,
    pub figures: Vec<Figure>,
}

#[derive(Clone)]
pub struct Search {
    pub query: SharedString,
    pub mode: Mode,
    pub about: Option<About>,
}

/// A result was chosen: to open it, or to keep it on the canvas.
pub struct Chosen {
    pub id: u64,
    pub url: String,
    pub title: String,
    pub keep: bool,
    pub drop_at: Option<Point>,
}

impl SearchLayer {
    /// Whether the last search could not connect.
    pub(super) fn offline(&self) -> bool {
        matches!(self.problem, Some(zephium_search::Error::Offline))
    }

    /// Opens a result, or keeps it on the canvas without opening it.
    pub fn choose(&mut self, id: u64, keep: bool, cx: &mut Context<Self>) {
        self.choose_at(id, keep, None, cx)
    }
    fn choose_at(&mut self, id: u64, keep: bool, drop_at: Option<Point>, cx: &mut Context<Self>) {
        if let Some((f, _)) = self.found.iter().find(|(f, _)| f.id == id) {
            let chosen = Chosen {
                id,
                url: f.url.clone(),
                title: title_of(&f.face).to_string(),
                keep,
                drop_at,
            };
            cx.emit(chosen);
        }
    }
}

pub struct SearchLayer {
    canvas: Entity<Canvas>,
    _observation: gpui::Subscription,
    _keys: gpui::Subscription,
    focus: gpui::FocusHandle,
    cursor: Option<u64>,
    subject: Option<Arc<zephium_search::Subject>>,
    previews: Previews,
    selection: Vec<u64>,
    expanded: bool,
    problem: Option<zephium_search::Error>,
    slow: bool,
    timer: Option<gpui::Task<()>>,
    generation: u64,
    look: Look,
    search: Option<Search>,
    /// Where the search's head sits on the canvas.
    origin: Point,
    found: Vec<(Found, Instant)>,
    about_at: Option<Instant>,
    looking: bool,
    hovered: Option<u64>,
    icons: super::icons::Icons,
    /// Results pulled out as cards, and where those cards are now.
    pulled: HashMap<u64, Rect>,
    /// The map's first view, fixed when the search starts.
    frame: Frame,
}

/// The person asked to see the results past the map's first view.
pub struct Reveal(pub Rect);
impl EventEmitter<Reveal> for SearchLayer {}

impl EventEmitter<Chosen> for SearchLayer {}

/// Results and the about panel arriving.
const FADE: f32 = 0.14;
fn progress(at: Instant, look: Look) -> f32 {
    if look.reduce_motion {
        1.
    } else {
        (at.elapsed().as_secs_f32() / FADE).min(1.)
    }
}
const HEAD: f32 = 112.;

#[derive(Clone, Copy, PartialEq)]
enum Role {
    Lead,
    Main,
    Side,
    Grid,
    Pile,
    Apart,
}

/// Where results that break the question's limit start, in Shopping.
const APART_TOP: f32 = 372.;
const APART_X: f32 = 676.;
/// Further over-limit rows continue beyond the first view.
const APART_ROWS: usize = 3;

impl SearchLayer {
    pub fn new(canvas: Entity<Canvas>, look: Look, cx: &mut Context<Self>) -> Self {
        let observation = cx.observe(&canvas, |_, _, cx| cx.notify());
        let weak = cx.weak_entity();
        let keys = cx.intercept_keystrokes(move |event, w, cx| {
            if event.keystroke.key == "f6"
                && event.keystroke.modifiers == gpui::Modifiers::default()
            {
                let _ = weak.update(cx, |this, cx| {
                    use gpui::Focusable as _;
                    if this.is_shown()
                        && this.canvas.read(cx).focus_handle(cx).is_focused(w)
                        && this.canvas.read(cx).entered().is_none()
                    {
                        this.keyboard(w, cx);
                    }
                });
            }
        });
        Self {
            canvas,
            _observation: observation,
            _keys: keys,
            focus: cx.focus_handle(),
            cursor: None,
            subject: None,
            previews: Default::default(),
            selection: vec![],
            expanded: false,
            problem: None,
            slow: false,
            timer: None,
            generation: 0,
            look,
            search: None,
            origin: Point::new(0., 0.),
            found: Vec::new(),
            about_at: None,
            looking: false,
            hovered: None,
            icons: Default::default(),
            pulled: HashMap::new(),
            frame: Frame::default(),
        }
    }

    pub fn set_look(&mut self, look: Look, cx: &mut Context<Self>) {
        self.look = look;
        cx.notify();
    }

    /// Starts a search with its head at `origin` on the canvas. `frame` is
    /// the first view's size in canvas units; the map is composed for it.
    pub fn begin(&mut self, search: Search, origin: Point, frame: Frame, cx: &mut Context<Self>) {
        self.clear(cx);
        self.timer = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_secs(4))
                .await;
            let _ = this.update(cx, |this, cx| {
                this.slow = true;
                cx.notify();
            });
        }));
        self.frame = Frame {
            w: frame.w.clamp(760., 1400.),
            h: frame.h.clamp(560., 1000.),
        };
        self.about_at = search.about.as_ref().map(|_| Instant::now());
        self.search = Some(search);
        self.origin = origin;
        self.found.clear();
        self.looking = true;
        cx.notify();
    }

    pub fn about(&mut self, about: About, cx: &mut Context<Self>) {
        if let Some(s) = &mut self.search
            && s.about.is_none()
        {
            s.about = Some(about);
            self.about_at = Some(Instant::now());
            cx.notify();
        }
    }

    /// Adds results as they come. One already shown keeps its place.
    pub fn add(&mut self, found: impl IntoIterator<Item = Found>, cx: &mut Context<Self>) {
        let now = Instant::now();
        let cap = self
            .search
            .as_ref()
            .filter(|s| s.mode == Mode::Shopping && !s.query.contains(['€', '£']))
            .and_then(|s| limit(&s.query));
        let mut found: Vec<Found> = found.into_iter().collect();
        // On the map, what comes together is laid out gathering by gathering,
        // so the first view reads in the same order each time.
        if self
            .search
            .as_ref()
            .is_some_and(|s| s.mode == Mode::Everything)
        {
            found.sort_by_key(|f| match f.topic_or_face() {
                Topic::People => 0,
                Topic::Sources
                | Topic::Documents
                | Topic::Independent
                | Topic::Related
                | Topic::News => 1,
                Topic::Pictures => 2,
                Topic::Disagree => 3,
                Topic::Watch => 4,
                Topic::Discussions => 5,
            });
        }
        for mut f in found {
            f.cap = cap;
            if let (Some(cap), Face::Product { price, .. }) = (cap, &f.face)
                && (price.starts_with('$') || price.ends_with(" USD"))
                && let Some(v) = amount(price)
                && v > cap
            {
                f.breaks = Some(format!("{} over the limit", money(v - cap)).into());
            }
            if let Some((old, _)) = self.found.iter_mut().find(|(g, _)| g.id == f.id) {
                f.topic = old.topic;
                f.weight = old.weight;
                *old = f;
                continue;
            }
            if self.found.len() >= 120 {
                continue;
            }
            self.found.push((f, now));
        }
        cx.notify();
    }

    pub(super) fn reader(&mut self, reader: Option<zephium_search::Pictures>) {
        self.previews.reader = reader.map(Arc::new);
    }
    pub(super) fn sync(
        &mut self,
        s: Arc<zephium_search::Subject>,
        rows: Vec<Found>,
        cx: &mut Context<Self>,
    ) {
        self.subject = Some(s);
        self.add(rows, cx);
    }
    pub(super) fn finish(
        &mut self,
        problem: Option<zephium_search::Error>,
        cx: &mut Context<Self>,
    ) {
        self.problem = problem;
        self.done(cx);
    }

    pub fn done(&mut self, cx: &mut Context<Self>) {
        self.timer = None;
        self.looking = false;
        cx.notify();
    }

    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.generation = self.generation.wrapping_add(1);
        self.previews.clear(cx);
        self.subject = None;
        self.pulled.clear();
        self.selection.clear();
        self.cursor = None;
        self.expanded = false;
        self.problem = None;
        self.slow = false;
        self.timer = None;
        self.hovered = None;
        self.search = None;
        self.found.clear();
        cx.notify();
    }

    pub fn is_shown(&self) -> bool {
        self.search.is_some()
    }

    /// What was asked, and how many results there are, for the sidebar.
    pub fn summary(&self) -> Option<(SharedString, Mode, usize)> {
        let s = self.search.as_ref()?;
        Some((s.query.clone(), s.mode, self.found.len()))
    }

    /// The cards pulled out of this search, and where they are now.
    pub fn set_pulled(&mut self, pulled: HashMap<u64, Rect>, cx: &mut Context<Self>) {
        if pulled != self.pulled {
            self.pulled = pulled;
            cx.notify();
        }
    }

    /// The part of the canvas the search covers now.
    pub fn bounds(&self) -> Option<Rect> {
        let search = self.search.as_ref()?;
        if search.mode == Mode::Everything {
            return Some(Rect::new(
                self.origin.x,
                self.origin.y,
                self.frame.w,
                self.frame.h,
            ));
        }
        let width = Self::reach(search.mode).0;
        let mut r = Rect::new(self.origin.x, self.origin.y, width, HEAD);
        if let Some(a) = self.about_slot(search) {
            r = join(r, a);
        }
        for (_, slot) in self.slots(search) {
            r = join(r, slot);
        }
        Some(r)
    }

    /// The whole search's reach once full, for framing it as it starts.
    pub fn reach(mode: Mode) -> (f32, f32) {
        match mode {
            Mode::Everything => (Frame::default().w, Frame::default().h),
            Mode::Shopping => (1044., 1080.),
            Mode::Companies => (1044., 760.),
            Mode::People => (1044., 860.),
            Mode::Finance => (1088., 700.),
            Mode::Research => (1088., 1180.),
            Mode::Pictures => (1104., 1000.),
        }
    }

    /// Where the result `id` sits on the canvas now.
    pub fn slot_of(&self, id: u64) -> Option<Rect> {
        let search = self.search.as_ref()?;
        let i = self.found.iter().position(|(f, _)| f.id == id)?;
        self.slots(search)
            .into_iter()
            .find_map(|(j, r)| (j == i).then_some(r))
    }

    fn slots(&self, search: &Search) -> Vec<(usize, Rect)> {
        if search.mode == Mode::Everything {
            return map_places(self.origin, self.frame, self.found.iter().map(|(f, _)| f))
                .into_iter()
                .map(|s| (s.i, s.rect))
                .collect();
        }
        places(
            search.mode,
            if search.mode == Mode::Research {
                228.
            } else {
                0.
            },
            self.origin,
            self.found.iter().map(|(f, _)| f),
        )
    }

    fn about_slot(&self, search: &Search) -> Option<Rect> {
        let about = search.about.as_ref()?;
        let o = self.origin;
        let top = o.y + HEAD;
        let lines = (about.text.len() as f32 / 46.).ceil().min(3.);
        let h =
            18. + 46. + 8. + lines * 19. + if about.figures.is_empty() { 0. } else { 52. } + 18.;
        let h = h + if about.picture.is_some() { 120. } else { 0. };
        match search.mode {
            Mode::Everything => None,
            Mode::Research => Some(Rect::new(o.x + 768., top, 320., h.min(184.) + 20.)),
            _ => None,
        }
    }
}

/// Each result's place, in arrival order. A place depends only on what came
/// before it, so earlier places never change.
fn places<'a>(
    mode: Mode,
    side: f32,
    o: Point,
    found: impl Iterator<Item = &'a Found>,
) -> Vec<(usize, Rect)> {
    let top = o.y + HEAD;
    let mut counts: HashMap<u8, usize> = HashMap::new();
    let mut piles = [0f32; 5];
    let mut finance_top = 0.;
    let mut out = Vec::new();
    for (i, f) in found.enumerate() {
        let face = &f.face;
        let mut role = role(mode, f);
        // What breaks a limit in the question sits apart, never mixed in.
        if f.breaks.is_some() {
            role = Role::Apart;
        }
        // The first company found leads; the rest sit under it.
        if mode == Mode::Companies
            && matches!(face, Face::Company { .. })
            && role == Role::Grid
            && !counts.contains_key(&(Role::Lead as u8))
        {
            role = Role::Lead;
        }
        let k = *counts.entry(role as u8).or_default();
        let at = |x: f32, y: f32, w: f32, h: f32| Rect::new(o.x + x, top + y, w, h);
        let slot = match (mode, role) {
            (Mode::Shopping, Role::Lead) if k == 0 => Some(at(0., 0., 640., 312.)),
            (Mode::Shopping, Role::Lead) => {
                let n = k - 1;
                Some(at(
                    (n % 3) as f32 * 212.,
                    336. + (n / 3) as f32 * 292.,
                    196.,
                    276.,
                ))
            }
            (Mode::Shopping, Role::Apart) if k < APART_ROWS => Some(at(
                APART_X,
                APART_TOP + k as f32 * 92.,
                1044. - APART_X,
                84.,
            )),
            (Mode::Shopping, Role::Side) => Some(at(
                APART_X,
                k as f32 * 112. + if k >= 3 { 360. } else { 0. },
                368.,
                104.,
            )),
            (Mode::Shopping, Role::Apart) => {
                Some(at(1080., (k - APART_ROWS) as f32 * 92., 368., 84.))
            }
            (Mode::Companies, Role::Lead) if k == 0 => Some(at(0., 0., 680., 232.)),
            (Mode::Companies | Mode::People, Role::Side) => {
                Some(at(716., k as f32 * 126., 328., 116.))
            }
            (Mode::Companies, Role::Grid) => Some(at(
                (k % 2) as f32 * 348.,
                256. + (k / 2) as f32 * 292.,
                336.,
                276.,
            )),
            (Mode::People, Role::Grid) => {
                Some(at((k % 3) as f32 * 232., (k / 3) as f32 * 292., 218., 276.))
            }
            (Mode::Finance, Role::Lead | Role::Main) => {
                let height = if role == Role::Lead { 336. } else { 124. };
                let rect = at(0., finance_top, 688., height);
                finance_top += height + 16.;
                Some(rect)
            }
            (Mode::Finance, Role::Side) => Some(at(720., k as f32 * 128., 368., 116.)),
            (Mode::Research, Role::Main) => Some(at(0., k as f32 * 176., 720., 160.)),
            (Mode::Research, Role::Side) => Some(at(768., side + k as f32 * 130., 320., 118.)),
            (Mode::Pictures, Role::Pile) => {
                let (c, h0) = piles
                    .iter()
                    .copied()
                    .enumerate()
                    .fold(
                        (0, f32::MAX),
                        |a, (c, h)| if h < a.1 - 0.5 { (c, h) } else { a },
                    );
                let aspect = match face {
                    Face::Image { picture, .. } => picture.aspect(),
                    _ => 1.,
                };
                let h = 208. / aspect + 26.;
                piles[c] = h0 + h + 16.;
                Some(at(c as f32 * 224., h0, 208., h))
            }
            _ => None,
        };
        *counts.entry(role as u8).or_default() += 1;
        if let Some(slot) = slot {
            out.push((i, slot));
        }
    }
    out
}

fn money(v: f64) -> String {
    let whole = v.round() as i64;
    let digits = whole.abs().to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    format!("${out}")
}

// The map ------------------------------------------------------------------------------

/// The map's first view in canvas units: what shows at full size above the
/// field when the search starts. Fixed for the search's life, so nothing that
/// arrived ever moves.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub w: f32,
    pub h: f32,
}

impl Default for Frame {
    fn default() -> Self {
        Frame { w: 1144., h: 780. }
    }
}

/// A gathering's name, above its first result.
const LABEL: f32 = 30.;
const GAP: f32 = 40.;
const SUBJECT_H: f32 = 340.;
/// Where what does not fit the first view continues, right of it.
const MORE_W: f32 = 340.;

/// Left, middle and right columns as (x, width). A narrow view has no left.
fn columns(fr: Frame) -> [(f32, f32); 3] {
    if fr.w >= 1080. {
        let m = (fr.w * 0.38).clamp(440., 520.);
        let l = ((fr.w - m - 2. * GAP) * 0.47).clamp(280., 380.);
        let r = fr.w - m - l - 2. * GAP;
        [(0., l), (l + GAP, m), (l + m + 2. * GAP, r)]
    } else {
        let m = (fr.w * 0.56).clamp(400., 460.);
        [(0., 0.), (0., m), (m + GAP, (fr.w - m - GAP).max(280.))]
    }
}

fn column_of(fr: Frame, t: Topic) -> usize {
    match t {
        Topic::Pictures | Topic::Watch => 1,
        Topic::People | Topic::Disagree | Topic::Independent | Topic::News | Topic::Discussions
            if fr.w >= 1080. =>
        {
            0
        }
        _ => 2,
    }
}

/// The subject's place: the top of the middle column.
fn subject_rect(fr: Frame) -> Rect {
    let (x, w) = columns(fr)[1];
    Rect::new(x, LABEL, w, SUBJECT_H)
}

/// One result's place on the map.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Spot {
    pub i: usize,
    pub rect: Rect,
    pub topic: Topic,
    /// Past the first view, in the column to its right.
    pub more: bool,
}

/// Each result's place. A gathering starts under the last one in its column
/// and grows until another starts below it or the field's edge is reached;
/// what does not fit continues right of the view, in arrival order. A place
/// depends only on what came before it.
fn map_places<'a>(o: Point, fr: Frame, found: impl Iterator<Item = &'a Found>) -> Vec<Spot> {
    let cols = columns(fr);
    // Next free y in each column, and which gathering may still grow there.
    let mut cursor = [0., LABEL + SUBJECT_H, 0.];
    let mut open: [Option<Topic>; 3] = [None; 3];
    let mut next: HashMap<Topic, f32> = HashMap::new();
    // How far down a gathering may still grow once another starts below it.
    let mut until: HashMap<Topic, f32> = HashMap::new();
    let mut shown: HashMap<Topic, usize> = HashMap::new();
    let mut piles = [0f32; 3];
    let mut row = (0f32, 0usize);
    let mut more_y = LABEL;
    let mut out = Vec::new();
    for (i, f) in found.enumerate() {
        let topic = f.topic_or_face();
        let k = column_of(fr, topic);
        let (x, w) = cols[k];
        let started = next.contains_key(&topic);
        let fresh = !started;
        // A gathering starting below another leaves it room for the few
        // results it usually has, so the one above is not cut at one.
        let room = match open[k].filter(|_| fresh) {
            Some(prev) => {
                let (want, each): (usize, f32) = match prev {
                    Topic::People => (4, 64.),
                    Topic::Sources
                    | Topic::Documents
                    | Topic::Independent
                    | Topic::Related
                    | Topic::News => (2, 94.),
                    Topic::Disagree | Topic::Discussions => (2, 134.),
                    Topic::Pictures => (3, w / 3.),
                    Topic::Watch => (2, 0.),
                };
                let have = shown.get(&prev).copied().unwrap_or(0);
                each * want.saturating_sub(have).min(2) as f32
            }
            None => 0.,
        };
        let top = if fresh {
            let gap = if cursor[k] > 0. { 36. } else { 0. };
            cursor[k] + room + gap + LABEL
        } else {
            next[&topic]
        };
        let end = until.get(&topic).copied().unwrap_or(fr.h);
        let heavy = f.weight >= 0.7;
        let rect =
            if started && open[k] != Some(topic) && !until.contains_key(&topic) {
                None
            } else {
                match topic {
                    Topic::Pictures => {
                        let pw = (w - 16.) / 3.;
                        if fresh {
                            piles = [top; 3];
                        }
                        let aspect = match &f.face {
                            Face::Image { picture, .. } => picture.aspect(),
                            _ => f.picture.as_ref().map_or(1., Picture::aspect),
                        };
                        if fresh {
                            // The first picture leads, two columns wide.
                            let pw2 = pw * 2. + 8.;
                            let h = (pw2 / aspect).clamp(pw2 * 0.5, pw2 * 0.8);
                            let r = Rect::new(x, top, pw2, h);
                            (r.end().y <= end).then(|| {
                                piles[0] = top + h + 8.;
                                piles[1] = top + h + 8.;
                                r
                            })
                        } else {
                            let (c, y) = piles.iter().copied().enumerate().fold(
                                (0, f32::MAX),
                                |a, (c, h)| if h < a.1 - 0.5 { (c, h) } else { a },
                            );
                            let h = (pw / aspect).clamp(pw * 0.6, pw * 1.5);
                            let r = Rect::new(x + c as f32 * (pw + 8.), y, pw, h);
                            (r.end().y <= end).then(|| {
                                piles[c] = y + h + 8.;
                                r
                            })
                        }
                    }
                    Topic::Watch => {
                        let tw = (w - 16.) / 2.;
                        let th = tw * 9. / 16. + 52.;
                        if fresh {
                            row = (top, 0);
                        }
                        let (y, n) = if row.1 == 2 {
                            (row.0 + th + 16., 0)
                        } else {
                            row
                        };
                        let r = Rect::new(x + n as f32 * (tw + 16.), y, tw, th);
                        (r.end().y <= end).then(|| {
                            row = (y, n + 1);
                            r
                        })
                    }
                    _ => {
                        let h = match topic {
                            Topic::Sources if heavy && f.picture.is_some() => 286.,
                            Topic::Sources if heavy => 150.,
                            Topic::Sources
                            | Topic::Documents
                            | Topic::Independent
                            | Topic::Related
                            | Topic::News => 100.,
                            Topic::People if heavy => 88.,
                            Topic::People => 58.,
                            Topic::Discussions => 118.,
                            Topic::Disagree => 124.,
                            _ => 0.,
                        };
                        let gap = match topic {
                            Topic::Sources | Topic::People if !heavy => 6.,
                            _ => 16.,
                        };
                        let r = Rect::new(x, top, w, h);
                        (r.end().y <= end).then(|| {
                            next.insert(topic, top + h + gap);
                            r
                        })
                    }
                }
            };
        let spot = match rect {
            Some(r) => {
                if fresh {
                    if let Some(prev) = open[k] {
                        until.insert(prev, top - LABEL - 36.);
                    }
                    open[k] = Some(topic);
                    next.entry(topic).or_insert(top);
                    cursor[k] = top - LABEL;
                }
                *shown.entry(topic).or_default() += 1;
                cursor[k] = cursor[k].max(r.end().y);
                Spot {
                    i,
                    rect: r,
                    topic,
                    more: false,
                }
            }
            None => {
                let r = Rect::new(fr.w + 72., more_y, MORE_W, 84.);
                more_y += 92.;
                Spot {
                    i,
                    rect: r,
                    topic,
                    more: true,
                }
            }
        };
        out.push(Spot {
            rect: spot.rect.translated(o),
            ..spot
        });
    }
    out
}

/// The point on `r`'s edge facing `toward`.
fn edge(r: Rect, toward: Point) -> Point {
    let c = r.center();
    let d = toward - c;
    let (hw, hh) = (r.size.x / 2., r.size.y / 2.);
    let t = if d.x.abs() * hh > d.y.abs() * hw {
        hw / d.x.abs().max(1e-3)
    } else {
        hh / d.y.abs().max(1e-3)
    };
    c + d.scaled(t.min(1.))
}

fn join(a: Rect, b: Rect) -> Rect {
    let o = Point::new(a.origin.x.min(b.origin.x), a.origin.y.min(b.origin.y));
    let e = Point::new(a.end().x.max(b.end().x), a.end().y.max(b.end().y));
    Rect::new(o.x, o.y, e.x - o.x, e.y - o.y)
}

fn role(mode: Mode, f: &Found) -> Role {
    match (mode, &f.face) {
        (Mode::Pictures, _) => Role::Pile,
        (Mode::Everything, _) => Role::Main,
        (Mode::Shopping, Face::Product { .. }) => Role::Lead,
        (Mode::Companies, Face::Company { .. })
        | (Mode::People | Mode::Companies, Face::Person { .. }) => Role::Grid,
        (Mode::Finance, _) if f.topic == Some(Topic::Documents) => Role::Main,
        (Mode::Finance, Face::Quote { .. }) => Role::Lead,
        (Mode::Shopping | Mode::Companies | Mode::People | Mode::Finance, _) => Role::Side,
        (Mode::Research, Face::Paper { .. }) => Role::Main,
        (Mode::Research, _) => Role::Side,
    }
}

/// Lengths in canvas units, drawn at the camera's zoom.
#[derive(Clone, Copy)]
pub(super) struct Z(pub f32);

impl Z {
    pub(super) fn u(self, v: f32) -> Pixels {
        px(v * self.0)
    }
    /// A token's length at this zoom.
    pub(super) fn of(self, v: Pixels) -> Pixels {
        v * self.0
    }
    /// Text is drawn while it can be read; below that it becomes a bar.
    pub(super) fn reads(self, size: f32) -> bool {
        size * self.0 >= 6.5
    }
}

pub(super) struct Ink {
    pub look: Look,
    pub z: Z,
}

impl Ink {
    /// Words on a step of the type scale, at this zoom.
    pub(super) fn step(
        &self,
        s: impl Into<SharedString>,
        step: TextStep,
        lines: usize,
        color: Hsla,
        weight: FontWeight,
    ) -> AnyElement {
        self.text(
            s,
            f32::from(step.size),
            f32::from(step.line),
            lines,
            color,
            weight,
        )
    }

    /// A site's mark at this zoom: its icon, or its first letter.
    pub(super) fn site_mark(
        &self,
        icon: Option<std::sync::Arc<gpui::RenderImage>>,
        site: &str,
        size: Pixels,
    ) -> AnyElement {
        let size = self.z.of(size);
        match icon {
            Some(icon) => {
                zephium_ui::Glyph::Image(icon).render(size, self.look.palette.text.primary)
            }
            None => zephium_ui::Glyph::letter(site).render(size, self.look.palette.text.primary),
        }
    }

    pub(super) fn text(
        &self,
        s: impl Into<SharedString>,
        size: f32,
        line: f32,
        lines: usize,
        color: Hsla,
        weight: FontWeight,
    ) -> AnyElement {
        let z = self.z;
        let s = s.into();
        if !z.reads(size) {
            let p = self.look.palette;
            let w = (s.len() as f32 * size * 0.5).min(600.);
            return div()
                .h(z.u(line * lines.min(2) as f32))
                .flex()
                .flex_col()
                .justify_center()
                .gap(z.u(line - size * 0.7))
                .children((0..lines.min(2)).map(|i| {
                    div()
                        .h(z.u(size * 0.62))
                        .w(z.u(if i == 0 { w } else { w * 0.6 }))
                        .max_w_full()
                        .rounded(z.u(size * 0.3))
                        .bg(p
                            .text
                            .tertiary
                            .opacity(if weight.0 >= 600. { 0.55 } else { 0.32 }))
                }))
                .into_any_element();
        }
        div()
            .text_size(z.u(size))
            .line_height(z.u(line))
            .font_weight(weight)
            .text_color(color)
            .when(lines == 1, |el| el.truncate())
            .when(lines > 1, |el| el.line_clamp(lines).text_ellipsis())
            .child(s)
            .into_any_element()
    }
}

pub(super) fn picture(
    pic: &Picture,
    w: Pixels,
    h: Pixels,
    round: Pixels,
    look: &Look,
) -> AnyElement {
    let p = look.palette;
    match &pic.image {
        Some(img) => gpui::img(img.clone())
            .w(w)
            .h(h)
            .rounded(round)
            .object_fit(gpui::ObjectFit::Cover)
            .into_any_element(),
        None => div()
            .w(w)
            .h(h)
            .rounded(round)
            .bg(p.control.fill)
            .into_any_element(),
    }
}

pub(super) fn spark(series: Vec<f32>, color: Hsla, fill: bool) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |b, _, window, _| {
            if series.len() < 2 {
                return;
            }
            let (lo, hi) = series
                .iter()
                .fold((f32::MAX, f32::MIN), |(l, h), v| (l.min(*v), h.max(*v)));
            let span = (hi - lo).max(1e-3);
            let w = f32::from(b.size.width);
            let h = f32::from(b.size.height);
            let at = |i: usize, v: f32| {
                point(
                    b.origin.x + px(w * i as f32 / (series.len() - 1) as f32),
                    b.origin.y + px(2. + (h - 4.) * (1. - (v - lo) / span)),
                )
            };
            if fill {
                let mut area = gpui::PathBuilder::fill();
                area.move_to(point(b.origin.x, b.origin.y + b.size.height));
                for (i, v) in series.iter().enumerate() {
                    area.line_to(at(i, *v));
                }
                area.line_to(point(b.origin.x + b.size.width, b.origin.y + b.size.height));
                area.close();
                if let Ok(path) = area.build() {
                    window.paint_path(path, color.opacity(0.10));
                }
            }
            let mut line = gpui::PathBuilder::stroke(px((w / 180.).clamp(1., 2.)));
            line.move_to(at(0, series[0]));
            for (i, v) in series.iter().enumerate().skip(1) {
                line.line_to(at(i, *v));
            }
            if let Ok(path) = line.build() {
                window.paint_path(path, color);
            }
        },
    )
    .size_full()
}

impl Render for SearchLayer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.focus.is_focused(window) {
            self.cursor = None;
        }
        let root = div()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, e: &gpui::KeyDownEvent, w, cx| {
                if let Some(id) = this.cursor
                    && this.focus.is_focused(w)
                {
                    this.navigate(id, e, w, cx);
                }
            }))
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .id("map")
            .on_drop(cx.listener(|this, d: &DragResult, w, cx| {
                if d.generation == this.generation {
                    let p = w.mouse_position();
                    let c = this.canvas.read(cx);
                    let world = c
                        .camera()
                        .world(Point::new(p.x.into(), p.y.into()), c.viewport());
                    this.choose_at(d.id, true, Some(world), cx);
                }
            }));
        let Some(search) = self.search.clone() else {
            return root;
        };
        let (camera, view): (Camera, Rect) = {
            let c = self.canvas.read(cx);
            (c.camera(), c.viewport())
        };
        if view.size.x < 1. {
            return root;
        }
        let z = Z(camera.zoom());
        let look = self.look;
        let p = look.palette;
        let ink = Ink { look, z };
        let place = |r: Rect| {
            let s = camera.project(r, view);
            (
                px(s.origin.x - view.origin.x),
                px(s.origin.y - view.origin.y),
                px(s.size.x),
                px(s.size.y),
            )
        };
        let visible = camera.visible(view);
        let mut fading = false;
        let mut kids: Vec<AnyElement> = Vec::new();
        let at = |r: Rect| {
            let s = camera.project(r, view);
            Rect::new(
                s.origin.x - view.origin.x,
                s.origin.y - view.origin.y,
                s.size.x,
                s.size.y,
            )
        };

        self.load_visible(&search, visible, cx);
        let comparison = self.comparison(view, cx);
        if search.mode == Mode::Everything {
            fading |= self.map(&search, &ink, &at, visible, &mut kids, cx);
            if fading && !look.reduce_motion {
                window.request_animation_frame();
            }
            return root.children(kids).children(comparison);
        }

        // Lines from results to the cards pulled out of them.
        let slots = self.slots(&search);
        if search.mode != Mode::Pictures
            && self.subject.is_some()
            && self
                .found
                .iter()
                .all(|(f, _)| role(search.mode, f) == Role::Side)
        {
            let message = match (self.problem, self.looking, search.mode) {
                (Some(_), _, _) => "Check the connection and try the search again.",
                (_, true, _) if self.slow => {
                    "This is taking longer than usual. You can open any results already here."
                }
                (_, true, _) => "Looking up the details…",
                (_, _, Mode::Shopping) => {
                    "No products to show. Try a product name or model number."
                }
                (_, _, Mode::Finance) => "No quote to show. Try a ticker symbol.",
                (_, _, Mode::Companies | Mode::People) => {
                    "No profiles to show. Try a company domain or a role and company."
                }
                _ => "No papers to show. Try a title or a few keywords.",
            };
            let (x, y, w, _) = place(Rect::new(self.origin.x, self.origin.y + HEAD, 582., 96.));
            kids.push(
                div()
                    .absolute()
                    .left(x)
                    .top(y)
                    .w(w)
                    .child(ink.step(
                        message,
                        text::TITLE3,
                        2,
                        p.text.secondary,
                        FontWeight::MEDIUM,
                    ))
                    .into_any_element(),
            );
        }
        let lines: Vec<Line> = slots
            .iter()
            .filter_map(|(i, slot)| {
                let card = self.pulled.get(&self.found[*i].0.id)?;
                Some(link(at(*slot), at(*card), p.accent.opacity(0.55), true))
            })
            .collect();
        // The head: what was asked, how, and whether more is coming.
        {
            let (x, y, w, _) = place(Rect::new(self.origin.x, self.origin.y, 1000., HEAD));
            let status = self.status();
            kids.push(
                div()
                    .absolute()
                    .left(x)
                    .top(y)
                    .w(w)
                    .flex()
                    .flex_col()
                    .gap(z.of(space::S6))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(z.of(space::S8))
                            .child(ink.step(
                                search.mode.name().to_uppercase(),
                                text::SUBHEAD,
                                1,
                                p.link,
                                FontWeight::SEMIBOLD,
                            ))
                            .child(div().size(z.u(4.)).rounded_full().bg(if self.looking {
                                p.accent
                            } else {
                                p.text.tertiary.opacity(0.5)
                            }))
                            .child(ink.step(
                                status,
                                text::SUBHEAD,
                                1,
                                p.text.tertiary,
                                FontWeight::MEDIUM,
                            )),
                    )
                    .child(ink.step(
                        search.query.clone(),
                        text::LARGE_TITLE,
                        1,
                        p.text.primary,
                        FontWeight::SEMIBOLD,
                    ))
                    .child(ink.step(
                        "F6  Browse     Enter  Open     K  Keep     C  Compare",
                        text::CALLOUT,
                        1,
                        p.text.tertiary,
                        FontWeight::NORMAL,
                    ))
                    .into_any_element(),
            );
        }

        if search.mode == Mode::Shopping
            && let Some(cap) = limit(&search.query)
            && self.found.iter().any(|(f, _)| f.breaks.is_some())
        {
            let (x, y, w, _) = place(Rect::new(
                self.origin.x + APART_X,
                self.origin.y + HEAD + APART_TOP - 36.,
                1044. - APART_X,
                30.,
            ));
            kids.push(
                div()
                    .absolute()
                    .left(x)
                    .top(y)
                    .w(w)
                    .flex()
                    .flex_col()
                    .gap(z.of(space::S2))
                    .child(ink.step(
                        format!("Over {}", money(cap)),
                        text::CALLOUT,
                        1,
                        p.text.secondary,
                        FontWeight::SEMIBOLD,
                    ))
                    .child(ink.step(
                        "Kept apart from your limit",
                        text::SUBHEAD,
                        1,
                        p.text.tertiary,
                        FontWeight::NORMAL,
                    ))
                    .into_any_element(),
            );
            let over = self
                .found
                .iter()
                .filter(|(f, _)| f.breaks.is_some())
                .count();
            if over > APART_ROWS {
                let (x, y, w, _) = place(Rect::new(
                    self.origin.x + APART_X,
                    self.origin.y + HEAD + APART_TOP + APART_ROWS as f32 * 92. + 4.,
                    1044. - APART_X,
                    20.,
                ));
                kids.push(
                    div()
                        .absolute()
                        .left(x)
                        .top(y)
                        .w(w)
                        .pl(z.of(space::S12))
                        .child(ink.step(
                            format!("{} more over the limit", over - APART_ROWS),
                            text::CALLOUT,
                            1,
                            p.text.tertiary,
                            FontWeight::NORMAL,
                        ))
                        .into_any_element(),
                );
            }
        }

        if let (Some(about), Some(slot)) = (&search.about, self.about_slot(&search)) {
            let t = self.about_at.map_or(1., |a| progress(a, look));
            fading |= t < 1.;
            let (x, y, w, h) = place(slot);
            kids.push(
                div()
                    .absolute()
                    .left(x)
                    .top(y + z.u(8. * (1. - t)))
                    .w(w)
                    .h(h)
                    .opacity(t)
                    .child(about_face(about, &ink))
                    .into_any_element(),
            );
        }

        kids.push(lines_element(lines));
        for (i, slot) in slots {
            if !visible.overlaps(slot) {
                continue;
            }
            let (f, at) = &self.found[i];
            let mut f = f.clone();
            self.previews.attach(&mut f);
            f.icon = f.icon.map(|icon| self.icons.tune(icon, look.is_dark()));
            let f = &f;
            let t = progress(*at, look);
            let t = 1. - (1. - t).powi(3);
            fading |= t < 1.;
            let (x, y, w, h) = place(slot);
            let id = f.id;

            let lit = self.hovered == Some(id) || self.cursor == Some(id);
            let plain = matches!(f.face, Face::Image { .. });
            let apart = f.breaks.is_some();
            kids.push(
                div()
                    .id(("found", id))
                    .role(gpui::Role::Link)
                    .aria_label(SharedString::from(title_of(&f.face).to_string()))
                    .absolute()
                    .left(x)
                    .top(y + z.u(10. * (1. - t)))
                    .w(w)
                    .h(h)
                    .opacity(t)
                    .cursor_pointer()
                    .when(apart, |el| {
                        el.rounded(z.of(radius::PANEL))
                            .bg(if lit {
                                p.control.fill
                            } else {
                                p.surface.canvas
                            })
                            .border_1()
                            .border_color(p.separator)
                    })
                    .when(!plain && !apart, |el| {
                        el.rounded(z.of(radius::PANEL))
                            .bg(p.surface.content)
                            .border_1()
                            .border_color(if lit { p.control.border } else { p.separator })
                            .shadow(look.depth(if lit {
                                Elevation::Popover
                            } else {
                                Elevation::Flat
                            }))
                    })
                    .overflow_hidden()
                    .on_hover(cx.listener(move |this, on: &bool, _, cx| {
                        let next = on.then_some(id);
                        if this.hovered != next && (*on || this.hovered == Some(id)) {
                            this.hovered = next;
                            cx.notify();
                        }
                    }))
                    .map(|el| self.interact(el, id, cx))
                    .when(f.breaks.is_some(), |el| el.opacity(t * 0.9))
                    .child(if apart {
                        apart_face(f, &ink)
                    } else if role(search.mode, f) == Role::Side
                        && !matches!(f.face, Face::News { .. } | Face::Web { .. })
                    {
                        row_face(f, &ink)
                    } else {
                        face(f, &ink, lit, slot.size.x > 600.)
                    })
                    .children(self.buttons(id, lit, cx))
                    .into_any_element(),
            );
        }
        if fading && !look.reduce_motion {
            window.request_animation_frame();
        }
        root.children(kids).children(comparison)
    }
}

/// A drawn relation, in the layer's own pixels.
pub(super) struct Line {
    from: Point,
    to: Point,
    color: Hsla,
    dashed: bool,
    /// Runs along this x (a gap between columns) instead of across words.
    via: Option<f32>,
    bends: Option<[Point; 2]>,
}

/// Use an empty channel between the cards or around their outside edges.
/// If a card is boxed in, leave just the highlight.
pub(super) fn source_line(
    a: Rect,
    b: Rect,
    others: impl Iterator<Item = Rect>,
    color: Hsla,
) -> Option<Line> {
    let mut blocked: Vec<_> = others.map(|r| r.expand(Point::new(4., 4.))).collect();
    blocked.extend([a, b]);
    let all = blocked.iter().copied().fold(a, super::join);
    let mut best = None;
    let mut length = f32::INFINITY;
    for vertical in [true, false] {
        let axis = |p: Point| if vertical { p.x } else { p.y };
        let cross = |p: Point| if vertical { p.y } else { p.x };
        let point = |u, v| {
            if vertical {
                Point::new(u, v)
            } else {
                Point::new(v, u)
            }
        };
        let mid = (axis(a.center()) + axis(b.center())) * 0.5;
        let edge = |r: Rect, u: f32| {
            if u < axis(r.center()) {
                axis(r.origin)
            } else {
                axis(r.end())
            }
        };
        let channels = [
            (edge(a, mid) + edge(b, mid)) * 0.5,
            axis(all.origin) - 12.,
            axis(all.end()) + 12.,
            axis(a.origin).min(axis(b.origin)) - 12.,
            axis(a.end()).max(axis(b.end())) + 12.,
        ];
        for u in channels {
            let v = cross(a.center());
            let w = cross(b.center());
            let from = point(edge(a, u), v);
            let to = point(edge(b, u), w);
            let bends = [point(u, v), point(u, w)];
            let distance = (axis(from) - u).abs() + (v - w).abs() + (u - axis(to)).abs();
            if distance >= length
                || [from, bends[0], bends[1], to]
                    .windows(2)
                    .any(|s| blocked.iter().any(|r| segment_hits(s[0], s[1], *r)))
            {
                continue;
            }
            best = Some(Line {
                from,
                to,
                bends: Some(bends),
                via: None,
                dashed: false,
                color,
            });
            length = distance;
        }
    }
    best
}

fn segment_hits(a: Point, b: Point, r: Rect) -> bool {
    a.x.max(b.x) > r.origin.x
        && a.x.min(b.x) < r.end().x
        && a.y.max(b.y) > r.origin.y
        && a.y.min(b.y) < r.end().y
}

#[test]
fn a_citation_goes_around_the_middle_card() {
    let a = Rect::new(0., 0., 100., 100.);
    let b = Rect::new(400., 0., 100., 100.);
    let card = Rect::new(200., -50., 100., 200.);
    let l = source_line(a, b, [card].into_iter(), gpui::black()).unwrap();
    let [x, y] = l.bends.unwrap();
    assert!(x.y == y.y && (x.y < -50. || x.y > 150.));
    assert!(source_line(a, b, [a].into_iter(), gpui::black()).is_none());
}

/// A relation from one box to another, leaving and arriving at their edges.
pub(super) fn link(a: Rect, b: Rect, color: Hsla, dashed: bool) -> Line {
    Line {
        from: edge(a, b.center()),
        to: edge(b, a.center()),
        color,
        dashed,
        via: None,
        bends: None,
    }
}

/// From the side of `a` out to the gap at `gutter`, then straight along it
/// to the bottom edge of `card` above. Screen units.
pub(super) fn route(a: Rect, card: Rect, gutter: f32, color: Hsla) -> Line {
    Line {
        from: Point::new(a.end().x, a.center().y),
        to: Point::new(gutter, card.end().y),
        color,
        dashed: true,
        via: Some(gutter),
        bends: None,
    }
}

pub(super) fn lines_element(lines: Vec<Line>) -> AnyElement {
    canvas(
        |_, _, _| {},
        move |b, _, window, _| {
            for l in &lines {
                let o = b.origin;
                let a = point(o.x + px(l.from.x), o.y + px(l.from.y));
                let e = point(o.x + px(l.to.x), o.y + px(l.to.y));
                let dx = (l.to.x - l.from.x) * 0.5;
                let dy = (l.to.y - l.from.y) * 0.5;
                // Leave along the longer direction, so lines read as calm arcs.
                let (c1, c2) = if dx.abs() >= dy.abs() {
                    (point(a.x + px(dx), a.y), point(e.x - px(dx), e.y))
                } else {
                    (point(a.x, a.y + px(dy)), point(e.x, e.y - px(dy)))
                };
                let mut path = gpui::PathBuilder::stroke(px(1.25));
                if l.dashed {
                    path = path.dash_array(&[px(4.), px(4.)]);
                }
                path.move_to(a);
                match l.via {
                    Some(g) => {
                        let g = o.x + px(g);
                        let r = px(10.).min((a.y - e.y).abs() / 2.);
                        let up = if e.y < a.y { -r } else { r };
                        path.line_to(point(g - r, a.y));
                        path.curve_to(point(g, a.y + up), point(g, a.y));
                        path.line_to(e);
                    }
                    None if l.bends.is_some() => {
                        for v in l.bends.iter().flatten() {
                            path.line_to(point(o.x + px(v.x), o.y + px(v.y)));
                        }
                        path.line_to(e);
                    }
                    None => path.cubic_bezier_to(e, c1, c2),
                }
                if let Ok(path) = path.build() {
                    window.paint_path(path, l.color);
                }
                let r = px(2.5);
                let mut dot = gpui::PathBuilder::fill();
                dot.move_to(point(e.x + r, e.y));
                dot.arc_to(point(r, r), px(0.), false, true, point(e.x - r, e.y));
                dot.arc_to(point(r, r), px(0.), false, true, point(e.x + r, e.y));
                if let Ok(path) = dot.build() {
                    window.paint_path(path, l.color);
                }
            }
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
    .into_any_element()
}

/// A product that breaks the question's limit: small, quiet, with the reason.
fn apart_face(f: &Found, ink: &Ink) -> AnyElement {
    let p = ink.look.palette;
    let z = ink.z;
    let (title, price, pic) = match &f.face {
        Face::Product {
            title,
            price,
            picture,
            ..
        } => (title.clone(), price.clone(), Some(picture)),
        other => (
            title_of(other).to_string().into(),
            SharedString::default(),
            None,
        ),
    };
    div()
        .size_full()
        .px(z.of(space::S12))
        .flex()
        .items_center()
        .gap(z.of(space::S12))
        .children(pic.map(|pic| {
            div()
                .flex_none()
                .size(z.u(60.))
                .rounded(z.of(radius::BUTTON))
                .bg(gpui::white())
                .flex()
                .items_center()
                .justify_center()
                .opacity(0.85)
                .child(contain(pic, 60., 60., 0.82, z, &ink.look))
        }))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(z.of(space::S2))
                .child(ink.step(title, text::BODY, 1, p.text.secondary, FontWeight::MEDIUM))
                .children(
                    f.breaks.clone().map(|b| {
                        ink.step(b, text::CALLOUT, 1, p.text.tertiary, FontWeight::NORMAL)
                    }),
                ),
        )
        .child(ink.step(
            price,
            text::TITLE3,
            1,
            p.text.secondary,
            FontWeight::SEMIBOLD,
        ))
        .into_any_element()
}

impl SearchLayer {
    /// The Everything map: the subject at the centre, what was found around
    /// it by meaning, relations drawn. Returns whether anything still moves.
    fn map(
        &self,
        search: &Search,
        ink: &Ink,
        at: &dyn Fn(Rect) -> Rect,
        visible: Rect,
        kids: &mut Vec<AnyElement>,
        cx: &mut Context<Self>,
    ) -> bool {
        let look = ink.look;
        let p = look.palette;
        let z = ink.z;
        let o = self.origin;
        let mut fading = false;
        let fr = self.frame;
        let placed = map_places(o, fr, self.found.iter().map(|(f, _)| f));
        let subject = subject_rect(fr).translated(o);
        let px_rect = |r: Rect| {
            let s = at(r);
            (px(s.origin.x), px(s.origin.y), px(s.size.x), px(s.size.y))
        };

        // Each gathering's name sits above its first result, with how many
        // were found and how many continue past the view.
        let mut groups: Vec<(Topic, Rect, usize, usize)> = Vec::new();
        for s in &placed {
            match groups.iter_mut().find(|g| g.0 == s.topic) {
                Some(g) => {
                    g.2 += 1;
                    if s.more {
                        g.3 += 1;
                    } else if g.1.size.x == 0. {
                        g.1 = s.rect;
                    }
                }
                None => groups.push((
                    s.topic,
                    if s.more {
                        Rect::new(0., 0., 0., 0.)
                    } else {
                        s.rect
                    },
                    1,
                    usize::from(s.more),
                )),
            }
        }
        let column = |t: Topic| {
            let (x, w) = columns(fr)[column_of(fr, t)];
            (o.x + x, w)
        };

        // Relations: sides of an argument, and results to the cards pulled
        // out of them. Each line joins two edges, or is not drawn.
        let mut lines = Vec::new();
        let rect_of: HashMap<u64, Rect> = placed
            .iter()
            .filter(|s| !s.more)
            .map(|s| (self.found[s.i].0.id, s.rect))
            .collect();
        let mut versus = Vec::new();
        for s in &placed {
            let f = &self.found[s.i].0;
            if s.topic == Topic::Disagree && !s.more {
                for other in &f.related {
                    // Two sides stacked one under the other meet in the gap.
                    if let Some(b) = rect_of.get(other)
                        && *other > f.id
                        && (b.origin.y - s.rect.end().y).abs() < 30.
                    {
                        let mid = (s.rect.end().y + b.origin.y) / 2.;
                        versus.push(Rect::new(s.rect.center().x - 34., mid - 11., 68., 22.));
                    }
                }
            }
            if let Some(card) = self.pulled.get(&f.id) {
                let color = p.accent.opacity(0.6);
                if card.end().y < s.rect.origin.y && !s.more {
                    // Out to the gap beside the column, then up, so the line
                    // never runs over another result.
                    let (x, w) = columns(fr)[column_of(fr, s.topic)];
                    let gutter = at(Rect::new(o.x + x + w + GAP / 2., 0., 0., 0.)).origin.x;
                    lines.push(route(at(s.rect), at(*card), gutter, color));
                } else {
                    lines.push(link(at(s.rect), at(*card), color, true));
                }
            }
        }
        kids.push(lines_element(lines));
        let versus_kids: Vec<AnyElement> = versus
            .into_iter()
            .map(|r| {
                let (x, y, w, h) = px_rect(r);
                div()
                    .absolute()
                    .left(x)
                    .top(y)
                    .w(w)
                    .h(h)
                    .rounded_full()
                    .bg(if look.is_dark() {
                        p.surface.overlay
                    } else {
                        p.surface.content
                    })
                    .border_1()
                    .border_color(p.separator)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(ink.step(
                        "versus",
                        text::SUBHEAD,
                        1,
                        p.text.tertiary,
                        FontWeight::MEDIUM,
                    ))
                    .into_any_element()
            })
            .collect();

        let mut more_total = 0;
        for (t, first, n, more) in &groups {
            more_total += more;
            if first.size.x == 0. {
                continue;
            }
            let (x0, w0) = column(*t);
            let (x, y, w, _) = px_rect(Rect::new(x0, first.origin.y - LABEL, w0, 24.));
            let reveal = placed
                .iter()
                .find(|s| s.more && s.topic == *t)
                .map_or(*first, |s| s.rect);
            kids.push(
                div()
                    .absolute()
                    .left(x)
                    .top(y)
                    .w(w)
                    .flex()
                    .items_center()
                    .gap(z.of(space::S8))
                    .child(ink.step(
                        t.name(),
                        text::READING,
                        1,
                        p.text.primary,
                        FontWeight::SEMIBOLD,
                    ))
                    .child(ink.step(
                        n.to_string(),
                        text::BODY,
                        1,
                        p.text.tertiary,
                        FontWeight::MEDIUM,
                    ))
                    .child(div().flex_1())
                    .when(*more > 0, |el| {
                        el.child(
                            div()
                                .id(("more", *t as u8 as u64))
                                .cursor_pointer()
                                .on_click(cx.listener(move |_, _, _, cx| cx.emit(Reveal(reveal))))
                                .child(ink.step(
                                    format!("{more} more →"),
                                    text::CALLOUT,
                                    1,
                                    p.link,
                                    FontWeight::MEDIUM,
                                )),
                        )
                    })
                    .into_any_element(),
            );
        }
        if more_total > 0 {
            let (x, y, w, _) = px_rect(Rect::new(
                o.x + fr.w + 72.,
                o.y + LABEL - LABEL,
                MORE_W,
                24.,
            ));
            kids.push(
                div()
                    .absolute()
                    .left(x)
                    .top(y)
                    .w(w)
                    .flex()
                    .items_center()
                    .gap(z.of(space::S8))
                    .child(ink.step(
                        "More",
                        text::READING,
                        1,
                        p.text.primary,
                        FontWeight::SEMIBOLD,
                    ))
                    .child(ink.step(
                        more_total.to_string(),
                        text::BODY,
                        1,
                        p.text.tertiary,
                        FontWeight::MEDIUM,
                    ))
                    .into_any_element(),
            );
        }

        // The index remains reachable even if a whole group overflowed.
        if visible.overlaps(subject) {
            let index =
                div()
                    .flex()
                    .flex_wrap()
                    .gap(z.of(space::S6))
                    .children(groups.iter().filter_map(|(topic, _, n, _)| {
                        let rect = placed.iter().find(|s| s.topic == *topic)?.rect;
                        let label = SharedString::from(format!("{}  {n}", topic.name()));
                        Some(
                            div()
                                .id(("jump", *topic as u64))
                                .role(gpui::Role::Button)
                                .aria_label(label.clone())
                                .tab_index(0)
                                .cursor_pointer()
                                .rounded(z.of(radius::BUTTON))
                                .px(z.of(space::S8))
                                .py(z.of(space::S4))
                                .bg(p.control.fill)
                                .hover(move |s| s.bg(p.control.fill))
                                .flex()
                                .items_center()
                                .gap(z.of(space::S4))
                                .child(ink.step(
                                    topic.name(),
                                    text::CALLOUT,
                                    1,
                                    p.text.secondary,
                                    FontWeight::MEDIUM,
                                ))
                                .child(ink.step(
                                    n.to_string(),
                                    text::CALLOUT,
                                    1,
                                    p.text.tertiary,
                                    FontWeight::NORMAL,
                                ))
                                .on_click(cx.listener(move |_, _, _, cx| cx.emit(Reveal(rect)))),
                        )
                    }));
            let t = self.about_at.map_or(1., |a| progress(a, look));
            fading |= t < 1.;
            let (x, y, w, h) = px_rect(subject);
            let status = self.status();
            let eyebrow = div()
                .flex()
                .items_center()
                .gap(z.of(space::S8))
                .child(ink.step("Everything", text::CALLOUT, 1, p.link, FontWeight::SEMIBOLD))
                .child(div().size(z.u(4.)).rounded_full().bg(if self.looking {
                    p.accent
                } else {
                    p.text.tertiary.opacity(0.5)
                }))
                .child(ink.step(
                    status,
                    text::SUBHEAD,
                    1,
                    p.text.tertiary,
                    FontWeight::MEDIUM,
                ));
            let body =
                match &search.about {
                    Some(a) => div()
                        .size_full()
                        .flex()
                        .flex_col()
                        .children(a.picture.as_ref().map(|pic| {
                            picture(pic, z.u(subject.size.x), z.u(150.), z.u(0.), &look)
                        }))
                        .child(
                            div()
                                .flex_1()
                                .p(z.of(space::S24))
                                .flex()
                                .flex_col()
                                .gap(z.of(space::S8))
                                .child(eyebrow)
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .child(ink.step(
                                            a.name.clone(),
                                            text::TITLE1,
                                            1,
                                            p.text.primary,
                                            FontWeight::SEMIBOLD,
                                        ))
                                        .child(ink.step(
                                            format!("{} · you searched “{}”", a.kind, search.query),
                                            text::CALLOUT,
                                            1,
                                            p.text.tertiary,
                                            FontWeight::NORMAL,
                                        )),
                                )
                                .child(ink.step(
                                    a.text.clone(),
                                    text::BODY,
                                    3,
                                    p.text.secondary,
                                    FontWeight::NORMAL,
                                ))
                                .child(div().flex_1())
                                .when(!a.figures.is_empty(), |el| {
                                    el.child(figures(&a.figures, ink, 15.))
                                })
                                .when(a.picture.is_none(), |el| el.child(index)),
                        )
                        .into_any_element(),
                    None => div()
                        .size_full()
                        .p(z.of(space::S24))
                        .flex()
                        .flex_col()
                        .justify_center()
                        .gap(z.of(space::S12))
                        .child(eyebrow)
                        .child(ink.step(
                            search.query.clone(),
                            text::LARGE_TITLE,
                            2,
                            p.text.primary,
                            FontWeight::SEMIBOLD,
                        ))
                        .child(ink.step(
                            self.guidance(),
                            text::READING,
                            2,
                            p.text.secondary,
                            FontWeight::NORMAL,
                        ))
                        .child(div().flex_1())
                        .child(index)
                        .into_any_element(),
                };
            kids.push(
                div()
                    .absolute()
                    .left(x)
                    .top(y)
                    .w(w)
                    .h(h)
                    .opacity(t)
                    .rounded(z.of(radius::WINDOW))
                    .bg(if look.is_dark() {
                        p.surface.overlay
                    } else {
                        p.surface.content
                    })
                    .border_1()
                    .border_color(p.separator)
                    .shadow(look.depth(Elevation::Popover))
                    .overflow_hidden()
                    .child(body)
                    .into_any_element(),
            );
        }

        let mut disagree = 0usize;
        for Spot {
            i,
            rect: slot,
            topic,
            more,
        } in placed
        {
            if topic == Topic::Disagree {
                disagree += 1;
            }
            if !visible.overlaps(slot) {
                continue;
            }
            let (f, arrived) = &self.found[i];
            let mut f = f.clone();
            self.previews.attach(&mut f);
            f.icon = f.icon.map(|icon| self.icons.tune(icon, look.is_dark()));
            let t = progress(*arrived, look);
            let t = 1. - (1. - t).powi(3);
            fading |= t < 1.;
            let (x, y, w, h) = px_rect(slot);
            let id = f.id;

            let lit = self.hovered == Some(id) || self.cursor == Some(id);
            let kept = self.pulled.contains_key(&id);
            let boxed = !more
                && (matches!(topic, Topic::Disagree)
                    || (topic == Topic::Sources && f.weight >= 0.7));
            kids.push(
                div()
                    .id(("found", id))
                    .role(gpui::Role::Link)
                    .aria_label(SharedString::from(title_of(&f.face).to_string()))
                    .absolute()
                    .left(x)
                    .top(y + z.u(10. * (1. - t)))
                    .w(w)
                    .h(h)
                    .opacity(t)
                    .cursor_pointer()
                    .rounded(z.of(if topic == Topic::Pictures {
                        radius::BUTTON
                    } else {
                        radius::PANEL
                    }))
                    .when(boxed, |el| {
                        el.bg(p.surface.content)
                            .border_1()
                            .border_color(if lit { p.control.border } else { p.separator })
                            .shadow(look.depth(if lit {
                                Elevation::Popover
                            } else {
                                Elevation::Flat
                            }))
                    })
                    .when(!boxed && topic != Topic::Pictures, |el| {
                        el.bg(if lit {
                            p.control.fill
                        } else {
                            p.surface.canvas
                        })
                    })
                    .when(kept, |el| el.border_1().border_color(p.accent))
                    .on_hover(cx.listener(move |this, on: &bool, _, cx| {
                        let next = on.then_some(id);
                        if this.hovered != next && (*on || this.hovered == Some(id)) {
                            this.hovered = next;
                            cx.notify();
                        }
                    }))
                    .map(|el| self.interact(el, id, cx))
                    .child(if more {
                        row_face(&f, ink)
                    } else {
                        map_face(&f, ink, topic, disagree, (slot.size.x, slot.size.y))
                    })
                    .children(self.buttons(id, lit, cx))
                    .into_any_element(),
            );
        }
        kids.extend(versus_kids);
        fading
    }
}

/// A result past the first view: one quiet row, picture first if it has one.
fn row_face(f: &Found, ink: &Ink) -> AnyElement {
    let look = ink.look;
    let p = look.palette;
    let z = ink.z;
    let pic = match &f.face {
        Face::Image { picture, .. } | Face::Video { picture, .. } => Some(picture.clone()),
        Face::Person {
            picture: Some(pic), ..
        } => Some(pic.clone()),
        _ => f.picture.clone(),
    };
    let round = matches!(f.face, Face::Person { .. });
    div()
        .size_full()
        .p(z.of(space::S8))
        .flex()
        .items_center()
        .gap(z.of(space::S12))
        .children(pic.map(|pic| {
            picture(
                &pic,
                z.u(68.),
                z.u(68.),
                z.u(if round { 34. } else { 8. }),
                &look,
            )
        }))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(z.of(space::S2))
                .child(source(f, ink, None))
                .child(ink.step(
                    title_of(&f.face).to_string(),
                    text::BODY,
                    2,
                    p.text.primary,
                    FontWeight::SEMIBOLD,
                )),
        )
        .into_any_element()
}

/// How a result looks on the map: only what carries weight gets a surface.
fn map_face(f: &Found, ink: &Ink, topic: Topic, nth: usize, (w, h): (f32, f32)) -> AnyElement {
    let look = ink.look;
    let p = look.palette;
    let z = ink.z;
    // A result lifts when pointed at; its words stay ink, not link blue.
    let title_color = p.text.primary;
    let heavy = f.weight >= 0.7;
    let text_of = |face: &Face| -> SharedString {
        match face {
            Face::Web { text, .. } | Face::Paper { text, .. } => text.clone(),
            Face::Discussion { quote, .. } => quote.clone(),
            Face::News { age, .. } => age.clone(),
            Face::Person { role, .. } => role.clone(),
            Face::Company { line, .. } => line.clone(),
            _ => SharedString::default(),
        }
    };
    match (topic, &f.face) {
        (Topic::Pictures, face) => {
            let pic = match face {
                Face::Image { picture, .. } => Some(picture.clone()),
                _ => f.picture.clone(),
            };
            div()
                .size_full()
                .rounded(z.of(radius::BUTTON))
                .overflow_hidden()
                .flex()
                .items_center()
                .justify_center()
                .bg(p.control.fill)
                .child(if let Some(pic) = pic.filter(|pic| pic.image.is_some()) {
                    picture(&pic, z.u(w), z.u(h), z.u(10.), &look)
                } else {
                    div()
                        .p(z.of(space::S8))
                        .child(ink.step(
                            f.site.clone(),
                            text::CALLOUT,
                            1,
                            p.text.secondary,
                            FontWeight::MEDIUM,
                        ))
                        .into_any_element()
                })
                .into_any_element()
        }
        (
            Topic::People,
            Face::Person {
                name,
                role,
                place,
                picture: pic,
            },
        ) => {
            let s = if heavy { 64. } else { 40. };
            div()
                .size_full()
                .px(z.of(space::S12))
                .flex()
                .items_center()
                .gap(z.of(space::S12))
                .child(match pic {
                    Some(pic) => picture(pic, z.u(s), z.u(s), z.u(s / 2.), &look),
                    None => div()
                        .size(z.u(s))
                        .rounded_full()
                        .bg(p.accent_tint)
                        .into_any_element(),
                })
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(z.u(1.))
                        .child(ink.text(
                            name.clone(),
                            if heavy { 16. } else { 14. },
                            20.,
                            1,
                            title_color,
                            FontWeight::SEMIBOLD,
                        ))
                        .child(ink.step(
                            role.clone(),
                            text::CALLOUT,
                            if heavy { 2 } else { 1 },
                            p.text.secondary,
                            FontWeight::NORMAL,
                        ))
                        .when(heavy, |el| {
                            el.child(ink.step(
                                place.clone(),
                                text::SUBHEAD,
                                1,
                                p.text.tertiary,
                                FontWeight::NORMAL,
                            ))
                        }),
                )
                .into_any_element()
        }
        (
            Topic::Watch,
            Face::Video {
                title,
                channel,
                length,
                picture: pic,
            },
        ) => div()
            .size_full()
            .flex()
            .flex_col()
            .gap(z.of(space::S8))
            .child(
                div()
                    .relative()
                    .rounded(z.of(radius::BUTTON))
                    .overflow_hidden()
                    .child(picture(pic, z.u(w), z.u(w * 9. / 16.), z.u(10.), &look))
                    .child(
                        div()
                            .absolute()
                            .right(z.u(6.))
                            .bottom(z.u(6.))
                            .px(z.of(space::S4))
                            .rounded(z.of(radius::SMALL))
                            .bg(gpui::black().opacity(0.72))
                            .child(ink.step(
                                length.clone(),
                                text::SUBHEAD,
                                1,
                                gpui::white(),
                                FontWeight::SEMIBOLD,
                            )),
                    ),
            )
            .child(
                div()
                    .px(z.of(space::S2))
                    .flex()
                    .flex_col()
                    .gap(z.of(space::S2))
                    .child(ink.step(
                        title.clone(),
                        text::BODY,
                        2,
                        title_color,
                        FontWeight::MEDIUM,
                    ))
                    .child(ink.step(
                        channel.clone(),
                        text::SUBHEAD,
                        1,
                        p.text.tertiary,
                        FontWeight::NORMAL,
                    )),
            )
            .into_any_element(),
        (Topic::Disagree, face) => {
            let tone = if nth % 2 == 1 {
                p.accent
            } else {
                p.status.warning
            };
            div()
                .size_full()
                .p(z.of(space::S16))
                .flex()
                .flex_col()
                .gap(z.of(space::S6))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(z.of(space::S6))
                        .child(div().size(z.u(7.)).rounded_full().bg(tone))
                        .child(
                            ink.step(
                                f.stance
                                    .clone()
                                    .unwrap_or_else(|| title_of(face).to_string().into()),
                                text::BODY,
                                1,
                                p.text.primary,
                                FontWeight::SEMIBOLD,
                            ),
                        ),
                )
                .child(ink.step(
                    text_of(face),
                    text::CALLOUT,
                    2,
                    p.text.secondary,
                    FontWeight::NORMAL,
                ))
                .child(div().flex_1())
                .child(source(f, ink, None))
                .into_any_element()
        }
        (Topic::Discussions, face) => {
            let replies = match face {
                Face::Discussion { replies, .. } => replies.map(|n| format!("{n} replies").into()),
                _ => None,
            };
            div()
                .size_full()
                .py(z.of(space::S6))
                .pl(z.of(space::S16))
                .pr(z.of(space::S8))
                .border_l_2()
                .border_color(p.control.border)
                .flex()
                .flex_col()
                .gap(z.of(space::S4))
                .child(source(f, ink, replies))
                .child(ink.step(
                    title_of(face).to_string(),
                    text::BODY,
                    1,
                    title_color,
                    FontWeight::SEMIBOLD,
                ))
                .child(ink.step(
                    format!("“{}”", text_of(face)),
                    text::CALLOUT,
                    3,
                    p.text.secondary,
                    FontWeight::NORMAL,
                ))
                .into_any_element()
        }
        (_, face) => {
            if heavy {
                div()
                    .size_full()
                    .flex()
                    .flex_col()
                    .children(
                        f.picture
                            .as_ref()
                            .map(|pic| picture(pic, z.u(w), z.u(140.), z.u(0.), &look)),
                    )
                    .child(
                        div()
                            .p(z.of(space::S16))
                            .flex()
                            .flex_col()
                            .gap(z.of(space::S6))
                            .child(source(f, ink, None))
                            .child(ink.step(
                                title_of(face).to_string(),
                                text::TITLE2,
                                2,
                                title_color,
                                FontWeight::SEMIBOLD,
                            ))
                            .child(ink.step(
                                text_of(face),
                                text::BODY,
                                3,
                                p.text.secondary,
                                FontWeight::NORMAL,
                            )),
                    )
                    .into_any_element()
            } else {
                div()
                    .size_full()
                    .p(z.of(space::S12))
                    .flex()
                    .flex_col()
                    .gap(z.of(space::S4))
                    .child(source(f, ink, None))
                    .child(ink.step(
                        title_of(face).to_string(),
                        text::TITLE3,
                        2,
                        title_color,
                        FontWeight::SEMIBOLD,
                    ))
                    .child(ink.step(
                        text_of(face),
                        text::CALLOUT,
                        1,
                        p.text.tertiary,
                        FontWeight::NORMAL,
                    ))
                    .into_any_element()
            }
        }
    }
}

fn title_of(face: &Face) -> &str {
    match face {
        Face::Web { title, .. }
        | Face::Product { title, .. }
        | Face::Paper { title, .. }
        | Face::Video { title, .. }
        | Face::Discussion { title, .. }
        | Face::News { title, .. }
        | Face::Image { title, .. } => title,
        Face::Person { name, .. } | Face::Company { name, .. } | Face::Quote { name, .. } => name,
    }
}

/// The site a result comes from: its icon and name.
fn source(f: &Found, ink: &Ink, extra: Option<SharedString>) -> AnyElement {
    let z = ink.z;
    let p = ink.look.palette;
    div()
        .flex()
        .items_center()
        .gap(z.of(space::S6))
        .min_w_0()
        .child(ink.site_mark(f.icon.clone(), &f.site, size::ICON_SMALL))
        .child(ink.step(
            f.site.clone(),
            text::CALLOUT,
            1,
            p.text.secondary,
            FontWeight::MEDIUM,
        ))
        .children(extra.map(|e| {
            ink.step(
                format!("· {e}"),
                text::CALLOUT,
                1,
                p.text.tertiary,
                FontWeight::NORMAL,
            )
        }))
        .into_any_element()
}

fn stars(rating: f32, count: u32, ink: &Ink) -> AnyElement {
    let p = ink.look.palette;
    let z = ink.z;
    let full = rating.round().clamp(0., 5.) as usize;
    div()
        .flex()
        .items_center()
        .gap(z.of(space::S4))
        .child(ink.step(
            format!("{}{}", "★".repeat(full), "☆".repeat(5 - full)),
            text::SUBHEAD,
            1,
            p.status.warning,
            FontWeight::NORMAL,
        ))
        .child(ink.step(
            format!("{rating:.1} · {count}"),
            text::SUBHEAD,
            1,
            p.text.tertiary,
            FontWeight::NORMAL,
        ))
        .into_any_element()
}

fn figures(list: &[Figure], ink: &Ink, size: f32) -> AnyElement {
    let p = ink.look.palette;
    let z = ink.z;
    div()
        .flex()
        .gap(z.u(size * 1.6))
        .children(list.iter().map(|(name, value)| {
            div()
                .flex()
                .flex_col()
                .gap(z.of(space::S2))
                .min_w_0()
                .child(ink.step(
                    name.clone(),
                    text::SUBHEAD,
                    1,
                    p.text.tertiary,
                    FontWeight::MEDIUM,
                ))
                .child(ink.text(
                    value.clone(),
                    size,
                    size * 1.25,
                    1,
                    p.text.primary,
                    FontWeight::SEMIBOLD,
                ))
        }))
        .into_any_element()
}

fn change(c: f32, ink: &Ink, size: f32) -> AnyElement {
    let p = ink.look.palette;
    let color = if c >= 0. {
        p.status.positive
    } else {
        p.status.danger
    };
    ink.text(
        format!("{}{:.2}%", if c >= 0. { "▲ " } else { "▼ " }, c.abs()),
        size,
        size * 1.3,
        1,
        color,
        FontWeight::SEMIBOLD,
    )
}

fn about_face(a: &About, ink: &Ink) -> AnyElement {
    let p = ink.look.palette;
    let z = ink.z;
    div()
        .size_full()
        .rounded(z.of(radius::WINDOW))
        .bg(p.surface.content)
        .border_1()
        .border_color(p.separator)
        .shadow(ink.look.depth(Elevation::Flat))
        .overflow_hidden()
        .flex()
        .flex_col()
        .children(
            a.picture
                .as_ref()
                .map(|pic| picture(pic, z.u(400.), z.u(120.), z.u(0.), &ink.look)),
        )
        .child(
            div()
                .p(z.of(space::S20))
                .flex()
                .flex_col()
                .gap(z.of(space::S8))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(z.of(space::S2))
                        .child(ink.step(
                            a.name.clone(),
                            text::TITLE1,
                            1,
                            p.text.primary,
                            FontWeight::SEMIBOLD,
                        ))
                        .child(ink.step(
                            a.kind.clone(),
                            text::CALLOUT,
                            1,
                            p.text.tertiary,
                            FontWeight::MEDIUM,
                        )),
                )
                .child(ink.step(
                    a.text.clone(),
                    text::BODY,
                    3,
                    p.text.secondary,
                    FontWeight::NORMAL,
                ))
                .when(!a.figures.is_empty(), |el| {
                    el.child(
                        div()
                            .pt(z.of(space::S4))
                            .child(figures(&a.figures, ink, 14.)),
                    )
                }),
        )
        .into_any_element()
}

fn face(f: &Found, ink: &Ink, lit: bool, lead: bool) -> AnyElement {
    let look = ink.look;
    let p = look.palette;
    let z = ink.z;
    // A result lifts when pointed at; its words stay ink, not link blue.
    let title_color = p.text.primary;
    match &f.face {
        Face::Web { title, text } => div()
            .size_full()
            .p(z.of(space::S16))
            .flex()
            .flex_col()
            .gap(z.of(space::S6))
            .child(source(f, ink, None))
            .child(ink.step(
                title.clone(),
                text::TITLE3,
                1,
                title_color,
                FontWeight::SEMIBOLD,
            ))
            .child(ink.step(
                text.clone(),
                text::BODY,
                2,
                p.text.secondary,
                FontWeight::NORMAL,
            ))
            .into_any_element(),
        Face::Product {
            title,
            price,
            was,
            rating,
            picture: pic,
            offers,
        } => {
            // Product photos come on white; in dark they keep a pale plate.
            let (well, well_pad, well_round) = if look.is_dark() {
                (gpui::white(), 8., 10.)
            } else {
                (gpui::white(), 0., 0.)
            };
            let well: Hsla = well;
            if lead {
                div()
                    .size_full()
                    .flex()
                    .child(
                        div().w(z.u(220.)).h_full().p(z.u(well_pad)).child(
                            div()
                                .size_full()
                                .rounded(z.u(well_round))
                                .bg(well)
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(contain(pic, 220., 312., 0.8, z, &look)),
                        ),
                    )
                    .child(
                        div()
                            .flex_1()
                            .p(z.of(space::S32))
                            .flex()
                            .flex_col()
                            .gap(z.of(space::S12))
                            .child(ink.step(
                                "BEST MATCH",
                                text::SUBHEAD,
                                1,
                                p.link,
                                FontWeight::SEMIBOLD,
                            ))
                            .child(ink.step(
                                title.clone(),
                                text::TITLE1,
                                2,
                                title_color,
                                FontWeight::SEMIBOLD,
                            ))
                            .children(rating.map(|(r, n)| stars(r, n, ink)))
                            .child(
                                div()
                                    .flex()
                                    .items_baseline()
                                    .gap(z.of(space::S12))
                                    .child(ink.step(
                                        price.clone(),
                                        text::LARGE_TITLE,
                                        1,
                                        p.text.primary,
                                        FontWeight::BOLD,
                                    ))
                                    .children(was.clone().map(|w| {
                                        ink.step(
                                            w,
                                            text::TITLE3,
                                            1,
                                            p.text.tertiary,
                                            FontWeight::NORMAL,
                                        )
                                    })),
                            )
                            .child(div().flex_1())
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .border_t_1()
                                    .border_color(p.separator)
                                    .children({
                                        // Shops within the limit first; the
                                        // rest stay, quietly, with why.
                                        let over = |price: &SharedString| {
                                            f.cap.zip(amount(price)).is_some_and(|(c, v)| v > c)
                                        };
                                        let mut list: Vec<_> = offers.iter().take(3).collect();
                                        list.sort_by_key(|(_, price)| over(price));
                                        list.into_iter().map(move |(store, price)| {
                                            let out = over(price);
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap(z.of(space::S8))
                                                .py(z.of(space::S6))
                                                .border_b_1()
                                                .border_color(p.separator)
                                                .child(div().flex_1().child(ink.step(
                                                    store.clone(),
                                                    text::BODY,
                                                    1,
                                                    if out {
                                                        p.text.tertiary
                                                    } else {
                                                        p.text.secondary
                                                    },
                                                    FontWeight::NORMAL,
                                                )))
                                                .when(out, |el| {
                                                    el.child(ink.step(
                                                        "over your limit",
                                                        text::SUBHEAD,
                                                        1,
                                                        p.text.tertiary,
                                                        FontWeight::NORMAL,
                                                    ))
                                                })
                                                .child(ink.step(
                                                    price.clone(),
                                                    text::BODY,
                                                    1,
                                                    if out {
                                                        p.text.tertiary
                                                    } else {
                                                        p.text.primary
                                                    },
                                                    if out {
                                                        FontWeight::NORMAL
                                                    } else {
                                                        FontWeight::SEMIBOLD
                                                    },
                                                ))
                                        })
                                    }),
                            ),
                    )
                    .into_any_element()
            } else {
                div()
                    .size_full()
                    .flex()
                    .flex_col()
                    .child(
                        div().h(z.u(176.)).p(z.u(well_pad)).child(
                            div()
                                .size_full()
                                .rounded(z.u(well_round))
                                .bg(well)
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(contain(pic, 196., 176., 0.78, z, &look)),
                        ),
                    )
                    .child(
                        div()
                            .flex_1()
                            .p(z.of(space::S12))
                            .flex()
                            .flex_col()
                            .gap(z.of(space::S4))
                            .child(ink.step(
                                title.clone(),
                                text::BODY,
                                2,
                                title_color,
                                FontWeight::MEDIUM,
                            ))
                            .children(rating.map(|(r, n)| stars(r, n, ink)))
                            .child(div().flex_1())
                            .child(
                                div()
                                    .flex()
                                    .items_baseline()
                                    .justify_between()
                                    .child(
                                        div()
                                            .flex()
                                            .items_baseline()
                                            .gap(z.of(space::S6))
                                            .child(ink.step(
                                                price.clone(),
                                                text::TITLE2,
                                                1,
                                                p.text.primary,
                                                FontWeight::BOLD,
                                            ))
                                            .children(was.clone().map(|w| {
                                                ink.step(
                                                    w,
                                                    text::SUBHEAD,
                                                    1,
                                                    p.text.tertiary,
                                                    FontWeight::NORMAL,
                                                )
                                            })),
                                    )
                                    .child(ink.step(
                                        f.site.clone(),
                                        text::SUBHEAD,
                                        1,
                                        p.text.tertiary,
                                        FontWeight::NORMAL,
                                    )),
                            ),
                    )
                    .into_any_element()
            }
        }
        Face::Person {
            name,
            role,
            place,
            picture: pic,
        } => div()
            .size_full()
            .p(z.of(space::S20))
            .flex()
            .flex_col()
            .items_center()
            .gap(z.of(space::S12))
            .child(match pic {
                Some(pic) => picture(pic, z.u(104.), z.u(104.), z.u(52.), &look),
                None => initials(name, z, &look),
            })
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(z.of(space::S2))
                    .child(ink.step(
                        name.clone(),
                        text::TITLE3,
                        1,
                        title_color,
                        FontWeight::SEMIBOLD,
                    ))
                    .child(ink.step(
                        role.clone(),
                        text::CALLOUT,
                        2,
                        p.text.secondary,
                        FontWeight::NORMAL,
                    ))
                    .child(ink.step(
                        place.clone(),
                        text::SUBHEAD,
                        1,
                        p.text.tertiary,
                        FontWeight::NORMAL,
                    )),
            )
            .child(div().flex_1())
            .child(source(f, ink, None))
            .into_any_element(),
        Face::Company {
            name,
            line,
            ticker,
            figures: list,
            series,
        } => div()
            .size_full()
            .p(z.u(if lead { 26. } else { 16. }))
            .flex()
            .gap(z.of(space::S24))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(z.u(if lead { 10. } else { 6. }))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(z.of(space::S12))
                            .child(logo(f, name, z.u(if lead { 40. } else { 28. }), &look))
                            .child(
                                div()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .child(ink.text(
                                        name.clone(),
                                        if lead { 24. } else { 15. },
                                        if lead { 30. } else { 20. },
                                        1,
                                        title_color,
                                        FontWeight::SEMIBOLD,
                                    ))
                                    .children(ticker.clone().map(|t| {
                                        ink.step(
                                            t,
                                            text::SUBHEAD,
                                            1,
                                            p.text.tertiary,
                                            FontWeight::MEDIUM,
                                        )
                                    })),
                            ),
                    )
                    .child(ink.step(
                        line.clone(),
                        text::BODY,
                        2,
                        p.text.secondary,
                        FontWeight::NORMAL,
                    ))
                    .child(div().flex_1())
                    .child(figures(
                        &list[..list.len().min(if lead { 4 } else { 2 })],
                        ink,
                        if lead { 18. } else { 14. },
                    )),
            )
            .when(lead && !series.is_empty(), |el| {
                el.child(
                    div()
                        .w(z.u(360.))
                        .h_full()
                        .flex()
                        .flex_col()
                        .gap(z.of(space::S6))
                        .child(ink.step(
                            "One year",
                            text::SUBHEAD,
                            1,
                            p.text.tertiary,
                            FontWeight::MEDIUM,
                        ))
                        .child(div().flex_1().child(spark(series.clone(), p.accent, true))),
                )
            })
            .into_any_element(),
        Face::Quote {
            name,
            ticker,
            price,
            change: c,
            series,
            figures: list,
        } => {
            let color = c.map_or(p.accent, |v| {
                if v >= 0. {
                    p.status.positive
                } else {
                    p.status.danger
                }
            });
            div()
                .size_full()
                .p(z.u(if lead { 26. } else { 14. }))
                .flex()
                .flex_col()
                .gap(z.u(if lead { 8. } else { 4. }))
                .child(
                    div()
                        .flex()
                        .items_baseline()
                        .gap(z.of(space::S8))
                        .child(ink.text(
                            ticker.clone(),
                            if lead { 13. } else { 12. },
                            16.,
                            1,
                            p.text.primary,
                            FontWeight::BOLD,
                        ))
                        .child(ink.step(
                            name.clone(),
                            text::CALLOUT,
                            1,
                            p.text.tertiary,
                            FontWeight::NORMAL,
                        )),
                )
                .child(
                    div()
                        .flex()
                        .items_baseline()
                        .gap(z.of(space::S12))
                        .child(ink.text(
                            price.clone(),
                            if lead { 40. } else { 18. },
                            if lead { 46. } else { 22. },
                            1,
                            p.text.primary,
                            FontWeight::SEMIBOLD,
                        ))
                        .children(c.map(|v| change(v, ink, if lead { 15. } else { 11. }))),
                )
                .child(
                    div()
                        .flex_1()
                        .min_h(z.u(20.))
                        .child(spark(series.clone(), color, lead)),
                )
                .when(lead, |el| {
                    el.child(
                        div()
                            .pt(z.of(space::S12))
                            .border_t_1()
                            .border_color(p.separator)
                            .child(figures(list, ink, 14.)),
                    )
                })
                .into_any_element()
        }
        Face::Paper {
            title,
            authors,
            venue,
            cited,
            text,
        } => div()
            .size_full()
            .p(z.of(space::S20))
            .flex()
            .gap(z.of(space::S16))
            .child(
                div()
                    .w(z.u(3.))
                    .h_full()
                    .rounded(z.u(2.))
                    .bg(p.accent.opacity(0.5)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(z.of(space::S4))
                    .child(ink.step(
                        venue.clone(),
                        text::SUBHEAD,
                        1,
                        p.link,
                        FontWeight::SEMIBOLD,
                    ))
                    .child(ink.step(
                        title.clone(),
                        text::TITLE2,
                        2,
                        title_color,
                        FontWeight::SEMIBOLD,
                    ))
                    .child(ink.step(
                        authors.clone(),
                        text::CALLOUT,
                        1,
                        p.text.secondary,
                        FontWeight::NORMAL,
                    ))
                    .child(ink.step(
                        text.clone(),
                        text::CALLOUT,
                        2,
                        p.text.tertiary,
                        FontWeight::NORMAL,
                    )),
            )
            .children(cited.map(|cited| {
                div()
                    .w(z.u(64.))
                    .flex()
                    .flex_col()
                    .items_end()
                    .child(ink.step(
                        cited.to_string(),
                        text::TITLE2,
                        1,
                        p.text.primary,
                        FontWeight::SEMIBOLD,
                    ))
                    .child(ink.step(
                        "cited",
                        text::SUBHEAD,
                        1,
                        p.text.tertiary,
                        FontWeight::NORMAL,
                    ))
            }))
            .into_any_element(),
        Face::Video {
            title,
            channel,
            length,
            picture: pic,
        } => div()
            .size_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .relative()
                    .child(picture(pic, z.u(192.), z.u(108.), z.u(0.), &look))
                    .child(
                        div()
                            .absolute()
                            .right(z.u(6.))
                            .bottom(z.u(6.))
                            .px(z.of(space::S4))
                            .rounded(z.of(radius::SMALL))
                            .bg(gpui::black().opacity(0.72))
                            .child(ink.step(
                                length.clone(),
                                text::SUBHEAD,
                                1,
                                gpui::white(),
                                FontWeight::SEMIBOLD,
                            )),
                    ),
            )
            .child(
                div()
                    .p(z.of(space::S12))
                    .flex()
                    .flex_col()
                    .gap(z.of(space::S2))
                    .child(ink.step(
                        title.clone(),
                        text::CALLOUT,
                        2,
                        title_color,
                        FontWeight::MEDIUM,
                    ))
                    .child(ink.step(
                        channel.clone(),
                        text::SUBHEAD,
                        1,
                        p.text.tertiary,
                        FontWeight::NORMAL,
                    )),
            )
            .into_any_element(),
        Face::Discussion {
            title,
            replies,
            quote,
        } => div()
            .size_full()
            .p(z.of(space::S16))
            .flex()
            .flex_col()
            .gap(z.of(space::S4))
            .child(source(
                f,
                ink,
                replies.map(|n| format!("{n} replies").into()),
            ))
            .child(ink.step(
                title.clone(),
                text::BODY,
                1,
                title_color,
                FontWeight::SEMIBOLD,
            ))
            .child(ink.step(
                format!("“{quote}”"),
                text::CALLOUT,
                1,
                p.text.secondary,
                FontWeight::NORMAL,
            ))
            .into_any_element(),
        Face::News {
            title,
            age,
            picture: pic,
        } => div()
            .size_full()
            .p(z.of(space::S16))
            .flex()
            .gap(z.of(space::S12))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(z.of(space::S6))
                    .child(source(f, ink, Some(age.clone())))
                    .child(ink.step(
                        title.clone(),
                        text::READING,
                        3,
                        title_color,
                        FontWeight::SEMIBOLD,
                    )),
            )
            .children(
                pic.as_ref()
                    .map(|pic| picture(pic, z.u(84.), z.u(84.), z.u(8.), &look)),
            )
            .into_any_element(),
        Face::Image {
            title,
            picture: pic,
        } => {
            let h = 208. / pic.aspect();
            div()
                .size_full()
                .flex()
                .flex_col()
                .gap(z.of(space::S6))
                .child(
                    div()
                        .rounded(z.of(radius::PANEL))
                        .overflow_hidden()
                        .border_1()
                        .border_color(if lit {
                            p.control.border
                        } else {
                            p.separator.opacity(0.6)
                        })
                        .shadow(look.depth(if lit {
                            Elevation::Popover
                        } else {
                            Elevation::Flat
                        }))
                        .child(picture(pic, z.u(208.), z.u(h), z.u(12.), &look)),
                )
                .child(div().px(z.of(space::S2)).child(ink.step(
                    if lit { title.clone() } else { f.site.clone() },
                    text::SUBHEAD,
                    1,
                    if lit { p.text.primary } else { p.text.tertiary },
                    FontWeight::MEDIUM,
                )))
                .into_any_element()
        }
    }
}

/// A product picture shown whole, with breathing room, on its well.
fn contain(pic: &Picture, w: f32, h: f32, fill: f32, z: Z, look: &Look) -> AnyElement {
    let (bw, bh) = (w * fill, h * fill);
    let a = pic.aspect();
    let (iw, ih) = if bw / bh > a {
        (bh * a, bh)
    } else {
        (bw, bw / a)
    };
    picture(pic, z.u(iw), z.u(ih), z.u(6.), look)
}

fn initials(name: &str, z: Z, look: &Look) -> AnyElement {
    let p = look.palette;
    let letters: String = name
        .split_whitespace()
        .filter_map(|w| w.chars().next())
        .take(2)
        .collect();
    div()
        .size(z.u(104.))
        .rounded_full()
        .bg(p.accent_tint)
        .flex()
        .items_center()
        .justify_center()
        .when(z.reads(30.), |el| {
            el.text_size(z.u(34.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(p.link)
                .child(letters)
        })
        .into_any_element()
}

fn logo(f: &Found, name: &str, size: Pixels, look: &Look) -> AnyElement {
    let p = look.palette;
    match &f.icon {
        Some(icon) => div()
            .size(size)
            .rounded(size * 0.24)
            .bg(p.control.fill)
            .flex()
            .items_center()
            .justify_center()
            .child(gpui::img(icon.clone()).size(size * 0.62))
            .into_any_element(),
        None => div()
            .size(size)
            .rounded(size * 0.24)
            .bg(p.control.fill)
            .flex()
            .items_center()
            .justify_center()
            .text_size(size * 0.45)
            .font_weight(FontWeight::BOLD)
            .text_color(p.text.secondary)
            .child(name.chars().next().map(String::from).unwrap_or_default())
            .into_any_element(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modes_follow_the_words() {
        assert_eq!(
            Mode::guess("best espresso machine under 500"),
            Some(Mode::Shopping)
        );
        assert_eq!(Mode::guess("aapl stock"), Some(Mode::Finance));
        assert_eq!(Mode::guess("rust async runtimes"), None);
    }

    #[test]
    fn a_result_keeps_its_place_as_others_arrive() {
        let pic = |w, h| Face::Image {
            title: "x".into(),
            picture: Picture {
                image: None,
                width: w,
                height: h,
            },
        };
        let web = Face::Web {
            title: "a".into(),
            text: "b".into(),
        };
        let person = Face::Person {
            name: "n".into(),
            role: "r".into(),
            place: "p".into(),
            picture: None,
        };
        let found: Vec<Found> = (0..40u32)
            .map(|i| {
                let face = match i % 6 {
                    0 => pic(3 + i, 2),
                    1 => person.clone(),
                    2 => Face::Quote {
                        name: "Quote".into(),
                        ticker: "T".into(),
                        price: "1".into(),
                        change: None,
                        series: vec![],
                        figures: vec![],
                    },
                    3 => Face::Company {
                        name: "Company".into(),
                        line: "Details".into(),
                        ticker: None,
                        series: vec![],
                        figures: vec![],
                    },
                    _ => web.clone(),
                };
                let mut row = Found::new(i as u64, "", "", None, face).weight(if i % 5 == 0 {
                    0.9
                } else {
                    0.4
                });
                if i % 6 == 4 {
                    row.topic = Some(Topic::Documents);
                }
                row
            })
            .collect();
        let o = Point::new(0., 0.);
        for mode in Mode::ALL {
            let all = if mode == Mode::Everything {
                map_places(o, Frame::default(), found.iter())
                    .into_iter()
                    .map(|s| (s.i, s.rect))
                    .collect()
            } else {
                places(mode, 324., o, found.iter())
            };
            assert_eq!(all.len(), found.len(), "{mode:?} lost results");
            for n in 1..found.len() {
                let early: Vec<(usize, Rect)> = if mode == Mode::Everything {
                    map_places(o, Frame::default(), found[..n].iter())
                        .into_iter()
                        .map(|s| (s.i, s.rect))
                        .collect()
                } else {
                    places(mode, 324., o, found[..n].iter())
                };
                assert_eq!(early[..], all[..early.len()], "{mode:?} moved after {n}");
            }
            for (i, (_, a)) in all.iter().enumerate() {
                if mode == Mode::Everything {
                    assert!(
                        !a.overlaps(subject_rect(Frame::default())),
                        "{mode:?} covers the subject"
                    );
                }
                for (_, b) in &all[i + 1..] {
                    assert!(!a.overlaps(*b), "{mode:?} overlaps");
                }
            }
        }
        assert_eq!(limit("espresso machine under 300"), Some(300.));
        assert_eq!(limit("rust async runtimes"), None);
    }
}
