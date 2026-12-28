//! How the tasks of a list stand under each other.
use super::*;

/// The columns of the board, and what a task becomes in each.
pub(super) const STATES: [(p::TaskState, &str); 4] = [
    (p::TaskState::Ready, "To do"),
    (p::TaskState::Running, "Doing"),
    (p::TaskState::Waiting, "Waiting"),
    (p::TaskState::Done, "Done"),
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Group {
    Doing,
    Waiting,
    Overdue,
    Day(Date),
    Open,
    /// Under a heading of its project, or under none.
    Heading(Option<String>),
    Later,
    Someday,
    Done,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Line {
    Head {
        group: Group,
        count: usize,
        open: bool,
    },
    Task(usize),
    /// Room to drop a task after the last.
    End,
}

/// The day a task is about: when it is planned, or when it has to be done.
pub(crate) fn day(t: &p::TaskSummary) -> Option<Date> {
    t.due.into_iter().chain(t.deadline).min()
}

/// An agent is at it, or waits for an answer.
pub(super) fn works(t: &p::TaskSummary) -> bool {
    use p::TaskState::*;
    !t.state.closed() && matches!(t.run, Some((_, Running | Waiting | NeedsYou)))
}

pub(super) fn column_for(t: &p::TaskSummary) -> usize {
    use p::TaskState::*;
    match t.state {
        Done | Cancelled => 3,
        Waiting => 2,
        Running => 1,
        _ if works(t) => 1,
        Ready | Inbox | NeedsYou => 0,
    }
}

impl Group {
    fn of(t: &p::TaskSummary, list: List, today: Date) -> Option<Self> {
        let column = column_for(t);
        Some(match list {
            _ if column == 3 && !matches!(list, List::Done | List::Trash) => Self::Done,
            List::Today => match day(t) {
                _ if column == 1 || t.state == p::TaskState::NeedsYou => Self::Doing,
                Some(d) if d < today => Self::Overdue,
                Some(d) if d > today => Self::Later,
                _ => Self::Day(today),
            },
            List::Upcoming => Self::Day(day(t)?),
            List::All => [Self::Open, Self::Doing, Self::Waiting][column].clone(),
            List::Project(_) => Self::Heading(t.heading.clone()),
            List::Anytime if t.someday => Self::Someday,
            List::Anytime | List::Someday | List::Done | List::Trash => return None,
        })
    }

    /// Among all there are, whatever list they are in.
    pub(crate) fn by_day(t: &p::TaskSummary, today: Date) -> Self {
        match day(t) {
            _ if works(t) || t.state == p::TaskState::NeedsYou => Self::Doing,
            Some(d) if d < today => Self::Overdue,
            Some(d) => Self::Day(d),
            None if t.someday => Self::Someday,
            None => Self::Open,
        }
    }

    pub(crate) fn rank(&self, projects: Option<&p::TaskProject>) -> (u8, i32) {
        match self {
            Self::Doing => (0, 0),
            Self::Waiting => (1, 0),
            Self::Overdue => (2, 0),
            Self::Day(d) => (3, d.epoch_days()),
            Self::Open => (4, 0),
            Self::Heading(None) => (5, -1),
            Self::Heading(Some(h)) => (
                5,
                projects
                    .and_then(|p| p.headings.iter().position(|v| v == h))
                    .map_or(i32::MAX, |i| i as i32),
            ),
            Self::Later => (6, 0),
            Self::Someday => (7, 0),
            Self::Done => (8, 0),
        }
    }

    /// What came to an end, and what is not for today, starts folded.
    fn starts_open(&self) -> bool {
        !matches!(self, Self::Later | Self::Done)
    }

    pub(super) fn folds(&self) -> bool {
        !matches!(self, Self::Day(_) | Self::Heading(None))
    }

    pub(crate) fn name(&self, today: Date) -> String {
        match self {
            Self::Doing => "Now".into(),
            Self::Waiting => "Waiting".into(),
            Self::Overdue => "Overdue".into(),
            Self::Day(d) if *d == today => "Today".into(),
            Self::Day(d) if today.add_days(1) == Some(*d) => "Tomorrow".into(),
            Self::Day(d) => words::say_whole_day(*d),
            Self::Open => "To do".into(),
            Self::Heading(Some(h)) => h.clone(),
            Self::Heading(None) => String::new(),
            Self::Later => "Later".into(),
            Self::Someday => "Someday".into(),
            Self::Done => "Done".into(),
        }
    }

    /// What a task becomes when it is let go on this.
    pub(super) fn takes(&self, list: List, today: Date) -> Option<Change> {
        Some(match self {
            Self::Doing => Change::MoveTo(p::TaskState::Running),
            Self::Waiting => Change::MoveTo(p::TaskState::Waiting),
            Self::Open => Change::MoveTo(p::TaskState::Ready),
            Self::Overdue => return None,
            Self::Day(d) => Change::Day(Some(*d)),
            Self::Later => Change::Day(today.add_days(1)),
            Self::Someday => Change::Someday,
            Self::Done => Change::Complete,
            Self::Heading(h) => {
                let List::Project(project) = list else {
                    return None;
                };
                Change::Project(Some(project), h.clone())
            }
        })
    }
}

/// Whether the board has it: what the list keeps folded for another day stays
/// away there too.
pub(super) fn on_board(plan: &Planner, t: &p::TaskSummary, today: Date) -> bool {
    Group::of(t, plan.list, today) != Some(Group::Later) || plan.turned.contains(&Group::Later)
}

impl Planner {
    /// Whether the days after it are to be seen under the list: the day has
    /// room, and what comes later isn't unfolded in it.
    pub(super) fn days_ahead(&self, today: Date) -> bool {
        let here = |t: &&p::TaskSummary| {
            let group = Group::of(t, self.list, today);
            !matches!(group, Some(Group::Later | Group::Done))
        };
        self.list == List::Today
            && !self.board
            && self.offset == 0
            && self.filter.is_empty()
            && !self.turned.contains(&Group::Later)
            && self.rows().iter().filter(here).count() <= super::ahead::SHORT
    }
}

pub(super) fn sort(
    rows: &mut [p::TaskSummary],
    list: List,
    projects: &[p::TaskProject],
    today: Date,
) {
    let project = projects.iter().find(|p| List::Project(p.id) == list);
    rows.sort_by_key(|t| Group::of(t, list, today).map(|g| g.rank(project)));
}

pub(super) fn lay(plan: &Planner, today: Date) -> Vec<Line> {
    let rows = plan.rows();
    let ahead = plan.days_ahead(today);
    let mut lines = Vec::with_capacity(rows.len() + 8);
    let mut at = 0;
    while let Some(first) = rows.get(at) {
        let group = Group::of(first, plan.list, today);
        let count = rows[at..]
            .iter()
            .take_while(|t| Group::of(t, plan.list, today) == group)
            .count();
        let open = group
            .as_ref()
            .is_none_or(|g| g.starts_open() != plan.turned.contains(g));
        if ahead && group == Some(Group::Later) {
            at += count;
            continue;
        }
        // Under the name of the day its own tasks need no other name.
        let said = plan.list == List::Today && lines.is_empty();
        let named = |g: &Group| match g {
            Group::Heading(None) => false,
            Group::Day(d) => !(said && *d == today),
            _ => true,
        };
        if let Some(group) = group.filter(named) {
            lines.push(Line::Head { group, count, open });
        }
        if open {
            lines.extend((at..at + count).map(Line::Task));
        }
        at += count;
    }
    if !lines.is_empty() {
        lines.push(Line::End);
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_day_stands_by_what_it_asks_and_folds_what_it_does_not() {
        let today: Date = "2026-12-22".parse().unwrap();
        let task = |n: u128, days: Option<i32>, state| p::TaskSummary {
            project: None,
            id: n.into(),
            title: n.to_string(),
            due: days.and_then(|d| today.add_days(d)),
            time: None,
            deadline: None,
            priority: Default::default(),
            duration: None,
            labels: vec![],
            heading: None,
            someday: false,
            state,
            steps: (0, 0),
            agent: false,
            run: None,
            workspace: None,
            page: None,
        };
        use p::TaskState::*;
        let mut rows = vec![
            task(1, Some(0), Done),
            task(2, Some(3), Ready),
            task(3, Some(0), Ready),
            task(4, Some(-2), Ready),
            task(5, None, Running),
            task(6, Some(0), Cancelled),
        ];
        rows.push(p::TaskSummary {
            run: Some((9.into(), Running)),
            ..task(7, None, Ready)
        });
        sort(&mut rows, List::Today, &[], today);
        let mut plan = Planner {
            page: Some(p::TaskPage {
                rows,
                more: false,
                revision: 0,
            }),
            ..Default::default()
        };
        let say = |plan: &Planner| -> String {
            lay(plan, today)
                .iter()
                .map(|l| match l {
                    Line::Head { group, count, .. } => {
                        format!("{} {count}: ", group.name(today))
                    }
                    Line::Task(i) => format!("{} ", plan.rows()[*i].title),
                    Line::End => ".".into(),
                })
                .collect()
        };
        assert_eq!(say(&plan), "Now 2: 5 7 Overdue 1: 4 Today 1: 3 Done 2: .");
        // Unfolded once, what comes later stands in the list again.
        plan.turned = vec![Group::Later];
        assert_eq!(
            say(&plan),
            "Now 2: 5 7 Overdue 1: 4 Today 1: 3 Later 1: 2 Done 2: ."
        );
        plan.turned = vec![Group::Done, Group::Overdue];
        assert_eq!(say(&plan), "Now 2: 5 7 Overdue 1: Today 1: 3 Done 2: 1 6 .");
    }
}
