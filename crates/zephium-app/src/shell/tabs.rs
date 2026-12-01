//! Tab creation, focus, close, split mutation, and linked navigation.

use super::*;
use zephium_core::windows::Window;

pub(super) fn new_tab_destination_matches(destination: &url::Url, target: &url::Url) -> bool {
    destination == target || navigation::https_upgrade(destination).as_ref() == Some(target)
}

/// A restored tab may hold the committed URL of a `www.` redirect.
pub(super) fn restored_tab_is_new_tab_destination(
    destination: &url::Url,
    restored: &url::Url,
) -> bool {
    if new_tab_destination_matches(destination, restored) {
        return true;
    }
    let (Some(destination_host), Some(restored_host)) = (destination.domain(), restored.domain())
    else {
        return false;
    };
    let differs_by_www = destination_host.strip_prefix("www.") == Some(restored_host)
        || restored_host.strip_prefix("www.") == Some(destination_host);
    if !differs_by_www
        || !destination_host.trim_end_matches('.').contains('.')
        || !restored_host.trim_end_matches('.').contains('.')
    {
        return false;
    }
    let mut restored = restored.clone();
    restored.set_host(Some(destination_host)).is_ok()
        && new_tab_destination_matches(destination, &restored)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum NewTabPosition {
    #[default]
    End,
    AfterCurrent,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum AfterClose {
    #[default]
    Next,
    Previous,
    /// The tab used most recently before the closed one.
    Recent,
}

/// How long a Today tab may go unused before it closes into History.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum ArchiveAfter {
    #[default]
    Never,
    HalfDay,
    Day,
    Week,
}

impl Shell {
    pub fn back_to_desk_at_history_start(&mut self, tab: ItemId) -> Option<OperationDisposition> {
        if self.items.tab(tab)?.can_go_back {
            return None;
        }
        self.back_to_desk(tab)
    }

    /// The page in front, when it was opened from a desk map.
    pub(super) fn map_page_in_front(&self) -> Option<ItemId> {
        let tab = self.windows.focused()?.active?;
        (self.home_on() && self.home_origin(tab).is_some() && !self.is_home_tab(tab)).then_some(tab)
    }

    /// Escape on a page opened from a desk map: the desk, at the moment and
    /// row it was opened from.
    pub(super) fn operation_return_to_moment(&mut self) -> OperationDisposition {
        self.map_page_in_front()
            .and_then(|tab| self.back_to_desk(tab))
            .unwrap_or_else(|| {
                operation_result(OperationOutcome::NoOp, OperationReason::StateUnchanged)
            })
    }

    fn back_to_desk(&mut self, tab: ItemId) -> Option<OperationDisposition> {
        let window = self.windows.focused()?;
        if window.active != Some(tab) || !self.home_on() {
            return None;
        }
        let binding = self.desk_current_binding(tab)?;
        if window.profile != binding.profile || window.space != binding.space {
            return None;
        }
        self.desk_select(binding.profile, binding.space, binding.desk)
            .ok()?;
        let effects = self.show_home()?;
        if let Some(origin) = self.home_origin(tab) {
            self.home_show_return_row(tab, origin);
        }
        Some(mutation_result(self.commit(effects)))
    }
}

impl ArchiveAfter {
    pub(super) fn millis(self) -> Option<u64> {
        const HOUR: u64 = 60 * 60 * 1000;
        match self {
            Self::Never => None,
            Self::HalfDay => Some(12 * HOUR),
            Self::Day => Some(24 * HOUR),
            Self::Week => Some(7 * 24 * HOUR),
        }
    }
}

/// The person's choices about how tabs open and close.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct TabPreferences {
    pub(super) new_position: NewTabPosition,
    /// Where a link handed over by another application opens; none
    /// follows `new_position`.
    pub(super) external_position: Option<NewTabPosition>,
    /// A link handed over by another application opens in a mini window,
    /// the default; a link no mini window can take still opens as a tab.
    pub(super) external_mini: bool,
    pub(super) archive_after: ArchiveAfter,
    pub(super) after_close: AfterClose,
    /// Opening an address already open in this space goes to that tab.
    pub(super) switch_to_open: bool,
    pub(super) automatic_pip: bool,
    /// Launch puts a new tab in front instead of the one left there.
    pub(super) start_with_new_tab: bool,
    /// Launch opens these pages instead, when there are any.
    pub(super) start_with_pages: bool,
    pub(super) startup_pages: Vec<String>,
    /// Where the Home command goes.
    pub(super) home: Option<String>,
    /// A regular new tab opens this page; none keeps the built-in page.
    pub(super) new_page: Option<url::Url>,
    pub(super) home_mode: zephium_core::home::HomeMode,
}

impl Default for TabPreferences {
    fn default() -> Self {
        Self {
            new_position: NewTabPosition::default(),
            external_position: None,
            external_mini: true,
            archive_after: ArchiveAfter::default(),
            after_close: AfterClose::default(),
            switch_to_open: true,
            automatic_pip: true,
            start_with_new_tab: true,
            start_with_pages: false,
            startup_pages: Vec::new(),
            home: None,
            new_page: None,
            home_mode: zephium_core::home::DEFAULT_HOME_MODE,
        }
    }
}

impl TabPreferences {
    /// Whether launch opens a list of pages: chosen, and with something in it.
    pub(super) fn opens_pages(&self) -> bool {
        self.start_with_pages && !self.startup_pages.is_empty()
    }

