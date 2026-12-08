#[cfg(all(
    feature = "work-product",
    any(target_os = "macos", target_os = "windows")
))]
mod browser;
#[cfg(all(
    feature = "work-product",
    any(target_os = "macos", target_os = "windows")
))]
mod browser_action;
#[cfg(all(
    feature = "work-product",
    any(target_os = "macos", target_os = "windows")
))]
mod browser_native;
#[cfg(all(
    feature = "work-product",
    any(target_os = "macos", target_os = "windows")
))]
mod browser_projection;
#[cfg(all(
    feature = "work-product",
    any(target_os = "macos", target_os = "windows")
))]
mod browser_screenshot;
mod host;
mod registry;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::sync::{broadcast, watch};
use zephium_control::{
    files::ControlFiles,
    grants::FileGrantIssuer,
    ports::{ClientRegistry, Event, ProfileEvent},
    server::Server,
    transport::{Identity, RegularProfile},
    wire::Topic,
};

use tauri::{Manager, WebviewWindow};
use tauri_specta::Builder;
use zephium_app::control::{client_scopes, scope_labels, ControlNeeds, Refusal};
use zephium_app::Handle;
use zephium_core::ids::ProfileId;
use zephium_ipc::control::*;
use zephium_store::{
    ControlAuditClass, ControlClientPreset, ControlStoreError, ControlStoreSnapshot, SqliteStore,
};

use super::{authorize, emit_to_privileged, shutdown_started, CallerPolicy, MAIN_LABEL};

const CHANGED_EVENT: &str = "zephium:control-needs-changed";

pub(super) struct ControlState {
    pub(super) agents: Arc<zephium_app::agent_sessions::AgentSessions>,
    pub(super) needs: Arc<ControlNeeds>,
    registry: Arc<registry::Registry>,
    visits: Arc<zephium_app::control::DeskVisits>,
    server: Arc<Server>,
    pub(super) events: broadcast::Sender<ProfileEvent>,
    closing: watch::Sender<bool>,
    stopped: watch::Receiver<bool>,
    store: Arc<SqliteStore>,
    command: &'static str,
    #[cfg(all(
        feature = "work-product",
        any(target_os = "macos", target_os = "windows")
    ))]
    browser: Arc<browser::Browser>,
}

impl ControlState {
    fn settings(&self, profile: ProfileId) -> Reply<ControlSettingsV1> {
        self.store
            .control_snapshot(profile)
            .map(|snapshot| {
                let mut view = project(snapshot, self.command);
                self.registry.settings_clients(profile, &mut view.clients);
                #[cfg(all(
                    feature = "work-product",
                    any(target_os = "macos", target_os = "windows")
                ))]
                {
                    view.browser = self.browser.view(profile);
                }
                view
            })
            .map_err(from_store)
    }
}

