//! Bounded profile recovery, independent of the Downloads UI and its pagination.
use super::*;

const RECOVERY_PAGE: u32 = 50;

#[derive(Default)]
pub(super) struct Recovery {
    initialized: HashSet<ProfileId>,
    queue: VecDeque<ProfileId>,
    queued: HashSet<ProfileId>,
    active: Option<ProfileId>,
    after: Option<DownloadId>,
    next: Option<DownloadId>,
    acknowledgements: usize,
    rescan: HashSet<ProfileId>,
    retiring: HashSet<ProfileId>,
    private_profiles: HashSet<ProfileId>,
    shutdown_started: Option<Instant>,
    // Private stages, plus only the durable transfers settling at
    // quit. Never scan an entire download history in the shutdown budget.
    receipts: HashMap<DownloadId, (ProfileId, DownloadRecord)>,
    pub errors: HashMap<ProfileId, DownloadError>,
}

impl Recovery {
    fn remember_private(&mut self, profile: ProfileId, record: &DownloadRecord) {
        self.private_profiles.insert(profile);
        self.initialized.insert(profile);
        self.remember_stage(profile, record);
    }

    pub(super) fn has_receipts(&self) -> bool {
        !self.receipts.is_empty()
    }

    fn shutdown_profiles(&mut self, work: usize, active: bool) -> HashSet<ProfileId> {
        if self.shutdown_started.is_some() || work != 0 || active {
            return HashSet::new();
        }
        self.shutdown_started = Some(Instant::now());
        self.receipts.values().map(|(owner, _)| *owner).collect()
    }

    fn retiring_at_shutdown(&self, profile: ProfileId) -> bool {
        self.shutdown_started.is_some() && self.retiring.contains(&profile)
    }

    pub(super) fn failure_reason(&self) -> String {
        let cause = self
            .receipts
            .values()
            .find_map(|(profile, _)| self.errors.get(profile));
        match cause {
            Some(DownloadError::FileBusy) => "staging busy or not empty",
            Some(DownloadError::Permission) => "staging permission denied",
            Some(DownloadError::ChangedFile | DownloadError::Invalid) => "staging identity",
            Some(DownloadError::Storage) => "staging acknowledgement",
            Some(DownloadError::Unavailable) => "staging worker unavailable",
            Some(DownloadError::MissingFile) => "staging disappeared during removal",
            Some(DownloadError::DiskFull) => "staging disk full",
            Some(DownloadError::FileTooLarge) => "staging file too large",
            Some(error) => return format!("staging {error:?}").to_ascii_lowercase(),
            None => "staging receipt outstanding",
        }
        .to_owned()
    }

    pub(super) fn remember_stage(&mut self, profile: ProfileId, record: &DownloadRecord) {
        if record.staging.is_some() && record.staging_identity.is_some() {
            self.receipts.insert(record.id, (profile, record.clone()));
        } else if let Some((_, receipt)) = self.receipts.get_mut(&record.id) {
            // Publication clears the UI record's staging fields, never the
            // independent ownership receipt before a cleanup acknowledgement.
            receipt.state = record.state;
            receipt.writer_released = record.writer_released;
        }
    }
    fn receipt_page(&self, profile: ProfileId) -> Vec<DownloadRecord> {
        let mut records: Vec<_> = self
            .receipts
            .values()
            .filter(|(owner, record)| {
                *owner == profile
                    && record.state.terminal()
                    && (self.shutdown_started.is_none() || record.writer_released)
                    && self.after.is_none_or(|after| record.id > after)
            })
            .map(|(_, record)| record.clone())
            .collect();
        records.sort_by_key(|record| record.id);
        records.truncate(RECOVERY_PAGE as usize);
        records
    }
    fn matches_receipt(&self, profile: ProfileId, id: DownloadId, expected: &FileIdentity) -> bool {
        self.receipts.get(&id).is_some_and(|(owner, record)| {
            *owner == profile && record.staging_identity.as_ref() == Some(expected)
        })
    }

