//! Two searches held against each other: the second of them shows both, each in
//! a column of its own, with what is known of both in rows across them. The
//! first stays where it stands. They stay together until they are taken apart,
//! and the second can be looked at alone and gone back from.

use super::place::{Below, AIR};
use super::*;
use gpui::prelude::FluentBuilder as _;
use gpui::{div, px, AnyElement, App, IntoElement as _, ParentElement as _, Pixels, Styled as _};
use url::Url;
use zephium_canvas::model::search::{self as model, PairPlace, PairPlan, SheetPlace};
use zephium_host::cards::runs::regional;
use zephium_search::{without_length, Pair, Request};
use zephium_ui::parts::found::{Head, Held, HeldName, Pane, Scale, Shelf, Told, Whose};
use zephium_ui::parts::Typed as _;
use zephium_ui::tokens::{line, radius, space, text, Depth, Look};

/// The most pictures of each. In half the width more are too small to see.
const SHOTS: usize = 4;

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

/// What stands in the two columns.
#[derive(Default)]
pub(super) struct Halves {
    pub place: PairPlace,
    pub pair: Pair,
    /// The pictures of each, by their place in its sheet.
    pub shots: [Vec<usize>; 2],
    /// Their addresses, and the shape each was given.
    pub order: [Vec<(Url, f32)>; 2],
    /// One that has none shows what it is as shops do.
    pub sold: [Option<zephium_search::Picture>; 2],
}

impl Halves {
    /// Both have as many pictures: a hole beside one looks broken.
    fn level(&mut self, sold: [Option<zephium_search::Picture>; 2]) {
        if self.shots.iter().any(Vec::is_empty) {
            self.shots = Default::default();
            self.order = Default::default();
            self.sold = sold;
        }
        if self.sold.iter().any(Option::is_none) {
            self.sold = Default::default();
        }
        let shots = self.shots[0].len().min(self.shots[1].len());
        self.shots.iter_mut().for_each(|one| one.truncate(shots));
        for (order, shots) in self.order.iter_mut().zip(&self.shots) {
            order.truncate(shots.len());
        }
    }

    /// The rows with both values: where they differ, and then what is the
    /// same for both.
    fn rows(&self) -> usize {
        self.pair.rows.len() + self.pair.both.len()
    }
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
    let below = crate::shell::head::bar() + space::s12();
    let says = div()
        .absolute()
        .top((below - top).max(space::s12()))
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
        .child(says)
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

    /// Which one it is held against.
    pub(in crate::shell) fn against(&self) -> Option<CardId> {
        self.other.as_ref()?.row.card()
    }

