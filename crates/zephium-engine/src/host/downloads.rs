//! Main-thread native download coordinator. Native operations own transport;
//! the Store owns durable metadata; bounded workers own blocking filesystem IO.

mod lifecycle;
#[cfg(target_os = "macos")]
#[path = "downloads/platform_macos.rs"]
mod platform;
#[cfg(target_os = "windows")]
#[path = "downloads/platform_windows.rs"]
mod platform;
mod recovery;
mod site;
mod ui;
#[cfg(target_os = "windows")]
pub(in crate::host) use platform::{cookie_header, take_string};
use platform::{Delegate, DialogLease, DirectoryPanel, Native, SavePanel, Source, Timer};
pub(in crate::host) use site::SiteAsk;

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::rc::Rc;
#[cfg(target_os = "macos")]
use std::rc::Weak;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use zephium_core::download_indicator::{IndicatorOutcome, IndicatorTracker};
use zephium_core::downloads::*;
use zephium_core::ids::{DownloadId, ProfileId};
use zephium_core::permissions::PageOrigin;
use zephium_core::ports::{engine::Partition, store::Store};

#[cfg(target_os = "macos")]
use super::download_files::verify_file;
use super::download_files::Destination;
use super::permits::EventPermit;
use crate::navigation_epoch::{NavigationActivity, NavigationEpochTracker};

type SharedStore = Arc<dyn Store + Send + Sync>;
type Notify = Arc<dyn Fn(ProfileId) + Send + Sync>;
type Watch = Box<dyn Fn(ProfileId)>;
struct DestinationReply(Option<Box<dyn FnOnce(Option<PathBuf>)>>);
impl DestinationReply {
    fn new(done: impl FnOnce(Option<PathBuf>) + 'static) -> Self {
        Self(Some(Box::new(done)))
    }
    fn finish(mut self, path: Option<PathBuf>) {
        if let Some(done) = self.0.take() {
            done(path);
        }
    }
}
impl Drop for DestinationReply {
    fn drop(&mut self) {
        if let Some(done) = self.0.take() {
            done(None);
        }
    }
}
type DrainCompletion = Box<dyn FnOnce(bool) + Send>;
type DrainWaiter = (Option<ProfileId>, DrainCompletion);
const MAX_UI_CALLS: usize = 4;
// Include detached cleanup/persistence work in new-transfer admission. Completed
// records can leave the active map before slow filesystem cleanup returns.
const MAX_BACKGROUND_WORK: usize = 32;
const RECENT_LIMIT: usize = 64;
/// How often moving transfers are sampled for progress.
const MOVING_TICK: std::time::Duration = std::time::Duration::from_millis(200);
/// How often transfers that only wait are looked at.
const WAITING_TICK: std::time::Duration = std::time::Duration::from_secs(1);
/// How long a cancel may wait for its native stop before the watchdog
/// settles it as cancelled.
const CANCEL_WATCHDOG: Duration = Duration::from_millis(1500);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DecisionPhase {
    Admission,
    NativePicker,
    PreparingDestination,
    PersistingDestination,
    ResumableInterruption,
    /// A download the person paused themselves.
    UserPaused,
    /// A finished download of a type that must be confirmed, waiting to be
    /// kept or deleted.
    KeepDecision,
    /// The site's question waits for the person under the address field.
    SitePermission,
}

#[derive(Clone, Copy)]
struct DecisionDeadline {
    phase: DecisionPhase,
    expires: Option<Instant>,
}
impl DecisionDeadline {
    fn new(phase: DecisionPhase, now: Instant) -> Self {
        let duration = match phase {
            // Filesystem calls can synchronously wait for native TCC/target
            // consent, just as a picker can wait for a person's choice.
            DecisionPhase::NativePicker | DecisionPhase::PreparingDestination => {
                Duration::from_secs(24 * 60 * 60)
            }
            DecisionPhase::Admission | DecisionPhase::PersistingDestination => {
                Duration::from_secs(30)
            }
            DecisionPhase::ResumableInterruption => Duration::from_secs(5 * 60),
            DecisionPhase::UserPaused => {
                return Self {
                    phase,
                    expires: None,
                };
            }
            DecisionPhase::KeepDecision => Duration::from_secs(60 * 60),
            DecisionPhase::SitePermission => zephium_core::permissions::DOWNLOAD_PERMISSION_TIMEOUT,
        };
        Self {
            phase,
            expires: Some(now + duration),
        }
    }
    fn waiting_for_picker(self, now: Instant) -> Self {
        if self.phase == DecisionPhase::NativePicker {
            self
        } else {
            Self::new(DecisionPhase::NativePicker, now)
        }
    }
    fn expired(self, now: Instant) -> bool {
        self.expires.is_some_and(|expires| now > expires)
    }
    fn pause_expired(self, now: Instant, source_available: bool) -> bool {
        self.expired(now) || !source_available
    }
    fn prepared(
        self,
        state: DownloadState,
        cancelling: bool,
        terminal: bool,
        now: Instant,
    ) -> Option<Self> {
        (self.phase == DecisionPhase::PreparingDestination
            && state == DownloadState::Pending
            && !cancelling
            && !terminal
            && !self.expired(now))
        .then(|| Self::new(DecisionPhase::PersistingDestination, now))
    }
}

/// One native, user-admitted initial navigation may download before its child
/// is presented. Dropping an unconsumed admission also retires its empty tab.
pub(in crate::host) struct InitialDownload {
    #[cfg(target_os = "macos")]
    pub window: objc2::rc::Retained<objc2_app_kit::NSWindow>,
    pub on_started: Option<Box<dyn FnOnce()>>,
}
impl Drop for InitialDownload {
    fn drop(&mut self) {
        if let Some(done) = self.on_started.take() {
            done();
        }
    }
}

struct Transfer {
    partition: Partition,
    record: DownloadRecord,
    native: Native,
    _delegate: Delegate,
    source: Option<Source>,
    destination_reply: Option<DestinationReply>,
    destination: Option<Destination>,
    panel: Option<SavePanel>,
    panel_lease: Option<DialogLease>,
    picker_preferences: Option<DownloadPreferences>,
    on_started: Option<Box<dyn FnOnce()>>,
    authorized: bool,
    cancelling: bool,
    /// When the cancel request began; the watchdog settles a cancel the
    /// native operation never reports back.
    cancelling_since: Option<Instant>,
    persisting_terminal: bool,
    /// The person was shown this file's type and chose to keep it.
    kept: bool,
    /// A pause the person asked for is in flight; the native stop that
    /// follows is theirs, not a failure.
    user_pausing: bool,
    /// The name an extension asked for, in place of the server's.
    #[cfg(target_os = "macos")]
    name: Option<String>,
    /// What WebKit gave back to continue a stopped download from where it
    /// was. Memory only: it names a partial file this run owns.
    #[cfg(target_os = "macos")]
    resume: Option<platform::Resume>,
    /// A continuing download will ask for its destination again.
    #[cfg(target_os = "macos")]
    resuming: bool,
    /// Waits for the person before it may choose its destination.
    site: Option<site::SiteHold>,
    /// Hands an eligible download to Prism in place of a native destination.
    prism: Option<site::PrismHand>,
    /// The person answered for this download on its card, which counts as
    /// their click.
    confirmed: bool,
    deadline: DecisionDeadline,
}

