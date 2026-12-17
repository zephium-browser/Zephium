mod browser;

mod browser_action;

mod browser_native;

mod browser_projection;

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

use zephium_app::control::{client_scopes, scope_labels, ControlNeeds, Refusal};
use zephium_app::Handle;
use zephium_core::ids::ProfileId;
use zephium_ipc::control::*;
use zephium_store::{
    ControlAuditClass, ControlClientPreset, ControlStoreError, ControlStoreSnapshot, SqliteStore,
};

pub(super) struct ControlState {
    pub(super) agents: Arc<zephium_app::agent_sessions::AgentSessions>,
    pub(super) needs: Arc<ControlNeeds>,
    registry: Arc<registry::Registry>,
    visits: Arc<zephium_app::control::DeskVisits>,
    server: Arc<Server>,

    closing: watch::Sender<bool>,
    stopped: watch::Receiver<bool>,
    store: Arc<SqliteStore>,
    command: &'static str,

    browser: Arc<browser::Browser>,
}

impl ControlState {
    fn settings(&self, profile: ProfileId) -> Reply<ControlSettingsV1> {
        self.store
            .control_snapshot(profile)
            .map(|snapshot| {
                let mut view = project(snapshot, self.command);
                self.registry.settings_clients(profile, &mut view.clients);

                {
                    view.browser = self.browser.view(profile);
                }
                view
            })
            .map_err(from_store)
    }
}

