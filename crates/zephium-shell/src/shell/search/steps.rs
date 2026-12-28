//! How what was asked is done: where one of the pages seems to have the steps
//! of it, that page is opened at the person's wish and its steps stand here,
//! all of them together or one at a time.

use super::place::{within, Below, AIR};
use super::reads::Ready;
use super::*;
use gpui::{AnyElement, App, IntoElement};
use url::Url;
use zephium_canvas::model::search::{self as model, Cells, SheetPlace, StepsPlan};
use zephium_host::cards::Guide;
use zephium_search::steps::{Further, HowTo, Told, Way as Done};
use zephium_ui::parts::found::{Film, Head, Needs, OneStep, Scale, Shelf, StepCard, Still, Way};

/// How large the still of the film is read.
const SIDE: u32 = 800;
/// So many ways to do it stand in a row, and the others behind one more.
const WAYS: usize = 5;
/// How high one is for its width until it is there, and the most of that.
const SHAPE: f32 = 0.75;
const SHAPES: (f32, f32) = (0.5, 1.1);
/// A row of pictures lower than this has fewer words under it instead.
const SEEN: f32 = 96.;
const READY: &str = "Have ready";

/// The page here is to be read for its steps.
pub(in crate::shell) struct Learn(pub Url);
impl EventEmitter<Learn> for SearchLayer {}

/// One of the steps is looked at by itself, or no longer.
pub(in crate::shell) struct Alone;
impl EventEmitter<Alone> for SearchLayer {}

/// What is known of the way to do it.
#[derive(Default)]
pub(in crate::shell) struct How {
    opening: Option<Opening>,
    told: Option<Known>,
    /// The ways to do it that have a page each, and the one that is told.
    led: Vec<Further>,
    read: usize,
    /// Pages that were opened for them and had none.
    bare: Vec<String>,
    /// What became of the last of those.
    said: SharedString,
}

/// A page that is opened for its steps.
struct Opening {
    site: SharedString,
    /// Which of the ways it is for.
    way: usize,
    /// Dropping it closes the page.
    _reads: Option<Task<()>>,
}

/// What one page says of it.
struct Known {
    site: SharedString,
    url: Url,
    how: HowTo,
    way: usize,
    /// The one that is looked at by itself.
    at: Option<usize>,
    /// Who takes its pictures. Dropping it closes the page.
    _reads: Option<Task<()>>,
}

/// How the steps were laid out, for them to be drawn the same.
#[derive(Clone, Debug, Default)]
pub(super) struct Form {
    large: bool,
    most: usize,
    wide: f32,
    /// How high the words of each are, as those beside it have them.
    words: Vec<f32>,
    /// How high the place of a picture is.
    pictures: f32,
    /// How wide what to have ready is.
    side: f32,
}

impl How {
    /// Its search is folded: no page is read for it, and all steps stand
    /// there when it is opened again.
    pub(super) fn rest(&mut self) {
        self.opening = None;
        self.said = SharedString::default();
        if let Some(known) = &mut self.told {
            known.at = None;
            known._reads = None;
        }
    }

    /// Its search is open again. Steps that have lost all their pictures are
    /// shown when somebody asks for them again.
    pub(super) fn wake(&mut self, is_there: impl Fn(&Url) -> bool) {
        let lost = |known: &Known| {
            let mut all = known.pictures().peekable();
            all.peek().is_some() && !all.any(&is_there)
        };
        if self.told.as_ref().is_some_and(lost) {
            self.told = None;
            self.led.clear();
        }
    }
}

impl Known {
    fn way(&self) -> &Done {
        &self.how.ways[self.way]
    }

    fn before(&self) -> usize {
        usize::from(!self.way().needs.is_empty())
    }

    /// How many there are to look at one after another: the steps, and before
    /// them what to have ready.
    fn count(&self) -> usize {
        self.way().steps.len() + self.before()
    }

    fn pictures(&self) -> impl Iterator<Item = &Url> {
        self.way().steps.iter().filter_map(|s| s.picture.as_ref())
    }