    pub(super) fn load(store: &dyn zephium_core::ports::store::Store) -> Self {
        let mut preferences = Self::default();
        for key in [
            "tabs.new-position",
            "tabs.after-close",
            "tabs.switch-to-open",
            "tabs.automatic-pip",
            "tabs.startup",
            "tabs.startup-pages",
            "tabs.home",
            "tabs.new-page",
            "tabs.external-position",
            "tabs.archive",
            "home.mode",
        ] {
            if let Some(value) = store.app_setting(key) {
                preferences.apply(key, &value);
            }
        }
        preferences
    }

    /// Takes a validated value; anything else leaves the choice as it was.
    pub(super) fn apply(&mut self, key: &str, value: &str) {
        match (key, value) {
            ("tabs.new-position", "end") => self.new_position = NewTabPosition::End,
            ("tabs.new-position", "after-current") => {
                self.new_position = NewTabPosition::AfterCurrent
            }
            ("tabs.after-close", "next") => self.after_close = AfterClose::Next,
            ("tabs.after-close", "previous") => self.after_close = AfterClose::Previous,
            ("tabs.after-close", "recent") => self.after_close = AfterClose::Recent,
            ("tabs.switch-to-open", value) => self.switch_to_open = value == "true",
            ("tabs.automatic-pip", value) => self.automatic_pip = value == "true",
            ("tabs.startup", value) => {
                self.start_with_new_tab = value == "new-tab";
                self.start_with_pages = value == "pages";
            }
            ("tabs.startup-pages", value) => {
                self.startup_pages = zephium_core::preferences::startup_pages(value)
            }
            ("tabs.home", value) => self.home = zephium_core::preferences::home_page(value),
            ("home.mode", value) => {
                self.home_mode = zephium_core::home::HomeMode::from_setting(value)
                    .unwrap_or(zephium_core::home::DEFAULT_HOME_MODE);
            }
            ("tabs.new-page", value) => {
                self.new_page = zephium_core::preferences::new_tab_page(value)
                    .and_then(|page| url::Url::parse(&page).ok());
            }
            ("tabs.external-position", "new-tab") => {
                self.external_position = None;
                self.external_mini = false;
            }
            ("tabs.external-position", "end") => {
                self.external_position = Some(NewTabPosition::End);
                self.external_mini = false;
            }
            ("tabs.external-position", "after-current") => {
                self.external_position = Some(NewTabPosition::AfterCurrent);
                self.external_mini = false;
            }
            ("tabs.external-position", "mini") => {
                self.external_position = None;
                self.external_mini = true;
            }
            ("tabs.archive", "never") => self.archive_after = ArchiveAfter::Never,
            ("tabs.archive", "12h") => self.archive_after = ArchiveAfter::HalfDay,
            ("tabs.archive", "1d") => self.archive_after = ArchiveAfter::Day,
            ("tabs.archive", "7d") => self.archive_after = ArchiveAfter::Week,
            _ => {}
        }
    }
}

struct KeptSlot {
    placement: Placement,
    url: url::Url,
    title: String,
    before: Option<ItemId>,
}

impl Shell {
    pub(super) fn open_tab(&mut self) -> Vec<Effect> {
        self.open_new_tab_with_id()
            .map(|(_, effects)| effects)
            .unwrap_or_default()
    }

    /// Apply the destination only to a new-tab intent, never to an intermediate
    /// tab allocated for a link, duplicate, extension page or explicit URL.
    pub(super) fn open_new_tab_with_id(&mut self) -> Option<(ItemId, Vec<Effect>)> {
        if let Some(home) = self.open_home_tab() {
            return Some((home, self.focus_tab(home)));
        }
        let (id, mut effects) = self.open_tab_with_id()?;
        if let Some(page) = self.tab_preferences.new_page.clone().filter(|_| {
            self.windows
                .focused()
                .is_some_and(|window| !self.incognito_profile(window.profile))
        }) {
            effects.extend(self.items.navigate(id, page.as_str()));
            self.new_tab_destinations.insert(id, page);
        }
        Some((id, effects))
    }

    pub(super) fn open_tab_with_id(&mut self) -> Option<(ItemId, Vec<Effect>)> {
        self.open_tab_at(self.tab_preferences.new_position)
    }

    pub(super) fn open_tab_at(
        &mut self,
        position: NewTabPosition,
    ) -> Option<(ItemId, Vec<Effect>)> {
        if self
            .windows
            .focused()
            .is_some_and(|window| self.profile_deletion_quarantines(window.profile))
        {
            return None;
        }
        let win = self.windows.focused_mut()?;
        let space = win.space;
        let current = win.active;
        let id = ItemId::generate();
        let today = Placement::Space {
            space,
            section: SpaceSection::Today,
        };
        if !self.items.insert_tab(id, today) {
            return None;
        }
        if position == NewTabPosition::AfterCurrent {
            let roots = self.items.roots(today);
            if let Some(at) =
                current.and_then(|current| roots.iter().position(|root| *root == current))
            {
                let before = roots.get(at + 1).copied().filter(|next| *next != id);
                self.items.move_tab_to_root(id, today, before);
            }
        }
        self.desk_track_new_tab(id);
        Some((id, self.focus_tab(id)))
    }

