//! Bounded observers of original attempts. No resource, task or execution owner.
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use zephium_app::work_runtime::{WorkAttemptObserver, WorkPageFrame, WorkPageFrames};
use zephium_core::ids::ProfileId;
use zephium_core::ports::store::Store;
use zephium_core::work::desk::{
    DeskCall, DeskPictureKey, DeskPictureMime, DeskPictureName, DeskPictureNode, DeskReply,
};
use zephium_core::work::port::{WorkReply, WorkRequest};
use zephium_core::work::WorkEnvironmentId;
use zephium_core::work::{
    runtime::*, WorkAttemptId, WorkError, WorkExecutionId, WorkId, WorkStepId,
};
use zephium_ipc::work::{WorkChangedV1, WorkPageFrameV1, WorkPageV1, WorkSignalV1};
use zephium_store::{SqliteStore, WorkFrameRecord};

const MAX_PAGE_ATTEMPTS: usize = 8;
const MAX_STORED_WORKS: usize = 8;
const MAX_ATTEMPT_PAGES: usize = 16;
const MAX_FRAME_RETRIES: usize = MAX_PAGE_ATTEMPTS * MAX_ATTEMPT_PAGES;
const STORE_TIMEOUT: Duration = Duration::from_secs(2);
const FRAME_RETRY_DELAY: Duration = Duration::from_secs(5);
type FrameKey = (WorkAttemptId, WorkStepId, u64);
type PageChanged = Arc<dyn Fn(WorkChangedV1) + Send + Sync>;

/// Data-only invalidation: neither the receiver nor its callback owns a run.
#[cfg(any(target_os = "macos", target_os = "windows"))]
struct PageProjectionWake {
    changed: PageChanged,
    scope: WorkChangedV1,
}
#[cfg(any(target_os = "macos", target_os = "windows"))]
impl std::task::Wake for PageProjectionWake {
    fn wake(self: Arc<Self>) {
        self.wake_by_ref();
    }
    fn wake_by_ref(self: &Arc<Self>) {
        (self.changed)(self.scope.clone());
    }
}

pub(crate) struct WorkActivity {
    observers: Mutex<BTreeMap<WorkAttemptId, WorkAttemptObserver>>,
    /// At most eight data-only mailboxes preserve final pictures between UI
    /// reads, including when an attempt ends before the next read arrives.
    page_observers: Mutex<BTreeMap<WorkAttemptId, (WorkExecutionId, WorkPageFrames)>>,
    /// Pages of recent attempts, kept after the attempt ends so their last
    /// frame outlives the run for this app session.
    pages: Mutex<BTreeMap<WorkAttemptId, (WorkExecutionId, Vec<WorkPageFrame>)>>,
    page_owners: Mutex<BTreeMap<WorkAttemptId, (ProfileId, WorkId)>>,
    frames: Option<Arc<SqliteStore>>,
    #[cfg(test)]
    wait_for_store_completion: bool,
    /// Frames already written this session, by attempt, step and generation.
    persisted: Mutex<BTreeSet<FrameKey>>,
    /// Failed writes retry on a later activity read, without a background timer.
    retry_after: Mutex<BTreeMap<FrameKey, Instant>>,
    /// Stored frames of recently read works, listed once per session.
    stored: Mutex<BTreeMap<(ProfileId, WorkId), StoredFrames>>,
    page_changed: Mutex<Option<PageChanged>>,
    retired: std::sync::RwLock<BTreeSet<ProfileId>>,
}
struct StoredFrames {
    desk: WorkEnvironmentId,
    frames: Vec<WorkFrameRecord>,
}

pub(crate) enum FrameSource {
    Live(ProfileId, WorkId, Arc<Vec<u8>>),
    Stored(ProfileId, WorkEnvironmentId, DeskPictureName),
}

impl WorkActivity {
    pub(crate) fn new(frames: Option<Arc<SqliteStore>>) -> Self {
        Self {
            observers: Mutex::default(),
            page_observers: Mutex::default(),
            pages: Mutex::default(),
            page_owners: Mutex::default(),
            frames,
            #[cfg(test)]
            wait_for_store_completion: false,
            persisted: Mutex::default(),
            retry_after: Mutex::default(),
            stored: Mutex::default(),
            page_changed: Mutex::default(),
            retired: Default::default(),
        }
    }
    pub(crate) fn retire_profile(&self, profile: ProfileId) -> std::io::Result<()> {
        let mut retired = self.retired.write().unwrap_or_else(|p| p.into_inner());
        retired.insert(profile);
        let mut attempts = BTreeSet::new();
        self.page_owners
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .retain(|attempt, (owner, _)| {
                let keep = *owner != profile;
                if !keep {
                    attempts.insert(*attempt);
                }
                keep
            });
        if let Ok(mut observers) = self.page_observers.lock() {
            observers.retain(|attempt, (_, pages)| {
                let keep = pages.scope().0 != profile;
                if !keep {
                    attempts.insert(*attempt);
                }
                keep
            });
        }
        if let Ok(mut stored) = self.stored.lock() {
            stored.retain(|(owner, _), stored| {
                let keep = *owner != profile;
                if !keep {
                    attempts.extend(stored.frames.iter().map(|record| record.attempt));
                }
                keep
            });
        }
        if let Ok(mut observers) = self.observers.lock() {
            observers.retain(|_, observer| {
                observer
                    .retain_pages()
                    .is_none_or(|pages| pages.scope().0 != profile)
            });
        }
        if let Ok(mut pages) = self.pages.lock() {
            pages.retain(|attempt, _| !attempts.contains(attempt));
        }
        if let Ok(mut persisted) = self.persisted.lock() {
            persisted.retain(|(attempt, _, _)| !attempts.contains(attempt));
        }
        if let Ok(mut retry) = self.retry_after.lock() {
            retry.retain(|(attempt, _, _), _| !attempts.contains(attempt));
        }
        Ok(())
    }

