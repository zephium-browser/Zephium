//! Two searches held against each other: both stand in one place, each in a
//! column of its own, with what is known of both in rows across them. They
//! stay together until they are taken apart. Folded they are one line, and
//! each can be looked at alone and gone back from.

use super::place::{Below, AIR};
use super::*;
use gpui::prelude::FluentBuilder as _;
use gpui::{div, px, AnyElement, App, IntoElement as _, ParentElement as _, Styled as _};
use url::Url;
use zephium_canvas::model::search::{self as model, PairPlace, PairPlan, SheetPlace};
use zephium_host::cards::runs::regional;
use zephium_search::{without_length, Pair, Request};
use zephium_ui::parts::found::{Head, Held, HeldName, Pane, Scale, Shelf, Told, Whose};
use zephium_ui::tokens::{radius, Look};

/// The most pictures of each. In half the width more are too small to see.
const SHOTS: usize = 4;

/// The search the open one stands beside.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::shell) struct With {
    pub card: CardId,
    /// It is the one at the left.
    pub first: bool,
}

/// Two searches were put beside each other, or taken apart.
pub struct Paired(pub [CardId; 2], pub bool);
impl EventEmitter<Paired> for SearchLayer {}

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

/// Every picture a sheet may show.
fn pictures(sheet: &Sheet) -> HashSet<Url> {
    let shots = sheet.shots.iter().map(|s| &s.picture.url);
    small(sheet).chain(shots).cloned().collect()
}

impl SearchLayer {
    /// The two that stand beside each other now, from the left.
    pub(super) fn both(&self) -> Option<[&Row; 2]> {
        let now = self.now.as_ref()?;
        let with = now.with?;
        let other = self.trail.get(self.other_at()?)?;
        Some(match with.first {
            true => [other, &now.row],
            false => [&now.row, other],
        })
    }

    #[cfg(feature = "check-app")]
    pub(in crate::shell) fn is_pair(&self) -> bool {
        self.both().is_some()
    }

    /// Where the other one is in the trail.
    pub(super) fn other_at(&self) -> Option<usize> {
        let with = self.now.as_ref()?.with?;
        let mut trail = self.trail.iter();
        trail.position(|row| row.cards.contains(&with.card))
    }

    /// Which of the two is the open search.
    fn open_half(&self) -> Option<usize> {
        let with = self.now.as_ref()?.with?;
        Some(usize::from(with.first))
    }

    /// What was found for each. The one that is looked for has nothing yet.
    fn half(&self, i: usize) -> Option<&Arc<Sheet>> {
        match self.open_half()? == i {
            true => self.sheet(),
            false => Some(&self.both()?[i].sheet),
        }
    }

    /// The one a search is held against, whether they are looked at or not.
    pub(super) fn partner(&self, card: Option<CardId>) -> Option<With> {
        let card = card?;
        let pair = self.pairs.iter().rev().find(|pair| {
            let is_here = |card: &CardId| self.has(*card);
            pair.contains(&card) && pair.iter().all(is_here)
        })?;
        let first = pair[1] == card;
        Some(With {
            card: pair[usize::from(!first)],
            first,
        })
    }

    /// Which of the trail is told of in the same line, where the later one of
    /// two lies.
    pub(super) fn twin(&self, i: usize) -> Option<usize> {
        let with = self.partner(self.trail.get(i)?.card())?;
        let mut trail = self.trail.iter();
        trail.position(|row| row.cards.contains(&with.card))
    }

    /// Whether something else tells of this one of the trail.
    pub(super) fn is_told_of(&self, i: usize) -> bool {
        self.other_at() == Some(i) || self.twin(i).is_some_and(|twin| twin > i)
    }

    /// The names of two that share a line.
    pub(super) fn names_of(&self, i: usize, twin: usize) -> Option<String> {
        let first = self.partner(self.trail.get(i)?.card())?.first;
        let (one, other) = if first { (twin, i) } else { (i, twin) };
        let name = |i: usize| self.trail.get(i).map(Row::thing);
        Some(format!("{} and {}", name(one)?, name(other)?))
    }