    /// Moves window focus to `id`: lifecycle bookkeeping plus a lazy view.
    pub(super) fn focus_tab(&mut self, id: ItemId) -> Vec<Effect> {
        let Some((profile, space)) = self.windows.focused().map(|win| (win.profile, win.space))
        else {
            return Vec::new();
        };
        if !self.item_in_scope(id, profile, space) {
            return Vec::new();
        }
        // Explicit selection supersedes a pending native foreground request.
        // Returning to its opener later must not resurrect focus stealing.
        for opener in self.native_openers.values_mut() {
            opener.activate_when_presentable = false;
        }
        self.end_content_fullscreen_unless(id);
        let Some(win) = self.windows.focused_mut() else {
            return Vec::new();
        };
        let prev = win.active.replace(id).filter(|p| *p != id);
        let remains_visible = prev.is_some_and(|previous| {
            win.splits
                .as_ref()
                .is_some_and(|tree| tree.contains(previous) && tree.contains(id))
        });
        if let Some(previous) =
            prev.filter(|_| self.tab_preferences.automatic_pip && !remains_visible)
        {
            let _ = self.engine.automatic_pip(previous, true);
        }
        let _ = self.engine.automatic_pip(id, false);
        let now = self.bootstrapped.then(unix_millis).flatten();
        if let Some(prev) = prev {
            self.items.set_lifecycle(prev, Lifecycle::Inactive);
            if let Some(now) = now {
                self.items.set_last_active(prev, now);
            }
        }
        self.items.set_lifecycle(id, Lifecycle::Active);
        if let Some(now) = now {
            self.items.set_last_active(id, now);
        }
        self.cancel_page_permission_if_not_foreground();
        self.home_fronted(id);
        self.residency.recent.retain(|r| *r != id);
        self.residency.recent.push(id);
        self.touch(id);
        let panes = self
            .windows
            .focused()
            .and_then(|window| {
                let tree = window.splits.as_ref()?;
                (tree.contains(id)
                    && self.pane_in_scope(tree, profile, space)
                    && self.panes_on_selected_desk(window, tree))
                .then(|| tree.tabs())
            })
            .unwrap_or_default();
        let mut effects = self.items.ensure_view(id);
        for pane in panes.into_iter().filter(|pane| *pane != id) {
            self.touch(pane);
            effects.extend(self.items.ensure_view(pane));
        }
        effects
    }

    /// A video in picture in picture asked to go back to its page. Its tab
    /// comes to the front, from another space if need be, and so does the
    /// window, as the picture-in-picture return button does in Safari.
    pub(super) fn return_to_media(&mut self, id: ItemId) {
        let focused = self.windows.focused().map(|window| window.profile);
        if focused.is_none() || self.profile_of_item(id) != focused || self.items.tab(id).is_none()
        {
            return;
        }
        // WebKit takes the video back only once its page is on screen, so a
        // browser page, Work included, steps back to browsing first.
        let disposition = if self.active_browser_page().is_some() && !self.browser_return_ready {
            self.browser_after_return = Some(Box::new(Command::Engine(
                EngineEvent::MediaReturnRequested { id },
            )));
            self.operation_show_browser_page(None)
        } else {
            self.show_media_tab(id)
        };
        if disposition.outcome != OperationOutcome::Rejected {
            (self.emit)(Projection::RaiseWindow);
        }
    }

    pub(super) fn close(&mut self, id: ItemId) -> NativeWork {
        if !self.item_in_focused_scope(id) || self.is_lone_new_tab(id) || self.home_stays(id) {
            return NativeWork::default();
        }
        if self.capture_before_retire(id, super::tab_previews::AfterFrame::Close) {
            let mut work = NativeWork::default();
            work.scheduled = true;
            return work;
        }
        self.close_now(id)
    }

    pub(super) fn close_now(&mut self, id: ItemId) -> NativeWork {
        // A stand-in New Tab leaves nothing worth reopening.
        let stand_in = self.is_new_tab_stand_in(id);
        let origin = self.home_origin(id);
        let successor = self
            .windows
            .focused()
            .filter(|window| window.active == Some(id))
            .and_then(|window| self.successor(window, Some(id)));
        self.forget_removed_tab_state(id);
        self.forget_content_fullscreen(id);
        self.forget_tab_media(id);
        self.native_openers.remove(&id);
        // An Essential is kept, not closed: the page ends and the site stays.
        let kept = self.kept_slot(id);
        let closed = (kept.is_none() && !stand_in)
            .then(|| self.closed_record(id, unix_millis()))
            .flatten();
        self.cancel_page_permission_for_item(id);
        self.forget_page_permission_documents_of_item(id);
        self.cancel_pending_presentation(id);
        self.cancel_favicon_attempt(id);
        if self.work_pane.as_ref().is_some_and(|pane| pane.tab == id) {
            self.clear_work_pane();
        }
        if matches!(
            self.residency.discard_probes.get(&id),
            Some(PendingDiscardProbe::Closing { .. })
        ) {
            // A final native veto may still retain this view. Explicit close
            // owns ordinary retirement even while a discard is being checked.
            self.cancel_discard_probe(id);
            self.residency.discard_probes.remove(&id);
            if let Some(queue) = &self.self_queue {
                queue.cancel_discard_probe(id);
            }
        } else {
            self.cancel_discard_probe(id);
        }
        let Some(win) = self.windows.focused_mut() else {
            return NativeWork::default();
        };
        if let Some(tree) = win.splits.take() {
            win.splits = tree.remove(id);
        }
        let was_active = win.active == Some(id);
        if was_active {
            win.active = None;
        }
        let mut fx = self.items.remove(id);
        if let Some(closed) = closed {
            self.remember_closed(closed);
        }
        if was_active {
            let next = match self.home_take_over(id, origin) {
                Some(home) => home,
                None => self.take_over(successor),
            };
            fx.extend(next);
        }
        // Put back after the successor is chosen, so closing never refocuses
        // and reloads the Essential it just ended.
        if let Some(kept) = kept {
            self.restore_kept_slot(kept);
        }
        let mut native = self.commit(fx);
        if let Some(ended) = self.end_private_session_if_empty() {
            native.merge(ended);
        }
        native
    }