    pub(crate) fn set_page_observer(&self, changed: PageChanged) {
        if let Ok(mut observer) = self.page_changed.lock() {
            *observer = Some(changed);
        }
    }
    fn cache_pages(
        &self,
        owner: (ProfileId, WorkId),
        attempt: WorkAttemptId,
        execution: WorkExecutionId,
        opened: Vec<WorkPageFrame>,
        pages: &mut BTreeMap<WorkAttemptId, (WorkExecutionId, Vec<WorkPageFrame>)>,
    ) {
        let mut owners = self.page_owners.lock().unwrap_or_else(|p| p.into_inner());
        if pages.len() >= MAX_PAGE_ATTEMPTS && !pages.contains_key(&attempt) {
            if let Some(oldest) = pages.keys().next().copied() {
                pages.remove(&oldest);
                owners.remove(&oldest);
            }
        }
        owners.insert(attempt, owner);
        pages.insert(attempt, (execution, opened));
    }
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    pub(crate) fn track(&self, observer: WorkAttemptObserver) {
        let retired = self.retired.read().unwrap_or_else(|p| p.into_inner());
        if observer
            .retain_pages()
            .is_some_and(|pages| retired.contains(&pages.scope().0))
        {
            return;
        }
        let mut evicted = None;
        let frames = observer.retain_pages();
        if let Some(frames) = &frames {
            let changed = self
                .page_changed
                .lock()
                .ok()
                .and_then(|value| value.clone());
            if let Some(changed) = changed {
                let (profile, work) = frames.scope();
                frames.register_projection_waker(std::task::Waker::from(Arc::new(
                    PageProjectionWake {
                        changed,
                        scope: WorkChangedV1 {
                            profile: profile.to_string(),
                            work,
                        },
                    },
                )));
            }
        }
        if let (Some(frames), Ok(mut pages)) = (frames, self.page_observers.lock()) {
            if pages.len() >= MAX_PAGE_ATTEMPTS && !pages.contains_key(&observer.attempt()) {
                let oldest = pages
                    .iter()
                    .find(|(_, (_, frames))| !frames.is_alive())
                    .map(|(id, _)| *id)
                    .or_else(|| pages.keys().next().copied());
                if let Some(oldest) = oldest {
                    evicted = pages.remove(&oldest).map(|entry| (oldest, entry));
                }
            }
            pages.insert(observer.attempt(), (observer.execution(), frames));
        }
        if let Some((attempt, (execution, mailbox))) = evicted {
            // The UI can stay hidden across several completed attempts. Save
            // an evicted mailbox's newest pixels before releasing its bound.
            let (profile, work) = mailbox.scope();
            self.persist_evicted(profile, work, attempt, execution, mailbox.pages());
        }
        let Ok(mut observers) = self.observers.lock() else {
            return;
        };
        observers.retain(|_, observer| observer.is_alive());
        if observers.len() < MAX_WORK_ATTEMPTS {
            observers.entry(observer.attempt()).or_insert(observer);
        }
    }
    fn persist_evicted(
        &self,
        profile: ProfileId,
        work: WorkId,
        attempt: WorkAttemptId,
        execution: WorkExecutionId,
        pages: Vec<WorkPageFrame>,
    ) {
        let Some(desk) = self.owner(profile, work) else {
            return;
        };
        for page in pages {
            let Some(frame) = page.frame else {
                continue;
            };
            let record = WorkFrameRecord {
                work,
                execution,
                attempt,
                step: page.step,
                url: page.url,
                generation: u32::try_from(frame.generation).unwrap_or(u32::MAX),
                width: frame.width,
                height: frame.height,
            };
            if self.put(profile, desk, &record, &frame.png) {
                self.remember_stored(profile, work, desk, record);
            }
        }
    }
    pub(crate) fn read(&self, state: &WorkRuntimeProjection) -> Vec<WorkSignalV1> {
        let Ok(mut observers) = self.observers.lock() else {
            return Vec::new();
        };
        observers.retain(|_, observer| observer.is_alive());
        observers
            .values()
            .filter_map(WorkAttemptObserver::latest)
            .filter(|signal| current(signal, state))
            .collect()
    }
    pub(crate) fn desk_pages(&self, state: &WorkRuntimeProjection) -> Vec<WorkPageV1> {
        let tracked = self.page_observers.lock().is_ok_and(|observers| {
            observers
                .values()
                .any(|(_, observer)| observer.scope() == (state.work.profile, state.work.id))
        });
        if tracked {
            self.read_pages(state)
        } else {
            Vec::new()
        }
    }
    pub(crate) fn read_pages(&self, state: &WorkRuntimeProjection) -> Vec<WorkPageV1> {
        let retired = self.retired.read().unwrap_or_else(|p| p.into_inner());
        if retired.contains(&state.work.profile) {
            return Vec::new();
        }
        let (Ok(mut observers), Ok(mut pages)) = (self.page_observers.lock(), self.pages.lock())
        else {
            return Vec::new();
        };
        for (attempt, (execution, observer)) in observers.iter() {
            if observer.scope() != (state.work.profile, state.work.id) {
                continue;
            }
            let mut opened = observer.pages();
            if opened.is_empty() {
                continue;
            }
            // A page a long run let go keeps its last frame until it is stored.
            if let (Some((_, known)), Ok(persisted)) = (pages.get(attempt), self.persisted.lock()) {
                let dropped: Vec<WorkPageFrame> = known
                    .iter()
                    .filter(|page| {
                        !opened.iter().any(|open| open.step == page.step)
                            && page.frame.as_ref().is_some_and(|frame| {
                                !persisted.contains(&(*attempt, page.step, frame.generation))
                            })
                    })
                    .take(MAX_ATTEMPT_PAGES.saturating_sub(opened.len()))
                    .cloned()
                    .map(|page| WorkPageFrame {
                        live: false,
                        ..page
                    })
                    .collect();
                opened.extend(dropped);
            }
            self.cache_pages(
                (state.work.profile, state.work.id),
                *attempt,
                *execution,
                opened,
                &mut pages,
            );
        }
        // Consume the final update before releasing a completed mailbox.
        observers.retain(|_, (_, observer)| {
            observer.is_alive() || observer.scope() != (state.work.profile, state.work.id)
        });
        let executions: Vec<_> = state.executions.iter().map(|e| e.id).collect();
        let profile = state.work.profile;
        let work = state.work.id;
        let mut owners = self.page_owners.lock().unwrap_or_else(|p| p.into_inner());
        pages.retain(|attempt, (execution, _)| {
            owners
                .get(attempt)
                .is_some_and(|owner| *owner != (profile, work) || executions.contains(execution))
        });
        owners.retain(|attempt, _| pages.contains_key(attempt));
        drop(owners);
        let mut live: Vec<WorkPageV1> = pages
            .iter()
            .filter(|(_, (execution, _))| executions.contains(execution))
            .flat_map(|(attempt, (execution, opened))| {
                opened.iter().map(|page| WorkPageV1 {
                    execution: *execution,
                    attempt: *attempt,
                    step: page.step,
                    url: page.url.clone(),
                    live: page.live,
                    frame: page.frame.as_ref().map(|frame| WorkPageFrameV1 {
                        generation: u32::try_from(frame.generation).unwrap_or(u32::MAX),
                        width: frame.width,
                        height: frame.height,
                    }),
                    part: None,
                    title: None,
                })
            })
            .collect();
        self.persist(profile, work, &pages);
        let mut stored = self.stored_records(state);
        stored.retain(|record| {
            executions.contains(&record.execution)
                && !live
                    .iter()
                    .any(|page| page.attempt == record.attempt && page.step == record.step)
        });
        live.extend(stored.into_iter().map(|record| WorkPageV1 {
            execution: record.execution,
            attempt: record.attempt,
            step: record.step,
            url: record.url,
            live: false,
            frame: Some(WorkPageFrameV1 {
                generation: record.generation,
                width: record.width,
                height: record.height,
            }),
            part: None,
            title: None,
        }));
        owned(state, &mut live);
        live
    }
    /// Writes the last frame of every settled page once, then remembers it.
    fn persist(
        &self,
        profile: ProfileId,
        work: WorkId,
        pages: &BTreeMap<WorkAttemptId, (WorkExecutionId, Vec<WorkPageFrame>)>,
    ) {
        self.persist_at(profile, work, pages, Instant::now());
    }
    fn persist_at(
        &self,
        profile: ProfileId,
        work: WorkId,
        pages: &BTreeMap<WorkAttemptId, (WorkExecutionId, Vec<WorkPageFrame>)>,
        now: Instant,
    ) {
        let Some(desk) = self.owner(profile, work) else {
            return;
        };
        let Ok(mut retry_after) = self.retry_after.lock() else {
            return;
        };
        retry_after.retain(|(attempt, step, generation), _| {
            pages.get(attempt).is_some_and(|(_, opened)| {
                opened.iter().any(|page| {
                    page.step == *step
                        && page
                            .frame
                            .as_ref()
                            .is_some_and(|frame| frame.generation == *generation)
                })
            })
        });
        let Ok(mut persisted) = self.persisted.lock() else {
            return;
        };
        persisted.retain(|(attempt, step, generation)| {
            pages.get(attempt).is_some_and(|(_, opened)| {
                opened.iter().any(|page| {
                    page.step == *step
                        && page
                            .frame
                            .as_ref()
                            .is_some_and(|frame| frame.generation == *generation)
                })
            })
        });
        let Ok(owners) = self.page_owners.lock() else {
            return;
        };
        for (attempt, (execution, opened)) in pages {
            if owners.get(attempt) != Some(&(profile, work)) {
                continue;
            }
            for page in opened.iter().filter(|page| !page.live) {
                let Some(frame) = &page.frame else {
                    continue;
                };
                let key = (*attempt, page.step, frame.generation);
                if persisted.contains(&key) {
                    continue;
                }
                if retry_after.get(&key).is_some_and(|retry| now < *retry) {
                    continue;
                }
                if !retry_after.contains_key(&key) && retry_after.len() >= MAX_FRAME_RETRIES {
                    continue;
                }
                let record = WorkFrameRecord {
                    work,
                    execution: *execution,
                    attempt: *attempt,
                    step: page.step,
                    url: page.url.clone(),
                    generation: u32::try_from(frame.generation).unwrap_or(u32::MAX),
                    width: frame.width,
                    height: frame.height,
                };
                if self.put(profile, desk, &record, &frame.png) {
                    persisted.insert(key);
                    retry_after.remove(&key);
                    self.remember_stored(profile, work, desk, record);
                } else {
                    retry_after.insert(key, now + FRAME_RETRY_DELAY);
                }
            }
        }
    }
    fn work_request(
        &self,
        profile: ProfileId,
        request: WorkRequest,
    ) -> Result<WorkReply, WorkError> {
        let store = self.frames.as_ref().ok_or(WorkError::Unavailable)?;
        let (done, receive) = std::sync::mpsc::sync_channel(1);
        store.work_document(
            profile,
            request,
            Box::new(move |result| {
                let _ = done.try_send(result);
            }),
        )?;
        #[cfg(test)]
        if self.wait_for_store_completion {
            return receive.recv().map_err(|_| WorkError::Unavailable)?;
        }
        receive
            .recv_timeout(STORE_TIMEOUT)
            .map_err(|_| WorkError::Unavailable)?
    }

