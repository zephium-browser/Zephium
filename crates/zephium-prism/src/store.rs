//! The persistence port of the manager, and its SQLite implementation.

use zephium_core::ids::ProfileId;
use zephium_store::{PrismJobRecord, PrismStoreCall, PrismStoreReply, SqliteStore};

/// Durable job and preference storage, scoped by `storage_profile`.
pub trait PrismStorePort: Send + Sync + 'static {
    fn list(&self, profile: ProfileId) -> Vec<PrismJobRecord>;
    fn save(&self, profile: ProfileId, job: &PrismJobRecord) -> bool;
    fn delete(&self, profile: ProfileId, id: &str) -> bool;
    fn clear_finished(&self, profile: ProfileId) -> usize;
    fn settings(&self, profile: ProfileId) -> Option<String>;
    fn save_settings(&self, profile: ProfileId, settings: &str) -> bool;
}

impl PrismStorePort for SqliteStore {
    fn list(&self, profile: ProfileId) -> Vec<PrismJobRecord> {
        match self.prism_call(profile, PrismStoreCall::ListJobs) {
            PrismStoreReply::Jobs(jobs) => jobs,
            _ => Vec::new(),
        }
    }

    fn save(&self, profile: ProfileId, job: &PrismJobRecord) -> bool {
        matches!(
            self.prism_call(profile, PrismStoreCall::UpsertJob(Box::new(job.clone()))),
            PrismStoreReply::Bool(true)
        )
    }

    fn delete(&self, profile: ProfileId, id: &str) -> bool {
        matches!(
            self.prism_call(profile, PrismStoreCall::DeleteJob { id: id.into() }),
            PrismStoreReply::Bool(true)
        )
    }

    fn clear_finished(&self, profile: ProfileId) -> usize {
        match self.prism_call(profile, PrismStoreCall::ClearFinished) {
            PrismStoreReply::Count(n) => n,
            _ => 0,
        }
    }

    fn settings(&self, profile: ProfileId) -> Option<String> {
        match self.prism_call(profile, PrismStoreCall::GetSettings) {
            PrismStoreReply::Settings(s) => s,
            _ => None,
        }
    }

    fn save_settings(&self, profile: ProfileId, settings: &str) -> bool {
        matches!(
            self.prism_call(profile, PrismStoreCall::SaveSettings(settings.into())),
            PrismStoreReply::Bool(true)
        )
    }
}

/// An in-memory port for tests and previews.
#[derive(Default)]
pub struct MemoryStore {
    jobs: std::sync::Mutex<Vec<(ProfileId, PrismJobRecord)>>,
    settings: std::sync::Mutex<Vec<(ProfileId, String)>>,
}

impl MemoryStore {
    fn jobs(&self) -> std::sync::MutexGuard<'_, Vec<(ProfileId, PrismJobRecord)>> {
        self.jobs.lock().unwrap_or_else(|p| p.into_inner())
    }
}

impl PrismStorePort for MemoryStore {
    fn list(&self, profile: ProfileId) -> Vec<PrismJobRecord> {
        self.jobs()
            .iter()
            .filter(|(p, _)| *p == profile)
            .map(|(_, j)| j.clone())
            .collect()
    }

    fn save(&self, profile: ProfileId, job: &PrismJobRecord) -> bool {
        let mut jobs = self.jobs();
        if let Some(slot) = jobs.iter_mut().find(|(_, j)| j.id == job.id) {
            if slot.0 != profile {
                return false;
            }
            slot.1 = job.clone();
        } else {
            jobs.push((profile, job.clone()));
        }
        true
    }

    fn delete(&self, profile: ProfileId, id: &str) -> bool {
        let mut jobs = self.jobs();
        let before = jobs.len();
        jobs.retain(|(p, j)| !(*p == profile && j.id == id));
        jobs.len() != before
    }

    fn clear_finished(&self, profile: ProfileId) -> usize {
        let mut jobs = self.jobs();
        let before = jobs.len();
        jobs.retain(|(p, j)| {
            *p != profile || !matches!(j.state.as_str(), "completed" | "cancelled" | "failed")
        });
        before - jobs.len()
    }

    fn settings(&self, profile: ProfileId) -> Option<String> {
        self.settings
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .iter()
            .find(|(p, _)| *p == profile)
            .map(|(_, s)| s.clone())
    }

    fn save_settings(&self, profile: ProfileId, settings: &str) -> bool {
        let mut all = self.settings.lock().unwrap_or_else(|p| p.into_inner());
        all.retain(|(p, _)| *p != profile);
        all.push((profile, settings.into()));
        true
    }
}
