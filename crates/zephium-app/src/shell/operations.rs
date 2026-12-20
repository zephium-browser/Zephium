//! Accepted user-operation interpretation and completion disposition.

use super::*;

impl Shell {
    pub(super) fn handle_operation(&mut self, command: Command) -> OperationDisposition {
        match command {
            Command::StopMediaCapture { item, navigation } => {
                self.operation_stop_media_capture(item, navigation)
            }
            Command::SetTabMuted { id, muted } => self.operation_set_tab_muted(id, muted),
            Command::MediaPlayer { id, action } => self.operation_media_player(id, action),
            Command::ShowBrowserPage(page) => self.operation_show_browser_page(page),
            Command::WorkPaneShow { target, rect } => self.operation_work_pane_show(target, rect),
            Command::WorkPaneHide => self.operation_work_pane_hide(),
            Command::Open => self.operation_open(),
            Command::Activate(id) => self.operation_activate(id),
            Command::Close(id) => self.operation_close(id),
            Command::SetTabEssential {
                id,
                essential,
                before,
            } => self.operation_set_tab_essential(id, essential, before),
            Command::KeepSite(id) => self.operation_keep_site(&id),
            Command::ReleaseSite(id) => self.operation_release_site(&id),
            Command::RenameFocusedProfile(name) => self.operation_rename_focused_profile(&name),
            Command::CreateProfile {
                name,
                avatar,
                photo,
                switch,
            } => self.operation_create_profile(&name, avatar, photo, switch),
            Command::SwitchProfile(profile) => self.operation_switch_profile(profile),
            Command::RenameProfile { profile, name } => {
                self.operation_rename_profile(profile, &name)
            }
            Command::SetProfileAvatar {
                profile,
                avatar,
                photo,
            } => self.operation_set_profile_avatar(profile, avatar, photo),
            Command::Navigate { id, input } => self.operation_navigate(id, input),
            Command::Reload(id) => self.operation_reload(id),
            Command::AnswerPageRequest {
                id,
                request,
                decision,
            } => self.operation_answer_page_request(id, request, decision),
            Command::AnswerHttpAuth {
                id,
                request,
                credentials,
            } => self.operation_answer_http_auth(id, request, credentials),
            Command::ContinuePastCertificate(id) => self.operation_continue_past_certificate(id),
            Command::ContinuePastBlock { id, url } => self.operation_continue_past_block(id, &url),
            Command::LeaveBlockedPage(id) => self.operation_leave_blocked_page(id),
            Command::GoBack(id) => self.operation_history(id, false),
            Command::GoForward(id) => self.operation_history(id, true),
            Command::GoToHistoryEntry { id, offset, url } => {
                self.operation_go_to_history_entry(id, offset, url)
            }
            Command::SplitWith { other, axis } => self.operation_split(other, axis),
            Command::SplitLeft { other } => self.operation_split_left(other),
            Command::Unsplit => self.operation_unsplit(),
            Command::LeaveSplit(id) => self.operation_leave_split(id),
            Command::TabAction { id, action } => self.operation_tab_action(id, action),
            Command::Space(command) => self.operation_space(*command),
            Command::DropTab { id, x, y } => self.operation_drop_tab(id, x, y),
            Command::DividerRelease { x, y } => self.operation_divider_release(x.zip(y)),
            Command::DividerEqualize => self.operation_divider_equalize(),
            Command::Run(id) => self.operation_run_command(&id),
            Command::RunSearchAction {
                context,
                action,
                background,
                replace,
                new_mini,
            } => self.operation_run_search_action(*context, action, background, replace, new_mini),
            Command::InvokeExtensionAction {
                runtime,
                revision,
                anchor,
                menu,
            } => self.operation_invoke_extension_action(runtime, revision, anchor, menu),
            Command::OpenUrl { input, new_tab } => self.operation_open_url(input, new_tab),
            Command::Mini { window, action } => self.mini_action(window, action),
            Command::SetAppSetting { key, value } => self.operation_set_app_setting(key, value),
            #[cfg(feature = "work-planning")]
            Command::SetWorkScreenshots(change) => self.operation_set_work_screenshots(change),
            Command::Focus(control) => self.operation_focus(control),
            Command::RetryContentPolicy {
                profile,
                failed_generation,
            } => self.operation_retry_content_policy(profile, failed_generation),
            Command::RetryFocusedContentPolicy { failed_generation } => {
                let Some(profile) = self.focused_storage_profile() else {
                    return operation_result(
                        OperationOutcome::Rejected,
                        OperationReason::NoFocusedWindow,
                    );
                };
                self.operation_retry_content_policy(profile, failed_generation)
            }
            _ => operation_result(
                OperationOutcome::Rejected,
                OperationReason::UnsupportedCommand,
            ),
        }
    }

    pub(super) fn operation_stop_media_capture(
        &mut self,
        item: ItemId,
        navigation: NavigationPresentationId,
    ) -> OperationDisposition {
        if !self.item_in_focused_scope(item)
            || !self.items.tab(item).is_some_and(|tab| {
                tab.capture
                    .is_some_and(|(current, state)| current == navigation && state.is_capturing())
            })
        {
            return operation_result(OperationOutcome::Rejected, OperationReason::InvalidScope);
        }
        if self.engine.stop_media_capture(item, navigation) == NativeDispatch::Scheduled {
            operation_result(
                OperationOutcome::Deferred,
                OperationReason::NativeWorkPending,
            )
        } else {
            operation_result(
                OperationOutcome::NativeAdmissionFailed,
                OperationReason::NativeDispatchRejected,
            )
        }
    }

    pub(super) fn operation_set_tab_essential(
        &mut self,
        id: ItemId,
        essential: bool,
        before: Option<ItemId>,
    ) -> OperationDisposition {
        if !self.item_in_focused_scope(id) {
            return operation_result(OperationOutcome::Rejected, OperationReason::InvalidScope);
        }
        let Some(window) = self.windows.focused() else {
            return operation_result(OperationOutcome::Rejected, OperationReason::NoFocusedWindow);
        };
        let placement = if essential {
            Placement::Favorites {
                space: window.space,
            }
        } else {
            Placement::Space {
                space: window.space,
                section: SpaceSection::Today,
            }
        };
        if before.is_some_and(|before| !self.item_in_focused_scope(before)) {
            return operation_result(OperationOutcome::Rejected, OperationReason::InvalidScope);
        }
        if !self.items.move_tab_to_root(id, placement, before) {
            return operation_result(OperationOutcome::Rejected, OperationReason::InvalidInput);
        }
        mutation_result(self.commit(Vec::new()))
    }

