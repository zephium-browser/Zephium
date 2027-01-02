//! What tells one workspace from another at a glance: its picture, and what
//! is going on in it. Those nobody was in for weeks step back into one row.

use super::*;
use zephium_ui::parts::Cover;
use zephium_ui::tokens::People;

/// So long without a visit, and a workspace steps back.
const LONG: i64 = 14 * DAY;
const DAY: i64 = 24 * 60 * 60 * 1000;
/// Fewer of them than this stay where they are.
const SOME: usize = 3;
/// The row of those that stepped back. No month has this number.
const RESTING: u32 = 0;

/// How much something matters in a workspace, the most first.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(in crate::shell) enum Matters {
    Waits,
    Failed,
    Works,
    Timed,
    Due,
    Finished,
}

impl Shell {
    /// Reads the pictures of the workspaces that are listed. They were kept
    /// when their pages were last seen.
    pub(super) fn read_covers(&mut self, cx: &mut Context<Self>) {
        if self.store.link.private {
            return;
        }
        let places = &self.store.state.places.active;
        let pages = places.iter().filter(|row| row.day.is_none());
        let pages: Vec<_> = pages
            .map(|row| (row.id, row.found, row.page.clone()))
            .collect();
        // A picture of what it is about says more than a page does.
        let read = pages.into_iter().filter_map(|(id, found, page)| {
            let found = found.and_then(|card| self.found_picture(card, cx));
            let picture = found.or_else(|| self.kept_picture(&page?, true, cx))?;
            Some((id, picture))
        });
        self.side.covers = read.collect();
    }

    pub(super) fn cover(&self, w: &WorkspaceRow, name: &SharedString) -> Cover {
        let id = u128::from_be_bytes(w.id.bytes());
        let first = name.trim().chars().next();
        let mut cover = Cover {
            sign: None,
            picture: None,
            mark: None,
            letter: first
                .map(|c| c.to_uppercase().collect::<String>())
                .unwrap_or_default()
                .into(),
            tone: People::of((id % u128::from(People::COUNT)) as u8),
        };
        match self.workspace_lead(w, name) {
            Lead::Sign(sign) => cover.sign = Some(sign),
            lead => {
                let kept = || self.side.covers.get(&w.id).cloned();
                cover.picture = self.came_of(w.id).or_else(kept);
                if let Lead::Picture(mark) = lead {
                    cover.mark = Some(mark);
                }
            }
        }
        cover
    }

    /// The picture of what came of the last work there.
    fn came_of(&self, id: WorkspaceId) -> Option<Arc<gpui::RenderImage>> {
        let tasks = self.places.tasks.tasks.iter();
        let here = tasks.filter(|t| t.workspace.as_ref().is_some_and(|w| w.0 == id));
        let came = here.filter_map(|t| t.outcome.as_ref());
        let last = came.max_by_key(|of| of.ended_ms)?;
        last.picture.clone()
    }

    /// The one thing that matters most in a workspace now, in its own words:
    /// what waits for the person, who works there, what is due today.
    pub(in crate::shell) fn going_on(&self, id: WorkspaceId) -> Option<(Matters, SharedString)> {
        let today = self.today();
        let tasks = self.places.tasks.tasks.iter();
        let here = tasks.filter(|t| t.workspace.as_ref().is_some_and(|w| w.0 == id));
        let said = |t: &TaskRow| match t.detail.is_empty() {
            true => t.title.clone(),
            false => t.detail.clone(),
        };
        // A result nobody looked at for days is not what goes on.
        let since = i64::from(today.epoch_days() - 1) * DAY;
        let ended = |t: &TaskRow| {
            let ended = t.outcome.as_ref().and_then(|of| of.ended_ms);
            ended.is_some_and(|ended| ended >= since)
        };
        let told = here.filter_map(|t| {
            Some(match t.state {
                TaskState::Waiting => (Matters::Waits, said(t)),
                TaskState::Failed if t.run => (
                    Matters::Failed,
                    format!("Couldn’t finish: {}", t.title).into(),
                ),
                TaskState::Running if t.run => (Matters::Works, said(t)),
                _ if !t.run
                    && t.due == Some(today)
                    && t.state != TaskState::Done
                    && self.uses(crate::shell::tools::Tool::Tasks) =>
                {
                    match &t.time {
                        Some(time) => (Matters::Timed, format!("{time} {}", t.title).into()),
                        None => (Matters::Due, format!("Today: {}", t.title).into()),
                    }
                }
                // What came of it. The name over this line says what was asked.
                TaskState::Done if t.fresh && ended(t) => {
                    let came = t.outcome.as_ref().map(|of| &of.line);
                    let is_said = |line: &&SharedString| {
                        let line = line.trim().to_lowercase();
                        !line.is_empty() && line != t.title.trim().to_lowercase()
                    };
                    let came = came.filter(is_said).cloned();
                    let done = || self.tr("Finished").into();
                    (Matters::Finished, came.unwrap_or_else(done))
                }
                _ => return None,
            })
        });
        told.min_by_key(|(matters, _): &(Matters, SharedString)| *matters)
    }

    /// Those that nobody was in for weeks and nothing goes on in, in one row
    /// at the end of the others.
    pub(super) fn rest_unused(&self, rows: &mut Vec<SidebarRow>) {
        let now = i64::from(self.today().epoch_days()) * DAY;
        let places = &self.store.state.places;
        let rests = |row: &SidebarRow| {
            let RowKey::Workspace(id) = row.key else {
                return false;
            };
            let id = WorkspaceId::from(id);
            let known = places.active.iter().find(|row| row.id == id);
            let been = places.visits.get(&id).copied();
            let been = been.max(known.and_then(|row| row.opened_ms));
            row.moves
                && row.run.is_none()
                && Some(id) != self.workspace()
                && self
                    .going_on(id)
                    .is_none_or(|(matters, _)| matters == Matters::Finished)
                && been.is_some_and(|been| now - been > LONG)
        };
        if rows.iter().filter(|row| rests(row)).count() < SOME {
            return;
        }
        let (back, stay): (Vec<_>, Vec<_>) = rows.drain(..).partition(rests);
        *rows = stay;
        let key = RowKey::Month(RESTING);
        let mut row = SidebarRow::new(key, self.tr("Not used lately"), Lead::Sign(Sign::Canvas));
        row.arrow = Some(self.side.months.contains(&RESTING));
        row.end = Some(back.len().to_string().into());
        row.inside = back;
        for inside in &mut row.inside {
            // There they are plain rows again.
            inside.cover = None;
        }
        rows.push(row);
    }
}
