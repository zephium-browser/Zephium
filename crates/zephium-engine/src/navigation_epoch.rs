//! Main-frame navigation identity and commit attribution.
//!
//! Native engines may overlap navigations and preserve one native identity
//! across any number of HTTP redirects. URLs are policy inputs and observed
//! state, never navigation identities. This state machine binds a Wry-native
//! identity to one non-wrapping Zephium epoch and makes `Committed` the only
//! transition that can authorize rendered content/chrome attribution.

#[cfg(any(target_os = "macos", target_os = "windows", test))]
use std::sync::atomic::AtomicBool;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use wry::{NavigationEvent, NavigationEventPhase, NavigationId};

use zephium_core::ports::engine::{NavigationPresentationId, NavigationRequestId};

#[derive(Clone)]
pub(crate) struct NavigationEpochTracker {
    state: Arc<Mutex<NavigationEpochState>>,
}

struct NavigationEpochState {
    current: Option<CurrentNavigation>,
    // Monotonic within this physical tracker and deliberately not restored
    // when a provisional navigation fails. Document-scoped capabilities can
    // therefore prove that no navigation attempt occurred since issuance,
    // even if the same committed epoch becomes visible again.
    activity: Option<NavigationActivity>,
    revoked: bool,
    assistant_edit: Option<NavigationEpoch>,
    password: Option<NavigationEpoch>,
    // Provider redirects may advance epochs. Explicit browser actions and
    // native main-frame link/history/reload navigation relinquish cleanup.
    auth_cleanup_owned: bool,
    auth_cleanup_fence: Option<zephium_core::extensions::AuthTabCleanupPermit>,
}

// Presentation identities cross the shell timer boundary, where an old wake
// may already have escaped cancellation while the same logical ItemId is
// destroyed and recreated. Per-view counters would therefore alias the
// replacement's first navigation. A process-global non-wrapping sequence
// keeps every native generation distinct without retaining tombstones.
static NEXT_NAVIGATION_EPOCH: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Debug)]
struct CurrentNavigation {
    epoch: NavigationEpoch,
    target: String,
    phase: TrackedNavigationPhase,
    native_id: Option<NavigationId>,
    request: Option<NavigationRequestId>,
    previous_committed: Option<CommittedNavigation>,
    // A native popup's first load is performed by the engine, not requested
    // by us, so its first start may already describe a redirect target.
    adopts_first_start: bool,
    document_replaced: bool,
}

