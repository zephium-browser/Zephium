//! Bounded mechanical loading of an already observed collection.

use super::*;
use std::collections::{BTreeMap, BTreeSet};

const MAX_LOADING_STEPS: usize = 6;
const MAX_LOADING_MILLIS: u64 = 8_000;

const RECORD_WAIT_LIMIT: Duration = Duration::from_secs(25);
pub(super) const RECORD_POLL_MIN: Duration = Duration::from_millis(250);
pub(super) const RECORD_POLL_MAX: Duration = Duration::from_secs(1);

pub(super) struct RecordWait {
    pub(super) expected: bool,
    remaining: Duration,
    deadline: Option<Instant>,
    last_sample: Option<SemanticObservationId>,
    settled_empty: Option<SemanticObservationId>,
}

impl Default for RecordWait {
    fn default() -> Self {
        Self {
            expected: false,
            remaining: RECORD_WAIT_LIMIT,
            deadline: None,
            last_sample: None,
            settled_empty: None,
        }
    }
}

impl RecordWait {
    fn needed(&self, look: &SemanticObservation, records: u16) -> bool {
        !self.remaining.is_zero()
            && self.settled_empty != Some(look.request().id())
            && (self.expected
                || (records == 0
                    && (has_dominant_loading_placeholders(look)
                        || announces_loading(look)
                        || unrendered(look))))
    }
}

// Readiness is evidence that a row can be read. The mapper still has to
// cite the actual values for each required field.
#[derive(Clone, Copy, Default)]
struct RowEvidence {
    text: bool,
    number: bool,
    link: bool,
    image: bool,
    heading: bool,
    money: bool,
    money_fields: u64,
    cell: bool,
    pieces: u16,
    clocks: u8,
}

impl RowEvidence {
    fn add(&mut self, other: Self) {
        self.text |= other.text;
        self.number |= other.number;
        self.link |= other.link;
        self.image |= other.image;
        self.heading |= other.heading;
        self.money |= other.money;
        self.money_fields |= other.money_fields;
        self.cell |= other.cell;
        self.pieces = self.pieces.saturating_add(other.pieces);
        self.clocks = self.clocks.saturating_add(other.clocks);
    }

    fn fits(self, fields: &[SemanticExtractionFieldSchema]) -> bool {
        const { assert!(MAX_SEMANTIC_EXTRACTION_FIELDS <= u64::BITS as usize) };
        (self.text || self.link || self.image)
            && fields
                .iter()
                .enumerate()
                .filter(|(_, field)| field.required())
                .all(|(index, field)| match field.kind() {
                    SemanticExtractionValueKind::Url => {
                        self.link || field.document_address() && self.text
                    }
                    SemanticExtractionValueKind::ImageUrl => self.image,
                    SemanticExtractionValueKind::Money => self.money_fields & (1u64 << index) != 0,
                    SemanticExtractionValueKind::Unsigned => self.number,
                    _ => self.text,
                })
    }

    fn words(&mut self, words: &str, fields: &[SemanticExtractionFieldSchema]) {
        if loading_label(words) || !words.chars().any(char::is_alphanumeric) {
            return;
        }
        self.pieces = self.pieces.saturating_add(1);
        self.clocks = self.clocks.saturating_add(clock_count(words));
        self.text = true;
        self.number |= words.chars().any(|c| c.is_ascii_digit());
        if displays_currency_amount(words, None) {
            self.money = true;
            for (index, field) in fields.iter().enumerate() {
                if field
                    .currencies()
                    .is_some_and(|codes| displays_currency_amount(words, Some(codes)))
                {
                    self.money_fields |= 1u64 << index;
                }
            }
        }
    }
}

fn clock_count(text: &str) -> u8 {
    text.split(|c: char| !c.is_ascii_digit() && c != ':')
        .filter(|token| {
            token.split_once(':').is_some_and(|(hour, minute)| {
                hour.len() <= 2
                    && hour.parse::<u8>().is_ok_and(|h| h < 24)
                    && minute.len() == 2
                    && minute.parse::<u8>().is_ok_and(|m| m < 60)
            })
        })
        .take(2)
        .count() as u8
}