enum Message {
    Preferences(DownloadId, DownloadStoreReply),
    Prepared(DownloadId, Result<Destination, DownloadError>),
    Persisted(DownloadId, u32, DownloadStoreReply),
    Finalized(DownloadId, Result<(PathBuf, FileIdentity), DownloadError>),
    #[cfg(target_os = "macos")]
    Cancelled(DownloadId),
    Cleaned,
    #[cfg(target_os = "windows")]
    RuntimeExited(bool),
    RecoveryProfiles(DownloadStoreReply),
    RecoveryPage(ProfileId, DownloadStoreReply),
    Recovered(
        ProfileId,
        Vec<(DownloadId, FileIdentity)>,
        Option<DownloadId>,
        Option<DownloadError>,
    ),
    RecoverySaved(ProfileId, DownloadId, FileIdentity, DownloadStoreReply),
    Ui(u64, DownloadStoreReply),
    Verified(u64, PathBuf, Result<(), DownloadError>),
    DirectorySelected(
        UiCall,
        DownloadPreferences,
        Result<(String, String), DownloadError>,
    ),
}
struct UiCall {
    partition: Partition,
    call: DownloadCall,
    done: DownloadCompletion,
}

pub(crate) struct Downloads {
    session: DownloadId,
    store: SharedStore,
    notify: Notify,
    active: RefCell<HashMap<DownloadId, Transfer>>,
    recent: RefCell<VecDeque<(Partition, DownloadRecord)>>,
    forgotten: RefCell<VecDeque<(ProfileId, DownloadId)>>,
    preferences: RefCell<HashMap<ProfileId, DownloadPreferences>>,
    calls: RefCell<HashMap<u64, UiCall>>,
    next_call: Cell<u64>,
    sender: mpsc::Sender<Message>,
    receiver: RefCell<mpsc::Receiver<Message>>,
    timer: RefCell<Option<Timer>>,
    /// The running timer is the slow one: nothing is moving, only waiting.
    timer_slow: Cell<bool>,
    /// When the running timer fires; a sooner deadline replaces it.
    #[cfg(target_os = "windows")]
    timer_due: Cell<Option<Instant>>,
    stopping: Cell<bool>,
    retired: RefCell<HashSet<ProfileId>>,
    drained_profiles: RefCell<HashSet<ProfileId>>,
    waiters: RefCell<Vec<DrainWaiter>>,
    persistence_failed: Cell<bool>,
    recovery: RefCell<recovery::Recovery>,
    work: Cell<usize>,
    directory_panels: RefCell<HashMap<u64, (DirectoryPanel, DialogLease)>>,
    #[cfg(target_os = "windows")]
    retained_views: RefCell<Vec<super::ObservedView>>,
    /// Hears every change the shell hears, on this thread.
    watch: RefCell<Option<Watch>>,
    #[cfg(target_os = "macos")]
    extension_admission: Cell<bool>,
    /// What each profile keeps per site, true to allow and false to block.
    sites: RefCell<HashMap<ProfileId, HashMap<PageOrigin, bool>>>,
    prompts: RefCell<HashMap<u32, site::Prompt>>,
    next_prompt: Cell<u32>,
    /// Live state for the floating indicator; independent of durable history.
    indicator: RefCell<IndicatorTracker>,
}

impl Downloads {
    pub(crate) fn in_progress(&self) -> bool {
        self.active.try_borrow().map_or(true, |active| {
            active
                .values()
                .any(|transfer| !transfer.record.state.terminal())
        })
    }

    /// A transfer or destination decision still owns this profile. Retaining
    /// its view costs less than risking a stalled or revoked native operation.
    #[cfg(target_os = "windows")]
    pub(in crate::host) fn has_profile_activity(&self, profile: ProfileId) -> bool {
        self.active.try_borrow().map_or(true, |active| {
            active
                .values()
                .any(|transfer| transfer.partition.profile() == profile)
        }) || self.calls.try_borrow().map_or(true, |calls| {
            calls
                .values()
                .any(|call| call.partition.profile() == profile)
        })
    }
    /// Admitted macOS transfers keep their WKDownload without the page; only
    /// an unanswered destination decision still depends on it.
    #[cfg(target_os = "macos")]
    pub(in crate::host) fn has_pending_decision(&self, profile: ProfileId) -> bool {
        self.active.try_borrow().map_or(true, |active| {
            active
                .values()
                .any(|transfer| transfer.partition.profile() == profile && !transfer.authorized)
        }) || self.calls.try_borrow().map_or(true, |calls| {
            calls
                .values()
                .any(|call| call.partition.profile() == profile)
        })
    }
    fn changed(&self, profile: ProfileId) {
        (self.notify)(profile);
        if let Some(watch) = &*self.watch.borrow() {
            watch(profile);
        }
    }

    #[cfg(target_os = "macos")]
    pub(crate) fn set_watch(&self, watch: Watch) {
        *self.watch.borrow_mut() = Some(watch);
    }

    pub(crate) fn new(store: SharedStore, notify: Notify) -> Rc<Self> {
        let (sender, receiver) = mpsc::channel();
        let manager = Rc::new(Self {
            session: DownloadId::generate(),
            store,
            notify,
            active: RefCell::new(HashMap::new()),
            recent: RefCell::new(VecDeque::new()),
            forgotten: RefCell::new(VecDeque::new()),
            preferences: RefCell::new(HashMap::new()),
            calls: RefCell::new(HashMap::new()),
            next_call: Cell::new(1),
            sender,
            receiver: RefCell::new(receiver),
            timer: RefCell::new(None),
            timer_slow: Cell::new(false),
            #[cfg(target_os = "windows")]
            timer_due: Cell::new(None),
            stopping: Cell::new(false),
            retired: RefCell::new(HashSet::new()),
            drained_profiles: RefCell::new(HashSet::new()),
            waiters: RefCell::new(Vec::new()),
            persistence_failed: Cell::new(false),
            recovery: RefCell::default(),
            work: Cell::new(0),
            directory_panels: RefCell::new(HashMap::new()),
            #[cfg(target_os = "windows")]
            retained_views: RefCell::new(Vec::new()),
            watch: RefCell::new(None),
            #[cfg(target_os = "macos")]
            extension_admission: Cell::new(false),
            sites: RefCell::new(HashMap::new()),
            prompts: RefCell::new(HashMap::new()),
            next_prompt: Cell::new(1),
            indicator: RefCell::new(IndicatorTracker::new()),
        });
        manager.initialize_recovery();
        manager
    }

    fn prepare(self: &Rc<Self>, id: DownloadId, path: PathBuf, expected_directory: Option<String>) {
        {
            let mut active = self.active.borrow_mut();
            let Some(transfer) = active.get_mut(&id) else {
                return;
            };
            if transfer.cancelling || !transfer.source.as_ref().is_some_and(Source::live) {
                drop(active);
                self.cancel(id, None);
                return;
            }
            transfer.authorized = true;
            transfer.source = None;
            transfer.deadline =
                DecisionDeadline::new(DecisionPhase::PreparingDestination, Instant::now());
        }
        self.work.set(self.work.get() + 1);
        let sender = self.sender.clone();
        if std::thread::Builder::new()
            .name("zephium-download-destination".into())
            .spawn(move || {
                let result = Destination::prepare(id, path, expected_directory);
                let _ = sender.send(Message::Prepared(id, result));
            })
            .is_err()
        {
            self.work.set(self.work.get() - 1);
            self.cancel(id, Some(DownloadError::Unavailable));
        }
    }

    fn defer_destination(&self, id: DownloadId, preferences: DownloadPreferences) {
        let mut active = self.active.borrow_mut();
        let Some(transfer) = active.get_mut(&id) else {
            return;
        };
        let profile = transfer.partition.profile();
        transfer.picker_preferences = Some(preferences);
        transfer.deadline = transfer.deadline.waiting_for_picker(Instant::now());
        drop(active);
        self.indicator
            .borrow_mut()
            .waiting(profile, &id.to_string());
    }

