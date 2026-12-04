use super::*;
use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};
use zephium_core::ports::engine::{TabPreviewTarget, TabPreviewTiming};

const ENTRIES: usize = 16;
const CACHE_BYTES: usize = 1024 * 1024 - 4096;
const ENTRY_BYTES: usize = 80 * 1024;
const FRESH: Duration = Duration::from_secs(30);
const CAPTURE_TIMEOUT: Duration = Duration::from_secs(2);
const MAX_NATIVE_CAPTURES: usize = ENTRIES;
/// WebView2 requires an on-screen controller, including on tab switches.
pub(super) const CAPTURES_ONLY_ON_SCREEN: bool = cfg!(target_os = "windows");

struct Preview {
    tab: ItemId,
    url: String,
    navigation: Option<NavigationPresentationId>,
    revision: u64,
    captured: Instant,
    bytes: Box<[u8]>,
}

impl Preview {
    fn retained_bytes(&self) -> usize {
        self.bytes.len() + self.url.capacity() + std::mem::size_of::<Self>()
    }
}
#[derive(Default)]
struct Cache(VecDeque<Preview>);
impl Cache {
    fn fresh(
        &self,
        tab: ItemId,
        url: &str,
        navigation: Option<NavigationPresentationId>,
        now: Instant,
        only_missing: bool,
    ) -> bool {
        self.0.iter().any(|p| {
            p.tab == tab
                && p.url == url
                && p.navigation == navigation
                && (only_missing || now.saturating_duration_since(p.captured) < FRESH)
        })
    }
    fn insert(&mut self, preview: Preview) {
        if preview.bytes.is_empty()
            || preview.bytes.len() > ENTRY_BYTES
            || preview.retained_bytes() > CACHE_BYTES
        {
            return;
        }
        self.0.retain(|held| held.tab != preview.tab);
        while self.0.len() >= ENTRIES
            || self.0.iter().map(Preview::retained_bytes).sum::<usize>() + preview.retained_bytes()
                > CACHE_BYTES
        {
            self.0.pop_front();
        }
        self.0.push_back(preview);
    }
    fn get(&mut self, tab: ItemId, revision: u64) -> Option<Vec<u8>> {
        let index = self
            .0
            .iter()
            .position(|p| p.tab == tab && p.revision == revision)?;
        let preview = self.0.remove(index)?;
        let bytes = preview.bytes.to_vec();
        self.0.push_back(preview);
        Some(bytes)
    }
}

struct PendingPreview {
    request: u64,
    window: WindowId,
    tab: ItemId,
    url: String,
    navigation: Option<NavigationPresentationId>,
    deadline: Instant,
    completed: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

#[derive(Default)]
pub(super) struct TabPreviews {
    pub(super) store: Option<Arc<zephium_store::SqliteStore>>,
    windows: HashMap<WindowId, Cache>,
    queue: VecDeque<(WindowId, ItemId, TabPreviewTiming)>,
    pending: Option<PendingPreview>,
    // A timed-out callback still owns native work. Keep its reservation until
    // the callback drains, and never retry that tab around an unknown view.
    abandoned: HashMap<u64, PendingPreview>,
    revision: u64,
    retire: HashMap<ItemId, AfterFrame>,
}

#[derive(Clone, Copy)]
pub(super) enum AfterFrame {
    Close,
    Discard(DiscardProbeId),
}

impl TabPreviews {
    pub(super) fn capturing(&self, tab: ItemId) -> bool {
        self.pending.as_ref().is_some_and(|p| p.tab == tab)
            || (self.abandoned.len() < MAX_NATIVE_CAPTURES
                && self.queue.iter().any(|(_, id, _)| *id == tab))
    }

    pub(super) fn forget(&mut self, tab: ItemId) {
        for cache in self.windows.values_mut() {
            cache.0.retain(|p| p.tab != tab);
        }
        self.retire.remove(&tab);
        self.queue.retain(|(_, id, _)| *id != tab);
        self.invalidate_capture(tab);
    }
    pub(super) fn clear_window(&mut self, window: WindowId) {
        self.windows.remove(&window);
        self.queue.retain(|(w, _, _)| *w != window);
        for pending in self.pending.iter_mut().chain(self.abandoned.values_mut()) {
            if pending.window == window {
                pending.url.clear();
            }
        }
    }
    pub(super) fn invalidate_capture(&mut self, tab: ItemId) {
        for capture in self.pending.iter_mut().chain(self.abandoned.values_mut()) {
            if capture.tab == tab {
                capture.url.clear();
            }
        }
    }

