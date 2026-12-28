//! The UI may get stuck even hiding the first controller. Keep the clock,
//! original kernel handles and final stop outside its apartment.
use crate::{erasure::ERASURE_TIMEOUT, host, ProfileDataErasureOutcome, WebviewEngine};
use std::sync::{mpsc, Arc};
use std::time::Instant;
use zephium_core::ids::ProfileId;

pub struct PrivateClose {
    deadline: Instant,
    stop: Arc<dyn Fn() + Send + Sync>,
    settled: mpsc::Sender<ProfileId>,
}

impl WebviewEngine {
    /// Called on the owning thread before hiding or draining a private window.
    pub fn watch_private_close(
        &self,
        profiles: [ProfileId; 2],
        stop: Arc<dyn Fn() + Send + Sync>,
    ) -> PrivateClose {
        let start = Instant::now();
        let deadline = start + ERASURE_TIMEOUT;
        let browsers = profiles.map(host::private_browser);
        let (settled, replies) = mpsc::channel();
        let watch = stop.clone();
        let keep_open = settled.clone();
        let started = std::thread::Builder::new()
            .name("private-close".into())
            .spawn(move || {
                // A dropped owner is not evidence that either partition settled.
                let _keep_open = keep_open;
                let mut handles = Vec::new();
                watch_close(
                    profiles,
                    replies,
                    start + ERASURE_TIMEOUT / 2,
                    deadline,
                    || {
                        for browser in browsers.iter().flatten() {
                            if let Some(group) = browser.force_private_group(deadline) {
                                handles.extend(group);
                            }
                        }
                    },
                    || watch(),
                );
            });
        if started.is_err() {
            stop();
        }
        #[cfg(all(debug_assertions, feature = "check-app"))]
        crate::erasure_check::step("watchdog started");
        PrivateClose {
            deadline,
            stop,
            settled,
        }
    }

    pub fn erase_watched_profile(
        &self,
        profile: ProfileId,
        done: Box<dyn FnOnce(ProfileDataErasureOutcome) + Send>,
        close: &PrivateClose,
    ) {
        let settled = close.settled.clone();
        self.erase(
            profile,
            Box::new(move |outcome| {
                if outcome == ProfileDataErasureOutcome::Verified {
                    let _ = settled.send(profile);
                }
                done(outcome);
            }),
            Some(crate::PrivateErasure {
                stop: close.stop.clone(),
                deadline: Some(close.deadline),
            }),
        );
    }
}

fn watch_close(
    profiles: [ProfileId; 2],
    replies: mpsc::Receiver<ProfileId>,
    force_at: Instant,
    deadline: Instant,
    force: impl FnOnce(),
    stop: impl FnOnce(),
) {
    let mut pending = profiles.map(Some);
    let mut settled_by = |until: Instant| {
        while pending.iter().any(Option::is_some) {
            let Ok(id) = replies.recv_timeout(until.saturating_duration_since(Instant::now()))
            else {
                return false;
            };
            if let Some(slot) = pending.iter_mut().find(|slot| **slot == Some(id)) {
                *slot = None;
            }
        }
        true
    };
    if !settled_by(force_at) {
        if Instant::now() < deadline {
            force();
        }
        if !settled_by(deadline) {
            stop();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn blocked_ui_cannot_delay_force_or_stop_with_one_partition_pending() {
        let ids = [ProfileId::generate(), ProfileId::generate()];
        let (ui, replies) = mpsc::channel();
        let (events, seen) = mpsc::channel();
        ui.send(ids[0]).unwrap();
        ui.send(ids[0]).unwrap();
        let worker = std::thread::spawn(move || {
            let start = Instant::now();
            let deadline = start + Duration::from_millis(100);
            watch_close(
                ids,
                replies,
                start,
                deadline,
                || events.send("force").unwrap(),
                || {
                    assert!(Instant::now() >= deadline);
                    events.send("stop").unwrap();
                },
            );
        });
        // The owner cannot process any more messages until the stop.
        for event in ["force", "stop"] {
            assert_eq!(seen.recv_timeout(Duration::from_secs(2)).unwrap(), event);
        }
        worker.join().unwrap();
        drop(ui);
    }

    #[test]
    fn release_after_force_cancels_stop_without_a_ui_turn() {
        let ids = [ProfileId::generate(), ProfileId::generate()];
        let (tx, replies) = mpsc::channel();
        let start = Instant::now();
        watch_close(
            ids,
            replies,
            start,
            start + Duration::from_secs(1),
            || {
                tx.send(ids[1]).unwrap();
                tx.send(ids[0]).unwrap();
            },
            || panic!("both partition callbacks arrived"),
        );
    }
}