    pub(super) fn operation_tab_action(
        &mut self,
        id: ItemId,
        action: TabAction,
    ) -> OperationDisposition {
        if !self.item_in_focused_scope(id) {
            return operation_result(OperationOutcome::Rejected, OperationReason::InvalidScope);
        }
        match action {
            TabAction::Duplicate => self.operation_duplicate(id),
            TabAction::Bookmark => self.operation_bookmark_page(Some(id)),
            TabAction::CloseOthers => self.operation_close_around(id, false),
            TabAction::CloseBelow => self.operation_close_around(id, true),
        }
    }

    fn operation_duplicate(&mut self, id: ItemId) -> OperationDisposition {
        match self.duplicate_tab(id) {
            Ok((_, native)) => mutation_result(native),
            Err(disposition) => disposition,
        }
    }

    /// Opens a copy of `id`'s page right after it in the focused space.
    pub(super) fn duplicate_tab(
        &mut self,
        id: ItemId,
    ) -> Result<(ItemId, NativeWork), OperationDisposition> {
        let Some(url) = self
            .items
            .tab(id)
            .filter(|tab| tab.content == zephium_core::item::TabContent::Web)
            .and_then(|tab| tab.url.as_ref())
            .map(ToString::to_string)
        else {
            return Err(operation_result(
                OperationOutcome::NoOp,
                OperationReason::InvalidInput,
            ));
        };
        let Some(space) = self.windows.focused().map(|window| window.space) else {
            return Err(operation_result(
                OperationOutcome::Rejected,
                OperationReason::NoFocusedWindow,
            ));
        };
        let Some((copy, mut effects)) = self.open_tab_with_id() else {
            return Err(operation_result(
                OperationOutcome::Rejected,
                OperationReason::ItemLimitReached,
            ));
        };
        let today = Placement::Space {
            space,
            section: SpaceSection::Today,
        };
        let roots = self.items.roots(today);
        if let Some(at) = roots.iter().position(|root| *root == id) {
            let before = roots[at + 1..].iter().copied().find(|root| *root != copy);
            self.items.move_tab_to_root(copy, today, before);
        }
        effects.extend(self.items.navigate(copy, &url));
        Ok((copy, self.commit(effects)))
    }

    /// Closes the space's open tabs other than `id`, or only those after it.
    /// Kept and pinned tabs stay, as they do when a day's tabs are cleared.
    fn operation_close_around(&mut self, id: ItemId, below: bool) -> OperationDisposition {
        let Some((space, active)) = self
            .windows
            .focused()
            .map(|window| (window.space, window.active))
        else {
            return operation_result(OperationOutcome::Rejected, OperationReason::NoFocusedWindow);
        };
        let today = self.today_tabs(space);
        let closing: Vec<ItemId> = if below {
            let Some(at) = today.iter().position(|tab| *tab == id) else {
                return operation_result(OperationOutcome::NoOp, OperationReason::InvalidScope);
            };
            today[at + 1..].to_vec()
        } else {
            today.into_iter().filter(|tab| *tab != id).collect()
        };
        if closing.is_empty() {
            return operation_result(OperationOutcome::NoOp, OperationReason::StateUnchanged);
        }
        let mut native = NativeWork::default();
        // Hand the window to the tab that stays first, so closing the one in
        // front never wakes each of the others in turn on its way out.
        if active.is_some_and(|active| closing.contains(&active)) {
            let effects = self.focus_tab(id);
            native.merge(self.commit(effects));
        }
        for tab in closing {
            native.merge(self.close(tab));
        }
        mutation_result(native)
    }

    /// A tab dragged out of a split stands alone; a split left with one tab
    /// is no split at all.
    pub(super) fn operation_leave_split(&mut self, id: ItemId) -> OperationDisposition {
        if !self.item_in_focused_scope(id) {
            return operation_result(OperationOutcome::Rejected, OperationReason::InvalidScope);
        }
        let Some(win) = self.windows.focused_mut() else {
            return operation_result(OperationOutcome::Rejected, OperationReason::NoFocusedWindow);
        };
        let Some(tree) = win.splits.take_if(|tree| tree.contains(id)) else {
            return operation_result(OperationOutcome::NoOp, OperationReason::StateUnchanged);
        };
        win.splits = tree.remove(id).filter(|rest| rest.tabs().len() > 1);
        self.drop_divider();
        mutation_result(self.commit(Vec::new()))
    }

    fn operation_invoke_extension_action(
        &mut self,
        runtime: zephium_core::extensions::ExtensionRuntimeInstance,
        revision: zephium_core::extensions::ExtensionActionRevision,
        anchor: zephium_core::extensions::ExtensionPopupAnchor,
        menu: Option<std::sync::Arc<[zephium_core::extensions::ExtensionButtonMenuRow]>>,
    ) -> OperationDisposition {
        match self.dispatch_extension_action(runtime, revision, anchor, menu) {
            Ok(_) => operation_result(
                OperationOutcome::Deferred,
                OperationReason::NativeWorkPending,
            ),
            Err(
                reason @ zephium_core::extensions::ExtensionActionRejection::NativeAdmissionFailed,
            ) => {
                crate::diagnostic!(
                    "extensions: toolbar action synchronously rejected with typed reason {reason:?}"
                );
                self.project_extension_action_failure(runtime.profile(), None, reason);
                operation_result(
                    OperationOutcome::NativeAdmissionFailed,
                    OperationReason::NativeDispatchRejected,
                )
            }
            Err(
                reason @ (zephium_core::extensions::ExtensionActionRejection::UnsupportedPlatform
                | zephium_core::extensions::ExtensionActionRejection::PopupUnavailable),
            ) => {
                crate::diagnostic!(
                    "extensions: toolbar action synchronously rejected with typed reason {reason:?}"
                );
                self.project_extension_action_failure(runtime.profile(), None, reason);
                operation_result(
                    OperationOutcome::Rejected,
                    OperationReason::UnsupportedCommand,
                )
            }
            Err(reason) => {
                crate::diagnostic!(
                    "extensions: toolbar action synchronously rejected with typed reason {reason:?}"
                );
                self.project_extension_action_failure(runtime.profile(), None, reason);
                operation_result(OperationOutcome::Rejected, OperationReason::InvalidScope)
            }
        }
    }