    /// Foreground/capacity refusal remains visible without holding a native
    /// transfer or admitting filesystem work. The existing recent ring bounds
    /// page-triggered refusal records and both Updates/List project that ring.
    fn refused(
        &self,
        partition: Partition,
        navigation: &NavigationEpochTracker,
        error: DownloadError,
    ) {
        let Some((_, url)) = navigation.resident_document_snapshot() else {
            return;
        };
        let Some(record) = refused_download_record(self.session, &url, error) else {
            return;
        };
        let mut recent = self.recent.borrow_mut();
        recent.push_front((partition, record));
        recent.truncate(RECENT_LIMIT);
        drop(recent);
        self.changed(partition.profile());
    }

    fn persist(&self, id: DownloadId) {
        let entry = self
            .active
            .borrow()
            .get(&id)
            .map(|transfer| (transfer.partition, transfer.record.clone()));
        let Some((partition, record)) = entry else {
            return;
        };
        let revision = record.revision;
        self.work.set(self.work.get() + 1);
        if matches!(partition, Partition::Ephemeral(_)) {
            self.remember_volatile_cleanup(partition.profile(), &record);
            let _ = self
                .sender
                .send(Message::Persisted(id, revision, DownloadStoreReply::Saved));
            return;
        }
        let sender = self.sender.clone();
        if !self.store.download_call(
            partition.profile(),
            DownloadStoreCall::Save(Box::new(record)),
            Box::new(move |reply| {
                let _ = sender.send(Message::Persisted(id, revision, reply));
            }),
        ) {
            let _ = self.sender.send(Message::Persisted(
                id,
                revision,
                DownloadStoreReply::Error(DownloadError::Storage),
            ));
        }
    }

    fn native_finished(self: &Rc<Self>, id: DownloadId) {
        let transition = self.active.borrow().get(&id).and_then(|transfer| {
            native_terminal_transition(transfer.record.state, transfer.cancelling, true)
        });
        match transition {
            Some(DownloadState::Finalizing) => {}
            Some(state) => {
                self.terminal(
                    id,
                    state,
                    if state == DownloadState::Failed {
                        Some(DownloadError::Invalid)
                    } else {
                        None
                    },
                );
                return;
            }
            None => return,
        }

        let work = {
            let mut active = self.active.borrow_mut();
            let Some(transfer) = active.get_mut(&id) else {
                return;
            };
            if transfer.cancelling || transfer.record.state != DownloadState::Receiving {
                return;
            }
            if needs_confirmation(
                transfer.kept,
                &transfer.record.filename,
                transfer.record.insecure,
            ) {
                // Received in full, but not placed among the person's files
                // until they have been asked: its progress is complete.
                match transfer.record.total {
                    Some(total) if total > 0 => transfer.record.received = total,
                    _ if transfer.record.received > 0 => {
                        transfer.record.total = Some(transfer.record.received);
                    }
                    _ => {}
                }
                transfer.record.state = DownloadState::Held;
                // The native transfer is complete: nothing writes any more.
                transfer.record.writer_released = true;
                transfer.record.revision += 1;
                transfer.deadline =
                    DecisionDeadline::new(DecisionPhase::KeepDecision, Instant::now());
                let profile = transfer.partition.profile();
                drop(active);
                self.indicator.borrow_mut().held(profile, &id.to_string());
                self.persist(id);
                self.changed(profile);
                return;
            }
            transfer.record.state = DownloadState::Finalizing;
            transfer.record.revision += 1;
            transfer.destination.take().map(|destination| {
                (
                    destination,
                    transfer.record.source.clone(),
                    transfer.partition.profile(),
                    transfer.native.clone(),
                )
            })
        };
        let Some((destination, source, profile, native)) = work else {
            self.terminal(id, DownloadState::Failed, Some(DownloadError::Destination));
            return;
        };
        // Native getters can pump callbacks. Finalizing is set before this
        // call, so a reentrant completion cannot start another publication.
        let expected_bytes = match platform::completion_bytes(&native) {
            Ok(bytes) => bytes,
            Err(error) => {
                self.cleanup(destination);
                self.terminal(id, DownloadState::Failed, Some(error));
                return;
            }
        };
        self.changed(profile);
        self.work.set(self.work.get() + 1);
        let sender = self.sender.clone();
        if std::thread::Builder::new()
            .name("zephium-download-publish".into())
            .spawn(move || {
                let _ = sender.send(Message::Finalized(
                    id,
                    destination.finish(&source, expected_bytes),
                ));
            })
            .is_err()
        {
            self.work.set(self.work.get() - 1);
            self.terminal(id, DownloadState::Failed, Some(DownloadError::Unavailable));
        }
    }

    /// Reads progress straight from the native operation. Called from the
    /// BytesReceivedChanged callback so the first byte and every later chunk
    /// update the record and overlay without waiting for a sampling tick.
    #[cfg(target_os = "windows")]
    fn native_progress(&self, id: DownloadId) {
        let native = match self.active.borrow().get(&id) {
            Some(transfer)
                if !transfer.cancelling && transfer.record.state == DownloadState::Receiving =>
            {
                transfer.native.clone()
            }
            _ => return,
        };
        let Some((received, total)) = platform::progress(&native) else {
            return;
        };
        let now = Instant::now();
        let mut active = self.active.borrow_mut();
        let Some(transfer) = active.get_mut(&id) else {
            return;
        };
        if transfer.cancelling || transfer.record.state != DownloadState::Receiving {
            return;
        }
        if transfer.record.update_progress(received, total) {
            let profile = transfer.partition.profile();
            drop(active);
            self.indicator
                .borrow_mut()
                .progress(profile, &id.to_string(), received, total, now);
            self.changed(profile);
        }
    }

    #[cfg(target_os = "windows")]
    fn pause(&self, id: DownloadId, error: DownloadError) -> bool {
        let profile = {
            let mut active = self.active.borrow_mut();
            let Some(transfer) = active.get_mut(&id).filter(|transfer| {
                transfer.record.state == DownloadState::Receiving
                    && !transfer.cancelling
                    && !transfer.persisting_terminal
                    && transfer.destination.is_some()
                    && retry_source_alive(&transfer.native.permit)
            }) else {
                return false;
            };
            transfer.record.state = DownloadState::Paused;
            transfer.record.error = Some(error);
            transfer.deadline =
                DecisionDeadline::new(DecisionPhase::ResumableInterruption, Instant::now());
            transfer.record.revision += 1;
            transfer.partition.profile()
        };
        self.persist(id);
        self.changed(profile);
        true
    }

    #[cfg(target_os = "windows")]
    fn note_native_error(&self, id: DownloadId, error: DownloadError) {
        if let Some(transfer) = self.active.borrow_mut().get_mut(&id).filter(|transfer| {
            !transfer.record.state.terminal()
                && transfer.record.state != DownloadState::Finalizing
                && !transfer.persisting_terminal
                && !transfer.cancelling
        }) {
            latch_native_error(&mut transfer.record.error, error);
        }
    }

    fn native_failed_with_error(&self, id: DownloadId, error: DownloadError) {
        // On macOS the stop that ends a pause the person asked for reports
        // itself as a cancellation, before or after the data to continue
        // arrives; the pause settles it, not this.
        #[cfg(target_os = "macos")]
        if self.active.borrow().get(&id).is_some_and(|transfer| {
            transfer.user_pausing
                || (transfer.record.state == DownloadState::Paused && transfer.resume.is_some())
        }) {
            return;
        }
        let transition = self.active.borrow().get(&id).and_then(|transfer| {
            native_terminal_transition(transfer.record.state, transfer.cancelling, false)
        });
        if let Some(state) = transition {
            let state = if state == DownloadState::Failed && error == DownloadError::Cancelled {
                DownloadState::Cancelled
            } else {
                state
            };
            self.terminal(
                id,
                state,
                if state == DownloadState::Failed {
                    Some(error)
                } else {
                    None
                },
            );
        }
    }