    /// The pictures of every way, those of the one that is told first.
    fn all_pictures(&self) -> Vec<Url> {
        let others = self.how.ways.iter().enumerate();
        let others = others.filter(|(i, _)| *i != self.way);
        let others = others.flat_map(|(_, way)| &way.steps);
        let mut all: Vec<Url> = vec![];
        for url in self
            .pictures()
            .chain(others.filter_map(|s| s.picture.as_ref()))
        {
            if !all.contains(url) {
                all.push(url.clone());
            }
        }
        all
    }

    fn still(&self) -> Option<Url> {
        zephium_search::still_of(self.how.film.as_ref()?)
    }
}

/// The one of `names` that the question speaks of, or the first. What the page
/// called `title` is about anyway tells none from the others.
fn meant<'a>(query: &str, title: &str, names: impl Iterator<Item = &'a str>) -> usize {
    let (query, title) = (query.to_lowercase(), title.to_lowercase());
    let words = |of: &'_ str| -> Vec<String> {
        let words = of.split(|c: char| !c.is_alphanumeric());
        let says = |word: &&str| word.len() > 2 || word.parse::<u32>().is_ok();
        words.filter(says).map(str::to_owned).collect()
    };
    let about = words(&title);
    let mut asked = words(&query);
    asked.retain(|word| !about.contains(word));
    let speaks = |name: &str| {
        let name = name.to_lowercase();
        words(&name).iter().filter(|w| asked.contains(w)).count()
    };
    // The page has the usual one first.
    let all = names.map(speaks).enumerate();
    let best = all.reduce(|a, b| if b.1 > a.1 { b } else { a });
    best.map_or(0, |(at, _)| at)
}

/// Drops the words that all of `names` begin with, as long as each keeps two
/// of its own: one is told from the others by the rest.
fn apart(names: Vec<&mut String>) {
    let same = |a: &str, b: &str| a.eq_ignore_ascii_case(b);
    let mut same_all = usize::MAX;
    let Some(first) = names.first().map(|name| name.to_string()) else {
        return;
    };
    let first: Vec<&str> = first.split_whitespace().collect();
    for name in &names {
        let words: Vec<&str> = name.split_whitespace().collect();
        let common = first.iter().zip(&words).take_while(|(a, b)| same(a, b));
        same_all = same_all
            .min(common.count())
            .min(words.len().saturating_sub(2));
    }
    for name in names.into_iter().filter(|_| (1..64).contains(&same_all)) {
        let rest: Vec<&str> = name.split_whitespace().skip(same_all).collect();
        let rest = rest.join(" ");
        *name = begun(&rest).to_string();
    }
}

/// The same with a capital letter to begin with.
fn begun(words: &str) -> SharedString {
    let words = words.replace('\n', " ");
    let mut letters = words.chars();
    let head = letters.next().into_iter().flat_map(char::to_uppercase);
    head.chain(letters).collect::<String>().into()
}

/// Its words in one block, as they stand beside others.
fn flat(words: &str) -> SharedString {
    words.replace('\n', " ").into()
}

impl SearchLayer {
    fn how(&self) -> Option<&How> {
        self.now.as_ref().map(|now| &now.row.how)
    }

    fn known(&self) -> Option<&Known> {
        self.how()?.told.as_ref()
    }

    /// The steps stand here and not the pages.
    pub(in crate::shell) fn has_steps(&self) -> bool {
        self.known().is_some() && self.both().is_none()
    }

    /// The page that seems to have them.
    fn guide(&self) -> Option<&zephium_search::Page> {
        let now = self.now.as_ref()?;
        let is_open = now.state == State::Done && now.with.is_none();
        if !is_open || now.row.search.mode != Mode::Everything {
            return None;
        }
        let sheet = self.sheet()?;
        let bare = |page: &zephium_search::Page| now.row.how.bare.contains(&page.id);
        let at = zephium_search::guide(&now.row.search.query, sheet, bare)?;
        sheet.pages.get(at)
    }

    /// What leads to the steps, as long as the pages stand here.
    pub(super) fn steps_way(&self, shelf: Shelf, scale: Scale) -> Option<Way> {
        let (name, note, icon) = match (&self.how()?.opening, self.guide()) {
            (Some(opening), _) => (format!("Opening {}…", opening.site), String::new(), None),
            (None, Some(page)) => {
                let icon = self.site_icon(&page.url, page.icon.as_ref());
                ("Show the steps".to_owned(), page.site.clone(), icon)
            }
            (None, None) => return None,
        };
        Some(Way {
            main: false,
            name: name.into(),
            note: note.into(),
            icon,
            shelf,
            scale,
        })
    }