    pub(super) fn operation_open(&mut self) -> OperationDisposition {
        if self.active_browser_page().is_some() && !self.browser_return_ready {
            self.browser_after_return = Some(Box::new(Command::Open));
            return self.operation_show_browser_page(None);
        }

        if self.windows.focused().is_none() {
            return operation_result(OperationOutcome::Rejected, OperationReason::NoFocusedWindow);
        }
        let Some((_id, effects)) = self.open_new_tab_with_id() else {
            return operation_result(
                OperationOutcome::Rejected,
                OperationReason::ItemLimitReached,
            );
        };
        mutation_result(self.commit(effects))
    }

    /// Opens an address in the focused window without naming a tab, which the
    /// launcher panel and the history surfaces cannot do.
    pub(super) fn operation_open_url(
        &mut self,
        input: String,
        new_tab: bool,
    ) -> OperationDisposition {
        let Some(input) = self
            .search
            .shortcuts
            .resolve(&input, self.search.engine, &self.search.custom_url)
            .map(|url| url.to_string())
        else {
            return operation_result(OperationOutcome::Rejected, OperationReason::InvalidInput);
        };
        // Work hands an address back to Browse rather than opening it behind itself.
        if (self.active_browser_page() == Some(crate::BrowserPage::Work)
            || (new_tab && self.active_browser_page().is_some()))
            && !self.browser_return_ready
        {
            self.browser_after_return = Some(Box::new(Command::OpenUrl { input, new_tab }));
            return self.operation_show_browser_page(None);
        }
        let Some(active) = self.windows.focused().map(|window| window.active) else {
            return operation_result(OperationOutcome::Rejected, OperationReason::NoFocusedWindow);
        };
        if let Some(id) = active.filter(|_| !new_tab) {
            // Navigating in place also returns from a browser page, which is
            // what opening a row from the history library should do.
            return self.operation_navigate(id, input);
        }
        self.open_url_in_new_tab_at(input, self.tab_preferences.new_position)
    }

    /// `input` is already a classified address.
    fn open_url_in_new_tab_at(
        &mut self,
        input: String,
        position: tabs::NewTabPosition,
    ) -> OperationDisposition {
        if self.tab_preferences.switch_to_open {
            if let Some(open) = self.open_tab_for(&input) {
                return self.operation_activate(open);
            }
        }
        let Some((id, mut effects)) = self.open_tab_at(position) else {
            // Reaching the bounded item limit must not repurpose and navigate
            // the caller's existing active tab.
            return operation_result(
                OperationOutcome::Rejected,
                OperationReason::ItemLimitReached,
            );
        };
        effects.extend(self.items.navigate(id, &input));
        mutation_result(self.commit(effects))
    }

    /// Opens an address in a new tab of the focused window without selecting
    /// it, as a modified click on a link does.
    /// Finds in the page in front. Moving to another page ends the search in
    /// the one before, so its highlights never linger out of sight.
    pub(super) fn find_in_page(
        &mut self,
        request: Option<zephium_core::ports::engine::FindRequest>,
    ) {
        let page = if self.active_browser_page().is_some() {
            self.work_pane_tab()
        } else {
            self.windows.focused().and_then(|window| window.active)
        };
        if let Some(previous) = self
            .find_target
            .filter(|previous| Some(*previous) != page || request.is_none())
        {
            let _ = self.engine.find(previous, None);
            self.find_target = None;
        }
        let Some(request) = request else {
            return;
        };
        let Some(page) = page else {
            (self.emit)(Projection::FindResult(zephium_ipc::FindResultView {
                query: request.query,
                matches: 0,
                active: None,
            }));
            return;
        };
        if self.engine.find(page, Some(request.clone()))
            != zephium_core::ports::engine::NativeDispatch::Rejected
        {
            self.find_target = Some(page);
        } else {
            self.find_target = None;
            (self.emit)(Projection::FindResult(zephium_ipc::FindResultView {
                query: request.query,
                matches: 0,
                active: None,
            }));
        }
    }

    /// Opens what another application handed over, each in its own tab and
    /// the last one in front, the way a clicked link opens elsewhere. With
    /// mini windows chosen, each opens in one and the main window is left
    /// as it was; a link no mini window can take still opens as a tab.
    pub(super) fn open_external(&mut self, urls: Vec<String>) {
        let limit = zephium_core::navigation::MAX_EXTERNAL_TARGETS;
        if !self.bootstrapped {
            let room = limit.saturating_sub(self.pending_external.len());
            self.pending_external.extend(urls.into_iter().take(room));
            return;
        }
        let mut urls: Vec<String> = urls.into_iter().take(limit).collect();
        if self.external_links_open_mini() {
            urls.retain(|url| {
                zephium_core::navigation::external_target(url)
                    .is_some_and(|url| !self.open_mini(url.to_string()))
            });
            if urls.is_empty() {
                return;
            }
        }
        // Another application's link is not a private page: it opens with
        // the regular tabs, the way a private window leaves it to another.
        if self.private_shown() {
            let _ = self.operation_leave_private();
        }
        // A browser page in front hands the whole batch to Browse at once.
        if self.active_browser_page().is_some() && !self.browser_return_ready {
            self.browser_after_return = Some(Box::new(Command::OpenExternal(urls)));
            let _ = self.operation_show_browser_page(None);
            return;
        }
        let position = self
            .tab_preferences
            .external_position
            .unwrap_or(self.tab_preferences.new_position);
        let mut opened = false;
        for url in urls {
            if let Some(url) = zephium_core::navigation::external_target(&url) {
                let _ = self.open_url_in_new_tab_at(url.to_string(), position);
                opened = true;
            }
        }
        if opened {
            (self.emit)(Projection::ExternalTabsOpened);
        }
    }