    fn release_receipt(
        &mut self,
        profile: ProfileId,
        id: DownloadId,
        expected: &FileIdentity,
    ) -> bool {
        let matches = self.matches_receipt(profile, id, expected);
        if matches {
            self.receipts.remove(&id);
        }
        matches
    }
}

impl Downloads {
    fn can_recover(&self, profile: ProfileId) -> bool {
        let state = self.recovery.borrow();
        if self.stopping.get() {
            return state.retiring_at_shutdown(profile);
        }
        !self.retired.borrow().contains(&profile) || state.retiring.contains(&profile)
    }

    pub(super) fn private_cleanup_capacity(&self, partition: Partition) -> bool {
        !matches!(partition, Partition::Ephemeral(_))
            || self.recovery.borrow().receipts.len()
                + self
                    .active
                    .borrow()
                    .values()
                    .filter(|transfer| {
                        matches!(transfer.partition, Partition::Ephemeral(_))
                            && transfer.record.staging.is_none()
                    })
                    .count()
                < RECENT_LIMIT
    }

    pub(super) fn remember_volatile_cleanup(&self, profile: ProfileId, record: &DownloadRecord) {
        self.recovery.borrow_mut().remember_private(profile, record);
    }

    pub(super) fn begin_shutdown_recovery(self: &Rc<Self>) {
        let profiles = self
            .recovery
            .borrow_mut()
            .shutdown_profiles(self.work.get(), !self.active.borrow().is_empty());
        for profile in profiles {
            self.begin_retirement_recovery(profile);
        }
    }

    pub(super) fn begin_retirement_recovery(self: &Rc<Self>, profile: ProfileId) {
        // Private profiles never enter the durable registry. They only drain
        // their in-memory native transfers and filesystem work.
        if self.recovery.borrow().initialized.contains(&profile) {
            self.recovery.borrow_mut().retiring.insert(profile);
            self.schedule_recovery(profile);
        }
    }

    pub(super) fn recovery_busy(&self, profile: Option<ProfileId>) -> bool {
        let state = self.recovery.borrow();
        if let Some(profile) = profile {
            state.active == Some(profile) || state.queued.contains(&profile)
        } else {
            state.active.is_some() || !state.queue.is_empty()
        }
    }

    pub(super) fn finish_retirement_recovery(&self, profile: Option<ProfileId>) -> bool {
        let mut state = self.recovery.borrow_mut();
        let Some(profile) = profile else {
            return !state.has_receipts();
        };
        state.retiring.remove(&profile);
        let clean = !state.errors.contains_key(&profile)
            && !state.receipts.values().any(|(owner, _)| *owner == profile);
        if clean {
            state.initialized.remove(&profile);
            state.private_profiles.remove(&profile);
        }
        clean
    }

    pub(super) fn cleanup_status(&self, profile: ProfileId) -> DownloadCleanup {
        DownloadCleanup {
            running: self.recovery_busy(Some(profile)),
            error: self.recovery.borrow().errors.get(&profile).copied().or(self
                .failure
                .get()
                .is_some()
                .then_some(DownloadError::Storage)),
        }
    }

    pub(super) fn initialize_recovery(self: &Rc<Self>) {
        self.work.set(self.work.get() + 1);
        let sender = self.sender.clone();
        if !self
            .store
            .download_recovery_profiles(Box::new(move |reply| {
                let _ = sender.send(Message::RecoveryProfiles(reply));
            }))
        {
            let _ = self
                .sender
                .send(Message::RecoveryProfiles(DownloadStoreReply::Error(
                    DownloadError::Storage,
                )));
        }
        self.ensure_timer();
    }

    pub(super) fn ensure_recovery(self: &Rc<Self>, partition: Partition) {
        if volatile_history(partition) {
            let mut state = self.recovery.borrow_mut();
            state.initialized.insert(partition.profile());
            state.private_profiles.insert(partition.profile());
            return;
        }
        if self
            .recovery
            .borrow_mut()
            .initialized
            .insert(partition.profile())
        {
            if self.retired.borrow().contains(&partition.profile())
                && self
                    .waiters
                    .borrow()
                    .iter()
                    .any(|(profile, _)| *profile == Some(partition.profile()))
            {
                self.recovery
                    .borrow_mut()
                    .retiring
                    .insert(partition.profile());
            }
            self.schedule_recovery(partition.profile());
        }
    }