    fn call(&self, profile: ProfileId, call: DeskCall) -> Option<DeskReply> {
        let WorkReply::Desk(reply) = self
            .work_request(
                profile,
                WorkRequest::Desk {
                    call,
                    space_available: false,
                },
            )
            .ok()?
        else {
            return None;
        };
        Some(reply)
    }

    fn owner(&self, profile: ProfileId, objective: WorkId) -> Option<WorkEnvironmentId> {
        let DeskReply::Owner(desk) = self.call(profile, DeskCall::AgentOwnerOf { objective })?
        else {
            return None;
        };
        desk
    }

    fn put(
        &self,
        profile: ProfileId,
        desk: WorkEnvironmentId,
        record: &WorkFrameRecord,
        png: &[u8],
    ) -> bool {
        if png.len() > zephium_core::work::desk::MAX_DESK_PICTURE_BYTES {
            return false;
        }
        let node = DeskPictureNode::Frame {
            attempt: record.attempt,
            step: record.step,
        };
        matches!(
            self.call(
                profile,
                DeskCall::PicturePut {
                    key: DeskPictureKey {
                        environment: desk,
                        node
                    },
                    mime: DeskPictureMime::Png,
                    bytes: png.to_vec(),
                }
            ),
            Some(DeskReply::PictureStored { .. })
        )
    }

