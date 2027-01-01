//! A subject that has just become a workspace: each thing it is made of by
//! itself, under the day it is from, so that one sees what came together.
//! Only this once. Later it is one row, and one cover.

use zephium_core::product::Date;
use zephium_ui::parts::cover::Seen;

use super::before::Before;
use super::gather::Subject;
use super::Shell;
use crate::model::{Card, CardKind, GroupId};
use crate::shell::{camera, canvas_id, places::words, Point};

/// Which day each part of it is from.
pub(in crate::shell) type Days = Vec<(GroupId, Date)>;

impl Shell {
    /// Spreads it out, each thing from where it stands in the row.
    pub(in crate::shell) fn show_together(&mut self, of: Days, cx: &mut gpui::Context<Self>) {
        let Some(all) = self.all_of_it() else { return };
        let far = camera::fit(all.expand(Point::new(32., 32.)), self.area(), 0.05, 1.);
        self.rows.together = Some(of);
        self.show_covers(far, self.reduce(), cx);
    }

    /// The days it is from, the last one first as everywhere.
    pub(super) fn things_by_day(&self, of: &Days, cx: &gpui::App) -> Vec<Before> {
        let mut days: Vec<Date> = of.iter().map(|(_, day)| *day).collect();
        days.sort_unstable();
        days.dedup();
        let last = days.last().copied();
        let cards: Vec<&Card> = (self.rows.order.iter())
            .flat_map(|row| self.cards_in(row))
            .collect();
        let of_day = |card: &Card| {
            let own = of.iter().find(|(group, _)| *group == card.group);
            own.map(|(_, day)| *day).or(last)
        };
        let days = days.into_iter().rev().map(|day| {
            let own = cards.iter().filter(|card| of_day(card) == Some(day));
            let things = own.filter_map(|card| self.thing_alone(card, cx)).collect();
            Before {
                day: None,
                name: self.weekday_called(day),
                date: words::say_date_only(day).into(),
                things,
            }
        });
        days.filter(|day| !day.things.is_empty()).collect()
    }

    fn thing_alone(&self, card: &Card, cx: &gpui::App) -> Option<Subject> {
        let mut subject = self.cover_alone(card.id, cx)?;
        let at = self.rows.laid.things.get(&canvas_id(card.id)).copied();
        subject.from = match card.kind {
            CardKind::Search(_) => self.picture_of_search(card.id, cx).or(at),
            _ => at,
        };
        // A page is known by what was seen of it, and its day stands over it.
        subject.when = Default::default();
        subject.there = subject.there.or_else(|| {
            let layer = self.layer_of(card.id, cx)?;
            let first = layer.read(cx).covers(1).into_iter().next();
            first.map(Seen::picture)
        });
        Some(subject)
    }
}

#[cfg(test)]
mod tests {
    use crate::shell::bench::run;
    use crate::shell::canvas_id;
    use crate::shell::rows::tests::{asks, draw};

    #[test]
    fn what_came_together_is_seen_by_its_days_once() -> anyhow::Result<()> {
        run(|b| {
            let first = asks(b, "inception movie")?;
            let second = asks(b, "descale a kettle")?;
            let of = b.read(|s| {
                let (today, before) = (s.today(), s.today().add_days(-1).unwrap());
                let group = |id| s.card(id).unwrap().group;
                vec![(group(first), before), (group(second), today)]
            });
            b.update(|s, _, cx| s.show_together(of, cx))?;
            draw(b)?;
            let ids = |b: &mut crate::shell::bench::Bench| {
                b.update(|s, _, cx| {
                    let layer = s.whole.read(cx);
                    let ids = layer.subjects.iter().map(|subject| subject.id);
                    (layer.days.len(), ids.collect::<Vec<_>>())
                })
            };
            // The last day is first, and each thing stands by itself.
            assert_eq!(ids(b)?, (2, vec![canvas_id(second), canvas_id(first)]));
            b.update(|s, _, cx| s.leave_covers(Some(canvas_id(first)), cx))?;
            for _ in 0..30 {
                b.cx.advance_clock(zephium_ui::motion::FADE);
                b.cx.update_window(b.window, |_, w, cx| w.simulate_next_frame(cx))?;
                draw(b)?;
            }
            b.update(|s, _, cx| {
                let now = s.canvas.read(cx).heading();
                let at = s.rows.laid.things[&canvas_id(first)];
                assert!(crate::shell::camera::sees(now, at, s.area()));
                // From now on it is as every other workspace.
                s.show_far(true, cx);
            })?;
            let rows = b.read(|s| s.rows.order.iter().map(|row| row.id).collect::<Vec<_>>());
            assert_eq!(ids(b)?, (0, rows));
            Ok(())
        })
    }
}
