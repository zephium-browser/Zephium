use std::collections::BTreeSet;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::time::{Duration, Instant};

use serde::Deserialize;
use zephium_core::work::{artifact::*, comparison::*, runtime::*};

const ACTIONS: usize = 30;
const TIME: Duration = Duration::from_secs(300);
use super::lead::Stall;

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
    pub(super) expected: Vec<String>,
    pub(super) pending_reads: Vec<WorkEvidenceLink>,
    pub(super) excerpts: Vec<WorkEvidencePreviewV1>,
    pub candidates: Vec<WorkCandidateV1>,
    pub additional_sources: Vec<WorkEvidenceLink>,
    pub comparison: bool,
    /// The run loaded a skill of another kind or started parts: the
    /// comparison stop never ends it.
    working: bool,
    /// A skill other than comparing is loaded: its result is the work's.
    pub(super) skilled: bool,
    pub(super) shape: Shape,
    planned: bool,
    extension_from: Option<usize>,
    /// The comparison yielded to a part's rows and the lead has not been told yet.
    yielded: bool,
    /// The request, folded: the criteria a pick's facts may name.
    pub(super) asked: String,
    pub prior_objects: Vec<(String, zephium_core::work::WorkArtifactId)>,
    actions: usize,
    reserved: usize,
    cap: usize,
    pub deadline: Instant,
    discoveries: BTreeSet<u64>,
    empty_steps: usize,
    last_route: String,
    recovery_used: bool,
    stopped: Option<Stall>,
    evidence: BTreeSet<(zephium_core::work::WorkArtifactId, u16)>,
}

/// What the request asks for: a choice between options, or what changed or
/// differs between named things, with those things as written.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Shape {
    pub choice: bool,
    pub difference: bool,
    pub subjects: Vec<String>,
    pub directed: bool,
}

impl Shape {
    pub fn of(request: &str) -> Self {
        let text = request.replace(['\u{2019}', '\u{2018}'], "'");
        let lower = text.to_lowercase();
        let words = lower
            .split(|c: char| !c.is_alphanumeric())
            .collect::<Vec<_>>();
        let choice = words.iter().any(|w| {
            matches!(
                *w,
                "recommend"
                    | "choose"
                    | "best"
                    | "pick"
                    | "buy"
                    | "should"
                    | "which"
                    | "better"
                    | "cheapest"
                    | "worth"
                    | "poleć"
                    | "wybierz"
            )
        });
        let asks = [
            "what changed",
            "what has changed",
            "what's changed",
            "what is new",
            "what's new",
            "what is different",
            "what's different",
            "what differs",
            "changes in",
            "changes between",
            "changed in",
            "changed between",
            "changed since",
            "new in",
        ]
        .iter()
        .any(|p| lower.contains(p))
            || words
                .iter()
                .any(|w| matches!(*w, "differ" | "differs" | "difference" | "differences"));
        let difference = asks && !choice;
        let mut subjects = Vec::new();
        let mut directed = false;
        if difference {
            let start = [" between ", " in ", " since "]
                .iter()
                .filter_map(|m| lower.find(m).map(|at| (at + m.len(), *m != " between ")))
                .min();
            if let Some((mut at, toward)) = start {
                directed = toward;
                let ends = [
                    " compared with ",
                    " compared to ",
                    " versus ",
                    " vs. ",
                    " vs ",
                    " and ",
                    " from ",
                    " over ",
                    ", ",
                    "?",
                    ". ",
                ];
                while subjects.len() < 2 && at < lower.len() {
                    let (end, next) = ends
                        .iter()
                        .filter_map(|e| lower[at..].find(e).map(|i| (at + i, at + i + e.len())))
                        .min()
                        .unwrap_or((lower.len(), lower.len()));
                    let subject = text.get(at..end).unwrap_or_default();
                    let subject = subject.trim().trim_end_matches('.').trim();
                    if !subject.is_empty() && line(subject, 72) {
                        subjects.push(subject.to_owned());
                    }
                    if !matches!(
                        &lower[end..next],
                        " compared with "
                            | " compared to "
                            | " versus "
                            | " vs. "
                            | " vs "
                            | " and "
                    ) {
                        break;
                    }
                    at = next;
                }
            }
        }
        Self {
            choice,
            difference,
            subjects,
            directed,
        }
    }

