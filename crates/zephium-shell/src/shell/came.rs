//! What a workspace has come to: what its last answers say, each in a line,
//! for the head of it.

use gpui::{Context, SharedString, Task};
use zephium_host::contract::Content;

use super::whole::plain_words;
use super::work::Job;
use super::Shell;
use crate::model::{CardId, CardKind, ResourceId};

/// So many are told.
pub(super) const TOLD: usize = 4;
/// So many are asked for. One that was stopped has nothing to say.
const ASKED: usize = 8;

#[derive(Clone)]
pub(super) struct Line {
    pub run: ResourceId,
    pub asked: SharedString,
    pub says: SharedString,
}

impl Line {
    /// The same of one that is there and was not looked at.
    pub fn of(job: &Job) -> Self {
        let says = Some(&job.line).filter(|says| !says.is_empty());
        Self {
            run: job.id,
            asked: says.map(|_| job.title.clone()).unwrap_or_default(),
            says: says.unwrap_or(&job.title).clone(),
        }
    }
}

/// What was read of them, and for which.
#[derive(Default)]
pub(super) struct Came {
    of: Vec<(CardId, i64)>,
    lines: Vec<Line>,
    reads: Option<Task<()>>,
}

impl Came {
    pub fn lines(&self) -> &[Line] {
        &self.lines
    }
}

impl Shell {
    /// Reads what the last ones say, once for each time one of them changes.
    pub(super) fn read_came(&mut self, cx: &mut Context<Self>) {
        let of = match self.store.link.private || self.day_here().is_some() {
            true => Vec::new(),
            false => self.last_answers(),
        };
        if of == self.came.of {
            return;
        }
        let here = |line: &Line| of.iter().any(|(id, _)| self.run_of(*id) == Some(line.run));
        let lines = self.came.lines.iter().filter(|line| here(line)).cloned();
        self.came.lines = lines.collect();
        let asks = of.iter().filter_map(|(id, _)| {
            let card = self.run_cards().get(id)?;
            let asked = self.card_row(card).name;
            Some((self.run_of(*id)?, asked, self.store.link.content(*id)))
        });
        let asks: Vec<_> = asks.collect();
        self.came.of = of;
        self.came.reads = Some(cx.spawn(async move |this, cx| {
            let mut lines = Vec::new();
            for (run, asked, content) in asks {
                let Ok(Content::Run(run_says)) = content.await else {
                    continue;
                };
                let says = run_says
                    .came
                    .as_deref()
                    .map(|came| plain_words(came.lines()));
                let says = says.filter(|says| !says.is_empty());
                lines.extend(says.map(|says| Line { run, asked, says }));
                if lines.len() == TOLD {
                    break;
                }
            }
            let _ = this.update(cx, |this, cx| {
                this.came.lines = lines;
                cx.notify();
            });
        }));
    }

    fn run_of(&self, card: CardId) -> Option<ResourceId> {
        match self.run_cards().get(&card)?.kind {
            CardKind::AgentSession(run) | CardKind::Answer(run) => Some(run),
            _ => None,
        }
    }

    /// Those of this workspace, the newest first. What was only said in the
    /// chat stays there.
    fn last_answers(&self) -> Vec<(CardId, i64)> {
        let cards = self.run_cards().values();
        let cards = cards.filter(|card| self.run_of(card.id).is_some() && !self.is_of_chat(card));
        let mut all: Vec<_> = cards.map(|card| (card.id, card.changed)).collect();
        all.sort_unstable_by_key(|(id, _)| std::cmp::Reverse(id.bytes()));
        all.truncate(ASKED);
        all
    }
}
