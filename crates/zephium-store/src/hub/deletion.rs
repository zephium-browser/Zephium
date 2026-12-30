//! Crash-resumable profile deletion authorization, reconciliation, and purge.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use zephium_core::ports::store::{PendingProfileDeletion, ProfileDeletionAuthorizeOutcome};

use super::filesystem::profile_artifacts_absent;
use super::*;

const MAX_PROFILE_DELETION_JOURNAL: usize = core_session::MAX_SESSION_PROFILES;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct ProfileDeletionJournalEntry {
    pub(super) profile: ProfileId,
    native_erasure_verified: bool,
    local_unlink_process: Option<ProfileId>,
}

impl ProfileDeletionJournalEntry {
    fn pending(self) -> PendingProfileDeletion {
        PendingProfileDeletion {
            profile: self.profile,
            native_erasure_verified: self.native_erasure_verified,
        }
    }
}

impl Hub {
    #[cfg(test)]
    pub(crate) fn open_for_new_process(dir: PathBuf) -> Result<Self, super::StoreOpenError> {
        Self::open_with_deletion_process_generation(dir, new_deletion_process_generation())
    }

    /// Atomically publishes the exact canonical post-removal snapshot and its
    /// deletion journal row. No native erasure is authorized before this
    /// transaction commits.
    pub(crate) fn authorize_profile_deletion(
        &mut self,
        profile: ProfileId,
        filtered: &SessionState,
    ) -> rusqlite::Result<ProfileDeletionAuthorizeOutcome> {
        let prepared = self.prepare_session(filtered)?;
        if prepared.registry.contains(&profile) {
            return Ok(ProfileDeletionAuthorizeOutcome::InvalidSession);
        }

        let journal = self.profile_deletion_journal_entries()?;
        let already_authorized = journal.iter().any(|deletion| deletion.profile == profile);
        if self.registry.contains(&profile) {
            let mut expected = self.registry.clone();
            expected.remove(&profile);
            if prepared.registry != expected {
                return Ok(ProfileDeletionAuthorizeOutcome::SessionConflict);
            }
            if journal.len() >= MAX_PROFILE_DELETION_JOURNAL {
                return Err(invalid_data(
                    "profile deletion journal exceeds persistence limit",
                ));
            }
            self.validate_session_transition(&prepared.registry)?;
            // Only the live, validated deletion request may establish this
            // protected cleanup intent. Imported AppData tombstones alone
            // cannot authorize deleting bodies from the private Work journal.
            #[cfg(all(target_os = "windows", feature = "work-execution"))]
            self.authorize_windows_work_artifact_deletion(profile)?;
            self.commit_prepared_session(prepared, Some(profile))?;
            Ok(ProfileDeletionAuthorizeOutcome::Authorized)
        } else if already_authorized {
            // A crash/retry may reach this path after the atomic transaction
            // but before native erasure was started or acknowledged. Allow a
            // newer exact snapshot of the same registry to commit while
            // preserving the original authorization row.
            if prepared.registry != self.registry {
                return Ok(ProfileDeletionAuthorizeOutcome::SessionConflict);
            }
            self.validate_session_transition(&prepared.registry)?;
            self.commit_prepared_session(prepared, None)?;
            Ok(ProfileDeletionAuthorizeOutcome::AlreadyAuthorized)
        } else {
            Ok(ProfileDeletionAuthorizeOutcome::NotRegistered)
        }
    }

    pub(super) fn profile_deletion_journal_entries(
        &self,
    ) -> rusqlite::Result<Vec<ProfileDeletionJournalEntry>> {
        let count =
            self.meta
                .query_row("SELECT count(*) FROM profile_deletion_journal", [], |row| {
                    row.get::<_, i64>(0)
                })?;
        if !(0..=MAX_PROFILE_DELETION_JOURNAL as i64).contains(&count) {
            return Err(invalid_data(
                "profile deletion journal exceeds persistence limit",
            ));
        }
        let mut statement = self.meta.prepare(
            "SELECT CASE
                        WHEN length(CAST(profile_id AS BLOB)) <= 26 THEN profile_id
                    END,
                    native_erasure_verified,
                    local_unlink_process IS NULL,
                    CASE
                        WHEN length(CAST(local_unlink_process AS BLOB)) <= 26
                        THEN local_unlink_process
                    END
             FROM profile_deletion_journal
             ORDER BY authorized_at, profile_id",
        )?;
        let rows = statement.query_map([], |row| {
            Ok((
                row.get::<_, Option<String>>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, i64>(2)?,
                row.get::<_, Option<String>>(3)?,
            ))
        })?;
        let mut profiles = Vec::with_capacity(count as usize);
        for row in rows {
            let (raw, native_erasure_verified, local_unlink_is_null, local_unlink_process) = row?;
            let raw = raw.ok_or_else(|| invalid_data("profile deletion id exceeds limit"))?;
            let profile = ProfileId::parse(&raw)
                .filter(|profile| profile.to_string() == raw)
                .ok_or_else(|| invalid_data("profile deletion journal has invalid id"))?;
            let native_erasure_verified = match native_erasure_verified {
                0 => false,
                1 => true,
                _ => {
                    return Err(invalid_data(
                        "profile deletion journal has invalid native-erasure state",
                    ))
                }
            };
            let local_unlink_process = match (local_unlink_is_null, local_unlink_process) {
                (1, None) => None,
                (0, Some(raw)) => {
                    let generation = ProfileId::parse(&raw)
                        .filter(|generation| generation.to_string() == raw)
                        .ok_or_else(|| {
                            invalid_data("profile deletion journal has invalid process generation")
                        })?;
                    Some(generation)
                }
                _ => {
                    return Err(invalid_data(
                        "profile deletion journal has invalid local-unlink state",
                    ));
                }
            };
            if local_unlink_process.is_some() && !native_erasure_verified {
                return Err(invalid_data(
                    "profile deletion journal completed local unlink without native proof",
                ));
            }
            if self.registry.contains(&profile) {
                return Err(invalid_data(
                    "profile deletion journal overlaps active registry",
                ));
            }
            profiles.push(ProfileDeletionJournalEntry {
                profile,
                native_erasure_verified,
                local_unlink_process,
            });
        }
        if profiles.len() != count as usize {
            return Err(invalid_data(
                "profile deletion journal changed while loading",
            ));
        }
        Ok(profiles)
    }