pub(super) fn mount(
    app: &tauri::AppHandle,
    store: Arc<SqliteStore>,
    root: &std::path::Path,
    shell: &Handle,
    engine: Arc<zephium_engine::WebviewEngine>,
) -> std::io::Result<()> {
    let identity = Identity::parse(&app.config().identifier)?;
    let files = ControlFiles::open(root.join("control"), true)?;
    let settings = app.clone();
    let registry = Arc::new(registry::Registry::new(store.clone(), move |profile| {
        emit_to_privileged(
            &settings,
            MAIN_LABEL,
            "zephium:control-settings-changed",
            &profile,
        )
    }));
    let issuer = FileGrantIssuer::bundled(registry.clone(), files.clone())
        .map_err(|_| std::io::Error::other("Cannot initialize agent control grants"))?;
    let agents = super::agent_sessions::install(
        app,
        root,
        store.clone(),
        shell,
        Arc::new(issuer),
        engine.clone(),
    )?;
    let emitter = app.clone();
    let (events, _) = broadcast::channel(64);
    let needs = Arc::new(ControlNeeds::new(move |profile| {
        super::system::invalidate(
            &emitter,
            profile,
            &[zephium_ipc::system::SystemTopicV1::Inbox],
        );
        emit_to_privileged(&emitter, MAIN_LABEL, CHANGED_EVENT, &profile);
        event(
            &emitter,
            profile.to_string(),
            Topic::Needs,
            "changed",
            None,
            None,
            None,
        );
    }));
    let version = app.package_info().version.to_string();
    let resource_window = app.clone();
    let visits = Arc::new(zephium_app::control::DeskVisits::default());
    #[cfg(all(
        feature = "work-product",
        any(target_os = "macos", target_os = "windows")
    ))]
    let browser = {
        let frame = app.clone();
        Arc::new(browser::Browser::new(move |profile| {
            emit_to_privileged(
                &frame,
                MAIN_LABEL,
                "zephium:control-settings-changed",
                &profile,
            );
        }))
    };
    let host = Arc::new(host::Host {
        app: app.clone(),
        engine,
        agents: agents.clone(),
        shell: shell.clone(),
        services: zephium_app::control::Services {
            confirmation: zephium_app::control::Confirmation::Standard,
            agents: agents.clone(),
            visits: visits.clone(),
            resource_changed: Arc::new(move |profile, record| {
                use zephium_core::resources::ResourceKind;
                let kind = match record.draft.kind() {
                    ResourceKind::Task => {
                        use zephium_ipc::system::SystemTopicV1::*;
                        super::system::invalidate(
                            &resource_window,
                            profile,
                            &[Tasks, Inbox, Areas],
                        );
                        super::ResourceChangeKind::Task
                    }
                    ResourceKind::Object => super::ResourceChangeKind::Object,
                    _ => return,
                };
                let notice = super::ResourceChanged {
                    profile: profile.to_string(),
                    kind,
                    id: record.id.clone(),
                    revision: record.revision.clone(),
                };
                emit_to_privileged(
                    &resource_window,
                    MAIN_LABEL,
                    "zephium:resource-changed",
                    &notice,
                );
            }),
            needs: needs.clone(),
            version: version.clone(),
        },
        store: store.clone(),
        events: events.clone(),
        #[cfg(all(
            feature = "work-product",
            any(target_os = "macos", target_os = "windows")
        ))]
        browser: browser.clone(),
    });
    let server = Arc::new(Server::new(registry.clone(), host.clone(), host, files));
    let (closing, mut close) = watch::channel(false);
    let (done, stopped) = watch::channel(false);
    let profiles = registry.profiles.subscribe();
    app.manage(Arc::new(ControlState {
        agents,
        needs,
        store,
        registry,
        visits,
        server: server.clone(),
        events,
        closing,
        stopped,
        #[cfg(all(
            feature = "work-product",
            any(target_os = "macos", target_os = "windows")
        ))]
        browser,
        command: if identity == Identity::DEV {
            "zephium-dev"
        } else {
            "zephium"
        },
    }));
    tauri::async_runtime::spawn(async move {
        if server
            .run(identity, version, profiles, async {
                let _ = close.wait_for(|v| *v).await;
            })
            .await
            .is_err()
        {
            super::write_diagnostic(format_args!("control: local endpoint unavailable"));
        }
        done.send_replace(true);
    });
    Ok(())
}
pub(super) fn profiles(app: &tauri::AppHandle, view: &zephium_ipc::ProfilesView) {
    if let Some(state) = app.try_state::<Arc<ControlState>>() {
        #[cfg(all(
            feature = "work-product",
            any(target_os = "macos", target_os = "windows")
        ))]
        state.browser.select_profile(
            view.current
                .as_deref()
                .filter(|_| !view.private)
                .and_then(ProfileId::parse),
        );
        let last = state
            .registry
            .profiles
            .borrow()
            .iter()
            .find(|p| p.default)
            .map(|p| p.id.clone());
        let selected = view
            .current
            .as_ref()
            .filter(|_| !view.private)
            .or(last.as_ref());
        let regular = selected.filter(|id| {
            view.profiles.iter().any(|p| {
                p.id.as_str() == id.as_str() && p.kind != zephium_ipc::ProfileKindView::Incognito
            })
        });
        state.registry.set_profiles(
            view.profiles
                .iter()
                .filter(|p| p.kind != zephium_ipc::ProfileKindView::Incognito)
                .map(|p| RegularProfile {
                    id: p.id.clone(),
                    name: p.name.clone(),
                    default: regular
                        .map_or(p.kind == zephium_ipc::ProfileKindView::Default, |id| {
                            p.id == *id
                        }),
                })
                .collect(),
        );
    }
}
pub(super) fn event(
    app: &tauri::AppHandle,
    profile: String,
    topic: Topic,
    kind: &str,
    task: Option<String>,
    session: Option<String>,
    session_state: Option<String>,
) {
    if let Some(state) = app.try_state::<Arc<ControlState>>() {
        let _ = state.events.send(ProfileEvent {
            profile,
            event: Event {
                topic,
                kind: kind.into(),
                task,
                session,
                state: session_state,
            },
        });
    }
}
pub(super) fn shutdown(app: &tauri::AppHandle) {
    super::system::shutdown(app);
    if let Some(state) = app.try_state::<Arc<ControlState>>() {
        state.closing.send_replace(true);
        state.needs.shutdown();
        #[cfg(all(
            feature = "work-product",
            any(target_os = "macos", target_os = "windows")
        ))]
        state.browser.select_profile(None);
    }
}
pub(super) async fn drained(app: &tauri::AppHandle) -> bool {
    if let Some(state) = app.try_state::<Arc<ControlState>>() {
        let mut stopped = state.stopped.clone();
        return tokio::time::timeout(Duration::from_secs(3), stopped.wait_for(|v| *v))
            .await
            .is_ok_and(|r| r.is_ok());
    }
    true
}

