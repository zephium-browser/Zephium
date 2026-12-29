use crate::cards::runs::{NeedsPage, Update};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    sync::{Arc, Mutex},
};
use tokio::sync::{mpsc, watch};
use zephium_core::ids::ItemId;
use zephium_product::{
    self as p,
    workspace::{Error, Result},
    CardId, ResourceId, Scope,
};
#[derive(Clone, Default)]
pub struct Window {
    pub scope: Option<Scope>,
    pub cards: BTreeMap<CardId, p::Revision>,
    pub anonymous: HashSet<CardId>,
    pub pages: HashSet<CardId>,
}

#[derive(Default)]
pub(crate) struct State {
    pub(crate) window: Arc<Window>,
    pub(crate) active: bool,
    pub(crate) serial: u64,
    pub(crate) shown: HashMap<CardId, Page>,
    /// Cards whose page the window holds, also while it still loads.
    held: HashSet<CardId>,
    pub(crate) running: HashSet<ResourceId>,
    readers: HashMap<ItemId, usize>,
    /// Pages whose view died and were not loaded again.
    stopped: HashSet<CardId>,
    /// Cards whose picture shows what is no longer on the page.
    outdated: HashSet<CardId>,
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Page {
    pub(crate) item: ItemId,
    pub(crate) epoch: u64,
    pub(crate) serial: u64,
    pub(crate) anonymous: bool,
}
#[derive(Clone, Default)]
pub(crate) struct Presentation(pub(crate) Arc<Mutex<State>>, watch::Sender<()>);
pub(crate) struct ReadingPage(Presentation, ItemId);
impl Drop for ReadingPage {
    fn drop(&mut self) {
        let Presentation(state, _) = &self.0;
        if let Ok(mut s) = state.lock()
            && let Some(n) = s.readers.get_mut(&self.1)
        {
            *n -= 1;
            if *n == 0 {
                s.readers.remove(&self.1);
            }
        }
    }
}
impl Presentation {
    pub(crate) fn reading(&self, page: Page) -> Result<ReadingPage> {
        let mut s = self.0.lock().map_err(|_| Error::Stale)?;
        if !s.active || !s.shown.values().any(|p| *p == page) {
            return Err(Error::Stale);
        }
        *s.readers.entry(page.item).or_default() += 1;
        Ok(ReadingPage(self.clone(), page.item))
    }
    /// Revoke outstanding page offers before dispatching a fill. A reader
    /// already holding the page must finish before the person can fill it.
    pub(crate) fn begin_fill(&self, card: CardId, item: ItemId, epoch: u64) -> bool {
        let Ok(mut s) = self.0.lock() else {
            return false;
        };
        if !s.active
            || s.readers.contains_key(&item)
            || s.window.anonymous.contains(&card)
            || !s
                .shown
                .get(&card)
                .is_some_and(|p| !p.anonymous && p.item == item && p.epoch == epoch)
        {
            return false;
        }
        s.serial += 1;
        let serial = s.serial;
        if let Some(page) = s.shown.get_mut(&card) {
            page.serial = serial;
        }
        true
    }
    pub(crate) fn in_use(&self, item: ItemId) -> bool {
        self.0
            .lock()
            .map_or(true, |s| s.readers.contains_key(&item))
    }
    pub fn bind(&self, window: Arc<Window>) {
        if let Ok(mut s) = self.0.lock() {
            if s.window.scope != window.scope {
                s.shown.clear()
            }
            s.held.retain(|card| window.pages.contains(card));
            s.stopped.retain(|card| window.pages.contains(card));
            s.outdated.retain(|card| window.pages.contains(card));
            s.shown.retain(|card, p| {
                window.pages.contains(card) && window.anonymous.contains(card) == p.anonymous
            });
            s.window = window;
        }
        self.1.send_replace(());
    }
    pub(crate) fn source(&self, scope: Scope, card: CardId) -> Option<CardId> {
        let s = self.0.lock().ok()?;
        if !s.active || s.window.scope != Some(scope) || s.window.anonymous.contains(&card) {
            return None;
        }
        s.window.cards.contains_key(&card).then_some(card)
    }
    pub(crate) fn history_scope(&self, card: CardId) -> Option<Scope> {
        let s = self.0.lock().ok()?;
        (s.window.pages.contains(&card) && !s.window.anonymous.contains(&card))
            .then_some(s.window.scope)?
    }
    pub fn anonymous(&self, card: CardId) -> bool {
        self.0.lock().map_or(true, |s| {
            !s.window.pages.contains(&card) || s.window.anonymous.contains(&card)
        })
    }
    pub fn active(&self, active: bool) {
        if let Ok(mut s) = self.0.lock() {
            if !active {
                s.serial += 1;
                let serial = s.serial;
                for p in s.shown.values_mut() {
                    p.serial = serial
                }
            }
            s.active = active;
        }
        self.1.send_replace(());
    }
    pub fn close(&self) {
        self.bind(Arc::default());
        self.active(false)
    }
    pub fn hold(&self, card: CardId, held: bool) {
        if let Ok(mut s) = self.0.lock() {
            if held {
                s.held.insert(card);
            } else {
                s.held.remove(&card);
            }
        }
    }
    pub(crate) fn holds(&self, card: CardId) -> bool {
        self.0
            .lock()
            .is_ok_and(|s| s.active && s.held.contains(&card))
    }
    /// The page changed under its picture: the window takes a new one.
    pub(crate) fn outdate(&self, card: CardId) {
        if let Ok(mut s) = self.0.lock() {
            s.outdated.insert(card);
        }
    }
    pub(crate) fn outdated(&self) -> Vec<CardId> {
        self.0
            .lock()
            .map_or_else(|_| vec![], |s| s.outdated.iter().copied().collect())
    }
    pub(crate) fn pictured(&self, card: CardId) {
        if let Ok(mut s) = self.0.lock() {
            s.outdated.remove(&card);
        }
    }
    pub fn revoke(&self, item: ItemId) {
        if let Ok(mut s) = self.0.lock() {
            s.shown.retain(|_, p| p.item != item)
        }
        self.1.send_replace(());
    }
    pub fn stopped(&self, card: CardId) {
        if let Ok(mut s) = self.0.lock() {
            s.stopped.insert(card);
        }
        self.1.send_replace(());
    }
    /// Ends when the page's view has died: nothing more comes from it.
    pub(crate) async fn until_stopped(&self, card: CardId) {
        let mut shown = self.1.subscribe();
        while self.0.lock().is_ok_and(|s| !s.stopped.contains(&card)) {
            if shown.changed().await.is_err() {
                return std::future::pending().await;
            }
        }
    }
    pub fn touched(&self, item: ItemId) {
        if let Ok(mut s) = self.0.lock() {
            s.serial += 1;
            let serial = s.serial;
            for p in s.shown.values_mut().filter(|p| p.item == item) {
                p.serial = serial
            }
        }
    }
    pub fn present(&self, card: CardId, item: ItemId, epoch: u64, anonymous: bool) {
        if let Ok(mut s) = self.0.lock()
            && s.window.pages.contains(&card)
            && s.window.anonymous.contains(&card) == anonymous
        {
            s.serial += 1;
            let page = Page {
                item,
                epoch,
                serial: s.serial,
                anonymous,
            };
            s.stopped.remove(&card);
            s.shown.insert(card, page);
        }
        self.1.send_replace(());
    }
    // A signed-in read needs the exact card a person can currently see.
    pub(crate) async fn wait_for_page(
        &self,
        scope: Scope,
        card: CardId,
        revision: p::Revision,
        events: &mpsc::Sender<Update>,
    ) -> Result<()> {
        let mut shown = self.1.subscribe();
        let mut waiting = None;
        loop {
            if self.page(scope, card, Some(revision)).is_some() {
                return Ok(());
            }
            {
                let state = self.0.lock().map_err(|_| Error::Stale)?;
                if state.window.scope == Some(scope)
                    && state.window.cards.get(&card) != Some(&revision)
                {
                    return Err(Error::Stale);
                }
            }
            if waiting.is_none() {
                waiting = Some(NeedsPage::say(card, events)?);
            }
            shown.changed().await.map_err(|_| Error::Stale)?;
        }
    }
    /// Results are read on a page, and a page needs a window to lie in. Says
    /// so as long as there is none.
    pub(crate) async fn until_window(
        &self,
        card: CardId,
        events: &mpsc::Sender<Update>,
    ) -> Result<()> {
        let mut changed = self.1.subscribe();
        let mut waiting = None;
        while self.window_scope().is_none() {
            if waiting.is_none() {
                waiting = Some(NeedsPage::say(card, events)?);
            }
            tokio::select! {
                there = changed.changed() => there.map_err(|_| Error::Stale)?,
                _ = events.closed() => return Err(Error::Stale),
            }
        }
        Ok(())
    }
    pub(crate) fn active_scope(&self, scope: Scope) -> bool {
        self.0
            .lock()
            .is_ok_and(|s| s.active && s.window.scope == Some(scope))
    }
    /// `changed: None` takes the card at any revision: a page the agent
    /// opened retitles itself while it loads.
    pub(crate) fn page(
        &self,
        scope: Scope,
        card: CardId,
        changed: Option<p::Revision>,
    ) -> Option<Page> {
        let s = self.0.lock().ok()?;
        if !s.active || s.window.scope != Some(scope) {
            return None;
        }
        let revision = s.window.cards.get(&card)?;
        if changed.is_some_and(|c| c != *revision) {
            return None;
        }
        s.shown.get(&card).copied()
    }
    pub(crate) fn window_scope(&self) -> Option<Scope> {
        self.0.lock().ok()?.window.scope
    }
    pub(super) fn current(
        &self,
        scope: Scope,
        card: CardId,
        revision: Option<p::Revision>,
        page: Page,
        age: std::time::Duration,
        document: bool,
    ) -> bool {
        let now = self.page(scope, card, revision);
        p::authority::current(age, document, now.is_some(), now == Some(page))
    }
}

#[test]
fn the_last_check_rejects_an_expired_changed_hidden_or_touched_page() {
    use std::time::Duration;
    let scope = Scope {
        profile: 1.into(),
        space: 2.into(),
        workspace: Some(3.into()),
    };
    let card = CardId::generate();
    let item = ItemId::generate();
    let shown = Presentation::default();
    shown.bind(Arc::new(Window {
        scope: Some(scope),
        pages: [card].into(),
        cards: [(card, 7)].into(),
        ..Window::default()
    }));
    shown.active(true);
    let pin = || {
        shown.present(card, item, 4, false);
        shown.page(scope, card, Some(7)).unwrap()
    };
    let valid = |page, seconds, document| {
        shown.current(
            scope,
            card,
            Some(7),
            page,
            Duration::from_secs(seconds),
            document,
        )
    };
    let first = pin();
    assert!(valid(first, 119, true));
    assert!(!valid(first, 120, true));
    assert!(!valid(first, 1, false));
    shown.touched(item);
    assert!(!valid(first, 1, true));
    let second = pin();
    shown.active(false);
    assert!(!valid(second, 1, true));
    shown.active(true);
    assert!(!valid(second, 1, true));
    let third = pin();
    shown.present(card, item, 5, false);
    assert!(!valid(third, 1, true));
    let fourth = pin();
    shown.revoke(item);
    assert!(!valid(fourth, 1, true));
}

#[test]
fn an_agent_page_or_active_reader_cannot_be_filled_and_a_fill_revokes_old_tools() {
    let scope = Scope {
        profile: 1.into(),
        space: 2.into(),
        workspace: Some(3.into()),
    };
    let card = CardId::generate();
    let item = ItemId::generate();
    let visible = Presentation::default();
    let bind = |anonymous: bool| {
        visible.bind(Arc::new(Window {
            scope: Some(scope),
            pages: [card].into(),
            cards: [(card, 7)].into(),
            anonymous: if anonymous {
                [card].into()
            } else {
                HashSet::new()
            },
        }));
        visible.active(true);
        visible.present(card, item, 1, anonymous);
    };
    bind(true);
    assert!(!visible.begin_fill(card, item, 1));
    bind(false);
    let page = visible.page(scope, card, Some(7)).unwrap();
    let reader = visible.reading(page).unwrap();
    assert!(!visible.begin_fill(card, item, 1));
    drop(reader);
    assert!(!visible.begin_fill(card, item, 2));
    assert!(visible.begin_fill(card, item, 1));
    assert!(visible.reading(page).is_err());
    assert!(!visible.current(scope, card, Some(7), page, std::time::Duration::ZERO, true));
}
