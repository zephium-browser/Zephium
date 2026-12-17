pub mod connections;
pub mod folders;
pub mod human;
pub mod personal;
pub mod sites;
pub mod website_data;

use crate::Client;
use zephium_core::work::{WorkCommandId, WorkId};
use zephium_core::{ids::ProfileId, work::WorkError};
use zephium_ipc::work::{WorkCallV1, WorkResponseV1};
use zephium_ipc::work::{WorkOperationResponseV1, WorkOperationStateV1, WorkOperationV1};

async fn selected_work(app: &Client, profile: &str, work: WorkId) -> Result<ProfileId, WorkError> {
    if !app.current() {
        return Err(WorkError::Shutdown);
    }
    let profile = ProfileId::parse(profile)
        .filter(|id| id.to_string() == profile)
        .ok_or(WorkError::Invalid)?;
    let shell = &app.services.shell;
    let response = tokio::time::timeout(
        std::time::Duration::from_secs(8),
        admit("projection", None, || shell.work_projection(profile, work)).await?,
    )
    .await
    .map_err(|_| WorkError::Unavailable)??;
    if response.profile != profile {
        return Err(WorkError::ProfileUnavailable);
    }
    Ok(profile)
}

pub async fn work_activity(
    caller: &Client,
    expected_profile: String,
    work: WorkId,
) -> zephium_ipc::work::WorkActivityResponseV1 {
    let app = caller.clone();
    let result = async {
        if !caller.current() {
            return Err(WorkError::Unavailable);
        }
        let profile = ProfileId::parse(&expected_profile)
            .filter(|id| id.to_string() == expected_profile)
            .ok_or(WorkError::Invalid)?;
        let response = tokio::time::timeout(
            std::time::Duration::from_secs(8),
            app.services.shell.work_projection(profile, work)?,
        )
        .await
        .map_err(|_| WorkError::Unavailable)??;
        if response.profile != profile {
            return Err(WorkError::ProfileUnavailable);
        }
        let zephium_core::work::port::WorkReply::Runtime(state) = response.reply else {
            return Err(WorkError::Invalid);
        };

        {
            let activity = &app.services.providers.activity;
            Ok((activity.read(&state), activity.read_pages(&state)))
        }
    }
    .await;
    let (signals, pages, error) = match result {
        Ok((signals, pages)) => (signals, pages, None),
        Err(error) => (Vec::new(), Vec::new(), Some(error.into())),
    };
    zephium_ipc::work::WorkActivityResponseV1 {
        version: 1,
        profile: expected_profile,
        work,
        signals,
        pages,
        error,
    }
}

pub async fn work_operation(
    caller: &Client,
    expected_profile: String,
    operation: WorkCommandId,
    input: WorkOperationV1,
    desk: Option<zephium_core::work::WorkEnvironmentId>,
) -> WorkOperationResponseV1 {
    let app = caller.clone();
    let result = async {
        if !caller.current() {
            return Err(WorkError::Unavailable);
        }
        if serde_json::to_vec(&input).map_or(true, |bytes| {
            bytes.len() > zephium_core::work::MAX_WORK_REQUEST_BYTES
        }) {
            return Err(WorkError::Capacity);
        }
        let profile = selected_work(&app, &expected_profile, input.work()).await?;
        if let Some(id) = desk {
            use zephium_core::work::environment::{
                WorkEnvironmentCall, WorkEnvironmentReference, WorkEnvironmentReply,
            };
            let request = app.services.shell.work_call(
                profile,
                WorkCallV1::Environment { version: 1, request: WorkEnvironmentCall::ReadSelected { id } },
            )?;
            let response = tokio::time::timeout(std::time::Duration::from_secs(8), request.response(profile))
                .await.map_err(|_| WorkError::Unavailable)?;
            if !matches!(
                response.reply,
                zephium_ipc::work::WorkReplyV1::Environment { reply: WorkEnvironmentReply::Snapshot { snapshot } }
                    if snapshot.id == id && snapshot.profile == profile
                        && snapshot.lifecycle == zephium_core::work::WorkLifecycle::Active
                        && snapshot.elements.iter().any(|element| matches!(
                            element.reference,
                            WorkEnvironmentReference::Objective { objective } if objective == input.work()
                        ))
                        && !matches!(&input, WorkOperationV1::Run { context: Some(context), .. } if context.environment != id)
            ) {
                return Err(WorkError::NotFound);
            }
        }

        {
            let owner = &app.services;
            let provider = owner.providers.clone();
            let shell = app.services.shell.clone();
            let task_input = input.clone();
            owner
                .operations
                .admit((profile, operation), input, async move {
                    provider.run(shell, profile, task_input).await
                })
        }

    }
    .await;
    WorkOperationResponseV1 {
        version: 1,
        profile: expected_profile,
        operation,
        state: result.unwrap_or_else(|error| WorkOperationStateV1::Refused {
            error: error.into(),
        }),
    }
}

