use serde::Deserialize;
use tauri::WebviewWindow;
use zephium_core::work::desk::{
    validate_desk_agent_text, MAX_DESK_AGENT_CONTEXT, MAX_DESK_AGENT_TEXT,
};
use zephium_ipc::desk_agent::{
    DeskAgentIntentV1, DeskAgentRefusalV1 as Refusal, DeskAgentResponseV1,
};

pub(crate) struct BoundedDeskAgentIntent(Result<DeskAgentIntentV1, Refusal>);

impl specta::function::FunctionArg for BoundedDeskAgentIntent {
    fn to_datatype(types: &mut specta::Types) -> Option<specta::datatype::DataType> {
        <DeskAgentIntentV1 as specta::function::FunctionArg>::to_datatype(types)
    }
}

impl<'de, R: tauri::Runtime> tauri::ipc::CommandArg<'de, R> for BoundedDeskAgentIntent {
    fn from_command(
        command: tauri::ipc::CommandItem<'de, R>,
    ) -> Result<Self, tauri::ipc::InvokeError> {
        let value = match command.message.payload() {
            tauri::ipc::InvokeBody::Json(payload) => payload.get(command.key),
            tauri::ipc::InvokeBody::Raw(_) => None,
        };
        Ok(Self(decode(value)))
    }
}

fn decode(value: Option<&serde_json::Value>) -> Result<DeskAgentIntentV1, Refusal> {
    const MAX_FIELDS: usize = 7;
    const MAX_CONTEXT_FIELDS: usize = 4;
    const ID_BYTES: usize = 26;
    let value = value.ok_or(Refusal::Invalid)?;
    let fields = value.as_object().ok_or(Refusal::Invalid)?;
    if fields.len() > MAX_FIELDS {
        return Err(Refusal::Invalid);
    }
    for (name, field) in fields {
        match name.as_str() {
            "text" => {
                let text = field.as_str().ok_or(Refusal::Invalid)?;
                if text.len() > MAX_DESK_AGENT_TEXT * 4 {
                    return Err(Refusal::Invalid);
                }
                validate_desk_agent_text(text)?;
            }
            "context" => {
                let context = field.as_array().ok_or(Refusal::Invalid)?;
                if context.len() > MAX_DESK_AGENT_CONTEXT {
                    return Err(Refusal::Invalid);
                }
                for node in context {
                    let node = node.as_object().ok_or(Refusal::Invalid)?;
                    if node.len() > MAX_CONTEXT_FIELDS
                        || node.iter().any(|(key, value)| {
                            key.len() > ID_BYTES
                                || value.as_str().is_none_or(|value| value.len() > ID_BYTES)
                        })
                    {
                        return Err(Refusal::Invalid);
                    }
                }
            }
            "option"
                if field.is_null()
                    || field.as_u64().is_some_and(|index| {
                        index < zephium_core::work::runtime::MAX_WORK_ASK_OPTIONS as u64
                    }) => {}
            "about" | "choice" if field.is_null() => {}
            "kind" | "desk" | "command" | "request" | "about" | "ask" | "choice" | "visit"
                if field.as_str().is_some_and(|text| text.len() <= ID_BYTES) => {}
            _ => return Err(Refusal::Invalid),
        }
    }
    DeskAgentIntentV1::deserialize(value).map_err(|_| Refusal::Invalid)
}

#[tauri::command]
#[specta::specta]
pub(crate) async fn desk_agent_call(
    caller: WebviewWindow,
    app: tauri::AppHandle,
    intent: BoundedDeskAgentIntent,
) -> DeskAgentResponseV1 {
    let result = async {
        if !super::authorize(&caller, super::CallerPolicy::Main, "desk_agent_call")
            || super::shutdown_started(&app)
        {
            return Err(Refusal::Busy);
        }
        let intent = intent.0?;
        #[cfg(feature = "work-product")]
        return apply(&app, intent).await;
        #[cfg(not(feature = "work-product"))]
        {
            let _ = intent;
            Err(Refusal::Busy)
        }
    }
    .await;
    result.unwrap_or_else(|refusal| DeskAgentResponseV1::Refused { refusal })
}

#[cfg(feature = "work-product")]
async fn call_shell<T: Send + 'static>(
    shell: &zephium_app::Handle,
    mail: impl FnOnce(zephium_app::home::Reply<Result<T, Refusal>>) -> zephium_app::home::HomeCommand,
) -> Result<T, Refusal> {
    let (send, receive) = tokio::sync::oneshot::channel();
    if !shell.dispatch(zephium_app::Command::Home(Box::new(mail(
        zephium_app::home::Reply::new(move |result| {
            let _ = send.send(result);
        }),
    )))) {
        return Err(Refusal::Busy);
    }
    tokio::time::timeout(super::home::RECORDS_TIMEOUT, receive)
        .await
        .map_err(|_| Refusal::Unknown)?
        .map_err(|_| Refusal::Unknown)?
}

