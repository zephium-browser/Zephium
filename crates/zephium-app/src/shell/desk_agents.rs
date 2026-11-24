use super::*;
use crate::home::{DeskAgentResult, DeskAgentScope};
use zephium_core::search::SearchEngine;
use zephium_core::work::{
    desk::{
        validate_desk_agent_context, validate_desk_agent_text, DeskAgentCreate, DeskAgentRecord,
        DeskAgentRecords, DeskAgentSelection,
    },
    runtime::{
        WorkAskPurposeV1, WorkExecutionFact, WorkExecutionStatus, WorkRuntimeIntent,
        WorkStepKindV1, WorkStepStatus,
    },
    WorkId, WorkStepId,
};
use zephium_ipc::desk_agent::{
    DeskAgentChoiceV1, DeskAgentElsewhereV1, DeskAgentIntentV1, DeskAgentRefusalV1,
};

impl Shell {
    pub(in crate::shell) fn desk_agent_work_changed(&mut self, work: WorkId) {
        let Some(window) = self.windows.focused() else {
            return;
        };
        let (profile, space) = (window.profile, window.space);
        let Ok(DeskReply::Owner(Some(desk))) =
            self.desk_request(profile, DeskCall::OwnerOf { objective: work }, false)
        else {
            return;
        };
        if self
            .desk_request(
                profile,
                DeskCall::AgentContext {
                    environment: desk,
                    space,
                    items: Vec::new(),
                },
                true,
            )
            .is_ok()
        {
            self.desk_agent_changed(DeskAgentScope { profile, space }, desk);
        }
    }

    fn desk_agent_changed(&mut self, scope: DeskAgentScope, desk: WorkEnvironmentId) {
        if self
            .home
            .desks
            .agents
            .mark((scope.profile, scope.space), desk)
        {
            (self.emit)(Projection::DeskAgentsChanged(
                zephium_ipc::desk_agent::DeskAgentsChangedV1 { desk },
            ));
        }
    }

    pub(in crate::shell) fn desk_agent_scope(
        &mut self,
        desk: WorkEnvironmentId,
    ) -> Result<DeskAgentScope, DeskAgentRefusalV1> {
        let window = self.windows.focused().ok_or(DeskAgentRefusalV1::NotFound)?;
        let (profile, space) = (window.profile, window.space);
        if self
            .profiles
            .get(profile)
            .is_some_and(|profile| profile.kind == ProfileKind::Incognito)
        {
            return Err(DeskAgentRefusalV1::Private);
        }
        if !self.home_on() || !self.desk_profile(profile) {
            return Err(DeskAgentRefusalV1::NotFound);
        }
        self.desk_check_space(profile, space, desk)?;
        Ok(DeskAgentScope { profile, space })
    }

