use std::collections::{BTreeSet, VecDeque};

use zephium_core::{
    ids::{ItemId, ProfileId},
    work::{
        artifact::{WorkArtifactDataV1, WorkArtifactV1},
        desk::{
            desk_confirm_preview, desk_exact_preview, desk_local_approval_preview, DeskAgentRecord,
            DeskPictureEntry, DeskPictureNode, MAX_DESK_AGENT_ASK_FACTS, MAX_DESK_AGENT_FACT_CHARS,
            MAX_DESK_AGENT_TEXT,
        },
        parts::{WorkPartNeedV1, WorkPartStateV1},
        runtime::*,
        WorkEnvironmentId, WorkId, WorkStepId,
    },
};
use zephium_ipc::desk_agent::*;

const MAX_PARTS: usize = 16;
const MAX_VISITS: usize = 64;
const MAX_FOUND: usize = 16;
const MAX_MADE: usize = 24;
const MAX_STEPS: usize = 200;
const MAX_SOURCES: usize = 64;
const MAX_ASKS: usize = 64;
const MAX_FACTS: usize = MAX_DESK_AGENT_ASK_FACTS;
const MAX_TITLE: usize = 240;
const MAX_LINE: usize = 480;
const MAX_ARTIFACT_WIRE_BYTES: usize = 16 * 1024;

fn unsafe_display_char(c: char) -> bool {
    c.is_control()
        || matches!(
            c, '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'
        )
}

pub(super) fn display(raw: &str, max: usize) -> String {
    if zephium_agentic::contains_recognized_secret(raw) {
        return String::new();
    }
    let clean: String = raw.chars().filter(|c| !unsafe_display_char(*c)).collect();
    if zephium_agentic::contains_recognized_secret(&clean) {
        return String::new();
    }
    clean
        .split_whitespace()
        .filter(|word| !word.contains("://"))
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(max)
        .collect()
}

fn host(url: &str) -> String {
    tauri::Url::parse(url)
        .ok()
        .and_then(|url| {
            matches!(url.scheme(), "http" | "https")
                .then(|| url.host_str().map(|host| display(host, MAX_TITLE)))
                .flatten()
        })
        .unwrap_or_default()
}

fn capped<T>(items: impl IntoIterator<Item = T>, max: usize, omitted: &mut u16) -> Vec<T> {
    let mut kept = VecDeque::with_capacity(max);
    for item in items {
        if kept.len() == max {
            kept.pop_front();
            *omitted = omitted.saturating_add(1);
        }
        kept.push_back(item);
    }
    kept.into()
}

pub(super) struct AgentPictures<'a> {
    pub profile: ProfileId,
    pub desk: WorkEnvironmentId,
    pub pictures: &'a [DeskPictureEntry],
    pub live: &'a [zephium_ipc::work::WorkPageV1],
    pub tabs: &'a [(WorkId, WorkStepId, ItemId)],
}

impl AgentPictures<'_> {
    fn picture(&self, run: &WorkExecutionFact, step: WorkStepId) -> Option<String> {
        if let Some((page, frame)) = self.live.iter().find_map(|page| {
            (page.execution == run.id && page.step == step).then_some((page, page.frame.as_ref()?))
        }) {
            return Some(super::media::live_desk_picture_url(
                page.attempt,
                step,
                frame.generation,
            ));
        }
        let found = self
            .pictures
            .iter()
            .filter(|picture| {
                matches!(picture.node, DeskPictureNode::Frame { attempt, step: id }
                if id == step && run.attempts.iter().any(|entry| entry.id == attempt))
            })
            .max_by_key(|picture| picture.seen_ms)?;
        Some(super::media::desk_picture_url(
            self.profile,
            self.desk,
            &found.name,
            found.seen_ms,
        ))
    }
}