    fn pending_profile_deletion_entries(
        &self,
        entries: &[ProfileDeletionJournalEntry],
    ) -> Vec<PendingProfileDeletion> {
        entries
            .iter()
            .copied()
            // A Windows unlink is reported complete to the current process,
            // while its authorization remains internally durable until a
            // later process start verifies absence. Do not make the shell
            // repeat a completed local operation during the same run.
            .filter(|entry| entry.local_unlink_process != Some(self.deletion_process_generation))
            .map(ProfileDeletionJournalEntry::pending)
            .collect()
    }

    pub(super) fn reconcile_completed_profile_deletion_tombstones(
        &mut self,
    ) -> rusqlite::Result<()> {
        let Some(dir) = self.dir.clone() else {
            return Ok(());
        };
        let completed: Vec<_> = self
            .profile_deletion_journal_entries()?
            .into_iter()
            .filter(|entry| entry.local_unlink_process != Some(self.deletion_process_generation))
            .filter(|entry| entry.local_unlink_process.is_some())
            .collect();
        if completed.is_empty() {
            return Ok(());
        }

        // Resolve filesystem truth before taking SQLite's write transaction.
        // A path that exists in any form (regular file, directory, symlink or
        // reparse-point-like entry) is not considered absent.
        let mut resolutions = Vec::with_capacity(completed.len());
        for entry in completed {
            let Some(prior_process) = entry.local_unlink_process else {
                return Err(invalid_data(
                    "completed profile deletion lost its process generation",
                ));
            };
            // The protected Windows journal is a separate database. Its
            // idempotent purge must settle while this exact durable deletion
            // obligation still exists, before removing the final tombstone.
            #[cfg(all(target_os = "windows", feature = "work-execution"))]
            self.purge_windows_work_artifacts(entry.profile)?;
            resolutions.push((
                entry.profile,
                prior_process,
                profile_artifacts_absent(&dir, entry.profile)?,
            ));
        }

        // Retire backup WAL frames while the durable deletion obligations
        // still exist. A busy checkpoint leaves all journal rows retryable.
        let tx = self.meta.transaction()?;
        for (profile, _, absent) in &resolutions {
            if *absent {
                session::discard_profile_backup(&tx, *profile)?;
            }
        }
        tx.commit()?;
        let checkpoint_complete = match session::checkpoint_session_backup(&self.meta) {
            Ok(()) => true,
            Err(error) => {
                // Keep startup available while the existing deletion recovery
                // queue retries local cleanup with native proof intact. Only
                // checkpoint errors take this path; journal writes still fail.
                eprintln!("store: session backup checkpoint deferred: {error}");
                false
            }
        };
        let tx = self.meta.transaction()?;
        for (profile, prior_process, absent) in resolutions {
            if absent && checkpoint_complete {
                continue;
            }
            let changed = tx.execute(
                "UPDATE profile_deletion_journal SET local_unlink_process = NULL
                 WHERE profile_id = ?1 AND native_erasure_verified = 1 AND local_unlink_process = ?2",
                params![profile.to_string(), prior_process.to_string()],
            )?;
            if changed != 1 {
                return Err(invalid_data(
                    "profile deletion tombstone changed during restart reconciliation",
                ));
            }
        }
        tx.commit()
    }

    #[cfg(test)]
    pub(crate) fn pending_profile_deletions(
        &self,
    ) -> rusqlite::Result<Vec<PendingProfileDeletion>> {
        Ok(self.pending_profile_deletion_entries(&self.profile_deletion_journal_entries()?))
    }

    #[cfg(test)]
    pub(crate) fn completed_profile_deletion_tombstones(&self) -> rusqlite::Result<Vec<ProfileId>> {
        Ok(self
            .profile_deletion_journal_entries()?
            .into_iter()
            .filter_map(|entry| {
                entry
                    .local_unlink_process
                    .is_some()
                    .then_some(entry.profile)
            })
            .collect())
    }

    /// Tombstoned profiles still own download staging until native erasure is
    /// proven. Only the internal cleanup path can access their download records.
    pub(super) fn download_cleanup_deletions(&self) -> rusqlite::Result<Vec<ProfileId>> {
        Ok(self
            .profile_deletion_journal_entries()?
            .into_iter()
            .filter(|entry| !entry.native_erasure_verified && entry.local_unlink_process.is_none())
            .map(|entry| entry.profile)
            .collect())
    }

    /// Refreshes process-local registry truth from the durable transaction
    /// before interpreting the deletion journal. This is required after a
    /// commit error: SQLite/OS failures can leave the caller unable to infer
    /// whether COMMIT reached stable storage.
    pub(crate) fn reconcile_profile_deletion_journal(
        &mut self,
    ) -> rusqlite::Result<Vec<PendingProfileDeletion>> {
        self.load_registry()?;
        self.profiles
            .retain(|profile, _| self.registry.contains(profile));
        let journal = self.profile_deletion_journal_entries()?;
        let pending = self.pending_profile_deletion_entries(&journal);
        if !journal.is_empty() {
            let authoritative = self.meta.query_row(
                "SELECT EXISTS(SELECT 1 FROM session_snapshot WHERE id = 1)",
                [],
                |row| row.get::<_, bool>(0),
            )?;
            if !authoritative || self.load_authoritative()?.is_none() {
                return Err(invalid_data(
                    "profile deletion journal has no valid authoritative session",
                ));
            }
        }
        Ok(pending)
    }

    #[cfg(test)]
    pub(crate) fn fail_next_profile_deletion_commit_as_ambiguous(&mut self) {
        self.ambiguous_profile_deletion_commit_once = true;
    }

    #[cfg(test)]
    pub(crate) fn fail_next_profile_deletion_after_local_purge(&mut self) {
        self.fail_profile_deletion_after_local_purge_once = true;
    }

    pub(crate) fn finalize_profile_deletion(
        &mut self,
        profile: ProfileId,
    ) -> rusqlite::Result<bool> {
        self.finalize_profile_deletion_with_restart_confirmation(
            profile,
            cfg!(windows) && self.dir.is_some(),
        )
    }

    #[cfg(test)]
    pub(crate) fn finalize_profile_deletion_requiring_restart_confirmation(
        &mut self,
        profile: ProfileId,
    ) -> rusqlite::Result<bool> {
        self.finalize_profile_deletion_with_restart_confirmation(profile, self.dir.is_some())
    }

