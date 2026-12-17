//! Admission and settlement of public pages which returned an access wall.
use super::*;
use zephium_agentic::WallHeading;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum DeadlineSignal {
    Title(WallHeading),
    Wait(WorkPageWait),
    WaitingForHuman,
}

#[derive(Clone, Default)]
pub(crate) struct PublicPageDeadline(
    std::sync::Arc<std::sync::OnceLock<(Instant, DeadlineSignal)>>,
);
impl PublicPageDeadline {
    pub(crate) fn close(&self, signal: DeadlineSignal) {
        self.0.get_or_init(|| (Instant::now(), signal));
    }
    pub(crate) fn reached(&self) -> Option<Instant> {
        self.0.get().map(|(time, _)| *time)
    }
}

pub(crate) const SKIPPED: &str = "This source requires access. Use a different source.";
pub(crate) fn address_reason(url: &str) -> Option<WorkReadFailure> {
    zephium_agentic::wall_address_reason(&url::Url::parse(url).ok()?)
}

pub(crate) fn address(url: &str) -> bool {
    address_reason(url).is_some()
}

pub(crate) fn heading(text: &str) -> bool {
    WallHeading::classify(text).is_some()
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum WallSignal {
    AddressConsent,
    AddressChallenge,
    Title(WallHeading),
    Claims(WorkReadFailure),
    Intervention(WorkInterventionKindV1),
    DeadlineClosed(DeadlineSignal),
    Reader(WorkReadFailure),
}

impl WallSignal {
    fn reason(self) -> WorkReadFailure {
        use WorkInterventionKindV1 as Kind;
        use WorkReadFailure as Reason;
        match self {
            Self::AddressConsent => Reason::Consent,
            Self::AddressChallenge
            | Self::Intervention(Kind::Challenge)
            | Self::DeadlineClosed(DeadlineSignal::Wait(WorkPageWait::Check)) => Reason::Challenge,
            Self::Intervention(Kind::SignIn)
            | Self::DeadlineClosed(DeadlineSignal::Wait(WorkPageWait::SignIn)) => {
                Reason::LoginRequired
            }
            Self::Title(h) | Self::DeadlineClosed(DeadlineSignal::Title(h)) => h.reason(),
            Self::Claims(reason) | Self::Reader(reason) => reason,
            Self::Intervention(_) | Self::DeadlineClosed(DeadlineSignal::WaitingForHuman) => {
                Reason::Unreadable
            }
        }
    }

    fn address(url: &str) -> Option<Self> {
        match address_reason(url)? {
            WorkReadFailure::Challenge => Some(Self::AddressChallenge),
            WorkReadFailure::Consent => Some(Self::AddressConsent),
            _ => None,
        }
    }
}

#[derive(Default, Clone)]
pub(super) struct PageLooks {
    pub(super) poll_records: Vec<u16>,
    pub(super) first_nodes: Option<u16>,
    pub(super) loading: Option<bool>,
    pub(super) heading: Option<WallHeading>,
    pub(super) consent_host: bool,
}

pub(super) fn screen(request: &WorkAgentBrowseRequest, outcome: &mut WorkBrowserOutcome) {
    let WorkStepKindV1::Read { url, .. } = &request.step else {
        return;
    };
    let (closed, looks) = page_facts(request);
    if let Some(signal) = screen_page(
        url,
        request.session == crate::work_sites::SiteSession::Private,
        closed,
        looks.clone(),
        outcome,
    ) {
        log_block(request.id, signal, looks);
    } else if matches!(
        request.step,
        WorkStepKindV1::Read {
            collection: Some(_),
            ..
        }
    ) {
        check_listing_rows(&looks, outcome);
    }
}

fn check_listing_rows(looks: &PageLooks, outcome: &mut WorkBrowserOutcome) {
    if outcome.status == WorkStepStatus::Succeeded && looks.poll_records.iter().any(|count| *count >= 2)
        && !outcome.artifacts.iter().any(|a| matches!(&a.data, WorkArtifactDataV1::ComparisonMatrix { subjects, .. } if !subjects.is_empty()))
    {
        outcome.status = WorkStepStatus::Failed;
        outcome.note = Some("The listing returned no verified rows".into());
        outcome.measurements.get_or_insert_with(Default::default).outcome =
            Some(WorkPageOutcomeV1::Refused { stage: WorkPageFailureStageV1::Extraction });
        outcome.artifacts.clear();
    }
}

fn page_facts(request: &WorkAgentBrowseRequest) -> (Option<DeadlineSignal>, PageLooks) {
    request
        .confirm
        .as_ref()
        .map(|port| {
            let mailbox = port.mailbox();
            (
                mailbox
                    .public_page
                    .as_ref()
                    .and_then(|p| p.0.get().map(|(_, signal)| *signal)),
                mailbox.looks.clone(),
            )
        })
        .unwrap_or_default()
}

fn log_block(id: WorkStepId, signal: WallSignal, looks: PageLooks) {
    crate::work_trace::record(format_args!(
        "work: phase=page event=blocked step={id} signal={signal:?} first_nodes={:?} loading_at_end={:?} poll_records={:?}",
        looks.first_nodes, looks.loading, looks.poll_records
    ));
}

pub(super) fn log_search_wall(request: &WorkAgentBrowseRequest, reason: WorkReadFailure) {
    let (closed, looks) = page_facts(request);
    let address = request
        .results
        .as_ref()
        .and_then(|p| WallSignal::address(p.url.as_str()))
        .filter(|s| {
            s.reason() == reason
                && (looks.first_nodes.is_none()
                    || *s != WallSignal::AddressConsent
                    || looks.consent_host)
        });
    let signal = closed
        .map(WallSignal::DeadlineClosed)
        .or(address)
        .or_else(|| {
            looks
                .heading
                .filter(|h| h.reason() == reason)
                .map(WallSignal::Title)
        })
        .unwrap_or(WallSignal::Reader(reason));
    log_block(request.id, signal, looks);
}

fn screen_page(
    url: &str,
    anonymous: bool,
    closed: Option<DeadlineSignal>,
    looks: PageLooks,
    outcome: &mut WorkBrowserOutcome,
) -> Option<WallSignal> {
    let measured = outcome.measurements.and_then(|m| m.outcome);
    let known = match measured {
        Some(WorkPageOutcomeV1::NeedsSignIn) => Some(WorkReadFailure::LoginRequired),
        Some(WorkPageOutcomeV1::NeedsCheck) => Some(WorkReadFailure::Challenge),
        Some(WorkPageOutcomeV1::ReadBlocked { reason }) => Some(reason),
        _ => None,
    };
    let intervention = outcome
        .intervention
        .as_ref()
        .map(|i| WallSignal::Intervention(i.kind));
    if !anonymous
        || !outcome.committed.is_empty()
        || outcome.held_back
        || !matches!(
            outcome.status,
            WorkStepStatus::Succeeded | WorkStepStatus::Failed
        )
    {
        return (outcome.status != WorkStepStatus::Succeeded)
            .then(|| {
                closed
                    .map(WallSignal::DeadlineClosed)
                    .or(intervention)
                    .or_else(|| {
                        looks
                            .heading
                            .filter(|h| Some(h.reason()) == known)
                            .map(WallSignal::Title)
                    })
                    .or_else(|| known.map(WallSignal::Reader))
            })
            .flatten();
    }
    let address = match outcome.redirect.as_deref() {
        Some(destination) => {
            WallSignal::address(destination).filter(|s| *s == WallSignal::AddressChallenge)
        }
        None if outcome.rerun => None,
        None if looks.consent_host => Some(WallSignal::AddressConsent),
        None => WallSignal::address(url)
            .filter(|s| *s != WallSignal::AddressConsent || looks.first_nodes.is_none()),
    };
    let title = outcome
        .artifacts
        .iter()
        .find_map(|a| WallHeading::classify(&a.title));
    let title = looks
        .heading
        .filter(|_| outcome.redirect.is_none() && !outcome.rerun)
        .or(title);
    let (useful, claims) = filter_claims(&mut outcome.artifacts);
    let signal = closed
        .map(WallSignal::DeadlineClosed)
        .or_else(|| intervention.filter(|s| s.reason() != WorkReadFailure::Unreadable))
        .or(address)
        .or(title.map(WallSignal::Title))
        .or(claims.map(WallSignal::Claims))
        .or(known.map(WallSignal::Reader));

    if useful {
        if signal.is_some() && (outcome.status == WorkStepStatus::Failed || known.is_some()) {
            outcome.status = WorkStepStatus::Succeeded;
            outcome
                .measurements
                .get_or_insert_with(Default::default)
                .outcome = Some(WorkPageOutcomeV1::Completed);
            outcome.rerun = false;
        }
        return None;
    }
    let Some(signal) = signal else {
        return intervention.filter(|_| outcome.status != WorkStepStatus::Succeeded);
    };
    let reason = known
        .into_iter()
        .chain(intervention.map(WallSignal::reason))
        .chain(Some(signal.reason()))
        .chain(address.map(WallSignal::reason))
        .chain(title.map(WallHeading::reason))
        .chain(claims)
        .find(|r| *r != WorkReadFailure::Unreadable)
        .unwrap_or(signal.reason());
    outcome.status = WorkStepStatus::Failed;
    outcome.note = Some(SKIPPED.into());
    outcome.artifacts.clear();
    outcome.intervention = None;
    outcome.redirect = None;
    outcome.rerun = false;
    outcome.helped = false;
    if !matches!(
        measured,
        Some(WorkPageOutcomeV1::NeedsSignIn | WorkPageOutcomeV1::NeedsCheck)
    ) {
        outcome
            .measurements
            .get_or_insert_with(Default::default)
            .outcome = Some(WorkPageOutcomeV1::ReadBlocked { reason });
    }
    Some(signal)
}

fn filter_claims(artifacts: &mut Vec<WorkArtifactDraft>) -> (bool, Option<WorkReadFailure>) {
    let mut claims = None;
    let mut useful = false;
    artifacts.retain_mut(|a| match &mut a.data {
        WorkArtifactDataV1::Findings { items, .. } => {
            let before = items.len();
            items.retain(|i| {
                if let Some(h) = WallHeading::classify(&i.claim) {
                    claims.get_or_insert(h.reason());
                    false
                } else {
                    true
                }
            });
            useful |= items.iter().any(|i| !i.claim.trim().is_empty());
            before == 0 || !items.is_empty()
        }
        WorkArtifactDataV1::ComparisonMatrix { subjects, .. } => {
            useful |= !subjects.is_empty();
            true
        }
        _ => {
            useful = true;
            true
        }
    });
    (useful, claims)
}

#[cfg(test)]
mod tests {
    use super::*;
    const PAGE: &str = "https://example.test/offers";
    const CONSENT: &str = "https://consent.example.test/choice";

    fn result() -> WorkBrowserOutcome {
        WorkBrowserOutcome {
            status: WorkStepStatus::Succeeded,
            usage: Some(WorkUsage::default()),
            artifacts: vec![],
            intervention: None,
            note: None,
            measurements: None,
            helped: false,
            held_back: false,
            committed: vec![],
            rerun: false,
            search: None,
            redirect: None,
        }
    }

    #[test]
    fn listing_with_observed_records_cannot_settle_on_prose_alone() {
        let mut outcome = result();
        outcome
            .artifacts
            .push(findings("Offers", &["Prices are shown"]));
        check_listing_rows(
            &PageLooks {
                poll_records: vec![0, 3],
                ..Default::default()
            },
            &mut outcome,
        );
        assert_eq!(outcome.status, WorkStepStatus::Failed);
        assert!(outcome.artifacts.is_empty());
        assert_eq!(
            outcome.measurements.unwrap().outcome,
            Some(WorkPageOutcomeV1::Refused {
                stage: WorkPageFailureStageV1::Extraction
            })
        );
    }

    fn findings(title: &str, claims: &[&str]) -> WorkArtifactDraft {
        WorkArtifactDraft {
            title: title.into(),
            output: "findings".into(),
            evidence: vec![],
            data: WorkArtifactDataV1::Findings {
                subjects: vec![],
                items: claims
                    .iter()
                    .map(|claim| WorkFinding {
                        claim: (*claim).into(),
                        subject: None,
                        evidence: vec![],
                        confidence: WorkConfidence::Supported,
                        detail: None,
                        general_knowledge: false,
                    })
                    .collect(),
            },
        }
    }

    #[test]
    fn consent_redirect_can_be_admitted_and_its_successor_can_be_read() {
        for (start, next) in [(PAGE, CONSENT), (CONSENT, PAGE)] {
            let mut out = result();
            out.status = WorkStepStatus::Failed;
            out.redirect = Some(next.into());
            assert_eq!(
                screen_page(start, true, None, PageLooks::default(), &mut out),
                None
            );
            assert_eq!(out.redirect.as_deref(), Some(next));
        }
    }

    #[test]
    fn each_empty_wall_has_a_closed_signal_and_a_specific_reason() {
        use WorkReadFailure::{Challenge, Consent, LoginRequired, Unreadable};
        let title = WallHeading::classify("Consent required!").unwrap();
        let mut titled = result();
        titled.artifacts.push(findings("Consent required!", &[]));
        let mut claimed = result();
        claimed
            .artifacts
            .push(findings("Page", &["Consent required"]));
        let mut intervention = result();
        intervention.intervention = Some(WorkInterventionV1 {
            kind: WorkInterventionKindV1::SignIn,
            origin: None,
        });
        let mut reader = result();
        reader.measurements = Some(WorkStepMeasurementsV1 {
            outcome: Some(WorkPageOutcomeV1::ReadBlocked { reason: Unreadable }),
            ..Default::default()
        });
        let wait = DeadlineSignal::Wait(WorkPageWait::Check);
        for (url, closed, mut out, signal, reason) in [
            (CONSENT, None, result(), WallSignal::AddressConsent, Consent),
            (
                "https://example.test/cdn-cgi/challenge-platform/x",
                None,
                result(),
                WallSignal::AddressChallenge,
                Challenge,
            ),
            (PAGE, None, titled, WallSignal::Title(title), Consent),
            (PAGE, None, claimed, WallSignal::Claims(Consent), Consent),
            (
                PAGE,
                None,
                intervention,
                WallSignal::Intervention(WorkInterventionKindV1::SignIn),
                LoginRequired,
            ),
            (
                PAGE,
                Some(wait),
                result(),
                WallSignal::DeadlineClosed(wait),
                Challenge,
            ),
            (
                PAGE,
                None,
                reader,
                WallSignal::Reader(Unreadable),
                Unreadable,
            ),
        ] {
            assert_eq!(
                screen_page(url, true, closed, PageLooks::default(), &mut out),
                Some(signal)
            );
            assert_eq!(out.status, WorkStepStatus::Failed);
            assert!(out.artifacts.is_empty());
            assert_eq!(
                out.measurements.unwrap().outcome,
                Some(WorkPageOutcomeV1::ReadBlocked { reason })
            );
        }
    }

    #[test]
    fn wall_titles_and_deadlines_preserve_records_and_only_remove_wall_claims() {
        let title = "Verify you are human";
        let closed = DeadlineSignal::Title(WallHeading::classify(title).unwrap());
        for records in [false, true] {
            let mut out = result();
            let mut artifact = findings(title, &["Consent required", "Fare is 40 EUR"]);
            if records {
                artifact.data = serde_json::from_value(serde_json::json!({"kind":"comparison_matrix","subjects":[{"name":"Flight"}],"criteria":[],"cells":[[]]})).unwrap();
            }
            out.artifacts.push(artifact);
            out.artifacts.push(findings(title, &["Just a moment"]));
            assert_eq!(
                screen_page(PAGE, true, Some(closed), PageLooks::default(), &mut out),
                None
            );
            assert_eq!(out.status, WorkStepStatus::Succeeded);
            assert_eq!(out.artifacts.len(), 1);
            match &out.artifacts[0].data {
                WorkArtifactDataV1::Findings { items, .. } => assert_eq!(
                    items.iter().map(|i| i.claim.as_str()).collect::<Vec<_>>(),
                    ["Fare is 40 EUR"]
                ),
                WorkArtifactDataV1::ComparisonMatrix { subjects, .. } => {
                    assert_eq!(subjects[0].name, "Flight")
                }
                _ => panic!("unexpected artifact"),
            }
        }
    }

    #[test]
    fn the_departed_consent_address_does_not_block_the_successor() {
        let look = PageLooks {
            first_nodes: Some(5),
            consent_host: false,
            ..Default::default()
        };
        let mut out = result();
        out.status = WorkStepStatus::Failed;
        assert_eq!(screen_page(CONSENT, true, None, look, &mut out), None);
        assert!(out.measurements.is_none());
    }

    #[test]
    fn closure_and_readiness_keep_the_first_signal_and_last_loading_state() {
        let page = PublicPageDeadline::default();
        let port = WorkConfirmPort::default();
        port.limit_public_page(page.clone());
        port.record_page_look(3, true, None, true);
        port.record_page_look(42, false, None, false);
        port.needs_you(Some(WorkPageWait::SignIn));
        page.close(DeadlineSignal::WaitingForHuman);
        assert_eq!(
            page.0.get().unwrap().1,
            DeadlineSignal::Wait(WorkPageWait::SignIn)
        );
        let looks = port.mailbox().looks.clone();
        assert_eq!((looks.first_nodes, looks.loading), (Some(3), Some(false)));
    }
}