    /// Opens the startup list. The tab launch put in front is the first
    /// page's, the rest follow it, and the first stays in front.
    pub(super) fn open_startup_pages(&mut self) {
        let mut pages = self.tab_preferences.startup_pages.clone().into_iter();
        let blank = self
            .windows
            .focused()
            .and_then(|window| window.active)
            .filter(|id| self.items.tab(*id).is_some_and(|tab| tab.url.is_none()));
        let Some(first) = pages.next() else {
            return;
        };
        let front = match blank {
            Some(id) => {
                let effects = self.items.navigate(id, &first);
                let _ = self.commit(effects);
                Some(id)
            }
            None => {
                let _ = self.open_url_in_new_tab_at(first, tabs::NewTabPosition::End);
                self.windows.focused().and_then(|window| window.active)
            }
        };
        for page in pages {
            let _ = self.open_url_in_new_tab_at(page, tabs::NewTabPosition::End);
        }
        if let Some(front) = front {
            let _ = self.operation_activate(front);
        }
    }

    pub(super) fn operation_open_url_background(&mut self, input: String) -> OperationDisposition {
        let Some(input) = self
            .search
            .shortcuts
            .resolve(&input, self.search.engine, &self.search.custom_url)
            .map(|url| url.to_string())
        else {
            return operation_result(OperationOutcome::Rejected, OperationReason::InvalidInput);
        };
        let Some((profile, space)) = self
            .windows
            .focused()
            .map(|window| (window.profile, window.space))
        else {
            return operation_result(OperationOutcome::Rejected, OperationReason::NoFocusedWindow);
        };
        let id = ItemId::generate();
        if self.profile_deletion_quarantines(profile)
            || !self.items.insert_tab(
                id,
                Placement::Space {
                    space,
                    section: SpaceSection::Today,
                },
            )
        {
            return operation_result(
                OperationOutcome::Rejected,
                OperationReason::ItemLimitReached,
            );
        }
        let effects = self.items.navigate(id, &input);
        mutation_result(self.commit(effects))
    }

    pub(super) fn operation_activate(&mut self, id: ItemId) -> OperationDisposition {
        if !self.item_in_focused_scope(id) {
            return operation_result(OperationOutcome::Rejected, OperationReason::InvalidScope);
        }
        let active = self.windows.focused().and_then(|window| window.active);
        if self.items.tab(id).is_some_and(|tab| {
            tab.content
                == zephium_core::item::TabContent::BrowserOwned(
                    zephium_core::item::BrowserOwnedTab::Extensions,
                )
        }) {
            if self.active_browser_page() == Some(crate::BrowserPage::Settings) {
                self.browser_extensions_return = Some(crate::BrowserPage::Settings);
            }
        } else {
            self.browser_extensions_return = None;
        }
        if active == Some(id)
            && self
                .items
                .tab(id)
                .is_some_and(|tab| tab.content != zephium_core::item::TabContent::Web)
        {
            self.touch(id);
            return operation_result(OperationOutcome::NoOp, OperationReason::StateUnchanged);
        }
        if self.active_browser_page().is_some()
            && !self.browser_return_ready
            && self.items.tab(id).is_some_and(|tab| {
                !matches!(tab.content, zephium_core::item::TabContent::BrowserOwned(_))
            })
        {
            self.browser_after_return = Some(Box::new(Command::Activate(id)));
            return self.operation_show_browser_page(None);
        }
        if self.items.tab(id).is_some_and(|tab| {
            matches!(tab.content, zephium_core::item::TabContent::BrowserOwned(_))
        }) {
            self.browser_page = None;
        }
        let has_view = self.items.tab(id).is_some_and(TabState::has_view);
        let discard_closing = matches!(
            self.residency.discard_probes.get(&id),
            Some(PendingDiscardProbe::Closing { .. })
        );
        if active == Some(id) && has_view && !discard_closing {
            self.touch(id);
            return operation_result(OperationOutcome::NoOp, OperationReason::StateUnchanged);
        }
        let effects = self.focus_tab(id);
        let native = self.commit(effects);
        if discard_closing {
            operation_result(
                OperationOutcome::Deferred,
                OperationReason::DiscardCompletionPending,
            )
        } else {
            mutation_result(native)
        }
    }

    pub(super) fn operation_close(&mut self, id: ItemId) -> OperationDisposition {
        if !self.item_in_focused_scope(id) {
            return operation_result(OperationOutcome::Rejected, OperationReason::InvalidScope);
        }
        if self.is_lone_new_tab(id) {
            return operation_result(OperationOutcome::NoOp, OperationReason::StateUnchanged);
        }
        if self.items.tab(id).is_some_and(|tab| {
            tab.content
                == zephium_core::item::TabContent::BrowserOwned(
                    zephium_core::item::BrowserOwnedTab::Extensions,
                )
        }) {
            self.browser_extensions_return = None;
        }
        if !self.browser_return_ready
            && self
                .windows
                .focused()
                .is_some_and(|window| window.active == Some(id))
            && self
                .items
                .tab(id)
                .is_some_and(|tab| tab.content != zephium_core::item::TabContent::Web)
        {
            self.browser_after_return = Some(Box::new(Command::Close(id)));
            return self.request_browser_return();
        }
        let discard_closing = matches!(
            self.residency.discard_probes.get(&id),
            Some(PendingDiscardProbe::Closing { .. })
        );
        let native = self.close(id);
        if discard_closing && !native.rejected {
            operation_result(
                OperationOutcome::Deferred,
                OperationReason::DiscardCompletionPending,
            )
        } else {
            mutation_result(native)
        }
    }