    /// Settles a cancel from what the native operation reports, or leaves it
    /// for the watchdog; after the deadline even an unresponsive operation is
    /// settled as cancelled so the row cannot stay on "Cancelling".
    fn reconcile_cancel(&self, id: DownloadId, observation: CancelObservation, timed_out: bool) {
        match decide_cancel(observation, timed_out) {
            CancelDecision::Finish => self.terminal(id, DownloadState::Cancelled, None),
            CancelDecision::Force => {
                log_warning(format_args!(
                    "downloads: cancel watchdog expired for {id}; forcing cancellation"
                ));
                self.terminal(id, DownloadState::Cancelled, None);
            }
            CancelDecision::Wait => {}
        }
    }

    fn terminal(&self, id: DownloadId, state: DownloadState, error: Option<DownloadError>) {
        self.release_site(id);
        let (destination, on_started, indicator) = {
            let mut active = self.active.borrow_mut();
            let Some(transfer) = active.get_mut(&id) else {
                return;
            };
            if !may_settle(transfer.record.state, transfer.persisting_terminal) {
                return;
            }
            transfer.record.writer_released = true;
            (transfer.record.state, transfer.record.error) =
                terminal_outcome(state, transfer.record.error, error);
            transfer.record.revision += 1;
            transfer.persisting_terminal = true;
            let outcome = match transfer.record.state {
                DownloadState::Completed => IndicatorOutcome::Completed,
                DownloadState::Cancelled => IndicatorOutcome::Cancelled,
                _ => IndicatorOutcome::Failed,
            };
            let indicator = (
                transfer.partition.profile(),
                transfer.record.filename.clone(),
                outcome,
                transfer.record.destination.is_some(),
                transfer.record.received,
                transfer.record.total,
            );
            (
                transfer.destination.take(),
                transfer.on_started.take(),
                indicator,
            )
        };
        let (profile, filename, outcome, has_destination, received, total) = indicator;
        self.indicator.borrow_mut().finished(
            profile,
            &id.to_string(),
            &filename,
            outcome,
            has_destination,
            received,
            total,
            Instant::now(),
        );
        if let Some(started) = on_started {
            started();
        }
        if let Some(destination) = destination {
            // A terminal native callback proves it no longer writes payload.
            self.cleanup(destination);
        }
        self.persist(id);
    }

    /// The person confirmed a finished download that was held for its type:
    /// it is published as any other now.
    fn keep(self: &Rc<Self>, partition: Partition, id: DownloadId) -> Result<(), DownloadError> {
        {
            let mut active = self.active.borrow_mut();
            let transfer = active
                .get_mut(&id)
                .filter(|transfer| {
                    transfer.partition.profile() == partition.profile()
                        && may_decide_held(
                            transfer.record.state,
                            transfer.cancelling,
                            transfer.persisting_terminal,
                        )
                })
                .ok_or(DownloadError::Invalid)?;
            transfer.kept = true;
            transfer.record.state = DownloadState::Receiving;
        }
        self.native_finished(id);
        Ok(())
    }

    /// The person chose to delete a finished download held for its type.
    fn discard(&self, partition: Partition, id: DownloadId) -> Result<(), DownloadError> {
        let held = self.active.borrow().get(&id).is_some_and(|transfer| {
            transfer.partition.profile() == partition.profile()
                && may_decide_held(
                    transfer.record.state,
                    transfer.cancelling,
                    transfer.persisting_terminal,
                )
        });
        if !held {
            return Err(DownloadError::Invalid);
        }
        self.terminal(id, DownloadState::Cancelled, None);
        Ok(())
    }

    /// Whether every transfer only waits, on a save panel left open or paused,
    /// with no reply in flight: then nothing needs sampling five times a
    /// second, only its deadline and its page looked at now and then.
    fn only_waiting(&self) -> bool {
        self.work.get() == 0
            && !self.stopping.get()
            && self.calls.borrow().is_empty()
            && self.waiters.borrow().is_empty()
            && self.active.borrow().values().all(|transfer| {
                !transfer.cancelling
                    && matches!(
                        transfer.record.state,
                        DownloadState::Pending | DownloadState::Paused | DownloadState::Held
                    )
            })
    }

    /// Paused and held transfers only wait for their deadlines, so the slow
    /// timer sleeps until the earliest one; a pending transfer is also
    /// watched for its page going away.
    #[cfg(target_os = "windows")]
    fn waiting_period(&self) -> std::time::Duration {
        let active = self.active.borrow();
        if active
            .values()
            .any(|transfer| transfer.record.state == DownloadState::Pending)
        {
            return WAITING_TICK;
        }
        let now = Instant::now();
        active
            .values()
            .filter_map(|transfer| transfer.deadline.expires)
            .map(|expires| expires.saturating_duration_since(now))
            .min()
            .map_or(WAITING_TICK, |until| until.max(WAITING_TICK))
    }

    /// The timer's period for what is going on now, and whether that is the slow one.
    fn tick_period(&self) -> (std::time::Duration, bool) {
        if self.only_waiting() {
            (WAITING_TICK, true)
        } else {
            (MOVING_TICK, false)
        }
    }

