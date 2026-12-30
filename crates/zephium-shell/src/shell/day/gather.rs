//! What there is to say about the day, from what the host knows.

use super::plan::Part;
use crate::model::{ResourceId, WorkspaceId};
use crate::shell::places::words::{clock, say_day, say_whole_day};
use crate::shell::places::{DayNeed, Need, TaskRow, TaskState};
use crate::shell::side::Peek;
use crate::shell::work::{self, At, Face, Job};
use crate::shell::Shell;
use gpui::SharedString;
use zephium_ui::sign::Sign;

/// The most workspaces it offers to go back to.
const LEFT: usize = 3;
/// A free time shorter than this is no time to begin something in.
const FREE: u16 = 30;

/// A workspace to go back to.
pub(super) struct Left {
    pub id: WorkspaceId,
    pub peek: Peek,
    /// Its space where that is another one, and when it was last open.
    pub about: Option<SharedString>,
}

/// What stands on the line before a row's words.
pub(super) enum Mark {
    /// The person's own, which is ticked off here.
    Task(Box<TaskRow>),
    Doer(Face, At),
    Sign(Sign),
}

/// Where a row leads.
#[derive(Clone)]
pub(super) enum Opens {
    Work(ResourceId),
    Task(ResourceId),
    Change(SharedString),
}

/// One line of the day, whoever it is about.
pub(super) struct Row {
    pub when: SharedString,
    /// Its day is over.
    pub late: bool,
    pub mark: Mark,
    pub name: SharedString,
    pub line: SharedString,
    /// What it is, at the end of its line: ready, or for how long.
    pub end: SharedString,
    /// What came of it.
    pub picture: Option<std::sync::Arc<gpui::RenderImage>>,
    pub opens: Opens,
}

pub(super) struct Day {
    pub name: SharedString,
    pub about: SharedString,
    pub now: SharedString,
    pub needs: Vec<Need>,
    /// What the free time until the next hour could be for.
    pub offer: Option<TaskRow>,
    pub until: Option<SharedString>,
    past: Vec<Row>,
    work: Vec<Row>,
    ahead: Vec<Row>,
    any: Vec<Row>,
    pub left: Vec<Left>,
}

impl Day {
    pub fn rows(&self, part: Part) -> &[Row] {
        match part {
            Part::Past => &self.past,
            Part::Work => &self.work,
            Part::Ahead => &self.ahead,
            Part::Any => &self.any,
        }
    }
    /// There is nothing to show under its sentence.
    pub fn is_first(&self) -> bool {
        self.needs.is_empty()
            && self.offer.is_none()
            && self.left.is_empty()
            && [&self.past, &self.work, &self.ahead, &self.any]
                .iter()
                .all(|rows| rows.is_empty())
    }
}

fn mine(task: TaskRow, today: zephium_core::tasks::Date) -> Row {
    let late = task.due.filter(|due| *due < today && !task.is_over());
    let home = task.workspace.as_ref().map(|(_, name)| name.clone());
    let about = [task.space.clone(), home, task.repeat.clone()];
    let about: Vec<_> = about
        .into_iter()
        .flatten()
        .filter(|part| !part.trim().is_empty())
        .collect();
    Row {
        when: match late {
            Some(due) => say_day(due, today).into(),
            None => task.time.clone().unwrap_or_default(),
        },
        late: late.is_some(),
        name: task.title.clone(),
        line: about.join(" · ").into(),
        end: "".into(),
        picture: None,
        opens: Opens::Task(task.id),
        mark: Mark::Task(Box::new(task)),
    }
}

fn theirs(job: Job, face: Face, now: i64) -> Row {
    let end = match job.at {
        At::Ready => "Ready to look at".into(),
        At::Working => job.from.map(|from| lasts(now - from)).unwrap_or_default(),
        _ => "".into(),
    };
    let when = match job.at {
        At::Working => None,
        At::Planned => job.from,
        _ => job.to,
    };
    Row {
        when: when.map(work::hour).unwrap_or_default(),
        late: false,
        name: job.title,
        line: job.line,
        end,
        picture: None,
        opens: Opens::Work(job.id),
        mark: Mark::Doer(face, job.at),
    }
}