    fn finalize_profile_deletion_with_restart_confirmation(
        &mut self,
        profile: ProfileId,
        require_restart_confirmation: bool,
    ) -> rusqlite::Result<bool> {
        // Validate every row first. A malformed sibling must not be hidden by
        // a targeted query and later crowd a valid authorization out of the
        // bounded cohort.
        let journal = self.profile_deletion_journal_entries()?;
        let Some(deletion) = journal
            .into_iter()
            .find(|deletion| deletion.profile == profile)
        else {
            return Ok(false);
        };
        if self.registry.contains(&profile) {
            return Err(invalid_data("active profile cannot complete deletion"));
        }
        // Registry removal already prevents new artifact publication. Keep
        // the original durable deletion row until both stores have settled;
        // a crash or unavailable journal repeats this purge on the next try.
        #[cfg(all(target_os = "windows", feature = "work-execution"))]
        self.purge_windows_work_artifacts(profile)?;
        let prior_completion = deletion
            .local_unlink_process
            .is_some_and(|generation| generation != self.deletion_process_generation);
        if deletion.local_unlink_process == Some(self.deletion_process_generation)
            && require_restart_confirmation
        {
            return Ok(true);
        }
        let prior_absent = prior_completion
            && self
                .dir
                .as_ref()
                .is_some_and(|dir| matches!(profile_artifacts_absent(dir, profile), Ok(true)));

        // Persist native proof before deleting the SQLite file. A crash after
        // this commit resumes only the local file phase; a crash before it
        // safely repeats the idempotent native verification.
        if !deletion.native_erasure_verified {
            let changed = self.meta.execute(
                "UPDATE profile_deletion_journal
                 SET native_erasure_verified = 1
                 WHERE profile_id = ?1 AND native_erasure_verified = 0",
                [profile.to_string()],
            )?;
            if changed != 1 {
                return Err(invalid_data(
                    "profile deletion native proof changed no exact durable obligation",
                ));
            }
        }

        self.profiles.remove(&profile);
        if let Some(media) = &self.media {
            media
                .retire_profile(profile)
                .map_err(|error| rusqlite::Error::ToSqlConversionFailure(Box::new(error)))?;
        }
        if let Some(pictures) = &self.desk_pictures {
            pictures.forget_profile(profile);
        }
        if let Some(dir) = &self.dir {
            // Only this exact durable row authorizes unlinking. Arbitrary
            // profile-shaped orphans are never discovered or removed here.
            purge_profile_file(dir, profile)?;
        }

        #[cfg(test)]
        if std::mem::take(&mut self.fail_profile_deletion_after_local_purge_once) {
            return Err(invalid_data("injected failure after local profile purge"));
        }

        let tx = self.meta.transaction()?;
        session::discard_profile_backup(&tx, profile)?;
        tx.commit()?;
        session::checkpoint_session_backup(&self.meta)?;
        let tx = self.meta.transaction()?;
        let changed = if require_restart_confirmation && !prior_absent {
            tx.execute(
                "UPDATE profile_deletion_journal
                 SET local_unlink_process = ?2
                 WHERE profile_id = ?1
                   AND native_erasure_verified = 1
                   AND (local_unlink_process IS NULL OR local_unlink_process != ?2)",
                params![
                    profile.to_string(),
                    self.deletion_process_generation.to_string()
                ],
            )?
        } else {
            tx.execute(
                "DELETE FROM profile_deletion_journal
                 WHERE profile_id = ?1 AND native_erasure_verified = 1",
                [profile.to_string()],
            )?
        };
        if changed != 1 {
            return Err(invalid_data(
                "profile deletion journal changed during completion",
            ));
        }
        tx.commit()?;
        self.degraded_profiles.remove(&profile);
        Ok(true)
    }
}

pub(super) fn deletion_process_generation() -> ProfileId {
    static GENERATION: OnceLock<ProfileId> = OnceLock::new();
    *GENERATION.get_or_init(new_deletion_process_generation)
}

fn new_deletion_process_generation() -> ProfileId {
    // Migration 9 reserves the zero ULID as the generation marker for a
    // completed version-8 unlink. Never mint it for a live process, making a
    // migrated tombstone provably eligible only for restart reconciliation.
    loop {
        let generation = ProfileId::generate();
        if generation != ProfileId::from(0) {
            return generation;
        }
    }
}

fn purge_profile_file(dir: &Path, profile: ProfileId) -> rusqlite::Result<()> {
    // This provides fail-closed logical deletion and overwrites SQLite cells
    // where the filesystem honors those writes. It is not a promise of
    // physical secure erasure on copy-on-write filesystems or SSD media.
    // Notes go first: if erasing them fails, the database and its journal
    // authorization remain and the whole cleanup is retried.
    for owner in [
        "notes",
        "media",
        "work-frames",
        "desk-pictures",
        "browser-cache",
    ] {
        remove_profile_directory(dir, profile, owner)
            .map_err(|error| rusqlite::Error::ToSqlConversionFailure(Box::new(error)))?;
    }
    for path in super::filesystem::profile_owned_artifacts(dir, profile)? {
        if path
            .parent()
            .is_some_and(|parent| parent == dir.join("connections"))
        {
            remove_file_if_present(&path)?;
        }
    }
    let product = dir.join("product");
    if product
        .try_exists()
        .map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?
    {
        let paths = super::filesystem::product_artifacts(dir, profile)?;
        let _lock =
            super::store_lock::acquire_file(&product.join(format!(".product-{profile}.lock")))
                .map_err(|_| invalid_data("product is still open"))?;
        remove_profile_directory(&product, profile, "media")
            .map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?;
        for path in paths
            .into_iter()
            .filter(|p| p.parent().is_some_and(|parent| parent.ends_with("product")))
        {
            remove_file_if_present(&path)?;
        }
        #[cfg(unix)]
        sync_directory(&product)
            .map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?;
    }
    remove_extension_profile_artifacts(dir, profile)?;
    let path = dir.join(format!("profile-{profile}.sqlite"));
    if regular_file_exists(&path)? {
        let scrub = scrub_profile_database(&path);
        if let Err(error) = scrub {
            // A corrupt/unsupported database cannot be logically scrubbed
            // with SQLite, but it is still an exact journal-authorized file.
            // Continue to unlink it; retaining known private data forever is
            // not a safer fallback. NOFOLLOW/canonical-child validation keeps
            // authorization scoped to the owned data directory.
            eprintln!("store: unlinking unsrubbable deleted profile {profile}: {error}");
        }
    }

    // Remove sidecars first so a sidecar failure leaves the canonical file in
    // place and the next save/open can retry the whole cleanup.
    for suffix in ["-wal", "-shm"] {
        let mut sidecar = path.as_os_str().to_owned();
        sidecar.push(suffix);
        remove_file_if_present(&PathBuf::from(sidecar))?;
    }
    remove_file_if_present(&path)?;
    // On Unix, order the file unlink before the journal authorization is
    // cleared. Otherwise a sudden power loss could retain a directory entry
    // while SQLite durably forgets that cleanup is pending. Win32 does not
    // document FlushFileBuffers for directory handles; its power-cut behavior
    // stays a packaged release gate rather than using an unsupported call
    // that would make every deletion fail.
    #[cfg(unix)]
    sync_directory(dir)
        .map_err(|error| rusqlite::Error::ToSqlConversionFailure(Box::new(error)))?;
    Ok(())
}