#[derive(Clone, Debug)]
struct CommittedNavigation {
    epoch: NavigationEpoch,
    target: String,
    native_id: Option<NavigationId>,
    document_replaced: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct NavigationEpoch(u64);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct NavigationActivity(u64);

impl NavigationEpoch {
    pub(crate) const fn presentation_id(self) -> NavigationPresentationId {
        NavigationPresentationId::from_raw(self.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TrackedNavigationPhase {
    AwaitingStart,
    Started,
    Committed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum NavigationTransition {
    Started(NavigationEpoch),
    Redirected(NavigationEpoch),
    Committed(NavigationEpoch),
    Finished(NavigationEpoch),
    Failed {
        failed: NavigationEpoch,
        restored: Option<NavigationEpoch>,
        request: Option<NavigationRequestId>,
    },
}

impl NavigationEpochTracker {
    pub(crate) fn new() -> Self {
        Self {
            state: Arc::new(Mutex::new(NavigationEpochState {
                current: None,
                activity: None,
                revoked: false,
                assistant_edit: None,
                password: None,
                auth_cleanup_owned: true,
                auth_cleanup_fence: None,
            })),
        }
    }

    pub(crate) fn begin(&self, target: &str) -> Option<NavigationEpoch> {
        self.begin_with_request(target, None)
    }

    /// Bind a native popup's engine-performed first load. Its first main-frame
    /// start is adopted whatever URL it reports, since WebKit attributes a
    /// page-driven load only at commit, after any redirects.
    pub(crate) fn begin_adopted(&self, target: &str) -> Option<NavigationEpoch> {
        let target = canonical_navigation_target(target)?;
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let epoch = Self::begin_locked(&mut state, &target, None)?;
        state.current.as_mut()?.adopts_first_start = true;
        Some(epoch)
    }

    pub(crate) fn begin_request(
        &self,
        target: &str,
        request: NavigationRequestId,
    ) -> Option<NavigationEpoch> {
        self.begin_with_request(target, Some(request))
    }

    fn begin_with_request(
        &self,
        target: &str,
        request: Option<NavigationRequestId>,
    ) -> Option<NavigationEpoch> {
        let target = canonical_navigation_target(target)?;
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        Self::begin_locked(&mut state, &target, request)
    }

    fn begin_locked(
        state: &mut NavigationEpochState,
        target: &str,
        request: Option<NavigationRequestId>,
    ) -> Option<NavigationEpoch> {
        if state.revoked {
            return None;
        }
        let previous_committed = state.current.as_ref().and_then(|current| {
            if current.phase == TrackedNavigationPhase::Committed {
                Some(CommittedNavigation {
                    epoch: current.epoch,
                    target: current.target.clone(),
                    native_id: current.native_id,
                    document_replaced: current.document_replaced,
                })
            } else {
                current.previous_committed.clone()
            }
        });
        let Ok(next) =
            NEXT_NAVIGATION_EPOCH.try_update(Ordering::Relaxed, Ordering::Relaxed, |current| {
                current.checked_add(1)
            })
        else {
            // A wrapping epoch could make a callback from the first
            // navigation indistinguishable from the newest one. Permanently
            // retire this tracker instead of panicking in a native callback.
            state.revoked = true;
            if let Some(fence) = &state.auth_cleanup_fence {
                fence.revoke();
            }
            state.current = None;
            return None;
        };
        let epoch = NavigationEpoch(next);
        if request.is_some() {
            state.auth_cleanup_owned = false;
            if let Some(fence) = &state.auth_cleanup_fence {
                fence.revoke();
            }
        }
        state.activity = Some(NavigationActivity(next));
        state.current = Some(CurrentNavigation {
            epoch,
            target: target.to_owned(),
            phase: TrackedNavigationPhase::AwaitingStart,
            native_id: None,
            request,
            previous_committed,
            adopts_first_start: false,
            document_replaced: false,
        });
        Some(epoch)
    }

    /// The shell's request a main-frame refusal of `target` belongs to, so
    /// the refusal can name what it refuses. Before the load starts only its
    /// own address is it; once started, a redirect anywhere still is. Nothing
    /// is named after commit, when the request is fulfilled.
    pub(crate) fn refused_request(&self, target: &str) -> Option<NavigationRequestId> {
        let target = canonical_navigation_target(target)?;
        let state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let current = state.current.as_ref()?;
        let ours = match current.phase {
            TrackedNavigationPhase::AwaitingStart => current.target == target,
            TrackedNavigationPhase::Started => true,
            TrackedNavigationPhase::Committed => false,
        };
        ours.then_some(current.request).flatten()
    }

    /// The shell's request behind native navigation `id`, while that very
    /// navigation is still in flight: a refusal reported for it, wherever it
    /// redirected, is what the person asked for. An older navigation's names
    /// nothing.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub(crate) fn request_in_flight(&self, id: NavigationId) -> Option<NavigationRequestId> {
        let state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let current = state.current.as_ref()?;
        (current.phase == TrackedNavigationPhase::Started && current.native_id == Some(id))
            .then_some(current.request)
            .flatten()
    }

    /// A synchronous native load refusal must not strand the still-rendered
    /// previous document behind an uncommitted epoch. This is generation- and
    /// epoch-exact, so a re-entrant replacement navigation is never rolled
    /// back. Once native content committed, rollback is no longer truthful.
    pub(crate) fn fail_synchronous(&self, epoch: NavigationEpoch) -> bool {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if state.revoked {
            return false;
        }
        let Some(current) = state.current.as_ref() else {
            return false;
        };
        if current.epoch != epoch || current.phase == TrackedNavigationPhase::Committed {
            return false;
        }
        Self::restore_previous_locked(&mut state);
        true
    }

    /// Apply URL policy without deriving identity from a policy callback.
    /// Native engines can invoke policy hooks for redirects and frames; the
    /// identity-bearing main-frame event sequence is authoritative.
    pub(crate) fn admits_target(&self, target: &str) -> bool {
        if canonical_navigation_target(target).is_none() {
            return false;
        }
        let state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        !state.revoked
    }

    pub(crate) fn observe_navigation(
        &self,
        event: &NavigationEvent,
    ) -> Option<NavigationTransition> {
        let target = match event.phase {
            NavigationEventPhase::Started
            | NavigationEventPhase::Redirected
            | NavigationEventPhase::Committed => canonical_navigation_target(&event.url),
            // Terminal phases are correlated by native identity. Their URL
            // can legitimately describe the prior document or native error
            // surface, and is never committed into browser chrome here.
            NavigationEventPhase::Finished
            | NavigationEventPhase::Failed
            | NavigationEventPhase::Cancelled => None,
        };
        if matches!(
            event.phase,
            NavigationEventPhase::Started
                | NavigationEventPhase::Redirected
                | NavigationEventPhase::Committed
        ) && target.is_none()
        {
            return None;
        }

        let mut state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if state.revoked {
            return None;
        }

        match event.phase {
            NavigationEventPhase::Started => {
                let target = target?;
                let current_phase = state.current.as_ref().map(|current| current.phase);
                match current_phase {
                    None => {
                        let epoch = Self::begin_locked(&mut state, &target, None)?;
                        let current = state.current.as_mut()?;
                        current.native_id = Some(event.id);
                        current.phase = TrackedNavigationPhase::Started;
                        Some(NavigationTransition::Started(epoch))
                    }
                    Some(TrackedNavigationPhase::AwaitingStart) => {
                        let current = state.current.as_mut()?;
                        if current.target != target {
                            if !current.adopts_first_start {
                                return None;
                            }
                            current.target = target;
                        }
                        current.adopts_first_start = false;
                        current.native_id = Some(event.id);
                        current.phase = TrackedNavigationPhase::Started;
                        Some(NavigationTransition::Started(current.epoch))
                    }
                    Some(TrackedNavigationPhase::Started) => {
                        let current = state.current.as_ref()?;
                        if current.native_id == Some(event.id) {
                            return (current.target == target)
                                .then_some(NavigationTransition::Started(current.epoch));
                        }
                        let epoch = Self::begin_locked(&mut state, &target, None)?;
                        let current = state.current.as_mut()?;
                        current.native_id = Some(event.id);
                        current.phase = TrackedNavigationPhase::Started;
                        Some(NavigationTransition::Started(epoch))
                    }
                    Some(TrackedNavigationPhase::Committed) => {
                        let epoch = Self::begin_locked(&mut state, &target, None)?;
                        let current = state.current.as_mut()?;
                        current.native_id = Some(event.id);
                        current.phase = TrackedNavigationPhase::Started;
                        Some(NavigationTransition::Started(epoch))
                    }
                }
            }
            NavigationEventPhase::Redirected => {
                let target = target?;
                let current = state.current.as_mut()?;
                if current.phase != TrackedNavigationPhase::Started
                    || current.native_id != Some(event.id)
                {
                    return None;
                }
                current.target = target;
                Some(NavigationTransition::Redirected(current.epoch))
            }
            NavigationEventPhase::Committed => {
                let target = target?;
                let current = state.current.as_mut()?;
                if current.native_id != Some(event.id)
                    || !matches!(
                        current.phase,
                        TrackedNavigationPhase::Started | TrackedNavigationPhase::Committed
                    )
                {
                    return None;
                }
                current.target = target;
                current.phase = TrackedNavigationPhase::Committed;
                current.request = None;
                let epoch = current.epoch;
                Some(NavigationTransition::Committed(epoch))
            }
            NavigationEventPhase::Finished => {
                let current = state.current.as_mut()?;
                if current.native_id != Some(event.id) {
                    return None;
                }
                if current.phase != TrackedNavigationPhase::Committed {
                    let failed = current.epoch;
                    let request = current.request;
                    let restored = Self::restore_previous_locked(&mut state);
                    return Some(NavigationTransition::Failed {
                        failed,
                        restored,
                        request,
                    });
                }
                current.previous_committed = None;
                Some(NavigationTransition::Finished(current.epoch))
            }
            NavigationEventPhase::Failed | NavigationEventPhase::Cancelled => {
                let current = state.current.as_mut()?;
                if current.native_id != Some(event.id) {
                    return None;
                }
                let failed = current.epoch;
                let request = current.request;
                if current.phase == TrackedNavigationPhase::Committed {
                    current.previous_committed = None;
                    return Some(NavigationTransition::Failed {
                        failed,
                        restored: Some(failed),
                        request: None,
                    });
                }
                let restored = Self::restore_previous_locked(&mut state);
                Some(NavigationTransition::Failed {
                    failed,
                    restored,
                    request,
                })
            }
        }
    }

    fn restore_previous_locked(state: &mut NavigationEpochState) -> Option<NavigationEpoch> {
        let previous = state
            .current
            .take()
            .and_then(|current| current.previous_committed);
        let restored = previous.as_ref().map(|previous| previous.epoch);
        state.current = previous.map(|previous| CurrentNavigation {
            epoch: previous.epoch,
            target: previous.target,
            phase: TrackedNavigationPhase::Committed,
            native_id: previous.native_id,
            request: None,
            previous_committed: None,
            adopts_first_start: false,
            document_replaced: previous.document_replaced,
        });
        restored
    }

    pub(crate) fn current(&self) -> Option<NavigationEpoch> {
        let state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        (!state.revoked)
            .then(|| state.current.as_ref().map(|current| current.epoch))
            .flatten()
    }

    /// A server or proxy may challenge the first load before a document exists.
    /// Once the page commits, wait until chrome has presented it.
    #[cfg(any(target_os = "macos", target_os = "windows", test))]
    pub(crate) fn can_answer_http_auth(&self, presented: &AtomicBool) -> bool {
        let state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        !state.revoked
            && state
                .current
                .as_ref()
                .is_some_and(|current| match current.phase {
                    TrackedNavigationPhase::AwaitingStart | TrackedNavigationPhase::Started => true,
                    TrackedNavigationPhase::Committed => presented.load(Ordering::Acquire),
                })
    }

    pub(crate) fn current_committed(&self) -> Option<NavigationEpoch> {
        let state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        (!state.revoked)
            .then(|| {
                state.current.as_ref().and_then(|current| {
                    (current.phase == TrackedNavigationPhase::Committed).then_some(current.epoch)
                })
            })
            .flatten()
    }

    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub(crate) fn auth_cleanup_is_owned(&self) -> bool {
        let state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        !state.revoked && state.auth_cleanup_owned
    }

    pub(crate) fn release_auth_cleanup(&self) {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        state.auth_cleanup_owned = false;
        if let Some(fence) = &state.auth_cleanup_fence {
            fence.revoke();
        }
    }

    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub(crate) fn attach_auth_cleanup_fence(
        &self,
        fence: zephium_core::extensions::AuthTabCleanupPermit,
    ) {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if state.revoked || !state.auth_cleanup_owned {
            fence.revoke();
        }
        if let Some(previous) = state.auth_cleanup_fence.replace(fence.clone())
            && previous != fence
        {
            previous.revoke();
        }
    }

    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub(crate) fn resident_document_snapshot(&self) -> Option<(NavigationEpoch, String)> {
        let state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if state.revoked {
            return None;
        }
        let current = state.current.as_ref()?;
        if current.phase == TrackedNavigationPhase::Committed {
            Some((current.epoch, current.target.clone()))
        } else {
            current
                .previous_committed
                .as_ref()
                .map(|previous| (previous.epoch, previous.target.clone()))
        }
    }

    /// Native media state still belongs to the previous resident document
    /// during a provisional load. This observation/stop identity grants no
    /// permission, presentation, scripting or navigation authority.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub(crate) fn resident_media_epoch(&self) -> Option<NavigationEpoch> {
        let state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if state.revoked {
            return None;
        }
        let current = state.current.as_ref()?;
        if current.phase == TrackedNavigationPhase::Committed {
            Some(current.epoch)
        } else {
            current
                .previous_committed
                .as_ref()
                .map(|previous| previous.epoch)
        }
    }

    /// Recheck at delivery too. A site may turn a filled field into ordinary
    /// text or paint the value anywhere in this document.
    pub(crate) fn shareable(&self) -> Option<NavigationEpoch> {
        let state = self.state.lock().ok()?;
        let current = state.current.as_ref()?;
        (!state.revoked
            && current.phase == TrackedNavigationPhase::Committed
            && state.password != Some(current.epoch))
        .then_some(current.epoch)
    }

    #[cfg(any(target_os = "macos", windows))]
    pub(crate) fn protect_password(&self, document: NavigationPresentationId) -> bool {
        let Ok(mut state) = self.state.lock() else {
            return false;
        };
        let Some(current) = &state.current else {
            return false;
        };
        if state.revoked
            || current.phase != TrackedNavigationPhase::Committed
            || current.epoch.presentation_id() != document
            || state.assistant_edit == Some(current.epoch)
        {
            return false;
        }
        state.password = Some(current.epoch);
        true
    }

    /// Record possible assistant-created draft state before dispatch. Synthetic
    /// DOM input is deliberately not trusted by the page discard monitor.
    #[cfg(feature = "agentic-browser")]
    pub(crate) fn protect_assistant_edit(&self, presentation: u64) -> bool {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if state.revoked {
            return false;
        }
        let Some(current) = state.current.as_ref() else {
            return false;
        };
        if current.phase != TrackedNavigationPhase::Committed
            || current.epoch.0 != presentation
            || state.password == Some(current.epoch)
        {
            return false;
        }
        state.assistant_edit = Some(current.epoch);
        true
    }

    pub(crate) fn has_assistant_edit(&self) -> bool {
        let state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if state.revoked {
            return true;
        }
        let Some(current) = state.current.as_ref() else {
            return false;
        };
        let resident = if current.phase == TrackedNavigationPhase::Committed {
            Some(current.epoch)
        } else {
            current
                .previous_committed
                .as_ref()
                .map(|previous| previous.epoch)
        };
        state.assistant_edit.is_some() && state.assistant_edit == resident
    }

    pub(crate) fn committed_snapshot(&self) -> Option<(NavigationEpoch, String)> {
        let state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if state.revoked {
            return None;
        }
        let current = state.current.as_ref()?;
        (current.phase == TrackedNavigationPhase::Committed)
            .then(|| (current.epoch, current.target.clone()))
    }

    pub(crate) fn matches_committed_snapshot(&self, epoch: NavigationEpoch, target: &str) -> bool {
        let state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        !state.revoked
            && state.current.as_ref().is_some_and(|current| {
                current.phase == TrackedNavigationPhase::Committed
                    && current.epoch == epoch
                    && current.target == target
            })
    }

    /// Captures the newest attempted main-frame navigation in this physical
    /// view generation. Unlike `current`, this never rolls back to a restored
    /// document after provisional failure.
    #[cfg_attr(not(any(target_os = "macos", target_os = "windows")), allow(dead_code))]
    pub(crate) fn activity_snapshot(&self) -> Option<NavigationActivity> {
        let state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        (!state.revoked).then_some(state.activity).flatten()
    }

    #[cfg_attr(not(any(target_os = "macos", target_os = "windows")), allow(dead_code))]
    pub(crate) fn matches_activity(&self, activity: NavigationActivity) -> bool {
        self.activity_snapshot() == Some(activity)
    }

    pub(crate) fn is_current(&self, epoch: NavigationEpoch) -> bool {
        self.current() == Some(epoch)
    }

    pub(crate) fn committed_epoch_for_presentation(
        &self,
        presentation: NavigationPresentationId,
    ) -> Option<NavigationEpoch> {
        let state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if state.revoked {
            return None;
        }
        state.current.as_ref().and_then(|current| {
            (current.phase == TrackedNavigationPhase::Committed
                && current.epoch.presentation_id() == presentation)
                .then_some(current.epoch)
        })
    }

    pub(crate) fn same_generation(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.state, &other.state)
    }

    /// Validate a source queried from the native view for a queued source or
    /// history callback. Only an identity-matched native `Committed` event can
    /// authorize a new document; subsequent same-document History API URLs
    /// remain in that epoch.
    pub(crate) fn observe_source(&self, epoch: NavigationEpoch, source: &str) -> bool {
        let Some(source) = canonical_navigation_target(source) else {
            return false;
        };
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if state.revoked {
            return false;
        }
        let Some(current) = state.current.as_mut() else {
            return false;
        };
        if current.epoch != epoch
            || current.phase != TrackedNavigationPhase::Committed
            || current.document_replaced
        {
            return false;
        }
        // This observer carries no native navigation identity. It is
        // authority only for same-document History API/hash changes, which
        // cannot change origin. Cross-origin documents must arrive through
        // an identity-bearing Committed event; otherwise KVO/notify ordering
        // could rebind the still-visible committed epoch.
        if !same_document_origin(&current.target, &source) {
            return false;
        }
        current.target = source;
        true
    }

    /// WebView2 put its error document in place of this committed epoch's
    /// page, so neither its address nor the view's source describes what the
    /// view holds until another document commits.
    pub(crate) fn mark_document_replaced(&self, epoch: NavigationEpoch) -> bool {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if state.revoked {
            return false;
        }
        match state.current.as_mut() {
            Some(current)
                if current.epoch == epoch && current.phase == TrackedNavigationPhase::Committed =>
            {
                current.document_replaced = true;
                true
            }
            _ => false,
        }
    }

    pub(crate) fn document_replaced(&self, epoch: NavigationEpoch) -> bool {
        let state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        !state.revoked
            && state
                .current
                .as_ref()
                .is_some_and(|current| current.epoch == epoch && current.document_replaced)
    }

    pub(crate) fn revoke(&self) {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        state.revoked = true;
        if let Some(fence) = &state.auth_cleanup_fence {
            fence.revoke();
        }
        state.current = None;
    }
}

fn canonical_navigation_target(target: &str) -> Option<String> {
    if !crate::document::observed(target) {
        return None;
    }
    url::Url::parse(target).ok().map(|url| url.to_string())
}

fn same_document_origin(current: &str, observed: &str) -> bool {
    let (Ok(current), Ok(observed)) = (url::Url::parse(current), url::Url::parse(observed)) else {
        return false;
    };
    if current.as_str() == "about:blank" || observed.as_str() == "about:blank" {
        return current.as_str() == observed.as_str();
    }
    current.scheme() == observed.scheme()
        && (current.scheme() != "file" || current.path() == observed.path())
        && current.host() == observed.host()
        && current.port_or_known_default() == observed.port_or_known_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(feature = "agentic-browser")]
    #[test]
    fn assistant_drafts_stay_protected_through_failed_navigation_only() {
        let tracker = NavigationEpochTracker::new();
        let original = tracker.begin("https://draft.example/").unwrap();
        tracker.observe_navigation(&event(
            1,
            NavigationEventPhase::Started,
            "https://draft.example/",
        ));
        tracker.observe_navigation(&event(
            1,
            NavigationEventPhase::Committed,
            "https://draft.example/",
        ));
        assert!(!tracker.has_assistant_edit());
        assert!(!tracker.protect_assistant_edit(original.0 + 1));
        assert!(tracker.protect_assistant_edit(original.0));
        assert!(tracker.has_assistant_edit());
        let failed = tracker.begin("https://failed.example/").unwrap();
        assert!(tracker.has_assistant_edit());
        assert!(!tracker.protect_assistant_edit(failed.0));
        assert!(tracker.fail_synchronous(failed));
        assert!(tracker.has_assistant_edit());
        tracker.begin("https://new.example/").unwrap();
        tracker.observe_navigation(&event(
            2,
            NavigationEventPhase::Started,
            "https://new.example/",
        ));
        tracker.observe_navigation(&event(
            2,
            NavigationEventPhase::Committed,
            "https://new.example/",
        ));
        assert!(!tracker.has_assistant_edit());
        assert!(!tracker.protect_assistant_edit(original.0));
        assert!(!tracker.has_assistant_edit());
    }

