use std::collections::BTreeSet;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::time::{Duration, Instant};

use serde::Deserialize;
use zephium_core::work::{artifact::*, comparison::*, runtime::*};

const ACTIONS: usize = 30;
const TIME: Duration = Duration::from_secs(300);
const EMPTY_ALTERNATE: &str = "The alternate source also supplied no new evidence.";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Plan {
    pub fields: Vec<String>,
    #[serde(default)]
    pub candidates: Vec<String>,
    #[serde(default)]
    pub required_sites: Vec<String>,
}

pub(super) struct Task {
    dirty: bool,
    timeout: Duration,
    named_sites: Vec<String>,
    allowed_origins: Vec<String>,
    required_sites: Vec<String>,
    observed_sites: BTreeSet<String>,
    blocked: Vec<(String, WorkReadFailure)>,
    pub fields: Vec<String>,
    expected: Vec<String>,
    pub candidates: Vec<WorkCandidateV1>,
    pub comparison: bool,
    planned: bool,
    extension_from: Option<usize>,
    pub prior_objects: Vec<(String, zephium_core::work::WorkArtifactId)>,
    actions: usize,
    reserved: usize,
    cap: usize,
    pub deadline: Instant,
    discoveries: BTreeSet<u64>,
    empty_steps: usize,
    last_route: String,
    recovery_used: bool,
    pub stopped: Option<&'static str>,
    evidence: BTreeSet<(zephium_core::work::WorkArtifactId, u16)>,
}

pub(super) fn intent(args: &serde_json::Value) -> Option<WorkReadPurposeV1> {
    Some(WorkReadPurposeV1 {
        intent: args.get("intent")?.as_str()?.trim().into(),
        field: args.get("field")?.as_str()?.trim().to_lowercase(),
    })
}

impl Task {
    pub fn new(request: &str, limits: WorkExecutionLimits, comparison: bool) -> Self {
        let lower = request.to_lowercase();
        let words = lower
            .split(|c: char| !c.is_alphanumeric())
            .collect::<Vec<_>>();
        let comparison = comparison
            || words.iter().any(|w| {
                matches!(
                    *w,
                    "compare"
                        | "recommend"
                        | "choose"
                        | "versus"
                        | "vs"
                        | "best"
                        | "porównaj"
                        | "poleć"
                )
            });
        let fields = [
            "price",
            "capacity",
            "interface",
            "rating",
            "picture",
            "vram",
            "bandwidth",
        ]
        .into_iter()
        .filter(|f| lower.contains(f))
        .map(str::to_owned)
        .collect();
        let mut named_sites = crate::work_sites::named_services(request);
        named_sites.retain(|s| zephium_core::work::artifact::public_host(s));
        named_sites.truncate(8);
        let timeout = TIME.min(Duration::from_secs(limits.timeout_seconds.into()));
        let mut allowed_origins = Vec::new();
        for token in request.split_whitespace() {
            if let Ok(url) = url::Url::parse(
                token.trim_matches(|c| matches!(c, '(' | ')' | '<' | '>' | ',' | '"')),
            ) {
                if url.scheme() == "https" && url.username().is_empty() && url.password().is_none()
                {
                    let origin = url.origin().ascii_serialization();
                    if !allowed_origins.contains(&origin)
                        && origin.len() <= 300
                        && allowed_origins.len() < 8
                    {
                        allowed_origins.push(origin);
                    }
                }
            }
        }
        for site in &named_sites {
            let origin = format!("https://{site}");
            if allowed_origins.len() < 8 && !allowed_origins.contains(&origin) {
                allowed_origins.push(origin);
            }
        }
        let required_sites = named_sites
            .iter()
            .filter(|site| {
                let name = site.split('.').next().unwrap_or(site);
                ["on ", "from ", "at ", "na "]
                    .iter()
                    .any(|prefix| lower.contains(&format!("{prefix}{name}")))
            })
            .cloned()
            .collect();
        Self {
            dirty: true,
            timeout,
            named_sites,
            allowed_origins,
            required_sites,
            observed_sites: BTreeSet::new(),
            blocked: vec![],
            fields,
            expected: vec![],
            candidates: vec![],
            comparison,
            planned: false,
            extension_from: None,
            prior_objects: Vec::new(),
            actions: 0,
            reserved: 0,
            cap: ACTIONS.min(limits.operations as usize),
            deadline: Instant::now() + timeout,
            discoveries: BTreeSet::new(),
            empty_steps: 0,
            last_route: String::new(),
            recovery_used: false,
            stopped: None,
            evidence: BTreeSet::new(),
        }
    }