pub(super) fn record_count(look: &SemanticObservation, schema: &SemanticExtractionSchema) -> u16 {
    let Some(fields) = schema
        .fields()
        .first()
        .and_then(SemanticExtractionFieldSchema::row_fields)
    else {
        return 0;
    };
    let typed_rows = fields.iter().any(|field| {
        field.required()
            && matches!(
                field.kind(),
                SemanticExtractionValueKind::Money
                    | SemanticExtractionValueKind::Unsigned
                    | SemanticExtractionValueKind::ImageUrl
                    | SemanticExtractionValueKind::Url
            )
    });
    let price_column = fields
        .iter()
        .any(|field| field.name().split('_').any(|word| word == "price"));
    let mut records = 0u16;
    let mut facts = 0u16;
    for frame in look.frames() {
        let nodes = frame.nodes();
        let mut excluded = vec![false; nodes.len()];
        for (i, node) in nodes.iter().enumerate() {
            excluded[i] = node.parent().is_some_and(|p| excluded[usize::from(p)])
                || node.sensitivity() != SemanticSensitivity::Public
                || matches!(
                    node.landmark_kind(),
                    Some(
                        SemanticLandmarkKind::Navigation
                            | SemanticLandmarkKind::Banner
                            | SemanticLandmarkKind::Contentinfo
                    )
                );
        }
        let mut evidence = vec![RowEvidence::default(); nodes.len()];
        let mut candidates = vec![false; nodes.len()];
        let mut first_matching_sibling = BTreeMap::new();
        for (i, node) in nodes.iter().enumerate().rev() {
            if excluded[i] {
                continue;
            }
            let mut row = evidence[i];
            if schema.source_roles().contains(node.role()) {
                if node.role() == SemanticRole::Paragraph
                    && node.name().is_some_and(|n| n.as_str() == "Page facts")
                {
                    for fact in node
                        .text()
                        .into_iter()
                        .flat_map(|t| t.as_str().split(" ;; "))
                    {
                        if let Some((head, columns)) = fact.split_once(" | ") {
                            let mut item = RowEvidence::default();
                            item.words(columns, fields);
                            item.link =
                                columns.split(" | ").any(|c| c.starts_with("url: https://"));
                            if head
                                .split_once(": ")
                                .is_some_and(|(_, name)| !name.trim().is_empty())
                                && item.fits(fields)
                            {
                                facts = facts.saturating_add(1);
                            }
                        }
                    }
                    continue;
                }
                let name = node.name();
                let text = node.text().filter(|text| Some(*text) != name);
                for value in [name, text].into_iter().flatten() {
                    row.words(value.as_str(), fields);
                }
                row.link |= node.link_destination().is_some();
                row.image |= node.image_source().is_some();
                row.heading |= node.role() == SemanticRole::Heading;
                row.cell |= node.role() == SemanticRole::Cell;
            }
            let candidate = match node.role() {
                SemanticRole::Row => row.cell,
                SemanticRole::Document if schema.is_single_record() => {
                    row.heading && (row.money || row.image)
                }
                SemanticRole::ListItem => row.pieces >= 2 || row.number || fields.len() == 1,
                SemanticRole::Group => {
                    ((row.heading || row.image) && row.link)
                        || node.name().is_some_and(|name| {
                            name.as_str().to_lowercase().starts_with("result item")
                        })
                }
                SemanticRole::Button => row.money && row.number,
                _ => false,
            };
            let fits = row.fits(fields);
            candidates[i] = candidate && fits;
            if let Some(parent) = node.parent().map(usize::from) {
                evidence[parent].add(row);
                if schema.is_row_collection()
                    && fits
                    && matches!(
                        node.role(),
                        SemanticRole::Group
                            | SemanticRole::Paragraph
                            | SemanticRole::Row
                            | SemanticRole::Link
                    )
                    && (typed_rows
                        || row.money && (row.clocks >= 2 || price_column && row.pieces >= 2))
                {
                    let key = (parent, node.role().label());
                    let first = *first_matching_sibling.entry(key).or_insert(i);
                    if first != i {
                        candidates[first] = true;
                        candidates[i] = true;
                    }
                }
            }
        }
        let mut counted = vec![false; nodes.len()];
        for (i, node) in nodes.iter().enumerate().rev() {
            if !counted[i] && candidates[i] {
                records = records.saturating_add(1);
                counted[i] = true;
            }
            if let Some(parent) = node.parent().map(usize::from) {
                counted[parent] |= counted[i];
            }
        }
    }
    records.max(facts)
}

pub(super) fn prefer_initial_listing(
    initial: &SemanticObservation,
    expanded: &SemanticObservation,
    schema: &SemanticExtractionSchema,
) -> bool {
    if !schema.is_row_collection() {
        return false;
    }
    let before = record_count(initial, schema);
    let after = record_count(expanded, schema);
    after < before || (after == before && expanded.node_count() < initial.node_count())
}

pub(super) struct WholeListing {
    shown: SemanticObservationAcknowledgement,
    whole: SemanticObservation,
}

impl WholeListing {
    pub(super) fn fit(
        whole: SemanticObservation,
        budget: SemanticModelEncodingBudget,
    ) -> Result<(SemanticObservation, Option<Self>), AgentWorkFailure> {
        let fitted =
            fit_semantic_observation_for_model(whole.clone(), budget).map_err(|error| {
                AgentWorkFailure::Browser(AgentBrowserProviderError::InitialEncoding(error))
            })?;
        let source = if fitted.node_count() < whole.node_count() {
            let shown = SemanticObservationAcknowledgement::exact_scope(&fitted)
                .ok_or_else(|| crate::contract!())?;
            Some(Self { shown, whole })
        } else {
            None
        };
        Ok((fitted, source))
    }

    pub(super) fn source(self, shown: &SemanticObservation) -> Option<SemanticObservation> {
        self.shown.authenticates(shown).then_some(self.whole)
    }
}

fn complete_empty_nodes(look: &SemanticObservation, records: u16) -> Option<u16> {
    (records == 0
        && look
            .frames()
            .iter()
            .all(|f| f.completeness() == SemanticCompleteness::Complete)
        && !announces_loading(look)
        && !has_dominant_loading_placeholders(look))
    .then(|| look.node_count())
}

impl WorkState {
    pub(super) fn expect_records(&mut self) {
        if self.record_schema() {
            self.record_wait = RecordWait {
                expected: true,
                deadline: Some(Instant::now() + RECORD_WAIT_LIMIT),
                ..RecordWait::default()
            };
        }
    }

