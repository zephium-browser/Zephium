//! Bounded session persistence scheduling and snapshot durability.

use super::*;

pub(super) const PERSIST_DEBOUNCE: std::time::Duration = std::time::Duration::from_millis(400);
pub(super) const PERSIST_MAX_AGE: std::time::Duration = std::time::Duration::from_secs(2);
// A committed address changes no structure, so it waits a little longer than
// one: long enough that a redirect chain or a script rewriting its URL costs
// one snapshot, short enough that a crash restores the page the person was on.
// The store adds its own debounce (at most 400 ms) before the write.
pub(super) const URL_CHECKPOINT_DELAY: std::time::Duration = std::time::Duration::from_secs(1);

#[derive(Default)]
pub(super) struct PersistenceState {
    /// Monotonic process-local identity for the session state represented by
    /// persistence scheduling. A u128 wrap would require more mutations than
    /// the process can physically execute; wrapping keeps this path infallible
    /// in release builds while preserving a fail-safe practical bound.
    pub(super) session_revision: u128,
    pub(super) persist_first_dirty: Option<std::time::Instant>,
}

impl Shell {
    pub(super) fn schedule_persist(&mut self) {
        if !self.bootstrapped {
            return;
        }
        self.persistence.session_revision = self.persistence.session_revision.wrapping_add(1);
        self.schedule_current_session_persist();
    }

    pub(super) fn schedule_url_checkpoint(&mut self, id: ItemId) {
        if !self.bootstrapped || self.items.tab(id).is_none() {
            return;
        }
        self.persistence.session_revision = self.persistence.session_revision.wrapping_add(1);
        // A snapshot already waiting is taken when it fires, so it carries
        // this address too; only the first change since the last one arms it.
        if self.persistence.persist_first_dirty.is_some() {
            return;
        }
        let now = std::time::Instant::now();
        self.persistence.persist_first_dirty = Some(now);
        match self.self_queue.as_ref() {
            Some(queue) => queue.schedule_persist(now + URL_CHECKPOINT_DELAY),
            None => self.persist(),
        }
    }

    /// Schedules the current authoritative state without advancing its logical
    /// revision. Used after a durable deletion barrier when mutations already
    /// counted by `schedule_persist` need a new post-barrier debounce.
    pub(super) fn schedule_current_session_persist(&mut self) {
        if !self.bootstrapped {
            return;
        }
        let now = std::time::Instant::now();
        let first = *self.persistence.persist_first_dirty.get_or_insert(now);
        let deadline = (now + PERSIST_DEBOUNCE).min(first + PERSIST_MAX_AGE);
        if let Some(queue) = self.self_queue.as_ref() {
            queue.schedule_persist(deadline);
        } else {
            // Directly-constructed shells are used by deterministic unit
            // tests and embedders without the production timer thread.
            self.persist();
        }
    }

    pub(super) fn persist(&mut self) {
        self.persistence.persist_first_dirty = None;
        self.publish_current_session();
    }

    /// Publishes a scope durability barrier without changing the scheduled
    /// debounce identity; the Store settles this snapshot before composer I/O.
    pub(super) fn publish_current_session(&self) {
        // The durable session is loaded by Bootstrap. Before that ordered
        // point, an empty in-memory shell is not authoritative: persisting it
        // during an immediate quit would erase a valid previous session.
        if !self.bootstrapped {
            return;
        }
        if let Some(state) = self.current_ordinary_session_snapshot() {
            self.store.save_session(state);
        }
    }

    pub(super) fn publish_current_session_including_pending(&self) {
        if !self.bootstrapped {
            return;
        }
        if let Some(state) = self.current_session_snapshot() {
            self.store.save_session(state);
        }
    }

    pub(super) fn publish_current_session_checked(&self) -> bool {
        let Some(state) = self.current_session_snapshot() else {
            return false;
        };
        self.store.save_session_checked(state)
    }

    pub(super) fn current_session_snapshot(&self) -> Option<zephium_core::session::SessionState> {
        if !self.bootstrapped {
            return None;
        }
        let (space, active, splits) = self.persisted_scope();
        Some(session::snapshot_with_recently_closed(
            &self.profiles,
            &self.spaces,
            &self.items,
            space,
            active,
            splits,
            &self.recently_closed,
        ))
    }

    pub(super) fn current_ordinary_session_snapshot(
        &self,
    ) -> Option<zephium_core::session::SessionState> {
        let mut state = self.current_session_snapshot()?;
        let pending: std::collections::HashSet<_> = self
            .pending_profile_rollbacks
            .values()
            .filter_map(|pending| {
                let (settled, _) = &*pending.publication_result;
                let committed = *settled
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    == Some(true);
                (!committed).then_some(pending.profile)
            })
            .collect();
        if pending.is_empty() {
            return Some(state);
        }
        state
            .profiles
            .retain(|profile| !pending.contains(&profile.id));
        state
            .spaces
            .retain(|space| !pending.contains(&space.profile));
        state
            .shared_bookmark_folders
            .retain(|folder| !pending.contains(&folder.profile));
        state
            .recently_closed
            .retain(|entry| !pending.contains(&entry.profile));
        Some(state)
    }
}