fn remove_extension_profile_artifacts(dir: &Path, profile: ProfileId) -> rusqlite::Result<()> {
    let [registry, temporary, staged] =
        super::filesystem::extension_profile_artifacts(dir, profile)?;
    {
        let mut registry_io = zephium_core::extensions::REGISTRY_IO.lock().map_err(|_| {
            rusqlite::Error::ToSqlConversionFailure(Box::new(std::io::Error::other(
                "Extension registry state is unavailable.",
            )))
        })?;
        registry_io.cancel(registry.parent().unwrap().parent().unwrap(), profile);
        remove_file_if_present(&temporary)?;
        remove_file_if_present(&registry)?;
    }
    match std::fs::symlink_metadata(&staged) {
        Ok(metadata) if metadata.file_type().is_dir() => std::fs::remove_dir_all(&staged),
        Ok(_) => std::fs::remove_file(&staged),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
    .map_err(|error| rusqlite::Error::ToSqlConversionFailure(Box::new(error)))?;
    #[cfg(unix)]
    for parent in [
        registry.parent().unwrap(),
        staged.parent().unwrap(),
        registry.parent().unwrap().parent().unwrap(),
    ] {
        match sync_directory(parent) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(rusqlite::Error::ToSqlConversionFailure(Box::new(error))),
        }
    }
    Ok(())
}