    fn tick(self: &Rc<Self>) {
        for _ in 0..64 {
            let message = self.receiver.borrow().try_recv().ok();
            let Some(message) = message else { break };
            self.message(message);
        }
        let now = Instant::now();
        let watchdogs: Vec<(DownloadId, Native)> = self
            .active
            .borrow()
            .iter()
            .filter(|(_, transfer)| {
                transfer.cancelling
                    && !transfer.persisting_terminal
                    && cancel_watchdog_due(transfer.cancelling_since, now)
            })
            .map(|(id, transfer)| (*id, transfer.native.clone()))
            .collect();
        for (id, native) in watchdogs {
            let observation = platform::probe_cancel(&native);
            self.reconcile_cancel(id, observation, true);
        }
        let mut cancel = Vec::new();
        let mut changed = Vec::new();
        let samples: Vec<_> = self
            .active
            .borrow()
            .iter()
            .filter(|(_, transfer)| transfer.record.state == DownloadState::Receiving)
            .map(|(id, transfer)| (*id, transfer.native.clone()))
            .collect();
        for (id, native) in samples {
            let Some((received, total)) = platform::progress(&native) else {
                continue;
            };
            let now = Instant::now();
            let mut active = self.active.borrow_mut();
            if let Some(transfer) = active.get_mut(&id) {
                if !transfer.cancelling && transfer.record.update_progress(received, total) {
                    changed.push(transfer.partition.profile());
                    self.indicator.borrow_mut().progress(
                        transfer.partition.profile(),
                        &id.to_string(),
                        received,
                        total,
                        now,
                    );
                }
            }
        }
        // Paused transfers keep their row but report no speed.
        let paused: Vec<(ProfileId, String)> = self
            .active
            .borrow()
            .iter()
            .filter(|(_, transfer)| transfer.record.state == DownloadState::Paused)
            .map(|(id, transfer)| (transfer.partition.profile(), id.to_string()))
            .collect();
        for (profile, id) in paused {
            self.indicator.borrow_mut().paused(profile, &id);
        }
        for (id, transfer) in self.active.borrow().iter() {
            if Self::waits_for_site(transfer) {
                // The card stays while the person looks at another tab; the
                // page going away or the deadline ends it.
                if transfer.deadline.expired(Instant::now()) || !Self::site_source_current(transfer)
                {
                    cancel.push((*id, DownloadError::Unavailable));
                }
            } else if transfer.record.state == DownloadState::Pending
                && (transfer.deadline.expired(Instant::now())
                    || (!transfer.authorized
                        && !transfer.source.as_ref().is_some_and(Source::live)))
            {
                cancel.push((*id, DownloadError::Unavailable));
            } else if transfer.record.state == DownloadState::Paused {
                #[cfg(target_os = "macos")]
                let source_available = unsafe { transfer.native.webView() }.is_some();
                #[cfg(target_os = "windows")]
                let source_available = true;
                if transfer
                    .deadline
                    .pause_expired(Instant::now(), source_available)
                {
                    let error = if source_available {
                        transfer.record.error.unwrap_or(DownloadError::Timeout)
                    } else {
                        DownloadError::Unavailable
                    };
                    cancel.push((*id, error));
                }
            }
        }
        for (id, error) in cancel {
            self.cancel(id, Some(error));
        }
        // Retry queued pickers on the existing pending-transfer timer. Taking
        // the request before entering native UI prevents reentrant presentation.
        let pickers: Vec<_> = self
            .active
            .borrow_mut()
            .iter_mut()
            .filter(|(_, transfer)| {
                transfer.record.state == DownloadState::Pending && !transfer.cancelling
            })
            .filter_map(|(id, transfer)| {
                transfer
                    .picker_preferences
                    .take()
                    .map(|preferences| (*id, preferences))
            })
            .collect();
        for (id, preferences) in pickers {
            self.choose_destination(id, preferences);
        }
        // A file nobody confirmed is deleted rather than kept for ever.
        let unconfirmed: Vec<_> = self
            .active
            .borrow()
            .iter()
            .filter(|(_, transfer)| {
                transfer.record.state == DownloadState::Held
                    && transfer.deadline.expired(Instant::now())
            })
            .map(|(id, _)| *id)
            .collect();
        for id in unconfirmed {
            self.terminal(id, DownloadState::Cancelled, None);
        }
        changed.sort();
        changed.dedup();
        for profile in changed {
            self.changed(profile);
        }
        #[cfg(target_os = "windows")]
        self.release_retained_views();
        if self.work.get() == 0 {
            let mut ready = Vec::new();
            {
                let mut waiters = self.waiters.borrow_mut();
                let mut index = 0;
                while index < waiters.len() {
                    let profile = waiters[index].0;
                    let active = self.active.borrow().values().any(|transfer| {
                        profile.is_none_or(|profile| transfer.partition.profile() == profile)
                    });
                    let calls = self.calls.borrow().values().any(|call| {
                        profile.is_none_or(|profile| call.partition.profile() == profile)
                    });
                    if !active && !calls && !self.recovery_busy(profile) {
                        ready.push(waiters.swap_remove(index));
                    } else {
                        index += 1;
                    }
                }
            }
            for (profile, done) in ready {
                self.recent
                    .borrow_mut()
                    .retain(|(owner, _)| profile.is_some_and(|profile| owner.profile() != profile));
                self.preferences
                    .borrow_mut()
                    .retain(|owner, _| profile.is_some_and(|profile| *owner != profile));
                let clean =
                    !self.persistence_failed.get() && self.finish_retirement_recovery(profile);
                if clean {
                    if let Some(profile) = profile {
                        self.drained_profiles.borrow_mut().insert(profile);
                        self.indicator.borrow_mut().forget(profile);
                    }
                }
                done(clean);
            }
        }
        if self.active.borrow().is_empty() && self.calls.borrow().is_empty() && self.work.get() == 0
        {
            if let Some(timer) = self.timer.borrow_mut().take() {
                platform::stop_timer(timer);
            }
        } else {
            self.ensure_timer();
        }
    }

    fn cleanup(&self, destination: Destination) {
        self.work.set(self.work.get() + 1);
        let sender = self.sender.clone();
        if std::thread::Builder::new()
            .name("zephium-download-cleanup".into())
            .spawn(move || {
                drop(destination);
                let _ = sender.send(Message::Cleaned);
            })
            .is_err()
        {
            self.work.set(self.work.get() - 1);
        }
    }

    fn message(self: &Rc<Self>, message: Message) {
        #[cfg(target_os = "macos")]
        let native_notice = matches!(message, Message::Cancelled(_));
        #[cfg(target_os = "windows")]
        let native_notice = matches!(message, Message::RuntimeExited(_));
        if !native_notice {
            self.work.set(self.work.get().saturating_sub(1));
        }
        match message {
            Message::RecoveryProfiles(reply) => self.recovery_profiles(reply),
            Message::RecoveryPage(profile, reply) => self.recovery_page(profile, reply),
            Message::Recovered(profile, records, next, error) => {
                self.recovered(profile, records, next, error)
            }
            Message::RecoverySaved(profile, id, identity, reply) => {
                self.recovery_saved(profile, id, identity, reply)
            }
            Message::Cleaned => {}
            #[cfg(target_os = "windows")]
            Message::RuntimeExited(clean) => self.runtime_exit_result(clean),
            Message::Preferences(id, DownloadStoreReply::Preferences(preferences)) => {
                self.decide(id, preferences)
            }
            Message::Preferences(id, _) => self.cancel(id, Some(DownloadError::Storage)),
            Message::Prepared(id, result) => match result {
                Ok(destination) => {
                    let mut active = self.active.borrow_mut();
                    let now = Instant::now();
                    let Some(transfer) = active.get_mut(&id) else {
                        drop(active);
                        self.cleanup(destination);
                        return;
                    };
                    let Some(deadline) = transfer
                        .deadline
                        .prepared(
                            transfer.record.state,
                            transfer.cancelling,
                            transfer.persisting_terminal,
                            now,
                        )
                        .filter(|_| {
                            transfer.authorized
                                && transfer.destination_reply.is_some()
                                && transfer.destination.is_none()
                        })
                    else {
                        // Consent/work can finish after cancellation, failure,
                        // profile retirement or expiry. Never revive that request
                        // or create a new cleanup receipt from a stale result.
                        drop(active);
                        self.cleanup(destination);
                        return;
                    };
                    transfer.deadline = deadline;
                    transfer.record.filename = destination
                        .path
                        .file_name()
                        .map(|name| name.to_string_lossy().into_owned())
                        .unwrap_or_else(|| "download".into());
                    transfer.record.destination = Some(destination.path.clone());
                    transfer.record.staging = Some(destination.staging_path.clone());
                    transfer.record.staging_identity = Some(destination.staging_identity.clone());
                    transfer.destination = Some(destination);
                    transfer.record.revision += 1;
                    drop(active);
                    self.persist(id);
                }
                Err(error) => self.cancel(id, Some(error)),
            },
            Message::Persisted(id, revision, reply) => {
                let terminal = self
                    .active
                    .borrow()
                    .get(&id)
                    .filter(|transfer| transfer.record.revision == revision)
                    .map(|transfer| transfer.persisting_terminal);
                let Some(terminal) = terminal else { return };
                let saved = matches!(reply, DownloadStoreReply::Saved);
                if terminal {
                    let transfer = self.active.borrow_mut().remove(&id);
                    if let Some(mut transfer) = transfer {
                        if !saved {
                            self.persistence_failed.set(true);
                            transfer.record.error = Some(DownloadError::Storage);
                        }
                        let profile = transfer.partition.profile();
                        let mut recent = self.recent.borrow_mut();
                        recent.push_front((transfer.partition, transfer.record));
                        while recent.len() > RECENT_LIMIT {
                            if let Some((Partition::Ephemeral(owner), expired)) = recent.pop_back()
                            {
                                let mut forgotten = self.forgotten.borrow_mut();
                                forgotten.push_front((owner, expired.id));
                                while forgotten.len() > RECENT_LIMIT {
                                    forgotten.pop_back();
                                }
                            }
                        }
                        drop(recent);
                        self.changed(profile);
                        self.schedule_recovery(profile);
                    }
                } else if saved {
                    let start = {
                        let mut active = self.active.borrow_mut();
                        active
                            .get_mut(&id)
                            .filter(|transfer| {
                                transfer.record.state == DownloadState::Pending
                                    && may_become_active(transfer.record.state, transfer.cancelling)
                            })
                            .and_then(|transfer| {
                                let destination = transfer.destination.as_ref()?;
                                let path = destination.payload();
                                let reply = transfer.destination_reply.take()?;
                                transfer.record.state = DownloadState::Receiving;
                                transfer.record.revision += 1;
                                Some((
                                    reply,
                                    path,
                                    transfer.partition.profile(),
                                    transfer.record.total,
                                    transfer.on_started.take(),
                                ))
                            })
                    };
                    if let Some((reply, path, profile, total, on_started)) = start {
                        reply.finish(Some(path));
                        // The deferral is released: bytes can flow now. Until the
                        // first one arrives the overlay reads as starting.
                        self.indicator.borrow_mut().progress(
                            profile,
                            &id.to_string(),
                            0,
                            total,
                            Instant::now(),
                        );
                        if let Some(started) = on_started {
                            started();
                        }
                        self.changed(profile);
                    }
                } else {
                    self.cancel(id, Some(DownloadError::Storage));
                }
            }
            Message::Finalized(id, result) => match result {
                Ok((path, identity)) => {
                    if let Some(transfer) = self.active.borrow_mut().get_mut(&id) {
                        transfer.record.filename = path
                            .file_name()
                            .map(|name| name.to_string_lossy().into_owned())
                            .unwrap_or_else(|| "download".into());
                        transfer.record.destination = Some(path);
                        transfer.record.received = identity.bytes;
                        transfer.record.total = Some(identity.bytes);
                        transfer.record.identity = Some(identity);
                        transfer.record.staging = None;
                        transfer.record.staging_identity = None;
                    }
                    self.terminal(id, DownloadState::Completed, None);
                }
                Err(error) => self.terminal(id, DownloadState::Failed, Some(error)),
            },
            #[cfg(target_os = "macos")]
            Message::Cancelled(id) => self.terminal(id, DownloadState::Cancelled, None),
            Message::Ui(token, reply) => self.ui_reply(token, reply),
            Message::Verified(token, path, result) => self.verified(token, path, result),
            Message::DirectorySelected(request, mut preferences, result) => {
                if self.stopping.get()
                    || self.retired.borrow().contains(&request.partition.profile())
                {
                    return;
                }
                match result {
                    Ok((path, identity)) => {
                        preferences.directory = Some(path);
                        preferences.directory_identity = Some(identity);
                        self.finish_directory_selection(request, preferences);
                    }
                    Err(error) => request.done.finish(DownloadResponse::Error { error }),
                }
            }
        }
    }
}

