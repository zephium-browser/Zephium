pub(crate) mod automations;
mod github;
pub(crate) mod receipts;
mod workers;
pub(super) use workers::{environment, profiles, retire, shutdown};
pub(crate) fn clock_changed(app: &AppHandle) {
    zephium_app::system::coordinator::wake();
    if app.try_state::<SystemState>().is_some() {
        workers::rescan(app, false);
    }
}

use std::{
    io::{self, Write},
    sync::{Arc, Mutex},
    time::Duration,
};

use serde::Serialize;
use tauri::{AppHandle, Manager, WebviewWindow};
use tauri_specta::Event;
use tokio::sync::{Notify, Semaphore};
use zephium_app::{system::ProfileSystem, SharedStore};
use zephium_core::{
    areas::FolderConnection,
    ids::{ProfileId, ResourceId, SpaceId},
    resources::{
        ResourceCall, ResourceCommand, ResourceError, ResourceIntent, ResourceReply,
        ResourceResponse,
    },
    tasks::{SystemEvent, TaskDetail},
};
use zephium_ipc::{system::*, ItemsState, ProfileKindView, SpaceView};

use super::{authorize, control::ControlState, shutdown_started, CallerPolicy, MAIN_LABEL};

pub(super) static ADMISSION: Semaphore = Semaphore::const_new(4);

#[derive(Serialize, specta::Type)]
#[serde(transparent)]
pub(super) struct FrameResourceReply(pub zephium_ipc::ResourceReply);

#[derive(Clone, Serialize, specta::Type, Event)]
#[tauri_specta(event_name = "zephium:system-changed")]
pub(super) struct SystemChanged(SystemChangedV1);

#[derive(Default)]
pub(super) struct SystemState {
    inner: Mutex<Projection>,
    workers: Mutex<workers::Workers>,
    changed: Notify,
}

#[derive(Default)]
struct Projection {
    ready: bool,
    current: Option<Arc<Scope>>,
    last_regular: Option<Arc<Scope>>,
    topics: u8,
    badge: crate::taskbar_badge::Badge,
    launcher_capture: Option<LauncherCapture>,
}

#[derive(Clone, Copy)]
struct LauncherCapture {
    profile: ProfileId,
    task: ResourceId,
    revision: i64,
    session: u64,
}

impl LauncherCapture {
    fn trash(
        self,
        profile: ProfileId,
        task: ResourceId,
        session: u64,
    ) -> Result<ResourceCommand, ResourceError> {
        if (self.profile, self.task, self.session) != (profile, task, session) {
            return Err(ResourceError::NotFound);
        }
        Ok(ResourceCommand {
            version: 1,
            request_id: format!("launcher-undo-{task}"),
            intent: ResourceIntent::Trash {
                id: task.to_string(),
                expected_revision: self.revision.to_string(),
            },
        })
    }
}

struct Scope {
    profile: ProfileId,
    private: bool,
    spaces: Vec<SpaceView>,
}

impl SystemState {
    pub(super) fn remember_capture(&self, profile: ProfileId, session: u64, reply: &ResourceReply) {
        let ResourceResponse::Applied {
            record,
            applied_revision,
            ..
        } = &reply.response
        else {
            return;
        };
        if record.trashed
            || &record.revision != applied_revision
            || record.draft.kind() != zephium_core::resources::ResourceKind::Task
        {
            return;
        }
        if let (Some(task), Some(revision)) = (
            ResourceId::parse(&record.id),
            zephium_core::resources::revision(applied_revision),
        ) {
            self.inner.lock().unwrap().launcher_capture = Some(LauncherCapture {
                profile,
                task,
                session,
                revision,
            });
        }
    }

    fn scope(&self) -> Option<Arc<Scope>> {
        self.inner.lock().unwrap().current.clone()
    }

    fn mark(&self, profile: ProfileId, topics: &[SystemTopicV1]) {
        let mut inner = self.inner.lock().unwrap();
        if topics.contains(&SystemTopicV1::Inbox) && inner.badge.mark(profile) && inner.ready {
            self.changed.notify_one();
        }
        if inner
            .current
            .as_ref()
            .is_some_and(|scope| scope.profile == profile && !scope.private)
        {
            for &topic in topics {
                inner.topics |= topic_bit(topic);
            }
            if inner.ready {
                self.changed.notify_one();
            }
        }
    }
}

pub(super) fn follow(app: &AppHandle, items: &ItemsState) {
    let state = app.state::<SystemState>();
    let mut inner = state.inner.lock().unwrap();
    let Some(view) = &items.profile else {
        inner.last_regular = None;
        inner.current = None;
        inner.topics = 0;
        return;
    };
    let Some(profile) = ProfileId::parse(&view.id) else {
        return;
    };
    let private = view.kind == ProfileKindView::Incognito;
    let same_profile = inner
        .current
        .as_ref()
        .is_some_and(|scope| scope.profile == profile && scope.private == private);
    if same_profile
        && inner
            .current
            .as_ref()
            .is_some_and(|scope| scope.spaces == items.spaces)
    {
        return;
    }
    if !private {
        workers::update_areas(app, &state, profile, &items.spaces);
    }
    if !same_profile {
        inner.topics = if private { 0 } else { ALL_TOPICS };
    } else if let Some(scope) = &inner.current {
        inner.topics |= area_topics(&scope.spaces, &items.spaces);
    }
    inner.current = Some(Arc::new(Scope {
        profile,
        private,
        spaces: items.spaces.clone(),
    }));
    if !private {
        inner.last_regular = inner.current.clone();
    }
    if inner.ready && !private && inner.topics != 0 {
        state.changed.notify_one();
    }
}

