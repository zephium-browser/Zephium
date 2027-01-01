//! Two searches held against each other: the second of them shows both, with
//! the same questions between them and what is known of each. The
//! first stays where it stands. They stay together until they are taken apart,
//! and the second can be looked at alone and gone back from.

use super::place::Below;
use super::*;
use gpui::prelude::FluentBuilder as _;
use gpui::{div, AnyElement, IntoElement as _, ParentElement as _, Pixels, Styled as _};
use url::Url;
use zephium_canvas::model::search::{self as model, SheetPlace};
use zephium_host::cards::runs::regional;
use zephium_search::{without_length, Pair, Request};
use zephium_ui::parts::block::{Duel, Each, Held, Measure, Measured, Val};
use zephium_ui::parts::found::{Head, Scale, Shelf, Still};
use zephium_ui::parts::Typed as _;
use zephium_ui::tokens::{line, radius, size, space, text, Depth, Look};

/// From what folds both away to the two of them, and from there to what can be
/// done with them.
const UNDER: f32 = 18.;
const FOOT_AIR: f32 = 14.;
/// So many pictures of each are asked for. One of them may not come.
const SHOTS: usize = 2;
/// So many rows wait for what is known of the second.
const WAITS: usize = 4;

/// The search this one stands beside.
pub(super) struct Other {
    pub row: Row,
    /// It is the one at the left.
    pub first: bool,
    /// Only this one is looked at now.
    pub alone: bool,
}

/// A search with the pictures it has, to stand beside another one.
pub(in crate::shell) struct Lent {
    pub row: Row,
    pictures: Vec<(Url, super::reads::Ready)>,
}

impl Lent {
    pub fn stored(row: Row) -> Self {
        Self {
            row,
            pictures: Vec::new(),
        }
    }

    pub fn seen(row: Row, pictures: Vec<(Url, super::reads::Ready)>) -> Self {
        Self { row, pictures }
    }

    pub fn pictures(self) -> Vec<(Url, super::reads::Ready)> {
        self.pictures
    }

    pub(super) fn parts(self) -> (Row, Vec<(Url, super::reads::Ready)>) {
        (self.row, self.pictures)
    }
}

/// Two searches were put beside each other, or taken apart.
pub struct Paired(pub [CardId; 2], pub bool);
impl EventEmitter<Paired> for SearchLayer {}

/// The person wants to look at the other one, where it stands.
pub struct Toward(pub CardId);
impl EventEmitter<Toward> for SearchLayer {}

/// The person looks for something to hold this search against.
pub struct Compare(pub CardId);
impl EventEmitter<Compare> for SearchLayer {}

/// Too little is known of what was found to hold it against anything.
pub struct Unlike;
impl EventEmitter<Unlike> for SearchLayer {}

/// What is known of both, and where it stands.
#[derive(Default)]
pub(super) struct Halves {
    pub pair: Pair,
    /// What each is seen by.
    seen: [Option<zephium_search::Picture>; 2],
    lines: Vec<Line>,
    /// What folds both away, and where the two stand.
    name: Rect,
    all: Rect,
    sides: [Rect; 2],
    cells: Vec<[Rect; 2]>,
}

/// One thing that is known of both.
struct Line {
    name: String,
    of: [Value; 2],
    /// It is read first.
    loud: bool,
}

#[derive(Default)]
struct Value {
    says: String,
    /// The page it is from, and whose that is.
    page: Option<Url>,
    whose: Option<String>,
    best: bool,
    shops: Vec<zephium_search::Shop>,
}

impl Halves {
    pub(super) fn shows(&self, url: &Url) -> bool {
        self.seen.iter().flatten().any(|seen| seen.url == *url)
    }
}

