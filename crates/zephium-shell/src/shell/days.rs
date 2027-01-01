//! Each day of Today is a canvas of its own, and stays as it was left. One goes
//! from one to the next with a swipe to the side, the arrows beside its name,
//! the keys for back and forward, or from the sidebar.

use gpui::{Context, SharedString, Window};
use zephium_canvas::model::{Camera, Point, Rect};
use zephium_canvas::Reach;
use zephium_core::tasks::Date;

use super::places::words;
use super::{Place, Shell};
use crate::model::WorkspaceId;

/// Whoever was away for so long comes back to the day it is.
const AWAY: i64 = 30 * 60_000;
/// So much of the view another day comes in from the side.
const ASIDE: f32 = 0.6;

/// How the day in front came there, and when somebody was last at it.
#[derive(Default)]
pub(super) struct Day {
    was_today: bool,
    seen: i64,
    view: Camera,
}

fn now() -> i64 {
    jiff::Timestamp::now().as_millisecond()
}

impl Shell {
    /// Another canvas is in front.
    pub(super) fn came_to_day(&mut self) {
        (self.day.was_today, self.day.seen) = (self.is_today(), now());
    }

    /// Somebody is here: the view goes somewhere, or the window comes and goes.
    pub(super) fn is_at_day(&mut self, view: Option<Camera>) {
        if view.is_none_or(|view| view != self.day.view) {
            self.day.view = view.unwrap_or(self.day.view);
            self.day.seen = now();
        }
    }

    /// Who comes back after midnight finds the day it is, and not the evening
    /// before. While they are still at that, it stays.
    pub(super) fn begin_day(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let writes = self.field.open || self.writes_note(window, cx);
        if let Some(today) = self.day_begins(now()).filter(|_| !writes) {
            self.switch_workspace(today, window, cx);
        }
    }

    fn day_begins(&self, now: i64) -> Option<WorkspaceId> {
        let (today, _) = self.day_now()?;
        let left = self.place == Place::Canvas && self.places.open.is_none();
        let is_over = self.day.was_today && self.day_here().is_some() && !self.is_today();
        (left && is_over && now - self.day.seen >= AWAY).then_some(today)
    }

    /// The day the canvas in front is of. A private window has none: nothing
    /// in it is there tomorrow.
    pub(super) fn day_here(&self) -> Option<Date> {
        let day = self.store.state.canvas.workspace.day;
        day.filter(|_| !self.store.link.private)
    }

    pub(super) fn is_today(&self) -> bool {
        let here = self.store.state.canvas.workspace.id;
        self.day_here().is_some() && self.day_now().is_none_or(|(id, _)| id == here)
    }

    /// The canvas of the day it is.
    fn day_now(&self) -> Option<(WorkspaceId, Date)> {
        let mut rows = self.store.state.places.active.iter();
        rows.find_map(|row| Some((row.id, row.day?)))
    }

    /// What the canvas of a day is called, short where it is not long ago.
    pub(super) fn day_called(&self, day: Date) -> SharedString {
        let today = self.day_now().map_or_else(|| self.today(), |now| now.1);
        let ago = |n: i32| today.add_days(-n) == Some(day);
        if ago(0) {
            return self.tr("Today").into();
        }
        if ago(1) {
            return self.tr("Yesterday").into();
        }
        let whole = words::say_whole_day(day);
        match whole.split_once(',') {
            Some((weekday, _)) if (2..7).any(ago) => weekday.to_owned().into(),
            _ => whole.into(),
        }
    }

    /// The day with something on it that comes before the one in front, or
    /// after it.
    pub(super) fn day_beside(&self, before: bool) -> Option<(WorkspaceId, Date)> {
        let here = self.day_here()?;
        let past = self.store.state.places.days.iter();
        let days = past.map(|day| (day.workspace, day.day));
        let days = days.chain(self.day_now());
        match before {
            true => days.filter(|(_, day)| *day < here).max_by_key(|d| d.1),
            false => days.filter(|(_, day)| *day > here).min_by_key(|d| d.1),
        }
    }

    /// Whether this is a day before the one in front, or one after it.
    pub(super) fn turns_to(&self, id: WorkspaceId) -> Option<bool> {
        let here = self.day_here()?;
        let past = self.store.state.places.days.iter();
        let mut days = past.map(|day| (day.workspace, day.day));
        let day = days.find(|day| day.0 == id).or(self.day_now())?;
        (day.0 == id).then_some(day.1 < here)
    }

    /// Goes to the day before the one in front, or to the one after it.
    /// Whether there is one.
    pub(super) fn turn_day(
        &mut self,
        before: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.place != Place::Canvas {
            return false;
        }
        let Some((day, _)) = self.day_beside(before) else {
            return false;
        };
        // What was drawn past its end is found again where it ends.
        self.canvas.update(cx, |canvas, cx| canvas.end_swipe(cx));
        self.switch_workspace(day, window, cx);
        let aside = self.aside(!before);
        self.canvas.update(cx, |canvas, cx| {
            let mut away = canvas.heading();
            away.pan(aside);
            canvas.glide(away, cx);
        });
        true
    }

