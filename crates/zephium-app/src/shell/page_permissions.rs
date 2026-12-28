//! On-demand, browser-owned page-permission consent coordination.
//!
//! Native WebKit completions remain in the engine. This actor retains only
//! their opaque identity, a bounded authority tuple, and at most two durable
//! catalog rows. The catalog is never loaded at startup. A remembered Allow
//! reaches native code only after Store has reported and this coordinator has
//! re-observed the exact durable decision. One-time answers live here only,
//! for the committed document that asked.

use zephium_core::ids::PagePermissionGrantId;
use zephium_core::permissions::{
    PageOrigin, PagePermissionCatalog, PagePermissionCatalogRevision, PagePermissionChange,
    PagePermissionGrant, PagePermissionKind, PagePermissionPatch, PagePermissionRequest,
    PagePermissionRequestId, PagePermissionRequestKind, PagePermissionRequestSettlement,
    RememberedPagePermission,
};
use zephium_core::ports::engine::PagePermissionOwner;
use zephium_core::ports::store::{
    PagePermissionCatalogLoadOutcome, PagePermissionCatalogMutationOutcome,
};

use super::*;

const PAGE_PERMISSION_SHELL_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(120);
const MAX_DOCUMENT_DECISIONS: usize = 32;
const PAGE_PERMISSION_PROMPTS_ENABLED: bool = cfg!(any(
    test,
    all(
        target_os = "macos",
        feature = "macos-page-permission-prompts"
    )
));

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ReconciliationSource {
    Applied,
    Conflict,
    OutcomeUnknown,
}

#[derive(Clone, Debug)]
struct RetainedAuthority {
    kind: PagePermissionKind,
    grant: Option<PagePermissionGrant>,
}

#[derive(Clone, Debug)]
enum PagePermissionPhase {
    Loading,
    Prompting {
        expected: Option<PagePermissionCatalogRevision>,
        authorities: Vec<RetainedAuthority>,
    },
    Mutating {
        operation_id: String,
        desired: RememberedPagePermission,
    },
    Reconciling {
        operation_id: String,
        desired: RememberedPagePermission,
        source: ReconciliationSource,
    },
}

#[derive(Clone, Debug)]
struct PendingPagePermission {
    profile: ProfileId,
    item: ItemId,
    navigation: NavigationPresentationId,
    request: PagePermissionRequest,
    rememberable: bool,
    deadline: std::time::Instant,
    phase: PagePermissionPhase,
}

struct PermissionAnswer {
    native: NativeAnswer,
    operation: OperationDisposition,
    reconciled: bool,
    once: Option<(PendingPagePermission, RememberedPagePermission)>,
}

/// "Allow this time" or "Don't allow" for one capability, held for the exact
/// tab, origin and committed document that asked, like Chrome's one-time
/// grants. Never written; a durable decision for the site still wins.
#[derive(Clone, Debug)]
struct DocumentDecision {
    profile: ProfileId,
    item: ItemId,
    navigation: NavigationPresentationId,
    origin: PageOrigin,
    kind: PagePermissionKind,
    decision: RememberedPagePermission,
}

#[derive(Default)]
pub(super) struct PagePermissionPromptState {
    pending: Option<PendingPagePermission>,
    /// A native Deny already sent while the store was still writing.
    cancellation: Option<NativeAnswer>,
    answer: Option<PermissionAnswer>,
    foreground: Option<Arc<PagePermissionOwner>>,
    documents: Vec<DocumentDecision>,
    failed_until_restart: bool,
    refused_reloads: std::collections::HashSet<ProfileId>,
    card_host: bool,
    projected_in_sidebar: std::cell::Cell<Option<bool>>,
}

impl PagePermissionPromptState {
    fn owner(&self) -> std::sync::Weak<PagePermissionOwner> {
        self.foreground
            .as_ref()
            .map(Arc::downgrade)
            .unwrap_or_default()
    }

    pub(super) fn will_focus(&mut self, item: ItemId) {
        self.foreground.take_if(|owner| owner.item != item);
    }

    pub(super) fn visible(&self) -> Option<(ProfileId, ItemId, &PagePermissionRequest, bool)> {
        let pending = self.pending.as_ref()?;
        if self.cancellation.is_some() {
            return None;
        }
        match pending.phase {
            PagePermissionPhase::Loading => None,
            PagePermissionPhase::Prompting { .. } => {
                Some((pending.profile, pending.item, &pending.request, false))
            }
            PagePermissionPhase::Mutating { .. } | PagePermissionPhase::Reconciling { .. } => {
                Some((pending.profile, pending.item, &pending.request, true))
            }
        }
    }

    pub(super) fn visible_rememberable(&self) -> bool {
        self.pending
            .as_ref()
            .is_some_and(|pending| pending.rememberable && self.is_visible())
    }

    pub(super) fn is_visible(&self) -> bool {
        self.visible().is_some()
    }

    #[cfg(test)]
    pub(super) fn has_pending(&self) -> bool {
        self.pending.is_some()
    }