    #[test]
    fn a_failed_navigation_names_its_request_only_while_it_is_the_one_in_flight() {
        let tracker = NavigationEpochTracker::new();
        tracker
            .begin_request("https://fine.example/", NavigationRequestId(7))
            .unwrap();
        tracker.observe_navigation(&event(
            3,
            NavigationEventPhase::Started,
            "https://fine.example/",
        ));
        tracker.observe_navigation(&event(
            3,
            NavigationEventPhase::Redirected,
            "https://scam.example/win",
        ));
        assert_eq!(
            tracker.request_in_flight(NavigationId::from_raw(3)),
            Some(NavigationRequestId(7))
        );
        // Another native navigation, such as an older one, is not it.
        assert_eq!(tracker.request_in_flight(NavigationId::from_raw(2)), None);
        commit(
            &tracker,
            3,
            "https://fine.example/",
            "https://fine.example/",
        );
        assert_eq!(tracker.request_in_flight(NavigationId::from_raw(3)), None);
    }

    #[test]
    fn a_refusal_names_the_request_in_flight_wherever_it_redirects() {
        let tracker = NavigationEpochTracker::new();
        tracker
            .begin_request("https://fine.example/", NavigationRequestId(5))
            .unwrap();
        assert_eq!(
            tracker.refused_request("https://fine.example/"),
            Some(NavigationRequestId(5))
        );
        // Before it starts, a load elsewhere is not the request.
        assert_eq!(tracker.refused_request("https://other.example/"), None);
        tracker.observe_navigation(&event(
            1,
            NavigationEventPhase::Started,
            "https://fine.example/",
        ));
        // A redirect is judged before the engine hears of it, and after.
        assert_eq!(
            tracker.refused_request("https://scam.example/win"),
            Some(NavigationRequestId(5))
        );
        tracker.observe_navigation(&event(
            1,
            NavigationEventPhase::Redirected,
            "https://scam.example/win",
        ));
        assert_eq!(
            tracker.refused_request("https://scam.example/win"),
            Some(NavigationRequestId(5))
        );
        tracker.observe_navigation(&event(
            1,
            NavigationEventPhase::Committed,
            "https://scam.example/win",
        ));
        assert_eq!(tracker.refused_request("https://scam.example/win"), None);
        // A navigation the engine began on its own names none.
        tracker.begin("https://scam.example/win").unwrap();
        assert_eq!(tracker.refused_request("https://scam.example/win"), None);
    }