    /// Where a day stands that is not in front, at the left or at the right.
    pub(super) fn aside(&self, left: bool) -> Point {
        let by = self.area().view.size.x * ASIDE;
        Point::new(if left { -by } else { by }, 0.)
    }

    /// Whether nothing stands on Today yet. What was said in the chat is not
    /// on the canvas.
    pub(super) fn only_day(&self, cx: &gpui::App) -> bool {
        self.is_today()
            && self.cards().iter().all(|card| self.is_of_chat(card))
            && self.working.is_empty()
            && !self.has_answers()
            && !self.shows_searches(cx)
            && self.answer_layers().all(|layer| layer.read(cx).is_empty())
            && self.flow_layer.read(cx).is_empty()
    }

    /// Nothing was ever done on a day before this one, and it begins as every
    /// new canvas does.
    pub(super) fn is_first_day(&self, cx: &gpui::App) -> bool {
        self.only_day(cx) && !self.has_days(cx)
    }

    /// Tells the canvas how far it goes, and whether another day follows.
    pub(super) fn keep_reach(&self, cx: &mut Context<Self>) {
        let rows = self.rows.laid.rows.iter().map(|row| row.rect);
        let all = rows.reduce(crate::model::union);
        let reach = self.day_here().map(|_| Reach {
            all: all.unwrap_or_else(|| Rect::new(0., 0., 0., 0.)),
            before: self.day_beside(true).is_some(),
            after: self.day_beside(false).is_some(),
        });
        let reach = reach.filter(|reach| reach.before || reach.after);
        self.canvas
            .update(cx, |canvas, cx| canvas.set_reach(reach, cx));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell::bench::run;
    use zephium_core::product::PastDay;

    #[test]
    fn a_new_day_begins_for_who_was_away_and_not_under_their_hand() -> anyhow::Result<()> {
        run(|b| {
            b.update(|s, _, cx| {
                let (evening, day) = s.day_now().expect("the bench opens on Today");
                s.came_to_day();
                let seen = s.day.seen;
                assert_eq!(s.day_begins(seen + AWAY), None, "it is still that day");
                // Midnight.
                let state = std::sync::Arc::make_mut(&mut s.store.state);
                let places = std::sync::Arc::make_mut(&mut state.places);
                let mut active = places.active.clone();
                let morning = WorkspaceId::from(77);
                let row = active.iter_mut().find(|row| row.id == evening).unwrap();
                (row.id, row.day) = (morning, day.add_days(1));
                places.active = active;
                assert!(!s.is_today());
                assert_eq!(s.day_begins(seen + AWAY - 1), None, "they are still at it");
                assert_eq!(s.day_begins(seen + AWAY), Some(morning));
                // The view went somewhere a moment ago.
                let view = s.canvas.read(cx).camera();
                s.is_at_day(Some(Camera::new(view.center + Point::new(9., 0.), 1.)));
                s.day.seen = seen + AWAY;
                assert_eq!(s.day_begins(seen + AWAY + 1), None);
                // Who went back to a day to read it stays there.
                s.day.was_today = false;
                assert_eq!(s.day_begins(seen + 9 * AWAY), None);
            })
        })
    }

    #[test]
    fn one_goes_from_a_day_to_the_ones_that_hold_something() -> anyhow::Result<()> {
        run(|b| {
            b.update(|s, _, cx| {
                let (here, today) = s.day_now().expect("the bench opens on Today");
                let past: Vec<_> = [1, 3, 40]
                    .map(|ago| PastDay {
                        workspace: WorkspaceId::from(ago as u128),
                        day: today.add_days(-ago).unwrap(),
                        about: vec![],
                        done: vec![],
                    })
                    .into();
                let ids: Vec<_> = past.iter().map(|day| day.workspace).collect();
                let days: Vec<_> = past.iter().map(|day| day.day).collect();
                let state = std::sync::Arc::make_mut(&mut s.store.state);
                std::sync::Arc::make_mut(&mut state.places).days = past.into();
                assert!(s.is_today());
                assert_eq!(s.day_beside(true).map(|d| d.0), Some(ids[0]));
                assert_eq!(s.day_beside(false), None);
                assert_eq!(s.turns_to(ids[2]), Some(true));
                assert_eq!(s.turns_to(here), Some(false));
                assert_eq!(s.day_called(today), "Today");
                assert_eq!(s.day_called(days[0]), "Yesterday");
                assert!(!s.day_called(days[1]).contains(','));
                assert!(s.day_called(days[2]).contains(','));
                s.keep_reach(cx);
            })
        })
    }
}