    fn may_capture(&self, tab: ItemId) -> bool {
        self.pending.is_none()
            && self.abandoned.len() < MAX_NATIVE_CAPTURES
            && !self.abandoned.values().any(|capture| capture.tab == tab)
    }

    fn expire(&mut self, now: Instant) -> bool {
        let before = self.abandoned.len();
        self.abandoned
            .retain(|_, capture| !capture.completed.load(std::sync::atomic::Ordering::Acquire));
        let released = before != self.abandoned.len();
        if self
            .pending
            .as_ref()
            .is_none_or(|capture| capture.deadline > now)
        {
            return released;
        }
        let Some(capture) = self.pending.take() else {
            return false;
        };
        self.abandoned.insert(capture.request, capture);
        true
    }

    fn settle(&mut self, request: u64) -> Option<PendingPreview> {
        if self
            .pending
            .as_ref()
            .is_some_and(|capture| capture.request == request)
        {
            self.pending.take()
        } else {
            self.abandoned.remove(&request);
            None
        }
    }

    pub(super) fn retain_tabs(&mut self, keep: impl Fn(ItemId) -> bool) {
        for cache in self.windows.values_mut() {
            cache.0.retain(|p| keep(p.tab));
        }
        self.queue.retain(|(_, id, _)| keep(*id));
        for capture in self.pending.iter_mut().chain(self.abandoned.values_mut()) {
            if !keep(capture.tab) {
                capture.url.clear();
            }
        }
    }
    pub(super) fn retain_windows(&mut self, keep: impl Fn(WindowId) -> bool) {
        self.windows.retain(|id, _| keep(*id));
        self.queue.retain(|(id, _, _)| keep(*id));
        for capture in self.pending.iter_mut().chain(self.abandoned.values_mut()) {
            if !keep(capture.window) {
                capture.url.clear();
            }
        }
    }
    pub(super) fn url(
        &self,
        window: WindowId,
        tab: ItemId,
        url: Option<&str>,
        navigation: Option<NavigationPresentationId>,
    ) -> Option<String> {
        let preview = self.windows.get(&window)?.0.iter().find(|p| {
            p.tab == tab
                && Some(p.url.as_str()) == url
                && navigation.is_none_or(|generation| p.navigation == Some(generation))
        })?;
        let prefix = if cfg!(target_os = "windows") {
            "http://zephium-preview.localhost"
        } else {
            "zephium-preview://localhost"
        };
        Some(format!("{prefix}/{window}/{tab}?v={}", preview.revision))
    }
}

impl Shell {
    pub(super) fn restore_cover(
        &self,
        id: ItemId,
        url: &str,
    ) -> Option<zephium_core::ports::engine::TabRestoreCover> {
        let tab = self.items.tab(id)?;
        let restoring = self
            .home
            .desks
            .scroll_restore
            .get(&id)
            .is_some_and(|(address, _)| address == url);
        if (!restoring
            && tab
                .url
                .as_ref()
                .is_none_or(|address| address.as_str() != url))
            || tab.content != zephium_core::item::TabContent::Web
        {
            return None;
        }
        let profile = self.profile_of_item(id)?;
        let favicon = self
            .icon_ref(zephium_ipc::IconSurface::Chrome, tab, Some(profile))
            .and_then(|key| {
                let record = self.favicons.icon_values.get(&(profile, key.origin))?;
                zephium_core::icon::decode_rgba32(&record.encoded)
            });
        let navigation = self.tab_preview_navigation(id);
        let preview = self
            .windows
            .focused()
            .filter(|w| w.profile == profile)
            .and_then(|w| self.tab_previews.windows.get(&w.id))
            .and_then(|cache| {
                cache.0.iter().find(|p| {
                    p.tab == id
                        && p.url == url
                        && navigation.is_none_or(|generation| p.navigation == Some(generation))
                })
            })
            .map(|p| p.bytes.to_vec())
            .or_else(|| {
                if navigation.is_some()
                    || self.incognito_profile(profile)
                    || self.profile_deletion_quarantines(profile)
                {
                    return None;
                }
                self.tab_previews
                    .store
                    .as_ref()?
                    .saved_tab_preview(profile, id, url)
            });
        Some(zephium_core::ports::engine::TabRestoreCover {
            url: url.into(),
            title: zephium_core::item::sanitize_page_title(&tab.title),
            preview,
            favicon,
        })
    }

