//! The single native engine-event fold into authoritative shell state.

use super::*;

fn valid_native_split_update(current: &Pane, candidate: &Pane) -> bool {
    match (current, candidate) {
        (Pane::Leaf(expected), Pane::Leaf(actual)) => expected == actual,
        (
            Pane::Branch {
                axis: expected_axis,
                a: expected_a,
                b: expected_b,
                ..
            },
            Pane::Branch { axis, ratio, a, b },
        ) => {
            axis == expected_axis
                && ratio.is_finite()
                && (0.05..=0.95).contains(ratio)
                && valid_native_split_update(expected_a, a)
                && valid_native_split_update(expected_b, b)
        }
        _ => false,
    }
}

impl Shell {
    pub(super) fn on_engine_event(&mut self, event: EngineEvent) {
        // Except for the process-global runtime signal, every engine event is
        // evidence about native state that bootstrap owns. Reject the whole
        // cohort until bootstrap has completed: loading completion can warm a
        // renderer, while crash/process-exit recovery can create replacement
        // views. Neither is safe before the session has been restored.
        if !self.bootstrapped {
            match &event {
                EngineEvent::RuntimeRestartRequired => {}
                EngineEvent::ExtensionBrowserRequested { request } => {
                    self.on_extension_browser_request(request.clone());
                    return;
                }
                EngineEvent::ExtensionPageClosed { profile, id } => {
                    self.close_extension_owned_marker(*profile, *id);
                    return;
                }
                EngineEvent::PermissionRequested {
                    id,
                    profile,
                    navigation,
                    request,
                } => {
                    self.on_page_permission_request(*profile, *id, *navigation, request.clone());
                    return;
                }
                _ => {
                    crate::diagnostic!("engine: ignored native event before bootstrap");
                    return;
                }
            }
        }
        // Retirement may already have installed a permanent extension-worker
        // fence even when its caller observed only a retryable result. From
        // deletion admission onward, stale native facts for that profile may
        // neither mutate actor state nor recreate a renderer. Process-global
        // runtime status remains independent of any profile quarantine.
        if self.engine_event_targets_quarantined_profile(&event) {
            if let EngineEvent::PermissionRequested {
                id,
                profile,
                request,
                ..
            } = &event
            {
                let _ = self.engine.settle_page_permission_request(
                    *profile,
                    *id,
                    request.id,
                    zephium_core::permissions::PagePermissionRequestSettlement::Deny,
                );
            }
            crate::diagnostic!("engine: ignored native event for quarantined profile");
            return;
        }
        // Native navigation/teardown independently revokes its retained
        // completion. Close the browser-owned surface in the same actor turn
        // so stale consent never follows a document, renderer, or profile.
        match &event {
            // Only another document ends a prompt and the one-time answers.
            // The same document finishing its load, or changing its address
            // in place through the History API, keeps both.
            EngineEvent::PresentationPending { id, navigation, .. }
            | EngineEvent::PresentationReady { id, navigation, .. } => {
                self.end_page_permission_documents_except(*id, *navigation);
            }
            // The engine refuses a waiting request as soon as its tab starts
            // another navigation; the prompt goes with it.
            EngineEvent::LoadingChanged { id, loading: true }
            | EngineEvent::NavigationFailed { id, .. }
            | EngineEvent::NavigationFailureReported { id, .. }
            | EngineEvent::ViewCreationFailed { id }
            | EngineEvent::Crashed { id }
            | EngineEvent::ViewDiscarded { id, .. } => {
                self.cancel_page_permission_for_item(*id);
                let capture_invalidated = matches!(
                    &event,
                    EngineEvent::ViewCreationFailed { .. }
                        | EngineEvent::Crashed { .. }
                        | EngineEvent::ViewDiscarded { .. }
                );
                if capture_invalidated {
                    // Its native sign-in request went with the view.
                    self.end_http_auth_prompt(*id, None);
                    self.forget_page_permission_documents_of_item(*id);
                    self.items.set_media_capture(*id, None);
                    self.silence_tab_audio(*id);
                    // A replacement view starts out of fullscreen.
                    self.forget_content_fullscreen(*id);
                }
            }
            // A quarantined profile's views are gone, and its prompt with them.
            EngineEvent::ProfileRestartRequired { profile } => {
                self.cancel_page_permission_for_profile(*profile);
            }
            EngineEvent::ProfileProcessExited { profile, ids } => {
                self.cancel_page_permission_for_profile(*profile);
                for id in ids {
                    self.end_http_auth_prompt(*id, None);
                }
            }
            _ => {}
        }
        match event {
            EngineEvent::RuntimeRestartRequired => {
                if !self.runtime_restart_required {
                    self.runtime_restart_required = true;
                    self.project_runtime_status();
                }
            }
            EngineEvent::ProfileRestartRequired { profile } => {
                self.runtime_restart_required = true;
                if self.restart_profiles.insert(profile) {
                    // The status now names the profile as the reason.
                    self.project_runtime_status();
                    self.project_items();
                }
            }
            EngineEvent::ContentRulesSettled {
                profile,
                requested,
                settlement,
            } => self.on_content_rules_settled(profile, requested, settlement),
            EngineEvent::UserContentSettled {
                scope,
                requested,
                settlement,
            } => {
                if matches!(scope, ContentScope::Profile(profile) if self.owner_profile_of_storage(profile).is_none())
                {
                    crate::diagnostic!(
                        "engine: ignored user-content settlement for unknown profile"
                    );
                    return;
                }
                let observation = self
                    .user_content_status
                    .observe(scope, requested, &settlement);
                if !matches!(
                    observation,
                    user_content_status::UserContentObservation::Unchanged
                        | user_content_status::UserContentObservation::Stale
                ) {
                    self.project_runtime_status();
                }
                if !matches!(
                    settlement,
                    zephium_core::ports::engine::UserContentSettlement::Applied { generation }
                        if generation == requested
                ) {
                    crate::diagnostic!(
                        "engine: user-content generation {} for {scope:?} was not applied: {settlement:?}",
                        requested.get()
                    );
                }
                if matches!(
                    observation,
                    user_content_status::UserContentObservation::Contradictory
                        | user_content_status::UserContentObservation::CapacityExceeded
                ) {
                    crate::diagnostic!(
                        "engine: contradictory or over-capacity user-content settlement"
                    );
                }
            }
            EngineEvent::ExtensionBrowserRequested { request } => {
                self.on_extension_browser_request(request)
            }
            EngineEvent::ExtensionCreatedTabReplied {
                profile,
                request: _,
                tab,
                url,
                intent,
            } => self.on_extension_created_tab_replied(profile, tab, url, intent),
            EngineEvent::ExtensionPageClosed { profile, id } => {
                self.close_extension_owned_marker(profile, id)
            }
            EngineEvent::ExtensionPageChanged {
                profile,
                id,
                title,
                loading,
                can_go_back,
                can_go_forward,
            } => {
                if self.storage_profile_of_item(id) == Some(profile)
                    && self.items.tab(id).is_some_and(|tab| {
                        tab.content == zephium_core::item::TabContent::ExtensionOwned
                    })
                {
                    self.items.set_title(id, title);
                    self.items.set_loading(id, loading);
                    self.items.set_nav_flags(id, can_go_back, can_go_forward);
                    self.project_tab(id);
                    self.sync_extension_browser_surface_metadata(id);
                }
            }
            EngineEvent::ExtensionActionsSnapshotSettled {
                profile,
                tab,
                surface_generation,
                settlement,
            } => {
                let observation = self.extension_actions.observe(
                    self.extension_browser_surfaces.published_surface(profile),
                    profile,
                    tab,
                    surface_generation,
                    settlement,
                );
                if matches!(
                    observation,
                    extension_actions::ExtensionActionObservation::Applied
                ) {
                    self.project_extension_actions(profile);
                }
                if matches!(
                    observation,
                    extension_actions::ExtensionActionObservation::Retained
                ) {
                    crate::diagnostic!(
                        "extensions: native toolbar action refresh failed; retaining prior state"
                    );
                }
                if matches!(
                    observation,
                    extension_actions::ExtensionActionObservation::Contradictory
                        | extension_actions::ExtensionActionObservation::CapacityExceeded
                ) {
                    crate::diagnostic!(
                        "extensions: contradictory or over-capacity toolbar action settlement"
                    );
                }
            }
            EngineEvent::ExtensionActionSettled {
                profile,
                request,
                settlement,
            } => {
                let observation = self
                    .extension_actions
                    .settle_invocation(profile, request, settlement);
                if let extension_actions::ExtensionActionInvocationObservation::Rejected {
                    tab,
                    reason,
                } = observation
                {
                    crate::diagnostic!(
                        "extensions: toolbar action rejected with typed reason {reason:?}"
                    );
                    self.project_extension_action_failure(profile, Some(tab), reason);
                    if matches!(
                        reason,
                        zephium_core::extensions::ExtensionActionRejection::RuntimeSuperseded
                            | zephium_core::extensions::ExtensionActionRejection::RuntimeUnavailable
                            | zephium_core::extensions::ExtensionActionRejection::ActionUnavailable
                            | zephium_core::extensions::ExtensionActionRejection::ActionDisabled
                    ) {
                        let _ = self.refresh_extension_actions(profile);
                    }
                }
                if matches!(
                    observation,
                    extension_actions::ExtensionActionInvocationObservation::Contradictory
                ) {
                    crate::diagnostic!(
                        "extensions: toolbar action settlement crossed profile authority"
                    );
                }
            }
            EngineEvent::WebExtensionSettled {
                profile,
                install,
                result,
            } => self.on_web_extension_settled(profile, install, result),
            EngineEvent::WebExtensionAccessRemoved(removal) => {
                let removal = *removal;
                (self.emit)(Projection::WebExtensionAccessRemoved(
                    zephium_ipc::WebExtensionAccessRemovalView {
                        profile_id: removal.profile.to_string(),
                        extension_id: removal.extension_id,
                        permissions: removal.permissions,
                        patterns: removal.patterns,
                    },
                ));
            }
            EngineEvent::WebExtensionDataRequested(request) => {
                self.on_extension_data_request(*request)
            }
            EngineEvent::WebExtensionDataInterest { profile, interest } => {
                self.set_extension_data_interest(profile, interest)
            }
            EngineEvent::WebExtensionAccessRequested(request) => {
                let request = *request;
                (self.emit)(Projection::WebExtensionAccessRequest(
                    zephium_ipc::WebExtensionAccessRequestView {
                        profile_id: request.profile.to_string(),
                        request: request.request.to_string(),
                        extension_id: request.extension_id,
                        warnings: request.warnings,
                        permissions: request.permissions,
                        patterns: request.patterns,
                    },
                ));
            }
            EngineEvent::ExtensionActionsInvalidated { profile } => {
                let refresh = self.refresh_extension_actions(profile);
                if refresh.rejected {
                    crate::diagnostic!(
                        "extensions: native action invalidation awaits maintenance retry"
                    );
                }
            }
            EngineEvent::ExtensionActionShortcutRequested {
                runtime,
                tab,
                surface_generation,
            } => match self.extension_actions.shortcut_action_revision(
                self.extension_browser_surfaces
                    .published_surface(runtime.profile()),
                runtime,
                tab,
                surface_generation,
            ) {
                Ok(revision) => {
                    self.project_extension_action_shortcut(runtime, tab, revision);
                }
                Err(reason) => {
                    crate::diagnostic!(
                        "extensions: action shortcut rejected with typed reason {reason:?}"
                    );
                    self.project_extension_action_failure(runtime.profile(), Some(tab), reason);
                    if matches!(
                        reason,
                        zephium_core::extensions::ExtensionActionRejection::RuntimeSuperseded
                            | zephium_core::extensions::ExtensionActionRejection::RuntimeUnavailable
                            | zephium_core::extensions::ExtensionActionRejection::ActionUnavailable
                            | zephium_core::extensions::ExtensionActionRejection::ActionDisabled
                    ) {
                        let _ = self.refresh_extension_actions(runtime.profile());
                    }
                }
            },
            EngineEvent::PaneFocused { id } => self.on_pane_focused(id),
            EngineEvent::SplitChanged { window, tree } => {
                // Native divider drags may update ratios only. Never let a
                // stale or malformed callback mutate topology, swap tabs, or
                // inject a non-finite layout value or cross-window item into
                // Rust-owned state.
                let valid = self
                    .windows
                    .get(window)
                    .and_then(|win| {
                        win.splits.as_ref().map(|current| {
                            valid_native_split_update(current, &tree)
                                && self.pane_in_scope(current, win.profile, win.space)
                                && self.pane_in_scope(&tree, win.profile, win.space)
                        })
                    })
                    .unwrap_or(false);
                if valid {
                    if let Some(win) = self.windows.get_mut(window) {
                        win.splits = Some(tree);
                    }
                    self.schedule_persist();
                    let _ = self.relayout();
                } else {
                    crate::diagnostic!("engine: rejected invalid native split tree");
                    let _ = self.relayout();
                }
            }
            EngineEvent::NavState {
                id,
                can_go_back,
                can_go_forward,
            } => {
                self.items.set_nav_flags(id, can_go_back, can_go_forward);
                self.project_tab(id);
            }
            EngineEvent::NativeTabOpened {
                id,
                child,
                foreground,
                adoption,
            } => self.adopt_linked_native_tab(id, child, foreground, adoption),
            EngineEvent::NativeTabCloseRequested { id } => self.close_owned_native_tab(id),
            EngineEvent::MediaReturnRequested { id } => self.return_to_media(id),
            EngineEvent::PageOpenBlocked { id, url } => {
                let url = url
                    .and_then(|url| url::Url::parse(&url).ok())
                    .filter(|url| url.as_str() != "about:blank" && navigation::is_allowed(url));
                if self.replace_page_request(id, zephium_core::item::PageRequest::Popup { url }) {
                    self.project_tab(id);
                }
            }
            EngineEvent::NativeNavigationRefused { id, embedded } => {
                if !embedded {
                    self.cancel_https_first_attempt(id);
                }
                if self.replace_page_request(
                    id,
                    zephium_core::item::PageRequest::NavigationRefused { embedded },
                ) {
                    self.project_tab(id);
                }
            }
            EngineEvent::ExternalAppRequested {
                id,
                url,
                app,
                user_gesture,
                initiator,
            } => self.on_external_app_requested(id, url, app, user_gesture, initiator),
            EngineEvent::HttpAuthRequested { id, prompt } => {
                self.on_http_auth_requested(id, prompt)
            }
            EngineEvent::HttpAuthEnded { id, request } => self.on_http_auth_ended(id, request),
            EngineEvent::DownloadPermissionRequested { id, prompt } => {
                self.on_download_permission_requested(id, prompt)
            }
            EngineEvent::DownloadPermissionEnded { id, request } => {
                self.on_download_permission_ended(id, request)
            }
            EngineEvent::InsecureAutofillRequested { id } => {
                self.on_insecure_autofill_requested(id)
            }
            EngineEvent::FocusBlocked { id, url } => self.on_focus_blocked(id, url),
            EngineEvent::NavigationBlocked {
                id,
                url,
                reason,
                request,
                can_continue,
            } => self.on_navigation_blocked(id, url, reason, request, can_continue),
            EngineEvent::LinkedDownloadStarted { id } => {
                if self.items.tab(id).is_some_and(|tab| {
                    tab.url
                        .as_ref()
                        .is_none_or(|url| url.as_str() == "about:blank")
                }) {
                    self.close_owned_native_tab(id);
                }
            }
            EngineEvent::NewWindowRequested { id, url } => self.open_linked_tab(id, &url),
            EngineEvent::WorkPageFavicon {
                profile,
                page_url,
                rgba,
            } => self.work_page_favicon(profile, &page_url, rgba),
            EngineEvent::FaviconPixels { id, page_url, rgba } => {
                self.favicon_pixels(id, &page_url, rgba);
            }
            EngineEvent::FaviconRasterFailed { id, page_url, url } => {
                self.favicon_raster_failed(id, &page_url, url);
            }
            EngineEvent::FaviconCandidates {
                id,
                page_url,
                complete,
                candidates,
            } => self.favicon_candidates(id, &page_url, complete, candidates),
            EngineEvent::FaviconImage { id, page_url, png } => {
                self.favicon_image(id, &page_url, png);
            }
            EngineEvent::DiscardSafety {
                id,
                probe,
                can_discard,
            } => self.on_discard_safety(id, probe, can_discard),
            EngineEvent::ContentProtectionChanged {
                id,
                degraded,
                stranded_filters,
            } => self.on_content_protection_changed(id, degraded, stranded_filters),
            EngineEvent::ViewDiscarded { id, profile, probe } => {
                self.on_view_discarded(id, profile, probe)
            }
            EngineEvent::ViewDiscardRefused { id, profile, probe } => {
                self.on_view_discard_refused(id, profile, probe)
            }
            EngineEvent::DormancyRefused {
                id,
                profile,
                request,
            } => self.on_dormancy_refused(id, profile, request),
            EngineEvent::PageMemory { id, profile, bytes } => {
                self.on_page_memory(id, profile, bytes)
            }
            EngineEvent::MediaCaptureChanged {
                id,
                navigation,
                state,
            } => {
                let current_document = self
                    .presentation
                    .pending_presentations
                    .get(&id)
                    .map(|pending| pending.navigation)
                    .or_else(|| {
                        self.presentation
                            .presented_navigations
                            .get(&id)
                            .map(|(current, _)| *current)
                    });
                let was_running = self.keeps_running(id);
                if current_document == Some(navigation)
                    && self
                        .items
                        .set_media_capture(id, state.is_capturing().then_some((navigation, state)))
                {
                    self.project_tab(id);
                    self.follow_running(id, was_running);
                }
            }
            EngineEvent::AudioChanged { id, audible } => self.on_audio_changed(id, audible),
            EngineEvent::MediaChanged { id, media } => {
                self.on_media_changed(id, media.map(|media| *media))
            }
            EngineEvent::PageResponsiveness { id, responding } => {
                self.on_page_responsiveness(id, responding)
            }
            EngineEvent::FullscreenChanged { id, active } => self.on_fullscreen_changed(id, active),
            EngineEvent::PermissionRequested {
                id,
                profile,
                navigation,
                request,
            } => {
                self.on_page_permission_request(profile, id, navigation, request);
            }
            EngineEvent::DownloadRequested { .. } => {}
            EngineEvent::PresentationPending {
                id,
                navigation,
                url,
            }
            | EngineEvent::PresentationReady {
                id,
                navigation,
                url,
            } => self.on_presentation_fact(id, navigation, url),
            EngineEvent::NavigationFailed { id, request } => {
                // Only the matching latest intent is affected. The displayed
                // URL was never changed optimistically, so a stale native
                // rejection cannot roll chrome or persistence forward or back.
                if self.items.navigation_failed(id, request) {
                    self.project_tab(id);
                }
            }
            EngineEvent::NavigationFailureReported {
                id,
                reason,
                url,
                replaced_page,
            } => {
                // A certificate refusal names its own address, which is where
                // the way past it, if any, leads; so does a failure whose
                // error document replaced the page.
                let certificate = matches!(
                    reason,
                    zephium_core::ports::engine::NavigationFailureReason::Certificate(_)
                );
                let failed = url
                    .and_then(|url| url::Url::parse(&url).ok())
                    .filter(|url| {
                        if certificate {
                            url.scheme() == "https"
                        } else {
                            replaced_page && navigation::is_browser_target(url)
                        }
                    });
                // An https try that failed loads over http next; its error
                // never shows.
                match self.https_first_failed(id) {
                    super::https_first::HttpsFallback::NotATry => {}
                    super::https_first::HttpsFallback::LoadingOverHttp => return,
                    super::https_first::HttpsFallback::Refused(asked) => {
                        if self.items.record_failure_at(id, reason, asked) {
                            let _ = self.relayout();
                            self.project_tab(id);
                        }
                        return;
                    }
                }
                let covered = self
                    .items
                    .tab(id)
                    .is_some_and(TabState::failure_covers_page);
                if self
                    .items
                    .record_navigation_failure(id, reason, failed, replaced_page)
                {
                    if covered
                        || self
                            .items
                            .tab(id)
                            .is_some_and(TabState::failure_covers_page)
                    {
                        let _ = self.relayout();
                    }
                    self.project_tab(id);
                }
            }
            EngineEvent::ZoomSettled {
                id,
                request,
                applied_scale,
                succeeded,
            } => self.on_zoom_settled(id, request, applied_scale, succeeded),
            EngineEvent::ZoomGesture { id, scale } => self.on_zoom_gesture(id, scale),
            EngineEvent::NativeActionFailed { id, action } => {
                if self.items.tab(id).is_some_and(TabState::has_view) {
                    let action = match action {
                        NativeAction::Reload => "reload",
                        NativeAction::HardReload => "hard reload",
                        NativeAction::GoBack => "back",
                        NativeAction::GoForward => "forward",
                    };
                    // The engine separately re-observes authoritative
                    // source/history. Keep this diagnostic bounded and never
                    // include a page-derived URL or native error string.
                    crate::diagnostic!("engine: native {action} action failed");
                }
            }
            EngineEvent::ViewCreationFailed { id } => {
                self.on_view_creation_failed(id);
            }
            EngineEvent::ProfileProcessExited { profile, ids } => {
                self.on_profile_process_exit(profile, ids)
            }
            EngineEvent::Crashed { id } => self.on_crashed(id),
            EngineEvent::Captured { .. } => {}
            EngineEvent::HtmlExtracted {
                id,
                html,
                truncated,
            } => self.on_html_extracted(id, html, truncated),
            EngineEvent::HistoryEntries {
                id,
                request,
                entries,
            } => self.on_history_entries(id, request, entries),
            EngineEvent::StoreButtonClicked { id, extension } => {
                self.store_button_clicked(id, extension);
            }
            EngineEvent::FindResult {
                id,
                query,
                matches,
                active,
            } => {
                // Only the page being searched may answer; a result from a
                // page left behind would describe matches no one can see.
                if self.find_target == Some(id) {
                    (self.emit)(Projection::FindResult(zephium_ipc::FindResultView {
                        query,
                        matches,
                        active,
                    }));
                }
            }
            EngineEvent::ShortcutPressed { .. }
            | EngineEvent::ExtensionActionMenuSelected { .. } => {}
            EngineEvent::TitleChanged { id, title } => {
                self.crash.presentations.remove(&id);
                // Pages re-publish the title they already have (counters,
                // tickers, frameworks on every route); each would cost chrome a
                // projection, history a write and extensions a new surface.
                if !self.items.set_title(id, title.clone()) {
                    return;
                }
                if self.last_visits.get(&id).is_some_and(|(_, recorded)| {
                    recorded.elapsed() < std::time::Duration::from_secs(60)
                }) {
                    self.pending_visit_titles.insert(id);
                    if let Some(queue) = &self.self_queue {
                        queue.schedule_visit_titles(
                            std::time::Instant::now() + std::time::Duration::from_secs(1),
                        );
                    }
                }
                self.project_tab(id);
                self.sync_extension_browser_surface_metadata(id);
            }
            EngineEvent::LoadingChanged { id, loading } => {
                // Loading callbacks belong to an exact live native view. A
                // queued callback for a closed/discarded or unknown item must
                // not mutate shell state, start favicon work, or warm a
                // renderer using a fallback partition.
                if !self.items.tab(id).is_some_and(TabState::has_view) {
                    crate::diagnostic!("engine: ignored loading event for unknown native view");
                    return;
                }
                if loading {
                    self.cancel_discard_probe(id);
                    self.crash.presentations.remove(&id);
                }
                self.items.set_loading(id, loading);
                self.project_tab(id);
                if !loading {
                    // The first URL observation may precede the renderer's
                    // asynchronous image decode. Poll immediately at load
                    // completion as well as through the bounded timer.
                    self.favicon_load_completed(id);
                    self.warm_spare_after_load(id);
                    self.capture_loaded_tab_preview(id);
                }
                self.sync_extension_browser_surface_metadata(id);
            }
            EngineEvent::UrlChanged { id, url } => {
                self.cancel_discard_probe(id);
                let Ok(committed_url) = url::Url::parse(&url) else {
                    crate::diagnostic!("engine: rejected invalid or unknown committed URL event");
                    return;
                };
                self.https_first_settled(id, &committed_url);
                if !navigation::is_browser_target(&committed_url) {
                    crate::diagnostic!("engine: rejected invalid or unknown committed URL event");
                    return;
                }
                // Expected, not rejected: the view under a refused first page.
                if self.items.is_refused_stand_in(id, &committed_url) {
                    return;
                }
                let first_committed_url = self.items.tab(id).is_some_and(|tab| tab.url.is_none());
                // The destination's first load may redirect. An explicit
                // navigation elsewhere can supersede that load before it commits.
                let adopt_new_tab_destination =
                    first_committed_url && self.new_tab_destination_is_current(id);
                let uncovered = self
                    .items
                    .tab(id)
                    .is_some_and(TabState::failure_covers_page);
                let replace_stale_title = self
                    .items
                    .tab(id)
                    .and_then(|tab| tab.url.as_ref())
                    .is_none_or(|previous| !same_browser_origin(previous, &committed_url));
                if !self.items.set_committed_url(id, committed_url.clone()) {
                    crate::diagnostic!("engine: rejected invalid or unknown committed URL event");
                    return;
                }
                self.update_new_tab_destination(id, &committed_url, adopt_new_tab_destination);
                if uncovered {
                    // The view holds a real document again; lay it out before
                    // its presentation is acknowledged.
                    let _ = self.relayout();
                }
                if replace_stale_title {
                    // Browser chrome may be projected before the new document
                    // publishes a title. Never carry a prior origin's trusted
                    // label across the exact URL acknowledgement that unlocks
                    // presentation; use a neutral URL-derived label meanwhile.
                    self.items
                        .set_title(id, neutral_title_for_url(&committed_url));
                }
                self.reconcile_zoom(id);
                self.maybe_discover_favicon(id);
                // History is attributed to the profile that owns the item,
                // not the focused window; incognito profiles never record.
                let recording = self.storage_profile_of_item(id).filter(|p| {
                    self.storage_profile_kind(*p)
                        .is_some_and(|kind| kind != ProfileKind::Incognito)
                });
                if let Some(profile) = recording.filter(|_| self.should_record_visit(id, &url)) {
                    let title = self
                        .items
                        .tab(id)
                        .map(|t| t.title.clone())
                        .unwrap_or_default();
                    self.store.record_visit(profile, url.clone(), title);
                    self.extension_visit_recorded(profile, &url);
                }
                self.schedule_url_checkpoint(id);
                if first_committed_url {
                    // Keep the real privileged New Tab projection and native
                    // frame until the exact presentation eval replaces it.
                    // All generic projections remain URL-free for this item,
                    // so they cannot create an empty gap ahead of that eval.
                    self.presentation.deferred_first_content_layout.insert(id);
                } else {
                    self.project_tab(id);
                }
                self.sync_extension_browser_surface_metadata(id);
            }
        }
    }