    pub(in crate::shell) fn desk_agent(
        &mut self,
        scope: DeskAgentScope,
        intent: DeskAgentIntentV1,
        active: &[WorkId],
        may_start: Result<(), DeskAgentRefusalV1>,
    ) -> Result<DeskAgentResult, DeskAgentRefusalV1> {
        let desk = intent.desk();
        if self.desk_agent_scope(desk)? != scope {
            return Err(DeskAgentRefusalV1::NotFound);
        }
        let DeskAgentScope { profile, space } = scope;
        use DeskAgentIntentV1 as Intent;
        match intent {
            Intent::Read { .. } => {
                let records = self.desk_agent_records(scope, desk, None)?;
                let contents = self.desk_contents(profile, space, desk)?;
                let tabs = contents
                    .pages
                    .iter()
                    .filter_map(|page| {
                        let (work, visit) = page.agent?;
                        let tab = page.tab?;
                        (self.windows.focused().is_some_and(|window| {
                            self.desk_sidebar_membership(window, tab) == Some(desk)
                        }) && self
                            .desk_current_binding(tab)
                            .is_some_and(|binding| binding.page == page.id))
                        .then_some((work, visit, tab))
                    })
                    .collect();
                let elsewhere = self.desk_agent_elsewhere(scope, desk, active);
                self.home.desks.agents.observed((profile, space));
                Ok(DeskAgentResult::Read {
                    records,
                    pictures: contents.pictures,
                    foreground: self.selected_desk(profile, space) == Some(desk),
                    tabs,
                    elsewhere,
                })
            }
            Intent::Ask {
                command,
                text,
                context,
                about,
                ..
            } => {
                validate_desk_agent_text(&text)?;
                validate_desk_agent_context(&context)?;
                if let Some(request) = about {
                    let record = self.desk_agent_record(scope, desk, request)?;
                    if let Some(execution) = running_execution(&record) {
                        if !context.is_empty() {
                            return Err(DeskAgentRefusalV1::Invalid);
                        }
                        self.desk_agent_runtime(
                            scope,
                            desk,
                            command,
                            &record,
                            WorkRuntimeIntent::Steer {
                                execution: execution.id,
                                text,
                            },
                        )?;
                        return Ok(DeskAgentResult::Applied);
                    }
                }
                may_start?;
                self.desk_agent_create(
                    scope,
                    desk,
                    DeskAgentCreate {
                        command,
                        text,
                        context,
                        about,
                    },
                )
            }
            Intent::Again {
                command, request, ..
            } => {
                let record = self.desk_agent_record(scope, desk, request)?;
                if running_execution(&record).is_some() {
                    return Err(DeskAgentRefusalV1::Running);
                }
                if record.work.executions.iter().any(|run| {
                    run.steps.iter().any(|step| step.status == WorkStepStatus::OutcomeUnknown)
                        || run.attempts.iter().any(|attempt| {
                            attempt.status == zephium_core::work::runtime::WorkAttemptStatus::OutcomeUnknown
                        })
                }) {
                    return Err(DeskAgentRefusalV1::Unknown);
                }
                may_start?;
                self.desk_agent_create(
                    scope,
                    desk,
                    DeskAgentCreate {
                        command,
                        text: record.work.work.objective,
                        context: record.context,
                        about: Some(request),
                    },
                )
            }
            Intent::Stop {
                command, request, ..
            } => {
                let record = self.desk_agent_record(scope, desk, request)?;
                if let Some(execution) = running_execution(&record)
                    .filter(|execution| execution.status != WorkExecutionStatus::CancelRequested)
                {
                    self.desk_agent_runtime(
                        scope,
                        desk,
                        command,
                        &record,
                        WorkRuntimeIntent::Cancel {
                            execution: execution.id,
                            intervention: None,
                        },
                    )?;
                } else if active.contains(&request) && record.work.executions.is_empty() {
                    return Err(DeskAgentRefusalV1::Busy);
                }
                Ok(DeskAgentResult::Applied)
            }
            Intent::Answer {
                command,
                request,
                ask,
                choice,
                option,
                ..
            } => {
                let record = self.desk_agent_record(scope, desk, request)?;
                let execution = running_execution(&record).ok_or(DeskAgentRefusalV1::NotWaiting)?;
                let intent = answer_intent(execution, ask, choice, option)
                    .ok_or(DeskAgentRefusalV1::NotWaiting)?;
                self.desk_agent_runtime(scope, desk, command, &record, intent)?;
                Ok(DeskAgentResult::Applied)
            }
            Intent::KeepGoing {
                command, request, ..
            } => {
                let record = self.desk_agent_record(scope, desk, request)?;
                let Some(execution) = running_execution(&record) else {
                    if active.contains(&request) {
                        return Err(DeskAgentRefusalV1::Busy);
                    }
                    if !record
                        .work
                        .executions
                        .last()
                        .is_some_and(WorkExecutionFact::agent_budget_ended)
                    {
                        return Err(DeskAgentRefusalV1::NotWaiting);
                    }
                    if record.work.executions.iter().any(|run| {
                        run.steps.iter().any(|step| step.status == WorkStepStatus::OutcomeUnknown || matches!(
                            step.kind,
                            WorkStepKindV1::Confirm { .. } | WorkStepKindV1::Call { .. }
                            | WorkStepKindV1::WriteFile { .. } | WorkStepKindV1::EditFile { .. }
                            | WorkStepKindV1::MoveFile { .. } | WorkStepKindV1::DeleteFile { .. }
                            | WorkStepKindV1::RunCommand { .. } | WorkStepKindV1::EditBlock { .. }
                            | WorkStepKindV1::Read { goal: Some(_), .. }
                        )) || run.attempts.iter().any(|attempt| {
                            attempt.status == zephium_core::work::runtime::WorkAttemptStatus::OutcomeUnknown
                        })
                    }) {
                        return Err(DeskAgentRefusalV1::Unknown);
                    }
                    may_start?;
                    let context = (!record.context.is_empty()).then_some(DeskAgentSelection {
                        desk,
                        space,
                        items: record.context,
                    });
                    return Ok(DeskAgentResult::Start {
                        work: request,
                        revision: record.work.work.revision,
                        command,
                        context,
                        replayed: false,
                        started: false,
                    });
                };
                let ask = execution
                    .steps
                    .iter()
                    .find(|step| {
                        step.status == WorkStepStatus::Running
                            && matches!(
                                step.kind,
                                WorkStepKindV1::Ask {
                                    purpose: Some(WorkAskPurposeV1::Budget),
                                    answer: None,
                                    ..
                                }
                            )
                    })
                    .ok_or(DeskAgentRefusalV1::NotWaiting)?;
                let intent = answer_intent(execution, ask.id, Some(DeskAgentChoiceV1::Allow), None)
                    .ok_or(DeskAgentRefusalV1::NotWaiting)?;
                self.desk_agent_runtime(scope, desk, command, &record, intent)?;
                Ok(DeskAgentResult::Applied)
            }
            Intent::OpenVisit { request, visit, .. } => {
                let record = self.desk_agent_record(scope, desk, request)?;
                self.desk_agent_open_visit(scope, desk, &record, visit)?;
                Ok(DeskAgentResult::Applied)
            }
            Intent::Forget { request, .. } => {
                if active.contains(&request) {
                    return Err(DeskAgentRefusalV1::Running);
                }
                let record = self.desk_agent_record(scope, desk, request)?;
                if running_execution(&record).is_some() {
                    return Err(DeskAgentRefusalV1::Running);
                }
                self.desk_request(
                    profile,
                    DeskCall::AgentForget {
                        environment: desk,
                        space,
                        work: request,
                        expected: record.work.work.revision,
                    },
                    true,
                )?;
                self.home_changed(profile, space);
                self.desk_agent_changed(scope, desk);
                Ok(DeskAgentResult::Applied)
            }
        }
    }

