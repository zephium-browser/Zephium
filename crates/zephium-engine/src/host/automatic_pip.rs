//! The browser requests automatic video PiP on tab or app switches.
use super::EngineHost;
use crate::fullscreen::NativeFullscreen;
use crate::navigation_epoch::{NavigationEpoch, NavigationEpochTracker};
use std::cell::Cell;
use std::rc::Rc;
use zephium_core::ids::ItemId;

const SCRIPT: &str = include_str!("../platform/automatic_pip.js");

// A provisional load can leave the video document in place. Remember only
// which document needs a return. A leave must never survive a navigation.
#[derive(Default)]
pub(super) struct PendingReturn(Cell<Option<NavigationEpoch>>);

impl PendingReturn {
    fn target(&self, navigation: &NavigationEpochTracker, background: bool) -> Option<String> {
        self.0.set(None);
        if let Some((_, url)) = navigation.committed_snapshot() {
            return Some(url);
        }
        if !background {
            self.0.set(navigation.resident_media_epoch());
        }
        None
    }

    pub(super) fn is_pending(&self) -> bool {
        self.0.get().is_some()
    }

    pub(super) fn take_for(
        &self,
        navigation: &NavigationEpochTracker,
        epoch: NavigationEpoch,
    ) -> bool {
        navigation.current_committed() == Some(epoch) && self.0.take() == Some(epoch)
    }
}

fn request_guard(
    permit: super::permits::EventPermit,
    navigation: NavigationEpochTracker,
    current_sequence: Rc<Cell<u64>>,
) -> Option<Rc<dyn Fn() -> bool>> {
    let epoch = navigation.current_committed()?;
    let activity = navigation.activity_snapshot()?;
    let sequence = current_sequence.get();
    Some(Rc::new(move || {
        permit.active_token().is_some()
            && navigation.current_committed() == Some(epoch)
            && navigation.matches_activity(activity)
            && current_sequence.get() == sequence
    }))
}

impl EngineHost {
    pub(crate) fn automatic_pip(&self, id: ItemId, background: bool) {
        let Some(view) = self.views.get(&id) else {
            return;
        };
        let _ = view.automatic_pip_after_fullscreen.borrow_mut().take();
        let sequence = view
            .automatic_pip_sequence
            .get()
            .checked_add(1)
            .filter(|sequence| *sequence <= 9_007_199_254_740_991);
        let Some(sequence) = sequence else {
            return;
        };
        view.automatic_pip_sequence.set(sequence);
        let Some(url) = view
            .automatic_pip_return
            .target(&view.navigation, background)
        else {
            return;
        };
        if background
            && (!view.presentable || !url.starts_with("https://") && !url.starts_with("http://"))
        {
            return;
        }
        let Some(current) = request_guard(
            view.event_permit.clone(),
            view.navigation.clone(),
            view.automatic_pip_sequence.clone(),
        ) else {
            return;
        };
        // Capture the document and physical view lifetime before deferring.
        // Even a failed navigation attempt cancels this request permanently.
        if background
            && crate::platform::imp::fullscreen_state(&view.view) != NativeFullscreen::Inactive
        {
            *view.automatic_pip_after_fullscreen.borrow_mut() = Some(current);
            return;
        }
        let action = if background { "leave" } else { "return" };
        let url = serde_json::to_string(&url).expect("a string is serializable");
        let script =
            format!("location.href === {url} ? ({SCRIPT})('{action}', {sequence}) : false");
        crate::platform::imp::automatic_pip(&view.view, script, current);
    }

    /// `id` has left element fullscreen: offer its video now if its tab was
    /// left while it was still fullscreen and has not been shown since.
    pub(super) fn automatic_pip_after_fullscreen(&self, id: ItemId) {
        let Some(view) = self.views.get(&id) else {
            return;
        };
        let Some(current) = view.automatic_pip_after_fullscreen.borrow_mut().take() else {
            return;
        };
        if !current() {
            return;
        }
        #[cfg(target_os = "macos")]
        {
            // WebKit reports the view out of fullscreen before its document
            // hears of it, and the page declines while it is still fullscreen.
            let permit = view.event_permit.clone();
            crate::platform::imp::after_document_fullscreen(&view.view, move || {
                let _ = super::dispatch::try_with(move |host| {
                    if current()
                        && host
                            .views
                            .get(&id)
                            .is_some_and(|view| view.event_permit.same_generation(&permit))
                    {
                        host.automatic_pip(id, true);
                    }
                });
            });
        }
        #[cfg(target_os = "windows")]
        {
            let _ = view;
            self.automatic_pip(id, true);
        }
    }

