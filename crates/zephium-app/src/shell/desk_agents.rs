use super::*;
use crate::home::{DeskAgentCheck, DeskAgentResult, DeskAgentScope};
use zephium_core::search::SearchEngine;
use zephium_core::work::{
    desk::{
        validate_desk_agent_context, validate_desk_agent_text, DeskAgentCreate, DeskAgentReceipt,
        DeskAgentRecord, DeskAgentRecords, DeskAgentSelection, DeskRequestState,
    },
    runtime::{WorkExecutionFact, WorkExecutionStatus, WorkRuntimeIntent, WorkStepKindV1},
    WorkId, WorkRevision, WorkStepId,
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
            self.desk_request(profile, DeskCall::AgentOwnerOf { objective: work }, false)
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

    pub(super) fn desk_agent_changed(&mut self, scope: DeskAgentScope, desk: WorkEnvironmentId) {
        self.home_changed(scope.profile, scope.space);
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
        if self.desk_read_selection(profile, space)? != Some(desk) {
            return Err(DeskAgentRefusalV1::NotFound);
        }
        Ok(DeskAgentScope { profile, space })
    }

    pub(in crate::shell) fn desk_agent_check(
        &mut self,
        intent: &DeskAgentIntentV1,
    ) -> Result<DeskAgentCheck, DeskAgentRefusalV1> {
        let scope = self.desk_agent_scope(intent.desk())?;
        Ok((scope, self.desk_agent_replay(scope, intent)?))
    }

    fn desk_agent_replay(
        &self,
        scope: DeskAgentScope,
        intent: &DeskAgentIntentV1,
    ) -> Result<Option<DeskAgentReceipt>, DeskAgentRefusalV1> {
        let Some((command, input)) = intent.replay_input() else {
            return Ok(None);
        };
        let DeskReply::AgentReceipt(receipt) = self.desk_request(
            scope.profile,
            DeskCall::AgentReplay {
                environment: intent.desk(),
                space: scope.space,
                command,
                input,
            },
            true,
        )?
        else {
            return Err(DeskAgentRefusalV1::Busy);
        };
        Ok(receipt)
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
        if let Some(receipt) = self.desk_agent_replay(scope, &intent)? {
            return Ok(DeskAgentResult::Replay(receipt));
        }
        let DeskAgentScope { profile, space } = scope;
        use DeskAgentIntentV1 as Intent;
        match intent {
            Intent::Read { .. } => {
                let mut records = self.desk_agent_records(scope, desk, None)?;
                for record in &mut records.records {
                    record.pending_start &= active.contains(&record.work.work.id);
                }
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
                    pages: contents.pages,
                    tabs,
                    elsewhere,
                })
            }
            Intent::ReadArtifact {
                request,
                execution,
                artifact,
                ..
            } => {
                let DeskReply::AgentArtifact(data) = self.desk_request(
                    profile,
                    DeskCall::AgentArtifact {
                        environment: desk,
                        space,
                        work: request,
                        execution,
                        artifact,
                    },
                    true,
                )?
                else {
                    return Err(DeskAgentRefusalV1::Busy);
                };
                Ok(DeskAgentResult::Artifact(data))
            }
            Intent::Ask {
                source_moment,
                command,
                text,
                context,
                about,
                ..
            } => {
                validate_desk_agent_text(&text)?;
                if let Some(source) = source_moment.as_deref() {
                    self.desk_validate_source(profile, desk, source)?;
                }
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
                let context = if context.is_empty() {
                    self.desk_searches_asking(profile, desk, &text)
                } else {
                    context
                };
                self.desk_agent_create(
                    scope,
                    desk,
                    DeskAgentCreate {
                        source_moment,
                        command,
                        text,
                        context,
                        about,
                    },
                    may_start,
                    None,
                )
            }
            Intent::Again {
                command, request, ..
            } => {
                let record = self.desk_agent_record(scope, desk, request)?;
                match record.state() {
                    DeskRequestState::Active(_) | DeskRequestState::Starting => {
                        return Err(DeskAgentRefusalV1::Running);
                    }
                    DeskRequestState::Unknown { .. } => return Err(DeskAgentRefusalV1::Unknown),
                    DeskRequestState::NotStarted => return Err(DeskAgentRefusalV1::NotWaiting),
                    DeskRequestState::Settled(_) | DeskRequestState::Interrupted => {}
                }
                if active.contains(&request) {
                    return Err(DeskAgentRefusalV1::Running);
                }
                self.desk_agent_create(
                    scope,
                    desk,
                    DeskAgentCreate {
                        command,
                        source_moment: Some(request.to_string()),
                        text: record.work.work.objective,
                        context: record.context,
                        about: Some(request),
                    },
                    may_start,
                    Some((record.work.work.revision, record.work.interrupted)),
                )
            }
            Intent::Stop {
                command, request, ..
            } => {
                let DeskReply::AgentStartCancelled(cancelled) = self.desk_request(
                    profile,
                    DeskCall::AgentCancelStart {
                        environment: desk,
                        space,
                        work: request,
                        command,
                    },
                    true,
                )?
                else {
                    return Err(DeskAgentRefusalV1::Busy);
                };
                if cancelled {
                    self.desk_agent_changed(scope, desk);
                    return Ok(DeskAgentResult::Applied);
                }
                let record = self.desk_agent_record(scope, desk, request)?;
                let execution = running_execution(&record)
                    .or_else(|| match record.state() {
                        DeskRequestState::Settled(run)
                            if run.status == WorkExecutionStatus::Cancelled =>
                        {
                            Some(run)
                        }
                        _ => None,
                    })
                    .ok_or(DeskAgentRefusalV1::NotWaiting)?;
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
                if record.expired_waits.contains(&ask)
                    && record
                        .work
                        .executions
                        .iter()
                        .flat_map(|run| &run.steps)
                        .any(|step| {
                            step.id == ask
                                && match &step.kind {
                                    WorkStepKindV1::Ask { answer, .. } => answer.is_none(),
                                    WorkStepKindV1::Confirm { confirm } => {
                                        confirm.decision.is_none()
                                    }
                                    kind => kind.file_decision().is_none(),
                                }
                        })
                {
                    return Err(DeskAgentRefusalV1::Expired);
                }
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
                let DeskReply::AgentCreated {
                    work,
                    revision,
                    replayed,
                    started,
                } = self
                    .desk_request(
                        profile,
                        DeskCall::AgentContinue {
                            environment: desk,
                            space,
                            work: request,
                            command,
                            expected: record.work.work.revision,
                            orphaned: record.work.interrupted,
                            may_create: may_start.is_ok(),
                        },
                        true,
                    )
                    .map_err(|error| match error {
                        WorkError::Conflict => {
                            may_start.err().unwrap_or(DeskAgentRefusalV1::NotWaiting)
                        }
                        _ => error.into(),
                    })?
                else {
                    return Err(DeskAgentRefusalV1::Busy);
                };
                Ok(DeskAgentResult::Start {
                    work,
                    revision,
                    command,
                    context: (!record.context.is_empty()).then_some(DeskAgentSelection {
                        desk,
                        space,
                        items: record.context,
                    }),
                    replayed,
                    started,
                })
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
                if matches!(
                    record.state(),
                    DeskRequestState::Active(_) | DeskRequestState::Unknown { active: true, .. }
                ) {
                    return Err(DeskAgentRefusalV1::Running);
                }
                self.desk_request(
                    profile,
                    DeskCall::AgentForget {
                        environment: desk,
                        space,
                        work: request,
                        expected: record.work.work.revision,
                        orphaned: record.work.interrupted.clone(),
                    },
                    true,
                )?;
                self.home_changed(profile, space);
                self.desk_agent_changed(scope, desk);
                Ok(DeskAgentResult::Applied)
            }
        }
    }

    /// The desk's searches for the same question the person now asks the
    /// agent: their result pages are its first sources.
    fn desk_searches_asking(
        &self,
        profile: ProfileId,
        desk: WorkEnvironmentId,
        text: &str,
    ) -> Vec<zephium_core::work::desk::DeskContextItem> {
        let Ok(DeskReply::Contents(contents)) =
            self.desk_request(profile, DeskCall::Contents { id: desk }, true)
        else {
            return Vec::new();
        };
        let mut searches: Vec<_> = contents
            .searches
            .iter()
            .filter(|search| asks_the_same(&search.text, text))
            .collect();
        searches.sort_by_key(|search| std::cmp::Reverse(search.asked_ms));
        searches
            .into_iter()
            .take(2)
            .map(|search| zephium_core::work::desk::DeskContextItem::Search { search: search.id })
            .collect()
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
        may_start: Result<(), DeskAgentRefusalV1>,
        original: Option<(WorkRevision, Vec<zephium_core::work::WorkExecutionId>)>,
    ) -> Result<DeskAgentResult, DeskAgentRefusalV1> {
        let command = input.command;
        let context = (!input.context.is_empty()).then(|| DeskAgentSelection {
            desk,
            space: scope.space,
            items: input.context.clone(),
        });
        let call = match original {
            Some((expected, orphaned)) => DeskCall::AgentAgain {
                environment: desk,
                space: scope.space,
                input,
                expected,
                orphaned,
                may_create: may_start.is_ok(),
            },
            None => {
                may_start?;
                DeskCall::AgentCreate {
                    environment: desk,
                    space: scope.space,
                    input,
                }
            }
        };
        let DeskReply::AgentCreated {
            work,
            revision,
            replayed,
            started,
        } = self
            .desk_request(scope.profile, call, true)
            .map_err(|error| {
                if error == WorkError::NotFound {
                    may_start.err().unwrap_or(DeskAgentRefusalV1::NotFound)
                } else {
                    error.into()
                }
            })?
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
            let Ok(DeskReply::Owner(Some(desk))) = self.desk_request(
                scope.profile,
                DeskCall::AgentOwnerOf { objective: *work },
                false,
            ) else {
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
            if run.steps.iter().any(|step| step.waiting_for_human()) {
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
                    pinned: false,
                    scroll: 0,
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

fn answer_intent(
    run: &WorkExecutionFact,
    ask: WorkStepId,
    choice: Option<DeskAgentChoiceV1>,
    option: Option<u8>,
) -> Option<WorkRuntimeIntent> {
    use zephium_core::work::desk::{desk_decision, DeskDecision};
    use DeskAgentChoiceV1 as Choice;
    let step = run
        .steps
        .iter()
        .find(|step| step.id == ask && step.waiting_for_human())?;
    let execution = run.id;
    let decision = desk_decision(step, |text| {
        #[cfg(feature = "work-runtime")]
        return zephium_agentic::contains_recognized_secret(text);
        #[cfg(not(feature = "work-runtime"))]
        {
            let _ = text;
            true
        }
    })?;
    match (decision, choice, option) {
        (DeskDecision::Ask { choices, .. }, None, Some(index)) => {
            Some(WorkRuntimeIntent::AnswerStep {
                execution,
                step: ask,
                answer: choices.get(usize::from(index))?.clone(),
            })
        }
        (_, Some(Choice::Deny), None) if matches!(step.kind, WorkStepKindV1::Ask { .. }) => {
            Some(WorkRuntimeIntent::DeclineAsk {
                execution,
                step: ask,
            })
        }
        (DeskDecision::Operation(_), Some(Choice::Allow), None) | (_, Some(Choice::Deny), None) => {
            Some(WorkRuntimeIntent::ApproveStep {
                execution,
                step: ask,
                approve: matches!(choice, Some(Choice::Allow)),
                for_run: false,
            })
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(feature = "work-runtime")]
    #[test]
    fn desk_answers_admit_only_exact_questions_and_prepared_single_file_changes() {
        use serde_json::{json, Value};
        use zephium_core::work::runtime::{routine_agent_intent, MAX_WORK_ASK_OPTIONS};

        let WorkRuntimeIntent::BeginAgent { limits, grant } = routine_agent_intent() else {
            panic!("routine agent");
        };
        let id = zephium_core::work::WorkExecutionId::generate();
        let mut run: WorkExecutionFact = serde_json::from_value(json!({
            "authorization":"user_directed_agent", "id":id, "approved_revision":"3",
            "spec":{"plan_revision":"2", "limits":limits, "request":"Review notes",
                "nodes":[{"node":id, "limits":limits, "capability":{"kind":"agent","grant":grant}}]},
            "status":"running", "attempts":[], "artifacts":[]
        })).unwrap();
        let step = WorkStepId::generate();
        let at = |kind, local| {
            serde_json::from_value(json!({
                "id":step, "turn":1, "status":"running", "kind":kind, "local":local
            }))
            .unwrap()
        };

        let questions = [
            (Value::Null, vec!["First", "Second"], true),
            (json!("question"), vec!["First", "Second"], true),
            (json!("question"), vec!["First", "First"], false),
            (json!("question"), vec!["First", "First  choice"], false),
            (json!("question"), vec!["First", "First\u{200b}"], false),
            (json!("question"), vec!["Café", "Cafe\u{301}"], false),
            (
                json!("question"),
                vec!["Read https://example.com/one", "Second"],
                false,
            ),
            (json!("question"), vec![], false),
            (
                json!("entry"),
                vec!["Allow", "Always for GitHub", "Not now"],
                false,
            ),
            (
                json!("screenshot"),
                vec!["Allow", "Always allow", "Not now"],
                false,
            ),
            (json!("budget"), vec!["Keep going", "Stop"], false),
            (json!("context"), vec!["Allow", "Not now"], false),
            (
                json!("connection"),
                vec!["Use the connection", "Always the website", "Not now"],
                false,
            ),
            (json!("confirm"), vec!["Allow", "Not now"], false),
            (json!("folder"), vec!["Choose folder…", "Not now"], false),
            (json!("folder"), vec!["Allow", "Not now"], false),
            (
                json!("address"),
                vec!["Open", "Trust for this run", "Not now"],
                false,
            ),
        ];
        for (purpose, options, allowed) in questions {
            run.steps = vec![at(
                json!({"kind":"ask", "purpose":purpose, "prompt":"Which draft?",
                "options":options}),
                Value::Null,
            )];
            for index in 0..=u8::MAX {
                assert_eq!(
                    answer_intent(&run, step, None, Some(index)).is_some(),
                    allowed && usize::from(index) < options.len(),
                    "{purpose} index {index}",
                );
            }
            assert!(answer_intent(&run, step, Some(DeskAgentChoiceV1::Allow), None).is_none());
            assert!(matches!(
                answer_intent(&run, step, Some(DeskAgentChoiceV1::Deny), None),
                Some(WorkRuntimeIntent::DeclineAsk { .. })
            ));
        }
        assert!(serde_json::from_str::<DeskAgentChoiceV1>(r#""allow_site""#).is_err());

        let write = json!({"kind":"write_file", "path":"/Notes/draft", "content":"Complete text"});
        let edit =
            json!({"kind":"edit_file", "path":"/Notes/draft", "old":"Original", "new":"New"});
        let local = json!({"approval_path":"/Notes/draft"});
        let long = "x".repeat(zephium_core::work::desk::MAX_DESK_AGENT_TEXT + 1);
        let mut operations = vec![
            (write.clone(), local.clone(), true, true),
            (write, Value::Null, false, true),
            (edit, local.clone(), true, true),
            (
                json!({"kind":"write_file", "path":"/Notes/draft", "content":long}),
                local.clone(),
                false,
                true,
            ),
            (
                json!({"kind":"edit_file", "path":"/Notes/draft", "old":"", "new":"",
                    "replacements":[{"old":"A","new":"B"},{"old":"C","new":"D"}]}),
                local,
                false,
                true,
            ),
            (
                json!({"kind":"move_file", "from":"/Notes/draft", "to":"/Notes/final"}),
                Value::Null,
                false,
                true,
            ),
            (
                json!({"kind":"delete_file", "path":"/Notes/draft"}),
                Value::Null,
                false,
                true,
            ),
        ];
        for (class, scope, waits) in [
            ("read", "none", false),
            ("write", "folder", true),
            ("ask", "command", true),
        ] {
            operations.push((json!({"kind":"run_command", "cwd":"/Notes", "command":"pwd"}),
                json!({"policy":{"class":class,"scope":scope,"reason":"project_execution","root":"/Notes"}}),
                false, waits));
        }
        for category in [
            "communication",
            "purchase",
            "destructive",
            "save",
            "edit",
            "type",
        ] {
            for run_option in [false, true] {
                if run_option && !matches!(category, "edit" | "type") {
                    continue;
                }
                operations.push((
                    json!({"kind":"confirm","confirm":{"site":"example.com", "category":category,
                    "headline":"Make a site change?", "action":"Save", "text":"Words",
                    "run_option":run_option}}),
                    Value::Null,
                    false,
                    true,
                ));
            }
        }
        for (kind, local, allow, deny) in operations {
            run.steps = vec![at(kind.clone(), local)];
            assert_eq!(
                answer_intent(&run, step, Some(DeskAgentChoiceV1::Allow), None).is_some(),
                allow,
                "{kind}"
            );
            assert_eq!(
                answer_intent(&run, step, Some(DeskAgentChoiceV1::Deny), None).is_some(),
                deny,
                "{kind}"
            );
            for index in 0..MAX_WORK_ASK_OPTIONS as u8 {
                assert!(
                    answer_intent(&run, step, None, Some(index)).is_none(),
                    "{kind}"
                );
                assert!(
                    answer_intent(&run, step, Some(DeskAgentChoiceV1::Allow), Some(index))
                        .is_none()
                );
            }
        }
    }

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

/// Whether a desk search asked what the agent is now asked: the same words,
/// two or more, apart from joining words.
fn asks_the_same(search: &str, request: &str) -> bool {
    const JOINING: &[&str] = &[
        "vs",
        "versus",
        "and",
        "or",
        "the",
        "a",
        "an",
        "compare",
        "comparison",
        "which",
        "is",
        "better",
        "or",
        "between",
        "with",
        "to",
    ];
    let words = |text: &str| -> std::collections::BTreeSet<String> {
        text.split(|c: char| !c.is_alphanumeric())
            .map(str::to_lowercase)
            .filter(|word| !word.is_empty() && !JOINING.contains(&word.as_str()))
            .collect()
    };
    let (searched, asked) = (words(search), words(request));
    searched.len() >= 2 && searched.is_subset(&asked) && asked.len() <= searched.len() + 3
}

#[cfg(test)]
mod same_question_tests {
    #[test]
    fn a_desk_search_for_the_same_question_is_the_agents_context() {
        use super::asks_the_same;
        assert!(asks_the_same("allegro vs amazon", "allegro vs amazon"));
        assert!(asks_the_same(
            "allegro vs amazon",
            "Compare Allegro and Amazon for fees"
        ));
        assert!(!asks_the_same("amazon", "allegro vs amazon"));
        assert!(!asks_the_same("allegro vs amazon", "plan a trip to Lisbon"));
    }
}
