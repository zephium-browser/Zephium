pub mod automations;
use super::*;
use std::io::{self, Write};
use tokio::sync::{watch, Semaphore};
use zephium_app::{
    system::{
        coordinator::{self, WorkerProfile},
        ProfileSystem,
    },
    SharedStore,
};
use zephium_core::{
    areas::FolderConnection,
    ids::SpaceId,
    resources::*,
    tasks::{SystemEvent, TaskDetail},
};
use zephium_ipc::{system::*, ProfileKindView, ProfilesView, SpaceView};
static ADMISSION: Semaphore = Semaphore::const_new(4);

pub(crate) struct Workers {
    monitors: automations::Monitors,
    profiles: Mutex<Option<watch::Sender<Arc<[WorkerProfile]>>>>,
    observed: watch::Receiver<Arc<[WorkerProfile]>>,
    pub needs: Arc<zephium_app::control::ControlNeeds>,
    coordinator: Mutex<Option<tokio::task::JoinHandle<bool>>>,
    notices: tokio::task::JoinHandle<()>,
}
impl Workers {
    pub fn start(
        store: SharedStore,
        agents: Arc<zephium_app::agent_sessions::AgentSessions>,
        events: Events,
        ledger: OperationLedger,
        needs: Arc<zephium_app::control::ControlNeeds>,
    ) -> Self {
        let (profiles, rx) = watch::channel(Arc::from([]));
        let (roster, observed) = coordinator::Roster::watched(rx);
        let bus = &*zephium_app::system::events::EVENTS;
        let mut notices = bus.subscribe();
        let subscriber = events.clone();
        let notices = tokio::spawn(async move {
            loop {
                while let Some((profile, notice)) = notices.notice().await {
                    use zephium_app::system::events::Notice;
                    let topics: &[_] = match notice {
                        Notice::Tasks => &[SystemTopicV1::Tasks, SystemTopicV1::Inbox],
                        Notice::Domain(event) => event_topics(event),
                    };
                    if !subscriber.send(Event::System(profile, topics.to_vec())) {
                        return;
                    }
                }
                notices = bus.subscribe();
                if !subscriber.send(Event::SystemResync) {
                    return;
                }
            }
        });
        let controls = needs.clone();
        let coordinator = tokio::spawn(async move {
            coordinator::run(
                store,
                agents,
                controls,
                roster,
                std::env::home_dir(),
                |p, t, title| {
                    events.send(Event::Reminder(p, t, title.to_string()));
                },
                |p, op| receipts::settle(&ledger, p, &events, op),
            )
            .await
            .is_ok()
        });
        Self {
            monitors: Default::default(),
            profiles: Mutex::new(Some(profiles)),
            observed,
            needs,
            coordinator: Mutex::new(Some(coordinator)),
            notices,
        }
    }
    pub(super) fn follow(
        &self,
        app: &Arc<Services>,
        roster: &ProfilesView,
        areas: &[(ProfileId, SpaceId, String)],
    ) {
        if let Ok(guard) = self.profiles.lock()
            && let Some(tx) = guard.as_ref()
        {
            let next = persistent_profiles(roster, areas);
            self.monitors.follow(app, &next);
            tx.send_if_modified(|r| {
                if r.as_ref() == next {
                    return false;
                }
                *r = next.into();
                true
            });
        }
    }
    pub async fn retire(&self, profile: ProfileId) -> bool {
        if !self.monitors.retire(profile).await {
            return false;
        }
        let mut observed = self.observed.clone();
        let desired = {
            let Ok(guard) = self.profiles.lock() else {
                return false;
            };
            let Some(tx) = guard.as_ref() else {
                return false;
            };
            tx.send_modify(|roster| {
                *roster = roster
                    .iter()
                    .filter(|r| r.profile != profile)
                    .cloned()
                    .collect::<Vec<_>>()
                    .into()
            });
            tx.subscribe()
        };
        matches!(
            tokio::time::timeout(
                std::time::Duration::from_secs(30),
                observed.wait_for(|r| Arc::ptr_eq(r, &desired.borrow())
                    && !r.iter().any(|p| p.profile == profile))
            )
            .await,
            Ok(Ok(_))
        )
    }
    pub async fn shutdown(&self) -> bool {
        let clean = self.monitors.shutdown().await;
        self.notices.abort();
        self.needs.shutdown();
        if let Ok(mut guard) = self.profiles.lock() {
            guard.take();
        }
        let task = self.coordinator.lock().ok().and_then(|mut t| t.take());
        let Some(task) = task else { return false };
        matches!(
            tokio::time::timeout(std::time::Duration::from_secs(8), task).await,
            Ok(Ok(true))
        ) && clean
    }
}
fn persistent_profiles(
    roster: &ProfilesView,
    areas: &[(ProfileId, SpaceId, String)],
) -> Vec<WorkerProfile> {
    roster
        .profiles
        .iter()
        .filter(|p| p.kind != ProfileKindView::Incognito)
        .filter_map(|p| {
            let profile = ProfileId::parse(&p.id)?;
            Some(WorkerProfile {
                profile,
                areas: areas
                    .iter()
                    .filter(|(p, _, _)| *p == profile)
                    .map(|(_, id, n)| (*id, n.clone()))
                    .collect(),
            })
        })
        .collect()
}