/// What they cost, where they differ, and then what is the same for both.
fn lines_of(pair: &Pair) -> Vec<Line> {
    let value = |says: &String| Value {
        says: says.clone(),
        ..Value::default()
    };
    let price = match &pair.prices {
        [Some(one), Some(other)] => Some(Line {
            name: Pair::LOWEST.to_owned(),
            of: [value(one), value(other)],
            loud: true,
        }),
        _ => None,
    };
    let rows = pair.rows.iter().map(|row| Line {
        name: row.name.clone(),
        of: std::array::from_fn(|i| Value {
            page: row.values[i].of.clone(),
            whose: row.values[i].whose.clone(),
            shops: row.values[i].shops.clone(),
            best: row.share.is_some_and(|share| share[i] > share[1 - i]),
            ..value(&row.values[i].value)
        }),
        loud: row.is_price(),
    });
    let same = pair.both.iter().map(|(name, says)| Line {
        name: name.clone(),
        of: [value(says), value(says)],
        loud: false,
    });
    let mut all: Vec<_> = price.into_iter().chain(rows).chain(same).collect();
    all.sort_by_key(|line| !line.loud);
    all
}

/// As it is written here. A number is never parted from what it counts.
fn as_one(says: &str) -> String {
    let mut out = String::new();
    let says = regional(says);
    let mut after = says.chars().skip(1);
    for c in says.chars() {
        let next = after.next();
        let counts = out.ends_with(|c: char| c.is_ascii_digit());
        let is_unit = next.is_some_and(|next| !next.is_ascii_digit() && !next.is_whitespace());
        out.push(match c == ' ' && counts && is_unit {
            true => '\u{a0}',
            false => c,
        });
    }
    out
}

/// The marks of the sites a sheet names, and its small pictures.
pub(super) fn small(sheet: &Sheet) -> impl Iterator<Item = &Url> {
    let pages = sheet
        .pages
        .iter()
        .chain(&sheet.voices)
        .chain(&sheet.about_it)
        .chain(&sheet.wares);
    let pages = pages.flat_map(|page| {
        let picture = page.picture.iter().map(|p| &p.url);
        std::iter::once(&page.url).chain(&page.icon).chain(picture)
    });
    let clips = sheet.clips.iter().filter_map(|c| c.picture.as_ref());
    let figures = sheet.figures.iter().filter_map(|f| f.of.as_ref());
    let jumps = sheet.jumps.iter().filter_map(|j| j.at.as_ref());
    let offers = sheet.offers.iter().map(|o| &o.url);
    pages
        .chain(clips.map(|p| &p.url))
        .chain(figures)
        .chain(jumps)
        .chain(offers)
        .chain(&sheet.home)
        .chain(sheet.badges())
}

/// Every picture a sheet may show, those it is about first.
fn pictures(sheet: &Sheet) -> indexmap::IndexSet<Url> {
    let shots = sheet.shots.iter().map(|s| &s.picture.url);
    shots.chain(small(sheet)).cloned().collect()
}

/// What is around a search that would take the one in the hand, and begins
/// this far down in the canvas.
pub(super) fn taking(top: Pixels, look: &Look) -> AnyElement {
    // Over it, as the one in the hand lies on it, but never under the bar.
    let below = crate::shell::head::bar() + space::s12();
    let over = -(size::control_m() + space::s4());
    let says = div()
        .absolute()
        .top((below - top).max(over))
        .left(space::s12())
        .px(space::s12())
        .py(space::s6())
        .rounded(radius::card())
        .bg(look.tone.overlay)
        .shadow(look.shadow(Depth::Overlay))
        .step(text::body())
        .text_color(look.ink.primary)
        .child("Compare the two");
    div()
        .absolute()
        .inset_0()
        .rounded(radius::card())
        .border(line::focus())
        .border_color(look.focus)
        // The one in the hand lies on all this, and would hide the words.
        .child(gpui::deferred(says))
        .into_any_element()
}

impl SearchLayer {
    /// The two that stand beside each other now, from the left.
    pub(super) fn both(&self) -> Option<[&Row; 2]> {
        let now = self.now.as_ref()?;
        let other = self.other.as_ref().filter(|other| !other.alone)?;
        Some(match other.first {
            true => [&other.row, &now.row],
            false => [&now.row, &other.row],
        })
    }

    #[cfg(feature = "check-app")]
    pub(in crate::shell) fn is_pair(&self) -> bool {
        self.both().is_some()
    }

    /// Which of the two is this search.
    fn open_half(&self) -> Option<usize> {
        Some(usize::from(self.other.as_ref()?.first))
    }

    /// What was found for each. The one that is looked for has nothing yet.
    fn half(&self, i: usize) -> Option<&Arc<Sheet>> {
        match self.open_half()? == i {
            true => self.sheet(),
            false => Some(&self.both()?[i].sheet),
        }
    }