    pub(super) fn tab_preview_navigation(&self, tab: ItemId) -> Option<NavigationPresentationId> {
        self.presentation
            .pending_presentations
            .get(&tab)
            .map(|pending| pending.navigation)
            .or_else(|| {
                self.presentation
                    .presented_navigations
                    .get(&tab)
                    .map(|(navigation, _)| *navigation)
            })
    }

    pub(super) fn queue_tab_preview(&mut self, window: WindowId, tab: ItemId, only_missing: bool) {
        self.queue_preview(window, tab, only_missing, TabPreviewTiming::AfterLayout);
    }

    pub(super) fn queue_departing_tab_preview(&mut self, window: WindowId, tab: ItemId) {
        self.queue_preview(window, tab, false, TabPreviewTiming::BeforeLayout);
    }

    pub(super) fn queue_background_tab_preview(&mut self, window: WindowId, tab: ItemId) {
        self.queue_preview(window, tab, false, TabPreviewTiming::Background);
    }

    fn queue_preview(
        &mut self,
        window: WindowId,
        tab: ItemId,
        only_missing: bool,
        timing: TabPreviewTiming,
    ) {
        let Some(state) = self.items.tab(tab).filter(|tab| tab.has_view()) else {
            return;
        };
        let Some(url) = state.url.as_ref() else {
            return;
        };
        if self.presentation.pending_presentations.contains_key(&tab) {
            return;
        }
        let navigation = self.tab_preview_navigation(tab);
        if self.tab_previews.windows.get(&window).is_some_and(|cache| {
            !self.tab_previews.retire.contains_key(&tab)
                && cache.fresh(tab, url.as_str(), navigation, Instant::now(), only_missing)
        }) || self.tab_previews.pending.as_ref().is_some_and(|capture| {
            capture.window == window
                && capture.tab == tab
                && capture.url == url.as_str()
                && capture.navigation == navigation
        }) || self
            .tab_previews
            .abandoned
            .values()
            .any(|capture| capture.tab == tab && capture.navigation == navigation)
        {
            return;
        }
        if let Some(queued) = self
            .tab_previews
            .queue
            .iter_mut()
            .find(|(queued_window, queued_tab, _)| *queued_window == window && *queued_tab == tab)
        {
            queued.2 = timing;
            return;
        }
        if self.tab_previews.queue.len() == ENTRIES {
            if let Some((_, dropped, _)) = self.tab_previews.queue.pop_front() {
                self.home_release_results(dropped);
                self.finish_frame_retirement(dropped);
            }
        }
        self.tab_previews.queue.push_back((window, tab, timing));
        if self.tab_previews.pending.is_none() {
            if let Some(queue) = &self.self_queue {
                let _ = queue.try_push(Command::CaptureTabPreview);
            }
        }
    }

    /// A tab that finished loading in front of the focused window is on
    /// screen, the one moment a view that only captures there can be taken.
    pub(super) fn capture_loaded_tab_preview(&mut self, tab: ItemId) {
        if self.items.tab(tab).is_none_or(|tab| tab.loading)
            || self.presentation.pending_presentations.contains_key(&tab)
        {
            return;
        }
        let Some(window) = self
            .windows
            .focused()
            .filter(|window| {
                window.active == Some(tab)
                    || window
                        .splits
                        .as_ref()
                        .is_some_and(|tree| tree.contains(tab))
                    || self.work_pane_shows(tab)
            })
            .map(|window| window.id)
        else {
            return;
        };
        self.queue_tab_preview(window, tab, false);
    }

    pub(super) fn seed_map_cover(&mut self, tab: ItemId, url: &str, bytes: Vec<u8>) {
        if let Some(w) = self.windows.focused() {
            self.tab_previews
                .windows
                .entry(w.id)
                .or_default()
                .insert(Preview {
                    tab,
                    url: url.into(),
                    navigation: None,
                    revision: self.tab_previews.revision,
                    captured: Instant::now(),
                    bytes: bytes.into_boxed_slice(),
                });
        }
    }