/// For how long something goes on, to the minute while that says something.
fn lasts(ms: i64) -> SharedString {
    let m = (ms / 60_000).max(0);
    match (m / 60, m % 60) {
        (0, 0) => "just begun".into(),
        (0, m) => format!("{m} min").into(),
        (h, 0) => format!("{h} h").into(),
        (h, m) if h < 10 => format!("{h} h {m} min").into(),
        (h, _) => format!("{h} h").into(),
    }
}

/// What the day is about, in one sentence.
fn sentence(
    away: Option<SharedString>,
    needs: usize,
    late: usize,
    next: Option<(&str, &str)>,
    still: usize,
    later: Option<(String, usize)>,
) -> String {
    let count = |n, one: &str, many: &str| match n {
        1 => format!("One {one}"),
        n => format!("{n} {many}"),
    };
    let mut parts = Vec::new();
    if let Some(away) = away {
        parts.push(format!("You were away since {away}."));
    }
    if needs > 0 {
        parts.push(count(needs, "thing waits for you.", "things wait for you."));
    } else if late > 0 {
        let words = ["thing is left from before.", "things are left from before."];
        parts.push(count(late, words[0], words[1]));
    } else if let Some((name, time)) = next {
        parts.push(format!("Next is {name} at {time}."));
    } else if still > 0 {
        parts.push(count(still, "thing is for today.", "things are for today."));
    }
    if parts.is_empty() {
        parts.push(match later {
            Some((day, 1)) => format!("Nothing for today. {day}: one thing."),
            Some((day, n)) => format!("Nothing for today. {day}: {n} things."),
            None => "Nothing has to be done today.".into(),
        });
    }
    parts.join(" ")
}

impl Shell {
    pub(super) fn day(&self) -> Day {
        let today = self.today();
        let now = self.minute_now();
        let hour: SharedString = clock(now).into();
        let mut needs = self.waits();
        let waits = needs.len();
        // What stands on this canvas asks there itself.
        needs.retain(|need| {
            need.run
                .is_none_or(|run| self.working.card_of(run).is_none())
        });
        let since = self.away_since();
        let ms = self.clock_ms();

        let mut past = Vec::new();
        let mut running = Vec::new();
        let mut planned = Vec::new();
        for job in self.jobs() {
            let face = self.doer_face(&job.doer);
            match job.at {
                // It is among the questions.
                At::Asks => {}
                // It stands on this canvas itself.
                At::Working if self.working.card_of(job.id).is_some() => {}
                At::Working => running.push(theirs(job, face, ms)),
                At::Planned => planned.push((job.from, theirs(job, face, ms))),
                // It was taken back or stopped: nothing to be told about.
                At::Stopped => {}
                At::Done if job.to < since || since.is_none() => {
                    let ended = job.to.and_then(work::spot).map(|(day, _)| day);
                    if ended == Some(today) && self.work.was_given(job.id) {
                        past.push((job.to, theirs(job, face, ms)));
                    }
                }
                _ => {
                    let picture = self.outcome_picture_of(job.id);
                    let row = Row {
                        picture,
                        ..theirs(job.clone(), face, ms)
                    };
                    past.push((job.to, row))
                }
            }
        }
        let own = self.due_today();
        let (over, open): (Vec<_>, Vec<_>) = own
            .into_iter()
            .filter(|task| !task.agent)
            .partition(|task| task.is_over());
        past.extend(over.into_iter().map(|task| (None, mine(task, today))));
        past.sort_by_key(|(at, _)| (at.is_some(), *at));
        let mut past: Vec<_> = past.into_iter().map(|(_, row)| row).collect();
        past.extend(self.day_changes().into_iter().map(|change: DayNeed| Row {
            when: "".into(),
            late: false,
            mark: Mark::Sign(change.sign),
            name: change.asks.clone(),
            line: change.about.clone(),
            end: "".into(),
            picture: None,
            opens: Opens::Change(change.key().clone()),
        }));

        let late = open.iter().filter(|t| t.due < Some(today)).count();
        let (timed, mut any): (Vec<_>, Vec<_>) = open
            .into_iter()
            .partition(|t| t.time.is_some() && t.due == Some(today));
        // An hour that went by without it stays with what is still to do.
        let (gone, timed): (Vec<_>, Vec<_>) =
            timed.into_iter().partition(|t| t.time < Some(hour.clone()));
        any.splice(0..0, gone);
        let still = any.len();
        let next = timed.first().cloned();
        let free = next.as_ref().and_then(|t| {
            let (h, m) = t.time.as_deref()?.split_once(':')?;
            let at = h.parse::<u16>().ok()? * 60 + m.parse::<u16>().ok()?;
            (at.saturating_sub(now) >= FREE)
                .then(|| t.time.clone())
                .flatten()
        });
        let offer = (needs.is_empty() && (free.is_some() || next.is_none()))
            .then(|| {
                let doing = any.iter().position(|t| t.state == TaskState::Running);
                doing.or((!any.is_empty()).then_some(0))
            })
            .flatten()
            .map(|at| any.remove(at));

        let mut ahead: Vec<_> = timed
            .into_iter()
            .map(|task| (task.time.clone(), mine(task, today)))
            .collect();
        ahead.extend(planned.into_iter().map(|(from, row)| {
            let when = from.map(work::hour);
            (when, row)
        }));
        // What begins after midnight comes after the evening.
        ahead.sort_by_key(|(when, _)| (*when < Some(hour.clone()), when.clone()));

        let left = self.left_off();
        let about = sentence(
            since.map(work::hour),
            waits,
            late,
            next.as_ref()
                .and_then(|t| Some((t.title.as_ref(), t.time.as_deref()?))),
            still,
            self.next_day_with_tasks(),
        );
        let mut day = Day {
            name: say_whole_day(today).into(),
            about: about.into(),
            now: hour,
            needs,
            until: free,
            offer,
            past,
            work: running,
            ahead: ahead.into_iter().map(|(_, row)| row).collect(),
            any: any.into_iter().map(|task| mine(task, today)).collect(),
            left,
        };
        if day.is_first() && self.places.tasks.tasks.is_empty() {
            day.about = "Your tasks and recent work will appear here.".into();
        }
        day
    }