    pub(super) fn record_deadline(&self) -> Instant {
        self.record_wait
            .deadline
            .unwrap_or_else(|| Instant::now() + self.record_wait.remaining)
            .min(self.native.deadline)
    }

    pub(super) fn record_schema(&self) -> bool {
        self.extraction_schema
            .as_ref()
            .is_some_and(|schema| schema.is_row_collection() || schema.is_single_record())
    }

    pub(super) fn log_record_count(
        &mut self,
        look: &SemanticObservation,
    ) -> Result<(), AgentWorkFailure> {
        if let Some(schema) = &self.extraction_schema {
            if self.record_schema() {
                let count = record_count(look, schema);
                self.report_record_sample(look.request().id(), count)?;
                self.remember_polled_rows(look, count)?;
            }
        }
        Ok(())
    }

    fn report_record_sample(
        &mut self,
        id: SemanticObservationId,
        count: u16,
    ) -> Result<(), AgentWorkFailure> {
        if self.record_wait.last_sample != Some(id) {
            self.journal_mut()?
                .emit(AgentWorkEventKind::RecordPoll(count))?;
            self.record_wait.last_sample = Some(id);
        }
        Ok(())
    }

    fn remember_polled_rows(
        &mut self,
        look: &SemanticObservation,
        count: u16,
    ) -> Result<(), AgentWorkFailure> {
        if count == 0
            || !self
                .extraction_schema
                .as_ref()
                .is_some_and(SemanticExtractionSchema::is_row_collection)
            || !self.task.terminal_extraction_ready()
            || self
                .session
                .as_ref()
                .is_none_or(|s| s.account.account() != AgentAccountScope::Anonymous)
            || known_check(look).is_some()
            || looks_like_human_challenge(look)
            || self.task.read_block(look).is_some()
            || self.task.human_wall(look).is_some()
            || SemanticObservationAcknowledgement::whole_page_scope(look).is_none()
        {
            return Ok(());
        }
        let at = SemanticCaptureInstant::from_millis(
            self.journal_mut()?
                .clock
                .now()
                .map_err(|_| crate::contract!())?
                .millis(),
        );
        let next_action = self
            .session
            .as_ref()
            .ok_or_else(|| crate::contract!())?
            .next_action;
        self.polled_rows = Some((look.clone(), at, next_action));
        Ok(())
    }

    pub(super) fn should_wait_for_records(&self, look: &SemanticObservation) -> bool {
        self.extraction_schema.as_ref().is_some_and(|schema| {
            self.record_schema() && self.record_wait.needed(look, record_count(look, schema))
        })
    }
}

impl AgentWorkController {
    pub(super) async fn classify_record_page(
        state: &mut WorkState,
        worker: &mut AgentRuntimeWorker,
        browser: &WorkBrowser<'_>,
        look: &SemanticObservation,
        deadline: Instant,
    ) -> Result<bool, AgentWorkFailure> {
        if state.task.allows_access_handoff()
            || !state.record_schema()
            || state.classified_document == Some(look.request().context())
            || challenge::blank_results(look).is_some()
            || known_check(look).is_some()
            || state.task.read_block(look).is_some()
            || state.task.human_wall(look).is_some()
            || announces_loading(look)
            || has_dominant_loading_placeholders(look)
            || state
                .extraction_schema
                .as_ref()
                .is_some_and(|s| record_count(look, s) > 0)
        {
            return Ok(false);
        }
        state.report_record_sample(look.request().id(), 0)?;
        state.classified_document = Some(look.request().context());
        state.refresh_account(worker, browser)?;
        let session = state.session.as_mut().ok_or_else(|| crate::contract!())?;
        Self::provider(
            &mut state.native,
            worker,
            browser,
            session.cancellation.clone(),
            session.person_check(look, deadline),
        )
        .await
    }

    pub(super) async fn initial_checkpoint_look(
        state: &mut WorkState,
        worker: &mut AgentRuntimeWorker,
        browser: &WorkBrowser<'_>,
        look: SemanticObservation,
    ) -> Result<SemanticObservation, AgentWorkFailure> {
        if matches!(look.request().scope(), SemanticScope::Initial) {
            return Ok(look);
        }
        state.refresh_account(worker, browser)?;
        let current = Box::pin(Self::observe(state, worker, browser)).await?;
        validate_fresh_document_capture(&look, &current)?;
        Ok(current)
    }

    pub(super) async fn refresh_projected_listing(
        state: &mut WorkState,
        worker: &mut AgentRuntimeWorker,
        browser: &WorkBrowser<'_>,
        shown: SemanticObservation,
    ) -> Result<SemanticObservation, AgentWorkFailure> {
        if !shown.frames().iter().any(|frame| {
            frame.completeness()
                == SemanticCompleteness::Truncated(SemanticTruncation::ModelProjectionLimit)
        }) {
            return Ok(shown);
        }
        let initial = Box::pin(Self::observe(state, worker, browser)).await?;
        validate_fresh_document_capture(&shown, &initial)?;
        let fresh = Box::pin(Self::whole_page_capture(
            state,
            worker,
            browser,
            initial,
            SemanticExpansionKind::Subtree,
        ))
        .await?;
        validate_fresh_document_capture(&shown, &fresh)?;
        if let Some(reason) = state.task.read_block(&fresh) {
            return Err(AgentWorkFailure::ReadBlocked(reason));
        }
        Ok(fresh)
    }