    pub(super) fn schedule_recovery(self: &Rc<Self>, profile: ProfileId) {
        if !self.can_recover(profile) {
            return;
        }
        {
            let mut state = self.recovery.borrow_mut();
            if state.active == Some(profile) {
                state.rescan.insert(profile);
                return;
            }
            if state.queued.insert(profile) {
                state.queue.push_back(profile);
            }
        }
        self.next_recovery_profile();
        self.ensure_timer();
    }

    fn next_recovery_profile(self: &Rc<Self>) {
        if self.recovery.borrow().active.is_some() {
            return;
        }
        let profile = {
            let mut state = self.recovery.borrow_mut();
            let mut profile = None;
            while let Some(candidate) = state.queue.pop_front() {
                state.queued.remove(&candidate);
                if (!self.stopping.get() || state.retiring_at_shutdown(candidate))
                    && (!self.retired.borrow().contains(&candidate)
                        || state.retiring.contains(&candidate))
                {
                    profile = Some(candidate);
                    break;
                }
            }
            state.active = profile;
            state.after = None;
            state.next = None;
            if let Some(profile) = profile {
                state.errors.remove(&profile);
            }
            profile
        };
        if let Some(profile) = profile {
            self.read_recovery_page(profile);
        }
    }

    fn read_recovery_page(self: &Rc<Self>, profile: ProfileId) {
        if self.stopping.get() {
            let records = self.recovery.borrow().receipt_page(profile);
            self.recovery_page(profile, DownloadStoreReply::Page(records));
            return;
        }
        if self.recovery.borrow().private_profiles.contains(&profile) {
            let records = self.recovery.borrow().receipt_page(profile);
            self.work.set(self.work.get() + 1);
            let _ = self.sender.send(Message::RecoveryPage(
                profile,
                DownloadStoreReply::Page(records),
            ));
            return;
        }

        let active = self
            .active
            .borrow()
            .iter()
            .filter(|(_, transfer)| transfer.partition.profile() == profile)
            .map(|(id, _)| *id)
            .collect();
        let after = self.recovery.borrow().after;
        self.work.set(self.work.get() + 1);
        let sender = self.sender.clone();
        if !self.store.download_call(
            profile,
            DownloadStoreCall::RecoveryPage {
                after,
                limit: RECOVERY_PAGE,
                session: self.session,
                active,
            },
            Box::new(move |reply| {
                let _ = sender.send(Message::RecoveryPage(profile, reply));
            }),
        ) {
            let _ = self.sender.send(Message::RecoveryPage(
                profile,
                DownloadStoreReply::Error(DownloadError::Storage),
            ));
        }
    }

    pub(super) fn recovery_profiles(self: &Rc<Self>, reply: DownloadStoreReply) {
        if let DownloadStoreReply::Profiles(profiles) = reply {
            for profile in profiles {
                self.ensure_recovery(Partition::Persistent(profile));
            }
        } else {
            self.record_failure("recovery profile list");
        }
    }