    #[test]
    fn native_provider_redirects_keep_auth_cleanup_but_user_navigation_releases_it() {
        let tracker = NavigationEpochTracker::new();
        commit(
            &tracker,
            91,
            "https://provider.example/login",
            "https://provider.example/login",
        );
        assert!(tracker.auth_cleanup_is_owned());
        commit(
            &tracker,
            92,
            "https://sso.example/challenge",
            "https://sso.example/challenge",
        );
        assert!(tracker.auth_cleanup_is_owned());
        let user = tracker
            .begin_request("https://provider.example/article", NavigationRequestId(71))
            .unwrap();
        assert!(!tracker.auth_cleanup_is_owned());
        tracker.fail_synchronous(user);
        assert!(!tracker.auth_cleanup_is_owned());
        commit(
            &tracker,
            93,
            "https://provider.example/login",
            "https://provider.example/login",
        );
        assert!(!tracker.auth_cleanup_is_owned());
    }

    #[test]
    fn history_or_reload_intent_releases_auth_cleanup_even_before_native_outcome() {
        let tracker = NavigationEpochTracker::new();
        commit(
            &tracker,
            94,
            "https://provider.example/login",
            "https://provider.example/login",
        );
        tracker.release_auth_cleanup();
        assert!(!tracker.auth_cleanup_is_owned());
    }