    async fn record_sample(
        state: &mut WorkState,
        worker: &mut AgentRuntimeWorker,
        browser: &WorkBrowser<'_>,
        look: SemanticObservation,
        schema: &SemanticExtractionSchema,
    ) -> Result<SemanticObservation, AgentWorkFailure> {
        if state.native.retained.is_some()
            && matches!(look.request().scope(), SemanticScope::Initial)
            && usize::from(record_count(&look, schema))
                < schema
                    .fields()
                    .first()
                    .and_then(SemanticExtractionFieldSchema::max_list_items)
                    .unwrap_or(1)
            && known_check(&look).is_none()
            && state.task.read_block(&look).is_none()
            && state.task.human_wall(&look).is_none()
        {
            let context = look.request().context();
            let frame = look.frames()[0].frame().clone();
            let sample = Self::whole_page_capture(
                state,
                worker,
                browser,
                look,
                SemanticExpansionKind::Subtree,
            )
            .await?;
            if sample.request().context() != context || sample.frames()[0].frame() != &frame {
                return Err(AgentWorkFailure::Observation(
                    SemanticRuntimePortFailure::DocumentReplaced,
                ));
            }
            Ok(sample)
        } else {
            Ok(look)
        }
    }

    pub(super) async fn wait_for_records(
        state: &mut WorkState,
        worker: &mut AgentRuntimeWorker,
        browser: &WorkBrowser<'_>,
        mut look: SemanticObservation,
    ) -> Result<SemanticObservation, AgentWorkFailure> {
        let Some(schema) = state
            .extraction_schema
            .clone()
            .filter(|_| state.record_schema())
        else {
            return Ok(look);
        };
        let deadline = state.record_deadline();
        state.record_wait.deadline = None;
        if state.record_wait.expected {
            let id = look.request().id();
            let first_count = record_count(&look, &schema);
            look = match tokio::time::timeout_at(
                deadline.into(),
                Self::record_sample(state, worker, browser, look, &schema),
            )
            .await
            .unwrap_or(Err(AgentWorkFailure::Deadline))
            {
                Ok(sample) => sample,
                Err(error) => {
                    state.report_record_sample(id, first_count)?;
                    return Err(error);
                }
            };
        }
        let mut records = record_count(&look, &schema);
        let mut blank = !state.task.allows_access_handoff()
            && challenge::blank_results(&look) == Some(challenge::BlankResults::Empty);
        let wait = state.record_wait.needed(&look, records) || blank;
        state.record_wait.expected = false;
        state.report_record_sample(look.request().id(), records)?;
        state.remember_polled_rows(&look, records)?;

        let mut pause = RECORD_POLL_MIN;
        let mut previous = None;
        let mut previous_empty_nodes = complete_empty_nodes(&look, records);
        let mut stable_empty = false;
        loop {
            if known_check(&look) == Some(KnownCheck::Person) && !state.task.allows_access_handoff()
            {
                return Err(AgentWorkFailure::ReadBlocked(WorkReadFailure::Challenge));
            }
            if !wait
                || state.task.read_block(&look).is_some()
                || state.task.human_wall(&look).is_some()
                || looks_like_human_challenge(&look)
                || known_check(&look).is_some()
                || (records > 0 && previous == Some(records))
            {
                break;
            }
            if records == 0
                && Box::pin(Self::classify_record_page(
                    state, worker, browser, &look, deadline,
                ))
                .await?
            {
                return Err(AgentWorkFailure::ReadBlocked(WorkReadFailure::Challenge));
            }
            if stable_empty {
                state.record_wait.settled_empty = Some(look.request().id());
                break;
            }
            let now = Instant::now();
            if now >= deadline {
                break;
            }
            let wake = (now
                + if records > 0 && previous.is_none_or(|last| last == 0) {
                    Duration::ZERO
                } else {
                    pause
                })
            .min(deadline);
            tokio::select! {
                biased;
                event = state.native.next_event(worker, browser) => {
                    state.native.retain(event?)?;
                    return Err(AgentWorkFailure::Mailbox);
                }
                () = tokio::time::sleep_until(wake.into()) => {}
            }
            state.native.check_control(worker, browser)?;
            state.refresh_account(worker, browser)?;
            if Instant::now() >= deadline {
                break;
            }
            previous = Some(records);
            let next = match tokio::time::timeout_at(deadline.into(), async {
                let next = Self::observe_once(state, worker, browser).await?;
                Self::record_sample(state, worker, browser, next, &schema).await
            })
            .await
            .map_err(|_| AgentWorkFailure::Deadline)?
            {
                Ok(next) => next,
                Err(AgentWorkFailure::Observation(
                    SemanticRuntimePortFailure::NotReady
                    | SemanticRuntimePortFailure::Result(SemanticRuntimeResultError::Runtime(
                        SemanticRuntimeFault::DocumentLoading,
                    )),
                )) => {
                    state
                        .journal_mut()?
                        .emit(AgentWorkEventKind::RecordPoll(0))?;
                    records = 0;
                    previous_empty_nodes = None;
                    blank = false;
                    pause = (pause * 2).min(RECORD_POLL_MAX);
                    continue;
                }
                Err(error) => return Err(error),
            };
            if look.request().context() != next.request().context()
                || replaced_document(&look, &next)
            {
                return Err(AgentWorkFailure::Observation(
                    SemanticRuntimePortFailure::DocumentReplaced,
                ));
            }
            validate_fresh_document_capture(&look, &next)?;
            pause = if decision::look_digest(&look) == decision::look_digest(&next) {
                (pause * 2).min(RECORD_POLL_MAX)
            } else {
                RECORD_POLL_MIN
            };
            records = record_count(&next, &schema);
            state.report_record_sample(next.request().id(), records)?;
            state.remember_polled_rows(&next, records)?;
            state.record_look(&next)?;
            let still_blank = !state.task.allows_access_handoff()
                && challenge::blank_results(&next) == Some(challenge::BlankResults::Empty);
            if blank && still_blank {
                return Err(AgentWorkFailure::ReadBlocked(WorkReadFailure::Challenge));
            }
            blank = still_blank;
            let empty_nodes = complete_empty_nodes(&next, records);
            look = next;
            stable_empty = empty_nodes.is_some() && empty_nodes == previous_empty_nodes;
            previous_empty_nodes = empty_nodes;
        }
        state.record_wait.remaining = deadline.saturating_duration_since(Instant::now());
        Ok(look)
    }
}

