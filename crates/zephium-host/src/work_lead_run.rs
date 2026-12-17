//! Work uses the person's chosen models. Engine searches read the results
//! with the public reader first, then in a temporary native view when rendering is needed.
use super::*;
use zephium_app::work_lead::{LeadModel, WorkLeadModels, WorkLeadService};
use zephium_core::work::model::WorkModelRole;

/// The models for each role; a helper role without its own model uses the
/// lead's. `None` when no lead model resolves, and the run is refused.
pub(crate) async fn models(
    profile: ProfileId,
    work: Option<zephium_core::work::WorkId>,
) -> Option<WorkLeadModels> {
    // Hosted calls are noted against their task on this computer, for the
    // usage history; the service is never told the task.
    let source = work.map(|work| zephium_app::work_models::WorkCallSource::Task {
        profile: profile.to_string(),
        work: work.to_string(),
    });
    let resolve = |role| {
        let source = source.clone();
        async move {
            zephium_app::work_models::resolve_entry_for(profile, role, source)
                .await
                .ok()
                .map(|(entry, client)| LeadModel { entry, client })
        }
    };
    let lead = resolve(WorkModelRole::Lead).await?;
    let page = resolve(WorkModelRole::Page)
        .await
        .unwrap_or_else(|| lead.clone());
    let light = resolve(WorkModelRole::Light)
        .await
        .unwrap_or_else(|| page.clone());
    Some(WorkLeadModels { lead, page, light })
}

/// Prefer the person's configured engine when it has a usable results URL.
async fn search_backend(
    store: Arc<zephium_store::SqliteStore>,
    models: &WorkLeadModels,
) -> Box<dyn zephium_core::work::search::WorkPublicSearchProvider> {
    let (engine, template) = search_engine(store).await;
    match zephium_agentic::BrowserSearch::try_new(engine, &template) {
        Ok(search) => Box::new(search),
        Err(_) => Box::new(NoSearch::for_models(models)),
    }
}
/// The engine the person searches with in the address bar, and their
/// custom engine's address.
async fn search_engine(
    store: Arc<zephium_store::SqliteStore>,
) -> (zephium_core::search::SearchEngine, String) {
    use zephium_core::ports::store::Store;
    tokio::task::spawn_blocking(move || {
        Some((
            store
                .app_setting("search.engine")
                .as_deref()
                .and_then(zephium_core::search::SearchEngine::from_id)
                .unwrap_or_default(),
            store.app_setting("search.custom-url").unwrap_or_default(),
        ))
    })
    .await
    .ok()
    .flatten()
    .unwrap_or_default()
}
/// The page agent runs on the page model the person chose; a page model that
/// cannot call tools leaves the page to the lead model.
fn page_model(
    models: &WorkLeadModels,
) -> Result<zephium_agentic::AgentProviderModelClient, WorkError> {
    for model in [&models.page, &models.lead] {
        if let Ok(page) =
            zephium_agentic::AgentProviderModelClient::try_new(&model.entry, model.client.clone())
        {
            record_diagnostic(format_args!(
                "work: phase=lead state=page_model model={} vision={} priced={}",
                model.entry.id,
                page.supports_vision(),
                page.is_priced()
            ));
            return Ok(page);
        }
    }
    record_diagnostic(format_args!("work: phase=lead state=page_model model=none"));
    Err(WorkError::Unavailable)
}

/// No search backend: every search is refused before anything is sent.
struct NoSearch {
    free_models: bool,
}

impl NoSearch {
    fn for_models(models: &WorkLeadModels) -> Self {
        Self {
            free_models: models.all_free(),
        }
    }
}

impl zephium_core::work::search::WorkPublicSearchProvider for NoSearch {
    fn grant(&self) -> Option<(zephium_core::work::search::WorkSearchProvider, String)> {
        // Only an all-free run may proceed without a usable search backend.
        // This grant admits no search dispatch or billed fallback.
        self.free_models.then(|| {
            (
                zephium_core::work::search::WorkSearchProvider::Browser,
                "custom".into(),
            )
        })
    }
    fn search<'a>(
        &'a self,
        _scope: &'a zephium_core::work::search::WorkPublicSearchScope,
        _context: &'a [zephium_core::work::context::WorkContextBody],
        _limits: zephium_core::work::runtime::WorkExecutionLimits,
    ) -> zephium_core::work::search::WorkPublicSearchFuture<'a> {
        Box::pin(async {
            Err(
                zephium_core::work::search::WorkPublicSearchError::NotDispatched(
                    WorkError::Unavailable,
                ),
            )
        })
    }
}