    pub fn plan(&mut self, plan: Plan) -> Result<(), String> {
        if self.planned || !self.candidates.is_empty() {
            return Err("The comparison criteria are already recorded.".into());
        }
        let mut fields = self.fields.clone();
        if plan.fields.is_empty()
            || plan.fields.len() > 8
            || plan.candidates.len() > 8
            || plan.required_sites.len() > 8
        {
            return Err(
                "Give one to eight required fields and up to eight named candidates or sites."
                    .into(),
            );
        }
        for f in plan.fields {
            let field = f.trim().to_lowercase();
            if !line(&field, zephium_core::work::objects::limit::COLUMN_LABEL) {
                return Err("Use a field name of 24 characters or fewer.".into());
            }
            if !fields.contains(&field) {
                fields.push(field);
            }
        }
        if fields.len() > 8
            || plan.candidates.iter().enumerate().any(|(i, c)| {
                !line(c, 72)
                    || plan.candidates[..i]
                        .iter()
                        .any(|n| n.eq_ignore_ascii_case(c))
            })
            || plan
                .required_sites
                .iter()
                .any(|site| !self.named_sites.contains(site))
        {
            return Err(
                "Keep fields and candidates distinct. A required site must come from the request."
                    .into(),
            );
        }
        self.fields = fields;
        self.expected = plan.candidates;
        for site in plan.required_sites {
            if !self.required_sites.contains(&site) {
                self.required_sites.push(site);
            }
        }
        self.planned = true;
        self.dirty = true;
        self.comparison = true;
        Ok(())
    }

    pub fn extend(
        &mut self,
        prior: &WorkComparisonV1,
        objects: Vec<(String, zephium_core::work::WorkArtifactId)>,
    ) {
        self.fields.clone_from(&prior.required);
        self.candidates.clone_from(&prior.candidates);
        self.extension_from = Some(self.candidates.len());
        self.prior_objects = objects;
        self.comparison = true;
        self.dirty = true;
        self.planned = true;
    }

    pub fn reserve_page(&mut self) -> Option<crate::work_agent::WorkResearchPageBudget> {
        if !self.comparison {
            return None;
        }
        let actions = self.cap.saturating_sub(self.actions + self.reserved).min(8);
        self.reserved += actions;
        Some(crate::work_agent::WorkResearchPageBudget {
            actions: actions as u8,
            deadline: self.deadline,
        })
    }

    pub fn settle_page(
        &mut self,
        budget: crate::work_agent::WorkResearchPageBudget,
        observed: Option<u16>,
    ) {
        self.reserved -= usize::from(budget.actions);
        self.actions += usize::from(
            observed
                .unwrap_or(u16::from(budget.actions))
                .min(u16::from(budget.actions)),
        );
    }

    pub fn timed_out(&self) -> bool {
        self.comparison && Instant::now() >= self.deadline
    }

    pub fn take_snapshot(&mut self) -> Option<WorkResearchTaskV1> {
        std::mem::take(&mut self.dirty).then(|| WorkResearchTaskV1 {
            fields: self.fields.clone(),
            candidates: self.expected.clone(),
            named_sites: self.named_sites.clone(),
            allowed_origins: self.allowed_origins.clone(),
            required_sites: self.required_sites.clone(),
            action_limit: self.cap as u8,
            timeout_seconds: self.timeout.as_secs() as u16,
        })
    }