/// Why loading more of a listing stopped, as a closed fact.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ListingStop {
    /// The page held as many records as were asked for.
    Enough,
    /// The page showed no more records, or none it could count.
    Exhausted,
    /// Its time or action budget ran out.
    Budget,
    /// A human check, a wall or private content was on the page.
    Guarded,
    /// The page had no load-more control and nothing to scroll.
    NoControl,
    /// The step did not change the page.
    Unchanged,
    /// This task does not load listings.
    Off,
}

#[derive(Default)]
struct ListingProgress {
    identities: BTreeSet<[u8; 32]>,
    unchanged: u8,
}

impl ListingProgress {
    /// Why loading should stop after this census, if it should.
    fn observe(&mut self, census: &NativeListingCensus, requested: usize) -> Option<ListingStop> {
        let previous = self.identities.len();
        self.identities.extend(census.identities.iter().copied());
        self.unchanged = if self.identities.len() == previous {
            self.unchanged.saturating_add(1)
        } else {
            0
        };
        if self.identities.len() >= requested {
            Some(ListingStop::Enough)
        } else if census.limited || census.identities.is_empty() || self.unchanged >= 2 {
            Some(ListingStop::Exhausted)
        } else {
            None
        }
    }
}

impl AgentWorkController {
    pub(super) fn preserves_listing_view(
        kind: SemanticActionKind,
        target: Option<SemanticReferenceId>,
        observation: &SemanticObservation,
    ) -> bool {
        if kind == SemanticActionKind::Scroll {
            return true;
        }
        if kind != SemanticActionKind::Click {
            return false;
        }
        let census = native_listing_census(observation);
        if observation
            .frames()
            .iter()
            .flat_map(|frame| frame.nodes())
            .any(|node| {
                Some(node.reference()) == target
                    && node
                        .link_destination()
                        .is_some_and(|link| census.contains_record_link(link))
            })
        {
            return true;
        }
        match census.continuation {
            Some(
                NativeListingContinuation::LoadMore(next)
                | NativeListingContinuation::NextPage(next),
            ) => target == Some(next),
            None => false,
        }
    }

    pub(super) async fn load_listing(
        state: &mut WorkState,
        worker: &mut AgentRuntimeWorker,
        browser: &WorkBrowser<'_>,
        mut observation: SemanticObservation,
    ) -> Result<SemanticObservation, AgentWorkFailure> {
        let Some(requested) = state
            .extraction_schema
            .as_ref()
            .filter(|schema| schema.is_row_collection())
            .and_then(|schema| schema.fields().first())
            .and_then(SemanticExtractionFieldSchema::max_list_items)
            .filter(|count| *count > 1)
        else {
            return Ok(observation);
        };
        observation = Box::pin(Self::refresh_projected_listing(
            state,
            worker,
            browser,
            observation,
        ))
        .await?;
        // Historical observations must remain available to the one later mapping.
        // A task without that capability keeps its ordinary observation path.
        if !state.actions_before_extraction
            || !(state.progressive_observation || state.navigation_discovery.is_some())
        {
            state
                .journal_mut()?
                .emit(AgentWorkEventKind::ListingLoaded {
                    steps: 0,
                    records: 0,
                    stop: ListingStop::Off,
                })?;
            return Ok(observation);
        }
        let started = Instant::now();
        if observation
            .frames()
            .first()
            .and_then(|frame| frame.nodes().first())
            .is_some_and(|node| node.role() != SemanticRole::Document)
        {
            state.native.check_control(worker, browser)?;
            state.refresh_account(worker, browser)?;
            observation = Box::pin(Self::observe(state, worker, browser)).await?;
        }
        let mut progress = ListingProgress::default();
        let mut steps = 0u8;
        let stop = loop {
            if usize::from(steps) >= MAX_LOADING_STEPS {
                break ListingStop::Budget;
            }
            state.check_task_contract()?;
            state.native.check_control(worker, browser)?;
            let session = state.session.as_ref().ok_or_else(|| crate::contract!())?;
            if started.elapsed() >= Duration::from_millis(MAX_LOADING_MILLIS)
                || session.next_action > session.max_actions
                || session.turns.saturating_add(1) >= session.max_model_calls
            {
                break ListingStop::Budget;
            }
            if state.task.human_wall(&observation).is_some()
                || looks_like_human_challenge(&observation)
                || observation
                    .frames()
                    .iter()
                    .flat_map(|frame| frame.nodes())
                    .any(|node| node.sensitivity() != SemanticSensitivity::Public)
            {
                break ListingStop::Guarded;
            }
            let census = native_listing_census(&observation);
            if let Some(stop) = progress.observe(&census, requested) {
                break stop;
            }
            // Loading more is a courtesy before the read: a step the action
            // contract refuses ends the loading, never the read.
            let Some(recipe) = load_more(&census) else {
                break ListingStop::NoControl;
            };
            let Some(next) = Box::pin(Self::code_owned_read(
                state,
                worker,
                browser,
                &observation,
                recipe,
            ))
            .await?
            else {
                break ListingStop::Unchanged;
            };
            steps += 1;
            observation = next;
        };
        // The read is accepted against the look the task judged last.
        if steps > 0 {
            state.task_progress(&observation)?;
        }
        state
            .journal_mut()?
            .emit(AgentWorkEventKind::ListingLoaded {
                steps,
                records: u16::try_from(progress.identities.len()).unwrap_or(u16::MAX),
                stop,
            })?;
        Ok(observation)
    }
}