    #[cfg(test)]
    pub(super) fn failed_until_restart(&self) -> bool {
        self.failed_until_restart
    }

    #[cfg(test)]
    pub(super) fn remembered_documents(&self) -> usize {
        self.documents.len()
    }

    pub(super) fn record_projected_placement(&self, in_sidebar: Option<bool>) {
        self.projected_in_sidebar.set(in_sidebar);
    }

    fn exact(
        &self,
        profile: ProfileId,
        item: ItemId,
        request: PagePermissionRequestId,
    ) -> Option<&PendingPagePermission> {
        self.pending.as_ref().filter(|pending| {
            pending.profile == profile && pending.item == item && pending.request.id == request
        })
    }

    fn take_exact(
        &mut self,
        profile: ProfileId,
        item: ItemId,
        request: PagePermissionRequestId,
    ) -> Option<PendingPagePermission> {
        self.exact(profile, item, request)?;
        self.pending.take()
    }

    fn document_decision(
        &self,
        pending: &PendingPagePermission,
        kind: PagePermissionKind,
    ) -> Option<RememberedPagePermission> {
        self.documents
            .iter()
            .find(|entry| {
                entry.profile == pending.profile
                    && entry.item == pending.item
                    && entry.navigation == pending.navigation
                    && entry.origin == pending.request.origin
                    && entry.kind == kind
            })
            .map(|entry| entry.decision)
    }

    fn remember_for_document(
        &mut self,
        pending: &PendingPagePermission,
        decision: RememberedPagePermission,
    ) {
        // Answers for an earlier document of this tab can never match again.
        self.documents.retain(|entry| {
            entry.item != pending.item
                || (entry.navigation == pending.navigation
                    && !(entry.origin == pending.request.origin
                        && request_kinds(pending.request.kind).contains(&entry.kind)))
        });
        for kind in request_kinds(pending.request.kind) {
            if self.documents.len() >= MAX_DOCUMENT_DECISIONS {
                // Forgetting the oldest only means that page is asked again.
                self.documents.remove(0);
            }
            self.documents.push(DocumentDecision {
                profile: pending.profile,
                item: pending.item,
                navigation: pending.navigation,
                origin: pending.request.origin.clone(),
                kind: *kind,
                decision,
            });
        }
    }

    fn forget_pending_choice(&mut self, matches: impl FnOnce(&PendingPagePermission) -> bool) {
        if let Some(answer) = &mut self.answer {
            answer.once.take_if(|(pending, _)| matches(pending));
        }
    }

    pub(super) fn forget_documents_except(
        &mut self,
        item: ItemId,
        navigation: NavigationPresentationId,
    ) {
        self.documents
            .retain(|entry| entry.item != item || entry.navigation == navigation);
        self.forget_pending_choice(|pending| {
            pending.item == item && pending.navigation != navigation
        });
    }

    pub(super) fn forget_documents_of_item(&mut self, item: ItemId) {
        self.documents.retain(|entry| entry.item != item);
        self.forget_pending_choice(|pending| pending.item == item);
    }

    pub(super) fn forget_documents_of_profile(&mut self, profile: ProfileId) {
        self.documents.retain(|entry| entry.profile != profile);
        self.forget_pending_choice(|pending| pending.profile == profile);
    }

    /// A change in Site settings replaces any one-time answer for the site.
    pub(super) fn forget_site(
        &mut self,
        profile: ProfileId,
        origin: &PageOrigin,
        kind: PagePermissionKind,
    ) {
        self.documents.retain(|entry| {
            entry.profile != profile || entry.origin != *origin || entry.kind != kind
        });
        self.forget_pending_choice(|pending| {
            pending.profile == profile
                && pending.request.origin == *origin
                && request_kinds(pending.request.kind).contains(&kind)
        });
    }
}

fn request_kinds(kind: PagePermissionRequestKind) -> &'static [PagePermissionKind] {
    const CAMERA: &[PagePermissionKind] = &[PagePermissionKind::Camera];
    const MICROPHONE: &[PagePermissionKind] = &[PagePermissionKind::Microphone];
    const MEDIA: &[PagePermissionKind] =
        &[PagePermissionKind::Camera, PagePermissionKind::Microphone];
    const LOCATION: &[PagePermissionKind] = &[PagePermissionKind::Geolocation];
    match kind {
        PagePermissionRequestKind::Single(PagePermissionKind::Camera) => CAMERA,
        PagePermissionRequestKind::Single(PagePermissionKind::Microphone) => MICROPHONE,
        PagePermissionRequestKind::Single(PagePermissionKind::Geolocation) => LOCATION,
        PagePermissionRequestKind::CameraAndMicrophone => MEDIA,
        PagePermissionRequestKind::Single(_) => &[],
    }
}

fn retain_authorities(
    catalog: &PagePermissionCatalog,
    request: &PagePermissionRequest,
) -> Vec<RetainedAuthority> {
    request_kinds(request.kind)
        .iter()
        .map(|kind| RetainedAuthority {
            kind: *kind,
            grant: catalog
                .grants()
                .iter()
                .find(|grant| grant.origin == request.origin && grant.kind == *kind)
                .cloned(),
        })
        .collect()
}