    pub(super) fn operation_navigate(&mut self, id: ItemId, input: String) -> OperationDisposition {
        if self.active_browser_page().is_some()
            && !self.browser_return_ready
            && !self.work_pane_shows(id)
        {
            self.browser_after_return = Some(Box::new(
                if self.items.tab(id).is_some_and(|tab| {
                    matches!(tab.content, zephium_core::item::TabContent::BrowserOwned(_))
                }) {
                    Command::OpenUrl {
                        input,
                        new_tab: true,
                    }
                } else {
                    Command::Navigate { id, input }
                },
            ));
            return self.operation_show_browser_page(None);
        }

        if !self.item_in_focused_scope(id) {
            return operation_result(OperationOutcome::Rejected, OperationReason::InvalidScope);
        }
        if self
            .items
            .tab(id)
            .is_some_and(|tab| tab.content != zephium_core::item::TabContent::Web)
        {
            // The address field never turns a browser-owned or extension-owned
            // principal into an ordinary site. Navigate in a fresh web tab.
            return self.operation_open_url(input, true);
        }
        // An inline search is a deliberate submission, so remember the
        // phrase for future completion. Shortcut-prefixed searches keep their
        // own meaning and are not folded into plain query history.
        let searched = (zephium_core::navigation::is_query(&input)
            && self.search.shortcuts.parse(&input).shortcut.is_none())
        .then(|| input.trim().to_owned());
        let Some(input) = self
            .search
            .shortcuts
            .resolve(&input, self.search.engine, &self.search.custom_url)
            .map(|url| url.to_string())
        else {
            return operation_result(OperationOutcome::Rejected, OperationReason::InvalidInput);
        };
        if let Some(query) = searched {
            if let Some(profile) = self
                .storage_profile_of_item(id)
                .or_else(|| self.focused_storage_profile())
            {
                if self
                    .storage_profile_kind(profile)
                    .is_none_or(|kind| kind != ProfileKind::Incognito)
                {
                    self.store.record_search(profile, query, input.clone());
                }
            }
        }
        if let Some(context) = self
            .search
            .context
            .as_ref()
            .filter(|context| context.session_id.starts_with(&format!("newtab:{id}:")))
        {
            let session = context.session_id.clone();
            self.cancel_scoped_search(&session);
        }
        if let Some(PendingDiscardProbe::Closing {
            probe,
            recreate,
            deferred_navigation,
            reload_on_refusal,
            ..
        }) = self.residency.discard_probes.get_mut(&id)
        {
            *recreate = true;
            *deferred_navigation = Some(input);
            *reload_on_refusal = false;
            self.engine.cancel_discard(id, *probe);
            return operation_result(
                OperationOutcome::Deferred,
                OperationReason::DiscardCompletionPending,
            );
        }
        self.cancel_discard_probe(id);
        let effects = self.items.navigate(id, &input);
        if effects.is_empty() {
            return operation_result(OperationOutcome::Rejected, OperationReason::InvalidInput);
        }
        self.cancel_page_permission_for_item(id);
        mutation_result(self.commit(effects))
    }

    pub(super) fn operation_reload(&mut self, id: ItemId) -> OperationDisposition {
        self.operation_reload_with(id, false)
    }

    fn operation_reload_with(&mut self, id: ItemId, ignoring_cache: bool) -> OperationDisposition {
        if !self.item_in_focused_scope(id) {
            return operation_result(OperationOutcome::Rejected, OperationReason::InvalidScope);
        }
        if self.recreate_after_inflight_discard(id) {
            if let Some(PendingDiscardProbe::Closing {
                reload_on_refusal,
                deferred_navigation,
                ..
            }) = self.residency.discard_probes.get_mut(&id)
            {
                *reload_on_refusal = true;
                *deferred_navigation = None;
            }
            return operation_result(
                OperationOutcome::Deferred,
                OperationReason::DiscardCompletionPending,
            );
        }
        self.cancel_discard_probe(id);
        self.cancel_page_permission_for_item(id);
        if !self.items.tab(id).is_some_and(TabState::has_view) {
            let effects = self.items.ensure_view(id);
            if effects.is_empty() {
                return operation_result(OperationOutcome::NoOp, OperationReason::StateUnchanged);
            }
            return mutation_result(self.commit(effects));
        }
        let mut native = NativeWork::default();
        native.record(if ignoring_cache {
            self.engine.hard_reload(id)
        } else {
            self.engine.reload(id)
        });
        mutation_result(native)
    }

    pub(super) fn operation_history(&mut self, id: ItemId, forward: bool) -> OperationDisposition {
        if !self.item_in_focused_scope(id) {
            return operation_result(OperationOutcome::Rejected, OperationReason::InvalidScope);
        }
        let Some(tab) = self.items.tab(id) else {
            return operation_result(OperationOutcome::Rejected, OperationReason::InvalidScope);
        };
        let available = if forward {
            tab.can_go_forward
        } else {
            tab.can_go_back
        };
        if !available || !tab.has_view() {
            return operation_result(OperationOutcome::NoOp, OperationReason::HistoryUnavailable);
        }
        if self.recreate_after_inflight_discard(id) {
            // Native back/forward history belongs to the controller that is
            // already closing and cannot be reconstructed by URL alone.
            return operation_result(
                OperationOutcome::Rejected,
                OperationReason::HistoryUnavailable,
            );
        }
        self.cancel_discard_probe(id);
        self.cancel_page_permission_for_item(id);
        let admission = if forward {
            self.engine.go_forward(id)
        } else {
            self.engine.go_back(id)
        };
        let mut native = NativeWork::default();
        native.record(admission);
        mutation_result(native)
    }

    pub(super) fn operation_split(&mut self, other: ItemId, _axis: Axis) -> OperationDisposition {
        self.operation_split_at(other, split::SplitPosition::Right)
    }

    pub(super) fn operation_split_left(&mut self, other: ItemId) -> OperationDisposition {
        self.operation_split_at(other, split::SplitPosition::Left)
    }

    /// Announces the strict three-pane ceiling to chrome, which shows one
    /// concise sentence; the existing group is never touched.
    pub(super) fn notify_split_full(&self) {
        (self.emit)(Projection::UiCommand("split.max".to_owned()));
    }