    /// What became of a page that was opened for them.
    pub(super) fn steps_said(&self) -> Option<SharedString> {
        let said = self.how()?.said.clone();
        Some(said).filter(|said| !said.is_empty())
    }

    /// Whether the search asks how, and one of its pages may say it.
    #[cfg(feature = "check-app")]
    pub(in crate::shell) fn offers_steps(&self) -> bool {
        self.guide().is_some()
    }

    /// How many of their pictures are there, and how many there may be.
    #[cfg(feature = "check-app")]
    pub(in crate::shell) fn steps_pictured(&self) -> (usize, usize) {
        let all: Vec<&Url> = self.known().map_or(vec![], |k| k.pictures().collect());
        let there = all.iter().filter(|url| self.reads.still(url).is_some());
        (there.count(), all.len())
    }

    /// Asks for the steps. Once more, and it is let be.
    pub(in crate::shell) fn ask_steps(&mut self, cx: &mut Context<Self>) {
        let page = self
            .guide()
            .map(|page| (page.site.clone(), page.url.clone()));
        let Some(now) = &mut self.now else { return };
        now.touched = true;
        now.row.how.said = SharedString::default();
        if now.row.how.opening.take().is_none()
            && let Some((site, url)) = page
        {
            now.row.how.opening = Some(Opening {
                site: site.into(),
                way: 0,
                _reads: None,
            });
            cx.emit(Learn(url));
        }
        self.lay(cx);
    }

    /// Whoever reads the page.
    pub(in crate::shell) fn learning(&mut self, reads: Task<()>) {
        let how = self.now.as_mut().map(|now| &mut now.row.how);
        if let Some(opening) = how.and_then(|how| how.opening.as_mut()) {
            opening._reads = Some(reads);
        }
    }

    /// Takes what the page says, and tells which of its pictures are wanted.
    /// Where it only leads on to a page for each way, the one that is meant is
    /// read next.
    pub(in crate::shell) fn learned(
        &mut self,
        guide: Option<Guide>,
        cx: &mut Context<Self>,
    ) -> Vec<Url> {
        let page = self
            .guide()
            .map(|page| (page.id.clone(), page.title.clone()));
        let (page, title) = page.unzip();
        let title = title.unwrap_or_default();
        let narrow = self.breadth.is_one();
        let Some(now) = &mut self.now else {
            return vec![];
        };
        let query = now.row.search.query.clone();
        let how = &mut now.row.how;
        let Some(Opening { site, way, _reads }) = how.opening.take() else {
            return vec![];
        };
        let opened = guide.is_some();
        match guide.and_then(|guide| Some((guide.url, guide.told?))) {
            Some((url, Told::Steps(mut told))) if !told.ways.is_empty() => {
                if told.ways.len() > 1 {
                    apart(told.ways.iter_mut().map(|way| &mut way.name).collect());
                }
                how.read = way;
                // The page may be read again for one of its own ways.
                let is_same = how.led.is_empty() && how.told.is_some();
                let old = how.told.take();
                if old.is_none() {
                    now.ways = false;
                }
                let names = told.ways.iter().map(|way| &*way.name);
                let known = Known {
                    way: match is_same {
                        true => way.min(told.ways.len() - 1),
                        false => meant(&query, &told.title, names),
                    },
                    // All of them have no room beside each other.
                    at: narrow.then_some(0),
                    site,
                    url,
                    how: told,
                    _reads,
                };
                let mut wanted = known.all_pictures();
                how.told = Some(known);
                let old = old.map(|old| old.all_pictures()).unwrap_or_default();
                self.reads
                    .release(old.iter().filter(|url| !wanted.contains(url)));
                wanted.retain(|url| self.reads.expect(url));
                self.steps_came(cx);
                return wanted;
            }
            Some((_, Told::Further(mut led))) if how.led.is_empty() && !led.is_empty() => {
                apart(led.iter_mut().map(|way| &mut way.name).collect());
                let way = meant(&query, &title, led.iter().map(|f| &*f.name));
                let next = led[way].url.clone();
                how.led = led;
                how.opening = Some(Opening {
                    site,
                    way,
                    _reads: None,
                });
                cx.emit(Learn(next));
            }
            _ => {
                how.said = match opened {
                    true => format!("{site} has no steps to show here."),
                    false => format!("{site} didn’t open."),
                }
                .into();
                if how.told.is_none() {
                    how.led.clear();
                    how.bare.extend(page);
                }
                self.lay(cx);
            }
        }
        vec![]
    }