    fn remember_stored(
        &self,
        profile: ProfileId,
        work: WorkId,
        desk: WorkEnvironmentId,
        record: WorkFrameRecord,
    ) {
        if let Ok(mut stored) = self.stored.lock() {
            if let Some(cached) = stored
                .get_mut(&(profile, work))
                .filter(|cached| cached.desk == desk)
            {
                cached
                    .frames
                    .retain(|old| old.attempt != record.attempt || old.step != record.step);
                cached.frames.push(record);
            }
        }
    }

    fn stored_records(&self, state: &WorkRuntimeProjection) -> Vec<WorkFrameRecord> {
        let profile = state.work.profile;
        let work = state.work.id;
        let Some(desk) = self.owner(profile, work) else {
            return Vec::new();
        };
        let key = (profile, work);
        if let Some(cached) = self.stored.lock().ok().and_then(|stored| {
            stored
                .get(&key)
                .filter(|record| record.desk == desk)
                .map(|record| record.frames.clone())
        }) {
            return cached;
        }
        let pictures = match self.call(profile, DeskCall::PictureList { environment: desk }) {
            Some(DeskReply::Pictures(pictures) | DeskReply::PicturesWithHeld { pictures, .. }) => {
                pictures
            }
            _ => return Vec::new(),
        };
        let mut frames = Vec::new();
        for picture in pictures {
            let DeskPictureNode::Frame { attempt, step } = picture.node else {
                continue;
            };
            let Some((execution, url)) = frame_step(state, attempt, step) else {
                continue;
            };
            let Some(DeskReply::Picture { bytes, mime }) = self.call(
                profile,
                DeskCall::PictureRead {
                    environment: desk,
                    name: picture.name,
                },
            ) else {
                continue;
            };
            let format = match mime {
                DeskPictureMime::Png => image::ImageFormat::Png,
                DeskPictureMime::Jpeg => image::ImageFormat::Jpeg,
            };
            let Ok((width, height)) =
                image::ImageReader::with_format(std::io::Cursor::new(bytes.0), format)
                    .into_dimensions()
            else {
                continue;
            };
            frames.push(WorkFrameRecord {
                work,
                execution,
                attempt,
                step,
                url: url.to_owned(),
                generation: 0,
                width,
                height,
            });
        }
        if let Ok(mut stored) = self.stored.lock() {
            if stored.len() >= MAX_STORED_WORKS && !stored.contains_key(&key) {
                stored.pop_first();
            }
            stored.insert(
                key,
                StoredFrames {
                    desk,
                    frames: frames.clone(),
                },
            );
        }
        frames
    }

    pub(crate) fn forget_desks(
        &self,
        profile: ProfileId,
        erasure: &zephium_core::work::desk::DeskErasure,
    ) {
        if let Ok(mut stored) = self.stored.lock() {
            stored.retain(|(owner, work), frames| {
                *owner != profile
                    || !(erasure.works.contains(work) || erasure.desks.contains(&frames.desk))
            });
        }
        if erasure.works.is_empty() {
            return;
        }
        let mut attempts = BTreeSet::new();
        let erased =
            |owner: (ProfileId, WorkId)| owner.0 == profile && erasure.works.contains(&owner.1);
        if let Ok(mut watched) = self.page_observers.lock() {
            watched.retain(|id, (_, pages)| {
                let gone = erased(pages.scope());
                if gone {
                    attempts.insert(*id);
                }
                !gone
            });
        }
        if let Ok(mut owners) = self.page_owners.lock() {
            owners.retain(|id, owner| {
                let gone = erased(*owner);
                if gone {
                    attempts.insert(*id);
                }
                !gone
            });
        }
        if let Ok(mut observers) = self.observers.lock() {
            observers.retain(|id, _| !attempts.contains(id));
        }
        if let Ok(mut pages) = self.pages.lock() {
            pages.retain(|id, _| !attempts.contains(id));
        }
        if let Ok(mut persisted) = self.persisted.lock() {
            persisted.retain(|(id, _, _)| !attempts.contains(id));
        }
        if let Ok(mut retry) = self.retry_after.lock() {
            retry.retain(|(id, _, _), _| !attempts.contains(id));
        }
    }

