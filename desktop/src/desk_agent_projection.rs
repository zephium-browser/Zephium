use std::collections::{BTreeSet, VecDeque};

use zephium_core::{
    ids::{ItemId, ProfileId},
    work::{
        artifact::{WorkArtifactDataV1, WorkArtifactV1, MAX_ARTIFACT_TEXT_BYTES},
        desk::{
            desk_ask_subject, desk_decision, desk_display, desk_display_media, desk_kept_artifact,
            DeskAgentRecord, DeskDecision, DeskPictureEntry, DeskPictureNode, DeskRequestState,
            MAX_DESK_AGENT_TEXT,
        },
        objects::{limit as object_limit, WorkFigureV1},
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
#[cfg(test)]
const MAX_FACTS: usize = zephium_core::work::desk::MAX_DESK_AGENT_ASK_FACTS;
const MAX_TITLE: usize = 240;
const MAX_LINE: usize = 480;
const MAX_PICTURE_URL: usize = MAX_TITLE;
const MAX_ARTIFACT_WIRE_BYTES: usize = 16 * 1024;

pub(super) fn display(raw: &str, max: usize) -> String {
    desk_display(raw, max, zephium_agentic::contains_recognized_secret)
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
    pub pages: &'a [zephium_core::work::desk::DeskPage],
    pub home: Option<&'a super::home::HomeHost>,
    pub live: &'a [zephium_ipc::work::WorkPageV1],
    pub tabs: &'a [(WorkId, WorkStepId, ItemId)],
}

impl AgentPictures<'_> {
    fn picture(&self, run: &WorkExecutionFact, step: WorkStepId) -> Option<String> {
        if let Some((page, frame)) = self.live.iter().find_map(|page| {
            (page.execution == run.id && page.step == step).then_some((page, page.frame.as_ref()?))
        }) {
            return desk_display_media(
                &super::media::live_desk_picture_url(page.attempt, step, frame.generation),
                MAX_PICTURE_URL,
                zephium_agentic::contains_recognized_secret,
            );
        }
        let found = self
            .pictures
            .iter()
            .filter(|picture| {
                matches!(picture.node, DeskPictureNode::Frame { attempt, step: id }
                if id == step && run.attempts.iter().any(|entry| entry.id == attempt))
            })
            .max_by_key(|picture| picture.seen_ms)?;
        desk_display_media(
            &super::media::desk_picture_url(self.profile, self.desk, &found.name, found.seen_ms),
            MAX_PICTURE_URL,
            zephium_agentic::contains_recognized_secret,
        )
    }
}

fn public_visit_url(step: &WorkStepFact) -> Option<&str> {
    let WorkStepKindV1::Read { url, .. } = &step.kind else {
        return None;
    };
    let measurements = step.measurements?;
    (step.status == WorkStepStatus::Succeeded
        && measurements.outcome == Some(WorkPageOutcomeV1::Completed)
        && step.account.is_none()
        && !measurements
            .resolved_handoff
            .is_some_and(|kind| kind.includes(WorkPageHandoffKindV1::SignIn))
        && measurements.image_disclosure != Some(WorkPageImageDisclosureV1::SiteConsent)
        && step
            .local
            .as_ref()
            .is_some_and(|local| local.page_title.is_some()))
    .then_some(url.as_str())
}

fn visit(
    work: WorkId,
    run: &WorkExecutionFact,
    step: &WorkStepFact,
    active: bool,
    pictures: &AgentPictures<'_>,
) -> Option<DeskAgentVisitV1> {
    let saved = pictures
        .pages
        .iter()
        .find(|page| page.agent == Some((work, step.id)));
    let preview = public_visit_url(step).and_then(|url| {
        pictures
            .home?
            .link_picture_url(pictures.profile, pictures.desk, url)
    });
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
        picture: saved
            .and_then(|page| {
                let picture = pictures
                    .pictures
                    .iter()
                    .find(|picture| picture.node == DeskPictureNode::Page { page: page.id })?;
                Some(super::media::desk_picture_url(
                    pictures.profile,
                    pictures.desk,
                    &picture.name,
                    picture.seen_ms,
                ))
            })
            .or_else(|| pictures.picture(run, step.id)),
        preview,
        state,
        tab: pictures
            .tabs
            .iter()
            .find_map(|(owner, visit, tab)| (*owner == work && *visit == step.id).then_some(*tab)),
    })
}