    /// One of the pictures that were wanted, or word that the page has none.
    pub(in crate::shell) fn step_picture(
        &mut self,
        url: Url,
        picture: Option<Ready>,
        cx: &mut Context<Self>,
    ) {
        let is_lost = picture.is_none();
        if self.reads.comes(url, picture, cx) {
            if self.laid.awaited || is_lost {
                self.lay(cx);
            }
            cx.notify();
        }
    }

    /// Shows the steps that are there, with their pictures on the way.
    fn steps_came(&mut self, cx: &mut Context<Self>) {
        self.over = None;
        self.cursor = None;
        self.picked.clear();
        self.ask_for_steps(cx);
        self.laid.restart();
        self.lay(cx);
        self.wait_for_shapes(cx);
        cx.emit(Reveal(None));
        cx.emit(Alone);
    }

    /// Their pictures are taken from the page while it is open, and never asked
    /// for by themselves. The still of the film is asked for as any other.
    pub(super) fn ask_for_steps(&mut self, cx: &mut Context<Self>) {
        let Some(known) = self.known() else { return };
        let pictures: Vec<Url> = known.pictures().cloned().collect();
        let still = known.still().filter(|_| self.may_ask_films(false));
        self.reads.give_up(pictures.iter());
        if let Some(url) = still {
            self.load(&url, SIDE, cx);
        }
    }

    /// The film that is pointed at is asked for its still.
    pub(super) fn sharpen_film(&mut self, cx: &mut Context<Self>) {
        let is_pointed = [self.over, self.cursor].contains(&Some(Spot::Film));
        let still = self.known().and_then(Known::still);
        if let Some(url) = still.filter(|_| self.may_ask_films(is_pointed)) {
            self.load(&url, SIDE, cx);
        }
    }

    /// Some of their pictures are on the way, and tell how high they are.
    pub(in crate::shell) fn awaits_steps(&self) -> bool {
        let known = self.known();
        known.is_some_and(|known| {
            let mut all = known.pictures();
            all.any(|url| self.reads.awaits(url) && self.reads.still(url).is_none())
        })
    }

    /// Holds on to their pictures while they are here.
    pub(super) fn hold_steps(&mut self) {
        let Some(known) = self.known() else { return };
        let all: Vec<Url> = known.pictures().cloned().chain(known.still()).collect();
        for url in &all {
            self.reads.show(url);
        }
    }

    /// The pages are here again. True if they were not.
    pub(in crate::shell) fn leave_steps(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(now) = &mut self.now else {
            return false;
        };
        let how = &mut now.row.how;
        how.said = SharedString::default();
        let Some(known) = how.told.take() else {
            return false;
        };
        (how.opening, how.led, how.read) = Default::default();
        now.ways = false;
        self.reads.release(known.all_pictures().iter());
        self.over = None;
        self.cursor = None;
        self.laid.restart();
        self.ask_for_pictures(cx);
        self.lay(cx);
        cx.emit(Reveal(None));
        cx.emit(Alone);
        true
    }

    /// The names of the ways to do it, where there are several, and which of
    /// them stands here.
    fn ways(&self) -> (Vec<&str>, usize) {
        let Some((how, known)) = self.how().zip(self.known()) else {
            return Default::default();
        };
        let names: Vec<&str> = match how.led.is_empty() {
            true => known.how.ways.iter().map(|way| &*way.name).collect(),
            false => how.led.iter().map(|way| &*way.name).collect(),
        };
        let at = if how.led.is_empty() {
            known.way
        } else {
            how.read
        };
        match names.len() {
            0 | 1 => Default::default(),
            _ => (names, at),
        }
    }