    pub(crate) fn frame(
        &self,
        attempt: WorkAttemptId,
        step: WorkStepId,
        generation: u32,
    ) -> Option<FrameSource> {
        let retired = self.retired.read().unwrap_or_else(|p| p.into_inner());
        let owner = self.page_owners.lock().ok()?.get(&attempt).copied();
        if let Some((profile, work)) = owner.filter(|(profile, _)| !retired.contains(profile)) {
            if let Some(pixels) = self.pages.lock().ok().and_then(|pages| {
                pages
                    .get(&attempt)?
                    .1
                    .iter()
                    .find(|page| page.step == step)?
                    .frame
                    .as_ref()
                    .filter(|frame| {
                        u32::try_from(frame.generation).unwrap_or(u32::MAX) == generation
                    })
                    .map(|frame| frame.png.clone())
            }) {
                return Some(FrameSource::Live(profile, work, pixels));
            }
        }
        let stored = self.stored.lock().ok()?;
        let ((profile, _), stored) = stored.iter().find(|((profile, _), stored)| {
            !retired.contains(profile)
                && stored.frames.iter().any(|frame| {
                    frame.attempt == attempt && frame.step == step && frame.generation == generation
                })
        })?;
        let name = DeskPictureName::of(&DeskPictureNode::Frame { attempt, step }).ok()?;
        Some(FrameSource::Stored(*profile, stored.desk, name))
    }
}

fn frame_step(
    state: &WorkRuntimeProjection,
    attempt: WorkAttemptId,
    step: WorkStepId,
) -> Option<(WorkExecutionId, &str)> {
    state.executions.iter().find_map(|execution| {
        if !execution.attempts.iter().any(|entry| entry.id == attempt) {
            return None;
        }
        let fact = execution.steps.iter().find(|entry| entry.id == step)?;
        match &fact.kind {
            WorkStepKindV1::Read { url, .. } => Some((execution.id, url.as_str())),
            _ => None,
        }
    })
}

/// Each page's reader and title, from its step: the part it works for, or
/// none for the lead's own read.
fn owned(state: &WorkRuntimeProjection, pages: &mut [WorkPageV1]) {
    for page in pages {
        let Some(step) = state
            .executions
            .iter()
            .find(|execution| execution.id == page.execution)
            .and_then(|execution| execution.steps.iter().find(|step| step.id == page.step))
        else {
            continue;
        };
        page.part = step.part;
        page.title = step
            .local
            .as_ref()
            .and_then(|local| local.page_title.clone())
            .filter(|_| step.account.is_none());
    }
}