    pub fn language(&self) -> String {
        format!("Required fields: {}. Named candidates: {}. Required sites: {}. Remaining research visits: {}.", self.fields.join(", "),self.expected.join(", "),self.required_sites.join(", "),self.cap.saturating_sub(self.actions))
    }

    pub fn step_purpose(&self, kind: &WorkStepKindV1) -> Option<WorkReadPurposeV1> {
        if !self.comparison {
            return None;
        }
        let field = self
            .fields
            .iter()
            .find(|f| self.has_gap(f))
            .map(String::as_str);
        let (intent, criterion) = match kind {
            WorkStepKindV1::Turn => match field {
                Some(field) => (format!("Reviewing what is known about {field}"), field),
                None if self.fields.is_empty() => ("Planning the comparison".into(), "criteria"),
                None => (
                    "Reviewing the evidence for the recommendation".into(),
                    "recommendation",
                ),
            },
            WorkStepKindV1::Publish => (
                "Presenting the verified comparison".into(),
                "recommendation",
            ),
            WorkStepKindV1::Finish {
                answered: false, ..
            } => (
                "Summarizing the remaining details".into(),
                field.unwrap_or("criteria"),
            ),
            WorkStepKindV1::Finish { .. } => {
                ("Completing the recommendation".into(), "recommendation")
            }
            _ => return None,
        };
        Some(WorkReadPurposeV1 {
            intent,
            field: criterion.to_owned(),
        })
    }

    fn has_gap(&self, field: &str) -> bool {
        if self.required_sites.iter().any(|site| site == field) {
            return !self.observed_sites.contains(field);
        }
        if !self.fields.iter().any(|f| f == field) {
            return false;
        }
        self.candidates.is_empty()
            || self.extension_from == Some(self.candidates.len())
            || self.expected.iter().any(|n| {
                !self
                    .candidates
                    .iter()
                    .any(|c| c.name.eq_ignore_ascii_case(n))
            })
            || self.candidates.iter().any(|c| {
                !c.values
                    .iter()
                    .any(|v| v.field == field && super::comparison::verified_field(v))
            })
    }

    pub fn admit(
        &mut self,
        purpose: Option<&WorkReadPurposeV1>,
        kind: &WorkStepKindV1,
        native_shortlist: bool,
    ) -> Result<WorkReadPurposeV1, String> {
        let route = match kind {
            WorkStepKindV1::Read { url, .. } => crate::work_sites::site_of(url).unwrap_or_default(),
            WorkStepKindV1::Discover { .. } | WorkStepKindV1::Search { .. } => {
                "public search".into()
            }
            _ => return Err("This is not a research visit.".into()),
        };
        let shortlist = !self.candidates.is_empty() || native_shortlist;
        let fallback = || WorkReadPurposeV1 {
            intent: self.fields.first().map_or_else(
                || match kind {
                    WorkStepKindV1::Read { .. } => {
                        format!("Reading {route} for the requested details")
                    }
                    _ => "Finding public sources for the request".into(),
                },
                |field| format!("Checking {field} for the requested options"),
            ),
            field: self
                .fields
                .first()
                .cloned()
                .unwrap_or_else(|| "request".into()),
        };
        let purpose = match purpose {
            Some(p)
                if p.valid()
                    && !zephium_agentic::contains_recognized_secret(&p.intent)
                    && !zephium_agentic::contains_recognized_secret(&p.field) =>
            {
                p.clone()
            }
            Some(_) => return Err("Give a single-line intent and a short field.".into()),
            None if shortlist || (self.planned && self.actions > 0) => {
                return Err("Name the missing field and the intent before another visit.".into())
            }
            None => fallback(),
        };
        if self.comparison && shortlist && !self.has_gap(&purpose.field) {
            return Err(format!(
                "{} is not an open field. Finish with the evidence already collected.",
                purpose.field
            ));
        }
        if self.actions >= self.cap || Instant::now() >= self.deadline {
            self.stopped = Some("The research budget was spent.");
        }
        if let Some(reason) = self.stopped {
            return Err(reason.into());
        }
        if self.actions + self.reserved >= self.cap {
            return Err("The remaining actions are in use by another page.".into());
        }
        if self.empty_steps >= 2 {
            if self.recovery_used || self.last_route == route {
                return Err("Try one different source or finish with the missing evidence.".into());
            }
            self.recovery_used = true;
        }
        self.last_route = route;
        self.actions += 1;
        Ok(purpose)
    }

