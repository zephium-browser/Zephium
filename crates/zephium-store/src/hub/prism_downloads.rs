//! Per-Space (`storage_profile`) persistence for the Prism download manager:
//! the job queue and history, each job's resume checkpoint (Prism's
//! serialized `ResumeState`: validators and segment byte ranges), and the
//! Space's download preferences.
//!
//! The store keeps checkpoint and preference documents opaque and bounded;
//! the adapter in `zephium-prism` owns their shape. Rows never carry
//! cookies, proxy credentials or request headers.

use rusqlite::{params, OptionalExtension};

use zephium_core::ids::ProfileId;

use super::{now_secs, Hub};

/// Most jobs (queue and history) one Space keeps.
pub const MAX_PRISM_JOBS_PER_SPACE: usize = 2_000;
/// Largest stored resume checkpoint, in bytes.
pub const MAX_PRISM_CHECKPOINT_BYTES: usize = 256 * 1024;
/// Largest stored preference document, in bytes.
pub const MAX_PRISM_SETTINGS_BYTES: usize = 16 * 1024;

const MAX_TEXT: usize = 4_096;

/// One Prism job as the store keeps it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrismJobRecord {
    pub id: String,
    pub kind: String,
    pub url: String,
    pub file_name: String,
    pub dir: String,
    pub state: String,
    pub bytes_done: i64,
    pub total_bytes: Option<i64>,
    pub media_site: Option<String>,
    pub thumbnail_url: Option<String>,
    pub page_title: Option<String>,
    pub format_preset: Option<String>,
    pub error_code: Option<String>,
    pub checkpoint: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

fn fits(value: &str) -> bool {
    !value.is_empty() && value.len() <= MAX_TEXT && !value.contains('\0')
}

fn fits_opt(value: Option<&str>) -> bool {
    value.is_none_or(|v| v.len() <= MAX_TEXT && !v.contains('\0'))
}

impl PrismJobRecord {
    fn admissible(&self) -> bool {
        fits(&self.id)
            && self.id.len() <= 64
            && matches!(self.kind.as_str(), "file" | "media" | "fallback")
            && fits(&self.url)
            && fits(&self.file_name)
            && fits(&self.dir)
            && fits(&self.state)
            && self.state.len() <= 32
            && self.bytes_done >= 0
            && self.total_bytes.is_none_or(|t| t >= 0)
            && fits_opt(self.media_site.as_deref())
            && fits_opt(self.thumbnail_url.as_deref())
            && fits_opt(self.page_title.as_deref())
            && fits_opt(self.format_preset.as_deref())
            && fits_opt(self.error_code.as_deref())
            && self
                .checkpoint
                .as_ref()
                .is_none_or(|c| c.len() <= MAX_PRISM_CHECKPOINT_BYTES && !c.contains('\0'))
    }
}

impl Hub {
    pub(crate) fn prism_list_jobs(
        &self,
        storage_profile: ProfileId,
    ) -> rusqlite::Result<Vec<PrismJobRecord>> {
        if !self.knows(storage_profile) {
            return Ok(Vec::new());
        }
        let mut stmt = self.meta.prepare(
            "SELECT id, kind, url, file_name, dir, state, bytes_done, total_bytes,
                    media_site, thumbnail_url, page_title, format_preset, error_code,
                    checkpoint, created_at, updated_at
             FROM prism_download_jobs
             WHERE storage_profile = ?1
             ORDER BY created_at DESC, id ASC
             LIMIT ?2",
        )?;
        let rows = stmt.query_map(
            params![storage_profile.to_string(), MAX_PRISM_JOBS_PER_SPACE as i64],
            |row| {
                Ok(PrismJobRecord {
                    id: row.get(0)?,
                    kind: row.get(1)?,
                    url: row.get(2)?,
                    file_name: row.get(3)?,
                    dir: row.get(4)?,
                    state: row.get(5)?,
                    bytes_done: row.get(6)?,
                    total_bytes: row.get(7)?,
                    media_site: row.get(8)?,
                    thumbnail_url: row.get(9)?,
                    page_title: row.get(10)?,
                    format_preset: row.get(11)?,
                    error_code: row.get(12)?,
                    checkpoint: row.get(13)?,
                    created_at: row.get(14)?,
                    updated_at: row.get(15)?,
                })
            },
        )?;
        rows.collect()
    }