    /// Where an Essential sits, so closing it can leave it there unloaded.
    fn kept_slot(&self, id: ItemId) -> Option<KeptSlot> {
        let item = self.items.get(id)?;
        let tab = item.tab()?;
        if item.parent.is_some()
            || !matches!(item.placement, Placement::Favorites { .. })
            || tab.content != zephium_core::item::TabContent::Web
        {
            return None;
        }
        let roots = self.items.roots(item.placement);
        let at = roots.iter().position(|candidate| *candidate == id)?;
        Some(KeptSlot {
            placement: item.placement,
            url: tab.url.clone()?,
            title: tab.title.clone(),
            before: roots.get(at + 1).copied(),
        })
    }

    /// A new id, not the closed one: the closed view's native teardown may
    /// still be in flight, and an id is never reused across views.
    fn restore_kept_slot(&mut self, kept: KeptSlot) {
        for _ in 0..8 {
            let id = ItemId::generate();
            if self
                .items
                .insert_unloaded_tab(id, kept.placement, kept.url.clone(), &kept.title)
            {
                if let Some(before) = kept.before {
                    self.items
                        .move_tab_to_root(id, kept.placement, Some(before));
                }
                return;
            }
        }
    }

    /// The tabs a closed active one may hand the window to: the space's open
    /// tabs only, so closing never wakes an Essential or a pinned page. The
    /// private window has no such sections and keeps walking every tab.
    pub(super) fn successor_pool(&self, window: &Window) -> Vec<ItemId> {
        let mut tabs = self.visible_tab_order(window);
        if !self.incognito_profile(window.profile) {
            tabs.retain(|id| {
                self.items.get(*id).is_some_and(|item| {
                    matches!(
                        item.placement,
                        Placement::Space {
                            section: SpaceSection::Today,
                            ..
                        }
                    )
                })
            });
        }
        tabs
    }

    pub(super) fn successor(&self, window: &Window, leaving: Option<ItemId>) -> Option<ItemId> {
        let mut tabs = self.successor_pool(window);
        let at = tabs.iter().position(|id| Some(*id) == leaving);
        if let Some(at) = at {
            tabs.remove(at);
        }
        if tabs.is_empty() {
            return None;
        }
        let at = at.unwrap_or(0);
        match self.tab_preferences.after_close {
            AfterClose::Next => Some(tabs[at.min(tabs.len() - 1)]),
            AfterClose::Previous => Some(tabs[at.saturating_sub(1).min(tabs.len() - 1)]),
            AfterClose::Recent => tabs
                .iter()
                .copied()
                .max_by_key(|id| (self.residency.last_focus.get(id).copied(), *id)),
        }
    }

    /// Fronts the successor of an active tab that left `space`; a space with
    /// none left gets a New Tab, so it is never shown empty. The private
    /// window instead ends with its last tab.
    pub(super) fn take_over(&mut self, successor: Option<ItemId>) -> Vec<Effect> {
        let Some(window) = self.windows.focused() else {
            return Vec::new();
        };
        let next = successor
            .filter(|id| self.successor_pool(window).contains(id))
            .or_else(|| self.successor(window, None));
        if let Some(next) = next {
            return self.focus_tab(next);
        }
        if self.incognito_profile(window.profile) {
            return Vec::new();
        }
        self.open_new_tab_with_id()
            .map(|(_, effects)| effects)
            .unwrap_or_default()
    }

    /// A New Tab page nothing has been loaded or typed into. A tab whose
    /// first page failed also has no address, but it is a page, not this.
    pub(super) fn is_untouched_new_tab(&self, id: ItemId) -> bool {
        self.items.tab(id).is_some_and(|tab| {
            tab.url.is_none()
                && tab.failure.is_none()
                && !tab.loading
                && tab.content == zephium_core::item::TabContent::Web
        }) && self.items.pending_navigation_request(id).is_none()
    }

    /// Used to keep the lone New Tab open and to skip Recently Closed when
    /// a stand-in is explicitly closed. A website can hold user input, so
    /// automatic removal uses the untouched built-in New Tab check.
    pub(super) fn is_new_tab_stand_in(&self, id: ItemId) -> bool {
        self.is_untouched_new_tab(id)
            || (self.new_tab_destination_is_current(id)
                && self.items.get(id).is_some_and(|item| {
                    matches!(
                        item.placement,
                        Placement::Space {
                            section: SpaceSection::Today,
                            ..
                        }
                    )
                }))
    }