    pub(super) fn sync_extension_browser_surface_metadata(&mut self, id: ItemId) {
        let Some(profile) = self.storage_profile_of_item(id) else {
            return;
        };
        let settlement = self.sync_extension_browser_surface(profile);
        if settlement.failed(profile) {
            crate::diagnostic!(
                "extensions: native browser metadata projection was not admitted; retaining the prior generation"
            );
        }
    }

    fn engine_event_targets_quarantined_profile(&self, event: &EngineEvent) -> bool {
        let profile = match event {
            EngineEvent::RuntimeRestartRequired => None,
            EngineEvent::ContentRulesSettled { profile, .. }
            | EngineEvent::ViewDiscarded { profile, .. }
            | EngineEvent::ViewDiscardRefused { profile, .. }
            | EngineEvent::DormancyRefused { profile, .. }
            | EngineEvent::PageMemory { profile, .. }
            | EngineEvent::ProfileProcessExited { profile, .. }
            | EngineEvent::ProfileRestartRequired { profile } => Some(*profile),
            EngineEvent::UserContentSettled {
                scope: ContentScope::Profile(profile),
                ..
            } => Some(*profile),
            EngineEvent::UserContentSettled {
                scope: ContentScope::Global,
                ..
            } => None,
            // Requests must reach their handler even during retirement so the
            // retained native completion receives an explicit rejection.
            EngineEvent::ExtensionBrowserRequested { .. } => None,
            EngineEvent::ExtensionCreatedTabReplied { profile, .. } => Some(*profile),
            // Teardown must still remove a typed marker during retirement.
            EngineEvent::ExtensionPageClosed { .. } => None,
            EngineEvent::ExtensionPageChanged { profile, .. } => Some(*profile),
            EngineEvent::ExtensionActionsSnapshotSettled { profile, .. } => Some(*profile),
            EngineEvent::ExtensionActionSettled { profile, .. } => Some(*profile),
            EngineEvent::ExtensionActionMenuSelected { profile, .. } => Some(*profile),
            EngineEvent::ExtensionActionsInvalidated { profile } => Some(*profile),
            EngineEvent::WebExtensionSettled { profile, .. } => Some(*profile),
            EngineEvent::WebExtensionAccessRequested(request) => Some(request.profile),
            EngineEvent::WebExtensionAccessRemoved(removal) => Some(removal.profile),
            // Answered even during retirement, so the extension hears why.
            EngineEvent::WebExtensionDataRequested(_) => None,
            EngineEvent::WebExtensionDataInterest { profile, .. } => Some(*profile),
            EngineEvent::ExtensionActionShortcutRequested { runtime, .. } => {
                Some(runtime.profile())
            }
            EngineEvent::SplitChanged { window, .. } => {
                self.windows.get(*window).map(|window| window.profile)
            }
            EngineEvent::TitleChanged { id, .. }
            | EngineEvent::UrlChanged { id, .. }
            | EngineEvent::PresentationPending { id, .. }
            | EngineEvent::PresentationReady { id, .. }
            | EngineEvent::NavigationFailed { id, .. }
            | EngineEvent::NavigationFailureReported { id, .. }
            | EngineEvent::ZoomSettled { id, .. }
            | EngineEvent::ZoomGesture { id, .. }
            | EngineEvent::PaneFocused { id }
            | EngineEvent::NativeActionFailed { id, .. }
            | EngineEvent::LoadingChanged { id, .. }
            | EngineEvent::ContentProtectionChanged { id, .. }
            | EngineEvent::FaviconPixels { id, .. }
            | EngineEvent::FaviconRasterFailed { id, .. }
            | EngineEvent::FaviconCandidates { id, .. }
            | EngineEvent::FaviconImage { id, .. }
            | EngineEvent::DiscardSafety { id, .. }
            | EngineEvent::NavState { id, .. }
            | EngineEvent::NativeTabCloseRequested { id }
            | EngineEvent::MediaReturnRequested { id }
            | EngineEvent::PageOpenBlocked { id, .. }
            | EngineEvent::NativeNavigationRefused { id, .. }
            | EngineEvent::ExternalAppRequested { id, .. }
            | EngineEvent::HttpAuthRequested { id, .. }
            | EngineEvent::HttpAuthEnded { id, .. }
            | EngineEvent::DownloadPermissionRequested { id, .. }
            | EngineEvent::DownloadPermissionEnded { id, .. }
            | EngineEvent::InsecureAutofillRequested { id }
            | EngineEvent::FocusBlocked { id, .. }
            | EngineEvent::NavigationBlocked { id, .. }
            | EngineEvent::NativeTabOpened { id, .. }
            | EngineEvent::LinkedDownloadStarted { id }
            | EngineEvent::NewWindowRequested { id, .. }
            | EngineEvent::DownloadRequested { id, .. }
            | EngineEvent::ViewCreationFailed { id }
            | EngineEvent::Crashed { id }
            | EngineEvent::Captured { id, .. }
            | EngineEvent::HtmlExtracted { id, .. }
            | EngineEvent::HistoryEntries { id, .. }
            | EngineEvent::FindResult { id, .. }
            | EngineEvent::StoreButtonClicked { id, .. } => self.profile_of_item(*id),
            EngineEvent::MediaCaptureChanged { id, .. }
            | EngineEvent::AudioChanged { id, .. }
            | EngineEvent::MediaChanged { id, .. }
            | EngineEvent::PageResponsiveness { id, .. }
            | EngineEvent::FullscreenChanged { id, .. } => self.profile_of_item(*id),
            EngineEvent::PermissionRequested { profile, .. }
            | EngineEvent::WorkPageFavicon { profile, .. } => Some(*profile),
            EngineEvent::ShortcutPressed { item, .. } => self.profile_of_item(*item),
        };
        profile.is_some_and(|profile| {
            self.profile_deletion_quarantines(profile)
                || self
                    .owner_profile_of_storage(profile)
                    .is_some_and(|owner| self.profile_deletion_quarantines(owner))
        })
    }