    /// Those that stand there, and how many wait behind one more. The one that
    /// is told is always among them.
    fn ways_shown(&self) -> (Vec<usize>, usize) {
        let (names, at) = self.ways();
        let mut shown: Vec<usize> = (0..names.len()).collect();
        let is_whole = self.now.as_ref().is_some_and(|now| now.ways);
        if is_whole || shown.len() <= WAYS + 1 {
            return (shown, 0);
        }
        let behind = shown.len() - WAYS;
        shown.truncate(WAYS);
        if at >= WAYS {
            shown[WAYS - 1] = at;
        }
        (shown, behind)
    }

    /// What shows the others, or puts them away again.
    fn ways_rest(&self, shelf: Shelf, scale: Scale) -> Option<Way> {
        let (_, behind) = self.ways_shown();
        (self.ways().0.len() > WAYS + 1).then(|| Self::rest(behind, shelf, scale))
    }

    fn kind(&self, i: usize, shelf: Shelf, scale: Scale) -> Option<Way> {
        let (names, at) = self.ways();
        let opening = self.how().and_then(|how| how.opening.as_ref());
        let is_coming = opening.is_some_and(|opening| opening.way == i);
        Some(Way {
            name: (*names.get(i)?).to_owned().into(),
            note: if is_coming { "opening…" } else { "" }.into(),
            icon: None,
            main: i == at,
            shelf,
            scale,
        })
    }

    pub(super) fn choose_kind(&mut self, i: usize, cx: &mut Context<Self>) {
        let (names, at) = self.ways();
        if i >= names.len() || i == at {
            return;
        }
        let Some(now) = &mut self.now else { return };
        let how = &mut now.row.how;
        how.said = SharedString::default();
        let Some(known) = &mut how.told else { return };
        // Pictures that are not here any more need the page again.
        let steps = known.how.ways.get(i).map_or(&[][..], |way| &way.steps);
        let mut pictures = steps.iter().filter_map(|s| s.picture.as_ref()).peekable();
        let is_gone = pictures.peek().is_some()
            && pictures.all(|url| !self.reads.awaits(url) && !self.reads.is_lost(url));
        let page = match how.led.get(i) {
            Some(way) => Some(way.url.clone()),
            None if how.led.is_empty() && is_gone => Some(known.url.clone()),
            None => None,
        };
        if let Some(url) = page {
            let site = known.site.clone();
            how.opening = Some(Opening {
                site,
                way: i,
                _reads: None,
            });
            cx.emit(Learn(url));
            return self.lay(cx);
        }
        known.way = i;
        self.steps_came(cx);
    }

    pub(super) fn steps_head(&self, shelf: Shelf, scale: Scale) -> Option<Head> {
        let known = self.known()?;
        let bare = self.bare_head(shelf, scale)?;
        let steps = known.way().steps.len();
        let from = format!("{steps} steps from {}", known.site);
        let title = &known.how.title;
        let about = match title.is_empty() || zephium_search::same(title, &bare.name) {
            true => from,
            false => format!("{title}, {from}"),
        };
        Some(Head {
            about: about.into(),
            state: self.steps_said().unwrap_or_default(),
            ..bare
        })
    }

    pub(super) fn below_steps(&self) -> Vec<Below> {
        let mut out = vec![Below::One, Below::Page];
        let pages = self.sheet().map_or(0, |sheet| sheet.pages.len());
        out.push(Below::Pages(pages));
        if self.offers_agent && self.card().is_some() {
            out.push(Below::Agent);
        }
        out
    }

    fn is_pictured(&self, known: &Known) -> bool {
        let there = known.pictures().filter(|url| !self.reads.is_lost(url));
        there.count() * 2 > known.way().steps.len()
    }

    /// How high their pictures are for their width.
    fn shape(&self, known: &Known) -> f32 {
        let stills = known.pictures().filter_map(|url| self.reads.still(url));
        let mut all: Vec<f32> = stills
            .map(|image| 1. / crate::media::aspect(&image))
            .collect();
        all.sort_by(f32::total_cmp);
        let middle = all.get(all.len() / 2).copied().unwrap_or(SHAPE);
        middle.clamp(SHAPES.0, SHAPES.1)
    }