struct Scope {
    profile: ProfileId,

    spaces: Vec<SpaceView>,
}
fn event_topics(event: SystemEvent) -> &'static [SystemTopicV1] {
    use SystemEvent::*;
    use SystemTopicV1::*;
    match event {
        TaskCreated { .. } | TaskStateChanged { .. } | AgentFinished { .. } => {
            &[Tasks, Inbox, Areas]
        }
        TaskDue { .. } => &[Tasks],
        InboxCreated { .. } | InboxAnswered { .. } => &[Inbox],
        GithubUpdate { .. } => &[Github, Tasks, Inbox],
    }
}

fn permit() -> Result<tokio::sync::SemaphorePermit<'static>, ResourceError> {
    ADMISSION.try_acquire().map_err(|_| ResourceError::Capacity)
}

pub(super) fn within_budget(value: &impl Serialize) -> bool {
    struct Remaining(usize);
    impl Write for Remaining {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.0 = self
                .0
                .checked_sub(bytes.len())
                .ok_or(io::ErrorKind::FileTooLarge)?;
            Ok(bytes.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    serde_json::to_writer(Remaining(MAX_SYSTEM_PAYLOAD_BYTES), value).is_ok()
}

fn checked_request(value: &impl Serialize, valid: bool) -> Result<(), ResourceError> {
    if !valid || !within_budget(value) {
        return Err(ResourceError::Invalid);
    }
    Ok(())
}

fn area_error(error: ResourceError) -> AreaErrorV1 {
    match error {
        ResourceError::Private => AreaErrorV1::Private,
        ResourceError::Invalid => AreaErrorV1::Invalid,
        ResourceError::Capacity => AreaErrorV1::Capacity,
        ResourceError::NotFound => AreaErrorV1::NotFound,
        _ => AreaErrorV1::Unavailable,
    }
}

fn current_scope(app: &Client, profile: ProfileId) -> Result<Scope, ResourceError> {
    if !app.current() || app.owner.profile_id != profile.to_string() {
        return Err(ResourceError::Unavailable);
    }
    if app.owner.private {
        return Err(ResourceError::Private);
    }
    let spaces = app
        .services
        .spaces
        .lock()
        .map_err(|_| ResourceError::Unavailable)?;
    let Some((p, spaces)) = spaces.as_ref().filter(|(p, _)| *p == profile) else {
        return Err(ResourceError::Unavailable);
    };
    Ok(Scope {
        profile: *p,
        spaces: spaces.clone(),
    })
}
fn caller_scope(app: &Client, expected: &str) -> Result<Scope, ResourceError> {
    current_scope(
        app,
        ProfileId::parse(expected).ok_or(ResourceError::Invalid)?,
    )
}
fn invalidate(app: &Client, profile: ProfileId, topics: &[SystemTopicV1]) {
    app.services
        .events
        .send(Event::System(profile, topics.to_vec()));
}

/// Only the trusted window may supply the result of its native folder picker.
pub async fn area_call(
    caller: &Client,
    expected_profile: String,
    call: AreaCallV1,
    picked: Option<std::path::PathBuf>,
) -> AreaReplyV1 {
    let result = async {
        let scope = caller_scope(caller, &expected_profile).map_err(area_error)?;
        checked_request(&call, call.validate()).map_err(area_error)?;
        let permit = permit().map_err(area_error)?;
        let folder = if let AreaCallV1::PickFolder { space } = &call {
            if !scope.spaces.iter().any(|view| view.id == space.to_string()) {
                return Err(AreaErrorV1::NotFound);
            }
            let path = picked.ok_or(AreaErrorV1::Cancelled)?;
            Some(pick_folder(caller, path, scope.profile).await?)
        } else if picked.is_some() {
            return Err(AreaErrorV1::Invalid);
        } else {
            None
        };
        let app = caller.clone();
        tokio::task::spawn_blocking(move || {
            let _permit = permit;
            let scope = current_scope(&app, scope.profile).map_err(area_error)?;
            let store: SharedStore = app.services.store.clone();
            let system = ProfileSystem {
                store: &store,
                profile: scope.profile,
            };
            let reply = system.area_call(call, &scope.spaces, |_| {
                folder.ok_or(AreaErrorV1::Unavailable)
            });
            if matches!(reply, AreaReplyV1::Applied { .. }) {
                coordinator::wake();
                invalidate(&app, scope.profile, &[SystemTopicV1::Areas]);
            }
            current_scope(&app, scope.profile).map_err(area_error)?;
            within_budget(&reply)
                .then_some(reply)
                .ok_or(AreaErrorV1::Capacity)
        })
        .await
        .map_err(|_| AreaErrorV1::Unavailable)?
    }
    .await;
    result.unwrap_or_else(|error| AreaReplyV1::Error { error })
}

async fn pick_folder(
    caller: &Client,
    path: std::path::PathBuf,
    profile: ProfileId,
) -> Result<FolderConnection, AreaErrorV1> {
    let (owner, sessions) = agents::context(caller, "area_call")
        .await
        .map_err(|_| AreaErrorV1::Unavailable)?;
    if owner.profile != profile {
        return Err(AreaErrorV1::Unavailable);
    }
    let picked = work::folders::work_choose_folder(caller, path).await;
    current_scope(caller, profile).map_err(area_error)?;
    let (path, name) = match picked {
        Some(zephium_ipc::WorkFolderAdmitV1::Admitted { path, name }) => (path, name),
        Some(_) => return Err(AreaErrorV1::Invalid),
        None => return Err(AreaErrorV1::Cancelled),
    };
    let picked =
        tokio::task::spawn_blocking(move || sessions.picked(owner, std::path::Path::new(&path)))
            .await
            .map_err(|_| AreaErrorV1::Unavailable)?
            .map_err(|_| AreaErrorV1::Invalid)?;
    let folder = FolderConnection {
        id: zephium_core::ids::ResourceId::generate(),
        path: picked.display,
        name,
    };
    if !(zephium_core::areas::AreaConnections {
        folders: vec![folder.clone()],
        repos: vec![],
    })
    .validate()
    {
        return Err(AreaErrorV1::Invalid);
    }
    Ok(folder)
}

pub(crate) fn inbox_error(error: ResourceError) -> InboxErrorV1 {
    match error {
        ResourceError::Invalid => InboxErrorV1::Invalid,
        ResourceError::Private => InboxErrorV1::Private,
        _ => InboxErrorV1::Unavailable,
    }
}

pub async fn inbox_call(
    caller: &Client,
    expected_profile: String,
    call: InboxCallV1,
) -> InboxReplyV1 {
    let result = async {
        let scope = caller_scope(caller, &expected_profile).map_err(inbox_error)?;
        checked_request(&call, call.validate()).map_err(inbox_error)?;
        let permit = permit().map_err(inbox_error)?;
        let app = caller.clone();
        let runtime = tokio::runtime::Handle::current();
        tokio::task::spawn_blocking(move || {
            let _permit = permit;
            current_scope(&app, scope.profile).map_err(inbox_error)?;
            let store: SharedStore = app.services.store.clone();
            let control = &app.services;
            let system = ProfileSystem {
                store: &store,
                profile: scope.profile,
            };
            if let InboxCallV1::Answer {
                item: zephium_core::inbox::InboxId::Durable(item),
                generation,
                option,
            } = &call
                && system.merge_target(*item, generation, option)?.is_some()
            {
                let outcome = InboxOutcomeV1::Error {
                    error: InboxErrorV1::Unavailable,
                };
                return Ok(InboxReplyV1::Answered {
                    item: zephium_core::inbox::InboxId::Durable(*item),
                    outcome,
                });
            }
            let reservations = receipts::for_inbox(&app.services.ledger, &system, &call)?;
            let mut reply = runtime.block_on(system.inbox_call(
                call,
                &control.workers.needs,
                &control.agents.sessions,
            ));
            receipts::project_inbox(&reservations, &mut reply);
            if matches!(
                reply,
                InboxReplyV1::Answered { .. } | InboxReplyV1::Batch { .. }
            ) {
                coordinator::wake();
                invalidate(
                    &app,
                    scope.profile,
                    &[SystemTopicV1::Automations, SystemTopicV1::Inbox],
                );
            }
            current_scope(&app, scope.profile).map_err(inbox_error)?;
            within_budget(&reply)
                .then_some(reply)
                .ok_or(InboxErrorV1::Unavailable)
        })
        .await
        .map_err(|_| InboxErrorV1::Unavailable)?
    }
    .await;
    result.unwrap_or_else(|error| InboxReplyV1::Error { error })
}
pub(super) fn is_capture(call: &ResourceCall) -> bool {
    matches!(call, ResourceCall::Mutate { command } if matches!(command.intent, ResourceIntent::CaptureTask { .. }))
}

pub(super) fn project_resource(app: &Client, reply: ResourceReply) -> zephium_ipc::ResourceReply {
    use ResourceResponse as R;
    let ResourceReply { profile, response } = reply;
    let response = match response {
        R::TaskDetail { detail } => {
            let TaskDetail {
                row,
                description,
                steps,
                related,
                links,
                github,
                desks,
                sessions,
                reminders,
                repeat,
                context,
                activity,
            } = *detail;
            let sessions = match profile.as_deref().and_then(ProfileId::parse) {
                Some(profile) => match task_sessions(app, profile, row.area, &sessions) {
                    Ok(sessions) => sessions,
                    Err(error) => {
                        return ResourceReply {
                            profile: Some(profile.to_string()),
                            response: R::Error { error },
                        }
                    }
                },
                None => vec![],
            };
            R::TaskDetail {
                detail: Box::new(TaskDetail {
                    row,
                    description,
                    steps,
                    related,
                    links,
                    github,
                    desks,
                    sessions,
                    reminders,
                    repeat,
                    context,
                    activity,
                }),
            }
        }
        R::Acknowledged => R::Acknowledged,
        R::Record { record } => R::Record { record },
        R::Page { items, next } => R::Page { items, next },
        R::ProjectApplied {
            request_id,
            project,
        } => R::ProjectApplied {
            request_id,
            project,
        },
        R::TaskPage(page) => R::TaskPage(page),
        R::TaskOverview { projects, counts } => R::TaskOverview { projects, counts },
        R::TaskActivity { page } => R::TaskActivity { page },
        R::TasksCreated {
            request_id,
            records,
        } => R::TasksCreated {
            request_id,
            records,
        },
        R::Deferred { operation } => R::Deferred { operation },
        R::Applied {
            request_id,
            applied_revision,
            record,
        } => R::Applied {
            request_id,
            applied_revision,
            record,
        },
        R::Error { error } => R::Error { error },
    };
    let reply = ResourceReply { profile, response };
    if matches!(reply.response, R::TaskPage(_) | R::TaskActivity { .. }) && !within_budget(&reply) {
        return ResourceReply {
            profile: reply.profile,
            response: R::Error {
                error: ResourceError::Capacity,
            },
        };
    }
    reply
}

fn task_sessions(
    app: &Client,
    profile: ProfileId,
    area: Option<SpaceId>,
    refs: &[zephium_core::tasks::TaskSessionRef],
) -> Result<Vec<zephium_ipc::agent_session::AgentTileV1>, ResourceError> {
    if refs.is_empty() {
        return Ok(vec![]);
    }
    let scope = current_scope(app, profile)?;
    let control = &app.services;
    let mut tiles: Vec<_> = (0..refs.len()).map(|_| None).collect();
    let mut missing = tiles.len();
    let spaces = scope
        .spaces
        .iter()
        .filter_map(|space| SpaceId::parse(&space.id));
    for space in area
        .into_iter()
        .chain(spaces.filter(|space| Some(*space) != area))
    {
        let owner = zephium_app::agent_sessions::Scope { profile, space };
        let sessions = control
            .agents
            .sessions
            .sessions(owner)
            .map_err(|_| ResourceError::Unavailable)?;
        for session in sessions {
            if let Some(index) = refs.iter().position(|r| r.session == session.tile.session)
                && tiles[index].is_none()
            {
                tiles[index] = Some(session.tile);
                missing -= 1;
            }
        }
        if missing == 0 {
            break;
        }
    }
    current_scope(app, profile)?;
    Ok(tiles.into_iter().flatten().collect())
}

/// How long a resource call waits for an admission permit. A typing pause
/// in several views at once queues briefly instead of failing; a call that
/// still cannot start is refused before it has touched anything.
const RESOURCE_ADMISSION_WAIT: std::time::Duration = std::time::Duration::from_secs(2);
/// The whole call, admission included, inside the frame's own deadline.
const RESOURCE_CALL_DEADLINE: std::time::Duration = std::time::Duration::from_secs(8);

async fn admit(
    admission: &'static tokio::sync::Semaphore,
    wait: std::time::Duration,
) -> Option<tokio::sync::SemaphorePermit<'static>> {
    tokio::time::timeout(wait, admission.acquire())
        .await
        .ok()?
        .ok()
}

pub async fn resource_call(
    caller: &Client,
    expected_profile: String,
    call: zephium_ipc::ResourceCall,
) -> zephium_ipc::ResourceReply {
    let app = caller.clone();
    use zephium_core::resources::{ResourceError, ResourceReply, ResourceResponse};
    let failed = |error| ResourceReply {
        profile: None,
        response: ResourceResponse::Error { error },
    };
    let capture = system::is_capture(&call);
    if !caller.current() {
        return failed(ResourceError::Unavailable);
    }
    let within_budget = if capture {
        system::within_budget(&call)
    } else {
        serde_json::to_vec(&call).is_ok_and(|bytes| bytes.len() <= 524288)
    };
    if !call.validate() || !within_budget {
        return failed(ResourceError::Invalid);
    }

    let Some(expected_profile) =
        ProfileId::parse(&expected_profile).filter(|id| id.to_string() == expected_profile)
    else {
        return failed(ResourceError::Invalid);
    };
    let shell = app.services.shell.clone();
    static RESOURCE_ADMISSION: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(4);
    let deadline = tokio::time::Instant::now() + RESOURCE_CALL_DEADLINE;
    let admission = if capture {
        &system::ADMISSION
    } else {
        &RESOURCE_ADMISSION
    };
    let Some(permit) = admit(admission, RESOURCE_ADMISSION_WAIT).await else {
        return failed(ResourceError::Capacity);
    };
    if capture && let Err(error) = current_scope(caller, expected_profile) {
        return failed(error);
    }
    let (send, receive) = tokio::sync::oneshot::channel();
    let requested_reminder = system::requests_reminder(&call);
    let reservation = match receipts::for_resource(&app.services.ledger, expected_profile, &call) {
        Ok(r) => r,
        Err(e) => return failed(e),
    };
    let event_app = app.clone();
    if !shell.dispatch(Command::ResourceCall {
        panel_capture: false,
        expected_profile,
        call: Arc::new(call),
        done: zephium_app::ResourceCompletion::new(move |mut reply| {
            receipts::project_resource(reservation.as_ref(), &mut reply);
            if requested_reminder
                && matches!(
                    reply.response,
                    ResourceResponse::Applied { .. } | ResourceResponse::TasksCreated { .. }
                )
            {
                event_app.services.events.send(Event::ReminderPermission);
            }
            let changed = match &reply.response {
                ResourceResponse::Applied { record, .. } => {
                    use zephium_core::resources::ResourceKind;
                    match record.draft.kind() {
                        ResourceKind::Task => Some(ResourceChangeKind::Task),
                        ResourceKind::Object => Some(ResourceChangeKind::Object),
                        ResourceKind::Media => Some(ResourceChangeKind::Media),
                        ResourceKind::Note => None,
                    }
                    .map(|kind| (kind, record.id.clone(), record.revision.clone()))
                }
                ResourceResponse::ProjectApplied { project, .. } => Some((
                    ResourceChangeKind::TaskList,
                    project.id.to_string(),
                    project.revision.to_string(),
                )),
                _ => None,
            };
            if let (Some(profile), Some((kind, id, revision))) = (&reply.profile, changed) {
                let event = ResourceChanged {
                    profile: profile.clone(),
                    kind,
                    id,
                    revision,
                };
                // The launcher never hosts a resource view, so waking it for
                // every write would only cost a hidden WebView work.
                event_app.services.events.send(Event::Resource(event));
            }
            if let Some(profile) = reply.profile.as_deref().and_then(ProfileId::parse) {
                use zephium_ipc::system::SystemTopicV1::*;
                let topics: &[_] = match &reply.response {
                    ResourceResponse::ProjectApplied { .. } => &[Projects, Areas, Tasks],
                    ResourceResponse::Applied { record, .. }
                        if record.draft.kind() == zephium_core::resources::ResourceKind::Task =>
                    {
                        &[Tasks, Inbox, Areas]
                    }
                    ResourceResponse::TasksCreated { .. } => &[Tasks, Inbox, Areas],
                    _ => &[],
                };
                if !topics.is_empty() {
                    system::invalidate(&event_app, profile, topics);
                }
            }
            let _ = send.send((reply, permit));
        }),
    }) {
        return failed(ResourceError::Unavailable);
    }
    let projected = async {
        let (reply, permit) = receive.await.map_err(|_| ResourceError::OutcomeUnknown)?;
        if matches!(reply.response, ResourceResponse::TaskDetail { .. }) {
            tokio::task::spawn_blocking(move || {
                let _permit = permit;
                system::project_resource(&app, reply)
            })
            .await
            .map_err(|_| ResourceError::Unavailable)
        } else {
            Ok(system::project_resource(&app, reply))
        }
    };
    match tokio::time::timeout_at(deadline, projected).await {
        Ok(Ok(reply)) => reply,
        Ok(Err(error)) => failed(error),
        Err(_) => failed(ResourceError::OutcomeUnknown),
    }
}
pub(super) fn requests_reminder(call: &ResourceCall) -> bool {
    use zephium_core::resources::{ResourceContent, ResourceDraft, TaskField};
    let ResourceCall::Mutate { command } = call else {
        return false;
    };
    let scheduled = |draft: &ResourceDraft| matches!(&draft.content, ResourceContent::Task { reminders, .. } if !reminders.is_empty());
    match &command.intent {
        ResourceIntent::UpdateTask { set, .. } => set
            .iter()
            .any(|f| matches!(f, TaskField::Reminders { value } if !value.is_empty())),
        ResourceIntent::Create { draft } => scheduled(draft),
        ResourceIntent::CreateTasks { drafts, .. } => drafts.iter().any(scheduled),
        _ => false,
    }
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum ResourceChangeKind {
    Task,
    TaskList,
    Object,
    Media,
}
#[derive(Clone, Debug, Serialize, Deserialize, specta::Type)]
pub struct ResourceChanged {
    pub profile: String,
    pub kind: ResourceChangeKind,
    pub id: String,
    pub revision: String,
}

pub async fn extract_items(
    caller: &Client,
    expected_profile: String,
    input: ExtractItemsV1,
) -> Result<Vec<ExtractedItemV1>, ResourceError> {
    caller_scope(caller, &expected_profile)?;
    let _permit = permit()?;
    let items = zephium_app::system::extract::extract_items(&input)?;
    caller_scope(caller, &expected_profile)?;
    Ok(items)
}

pub async fn capture_parse(
    caller: &Client,
    expected_profile: String,
    input: CaptureParseV1,
) -> Result<CaptureReadingV1, ResourceError> {
    caller_scope(caller, &expected_profile)?;
    checked_request(&input, input.validate())?;
    let permit = permit()?;
    let client = caller.clone();
    tokio::task::spawn_blocking(move || {
        let caller = &client;
        let _permit = permit;
        let scope = caller_scope(caller, &expected_profile)?;
        let store: SharedStore = caller.services.store.clone();
        let system = ProfileSystem {
            store: &store,
            profile: scope.profile,
        };
        let names = scope
            .spaces
            .iter()
            .filter_map(|space| SpaceId::parse(&space.id).map(|id| (id, space.name.clone())));
        let reading = system.capture_parse(&input, names, vec![])?;
        caller_scope(caller, &expected_profile)?;
        within_budget(&reading)
            .then_some(reading)
            .ok_or(ResourceError::Capacity)
    })
    .await
    .map_err(|_| ResourceError::Unavailable)?
}