fn empty_authorities(request: &PagePermissionRequest) -> Vec<RetainedAuthority> {
    request_kinds(request.kind)
        .iter()
        .map(|kind| RetainedAuthority {
            kind: *kind,
            grant: None,
        })
        .collect()
}

/// What is already decided for every requested capability: the durable row
/// where one exists, otherwise this document's one-time answer.
fn decided(
    authorities: &[RetainedAuthority],
    document: impl Fn(PagePermissionKind) -> Option<RememberedPagePermission>,
) -> Option<RememberedPagePermission> {
    let decisions: Vec<_> = authorities
        .iter()
        .map(|entry| {
            entry
                .grant
                .as_ref()
                .map(|grant| grant.decision)
                .or_else(|| document(entry.kind))
        })
        .collect();
    // A block dominates an atomic combined request even if the other
    // capability has never been decided. Prompting in that state would let
    // an Allow Once gesture bypass the denial.
    if decisions.contains(&Some(RememberedPagePermission::Deny)) {
        return Some(RememberedPagePermission::Deny);
    }
    (!decisions.is_empty()
        && decisions
            .iter()
            .all(|decision| *decision == Some(RememberedPagePermission::Allow)))
    .then_some(RememberedPagePermission::Allow)
}

fn durable_decision_matches(
    authorities: &[RetainedAuthority],
    desired: RememberedPagePermission,
) -> bool {
    !authorities.is_empty()
        && authorities.iter().all(|entry| {
            entry
                .grant
                .as_ref()
                .is_some_and(|grant| grant.decision == desired)
        })
}

fn patch_for_decision(
    request: &PagePermissionRequest,
    authorities: &[RetainedAuthority],
    desired: RememberedPagePermission,
) -> Option<PagePermissionPatch> {
    let changes: Vec<_> = authorities
        .iter()
        .filter_map(|entry| match &entry.grant {
            Some(grant) if grant.decision == desired => None,
            Some(grant) => Some(PagePermissionChange::Update {
                id: grant.id,
                expected: grant.revision,
                decision: desired,
            }),
            None => Some(PagePermissionChange::Create {
                id: PagePermissionGrantId::generate(),
                origin: request.origin.clone(),
                kind: entry.kind,
                decision: desired,
            }),
        })
        .collect();
    PagePermissionPatch::new(changes).ok()
}

impl Shell {
    fn page_permission_request_is_foreground(
        &self,
        profile: ProfileId,
        item: ItemId,
        navigation: NavigationPresentationId,
    ) -> bool {
        self.permission_tab_is_foreground(item)
            && self.windows.focused().is_some_and(|window| window.profile == profile)
            // While a replacement waits for chrome, the last presented token
            // still names the previous document. Neither can ask in that gap.
            && !self.presentation.pending_presentations.contains_key(&item)
            && self.presentation.presented_navigations.get(&item)
                .is_some_and(|(current, _)| *current == navigation)
    }

    /// The prompt sits under the address field of the expanded sidebar:
    /// privileged chrome that no page view overlaps, so the page stays on
    /// screen and the rest of the chrome stays usable. Chrome reports when
    /// that field is on screen. A browser page never qualifies: Work floats
    /// its page anywhere over the window.
    pub(super) fn page_permission_in_sidebar(&self) -> bool {
        self.page_permissions.card_host && self.active_browser_page().is_none()
    }

    /// With the sidebar compact or out of view the prompt falls back to a
    /// window-modal sheet, and layout takes the content stage away while it
    /// shows; see `relayout_with`.
    pub(super) fn page_permission_modal(&self) -> bool {
        self.page_permissions.is_visible() && !self.page_permission_in_sidebar()
    }

    pub(super) fn set_page_permission_card_host(&mut self, available: bool) {
        self.page_permissions.card_host = available;
        if self.page_permissions.is_visible() {
            let _ = self.relayout();
        }
    }

    /// Every layout that takes the page off the stage or puts it back also
    /// moves a visible prompt between the sheet and the sidebar.
    pub(super) fn reconcile_page_permission_placement(&self) {
        if self.page_permissions.is_visible()
            && self.page_permissions.projected_in_sidebar.get()
                != Some(self.page_permission_in_sidebar())
        {
            self.project_page_permission_prompt();
        }
    }

