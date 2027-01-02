//! Closed pages use the workspace undo log. Keep a short, window-local list of
//! visited addresses for Back and Forward when the native view has gone away.
use super::{Place, Shell};
use crate::model::{Ask, CardId, CardKind, Revision};
use gpui::{Context, KeyDownEvent, Window};
use std::collections::{HashSet, VecDeque};

#[derive(Default)]
pub(super) struct Navigation {
    pub closing: HashSet<CardId>,
    reopening: HashSet<(CardId, Revision)>,
    trails: VecDeque<(CardId, Trail)>,
}

#[derive(Default)]
struct Trail {
    entries: VecDeque<String>,
    index: usize,
    restored: bool,
    pending: Option<usize>,
}
impl Trail {
    fn visit(&mut self, url: &str) {
        if let Some(i) = self.pending.take()
            && self.entries.get(i).is_some_and(|s| s == url)
        {
            self.index = i;
            return;
        }
        if self.entries.get(self.index).is_some_and(|s| s == url) {
            return;
        }
        self.entries.truncate(self.index + 1);
        if self.entries.len() == 32 {
            self.entries.pop_front();
        }
        self.entries.push_back(url.into());
        self.index = self.entries.len() - 1;
    }
    fn next(&self, forward: bool) -> Option<usize> {
        let index = self.pending.unwrap_or(self.index);
        let to = if forward {
            index + 1
        } else {
            index.checked_sub(1)?
        };
        (to < self.entries.len()).then_some(to)
    }
}

impl Shell {
    pub(super) fn follow_history(&mut self, old: &zephium_host::contract::Frame) {
        if self.store.link.private {
            return;
        }
        let trails = &mut self.navigation.trails;
        for (&id, page) in &self.store.state.pages.cards {
            if page.loading
                || page.url == "about:blank"
                || old
                    .pages
                    .cards
                    .get(&id)
                    .is_some_and(|p| !p.loading && !p.failed && !p.gone && p.url == page.url)
                || page.gone
                || page.failed
                || page.url.len() > 4096
                || self.store.state.canvas.bindings.anonymous.contains(&id)
                || !zephium_core::navigation::is_allowed_str(&page.url)
            {
                continue;
            }
            let mut trail = trails
                .iter()
                .position(|(key, _)| *key == id)
                .and_then(|i| trails.remove(i))
                .map(|(_, t)| t)
                .unwrap_or_default();
            trail.visit(&page.url);
            trails.push_front((id, trail));
            trails.truncate(64);
        }
    }

    pub(super) fn can_travel(&self, id: CardId, forward: bool, native: bool) -> bool {
        self.navigation
            .trails
            .iter()
            .find(|(key, t)| *key == id && t.restored)
            .map_or(native, |(_, t)| t.next(forward).is_some())
    }
    /// Whether this page has one it came from.
    pub(super) fn goes_back(&self, id: CardId) -> bool {
        self.can_travel(id, false, self.page_state(id).is_some_and(|page| page.back))
    }
    /// The page that is open, or the one that is used on the canvas.
    pub(super) fn page_at_hand(&self) -> Option<CardId> {
        let used = || {
            self.board
                .borrow()
                .in_use
                .filter(|_| self.place == Place::Canvas)
        };
        self.open_page_id().or_else(used)
    }
    pub(super) fn travel(&mut self, id: CardId, forward: bool) {
        let mut pages = self.pages.borrow_mut();
        if let Some((_, trail)) = self
            .navigation
            .trails
            .iter_mut()
            .find(|(key, _)| *key == id)
        {
            let next = trail.next(forward);
            if trail.restored {
                if let Some(i) = next
                    && pages.navigate(id, &trail.entries[i])
                {
                    trail.pending = Some(i)
                }
                return;
            }
            trail.pending = next;
        }
        if forward {
            pages.forward(id)
        } else {
            pages.back(id)
        }
    }