fn visit(
    work: WorkId,
    run: &WorkExecutionFact,
    step: &WorkStepFact,
    active: bool,
    pictures: &AgentPictures<'_>,
) -> Option<DeskAgentVisitV1> {
    let (kind, title, host) = match &step.kind {
        WorkStepKindV1::Read { url, .. } => {
            let host = host(url);
            let title = step
                .local
                .as_ref()
                .and_then(|local| local.page_title.as_deref())
                .map(|title| display(title, MAX_TITLE))
                .filter(|title| !title.is_empty())
                .unwrap_or_else(|| host.clone());
            (DeskAgentVisitKindV1::Page, title, host)
        }
        WorkStepKindV1::Search { query } | WorkStepKindV1::Discover { query, .. } => (
            DeskAgentVisitKindV1::Search,
            display(query, MAX_TITLE),
            String::new(),
        ),
        _ => return None,
    };
    if title.is_empty() {
        return None;
    }
    let state = match step.measurements.and_then(|m| m.outcome) {
        Some(WorkPageOutcomeV1::NeedsSignIn | WorkPageOutcomeV1::NeedsCheck) => {
            DeskAgentVisitStateV1::Signin
        }
        _ => match step.status {
            WorkStepStatus::Running if active => DeskAgentVisitStateV1::Live,
            WorkStepStatus::Succeeded => DeskAgentVisitStateV1::Read,
            _ => DeskAgentVisitStateV1::Failed,
        },
    };
    let engine = step
        .evidence
        .and_then(|id| run.provider_evidence.iter().find(|record| record.id == id))
        .filter(|record| {
            record.evidence.provider == zephium_core::work::search::WorkSearchProvider::Browser
        })
        .and_then(|record| zephium_core::search::SearchEngine::from_id(&record.evidence.model));
    Some(DeskAgentVisitV1 {
        id: step.id,
        kind,
        title,
        host,
        engine,
        icon: None,
        picture: pictures.picture(run, step.id),
        state,
        tab: pictures
            .tabs
            .iter()
            .find_map(|(owner, visit, tab)| (*owner == work && *visit == step.id).then_some(*tab)),
    })
}