fn refused_download_record(
    session: DownloadId,
    context: &str,
    error: DownloadError,
) -> Option<DownloadRecord> {
    let origin = PageOrigin::from_url(&url::Url::parse(context).ok()?).ok()?;
    Some(DownloadRecord {
        id: DownloadId::generate(),
        session,
        revision: 1,
        created_at: SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |time| time.as_secs() as i64),
        filename: "download".into(),
        source: origin.as_str().into(),
        source_is_context: true,
        state: DownloadState::Failed,
        received: 0,
        total: None,
        error: Some(error),
        destination: None,
        staging: None,
        staging_identity: None,
        identity: None,
        writer: None,
        writer_released: true,
        insecure: false,
    })
}

/// A finished download waits to be confirmed unless the person already kept
/// it: a type that can run, or a file that came over plain http.
fn needs_confirmation(kept: bool, filename: &str, insecure: bool) -> bool {
    !kept && (insecure || is_dangerous_file(filename))
}

/// Only a transfer that is receiving, still has its staging folder, and is
/// not already being stopped can be paused.
fn may_pause(
    state: DownloadState,
    cancelling: bool,
    user_pausing: bool,
    persisting_terminal: bool,
    has_destination: bool,
) -> bool {
    state == DownloadState::Receiving
        && !cancelling
        && !user_pausing
        && !persisting_terminal
        && has_destination
}

/// Keeping or deleting applies to exactly the file that is being held.
fn may_decide_held(state: DownloadState, cancelling: bool, persisting_terminal: bool) -> bool {
    state == DownloadState::Held && !cancelling && !persisting_terminal
}

fn terminal_outcome(
    state: DownloadState,
    recorded: Option<DownloadError>,
    native: Option<DownloadError>,
) -> (DownloadState, Option<DownloadError>) {
    let error = recorded.or(native);
    let state = if state == DownloadState::Cancelled && error.is_some() {
        DownloadState::Failed
    } else {
        state
    };
    (state, error)
}

#[cfg(any(target_os = "windows", test))]
fn latch_native_error(recorded: &mut Option<DownloadError>, error: DownloadError) {
    recorded.get_or_insert(error);
}

#[cfg(any(target_os = "windows", test))]
fn retry_source_alive(permit: &EventPermit) -> bool {
    permit.active_token().is_some()
}

fn native_terminal_transition(
    state: DownloadState,
    cancelling: bool,
    finished: bool,
) -> Option<DownloadState> {
    if state.terminal() || state == DownloadState::Finalizing {
        return None;
    }
    Some(if cancelling {
        DownloadState::Cancelled
    } else if finished && state == DownloadState::Receiving {
        DownloadState::Finalizing
    } else {
        DownloadState::Failed
    })
}

/// What the native operation reports about a cancel in flight.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
enum CancelObservation {
    Running,
    Restarting,
    Interrupted,
    Completed,
    Unknown,
}

/// What to do with a cancel request from the native observation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CancelDecision {
    Finish,
    Wait,
    Force,
}

fn decide_cancel(observation: CancelObservation, timed_out: bool) -> CancelDecision {
    match observation {
        CancelObservation::Interrupted | CancelObservation::Completed => CancelDecision::Finish,
        CancelObservation::Running | CancelObservation::Restarting | CancelObservation::Unknown => {
            if timed_out {
                CancelDecision::Force
            } else {
                CancelDecision::Wait
            }
        }
    }
}

fn cancel_watchdog_due(since: Option<Instant>, now: Instant) -> bool {
    since.is_some_and(|since| now.saturating_duration_since(since) >= CANCEL_WATCHDOG)
}

/// A cancel may begin once: a transfer already stopping or settled ignores
/// another request.
fn may_begin_cancel(state: DownloadState, cancelling: bool) -> bool {
    may_become_active(state, cancelling)
}

/// A transfer that is stopping, finalizing or settled never moves back to an
/// active state (Pending, Receiving, Paused, Held).
fn may_become_active(state: DownloadState, cancelling: bool) -> bool {
    !cancelling
        && !state.terminal()
        && !matches!(state, DownloadState::Cancelling | DownloadState::Finalizing)
}

/// Once a transfer has settled or begun persisting its outcome, no later
/// callback may replace that outcome.
fn may_settle(state: DownloadState, persisting_terminal: bool) -> bool {
    !persisting_terminal && !state.terminal()
}

/// Best-effort warning for native control flow; a failed write is ignored.
fn log_warning(arguments: std::fmt::Arguments<'_>) {
    use std::io::Write;
    let stderr = std::io::stderr();
    let mut stderr = stderr.lock();
    let _ = stderr.write_fmt(arguments);
    let _ = stderr.write_all(b"\n");
}

/// A browser download handed to the Prism download manager instead of
/// WebView2's own transfer. Carries the Space's cookies for the URL in
/// memory only; never log it.
pub struct PrismHandoffRequest {
    pub storage_profile: ProfileId,
    pub url: String,
    pub file_name: Option<String>,
    pub total_bytes: Option<u64>,
    pub cookies: Option<String>,
}

impl std::fmt::Debug for PrismHandoffRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PrismHandoffRequest")
            .field("total_bytes", &self.total_bytes)
            .field("has_cookies", &self.cookies.is_some())
            .finish_non_exhaustive()
    }
}