fn waiting_ask(
    work: WorkId,
    run: &WorkExecutionFact,
    step: &WorkStepFact,
    live: bool,
    expired: bool,
) -> Option<DeskAgentAskV1> {
    use DeskAgentAskStateV1::{Allowed, DecideElsewhere, Denied, Expired, Waiting};
    use DeskAgentChoiceV1::{Allow, Deny};
    use WorkStepKindV1 as Kind;
    let decision = desk_decision(step, zephium_agentic::contains_recognized_secret)?;
    let answered = match &step.kind {
        Kind::Ask {
            purpose,
            answer,
            options,
            ..
        } => {
            if step.ask_declined() {
                Some(false)
            } else {
                answer.as_ref().map(|answer| {
                    matches!(purpose, None | Some(WorkAskPurposeV1::Question))
                        || options.last() != Some(answer)
                })
            }
        }
        Kind::Confirm { confirm } => confirm
            .decision
            .map(|decision| decision != WorkConfirmDecisionV1::Declined),
        kind => kind.file_decision(),
    };
    let state = match answered {
        Some(true) => Allowed,
        Some(false) => Denied,
        None if expired
            || matches!(
                step.note.as_deref(),
                Some("Waiting for your answer" | "Waiting for your decision")
            ) =>
        {
            Expired
        }
        None if live && step.waiting_for_human() => match decision {
            DeskDecision::Elsewhere => DecideElsewhere,
            _ => Waiting,
        },
        None => return None,
    };
    let mut ask = DeskAgentAskV1 {
        id: step.id,
        part: step.part,
        asked_by: step.part.map_or_else(
            || display("Lead", MAX_TITLE),
            |id| {
                run.parts
                    .iter()
                    .find(|part| part.id == id)
                    .map(|part| display(&part.title, MAX_TITLE))
                    .filter(|title| !title.is_empty())
                    .unwrap_or_else(|| display("Helper", MAX_TITLE))
            },
        ),
        elsewhere: None,
        headline: display(desk_ask_subject(step), MAX_LINE),
        exact: None,
        facts: Vec::new(),
        host: String::new(),
        picture: None,
        choices: Vec::new(),
        options: Vec::new(),
        state,
        at: 0,
        of: 0,
    };
    match decision {
        DeskDecision::Ask { subject, choices } => {
            ask.headline = display(subject, MAX_DESK_AGENT_TEXT);
            if matches!(state, Waiting) {
                ask.choices.push(Deny);
                ask.options = choices
                    .iter()
                    .enumerate()
                    .map(|(index, label)| DeskAgentOptionV1 {
                        index: index as u8,
                        label: display(label, MAX_TITLE),
                    })
                    .collect();
            }
        }
        DeskDecision::Operation(preview) => {
            ask.exact = preview.exact.map(|text| display(text, MAX_DESK_AGENT_TEXT));
            ask.facts = preview
                .facts
                .into_iter()
                .map(|(label, value)| DeskAgentFactV1 {
                    label: display(label, MAX_TITLE),
                    value: display(value, MAX_TITLE),
                })
                .collect();
            if matches!(state, Waiting) {
                ask.choices.extend([Allow, Deny]);
            }
        }
        DeskDecision::Elsewhere if matches!(state, DecideElsewhere) => {
            ask.choices.push(Deny);
            ask.elsewhere = Some(DeskAgentNativeAskV1 {
                work,
                execution: run.id,
                step: step.id,
            });
        }
        DeskDecision::Elsewhere => {}
    }
    Some(ask)
}

fn display_artifact(
    data: &WorkArtifactDataV1,
    limit: Option<usize>,
) -> Result<WorkArtifactDataV1, DeskAgentMadeWithheldV1> {
    use DeskAgentMadeWithheldV1::{Size, Unavailable};
    let encoded = serde_json::to_vec(data).map_err(|_| Unavailable)?;
    if limit.is_some_and(|max| encoded.len() > max) {
        return Err(Size);
    }
    fn sanitize(value: &mut serde_json::Value) -> Option<()> {
        match value {
            serde_json::Value::String(text) => *text = display(text, MAX_ARTIFACT_TEXT_BYTES),
            serde_json::Value::Array(items) => {
                for item in items {
                    sanitize(item)?;
                }
            }
            serde_json::Value::Object(fields) => {
                for (key, mut value) in std::mem::take(fields) {
                    let key = display(&key, MAX_ARTIFACT_TEXT_BYTES);
                    if key.is_empty() || fields.contains_key(&key) {
                        return None;
                    }
                    sanitize(&mut value)?;
                    fields.insert(key, value);
                }
            }
            _ => {}
        }
        Some(())
    }
    let mut value = serde_json::from_slice(&encoded).map_err(|_| Unavailable)?;
    sanitize(&mut value).ok_or(Unavailable)?;
    if let Some(max) = limit {
        if serde_json::to_vec(&value).map_err(|_| Unavailable)?.len() > max {
            return Err(Size);
        }
    }
    serde_json::from_value(value).map_err(|_| Unavailable)
}