    pub(super) fn new_tab_destination_is_current(&self, id: ItemId) -> bool {
        self.new_tab_destinations
            .get(&id)
            .is_some_and(|destination| {
                self.items
                    .pending_navigation_url(id)
                    .is_none_or(|target| new_tab_destination_matches(destination, target))
            })
    }

    pub(super) fn update_new_tab_destination(&mut self, id: ItemId, url: &url::Url, adopt: bool) {
        let Some(destination) = self.new_tab_destinations.get_mut(&id) else {
            return;
        };
        if adopt {
            destination.clone_from(url);
        } else if *destination != *url {
            self.new_tab_destinations.remove(&id);
        }
    }

    /// The front tab is the only open tab of its space and still stands in
    /// for a page: closing it would only swap it for another new tab.
    pub(super) fn is_lone_new_tab(&self, id: ItemId) -> bool {
        self.windows.focused().is_some_and(|window| {
            window.active == Some(id)
                && !self.incognito_profile(window.profile)
                && self.successor_pool(window) == [id]
        }) && self.is_new_tab_stand_in(id)
    }

    /// The tab in this space already showing exactly `url`, if any.
    pub(super) fn open_tab_for(&self, url: &str) -> Option<ItemId> {
        let window = self.windows.focused()?;
        self.visible_tab_order(window).into_iter().find(|id| {
            self.items.tab(*id).is_some_and(|tab| {
                tab.content == zephium_core::item::TabContent::Web
                    && tab.url.as_ref().is_some_and(|open| open.as_str() == url)
            })
        })
    }

    /// Folds a trusted native guest teardown back into the logical tab tree.
    /// The profile join prevents a stale or cross-profile callback from
    /// removing any ordinary tab or a replacement extension tab.
    pub(super) fn close_extension_owned_marker(&mut self, profile: ProfileId, id: ItemId) {
        if self.profile_of_item(id) != Some(profile)
            || !self
                .items
                .tab(id)
                .is_some_and(|tab| tab.content == zephium_core::item::TabContent::ExtensionOwned)
        {
            return;
        }
        self.close_in_any_space(id);
    }

    /// Closes a tab even when it is in a space no window is showing.
    /// Extensions see every space of their profile, so their requests must
    /// reach those tabs too.
    pub(super) fn close_in_any_space(&mut self, id: ItemId) {
        if self.item_in_focused_scope(id) {
            let _ = self.close(id);
            return;
        }
        self.remove_tab_quietly(id);
    }

    /// Removes a tab without a successor choice of its own or a Recently
    /// Closed entry; a window that showed it falls back to its first tab.
    pub(super) fn remove_tab_quietly(&mut self, id: ItemId) {
        self.forget_removed_tab_state(id);
        let affected = self
            .windows
            .iter()
            .filter(|window| {
                window.active == Some(id)
                    || window.splits.as_ref().is_some_and(|tree| tree.contains(id))
            })
            .map(|window| (window.id, window.active == Some(id)))
            .collect::<Vec<_>>();
        self.native_openers.remove(&id);
        self.cancel_page_permission_for_item(id);
        self.forget_page_permission_documents_of_item(id);
        self.cancel_pending_presentation(id);
        self.cancel_favicon_attempt(id);
        if matches!(
            self.residency.discard_probes.get(&id),
            Some(PendingDiscardProbe::Closing { .. })
        ) {
            // Explicit close also retires a view whose discard was vetoed.
            self.cancel_discard_probe(id);
            self.residency.discard_probes.remove(&id);
            if let Some(queue) = &self.self_queue {
                queue.cancel_discard_probe(id);
            }
        } else {
            self.cancel_discard_probe(id);
        }
        let effects = self.items.remove(id);
        for (window_id, was_active) in affected {
            let replacement = self
                .windows
                .get(window_id)
                .filter(|_| was_active)
                .and_then(|window| self.restored_tab(window, None));
            if let Some(window) = self.windows.get_mut(window_id) {
                if let Some(tree) = window.splits.take() {
                    window.splits = tree.remove(id);
                }
                if was_active {
                    window.active = replacement;
                }
            }
            if let Some(replacement) = replacement {
                self.items.set_lifecycle(replacement, Lifecycle::Active);
            }
        }
        let _ = self.commit(effects);
    }

    pub(super) fn forget_removed_tab_state(&mut self, id: ItemId) {
        let mut pending = vec![id];
        for _ in 0..zephium_core::session::MAX_SESSION_ITEMS {
            let Some(item) = pending.pop() else {
                break;
            };
            self.recent_tabs.forget(item);
            self.tab_previews.forget(item);
            self.new_tab_destinations.remove(&item);
            self.sources.retain(|held| held != item);
            self.desk_end_tab(item);
            pending.extend_from_slice(self.items.children(item));
        }
    }

    pub(super) fn desk_end_tab(&mut self, tab: ItemId) {
        self.desk_leave_tab(tab);
        if let Some(profile) = self.profile_of_item(tab) {
            self.engine.forget_discarded_state(profile, Some(tab));
        }
    }