    fn operation_split_at(
        &mut self,
        other: ItemId,
        position: split::SplitPosition,
    ) -> OperationDisposition {
        let Some((active, profile, space)) = self
            .windows
            .focused()
            .and_then(|win| win.active.map(|active| (active, win.profile, win.space)))
        else {
            return operation_result(OperationOutcome::Rejected, OperationReason::NoFocusedWindow);
        };
        if !self.item_in_scope(active, profile, space) || !self.item_in_scope(other, profile, space)
        {
            return operation_result(OperationOutcome::Rejected, OperationReason::InvalidScope);
        }
        if [active, other].into_iter().any(|id| {
            self.items.tab(id).is_some_and(|tab| {
                matches!(tab.content, zephium_core::item::TabContent::BrowserOwned(_))
            })
        }) {
            return operation_result(
                OperationOutcome::Rejected,
                OperationReason::LayoutUnavailable,
            );
        }
        if active == other {
            return operation_result(OperationOutcome::NoOp, OperationReason::StateUnchanged);
        }
        let Some(tree) = self.pane_tree() else {
            return operation_result(
                OperationOutcome::Rejected,
                OperationReason::LayoutUnavailable,
            );
        };
        if !self.pane_in_scope(&tree, profile, space) {
            return operation_result(
                OperationOutcome::Rejected,
                OperationReason::LayoutUnavailable,
            );
        }
        if tree.contains(other) {
            return operation_result(OperationOutcome::NoOp, OperationReason::StateUnchanged);
        }
        let count = tree.tabs().len();
        if count >= split::MAX_SPLIT_PANES {
            self.notify_split_full();
            return operation_result(
                OperationOutcome::Rejected,
                OperationReason::LayoutUnavailable,
            );
        }
        let index = match position {
            split::SplitPosition::Left => 0,
            split::SplitPosition::Center => count.min(1),
            split::SplitPosition::Right => count,
        };
        let Some(next) = split::insert_tab(&tree, other, index) else {
            return operation_result(
                OperationOutcome::Rejected,
                OperationReason::LayoutUnavailable,
            );
        };
        let closing = [active, other].into_iter().any(|id| {
            matches!(
                self.residency.discard_probes.get(&id),
                Some(PendingDiscardProbe::Closing { .. })
            )
        });
        let effects = self.items.ensure_view(other);
        let mut native = self.apply(effects);
        if !self.items.tab(other).is_some_and(TabState::has_view) {
            // A synchronous create-dispatch refusal already rolled back the
            // optimistic view bit. Do not install a split whose new leaf can
            // never be represented by the native layout admitted below.
            return mutation_result(native);
        }
        self.touch(other);
        if let Some(win) = self.windows.focused_mut() {
            win.splits = Some(next);
        }
        native.merge(self.commit(Vec::new()));
        if closing && !native.rejected {
            operation_result(
                OperationOutcome::Deferred,
                OperationReason::DiscardCompletionPending,
            )
        } else {
            mutation_result(native)
        }
    }

    pub(super) fn operation_unsplit(&mut self) -> OperationDisposition {
        let Some(win) = self.windows.focused_mut() else {
            return operation_result(OperationOutcome::Rejected, OperationReason::NoFocusedWindow);
        };
        if win.splits.take().is_none() {
            return operation_result(OperationOutcome::NoOp, OperationReason::StateUnchanged);
        }
        mutation_result(self.commit(Vec::new()))
    }

    pub(super) fn operation_drop_tab(
        &mut self,
        id: ItemId,
        x: f64,
        y: f64,
    ) -> OperationDisposition {
        if !self.item_in_focused_scope(id) {
            return operation_result(OperationOutcome::Rejected, OperationReason::InvalidScope);
        }
        let Some(window) = self.windows.focused().map(|window| window.id) else {
            return operation_result(OperationOutcome::Rejected, OperationReason::NoFocusedWindow);
        };
        let Some(drop) = self.resolve_drop(Some(id), x, y) else {
            let _ = self.engine.set_drop_indicator(window, None);
            return operation_result(OperationOutcome::NoOp, OperationReason::StateUnchanged);
        };
        if drop.kind == split::DropKind::Reject {
            // Strict three-pane ceiling: a fourth tab is never swapped in or
            // replaced; the existing group, ratios and focus stay untouched.
            let _ = self.engine.set_drop_indicator(window, None);
            self.notify_split_full();
            return operation_result(
                OperationOutcome::Rejected,
                OperationReason::LayoutUnavailable,
            );
        }
        let result = self.apply_drop(drop, id);
        let _ = self.engine.set_drop_indicator(window, None);
        result
    }

    pub(super) fn operation_divider_equalize(&mut self) -> OperationDisposition {
        let Some(win) = self.windows.focused_mut() else {
            return operation_result(OperationOutcome::Rejected, OperationReason::NoFocusedWindow);
        };
        let Some(tree) = win.splits.clone() else {
            return operation_result(OperationOutcome::NoOp, OperationReason::StateUnchanged);
        };
        let Some(equal) = split::equalize_tree(&tree) else {
            return operation_result(OperationOutcome::NoOp, OperationReason::StateUnchanged);
        };
        win.splits = Some(equal);
        self.drop_divider();
        self.schedule_persist();
        mutation_result(self.commit(Vec::new()))
    }

    pub(super) fn operation_divider_release(
        &mut self,
        final_pointer: Option<(f64, f64)>,
    ) -> OperationDisposition {
        if self.divider.is_none() {
            return operation_result(OperationOutcome::NoOp, OperationReason::StateUnchanged);
        }
        if let Some((x, y)) = final_pointer {
            self.divider_drag(x, y);
        }
        if !self.commit_divider() {
            return operation_result(OperationOutcome::NoOp, OperationReason::StateUnchanged);
        }
        self.schedule_persist();
        operation_result(OperationOutcome::Applied, OperationReason::MutationApplied)
    }

