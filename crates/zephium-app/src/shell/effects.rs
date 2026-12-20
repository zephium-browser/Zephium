//! Authoritative core-effect application to native engine work.

use super::*;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct NativeWork {
    pub(super) scheduled: bool,
    pub(super) rejected: bool,
    unsupported: bool,
}

impl NativeWork {
    pub(super) fn record(&mut self, admission: NativeDispatch) {
        match admission {
            NativeDispatch::Scheduled => self.scheduled = true,
            NativeDispatch::Rejected => self.rejected = true,
            NativeDispatch::Unsupported => self.unsupported = true,
        }
    }

    pub(super) fn merge(&mut self, other: Self) {
        self.scheduled |= other.scheduled;
        self.rejected |= other.rejected;
        self.unsupported |= other.unsupported;
    }
}

pub(super) fn operation_result(
    outcome: OperationOutcome,
    reason: OperationReason,
) -> OperationDisposition {
    OperationDisposition {
        operation_id: String::new(),
        outcome,
        reason,
    }
}

pub(super) fn mutation_result(native: NativeWork) -> OperationDisposition {
    if native.rejected {
        operation_result(
            OperationOutcome::NativeAdmissionFailed,
            OperationReason::NativeDispatchRejected,
        )
    } else if native.unsupported {
        operation_result(
            OperationOutcome::Rejected,
            OperationReason::UnsupportedCommand,
        )
    } else if native.scheduled {
        operation_result(
            OperationOutcome::Deferred,
            OperationReason::NativeWorkPending,
        )
    } else {
        operation_result(OperationOutcome::Applied, OperationReason::MutationApplied)
    }
}

impl Shell {
    pub(super) fn commit(&mut self, effects: Vec<Effect>) -> NativeWork {
        // Every ordinary committed mutation may change focus, view
        // residency, or split topology. A captured divider path cannot cross
        // that boundary; resize/sidebar geometry updates deliberately bypass
        // `commit` and remain draggable through path-based recomputation.
        self.capture_departed_tab_preview();
        self.drop_divider();
        let mut native = self.apply(effects);
        self.schedule_persist();
        // Visibility has to land before dormancy. WebView2 only accepts a
        // suspend request for an already-hidden controller; recording the
        // request first would permanently lose the transition.
        native.record(self.relayout());
        self.maintain_views();
        self.reconcile_recent_tabs();
        self.project_items();
        self.project_private_if_changed();
        self.project_recently_closed_if_changed();
        self.project_browser_page_if_changed();
        native
    }

    pub(super) fn apply(&mut self, effects: Vec<Effect>) -> NativeWork {
        // Publish the post-mutation logical graph before any Create/Close
        // effect reaches the native FIFO. This lets WebKit resolve a content
        // script's tab without making discarded-tab enumeration create views.
        // Toolbar actions are read only after the Create effects are queued.
        let mut created_profiles = Vec::new();
        for effect in &effects {
            if let Effect::CreateView { id, .. } = effect {
                if let Some(profile) = self.storage_profile_of_item(*id) {
                    if !created_profiles.contains(&profile) {
                        created_profiles.push(profile);
                    }
                }
            }
        }
        let extension_surfaces = self.publish_extension_browser_surfaces();
        let native = self.apply_effects(effects, &extension_surfaces);
        self.refresh_published_extension_actions(&extension_surfaces);
        // A new native view can satisfy an unchanged logical surface (startup
        // after a blocker hold, or a hibernated tab returning). Queue its
        // action read after the Create effect so WebView2 can bind the tab.
        for profile in created_profiles {
            if !extension_surfaces.published(profile) {
                let _ = self.refresh_extension_actions(profile);
            }
        }
        native
    }