    pub(crate) fn cancel_automatic_pip(&self) {
        for (&id, view) in &self.views {
            if view.automatic_pip_sequence.get() != 0 {
                self.automatic_pip(id, false);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicBool;
    use std::sync::Arc;
    use wry::{NavigationEvent, NavigationEventPhase, NavigationId};

    fn commit(navigation: &NavigationEpochTracker, id: u64, url: &str) {
        navigation.begin(url).unwrap();
        for phase in [
            NavigationEventPhase::Started,
            NavigationEventPhase::Committed,
        ] {
            navigation.observe_navigation(&NavigationEvent {
                id: NavigationId::from_raw(id),
                phase,
                url: url.into(),
            });
        }
    }

    #[test]
    fn a_provisional_return_waits_for_the_video_document_to_be_restored() {
        for phase in [
            NavigationEventPhase::Failed,
            NavigationEventPhase::Cancelled,
        ] {
            let navigation = NavigationEpochTracker::new();
            let pending = PendingReturn::default();
            let video = "https://video.example/a";
            let next = "https://other.example/b";
            commit(&navigation, 1, video);
            let visible = navigation.current_committed().unwrap();
            navigation.begin(next).unwrap();
            navigation.observe_navigation(&NavigationEvent {
                id: NavigationId::from_raw(2),
                phase: NavigationEventPhase::Started,
                url: next.into(),
            });
            assert!(pending.target(&navigation, false).is_none());
            assert!(!pending.take_for(&navigation, visible));
            assert!(pending.is_pending());
            navigation.observe_navigation(&NavigationEvent {
                id: NavigationId::from_raw(2),
                phase,
                url: next.into(),
            });
            let restored = navigation.current_committed().unwrap();
            assert_eq!(restored, visible);
            assert!(pending.take_for(&navigation, restored));
            assert_eq!(pending.target(&navigation, false).as_deref(), Some(video));
            assert!(!pending.take_for(&navigation, restored));
        }
    }

    #[test]
    fn a_return_cannot_follow_a_reload_or_override_a_newer_leave() {
        let navigation = NavigationEpochTracker::new();
        let pending = PendingReturn::default();
        let video = "https://video.example/a";
        commit(&navigation, 1, video);
        navigation.begin(video).unwrap();
        assert!(pending.target(&navigation, false).is_none());
        for phase in [
            NavigationEventPhase::Started,
            NavigationEventPhase::Committed,
        ] {
            navigation.observe_navigation(&NavigationEvent {
                id: NavigationId::from_raw(2),
                phase,
                url: video.into(),
            });
        }
        let replacement = navigation.current_committed().unwrap();
        assert!(!pending.take_for(&navigation, replacement));
        assert!(!pending.is_pending());

        let next = navigation.begin("https://other.example/b").unwrap();
        assert!(pending.target(&navigation, false).is_none());
        assert!(pending.target(&navigation, true).is_none());
        assert!(!pending.is_pending());
        assert!(navigation.fail_synchronous(next));
        assert_eq!(navigation.current_committed(), Some(replacement));
        assert!(!pending.take_for(&navigation, replacement));
    }

    #[test]
    fn deferred_fullscreen_request_cannot_follow_navigation_or_a_new_selection() {
        let token = Arc::new(AtomicBool::new(true));
        let permit = super::super::permits::EventPermit::bound(&token);
        let navigation = NavigationEpochTracker::new();
        let sequence = Rc::new(Cell::new(1));
        commit(&navigation, 1, "https://video.example/a");
        let pending = request_guard(permit.clone(), navigation.clone(), sequence.clone()).unwrap();
        assert!(pending());
        // Navigation between the native fullscreen exit and its asynchronous
        // document probe must not let the retry acquire document B's snapshot.
        commit(&navigation, 2, "https://video.example/b");
        assert!(!pending());
        let pending = request_guard(permit.clone(), navigation.clone(), sequence.clone()).unwrap();
        navigation.begin("https://video.example/c").unwrap();
        assert!(!pending());
        navigation.observe_navigation(&NavigationEvent {
            id: NavigationId::from_raw(3),
            phase: NavigationEventPhase::Started,
            url: "https://video.example/c".into(),
        });
        navigation.observe_navigation(&NavigationEvent {
            id: NavigationId::from_raw(3),
            phase: NavigationEventPhase::Failed,
            url: "https://video.example/c".into(),
        });
        assert!(navigation.current_committed().is_some());
        assert!(
            !pending(),
            "failed navigation must not revive a deferred request"
        );
        let pending = request_guard(permit.clone(), navigation.clone(), sequence.clone()).unwrap();
        sequence.set(2);
        assert!(!pending());
        let pending = request_guard(permit.clone(), navigation, sequence).unwrap();
        permit.revoke();
        assert!(!pending(), "retirement must cancel the deferred request");
    }
}