pub(super) fn register_types(builder: Builder<tauri::Wry>) -> Builder<tauri::Wry> {
    builder
        .typ::<ControlConfirmV1>()
        .typ::<ControlPairV1>()
        .typ::<ControlSettingsV1>()
        .typ::<ControlPairAnswerV1>()
}

type Reply<T> = Result<T, ControlUiErrorV1>;

async fn with_profile<T: Send + 'static>(
    caller: WebviewWindow,
    expected_profile: String,
    command: &'static str,
    run: impl FnOnce(&ControlState, ProfileId) -> Reply<T> + Send + 'static,
) -> Reply<T> {
    let app = caller.app_handle();
    if !authorize(&caller, CallerPolicy::Main, command) || shutdown_started(app) {
        return Err(ControlUiErrorV1::Unavailable);
    }
    let profile = ProfileId::parse(&expected_profile)
        .filter(|id| id.to_string() == expected_profile)
        .ok_or(ControlUiErrorV1::Invalid)?;
    let state = app
        .try_state::<Arc<ControlState>>()
        .map(|state| Arc::clone(state.inner()))
        .ok_or(ControlUiErrorV1::Unavailable)?;
    let shell = app
        .try_state::<Handle>()
        .map(|shell| shell.inner().clone())
        .ok_or(ControlUiErrorV1::Unavailable)?;
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let profiles = shell
            .profiles()
            .recv_timeout(Duration::from_secs(2))
            .ok()
            .flatten()
            .ok_or(ControlUiErrorV1::Unavailable)?;
        if shutdown_started(&app) {
            return Err(ControlUiErrorV1::Unavailable);
        }
        check_profile(&profiles, &expected_profile)?;
        run(&state, profile)
    })
    .await
    .map_err(|_| ControlUiErrorV1::Unavailable)?
}