    #[test]
    fn media_observation_keeps_the_resident_document_during_failed_provisional_load() {
        let tracker = NavigationEpochTracker::new();
        let resident = commit(
            &tracker,
            81,
            "https://call.example/",
            "https://call.example/",
        );
        tracker.begin("https://next.example/").unwrap();
        tracker.observe_navigation(&event(
            82,
            NavigationEventPhase::Started,
            "https://next.example/",
        ));
        assert!(tracker.current_committed().is_none());
        assert_eq!(tracker.resident_media_epoch(), Some(resident));
        tracker.observe_navigation(&event(
            82,
            NavigationEventPhase::Failed,
            "https://next.example/",
        ));
        assert_eq!(tracker.resident_media_epoch(), Some(resident));
        let replacement = commit(
            &tracker,
            83,
            "https://next.example/",
            "https://next.example/",
        );
        assert_eq!(tracker.resident_media_epoch(), Some(replacement));
        assert_ne!(replacement, resident);
        tracker.revoke();
        assert!(tracker.resident_media_epoch().is_none());
    }

    #[test]
    fn policy_cancellation_restores_previous_document_without_committing_download_url() {
        let tracker = NavigationEpochTracker::new();
        let visible = commit(
            &tracker,
            1,
            "https://fixture.test/",
            "https://fixture.test/",
        );
        let pending = tracker.begin("https://fixture.test/download").unwrap();
        tracker.observe_navigation(&event(
            2,
            NavigationEventPhase::Started,
            "https://fixture.test/download",
        ));
        assert_eq!(
            tracker.observe_navigation(&event(
                2,
                NavigationEventPhase::Cancelled,
                "https://fixture.test/download"
            )),
            Some(NavigationTransition::Failed {
                failed: pending,
                restored: Some(visible),
                request: None
            })
        );
        assert_eq!(
            tracker.committed_snapshot(),
            Some((visible, "https://fixture.test/".into()))
        );
    }

