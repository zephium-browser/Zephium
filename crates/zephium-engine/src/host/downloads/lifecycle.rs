use super::*;

impl Downloads {
    /// A native stop still has to observe the usual writer and cleanup
    /// fences. Only an explicit Stop should cancel a durable pause.
    pub(super) fn release_transfer(&self, id: DownloadId, cause: Option<DownloadError>) {
        if let Some(t) = self.active.borrow_mut().get_mut(&id)
            && !t.cancelling
            && !t.persisting_terminal
            && durable_pause(t.partition, t.record.state, t.user_pausing)
        {
            t.deadline = DecisionDeadline::new(DecisionPhase::ReleasingPause, Instant::now());
        }
        self.cancel(id, cause);
    }

    pub(in crate::host) fn is_retired(&self, profile: ProfileId) -> bool {
        self.drained_profiles.borrow().contains(&profile)
    }

    pub(in crate::host) fn quiesce(
        self: &Rc<Self>,
        profile: Option<ProfileId>,
        done: Box<dyn FnOnce(bool) + Send>,
    ) {
        if let Some(profile) = profile {
            self.retired.borrow_mut().insert(profile);
            self.sites.borrow_mut().forget(profile);
        } else {
            self.stopping.set(true);
        }
        self.waiters.borrow_mut().push((profile, done));
        self.cancel_native_work(profile);
        self.finish_retirement(profile);
    }

    fn cancel_native_work(&self, profile: Option<ProfileId>) {
        let ids: Vec<_> = self
            .active
            .borrow()
            .iter()
            .filter(|(_, transfer)| {
                profile.is_none_or(|profile| transfer.partition.profile() == profile)
            })
            .map(|(id, _)| *id)
            .collect();
        for id in ids {
            // Native cancellation may outlive a private window. Only the
            // writer and its cleanup receipt are needed while it drains.
            if let Some(transfer) = self.active.borrow_mut().get_mut(&id)
                && volatile_history(transfer.partition)
            {
                transfer.retry = None;
            }
            self.release_transfer(id, None);
        }
        let tokens: Vec<_> = self
            .calls
            .borrow()
            .iter()
            .filter(|(_, call)| profile.is_none_or(|profile| call.partition.profile() == profile))
            .map(|(token, _)| *token)
            .collect();
        for token in tokens {
            let request = self.calls.borrow_mut().remove(&token);
            let panel = self.directory_panels.borrow_mut().remove(&token);
            if let Some((panel, _lease)) = panel {
                platform::cancel_directory(&panel);
            }
            drop(request);
        }
        self.retries
            .borrow_mut()
            .retain(|(owner, ..)| profile.is_some_and(|id| id != owner.profile()));
    }

    fn finish_retirement(self: &Rc<Self>, profile: Option<ProfileId>) {
        self.recent
            .borrow_mut()
            .retain(|(owner, _)| profile.is_some_and(|profile| owner.profile() != profile));
        self.preferences
            .borrow_mut()
            .retain(|owner, _| profile.is_some_and(|profile| *owner != profile));
        self.forgotten
            .borrow_mut()
            .retain(|(owner, _)| profile.is_some_and(|profile| *owner != profile));

        if let Some(profile) = profile {
            self.begin_retirement_recovery(profile);
        } else if self.work.get() == 0
            && self.active.borrow().is_empty()
            && self.calls.borrow().is_empty()
            && !self.recovery_busy(None)
        {
            // An idle manager can run the same final sweep without waiting
            // another timer period. The runtime has its own shutdown join.
            self.tick();
            return;
        }
        self.ensure_timer();
    }
}
