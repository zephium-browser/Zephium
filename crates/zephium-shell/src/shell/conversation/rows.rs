//! A long conversation as rows, of which only those in sight are laid out.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Instant;

use gpui::{
    list, px, Bounds, FollowMode, IntoElement as _, ListAlignment, ListOffset, ListState, Pixels,
    Styled as _,
};
use zephium_ui::movement::Opening;

/// Of the place this much lies above what was just asked.
const HIGH: f32 = 0.34;
/// Before what comes after it reaches the foot it goes to the top.
const NEAR: f32 = 56.;

/// Where rows go out of sight, and those that do.
pub(in crate::shell) struct Ends {
    pub above: Pixels,
    pub below: Pixels,
    pub rows: Vec<(usize, Bounds<Pixels>)>,
}

/// What was asked last goes to its place and stays there, whatever is written
/// under it.
struct Seat {
    from: Option<Pixels>,
    high: f32,
    way: Opening,
}

/// The air above the first row and below the last, for a talk that stands at
/// the foot of its place.
struct Foot {
    air: Rc<Cell<Pixels>>,
    room: Rc<Cell<Pixels>>,
    seat: Option<Seat>,
    /// They moved it themselves.
    touched: Rc<Cell<bool>>,
}

/// The rows of a conversation. The newest stay in view for as long as one
/// reads at the foot, and whoever goes up reads there in peace.
pub(in crate::shell) struct Rows<K> {
    keys: Vec<K>,
    list: ListState,
    foot: Option<Foot>,
}

impl<K: Copy + PartialEq> Rows<K> {
    pub fn new(beyond: Pixels) -> Self {
        let list = ListState::new(0, ListAlignment::Top, beyond);
        list.set_follow_mode(FollowMode::Tail);
        Self {
            keys: vec![],
            list,
            foot: None,
        }
    }

    /// The same where the last stands at the foot, also while there are few.
    pub fn from_the_foot(beyond: Pixels) -> Self {
        let mut rows = Self::new(beyond);
        rows.list.splice(0..0, 2);
        let touched = Rc::new(Cell::new(false));
        let hears = touched.clone();
        rows.list.set_scroll_handler(move |_, _, _| hears.set(true));
        rows.foot = Some(Foot {
            air: Rc::default(),
            room: Rc::default(),
            seat: None,
            touched,
        });
        rows
    }

    fn lead(&self) -> usize {
        usize::from(self.foot.is_some())
    }

    /// What there is now. Rows that stayed keep their place.
    pub fn set(&mut self, keys: Vec<K>) {
        let (old, new, lead) = (self.keys.len(), keys.len(), self.lead());
        let same = |(a, b): &(&K, &K)| a == b;
        let head = self.keys.iter().zip(&keys).take_while(same).count();
        let most = old.min(new) - head;
        let tail = (self.keys.iter().rev().zip(keys.iter().rev()).take(most))
            .take_while(same)
            .count();
        if head < old.max(new) - tail {
            let gone = lead + head..lead + old - tail;
            self.list.splice(gone, new - tail - head);
        }
        self.keys = keys;
    }

    pub fn get(&self, n: usize) -> Option<K> {
        self.keys.get(n).copied()
    }

    /// The row before the `n`th.
    pub fn before(&self, n: usize) -> Option<K> {
        self.get(n.checked_sub(1)?)
    }

    /// Brings the first such row to the top.
    pub fn show(&mut self, is: impl Fn(&K) -> bool) {
        if let Some(n) = self.keys.iter().position(is) {
            self.rise();
            self.list.scroll_to(ListOffset {
                item_ix: n + self.lead(),
                offset_in_item: px(0.),
            });
        }
    }

    /// What was just said is seen, wherever one was reading.
    pub fn follow(&mut self) {
        self.rise();
        self.list.set_follow_mode(FollowMode::Tail);
        self.list.scroll_to_end();
    }

    /// Such rows are not as high as they were.
    pub fn again(&self, is: impl Fn(&K) -> bool) {
        for (n, _) in self.keys.iter().enumerate().filter(|(_, key)| is(key)) {
            let n = n + self.lead();
            self.list.remeasure_items(n..n + 1);
        }
    }

    /// Something opens where one looks. It stays there.
    pub fn stay(&self) {
        self.list.pause_following_tail();
    }

    /// Whether the last of them is seen to its end.
    pub fn at_foot(&self) -> bool {
        self.hidden() <= px(1.)
    }

    /// How much is out of sight under the foot.
    pub fn hidden(&self) -> Pixels {
        if self.keys.is_empty() || self.list.is_following_tail() {
            return px(0.);
        }
        let foot = self.list.viewport_bounds().bottom();
        match self.bounds(self.keys.len() - 1) {
            Some(last) => (last.bottom() - foot).max(px(0.)),
            None => Pixels::MAX,
        }
    }

    fn bounds(&self, n: usize) -> Option<Bounds<Pixels>> {
        self.list.bounds_for_item(n + self.lead())
    }

    /// Nothing is held at its place any more.
    fn rise(&mut self) {
        let Some(foot) = &mut self.foot else { return };
        if foot.seat.take().is_some() {
            foot.room.set(px(0.));
            let last = self.keys.len() + 1;
            self.list.remeasure_items(last..last + 1);
        }
    }