/// The next step that shows more of a listing: its own load-more or next
/// control, else a page of scroll.
fn load_more(census: &NativeListingCensus) -> Option<SemanticActionProposal> {
    let (intent, wait, verification) = match census.continuation {
        Some(
            NativeListingContinuation::LoadMore(target)
            | NativeListingContinuation::NextPage(target),
        ) => (
            SemanticActionIntent::Click { target },
            SemanticWaitCondition::MutationQuiet(SemanticMutationQuietPeriod::try_new(250).ok()?),
            SemanticVerification::PageChanged,
        ),
        None => (
            SemanticActionIntent::Scroll {
                target: census.scroll?,
                direction: SemanticScrollDirection::Down,
                amount: SemanticScrollAmount::Page,
            },
            // The one wait both a scroll's contract and an owned binding admit.
            SemanticWaitCondition::Immediate,
            SemanticVerification::ScrollPositionChanged,
        ),
    };
    SemanticActionProposal::try_new(
        intent,
        SemanticEffectClass::Read,
        wait,
        verification,
        SemanticSettleBudget::try_new(MIN_AGENT_BROWSER_SNAPSHOT_SETTLE_MILLIS).ok()?,
    )
    .ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    fn census(ids: &[u8]) -> NativeListingCensus {
        NativeListingCensus {
            identities: ids.iter().map(|id| [*id; 32]).collect(),
            scroll: None,
            continuation: None,
            limited: false,
        }
    }

    #[test]
    fn loading_more_of_a_listing_is_an_action_the_contract_admits() {
        let target = SemanticReferenceId::new(3).unwrap();
        let mut scroll = census(&[1]);
        scroll.scroll = Some(target);
        let owned = |recipe: SemanticActionProposal| {
            matches!(
                recipe.wait(),
                SemanticWaitCondition::Immediate | SemanticWaitCondition::MutationQuiet(_)
            )
        };
        assert!(load_more(&scroll).is_some_and(owned), "a page of scroll");
        let mut more = census(&[1]);
        more.continuation = Some(NativeListingContinuation::LoadMore(target));
        assert!(load_more(&more).is_some_and(owned), "a load-more control");
        assert!(load_more(&census(&[1])).is_none());
    }

    #[cfg(feature = "probe-harness")]
    #[test]
    fn listing_preparation_resets_evidence_but_scroll_pagination_and_item_navigation_preserve_it() {
        let (_, source) = super::super::super::tests::browser_fixture();
        let frame = &source.frames()[0];
        let wire = br#"{"v":1,"i":1,"g":1,"c":"complete","n":[
            {"k":1,"r":"document","o":16},
            {"k":2,"p":0,"r":"group"},{"k":3,"p":1,"r":"heading","l":2,"n":"One"},
            {"k":4,"p":1,"r":"link","n":"One","u":"https://fixture.example.test/one","o":1},
            {"k":5,"p":0,"r":"group"},{"k":6,"p":4,"r":"heading","l":2,"n":"Two"},
            {"k":7,"p":4,"r":"link","n":"Two","u":"https://fixture.example.test/two","o":1},
            {"k":8,"p":0,"r":"button","n":"Load more","o":1},
            {"k":9,"p":0,"r":"button","n":"Price ascending","o":1}
        ]}"#;
        let snapshot = decode_semantic_snapshot(
            SemanticDecodeContext::new(
                frame.invocation(),
                frame.frame().clone(),
                frame.generation(),
            ),
            wire,
        )
        .unwrap();
        let look = SemanticObservationAssembler::new(source.request().clone(), snapshot)
            .unwrap()
            .finish()
            .unwrap();
        let keeps = |kind, target| {
            AgentWorkController::preserves_listing_view(
                kind,
                Some(SemanticReferenceId::new(target).unwrap()),
                &look,
            )
        };
        assert!(keeps(SemanticActionKind::Scroll, 1));
        assert!(keeps(SemanticActionKind::Click, 8));
        assert!(keeps(SemanticActionKind::Click, 4));
        assert!(!keeps(SemanticActionKind::Click, 9));
        assert!(!keeps(SemanticActionKind::Fill, 9));
        assert!(!keeps(SemanticActionKind::Select, 9));
    }

    #[test]
    fn record_polls_can_compare_a_document_root_capture_to_a_fresh_viewport() {
        let (_, initial) = super::super::super::tests::browser_fixture();
        let frame = &initial.frames()[0];
        let capture = |request, n| {
            let bytes = format!(
                r#"{{"v":1,"i":{n},"g":{n},"c":"complete","n":[{{"k":1,"r":"document","o":16}}]}}"#
            );
            let snapshot = decode_semantic_snapshot(
                SemanticDecodeContext::new(
                    SemanticInvocationId::new(n).unwrap(),
                    frame.frame().clone(),
                    SemanticSnapshotGeneration::new(n).unwrap(),
                ),
                bytes.as_bytes(),
            )
            .unwrap();
            SemanticObservationAssembler::new(request, snapshot)
                .unwrap()
                .finish()
                .unwrap()
        };
        let request = initial
            .begin_expansion(
                SemanticObservationId::new(2).unwrap(),
                frame.nodes()[0].reference(),
                frame.frame(),
                SemanticExpansionKind::Subtree,
                initial.request().budget(),
            )
            .unwrap();
        let whole = capture(request, 2);
        let fresh = capture(
            SemanticObservationRequest::initial(
                SemanticObservationId::new(3).unwrap(),
                initial.request().context(),
                initial.request().budget(),
            ),
            3,
        );
        assert!(validate_fresh_document_capture(&whole, &fresh).is_ok());
        assert_eq!(
            validate_document_successor(&whole, &fresh),
            Err(AgentWorkFailure::Context)
        );
        assert_eq!(
            validate_fresh_document_capture(&fresh, &whole),
            Err(AgentWorkFailure::Context)
        );
    }

    fn sample(completeness: &str, nodes: serde_json::Value) -> SemanticObservation {
        let (_, source) = super::super::super::tests::browser_fixture();
        let frame = &source.frames()[0];
        let wire = serde_json::json!({"v":1,"i":frame.invocation().get(),"g":frame.generation().get(),"c":completeness,"n":nodes});
        let snapshot = decode_semantic_snapshot(
            SemanticDecodeContext::new(
                frame.invocation(),
                frame.frame().clone(),
                frame.generation(),
            ),
            &serde_json::to_vec(&wire).unwrap(),
        )
        .unwrap();
        SemanticObservationAssembler::new(source.request().clone(), snapshot)
            .unwrap()
            .finish()
            .unwrap()
    }

    fn priced_listing_schema(subject: &str, max_items: usize) -> SemanticExtractionSchema {
        SemanticExtractionSchema::try_new(
            SemanticExtractionSchemaId::new(1).unwrap(),
            vec![SemanticExtractionFieldSchema::try_rows(
                "listings".into(),
                true,
                vec![
                    SemanticExtractionFieldSchema::try_text(subject.into(), true, 80).unwrap(),
                    SemanticExtractionFieldSchema::try_money(
                        "price".into(),
                        true,
                        vec!["EUR".into()],
                    )
                    .unwrap(),
                ],
                max_items,
            )
            .unwrap()],
        )
        .unwrap()
    }

    #[test]
    fn ten_stays_survive_a_main_region_with_only_three_and_more_controls() {
        use serde_json::json;
        let mut nodes = vec![
            json!({"k":1,"r":"document"}),
            json!({"k":2,"p":0,"r":"landmark","lm":"main"}),
        ];
        for i in 0..3 {
            nodes.push(json!({"k":3+i,"p":1,"r":"list_item","t":format!("Stay {i} €120")}));
        }
        let mut region = nodes.clone();
        for i in 0..12 {
            region.push(json!({"k":30+i,"p":1,"r":"button","n":format!("Filter {i}")}));
        }
        for i in 3..10 {
            nodes.push(json!({"k":3+i,"p":0,"r":"list_item","t":format!("Stay {i} €120")}));
        }
        let whole = sample("complete", json!(nodes));
        let main = sample("complete", json!(region));
        let schema = priced_listing_schema("name", 10);
        assert!(main.node_count() > whole.node_count());
        assert_eq!(record_count(&main, &schema), 3);
        assert!(prefer_initial_listing(&whole, &main, &schema));
        assert_eq!(record_count(&whole, &schema), 10);

        let budget = SemanticModelEncodingBudget::try_new(
            600,
            600,
            SemanticTokenCountRequirement::ConservativeAllowed,
        )
        .unwrap();
        let (fitted, retained) = WholeListing::fit(whole.clone(), budget).unwrap();
        assert!(record_count(&fitted, &schema) < 10);
        let source = retained.unwrap().source(&fitted).unwrap();
        assert_eq!(record_count(&source, &schema), 10);
        let (_, retained) = WholeListing::fit(whole, budget).unwrap();
        assert!(retained.unwrap().source(&main).is_none());
    }

    #[test]
    fn repeated_groups_need_a_matching_sibling_and_public_values_in_the_requested_currency() {
        use serde_json::json;
        let mut nodes = vec![json!({"k":1,"r":"document"})];
        for (i, price) in ["€140", "€160", "$90", "€100"].into_iter().enumerate() {
            let at = nodes.len();
            nodes.push(json!({"k":at+1,"p":0,"r":"group"}));
            nodes.push(json!({"k":at+2,"p":at,"r":"paragraph","t":"Standard room"}));
            nodes.push(json!({"k":at+3,"p":at,"r":"paragraph","t":price}));
            if i == 3 {
                nodes[at]["q"] = json!("sensitive");
            }
        }
        let schema = priced_listing_schema("carrier", 3);
        assert_eq!(record_count(&sample("complete", json!(nodes)), &schema), 2);
        nodes[3]["t"] = json!("price pending");
        assert_eq!(record_count(&sample("complete", json!(nodes)), &schema), 0);
    }

    #[test]
    fn hotel_cards_with_optional_displayed_prices_are_counted() {
        use serde_json::json;
        let schema = SemanticExtractionSchema::try_new(
            SemanticExtractionSchemaId::new(1).unwrap(),
            vec![SemanticExtractionFieldSchema::try_rows(
                "offers".into(),
                true,
                vec![
                    SemanticExtractionFieldSchema::try_text("name".into(), true, 80).unwrap(),
                    SemanticExtractionFieldSchema::try_text("price".into(), false, 80).unwrap(),
                ],
                3,
            )
            .unwrap()],
        )
        .unwrap();
        let look = sample(
            "complete",
            json!([
                {"k":1,"r":"document"}, {"k":2,"p":0,"r":"group"},
                {"k":3,"p":1,"r":"heading","l":2,"t":"Hotel One"}, {"k":4,"p":1,"r":"paragraph","t":"€140"},
                {"k":5,"p":0,"r":"group"},
                {"k":6,"p":4,"r":"heading","l":2,"t":"Hotel Two"}, {"k":7,"p":4,"r":"paragraph","t":"€160"}
            ]),
        );
        assert_eq!(record_count(&look, &schema), 2);
    }

    #[test]
    fn record_wait_counts_candidates_for_the_requested_schema() {
        let look = |node| sample("complete", serde_json::json!([{"k":1,"r":"document"},node]));
        let empty = look(
            serde_json::json!({"k":2,"p":0,"r":"paragraph","t":"A completed search form with its public destination and departure choices is visible."}),
        );
        let loading = look(serde_json::json!({"k":2,"p":0,"r":"status","t":"Loading results"}));
        let record = look(
            serde_json::json!({"k":2,"p":0,"r":"paragraph","n":"Page facts","t":"Flight: Lisbon | price: EUR 40"}),
        );
        let schema = priced_listing_schema("carrier", 3);
        let fare = look(
            serde_json::json!({"k":2,"p":0,"r":"list_item","t":"08:45 Example Air Dublin → Lisbon €165"}),
        );
        let other =
            look(serde_json::json!({"k":2,"p":0,"r":"list_item","t":"Open departure terminal 3"}));
        assert_eq!(record_count(&fare, &schema), 1);
        assert_eq!(record_count(&record, &schema), 1);
        assert_eq!(record_count(&other, &schema), 0);
        let wrong_currency = look(
            serde_json::json!({"k":2,"p":0,"r":"list_item","t":"08:45 Example Air Dublin → Lisbon $165"}),
        );
        assert_eq!(record_count(&wrong_currency, &schema), 0);
        assert_eq!(record_count(&loading, &schema), 0);
        assert_eq!(complete_empty_nodes(&empty, 0), Some(empty.node_count()));
        assert_eq!(complete_empty_nodes(&loading, 0), None);
        assert_eq!(complete_empty_nodes(&fare, 1), None);
        let clipped = sample("node_limit", serde_json::json!([{"k":1,"r":"document"}]));
        assert_eq!(complete_empty_nodes(&clipped, 0), None);
        let mut wait = RecordWait::default();
        assert_eq!(wait.remaining, Duration::from_secs(25));
        assert!(wait.needed(&loading, 0));
        assert!(!wait.needed(&empty, 0));
        wait.expected = true;
        assert!(wait.needed(&empty, 0));
        assert!(wait.needed(
            &look(serde_json::json!({"k":2,"p":0,"r":"cell","t":"Loading results…"})),
            0
        ));
        assert!(wait.needed(&record, 1));
        wait.remaining = Duration::ZERO;
        assert!(!wait.needed(&loading, 0));
        assert!(!wait.needed(&empty, 0));
    }

    #[test]
    fn virtualized_records_count_once_across_looks_and_loading_stops_at_the_bound() {
        let mut progress = ListingProgress::default();
        assert!(progress.observe(&census(&[1, 2]), 4).is_none());
        assert!(progress.observe(&census(&[2, 3]), 4).is_none());
        assert!(progress.observe(&census(&[3, 4]), 4).is_some());
        assert_eq!(progress.identities.len(), 4);
    }

    #[test]
    fn repeated_candidates_stop_loading_without_claiming_the_requested_count() {
        let mut progress = ListingProgress::default();
        assert!(progress.observe(&census(&[1, 2]), 3).is_none());
        assert!(progress.observe(&census(&[1, 2]), 3).is_none());
        assert!(progress.observe(&census(&[2, 1]), 3).is_some());
        assert_eq!(progress.identities.len(), 2);
    }

    #[test]
    fn no_collection_or_structural_limit_cannot_trigger_loading() {
        assert!(ListingProgress::default()
            .observe(&census(&[]), 3)
            .is_some());
        let mut limited = census(&[1, 2]);
        limited.limited = true;
        assert!(ListingProgress::default().observe(&limited, 3).is_some());
    }
}