    /// A visit is recorded when its URL commits, which is before the document
    /// publishes a title, so the row holds a URL-derived placeholder until the
    /// real one arrives. Coalesce titles until the next title wake and
    /// replace it while that visit is still within its 60-second amend window.
    pub(super) fn flush_visit_titles(&mut self) {
        for id in std::mem::take(&mut self.pending_visit_titles) {
            let Some(title) = self.items.tab(id).map(|tab| tab.title.clone()) else {
                continue;
            };
            if !self.amend_recorded_visit_title(id, &title)
                && self.last_visits.get(&id).is_some_and(|(_, recorded)| {
                    recorded.elapsed() < std::time::Duration::from_secs(60)
                })
            {
                self.pending_visit_titles.insert(id);
            }
        }
        if !self.pending_visit_titles.is_empty() {
            if let Some(queue) = &self.self_queue {
                queue.schedule_visit_titles(
                    std::time::Instant::now() + std::time::Duration::from_secs(1),
                );
            }
        }
    }

    fn amend_recorded_visit_title(&mut self, id: ItemId, title: &str) -> bool {
        let Some((recorded_url, recorded)) = self.last_visits.get(&id) else {
            return true;
        };
        if recorded.elapsed() >= std::time::Duration::from_secs(60) {
            return true;
        }
        let recorded_url = recorded_url.clone();
        if self
            .items
            .tab(id)
            .and_then(|tab| tab.url.as_ref())
            .is_none_or(|url| url.as_str() != recorded_url)
        {
            return true;
        }
        let Some(profile) = self.storage_profile_of_item(id).filter(|profile| {
            self.storage_profile_kind(*profile)
                .is_some_and(|kind| kind != ProfileKind::Incognito)
        }) else {
            return true;
        };
        self.store
            .amend_visit_title(profile, recorded_url, title.to_owned())
    }