pub struct DraftEdit {
    pub expected_profile: String,
    pub work: WorkId,
    pub expected_revision: zephium_core::work::WorkRevision,
    pub command: WorkCommandId,
    pub execution: zephium_core::work::WorkExecutionId,
    pub artifact: zephium_core::work::WorkArtifactId,
    pub body: String,
}

/// Persist only the user's draft body. The original agent artifact and a live
/// execution remain unchanged; the returned user revision can be preserved.
pub async fn work_edit_draft(caller: &Client, edit: DraftEdit) -> WorkResponseV1 {
    let DraftEdit {
        expected_profile,
        work,
        expected_revision,
        command,
        execution,
        artifact,
        body,
    } = edit;
    let app = caller.clone();
    use zephium_core::work::{
        artifact::WorkArtifactDataV1, port::WorkReply, runtime::WorkRuntimeIntent,
    };
    let result = async {
        if !caller.current() || body.len() > 16_000 {
            return Err(WorkError::Invalid);
        }
        let profile = ProfileId::parse(&expected_profile)
            .filter(|id| id.to_string() == expected_profile)
            .ok_or(WorkError::Invalid)?;
        let response = tokio::time::timeout(
            std::time::Duration::from_secs(8),
            app.services.shell.work_projection(profile, work)?,
        )
        .await
        .map_err(|_| WorkError::Unavailable)??;
        if response.profile != profile {
            return Err(WorkError::ProfileUnavailable);
        }
        let WorkReply::Runtime(projection) = response.reply else {
            return Err(WorkError::Invalid);
        };
        if projection.work.revision != expected_revision {
            return Err(WorkError::Conflict);
        }
        let execution = projection
            .executions
            .iter()
            .find(|e| e.id == execution)
            .ok_or(WorkError::NotFound)?;
        let original = execution
            .artifacts
            .iter()
            .find(|a| a.id == artifact)
            .ok_or(WorkError::NotFound)?;
        let edited = execution
            .user_artifacts
            .iter()
            .find(|u| u.artifact == artifact && u.edited_data.is_some());
        let mut data = edited
            .and_then(|u| u.edited_data.clone())
            .unwrap_or_else(|| original.data.clone());
        let WorkArtifactDataV1::Draft { body: current, .. } = &mut data else {
            return Err(WorkError::Invalid);
        };
        *current = body;
        let evidence = edited.map_or_else(|| original.evidence.clone(), |u| u.evidence.clone());
        data.validate(evidence.len())?;
        Ok(WorkCallV1::Execute {
            command: zephium_ipc::work::WorkCommandV1 {
                version: 1,
                work,
                expected_revision,
                command,
                intent: WorkRuntimeIntent::EditArtifact {
                    execution: execution.id,
                    artifact,
                    data,
                    evidence,
                },
            },
        })
    }
    .await;
    match result {
        Ok(call) => work_call(caller, expected_profile, call).await,
        Err(error) => WorkResponseV1 {
            version: 1,
            profile: expected_profile,
            reply: zephium_ipc::work::WorkReplyV1::Error {
                error: error.into(),
            },
        },
    }
}

/// Manifest preview for the composer. Bodies never cross this boundary.
pub async fn work_context_preview(
    caller: &Client,
    expected_profile: String,
    purpose: zephium_core::work::context::WorkContextPurpose,
    selection: zephium_core::work::context::WorkContextSelectionV1,
) -> zephium_ipc::work::WorkContextPreviewV1 {
    let app = caller.clone();
    use zephium_ipc::work::WorkContextPreviewV1;
    let result = async {
        if !caller.current() {
            return Err(WorkError::Unavailable);
        }
        let profile = ProfileId::parse(&expected_profile)
            .filter(|id| id.to_string() == expected_profile)
            .ok_or(WorkError::Invalid)?;
        selection.validate()?;

        {
            let shell = app.services.shell.clone();
            tokio::time::timeout(
                std::time::Duration::from_secs(10),
                zephium_app::work_context::WorkContextAdmission::new(shell)
                    .preview(profile, purpose, &selection),
            )
            .await
            .map_err(|_| WorkError::Unavailable)?
        }
    }
    .await;
    match result {
        Ok(disclosure) => WorkContextPreviewV1::Admitted { disclosure },
        Err(error) => WorkContextPreviewV1::Refused {
            error: error.into(),
        },
    }
}

/// Whether turning Work off would stop work that is running now.
pub fn work_running(caller: &Client) -> bool {
    let app = caller.clone();
    if !caller.current() {
        return false;
    }

    {
        app.services.operations.running()
    }
}

pub async fn work_operation_status(
    caller: &Client,
    expected_profile: String,
    work: WorkId,
    operation: WorkCommandId,
    acknowledge: bool,
) -> WorkOperationResponseV1 {
    let app = caller.clone();
    let result = async {
        if !caller.current() {
            return Err(WorkError::Unavailable);
        }
        let profile = selected_work(&app, &expected_profile, work).await?;

        {
            app.services
                .operations
                .observe((profile, operation), work, acknowledge)
        }
    }
    .await;
    WorkOperationResponseV1 {
        version: 1,
        profile: expected_profile,
        operation,
        state: result.unwrap_or_else(|error| WorkOperationStateV1::Refused {
            error: error.into(),
        }),
    }
}