    pub(super) fn reopen(
        &mut self,
        choice: Option<(CardId, Revision)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.store.link.private {
            return;
        }
        let next = self
            .store
            .state
            .canvas
            .closed
            .iter()
            .map(|page| (page.card, page.revision))
            .find(|key| {
                choice.is_none_or(|c| c == *key) && !self.navigation.reopening.contains(key)
            });
        let Some((id, r)) = next else {
            return self.notice("No recently closed pages here", cx);
        };
        self.navigation.reopening.insert((id, r));
        self.field.close(window, cx);
        self.then(Ask::Reopen(id, r), move |s, done, w, cx| {
            s.navigation.reopening.remove(&(id, r));
            if done.is_some() && s.card(id).is_some() {
                if let Some((_, trail)) = s.navigation.trails.iter_mut().find(|(key, _)| *key == id)
                {
                    trail.restored = true;
                    trail.pending = None;
                }
                s.open_card(id, w, cx);
            }
        });
        cx.notify();
    }

    fn ordered_pages(&self) -> impl Iterator<Item = CardId> + '_ {
        let c = &self.store.state.canvas;
        c.outline
            .iter()
            .copied()
            .filter(|id| c.bindings.pages.contains(id) && !self.navigation.closing.contains(id))
    }
    pub(super) fn page_neighbours(&self, id: CardId, below: bool) -> Vec<CardId> {
        let list: Vec<_> = self.ordered_pages().collect();
        let Some(i) = list.iter().position(|key| *key == id) else {
            return vec![];
        };
        list.into_iter()
            .skip(if below { i + 1 } else { 0 })
            .filter(|key| *key != id)
            .collect()
    }
    pub(super) fn step_page(&mut self, next: bool, w: &mut Window, cx: &mut Context<Self>) {
        let ids: Vec<_> = self.ordered_pages().collect();
        if ids.is_empty() {
            return;
        }
        let i = ids.iter().position(|id| Some(*id) == self.front_card());
        let index = if next {
            i.map_or(0, |i| (i + 1) % ids.len())
        } else {
            (i.unwrap_or(0) + ids.len() - 1) % ids.len()
        };
        self.open_card(ids[index], w, cx);
    }
    pub(super) fn successor(&self, ids: &[CardId]) -> Option<CardId> {
        let current = self.front_card()?;
        if !matches!(self.card(current)?.kind, CardKind::Page(_)) {
            return None;
        }
        self.recent
            .iter()
            .copied()
            .find(|id| {
                !ids.contains(id)
                    && !self.navigation.closing.contains(id)
                    && self.store.state.canvas.bindings.pages.contains(id)
                    && (self.local_pdf(*id)
                        || !self.store.state.canvas.bindings.anonymous.contains(id))
            })
            .or_else(|| {
                self.ordered_pages().find(|id| {
                    !ids.contains(id)
                        && (self.local_pdf(*id)
                            || !self.store.state.canvas.bindings.anonymous.contains(id))
                })
            })
    }
    pub(super) fn closing_pages(&mut self, ids: &[CardId], w: &mut Window, cx: &mut Context<Self>) {
        self.navigation.closing.extend(ids);
        self.pages.borrow_mut().save_closing(ids);
        if self.switcher.is_none()
            && self.front.beside.is_none()
            && matches!(self.place,Place::Open(id)|Place::Opening(id) if ids.contains(&id))
            && let Some(next) = self.successor(ids)
        {
            self.show_page(next, w, cx);
        }
    }
    pub(super) fn close_highlight(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(at) = self.switcher else { return };
        let list = self.recent_list();
        if let Some(&id) = list.get(at)
            && matches!(self.card(id).map(|c| &c.kind), Some(CardKind::Page(_)))
        {
            self.remove(vec![id], w, cx);
            self.switcher = list.len().checked_sub(2).map(|last| last.min(at));
        }
    }
    pub(super) fn switch_key(
        &mut self,
        event: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        match event.keystroke.key.as_str() {
            "up" | "left" => self.cycle_recent(-1, w, cx),
            "down" | "right" => self.cycle_recent(1, w, cx),
            "enter" => self.commit_switcher(w, cx),
            "w" if event.keystroke.modifiers.control => self.close_highlight(w, cx),
            _ => return false,
        }
        true
    }
}