#[cfg(feature = "work-product")]
async fn apply(
    app: &tauri::AppHandle,
    intent: DeskAgentIntentV1,
) -> Result<DeskAgentResponseV1, Refusal> {
    use super::desk_agent_projection::{display, request, AgentPictures};
    use super::work_product::WorkProductState;
    use tauri::Manager;
    use zephium_app::home::{DeskAgentResult, HomeCommand};
    use zephium_core::work::runtime::routine_agent_intent;
    use zephium_ipc::desk_agent::DeskAgentSnapshotV1;
    use zephium_ipc::work::{WorkCommandV1, WorkOperationV1};

    let shell = app
        .try_state::<zephium_app::Handle>()
        .ok_or(Refusal::Busy)?
        .inner()
        .clone();
    let owner = app.try_state::<WorkProductState>().ok_or(Refusal::Busy)?;
    let desk = intent.desk();
    let scope = call_shell(&shell, |done| HomeCommand::DeskAgentScope { desk, done }).await?;
    let starting = matches!(
        intent,
        DeskAgentIntentV1::Ask { .. }
            | DeskAgentIntentV1::Again { .. }
            | DeskAgentIntentV1::KeepGoing { .. }
    );
    let (running, active) = owner.operations.desk_active(scope.profile)?;
    if !zephium_app::work_models::ready(scope.profile).await {
        return Err(Refusal::Model);
    }
    let reservation = starting
        .then(|| owner.operations.reserve_desk())
        .transpose();
    let may_start = reservation.as_ref().map(|_| ()).map_err(|refusal| *refusal);
    let result = call_shell(&shell, |done| HomeCommand::DeskAgent {
        scope,
        intent: Box::new(intent),
        active: active.clone(),
        may_start,
        done,
    })
    .await?;
    match result {
        DeskAgentResult::Read {
            records,
            pictures,
            foreground,
            tabs,
            mut elsewhere,
        } => {
            let requests = records
                .records
                .into_iter()
                .map(|record| {
                    let live = active.contains(&record.work.work.id);
                    let frames = if foreground {
                        owner.providers.activity.desk_pages(&record.work)
                    } else {
                        Vec::new()
                    };
                    let pictures = AgentPictures {
                        profile: scope.profile,
                        desk,
                        pictures: &pictures,
                        tabs: &tabs,
                        live: &frames,
                    };
                    request(record, live, &pictures)
                })
                .collect();
            for desk in &mut elsewhere {
                desk.name = display(
                    &desk.name,
                    zephium_core::work::environment::MAX_ENVIRONMENT_TITLE_BYTES,
                );
            }
            Ok(DeskAgentResponseV1::Snapshot {
                snapshot: DeskAgentSnapshotV1 {
                    desk,
                    requests,
                    elsewhere,
                    running,
                    omitted: records.omitted,
                    unreadable: records.unreadable,
                },
            })
        }
        DeskAgentResult::Applied => Ok(DeskAgentResponseV1::Applied),
        DeskAgentResult::Start {
            work,
            revision,
            command,
            context,
            replayed,
            started,
        } => {
            if replayed {
                return if started || active.contains(&work) {
                    Ok(DeskAgentResponseV1::Admitted { request: work })
                } else {
                    Err(Refusal::Unknown)
                };
            }
            let input = WorkOperationV1::Run {
                command: WorkCommandV1 {
                    version: 1,
                    work,
                    expected_revision: revision,
                    command,
                    intent: routine_agent_intent(),
                },
                context: None,
                signed_in: Default::default(),
            };
            let reservation = reservation?.ok_or(Refusal::Busy)?;
            let provider = owner.providers.clone();
            let task = input.clone();
            let notify = {
                let shell = shell.clone();
                move || {
                    let _ = shell.dispatch(zephium_app::Command::WorkChanged(
                        zephium_ipc::work::WorkChangedV1 {
                            profile: scope.profile.to_string(),
                            work,
                        },
                    ));
                }
            };
            let on_settled = notify.clone();
            owner
                .operations
                .admit_desk(
                    (scope.profile, command),
                    input,
                    reservation,
                    on_settled,
                    async move {
                        provider
                            .run_with_desk_context(shell, scope.profile, task, context)
                            .await
                    },
                )
                .map_err(|error| {
                    if error == zephium_core::work::WorkError::Capacity {
                        Refusal::Running
                    } else {
                        error.into()
                    }
                })?;
            notify();
            Ok(DeskAgentResponseV1::Admitted { request: work })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use zephium_core::work::{WorkCommandId, WorkEnvironmentId};

    #[test]
    fn agent_input_refuses_hostile_text_and_untyped_authority() {
        let base = json!({
            "kind": "ask", "desk": WorkEnvironmentId::generate(), "command": WorkCommandId::generate(),
            "text": "界".repeat(MAX_DESK_AGENT_TEXT), "context": [], "about": null
        });
        assert!(decode(Some(&base)).is_ok());
        for text in [
            "a".repeat(MAX_DESK_AGENT_TEXT + 1),
            "\u{202e}change".to_owned(),
            "nul\0".to_owned(),
        ] {
            let mut request = base.clone();
            request["text"] = json!(text);
            assert!(matches!(decode(Some(&request)), Err(Refusal::Invalid)));
        }
        let mut request = base.clone();
        request["grant"] = json!({"private": false});
        assert!(matches!(decode(Some(&request)), Err(Refusal::Invalid)));
        let mut request = base.clone();
        request["context"] = json!(vec![
            json!({"kind": "search", "search": "0000000000000001"});
            MAX_DESK_AGENT_CONTEXT
        ]);
        assert!(decode(Some(&request)).is_ok());
        request["context"]
            .as_array_mut()
            .unwrap()
            .push(json!({"kind": "page", "page": 10}));
        assert!(matches!(decode(Some(&request)), Err(Refusal::Invalid)));
    }
}