    #[test]
    fn popup_first_load_commits_after_engine_redirects() {
        let tracker = NavigationEpochTracker::new();
        let popup = tracker
            .begin_adopted("https://accounts.example/AddSession")
            .unwrap();
        let landed = "https://accounts.example/signin?continue=classroom";
        assert_eq!(
            tracker.observe_navigation(&event(5, NavigationEventPhase::Started, landed)),
            Some(NavigationTransition::Started(popup))
        );
        assert_eq!(
            tracker.observe_navigation(&event(5, NavigationEventPhase::Redirected, landed)),
            Some(NavigationTransition::Redirected(popup))
        );
        assert_eq!(
            tracker.observe_navigation(&event(5, NavigationEventPhase::Committed, landed)),
            Some(NavigationTransition::Committed(popup))
        );
        assert_eq!(tracker.committed_snapshot(), Some((popup, landed.into())));
    }

    #[test]
    fn only_the_first_popup_start_is_adopted() {
        let tracker = NavigationEpochTracker::new();
        tracker.begin_adopted("https://popup.example/").unwrap();
        tracker.observe_navigation(&event(
            6,
            NavigationEventPhase::Started,
            "https://popup.example/",
        ));
        let requested = tracker.begin("https://next.example/").unwrap();
        assert_eq!(
            tracker.observe_navigation(&event(
                7,
                NavigationEventPhase::Started,
                "https://other.example/"
            )),
            None
        );
        assert_eq!(
            tracker.observe_navigation(&event(
                7,
                NavigationEventPhase::Started,
                "https://next.example/"
            )),
            Some(NavigationTransition::Started(requested))
        );
    }

    #[test]
    fn sign_in_can_precede_the_first_paint_but_cannot_answer_a_hidden_commit() {
        let tracker = NavigationEpochTracker::new();
        let presented = AtomicBool::new(false);
        let live = || tracker.can_answer_http_auth(&presented);
        let url = "https://login.example/";
        assert!(!live());
        tracker.begin(url).unwrap();
        assert!(live());
        tracker.observe_navigation(&event(1, NavigationEventPhase::Started, url));
        assert!(live());
        tracker.observe_navigation(&event(1, NavigationEventPhase::Committed, url));
        assert!(!live());
        presented.store(true, Ordering::Release);
        assert!(live());
        tracker.revoke();
        assert!(!live());
    }

    fn event(id: u64, phase: NavigationEventPhase, url: &str) -> NavigationEvent {
        NavigationEvent {
            id: NavigationId::from_raw(id),
            phase,
            url: url.to_owned(),
        }
    }

    fn commit(
        tracker: &NavigationEpochTracker,
        id: u64,
        requested: &str,
        committed: &str,
    ) -> NavigationEpoch {
        let epoch = tracker.begin(requested).unwrap();
        assert_eq!(
            tracker.observe_navigation(&event(id, NavigationEventPhase::Started, requested)),
            Some(NavigationTransition::Started(epoch))
        );
        assert_eq!(
            tracker.observe_navigation(&event(id, NavigationEventPhase::Committed, committed)),
            Some(NavigationTransition::Committed(epoch))
        );
        epoch
    }

    #[cfg(any(target_os = "macos", windows))]
    #[test]
    fn filling_revokes_reads_in_flight_even_after_a_cancelled_navigation() {
        let tracker = NavigationEpochTracker::new();
        let url = "https://shop.example/login";
        let epoch = commit(&tracker, 1, url, url);
        let pending = tracker.shareable().unwrap();
        assert!(tracker.protect_password(epoch.presentation_id()));
        assert_ne!(tracker.shareable(), Some(pending));
        assert_eq!(tracker.current_committed(), Some(epoch));
        #[cfg(feature = "agentic-browser")]
        assert!(!tracker.protect_assistant_edit(epoch.0));
        tracker.begin(url).unwrap();
        tracker.observe_navigation(&event(2, NavigationEventPhase::Started, url));
        tracker.observe_navigation(&event(2, NavigationEventPhase::Cancelled, url));
        assert_eq!(tracker.current_committed(), Some(epoch));
        assert_eq!(tracker.shareable(), None);
        let fresh = commit(&tracker, 3, url, url);
        assert!(!tracker.protect_password(epoch.presentation_id()));
        assert_eq!(tracker.shareable(), Some(fresh));
        #[cfg(feature = "agentic-browser")]
        {
            assert!(tracker.protect_assistant_edit(fresh.0));
            assert!(!tracker.protect_password(fresh.presentation_id()));
        }
    }

    #[test]
    fn presentation_identity_never_aliases_across_recreated_view_trackers() {
        let old_generation = NavigationEpochTracker::new()
            .begin("https://old.test/")
            .unwrap()
            .presentation_id();
        let replacement = NavigationEpochTracker::new()
            .begin("https://replacement.test/")
            .unwrap()
            .presentation_id();

        assert_ne!(old_generation, replacement);
    }