    pub(super) fn capture_before_retire(&mut self, tab: ItemId, action: AfterFrame) -> bool {
        if self.self_queue.is_none()
            || self.map_page_pin(tab).is_none()
            || self.tab_previews.retire.len() >= ENTRIES
        {
            return false;
        }
        let Some(window) = self
            .windows
            .iter()
            .find(|w| w.active == Some(tab))
            .or_else(|| self.windows.iter().find(|w| w.kind == WindowKind::Main))
            .map(|w| w.id)
        else {
            return false;
        };
        if let Some(pending) = self.tab_previews.retire.get_mut(&tab) {
            if matches!(action, AfterFrame::Close) {
                *pending = action;
            }
            return true;
        }
        self.tab_previews.retire.insert(tab, action);
        self.queue_background_tab_preview(window, tab);
        self.capture_tab_preview();
        if !self.tab_previews.retire.contains_key(&tab) || self.tab_previews.capturing(tab) {
            true
        } else {
            self.tab_previews.retire.remove(&tab);
            false
        }
    }

    fn finish_frame_retirement(&mut self, tab: ItemId) {
        match self.tab_previews.retire.remove(&tab) {
            Some(AfterFrame::Close) => {
                if self.item_in_focused_scope(tab) {
                    self.close_now(tab);
                } else {
                    self.remove_tab_quietly(tab);
                }
            }
            Some(AfterFrame::Discard(probe)) => self.finish_discard_safety(tab, probe, true),
            None => {}
        }
    }

    pub(super) fn capture_tab_preview(&mut self) {
        self.expire_capture(Instant::now());
        if self.tab_previews.pending.is_some()
            || self.tab_previews.abandoned.len() >= MAX_NATIVE_CAPTURES
        {
            return;
        }
        let Some(queue) = self.self_queue.clone() else {
            return;
        };
        for _ in 0..self.tab_previews.queue.len() {
            let Some((window, tab, timing)) = self.tab_previews.queue.pop_front() else {
                return;
            };
            if self.windows.get(window).is_none()
                || self.presentation.pending_presentations.contains_key(&tab)
            {
                self.home_release_results(tab);
                self.finish_frame_retirement(tab);
                continue;
            }
            if !self.tab_previews.may_capture(tab) {
                self.tab_previews.queue.push_back((window, tab, timing));
                continue;
            }
            let Some(url) = self
                .items
                .tab(tab)
                .filter(|t| t.has_view())
                .and_then(|t| t.url.as_ref())
                .map(ToString::to_string)
            else {
                self.home_release_results(tab);
                self.finish_frame_retirement(tab);
                continue;
            };
            let Some(request) = self.tab_previews.revision.checked_add(1) else {
                return;
            };
            let navigation = self.tab_preview_navigation(tab);
            self.tab_previews.revision = request;
            let deadline = Instant::now() + CAPTURE_TIMEOUT;
            let completed = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
            self.tab_previews.pending = Some(PendingPreview {
                completed: completed.clone(),
                request,
                window,
                tab,
                url: url.clone(),
                navigation,
                deadline,
            });
            queue.schedule_dormancy(deadline);
            let target = TabPreviewTarget {
                scroll_y: 0,
                window,
                id: tab,
                url,
                navigation,
                timing,
            };
            let pinned = self.map_page_pin(tab).is_some();
            // A frame the desk keeps as a page's picture is taken only when no
            // consent banner, dialog or check covers the page.
            let pictured = pinned
                || self.home.origins.contains_key(&tab)
                || self.items.tab(tab).is_some_and(|t| t.desk.is_some());
            if pictured {
                let engine = self.engine.clone();
                engine.clone().read_page_frame(
                    target.clone(),
                    Box::new(move |read| {
                        let scroll = read.scroll.filter(|_| pinned);
                        engine.capture_tab_preview(
                            TabPreviewTarget {
                                scroll_y: scroll.unwrap_or(0),
                                ..target
                            },
                            Box::new(move |bytes| {
                                let _ = queue.try_push(Command::Home(Box::new(
                                    crate::home::HomeCommand::FrameReady {
                                        request,
                                        bytes,
                                        scroll,
                                        veiled: read.veiled,
                                    },
                                )));
                                completed.store(true, std::sync::atomic::Ordering::Release);
                            }),
                        );
                    }),
                );
            } else {
                self.engine.capture_tab_preview(
                    target,
                    Box::new(move |bytes| {
                        let _ = queue.try_push(Command::TabPreviewReady { request, bytes });
                        completed.store(true, std::sync::atomic::Ordering::Release);
                    }),
                );
            }
            return;
        }
    }