    pub(super) fn operation_set_app_setting(
        &mut self,
        key: String,
        value: String,
    ) -> OperationDisposition {
        if !zephium_core::preferences::value_allowed(&key, &value) {
            return operation_result(OperationOutcome::Rejected, OperationReason::InvalidInput);
        }
        #[cfg(feature = "work-planning")]
        if key == "work.screenshots" {
            let Some(change) = crate::work_screenshots::begin_preference(value == "true") else {
                return operation_result(
                    OperationOutcome::Rejected,
                    OperationReason::StoreConflict,
                );
            };
            return self.operation_set_work_screenshots(change);
        }
        let value = if key == "search.shortcuts" && !value.is_empty() {
            let Some(filtered) = zephium_core::search::ShortcutRegistry::from_setting(&value)
                .and_then(|registry| registry.to_setting())
            else {
                return operation_result(OperationOutcome::Rejected, OperationReason::InvalidInput);
            };
            filtered
        } else {
            value
        };
        if !self.store.set_app_setting(key.clone(), value.clone()) {
            return operation_result(
                OperationOutcome::Rejected,
                OperationReason::StoreAdmissionRejected,
            );
        }
        if key == "search.shortcuts" {
            self.search.shortcuts =
                zephium_core::search::ShortcutRegistry::from_setting(&value).unwrap_or_default();
            self.search.pending = None;
            self.search.context = None;
            self.search.results.clear();
        }
        if key == "search.custom-url" {
            self.search.custom_url = value.clone();
        }
        if key == "search.engine" {
            self.search.engine =
                zephium_core::search::SearchEngine::from_id(&value).unwrap_or_default();
        }
        if key == "search.history" {
            self.search.include_history = value == "true";
        }
        if key == "search.autocomplete" {
            self.search.autocomplete = value == "true";
            if !self.search.autocomplete {
                self.fail_pending_address_completions();
            }
        }
        self.tab_preferences.apply(&key, &value);
        if key == "ui.tab-layout" {
            // A live switch between the left sidebar and the top tab bar
            // changes every window's layout mode and relayouts atomically;
            // tabs, Spaces, pinned sites, downloads and extensions are state
            // outside the chrome shape and stay untouched.
            let mode = self.layout_mode();
            for win in self.windows.iter_mut() {
                win.mode = mode;
                if mode == layout::Mode::TopBar {
                    win.sidebar_peek = false;
                }
            }
            if mode == layout::Mode::TopBar {
                self.peek_sidebar(false, false);
            }
            let _ = self.relayout();
        }
        if key == "ui.bookmarks-bar" {
            let shown = value == "true";
            self.pending_metrics.bookmarks_bar = shown;
            for win in self.windows.iter_mut() {
                win.metrics.bookmarks_bar = shown;
            }
            let _ = self.relayout();
        }
        if self.proxy.apply(&key, &value) {
            let server = self.proxy.server();
            let enabled = server.is_some();
            self.engine.set_proxy(server);
            self.proxy.report();
            if enabled {
                self.stop_network_favicon_probes();
            }
        }
        if key == "tabs.automatic-pip" && value == "false" {
            self.engine.cancel_automatic_pip();
        }
        self.apply_time_setting(&key, &value);
        self.apply_performance_setting(&key, &value);
        self.apply_zoom_setting(&key, &value);
        // This projection is downstream of truthful store-queue admission.
        // The desktop composition root applies native theme state from this
        // signal, never optimistically from the IPC request itself.
        let command = if key == "appearance" {
            format!("theme.{value}")
        } else {
            format!("preference.{key}={value}")
        };
        (self.emit)(Projection::UiCommand(command));
        if value == "false"
            && self.browser_page.is_some_and(|(_, page)| {
                page.feature()
                    .is_some_and(|feature| key.strip_suffix(".enabled") == Some(feature))
            })
        {
            let _ = self.operation_show_browser_page(None);
        }
        operation_result(
            OperationOutcome::Deferred,
            OperationReason::StoreWorkPending,
        )
    }

    #[cfg(feature = "work-planning")]
    pub(super) fn operation_set_work_screenshots(
        &mut self,
        change: crate::work_screenshots::PreferenceChange,
    ) -> OperationDisposition {
        let confirmed = change.persist(self.store.as_ref());
        (self.emit)(Projection::UiCommand(format!(
            "preference.work.screenshots={}",
            change.effective()
        )));
        if confirmed {
            operation_result(OperationOutcome::Applied, OperationReason::MutationApplied)
        } else {
            operation_result(
                OperationOutcome::Rejected,
                OperationReason::StoreOutcomeUnknown,
            )
        }
    }

