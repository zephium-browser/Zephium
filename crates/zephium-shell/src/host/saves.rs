//! The front stays dirty until SQLite acknowledges it. Replacing an in-flight
//! value installs a new identity, so its predecessor cannot clear it.
use super::*;
use std::collections::VecDeque;
use std::sync::{Mutex, MutexGuard};
use tokio::sync::Notify;

#[derive(Default)]
pub(super) struct Pending {
    pub edits: VecDeque<Arc<Command>>,
    pub refused: bool,
    pub rejected: Vec<Arc<Command>>,
    failures: u32,
    closed: bool,
}

#[derive(Default, Clone)]
pub struct Saves {
    pending: Arc<Mutex<Pending>>,
    wake: Arc<Notify>,
}

impl Job {
    pub(super) fn replaceable(&self) -> bool {
        matches!(
            self,
            Job::Draft(..)
                | Job::Position(..)
                | Job::Place(..)
                | Job::Edit(
                    Intent::EditNote { .. }
                        | Intent::PageChanged { .. }
                        | Intent::RenameWorkspace(_)
                        | Intent::Camera(_)
                        | Intent::SaveSpace(_)
                )
        )
    }

    pub(super) fn retryable(&self) -> bool {
        self.replaceable()
            || matches!(
                self,
                Job::Edit(Intent::Open {
                    origin: Origin::Field,
                    ..
                }) | Job::Remove(_)
                    | Job::Undo
                    | Job::Group(_)
                    | Job::Edit(
                        Intent::CreateObject(_)
                            | Intent::CreateWorkspace(_)
                            | Intent::Move { .. }
                            | Intent::RemoveWorkspace(_)
                            | Intent::UndoRemoveWorkspace(_)
                            | Intent::Reorder { .. }
                            | Intent::SetOpen(..)
                    )
            )
    }

    /// Words a person typed. These outlive a refusal until they are saved or
    /// replaced. Anything else is reported once, when it fails.
    fn written(&self) -> bool {
        matches!(
            self,
            Job::Draft(..)
                | Job::Edit(
                    Intent::EditNote { .. } | Intent::RenameWorkspace(_) | Intent::SaveSpace(_)
                )
        )
    }

    /// Kept on the person's behalf. Losing one is not a change they made.
    pub(super) fn quiet(&self) -> bool {
        matches!(
            self,
            Job::Position(..)
                | Job::Draft(..)
                | Job::Edit(Intent::PageChanged { .. } | Intent::Camera(_))
        )
    }

    pub(super) fn place(&self) -> Option<u64> {
        match self {
            Job::Place(serial, _) => Some(*serial),
            _ => None,
        }
    }

    fn replaces(&self, older: &Self) -> bool {
        match (self, older) {
            (Self::Draft(a, _), Self::Draft(b, _)) => a == b,
            (Self::Position(a, url, _), Self::Position(b, other, _)) => a == b && url == other,
            (Self::Place(_, a), Self::Place(_, b)) => {
                a.iter().map(|v| v.0).eq(b.iter().map(|v| v.0))
            }
            (Self::Edit(a), Self::Edit(b)) => match (a, b) {
                (Intent::EditNote { note: a, .. }, Intent::EditNote { note: b, .. }) => a == b,
                (Intent::PageChanged { card: a, .. }, Intent::PageChanged { card: b, .. }) => {
                    a == b
                }
                (Intent::SaveSpace(a), Intent::SaveSpace(b)) => a.id == b.id,
                (Intent::RenameWorkspace(_), Intent::RenameWorkspace(_))
                | (Intent::Camera(_), Intent::Camera(_)) => true,
                _ => false,
            },
            _ => false,
        }
    }
}