fn check_profile(profiles: &zephium_ipc::ProfilesView, expected: &str) -> Reply<()> {
    if profiles.private {
        return Err(ControlUiErrorV1::Private);
    }
    if profiles.current.as_deref() != Some(expected) {
        return Err(ControlUiErrorV1::ProfileClosed);
    }
    Ok(())
}

fn from_store(error: ControlStoreError) -> ControlUiErrorV1 {
    match error {
        ControlStoreError::Invalid => ControlUiErrorV1::Invalid,
        ControlStoreError::ProfileClosed => ControlUiErrorV1::ProfileClosed,
        _ => ControlUiErrorV1::Unavailable,
    }
}

fn from_request(error: Refusal) -> ControlUiErrorV1 {
    match error {
        Refusal::Invalid => ControlUiErrorV1::Invalid,
        Refusal::NotFound => ControlUiErrorV1::NotFound,
        Refusal::ConfirmTimeout => ControlUiErrorV1::Expired,
        _ => ControlUiErrorV1::Unavailable,
    }
}

fn project(snapshot: ControlStoreSnapshot, command: &str) -> ControlSettingsV1 {
    let clients = snapshot
        .clients
        .into_iter()
        .map(|client| {
            let (kind, preset) = match client.preset {
                ControlClientPreset::CommandLine => {
                    (ControlClientKindV1::Cli, ControlPresetV1::CommandLine)
                }
                ControlClientPreset::Read => (ControlClientKindV1::Mcp, ControlPresetV1::Read),
                ControlClientPreset::ReadAndChange => {
                    (ControlClientKindV1::Mcp, ControlPresetV1::ReadAndChange)
                }
            };
            ControlClientV1 {
                id: client.id,
                name: client.name,
                kind,
                connected: false,
                last_used: client.last_used.map(|at| at.to_string()),
                scopes: scope_labels(&client_scopes(
                    preset,
                    client.browser_access,
                    client.ask_start_stop,
                )),
            }
        })
        .collect();
    let recent_actions = snapshot
        .recent_actions
        .into_iter()
        .map(|row| ControlAuditV1 {
            at: row.at.to_string(),
            client: row.client,
            action: row.action,
            class: match row.class {
                ControlAuditClass::Read => ControlClassV1::Read,
                ControlAuditClass::Write => ControlClassV1::Write,
                ControlAuditClass::Act => ControlClassV1::Act,
            },
            outcome: row.outcome,
            ms: row.ms,
        })
        .collect();
    ControlSettingsV1 {
        cli_command: command.to_owned(),
        browser: None,
        cli: ControlCliStatusV1 {
            installed: false,
            version: None,
            browser_access: snapshot.cli_browser_access,
        },
        clients,
        recent_actions,
    }
}

#[tauri::command]
#[specta::specta]
pub(super) async fn control_desk_visits(
    caller: WebviewWindow,
    expected_profile: String,
    visits: ControlDeskVisitsV1,
) -> Result<(), ControlUiErrorV1> {
    with_profile(
        caller,
        expected_profile,
        "control_desk_visits",
        move |state, profile| {
            state
                .visits
                .update(profile, visits.desk, visits.baseline, visits.areas)
                .map_err(|_| ControlUiErrorV1::Invalid)
        },
    )
    .await
}

#[tauri::command]
#[specta::specta]
pub(super) async fn control_settings(
    caller: WebviewWindow,
    expected_profile: String,
) -> Result<ControlSettingsV1, ControlUiErrorV1> {
    with_profile(
        caller,
        expected_profile,
        "control_settings",
        |state, profile| state.settings(profile),
    )
    .await
}

#[tauri::command]
#[specta::specta]
pub(super) async fn control_browser_view(
    caller: WebviewWindow,
    expected_profile: String,
) -> Result<Option<ControlBrowserSessionV1>, ControlUiErrorV1> {
    with_profile(
        caller,
        expected_profile,
        "control_browser_view",
        |state, profile| {
            #[cfg(all(
                feature = "work-product",
                any(target_os = "macos", target_os = "windows")
            ))]
            return Ok(state.browser.view(profile));
            #[cfg(not(all(
                feature = "work-product",
                any(target_os = "macos", target_os = "windows")
            )))]
            {
                let _ = (state, profile);
                Ok(None)
            }
        },
    )
    .await
}