    pub(super) fn operation_run_command(&mut self, id: &str) -> OperationDisposition {
        // A shortcut means the page in front. Work's pane tab inside Work; a
        // window page such as Settings or History stands over the active tab,
        // so it has no tab to act on; otherwise the active tab, including a
        // browser-owned one like Extensions.
        let window_page = self.windows.focused().and_then(|window| {
            self.browser_page
                .filter(|(owner, _)| *owner == window.id)
                .map(|(_, page)| page)
        });
        let in_work = window_page == Some(crate::BrowserPage::Work);
        let active = match window_page {
            Some(crate::BrowserPage::Work) => self.work_pane_tab(),
            Some(_) => None,
            None => self.windows.focused().and_then(|window| window.active),
        };
        match id {
            "tab.new" => self.operation_open(),
            "window.newPrivate" => self.operation_enter_private(),
            // The desktop opens the launcher for a mini window instead; this
            // runs only while the private window is in front, whose pages
            // never leave it, so the quick page is a private tab.
            "window.newMini" => self.operation_open(),
            // Keys a mini window answers; the desktop hands them to the one
            // in front, and with none in front they do nothing.
            "mini.openInMain" | "mini.keepOnTop" => {
                operation_result(OperationOutcome::NoOp, OperationReason::StateUnchanged)
            }
            "window.closePrivate" => self.operation_close_private(),
            "window.togglePrivate" => self.operation_toggle_private(),
            "window.showRegular" => self.operation_show_regular(),
            "window.showPrivate" => self.operation_show_private(),
            "tab.close" if in_work => self.operation_work_pane_hide(),
            "tab.close" if window_page.is_some() => self.operation_show_browser_page(None),
            "tab.close" => active.map_or_else(
                || operation_result(OperationOutcome::NoOp, OperationReason::NoFocusedWindow),
                |id| self.operation_close(id),
            ),
            "work.pane.close" => self.operation_work_pane_hide(),
            "work.pane.openInBrowse" => active.filter(|_| in_work).map_or_else(
                || operation_result(OperationOutcome::NoOp, OperationReason::StateUnchanged),
                |id| self.operation_activate(id),
            ),
            "tab.reopen" => self.operation_reopen_closed_tab(None),
            _ if id.starts_with("tab.reopen=") => {
                match zephium_core::ids::ClosedSessionId::parse(&id["tab.reopen=".len()..]) {
                    Some(named) => self.operation_reopen_closed_tab(Some(named)),
                    None => {
                        operation_result(OperationOutcome::Rejected, OperationReason::InvalidInput)
                    }
                }
            }
            "tab.recent.next" => self.operation_recent_tab(false),
            "tab.recent.previous" => self.operation_recent_tab(true),
            "tab.next" | "tab.below" => self.operation_cycle_tab(1),
            "tab.previous" | "tab.above" => self.operation_cycle_tab(-1),
            "nav.back" => active.map_or_else(
                || operation_result(OperationOutcome::NoOp, OperationReason::NoFocusedWindow),
                |id| self.operation_history(id, false),
            ),
            "nav.forward" => active.map_or_else(
                || operation_result(OperationOutcome::NoOp, OperationReason::NoFocusedWindow),
                |id| self.operation_history(id, true),
            ),
            "nav.reload" => active.map_or_else(
                || operation_result(OperationOutcome::NoOp, OperationReason::NoFocusedWindow),
                |id| self.operation_reload(id),
            ),
            "nav.hardReload" => active.map_or_else(
                || operation_result(OperationOutcome::NoOp, OperationReason::NoFocusedWindow),
                |id| self.operation_reload_with(id, true),
            ),
            "nav.home" => match (active, self.tab_preferences.home.clone()) {
                (Some(id), Some(home)) => self.operation_navigate(id, home),
                (None, Some(home)) => {
                    let position = self.tab_preferences.new_position;
                    self.open_url_in_new_tab_at(home, position)
                }
                (_, None) => self.operation_open(),
            },
            "nav.stop" => active.map_or_else(
                || operation_result(OperationOutcome::NoOp, OperationReason::NoFocusedWindow),
                |id| {
                    let mut native = NativeWork::default();
                    native.record(self.engine.stop(id));
                    mutation_result(native)
                },
            ),
            "space.next" => self.operation_space(crate::SpaceCommand::Step(1)),
            "space.previous" => self.operation_space(crate::SpaceCommand::Step(-1)),
            "profile.next" => self.operation_step_profile(true),
            "profile.previous" => self.operation_step_profile(false),
            id if id.starts_with("space.select.") => id["space.select.".len()..]
                .parse::<usize>()
                .ok()
                .filter(|position| (1..=9).contains(position))
                .map_or_else(
                    || {
                        operation_result(
                            OperationOutcome::Rejected,
                            OperationReason::UnsupportedCommand,
                        )
                    },
                    |position| self.operation_select_space(position),
                ),
            "tab.select.last" => self.operation_select_tab(None),
            id if id.starts_with("tab.select.") => id["tab.select.".len()..]
                .parse::<usize>()
                .ok()
                .filter(|position| (1..=8).contains(position))
                .map_or_else(
                    || {
                        operation_result(
                            OperationOutcome::Rejected,
                            OperationReason::UnsupportedCommand,
                        )
                    },
                    |position| self.operation_select_tab(Some(position)),
                ),
            "bookmark.add" => {
                (self.emit)(Projection::UiCommand("bookmarks.save".into()));
                operation_result(OperationOutcome::Applied, OperationReason::MutationApplied)
            }
            "bookmarks.toggleBar" => self.operation_set_app_setting(
                "ui.bookmarks-bar".to_owned(),
                (!self.tab_preferences.bookmarks_bar).to_string(),
            ),
            "page.print" => active.map_or_else(
                || operation_result(OperationOutcome::NoOp, OperationReason::NoFocusedWindow),
                |id| {
                    let mut native = NativeWork::default();
                    native.record(self.engine.print(id));
                    mutation_result(native)
                },
            ),
            "page.viewSource" => self.operation_view_source(),
            "page.save" => self.operation_save_page(),
            "page.autofillPassword" => self.operation_autofill_password(),
            "page.devtools" => active.map_or_else(
                || operation_result(OperationOutcome::NoOp, OperationReason::NoFocusedWindow),
                |id| {
                    let mut native = NativeWork::default();
                    native.record(self.engine.open_devtools(id));
                    mutation_result(native)
                },
            ),
            "zoom.in" => self.operation_adjust_zoom(ZoomStep::In),
            "zoom.out" => self.operation_adjust_zoom(ZoomStep::Out),
            "zoom.reset" => self.operation_adjust_zoom(ZoomStep::Reset),
            "url.focus" => {
                (self.emit)(Projection::UiCommand("url.focus".into()));
                operation_result(OperationOutcome::Applied, OperationReason::MutationApplied)
            }
            _ => operation_result(
                OperationOutcome::Rejected,
                OperationReason::UnsupportedCommand,
            ),
        }
    }

    /// Reopens the newest closed tab of the focused profile, or the one named,
    /// in the space it came from. Nothing to restore is a no-op, not a
    /// failure.
    pub(super) fn operation_reopen_closed_tab(
        &mut self,
        named: Option<zephium_core::ids::ClosedSessionId>,
    ) -> OperationDisposition {
        if self.active_browser_page().is_some() {
            let command =
                named.map_or_else(|| "tab.reopen".into(), |id| format!("tab.reopen={id}"));
            self.browser_after_return = Some(Box::new(Command::Run(command)));
            return self.operation_show_browser_page(None);
        }
        let Some(profile) = self.windows.focused().map(|window| window.profile) else {
            return operation_result(OperationOutcome::Rejected, OperationReason::NoFocusedWindow);
        };
        match self.restore_recently_closed_tab(profile, named) {
            Some((_, native)) => mutation_result(native),
            None => operation_result(OperationOutcome::NoOp, OperationReason::MutationApplied),
        }
    }

    fn operation_cycle_tab(&mut self, step: isize) -> OperationDisposition {
        let Some(win) = self.windows.focused() else {
            return operation_result(OperationOutcome::NoOp, OperationReason::NoFocusedWindow);
        };
        let Some(active) = win.active else {
            return operation_result(OperationOutcome::NoOp, OperationReason::NoFocusedWindow);
        };
        let tabs = self.keyboard_tabs(win.space);
        let Some(position) = tabs.iter().position(|id| *id == active) else {
            return operation_result(OperationOutcome::Rejected, OperationReason::InvalidScope);
        };
        if tabs.len() < 2 {
            return operation_result(OperationOutcome::NoOp, OperationReason::StateUnchanged);
        }
        let next = (position as isize + step).rem_euclid(tabs.len() as isize) as usize;
        self.operation_activate(tabs[next])
    }

    /// Selects by sidebar position, counting from one. `None` is the last tab,
    /// however many there are.
    fn operation_select_tab(&mut self, position: Option<usize>) -> OperationDisposition {
        let Some(win) = self.windows.focused() else {
            return operation_result(OperationOutcome::NoOp, OperationReason::NoFocusedWindow);
        };
        let tabs = self.keyboard_tabs(win.space);
        let target = match position {
            Some(position) => position.checked_sub(1).and_then(|index| tabs.get(index)),
            None => tabs.last(),
        };
        match target {
            Some(id) if win.active != Some(*id) => self.operation_activate(*id),
            _ => operation_result(OperationOutcome::NoOp, OperationReason::StateUnchanged),
        }
    }
}