impl Saves {
    pub(super) fn lock(&self) -> MutexGuard<'_, Pending> {
        self.pending
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub fn warning(&self) -> Option<&'static str> {
        let q = self.lock();
        if q.refused || !q.rejected.is_empty() {
            Some("Some changes couldn’t be saved")
        } else if q.failures > 0 {
            Some("Changes aren’t saved yet. Retrying…")
        } else {
            None
        }
    }

    pub fn position(&self, scope: Scope, page: p::ItemId, url: String, at: p::PagePosition) {
        let _ = self.push((scope, Job::Position(page, url, at), After::Sync));
    }

    pub(super) fn push(&self, entry: Command) -> Result<()> {
        let mut q = self.lock();
        if q.closed {
            q.refused = true;
            return Err(Error::Unavailable);
        }
        let (scope, job, after) = &entry;
        q.rejected.retain(|e| e.0 != *scope || !job.replaces(&e.1));
        // Never combine across an ordering boundary (move, remove, undo,
        // new object or workspace switch). Keep the newest placement last.
        if job.replaceable() && matches!(after, After::Sync) {
            for i in (0..q.edits.len()).rev() {
                let old = &q.edits[i];
                if old.0 != *scope || !old.1.replaceable() || !matches!(old.2, After::Sync) {
                    break;
                }
                if job.replaces(&old.1) {
                    q.edits.remove(i);
                    break;
                }
            }
        }
        // Keep room for human changes when page traffic or previews surge.
        if (q.edits.len() + q.rejected.len() >= p::MAX_SELECTION
            && !matches!(job, Job::Edit(Intent::EditNote { .. }) | Job::Draft(..)))
            || (q.edits.len() >= 256 && !job.retryable())
        {
            if !matches!(job, Job::Peek(_)) {
                q.refused = true;
            }
            return Err(Error::Capacity);
        }
        q.edits.push_back(Arc::new(entry));
        drop(q);
        self.wake.notify_one();
        Ok(())
    }

    pub(super) async fn next(&self) -> Option<Arc<Command>> {
        loop {
            {
                let mut q = self.lock();
                if q.edits.front().is_some_and(|entry| !entry.1.retryable()) {
                    return q.edits.pop_front();
                }
                if q.closed || !q.edits.is_empty() {
                    return q.edits.front().cloned();
                }
            }
            self.wake.notified().await;
        }
    }

    pub(super) fn complete(&self, entry: &Arc<Command>) {
        let mut q = self.lock();
        if q.edits.front().is_some_and(|e| Arc::ptr_eq(e, entry)) {
            q.edits.pop_front();
        }
        q.failures = 0;
    }

    /// `gone`: what the edit was for no longer exists.
    pub(super) fn rejected(&self, entry: Arc<Command>, gone: bool) {
        let mut q = self.lock();
        if q.edits.front().is_some_and(|e| Arc::ptr_eq(e, &entry)) {
            q.edits.pop_front();
            if gone || !entry.1.written() {
                // With the window closing nobody sees the notice.
                q.refused |= q.closed && !gone && !entry.1.quiet();
            } else if !q
                .edits
                .iter()
                .any(|e| entry.0 == e.0 && e.1.replaces(&entry.1))
            {
                q.rejected.push(entry);
            }
        }
        q.failures = 0;
    }

    /// A one-time action failed. The window says so, unless it is closing.
    pub(super) fn failed(&self) {
        let mut q = self.lock();
        q.refused |= q.closed;
    }

    /// Someone else changed the same thing first. The person's edit is tried
    /// again on top, a few times.
    pub(super) fn again(&self, entry: &Arc<Command>) -> bool {
        let mut q = self.lock();
        if !q.edits.front().is_some_and(|e| Arc::ptr_eq(e, entry)) {
            return true;
        }
        q.failures = q.failures.saturating_add(1);
        q.failures <= 3
    }

    pub(super) fn retry(&self, entry: &Arc<Command>) -> bool {
        let mut q = self.lock();
        if !q.edits.front().is_some_and(|e| Arc::ptr_eq(e, entry)) {
            return true;
        }
        q.failures = q.failures.saturating_add(1);
        !q.closed || q.failures <= 2
    }
    pub(super) fn retry_refresh(&self) -> bool {
        let mut q = self.lock();
        if q.closed {
            return false;
        }
        q.failures = q.failures.saturating_add(1);
        true
    }

    pub(super) fn refreshed(&self) {
        self.lock().failures = 0;
    }

    pub(super) async fn pause(&self) {
        let failures = self.lock().failures;
        if failures > 0 {
            tokio::select! {
                _ = tokio::time::sleep(Duration::from_millis(100 << failures.min(5))) => {},
                _ = self.wake.notified() => {},
            }
        }
    }

    pub(crate) fn disconnected(&self) {
        let mut q = self.lock();
        if !q.closed {
            q.refused = true;
        }
    }

    pub(super) fn close(&self) {
        let mut q = self.lock();
        q.closed = true;
        q.edits.retain(|entry| !matches!(entry.1, Job::Peek(_)));
        q.failures = 0;
        self.wake.notify_one();
    }
}