#[tauri::command]
#[specta::specta]
pub(super) async fn control_take_over_tab(
    caller: WebviewWindow,
    expected_profile: String,
    session: String,
    tab: String,
) -> Result<(), ControlUiErrorV1> {
    with_profile(
        caller,
        expected_profile,
        "control_take_over_tab",
        move |state, profile| {
            #[cfg(all(
                feature = "work-product",
                any(target_os = "macos", target_os = "windows")
            ))]
            {
                let item =
                    zephium_core::ids::ItemId::parse(&tab).ok_or(ControlUiErrorV1::Invalid)?;
                state
                    .browser
                    .take_over(profile, &session, item)
                    .map_err(|error| {
                        if error == zephium_control::wire::Error::NotFound {
                            ControlUiErrorV1::NotFound
                        } else {
                            ControlUiErrorV1::Unavailable
                        }
                    })
            }
            #[cfg(not(all(
                feature = "work-product",
                any(target_os = "macos", target_os = "windows")
            )))]
            {
                let _ = (state, profile, session, tab);
                Err(ControlUiErrorV1::Unavailable)
            }
        },
    )
    .await
}

#[cfg(all(
    feature = "work-product",
    any(target_os = "macos", target_os = "windows")
))]
pub(super) fn observe_tab(app: &tauri::AppHandle, tab: &zephium_ipc::TabView) {
    if let Some(state) = app.try_state::<Arc<ControlState>>() {
        if let Some(item) = zephium_core::ids::ItemId::parse(&tab.id) {
            state.browser.observe_tab(item);
        }
    }
}

#[tauri::command]
#[specta::specta]
pub(super) async fn control_stop_browser(
    caller: WebviewWindow,
    expected_profile: String,
    session: String,
) -> Result<ControlSettingsV1, ControlUiErrorV1> {
    with_profile(
        caller,
        expected_profile,
        "control_stop_browser",
        move |state, profile| {
            #[cfg(all(
                feature = "work-product",
                any(target_os = "macos", target_os = "windows")
            ))]
            {
                state.browser.stop(profile, &session).map_err(|error| {
                    if error == zephium_control::wire::Error::NotFound {
                        ControlUiErrorV1::NotFound
                    } else {
                        ControlUiErrorV1::Unavailable
                    }
                })?;
                state.settings(profile)
            }
            #[cfg(not(all(
                feature = "work-product",
                any(target_os = "macos", target_os = "windows")
            )))]
            {
                let _ = (state, profile, session);
                Err(ControlUiErrorV1::Unavailable)
            }
        },
    )
    .await
}

#[tauri::command]
#[specta::specta]
pub(super) async fn control_set_cli_browser_access(
    caller: WebviewWindow,
    expected_profile: String,
    on: bool,
) -> Result<ControlSettingsV1, ControlUiErrorV1> {
    with_profile(
        caller,
        expected_profile,
        "control_set_cli_browser_access",
        move |state, profile| {
            state
                .registry
                .browser_access(profile, on)
                .map_err(|_| ControlUiErrorV1::Unavailable)?;
            state.settings(profile)
        },
    )
    .await
}

#[tauri::command]
#[specta::specta]
pub(super) async fn control_revoke(
    caller: WebviewWindow,
    expected_profile: String,
    id: String,
) -> Result<ControlSettingsV1, ControlUiErrorV1> {
    with_profile(
        caller,
        expected_profile,
        "control_revoke",
        move |state, profile| {
            let row = state
                .registry
                .list(&profile.to_string())
                .map_err(|_| ControlUiErrorV1::Unavailable)?
                .into_iter()
                .find(|row| row.id == id)
                .ok_or(ControlUiErrorV1::NotFound)?;
            state
                .server
                .revoke(&row.id, row.kind)
                .map_err(|_| ControlUiErrorV1::Unavailable)?;
            state.settings(profile)
        },
    )
    .await
}