impl WorkProviders {
    pub(super) async fn lead(
        &self,
        shell: zephium_app::Handle,
        profile: ProfileId,
        command: zephium_ipc::work::WorkCommandV1,
        selections: (
            Option<zephium_core::work::context::WorkContextSelectionV1>,
            Option<zephium_core::work::desk::DeskAgentSelection>,
        ),
        models: WorkLeadModels,
        signed_in: zephium_ipc::work::WorkSignedInV1,
    ) -> Result<WorkOperationStateV1, WorkError> {
        use zephium_agentic::AgentProviderTransportConfig;
        let (context, desk_context) = selections;
        if !matches!(
            command.intent,
            zephium_core::work::runtime::WorkRuntimeIntent::BeginAgent { .. }
        ) {
            return Err(WorkError::Invalid);
        }
        let binding_request = shell.work_profile_binding();
        let binding = tokio::time::timeout(std::time::Duration::from_secs(8), async move {
            loop {
                if let Some(binding) = binding_request.try_recv() {
                    break binding;
                }
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            }
        })
        .await
        .map_err(|_| WorkError::Unavailable)?;
        let zephium_app::AgentWorkProfileReadiness::Ready(binding) = binding else {
            return Err(WorkError::ProfileUnavailable);
        };
        if binding.profile() != profile {
            return Err(WorkError::ProfileUnavailable);
        }
        let search = search_backend(self.store.clone(), &models).await;
        record_diagnostic(format_args!(
            "work: phase=lead state=models lead={} page={} light={}",
            models.lead.entry.id, models.page.entry.id, models.light.entry.id
        ));
        let page = page_model(&models)?;
        // Typed decisions the recommended backend leaves open go to the light
        // model; one that cannot call tools leaves them to the page model.
        let light = zephium_agentic::AgentProviderModelClient::try_new(
            &models.light.entry,
            models.light.client.clone(),
        )
        .ok();
        let callback = shell.callback_handle();
        let work = command.work;
        let started = std::time::Instant::now();
        let service = WorkLeadService::new(shell)
            .without_computer()
            .with_desk_context(desk_context)
            .with_signed_in_intent(signed_in)
            .with_diagnostic(|event| {
                record_diagnostic(format_args!("work: phase=lead event={event:?}"));
            });

        let projection = service
            .run(
                profile,
                command,
                context,
                models,
                search.as_ref(),
                |probe, request| {
                    let callback = &callback;
                    let page = page.clone();
                    let light = light.clone();
                    async move {
                        // The catalog model is unused: the chosen page model carries its own.
                        let mut settings = zephium_work_composition::durable_runtime::WorkBrowserAdapterSettings::new(
                            binding,
                            zephium_agent_controller::AgentBrowserModel::SHIPPING,
                            zephium_app::AgentWorkApplicationConfig::new(
                                zephium_agent_runtime::AgentRuntimeConfig::STANDARD,
                                AgentProviderTransportConfig::STANDARD,
                            ),
                            zephium_agent_controller::AgentBrowserModelAccess::Chosen(page),
                        );
                        settings.decisions = zephium_work_composition::durable_runtime::WorkDecisionPreference::Emulation;
                        settings.decision_model = light;
                        settings.refusal_diagnostic = Some(|stage| {
                            record_diagnostic(format_args!("work: phase=agent_browser refused={stage}"));
                        });
                        let result = self.browser.run_agent_step(callback, &probe, request, settings).await;
                        if let Err(error) = &result {
                            record_diagnostic(format_args!("work: attempt={} phase=agent_browser failure={error:?}", probe.attempt()));
                        }
                        result
                    }
                },
                |observer| self.activity.track(observer),
            )
            .await;
        match &projection {
            Ok(projection) => {
                if let Some(fact) = projection.executions.last() {
                    record_diagnostic(format_args!(
                        "work: work={work} phase=lead status={:?} steps={} parts={} artifacts={} elapsed_ms={}",
                        fact.status,
                        fact.steps.len(),
                        fact.parts.len(),
                        fact.artifacts.len(),
                        started.elapsed().as_millis()
                    ));
                }
            }
            Err(error) => record_diagnostic(format_args!(
                "work: work={work} phase=lead failure={error:?} elapsed_ms={}",
                started.elapsed().as_millis()
            )),
        }
        Ok(WorkOperationStateV1::Settled {
            response: WorkResponseV1 {
                version: 1,
                profile: profile.to_string(),
                reply: WorkReplyV1::Projection {
                    projection: Box::new(projection?),
                },
            },
        })
    }
}
