use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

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

struct ControlState {
    needs: ControlNeeds,
    store: Arc<SqliteStore>,
    command: &'static str,
}

impl ControlState {
    fn settings(&self, profile: ProfileId) -> Reply<ControlSettingsV1> {
        self.store
            .control_snapshot(profile)
            .map(|snapshot| project(snapshot, self.command))
            .map_err(from_store)
    }
}

pub(super) fn mount(app: &tauri::AppHandle, store: Arc<SqliteStore>) {
    let emitter = app.clone();
    app.manage(Arc::new(ControlState {
        needs: ControlNeeds::new(move |profile| {
            emit_to_privileged(&emitter, MAIN_LABEL, CHANGED_EVENT, &profile);
        }),
        store,
        command: if app.config().identifier == "app.zephium.dev" {
            "zephium-dev"
        } else {
            "zephium"
        },
    }));
}

pub(super) fn shutdown(app: &tauri::AppHandle) {
    if let Some(state) = app.try_state::<Arc<ControlState>>() {
        state.needs.shutdown();
    }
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
                .store
                .control_set_cli_browser_access(profile, on)
                .map_err(from_store)?;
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
            let at = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .ok()
                .and_then(|elapsed| i64::try_from(elapsed.as_millis()).ok())
                .ok_or(ControlUiErrorV1::Unavailable)?;
            if !state
                .store
                .control_revoke(profile, id, at)
                .map_err(from_store)?
            {
                return Err(ControlUiErrorV1::NotFound);
            }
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
            let (confirms, pairs) = state.needs.snapshot(profile);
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