    pub(super) fn recovery_page(self: &Rc<Self>, profile: ProfileId, reply: DownloadStoreReply) {
        if !self.can_recover(profile) {
            self.finish_recovery_page(profile, None);
            return;
        }
        let DownloadStoreReply::Page(records) = reply else {
            self.recovery
                .borrow_mut()
                .errors
                .insert(profile, DownloadError::Storage);
            self.finish_recovery_page(profile, None);
            return;
        };
        let next = (records.len() == RECOVERY_PAGE as usize)
            .then(|| records.last().map(|record| record.id))
            .flatten();
        if records.is_empty() {
            self.finish_recovery_page(profile, None);
            return;
        }
        self.work.set(self.work.get() + 1);
        let sender = self.sender.clone();
        #[cfg(windows)]
        let retry_until = self
            .recovery
            .borrow()
            .shutdown_started
            .map(|start| start + Duration::from_millis(300));
        if std::thread::Builder::new()
            .name("zephium-download-recovery".into())
            .spawn(move || {
                let mut cleaned = Vec::new();
                let mut failure = None;
                for record in records {
                    #[cfg(windows)]
                    let result = recover_windows_stage(&record, retry_until);
                    #[cfg(target_os = "macos")]
                    let result = super::super::download_files::recover_staging(&record);
                    match result {
                        Ok(()) => {
                            if let Some(identity) = record.staging_identity {
                                cleaned.push((record.id, identity));
                            }
                        }
                        Err(error) => {
                            failure.get_or_insert(error);
                        }
                    }
                }
                let _ = sender.send(Message::Recovered(profile, cleaned, next, failure));
            })
            .is_err()
        {
            self.work.set(self.work.get() - 1);
            self.recovery
                .borrow_mut()
                .errors
                .insert(profile, DownloadError::Unavailable);
            self.finish_recovery_page(profile, None);
        }
    }

    pub(super) fn recovered(
        self: &Rc<Self>,
        profile: ProfileId,
        records: Vec<(DownloadId, FileIdentity)>,
        next: Option<DownloadId>,
        error: Option<DownloadError>,
    ) {
        {
            let mut state = self.recovery.borrow_mut();
            state.next = next;
            state.acknowledgements = records.len();
            if let Some(error) = error {
                state.errors.insert(profile, error);
            }
        }
        if records.is_empty() {
            self.finish_recovery_page(profile, next);
            return;
        }
        for (id, expected) in records {
            self.work.set(self.work.get() + 1);
            if self.recovery.borrow().private_profiles.contains(&profile) {
                let matches = self
                    .recovery
                    .borrow()
                    .matches_receipt(profile, id, &expected);
                let reply = if matches {
                    DownloadStoreReply::Saved
                } else {
                    DownloadStoreReply::Error(DownloadError::ChangedFile)
                };
                let _ = self
                    .sender
                    .send(Message::RecoverySaved(profile, id, expected, reply));
                continue;
            }

            let sender = self.sender.clone();
            let identity = expected.clone();
            let unavailable = expected.clone();
            if !self.store.download_call(
                profile,
                DownloadStoreCall::ClearStaging { id, expected },
                Box::new(move |reply| {
                    let _ = sender.send(Message::RecoverySaved(profile, id, identity, reply));
                }),
            ) {
                let _ = self.sender.send(Message::RecoverySaved(
                    profile,
                    id,
                    unavailable,
                    DownloadStoreReply::Error(DownloadError::Storage),
                ));
            }
        }
    }

    pub(super) fn recovery_saved(
        self: &Rc<Self>,
        profile: ProfileId,
        id: DownloadId,
        expected: FileIdentity,
        reply: DownloadStoreReply,
    ) {
        if matches!(reply, DownloadStoreReply::Saved) {
            // A durable stage still belongs to us until ClearStaging commits.
            self.recovery
                .borrow_mut()
                .release_receipt(profile, id, &expected);
            for (_, record) in self
                .recent
                .borrow_mut()
                .iter_mut()
                .filter(|(owner, record)| owner.profile() == profile && record.id == id)
            {
                if record.staging_identity.as_ref() == Some(&expected) {
                    record.staging = None;
                    record.staging_identity = None;
                }
            }
        } else {
            self.recovery
                .borrow_mut()
                .errors
                .insert(profile, DownloadError::Storage);
        }
        let next = {
            let mut state = self.recovery.borrow_mut();
            state.acknowledgements -= 1;
            (state.acknowledgements == 0).then_some(state.next)
        };
        if let Some(next) = next {
            self.finish_recovery_page(profile, next);
        }
    }

    fn finish_recovery_page(self: &Rc<Self>, profile: ProfileId, next: Option<DownloadId>) {
        if next.is_some() && self.can_recover(profile) {
            self.recovery.borrow_mut().after = next;
            self.read_recovery_page(profile);
            return;
        }
        let allowed = self.can_recover(profile);
        {
            let mut state = self.recovery.borrow_mut();
            state.active = None;
            state.after = None;
            if state.rescan.remove(&profile) && allowed && state.queued.insert(profile) {
                state.queue.push_back(profile);
            }
        }
        self.changed(profile);
        self.next_recovery_profile();
    }
}