    /// The same with its pictures, to stand beside another one too.
    pub(in crate::shell) fn lend(&self) -> Option<Lent> {
        let row = &self.now.as_ref()?.row;
        let pictures = pictures(&row.sheet).into_iter();
        let pictures = pictures.filter_map(|url| Some((url.clone(), self.reads.ready(&url)?)));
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

    /// Asks for the pictures of both, each as large as it is seen here.
    pub(super) fn ask_for_both(&mut self, cx: &mut Context<Self>) {
        for sheet in [0, 1].map(|i| self.half(i).cloned()).into_iter().flatten() {
            self.load_shots(&sheet, 2 * SHOTS, cx);
            if sheet.shots.is_empty() {
                let pages = sheet.wares.iter().chain(&sheet.pages);
                let pages = pages.filter(|page| page.price.is_some());
                for picture in pages.filter_map(|page| page.picture.as_ref()) {
                    self.load(&picture.url, 256, cx);
                }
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
        let sheets = [self.half(0).cloned(), self.half(1).cloned()];
        let late = self.is_late();
        let mut halves = Halves {
            order: self.laid.halves.take().unwrap_or_default().order,
            ..Halves::default()
        };
        let mut awaited = false;
        for (i, sheet) in sheets.iter().enumerate() {
            let Some(sheet) = sheet else {
                awaited = true;
                continue;
            };
            let mut places = self.settle(sheet, &halves.order[i], false, late);
            awaited |= places.awaited;
            places.band.truncate(SHOTS);
            places.order.truncate(SHOTS);
            halves.shots[i] = places.band;
            halves.order[i] = places.order;
            if halves.shots[i].is_empty() {
                halves.sold[i] = self.in_shops(sheet);
            }
        }
        if let [Some(a), Some(b)] = &sheets {
            halves.pair = Pair::of(a, b);
            if !awaited {
                halves.level([self.in_shops(a), self.in_shops(b)]);
            }
        }
        let sold = halves.sold.iter().flatten().map(|picture| &picture.url);
        let kept = halves.order.iter().flatten().map(|(url, _)| url);
        self.laid.kept = kept.chain(sold).cloned().collect();
        self.laid.awaited = awaited;
        self.laid.halves = Some(halves);
        let high = self.room.y - AIR;
        let mut stands: Option<(bool, PairPlace)> = None;
        for before in self.breadth.ways() {
            self.laid.before = *before;
            let place = model::pair_in(self.plan_both(cx)?, high);
            let better =
                |(_, other): &(bool, PairPlace)| other.size.y > high && place.size.y < other.size.y;
            if stands.as_ref().is_none_or(better) {
                stands = Some((*before, place));
            }
        }
        let (before, place) = stands?;
        self.laid.before = before;
        let around = SheetPlace {
            name: place.name,
            foot: place.foot.clone(),
            size: place.size,
            ..SheetPlace::default()
        };
        self.laid.halves.as_mut()?.place = place;
        Some(around)
    }

    /// The picture of a thing as shops show it, from what the engine knows of
    /// it or from the first page that sells it. One on its way has its place.
    fn in_shops(&self, sheet: &Sheet) -> Option<zephium_search::Picture> {
        let pages = sheet.wares.iter().chain(&sheet.pages);
        let sold = pages.filter(|page| page.price.is_some() && !page.is_story);
        let mut pictures = sold.filter_map(|page| page.picture.as_ref());
        pictures
            .find(|picture| !self.reads.is_lost(&picture.url))
            .cloned()
    }

    /// Where its two columns are.
    fn columns(&self) -> model::Halves {
        self.breadth.halves(self.laid.before)
    }

    fn plan_both(&self, cx: &App) -> Option<PairPlan> {
        let (one, still) = (Scale(1.), Shelf::default());
        let halves = self.laid.halves.as_ref()?;
        let wide = self.columns().wide;
        let head = |i| {
            self.half_head(i, still, one)
                .map_or(0., |head| head.height(wide, cx))
        };
        let words = |i| {
            self.half_words(i, one)
                .map_or(0., |told| told.height(wide, cx))
        };
        let large = |i: usize| {
            let sheet = self.half(i);
            let is_large = |n: &&usize| {
                let shot = sheet.and_then(|sheet| sheet.shots.get(**n));
                shot.is_some_and(|shot| !shot.is_small())
            };
            halves.shots[i].iter().take_while(is_large).count()
        };
        let shapes = |i: usize| halves.order[i].iter().map(|(_, shape)| *shape).collect();
        let high = |row: usize| {
            let value = |i| self.held(row, i, still, one);
            let values = [value(0), value(1)].into_iter().flatten();
            values.map(|held| held.height(cx)).fold(0., f32::max)
        };
        Some(PairPlan {
            breadth: self.breadth,
            before: self.laid.before,
            low: 0.,
            name: self
                .names(still, one)
                .map_or(0., |head| head.height(self.columns().names, cx)),
            heads: [head(0), head(1)],
            shots: [shapes(0), shapes(1)],
            large: [large(0), large(1)],
            sold: halves.sold.iter().any(Option::is_some),
            awaited: self.laid.awaited,
            rows: (0..halves.rows()).map(high).collect(),
            names: vec![HeldName::height(); halves.rows()],
            words: [words(0), words(1)],
            foot: self
                .laid
                .below
                .iter()
                .map(|below| self.foot(*below, still, one).width(cx))
                .collect(),
        })
    }

    /// What folds both away.
    pub(super) fn names(&self, shelf: Shelf, scale: Scale) -> Option<Head> {
        let mut head = self.bare_head(shelf, scale)?;
        head.name = "Compared".into();
        head.wide = self.columns().names;
        Some(head)
    }

    fn half_head(&self, i: usize, shelf: Shelf, scale: Scale) -> Option<Head> {
        let both = self.both()?;
        let mut head = Head {
            name: both[i].thing(),
            grand: true,
            next: both[1 - i].thing(),
            time: SharedString::default(),
            wide: self.columns().wide,
            leads: true,
            ..self.bare_head(shelf, scale)?
        };
        let Some(sheet) = self.half(i) else {
            head.state = self.state().into();
            return Some(head);
        };
        head.icon = self.own_icon(sheet);
        head.about = without_length(sheet.about.as_deref().unwrap_or_default()).into();
        let halves = self.laid.halves.as_ref();
        if let Some(price) = halves.and_then(|halves| halves.pair.prices[i].as_deref()) {
            let price = format!("From {}", regional(price));
            head.about = match head.about.is_empty() {
                true => price.into(),
                false => format!("{} · {price}", head.about).into(),
            };
        }
        let said = sheet.said.as_ref().filter(|said| !said.said.is_empty());
        if let Some(said) = said {
            head.said = Some((said.asked.clone().into(), said.said.clone().into()));
            head.about = said.note.clone().into();
            head.grand = false;
        }
        Some(head)
    }

    fn half_words(&self, i: usize, scale: Scale) -> Option<Told> {
        let words = self.half(i)?.words.clone()?;
        Some(Told {
            words: words.into(),
            whose: None,
            grand: false,
            wide: self.columns().wide,
            shelf: Shelf::default(),
            scale,
        })
    }

    /// What a row says of one of them.
    fn held(&self, row: usize, i: usize, shelf: Shelf, scale: Scale) -> Option<Held> {
        let halves = self.laid.halves.as_ref()?;
        let wide = self.columns().wide;
        let pair = &halves.pair;
        let Some(differs) = pair.rows.get(row) else {
            let (_, value) = pair.both.get(row - pair.rows.len())?;
            return Some(Held {
                value: match i {
                    0 => regional(value).into(),
                    _ => "The same".into(),
                },
                amount: false,
                share: None,
                same: i > 0,
                whose: None,
                wide,
                shelf,
                scale,
            });
        };
        let told = &differs.values[i];
        Some(Held {
            value: regional(&told.value).into(),
            amount: differs.amounts,
            share: differs.share.map(|share| share[i]),
            same: false,
            // The name of the row is that of the site where it is of one.
            whose: told
                .whose
                .as_ref()
                .zip(told.of.as_ref())
                .map(|(name, url)| Whose {
                    name: name.clone().into(),
                    icon: self.site_icon(url, None),
                }),
            wide,
            shelf,
            scale,
        })
    }

    /// The page that says it.
    pub(super) fn held_page(&self, row: usize, i: usize) -> Option<(CardId, &Url, SharedString)> {
        let halves = self.laid.halves.as_ref()?;
        let held = halves.pair.rows.get(row)?;
        let card = self.both()?[i].card()?;
        Some((card, held.values[i].of.as_ref()?, held.name.clone().into()))
    }

    pub(super) fn name_both(&self) -> Vec<(Spot, u64, Rect)> {
        let (Some(halves), Some(both)) = (&self.laid.halves, self.both()) else {
            return Vec::new();
        };
        let place = &halves.place;
        // Each comes out of its own line, and goes back there.
        let keys = both.map(place::row_key);
        let mut out = vec![(Spot::Name, key("both") ^ keys[0] ^ keys[1], place.name)];
        out.extend((0..2).map(|i| (Spot::Half(i), keys[i], place.sides[i])));
        for (row, (_, _, values)) in place.rows.iter().enumerate() {
            for (i, at) in values.iter().enumerate() {
                if let Some((_, url, name)) = self.held_page(row, i) {
                    let id = keys[i] ^ key(url.as_str()).rotate_left(9) ^ key(&name);
                    out.push((Spot::Held(row, i), id, *at));
                }
            }
        }
        out
    }

    /// One of the two with its pictures, or a value that leads to its page.
    pub(super) fn half_face(
        &self,
        spot: Spot,
        shelf: Shelf,
        scale: Scale,
        look: &Look,
    ) -> Option<(AnyElement, SharedString)> {
        let tuned = |icon| self.icons.tune(icon, look.is_dark());
        let i = match spot {
            Spot::Name => {
                let head = self.names(shelf, scale)?;
                let [one, other] = self.both()?.map(Row::thing);
                let name = format!("{one} and {other}");
                return Some((head.into_any_element(), name.into()));
            }
            Spot::Held(row, i) => {
                let mut held = self.held(row, i, shelf, scale)?;
                if let Some(whose) = &mut held.whose {
                    whose.icon = whose.icon.take().map(tuned);
                }
                let (_, _, name) = self.held_page(row, i)?;
                let name = format!("{name}, {}", held.value);
                return Some((held.into_any_element(), name.into()));
            }
            Spot::Half(i) => i,
            _ => return None,
        };
        let mut head = self.half_head(i, shelf, scale)?;
        head.icon = head.icon.map(tuned);
        let name = head.name.clone();
        let halves = self.laid.halves.as_ref()?;
        let (place, side) = (&halves.place, halves.place.sides[i]);
        let sheet = self.half(i);
        let large = halves.shots[i].iter();
        let large = large.map(|n| sheet?.shots.get(*n).map(|shot| &shot.picture));
        let sold = halves.sold[i].iter().map(Some);
        let shots = large.chain(sold).zip(&place.shots[i]);
        let shots = shots.filter_map(|(picture, at)| {
            let at = at.translated(Point::default() - side.origin);
            let pane = Pane {
                still: self.picture(Some(picture?)),
                corner: radius::groove(),
                scale,
            };
            let there = div()
                .absolute()
                .left(px(at.origin.x * scale.0))
                .top(px(at.origin.y * scale.0))
                .w(px(at.size.x * scale.0))
                .h(px(at.size.y * scale.0));
            Some(there.child(pane))
        });
        let head_high = place.heads[i].size.y;
        let face = div()
            .relative()
            .size_full()
            .child(div().h(px(head_high * scale.0)).child(head))
            .children(shots)
            .when(shelf.focused, |el| {
                el.child(zephium_ui::material::focus_ring(
                    scale.of(radius::groove()),
                    look,
                ))
            });
        Some((face.into_any_element(), name))
    }

    /// What stands there and leads nowhere.
    pub(super) fn both_things(&self, scale: Scale) -> Vec<(Rect, AnyElement)> {
        let Some(halves) = &self.laid.halves else {
            return Vec::new();
        };
        let mut out = Vec::new();
        let all = self.columns();
        let names = halves.pair.rows.iter().map(|row| &row.name);
        let names = names.chain(halves.pair.both.iter().map(|(name, _)| name));
        for ((row, name), (whole, _, values)) in names.enumerate().zip(&halves.place.rows) {
            let name = HeldName {
                name: name.clone().into(),
                wide: all.names,
                over: !all.before,
                scale,
            };
            out.push((*whole, name.into_any_element()));
            for (i, at) in values.iter().enumerate() {
                if self.held_page(row, i).is_none()
                    && let Some(held) = self.held(row, i, Shelf::default(), scale)
                {
                    out.push((*at, held.into_any_element()));
                }
            }
        }
        for (i, at) in halves.place.words.iter().enumerate() {
            if let Some(told) = self.half_words(i, scale) {
                out.push((*at, told.into_any_element()));
            }
        }
        out
    }

    /// Holds on to the pictures that are drawn.
    pub(super) fn hold_both(&mut self) {
        let Some(halves) = &self.laid.halves else {
            return;
        };
        let shots = halves.order.iter().flatten().map(|(url, _)| url.clone());
        let shots: Vec<Url> = shots.collect();
        // What each shows alone is there when it is looked at alone.
        let sheets = [0, 1].map(|i| self.half(i).cloned());
        let sheets = sheets.iter().flatten();
        for url in sheets.flat_map(|sheet| small(sheet)).chain(&shots) {
            self.reads.show(url);
        }
    }
}

#[test]
fn neither_side_has_a_hole_where_the_other_has_a_picture() {
    let picture = |id: &str| zephium_search::Picture {
        url: Url::parse(&format!("https://pictures.test/{id}")).unwrap(),
        width: None,
        height: None,
        shape: None,
    };
    let shot = |id: &str| (picture(id).url, 1.);
    let mut halves = Halves {
        shots: [vec![0, 1, 2], vec![0]],
        order: [vec![shot("a"), shot("b"), shot("c")], vec![shot("d")]],
        ..Halves::default()
    };
    halves.level([Some(picture("sold")), None]);
    assert_eq!(halves.shots, [vec![0], vec![0]]);
    assert_eq!(halves.order[0].len(), 1);
    assert!(halves.sold.iter().all(Option::is_none));

    halves.shots[1].clear();
    halves.level([Some(picture("one")), Some(picture("other"))]);
    assert!(halves.shots.iter().all(Vec::is_empty));
    assert!(halves.sold.iter().all(Option::is_some));

    halves.level([Some(picture("one")), None]);
    assert!(halves.sold.iter().all(Option::is_none));
}