    /// The next day something is planned for, and how much.
    fn next_day_with_tasks(&self) -> Option<(String, usize)> {
        let today = self.today();
        let tasks = self.places.tasks.tasks.iter();
        let ahead = tasks.filter(|t| !t.agent && !t.is_over() && t.due > Some(today));
        let days: Vec<_> = ahead.filter_map(|t| t.due).collect();
        let next = *days.iter().min()?;
        let count = days.iter().filter(|day| **day == next).count();
        Some((say_day(next, today), count))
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
impl Day {
    /// A day with so many of each.
    pub fn made(needs: usize, rows: [usize; 4]) -> Self {
        let [past, work, ahead, any] = rows.map(|n| {
            let row = |i| Row {
                when: "".into(),
                late: false,
                mark: Mark::Sign(Sign::Note),
                name: format!("{i}").into(),
                line: "".into(),
                end: "".into(),
                picture: None,
                opens: Opens::Change("".into()),
            };
            (0..n).map(row).collect::<Vec<_>>()
        });
        let need = |i| {
            Need::new(
                format!("{i}"),
                Sign::Agent,
                "A question that takes its line",
            )
        };
        Self {
            name: "".into(),
            about: "".into(),
            now: "".into(),
            needs: (0..needs).map(need).collect(),
            offer: None,
            until: None,
            past,
            work,
            ahead,
            any,
            left: vec![],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::sentence;

    #[test]
    fn the_day_never_says_nothing_while_something_is_left() {
        let one = "One thing is for today.";
        assert_eq!(sentence(None, 0, 0, None, 1, None), one);
        assert_eq!(
            sentence(None, 0, 0, None, 3, None),
            "3 things are for today."
        );
        assert_eq!(
            sentence(None, 0, 0, None, 0, None),
            "Nothing has to be done today."
        );
        let later = |n| Some(("Tomorrow".to_owned(), n));
        assert_eq!(
            sentence(None, 0, 0, None, 0, later(2)),
            "Nothing for today. Tomorrow: 2 things."
        );
        assert_eq!(sentence(None, 0, 0, None, 1, later(2)), one);
        let next = Some(("Dentist", "09:00"));
        assert_eq!(
            sentence(None, 0, 0, next, 2, None),
            "Next is Dentist at 09:00."
        );
    }
}