    /// What a closed tab leaves in Recently Closed. None for what is never
    /// reopened from there: a private tab, an Essential, a page without an
    /// address.
    pub(super) fn closed_record(
        &self,
        id: ItemId,
        now: Option<u64>,
    ) -> Option<zephium_core::session::PersistedClosedTab> {
        let item = self.items.get(id)?;
        let Placement::Space { space, section } = item.placement else {
            return None;
        };
        let profile = self.spaces.get(space)?.profile;
        if self.incognito_profile(profile) {
            return None;
        }
        let tab = item.tab()?;
        let position = (section == SpaceSection::Today && item.parent.is_none())
            .then(|| {
                self.items
                    .roots(item.placement)
                    .iter()
                    .position(|root| *root == id)
            })
            .flatten()
            .and_then(|at| u32::try_from(at).ok());
        Some(zephium_core::session::PersistedClosedTab {
            profile,
            space,
            url: tab.url.as_ref()?.to_string(),
            title: tab.title.clone(),
            zoom: tab.zoom,
            session_id: now.map(|_| zephium_core::ids::ClosedSessionId::generate()),
            closed_at_ms: now,
            position,
        })
    }

    pub(super) fn remember_closed(&mut self, record: zephium_core::session::PersistedClosedTab) {
        if self.recently_closed.len() == zephium_core::session::MAX_RECENTLY_CLOSED_TABS {
            self.recently_closed.remove(0);
        }
        let profile = record.profile;
        self.recently_closed.push(record);
        self.extension_sessions_changed(profile);
    }

    /// Reopens a closed tab of `profile`: the one named, else the newest, from
    /// whichever of its spaces it was in. It returns to that space when it
    /// still exists (the window follows it), else lands in the current one,
    /// and takes its old place among the open tabs when that place is still
    /// there. A fresh item/native identity is always allocated; the closed
    /// record is removed only after the logical item has been inserted.
    pub(super) fn restore_recently_closed_tab(
        &mut self,
        profile: ProfileId,
        named: Option<zephium_core::ids::ClosedSessionId>,
    ) -> Option<(ItemId, NativeWork)> {
        let current = self
            .windows
            .focused()
            .filter(|window| window.profile == profile)
            .map(|window| window.space)?;
        let position = self.recently_closed.iter().rposition(|entry| {
            entry.profile == profile && named.is_none_or(|id| entry.session_id == Some(id))
        })?;
        let entry = self.recently_closed[position].clone();
        let space = if self
            .spaces
            .get(entry.space)
            .is_some_and(|owner| owner.profile == profile)
        {
            entry.space
        } else {
            current
        };
        let today = Placement::Space {
            space,
            section: SpaceSection::Today,
        };
        let id = (0..8).find_map(|_| {
            let candidate = ItemId::generate();
            self.items.insert_tab(candidate, today).then_some(candidate)
        })?;
        if !self.items.set_committed_url_str(id, &entry.url) {
            let _ = self.items.remove(id);
            return None;
        }
        self.items.set_title(id, entry.title.clone());
        self.recently_closed.remove(position);
        self.extension_sessions_changed(profile);
        if let Some(before) = entry
            .position
            .and_then(|at| self.items.roots(today).get(at as usize).copied())
            .filter(|root| *root != id)
        {
            self.items.move_tab_to_root(id, today, Some(before));
        }
        let mut left_behind = None;
        let effects = if space == current {
            self.focus_tab(id)
        } else {
            let (effects, blank) = self.show_space_at(space, id);
            left_behind = blank;
            effects
        };
        // A New Tab that was only there to keep the desk from being empty
        // gives way to the page that comes back.
        let stand_in = self.windows.focused().and_then(|window| {
            let pool = self.successor_pool(window);
            (pool.len() == 2).then_some(pool).and_then(|pool| {
                pool.into_iter()
                    .find(|tab| *tab != id && self.is_untouched_new_tab(*tab))
            })
        });
        let native = self.commit(effects);
        for stale in left_behind.into_iter().chain(stand_in) {
            self.close_in_any_space(stale);
        }
        Some((id, native))
    }

    /// Removes a failed native leaf from the retained split immediately. A
    /// create failure may arrive after `operation_split`/`apply_drop` has
    /// committed its optimistic topology; retaining that leaf would let a
    /// later single-tab retry silently resurrect the old group.
    pub(super) fn collapse_failed_split_leaf(&mut self, id: ItemId) -> bool {
        let Some((tree, failed_was_active)) = self.windows.focused().and_then(|window| {
            window
                .splits
                .as_ref()
                .filter(|tree| tree.contains(id))
                .cloned()
                .map(|tree| (tree, window.active == Some(id)))
        }) else {
            return false;
        };
        self.drop_divider();
        let remaining = tree.remove(id);
        let replacement = self
            .windows
            .focused()
            .filter(|_| failed_was_active)
            .and_then(|window| {
                let remaining = remaining.as_ref()?;
                self.visible_tab_order(window)
                    .into_iter()
                    .find(|candidate| {
                        remaining.contains(*candidate)
                            && self.items.tab(*candidate).is_some_and(TabState::has_view)
                    })
            });
        if let Some(window) = self.windows.focused_mut() {
            window.splits = remaining;
            if replacement.is_some() {
                // `focus_tab` owns lifecycle/recent bookkeeping below.
                window.active = None;
            }
        }
        if let Some(replacement) = replacement {
            // The replacement was selected from live split leaves, so this
            // normally emits no construction effect. Keep the invariant even
            // if future lifecycle states add another recoverable resident.
            let effects = self.focus_tab(replacement);
            let _ = self.apply(effects);
        }
        true
    }