    /// A work name from the request's own subjects.
    pub fn title(&self) -> Option<String> {
        let title = match self.subjects.as_slice() {
            [a, b, ..] => format!("{a} vs {b}"),
            [a] => format!("{a} changes"),
            [] => return None,
        };
        zephium_core::work::runtime::validate_work_title(&title)
            .is_ok()
            .then_some(title)
    }
}

pub(super) fn intent(args: &serde_json::Value) -> Option<WorkReadPurposeV1> {
    Some(WorkReadPurposeV1 {
        intent: args.get("intent")?.as_str()?.trim().into(),
        field: super::comparison::field_label(args.get("field")?.as_str()?),
    })
}

/// What a comparison tool answers once another skill leads the work.
pub(super) const NOT_A_COMPARISON: &str = "This work is not a page comparison: present what its parts bring back as picks, chosen by their r keys, and finish with the work's own result.";
/// What the lead reads when its parts' rows take over from a planned comparison.
pub(super) const RECORDS_LEAD: &str = "The parts brought back records and placed them as picks. They are the result: revise each part's picks with data.records to mark the one you would choose as recommended with one reason, create picks from r keys only for records no part placed, then finish. Do not record candidates.";

impl Task {
    pub fn new(request: &str, limits: WorkExecutionLimits, comparison: bool) -> Self {
        let lower = request.to_lowercase();
        let words = lower
            .split(|c: char| !c.is_alphanumeric())
            .collect::<Vec<_>>();
        let mut shape = Shape::of(request);
        shape.choice |= comparison;
        let comparison = comparison
            || !shape.difference
                && words.iter().any(|w| {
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
        let grant_time = Duration::from_secs(limits.timeout_seconds.into());
        let finish_reserve = Duration::from_secs(5).min(grant_time / 2);
        let deadline = Instant::now() + TIME.min(grant_time - finish_reserve);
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
            pending_reads: vec![],
            excerpts: vec![],
            candidates: vec![],
            additional_sources: vec![],
            comparison,
            shape,
            planned: false,
            working: false,
            skilled: false,
            extension_from: None,
            yielded: false,
            asked: lower.clone(),
            prior_objects: Vec::new(),
            actions: 0,
            reserved: 0,
            cap: ACTIONS.min(limits.operations as usize),
            deadline,
            discoveries: BTreeSet::new(),
            empty_steps: 0,
            last_route: String::new(),
            recovery_used: false,
            stopped: None,
            evidence: BTreeSet::new(),
        }
    }

    /// A request answered in prose: what changed or differs, or a plain
    /// question that asks for no choice, no comparison and no collection.
    pub fn answers_in_prose(&self, request: &str) -> bool {
        if self.shape.difference {
            return true;
        }
        let lower = request.trim().to_lowercase();
        let question = lower.ends_with('?')
            || [
                "what ", "how ", "why ", "when ", "who ", "where ", "is ", "are ", "does ", "do ",
                "can ",
            ]
            .iter()
            .any(|w| lower.starts_with(w));
        // Several things named side by side ask for each one's value.
        let several = lower.contains(", ") || lower.contains(" and ");
        let collection = lower.split(|c: char| !c.is_alphanumeric()).any(|w| {
            matches!(
                w,
                "list" | "all" | "every" | "top" | "options" | "alternatives" | "table"
            )
        });
        question
            && !several
            && !collection
            && !self.shape.choice
            && !self.comparison
            && self.fields.is_empty()
    }

    pub fn plan(&mut self, plan: Plan) -> Result<(), String> {
        if self.skilled {
            return Err(NOT_A_COMPARISON.into());
        }
        if self.planned || !self.candidates.is_empty() {
            return Err("The comparison criteria are already recorded.".into());
        }
        if self.shape.difference {
            return Err("This request asks what changed or differs, not which option to choose. Read the pages and finish with the cited differences.".into());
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
            let field = super::comparison::field_label(&f);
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
        {
            return Err("Keep fields and candidates distinct.".into());
        }
        self.fields = fields;
        self.expected = plan.candidates;
        // Only a site the request names is required; another the lead guessed
        // ("amazon.pl" for "amazon") stays a place it may read.
        for site in plan.required_sites {
            if self.named_sites.contains(&site) && !self.required_sites.contains(&site) {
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

    /// A part started, or a skill other than comparing loaded: the work is
    /// not a comparison of pages, and an unplanned one stops being one.
    pub fn working(&mut self, skill: bool) {
        self.working = true;
        if skill && !self.planned {
            self.comparison = false;
            self.skilled = true;
        }
    }

    /// A part brought back native rows: the rows are the result, chosen as
    /// picks, and the page comparison ends with whatever it recorded.
    pub fn yield_to_records(&mut self) -> bool {
        if !self.comparison || self.extension_from.is_some() {
            return false;
        }
        self.comparison = false;
        self.skilled = true;
        self.candidates.clear();
        self.yielded = true;
        true
    }

    /// Whether the lead is still to read that the parts' rows took over.
    pub fn take_yield(&mut self) -> bool {
        std::mem::take(&mut self.yielded)
    }

    pub fn research_stop(&self) -> Option<Stall> {
        if !self.comparison || self.working {
            return None;
        }
        if Instant::now() >= self.deadline {
            Some(Stall::Deadline)
        } else {
            self.stopped
        }
    }

    pub fn named_sites(&self) -> &[String] {
        &self.named_sites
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
            WorkStepKindV1::Publish => ("Presenting the comparison".into(), "recommendation"),
            WorkStepKindV1::Finish {
                answered: false, ..
            } => (
                "Summarizing the remaining details".into(),
                field.unwrap_or("criteria"),
            ),
            WorkStepKindV1::Finish { .. } => ("Finishing the comparison".into(), "comparison"),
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
            self.stopped = Some(Stall::Budget);
        }
        if self.stopped.is_some() {
            return Err("Finish with the evidence already collected.".into());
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
        if self.candidates.is_empty() && (!self.comparison || self.discoveries.is_empty()) {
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
                if self.comparison {
                    if fresh && site.is_some() {
                        self.pending_reads.push(link);
                    }
                } else {
                    gained |= fresh && self.candidates.is_empty();
                }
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
                self.stopped = Some(Stall::NoProgress);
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

    pub fn scope_covered(&self) -> bool {
        self.required_sites
            .iter()
            .all(|site| self.observed_sites.contains(site))
            && self.extension_from != Some(self.candidates.len())
    }

    pub fn missing(&self) -> Vec<String> {
        let mut gaps = Vec::new();
        for f in &self.fields {
            if !self.has_gap(f) {
                continue;
            }
            let label = super::comparison::field_label(f);
            let mut gap = label.clone();
            if label == "price"
                && !self.candidates.is_empty()
                && self
                    .candidates
                    .iter()
                    .all(|c| c.values.iter().any(|v| &v.field == f))
                && self
                    .candidates
                    .iter()
                    .flat_map(|c| &c.values)
                    .filter(|v| &v.field == f && !super::comparison::verified_field(v))
                    .any(|v| super::comparison::currency_missing(&v.value))
            {
                gap = "the currency of the listed price".into();
            }
            if !gaps.contains(&gap) {
                gaps.push(gap);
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
            gaps.push("an option that meets the request".into());
        }
        gaps
    }

    pub fn observe(&mut self, candidate: WorkCandidateV1) {
        let _ = self.merge(candidate, true);
    }

    pub fn add(&mut self, candidate: WorkCandidateV1) -> Result<String, String> {
        self.merge(candidate, false)
    }

    fn merge(&mut self, mut candidate: WorkCandidateV1, observed: bool) -> Result<String, String> {
        let mut extra = Vec::new();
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
                    } else if observed && prior.value != value.value {
                        let listed = prior
                            .value
                            .strip_prefix("Listed values: ")
                            .unwrap_or(&prior.value);
                        if !listed.split(" / ").any(|v| v == value.value)
                            && !super::comparison::refines(&value, prior)
                        {
                            let both = format!("Listed values: {listed} / {}", value.value);
                            prior.value = super::call::clip(&both, 118);
                            extra.push(value.source);
                        }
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
            recommended: None,
        }
        .validate()
        .map_err(|_| "Invalid candidate, field, source or duplicate identity.".to_owned())?;
        if let Some(site) = site.filter(|site| self.required_sites.contains(site)) {
            self.blocked.retain(|(s, _)| s != &site);
            self.observed_sites.insert(site);
        }
        if rows != self.candidates {
            if self.stopped == Some(Stall::NoProgress) {
                self.stopped = None;
            }
            self.empty_steps = 0;
            self.recovery_used = false;
            for link in extra {
                if self.additional_sources.len() < MAX_ARTIFACT_EVIDENCE
                    && !self.additional_sources.contains(&link)
                {
                    self.additional_sources.push(link);
                }
            }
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
        assert_eq!(t.research_stop(), Some(Stall::NoProgress));
        assert!(t.admit(None, &read("apple.com"), false).is_err());
        assert_eq!(t.actions, 3);
    }

    #[test]
    fn new_page_citations_do_not_extend_a_comparison_without_new_facts() {
        let mut t = task(30);
        for (index, site) in ["samsung.com", "samsung.com", "crucial.com"]
            .into_iter()
            .enumerate()
        {
            t.admit(None, &read(site), false).unwrap();
            let link = WorkEvidenceLink {
                extraction_id: zephium_core::work::WorkArtifactId::from(1 + index as u128),
                source_id: 1,
            };
            t.settled(
                Some(site.into()),
                Some(WorkPageOutcomeV1::Completed),
                std::iter::once(link),
                std::iter::empty(),
            );
        }
        assert_eq!(t.research_stop(), Some(Stall::NoProgress));
        assert_eq!(t.pending_reads.len(), 3);
    }

    #[test]
    fn budget_criteria_and_required_hosts_come_from_the_request_and_grant() {
        let mut t = task(2);
        let scope = t.take_snapshot().unwrap();
        assert!(scope.valid());
        assert_eq!((scope.action_limit, scope.timeout_seconds), (2, 300));
        assert_eq!(scope.required_sites, ["allegro.pl"]);
        let mut planned = task(2);
        planned
            .plan(Plan {
                fields: vec!["price".into()],
                candidates: vec![],
                required_sites: vec!["shop.invalid".into()],
            })
            .unwrap();
        assert_eq!(
            planned.required_sites,
            ["allegro.pl"],
            "never a site the request lacks"
        );
        for _ in 0..2 {
            t.admit(None, &read("samsung.com"), false).unwrap();
        }
        assert!(t.admit(None, &read("apple.com"), false).is_err());
        let mut expired = task(30);
        expired.deadline = Instant::now();
        assert!(expired.admit(None, &read("allegro.pl"), false).is_err());
    }
    #[test]
    fn a_question_about_changes_is_not_a_choice_and_names_its_subjects() {
        let shape = Shape::of("What changed in Python 3.14 compared with 3.13, in short?");
        assert!(shape.difference && !shape.choice && shape.directed);
        assert_eq!(shape.subjects, ["Python 3.14", "3.13"]);
        assert_eq!(shape.title().as_deref(), Some("Python 3.14 vs 3.13"));
        let shape = Shape::of("What\u{2019}s new in Rust 1.80?");
        assert!(shape.difference);
        assert_eq!(shape.title().as_deref(), Some("Rust 1.80 changes"));
        let shape = Shape::of("What are the differences between Raycast and Alfred?");
        assert!(shape.difference && !shape.directed);
        assert_eq!(shape.subjects, ["Raycast", "Alfred"]);
        for choice in [
            "Compare Raycast and Alfred by price, extensions and offline support",
            "What changed in the RTX 5090 and which should I buy?",
            "Recommend a 500 GB SSD on Allegro with a price",
        ] {
            let shape = Shape::of(choice);
            assert!(!shape.difference, "{choice}");
            assert!(shape.subjects.is_empty());
        }
        assert!(Shape::of("Recommend a laptop").choice);
        assert!(!Shape::of("Compare the supported configurations").choice);
    }

    #[test]
    fn a_question_about_changes_refuses_comparison_criteria() {
        let limits = WorkExecutionLimits {
            operations: 30,
            model_tokens: 1000,
            cost_micro_usd: 1,
            timeout_seconds: 600,
            max_workers: 1,
        };
        let mut t = Task::new("Compare Python 3.13 and 3.14: what changed?", limits, false);
        assert!(!t.comparison);
        let refused = t
            .plan(Plan {
                fields: vec!["language".into()],
                candidates: vec!["Python 3.14".into(), "Python 3.13".into()],
                required_sites: vec![],
            })
            .unwrap_err();
        assert!(refused.contains("not which option to choose"), "{refused}");
        assert!(!t.comparison && t.fields.is_empty() && t.expected.is_empty());
        let mut chosen = Task::new("Compare Raycast and Alfred", limits, false);
        assert!(chosen.comparison && !chosen.shape.choice);
        chosen
            .plan(Plan {
                fields: vec!["price".into()],
                candidates: vec!["Raycast".into(), "Alfred".into()],
                required_sites: vec![],
            })
            .unwrap();
        assert!(
            Task::new("Compare Raycast and Alfred", limits, true)
                .shape
                .choice
        );
    }

    #[test]
    fn a_loaded_skill_keeps_its_work_from_becoming_a_comparison() {
        let limits = WorkExecutionLimits {
            operations: 30,
            model_tokens: 1000,
            cost_micro_usd: 1,
            timeout_seconds: 600,
            max_workers: 1,
        };
        let mut trip = Task::new("Plan my whole trip from Dublin to Lisbon", limits, false);
        trip.working(true);
        let refused = trip
            .plan(Plan {
                fields: vec!["price".into()],
                candidates: vec!["Flights".into(), "Stays".into()],
                required_sites: vec![],
            })
            .unwrap_err();
        assert_eq!(refused, NOT_A_COMPARISON);
        assert!(!trip.comparison && trip.fields.is_empty());
        assert_eq!(trip.research_stop(), None);
    }

    #[test]
    fn rows_from_a_part_take_over_from_a_planned_comparison() {
        let limits = WorkExecutionLimits {
            operations: 30,
            model_tokens: 1000,
            cost_micro_usd: 1,
            timeout_seconds: 600,
            max_workers: 1,
        };
        let plan = || Plan {
            fields: vec!["price".into()],
            candidates: vec![],
            required_sites: vec![],
        };
        let mut flights = Task::new("Find flights from Dublin to Lisbon", limits, false);
        flights.plan(plan()).unwrap();
        assert!(flights.comparison);
        flights.candidates.push(WorkCandidateV1 {
            id: "c1".into(),
            name: "Wizz Air".into(),
            url: "https://wizzair.com/".into(),
            source: WorkEvidenceLink {
                extraction_id: zephium_core::work::WorkArtifactId::from(1),
                source_id: 1,
            },
            values: vec![],
        });
        assert!(flights.yield_to_records());
        assert!(!flights.comparison && !flights.yield_to_records());
        assert!(flights.candidates.is_empty());
        assert!(flights.take_yield() && !flights.take_yield());
        assert_eq!(flights.plan(plan()).unwrap_err(), NOT_A_COMPARISON);
        assert_eq!(flights.research_stop(), None);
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