pub async fn work_call(
    caller: &Client,
    expected_profile: String,
    call: WorkCallV1,
) -> WorkResponseV1 {
    let app = caller.clone();
    // Invalid scope is echoed only as correlation, never used as an owner.
    let failed = |error: WorkError| WorkResponseV1 {
        version: 1,
        profile: expected_profile.clone(),
        reply: zephium_ipc::work::WorkReplyV1::Error {
            error: error.into(),
        },
    };
    if !caller.current() {
        return failed(WorkError::Unavailable);
    }
    let Some(profile) =
        ProfileId::parse(&expected_profile).filter(|id| id.to_string() == expected_profile)
    else {
        return failed(WorkError::Invalid);
    };
    if serde_json::to_vec(&call).map_or(true, |bytes| {
        bytes.len() > zephium_core::work::MAX_WORK_REQUEST_BYTES
    }) {
        return failed(WorkError::Capacity);
    }

    let shell = &app.services.shell;
    let name = call_name(&call);
    let request = match admit(name, call_fault(&call), || {
        shell.work_call(profile, call.clone())
    })
    .await
    {
        Ok(request) => request,
        Err(error) => return failed(error),
    };
    // An admitted Store operation may commit after observation expires. Its
    // stable command identity remains replayable through the original Store.
    let response =
        match tokio::time::timeout(std::time::Duration::from_secs(8), request.response(profile))
            .await
        {
            Ok(response) => response,
            Err(_) => failed(WorkError::OutcomeUnknown),
        };
    if let zephium_ipc::work::WorkReplyV1::Error { error } = &response.reply
        && name.starts_with("environment:c")
    {
        trace(format_args!("work: phase=call call={name} error={error:?}"));
    }
    response
}

/// The application admits four Work documents at a time. A refusal at that
/// bound is a queue, not an answer: wait briefly for a permit before refusing.
async fn admit<T>(
    name: &str,
    fault: Option<&'static str>,
    mut submit: impl FnMut() -> Result<T, WorkError>,
) -> Result<T, WorkError> {
    const WAIT: std::time::Duration = std::time::Duration::from_secs(4);
    let mut waited = std::time::Duration::ZERO;
    let mut delay = std::time::Duration::from_millis(25);
    loop {
        match submit() {
            Err(WorkError::Capacity) if waited < WAIT => {
                tokio::time::sleep(delay).await;
                waited += delay;
                delay = (delay * 2).min(std::time::Duration::from_millis(400));
            }
            result => {
                if let Err(error) = &result {
                    trace(format_args!("{}", refusal(name, *error, fault, waited)));
                } else if !waited.is_zero() {
                    trace(format_args!(
                        "work: phase=call call={name} waited_ms={}",
                        waited.as_millis()
                    ));
                }
                return result;
            }
        }
    }
}

fn refusal(
    name: &str,
    error: WorkError,
    fault: Option<&'static str>,
    waited: std::time::Duration,
) -> String {
    let fault = match (error, fault) {
        (WorkError::Invalid, Some(fault)) => format!(" fault={fault}"),
        _ => String::new(),
    };
    format!(
        "work: phase=call call={name} refused={error:?}{fault} waited_ms={}",
        waited.as_millis()
    )
}

/// The bound a refused checkpoint view broke, named for the log.
fn call_fault(call: &WorkCallV1) -> Option<&'static str> {
    use zephium_core::work::environment::WorkEnvironmentCall;
    match call {
        WorkCallV1::Environment {
            request: WorkEnvironmentCall::Checkpoint { view, .. },
            ..
        } => view.fault().map(|fault| fault.name()),
        _ => None,
    }
}

fn trace(arguments: std::fmt::Arguments<'_>) {
    super::write_diagnostic(arguments);
}

fn call_name(call: &WorkCallV1) -> &'static str {
    use zephium_core::work::environment::WorkEnvironmentCall;
    match call {
        WorkCallV1::Environment { request, .. } => match request {
            WorkEnvironmentCall::ComposerRead { .. } => "environment:composer_read",
            WorkEnvironmentCall::ComposerSave { .. } => "environment:composer_save",
            WorkEnvironmentCall::Checkpoint { .. } => "environment:checkpoint",
            WorkEnvironmentCall::Command { .. } => "environment:command",
            WorkEnvironmentCall::Open { .. } => "environment:open",
            WorkEnvironmentCall::Read { .. } | WorkEnvironmentCall::ReadSelected { .. } => {
                "environment:read"
            }
            WorkEnvironmentCall::FindObjective { .. } => "environment:find_objective",
            WorkEnvironmentCall::List { .. } => "environment:list",
        },
        WorkCallV1::Query { .. } => "query",
        WorkCallV1::Author { .. } => "author",
        WorkCallV1::Execute { .. } => "execute",
    }
}