    /// It can stand beside another.
    pub(in crate::shell) fn can_compare(&self) -> bool {
        self.now.as_ref().is_some_and(|now| {
            let is_there = now.shown.is_some() && now.row.card().is_some();
            is_there && !now.run && now.row.sheet.compares()
        })
    }

    /// Another search is carried over it, and is held against it when let go.
    pub(in crate::shell) fn may_take(&mut self, takes: bool, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.takes, takes) != takes {
            cx.notify();
        }
    }

    pub(in crate::shell) fn takes(&self) -> bool {
        self.takes
    }

    /// Which one it is held against.
    pub(in crate::shell) fn against(&self) -> Option<CardId> {
        self.other.as_ref()?.row.card()
    }

    /// The same with its pictures, to stand beside another one too.
    pub(in crate::shell) fn lend(&self) -> Option<Lent> {
        let row = &self.now.as_ref()?.row;
        // What it is known by comes first.
        let mut all: indexmap::IndexSet<Url> = self.large_picture().into_iter().collect();
        all.extend(pictures(&row.sheet));
        let pictures = all
            .into_iter()
            .filter_map(|url| Some((url.clone(), self.reads.ready(&url)?)));
        Some(Lent {
            row: row.lent(),
            pictures: pictures.collect(),
        })
    }

    /// Puts another one at the left of what is found here.
    pub(in crate::shell) fn hold_against(&mut self, lent: Lent, cx: &mut Context<Self>) {
        let before = self.here();
        self.leave_other(cx);
        self.picked.clear();
        self.over = None;
        self.cursor = None;
        for (url, ready) in lent.pictures {
            self.reads.lend(url, ready, cx);
        }
        if let Some(subject) = &lent.row.subject {
            self.reads.only_captured(subject);
        }
        self.other = Some(Other {
            row: lent.row,
            first: true,
            alone: false,
        });
        self.ask_for_pictures(cx);
        self.lay_from(before, cx);
        self.wait_for_shapes(cx);
    }

    /// What was asked for the search this one stands beside.
    pub(in crate::shell) fn asked_beside(&self) -> Option<&Request> {
        let other = self.other.as_ref().filter(|other| !other.alone)?;
        Some(other.row.subject.as_ref()?.request())
    }

    /// What was looked for is there. It is held against the other one from
    /// now on, or stands alone where it is nothing that can be.
    pub(super) fn meet(&mut self, ended: bool, cx: &mut Context<Self>) {
        let (Some(now), Some(other)) = (&self.now, &self.other) else {
            return;
        };
        if now.row.sheet.compares() {
            if let Some(pair) = self.pair_of() {
                cx.emit(Paired(pair, true));
            }
        } else if ended && now.found() && !other.alone {
            self.leave_other(cx);
            cx.emit(Unlike);
        }
    }

    /// Both cards, from the left.
    fn pair_of(&self) -> Option<[CardId; 2]> {
        let (own, other) = (self.card()?, self.other.as_ref()?);
        let of = other.row.card()?;
        Some(if other.first { [of, own] } else { [own, of] })
    }

    /// One of the two alone, with all that was found for it. The other one
    /// has a place of its own.
    pub(in crate::shell) fn look_at(&mut self, i: usize, cx: &mut Context<Self>) {
        if self.open_half() == Some(i) {
            self.look_alone_or_both(true, cx);
        } else if let Some(card) = self.against() {
            cx.emit(Toward(card));
        }
    }

    fn look_alone_or_both(&mut self, alone: bool, cx: &mut Context<Self>) {
        let before = self.here();
        let Some(other) = &mut self.other else { return };
        other.alone = alone;
        self.picked.clear();
        self.over = None;
        self.cursor = None;
        self.ask_for_pictures(cx);
        self.lay_from(before, cx);
        self.wait_for_shapes(cx);
        cx.emit(Reveal(None));
    }

    /// Back to where both stand. False where it was not left.
    pub(in crate::shell) fn back_to_both(&mut self, cx: &mut Context<Self>) -> bool {
        let is_left = self.other.as_ref().is_some_and(|other| other.alone);
        if is_left {
            self.look_alone_or_both(false, cx);
        }
        is_left
    }

    /// They were taken apart somewhere else.
    pub(in crate::shell) fn stand_alone(&mut self, cx: &mut Context<Self>) {
        let before = self.here();
        self.leave_other(cx);
        self.arrive(cx);
        self.lay_from(before, cx);
    }

    /// The two have nothing to do with each other any more.
    pub(in crate::shell) fn take_apart(&mut self, cx: &mut Context<Self>) {
        if let Some(pair) = self.pair_of() {
            cx.emit(Paired(pair, false));
        }
        self.stand_alone(cx);
    }

    /// The pictures of the other one go with it.
    fn leave_other(&mut self, cx: &mut Context<Self>) {
        let Some(other) = self.other.take() else {
            return;
        };
        let mut own = pictures(&other.row.sheet);
        if let Some(now) = &self.now {
            let kept = pictures(&now.row.sheet);
            own.retain(|url| !kept.contains(url));
        }
        self.reads.forget(own.into_iter(), cx);
    }

    /// Asks for what each of the two is seen by.
    pub(super) fn ask_for_both(&mut self, cx: &mut Context<Self>) {
        for sheet in [0, 1].map(|i| self.half(i).cloned()).into_iter().flatten() {
            self.load_shots(&sheet, SHOTS, cx);
            for picture in Self::in_shops(&sheet).take(SHOTS) {
                self.load(&picture.url, super::reads::LARGE, cx);
            }
        }
    }

    pub(super) fn below_both(&self) -> Vec<Below> {
        if !self.picked.is_empty() {
            return self.below_picked();
        }
        let mut out = Vec::new();
        let failed = |now: &Now| matches!(now.state, State::Failed(_)) && !now.found();
        if self.now.as_ref().is_some_and(failed) {
            out.push(Below::Again);
        }
        out.push(Below::Apart);
        if self.can_note() {
            out.push(Below::Note);
        }
        out
    }

    /// Where both stand, and what is around them.
    pub(super) fn lay_both(&mut self, cx: &mut Context<Self>) -> Option<SheetPlace> {
        let sheets = [0, 1].map(|i| self.half(i).cloned());
        let pair = match &sheets {
            [Some(one), Some(other)] => Pair::of(one, other),
            _ => Pair::default(),
        };
        let seen = sheets.each_ref();
        let seen = seen.map(|sheet| self.seen_by(sheet.as_ref()?));
        self.laid.kept = (seen.iter().flatten()).map(|p| p.url.clone()).collect();
        self.laid.awaited = false;
        self.laid.halves = Some(Halves {
            lines: lines_of(&pair),
            pair,
            seen,
            ..Halves::default()
        });
        let (still, one) = (Shelf::default(), Scale(1.));
        let duel = self.duel_of_both(false, one)?;
        let wide = duel.wide;
        let name = self.names(still, one)?.height(wide, cx);
        let name = Rect::new(0., 0., wide, name);
        let all = Rect::new(0., name.end().y + UNDER, wide, duel.height(cx));
        let rect = |at: gpui::Bounds<f32>| {
            let (from, size) = (at.origin, at.size);
            Rect::new(from.x, all.origin.y + from.y, size.width, size.height)
        };
        let (sides, cells) = duel.places(cx);
        let feet = self.laid.below.iter();
        let feet = feet.map(|below| self.foot(*below, still, one).width(cx));
        let feet: Vec<f32> = feet.collect();
        let foot = model::under_both(&feet, all.end().y + FOOT_AIR, wide);
        let end = foot.last().map_or(all.end().y, |at| at.end().y);
        let halves = self.laid.halves.as_mut()?;
        (halves.name, halves.all) = (name, all);
        halves.sides = sides.map(rect);
        halves.cells = cells.into_iter().map(|both| both.map(rect)).collect();
        Some(SheetPlace {
            name,
            foot,
            size: Point::new(wide, end),
            ..SheetPlace::default()
        })
    }

    /// As it is sold, or else as it is known.
    fn seen_by(&self, sheet: &Sheet) -> Option<zephium_search::Picture> {
        let all = Self::in_shops(sheet);
        let known = sheet.shots.iter().map(|shot| &shot.picture);
        let all = all.chain(known).filter(|p| self.reads.may_come(&p.url));
        // One that is there says more than a better one that is not.
        let there = |p: &&zephium_search::Picture| self.reads.still(&p.url).is_some();
        let first = all.clone().next();
        all.clone().find(there).or(first).cloned()
    }

    /// The pictures of a thing as shops show it, from what the engine knows of
    /// it or from the pages that sell it.
    fn in_shops(sheet: &Sheet) -> impl Iterator<Item = &zephium_search::Picture> + Clone {
        let pages = sheet.wares.iter().chain(&sheet.pages);
        let sold = pages.filter(|page| page.price.is_some() && !page.is_story);
        sold.filter_map(|page| page.picture.as_ref())
    }

    /// Both, with what is known of them between them. Until the second is there
    /// its place waits for it.
    fn duel_of_both(&self, dark: bool, scale: Scale) -> Option<Duel> {
        let halves = self.laid.halves.as_ref()?;
        let both = self.both()?;
        let mut of = [0, 1].map(|i| Held {
            name: both[i].thing(),
            why: self.half_says(i).into(),
            picture: match (&halves.seen[i], self.half(i)) {
                (None, None) => Still::Coming,
                (None, _) => Still::None,
                (seen, _) => match self.goods(seen.as_ref(), dark) {
                    Still::None => Still::Coming,
                    there => there,
                },
            },
            ..Held::default()
        });
        // A hole beside a picture says that something is missing.
        if of.iter().any(|held| held.picture.is_none()) {
            of.iter_mut().for_each(|held| held.picture = Still::None);
        }
        let waits = [0, 1].iter().any(|i| self.half(*i).is_none());
        let coming = Measured {
            value: Val::Coming,
            ..Measured::default()
        };
        let waits = (0..WAITS).filter(|_| waits).map(|_| Measure {
            cells: vec![coming.clone(); 2],
            ..Measure::default()
        });
        let sign = |page: &Url| {
            let icon = self.site_icon(page, None)?;
            Some(self.icons.tune(icon, dark))
        };
        let lines = halves.lines.iter().map(|line| Measure {
            name: line.name.clone().into(),
            cells: (line.of.iter())
                .map(|value| Measured {
                    value: as_one(&value.says).into(),
                    best: value.best,
                    from: value.page.as_ref().and_then(sign),
                    each: (value.shops.iter())
                        .map(|shop| Each {
                            from: sign(&shop.of),
                            name: shop.name.clone().into(),
                            says: as_one(&shop.price).into(),
                        })
                        .collect(),
                    ..Measured::default()
                })
                .collect(),
            loud: line.loud,
        });
        Some(Duel {
            name: SharedString::default(),
            of,
            by: lines.chain(waits).collect(),
            per: SharedString::default(),
            taken: None,
            does: None,
            wide: self.breadth.whole.min(Duel::WIDE),
            scale,
        })
    }

    /// What folds both away.
    pub(super) fn names(&self, shelf: Shelf, scale: Scale) -> Option<Head> {
        let mut head = self.bare_head(shelf, scale)?;
        head.name = "Compared".into();
        // Each of the two has its own.
        head.time = SharedString::default();
        head.wide = self.breadth.whole.min(Duel::WIDE);
        Some(head)
    }

    /// What is told of one of them: the short answer to it, or what it is.
    fn half_says(&self, i: usize) -> String {
        let Some(sheet) = self.half(i) else {
            return self.state().to_string();
        };
        let said = sheet.said.as_ref().map(|said| said.said.clone());
        let about = without_length(sheet.about.as_deref().unwrap_or_default());
        let all = [said, sheet.words.clone(), Some(about)];
        let mut all = all.into_iter().flatten();
        all.find(|says| !says.is_empty()).unwrap_or_default()
    }

    /// The page that says it.
    pub(super) fn held_page(&self, row: usize, i: usize) -> Option<(CardId, &Url, SharedString)> {
        let line = self.laid.halves.as_ref()?.lines.get(row)?;
        let card = self.both()?[i].card()?;
        Some((card, line.of[i].page.as_ref()?, line.name.clone().into()))
    }

    pub(super) fn name_both(&self) -> Vec<(Spot, u64, Rect)> {
        let (Some(halves), Some(both)) = (&self.laid.halves, self.both()) else {
            return Vec::new();
        };
        // Each comes out of its own line, and goes back there.
        let keys = both.map(place::row_key);
        let mut out = vec![(Spot::Name, key("both") ^ keys[0] ^ keys[1], halves.name)];
        out.extend((0..2).map(|i| (Spot::Half(i), keys[i], halves.sides[i])));
        for (row, values) in halves.cells.iter().enumerate() {
            for (i, at) in values.iter().enumerate() {
                if let Some((_, url, name)) = self.held_page(row, i) {
                    let id = keys[i] ^ key(url.as_str()).rotate_left(9) ^ key(&name);
                    out.push((Spot::Held(row, i), id, *at));
                }
            }
        }
        out
    }

    /// What is pressed of them: one of the two, or a value that leads to its
    /// page.
    pub(super) fn half_face(
        &self,
        spot: Spot,
        shelf: Shelf,
        scale: Scale,
        look: &Look,
    ) -> Option<(AnyElement, SharedString)> {
        let corner = scale.of(radius::groove());
        let face = div()
            .relative()
            .size_full()
            .rounded(corner)
            .when(shelf.over, |el| el.bg(look.fill.quiet))
            .when(shelf.focused, |el| {
                el.child(zephium_ui::material::focus_ring(corner, look))
            });
        match spot {
            Spot::Name => {
                let head = self.names(shelf, scale)?;
                let [one, other] = self.both()?.map(Row::thing);
                let name = format!("{one} and {other}");
                Some((head.into_any_element(), name.into()))
            }
            Spot::Half(i) => Some((face.into_any_element(), self.both()?[i].thing())),
            Spot::Held(row, i) => {
                let (_, url, name) = self.held_page(row, i)?;
                let value = &self.laid.halves.as_ref()?.lines.get(row)?.of[i];
                let site = (value.whose.clone())
                    .or_else(|| crate::media::site_name(url.as_str()))
                    .unwrap_or_default();
                let name = format!("{name}, {}, {site}", regional(&value.says));
                Some((face.into_any_element(), name.into()))
            }
            _ => None,
        }
    }

    /// Both of them, under what can be pressed.
    pub(super) fn both_things(&self, dark: bool, scale: Scale) -> Option<(Rect, AnyElement)> {
        let all = self.laid.halves.as_ref()?.all;
        Some((all, self.duel_of_both(dark, scale)?.into_any_element()))
    }

    /// Holds on to the pictures that are drawn.
    pub(super) fn hold_both(&mut self) {
        let Some(halves) = &self.laid.halves else {
            return;
        };
        let seen = halves.seen.iter().flatten().map(|seen| seen.url.clone());
        let seen: Vec<Url> = seen.collect();
        // What each shows alone is there when it is looked at alone.
        let sheets = [0, 1].map(|i| self.half(i).cloned());
        let sheets = sheets.iter().flatten();
        for url in sheets.flat_map(|sheet| small(sheet)).chain(&seen) {
            self.reads.show(url);
        }
    }
}