    pub(super) fn apply_drop(
        &mut self,
        target: ItemId,
        dropped: ItemId,
        edge: Edge,
    ) -> OperationDisposition {
        let Some((profile, space)) = self.windows.focused().map(|win| (win.profile, win.space))
        else {
            return operation_result(OperationOutcome::Rejected, OperationReason::NoFocusedWindow);
        };
        if !self.item_in_scope(target, profile, space)
            || !self.item_in_scope(dropped, profile, space)
        {
            return operation_result(OperationOutcome::Rejected, OperationReason::InvalidScope);
        }
        if [target, dropped].into_iter().any(|id| {
            self.items
                .tab(id)
                .is_some_and(|tab| tab.content != zephium_core::item::TabContent::Web)
        }) {
            return operation_result(
                OperationOutcome::Rejected,
                OperationReason::LayoutUnavailable,
            );
        }
        if target == dropped {
            return operation_result(OperationOutcome::NoOp, OperationReason::StateUnchanged);
        }
        let Some(mut tree) = self.pane_tree() else {
            return operation_result(
                OperationOutcome::Rejected,
                OperationReason::LayoutUnavailable,
            );
        };
        if !self.pane_in_scope(&tree, profile, space) || tree.tabs().len() >= MAX_VISIBLE_PANES {
            return operation_result(
                OperationOutcome::Rejected,
                OperationReason::LayoutUnavailable,
            );
        }
        if tree.contains(dropped) {
            return operation_result(OperationOutcome::NoOp, OperationReason::StateUnchanged);
        }
        let effects = self.items.ensure_view(dropped);
        let mut native = self.apply(effects);
        if !self.items.tab(dropped).is_some_and(TabState::has_view) {
            // Match `operation_split`: synchronous native refusal must leave
            // the previously rendered topology authoritative.
            return mutation_result(native);
        }
        self.touch(dropped);
        if !tree.split(target, dropped, edge.axis(), edge.before()) {
            return operation_result(OperationOutcome::NoOp, OperationReason::StateUnchanged);
        }
        if let Some(win) = self.windows.focused_mut() {
            win.splits = Some(tree);
        }
        native.merge(self.commit(Vec::new()));
        mutation_result(native)
    }

    pub(super) fn adopt_linked_native_tab(
        &mut self,
        source: ItemId,
        child: ItemId,
        foreground: bool,
        adoption: zephium_core::ports::engine::NativeTabAdoption,
    ) {
        if self.mini_window_of(source).is_some() {
            self.adopt_linked_mini(source, child, foreground, adoption);
            return;
        }
        let Some((profile, space)) = self.windows.focused().map(|win| (win.profile, win.space))
        else {
            return;
        };
        if !self.item_in_scope(source, profile, space)
            || self.items.view_ids().len() >= LIVE_VIEW_ABSOLUTE_LIMIT
            || self.items.get(child).is_some()
        {
            return;
        }
        if !self.items.insert_tab(
            child,
            Placement::Space {
                space,
                section: SpaceSection::Today,
            },
        ) {
            return;
        }
        if !self.items.adopt_native_view(child) {
            let _ = self.items.remove(child);
            return;
        }
        self.record_view_creation(child);
        self.items.clear_blocked_popup(source);
        self.project_tab(source);
        self.native_openers.insert(
            child,
            NativeOpener {
                source,
                activate_when_presentable: foreground,
            },
        );
        let placement = Placement::Space {
            space,
            section: SpaceSection::Today,
        };
        let siblings = self.items.roots(placement);
        let next = siblings
            .iter()
            .position(|id| *id == source)
            .and_then(|index| siblings.get(index + 1))
            .copied();
        self.items.move_tab_to_root(child, placement, next);
        self.home_link_opened(source, child);
        // Keep the source selected while the native response is unresolved.
        // A download never presents a document and therefore never selects
        // this transient tab or flashes the privileged New Tab surface.
        self.commit(Vec::new());
        adoption.finish(true);
    }

    pub(super) fn activate_presented_native_tab(&mut self, child: ItemId) {
        let source = self.native_openers.get_mut(&child).and_then(|opener| {
            std::mem::take(&mut opener.activate_when_presentable).then_some(opener.source)
        });
        if source.is_some_and(|source| {
            self.windows
                .focused()
                .is_some_and(|window| window.active == Some(source))
        }) {
            let effects = self.focus_tab(child);
            self.commit(effects);
        }
    }

    /// Internal native ownership settlement, including after a space switch.
    /// User-facing Close retains its focused-scope authorization above.
    pub(super) fn close_owned_native_tab(&mut self, child: ItemId) {
        let Some(opener) = self.native_openers.remove(&child) else {
            #[cfg(target_os = "windows")]
            if self.extension_document_may_close(child) {
                self.close_in_any_space(child);
            }
            return;
        };
        if self.item_in_focused_scope(child) {
            if self.windows.focused().is_some_and(|window| {
                window.active == Some(child)
                    && self.visible_tab_order(window).contains(&opener.source)
            }) {
                let effects = self.focus_tab(opener.source);
                self.commit(effects);
            }
            self.close(child);
            return;
        }
        self.close_in_any_space(child);
    }

