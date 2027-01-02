//! The names of the rows that began further to the left, at the left edge of
//! the canvas. Each stands in the free room over its row and nowhere else: it
//! never lies on what one reads, and goes with that room out of sight.

use gpui::{
    div, px, Context, Entity, InteractiveElement as _, IntoElement, ParentElement as _, Render,
    Role, SharedString, StatefulInteractiveElement as _, Styled as _, WeakEntity, Window,
};
use zephium_canvas::model::rows::APART;
use zephium_canvas::model::{Camera, Id, Rect};
use zephium_canvas::Canvas;
use zephium_ui::parts::{Button, ButtonSize, Name};
use zephium_ui::sign::Sign;
use zephium_ui::tokens::{size, space, text};

use super::{Place, Shell};

/// A beginning is so wide at the most, and out of sight with half of that.
const BEGINS: f32 = 480.;
/// A row whose beginning is out of sight.
pub(super) struct Begun {
    id: Id,
    name: SharedString,
    /// Where its name lies in the view, and how much of it is there.
    top: f32,
    pub(super) seen: f32,
}

pub(super) struct EdgeLayer {
    shell: WeakEntity<Shell>,
    frame: Entity<(Camera, Rect)>,
}

impl EdgeLayer {
    pub fn new(shell: WeakEntity<Shell>, canvas: &Entity<Canvas>, cx: &Context<Self>) -> Self {
        let frame = canvas.read(cx).projection.frame.clone();
        Self { shell, frame }
    }
}

impl Render for EdgeLayer {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (camera, view) = *self.frame.read(cx);
        let root = div().id("row-names").absolute().inset_0();
        let Some(shell) = self.shell.upgrade() else {
            return root;
        };
        let shell = shell.read(cx);
        let left = shell.area().free.origin.x - view.origin.x;
        let rows: Vec<_> = shell.begun_before(camera, cx);
        if rows.is_empty() {
            return root;
        }
        let names = rows.into_iter().map(|row| {
            let shell = self.shell.clone();
            let id = row.id;
            let (name, _) = Name::seen(&row.name, text::label(), size::peek() * 0.8, cx);
            let key = SharedString::from(format!("row-{id}"));
            let button = Button::new(key, name)
                .sign(Sign::Back)
                .size(ButtonSize::Small)
                .spoken(format!("To the beginning of {}", row.name))
                .on_press(move |_, cx| {
                    let _ = shell.update(cx, |shell, cx| shell.go_to_beginning(id, cx));
                });
            div()
                .absolute()
                .left(px(left) + space::s8())
                .top(px(row.top - view.origin.y))
                .opacity(row.seen)
                .child(button)
        });
        let names: Vec<_> = names.collect();
        root.role(Role::Group)
            .aria_label("Rows that begin further left")
            .children(names)
    }
}

/// So much of the view is free over a row that has its name there.
pub(super) fn room_for_name() -> f32 {
    f32::from(size::control_s()) + f32::from(space::s4()) * 2.
}

impl Shell {
    pub(super) fn begun_before(&self, camera: Camera, cx: &gpui::App) -> Vec<Begun> {
        if self.place != Place::Canvas || self.whole.read(cx).is_seen() {
            return Vec::new();
        }
        let area = self.area();
        let (from, end) = (area.free.origin, area.free.end());
        let high = f32::from(size::control_s());
        let (air, near) = (f32::from(space::s8()), f32::from(space::s4()));
        // Further away there is no room for a name between two rows.
        let room = APART * camera.zoom();
        if room < high + air * 2. {
            return Vec::new();
        }
        let (left, wide) = (from.x + air, f32::from(size::peek()));
        let placed = self.rows.order.iter().filter(|row| row.put.is_some());
        let placed = placed.flat_map(|row| &row.things);
        let placed: Vec<_> = placed
            .filter_map(|thing| self.rows.laid.things.get(&thing.id))
            .map(|at| camera.project(*at, area.view))
            .collect();
        let rows = self.rows.order.iter().filter(|row| row.put.is_none());
        let begun = rows.filter_map(|row| {
            let all = camera.project(self.rows.laid.row(row.id)?.rect, area.view);
            // Between the two rows, or under the field as long as it fits there.
            let between = all.origin.y - (room + high) / 2.;
            let top = between.max((from.y + near).min(all.origin.y - high - near));
            if top < from.y || top > end.y {
                return None;
            }
            let own = Rect::new(left, top, wide, high);
            if placed.iter().any(|at| at.overlaps(own)) {
                return None;
            }
            let first = self.rows.laid.things.get(&row.things.first()?.id)?;
            let first = camera.project(*first, area.view);
            let out = (from.x - first.origin.x) / (first.size.x.min(BEGINS) * 0.5);
            // It comes with the last of the beginning that goes.
            let seen = ((out - 0.8) / 0.2).clamp(0., 1.) * ((top - from.y) / near).min(1.);
            if seen <= 0. {
                return None;
            }
            let name = self.row_called(row, cx)?;
            // The same was looked for again in it. Its day tells the first.
            let cards = self.cards_in(row);
            let (first, others) = cards.split_first()?;
            let again = others.iter().any(|card| self.card_row(card).name == name);
            let day = again.then(|| super::search::made_when(first.id));
            let day = day.filter(|day| !day.is_empty());
            let name = day.map_or(name, |day| format!("Earlier, {day}").into());
            Some(Begun {
                id: row.id,
                name,
                top,
                seen,
            })
        });
        begun.collect()
    }

    /// Back along the row to what it began with.
    fn go_to_beginning(&mut self, row: Id, cx: &mut Context<Self>) {
        let order = self.rows.order.iter().find(|r| r.id == row);
        let Some(to) = order.and_then(|row| self.view_at(row.things.first()?.id)) else {
            return;
        };
        self.canvas.update(cx, |canvas, cx| {
            canvas.touch();
            canvas.glide(to, cx);
        });
    }
}

#[cfg(test)]
mod tests {
    use zephium_canvas::model::Point;

    use super::*;
    use crate::shell::bench::run;
    use crate::shell::rows::tests::{asks, draw};

    #[test]
    fn a_row_says_its_name_once_its_beginning_is_out_of_sight() -> anyhow::Result<()> {
        run(|b| {
            for words in ["obsidian", "inception"] {
                asks(b, words)?;
            }
            let names = |s: &Shell, cx: &gpui::App| {
                let rows = s.begun_before(s.canvas.read(cx).camera(), cx);
                rows.into_iter().map(|row| row.id).collect::<Vec<_>>()
            };
            let first = b.read(|s| s.rows.laid.rows[0]);
            b.update(|s, _, cx| {
                let to = s.view_of(&first, first.rect);
                s.canvas.update(cx, |c, cx| c.set_camera(to, cx));
            })?;
            draw(b)?;
            assert_eq!(b.update(|s, _, cx| names(s, cx))?, []);
            b.update(|s, _, cx| {
                s.canvas.update(cx, |c, cx| {
                    let mut to = c.heading();
                    to.pan(Point::new(-900., APART));
                    c.set_camera(to, cx);
                });
            })?;
            draw(b)?;
            assert!(b.update(|s, _, cx| names(s, cx))?.contains(&first.id));
            b.update(|s, _, cx| s.go_to_beginning(first.id, cx))?;
            for _ in 0..12 {
                b.cx.advance_clock(zephium_ui::motion::FADE);
                draw(b)?;
            }
            assert_eq!(b.update(|s, _, cx| names(s, cx))?, []);
            Ok(())
        })
    }
}