    fn desk_agent_records(
        &self,
        scope: DeskAgentScope,
        desk: WorkEnvironmentId,
        work: Option<WorkId>,
    ) -> Result<Box<DeskAgentRecords>, WorkError> {
        let DeskReply::Agents(records) = self.desk_request(
            scope.profile,
            DeskCall::AgentRead {
                environment: desk,
                space: scope.space,
                work,
            },
            true,
        )?
        else {
            return Err(WorkError::Unavailable);
        };
        #[cfg(feature = "work-runtime")]
        let records = {
            let mut records = records;
            for record in &mut records.records {
                crate::work_runtime::project_driver_liveness(scope.profile, &mut record.work);
            }
            records
        };
        Ok(records)
    }

    fn desk_agent_record(
        &self,
        scope: DeskAgentScope,
        desk: WorkEnvironmentId,
        work: WorkId,
    ) -> Result<DeskAgentRecord, WorkError> {
        self.desk_agent_records(scope, desk, Some(work))?
            .records
            .pop()
            .ok_or(WorkError::NotFound)
    }

    fn desk_agent_create(
        &mut self,
        scope: DeskAgentScope,
        desk: WorkEnvironmentId,
        input: DeskAgentCreate,
    ) -> Result<DeskAgentResult, DeskAgentRefusalV1> {
        let command = input.command;
        let context = (!input.context.is_empty()).then(|| DeskAgentSelection {
            desk,
            space: scope.space,
            items: input.context.clone(),
        });
        let DeskReply::AgentCreated {
            work,
            revision,
            replayed,
            started,
        } = self.desk_request(
            scope.profile,
            DeskCall::AgentCreate {
                environment: desk,
                space: scope.space,
                input,
            },
            true,
        )?
        else {
            return Err(DeskAgentRefusalV1::Busy);
        };
        Ok(DeskAgentResult::Start {
            work,
            revision,
            command,
            context,
            replayed,
            started,
        })
    }