    fn needs(&self, wide: f32, scale: Scale) -> Option<Needs> {
        let needs = &self.known()?.way().needs;
        (!needs.is_empty()).then(|| Needs {
            name: READY.into(),
            things: needs.iter().map(|thing| begun(thing)).collect(),
            wide,
            scale,
        })
    }

    fn step_card(&self, i: usize, form: &Form, shelf: Shelf, scale: Scale) -> Option<StepCard> {
        let known = self.known()?;
        let step = known.way().steps.get(i)?;
        let picture = self
            .is_pictured(known)
            .then(|| self.step_still(step.picture.as_ref()));
        Some(StepCard {
            number: i + 1,
            title: flat(&step.title),
            words: flat(&step.words),
            picture,
            most: form.most,
            large: form.large,
            wide: form.wide,
            row: form.words.get(i).copied().unwrap_or_default(),
            high: form.pictures,
            shelf,
            scale,
        })
    }

    fn step_still(&self, url: Option<&Url>) -> Still {
        let Some(url) = url else { return Still::None };
        match self.reads.still(url) {
            Some(image) => Still::Ready {
                image,
                ground: self.reads.ground(url),
                seen: self.reads.seen(url),
            },
            None if self.reads.awaits(url) => Still::Coming,
            None => Still::None,
        }
    }

    /// Lays all of them out so that they can be seen at once, where that is
    /// possible at all.
    pub(super) fn lay_steps(&mut self, cx: &App) -> Option<SheetPlace> {
        let known = self.known()?;
        let one = Scale(1.);
        let still = Shelf::default();
        let shown = self.is_pictured(known);
        let film = known.how.film.is_some();
        let count = known.way().steps.len();
        let has_needs = !known.way().needs.is_empty();
        let (main, side) = StepsPlan::parts(self.breadth, has_needs, shown, film);
        let width = self.breadth.whole;
        let (ways, _) = self.ways_shown();
        let below = self.laid.below.iter();
        let mut plan = StepsPlan {
            breadth: self.breadth,
            name: self.steps_head(still, one)?.height(width, cx),
            ways: ways
                .into_iter()
                .filter_map(|i| self.kind(i, still, one))
                .chain(self.ways_rest(still, one))
                .map(|way| way.width(cx))
                .collect(),
            film,
            needs: self.needs(side, one).map_or(0., |needs| needs.height(cx)),
            shown: shown.then(|| self.shape(known)),
            steps: vec![],
            foot: below
                .map(|below| self.foot(*below, still, one).width(cx))
                .collect(),
            room: self.room.y - AIR,
        };
        let cells = Cells::of(main, count, plan.leads());
        let wide = if shown { cells.wide } else { main };
        let forms: &[(bool, usize)] = match shown {
            true => &[(false, 6), (false, 4), (false, 3)],
            false => &[(true, 5), (true, 3), (false, 3), (false, 2)],
        };
        let mut out = None;
        for &(large, most) in forms {
            let mut form = Form {
                large,
                most,
                wide,
                side,
                pictures: 0.,
                words: vec![],
            };
            let high = |i| Some(self.step_card(i, &form, still, one)?.height(cx));
            plan.steps = (0..count).filter_map(high).collect();
            let place = model::steps(&plan);
            form.words = place
                .pages
                .iter()
                .map(|r| row_words(r, &place, &plan))
                .collect();
            let picture = place.pages.first().zip(form.words.first());
            form.pictures = picture.map_or(0., |(r, words)| r.size.y - words - model::UNDER);
            let is_low = shown && form.pictures < SEEN;
            let fits = place.size.y <= plan.room + 0.5 && !is_low;
            out = Some((form, place));
            if fits {
                break;
            }
        }
        let (form, place) = out?;
        self.laid.steps = form;
        Some(place)
    }

    /// What stands there that nothing leads on from.
    pub(super) fn steps_things(&self, place: &SheetPlace, scale: Scale) -> Vec<(Rect, AnyElement)> {
        let needs = self.needs(self.laid.steps.side, scale);
        let needs = needs.map(|needs| (place.facts, needs.into_any_element()));
        needs.into_iter().collect()
    }

