use super::*;

impl Downloads {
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
        } else {
            self.stopping.set(true);
        }
        self.waiters.borrow_mut().push((profile, done));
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
            self.cancel(id, None);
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
        } else {
            #[cfg(target_os = "macos")]
            self.begin_shutdown_recovery();
            // The final join also waits for the runtime. An idle manager can
            // settle its half now, using the same recovery and persistence
            // checks as a timer tick, without waiting another 200 ms.
            #[cfg(windows)]
            if self.work.get() == 0
                && self.active.borrow().is_empty()
                && self.calls.borrow().is_empty()
                && !self.recovery_busy(None)
            {
                self.tick();
                return;
            }
        }
        self.ensure_timer();
    }
}