    fn desk_agent_runtime(
        &mut self,
        scope: DeskAgentScope,
        desk: WorkEnvironmentId,
        command: WorkCommandId,
        record: &DeskAgentRecord,
        intent: WorkRuntimeIntent,
    ) -> Result<(), WorkError> {
        let work = record.work.work.id;
        let DeskReply::AgentRuntime(projection) = self.desk_request(
            scope.profile,
            DeskCall::AgentRuntime {
                environment: desk,
                space: scope.space,
                work,
                command,
                expected: record.work.work.revision,
                intent,
            },
            true,
        )?
        else {
            return Err(WorkError::Unavailable);
        };
        #[cfg(feature = "work-runtime")]
        {
            crate::work_runtime::revoke_published(scope.profile, &projection);
            (self.emit)(Projection::WorkWaiting {
                profile: scope.profile,
                work,
                steps: crate::work_runtime::waiting_steps(&projection),
            });
            crate::work_changes::publish(work);
        }
        let _ = projection;
        self.desk_agent_changed(scope, desk);
        Ok(())
    }

    fn desk_agent_elsewhere(
        &self,
        scope: DeskAgentScope,
        current: WorkEnvironmentId,
        active: &[WorkId],
    ) -> Vec<DeskAgentElsewhereV1> {
        let mut desks = std::collections::BTreeMap::new();
        for work in active {
            let Ok(DeskReply::Owner(Some(desk))) =
                self.desk_request(scope.profile, DeskCall::OwnerOf { objective: *work }, false)
            else {
                continue;
            };
            if desk == current {
                continue;
            }
            let Ok(records) = self.desk_agent_records(scope, desk, Some(*work)) else {
                continue;
            };
            let Some(run) = records.records.first().and_then(running_execution) else {
                continue;
            };
            let entry = desks.entry(desk).or_insert(DeskAgentElsewhereV1 {
                desk,
                name: records.name,
                working: 0,
                waiting: 0,
            });
            if run.steps.iter().any(is_waiting) {
                entry.waiting += 1;
            } else {
                entry.working += 1;
            }
        }
        desks.into_values().collect()
    }

    fn desk_agent_open_visit(
        &mut self,
        scope: DeskAgentScope,
        desk: WorkEnvironmentId,
        record: &DeskAgentRecord,
        visit: WorkStepId,
    ) -> Result<(), WorkError> {
        let DeskAgentScope { profile, space } = scope;
        if self.desk_selection(profile, space)? != Some(desk) {
            return Err(WorkError::NotFound);
        }
        let work = record.work.work.id;
        let origin = Some((work, visit));
        let contents = self.desk_contents(profile, space, desk)?;
        if let Some(page) = contents.pages.iter().find(|page| page.agent == origin) {
            self.desk_open_page(profile, space, desk, page.id)?;
            return Ok(());
        }
        let (run, step) = record
            .work
            .executions
            .iter()
            .find_map(|run| {
                run.steps
                    .iter()
                    .find(|step| step.id == visit)
                    .map(|step| (run, step))
            })
            .ok_or(WorkError::NotFound)?;
        let url = match &step.kind {
            WorkStepKindV1::Read { url, .. } => {
                url::Url::parse(url).map_err(|_| WorkError::Invalid)?
            }
            WorkStepKindV1::Search { query } | WorkStepKindV1::Discover { query, .. } => {
                let evidence = step
                    .evidence
                    .and_then(|id| run.provider_evidence.iter().find(|record| record.id == id))
                    .filter(|record| {
                        record.evidence.provider
                            == zephium_core::work::search::WorkSearchProvider::Browser
                    })
                    .ok_or(WorkError::NotFound)?;
                SearchEngine::from_id(&evidence.evidence.model)
                    .and_then(|engine| engine.search(query))
                    .ok_or(WorkError::NotFound)?
            }
            _ => return Err(WorkError::NotFound),
        };
        if !matches!(url.scheme(), "http" | "https")
            || !navigation::is_allowed(&url)
            || !url.username().is_empty()
            || url.password().is_some()
        {
            return Err(WorkError::Invalid);
        }
        let host = clipped(
            url.host_str().ok_or(WorkError::Invalid)?,
            MAX_DESK_PAGE_HOST_BYTES,
        );
        let id = DeskPageId::generate();
        let opened_ms = tabs::unix_millis().ok_or(WorkError::Unavailable)?;
        self.desk_call(
            profile,
            DeskCall::PageSave {
                environment: desk,
                page: DeskPage {
                    id,
                    search: None,
                    parent: None,
                    agent: origin,
                    row: None,
                    tab: None,
                    url: url.to_string(),
                    title: host.clone(),
                    host,
                    opened_ms,
                    closed_ms: Some(opened_ms),
                },
            },
        )?;
        self.desk_open_page(profile, space, desk, id)?;
        Ok(())
    }
}