    #[test]
    fn same_origin_redirect_commits_final_url_under_one_native_identity() {
        let tracker = NavigationEpochTracker::new();
        let epoch = tracker.begin("https://example.test/start").unwrap();
        assert_eq!(
            tracker.observe_navigation(&event(
                7,
                NavigationEventPhase::Started,
                "https://example.test/start"
            )),
            Some(NavigationTransition::Started(epoch))
        );
        assert_eq!(
            tracker.observe_navigation(&event(
                7,
                NavigationEventPhase::Redirected,
                "https://example.test/final"
            )),
            Some(NavigationTransition::Redirected(epoch))
        );
        assert_eq!(
            tracker.observe_navigation(&event(
                7,
                NavigationEventPhase::Committed,
                "https://example.test/final"
            )),
            Some(NavigationTransition::Committed(epoch))
        );
        assert_eq!(
            tracker.committed_snapshot(),
            Some((epoch, "https://example.test/final".into()))
        );
    }

    #[test]
    fn cross_origin_multihop_redirect_commits_only_the_final_allowed_target() {
        let tracker = NavigationEpochTracker::new();
        let epoch = tracker.begin("https://one.test/").unwrap();
        assert!(matches!(
            tracker.observe_navigation(&event(
                11,
                NavigationEventPhase::Started,
                "https://one.test/"
            )),
            Some(NavigationTransition::Started(observed)) if observed == epoch
        ));
        for target in ["https://two.test/hop", "https://three.test/final"] {
            assert_eq!(
                tracker.observe_navigation(&event(11, NavigationEventPhase::Redirected, target)),
                Some(NavigationTransition::Redirected(epoch))
            );
        }
        assert_eq!(
            tracker.observe_navigation(&event(
                11,
                NavigationEventPhase::Committed,
                "https://three.test/final"
            )),
            Some(NavigationTransition::Committed(epoch))
        );
        assert_eq!(
            tracker.committed_snapshot(),
            Some((epoch, "https://three.test/final".into()))
        );
    }

    #[test]
    fn provisional_failure_restores_the_still_visible_committed_document() {
        let tracker = NavigationEpochTracker::new();
        let visible = commit(
            &tracker,
            1,
            "https://visible.test/",
            "https://visible.test/",
        );
        let failing = tracker.begin("https://failing.test/").unwrap();
        assert_eq!(
            tracker.observe_navigation(&event(
                2,
                NavigationEventPhase::Started,
                "https://failing.test/"
            )),
            Some(NavigationTransition::Started(failing))
        );
        assert_eq!(
            tracker.observe_navigation(&event(
                2,
                NavigationEventPhase::Failed,
                "https://failing.test/"
            )),
            Some(NavigationTransition::Failed {
                failed: failing,
                restored: Some(visible),
                request: None,
            })
        );
        assert_eq!(
            tracker.committed_snapshot(),
            Some((visible, "https://visible.test/".into()))
        );
    }

    #[test]
    fn overlapping_navigation_rejects_late_commit_and_completion() {
        let tracker = NavigationEpochTracker::new();
        let first = tracker.begin("https://first.test/").unwrap();
        assert_eq!(
            tracker.observe_navigation(&event(
                41,
                NavigationEventPhase::Started,
                "https://first.test/"
            )),
            Some(NavigationTransition::Started(first))
        );
        let second = tracker.begin("https://second.test/").unwrap();
        assert_eq!(
            tracker.observe_navigation(&event(
                42,
                NavigationEventPhase::Started,
                "https://second.test/"
            )),
            Some(NavigationTransition::Started(second))
        );
        assert_eq!(
            tracker.observe_navigation(&event(
                41,
                NavigationEventPhase::Committed,
                "https://first.test/"
            )),
            None
        );
        assert_eq!(
            tracker.observe_navigation(&event(
                41,
                NavigationEventPhase::Finished,
                "https://first.test/"
            )),
            None
        );
        assert_eq!(
            tracker.observe_navigation(&event(
                42,
                NavigationEventPhase::Committed,
                "https://second.test/"
            )),
            Some(NavigationTransition::Committed(second))
        );
    }

    #[test]
    fn adopted_warm_spare_rejects_late_bootstrap_identity() {
        let tracker = NavigationEpochTracker::new();
        let bootstrap = tracker.begin("about:blank").unwrap();
        assert_eq!(
            tracker.observe_navigation(&event(91, NavigationEventPhase::Started, "about:blank")),
            Some(NavigationTransition::Started(bootstrap))
        );
        let adopted = tracker.begin("https://adopted.test/").unwrap();
        assert_eq!(
            tracker.observe_navigation(&event(91, NavigationEventPhase::Committed, "about:blank")),
            None
        );
        assert_eq!(
            tracker.observe_navigation(&event(
                92,
                NavigationEventPhase::Started,
                "https://adopted.test/"
            )),
            Some(NavigationTransition::Started(adopted))
        );
    }

    #[test]
    fn synchronous_load_failure_rolls_back_only_the_exact_uncommitted_epoch() {
        let tracker = NavigationEpochTracker::new();
        let visible = commit(
            &tracker,
            1,
            "https://visible.test/",
            "https://visible.test/",
        );
        let failing = tracker.begin("https://failing.test/").unwrap();
        assert!(tracker.fail_synchronous(failing));
        assert_eq!(tracker.current_committed(), Some(visible));
        assert!(!tracker.fail_synchronous(failing));

        let replacement = tracker.begin("https://replacement.test/").unwrap();
        assert!(!tracker.fail_synchronous(failing));
        assert!(tracker.is_current(replacement));
    }