use crate::{
    system::{ResourceChangeKind, ResourceChanged},
    Client, Events,
};
#[derive(Clone)]
struct Context {
    ui: Events,
    changes: broadcast::Sender<ProfileEvent>,
    providers: Arc<crate::work_provider::WorkProviders>,
    home: crate::home::HomeHost,
}
pub(super) fn mount(
    ui: &Events,
    store: Arc<SqliteStore>,
    root: &crate::ProfileDirectory,
    shell: &Handle,
    engine: Arc<zephium_engine::WebviewEngine>,
    providers: Arc<crate::work_provider::WorkProviders>,
    home: crate::home::HomeHost,
) -> std::io::Result<(Arc<ControlState>, crate::agents::Sessions)> {
    let identity = if root.temporary {
        Identity::parse("app.zephium.native")?
    } else {
        Identity::STABLE
    };
    let files = ControlFiles::open(root.path.join("control"), true)?;
    let settings = ui.clone();
    let registry = Arc::new(registry::Registry::new(store.clone(), move |profile| {
        settings.send(crate::Event::ControlSettings(profile));
    }));
    let issuer = FileGrantIssuer::bundled(registry.clone(), files.clone())
        .map_err(|_| std::io::Error::other("Cannot initialize agent control grants"))?;
    let (events, _) = broadcast::channel(64);
    let sessions = crate::agents::install(
        ui,
        &root.path,
        store.clone(),
        shell,
        engine.clone(),
        Arc::new(issuer),
        events.clone(),
    )?;
    let agents = sessions.sessions.clone();
    let app = Context {
        ui: ui.clone(),
        changes: events.clone(),
        providers,
        home,
    };
    let emitter = app.clone();
    let needs = Arc::new(ControlNeeds::new(move |profile| {
        emitter.ui.send(crate::Event::System(
            profile,
            vec![zephium_ipc::system::SystemTopicV1::Inbox],
        ));
        emitter.ui.send(crate::Event::ControlNeeds(profile));
        event(
            &emitter.changes,
            profile.to_string(),
            Topic::Needs,
            "changed",
            None,
            None,
            None,
        );
    }));
    let version = env!("CARGO_PKG_VERSION").to_string();
    let resource_window = ui.clone();
    let visits = Arc::new(zephium_app::control::DeskVisits::default());
    let frame = ui.clone();
    let browser = Arc::new(browser::Browser::new(move |profile| {
        frame.send(crate::Event::ControlSettings(profile));
    }));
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
                        resource_window
                            .send(crate::Event::System(profile, vec![Tasks, Inbox, Areas]));
                        ResourceChangeKind::Task
                    }
                    ResourceKind::Object => ResourceChangeKind::Object,
                    _ => return,
                };
                let notice = ResourceChanged {
                    profile: profile.to_string(),
                    kind,
                    id: record.id.clone(),
                    revision: record.revision.clone(),
                };
                resource_window.send(crate::Event::Resource(notice));
            }),
            needs: needs.clone(),
            version: version.clone(),
        },
        store: store.clone(),
        events: events.clone(),

        browser: browser.clone(),
    });
    let server = Arc::new(Server::new(registry.clone(), host.clone(), host, files));
    let (closing, mut close) = watch::channel(false);
    let (done, stopped) = watch::channel(false);
    let profiles = registry.profiles.subscribe();
    let state = Arc::new(ControlState {
        agents,
        needs,
        store,
        registry,
        visits,
        server: server.clone(),
        closing,
        stopped,

        browser,

        command: "zephium",
    });
    tokio::spawn(async move {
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
    Ok((state, sessions))
}
pub(super) fn profiles(state: &ControlState, view: &zephium_ipc::ProfilesView) {
    {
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
    changes: &broadcast::Sender<ProfileEvent>,
    profile: String,
    topic: Topic,
    kind: &str,
    task: Option<String>,
    session: Option<String>,
    session_state: Option<String>,
) {
    {
        let _ = changes.send(ProfileEvent {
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
pub(super) fn shutdown(state: &ControlState) {
    {
        state.closing.send_replace(true);
        state.needs.shutdown();

        state.browser.select_profile(None);
    }
}
pub(super) async fn drained(state: &ControlState) -> bool {
    {
        let mut stopped = state.stopped.clone();
        return tokio::time::timeout(Duration::from_secs(3), stopped.wait_for(|v| *v))
            .await
            .is_ok_and(|r| r.is_ok());
    }
}

type Reply<T> = Result<T, ControlUiErrorV1>;

async fn with_profile<T: Send + 'static>(
    caller: &Client,
    expected_profile: String,
    _command: &'static str,
    run: impl FnOnce(&ControlState, ProfileId) -> Reply<T> + Send + 'static,
) -> Reply<T> {
    let app = caller;
    if !caller.current() {
        return Err(ControlUiErrorV1::Unavailable);
    }
    let profile = ProfileId::parse(&expected_profile)
        .filter(|id| id.to_string() == expected_profile)
        .ok_or(ControlUiErrorV1::Invalid)?;
    let state = app.services.control.clone();
    let shell = app.services.shell.clone();
    let app = app.clone();
    tokio::task::spawn_blocking(move || {
        let profiles = shell
            .profiles()
            .recv_timeout(Duration::from_secs(2))
            .ok()
            .flatten()
            .ok_or(ControlUiErrorV1::Unavailable)?;
        if !app.current() {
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

pub async fn control_desk_visits(
    caller: &Client,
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

pub async fn control_settings(
    caller: &Client,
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

pub async fn control_browser_view(
    caller: &Client,
    expected_profile: String,
) -> Result<Option<ControlBrowserSessionV1>, ControlUiErrorV1> {
    with_profile(
        caller,
        expected_profile,
        "control_browser_view",
        |state, profile| Ok(state.browser.view(profile)),
    )
    .await
}

pub async fn control_take_over_tab(
    caller: &Client,
    expected_profile: String,
    session: String,
    tab: String,
) -> Result<(), ControlUiErrorV1> {
    with_profile(
        caller,
        expected_profile,
        "control_take_over_tab",
        move |state, profile| {
            let item = zephium_core::ids::ItemId::parse(&tab).ok_or(ControlUiErrorV1::Invalid)?;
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
        },
    )
    .await
}

pub(super) fn observe_tab(state: &ControlState, tab: &zephium_ipc::TabView) {
    {
        if let Some(item) = zephium_core::ids::ItemId::parse(&tab.id) {
            state.browser.observe_tab(item);
        }
    }
}

pub async fn control_stop_browser(
    caller: &Client,
    expected_profile: String,
    session: String,
) -> Result<ControlSettingsV1, ControlUiErrorV1> {
    with_profile(
        caller,
        expected_profile,
        "control_stop_browser",
        move |state, profile| {
            state.browser.stop(profile, &session).map_err(|error| {
                if error == zephium_control::wire::Error::NotFound {
                    ControlUiErrorV1::NotFound
                } else {
                    ControlUiErrorV1::Unavailable
                }
            })?;
            state.settings(profile)
        },
    )
    .await
}

pub async fn control_set_cli_browser_access(
    caller: &Client,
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

pub async fn control_revoke(
    caller: &Client,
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

pub async fn control_needs(
    caller: &Client,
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

pub async fn control_answer_confirm(
    caller: &Client,
    expected_profile: String,
    id: String,
    allow: bool,
    folder: Option<std::path::PathBuf>,
) -> Result<(), ControlUiErrorV1> {
    if let Some(request) = id.strip_prefix("proposal:") {
        let (owner, agents) = crate::agents::context(caller, "control_answer_confirm")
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
            let folder = crate::agents::agents_pick_folder(
                caller,
                folder.ok_or(ControlUiErrorV1::Unavailable)?,
            )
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
        caller
            .services
            .events
            .send(crate::Event::ControlNeeds(owner.profile));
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

pub async fn control_answer_pair(
    caller: &Client,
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
