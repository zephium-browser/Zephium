//! Admission and settlement of public pages which returned an access wall.
use super::*;

/// A native page's local deadline. Closing this page leaves the attempt and sibling reads live.
#[derive(Clone, Default)]
pub(crate) struct PublicPageDeadline(std::sync::Arc<std::sync::OnceLock<Instant>>);
impl PublicPageDeadline {
    pub(crate) fn close(&self) {
        self.0.get_or_init(Instant::now);
    }
    pub(crate) fn reached(&self) -> Option<Instant> {
        self.0.get().copied()
    }
}

pub(crate) const SKIPPED: &str = "This source requires access. Use a different source.";
pub(crate) fn address(url: &str) -> bool {
    url::Url::parse(url).is_ok_and(|url| {
        url.host_str()
            .is_some_and(|host| host.starts_with("consent."))
            || url.path().starts_with("/cdn-cgi/challenge-platform/")
    })
}

pub(crate) fn heading(text: &str) -> bool {
    let text = text
        .trim()
        .trim_end_matches(['.', '!', '…'])
        .to_ascii_lowercase();
    matches!(
        text.as_str(),
        "just a moment"
            | "checking your browser"
            | "verify you are human"
            | "verify you are a human"
            | "confirm you're a person"
            | "confirm you’re a person"
            | "confirm you are human"
            | "please verify you are a human"
            | "are you a robot?"
            | "sign in to continue"
            | "log in to continue"
            | "consent required"
            | "before you continue to google"
            | "before you continue to youtube"
            | "please accept cookies to continue"
            | "accept cookies to continue"
            | "sign in"
            | "log in"
            | "cookie consent"
            | "your privacy choices"
            | "verify that you are human"
    )
}

pub(super) fn screen(request: &WorkAgentBrowseRequest, outcome: &mut WorkBrowserOutcome) {
    let WorkStepKindV1::Read { url, .. } = &request.step else {
        return;
    };
    if request.session != crate::work_sites::SiteSession::Private
        || !outcome.committed.is_empty()
        || outcome.held_back
        || !matches!(
            outcome.status,
            WorkStepStatus::Succeeded | WorkStepStatus::Failed
        )
    {
        return;
    }
    let wall = outcome.measurements.is_some_and(|m| matches!(m.outcome,
        Some(WorkPageOutcomeV1::NeedsSignIn | WorkPageOutcomeV1::NeedsCheck | WorkPageOutcomeV1::ReadBlocked { .. })))
        || outcome.intervention.as_ref().is_some_and(|i| matches!(i.kind, WorkInterventionKindV1::Challenge | WorkInterventionKindV1::SignIn))
        || address(url) || outcome.redirect.as_deref().is_some_and(address)
        || outcome.artifacts.iter().any(|a| heading(&a.title))
        || (!outcome.artifacts.is_empty() && outcome.artifacts.iter().all(|a| matches!(
            &a.data, WorkArtifactDataV1::Findings { items, .. } if !items.is_empty() && items.iter().all(|i| heading(&i.claim))
        )));
    if wall {
        skip(outcome);
    }
}

pub(crate) fn skip(outcome: &mut WorkBrowserOutcome) {
    if outcome.committed.is_empty()
        && !outcome.held_back
        && matches!(
            outcome.status,
            WorkStepStatus::Succeeded | WorkStepStatus::Failed
        )
    {
        outcome.status = WorkStepStatus::Failed;
        outcome.note = Some(SKIPPED.into());
        outcome.artifacts.clear();
        let human_reason = outcome.intervention.as_ref().and_then(|i| match i.kind {
            WorkInterventionKindV1::Challenge => Some(WorkReadFailure::Challenge),
            WorkInterventionKindV1::SignIn => Some(WorkReadFailure::LoginRequired),
            _ => None,
        });
        outcome.intervention = None;
        outcome.redirect = None;
        outcome.rerun = false;
        outcome.helped = false;
        let measurements = outcome.measurements.get_or_insert_with(Default::default);
        if !matches!(
            measurements.outcome,
            Some(
                WorkPageOutcomeV1::NeedsSignIn
                    | WorkPageOutcomeV1::NeedsCheck
                    | WorkPageOutcomeV1::ReadBlocked { .. }
            )
        ) {
            measurements.outcome = Some(WorkPageOutcomeV1::ReadBlocked {
                reason: human_reason.unwrap_or(WorkReadFailure::Unreadable),
            });
        }
    }
}