    /// Whether a search can stand beside the open one.
    pub(super) fn compares(&self, card: CardId) -> bool {
        let Some(now) = self.now.as_ref().filter(|now| !now.run) else {
            return false;
        };
        let row = self.trail.iter().find(|row| row.cards.contains(&card));
        now.row.card().is_some()
            && now.row.sheet.compares()
            && row.is_some_and(|row| row.sheet.compares())
    }

    /// The open one can stand beside another.
    pub(super) fn can_compare(&self) -> bool {
        self.now.as_ref().is_some_and(|now| {
            let is_there = now.shown.is_some() && now.row.card().is_some();
            is_there && !now.run && now.row.sheet.compares()
        })
    }

    /// The searches here the open one can stand beside, the last one first.
    pub(in crate::shell) fn comparable(&self) -> Vec<(CardId, SharedString, SharedString)> {
        let rows = self.trail.iter().rev();
        let rows = rows.filter_map(|row| {
            let card = row.card()?;
            let about = row.sheet.about.clone().unwrap_or_default();
            let is_like = self.compares(card);
            is_like.then(|| (card, row.name(), about.into()))
        });
        rows.collect()
    }

    /// Puts the search with `card` at the right of the open one.
    pub(in crate::shell) fn compare(&mut self, card: CardId, cx: &mut Context<Self>) {
        let Some(open) = self.card().filter(|_| self.compares(card)) else {
            return;
        };
        if self
            .partner(Some(open))
            .is_some_and(|with| with.card == card)
        {
            self.stand_beside(cx);
            return;
        }
        let before = self.here();
        self.tie([open, card], true, cx);
        self.stand_with(Some(With { card, first: false }), cx);
        self.lay_from(before, cx);
        self.wait_for_shapes(cx);
        if let Some(bounds) = self.first_view() {
            cx.emit(Reveal(bounds));
        }
    }

    /// What was asked for the search this one stands beside.
    pub(in crate::shell) fn asked_beside(&self) -> Option<&Request> {
        let row = self.trail.get(self.other_at()?)?;
        Some(row.subject.as_ref()?.request())
    }

    /// The next search comes to the right of the open one.
    pub(in crate::shell) fn compare_next(&mut self) {
        self.next_to = self.card().filter(|_| self.can_compare());
    }

    /// A search has begun. The one it is for stays beside it.
    pub(super) fn join_next(&mut self, cx: &mut Context<Self>) {
        let with = self.next_to.take().map(|card| With { card, first: true });
        self.stand_with(with, cx);
    }

    /// Both stand beside each other from now on, with their pictures.
    pub(super) fn stand_with(&mut self, with: Option<With>, cx: &mut Context<Self>) {
        let Some(now) = &mut self.now else { return };
        now.with = with;
        now.alone = false;
        self.picked.clear();
        self.over = None;
        self.cursor = None;
        let Some(other) = self.other_at() else {
            if let Some(now) = &mut self.now {
                now.with = None;
            }
            return;
        };
        let (cards, subject) = {
            let row = &self.trail[other];
            (row.cards.clone(), row.subject.clone())
        };
        for card in cards {
            self.reads.restore(card);
        }
        if let Some(subject) = subject {
            self.reads.only_captured(&subject);
        }
        self.ask_for_pictures(cx);
    }

    /// What was looked for is there. It is held against the other one from
    /// now on, or stands alone where it is nothing that can be.
    pub(super) fn meet(&mut self, ended: bool, cx: &mut Context<Self>) {
        let Some(now) = &mut self.now else { return };
        let Some(with) = now.with else { return };
        if now.row.sheet.compares() {
            let card = now.row.card();
            if let Some(card) = card {
                let pair = if with.first {
                    [with.card, card]
                } else {
                    [card, with.card]
                };
                self.tie(pair, true, cx);
            }
        } else if ended && now.found() {
            now.with = None;
            cx.emit(Unlike);
        }
    }

