//! What there is to say about the day, from what the host knows.

use super::plan::{Counts, Plan};
use crate::model::WorkspaceId;
use crate::shell::places::words::say_whole_day;
use crate::shell::places::{DayNeed, TaskRow};
use crate::shell::side::Peek;
use crate::shell::Shell;
use gpui::SharedString;

/// The most workspaces it offers to go back to.
const LEFT: usize = 3;

/// Work that ended and has not been looked at.
pub(super) struct Done {
    pub task: TaskRow,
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
    pub changes: Vec<DayNeed>,
}

impl Day {
    pub fn counts(&self) -> Counts {
        Counts {
            needs: self.needs.len(),
            tasks: self.tasks.len(),
            done: self.done.len(),
            left: self.left.len(),
            changes: self.changes.len(),
        }
    }
    pub fn plan(&self, wide: f32) -> Plan {
        Plan::new(self.counts(), wide)
    }
    /// Nothing has happened in this profile yet.
    pub fn is_first(&self) -> bool {
        self.changes.is_empty()
            && self.needs.is_empty()
            && self.tasks.is_empty()
            && self.done.is_empty()
            && self.left.is_empty()
    }
}

fn summary(needs: usize, done: usize, due: usize, changes: usize) -> String {
    let count = |n, one: &str, many: &str| format!("{n} {}", if n == 1 { one } else { many });
    let mut parts = Vec::new();
    if due > 0 {
        parts.push(count(due, "task is due", "tasks are due"))
    }
    if needs > 0 {
        parts.push(count(needs, "thing needs you", "things need you"))
    }
    if done > 0 {
        parts.push(count(done, "run finished", "runs finished"))
    }
    if changes > 0 {
        parts.push(count(changes, "new finding", "new findings"))
    }
    let Some(last) = parts.pop() else {
        return "Nothing needs you today.".into();
    };
    if parts.is_empty() {
        format!("{last}.")
    } else {
        format!("{} and {last}.", parts.join(", "))
    }
}

impl Shell {
    pub(super) fn day(&self) -> Day {
        let needs = self.day_needs();
        let changes = self.day_changes();
        let tasks = self.due_today();
        let done: Vec<_> = self
            .finished()
            .into_iter()
            .map(|task| Done { task })
            .collect();
        let left = self.left_off();
        let first = changes.is_empty()
            && needs.is_empty()
            && tasks.is_empty()
            && done.is_empty()
            && left.is_empty();
        let open = tasks.iter().filter(|task| !task.is_over()).count();
        Day {
            name: say_whole_day(self.today()).into(),
            about: if first {
                "Your tasks and recent work will appear here.".into()
            } else {
                summary(needs.len(), done.len(), open, changes.len()).into()
            },
            needs,
            tasks,
            done,
            left,
            changes,
        }
    }

    /// Workspaces worth going back to, the last one open first.
    fn left_off(&self) -> Vec<Left> {
        let places = &self.store.state.places;
        let here = self.workspace();
        let mut list: Vec<_> = places
            .active
            .iter()
            .filter(|row| {
                Some(row.id) != here && (row.day.is_none() || row.day == self.today().add_days(-1))
            })
            .collect();
        list.sort_by_key(|row| std::cmp::Reverse((places.visits.get(&row.id), row.changed)));
        list.into_iter()
            .map(|row| {
                let seen = self.places.visits.get(&row.id).cloned();
                let about = [
                    self.other_space(row.space),
                    if row.day.is_some() {
                        Some("Yesterday".into())
                    } else {
                        seen
                    },
                ];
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
        assert_eq!(summary(0, 0, 0, 0), "Nothing needs you today.");
        assert_eq!(summary(1, 0, 0, 0), "1 thing needs you.");
        assert_eq!(
            summary(2, 1, 3, 0),
            "3 tasks are due, 2 things need you and 1 run finished."
        );
    }
}