/// Renames a profile-owned content directory aside before removing it, so a
/// partial removal is never mistaken for a live folder. Links are unlinked,
/// never traversed, and an aliased owner directory fails closed.
pub(super) fn remove_profile_directory(
    dir: &Path,
    profile: ProfileId,
    owner: &str,
) -> std::io::Result<()> {
    let notes = dir.join(owner);
    match std::fs::symlink_metadata(&notes) {
        Ok(meta) if meta.file_type().is_dir() => {}
        Ok(_) => return Err(std::io::Error::from(std::io::ErrorKind::InvalidInput)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    }
    let live = notes.join(profile.to_string());
    let erasing = notes.join(format!(".erasing-{profile}"));
    match std::fs::symlink_metadata(&live) {
        Ok(meta) if meta.file_type().is_dir() => {
            if std::fs::symlink_metadata(&erasing).is_ok() {
                std::fs::remove_dir_all(&erasing)?;
            }
            std::fs::rename(&live, &erasing)?;
        }
        Ok(_) => std::fs::remove_file(&live)?,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    match std::fs::symlink_metadata(&erasing) {
        Ok(meta) if meta.file_type().is_dir() => std::fs::remove_dir_all(&erasing)?,
        Ok(_) => std::fs::remove_file(&erasing)?,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    }
    #[cfg(unix)]
    sync_directory(&notes)?;
    Ok(())
}

/// Logically removes every current profile-owned data and authority domain
/// before the journal-authorized unlink. Keep this list in dependency order:
/// future PROFILE migrations that add durable user data must extend this
/// boundary and its direct inventory test in the same change.
fn scrub_profile_database(path: &Path) -> rusqlite::Result<()> {
    let mut conn = open_database(path)?;
    configure(&conn)?;
    migrations::apply(&mut conn, migrations::PROFILE)?;
    let tx = conn.transaction()?;
    tx.execute_batch(
        "INSERT INTO history_fts(history_fts, rank) VALUES('secure-delete', 1);
         INSERT INTO work_memories_fts(work_memories_fts, rank) VALUES('secure-delete', 1);
         INSERT INTO desk_fts(desk_fts, rank) VALUES('secure-delete', 1);
         DELETE FROM visit_searches;
         DELETE FROM kept_pages;
         DELETE FROM page_words;
         DELETE FROM agent_session_items;
         DELETE FROM agent_links;
         DELETE FROM agent_sessions;
         DELETE FROM agent_pairs;
         DELETE FROM agent_folder_trust;
         DELETE FROM agent_acp_agents;
         DELETE FROM work_memories;
         DELETE FROM work_context_consent;
         DELETE FROM work_environment_checkpoints;
         DELETE FROM work_environment_commands;
         DELETE FROM work_environment_selection;
         DELETE FROM desk_agent_starts;
         DELETE FROM desk_agent_commands;
         DELETE FROM work_human_waits;
         DELETE FROM map_glance; DELETE FROM map_robots; DELETE FROM map_site; DELETE FROM map_picture; DELETE FROM tab_preview;
         DELETE FROM page_frames; DELETE FROM page_frame_usage; DELETE FROM moment_contacts; DELETE FROM desk_moments; DELETE FROM desk_threads;
         DELETE FROM desk_pictures;
         DELETE FROM desk_pages;
         DELETE FROM desk_searches;
         DELETE FROM automations;
         DELETE FROM work_environment_refs;
         DELETE FROM work_environments;
         DELETE FROM desk_fts;
         DELETE FROM desk_payload_usage;
         DELETE FROM desk_fetched_cleanup;
         DELETE FROM desk_protected_erasure;
         DELETE FROM desk_held_cleanup;
         DELETE FROM desk_record_media_cleanup;
         DELETE FROM desk_erasure_works;
         DELETE FROM desk_erasure;
         DELETE FROM work_authoring_commands;
         DELETE FROM works;
         DELETE FROM work_payload_usage;
         DELETE FROM page_permission_grants;
         DELETE FROM page_permission_catalog;
         DELETE FROM popup_sites;
         DELETE FROM download_sites;
         DELETE FROM app_link_sites;
         DELETE FROM github_seen_comments;
         DELETE FROM github_outbox;
         DELETE FROM github_links;
         DELETE FROM github_account;
         DELETE FROM inbox_items;
         DELETE FROM task_activity;
         DELETE FROM task_activity_usage;
         DELETE FROM task_links;
         DELETE FROM areas;
         DELETE FROM project_receipts;
         DELETE FROM projects;
         DELETE FROM user_resource_receipts;
         DELETE FROM user_resources;
         DELETE FROM user_resource_usage;
         DELETE FROM userscripts;
         DELETE FROM userscript_catalog;
         DELETE FROM download_cleanup;
         DELETE FROM download_preferences;
         DELETE FROM downloads;
         DELETE FROM blocker_statistics;
         DELETE FROM time_spent;
         DELETE FROM time_batch_receipts;
         DELETE FROM bookmarks;
         DELETE FROM chats;
         DELETE FROM search_queries;
         DELETE FROM history;
         DELETE FROM history_usage;
         DELETE FROM favicons;
         DELETE FROM page_favicons;
         DELETE FROM site_zoom;
         DELETE FROM settings;
         DELETE FROM items;
         DELETE FROM spaces;
         DELETE FROM focus;
         DELETE FROM sqlite_sequence WHERE name IN ('history', 'time_batch_receipts');",
    )?;
    tx.commit()?;
    conn.execute_batch(
        "PRAGMA wal_checkpoint(TRUNCATE);
         VACUUM;
         PRAGMA journal_mode=DELETE;",
    )
}

fn remove_file_if_present(path: &Path) -> rusqlite::Result<()> {
    match std::fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(rusqlite::Error::ToSqlConversionFailure(Box::new(error))),
    }
}

#[cfg(unix)]
fn sync_directory(path: &Path) -> std::io::Result<()> {
    let metadata = std::fs::symlink_metadata(path)?;
    if !metadata.is_dir() || metadata.file_type().is_symlink() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "store durability barrier target is not a direct directory",
        ));
    }
    std::fs::File::open(path)?.sync_all()
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::{params, Connection};

    const PROFILE_SCRUB_MARKER: &str = "zephiumscrubmarker97613";

    #[test]
    fn profile_erasure_inventory_and_purge_include_external_file_owners() {
        let temp = tempfile::tempdir().unwrap();
        let profile = ProfileId::from(71);
        for owner in ["media", "work-frames", "desk-pictures", "browser-cache"] {
            let dir = temp.path().join(owner).join(profile.to_string());
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("private-content"), b"private").unwrap();
        }
        let connections = temp.path().join("connections");
        std::fs::create_dir_all(&connections).unwrap();
        for suffix in ["json", "tools.json", "json.123", "tools.json.123"] {
            std::fs::write(
                connections.join(format!("profile-{profile}.{suffix}")),
                b"private config",
            )
            .unwrap();
        }
        assert!(profile_artifacts_exist(temp.path(), profile).unwrap());
        purge_profile_file(temp.path(), profile).unwrap();
        assert!(profile_artifacts_absent(temp.path(), profile).unwrap());
        assert_eq!(std::fs::read_dir(connections).unwrap().count(), 0);
    }

    #[test]
    fn prior_process_completion_remains_pending_until_external_reverification() {
        let temp = tempfile::tempdir().unwrap();
        let profile = ProfileId::from(72);
        let prior = ProfileId::from(73);
        let mut hub = Hub::open(temp.path().to_path_buf()).unwrap();
        hub.save(&SessionState::default()).unwrap();
        hub.meta.execute("INSERT INTO profile_deletion_journal(profile_id,authorized_at,native_erasure_verified,local_unlink_process) VALUES(?1,1,1,?2)", params![profile.to_string(),prior.to_string()]).unwrap();
        drop(hub);
        let mut reopened = Hub::open(temp.path().to_path_buf()).unwrap();
        assert_eq!(reopened.pending_profile_deletions().unwrap().len(), 1);
        assert_eq!(
            reopened.profile_deletion_journal_entries().unwrap().len(),
            1
        );
        assert!(reopened
            .finalize_profile_deletion_requiring_restart_confirmation(profile)
            .unwrap());
        assert!(reopened
            .profile_deletion_journal_entries()
            .unwrap()
            .is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn profile_erasure_refuses_aliased_owner_parents_without_touching_the_target() {
        let temp = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let profile = ProfileId::from(74);
        let target = outside.path().join(profile.to_string());
        std::fs::create_dir(&target).unwrap();
        std::fs::write(target.join("private"), b"must remain").unwrap();
        std::os::unix::fs::symlink(outside.path(), temp.path().join("media")).unwrap();
        assert!(profile_artifacts_exist(temp.path(), profile).is_err());
        assert!(purge_profile_file(temp.path(), profile).is_err());
        assert_eq!(
            std::fs::read(target.join("private")).unwrap(),
            b"must remain"
        );
    }

    #[test]
    fn profile_scrub_covers_every_current_user_data_and_authority_table() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("profile-test.sqlite");
        let mut conn = open_database(&path).unwrap();
        configure(&conn).unwrap();
        migrations::apply(&mut conn, migrations::PROFILE).unwrap();
        conn.execute_batch(
            "INSERT INTO spaces(id, name, position) VALUES ('space', 'Personal', 0);
             INSERT INTO items(
                 id, parent_id, space_id, section, position, kind, name, url, title, zoom
             ) VALUES (
                 'item', NULL, 'space', 'today', 0, 'tab', NULL,
                 'https://private.example/path', 'Private title', 1
             );
             INSERT INTO focus(id, active_space, active_item, splits)
             VALUES (1, 'space', 'item', 'private-layout');
             INSERT INTO favicons(origin, content_type, icon, fetched_at)
             VALUES ('https://history.example', 'image/png', X'01020304', 1);
             INSERT INTO settings(key, value) VALUES ('private-setting', 'private-value');
             INSERT INTO downloads(id,session,revision,terminal,payload) VALUES ('00000000000000000000000001','00000000000000000000000002',1,1,'{\"private\":\"download-history\"}');
             INSERT INTO download_preferences(id,payload) VALUES (1,'{\"directory\":\"/private/downloads\"}');",
        )
        .unwrap();
        conn.execute(
            "INSERT INTO history(url, title, visited_at) VALUES (?1, ?2, 1)",
            params![
                format!("https://history.example/{PROFILE_SCRUB_MARKER}"),
                PROFILE_SCRUB_MARKER
            ],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO page_favicons(page, icon, fetched_at) VALUES (?1, zeroblob(4096), 1)",
            [format!("https://history.example/{PROFILE_SCRUB_MARKER}")],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO site_zoom(site, percent, set_at) VALUES (?1, 125, 1)",
            [format!("{PROFILE_SCRUB_MARKER}.example")],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO userscripts(
                 id, revision, enabled, metadata_format, source, source_sha256_v1
             ) VALUES (?1, 1, 1, 1, ?2, ?3)",
            params![
                "00000000000000000000000001",
                "// ==UserScript==\n// @name Secret\n// @match https://private.example/*\n// ==/UserScript==\n",
                vec![7_u8; 32]
            ],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO page_permission_grants(
                 id, revision, origin, kind, decision
             ) VALUES (?1, 1, 'https://private.example', 'camera', 'allow')",
            ["00000000000000000000000002"],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO popup_sites(origin) VALUES ('https://private.example')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO download_sites(origin, allowed) VALUES ('https://private.example', 1)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO app_link_sites(origin, scheme) VALUES ('https://private.example', 'zoommtg')",
            [],
        )
        .unwrap();
        conn.execute("INSERT INTO works(id, schema_version, revision, status, objective, created_unix_ms, updated_unix_ms, lifecycle, objective_revision, context_revision, objective_author) VALUES ('00000000000000000000000001', 2, 1, 'draft', ?1, 1, 1, 'active', 1, 1, 'user')", [PROFILE_SCRUB_MARKER]).unwrap();
        conn.execute("INSERT INTO work_plans(work_id, revision, plan_id, author, basis_revision) VALUES ('00000000000000000000000001', 2, '00000000000000000000000002', 'user', 1)", []).unwrap();
        conn.execute("INSERT INTO work_executions(work_id, execution_id, plan_revision, owner_session, approved_unix_ms, expires_unix_ms, body) VALUES ('00000000000000000000000001', '00000000000000000000000003', 2, '00000000000000000000000004', 1, 2, ?1)", [PROFILE_SCRUB_MARKER]).unwrap();
        conn.execute("INSERT INTO work_commands(work_id, command_id, request_digest, body) VALUES ('00000000000000000000000001', '00000000000000000000000005', zeroblob(32), ?1)", [PROFILE_SCRUB_MARKER]).unwrap();
        conn.execute("INSERT INTO work_authoring_commands(command_id, request_digest, body) VALUES ('00000000000000000000000006', zeroblob(32), ?1)", [PROFILE_SCRUB_MARKER]).unwrap();
        // Environment rows have no objective FK; scrub them explicitly before
        // their accounting singleton, including selected state and replay IDs.
        conn.execute("INSERT INTO work_environments(id,space_id,revision,view_revision,body,view) VALUES ('00000000000000000000000007','00000000000000000000000008',1,1,?1,?1)", [PROFILE_SCRUB_MARKER]).unwrap();
        conn.execute("INSERT INTO automations(id,area,desk,revision,body,cursor_ms,baseline,digest) SELECT id,space_id,id,1,json_object('name',?1),0,?1,zeroblob(32) FROM work_environments", [PROFILE_SCRUB_MARKER]).unwrap();
        conn.execute("INSERT INTO automation_runs(id,automation,status,body) SELECT id,id,'done',json_object('summary',?1) FROM automations", [PROFILE_SCRUB_MARKER]).unwrap();
        conn.execute("INSERT INTO automation_versions(automation,version,text) SELECT id,1,?1 FROM automations", [PROFILE_SCRUB_MARKER]).unwrap();
        conn.execute("INSERT INTO work_environment_selection(space_id,environment_id) VALUES ('00000000000000000000000008','00000000000000000000000007')", []).unwrap();
        conn.execute("INSERT INTO work_environment_checkpoints(environment_id,expected_revision,digest,applied_revision) VALUES ('00000000000000000000000007',1,zeroblob(32),2)", []).unwrap();
        conn.execute("INSERT INTO work_environment_commands(command_id,digest,environment_id,revision,view_revision) VALUES ('00000000000000000000000009',zeroblob(32),'00000000000000000000000007',1,1)", []).unwrap();
        conn.execute("INSERT INTO work_environment_refs(environment_id,kind,target) VALUES ('00000000000000000000000007','objective','00000000000000000000000001')", []).unwrap();
        conn.execute(
            "INSERT INTO desk_agent_commands(command_id,environment_id,work_id,digest,context)
             VALUES ('0000000000000000000000000E','00000000000000000000000007','00000000000000000000000001',zeroblob(32),?1)",
            [PROFILE_SCRUB_MARKER],
        ).unwrap();
        conn.execute(
            "INSERT INTO desk_agent_starts VALUES (
                '0000000000000000000000000E','0000000000000000000000000F','00000000000000000000000008',
                '00000000000000000000000007','00000000000000000000000001','00000000000000000000000004',
                'pending',NULL,NULL)",
            [],
        ).unwrap();
        conn.execute(
            "INSERT INTO work_human_waits VALUES (
                '00000000000000000000000001','00000000000000000000000003','0000000000000000000000000G',1800000)",
            [],
        ).unwrap();
        conn.execute("INSERT INTO desk_searches(id,environment_id,text,kind,engine,asked_ms,body) VALUES ('00000000000000a1','00000000000000000000000007',?1,'other','duckduckgo',1,'{\"v\":1}')", [PROFILE_SCRUB_MARKER]).unwrap();
        conn.execute("INSERT INTO desk_pages(id,environment_id,search_id,url,title,host,opened_ms) VALUES ('0000000000000000000000000B','00000000000000000000000007','00000000000000a1','https://private.example/',?1,'private.example',1)", [PROFILE_SCRUB_MARKER]).unwrap();
        conn.execute("INSERT INTO desk_threads VALUES ('0000000000000000000000000H','00000000000000000000000007',?1,1,1)",[PROFILE_SCRUB_MARKER]).unwrap();
        conn.execute("INSERT INTO desk_moments VALUES ('00000000000000a1','00000000000000000000000007','0000000000000000000000000H',1,NULL,'00000000000000a1',NULL)",[]).unwrap();
        conn.execute(
            "INSERT INTO moment_contacts VALUES ('00000000000000a1',?1,0)",
            [PROFILE_SCRUB_MARKER],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO page_frames VALUES ('0000000000000000000000000B',?1,CAST(?1 AS BLOB),1,1)",
            [PROFILE_SCRUB_MARKER],
        )
        .unwrap();
        conn.execute("INSERT INTO desk_pictures(environment_id,name,node,mime,bytes,seen_ms) VALUES ('00000000000000000000000007','0123456789abcdef0123456789abcdef',?1,'image/png',1,1)", [PROFILE_SCRUB_MARKER]).unwrap();
        conn.execute(
            "INSERT INTO desk_fts(environment,text) VALUES ('00000000000000000000000007',?1)",
            [PROFILE_SCRUB_MARKER],
        )
        .unwrap();
        conn.execute("INSERT INTO desk_erasure(environment_id,recorded_ms,files_done,works_done) VALUES ('0000000000000000000000000C',1,0,0)", []).unwrap();
        conn.execute("INSERT INTO desk_erasure_works(environment_id,work_id) VALUES ('0000000000000000000000000C','0000000000000000000000000D')", []).unwrap();
        conn.execute("INSERT INTO work_memories(id,text,kind,work,execution,created_ms) VALUES ('0000000000000000000000000A',?1,'fact','00000000000000000000000001',NULL,1)", [PROFILE_SCRUB_MARKER]).unwrap();
        conn.execute("INSERT INTO work_context_consent(work,source,allowed) VALUES ('00000000000000000000000001','history',1)", []).unwrap();
        let body = serde_json::to_string(&zephium_core::resources::ResourceDraft {
            title: PROFILE_SCRUB_MARKER.into(),
            pinned: false,
            related: vec![],
            content: zephium_core::resources::ResourceContent::Task {
                details: Default::default(),
                description: PROFILE_SCRUB_MARKER.into(),
                completed: false,
                due_date: None,
                due_time: None,
                status: zephium_core::resources::TaskState::Ready,
                owner: zephium_core::resources::TaskOwner::You,
                area: Some(1.into()),
                project: None,
                agent: None,
                repeat: None,
                reminders: vec![],
                next_action: None,
                origin: zephium_core::resources::TaskOrigin::You,
                context: None,
                sort_key: None,
                work: None,
            },
        })
        .unwrap();
        conn.execute("INSERT INTO user_resources(id,kind,revision,title,pinned,trashed,created_at,updated_at,body,search_text,completed) VALUES('00000000000000000000000001','task',1,?1,0,0,1,1,?2,?1,0)",params![PROFILE_SCRUB_MARKER,body]).unwrap();
        conn.execute("INSERT INTO user_resource_receipts(request_id,digest,resource_id,revision,retained) VALUES(?1,?2,'00000000000000000000000001',1,1)",params![PROFILE_SCRUB_MARKER,vec![1_u8;32]]).unwrap();
        conn.execute_batch(
            "INSERT INTO desk_fetched_cleanup VALUES ('00000000000000000000000001','0000000000000000000000000C');
             INSERT INTO desk_held_cleanup VALUES (CAST('0000000000000000000000000C' AS BLOB),0);
             INSERT INTO desk_protected_erasure VALUES ('0000000000000000000000000C','0000000000000000000000000D');
             INSERT INTO desk_record_media_cleanup VALUES ('0000000000000000000000000D',1);",
        )
        .unwrap();
        conn.execute("INSERT INTO projects(id,title,revision,deleted) VALUES('00000000000000000000000002',?1,1,0)",[PROFILE_SCRUB_MARKER]).unwrap();
        conn.execute("INSERT INTO project_receipts(request_id,digest,project_id,retained) VALUES(?1,?2,'00000000000000000000000002',1)",params![PROFILE_SCRUB_MARKER,vec![2_u8;32]]).unwrap();
        conn.execute(
            "INSERT INTO bookmarks(parent_id,position,title,url,added_at) VALUES(NULL,0,?1,'https://scrub.example/',1)",
            [PROFILE_SCRUB_MARKER],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO chats(id,space,title,updated_ms,body) VALUES('scrub-chat','scrub-space',?1,1,?1)",
            [PROFILE_SCRUB_MARKER],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO blocker_statistics VALUES(1,?1)",
            [r#"{"day":700000,"days":[0,0,0,0,0,0,12]}"#],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO time_spent(hour,place,spent_ms,opens) VALUES(1,'scrub.example',1000,1)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO time_batch_receipts(batch_id,digest) VALUES(?1,?2)",
            params![vec![0xaa_u8; 16], vec![0xbb_u8; 32]],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO agent_folder_trust(folder,trusted_at) VALUES(?1,'yesterday')",
            [PROFILE_SCRUB_MARKER],
        )
        .unwrap();
        conn.execute_batch(
            "INSERT INTO areas VALUES ('00000000000000000000000001',1,'{}',1);
             INSERT INTO task_activity(task,at_ms,actor,kind,body) VALUES ('00000000000000000000000001',1,'you','comment','{}');
             INSERT INTO task_links(task,id,kind,target,created_ms) VALUES ('00000000000000000000000001','00000000000000000000000009','github','https://github.com/x/y/issues/1',1);
             INSERT INTO github_links(id,task,kind,owner,repo,number) VALUES ('00000000000000000000000009','00000000000000000000000001','issue','x','y',1);
             INSERT INTO github_seen_comments(task,node) VALUES ('00000000000000000000000001','private-node');
             INSERT INTO github_outbox(link,field,value,queued_ms,next_ms) VALUES ('00000000000000000000000009','comment','private',1,1);
             UPDATE github_account SET login='private',state='connected';
             INSERT INTO inbox_items(id,kind,revision,body,state,created_ms) VALUES ('00000000000000000000000004','result',1,'{}','open',1);"
        ).unwrap();
        drop(conn);

        scrub_profile_database(&path).unwrap();

        let conn = Connection::open(&path).unwrap();
        let actual_tables = conn
            .prepare(
                "SELECT name
                 FROM sqlite_schema
                 WHERE type = 'table'
                 ORDER BY name",
            )
            .unwrap()
            .query_map([], |row| row.get::<_, String>(0))
            .unwrap()
            .collect::<rusqlite::Result<Vec<_>>>()
            .unwrap();
        let expected_tables = [
            "agent_acp_agents",
            "agent_folder_trust",
            "agent_links",
            "agent_pairs",
            "agent_session_items",
            "agent_sessions",
            "app_link_sites",
            "areas",
            "automation_runs",
            "automation_versions",
            "automations",
            "blocker_statistics",
            "bookmarks",
            "chats",
            "desk_agent_commands",
            "desk_agent_starts",
            "desk_erasure",
            "desk_erasure_works",
            "desk_fetched_cleanup",
            "desk_fts",
            "desk_fts_config",
            "desk_fts_content",
            "desk_fts_data",
            "desk_fts_docsize",
            "desk_fts_idx",
            "desk_held_cleanup",
            "desk_moments",
            "desk_pages",
            "desk_payload_usage",
            "desk_pictures",
            "desk_protected_erasure",
            "desk_record_media_cleanup",
            "desk_searches",
            "desk_threads",
            "download_cleanup",
            "download_preferences",
            "download_sites",
            "downloads",
            "favicons",
            "focus",
            "github_account",
            "github_links",
            "github_outbox",
            "github_seen_comments",
            "history",
            "history_fts",
            "history_fts_config",
            "history_fts_data",
            "history_fts_docsize",
            "history_fts_idx",
            "history_usage",
            "inbox_items",
            "items",
            "kept_pages",
            "map_glance",
            "map_picture",
            "map_robots",
            "map_site",
            "moment_contacts",
            "page_favicons",
            "page_frame_usage",
            "page_frames",
            "page_permission_catalog",
            "page_permission_grants",
            "page_words",
            "page_words_fts",
            "page_words_fts_config",
            "page_words_fts_data",
            "page_words_fts_docsize",
            "page_words_fts_idx",
            "popup_sites",
            "project_receipts",
            "projects",
            "resource_titles_fts",
            "resource_titles_fts_config",
            "resource_titles_fts_data",
            "resource_titles_fts_docsize",
            "resource_titles_fts_idx",
            "search_queries",
            "settings",
            "site_zoom",
            "spaces",
            "sqlite_sequence",
            "tab_preview",
            "task_activity",
            "task_activity_usage",
            "task_links",
            "time_batch_receipts",
            "time_spent",
            "user_resource_receipts",
            "user_resource_usage",
            "user_resources",
            "userscript_catalog",
            "userscripts",
            "visit_searches",
            "work_authoring_commands",
            "work_commands",
            "work_context_consent",
            "work_environment_checkpoints",
            "work_environment_commands",
            "work_environment_refs",
            "work_environment_selection",
            "work_environments",
            "work_events",
            "work_executions",
            "work_human_waits",
            "work_memories",
            "work_memories_fts",
            "work_memories_fts_config",
            "work_memories_fts_data",
            "work_memories_fts_docsize",
            "work_memories_fts_idx",
            "work_payload_usage",
            "work_plan_nodes",
            "work_plans",
            "work_questions",
            "works",
        ];
        assert_eq!(
            actual_tables,
            expected_tables.map(str::to_owned),
            "a PROFILE migration changed the scrub-owned table inventory"
        );

        for table in [
            "areas",
            "automations",
            "automation_runs",
            "automation_versions",
            "task_activity",
            "task_activity_usage",
            "task_links",
            "inbox_items",
            "github_links",
            "github_outbox",
            "github_seen_comments",
            "github_account",
            "agent_folder_trust",
            "blocker_statistics",
            "time_spent",
            "time_batch_receipts",
            "bookmarks",
            "kept_pages",
            "page_words",
            "visit_searches",
            "chats",
            "download_cleanup",
            "download_preferences",
            "downloads",
            "search_queries",
            "project_receipts",
            "projects",
            "user_resource_receipts",
            "user_resources",
            "user_resource_usage",
            "spaces",
            "items",
            "focus",
            "history",
            "history_usage",
            "favicons",
            "page_favicons",
            "site_zoom",
            "settings",
            "userscript_catalog",
            "userscripts",
            "page_permission_catalog",
            "page_permission_grants",
            "popup_sites",
            "download_sites",
            "app_link_sites",
            "works",
            "work_payload_usage",
            "work_plans",
            "work_plan_nodes",
            "work_questions",
            "work_events",
            "work_executions",
            "work_human_waits",
            "work_authoring_commands",
            "work_commands",
            "work_environment_checkpoints",
            "work_environment_commands",
            "work_environment_selection",
            "work_environments",
            "work_environment_refs",
            "desk_agent_commands",
            "desk_agent_starts",
            "desk_searches",
            "desk_pages",
            "desk_threads",
            "desk_moments",
            "moment_contacts",
            "page_frames",
            "page_frame_usage",
            "desk_pictures",
            "desk_fts",
            "desk_payload_usage",
            "map_glance",
            "map_robots",
            "map_site",
            "map_picture",
            "tab_preview",
            "desk_erasure",
            "desk_erasure_works",
            "desk_fetched_cleanup",
            "desk_held_cleanup",
            "desk_protected_erasure",
            "desk_record_media_cleanup",
            "work_memories",
            "work_context_consent",
        ] {
            let count: i64 = conn
                .query_row(&format!("SELECT count(*) FROM {table}"), [], |row| {
                    row.get(0)
                })
                .unwrap();
            assert_eq!(count, 0, "profile scrub retained rows in {table}");
        }
        let retained_fts_terms: i64 = conn
            .query_row(
                "SELECT count(*) FROM history_fts WHERE history_fts MATCH ?1",
                [PROFILE_SCRUB_MARKER],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(retained_fts_terms, 0, "profile scrub retained FTS terms");
        let retained_memory_terms: i64 = conn
            .query_row(
                "SELECT count(*) FROM work_memories_fts WHERE work_memories_fts MATCH ?1",
                [PROFILE_SCRUB_MARKER],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(
            retained_memory_terms, 0,
            "profile scrub retained memory terms"
        );
        let retained_desk_terms: i64 = conn
            .query_row(
                "SELECT count(*) FROM desk_fts WHERE desk_fts MATCH ?1",
                [PROFILE_SCRUB_MARKER],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(retained_desk_terms, 0, "profile scrub retained desk terms");
        let history_sequence: i64 = conn
            .query_row(
                "SELECT count(*) FROM sqlite_sequence WHERE name = 'history'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(history_sequence, 0);
        drop(conn);

        for database_file in database_files(&path) {
            if database_file.try_exists().unwrap() {
                let bytes = std::fs::read(&database_file).unwrap();
                assert!(
                    !bytes
                        .windows(PROFILE_SCRUB_MARKER.len())
                        .any(|window| window == PROFILE_SCRUB_MARKER.as_bytes()),
                    "profile scrub retained marker bytes in {}",
                    database_file.display()
                );
            }
        }
    }

    fn database_files(path: &Path) -> [PathBuf; 3] {
        let mut wal = path.as_os_str().to_owned();
        wal.push("-wal");
        let mut shm = path.as_os_str().to_owned();
        shm.push("-shm");
        [path.to_path_buf(), PathBuf::from(wal), PathBuf::from(shm)]
    }
}
