use super::*;
use crate::system::coordinator::{FinishedTurn, HomeState};

impl AgentSessions {
    pub(crate) fn live_state(&self, owner: Scope, id: &str) -> Option<State> {
        self.book()
            .live
            .get(id)
            .filter(|l| l.owner == owner)
            .map(|l| l.row.state.clone())
    }

    pub(crate) fn coordinated_count(&self, profile: ProfileId) -> usize {
        self.book()
            .live
            .values()
            .filter(|l| {
                l.coordinated
                    && l.owner.profile == profile
                    && !matches!(l.row.state, State::Ready { .. })
            })
            .count()
    }

    pub(crate) fn changed_tasks(&self) -> HashMap<(ProfileId, ResourceId), Option<State>> {
        std::mem::take(&mut self.book().task_changes)
    }

    pub(crate) fn home_state(&self, profile: ProfileId, task: ResourceId) -> HomeState {
        let book = self.book();
        let mut result = HomeState::default();
        for l in book.live.values().filter(|l| {
            l.owner.profile == profile
                && l.row.home_task.as_deref().and_then(ResourceId::parse) == Some(task)
        }) {
            result
                .sessions
                .push((l.owner, l.row.id.clone(), l.row.state.clone()));
            if result.ask.is_none() {
                result.ask = l.needs.first().map(|(_, n)| n.summary.clone()).or_else(|| {
                    book.confirms
                        .values()
                        .find(|c| c.owner == l.owner && c.need.session == l.row.id)
                        .map(|c| c.need.summary.clone())
                });
            }
            if let Some(turn) = &l.completed_turn {
                let provider = label(&from_row(&l.row));
                result.finished.push(FinishedTurn {
                    session: l.row.id.clone(),
                    turn: turn.clone(),
                    provider: zephium_core::tasks::AgentLabel {
                        kind: match provider.kind {
                            AgentProviderKindV1::Codex => {
                                zephium_core::tasks::AgentProviderKind::Codex
                            }
                            AgentProviderKindV1::Claude => {
                                zephium_core::tasks::AgentProviderKind::Claude
                            }
                            AgentProviderKindV1::Acp => zephium_core::tasks::AgentProviderKind::Acp,
                        },
                        label: provider.label,
                        acp_agent: provider.acp_agent,
                    },
                    summary: l.result_summary.clone(),
                    files: l.files,
                    make_tasks: l.result_list,
                    prs: l.result_prs.clone(),
                    at: l.row.last_turn_at.clone(),
                });
            }
        }
        result
            .finished
            .sort_by(|a, b| (&a.at, &a.session).cmp(&(&b.at, &b.session)));
        result
    }

    pub(crate) fn acknowledge_turns(&self, profile: ProfileId, turns: &[FinishedTurn]) {
        let mut b = self.book();
        for t in turns {
            if let Some(l) = b.live.get_mut(&t.session).filter(|l| {
                l.owner.profile == profile && l.completed_turn.as_ref() == Some(&t.turn)
            }) {
                l.settled_turn = l.completed_turn.take();
            }
        }
    }
}
