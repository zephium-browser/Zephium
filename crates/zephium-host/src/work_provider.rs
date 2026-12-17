//! Trusted capability-provider composition. This module is dormant until an
//! admitted user operation; no model selects credentials, configuration or ports.
use std::sync::Arc;
use zephium_core::{ids::ProfileId, work::WorkError};
use zephium_ipc::work::{WorkOperationStateV1, WorkOperationV1};
#[cfg(any(target_os = "macos", target_os = "windows"))]
use zephium_ipc::work::{WorkReplyV1, WorkResponseV1};

#[cfg(any(target_os = "macos", target_os = "windows"))]
#[path = "work_lead_run.rs"]
mod lead;

pub(crate) struct WorkProviders {
    pub(crate) activity: super::work_activity::WorkActivity,
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    pub(crate) browser: zephium_work_composition::NativeWorkComposition,
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    store: Arc<zephium_store::SqliteStore>,
}
impl WorkProviders {
    pub(crate) fn new(
        engine: Arc<zephium_engine::WebviewEngine>,
        store: Arc<zephium_store::SqliteStore>,
    ) -> Self {
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        let _ = engine;
        // The page lane and searches log their refusals as closed facts.
        zephium_app::work_trace::install(Arc::new(record_diagnostic));
        zephium_app::work_trace::install_record_media(Arc::new(|event| {
            record_diagnostic(format_args!(
                "work: phase=record_media detail={event:?}; content=redacted"
            ));
        }));
        record_diagnostic(format_args!(
            "work: event=session_started build={} content=redacted",
            option_env!("ZEPHIUM_BUILD_REVISION").unwrap_or("unknown")
        ));
        // A request may offer a grant for a signed-in attached tab: the engine
        // answers whether the profile holds cookies for a site, nothing more.
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        {
            let engine = engine.clone();
            let loads = engine.clone();
            zephium_app::work_context::install_session_presence(Arc::new(move |profile, hosts| {
                engine.work_sessions_present(profile, hosts)
            }));
            zephium_app::work_context::install_site_loads(Arc::new(move |profile, site| {
                loads.work_site_loads(profile, site)
            }));
        }
        Self {
            activity: super::work_activity::WorkActivity::new(Some(store.clone())),
            #[cfg(any(target_os = "macos", target_os = "windows"))]
            browser: zephium_work_composition::NativeWorkComposition::new(engine, store.clone()),
            #[cfg(any(target_os = "macos", target_os = "windows"))]
            store,
        }
    }

    pub(crate) async fn run(
        &self,
        shell: zephium_app::Handle,
        profile: ProfileId,
        input: WorkOperationV1,
    ) -> WorkOperationStateV1 {
        self.run_with_desk_context(shell, profile, input, None)
            .await
    }

    pub(crate) async fn run_with_desk_context(
        &self,
        shell: zephium_app::Handle,
        profile: ProfileId,
        input: WorkOperationV1,
        desk_context: Option<zephium_core::work::desk::DeskAgentSelection>,
    ) -> WorkOperationStateV1 {
        let work = input.work();
        let phase = match &input {
            WorkOperationV1::ReadPublic { .. } => "public_read",
            WorkOperationV1::Run { .. } => "run",
            WorkOperationV1::Plan { .. } => "plan",
            WorkOperationV1::PreparePlan { .. } => "prepare_plan",
            WorkOperationV1::Prepare { .. } => "prepare",
            WorkOperationV1::PrepareAccount { .. } => "prepare_account",
            WorkOperationV1::Start { .. } => "execute",
        };
        let started = std::time::Instant::now();
        record_diagnostic(format_args!(
            "work: work={work} phase={phase} state=admitted"
        ));
        let state = match self.try_run(shell, profile, input, desk_context).await {
            Ok(state) => state,
            Err(error) => WorkOperationStateV1::Refused {
                error: error.into(),
            },
        };
        let (outcome, error) = match &state {
            WorkOperationStateV1::Planned { .. } => ("planning_response", None),
            WorkOperationStateV1::Settled { .. } => ("settled_response", None),
            WorkOperationStateV1::Refused { error } => ("refused", Some(error)),
            WorkOperationStateV1::Pending { .. } => ("pending", None),
            WorkOperationStateV1::Unknown => ("unknown", None),
        };
        record_diagnostic(format_args!(
            "work: work={work} phase={phase} state={outcome} error={error:?} elapsed_ms={}",
            started.elapsed().as_millis()
        ));
        if let WorkOperationStateV1::Planned { response } = &state
            && let Some(usage) = &response.usage
        {
            record_diagnostic(format_args!(
                    "work: work={work} phase={phase} input_tokens={} output_tokens={} cost_ceiling_micro_usd={}",
                    usage.input_tokens, usage.output_tokens, usage.cost_ceiling_micro_usd
                ));
        }
        state
    }

    async fn try_run(
        &self,
        shell: zephium_app::Handle,
        profile: ProfileId,
        input: WorkOperationV1,
        desk_context: Option<zephium_core::work::desk::DeskAgentSelection>,
    ) -> Result<WorkOperationStateV1, WorkError> {
        match input {
            WorkOperationV1::Run {
                command,
                context,
                signed_in,
            } => {
                #[cfg(not(any(target_os = "macos", target_os = "windows")))]
                {
                    let _ = (shell, command, context, signed_in, desk_context);
                    Err(WorkError::Unavailable)
                }
                #[cfg(any(target_os = "macos", target_os = "windows"))]
                {
                    let zephium_core::work::runtime::WorkRuntimeIntent::BeginAgent {
                        grant, ..
                    } = &command.intent
                    else {
                        return Err(WorkError::Invalid);
                    };
                    if command.version != 1 {
                        return Err(WorkError::Invalid);
                    }
                    grant.validate()?;
                    let Some(models) = lead::models(profile, Some(command.work)).await else {
                        record_diagnostic(format_args!("work: phase=lead state=no_model"));
                        return Err(WorkError::Unavailable);
                    };
                    self.lead(
                        shell,
                        profile,
                        command,
                        (context, desk_context),
                        models,
                        signed_in,
                    )
                    .await
                }
            }
            // The earlier runtime's public read, planning, review and start
            // are retired: every request runs as the lead.
            WorkOperationV1::ReadPublic { .. }
            | WorkOperationV1::Plan { .. }
            | WorkOperationV1::PreparePlan { .. }
            | WorkOperationV1::Prepare { .. }
            | WorkOperationV1::Start { .. } => {
                let _ = (shell, profile);
                Err(WorkError::Unavailable)
            }
            // Retired with origin grants.
            WorkOperationV1::PrepareAccount { .. } => Err(WorkError::Invalid),
        }
    }
}

pub(crate) fn record_diagnostic(arguments: std::fmt::Arguments) {
    super::write_diagnostic(arguments)
}