fn waiting_ask(
    run: &WorkExecutionFact,
    step: &WorkStepFact,
    active: bool,
    pictures: &AgentPictures<'_>,
    omitted: &mut u16,
) -> Option<DeskAgentAskV1> {
    use DeskAgentAskStateV1::{Allowed, Denied, Expired, Waiting};
    use DeskAgentChoiceV1::{Allow, AllowSite, Deny};
    use WorkStepKindV1 as Kind;

    let mut exact = None;
    let mut facts = Vec::new();
    let mut host_text = String::new();
    let mut picture = None;
    let mut choices = vec![Allow, Deny];
    let mut native_options = Vec::new();
    let (headline, answered) = match &step.kind {
        Kind::Ask {
            prompt,
            purpose,
            answer,
            options,
        } => {
            let headline = match purpose {
                Some(WorkAskPurposeV1::Address) => {
                    host_text = host(prompt);
                    "Open a page".to_owned()
                }
                _ => display(prompt, MAX_LINE),
            };
            if *purpose == Some(WorkAskPurposeV1::Entry) && options.len() == 3 {
                choices.push(AllowSite);
            } else if options.len() != 2
                || matches!(purpose, None | Some(WorkAskPurposeV1::Question))
            {
                choices.clear();
                native_options = options
                    .iter()
                    .enumerate()
                    .filter_map(|(index, label)| {
                        let label = display(label, MAX_TITLE);
                        (!label.is_empty()).then_some(DeskAgentOptionV1 {
                            index: index as u8,
                            label,
                        })
                    })
                    .collect();
            }
            let answered = answer.as_ref().map(|answer| options.last() != Some(answer));
            (headline, answered)
        }
        Kind::Confirm { confirm } => {
            exact = confirm
                .text
                .as_deref()
                .filter(|text| {
                    desk_exact_preview(text, MAX_DESK_AGENT_TEXT)
                        && !zephium_agentic::contains_recognized_secret(text)
                        && !text.is_empty()
                })
                .map(str::to_owned);
            let action = display(&confirm.action, MAX_DESK_AGENT_FACT_CHARS);
            let mut preview = capped(
                confirm.facts.iter().filter_map(|fact| {
                    let label = display(&fact.label, MAX_TITLE);
                    let value = display(&fact.value, MAX_TITLE);
                    (!label.is_empty() && !value.is_empty())
                        .then_some(DeskAgentFactV1 { label, value })
                }),
                MAX_FACTS - 1,
                omitted,
            );
            if !action.is_empty() {
                facts.push(DeskAgentFactV1 {
                    label: "Action".to_owned(),
                    value: action,
                });
            }
            facts.append(&mut preview);
            host_text = display(&confirm.site, MAX_TITLE);
            picture = confirm.page.and_then(|page| pictures.picture(run, page));
            if !desk_confirm_preview(confirm, |text| {
                !zephium_agentic::contains_recognized_secret(text)
            }) {
                choices = vec![Deny];
            } else if confirm.run_option {
                choices.push(AllowSite);
            }
            (
                display(&confirm.headline, MAX_LINE),
                confirm
                    .decision
                    .map(|decision| decision != WorkConfirmDecisionV1::Declined),
            )
        }
        Kind::WriteFile { decision, .. }
        | Kind::EditFile { decision, .. }
        | Kind::MoveFile { decision, .. }
        | Kind::DeleteFile { decision, .. }
        | Kind::RunCommand { decision, .. } => {
            let headline = match &step.kind {
                Kind::WriteFile { .. } => "Write a file",
                Kind::EditFile { .. } => "Edit a file",
                Kind::MoveFile { .. } => "Move a file",
                Kind::DeleteFile { .. } => "Delete a file",
                _ => "Run a command",
            };
            if let Some(preview) = desk_local_approval_preview(&step.kind, |text| {
                !zephium_agentic::contains_recognized_secret(text)
            }) {
                exact = preview.exact.map(str::to_owned);
                facts = preview
                    .facts
                    .into_iter()
                    .map(|(label, value)| DeskAgentFactV1 {
                        label: label.to_owned(),
                        value: value.to_owned(),
                    })
                    .collect();
            } else {
                choices = vec![Deny];
            }
            (headline.to_owned(), *decision)
        }
        _ => return None,
    };
    let state = match answered {
        Some(true) => Allowed,
        Some(false) => Denied,
        None if active && step.status == WorkStepStatus::Running => Waiting,
        None if matches!(
            step.note.as_deref(),
            Some("Waiting for your answer" | "Waiting for your decision")
        ) =>
        {
            Expired
        }
        None => return None,
    };
    if !matches!(state, Waiting) {
        choices.clear();
        native_options.clear();
    }
    Some(DeskAgentAskV1 {
        id: step.id,
        headline: if headline.is_empty() {
            "Your decision is needed".into()
        } else {
            headline
        },
        exact,
        facts,
        host: host_text,
        picture,
        choices,
        options: native_options,
        state,
        at: 0,
        of: 0,
    })
}

fn display_artifact(data: &WorkArtifactDataV1) -> bool {
    let Ok(encoded) = serde_json::to_vec(data) else {
        return false;
    };
    if encoded.len() > MAX_ARTIFACT_WIRE_BYTES {
        return false;
    }
    let Ok(value) = serde_json::from_slice::<serde_json::Value>(&encoded) else {
        return false;
    };
    fn safe(value: &serde_json::Value) -> bool {
        match value {
            serde_json::Value::String(text) => {
                !text.contains("://")
                    && !zephium_agentic::contains_recognized_secret(text)
                    && !text
                        .chars()
                        .any(|ch| unsafe_display_char(ch) && ch != '\n' && ch != '\t')
            }
            serde_json::Value::Array(items) => items.iter().all(safe),
            serde_json::Value::Object(fields) => fields.iter().all(|(key, value)| {
                !key.contains("://")
                    && !key.chars().any(unsafe_display_char)
                    && !zephium_agentic::contains_recognized_secret(key)
                    && safe(value)
            }),
            _ => true,
        }
    }
    safe(&value)
}

