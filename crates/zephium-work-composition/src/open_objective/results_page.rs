//! A browser search's results page: Rust reads its results from the first
//! whole look after any code-owned consent refusal.
use super::*;
use std::sync::Mutex;
use zephium_core::search::SearchEngine;
use zephium_core::work::search::{WorkSearchPage, WorkSearchWall};

/// What the page showed, kept for the step that opened it.
pub(crate) struct ResultsReader {
    engine: SearchEngine,
    /// A custom engine's host, whose links are its own.
    own: Option<String>,
    read: Mutex<Option<WorkSearchPage>>,
}

impl ResultsReader {
    pub(crate) fn new(engine: SearchEngine, own: Option<String>) -> Self {
        Self {
            engine,
            own,
            read: Mutex::new(None),
        }
    }

    pub(super) fn wall(observation: &SemanticObservation) -> Option<WorkSearchWall> {
        super::site_work::read_block(observation)
            .map(WorkSearchWall::Blocked)
            .or_else(|| match super::site_work::reading_wall(observation) {
                Some(AgentBrowserHumanReason::SignIn) => {
                    Some(WorkSearchWall::Blocked(WorkReadFailure::LoginRequired))
                }
                Some(AgentBrowserHumanReason::HumanChallenge) => Some(WorkSearchWall::Challenge),
                _ => None,
            })
    }

    /// The page as read; `None` when the page never reached a look.
    pub(crate) fn take(&self) -> Option<WorkSearchPage> {
        self.read
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take()
    }
}

pub(super) struct ResultsPagePolicy {
    pub(super) reader: Arc<ResultsReader>,
}

impl AgentWorkLocalActionPolicy for ResultsPagePolicy {
    fn model_action_operations(
        &self,
        _: &SemanticNode,
        _: &SemanticObservation,
    ) -> Result<SemanticOperations, AgentWorkFailure> {
        SemanticOperations::try_new(&[]).map_err(|_| AgentWorkFailure::Contract)
    }

    fn assess(
        &self,
        action: &SemanticPreparedAction,
        observation: &SemanticObservation,
    ) -> Result<AgentEffectAssessment, AgentWorkFailure> {
        if action.kind() != SemanticActionKind::Click
            || action.verification() != SemanticVerification::PageChanged
            || self.consent_dismissal(observation) != Some(action.target_reference())
        {
            return Err(AgentWorkFailure::ActionDenied);
        }
        super::read_interactions::ReadingInteractionPolicy.assess(action, observation)
    }

    fn read_block(&self, observation: &SemanticObservation) -> Option<WorkReadFailure> {
        super::site_work::read_block(observation).filter(|r| *r == WorkReadFailure::Consent)
    }

    fn consent_controls(
        &self,
        look: &SemanticObservation,
    ) -> zephium_agent_controller::ConsentControls {
        super::consent::read_controls(look, self.consent_dismissal(look))
    }

    fn consent_dismissal(&self, observation: &SemanticObservation) -> Option<SemanticReferenceId> {
        if self.read_block(observation).is_none()
            || super::site_work::reading_wall(observation).is_some()
        {
            return None;
        }
        super::read_interactions::ReadingInteractionPolicy.consent_dismissal(observation)
    }

    fn whole_first_look(&self) -> bool {
        true
    }

    fn reads_results_page(&self) -> bool {
        true
    }

    fn results_drawn(&self, observation: &SemanticObservation) -> bool {
        ResultsReader::wall(observation).is_some()
            || !matches!(
                read_search_page(self.reader.engine, self.reader.own.as_deref(), observation).page,
                WorkSearchPage::Wall(zephium_core::work::search::WorkSearchWall::Unreadable)
            )
    }

    fn results_page(&self, observation: &SemanticObservation) -> Vec<Vec<SemanticReferenceId>> {
        let (page, cited) = if let Some(wall) = ResultsReader::wall(observation) {
            (WorkSearchPage::Wall(wall), Vec::new())
        } else {
            let read =
                read_search_page(self.reader.engine, self.reader.own.as_deref(), observation);
            (read.page, read.cited)
        };
        *self
            .reader
            .read
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(page);
        cited
    }
}