#[tauri::command]
#[specta::specta]
pub(super) async fn control_needs(
    caller: WebviewWindow,
    expected_profile: String,
) -> Result<ControlNeedsV1, ControlUiErrorV1> {
    with_profile(
        caller,
        expected_profile,
        "control_needs",
        |state, profile| {
            let (mut confirms, pairs) = state.needs.snapshot(profile);
            confirms.extend(
                state
                    .agents
                    .proposal_cards(profile)
                    .into_iter()
                    .map(|mut card| {
                        card.action_label = if card.action_label == "agents.handoff.folder" {
                            crate::menu_text::message(
                                "control_agent_handoff_folder",
                                "Choose a trusted folder for this handoff",
                            )
                        } else {
                            crate::menu_text::message("control_agent_handoff", "Agent handoff")
                        };
                        card
                    }),
            );
            Ok(ControlNeedsV1 { confirms, pairs })
        },
    )
    .await
}

#[tauri::command]
#[specta::specta]
pub(super) async fn control_answer_confirm(
    caller: WebviewWindow,
    expected_profile: String,
    id: String,
    allow: bool,
) -> Result<(), ControlUiErrorV1> {
    if let Some(request) = id.strip_prefix("proposal:") {
        let (owner, agents) = super::agent_sessions::context(&caller, "control_answer_confirm")
            .await
            .map_err(|_| ControlUiErrorV1::Unavailable)?;
        if owner.profile.to_string() != expected_profile {
            return Err(ControlUiErrorV1::ProfileClosed);
        }
        if agents
            .proposal_folder(owner, request)
            .map_err(|_| ControlUiErrorV1::NotFound)?
            && allow
        {
            let folder = super::agent_sessions::agents_pick_folder(caller.clone())
                .await
                .map_err(|_| ControlUiErrorV1::Unavailable)?;
            agents
                .choose_proposal_folder(owner, request, &folder.grant)
                .map_err(|_| ControlUiErrorV1::Unavailable)?;
        }
        let result = agents
            .answer(
                owner,
                request,
                request,
                zephium_agents::Answer::Option(if allow { "allow" } else { "deny" }.into()),
            )
            .await
            .map_err(|_| ControlUiErrorV1::Unavailable);
        emit_to_privileged(
            caller.app_handle(),
            MAIN_LABEL,
            CHANGED_EVENT,
            &owner.profile,
        );
        return result;
    }
    with_profile(
        caller,
        expected_profile,
        "control_answer_confirm",
        move |state, profile| {
            state
                .needs
                .answer_confirm(profile, &id, allow)
                .map_err(from_request)
        },
    )
    .await
}

#[tauri::command]
#[specta::specta]
pub(super) async fn control_answer_pair(
    caller: WebviewWindow,
    expected_profile: String,
    id: String,
    answer: ControlPairAnswerV1,
) -> Result<(), ControlUiErrorV1> {
    with_profile(
        caller,
        expected_profile,
        "control_answer_pair",
        move |state, profile| {
            state
                .needs
                .answer_pair(profile, &id, answer)
                .map_err(from_request)
        },
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn control_requires_the_current_regular_profile() {
        let mut profiles = zephium_ipc::ProfilesView {
            current: Some("current".to_owned()),
            private: false,
            private_tabs: None,
            profiles: Vec::new(),
        };
        assert_eq!(check_profile(&profiles, "current"), Ok(()));
        assert_eq!(
            check_profile(&profiles, "other"),
            Err(ControlUiErrorV1::ProfileClosed)
        );
        profiles.private = true;
        assert_eq!(
            check_profile(&profiles, "current"),
            Err(ControlUiErrorV1::Private)
        );
    }
}