fn made(run: &WorkExecutionFact, artifact: &WorkArtifactV1) -> Option<DeskAgentMadeV1> {
    use DeskAgentMadeKindV1 as Kind;
    use WorkArtifactDataV1 as Data;
    let edit = run
        .user_artifacts
        .iter()
        .find(|edit| edit.artifact == artifact.id);
    if edit.is_some_and(|edit| edit.decision == Some(WorkArtifactDecision::Rejected))
        || run
            .artifacts
            .iter()
            .any(|next| next.revises == Some(artifact.id))
    {
        return None;
    }
    let data = edit
        .and_then(|edit| edit.edited_data.as_ref())
        .unwrap_or(&artifact.data);
    let kind = match data {
        Data::Document { .. } | Data::List { .. } | Data::Answer { .. } => Kind::Document,
        Data::Table { .. } | Data::Sheet { .. } => Kind::Table,
        Data::Chart { .. } | Data::Plot { .. } => Kind::Chart,
        Data::Checklist { .. } => Kind::Checklist,
        Data::Plan { .. } => Kind::Plan,
        Data::Code { .. } => Kind::Code,
        Data::Picks { .. } => Kind::Picks,
        _ => return None,
    };
    let title = display(&artifact.title, MAX_TITLE);
    (!title.is_empty() && display_artifact(data)).then(|| DeskAgentMadeV1 {
        id: artifact.id,
        kind,
        title,
        data: data.clone(),
    })
}

fn state(
    record: &DeskAgentRecord,
    run: &WorkExecutionFact,
    waiting: bool,
) -> (DeskAgentStateV1, Option<DeskAgentEndV1>) {
    use DeskAgentEndV1 as End;
    use DeskAgentStateV1 as State;
    let interrupted =
        record.work.interrupted.contains(&run.id) || run.status == WorkExecutionStatus::Interrupted;
    let uncertain = run
        .steps
        .iter()
        .rev()
        .find(|step| step.status == WorkStepStatus::OutcomeUnknown);
    if let Some(step) = uncertain {
        let site = match &step.kind {
            WorkStepKindV1::Read { url, .. } => host(url),
            WorkStepKindV1::Confirm { confirm } => display(&confirm.site, MAX_TITLE),
            _ => String::new(),
        };
        return (State::Unknown, Some(End::Unknown { site }));
    }
    if interrupted {
        return (State::Interrupted, Some(End::Closed));
    }
    if run
        .attempts
        .iter()
        .any(|attempt| attempt.status == WorkAttemptStatus::OutcomeUnknown)
    {
        return (
            State::Unknown,
            Some(End::Unknown {
                site: String::new(),
            }),
        );
    }
    if !run.status.terminal() {
        return (
            if waiting {
                State::Waiting
            } else if run.status == WorkExecutionStatus::Approved {
                State::Starting
            } else {
                State::Working
            },
            None,
        );
    }
    if let Some(fault) = run.steps.iter().rev().find_map(|step| step.model_fault) {
        use WorkModelFaultV1 as Fault;
        let fix = match fault {
            Fault::MissingKey
            | Fault::KeyRefused
            | Fault::ProviderCredit
            | Fault::PlanRequired
            | Fault::SignedOut => DeskAgentProviderFixV1::Settings,
            _ => DeskAgentProviderFixV1::Later,
        };
        if matches!(
            run.status,
            WorkExecutionStatus::Failed | WorkExecutionStatus::Cancelled
        ) {
            return (State::Failed, Some(End::Provider { fix }));
        }
    }
    if run.agent_budget_ended() {
        return (State::Stopped, Some(End::Budget));
    }
    match run.status {
        WorkExecutionStatus::Completed | WorkExecutionStatus::NeedsReview => (State::Done, None),
        WorkExecutionStatus::Cancelled => (State::Stopped, Some(End::Stopped)),
        _ => (State::Failed, Some(End::Failed)),
    }
}