    /// What was just asked goes from the foot to where there is room under it.
    pub fn seat(&mut self) {
        if let Some(foot) = &mut self.foot {
            // Nothing that is written under it moves it.
            self.list.set_follow_mode(FollowMode::Normal);
            foot.touched.set(false);
            foot.seat = Some(Seat {
                from: None,
                high: HIGH,
                way: Opening::field(),
            });
        }
    }

    /// Moves on to `now`. `first` is the row what was asked last begins with,
    /// and `comes` whether anything of it may still change. Whether another
    /// frame is needed.
    pub fn step(
        &mut self,
        now: Instant,
        first: impl Fn(&K) -> bool,
        (comes, reduce): (bool, bool),
    ) -> bool {
        let place = self.list.viewport_bounds();
        let high = place.size.height;
        let head = self.keys.iter().position(&first);
        let at = |n: Option<usize>| self.bounds(n?);
        let (head, tail) = (at(head), at(self.keys.len().checked_sub(1)));
        let top = head.map(|head| head.top() - place.top());
        let long = head
            .zip(tail)
            .map(|(head, tail)| tail.bottom() - head.top());
        let begins = self.bounds(0).map(|first| first.top() - place.top());
        let last = self.keys.len() + 1;
        let Some(foot) = &mut self.foot else {
            return false;
        };
        if high <= px(0.) {
            return false;
        }
        let set = |cell: &Cell<Pixels>, to: Pixels, n: usize| {
            let by = to - cell.get();
            if f32::from(by.abs()) <= 0.5 {
                return false;
            }
            cell.set(to);
            // The air grows above what is seen, not into it.
            let top = self.list.logical_scroll_top();
            if n == 0 && top.item_ix == 0 && !self.list.is_following_tail() {
                self.list.scroll_to(ListOffset {
                    item_ix: 0,
                    offset_in_item: (top.offset_in_item + by).max(px(0.)),
                });
            }
            self.list.remeasure_items(n..n + 1);
            true
        };
        // So much air that whatever opens or closes, the last one stays where
        // it is. Once all of it lies still there is no more than is needed.
        let still = |foot: &Foot| {
            let need = begins.unwrap_or_default().max(px(0.));
            set(&foot.air, need, 0)
        };
        if head.is_none() && !self.keys.iter().any(&first) {
            foot.seat = None;
        }
        let Some(seat) = &mut foot.seat else {
            return match comes {
                true => {
                    set(&foot.air, high, 0);
                    false
                }
                false => still(foot),
            };
        };
        let full = seat.high <= 0.;
        let near = |long: Pixels| long > high * (1. - seat.high) - px(NEAR);
        if !full && !foot.touched.get() && long.is_some_and(near) {
            (seat.high, seat.from, seat.way) = (0., None, Opening::field());
        }
        let goes = seat.from.is_none() || seat.way.moving();
        if goes && !foot.touched.get() {
            if let Some(top) = top {
                let from = *seat.from.get_or_insert_with(|| {
                    seat.way.turn(true, reduce);
                    top
                });
                seat.way.step(now);
                let to = high * seat.high;
                let at = from + (to - from) * seat.way.part();
                let by = (top - at).round();
                if by != px(0.) {
                    self.list.scroll_by(by);
                }
            }
            set(&foot.air, high, 0);
            set(&foot.room, high, last);
            return true;
        }
        if comes {
            set(&foot.room, high, last);
            return false;
        }
        let room = long.map(|long| (high * (1. - seat.high) - long).max(px(0.)));
        room.is_some_and(|room| set(&foot.room, room, last)) | still(foot)
    }

    /// What goes out of sight in the outermost `reach` at both ends, and the
    /// rows that lie in it.
    pub fn ends(&self) -> impl Fn(Pixels) -> Ends + 'static + use<K> {
        let (list, lead, many) = (self.list.clone(), self.lead(), self.keys.len());
        move |reach| {
            let none = Ends {
                above: px(0.),
                below: px(0.),
                rows: vec![],
            };
            if many == 0 {
                return none;
            }
            let place = list.viewport_bounds();
            let above = match list.bounds_for_item(lead) {
                Some(first) => (place.top() - first.top()).clamp(px(0.), reach),
                None => reach,
            };
            let below = match list.bounds_for_item(lead + many - 1) {
                Some(last) => (last.bottom() - place.bottom()).clamp(px(0.), reach),
                None => reach,
            };
            let (from, to) = (place.top() + above, place.bottom() - below);
            let begins = list.logical_scroll_top().item_ix.max(lead);
            let rows = (begins..lead + many)
                .map_while(|n| Some((n - lead, list.bounds_for_item(n)?)))
                .take_while(|(_, at)| at.top() < place.bottom())
                .filter(|(_, at)| at.top() < from || at.bottom() > to);
            Ends {
                above,
                below,
                rows: rows.collect(),
            }
        }
    }

    pub fn list(
        &self,
        mut row: impl FnMut(usize, &mut gpui::Window, &mut gpui::App) -> gpui::AnyElement + 'static,
    ) -> gpui::List {
        let foot = self.foot.as_ref();
        let ends = foot.map(|foot| (foot.air.clone(), foot.room.clone()));
        let last = self.keys.len() + 1;
        list(self.list.clone(), move |n, window, cx| {
            let Some((air, room)) = &ends else {
                return row(n, window, cx);
            };
            let empty = |high: Pixels| gpui::div().w_full().h(high).into_any_element();
            match n {
                0 => empty(air.get()),
                n if n == last => empty(room.get()),
                n => row(n - 1, window, cx),
            }
        })
    }
}
