//! A long conversation as rows, of which only those in sight are laid out.

use gpui::{list, Bounds, FollowMode, ListAlignment, ListState, Pixels};

/// The rows of a conversation. The newest stay in view for as long as one
/// reads at the foot, and whoever goes up reads there in peace.
pub(in crate::shell) struct Rows<K> {
    keys: Vec<K>,
    list: ListState,
}

impl<K: Copy + PartialEq> Rows<K> {
    pub fn new(beyond: Pixels) -> Self {
        let list = ListState::new(0, ListAlignment::Top, beyond);
        list.set_follow_mode(FollowMode::Tail);
        Self { keys: vec![], list }
    }

    /// What there is now. Rows that stayed keep their place.
    pub fn set(&mut self, keys: Vec<K>) {
        let (old, new) = (self.keys.len(), keys.len());
        let same = |(a, b): &(&K, &K)| a == b;
        let head = self.keys.iter().zip(&keys).take_while(same).count();
        let most = old.min(new) - head;
        let tail = (self.keys.iter().rev().zip(keys.iter().rev()).take(most))
            .take_while(same)
            .count();
        if head < old.max(new) - tail {
            self.list.splice(head..old - tail, new - tail - head);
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

    /// What was just said is seen, wherever one was reading.
    pub fn follow(&self) {
        self.list.set_follow_mode(FollowMode::Tail);
        self.list.scroll_to_end();
    }

    /// Something opens where one looks. It stays there.
    pub fn stay(&self) {
        self.list.pause_following_tail();
    }

    pub fn follows(&self) -> bool {
        self.list.is_following_tail()
    }

    /// How much of `reach` at the top something has gone out of sight over,
    /// and the rows that lie in it.
    pub fn upper(
        &self,
    ) -> impl Fn(Pixels) -> (Pixels, Vec<(usize, Bounds<Pixels>)>) + 'static + use<K> {
        let list = self.list.clone();
        move |reach| {
            let top = list.logical_scroll_top();
            let reach = match top.item_ix {
                0 => top.offset_in_item.clamp(gpui::px(0.), reach),
                _ => reach,
            };
            let end = list.viewport_bounds().origin.y + reach;
            let rows = (top.item_ix..list.item_count())
                .map_while(|n| Some((n, list.bounds_for_item(n)?)))
                .take_while(|(_, at)| at.origin.y < end);
            (reach, rows.collect())
        }
    }

    pub fn list(
        &self,
        row: impl FnMut(usize, &mut gpui::Window, &mut gpui::App) -> gpui::AnyElement + 'static,
    ) -> gpui::List {
        list(self.list.clone(), row)
    }
}