/// Decides, synchronously on the UI thread and without IO, whether a Space
/// hands a download of this size to Prism; then receives it.
pub struct PrismHandoff {
    pub wants: Arc<dyn Fn(ProfileId, Option<u64>) -> bool + Send + Sync>,
    pub take: Arc<dyn Fn(PrismHandoffRequest) + Send + Sync>,
}

static PRISM_HANDOFF: std::sync::OnceLock<PrismHandoff> = std::sync::OnceLock::new();

/// Registers the Prism handoff once; later calls are ignored.
pub fn set_prism_handoff(handoff: PrismHandoff) {
    let _ = PRISM_HANDOFF.set(handoff);
}

/// Whether `path` is still the folder the person picked, which `identity`
/// names. Reads the disk, so never call it on the UI thread.
pub fn is_picked_download_directory(path: &std::path::Path, identity: &str) -> bool {
    super::download_files::select_directory(path.to_path_buf())
        .is_ok_and(|(_, current)| current == identity)
}

#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub(in crate::host) fn prism_handoff() -> Option<&'static PrismHandoff> {
    PRISM_HANDOFF.get()
}

#[cfg(test)]
mod state_tests {
    use super::*;
    #[test]
    fn refused_background_and_capacity_downloads_project_a_failed_row_without_paths_or_url_secrets()
    {
        for reason in [DownloadError::Unavailable, DownloadError::Capacity] {
            let record = refused_download_record(
                DownloadId::generate(),
                "https://example.test/export?private=token#secret",
                reason,
            )
            .unwrap();
            assert!(record.validate());
            let view = record.view();
            assert_eq!(view.state, DownloadState::Failed);
            assert_eq!(view.error, Some(reason));
            assert_eq!(view.source, "https://example.test");
            assert!(view.source_is_context);
            assert!(
                record.writer.is_none() && record.destination.is_none() && record.staging.is_none()
            );
        }
        assert!(refused_download_record(
            DownloadId::generate(),
            "about:blank",
            DownloadError::Unavailable
        )
        .is_none());
    }

    #[test]
    fn cancellation_wins_before_publication_and_late_native_events_cannot_rewrite_finalization() {
        assert_eq!(
            native_terminal_transition(DownloadState::Receiving, true, true),
            Some(DownloadState::Cancelled)
        );
        assert_eq!(
            native_terminal_transition(DownloadState::Receiving, false, true),
            Some(DownloadState::Finalizing)
        );
        assert_eq!(
            native_terminal_transition(DownloadState::Pending, false, true),
            Some(DownloadState::Failed)
        );
        for state in [
            DownloadState::Finalizing,
            DownloadState::Completed,
            DownloadState::Cancelled,
            DownloadState::Failed,
            DownloadState::Interrupted,
        ] {
            for cancelled in [false, true] {
                for finished in [false, true] {
                    assert_eq!(native_terminal_transition(state, cancelled, finished), None);
                }
            }
        }
    }
    #[test]
    fn background_picker_waits_past_admission_without_renewing_its_deadline() {
        let started = Instant::now();
        let admission = DecisionDeadline::new(DecisionPhase::Admission, started);
        let waiting = admission.waiting_for_picker(started);
        let refocused = started + Duration::from_secs(45);
        assert!(admission.expired(refocused));
        assert!(!waiting.expired(refocused));
        assert_eq!(waiting.phase, DecisionPhase::NativePicker);
        let retried = waiting.waiting_for_picker(refocused);
        assert_eq!(waiting.expires, retried.expires);
        assert!(retried.expired(started + Duration::from_secs(24 * 60 * 60 + 1)));

        // Waiting retains the native destination callback; revocation still
        // answers it exactly once, without a destination.
        let replies = Rc::new(Cell::new(0));
        let received = replies.clone();
        let reply = DestinationReply::new(move |path| {
            assert!(path.is_none());
            received.set(received.get() + 1);
        });
        assert_eq!(replies.get(), 0);
        drop(reply);
        assert_eq!(replies.get(), 1);
    }

    #[test]
    fn abandoned_destination_decisions_cancel_once() {
        let replies = Rc::new(Cell::new(0));
        let count = replies.clone();
        drop(DestinationReply::new(move |path| {
            assert!(path.is_none());
            count.set(count.get() + 1);
        }));
        assert_eq!(replies.get(), 1);
        let count = replies.clone();
        DestinationReply::new(move |path| {
            assert!(path.is_some());
            count.set(count.get() + 1);
        })
        .finish(Some(PathBuf::from("selected")));
        assert_eq!(replies.get(), 2);
    }

    #[test]
    fn paused_transfers_remain_cancellable_and_cannot_publish_without_resuming() {
        assert!(!DownloadState::Paused.terminal());
        assert_eq!(
            native_terminal_transition(DownloadState::Paused, true, false),
            Some(DownloadState::Cancelled)
        );
        assert_eq!(
            native_terminal_transition(DownloadState::Paused, false, true),
            Some(DownloadState::Failed)
        );
    }

    #[test]
    fn cancelling_an_interrupted_native_operation_cannot_replace_its_original_failure() {
        assert_eq!(
            terminal_outcome(
                DownloadState::Cancelled,
                Some(DownloadError::Permission),
                None
            ),
            (DownloadState::Failed, Some(DownloadError::Permission))
        );
        assert_eq!(
            terminal_outcome(
                DownloadState::Failed,
                Some(DownloadError::Certificate),
                Some(DownloadError::Cancelled)
            ),
            (DownloadState::Failed, Some(DownloadError::Certificate))
        );
        assert_eq!(
            terminal_outcome(DownloadState::Cancelled, None, None),
            (DownloadState::Cancelled, None)
        );
    }

    #[test]
    fn native_folder_consent_can_outlast_admission_and_restores_a_short_persistence_deadline() {
        let started = Instant::now();
        let after_consent = started + Duration::from_secs(45);
        assert!(DecisionDeadline::new(DecisionPhase::Admission, started).expired(after_consent));
        let preparation = DecisionDeadline::new(DecisionPhase::PreparingDestination, started);
        assert!(!preparation.expired(after_consent));
        let persisted = preparation
            .prepared(DownloadState::Pending, false, false, after_consent)
            .unwrap();
        assert_eq!(persisted.phase, DecisionPhase::PersistingDestination);
        assert!(!persisted.expired(after_consent + Duration::from_secs(29)));
        assert!(persisted.expired(after_consent + Duration::from_secs(31)));
    }

    #[test]
    fn late_destination_success_cannot_revive_cancelled_failed_or_expired_work() {
        let started = Instant::now();
        let preparation = DecisionDeadline::new(DecisionPhase::PreparingDestination, started);
        let after_consent = started + Duration::from_secs(45);
        assert!(preparation
            .prepared(DownloadState::Cancelling, true, false, after_consent)
            .is_none());
        assert!(preparation
            .prepared(DownloadState::Failed, false, true, after_consent)
            .is_none());
        assert!(preparation
            .prepared(DownloadState::Cancelled, false, true, after_consent)
            .is_none());
        assert!(preparation
            .prepared(
                DownloadState::Pending,
                false,
                false,
                started + Duration::from_secs(24 * 60 * 60 + 1)
            )
            .is_none());
    }

    #[test]
    fn reentrant_cancellation_latches_the_first_native_failure() {
        let mut error = None;
        latch_native_error(&mut error, DownloadError::Integrity);
        latch_native_error(&mut error, DownloadError::Cancelled);
        assert_eq!(
            terminal_outcome(DownloadState::Cancelled, error, None),
            (DownloadState::Failed, Some(DownloadError::Integrity))
        );
    }

