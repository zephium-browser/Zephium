//! What there is to say about the day, from what the host knows.

use std::sync::Arc;

use gpui::{RenderImage, SharedString};

use super::plan::{Counts, Plan};
use crate::model::WorkspaceId;
use crate::shell::places::words::say_whole_day;
use crate::shell::places::{DayNeed, TaskRow};
use crate::shell::side::Peek;
use crate::shell::Shell;

/// The most workspaces it offers to go back to.
const LEFT: usize = 3;

/// The first things a new person can do, each an example that really works.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Start {
    Search,
    Ask,
    Open,
}

impl Start {
    pub const ALL: [Self; 3] = [Self::Search, Self::Ask, Self::Open];

    /// What it is called, and the words it puts in the field.
    pub fn words(self) -> (&'static str, &'static str) {
        match self {
            Self::Search => ("Search the web", "Weekend in Lisbon in March"),
            Self::Ask => ("Ask the agent", "Best espresso machine under $300?"),
            Self::Open => ("Open a site", "wikipedia.org"),
        }
    }
}

/// Work that ended and has not been looked at.
pub(super) struct Done {
    pub task: TaskRow,
    pub picture: Option<Arc<RenderImage>>,
}

/// A workspace to go back to.
pub(super) struct Left {
    pub id: WorkspaceId,
    pub peek: Peek,
    /// Its space where that is another one, and when it was last open.
    pub about: Option<SharedString>,
}

pub(super) struct Day {
    pub name: SharedString,
    pub about: SharedString,
    pub needs: Vec<DayNeed>,
    pub tasks: Vec<TaskRow>,
    pub done: Vec<Done>,
    pub left: Vec<Left>,
    /// Only while there is nothing else to show.
    pub starts: &'static [Start],
}

impl Day {
    pub fn counts(&self) -> Counts {
        Counts {
            needs: self.needs.len(),
            tasks: self.tasks.len(),
            done: self.done.len(),
            left: self.left.len(),
            starts: self.starts.len(),
        }
    }
    pub fn plan(&self, wide: f32) -> Plan {
        Plan::new(self.counts(), wide)
    }
    /// Nothing has happened in this profile yet.
    pub fn is_first(&self) -> bool {
        !self.starts.is_empty()
    }
}

/// "3 things need you, 2 tasks are due."
fn summary(needs: usize, done: usize, due: usize) -> String {
    let one_or = |n: usize, one: &str, many: &str| match n {
        0 => None,
        1 => Some(format!("1 {one}")),
        n => Some(format!("{n} {many}")),
    };
    let parts: Vec<_> = [
        one_or(needs, "thing needs you", "things need you"),
        one_or(done, "run finished", "runs finished"),
        one_or(due, "task is due", "tasks are due"),
    ]
    .into_iter()
    .flatten()
    .collect();
    match parts.as_slice() {
        [] => "Nothing needs you today.".into(),
        all => format!("{}.", all.join(", ")),
    }
}

impl Shell {
    pub(super) fn day(&self) -> Day {
        let needs = self.day_needs();
        let tasks = self.due_today();
        let done: Vec<_> = self
            .finished()
            .into_iter()
            .map(|task| Done {
                picture: task
                    .outcome
                    .as_ref()
                    .and_then(|outcome| outcome.picture.clone())
                    .or_else(|| self.picture_of_run(&task)),
                task,
            })
            .collect();
        let left = self.left_off();
        let first = needs.is_empty() && tasks.is_empty() && done.is_empty() && left.is_empty();
        let open = tasks.iter().filter(|task| !task.is_over()).count();
        Day {
            name: say_whole_day(self.today()).into(),
            about: if first {
                "What you open, search or ask lands here.".into()
            } else {
                summary(needs.len(), done.len(), open).into()
            },
            needs,
            tasks,
            done,
            left,
            starts: if first { &Start::ALL } else { &[] },
        }
    }

    /// A card this work left behind that has a picture.
    fn picture_of_run(&self, task: &TaskRow) -> Option<Arc<RenderImage>> {
        let (stored, _) = self.store.state.attention.tasks.get(&task.id)?;
        let board = self.board.borrow();
        let mut cards = stored.context.cards.iter();
        cards.find_map(|card| board.media.picture(*card))
    }

    /// Workspaces worth going back to, the last one open first.
    fn left_off(&self) -> Vec<Left> {
        let places = &self.store.state.places;
        let here = self.workspace();
        let mut list: Vec<_> = places
            .active
            .iter()
            .filter(|row| Some(row.id) != here && row.day.is_none())
            .collect();
        list.sort_by_key(|row| std::cmp::Reverse((places.visits.get(&row.id), row.changed)));
        list.into_iter()
            .map(|row| {
                let seen = self.places.visits.get(&row.id).cloned();
                let about = [self.other_space(row.space), seen];
                let about: Vec<_> = about.into_iter().flatten().collect();
                Left {
                    id: row.id,
                    peek: self.peek(row.id),
                    about: (!about.is_empty()).then(|| about.join(" · ").into()),
                }
            })
            .filter(|left| !left.peek.cards.is_empty())
            .take(LEFT)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::summary;

    #[test]
    fn the_day_is_summed_up_in_plain_words() {
        assert_eq!(summary(0, 0, 0), "Nothing needs you today.");
        assert_eq!(summary(1, 0, 0), "1 thing needs you.");
        assert_eq!(
            summary(2, 1, 3),
            "2 things need you, 1 run finished, 3 tasks are due."
        );
    }
}