fn current(signal: &WorkSignalV1, state: &WorkRuntimeProjection) -> bool {
    signal.version == 1
        && signal.profile == state.work.profile.to_string()
        && signal.work == state.work.id
        && signal.basis_revision == state.work.revision
        && !state.interrupted.contains(&signal.execution)
        && state
            .owners
            .iter()
            .any(|entry| entry.execution == signal.execution && entry.owner == signal.owner)
        && state.executions.iter().any(|execution| {
            execution.id == signal.execution
                && matches!(
                    execution.status,
                    WorkExecutionStatus::Running | WorkExecutionStatus::CancelRequested
                )
                && execution.attempts.iter().any(|attempt| {
                    attempt.id == signal.attempt
                        && attempt.node == signal.node
                        && attempt.status == WorkAttemptStatus::Running
                })
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn canvas() -> (
        tempfile::TempDir,
        WorkActivity,
        ProfileId,
        WorkId,
        WorkEnvironmentId,
        (WorkAttemptId, WorkExecutionId, WorkStepId),
    ) {
        use zephium_core::ids::SpaceId;
        use zephium_core::profiles::ProfileKind;
        use zephium_core::session::{PersistedProfile, PersistedSpace, SessionState};
        use zephium_core::work::environment::{
            WorkEnvironmentCall, WorkEnvironmentEdit, WorkEnvironmentIntent,
            WorkEnvironmentReference, WorkEnvironmentReply,
        };
        use zephium_core::work::runtime::*;
        use zephium_core::work::{WorkAuthor, WorkCommandId};
        let directory = tempfile::tempdir().unwrap();
        let profile = ProfileId::generate();
        let space = SpaceId::generate();
        let store = Arc::new(SqliteStore::open(directory.path()).unwrap());
        store.save_session(SessionState {
            profiles: vec![PersistedProfile {
                id: profile,
                name: "Personal".into(),
                kind: ProfileKind::Default,
            }],
            spaces: vec![PersistedSpace {
                id: space,
                profile,
                name: "Desk".into(),
                look: Default::default(),
            }],
            active_space: Some(space),
            ..SessionState::default()
        });
        let activity = WorkActivity {
            wait_for_store_completion: true,
            ..WorkActivity::new(Some(store))
        };
        let call = |request| activity.work_request(profile, request).unwrap();
        // Composer reads commit the pending session before looking up its Space.
        assert!(matches!(
            call(WorkRequest::Environment {
                call: WorkEnvironmentCall::ComposerRead { space },
                space_available: true,
                browser_available: false,
                note_available: false,
            }),
            WorkReply::Environment(WorkEnvironmentReply::Composer { .. })
        ));
        let work = WorkId::generate();
        call(WorkRequest::Create {
            author: WorkAuthor::User,
            id: work,
            objective: "Fixture".into(),
        });
        let environment = |intent| {
            call(WorkRequest::Environment {
                call: WorkEnvironmentCall::Command {
                    command: WorkCommandId::generate(),
                    intent,
                },
                space_available: true,
                browser_available: false,
                note_available: false,
            })
        };
        let WorkReply::Environment(WorkEnvironmentReply::Applied { snapshot, .. }) =
            environment(WorkEnvironmentIntent::Create {
                space,
                title: "Desk".into(),
            })
        else {
            panic!("desk created");
        };
        environment(WorkEnvironmentIntent::Edit {
            id: snapshot.id,
            expected: snapshot.revision,
            edit: WorkEnvironmentEdit::Add {
                area: None,
                reference: WorkEnvironmentReference::Objective { objective: work },
            },
        });
        let WorkReply::AgentAdmitted {
            projection,
            receipt,
            ..
        } = call(WorkRequest::RuntimeCommand {
            id: work,
            expected: zephium_core::work::WorkRevision::INITIAL,
            command: WorkCommandId::generate(),
            intent: routine_agent_intent(),
        })
        else {
            panic!("agent admitted");
        };
        let attempt = WorkAttemptId::generate();
        let execution = receipt.execution;
        let node = projection.executions[0].spec.nodes[0].node;
        let WorkReply::RuntimeStarted { projection, .. } = call(WorkRequest::RuntimeUpdate {
            id: work,
            expected: receipt.applied_revision,
            update: WorkRuntimeUpdate::Begin {
                execution,
                attempt,
                node,
            },
        }) else {
            panic!("attempt started");
        };
        let step = WorkStepId::generate();
        call(WorkRequest::RuntimeUpdate {
            id: work,
            expected: projection.work.revision,
            update: WorkRuntimeUpdate::BeginStep {
                execution,
                attempt,
                step: WorkStepFact {
                    id: step,
                    turn: 1,
                    kind: WorkStepKindV1::Read {
                        url: "https://example.com/".to_owned(),
                        collection: None,
                        goal: None,
                        verbatim: None,
                    },
                    status: WorkStepStatus::Running,
                    usage: None,
                    artifacts: Vec::new(),
                    evidence: None,
                    note: None,
                    measurements: None,
                    local: None,
                    account: None,
                    part: None,
                    model_fault: None,
                },
                artifacts: Vec::new(),
                evidence: None,
                file: None,
            },
        });
        (
            directory,
            activity,
            profile,
            work,
            snapshot.id,
            (attempt, execution, step),
        )
    }

    fn snapshot_after_saved_edit(
        original: zephium_core::work::artifact::WorkArtifactDataV1,
        edited: zephium_core::work::artifact::WorkArtifactDataV1,
    ) -> zephium_ipc::desk_agent::DeskAgentRequestV1 {
        use crate::desk_agent_projection::{artifact_detail, request, AgentPictures};
        use zephium_core::work::{
            artifact::{WorkArtifactPresentationV1, WorkArtifactV1},
            environment::{WorkEnvironmentCall, WorkEnvironmentReply},
            WorkArtifactId, WorkCommandId, WorkOutputReview,
        };
        let (_directory, activity, profile, work, desk, (attempt, execution, step)) = canvas();
        let submit = |request| activity.work_request(profile, request);
        let call = |request| submit(request).unwrap();
        let state = || match call(WorkRequest::RuntimeRead { id: work }) {
            WorkReply::Runtime(state) => state,
            _ => panic!("runtime read"),
        };
        let update = |update| {
            call(WorkRequest::RuntimeUpdate {
                id: work,
                expected: state().work.revision,
                update,
            })
        };
        update(WorkRuntimeUpdate::SettleStep {
            execution,
            attempt,
            step,
            status: WorkStepStatus::Cancelled,
            usage: Some(WorkUsage::default()),
            artifacts: vec![],
            evidence: None,
            file: None,
            note: None,
            measurements: None,
        });
        let id = WorkArtifactId::generate();
        let artifact = WorkArtifactV1 {
            version: 1,
            id,
            execution,
            attempt,
            node: state().executions[0].attempts[0].node,
            output: "Result".into(),
            title: "Meeting notes".into(),
            data: original,
            review: WorkOutputReview::SourceMappedNeedsReview,
            presentation: WorkArtifactPresentationV1::Automatic,
            general_knowledge: true,
            evidence: vec![],
            part: None,
            revises: None,
        };
        for (kind, artifacts) in [
            (WorkStepKindV1::Publish, vec![artifact]),
            (
                WorkStepKindV1::Finish {
                    budget_ended: false,
                    answered: false,
                    followups: vec![],
                    title: None,
                },
                vec![],
            ),
        ] {
            update(WorkRuntimeUpdate::BeginStep {
                execution,
                attempt,
                step: WorkStepFact {
                    id: WorkStepId::generate(),
                    turn: 2,
                    kind,
                    status: WorkStepStatus::Succeeded,
                    artifacts: artifacts.iter().map(|a| a.id).collect(),
                    evidence: None,
                    usage: None,
                    note: None,
                    local: None,
                    measurements: None,
                    account: None,
                    part: None,
                    model_fault: None,
                },
                artifacts,
                evidence: None,
                file: None,
            });
        }
        update(WorkRuntimeUpdate::Settle {
            execution,
            attempt,
            status: WorkAttemptStatus::Succeeded,
            usage: Some(WorkUsage::default()),
            artifacts: vec![],
            intervention: None,
        });
        call(WorkRequest::RuntimeCommand {
            id: work,
            expected: state().work.revision,
            command: WorkCommandId::generate(),
            intent: WorkRuntimeIntent::EditArtifact {
                execution,
                artifact: id,
                data: edited.clone(),
                evidence: vec![],
            },
        });
        let WorkReply::Environment(WorkEnvironmentReply::Snapshot { snapshot }) =
            call(WorkRequest::Environment {
                call: WorkEnvironmentCall::Read { id: desk },
                space_available: true,
                browser_available: false,
                note_available: false,
            })
        else {
            panic!("desk read")
        };
        let WorkReply::Desk(DeskReply::Agents(mut records)) = call(WorkRequest::Desk {
            call: DeskCall::AgentRead {
                environment: desk,
                space: snapshot.space,
                work: Some(work),
            },
            space_available: true,
        }) else {
            panic!("agent read")
        };
        let record = records.records.pop().unwrap();
        assert!(record.work.executions[0]
            .user_artifacts
            .iter()
            .any(|entry| entry.artifact == id && entry.edited_data.as_ref() == Some(&edited)));
        let read_artifact = |environment, artifact| WorkRequest::Desk {
            call: DeskCall::AgentArtifact {
                environment,
                space: snapshot.space,
                work,
                execution,
                artifact,
            },
            space_available: true,
        };
        let WorkReply::Desk(DeskReply::AgentArtifact(data)) = call(read_artifact(desk, id)) else {
            panic!("artifact read");
        };
        assert!(*data == edited);
        if let zephium_core::work::artifact::WorkArtifactDataV1::Document { paragraphs, .. } =
            &edited
        {
            let detail = artifact_detail(&data).unwrap();
            assert!(matches!(
                detail,
                zephium_core::work::artifact::WorkArtifactDataV1::Document { paragraphs: full, .. }
                    if full.len() == paragraphs.len() && full[0] == paragraphs[0].trim_end()
            ));
        }
        for mismatched in [
            read_artifact(zephium_core::work::WorkEnvironmentId::generate(), id),
            read_artifact(desk, WorkArtifactId::generate()),
        ] {
            assert!(matches!(submit(mismatched), Err(WorkError::NotFound)));
        }
        request(
            record,
            &AgentPictures {
                profile,
                desk,
                pictures: &[],
                pages: &[],
                home: None,
                live: &[],
                tabs: &[],
            },
        )
    }

    #[test]
    fn desk_reply_includes_the_persons_saved_point() {
        use zephium_core::work::artifact::WorkArtifactDataV1;
        let reply = |point: &str| WorkArtifactDataV1::Reply {
            headline: "Meeting notes".into(),
            text: "The team agreed on a date.".into(),
            figures: vec![],
            points: vec![point.into()],
        };
        let edited_point = "Meet on Thursday.";
        let snapshot = snapshot_after_saved_edit(reply("Meet on Tuesday."), reply(edited_point));
        let wire = serde_json::to_string(&snapshot).unwrap();
        assert!(
            wire.contains(edited_point),
            "the saved point is absent from the desk response"
        );
    }

    #[test]
    fn desk_counts_a_saved_document_when_its_detail_exceeds_the_wire_limit() {
        use zephium_core::work::artifact::WorkArtifactDataV1;
        use zephium_ipc::desk_agent::{DeskAgentMadeKindV1, DeskAgentMadeWithheldV1};
        let document = |paragraphs| WorkArtifactDataV1::Document {
            paragraphs,
            formatted: None,
        };
        let paragraph = "These are the meeting notes. ".repeat(60);
        let snapshot = snapshot_after_saved_edit(
            document(vec!["First draft.".into()]),
            document(vec![paragraph; 10]),
        );
        let [item] = snapshot.made.as_slice() else {
            panic!("the saved document must remain in the snapshot");
        };
        assert!(matches!(item.kind, DeskAgentMadeKindV1::Document));
        assert_eq!(item.title, "Meeting notes");
        assert!(item.summary.starts_with("These are the meeting notes."));
        assert_eq!(item.withheld, Some(DeskAgentMadeWithheldV1::Size));
        assert!(item.data.is_none());
        assert_eq!(snapshot.omitted.made, 0);
    }

    fn pixels(value: u8) -> Vec<u8> {
        let mut bytes = std::io::Cursor::new(Vec::new());
        image::RgbImage::from_pixel(4, 2, image::Rgb([value; 3]))
            .write_to(&mut bytes, image::ImageFormat::Png)
            .unwrap();
        bytes.into_inner()
    }

    fn fixture_page(step: WorkStepId, generation: u64) -> WorkPageFrame {
        WorkPageFrame {
            step,
            url: "https://example.com/".into(),
            live: false,
            frame: Some(Arc::new(zephium_agentic::WorkBrowserFrame {
                generation,
                width: 4,
                height: 2,
                png: Arc::new(pixels(generation as u8)),
            })),
        }
    }

    fn picture(
        activity: &WorkActivity,
        profile: ProfileId,
        desk: WorkEnvironmentId,
        attempt: WorkAttemptId,
        step: WorkStepId,
    ) -> Option<Vec<u8>> {
        let name = DeskPictureName::of(&DeskPictureNode::Frame { attempt, step }).unwrap();
        match activity.work_request(
            profile,
            WorkRequest::Desk {
                call: DeskCall::PictureRead {
                    environment: desk,
                    name,
                },
                space_available: false,
            },
        ) {
            Ok(WorkReply::Desk(DeskReply::Picture { bytes, .. })) => Some(bytes.0),
            Err(WorkError::NotFound | WorkError::ProfileUnavailable) => None,
            Err(error) => panic!("picture read failed: {error:?}"),
            Ok(_) => panic!("expected a picture reply"),
        }
    }

    #[test]
    fn evicted_mailbox_preserves_the_newest_frame_under_its_real_desk() {
        let (_directory, activity, profile, work, desk, (attempt, execution, step)) = canvas();
        assert_eq!(activity.owner(profile, work), Some(desk));
        for generation in [1, 2] {
            activity.persist_evicted(
                profile,
                work,
                attempt,
                execution,
                vec![fixture_page(step, generation)],
            );
        }
        assert_eq!(
            picture(&activity, profile, desk, attempt, step),
            Some(pixels(2))
        );
        assert!(picture(&activity, ProfileId::generate(), desk, attempt, step).is_none());
        assert!(picture(
            &activity,
            profile,
            WorkEnvironmentId::generate(),
            attempt,
            step
        )
        .is_none());
    }

    #[test]
    fn a_failed_frame_write_retains_pixels_and_retries_after_the_backoff() {
        let (directory, activity, profile, work, desk, (attempt, execution, step)) = canvas();
        let root = directory.path().join("desk-pictures");
        std::fs::write(&root, b"blocked").unwrap();
        let pages = BTreeMap::from([(attempt, (execution, vec![fixture_page(step, 1)]))]);
        *activity.pages.lock().unwrap() = pages.clone();
        activity
            .page_owners
            .lock()
            .unwrap()
            .insert(attempt, (profile, work));
        let now = Instant::now();
        activity.persist_at(profile, work, &pages, now);
        assert!(activity.persisted.lock().unwrap().is_empty());
        assert_eq!(
            activity
                .retry_after
                .lock()
                .unwrap()
                .get(&(attempt, step, 1)),
            Some(&(now + FRAME_RETRY_DELAY))
        );
        assert!(
            matches!(activity.frame(attempt, step, 1), Some(FrameSource::Live(owner, objective, frame))
            if owner == profile && objective == work && frame.as_ref() == &pixels(1))
        );
        std::fs::remove_file(root).unwrap();
        activity.persist_at(
            profile,
            work,
            &pages,
            now + FRAME_RETRY_DELAY - Duration::from_millis(1),
        );
        assert!(picture(&activity, profile, desk, attempt, step).is_none());
        activity.persist_at(profile, work, &pages, now + FRAME_RETRY_DELAY);
        assert_eq!(
            picture(&activity, profile, desk, attempt, step),
            Some(pixels(1))
        );
        assert!(activity
            .persisted
            .lock()
            .unwrap()
            .contains(&(attempt, step, 1)));
    }

    #[test]
    fn profile_retirement_clears_completed_cached_pages_after_other_owners_are_evicted() {
        let activity = WorkActivity::new(None);
        let profile = ProfileId::from(77);
        let attempt = WorkAttemptId::from(1);
        let step = WorkStepId::from(2);
        activity.cache_pages(
            (profile, WorkId::from(4)),
            attempt,
            WorkExecutionId::from(3),
            vec![WorkPageFrame {
                step,
                url: "https://fixture.invalid/private".into(),
                live: false,
                frame: Some(Arc::new(zephium_agentic::WorkBrowserFrame {
                    generation: 1,
                    width: 1,
                    height: 1,
                    png: Arc::new(b"private pixels".to_vec()),
                })),
            }],
            &mut activity.pages.lock().unwrap(),
        );
        assert!(activity.page_observers.lock().unwrap().is_empty());
        assert!(activity.stored.lock().unwrap().is_empty());
        assert!(activity.frame(attempt, step, 1).is_some());
        activity.retire_profile(profile).unwrap();
        assert!(activity.frame(attempt, step, 1).is_none());
        assert!(activity.pages.lock().unwrap().is_empty());
        assert!(activity.page_owners.lock().unwrap().is_empty());
    }

    #[test]
    fn a_lost_desk_invalidates_the_cached_legacy_route() {
        let activity = WorkActivity::new(None);
        let profile = ProfileId::from(1);
        let work = WorkId::from(2);
        let desk = WorkEnvironmentId::from(3);
        let attempt = WorkAttemptId::from(4);
        let step = WorkStepId::from(5);
        activity.stored.lock().unwrap().insert(
            (profile, work),
            StoredFrames {
                desk,
                frames: vec![WorkFrameRecord {
                    work,
                    execution: WorkExecutionId::from(6),
                    attempt,
                    step,
                    url: String::new(),
                    generation: 0,
                    width: 4,
                    height: 2,
                }],
            },
        );
        assert!(
            matches!(activity.frame(attempt, step, 0), Some(FrameSource::Stored(owner, id, _)) if owner == profile && id == desk)
        );
        activity.forget_desks(
            ProfileId::from(2),
            &zephium_core::work::desk::DeskErasure {
                desks: vec![desk],
                ..Default::default()
            },
        );
        assert!(activity.frame(attempt, step, 0).is_some());
        activity.forget_desks(
            profile,
            &zephium_core::work::desk::DeskErasure {
                desks: vec![desk],
                ..Default::default()
            },
        );
        assert!(activity.frame(attempt, step, 0).is_none());
    }
}