    pub(super) fn on_page_permission_request(
        &mut self,
        profile: ProfileId,
        item: ItemId,
        navigation: NavigationPresentationId,
        request: PagePermissionRequest,
    ) {
        let profile_kind = self.profiles.get(profile).map(|profile| profile.kind);
        // Private profiles never read or write durable policy.
        let rememberable = matches!(
            profile_kind,
            Some(ProfileKind::Default | ProfileKind::Named)
        );
        if !self.bootstrapped
            || !PAGE_PERMISSION_PROMPTS_ENABLED
            || self.page_permissions.failed_until_restart
            || self.page_permissions.refused_reloads.contains(&profile)
            || self.page_permissions.pending.is_some()
            || self.page_permissions.answer.is_some()
            || profile_kind.is_none()
            || (rememberable && self.degraded_storage_profiles.contains(&profile))
            || request_kinds(request.kind).is_empty()
            || !self.page_permission_request_is_foreground(profile, item, navigation)
        {
            self.settle_native_page_permission(
                profile,
                item,
                request.id,
                PagePermissionRequestSettlement::Deny,
            );
            return;
        }

        let owner = PagePermissionOwner {
            profile,
            item,
            navigation,
        };
        if self.page_permissions.foreground.as_deref() != Some(&owner) {
            self.page_permissions.foreground = Some(Arc::new(owner));
        }
        let now = std::time::Instant::now();
        let deadline = now
            .checked_add(PAGE_PERMISSION_SHELL_TIMEOUT)
            .unwrap_or(now);
        let request_id = request.id;
        let phase = if rememberable {
            PagePermissionPhase::Loading
        } else {
            PagePermissionPhase::Prompting {
                expected: None,
                authorities: empty_authorities(&request),
            }
        };
        let pending = PendingPagePermission {
            profile,
            item,
            navigation,
            request,
            rememberable,
            deadline,
            phase,
        };
        if !rememberable {
            let authorities = empty_authorities(&pending.request);
            if let Some(decision) = decided(&authorities, |kind| {
                self.page_permissions.document_decision(&pending, kind)
            }) {
                let settlement = match decision {
                    RememberedPagePermission::Allow => PagePermissionRequestSettlement::Allow,
                    RememberedPagePermission::Deny => PagePermissionRequestSettlement::Deny,
                };
                self.settle_native_page_permission(profile, item, request_id, settlement);
                return;
            }
        }
        self.page_permissions.pending = Some(pending);
        if let Some(queue) = &self.self_queue {
            queue.schedule_page_permission(profile, item, request_id, deadline);
        }
        if !rememberable {
            if self.relayout() != NativeDispatch::Scheduled {
                self.fail_page_permission_request(
                    profile,
                    item,
                    request_id,
                    None,
                    OperationReason::NativeDispatchRejected,
                    false,
                );
                return;
            }
            self.project_page_permission_prompt();
            return;
        }
        if !self.load_page_permission_catalog(profile, item) {
            self.fail_page_permission_request(
                profile,
                item,
                request_id,
                None,
                OperationReason::StoreAdmissionRejected,
                false,
            );
        }
    }