fn made_kind(data: &WorkArtifactDataV1) -> Option<DeskAgentMadeKindV1> {
    use DeskAgentMadeKindV1 as Kind;
    use WorkArtifactDataV1 as Data;
    Some(match data {
        Data::Document { .. } | Data::List { .. } | Data::Answer { .. } => Kind::Document,
        Data::Table { .. } | Data::Sheet { .. } => Kind::Table,
        Data::Chart { .. } | Data::Plot { .. } => Kind::Chart,
        Data::Checklist { .. } => Kind::Checklist,
        Data::Plan { .. } => Kind::Plan,
        Data::Code { .. } => Kind::Code,
        Data::Picks { .. } => Kind::Picks,
        _ => return None,
    })
}

pub(super) fn artifact_detail(
    data: &WorkArtifactDataV1,
) -> Result<WorkArtifactDataV1, DeskAgentRefusalV1> {
    made_kind(data).ok_or(DeskAgentRefusalV1::NotFound)?;
    display_artifact(data, None).map_err(|_| DeskAgentRefusalV1::Unknown)
}

fn made(artifact: &WorkArtifactV1, data: &WorkArtifactDataV1) -> Option<DeskAgentMadeV1> {
    let kind = made_kind(data)?;
    let title = display(&artifact.title, MAX_TITLE);
    let text = match data {
        WorkArtifactDataV1::Document {
            formatted: Some(document),
            ..
        } => document.plain_text(),
        _ => data.plain_text(),
    };
    let summary = display(&text, MAX_LINE);
    let summary = if summary.is_empty() {
        title.clone()
    } else {
        summary
    };
    let (data, withheld) = match display_artifact(data, Some(MAX_ARTIFACT_WIRE_BYTES)) {
        Ok(data) => (Some(data), None),
        Err(reason) => (None, Some(reason)),
    };
    Some(DeskAgentMadeV1 {
        id: artifact.id,
        execution: artifact.execution,
        kind,
        title,
        summary,
        data,
        withheld,
    })
}

fn reply(data: &WorkArtifactDataV1, omitted: &mut u16) -> Option<DeskAgentReplyV1> {
    let WorkArtifactDataV1::Reply {
        headline,
        text,
        figures,
        points,
    } = data
    else {
        return None;
    };
    Some(DeskAgentReplyV1 {
        headline: display(headline, MAX_TITLE),
        text: display(text, MAX_DESK_AGENT_TEXT),
        points: capped(
            points
                .iter()
                .map(|point| display(point, object_limit::REPLY_POINT)),
            object_limit::REPLY_POINTS,
            omitted,
        ),
        figures: capped(
            figures.iter().map(|figure| WorkFigureV1 {
                label: display(&figure.label, object_limit::FIGURE_LABEL),
                value: display(&figure.value, object_limit::FIGURE_VALUE),
                note: figure
                    .note
                    .as_ref()
                    .map(|note| display(note, object_limit::FIGURE_NOTE)),
            }),
            object_limit::REPLY_FIGURES,
            omitted,
        ),
    })
}