fn running_execution(record: &DeskAgentRecord) -> Option<&WorkExecutionFact> {
    record
        .work
        .executions
        .iter()
        .rev()
        .find(|run| !run.status.terminal() && !record.work.interrupted.contains(&run.id))
}

fn is_waiting(step: &zephium_core::work::runtime::WorkStepFact) -> bool {
    use WorkStepKindV1 as Kind;
    step.status == WorkStepStatus::Running
        && match &step.kind {
            Kind::Ask { answer, .. } => answer.is_none(),
            Kind::Confirm { confirm } => confirm.decision.is_none(),
            Kind::WriteFile { decision, .. }
            | Kind::EditFile { decision, .. }
            | Kind::MoveFile { decision, .. }
            | Kind::DeleteFile { decision, .. }
            | Kind::RunCommand { decision, .. } => decision.is_none(),
            _ => false,
        }
}

fn answer_intent(
    run: &WorkExecutionFact,
    ask: WorkStepId,
    choice: Option<DeskAgentChoiceV1>,
    option: Option<u8>,
) -> Option<WorkRuntimeIntent> {
    use DeskAgentChoiceV1 as Choice;
    let step = run
        .steps
        .iter()
        .find(|step| step.id == ask && is_waiting(step))?;
    if let WorkStepKindV1::Ask {
        options, purpose, ..
    } = &step.kind
    {
        let answer = match (option, choice) {
            (Some(index), None) => options.get(usize::from(index)),
            (None, Some(choice)) => match (purpose, choice) {
                (Some(WorkAskPurposeV1::Entry), Choice::AllowSite) if options.len() == 3 => {
                    options.get(1)
                }
                (_, Choice::AllowSite) | (None | Some(WorkAskPurposeV1::Question), _) => None,
                (_, Choice::Allow)
                    if options.len() == 2 || *purpose == Some(WorkAskPurposeV1::Entry) =>
                {
                    options.first()
                }
                (_, Choice::Deny)
                    if options.len() == 2 || *purpose == Some(WorkAskPurposeV1::Entry) =>
                {
                    options.last()
                }
                _ => None,
            },
            _ => None,
        }?
        .clone();
        Some(WorkRuntimeIntent::AnswerStep {
            execution: run.id,
            step: ask,
            answer,
        })
    } else {
        if option.is_some() {
            return None;
        }
        let choice = choice?;
        if !matches!(choice, Choice::Deny) {
            let safe = |text: &str| {
                #[cfg(feature = "work-runtime")]
                return crate::work_context::require_model_safe_text(text).is_ok();
                #[cfg(not(feature = "work-runtime"))]
                {
                    let _ = text;
                    false
                }
            };
            let complete = match &step.kind {
                WorkStepKindV1::Confirm { confirm } => {
                    zephium_core::work::desk::desk_confirm_preview(confirm, safe)
                }
                kind => zephium_core::work::desk::desk_local_approval_preview(kind, safe).is_some(),
            };
            if !complete {
                return None;
            }
        }
        let for_run = matches!(choice, Choice::AllowSite);
        if for_run
            && !matches!(&step.kind, WorkStepKindV1::Confirm { confirm } if confirm.run_option)
        {
            return None;
        }
        Some(WorkRuntimeIntent::ApproveStep {
            execution: run.id,
            step: ask,
            approve: !matches!(choice, Choice::Deny),
            for_run,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desk_agent_changes_coalesce_until_the_space_is_observed() {
        let scope = (ProfileId::generate(), SpaceId::generate());
        let other = (scope.0, SpaceId::generate());
        let desk = WorkEnvironmentId::generate();
        let mut changes = AgentChanges::default();
        assert!(changes.mark(scope, desk));
        assert!(!changes.mark(scope, desk));
        changes.observed(other);
        assert!(!changes.mark(scope, desk));
        changes.observed(scope);
        assert!(changes.mark(scope, desk));
        assert!(changes.mark(other, desk));
    }
}