    /// An answer stands beside one other, so it leaves the one before.
    fn tie(&mut self, pair: [CardId; 2], on: bool, cx: &mut Context<Self>) {
        if on && self.pairs.contains(&pair) {
            return;
        }
        let is_of = |old: &[CardId; 2]| old.iter().any(|card| pair.contains(card));
        let old: Vec<_> = self.pairs.extract_if(.., |old| is_of(old)).collect();
        for old in old {
            self.tied.push((old, false));
            cx.emit(Paired(old, false));
        }
        if on {
            self.pairs.push(pair);
            self.tied.push((pair, true));
            cx.emit(Paired(pair, true));
        }
    }

    /// The pairs as the workspace has them. What it does not know yet stays
    /// as it is here. True if anything is new.
    pub(super) fn set_pairs(&mut self, mut pairs: Vec<[CardId; 2]>) -> bool {
        self.tied.retain(|(pair, on)| pairs.contains(pair) != *on);
        for (pair, on) in &self.tied {
            match on {
                true => pairs.push(*pair),
                false => pairs.retain(|there| there != pair),
            }
        }
        let new = pairs != self.pairs;
        self.pairs = pairs;
        new
    }

    /// One of the two alone, with all that was found for it.
    pub(in crate::shell) fn look_at(&mut self, i: usize, cx: &mut Context<Self>) {
        let Some(open) = self.open_half() else { return };
        let before = self.here();
        if open == i {
            self.leave_other(cx);
            if let Some(now) = &mut self.now {
                now.with = None;
            }
            self.arrive(cx);
        } else {
            let Some(other) = self.other_at() else { return };
            let card = self.trail[other].card();
            self.fold_now(cx);
            let at = self.trail.iter().position(|row| row.card() == card);
            let Some(at) = at else { return };
            let row = self.trail.remove(at);
            self.open(row, cx);
            cx.emit(Reopened(card));
        }
        let is_pair = self.partner(self.card()).is_some();
        if let Some(now) = &mut self.now {
            now.alone = is_pair;
        }
        self.over = None;
        self.cursor = None;
        self.lay_from(before, cx);
        if let Some(bounds) = self.first_view() {
            cx.emit(Reveal(bounds));
        }
    }

    /// Back to where both stand. False where it was not left.
    pub(in crate::shell) fn back_to_both(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.now.as_ref().is_some_and(|now| now.alone) {
            return false;
        }
        self.stand_beside(cx)
    }

    /// The open one with the one it is held against.
    pub(super) fn stand_beside(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(with) = self.partner(self.card()) else {
            return false;
        };
        let before = self.here();
        self.stand_with(Some(with), cx);
        self.lay_from(before, cx);
        self.wait_for_shapes(cx);
        if let Some(bounds) = self.first_view() {
            cx.emit(Reveal(bounds));
        }
        true
    }

    /// The two have nothing to do with each other any more.
    pub(super) fn take_apart(&mut self, cx: &mut Context<Self>) {
        let Some(cards) = self.both().map(|both| both.map(Row::card)) else {
            return;
        };
        if let [Some(one), Some(other)] = cards {
            self.tie([one, other], false, cx);
        }
        // The one at the left is what it began with.
        self.look_at(0, cx);
    }

    /// The pictures of the other one go with it.
    pub(super) fn leave_other(&mut self, cx: &mut Context<Self>) {
        let Some(at) = self.other_at() else { return };
        let row = &self.trail[at];
        let (card, mut own) = (row.card(), pictures(&row.sheet));
        if let Some(now) = &self.now {
            let kept = pictures(&now.row.sheet);
            own.retain(|url| !kept.contains(url));
        }
        if let Some(card) = card {
            self.reads.leave_own(card, &own, cx);
        }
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