    pub(super) fn step_face(
        &self,
        spot: Spot,
        shelf: Shelf,
        scale: Scale,
    ) -> Option<(AnyElement, SharedString)> {
        let known = self.known()?;
        Some(match spot {
            Spot::Name => {
                let head = self.steps_head(shelf, scale)?;
                let name = head.name.clone();
                (head.into_any_element(), name)
            }
            Spot::Kind(i) => {
                let way = self.kind(i, shelf, scale)?;
                let name = way.name.clone();
                (way.into_any_element(), name)
            }
            Spot::Rest => {
                let way = self.ways_rest(shelf, scale)?;
                let name = way.name.clone();
                (way.into_any_element(), name)
            }
            Spot::Film => {
                let still = known.still();
                let film = Film {
                    still: self.step_still(still.as_ref()),
                    shelf,
                    scale,
                };
                let name = format!("The film of it: {}", known.how.title);
                (film.into_any_element(), name.into())
            }
            Spot::Step(i) => {
                let card = self.step_card(i, &self.laid.steps, shelf, scale)?;
                let name = format!("Step {}: {} {}", i + 1, card.title, card.words);
                (card.into_any_element(), name.into())
            }
            _ => return None,
        })
    }

    pub(super) fn name_steps(&self, corner: Point, place: &SheetPlace) -> Vec<(Spot, u64, Rect)> {
        let Some((now, known)) = self.now.as_ref().zip(self.known()) else {
            return vec![];
        };
        let here = |r: &Rect| within(corner, *r);
        let own = place::row_key(&now.row);
        let salted = |kind: &str, i: usize| {
            let of = key(known.url.as_str()).rotate_left(11);
            own.rotate_left(21) ^ key(kind) ^ of ^ (i as u64) << 7
        };
        let mut out = vec![(Spot::Name, own, here(&place.name))];
        let film = place.shots.first();
        out.extend(film.map(|r| (Spot::Film, salted("film", 0), here(r))));
        let steps = place.pages.iter().enumerate();
        out.extend(
            steps.map(|(i, r)| (Spot::Step(i), salted("step", i + known.way * 64), here(r))),
        );
        let (kinds, _) = self.ways_shown();
        let rest = place.jumps.get(kinds.len());
        out.extend(rest.map(|r| (Spot::Rest, own.rotate_left(21) ^ key("rest"), here(r))));
        let kinds = kinds.into_iter().zip(&place.jumps);
        // They stay while another one of them is told.
        let kind = |i: usize| own.rotate_left(21) ^ key("kind") ^ (i as u64) << 7;
        out.extend(kinds.map(|(i, r)| (Spot::Kind(i), kind(i), here(r))));
        out
    }

    /// The page the steps are from, and the film of them.
    pub(super) fn steps_page(&self) -> Option<(&Url, SharedString)> {
        let known = self.known()?;
        Some((&known.url, known.how.title.clone().into()))
    }

    pub(super) fn steps_film(&self) -> Option<(&Url, SharedString)> {
        let known = self.known()?;
        Some((known.how.film.as_ref()?, known.how.title.clone().into()))
    }

    /// Looks at one of the steps by itself, or at the first thing there is.
    pub(in crate::shell) fn look_alone(&mut self, step: Option<usize>, cx: &mut Context<Self>) {
        let how = self.now.as_mut().map(|now| &mut now.row.how);
        if let Some(known) = how.and_then(|how| how.told.as_mut()) {
            known.at = Some(step.map_or(0, |i| i + known.before()));
            cx.emit(Alone);
            cx.notify();
        }
    }

    /// One of them has all the room.
    pub(in crate::shell) fn is_alone(&self) -> bool {
        self.alone_at().is_some()
    }

    /// Which one that is.
    pub(in crate::shell) fn alone_at(&self) -> Option<usize> {
        self.known().filter(|_| self.has_steps())?.at
    }

    /// The next one, or the one before. The last one stays.
    pub(in crate::shell) fn turn(&mut self, on: bool, cx: &mut Context<Self>) {
        let how = self.now.as_mut().map(|now| &mut now.row.how);
        let Some(known) = how.and_then(|how| how.told.as_mut()) else {
            return;
        };
        let last = known.count() - 1;
        if let Some(at) = &mut known.at {
            *at = match on {
                true => (*at + 1).min(last),
                false => at.saturating_sub(1),
            };
            cx.emit(Alone);
            cx.notify();
        }
    }