#[test]
fn a_number_stays_with_what_it_counts() {
    assert_eq!(
        as_one("165 m (with its mast)"),
        "165\u{a0}m (with its mast)"
    );
    assert_eq!(as_one("2 of 3"), "2\u{a0}of 3");
    assert_eq!(as_one("Intel Core 7"), "Intel Core 7");
}

#[test]
fn what_they_cost_is_read_first_and_what_is_the_same_last() {
    let row = |name: &str, one: &str, other: &str, share| {
        let mut row = zephium_search::Held {
            name: name.to_owned(),
            values: Default::default(),
            amounts: true,
            share,
        };
        row.values[0].value = one.to_owned();
        row.values[1].value = other.to_owned();
        row
    };
    let pair = Pair {
        both: vec![("Made in".into(), "Japan".into())],
        rows: vec![
            row("Rating", "4.5", "4.1", Some([0.9, 0.82])),
            row(Pair::LOWEST, "$300", "$250", None),
        ],
        prices: Default::default(),
    };
    let lines = lines_of(&pair);
    let names: Vec<_> = lines.iter().map(|line| &*line.name).collect();
    assert_eq!(names, [Pair::LOWEST, "Rating", "Made in"]);
    assert!(lines[0].loud && !lines[0].of[1].best);
    assert_eq!([0, 1].map(|i| lines[1].of[i].best), [true, false]);
    assert_eq!(lines[2].of[1].says, "Japan");
}