    pub(super) fn tab_preview_ready(&mut self, request: u64, bytes: Option<Vec<u8>>) {
        self.tab_preview_with_scroll(request, bytes, None, false);
    }
    /// A frame taken while an overlay covered the page (`veiled`) still
    /// serves the tab switcher, but the desk keeps the picture it had.
    pub(super) fn tab_preview_with_scroll(
        &mut self,
        request: u64,
        bytes: Option<Vec<u8>>,
        scroll: Option<i32>,
        veiled: bool,
    ) {
        self.expire_capture(Instant::now());
        let Some(PendingPreview {
            window,
            tab,
            url,
            navigation,
            ..
        }) = self.tab_previews.settle(request)
        else {
            self.capture_tab_preview();
            return;
        };
        if self.windows.get(window).is_some()
            && self.tab_preview_navigation(tab) == navigation
            && self.items.tab(tab).is_some_and(|t| {
                t.has_view() && t.url.as_ref().map(|u| u.as_str()) == Some(url.as_str())
            })
        {
            if let Some(bytes) = bytes {
                if let Some((store, profile)) = self
                    .tab_previews
                    .store
                    .as_ref()
                    .zip(self.profile_of_item(tab))
                    .filter(|(_, p)| {
                        !self.incognito_profile(*p) && !self.profile_deletion_quarantines(*p)
                    })
                {
                    if self.map_page_pin(tab).is_none() {
                        store.queue_tab_preview(profile, tab, &url, &bytes);
                    }
                }
                if !veiled {
                    self.home_frame_taken(tab, &bytes, scroll);
                }
                self.tab_previews
                    .windows
                    .entry(window)
                    .or_default()
                    .insert(Preview {
                        tab,
                        url,
                        navigation,
                        revision: request,
                        captured: Instant::now(),
                        bytes: bytes.into_boxed_slice(),
                    });
                self.project_tab_switcher();
            } else if let Some(scroll) = scroll {
                self.save_map_scroll(tab, url, scroll);
            }
        }
        self.finish_frame_retirement(tab);
        self.home_release_results(tab);
        self.capture_tab_preview();
    }

    fn expire_capture(&mut self, now: Instant) -> bool {
        let expired = self
            .tab_previews
            .pending
            .as_ref()
            .filter(|p| p.deadline <= now)
            .map(|p| p.tab);
        if self.tab_previews.expire(now) {
            if let Some(tab) = expired {
                self.home_release_results(tab);
                self.finish_frame_retirement(tab);
            }
            return true;
        }
        false
    }

    pub(super) fn expire_tab_preview(&mut self, now: Instant) {
        if self.expire_capture(now) {
            self.capture_tab_preview();
        }
        // The shared earliest maintenance wake clears its deadline. An early
        // wake for another owner must not lose this still-pending capture.
        if let (Some(queue), Some(capture)) = (&self.self_queue, &self.tab_previews.pending) {
            queue.schedule_dormancy(capture.deadline);
        }
    }