    #[test]
    fn a_dangerous_type_is_held_until_kept_and_then_published_like_any_other() {
        assert!(needs_confirmation(false, "setup.exe", false));
        assert!(needs_confirmation(false, "disk.dmg", false));
        assert!(!needs_confirmation(true, "setup.exe", false));
        assert!(!needs_confirmation(false, "report.pdf", false));
        // A file that came over plain http waits whatever its type, until kept.
        assert!(needs_confirmation(false, "report.pdf", true));
        assert!(!needs_confirmation(true, "report.pdf", true));
        // Only the file that is waiting can be kept or deleted, once.
        assert!(may_decide_held(DownloadState::Held, false, false));
        for state in [
            DownloadState::Pending,
            DownloadState::Receiving,
            DownloadState::Paused,
            DownloadState::Finalizing,
            DownloadState::Completed,
            DownloadState::Cancelled,
        ] {
            assert!(!may_decide_held(state, false, false), "{state:?}");
        }
        assert!(!may_decide_held(DownloadState::Held, true, false));
        assert!(!may_decide_held(DownloadState::Held, false, true));
        assert!(!DownloadState::Held.terminal());
        // Cancellation reaches a held file as it reaches a paused one.
        assert_eq!(
            native_terminal_transition(DownloadState::Held, true, false),
            Some(DownloadState::Cancelled)
        );
    }

    #[test]
    fn only_a_receiving_transfer_that_owns_its_staging_can_be_paused_once() {
        assert!(may_pause(
            DownloadState::Receiving,
            false,
            false,
            false,
            true
        ));
        assert!(!may_pause(
            DownloadState::Receiving,
            false,
            false,
            false,
            false
        ));
        assert!(!may_pause(
            DownloadState::Receiving,
            true,
            false,
            false,
            true
        ));
        assert!(!may_pause(
            DownloadState::Receiving,
            false,
            true,
            false,
            true
        ));
        assert!(!may_pause(
            DownloadState::Receiving,
            false,
            false,
            true,
            true
        ));
        for state in [
            DownloadState::Pending,
            DownloadState::Paused,
            DownloadState::Held,
            DownloadState::Finalizing,
            DownloadState::Completed,
        ] {
            assert!(!may_pause(state, false, false, false, true), "{state:?}");
        }
    }

    #[test]
    fn held_transfers_expire_but_user_pauses_do_not() {
        let now = Instant::now();
        let held = DecisionDeadline::new(DecisionPhase::KeepDecision, now);
        assert!(!held.expired(now + Duration::from_secs(59 * 60)));
        assert!(held.expired(now + Duration::from_secs(61 * 60)));
        let paused = DecisionDeadline::new(DecisionPhase::UserPaused, now);
        assert!(!paused.expired(now + Duration::from_secs(29 * 60)));
        assert!(!paused.expired(now + Duration::from_secs(31 * 60)));
        assert!(!paused.expired(now + Duration::from_secs(365 * 24 * 60 * 60)));
    }

    #[test]
    fn resumable_native_interruption_has_a_five_minute_bound() {
        let now = Instant::now();
        let deadline = DecisionDeadline::new(DecisionPhase::ResumableInterruption, now);
        assert!(!deadline.expired(now + Duration::from_secs(299)));
        assert!(deadline.expired(now + Duration::from_secs(301)));
    }

    #[test]
    fn a_pause_ends_when_its_source_is_gone_but_a_live_user_pause_has_no_deadline() {
        let now = Instant::now();
        for phase in [
            DecisionPhase::UserPaused,
            DecisionPhase::ResumableInterruption,
        ] {
            let deadline = DecisionDeadline::new(phase, now);
            assert!(!deadline.pause_expired(now, true));
            assert!(deadline.pause_expired(now, false));
        }
        let deadline = DecisionDeadline::new(DecisionPhase::UserPaused, now);
        assert!(!deadline.pause_expired(now + Duration::from_secs(365 * 24 * 60 * 60), true));
    }

    #[test]
    fn closing_the_source_view_revokes_native_retry_even_when_receiving_can_finish() {
        let token = Arc::new(AtomicBool::new(true));
        let permit = EventPermit::bound(&token);
        assert!(retry_source_alive(&permit));
        assert!(permit.retire_for_download());
        assert!(!retry_source_alive(&permit));
        // The admitted receiving operation may still complete independently;
        // retirement prevents a new paused/retry lifetime from retaining it.
        assert_eq!(
            native_terminal_transition(DownloadState::Receiving, false, true),
            Some(DownloadState::Finalizing)
        );
    }

    #[test]
    fn cancel_observations_resolve_or_wait_for_the_watchdog() {
        for observation in [CancelObservation::Interrupted, CancelObservation::Completed] {
            assert_eq!(decide_cancel(observation, false), CancelDecision::Finish);
            assert_eq!(decide_cancel(observation, true), CancelDecision::Finish);
        }
        for observation in [
            CancelObservation::Running,
            CancelObservation::Restarting,
            CancelObservation::Unknown,
        ] {
            assert_eq!(decide_cancel(observation, false), CancelDecision::Wait);
            assert_eq!(decide_cancel(observation, true), CancelDecision::Force);
        }
    }

    #[test]
    fn cancel_watchdog_expires_after_a_short_bound() {
        let started = Instant::now();
        assert!(!cancel_watchdog_due(
            None,
            started + Duration::from_secs(10)
        ));
        assert!(!cancel_watchdog_due(
            Some(started),
            started + Duration::from_millis(1499)
        ));
        assert!(cancel_watchdog_due(
            Some(started),
            started + Duration::from_millis(1500)
        ));
        assert!(cancel_watchdog_due(
            Some(started),
            started + Duration::from_secs(3)
        ));
    }

    #[test]
    fn a_cancel_begins_once_and_never_regresses_to_an_active_state() {
        assert!(may_begin_cancel(DownloadState::Pending, false));
        assert!(may_begin_cancel(DownloadState::Receiving, false));
        assert!(may_begin_cancel(DownloadState::Paused, false));
        assert!(may_begin_cancel(DownloadState::Held, false));
        assert!(!may_begin_cancel(DownloadState::Receiving, true));
        assert!(!may_begin_cancel(DownloadState::Cancelling, true));
        assert!(!may_begin_cancel(DownloadState::Cancelling, false));
        assert!(!may_begin_cancel(DownloadState::Finalizing, false));
        for state in [
            DownloadState::Completed,
            DownloadState::Cancelled,
            DownloadState::Interrupted,
            DownloadState::Failed,
        ] {
            assert!(!may_begin_cancel(state, false));
            assert!(!may_become_active(state, false));
        }
        for state in [
            DownloadState::Cancelling,
            DownloadState::Finalizing,
            DownloadState::Completed,
            DownloadState::Cancelled,
            DownloadState::Interrupted,
            DownloadState::Failed,
        ] {
            assert!(!may_become_active(state, false), "{state:?}");
        }
        for state in [
            DownloadState::Pending,
            DownloadState::Receiving,
            DownloadState::Paused,
            DownloadState::Held,
        ] {
            assert!(may_become_active(state, false), "{state:?}");
            assert!(!may_become_active(state, true), "{state:?}");
        }
        // A cancel from any active state settles as cancelled.
        for state in [
            DownloadState::Pending,
            DownloadState::Receiving,
            DownloadState::Paused,
            DownloadState::Held,
            DownloadState::Cancelling,
        ] {
            assert_eq!(
                native_terminal_transition(state, true, false),
                Some(DownloadState::Cancelled)
            );
        }
        // Unknown ids and repeated terminal callbacks leave outcomes untouched.
        assert!(!may_settle(DownloadState::Cancelled, false));
        assert!(!may_settle(DownloadState::Completed, false));
        assert!(!may_settle(DownloadState::Interrupted, false));
        assert!(!may_settle(DownloadState::Failed, false));
        assert!(!may_settle(DownloadState::Cancelling, true));
        assert!(may_settle(DownloadState::Cancelling, false));
        assert!(may_settle(DownloadState::Receiving, false));
    }
}