    fn load_page_permission_catalog(&self, profile: ProfileId, item: ItemId) -> bool {
        let Some(pending) = self.page_permissions.pending.as_ref() else {
            return false;
        };
        let request = pending.request.id;
        let Some(queue) = self.self_queue.as_ref() else {
            return false;
        };
        let callback = CallbackHandle {
            queue: Arc::downgrade(&queue.inner),
        };
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            self.store.load_page_permission_catalog(
                profile,
                Box::new(move |outcome| {
                    let _ = callback.dispatch(Command::PagePermissionCatalogLoaded {
                        profile,
                        item,
                        request,
                        outcome: Box::new(outcome),
                    });
                }),
            )
        }))
        .unwrap_or(false)
    }

    fn revalidate_page_permission(
        &mut self,
        profile: ProfileId,
        item: ItemId,
        request: PagePermissionRequestId,
    ) -> bool {
        let Some(pending) = self.page_permissions.exact(profile, item, request) else {
            return false;
        };
        if std::time::Instant::now() >= pending.deadline {
            self.on_page_permission_timeout(profile, item, request);
            return false;
        }
        if self.page_permissions.cancellation.is_none()
            && !self.page_permission_request_is_foreground(profile, item, pending.navigation)
        {
            self.cancel_page_permission_request(profile, item, request);
            // A catalog read may still reconcile a decision accepted before
            // the tab lost focus. It must not deliver that decision.
            return self
                .page_permissions
                .exact(profile, item, request)
                .is_some();
        }
        true
    }

    pub(super) fn settle_page_permission_catalog_load(
        &mut self,
        profile: ProfileId,
        item: ItemId,
        request: PagePermissionRequestId,
        outcome: PagePermissionCatalogLoadOutcome,
    ) {
        if !self.revalidate_page_permission(profile, item, request) {
            return;
        }
        let Some(pending) = self.page_permissions.pending.clone() else {
            return;
        };
        let phase = pending.phase.clone();
        let request_payload = pending.request.clone();
        let catalog = match outcome {
            PagePermissionCatalogLoadOutcome::Loaded(catalog) => catalog,
            PagePermissionCatalogLoadOutcome::NotRegistered
            | PagePermissionCatalogLoadOutcome::DegradedProfile => {
                // A write can outlive the profile that owned it. Its catalog
                // disappearing during deletion says nothing about other profiles.
                let deleted = matches!(outcome, PagePermissionCatalogLoadOutcome::NotRegistered)
                    && (self.profile_deletion_quarantines(profile)
                        || self.profiles.get(profile).is_none());
                let operation_id = match phase {
                    PagePermissionPhase::Mutating { operation_id, .. }
                    | PagePermissionPhase::Reconciling { operation_id, .. } => Some(operation_id),
                    PagePermissionPhase::Loading | PagePermissionPhase::Prompting { .. } => None,
                };
                self.fail_page_permission_request(
                    profile,
                    item,
                    request,
                    operation_id,
                    OperationReason::StoreReconciliationFailed,
                    !deleted,
                );
                return;
            }
            PagePermissionCatalogLoadOutcome::Failed => {
                let operation_id = match phase {
                    PagePermissionPhase::Mutating { operation_id, .. }
                    | PagePermissionPhase::Reconciling { operation_id, .. } => Some(operation_id),
                    PagePermissionPhase::Loading | PagePermissionPhase::Prompting { .. } => None,
                };
                self.fail_page_permission_request(
                    profile,
                    item,
                    request,
                    operation_id,
                    OperationReason::StoreAdmissionRejected,
                    false,
                );
                return;
            }
        };
        let authorities = retain_authorities(&catalog, &request_payload);

        match phase {
            PagePermissionPhase::Loading => {
                if let Some(decision) = decided(&authorities, |kind| {
                    self.page_permissions.document_decision(&pending, kind)
                }) {
                    self.complete_page_permission_request(
                        profile, item, request, decision, None, false,
                    );
                    return;
                }
                if let Some(pending) = self.page_permissions.pending.as_mut() {
                    pending.phase = PagePermissionPhase::Prompting {
                        expected: Some(catalog.revision()),
                        authorities,
                    };
                }
                if self.relayout() != NativeDispatch::Scheduled {
                    self.fail_page_permission_request(
                        profile,
                        item,
                        request,
                        None,
                        OperationReason::NativeDispatchRejected,
                        false,
                    );
                    return;
                }
                self.project_page_permission_prompt();
            }
            PagePermissionPhase::Reconciling {
                operation_id,
                desired,
                source,
            } => {
                // Reconciliation proves the complete requested authority
                // tuple, not merely the effective native outcome. A single
                // durable Deny is enough to reject a combined request during
                // admission, but it is not truthful evidence that an
                // `Always deny` mutation durably covered every capability.
                if durable_decision_matches(&authorities, desired) {
                    let (outcome, reason) = match source {
                        ReconciliationSource::Conflict => {
                            (OperationOutcome::NoOp, OperationReason::StateUnchanged)
                        }
                        ReconciliationSource::Applied | ReconciliationSource::OutcomeUnknown => {
                            (OperationOutcome::Applied, OperationReason::MutationApplied)
                        }
                    };
                    self.complete_page_permission_request(
                        profile,
                        item,
                        request,
                        desired,
                        Some(OperationDisposition {
                            operation_id,
                            outcome,
                            reason,
                        }),
                        false,
                    );
                    return;
                }
                let (reason, terminal) = match source {
                    ReconciliationSource::Conflict => (OperationReason::StoreConflict, false),
                    ReconciliationSource::OutcomeUnknown => {
                        (OperationReason::StoreOutcomeUnknown, false)
                    }
                    ReconciliationSource::Applied => {
                        (OperationReason::StoreReconciliationFailed, true)
                    }
                };
                self.fail_page_permission_request(
                    profile,
                    item,
                    request,
                    Some(operation_id),
                    reason,
                    terminal,
                );
            }
            PagePermissionPhase::Prompting { .. } | PagePermissionPhase::Mutating { .. } => {
                self.fail_page_permission_request(
                    profile,
                    item,
                    request,
                    None,
                    OperationReason::StoreReconciliationFailed,
                    true,
                );
            }
        }
    }

    pub(super) fn begin_page_permission_response(
        &mut self,
        operation_id: String,
        profile: ProfileId,
        item: ItemId,
        request: PagePermissionRequestId,
        decision: PagePermissionPromptDecision,
    ) -> Option<OperationDisposition> {
        if !self.revalidate_page_permission(profile, item, request) {
            return Some(operation_result(
                OperationOutcome::Rejected,
                OperationReason::InvalidScope,
            ));
        }
        let (expected, authorities, request_payload) = match self.page_permissions.pending.as_ref()
        {
            Some(PendingPagePermission {
                request,
                phase:
                    PagePermissionPhase::Prompting {
                        expected,
                        authorities,
                    },
                ..
            }) => (*expected, authorities.clone(), request.clone()),
            _ => {
                return Some(operation_result(
                    OperationOutcome::Rejected,
                    OperationReason::InvalidScope,
                ));
            }
        };

        let (desired, remember) = match decision {
            PagePermissionPromptDecision::AllowOnce => (RememberedPagePermission::Allow, false),
            PagePermissionPromptDecision::AlwaysAllow => (RememberedPagePermission::Allow, true),
            PagePermissionPromptDecision::DenyOnce | PagePermissionPromptDecision::Dismiss => {
                (RememberedPagePermission::Deny, false)
            }
            PagePermissionPromptDecision::AlwaysDeny => (RememberedPagePermission::Deny, true),
        };
        if !remember {
            self.complete_page_permission_request(
                profile,
                item,
                request,
                desired,
                Some(OperationDisposition {
                    operation_id,
                    outcome: OperationOutcome::Applied,
                    reason: OperationReason::MutationApplied,
                }),
                decision != PagePermissionPromptDecision::Dismiss,
            );
            return None;
        }

        let Some(expected) = expected else {
            return Some(operation_result(
                OperationOutcome::Rejected,
                OperationReason::InvalidScope,
            ));
        };

        let Some(patch) = patch_for_decision(&request_payload, &authorities, desired) else {
            return Some(operation_result(
                OperationOutcome::Rejected,
                OperationReason::StoreReconciliationFailed,
            ));
        };
        if let Some(pending) = self.page_permissions.pending.as_mut() {
            pending.phase = PagePermissionPhase::Mutating {
                operation_id: operation_id.clone(),
                desired,
            };
        }
        self.project_page_permission_prompt();
        let Some(queue) = self.self_queue.as_ref() else {
            self.fail_page_permission_request(
                profile,
                item,
                request,
                Some(operation_id),
                OperationReason::StoreAdmissionRejected,
                false,
            );
            return None;
        };
        let callback = CallbackHandle {
            queue: Arc::downgrade(&queue.inner),
        };
        let admitted = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            self.store.mutate_page_permission_catalog(
                profile,
                expected,
                patch,
                Box::new(move |outcome| {
                    let _ = callback.dispatch(Command::PagePermissionCatalogMutated {
                        profile,
                        item,
                        request,
                        outcome: Box::new(outcome),
                    });
                }),
            )
        }))
        .unwrap_or(false);
        if !admitted {
            self.fail_page_permission_request(
                profile,
                item,
                request,
                Some(operation_id),
                OperationReason::StoreAdmissionRejected,
                false,
            );
        }
        None
    }

    pub(super) fn settle_page_permission_catalog_mutation(
        &mut self,
        profile: ProfileId,
        item: ItemId,
        request: PagePermissionRequestId,
        outcome: PagePermissionCatalogMutationOutcome,
    ) {
        if self
            .page_permissions
            .exact(profile, item, request)
            .is_none()
        {
            return;
        }
        let Some(PendingPagePermission {
            phase:
                PagePermissionPhase::Mutating {
                    operation_id,
                    desired,
                },
            ..
        }) = self.page_permissions.pending.as_ref()
        else {
            return;
        };
        let operation_id = operation_id.clone();
        let desired = *desired;
        let source = match outcome {
            PagePermissionCatalogMutationOutcome::Applied(_) => ReconciliationSource::Applied,
            PagePermissionCatalogMutationOutcome::Conflict { .. } => ReconciliationSource::Conflict,
            PagePermissionCatalogMutationOutcome::OutcomeUnknown => {
                ReconciliationSource::OutcomeUnknown
            }
            PagePermissionCatalogMutationOutcome::Invalid
            | PagePermissionCatalogMutationOutcome::RevisionExhausted => {
                self.fail_page_permission_request(
                    profile,
                    item,
                    request,
                    Some(operation_id),
                    OperationReason::StoreReconciliationFailed,
                    true,
                );
                return;
            }
            PagePermissionCatalogMutationOutcome::NotRegistered
            | PagePermissionCatalogMutationOutcome::DegradedProfile
            | PagePermissionCatalogMutationOutcome::LimitReached
            | PagePermissionCatalogMutationOutcome::Failed => {
                self.fail_page_permission_request(
                    profile,
                    item,
                    request,
                    Some(operation_id),
                    OperationReason::StoreAdmissionRejected,
                    false,
                );
                return;
            }
        };
        if let Some(pending) = self.page_permissions.pending.as_mut() {
            pending.phase = PagePermissionPhase::Reconciling {
                operation_id,
                desired,
                source,
            };
        }
        if !self.load_page_permission_catalog(profile, item) {
            let operation_id = match self.page_permissions.pending.as_ref().map(|p| &p.phase) {
                Some(PagePermissionPhase::Reconciling { operation_id, .. }) => {
                    Some(operation_id.clone())
                }
                _ => None,
            };
            // The store can refuse a reload when its queue fills. Block
            // further use of that profile's unverified policy until restart.
            self.page_permissions
                .refused_reloads
                .retain(|id| self.profiles.get(*id).is_some());
            if self.profiles.get(profile).is_some() {
                self.page_permissions.refused_reloads.insert(profile);
            }
            self.fail_page_permission_request(
                profile,
                item,
                request,
                operation_id,
                OperationReason::StoreAdmissionRejected,
                false,
            );
        }
    }

    pub(super) fn on_page_permission_timeout(
        &mut self,
        profile: ProfileId,
        item: ItemId,
        request: PagePermissionRequestId,
    ) {
        let Some(pending) = self.page_permissions.exact(profile, item, request) else {
            return;
        };
        // Neither the watchdog nor shutdown can prove that an admitted write
        // failed. Tell chrome that its result is unknown.
        let operation = match &pending.phase {
            PagePermissionPhase::Mutating { operation_id, .. }
            | PagePermissionPhase::Reconciling { operation_id, .. } => Some(OperationDisposition {
                operation_id: operation_id.clone(),
                outcome: OperationOutcome::Deferred,
                reason: OperationReason::StoreOutcomeUnknown,
            }),
            _ => None,
        };
        self.complete_page_permission_request(
            profile,
            item,
            request,
            RememberedPagePermission::Deny,
            operation,
            false,
        );
    }

    pub(super) fn cancel_page_permission_if_not_foreground(&mut self) {
        if self
            .page_permissions
            .foreground
            .as_ref()
            .is_some_and(|owner| {
                !self.page_permission_request_is_foreground(
                    owner.profile,
                    owner.item,
                    owner.navigation,
                )
            })
        {
            self.page_permissions.foreground = None;
        }
        let Some(pending) = self.page_permissions.pending.as_ref() else {
            return;
        };
        if self.page_permission_request_is_foreground(
            pending.profile,
            pending.item,
            pending.navigation,
        ) {
            return;
        }
        self.cancel_page_permission_request(pending.profile, pending.item, pending.request.id);
    }

    pub(super) fn cancel_page_permission_for_item(&mut self, item: ItemId) {
        self.page_permissions
            .foreground
            .take_if(|owner| owner.item == item);
        let Some(pending) = self
            .page_permissions
            .pending
            .as_ref()
            .filter(|pending| pending.item == item)
        else {
            return;
        };
        self.cancel_page_permission_request(pending.profile, pending.item, pending.request.id);
    }

    /// Another document committed in `item`: what the earlier one was asked
    /// or answered ends with it.
    pub(super) fn end_page_permission_documents_except(
        &mut self,
        item: ItemId,
        navigation: NavigationPresentationId,
    ) {
        self.page_permissions
            .foreground
            .take_if(|owner| owner.item == item && owner.navigation != navigation);
        self.page_permissions
            .forget_documents_except(item, navigation);
        if let Some(pending) = self
            .page_permissions
            .pending
            .as_ref()
            .filter(|pending| pending.item == item && pending.navigation != navigation)
        {
            self.cancel_page_permission_request(pending.profile, pending.item, pending.request.id);
        }
    }

    pub(super) fn forget_page_permission_documents_of_item(&mut self, item: ItemId) {
        self.page_permissions.forget_documents_of_item(item);
    }

    pub(super) fn cancel_page_permission_for_profile(&mut self, profile: ProfileId) {
        self.page_permissions
            .foreground
            .take_if(|owner| owner.profile == profile);
        self.page_permissions.forget_documents_of_profile(profile);
        let Some(pending) = self
            .page_permissions
            .pending
            .as_ref()
            .filter(|pending| pending.profile == profile)
        else {
            return;
        };
        self.cancel_page_permission_request(pending.profile, pending.item, pending.request.id);
    }

    pub(super) fn cancel_pending_page_permission_for_shutdown(&mut self) {
        self.page_permissions.foreground = None;
        let Some(pending) = self.page_permissions.pending.as_ref() else {
            return;
        };
        self.on_page_permission_timeout(pending.profile, pending.item, pending.request.id);
    }

    fn cancel_page_permission_request(
        &mut self,
        profile: ProfileId,
        item: ItemId,
        request: PagePermissionRequestId,
    ) {
        let Some(pending) = self.page_permissions.exact(profile, item, request) else {
            return;
        };
        if self.page_permissions.cancellation.is_some() {
            return;
        }
        if matches!(
            pending.phase,
            PagePermissionPhase::Mutating { .. } | PagePermissionPhase::Reconciling { .. }
        ) {
            // The store owns this write. Deny the page now and leave the
            // original callback and deadline responsible for its disposition.
            self.page_permissions.cancellation = Some(self.submit_page_permission(
                profile,
                item,
                request,
                PagePermissionRequestSettlement::Deny,
            ));
            self.project_page_permission_prompt();
            let _ = self.relayout();
            return;
        }
        self.complete_page_permission_request(
            profile,
            item,
            request,
            RememberedPagePermission::Deny,
            None,
            false,
        );
    }

    fn complete_page_permission_request(
        &mut self,
        profile: ProfileId,
        item: ItemId,
        request: PagePermissionRequestId,
        decision: RememberedPagePermission,
        operation: Option<OperationDisposition>,
        once: bool,
    ) {
        let was_visible = self.page_permissions.is_visible();
        let Some(pending) = self.page_permissions.take_exact(profile, item, request) else {
            return;
        };
        if let Some(queue) = &self.self_queue {
            queue.cancel_page_permission(profile, item, request);
        }
        let settlement = match decision {
            RememberedPagePermission::Allow => PagePermissionRequestSettlement::Allow,
            RememberedPagePermission::Deny => PagePermissionRequestSettlement::Deny,
        };
        let cancellation = self.page_permissions.cancellation.take();
        match operation {
            Some(mut operation)
                if cancellation.is_some() && decision == RememberedPagePermission::Allow =>
            {
                // A saved Allow did not reach this document. Keep the durable
                // reason to distinguish a committed policy from a failed write.
                operation.outcome = OperationOutcome::NativeAdmissionFailed;
                (self.emit)(Projection::OperationProcessed(operation));
            }
            Some(operation)
                if matches!(
                    operation.outcome,
                    OperationOutcome::Applied | OperationOutcome::NoOp
                ) =>
            {
                let native = cancellation.unwrap_or_else(|| {
                    self.submit_page_permission(profile, item, request, settlement)
                });
                self.page_permissions.answer = Some(PermissionAnswer {
                    native,
                    operation,
                    reconciled: matches!(pending.phase, PagePermissionPhase::Reconciling { .. }),
                    once: once.then_some((pending, decision)),
                });
                self.finish_page_permission_answer(false);
            }
            other => {
                if cancellation.is_none() {
                    self.settle_native_page_permission(profile, item, request, settlement);
                }
                if let Some(operation) = other {
                    (self.emit)(Projection::OperationProcessed(operation));
                }
            }
        }
        if was_visible {
            self.project_page_permission_prompt();
            let _ = self.relayout();
        }
    }

    fn submit_page_permission(
        &self,
        profile: ProfileId,
        item: ItemId,
        request: PagePermissionRequestId,
        settlement: PagePermissionRequestSettlement,
    ) -> NativeAnswer {
        NativeAnswer::submit(self.self_queue.as_ref(), |done| {
            self.engine.settle_page_permission_request(
                profile,
                item,
                request,
                settlement,
                self.page_permissions.owner(),
                done,
            )
        })
    }

    pub(super) fn finish_page_permission_answer(&mut self, shutdown: bool) {
        let Some(PermissionAnswer {
            native,
            mut operation,
            reconciled,
            once,
        }) = self
            .page_permissions
            .answer
            .take_if(|a| shutdown || a.native.applied().is_some())
        else {
            return;
        };
        match native.applied() {
            Some(true) => {
                if let Some((pending, decision)) = once {
                    if self.page_permission_request_is_foreground(
                        pending.profile,
                        pending.item,
                        pending.navigation,
                    ) {
                        self.page_permissions
                            .remember_for_document(&pending, decision);
                    }
                }
            }
            Some(false) => {
                operation.outcome = OperationOutcome::NativeAdmissionFailed;
                // A late Deny does not roll back a verified site setting.
                if !reconciled {
                    operation.reason = OperationReason::NativeDispatchRejected;
                }
            }
            None => {
                operation.outcome = OperationOutcome::Deferred;
                operation.reason = OperationReason::NativeWorkPending;
            }
        }
        (self.emit)(Projection::OperationProcessed(operation));
    }

    fn fail_page_permission_request(
        &mut self,
        profile: ProfileId,
        item: ItemId,
        request: PagePermissionRequestId,
        operation_id: Option<String>,
        reason: OperationReason,
        terminal: bool,
    ) {
        if terminal {
            self.page_permissions.failed_until_restart = true;
        }
        self.complete_page_permission_request(
            profile,
            item,
            request,
            RememberedPagePermission::Deny,
            operation_id.map(|operation_id| OperationDisposition {
                operation_id,
                outcome: OperationOutcome::Rejected,
                reason,
            }),
            false,
        );
    }

    fn settle_native_page_permission(
        &self,
        profile: ProfileId,
        item: ItemId,
        request: PagePermissionRequestId,
        settlement: PagePermissionRequestSettlement,
    ) {
        self.engine.settle_page_permission_request(
            profile,
            item,
            request,
            settlement,
            self.page_permissions.owner(),
            Default::default(),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn authority(
        seed: u128,
        kind: PagePermissionKind,
        decision: RememberedPagePermission,
    ) -> RetainedAuthority {
        RetainedAuthority {
            kind,
            grant: Some(PagePermissionGrant {
                id: PagePermissionGrantId::from(seed),
                revision: zephium_core::permissions::PagePermissionGrantRevision::INITIAL,
                origin: zephium_core::permissions::PageOrigin::parse_exact("https://media.example")
                    .expect("canonical test origin"),
                kind,
                decision,
            }),
        }
    }

    #[test]
    fn durable_reconciliation_requires_every_requested_capability() {
        let camera_denied = authority(
            1,
            PagePermissionKind::Camera,
            RememberedPagePermission::Deny,
        );
        assert!(!durable_decision_matches(
            std::slice::from_ref(&camera_denied),
            RememberedPagePermission::Allow,
        ));
        assert!(!durable_decision_matches(
            &[
                camera_denied.clone(),
                RetainedAuthority {
                    kind: PagePermissionKind::Microphone,
                    grant: None,
                },
            ],
            RememberedPagePermission::Deny,
        ));
        assert!(durable_decision_matches(
            &[
                camera_denied,
                authority(
                    2,
                    PagePermissionKind::Microphone,
                    RememberedPagePermission::Deny,
                ),
            ],
            RememberedPagePermission::Deny,
        ));
    }
}