pub(super) fn request(
    record: DeskAgentRecord,
    active: bool,
    pictures: &AgentPictures<'_>,
) -> DeskAgentRequestV1 {
    let id = record.work.work.id;
    let mut result = DeskAgentRequestV1 {
        id,
        root: record.root,
        about: record.about,
        text: display(&record.work.work.objective, MAX_DESK_AGENT_TEXT),
        at: record.at,
        state: if active {
            DeskAgentStateV1::Starting
        } else {
            DeskAgentStateV1::Failed
        },
        now: None,
        end: (!active).then_some(DeskAgentEndV1::Failed),
        parts: Vec::new(),
        visits: Vec::new(),
        reply: None,
        made: Vec::new(),
        asks: Vec::new(),
        detail: DeskAgentDetailV1::default(),
        omitted: DeskAgentOmittedV1::default(),
    };
    let Some(run) = record.work.executions.last() else {
        return result;
    };
    let live = !run.status.terminal() && !record.work.interrupted.contains(&run.id);
    let mut omitted_facts = 0;
    let mut asks = capped(
        run.steps
            .iter()
            .filter_map(|step| waiting_ask(run, step, live, pictures, &mut omitted_facts)),
        MAX_ASKS,
        &mut result.omitted.asks,
    );
    let waiting = asks
        .iter()
        .filter(|ask| matches!(ask.state, DeskAgentAskStateV1::Waiting))
        .count() as u16;
    for (position, ask) in asks
        .iter_mut()
        .filter(|ask| matches!(ask.state, DeskAgentAskStateV1::Waiting))
        .enumerate()
    {
        ask.at = position as u16 + 1;
        ask.of = waiting;
    }
    let needs_you = waiting > 0
        || run
            .parts
            .iter()
            .any(|part| part.state == WorkPartStateV1::Waiting);
    (result.state, result.end) = state(&record, run, needs_you);
    result.asks = asks;

    let visits = capped(
        run.steps.iter().filter_map(|step| {
            visit(id, run, step, live, pictures).map(|visit| (step.part, visit))
        }),
        MAX_VISITS,
        &mut result.omitted.visits,
    );
    let parts = capped(run.parts.iter(), MAX_PARTS, &mut result.omitted.parts);
    let part_ids: BTreeSet<_> = parts.iter().map(|part| part.id).collect();
    let mut found = capped(
        parts.iter().filter_map(|part| {
            let summary = display(part.summary.as_deref()?, MAX_LINE);
            (!summary.is_empty()).then_some((part.id, summary))
        }),
        MAX_FOUND,
        &mut result.omitted.found,
    );
    for part in parts {
        let title = display(&part.title, MAX_TITLE);
        if title.is_empty() {
            continue;
        }
        let now = run
            .steps
            .iter()
            .rev()
            .find(|step| step.part == Some(part.id))
            .and_then(|step| step.note.as_deref())
            .map(|note| display(note, MAX_LINE))
            .filter(|note| !note.is_empty());
        let found = found
            .iter_mut()
            .filter(|(owner, _)| *owner == part.id)
            .map(|(_, text)| DeskAgentFoundV1 {
                id: part.id.to_string(),
                text: std::mem::take(text),
                visit: None,
            })
            .collect();
        let state = match (live, part.state) {
            (true, WorkPartStateV1::Waiting) => DeskAgentPartStateV1::Waiting,
            (true, WorkPartStateV1::Planned | WorkPartStateV1::Running) => {
                DeskAgentPartStateV1::Working
            }
            (_, WorkPartStateV1::Done) => DeskAgentPartStateV1::Done,
            (_, WorkPartStateV1::Failed) => DeskAgentPartStateV1::Failed,
            _ => DeskAgentPartStateV1::Stopped,
        };
        let mut part_visits: Vec<_> = visits
            .iter()
            .filter(|(owner, _)| *owner == Some(part.id))
            .map(|(_, visit)| visit.clone())
            .collect();
        if matches!(
            part.need,
            Some(WorkPartNeedV1::SignIn { .. } | WorkPartNeedV1::Check { .. })
        ) {
            if let Some(visit) = part_visits.last_mut() {
                visit.state = DeskAgentVisitStateV1::Signin;
            }
        }
        result.parts.push(DeskAgentPartV1 {
            id: part.id,
            title,
            state,
            now,
            visits: part_visits,
            found,
        });
    }
    result.visits = visits
        .into_iter()
        .filter_map(|(owner, visit)| {
            owner
                .is_none_or(|part| !part_ids.contains(&part))
                .then_some(visit)
        })
        .collect();
    result.now = result.parts.iter().rev().find_map(|part| part.now.clone());

    for artifact in run.artifacts.iter().rev() {
        if let WorkArtifactDataV1::Reply { headline, text, .. } = &artifact.data {
            result.reply = Some(DeskAgentReplyV1 {
                headline: display(headline, MAX_TITLE),
                text: display(text, MAX_DESK_AGENT_TEXT),
            });
            break;
        }
    }
    result.made = capped(
        run.artifacts
            .iter()
            .filter_map(|artifact| made(run, artifact)),
        MAX_MADE,
        &mut result.omitted.made,
    );
    result.detail.steps = capped(
        run.steps.iter().filter_map(|step| {
            let text = display(step.note.as_deref()?, MAX_LINE);
            (!text.is_empty()).then_some(DeskAgentStepV1 {
                id: step.id,
                text,
                part: step.part,
            })
        }),
        MAX_STEPS,
        &mut result.omitted.steps,
    );
    result.detail.sources = capped(
        run.provider_evidence
            .iter()
            .flat_map(|record| &record.evidence.citations)
            .filter_map(|citation| {
                let host = host(&citation.url);
                let title = display(&citation.title, MAX_TITLE);
                (!host.is_empty()).then_some(DeskAgentSourceV1 { title, host })
            }),
        MAX_SOURCES,
        &mut result.omitted.sources,
    );
    result.detail.model = run
        .agent_grant()
        .and_then(|grant| grant.lead.as_ref())
        .map(|lead| display(&lead.model, MAX_TITLE));
    result.detail.seconds = run
        .steps
        .iter()
        .filter_map(|step| step.measurements)
        .fold(0_u32, |total, m| total.saturating_add(m.wall_millis))
        / 1000;
    if let Some(usage) = run.attempts.iter().rev().find_map(|attempt| attempt.usage) {
        if usage.accounting == WorkUsageAccounting::Exact {
            result.detail.cost = Some(format!(
                "USD {:.2}",
                f64::from(usage.cost_micro_usd) / 1_000_000.0
            ));
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_omits_addresses_controls_and_recognized_secrets() {
        assert_eq!(
            display("A\u{202e}\0 title https://example.com/secret", MAX_TITLE),
            "A title"
        );
        assert!(display("Bearer inertFixtureValue", MAX_TITLE).is_empty());
        assert!(display("ghp_\u{202e}inertFixtureValue", MAX_TITLE).is_empty());
        assert_eq!(
            display(&"界".repeat(MAX_TITLE + 1), MAX_TITLE)
                .chars()
                .count(),
            MAX_TITLE
        );
    }

    #[test]
    fn snapshot_serialization_only_uses_native_media_addresses() {
        use zephium_core::work::WorkSnapshot;
        let profile = ProfileId::generate();
        let desk = WorkEnvironmentId::generate();
        let work = WorkSnapshot::create(
            WorkId::generate(),
            profile,
            "Review https://example.com/private for me".into(),
        )
        .unwrap();
        let pictures = AgentPictures {
            profile,
            desk,
            pictures: &[],
            live: &[],
            tabs: &[],
        };
        let run = DeskAgentRecord {
            work: Box::new(WorkRuntimeProjection {
                version: 1,
                work,
                executions: vec![],
                interrupted: vec![],
                owners: vec![],
            }),
            root: None,
            about: None,
            context: vec![],
            at: 1,
        };
        let response = DeskAgentResponseV1::Snapshot {
            snapshot: DeskAgentSnapshotV1 {
                desk,
                requests: vec![request(run, false, &pictures)],
                elsewhere: vec![],
                running: 0,
                omitted: 0,
                unreadable: 0,
            },
        };
        let json = serde_json::to_string(&response).unwrap();
        assert!(json.contains("Review for me"));
        assert!(!json.contains("://"));
    }

    #[test]
    fn projection_folds_the_oldest_detail_at_each_limit() {
        for max in [
            MAX_PARTS,
            MAX_VISITS,
            MAX_FOUND,
            MAX_MADE,
            MAX_STEPS,
            MAX_SOURCES,
            MAX_ASKS,
            MAX_FACTS,
        ] {
            let mut omitted = 0;
            assert_eq!(capped(0..max, max, &mut omitted).len(), max);
            assert_eq!(omitted, 0);
            assert_eq!(
                capped(0..=max, max, &mut omitted),
                (1..=max).collect::<Vec<_>>()
            );
            assert_eq!(omitted, 1);
        }
    }
}