    /// All of them together again.
    pub(in crate::shell) fn end_alone(&mut self, cx: &mut Context<Self>) -> bool {
        let how = self.now.as_mut().map(|now| &mut now.row.how);
        let known = how.and_then(|how| how.told.as_mut());
        let was = known.and_then(|known| known.at.take()).is_some();
        if was {
            self.lay(cx);
            cx.emit(Alone);
        }
        was
    }

    #[cfg(test)]
    pub(in crate::shell) fn lay_again(&mut self, cx: &mut Context<Self>) {
        self.lay(cx);
    }

    #[cfg(test)]
    pub(in crate::shell) fn step_pictures(&self) -> Vec<Url> {
        let known = self.known();
        known.map_or_else(Vec::new, |known| {
            known.pictures().cloned().chain(known.still()).collect()
        })
    }

    #[cfg(test)]
    pub(in crate::shell) fn steps_count(&self) -> usize {
        self.known().map_or(0, Known::count)
    }

    /// The one that is looked at by itself, in a place this large.
    pub(in crate::shell) fn one_step(&self, wide: f32, high: f32) -> Option<OneStep> {
        let known = self.known()?;
        let at = known.at?;
        let (way, before) = (known.way(), known.before());
        let total = way.steps.len();
        let ready = at < before;
        let step = at.checked_sub(before).and_then(|i| way.steps.get(i));
        let next = way.steps.get((at + 1).saturating_sub(before));
        let next = next.filter(|_| at + 1 < known.count()).map(|step| {
            let words = match step.title.is_empty() {
                true => &step.words,
                false => &step.title,
            };
            (self.step_still(step.picture.as_ref()), flat(words))
        });
        let count = match ready {
            true => READY.to_owned(),
            false => format!("{} of {total}", at + 1 - before),
        };
        let hint = "Space or a press for the next one, ← for the one before, Esc for all";
        Some(OneStep {
            count: count.into(),
            title: step.map_or_else(Default::default, |s| s.title.clone().into()),
            words: step.map_or_else(Default::default, |s| s.words.clone().into()),
            things: match ready {
                true => way.needs.iter().map(|thing| begun(thing)).collect(),
                false => vec![],
            },
            picture: step.map_or(Still::None, |s| self.step_still(s.picture.as_ref())),
            next,
            end: "That was the last one.".into(),
            hint: if at == 0 { hint } else { "" }.into(),
            wide,
            high,
        })
    }
}

/// How high the words are in the row of pictures that `r` is in.
fn row_words(r: &Rect, place: &SheetPlace, plan: &StepsPlan) -> f32 {
    let same = place.pages.iter().zip(&plan.steps);
    let same = same.filter(|(other, _)| other.origin.y == r.origin.y);
    same.map(|(_, high)| *high).fold(0., f32::max)
}

#[test]
fn ways_are_told_apart_by_the_rest_of_their_names() {
    let cut = |names: &[&str]| {
        let mut names: Vec<String> = names.iter().map(|n| n.to_string()).collect();
        apart(names.iter_mut().collect());
        names
    };
    let phones = [
        "How to restart your phone Uno",
        "How to restart your phone X, 11 or 12",
    ];
    assert_eq!(cut(&phones), ["Phone Uno", "Phone X, 11 or 12"]);
    let ways = ["How To Do planks well", "How to do Side Planks"];
    assert_eq!(cut(&ways), ["Planks well", "Side Planks"]);
    let other = ["At the counter", "Online", "At home"];
    assert_eq!(cut(&other), other);
    let ties = ["The Windsor", "Four in hand"];
    let title = "How to tie a tie";
    assert_eq!(meant("how to tie a windsor", title, ties.into_iter()), 0);
    assert_eq!(meant("four in hand knot", title, ties.into_iter()), 1);
    let ties = ["Four in hand", "Bow tie"];
    assert_eq!(meant("how to tie a tie", title, ties.into_iter()), 0);
    assert_eq!(meant("how to tie a bow tie", title, ties.into_iter()), 1);
    let phones = ["Phone Uno", "Phone X, 11 or 12"];
    assert_eq!(
        meant("restart phone 12", "Restart your phone", phones.into_iter()),
        1
    );
}