    fn apply_effects(
        &mut self,
        effects: Vec<Effect>,
        extension_surfaces: &extension_browser_surface::ExtensionBrowserSurfaceSync,
    ) -> NativeWork {
        // Deletion quarantine dominates every other profile policy. Filter
        // before the blocker gate so an effect can never be retained there
        // and replayed after the extension worker has installed its monotonic
        // retirement fence.
        let mut admitted = Vec::with_capacity(effects.len());
        let mut native = extension_surfaces.native;
        for effect in effects {
            match effect {
                Effect::CreateView { id, .. } if self.profile_deletion_quarantines_item(id) => {
                    self.zoom.pending.remove(&id);
                    self.items.view_creation_failed(id);
                    native.rejected = true;
                    crate::diagnostic!("view-create: profile deletion quarantine");
                }
                Effect::Navigate { id, request, .. }
                    if self.profile_deletion_quarantines_item(id) =>
                {
                    self.items.navigation_failed(id, request);
                    native.rejected = true;
                    crate::diagnostic!(
                        "profile deletion: refused native navigation for quarantined profile"
                    );
                }
                effect => admitted.push(effect),
            }
        }
        let (effects, blocker_native) = self.blocker_gate_effects(admitted);
        native.merge(blocker_native);
        if effects.is_empty() {
            return native;
        }
        // `Items` sets a tab's logical view bit before returning CreateView.
        // A batch (restore or multi-leaf process recovery) can therefore make
        // every prospective view appear resident before the first native
        // create is considered. Subtract this exact, unique optimistic set to
        // recover the pre-batch resident count, then account only successful
        // creates in actor order. This keeps the ceiling exact without
        // rejecting an early visible leaf because a later leaf pre-set its
        // bit.
        let optimistic_creates: std::collections::HashSet<ItemId> = effects
            .iter()
            .filter_map(|effect| match effect {
                Effect::CreateView { id, .. }
                    if self.items.tab(*id).is_some_and(TabState::has_view) =>
                {
                    Some(*id)
                }
                _ => None,
            })
            .collect();
        let mut logical_residents = self
            .items
            .view_ids()
            .len()
            .saturating_sub(optimistic_creates.len());
        let mut rejected_creates = std::collections::HashSet::new();
        let bounds = self.content_region();
        for effect in effects {
            match effect {
                Effect::CreateView { id, url } => {
                    let profile = self.storage_profile_of_item(id);
                    if profile.is_some_and(|profile| extension_surfaces.failed(profile)) {
                        // Extensions lose sight of this tab until the next
                        // publication; the page itself must still open.
                        crate::diagnostic!(
                            "view-create: extension surface unsettled; opening without it"
                        );
                    }
                    if logical_residents >= LIVE_VIEW_ABSOLUTE_LIMIT {
                        crate::diagnostic!(
                            "view-create: resident ceiling live={logical_residents} limit={LIVE_VIEW_ABSOLUTE_LIMIT}"
                        );
                        self.zoom.pending.remove(&id);
                        let waiting = self.wait_for_view_capacity(id, url.clone());
                        if !waiting {
                            self.mark_capacity_blocked(id, url);
                        }
                        rejected_creates.insert(id);
                        if waiting {
                            native.scheduled = true;
                        } else {
                            native.rejected = true;
                        }
                        continue;
                    }
                    self.clear_capacity_status(id);
                    let url = self.https_first(id, &url).unwrap_or(url);
                    if !self
                        .engine
                        .create_view(id, self.partition_of(id), &url, bounds)
                    {
                        crate::diagnostic!("view-create: native dispatch refused");
                        // Dispatch rejection is synchronous and must not rely
                        // on a callback entering an already-overloaded queue.
                        self.zoom.pending.remove(&id);
                        self.items.view_creation_failed(id);
                        rejected_creates.insert(id);
                        native.rejected = true;
                        continue;
                    }
                    self.record_view_creation(id);
                    self.restore_tab_mute(id);
                    logical_residents += 1;
                    native.scheduled = true;
                    // A newly constructed view starts at 1.0. Do not keep or
                    // later persist the scale its tab last had, and bring the
                    // view to what its site shows.
                    let stale = self.items.tab(id).is_some_and(|tab| tab.zoom != 1.0);
                    if stale {
                        self.items.set_zoom(id, 1.0);
                        self.schedule_persist();
                    }
                    let zoom = self.new_view_zoom(id, &url);
                    if zoom != 1.0 {
                        native.record(self.request_zoom(id, zoom, ZoomOrigin::Site));
                    }
                    if stale {
                        self.project_tab(id);
                    }
                }
                Effect::Navigate { id, url, request } => {
                    if rejected_creates.contains(&id) {
                        // `view_creation_failed` already revoked this pending
                        // request. Do not dispatch navigation to a controller
                        // that this batch deliberately did not create.
                        continue;
                    }
                    let url = self.https_first(id, &url).unwrap_or(url);
                    if !self.engine.navigate(id, &url, request) {
                        self.items.navigation_failed(id, request);
                        native.rejected = true;
                    } else {
                        native.scheduled = true;
                    }
                }
                Effect::Close { id } => {
                    self.https_first_forget(id);
                    self.record_view_retirement(id);
                    self.zoom.pending.remove(&id);
                    native.record(self.engine.close(id));
                }
            }
        }
        native
    }
}