    #[test]
    fn navigation_activity_never_rolls_back_with_a_restored_document() {
        let tracker = NavigationEpochTracker::new();
        let visible = commit(
            &tracker,
            91,
            "https://example.test/visible",
            "https://example.test/visible",
        );
        let visible_activity = tracker.activity_snapshot().unwrap();

        let provisional = tracker.begin("https://example.test/provisional").unwrap();
        assert_eq!(
            tracker.observe_navigation(&event(
                92,
                NavigationEventPhase::Started,
                "https://example.test/provisional",
            )),
            Some(NavigationTransition::Started(provisional))
        );
        let provisional_activity = tracker.activity_snapshot().unwrap();
        assert_ne!(visible_activity, provisional_activity);
        assert_eq!(
            tracker.observe_navigation(&event(
                92,
                NavigationEventPhase::Failed,
                "https://example.test/provisional",
            )),
            Some(NavigationTransition::Failed {
                failed: provisional,
                restored: Some(visible),
                request: None,
            })
        );

        assert_eq!(tracker.current_committed(), Some(visible));
        assert!(!tracker.matches_activity(visible_activity));
        assert!(tracker.matches_activity(provisional_activity));
    }

    #[test]
    fn a_replaced_document_refuses_its_error_source_until_another_commit() {
        let tracker = NavigationEpochTracker::new();
        let visible = commit(
            &tracker,
            1,
            "https://example.test/a",
            "https://example.test/a",
        );
        assert_eq!(
            tracker.observe_navigation(&event(
                2,
                NavigationEventPhase::Started,
                "https://example.test/down",
            )),
            Some(NavigationTransition::Started(tracker.current().unwrap()))
        );
        assert!(matches!(
            tracker.observe_navigation(&event(
                2,
                NavigationEventPhase::Failed,
                "https://example.test/down",
            )),
            Some(NavigationTransition::Failed {
                restored: Some(restored),
                ..
            }) if restored == visible
        ));
        assert!(tracker.mark_document_replaced(visible));
        assert!(tracker.document_replaced(visible));
        assert!(
            !tracker.observe_source(visible, "https://example.test/down"),
            "the error document's source is not a same-document change"
        );

        // A navigation that is stopped before it commits leaves the error
        // document where it was.
        assert_eq!(
            tracker.observe_navigation(&event(
                3,
                NavigationEventPhase::Started,
                "https://example.test/b",
            )),
            Some(NavigationTransition::Started(tracker.current().unwrap()))
        );
        tracker.observe_navigation(&event(3, NavigationEventPhase::Cancelled, ""));
        assert!(tracker.document_replaced(visible));

        let next = commit(
            &tracker,
            4,
            "https://example.test/a",
            "https://example.test/a",
        );
        assert!(!tracker.document_replaced(next));
        assert!(tracker.observe_source(next, "https://example.test/a#top"));
    }

    #[test]
    fn asynchronous_failure_returns_only_its_explicit_request_identity() {
        let tracker = NavigationEpochTracker::new();
        let request = NavigationRequestId(77);
        let epoch = tracker
            .begin_request("https://failing.test/", request)
            .unwrap();
        assert_eq!(
            tracker.observe_navigation(&event(
                9,
                NavigationEventPhase::Started,
                "https://failing.test/"
            )),
            Some(NavigationTransition::Started(epoch))
        );
        assert_eq!(
            tracker.observe_navigation(&event(
                9,
                NavigationEventPhase::Failed,
                "https://failing.test/"
            )),
            Some(NavigationTransition::Failed {
                failed: epoch,
                restored: None,
                request: Some(request),
            })
        );
    }

    #[test]
    fn disallowed_redirect_never_changes_the_tracked_target() {
        let tracker = NavigationEpochTracker::new();
        let epoch = tracker.begin("https://safe.test/").unwrap();
        assert_eq!(
            tracker.observe_navigation(&event(
                5,
                NavigationEventPhase::Started,
                "https://safe.test/"
            )),
            Some(NavigationTransition::Started(epoch))
        );
        assert_eq!(
            tracker.observe_navigation(&event(
                5,
                NavigationEventPhase::Redirected,
                "file:///etc/passwd"
            )),
            None
        );
        assert_eq!(tracker.committed_snapshot(), None);
    }

    #[test]
    fn source_observation_cannot_manufacture_a_commit() {
        let tracker = NavigationEpochTracker::new();
        let epoch = tracker.begin("https://example.test/").unwrap();
        assert_eq!(
            tracker.observe_navigation(&event(
                8,
                NavigationEventPhase::Started,
                "https://example.test/"
            )),
            Some(NavigationTransition::Started(epoch))
        );
        assert!(!tracker.observe_source(epoch, "https://example.test/"));
        assert_eq!(tracker.current_committed(), None);
    }

    #[test]
    fn identity_free_source_observation_accepts_only_same_document_origin() {
        let tracker = NavigationEpochTracker::new();
        let epoch = commit(
            &tracker,
            12,
            "https://example.test/start",
            "https://example.test/start",
        );

        assert!(tracker.observe_source(epoch, "https://example.test/path?q=1#fragment"));
        assert_eq!(
            tracker.committed_snapshot(),
            Some((epoch, "https://example.test/path?q=1#fragment".into()))
        );

        for forged in [
            "https://other.test/",
            "http://example.test/",
            "https://example.test:444/",
            "about:blank",
        ] {
            assert!(!tracker.observe_source(epoch, forged), "accepted {forged}");
            assert_eq!(
                tracker.committed_snapshot(),
                Some((epoch, "https://example.test/path?q=1#fragment".into()))
            );
        }
    }

    #[test]
    fn about_blank_source_observation_is_exact() {
        let tracker = NavigationEpochTracker::new();
        let epoch = commit(&tracker, 13, "about:blank", "about:blank");
        assert!(tracker.observe_source(epoch, "about:blank"));
        assert!(!tracker.observe_source(epoch, "https://example.test/"));
    }
}