    pub(super) fn read_tab_preview(
        &mut self,
        window: WindowId,
        tab: ItemId,
        revision: u64,
    ) -> Option<Vec<u8>> {
        let focused = self.windows.focused()?;
        if focused.id != window || !self.item_in_focused_scope(tab) {
            return None;
        }
        let url = self.items.tab(tab)?.url.as_ref()?.as_str();
        let navigation = self.tab_preview_navigation(tab);
        let cache = self.tab_previews.windows.get_mut(&window)?;
        if !cache.0.iter().any(|p| {
            p.tab == tab
                && p.url == url
                && p.revision == revision
                && navigation.is_none_or(|generation| p.navigation == Some(generation))
        }) {
            return None;
        }
        cache.get(tab, revision)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn preview(id: u128, size: usize) -> Preview {
        Preview {
            tab: id.into(),
            url: "https://example.test/".into(),
            navigation: Some(NavigationPresentationId::from_raw(1)),
            revision: id as u64,
            captured: Instant::now(),
            bytes: vec![1; size].into_boxed_slice(),
        }
    }
    fn pending(request: u64, tab: u128, now: Instant) -> PendingPreview {
        PendingPreview {
            request,
            window: 1,
            tab: tab.into(),
            url: "https://example.test/".into(),
            navigation: None,
            deadline: now + CAPTURE_TIMEOUT,
            completed: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
        }
    }

    #[test]
    fn timeout_frees_scheduling_but_reserves_hung_tab_and_late_callback_cannot_clear_successor() {
        let now = Instant::now();
        let mut previews = TabPreviews {
            pending: Some(pending(1, 1, now)),
            ..Default::default()
        };
        assert!(!previews.expire(now + CAPTURE_TIMEOUT - Duration::from_millis(1)));
        assert!(previews.expire(now + CAPTURE_TIMEOUT));
        assert!(!previews.may_capture(1.into()));
        assert!(previews.may_capture(2.into()));
        previews.pending = Some(pending(2, 2, now + CAPTURE_TIMEOUT));
        assert!(previews.settle(1).is_none());
        assert_eq!(previews.pending.as_ref().unwrap().request, 2);
        assert_eq!(previews.settle(2).unwrap().tab, 2.into());
        assert!(previews.pending.is_none() && previews.abandoned.is_empty());
    }

    #[test]
    fn repeated_timeouts_and_retirement_cannot_grow_native_capture_reservations() {
        let now = Instant::now();
        let mut previews = TabPreviews::default();
        for request in 1..=MAX_NATIVE_CAPTURES as u64 {
            assert!(previews.may_capture((request as u128).into()));
            previews.pending = Some(pending(request, request as u128, now));
            assert!(previews.expire(now + CAPTURE_TIMEOUT));
            previews.forget((request as u128).into());
            assert_eq!(previews.abandoned.len(), request as usize);
        }
        for _ in 0..100 {
            assert!(!previews.may_capture(999.into()));
            assert!(!previews.expire(now + CAPTURE_TIMEOUT));
        }
        // Native completion receipt releases ownership even if the actor's
        // bytes-bearing completion message was coalesced away.
        previews.abandoned[&1]
            .completed
            .store(true, std::sync::atomic::Ordering::Release);
        assert!(previews.expire(now + CAPTURE_TIMEOUT));
        assert!(previews.may_capture(999.into()));
        assert_eq!(previews.abandoned.len(), MAX_NATIVE_CAPTURES - 1);
    }

    #[test]
    fn byte_and_entry_limits_and_lru_access_are_enforced() {
        let mut cache = Cache::default();
        for id in 1..=12 {
            cache.insert(preview(id, ENTRY_BYTES));
        }
        assert_eq!(cache.0.len(), 12);
        assert_eq!(cache.0.iter().map(|p| p.bytes.len()).sum::<usize>(), 983040);
        let retained = cache.0.iter().map(Preview::retained_bytes).sum::<usize>();
        assert!(retained + 4096 <= 1024 * 1024);
        println!("12 previews: encoded=983040 retained={retained} overhead_reserve=4096");
        assert!(cache.get(1.into(), 1).is_some());
        cache.insert(preview(13, ENTRY_BYTES));
        assert!(cache.get(2.into(), 2).is_none());
        assert!(cache.get(1.into(), 2).is_none());
        assert!(cache.get(1.into(), 1).is_some());
        cache.insert(preview(99, ENTRY_BYTES + 1));
        assert!(cache.get(99.into(), 99).is_none());
        let mut cache = Cache::default();
        for id in 1..=20 {
            cache.insert(preview(id, 100));
        }
        assert_eq!(cache.0.len(), ENTRIES);
        assert!(cache.get(4.into(), 4).is_none());
    }
    #[test]
    fn freshness_is_url_bound_and_expires_at_thirty_seconds() {
        let mut cache = Cache::default();
        let preview = preview(1, 100);
        let captured = preview.captured;
        let navigation = preview.navigation;
        cache.insert(preview);
        assert!(cache.fresh(
            1.into(),
            "https://example.test/",
            navigation,
            captured + Duration::from_secs(29),
            false
        ));
        assert!(!cache.fresh(
            1.into(),
            "https://example.test/",
            navigation,
            captured + FRESH,
            false
        ));
        assert!(!cache.fresh(1.into(), "https://other.test/", navigation, captured, false));
        assert!(cache.fresh(
            1.into(),
            "https://example.test/",
            navigation,
            captured + FRESH,
            true
        ));
    }
    #[test]
    fn close_and_window_retirement_remove_private_bytes() {
        let mut previews = TabPreviews::default();
        previews
            .windows
            .entry(1)
            .or_default()
            .insert(preview(1, 100));
        previews.forget(1.into());
        assert!(previews.windows[&1].0.is_empty());
        previews.retain_windows(|_| false);
        assert!(previews.windows.is_empty());
    }
}