    /// Inserts or replaces a job of this Space. A job id owned by another
    /// Space is refused rather than moved.
    pub(crate) fn prism_upsert_job(
        &mut self,
        storage_profile: ProfileId,
        job: &PrismJobRecord,
    ) -> rusqlite::Result<bool> {
        if self.recovery_required.is_some() || !self.knows(storage_profile) || !job.admissible() {
            return Ok(false);
        }
        let sp = storage_profile.to_string();
        let tx = self.meta.transaction()?;
        let owner: Option<String> = tx
            .query_row(
                "SELECT storage_profile FROM prism_download_jobs WHERE id = ?1",
                [&job.id],
                |r| r.get(0),
            )
            .optional()?;
        if owner.as_ref().is_some_and(|o| o != &sp) {
            return Ok(false);
        }
        if owner.is_none() {
            let count: i64 = tx.query_row(
                "SELECT count(*) FROM prism_download_jobs WHERE storage_profile = ?1",
                [&sp],
                |r| r.get(0),
            )?;
            if count as usize >= MAX_PRISM_JOBS_PER_SPACE {
                // Make room by forgetting the oldest finished job.
                let removed = tx.execute(
                    "DELETE FROM prism_download_jobs WHERE id = (
                         SELECT id FROM prism_download_jobs
                         WHERE storage_profile = ?1
                           AND state IN ('completed', 'cancelled', 'failed')
                         ORDER BY updated_at ASC LIMIT 1)",
                    [&sp],
                )?;
                if removed == 0 {
                    return Ok(false);
                }
            }
        }
        let now = now_secs();
        tx.execute(
            "INSERT INTO prism_download_jobs (
                 id, storage_profile, kind, url, file_name, dir, state, bytes_done,
                 total_bytes, media_site, thumbnail_url, page_title, format_preset,
                 error_code, checkpoint, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17)
             ON CONFLICT(id) DO UPDATE SET
                 kind = excluded.kind, url = excluded.url, file_name = excluded.file_name,
                 dir = excluded.dir, state = excluded.state, bytes_done = excluded.bytes_done,
                 total_bytes = excluded.total_bytes, media_site = excluded.media_site,
                 thumbnail_url = excluded.thumbnail_url, page_title = excluded.page_title,
                 format_preset = excluded.format_preset, error_code = excluded.error_code,
                 checkpoint = excluded.checkpoint, updated_at = excluded.updated_at",
            params![
                job.id,
                sp,
                job.kind,
                job.url,
                job.file_name,
                job.dir,
                job.state,
                job.bytes_done,
                job.total_bytes,
                job.media_site,
                job.thumbnail_url,
                job.page_title,
                job.format_preset,
                job.error_code,
                job.checkpoint,
                if job.created_at > 0 {
                    job.created_at
                } else {
                    now
                },
                now,
            ],
        )?;
        tx.commit()?;
        Ok(true)
    }

    pub(crate) fn prism_delete_job(
        &mut self,
        storage_profile: ProfileId,
        id: &str,
    ) -> rusqlite::Result<bool> {
        if self.recovery_required.is_some() || !self.knows(storage_profile) {
            return Ok(false);
        }
        let changed = self.meta.execute(
            "DELETE FROM prism_download_jobs WHERE storage_profile = ?1 AND id = ?2",
            params![storage_profile.to_string(), id],
        )?;
        Ok(changed > 0)
    }

    /// Forgets the Space's finished jobs (completed, cancelled, failed).
    pub(crate) fn prism_clear_finished(
        &mut self,
        storage_profile: ProfileId,
    ) -> rusqlite::Result<usize> {
        if self.recovery_required.is_some() || !self.knows(storage_profile) {
            return Ok(0);
        }
        self.meta.execute(
            "DELETE FROM prism_download_jobs
             WHERE storage_profile = ?1 AND state IN ('completed', 'cancelled', 'failed')",
            [storage_profile.to_string()],
        )
    }

    pub(crate) fn prism_settings(
        &self,
        storage_profile: ProfileId,
    ) -> rusqlite::Result<Option<String>> {
        if !self.knows(storage_profile) {
            return Ok(None);
        }
        self.meta
            .query_row(
                "SELECT settings FROM prism_download_settings WHERE storage_profile = ?1",
                [storage_profile.to_string()],
                |r| r.get(0),
            )
            .optional()
    }

    pub(crate) fn prism_save_settings(
        &mut self,
        storage_profile: ProfileId,
        settings: &str,
    ) -> rusqlite::Result<bool> {
        if self.recovery_required.is_some()
            || !self.knows(storage_profile)
            || settings.is_empty()
            || settings.len() > MAX_PRISM_SETTINGS_BYTES
            || settings.contains('\0')
        {
            return Ok(false);
        }
        self.meta.execute(
            "INSERT INTO prism_download_settings (storage_profile, settings, updated_at)
             VALUES (?1, ?2, ?3)
             ON CONFLICT(storage_profile) DO UPDATE SET
                 settings = excluded.settings, updated_at = excluded.updated_at",
            params![storage_profile.to_string(), settings, now_secs()],
        )?;
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zephium_core::ids::SpaceId;
    use zephium_core::profiles::ProfileKind;
    use zephium_core::session::{PersistedProfile, PersistedSpace, SessionState};

    fn session(profile: ProfileId, a: SpaceId, b: SpaceId, storage_b: ProfileId) -> SessionState {
        SessionState {
            profiles: vec![PersistedProfile {
                id: profile,
                name: "Default".into(),
                kind: ProfileKind::Default,
            }],
            spaces: vec![
                PersistedSpace {
                    id: a,
                    profile,
                    storage_profile: Some(profile),
                    name: "A".into(),
                    look: Default::default(),
                },
                PersistedSpace {
                    id: b,
                    profile,
                    storage_profile: Some(storage_b),
                    name: "B".into(),
                    look: Default::default(),
                },
            ],
            items: Vec::new(),
            active_item: None,
            active_space: Some(a),
            splits: None,
            recently_closed: Vec::new(),
        }
    }

    fn job(id: &str, state: &str) -> PrismJobRecord {
        PrismJobRecord {
            id: id.into(),
            kind: "file".into(),
            url: "https://example.com/a.bin".into(),
            file_name: "a.bin".into(),
            dir: "C:\\Downloads".into(),
            state: state.into(),
            bytes_done: 10,
            total_bytes: Some(100),
            media_site: None,
            thumbnail_url: None,
            page_title: None,
            format_preset: None,
            error_code: None,
            checkpoint: Some("{\"segments\":[]}".into()),
            created_at: 0,
            updated_at: 0,
        }
    }

    #[test]
    fn jobs_are_isolated_per_space_and_purged_with_it() {
        let mut hub = Hub::in_memory().unwrap();
        let profile = ProfileId::generate();
        let storage_b = ProfileId::generate();
        let (a, b) = (SpaceId::generate(), SpaceId::generate());
        hub.save(&session(profile, a, b, storage_b)).unwrap();

        assert!(hub
            .prism_upsert_job(profile, &job("a1", "downloading"))
            .unwrap());
        assert!(hub
            .prism_upsert_job(storage_b, &job("b1", "paused"))
            .unwrap());
        assert!(hub.prism_save_settings(storage_b, "{\"x\":1}").unwrap());
        // B cannot take over A's job id.
        assert!(!hub
            .prism_upsert_job(storage_b, &job("a1", "paused"))
            .unwrap());
        assert!(!hub.prism_delete_job(storage_b, "a1").unwrap());

        let a_jobs = hub.prism_list_jobs(profile).unwrap();
        assert_eq!(a_jobs.len(), 1);
        assert_eq!(a_jobs[0].id, "a1");
        assert_eq!(a_jobs[0].state, "downloading");
        assert_eq!(hub.prism_list_jobs(storage_b).unwrap()[0].id, "b1");
        assert!(hub.prism_settings(profile).unwrap().is_none());

        let mut trimmed = session(profile, a, b, storage_b);
        trimmed.spaces.retain(|s| s.id != b);
        hub.save(&trimmed).unwrap();
        assert!(hub.purge_storage_profile_data(storage_b).unwrap());
        for table in ["prism_download_jobs", "prism_download_settings"] {
            let left: i64 = hub
                .meta
                .query_row(
                    &format!("SELECT count(*) FROM {table} WHERE storage_profile = ?1"),
                    [storage_b.to_string()],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(left, 0, "{table} kept rows of the purged Space");
        }
        assert_eq!(hub.prism_list_jobs(profile).unwrap().len(), 1);
    }

    #[test]
    fn malformed_and_oversized_rows_are_refused() {
        let mut hub = Hub::in_memory().unwrap();
        let profile = ProfileId::generate();
        let (a, b) = (SpaceId::generate(), SpaceId::generate());
        hub.save(&session(profile, a, b, ProfileId::generate()))
            .unwrap();
        let mut bad = job("x", "downloading");
        bad.kind = "torrent".into();
        assert!(!hub.prism_upsert_job(profile, &bad).unwrap());
        let mut bad = job("x", "downloading");
        bad.checkpoint = Some("x".repeat(MAX_PRISM_CHECKPOINT_BYTES + 1));
        assert!(!hub.prism_upsert_job(profile, &bad).unwrap());
        let mut bad = job("x", "downloading");
        bad.url = "https://e.com/\0".into();
        assert!(!hub.prism_upsert_job(profile, &bad).unwrap());
        assert!(!hub
            .prism_save_settings(profile, &"x".repeat(MAX_PRISM_SETTINGS_BYTES + 1))
            .unwrap());
        // Unknown Spaces are refused.
        assert!(!hub
            .prism_upsert_job(ProfileId::generate(), &job("y", "paused"))
            .unwrap());
    }

    #[test]
    fn clearing_finished_keeps_active_jobs() {
        let mut hub = Hub::in_memory().unwrap();
        let profile = ProfileId::generate();
        let (a, b) = (SpaceId::generate(), SpaceId::generate());
        hub.save(&session(profile, a, b, ProfileId::generate()))
            .unwrap();
        for (id, state) in [("1", "completed"), ("2", "failed"), ("3", "paused")] {
            assert!(hub.prism_upsert_job(profile, &job(id, state)).unwrap());
        }
        assert_eq!(hub.prism_clear_finished(profile).unwrap(), 2);
        let left = hub.prism_list_jobs(profile).unwrap();
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].id, "3");
    }
}