    /// `x`/`y` are window coords (the desktop layer normalizes per platform).
    /// window.open / target=_blank lands as a new Today tab next to its
    /// source, routed through the same navigation policy. The split group
    /// survives: the new tab shows alone, the group stays a tab away.
    pub(super) fn open_linked_tab(&mut self, source: ItemId, url: &str) {
        if self.mini_window_of(source).is_some() {
            if !self.open_linked_mini(source, url) {
                self.open_mini_link_as_tab(source, url);
            }
            return;
        }
        let Some((profile, space)) = self.windows.focused().map(|win| (win.profile, win.space))
        else {
            return;
        };
        if !self.item_in_scope(source, profile, space) {
            return;
        }
        let id = ItemId::generate();
        if !self.items.insert_tab(
            id,
            Placement::Space {
                space,
                section: SpaceSection::Today,
            },
        ) {
            return;
        }
        self.home_link_opened(source, id);
        let mut fx = self.focus_tab(id);
        fx.extend(self.items.navigate(id, url));
        self.commit(fx);
    }

    /// A new Today tab of `space` for an ordinary web page, right after
    /// `after` when that tab is a root of the same Today, never focused:
    /// the active tab, window focus and split stay as they are.
    #[cfg(test)]
    pub(super) fn open_background_tab(
        &mut self,
        profile: ProfileId,
        space: SpaceId,
        after: Option<ItemId>,
        url: &str,
    ) -> Option<ItemId> {
        self.open_page_tab(profile, space, after, url, false)
    }

    pub(super) fn open_page_tab(
        &mut self,
        profile: ProfileId,
        space: SpaceId,
        after: Option<ItemId>,
        url: &str,
        focus: bool,
    ) -> Option<ItemId> {
        let url = url::Url::parse(url.trim())
            .ok()
            .filter(|u| matches!(u.scheme(), "http" | "https"))?;
        self.open_admitted_tab(profile, space, after, &url, focus)
    }

    pub(super) fn open_admitted_tab(
        &mut self,
        profile: ProfileId,
        space: SpaceId,
        after: Option<ItemId>,
        url: &url::Url,
        focus: bool,
    ) -> Option<ItemId> {
        if !navigation::is_allowed(url) {
            return None;
        }
        if self.incognito_profile(profile)
            || self.profile_deletion_quarantines(profile)
            || self
                .windows
                .focused()
                .is_none_or(|win| win.profile != profile)
            || self
                .spaces
                .get(space)
                .is_none_or(|owner| owner.profile != profile)
        {
            return None;
        }
        let today = Placement::Space {
            space,
            section: SpaceSection::Today,
        };
        let id = ItemId::generate();
        if !self.items.insert_tab(id, today) {
            return None;
        }
        let next = after.and_then(|after| {
            let roots = self.items.roots(today);
            let at = roots.iter().position(|root| *root == after)?;
            roots.get(at + 1).copied().filter(|next| *next != id)
        });
        if let Some(next) = next {
            self.items.move_tab_to_root(id, today, Some(next));
        }
        let mut effects = if focus {
            self.focus_tab(id)
        } else {
            Default::default()
        };
        effects.extend(self.items.navigate(id, url.as_str()));
        let native = self.commit(effects);
        // A view the engine refused and no capacity wait explains is a dead
        // tab; nothing was opened.
        if native.rejected
            && self.items.tab(id).is_some_and(|tab| !tab.has_view())
            && self.capacity_presentation(id).is_none()
        {
            self.close_in_any_space(id);
            return None;
        }
        Some(id)
    }
}

/// Wall-clock now in Unix milliseconds, within the range persisted times use.
pub(super) fn unix_millis() -> Option<u64> {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()
        .and_then(|elapsed| u64::try_from(elapsed.as_millis()).ok())
        .filter(|ms| (1_000..=zephium_core::session::MAX_EXACT_MS).contains(ms))
}

#[cfg(test)]
mod tests {
    use super::restored_tab_is_new_tab_destination;
    use url::Url;

    #[test]
    fn restored_destination_matches_www_redirects() {
        for (destination, restored) in [
            ("https://google.com/", "https://www.google.com/"),
            ("https://www.google.com/", "https://google.com/"),
            ("http://google.com/", "https://www.google.com/"),
        ] {
            assert!(
                restored_tab_is_new_tab_destination(
                    &Url::parse(destination).unwrap(),
                    &Url::parse(restored).unwrap(),
                ),
                "{destination} and {restored}",
            );
        }
    }

    #[test]
    fn restored_destination_rejects_other_url_changes() {
        for (destination, restored) in [
            ("https://google.com/", "https://www.google.com/other"),
            ("https://google.com/", "https://www.google.com/?q=1"),
            ("https://google.com/", "https://www.google.com/#top"),
            ("https://google.com/", "https://www.google.com:8443/"),
            ("https://google.com/", "http://www.google.com/"),
            ("https://google.com/", "https://www.www.google.com/"),
            ("https://www.com/", "https://com/"),
            ("https://www.com./", "https://com./"),
            ("http://127.0.0.1/", "https://127.0.0.1/"),
            ("https://google.com/", "https://user@www.google.com/"),
            (
                "https://user:one@google.com/",
                "https://user:two@www.google.com/",
            ),
        ] {
            assert!(
                !restored_tab_is_new_tab_destination(
                    &Url::parse(destination).unwrap(),
                    &Url::parse(restored).unwrap(),
                ),
                "{destination} and {restored}",
            );
        }
    }
}