fn area_topics(old: &[SpaceView], new: &[SpaceView]) -> u8 {
    use SystemTopicV1::*;
    let same = old.len() == new.len()
        && old.iter().zip(new).all(|(a, b)| {
            a.id == b.id
                && a.name == b.name
                && a.color == b.color
                && a.icon == b.icon
                && a.theme == b.theme
        });
    if same {
        return 0;
    }
    if old
        .iter()
        .any(|area| !new.iter().any(|next| next.id == area.id))
    {
        return topic_bit(Areas)
            | topic_bit(Tasks)
            | topic_bit(Projects)
            | topic_bit(Inbox)
            | topic_bit(Automations);
    }
    topic_bit(Areas)
}

pub(super) fn reminder_for_window(
    target: &zephium_ipc::ReminderTarget,
    owner: Option<(u64, ProfileId, SpaceId)>,
) -> bool {
    owner.is_some_and(|(window, profile, _)| {
        profile == target.profile && window.to_string() == target.window_id
    })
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

pub(super) fn ready(app: &AppHandle) {
    if let Some(state) = app.try_state::<SystemState>() {
        state.inner.lock().unwrap().ready = true;
        workers::start(app, &state);
        crate::reminders::ready(app);
        state.changed.notify_one();
    }
}

const ALL_TOPICS: u8 = (1 << 6) - 1;

fn topic_bit(topic: SystemTopicV1) -> u8 {
    match topic {
        SystemTopicV1::Tasks => 1,
        SystemTopicV1::Projects => 2,
        SystemTopicV1::Areas => 4,
        SystemTopicV1::Inbox => 8,
        SystemTopicV1::Github => 16,
        SystemTopicV1::Automations => 32,
    }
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

pub(super) fn invalidate(app: &AppHandle, profile: ProfileId, topics: &[SystemTopicV1]) {
    if let Some(state) = app.try_state::<SystemState>() {
        state.mark(profile, topics);
    }
}

pub(super) fn refresh_badges(app: &AppHandle) {
    if let Some(state) = app.try_state::<SystemState>() {
        let mut inner = state.inner.lock().unwrap();
        inner.badge.mark_all();
        if inner.ready && inner.badge.pending() {
            state.changed.notify_one();
        }
    }
}

pub(super) fn forward_events(app: &AppHandle) {
    let state = app.state::<SystemState>();
    if state.inner.lock().unwrap().ready {
        workers::start(app, &state);
        crate::reminders::ready(app);
    }
    let app_events = app.clone();
    let bus = &*zephium_app::system::events::EVENTS;
    let mut events = bus.subscribe();
    tauri::async_runtime::spawn(async move {
        loop {
            while let Some((profile, notice)) = events.notice().await {
                use zephium_app::system::events::Notice;
                let topics: &[_] = match notice {
                    Notice::Tasks => &[SystemTopicV1::Tasks, SystemTopicV1::Inbox],
                    Notice::Domain(event) => event_topics(event),
                };
                if topics.contains(&SystemTopicV1::Tasks) {
                    if topics.contains(&SystemTopicV1::Github) {
                        workers::automation_changed(&app_events, profile);
                    } else {
                        workers::changed(&app_events, profile);
                    }
                }
                invalidate(&app_events, profile, topics);
            }
            if shutdown_started(&app_events) {
                break;
            }
            events = bus.subscribe();
            workers::rescan(&app_events, true);
            refresh_badges(&app_events);
            if let Some(scope) = app_events.state::<SystemState>().scope() {
                use SystemTopicV1::*;
                invalidate(
                    &app_events,
                    scope.profile,
                    &[Tasks, Projects, Areas, Inbox, Github, Automations],
                );
            }
        }
    });

    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let state = app.state::<SystemState>();
        loop {
            state.changed.notified().await;
            if shutdown_started(&app) {
                break;
            }
            {
                let inner = state.inner.lock().unwrap();
                if !inner.ready || (inner.topics == 0 && !inner.badge.pending()) {
                    continue;
                }
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
            let (scope, bits, dirty) = {
                let mut inner = state.inner.lock().unwrap();
                (
                    inner.current.clone(),
                    std::mem::take(&mut inner.topics),
                    inner.badge.take_dirty(),
                )
            };
            let worker = app.clone();
            let active = scope.filter(|s| !s.private && bits != 0).map(|s| s.profile);
            let Ok((change, counts)) = tauri::async_runtime::spawn_blocking(move || {
                let change = active.map(|profile| system_change(&worker, profile, bits));
                let counts: Vec<_> = dirty
                    .into_iter()
                    .filter_map(|p| {
                        let counts = change
                            .as_ref()
                            .filter(|c| c.profile == p)
                            .and_then(|c| c.counts.as_ref())
                            .cloned()
                            .or_else(|| inbox_counts(&worker, p))?;
                        Some((p, counts.needs_you))
                    })
                    .collect();
                (change, counts)
            })
            .await
            else {
                continue;
            };
            if shutdown_started(&app) {
                break;
            }
            let total = {
                let mut inner = state.inner.lock().unwrap();
                for (p, count) in counts {
                    inner.badge.update(p, count);
                }
                inner.badge.total()
            };
            if let Some(total) = total {
                if crate::taskbar_badge::show(&app, total) {
                    state.inner.lock().unwrap().badge.applied(total);
                }
            }
            if let Some(change) = change.filter(|c| scope_for(state.scope(), c.profile).is_ok()) {
                super::emit_to_privileged(&app, MAIN_LABEL, SystemChanged::NAME, &change);
            }
        }
    });
}

fn inbox_counts(app: &AppHandle, profile: ProfileId) -> Option<InboxCountsV1> {
    let store = store()?;
    let control = app.try_state::<Arc<ControlState>>()?;
    ProfileSystem {
        store: &store,
        profile,
    }
    .inbox_counts(&control.needs, &control.agents)
    .ok()
}

fn system_change(app: &AppHandle, profile: ProfileId, bits: u8) -> SystemChangedV1 {
    use SystemTopicV1::*;
    let topics: Vec<_> = [Tasks, Projects, Areas, Inbox, Github, Automations]
        .into_iter()
        .filter(|topic| bits & topic_bit(*topic) != 0)
        .collect();
    let mut change = SystemChangedV1 {
        profile,
        topics,
        counts: None,
        today: None,
    };
    let Some(store) = store() else {
        return change;
    };
    let system = ProfileSystem {
        store: &store,
        profile,
    };
    if bits & topic_bit(Inbox) != 0 {
        change.counts = inbox_counts(app, profile);
    }
    if app
        .try_state::<super::keymap::Keymap>()
        .is_some_and(|keymap| !keymap.offers("tool.tasks"))
    {
        return change;
    }
    if bits & (topic_bit(Tasks) | topic_bit(Projects)) != 0 {
        change.today = local_date().and_then(|today| {
            let (send, receive) = std::sync::mpsc::sync_channel(1);
            system.resource_call(
                ResourceCall::TaskOverview { today },
                &[],
                Box::new(move |reply| {
                    let _ = send.send(reply);
                }),
            );
            match receive.recv_timeout(Duration::from_secs(5)).ok()? {
                ResourceResponse::TaskOverview { counts, .. } => Some(TaskCountsLiteV1 {
                    today: counts.today,
                    overdue: counts.overdue,
                }),
                _ => None,
            }
        });
    }
    change
}

#[cfg(target_os = "windows")]
fn local_date() -> Option<String> {
    use windows::{
        core::{w, PCWSTR},
        Win32::Globalization::{GetDateFormatEx, ENUM_DATE_FORMATS_FLAGS},
    };
    let mut date = [0; 11];
    // A null date requests the current local date. The format and buffer include the terminator.
    let written = unsafe {
        GetDateFormatEx(
            w!(""),
            ENUM_DATE_FORMATS_FLAGS(0),
            None,
            w!("yyyy-MM-dd"),
            Some(&mut date),
            PCWSTR::null(),
        )
    };
    (written == 11).then(|| String::from_utf16_lossy(&date[..10]))
}

#[cfg(target_os = "macos")]
fn local_date() -> Option<String> {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?;
    let seconds = libc::time_t::try_from(now.as_secs()).ok()?;
    let mut date = std::mem::MaybeUninit::<libc::tm>::uninit();
    // localtime_r initializes the caller's buffer on success.
    let date = unsafe { libc::localtime_r(&seconds, date.as_mut_ptr()).as_ref()? };
    Some(format!(
        "{:04}-{:02}-{:02}",
        date.tm_year + 1900,
        date.tm_mon + 1,
        date.tm_mday
    ))
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn local_date() -> Option<String> {
    None
}

fn store() -> Option<SharedStore> {
    Some(super::APP_STORE.get()?.clone())
}

fn scope_for(scope: Option<Arc<Scope>>, profile: ProfileId) -> Result<Arc<Scope>, ResourceError> {
    let scope = scope.ok_or(ResourceError::Unavailable)?;
    if scope.private {
        return Err(ResourceError::Private);
    }
    if scope.profile != profile {
        return Err(ResourceError::Unavailable);
    }
    Ok(scope)
}

fn current_scope(app: &AppHandle, profile: ProfileId) -> Result<Arc<Scope>, ResourceError> {
    if shutdown_started(app) {
        return Err(ResourceError::Unavailable);
    }
    scope_for(
        app.try_state::<SystemState>().and_then(|s| s.scope()),
        profile,
    )
}

fn caller_scope(
    caller: &WebviewWindow,
    policy: CallerPolicy,
    command: &str,
    expected_profile: &str,
) -> Result<Arc<Scope>, ResourceError> {
    if !authorize(caller, policy, command) {
        return Err(ResourceError::Unavailable);
    }
    let profile = ProfileId::parse(expected_profile)
        .filter(|id| id.to_string() == expected_profile)
        .ok_or(ResourceError::Invalid)?;
    if shutdown_started(caller.app_handle()) {
        return Err(ResourceError::Unavailable);
    }
    if caller.label() == super::overlay::PANEL_LABEL {
        let panel = caller
            .app_handle()
            .try_state::<super::overlay::Overlay>()
            .ok_or(ResourceError::Unavailable)?;
        if !panel.admits_capture(expected_profile) {
            return Err(ResourceError::Unavailable);
        }
        let state = caller.state::<SystemState>();
        let inner = state.inner.lock().unwrap();
        let current = inner.current.as_ref().ok_or(ResourceError::Unavailable)?;
        return scope_for(
            if current.private {
                inner.last_regular.clone()
            } else {
                Some(current.clone())
            },
            profile,
        );
    }
    current_scope(caller.app_handle(), profile)
}

pub(super) fn capture_scope(
    caller: &WebviewWindow,
    expected_profile: &str,
    call: &ResourceCall,
) -> Result<(), ResourceError> {
    let scope = caller_scope(
        caller,
        CallerPolicy::Both,
        "resource_call",
        expected_profile,
    )?;
    if matches!(call, ResourceCall::Mutate { command } if matches!(&command.intent, ResourceIntent::CaptureTask { context, .. } if context.page.is_some() || context.selection.is_some()))
    {
        current_scope(caller.app_handle(), scope.profile)?;
    }
    Ok(())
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

async fn pick_folder(
    caller: &WebviewWindow,
    profile: ProfileId,
) -> Result<FolderConnection, AreaErrorV1> {
    let (owner, sessions) = super::agent_sessions::context(caller, "area_call")
        .await
        .map_err(|_| AreaErrorV1::Unavailable)?;
    if owner.profile != profile {
        return Err(AreaErrorV1::Unavailable);
    }
    let picked = super::work_folders::work_choose_folder(
        caller.clone(),
        caller.app_handle().clone(),
        profile.to_string(),
        None,
    )
    .await
    .map_err(|_| AreaErrorV1::Unavailable)?;
    current_scope(caller.app_handle(), profile).map_err(area_error)?;
    let (path, name) = match picked {
        Some(zephium_ipc::WorkFolderAdmitV1::Admitted { path, name }) => (path, name),
        Some(_) => return Err(AreaErrorV1::Invalid),
        None => return Err(AreaErrorV1::Cancelled),
    };
    let picked = tauri::async_runtime::spawn_blocking(move || {
        sessions.picked(owner, std::path::Path::new(&path))
    })
    .await
    .map_err(|_| AreaErrorV1::Unavailable)?
    .map_err(|_| AreaErrorV1::Invalid)?;
    let folder = FolderConnection {
        id: ResourceId::generate(),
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

#[tauri::command]
#[specta::specta]
pub(super) async fn open_agent_working_view(
    caller: WebviewWindow,
    expected_profile: String,
    session: ResourceId,
) -> Result<AgentWorkingViewV1, ResourceError> {
    let scope = caller_scope(
        &caller,
        CallerPolicy::Main,
        "open_agent_working_view",
        &expected_profile,
    )?;
    let permit = permit()?;
    let app = caller.app_handle().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _permit = permit;
        let store = super::APP_STORE.get().ok_or(ResourceError::Unavailable)?;
        use zephium_core::ports::store::Store;
        if !zephium_core::preferences::ai_enabled(|key| store.app_setting(key)) {
            return Err(ResourceError::AgentsOff);
        }
        let location = store
            .agent_sessions(scope.profile, move |db| {
                db.working_view(&session.to_string())
            })
            .map_err(|_| ResourceError::Unavailable)?
            .ok_or(ResourceError::NotFound)?;
        let current = current_scope(&app, scope.profile)?;
        let target = working_view_target(&current, session, location)?;
        super::try_emit_to_privileged(&app, MAIN_LABEL, "zephium:control-reveal", &target)
            .then_some(target)
            .ok_or(ResourceError::Unavailable)
    })
    .await
    .map_err(|_| ResourceError::Unavailable)?
}

fn working_view_target(
    scope: &Scope,
    session: ResourceId,
    (space, area): (String, Option<String>),
) -> Result<AgentWorkingViewV1, ResourceError> {
    if !scope.spaces.iter().any(|view| view.id == space) {
        return Err(ResourceError::NotFound);
    }
    Ok(AgentWorkingViewV1 {
        profile: scope.profile,
        space: SpaceId::parse(&space).ok_or(ResourceError::Invalid)?,
        session,
        area: area
            .map(|id| ResourceId::parse(&id).ok_or(ResourceError::Invalid))
            .transpose()?,
    })
}

fn settings_section(section: &str) -> Option<&str> {
    match section {
        "agents" => Some("ai"),
        "general" | "appearance" | "tabs" | "newtab" | "search" | "privacy" | "focus"
        | "performance" | "profiles" | "work" | "ai" | "skills" | "memory" | "sites" | "mcp"
        | "features" | "shortcuts" | "about" | "account" | "connections" => Some(section),
        _ => None,
    }
}

#[tauri::command]
#[specta::specta]
pub(super) fn open_settings_section(
    caller: WebviewWindow,
    expected_profile: String,
    section: String,
) -> Result<zephium_ipc::OperationAdmission, ResourceError> {
    caller_scope(
        &caller,
        CallerPolicy::Main,
        "open_settings_section",
        &expected_profile,
    )?;
    let section = settings_section(&section).ok_or(ResourceError::Invalid)?;
    let app = caller.app_handle();
    if !super::try_emit_to_privileged(
        app,
        MAIN_LABEL,
        super::EVENT_UI,
        &format!("settings.section.{section}"),
    ) {
        return Err(ResourceError::Unavailable);
    }
    Ok(super::execute_command(app, "browser.settings"))
}

#[tauri::command]
#[specta::specta]
pub(super) async fn area_call(
    caller: WebviewWindow,
    expected_profile: String,
    call: AreaCallV1,
) -> AreaReplyV1 {
    let result = async {
        let scope = caller_scope(&caller, CallerPolicy::Main, "area_call", &expected_profile)
            .map_err(area_error)?;
        checked_request(&call, call.validate()).map_err(area_error)?;
        let permit = permit().map_err(area_error)?;
        let folder = if let AreaCallV1::PickFolder { space } = &call {
            if !scope.spaces.iter().any(|view| view.id == space.to_string()) {
                return Err(AreaErrorV1::NotFound);
            }
            Some(pick_folder(&caller, scope.profile).await?)
        } else {
            None
        };
        let app = caller.app_handle().clone();
        tauri::async_runtime::spawn_blocking(move || {
            let _permit = permit;
            let scope = current_scope(&app, scope.profile).map_err(area_error)?;
            let store = store().ok_or(AreaErrorV1::Unavailable)?;
            let system = ProfileSystem {
                store: &store,
                profile: scope.profile,
            };
            let reply = system.area_call(call, &scope.spaces, |_| {
                folder.ok_or(AreaErrorV1::Unavailable)
            });
            if matches!(reply, AreaReplyV1::Applied { .. }) {
                workers::changed(&app, scope.profile);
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

fn inbox_error(error: ResourceError) -> InboxErrorV1 {
    match error {
        ResourceError::Invalid => InboxErrorV1::Invalid,
        ResourceError::Private => InboxErrorV1::Private,
        _ => InboxErrorV1::Unavailable,
    }
}

#[tauri::command]
#[specta::specta]
pub(super) async fn inbox_call(
    caller: WebviewWindow,
    expected_profile: String,
    call: InboxCallV1,
) -> InboxReplyV1 {
    let result = async {
        let scope = caller_scope(&caller, CallerPolicy::Main, "inbox_call", &expected_profile)
            .map_err(inbox_error)?;
        checked_request(&call, call.validate()).map_err(inbox_error)?;
        let permit = permit().map_err(inbox_error)?;
        let app = caller.app_handle().clone();
        let runtime = tokio::runtime::Handle::current();
        tauri::async_runtime::spawn_blocking(move || {
            let _permit = permit;
            current_scope(&app, scope.profile).map_err(inbox_error)?;
            let store = store().ok_or(InboxErrorV1::Unavailable)?;
            let control = app
                .try_state::<Arc<ControlState>>()
                .ok_or(InboxErrorV1::Unavailable)?;
            let system = ProfileSystem {
                store: &store,
                profile: scope.profile,
            };
            if let InboxCallV1::Answer {
                item: zephium_core::inbox::InboxId::Durable(item),
                generation,
                option,
            } = &call
            {
                if system.merge_target(*item, generation, option)?.is_some() {
                    let request = GithubCallV1::Merge {
                        item: *item,
                        generation: generation.clone(),
                        option: option.clone(),
                        method: GithubMergeMethodV1::Merge,
                    };
                    let result =
                        runtime.block_on(github::call(&app, scope.profile, request, _permit));
                    let outcome = match result {
                        Ok(GithubReplyV1::Status { .. }) => InboxOutcomeV1::Applied,
                        _ => InboxOutcomeV1::Error {
                            error: InboxErrorV1::Unavailable,
                        },
                    };
                    return Ok(InboxReplyV1::Answered {
                        item: zephium_core::inbox::InboxId::Durable(*item),
                        outcome,
                    });
                }
            }
            let reservations =
                receipts::for_inbox(&app.state::<crate::OperationLedger>(), &system, &call)?;
            let mut reply =
                runtime.block_on(system.inbox_call(call, &control.needs, &control.agents));
            receipts::project_inbox(&reservations, &mut reply);
            if matches!(
                reply,
                InboxReplyV1::Answered { .. } | InboxReplyV1::Batch { .. }
            ) {
                workers::automation_changed(&app, scope.profile);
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

#[tauri::command]
#[specta::specta]
pub(super) async fn github_call(
    caller: WebviewWindow,
    expected_profile: String,
    call: GithubCallV1,
) -> GithubReplyV1 {
    let result = async {
        let scope = caller_scope(
            &caller,
            CallerPolicy::Main,
            "github_call",
            &expected_profile,
        )
        .map_err(github::admission_error)?;
        checked_request(&call, call.validate()).map_err(github::admission_error)?;
        github::call(
            caller.app_handle(),
            scope.profile,
            call,
            permit().map_err(github::admission_error)?,
        )
        .await
    }
    .await;
    result.unwrap_or_else(|error| GithubReplyV1::Error { error })
}

pub(super) fn launcher_session(app: &AppHandle) -> Option<u64> {
    u64::from_str_radix(
        &app.try_state::<super::overlay::Overlay>()?
            .snapshot()
            .session_id,
        16,
    )
    .ok()
}

#[tauri::command]
#[specta::specta]
pub(super) async fn undo_launcher_capture(
    caller: WebviewWindow,
    expected_profile: String,
    task: ResourceId,
) -> Result<LauncherUndoV1, ResourceError> {
    caller_scope(
        &caller,
        CallerPolicy::Panel,
        "undo_launcher_capture",
        &expected_profile,
    )?;
    let permit = permit()?;
    tauri::async_runtime::spawn_blocking(move || {
        let _permit = permit;
        let scope = caller_scope(
            &caller,
            CallerPolicy::Panel,
            "undo_launcher_capture",
            &expected_profile,
        )?;
        let app = caller.app_handle();
        if !crate::resource_close::touch(app, caller.label()) {
            return Err(ResourceError::Unavailable);
        }
        let capture = app
            .state::<SystemState>()
            .inner
            .lock()
            .unwrap()
            .launcher_capture
            .ok_or(ResourceError::NotFound)?;
        let session = launcher_session(app).ok_or(ResourceError::Unavailable)?;
        let command = capture.trash(scope.profile, task, session)?;
        let reservation = receipts::Reservation::new(
            &app.state::<super::OperationLedger>(),
            scope.profile,
            &command.request_id,
        )?;
        let store = store().ok_or(ResourceError::Unavailable)?;
        let system = ProfileSystem {
            store: &store,
            profile: scope.profile,
        };
        let response = system.admit(
            command,
            zephium_app::system::tasks::Authority::person(),
            &[],
        )?;
        let mut reply = ResourceReply {
            profile: Some(expected_profile),
            response,
        };
        receipts::project_resource(Some(&reservation), &mut reply);
        if let ResourceResponse::Applied { record, .. } = &reply.response {
            let changed = super::ResourceChanged {
                profile: scope.profile.to_string(),
                kind: super::ResourceChangeKind::Task,
                id: record.id.clone(),
                revision: record.revision.clone(),
            };
            super::emit_to_privileged(app, MAIN_LABEL, "zephium:resource-changed", &changed);
            invalidate(
                app,
                scope.profile,
                &[
                    SystemTopicV1::Tasks,
                    SystemTopicV1::Areas,
                    SystemTopicV1::Inbox,
                ],
            );
        }
        match reply.response {
            ResourceResponse::Applied { .. } => Ok(LauncherUndoV1::Trashed),
            ResourceResponse::Deferred { operation } => Ok(LauncherUndoV1::Deferred { operation }),
            ResourceResponse::Error { error } => Err(error),
            _ => Err(ResourceError::OutcomeUnknown),
        }
    })
    .await
    .map_err(|_| ResourceError::Unavailable)?
}

#[tauri::command]
#[specta::specta]
pub(super) async fn extract_items(
    caller: WebviewWindow,
    expected_profile: String,
    input: ExtractItemsV1,
) -> Result<Vec<ExtractedItemV1>, ResourceError> {
    caller_scope(
        &caller,
        CallerPolicy::Main,
        "extract_items",
        &expected_profile,
    )?;
    let _permit = permit()?;
    let items = zephium_app::system::extract::extract_items(&input)?;
    caller_scope(
        &caller,
        CallerPolicy::Main,
        "extract_items",
        &expected_profile,
    )?;
    Ok(items)
}

#[tauri::command]
#[specta::specta]
pub(super) async fn capture_parse(
    caller: WebviewWindow,
    expected_profile: String,
    input: CaptureParseV1,
) -> Result<CaptureReadingV1, ResourceError> {
    caller_scope(
        &caller,
        CallerPolicy::Both,
        "capture_parse",
        &expected_profile,
    )?;
    checked_request(&input, input.validate())?;
    let permit = permit()?;
    tauri::async_runtime::spawn_blocking(move || {
        let _permit = permit;
        let scope = caller_scope(
            &caller,
            CallerPolicy::Both,
            "capture_parse",
            &expected_profile,
        )?;
        let store = store().ok_or(ResourceError::Unavailable)?;
        let system = ProfileSystem {
            store: &store,
            profile: scope.profile,
        };
        let names = scope
            .spaces
            .iter()
            .filter_map(|space| SpaceId::parse(&space.id).map(|id| (id, space.name.clone())));
        let reading = system.capture_parse(&input, names, vec![])?;
        caller_scope(
            &caller,
            CallerPolicy::Both,
            "capture_parse",
            &expected_profile,
        )?;
        within_budget(&reading)
            .then_some(reading)
            .ok_or(ResourceError::Capacity)
    })
    .await
    .map_err(|_| ResourceError::Unavailable)?
}

pub(super) fn new_task_menu_item(
    app: &AppHandle,
) -> tauri::Result<tauri::menu::MenuItem<tauri::Wry>> {
    let enabled = app
        .try_state::<super::keymap::Keymap>()
        .is_none_or(|keymap| keymap.offers("capture.task"));
    tauri::menu::MenuItemBuilder::with_id("capture.task", super::menu_text::new_task())
        .enabled(enabled)
        .build(app)
}

pub(super) fn resource_policy(call: &ResourceCall) -> CallerPolicy {
    if is_capture(call) {
        CallerPolicy::Both
    } else {
        CallerPolicy::Main
    }
}

pub(super) fn is_capture(call: &ResourceCall) -> bool {
    matches!(call, ResourceCall::Mutate { command } if matches!(command.intent, ResourceIntent::CaptureTask { .. }))
}

pub(super) fn project_resource(
    app: &AppHandle,
    reply: ResourceReply,
) -> zephium_ipc::ResourceReply {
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
    app: &AppHandle,
    profile: ProfileId,
    area: Option<SpaceId>,
    refs: &[zephium_core::tasks::TaskSessionRef],
) -> Result<Vec<zephium_ipc::agent_session::AgentTileV1>, ResourceError> {
    if refs.is_empty() {
        return Ok(vec![]);
    }
    let scope = current_scope(app, profile)?;
    let control = app
        .try_state::<Arc<ControlState>>()
        .ok_or(ResourceError::Unavailable)?;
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
            .sessions(owner)
            .map_err(|_| ResourceError::Unavailable)?;
        for session in sessions {
            if let Some(index) = refs.iter().position(|r| r.session == session.tile.session) {
                if tiles[index].is_none() {
                    tiles[index] = Some(session.tile);
                    missing -= 1;
                }
            }
        }
        if missing == 0 {
            break;
        }
    }
    current_scope(app, profile)?;
    Ok(tiles.into_iter().flatten().collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn system_changed_event_matches_the_frame_listener() {
        assert!(crate::frame_sources::SRC_SHARED_IPC_NATIVE_EVENTS_TS
            .lines()
            .any(|line| line.trim() == format!("systemChanged: \"{}\",", SystemChanged::NAME)));
    }

    #[test]
    fn working_view_requires_a_current_area_and_valid_desk_area() {
        let space = SpaceId::from(2);
        let target = Scope {
            profile: 1.into(),
            private: false,
            spaces: vec![serde_json::from_value(json!({
                "id":space,"name":"Home","color":0,"tabs":0,"previews":[]
            }))
            .unwrap()],
        };
        let open = |space: SpaceId, area: Option<&str>| {
            working_view_target(
                &target,
                3.into(),
                (space.to_string(), area.map(str::to_owned)),
            )
        };
        let session = open(space, None).unwrap();
        assert_eq!(
            (
                session.profile,
                session.space,
                session.session,
                session.area
            ),
            (target.profile, space, 3.into(), None)
        );
        assert_eq!(open(4.into(), None), Err(ResourceError::NotFound));
        assert_eq!(open(space, Some("malformed")), Err(ResourceError::Invalid));
    }

    #[test]
    fn reminder_requires_the_frontmost_window_and_its_profile() {
        let mut target = zephium_ipc::ReminderTarget {
            profile: 2.into(),
            task: 3.into(),
            window_id: "5".into(),
        };
        let owner = Some((5, 2.into(), 1.into()));
        assert!(reminder_for_window(&target, owner));
        assert!(!reminder_for_window(&target, Some((6, 2.into(), 1.into()))));
        assert!(!reminder_for_window(&target, Some((5, 4.into(), 1.into()))));
        assert!(!reminder_for_window(&target, None));
        target.window_id = "05".into();
        assert!(!reminder_for_window(&target, owner));
    }

    #[test]
    fn launcher_undo_binds_the_created_task_revision_and_profile() {
        let capture = LauncherCapture {
            profile: 1.into(),
            task: 2.into(),
            revision: 4,
            session: 7,
        };
        assert!(matches!(
            capture.trash(2.into(), 2.into(), 7),
            Err(ResourceError::NotFound)
        ));
        assert!(matches!(
            capture.trash(1.into(), 3.into(), 7),
            Err(ResourceError::NotFound)
        ));
        assert!(matches!(
            capture.trash(1.into(), 2.into(), 8),
            Err(ResourceError::NotFound)
        ));
        let command = capture.trash(1.into(), 2.into(), 7).unwrap();
        assert!(
            matches!(&command.intent, ResourceIntent::Trash {id, expected_revision}
            if id == &capture.task.to_string() && expected_revision == "4")
        );
    }

    #[test]
    fn settings_accepts_only_known_destinations() {
        assert_eq!(settings_section("agents"), Some("ai"));
        assert_eq!(settings_section("connections"), Some("connections"));
        assert_eq!(settings_section("privacy"), Some("privacy"));
        for invalid in ["", "agents\0", "../about", "browser.quit"] {
            assert_eq!(settings_section(invalid), None);
        }
    }

    #[test]
    fn launcher_resource_access_is_limited_to_capture() {
        let capture = serde_json::from_value::<ResourceCall>(json!({
            "kind": "mutate",
            "command": {
                "version": 1,
                "request_id": "00000000000000000000000001",
                "intent": {"kind": "capture_task", "text": "Check the draft", "today": "2026-11-29",
                           "now": "1795953600000", "context": {}}
            }
        }))
        .unwrap();
        assert!(capture.validate());
        let read = ResourceCall::GetTask {
            id: "00000000000000000000000001".into(),
        };
        assert!(super::super::caller_allowed(
            resource_policy(&capture),
            super::super::overlay::PANEL_LABEL
        ));
        assert!(!super::super::caller_allowed(
            resource_policy(&read),
            super::super::overlay::PANEL_LABEL
        ));
        assert!(!super::super::caller_allowed(
            resource_policy(&capture),
            "mini-123"
        ));
    }

    #[test]
    fn invalidations_merge_without_waking_before_readiness_or_for_another_profile() {
        use std::{
            future::Future,
            task::{Context, Poll, Waker},
        };
        use SystemTopicV1::*;
        let state = SystemState::default();
        let profile = ProfileId::from(1);
        state.inner.lock().unwrap().current = Some(Arc::new(Scope {
            profile,
            private: false,
            spaces: vec![],
        }));
        let mut wake = std::pin::pin!(state.changed.notified());
        let mut cx = Context::from_waker(Waker::noop());
        state.mark(profile, &[Tasks]);
        assert_eq!(wake.as_mut().poll(&mut cx), Poll::Pending);
        state.inner.lock().unwrap().ready = true;
        state.mark(2.into(), &[Github]);
        assert_eq!(wake.as_mut().poll(&mut cx), Poll::Pending);
        state.mark(profile, &[Tasks, Inbox]);
        state.mark(profile, &[Inbox]);
        assert_eq!(wake.as_mut().poll(&mut cx), Poll::Ready(()));
        assert_eq!(
            state.inner.lock().unwrap().topics,
            topic_bit(Tasks) | topic_bit(Inbox)
        );
    }

    #[test]
    fn payload_limit_counts_serialized_bytes_including_escapes() {
        assert!(within_budget(
            &"é".repeat((MAX_SYSTEM_PAYLOAD_BYTES - 2) / 2)
        ));
        assert!(!within_budget(&"é".repeat(MAX_SYSTEM_PAYLOAD_BYTES / 2)));
        assert!(within_budget(
            &"\n".repeat((MAX_SYSTEM_PAYLOAD_BYTES - 2) / 2)
        ));
        assert!(!within_budget(&"\n".repeat(MAX_SYSTEM_PAYLOAD_BYTES / 2)));
        assert_eq!(
            checked_request(&"short", false),
            Err(ResourceError::Invalid)
        );
    }

    #[test]
    fn shared_admission_refuses_a_fifth_call_and_reuses_released_capacity() {
        let first_four = [0, 1, 2, 3].map(|_| permit().unwrap());
        assert_eq!(permit().err(), Some(ResourceError::Capacity));
        let [first, ..] = first_four;
        drop(first);
        assert!(permit().is_ok());
    }

    #[cfg(any(target_os = "macos", target_os = "windows"))]
    #[test]
    fn local_date_matches_the_task_date_wire_format() {
        assert!(local_date()
            .unwrap()
            .parse::<zephium_core::tasks::Date>()
            .is_ok());
    }

    #[test]
    fn scope_refuses_a_stale_profile_and_never_serves_a_private_profile() {
        let scope = |private| {
            Some(Arc::new(Scope {
                profile: 1.into(),
                private,
                spaces: vec![],
            }))
        };
        assert!(scope_for(scope(false), 1.into()).is_ok());
        assert_eq!(
            scope_for(scope(false), 2.into()).err(),
            Some(ResourceError::Unavailable)
        );
        assert_eq!(
            scope_for(scope(true), 1.into()).err(),
            Some(ResourceError::Private)
        );
        assert_eq!(
            scope_for(scope(true), 2.into()).err(),
            Some(ResourceError::Private)
        );
    }
}