    pub fn settled<'a>(
        &mut self,
        site: Option<String>,
        outcome: Option<WorkPageOutcomeV1>,
        links: impl Iterator<Item = WorkEvidenceLink>,
        results: impl Iterator<Item = &'a str>,
    ) {
        let mut gained = false;
        if self.candidates.is_empty() {
            for url in results.take(32) {
                if self.discoveries.len() < 128 {
                    let mut hash = DefaultHasher::new();
                    url.hash(&mut hash);
                    gained |= self.discoveries.insert(hash.finish());
                }
            }
        }
        for link in links.take(64) {
            if self.evidence.len() < 256 {
                let fresh = self.evidence.insert((link.extraction_id, link.source_id));
                // After a shortlist, record_candidate credits newly verified fields.
                gained |= fresh && self.candidates.is_empty();
            }
        }
        if let Some(site) = site {
            let blocked = match outcome {
                Some(WorkPageOutcomeV1::ReadBlocked { reason }) => Some(reason),
                Some(WorkPageOutcomeV1::NeedsCheck) => Some(WorkReadFailure::Challenge),
                Some(WorkPageOutcomeV1::NeedsSignIn) => Some(WorkReadFailure::LoginRequired),
                _ => None,
            };
            if let Some(reason) = blocked {
                if self.required_sites.contains(&site)
                    && !self.blocked.iter().any(|(s, _)| s == &site)
                {
                    self.blocked.push((site, reason));
                }
            } else if gained && self.observed_sites.contains(&site) {
                self.blocked.retain(|(s, _)| s != &site);
            }
        }
        if gained {
            self.empty_steps = 0;
            self.recovery_used = false;
        } else {
            self.empty_steps += 1;
            if self.recovery_used {
                self.stopped = Some(EMPTY_ALTERNATE);
            }
        }
    }

    pub fn continuation(&self) -> Option<WorkContinuationV1> {
        self.blocked
            .first()
            .map(|(site, reason)| WorkContinuationV1::OpenSite {
                site: site.clone(),
                reason: *reason,
            })
    }

    pub fn missing(&self) -> Vec<String> {
        let mut gaps = Vec::new();
        for f in &self.fields {
            if self.has_gap(f) {
                gaps.push(f.clone());
            }
        }
        if self.extension_from == Some(self.candidates.len()) {
            gaps.push("the additional candidate".into());
        }
        for name in &self.expected {
            if !self
                .candidates
                .iter()
                .any(|c| c.name.eq_ignore_ascii_case(name))
            {
                gaps.push(name.clone());
            }
        }
        for site in &self.required_sites {
            if !self.observed_sites.contains(site) {
                gaps.push(format!("offers on {site}"));
            }
        }
        if self.candidates.is_empty() && gaps.is_empty() {
            gaps.push("a verified candidate".into());
        }
        gaps
    }

    pub fn add(&mut self, mut candidate: WorkCandidateV1) -> Result<String, String> {
        candidate.values.retain(|v| self.fields.contains(&v.field));
        let site = crate::work_sites::site_of(&candidate.url);
        let mut rows = self.candidates.clone();
        let id = if let Some(row) = rows
            .iter_mut()
            .find(|r| r.name.eq_ignore_ascii_case(&candidate.name) && r.url == candidate.url)
        {
            for value in candidate.values {
                if let Some(prior) = row.values.iter_mut().find(|v| v.field == value.field) {
                    if super::comparison::refines(prior, &value) {
                        *prior = value;
                    } else if prior.value != value.value {
                        return Err(format!(
                            "Conflicting {} for {}. Verify the variant and page.",
                            value.field, row.name
                        ));
                    }
                } else {
                    row.values.push(value);
                }
            }
            row.id.clone()
        } else {
            candidate.id = format!("c{}", rows.len() + 1);
            let id = candidate.id.clone();
            rows.push(candidate);
            id
        };
        WorkComparisonV1 {
            required: self.fields.clone(),
            candidates: rows.clone(),
            recommended: Some(id.clone()),
        }
        .validate()
        .map_err(|_| "Invalid candidate, field, source or duplicate identity.".to_owned())?;
        if let Some(site) = site.filter(|site| self.required_sites.contains(site)) {
            self.blocked.retain(|(s, _)| s != &site);
            self.observed_sites.insert(site);
        }
        if rows != self.candidates {
            if self.stopped == Some(EMPTY_ALTERNATE) {
                self.stopped = None;
            }
            self.empty_steps = 0;
            self.recovery_used = false;
        }
        self.candidates = rows;
        Ok(id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn task(cap: u32) -> Task {
        Task::new(
            "Compare storage on Allegro",
            WorkExecutionLimits {
                operations: cap,
                model_tokens: 1000,
                cost_micro_usd: 1,
                timeout_seconds: 600,
                max_workers: 1,
            },
            true,
        )
    }
    fn read(site: &str) -> WorkStepKindV1 {
        WorkStepKindV1::Read {
            url: format!("https://{site}/drive"),
            collection: None,
            goal: None,
            verbatim: None,
        }
    }

    #[test]
    fn two_empty_visits_allow_one_different_route_then_stop() {
        let mut t = task(90);
        for _ in 0..2 {
            t.admit(None, &read("samsung.com"), false).unwrap();
            t.settled(None, None, std::iter::empty(), std::iter::empty());
        }
        assert!(t.admit(None, &read("samsung.com"), false).is_err());
        t.admit(None, &read("crucial.com"), false).unwrap();
        assert!(t.admit(None, &read("sandisk.com"), false).is_err());
        t.settled(None, None, std::iter::empty(), std::iter::empty());
        assert!(t.stopped.unwrap().contains("alternate"));
        assert!(t.admit(None, &read("apple.com"), false).is_err());
        assert_eq!(t.actions, 3);
    }

    #[test]
    fn budget_criteria_and_required_hosts_come_from_the_request_and_grant() {
        let mut t = task(2);
        let scope = t.take_snapshot().unwrap();
        assert!(scope.valid());
        assert_eq!((scope.action_limit, scope.timeout_seconds), (2, 300));
        assert_eq!(scope.required_sites, ["allegro.pl"]);
        assert!(t
            .plan(Plan {
                fields: vec!["price".into()],
                candidates: vec![],
                required_sites: vec!["shop.invalid".into()]
            })
            .is_err());
        for _ in 0..2 {
            t.admit(None, &read("samsung.com"), false).unwrap();
        }
        assert!(t.admit(None, &read("apple.com"), false).is_err());
        let mut expired = task(30);
        expired.deadline = Instant::now();
        assert!(expired.admit(None, &read("allegro.pl"), false).is_err());
    }
    #[test]
    fn concurrent_pages_share_one_native_action_allowance() {
        let mut task = task(12);
        task.admit(None, &read("samsung.com"), false).unwrap();
        task.admit(None, &read("crucial.com"), false).unwrap();
        let first = task.reserve_page().unwrap();
        let second = task.reserve_page().unwrap();
        assert_eq!((first.actions, second.actions), (8, 2));
        assert!(task.admit(None, &read("apple.com"), false).is_err());
        task.settle_page(first, Some(2));
        task.admit(None, &read("apple.com"), false).unwrap();
        task.settle_page(second, None);
        assert_eq!(task.actions, 7);
    }
}