// A scanner may still have the payload open after the writer exits. Share
// one short retry budget across all profiles, rechecking ownership on each try.
#[cfg(windows)]
fn recover_windows_stage(
    record: &DownloadRecord,
    retry_until: Option<Instant>,
) -> Result<(), DownloadError> {
    use super::super::download_files::recover_staging;

    let mut result = recover_staging(record);
    if let Some(deadline) = retry_until {
        for delay in [20, 50, 100, 130] {
            if !matches!(
                result,
                Err(DownloadError::FileBusy | DownloadError::Permission)
            ) {
                break;
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                break;
            }
            std::thread::sleep(Duration::from_millis(delay).min(remaining));
            result = recover_staging(record);
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn quit_waits_for_both_the_writer_and_the_directory_lease_before_recovery() {
        let root = tempfile::tempdir().unwrap();
        let profile = ProfileId::from(1);
        for runtime_first in [false, true] {
            let mut recovery = Recovery::default();
            let mut record = receiving_record();
            let output = root.path().join("journal.txt");
            let destination = Destination::prepare(record.id, output.clone(), None).unwrap();
            let stage = destination.staging_path.clone();
            let identity = destination.staging_identity.clone();
            let writer = std::fs::File::create(destination.payload()).unwrap();
            record.staging = Some(stage.clone());
            record.staging_identity = Some(identity.clone());
            recovery.remember_private(profile, &record);

            // A terminal callback can precede both the cleanup worker and
            // the runtime's last close. A late completion must not publish.
            record.state =
                native_terminal_transition(DownloadState::Cancelling, true, runtime_first).unwrap();
            assert_eq!(record.state, DownloadState::Cancelled);
            record.writer_released = true;
            recovery.remember_private(profile, &record);
            assert!(recovery.shutdown_profiles(2, false).is_empty());
            if runtime_first {
                drop(writer);
                assert!(recovery.shutdown_profiles(1, false).is_empty());
                drop(destination);
            } else {
                drop(destination);
                #[cfg(windows)]
                assert!(stage.exists());
                assert!(recovery.shutdown_profiles(1, false).is_empty());
                drop(writer);
            }
            assert!(recovery.shutdown_profiles(0, true).is_empty());
            assert_eq!(
                recovery.shutdown_profiles(0, false),
                HashSet::from([profile])
            );
            let page = recovery.receipt_page(profile);
            assert_eq!(page.len(), 1);
            #[cfg(windows)]
            recover_windows_stage(&page[0], None).unwrap();
            #[cfg(target_os = "macos")]
            super::super::super::download_files::recover_staging(&page[0]).unwrap();
            assert!(!stage.exists() && !output.exists());
            assert!(recovery.release_receipt(profile, record.id, &identity));
            assert!(!recovery.has_receipts());
        }
    }

    #[test]
    fn quit_never_clears_an_unconfirmed_writer_or_another_profiles_receipt() {
        let profile = ProfileId::from(1);
        let mut recovery = Recovery::default();
        let mut interrupted = receiving_record();
        interrupted.state = DownloadState::Interrupted;
        recovery.remember_stage(profile, &interrupted);
        let mut cancelled = receiving_record();
        cancelled.state = DownloadState::Cancelled;
        cancelled.writer_released = true;
        recovery.remember_stage(profile, &cancelled);
        assert_eq!(
            recovery.shutdown_profiles(0, false),
            HashSet::from([profile])
        );
        let page = recovery.receipt_page(profile);
        assert_eq!(page.len(), 1);
        assert_eq!(page[0].id, cancelled.id);
        let identity = cancelled.staging_identity.as_ref().unwrap();
        assert!(!recovery.release_receipt(ProfileId::from(2), cancelled.id, identity));
        assert!(recovery.release_receipt(profile, cancelled.id, identity));
        assert!(recovery.has_receipts());
        assert!(recovery.receipt_page(profile).is_empty());
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn quit_checks_a_durable_stage_and_preserves_a_finished_download_on_retry() {
        use super::super::super::download_files::recover_staging;
        let root = tempfile::tempdir().unwrap();
        let profile = ProfileId::from(1);
        let mut recovery = Recovery::default();
        let mut record = receiving_record();
        let output = root.path().join("journal.txt");
        std::fs::write(&output, "finished").unwrap();
        let destination = Destination::prepare(record.id, output.clone(), None).unwrap();
        let stage = destination.staging_path.clone();
        let identity = destination.staging_identity.clone();
        std::fs::write(destination.payload(), "partial").unwrap();
        let extra = stage.join("unrelated");
        std::fs::write(&extra, "keep").unwrap();
        record.staging = Some(stage.clone());
        record.staging_identity = Some(identity.clone());
        record.destination = Some(output.clone());
        record.state = DownloadState::Cancelled;
        record.writer_released = true;
        recovery.remember_stage(profile, &record);
        assert!(recovery.shutdown_profiles(1, false).is_empty());
        drop(destination);
        assert_eq!(
            recovery.shutdown_profiles(0, false),
            HashSet::from([profile])
        );
        recovery.retiring.insert(profile);
        assert!(recovery.retiring_at_shutdown(profile));
        let page = recovery.receipt_page(profile);
        assert_eq!(page.len(), 1);
        assert_eq!(recover_staging(&page[0]), Err(DownloadError::FileBusy));
        assert!(recovery.has_receipts());
        assert_eq!(std::fs::read_to_string(&extra).unwrap(), "keep");
        std::fs::remove_file(extra).unwrap();

        // On restart the store returns the interrupted receipt. A second
        // crash between removal and acknowledgement must also be harmless.
        record.state = DownloadState::Interrupted;
        recover_staging(&record).unwrap();
        recover_staging(&record).unwrap();
        assert!(!stage.exists());
        assert!(recovery.release_receipt(profile, record.id, &identity));
        assert_eq!(std::fs::read_to_string(output).unwrap(), "finished");
    }

    fn receiving_record() -> DownloadRecord {
        DownloadRecord {
            id: DownloadId::generate(),
            session: DownloadId::generate(),
            revision: 1,
            created_at: 1,
            filename: "private.txt".into(),
            source: "https://example.com".into(),
            source_is_context: false,
            state: DownloadState::Receiving,
            received: 0,
            total: None,
            error: None,
            destination: None,
            staging: Some(std::env::temp_dir().join("owned-private-stage")),
            staging_identity: Some(FileIdentity {
                volume: 1,
                file: 2,
                file_high: 3,
                bytes: 0,
                modified: None,
            }),
            identity: None,
            writer: None,
            restart: None,
            writer_released: false,
            insecure: false,
        }
    }

    #[test]
    fn private_publication_retains_cleanup_until_exact_profile_receipt_is_acknowledged() {
        let profile = ProfileId::from(1);
        let mut state = Recovery::default();
        let mut record = receiving_record();
        let identity = record.staging_identity.clone().unwrap();
        state.remember_private(profile, &record);
        assert!(
            state.receipt_page(profile).is_empty(),
            "a live writer cannot be recovered"
        );
        record.state = DownloadState::Completed;
        record.writer_released = true;
        record.staging = None;
        record.staging_identity = None;
        state.remember_private(profile, &record);
        let page = state.receipt_page(profile);
        assert_eq!(page.len(), 1);
        assert!(
            page[0].staging.is_some(),
            "publication does not abandon cleanup"
        );
        assert!(page[0].writer_released);
        assert!(state.receipt_page(ProfileId::from(2)).is_empty());
        assert!(!state.release_receipt(ProfileId::from(2), record.id, &identity));
        let mut wrong = identity.clone();
        wrong.file_high ^= 1;
        assert!(!state.release_receipt(profile, record.id, &wrong));
        assert!(state.release_receipt(profile, record.id, &identity));
        assert!(state.receipts.is_empty());
    }
}