    fn should_record_visit(&mut self, id: ItemId, url: &str) -> bool {
        const REPEATED_URL_MIN: std::time::Duration = std::time::Duration::from_secs(30);
        const NAVIGATION_MIN: std::time::Duration = std::time::Duration::from_secs(1);
        let now = std::time::Instant::now();
        if let Some((previous, recorded)) = self.last_visits.get(&id) {
            let minimum = if previous == url {
                REPEATED_URL_MIN
            } else {
                NAVIGATION_MIN
            };
            if now.duration_since(*recorded) < minimum {
                return false;
            }
        }
        self.last_visits.insert(id, (url.to_owned(), now));
        self.pending_visit_titles.remove(&id);
        true
    }

    /// A pane's WebView2 gained keyboard focus inside the split group: make
    /// that pane's tab active so address field, star and shortcuts follow it.
    fn on_pane_focused(&mut self, id: ItemId) {
        let Some((active, profile, space)) = self
            .windows
            .focused()
            .and_then(|win| win.active.map(|active| (active, win.profile, win.space)))
        else {
            return;
        };
        if active == id || !self.item_in_scope(id, profile, space) {
            return;
        }
        let in_split = self
            .windows
            .focused()
            .and_then(|win| win.splits.as_ref())
            .is_some_and(|tree| tree.contains(id) && self.pane_in_scope(tree, profile, space));
        if !in_split {
            return;
        }
        if self
            .items
            .tab(id)
            .is_some_and(|tab| tab.content == zephium_core::item::TabContent::Web && tab.has_view())
        {
            let effects = self.focus_tab(id);
            let _ = self.apply(effects);
            self.commit(Vec::new());
        }
    }
}

fn same_browser_origin(left: &url::Url, right: &url::Url) -> bool {
    match (origin_of(left), origin_of(right)) {
        (Some(left), Some(right)) => left == right,
        // `about:blank` is the only admitted opaque browser target. Treat it
        // as same-document only when its canonical URL is exactly unchanged.
        (None, None) => left.as_str() == right.as_str(),
        _ => false,
    }
}

fn neutral_title_for_url(url: &url::Url) -> String {
    let Some(host) = url.host_str() else {
        return url.as_str().to_owned();
    };
    match url.port() {
        Some(port) => format!("{host}:{port}"),
        None => host.to_owned(),
    }
}