fn state(
    request: &DeskRequestState<'_>,
    waiting: bool,
) -> (DeskAgentStateV1, Option<DeskAgentEndV1>) {
    use DeskAgentEndV1 as End;
    use DeskAgentStateV1 as State;
    let run = match request {
        DeskRequestState::NotStarted => return (State::NotStarted, None),
        DeskRequestState::Starting => return (State::Starting, None),
        DeskRequestState::Interrupted => return (State::Interrupted, Some(End::Closed)),
        DeskRequestState::Unknown { step, .. } => {
            let site = match step.map(|step| &step.kind) {
                Some(WorkStepKindV1::Read { url, .. }) => host(url),
                Some(WorkStepKindV1::Confirm { confirm }) => display(&confirm.site, MAX_TITLE),
                _ => String::new(),
            };
            return (State::Unknown, Some(End::Unknown { site }));
        }
        DeskRequestState::Active(run) => {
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
        DeskRequestState::Settled(run) => run,
    };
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

pub(super) fn request(record: DeskAgentRecord, pictures: &AgentPictures<'_>) -> DeskAgentRequestV1 {
    let id = record.work.work.id;
    let request_state = record.state();
    let (state_without_wait, end) = state(&request_state, false);
    let mut result = DeskAgentRequestV1 {
        id,
        root: record.root,
        about: record.about,
        text: display(&record.work.work.objective, MAX_DESK_AGENT_TEXT),
        at: record.at,
        state: state_without_wait,
        now: None,
        end,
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
    let mut asks = capped(
        run.steps.iter().filter_map(|step| {
            waiting_ask(id, run, step, live, record.expired_waits.contains(&step.id))
        }),
        MAX_ASKS,
        &mut result.omitted.asks,
    );
    let waiting = asks
        .iter()
        .filter(|ask| {
            matches!(
                ask.state,
                DeskAgentAskStateV1::Waiting | DeskAgentAskStateV1::DecideElsewhere
            )
        })
        .count() as u16;
    for (position, ask) in asks
        .iter_mut()
        .filter(|ask| {
            matches!(
                ask.state,
                DeskAgentAskStateV1::Waiting | DeskAgentAskStateV1::DecideElsewhere
            )
        })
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
    (result.state, result.end) = state(&request_state, needs_you);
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
                id: display(&part.id.to_string(), MAX_TITLE),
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

    let superseded: BTreeSet<_> = record
        .work
        .executions
        .iter()
        .flat_map(|run| &run.artifacts)
        .filter_map(|artifact| artifact.revises)
        .collect();
    let kept = || {
        record.work.executions.iter().flat_map(|run| {
            run.artifacts
                .iter()
                .filter(|artifact| !superseded.contains(&artifact.id))
                .filter_map(move |artifact| Some((artifact, desk_kept_artifact(run, artifact)?)))
        })
    };
    let mut replies = kept()
        .filter_map(|(_, data)| matches!(data, WorkArtifactDataV1::Reply { .. }).then_some(data));
    result.reply = replies
        .next_back()
        .and_then(|data| reply(data, &mut result.omitted.replies));
    result.omitted.replies = result
        .omitted
        .replies
        .saturating_add(u16::try_from(replies.count()).unwrap_or(u16::MAX));
    result.made = capped(
        kept().filter_map(|(artifact, data)| made(artifact, data)),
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
            result.detail.cost = Some(display(
                &format!("USD {:.2}", f64::from(usage.cost_micro_usd) / 1_000_000.0),
                MAX_TITLE,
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
            pages: &[],
            home: None,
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
            pending_start: false,
            expired_waits: vec![],
        };
        let response = DeskAgentResponseV1::Snapshot {
            snapshot: DeskAgentSnapshotV1 {
                desk,
                requests: vec![request(run, &pictures)],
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
    fn early_desk_agent_snapshots() {
        use serde_json::json;
        use zephium_core::work::{WorkExecutionId, WorkPartId, WorkSnapshot};

        let profile = ProfileId::generate();
        let desk = WorkEnvironmentId::from(1);
        let work = WorkSnapshot::create(
            WorkId::from(2),
            profile,
            "Find the museum's opening hours and the best time to visit.".into(),
        )
        .unwrap();
        let pictures = AgentPictures {
            profile,
            desk,
            pictures: &[],
            pages: &[],
            home: None,
            live: &[],
            tabs: &[],
        };
        let mut record = DeskAgentRecord {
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
            at: 1_795_521_600_000,
            pending_start: true,
            expired_waits: vec![],
        };
        let snapshot = |record: &DeskAgentRecord, expected| {
            let one = request(record.clone(), &pictures);
            assert!(one.state == expected);
            DeskAgentResponseV1::Snapshot {
                snapshot: DeskAgentSnapshotV1 {
                    desk,
                    requests: vec![one],
                    elsewhere: vec![],
                    running: 1,
                    omitted: 0,
                    unreadable: 0,
                },
            }
        };
        let mut snapshots = vec![snapshot(&record, DeskAgentStateV1::Starting)];

        let WorkRuntimeIntent::BeginAgent { mut grant, limits } = routine_agent_intent() else {
            panic!("expected agent grant");
        };
        grant.lead = Some(
            serde_json::from_value(json!({
                "provider": "open_ai", "wire": "open_ai_responses", "model": grant.model
            }))
            .unwrap(),
        );
        let execution = WorkExecutionId::from(3);
        record.pending_start = false;
        record.work.executions.push(
            serde_json::from_value(json!({
                "authorization": "user_directed_agent", "id": execution, "approved_revision": "3",
                "spec": {"plan_revision": "2", "limits": limits, "request": record.work.work.objective,
                    "nodes": [{"node": execution, "parent": null, "limits": limits,
                        "capability": {"kind": "agent", "grant": grant}}]},
                "status": "running", "attempts": [{"id": execution, "node": execution, "status": "running"}],
                "artifacts": []
            }))
            .unwrap(),
        );
        snapshots.push(snapshot(&record, DeskAgentStateV1::Working));

        let part = WorkPartId::from(4);
        record.work.executions[0].parts.push(
            serde_json::from_value(json!({
                "id": part, "title": "Opening hours", "helper": "browser",
                "goal": "Check when the museum is open", "state": "running"
            }))
            .unwrap(),
        );
        snapshots.push(snapshot(&record, DeskAgentStateV1::Working));
        record.work.executions[0].steps.push(
            serde_json::from_value(json!({
                "id": WorkStepId::from(5), "turn": 1, "status": "running", "part": part,
                "kind": {"kind": "read", "url": "https://www.louvre.fr"}
            }))
            .unwrap(),
        );
        snapshots.push(snapshot(&record, DeskAgentStateV1::Working));
        println!(
            "DESK_SNAPSHOTS={}",
            serde_json::to_string(&snapshots).unwrap()
        );
    }

    #[test]
    fn reply_keeps_the_newest_points_and_figures_and_sanitizes_each_field() {
        let points = (0..=object_limit::REPLY_POINTS)
            .map(|index| format!("Point {index} https://example.com/private"))
            .collect();
        let figures = (0..=object_limit::REPLY_FIGURES)
            .map(|index| WorkFigureV1 {
                label: format!("F\u{202e}igure {index}"),
                value: "4 https://example.com/private".into(),
                note: Some("edited\0 note".into()),
            })
            .collect();
        let mut omitted = 0;
        let shown = reply(
            &WorkArtifactDataV1::Reply {
                headline: "Headline".into(),
                text: "Body".into(),
                figures,
                points,
            },
            &mut omitted,
        )
        .unwrap();
        assert_eq!(omitted, 2);
        assert_eq!(shown.points.len(), object_limit::REPLY_POINTS);
        assert_eq!(shown.points[0], "Point 1");
        assert_eq!(shown.figures.len(), object_limit::REPLY_FIGURES);
        assert_eq!(shown.figures[0].label, "Figure 1");
        assert_eq!(shown.figures[0].value, "4");
        assert_eq!(shown.figures[0].note.as_deref(), Some("edited note"));
    }

    #[test]
    fn artifact_detail_has_a_wire_boundary_and_a_full_work_read() {
        let document = |paragraph| WorkArtifactDataV1::Document {
            paragraphs: vec![paragraph],
            formatted: None,
        };
        let overhead = serde_json::to_vec(&document(String::new())).unwrap().len();
        let text_limit = MAX_ARTIFACT_WIRE_BYTES - overhead;
        let exact = document("x".repeat(text_limit));
        assert!(display_artifact(&exact, Some(MAX_ARTIFACT_WIRE_BYTES)).is_ok());
        let larger = document("x".repeat(text_limit + 1));
        assert!(matches!(
            display_artifact(&larger, Some(MAX_ARTIFACT_WIRE_BYTES)),
            Err(DeskAgentMadeWithheldV1::Size)
        ));
        assert!(artifact_detail(&larger).is_ok_and(|data| data == larger));
        let expanded = document("<".repeat(text_limit));
        assert!(matches!(
            display_artifact(&expanded, Some(MAX_ARTIFACT_WIRE_BYTES)),
            Err(DeskAgentMadeWithheldV1::Size)
        ));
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

#[cfg(test)]
#[path = "desk_agent_projection_review.rs"]
mod review;
