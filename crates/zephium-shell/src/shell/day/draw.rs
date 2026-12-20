//! How the day's sheet looks.

use std::sync::Arc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    canvas, div, px, AnyElement, Context, Corners, Div, InteractiveElement as _, IntoElement,
    MouseButton, ParentElement, Pixels, Render, Role, SharedString, Stateful,
    StatefulInteractiveElement as _, Styled, Window,
};
use zephium_canvas::model::{Point, Rect};
use zephium_ui::material::focus_ring;
use zephium_ui::parts::card::{close_at, frame, pane, pane_corner, piece_at, Hold};
use zephium_ui::parts::{Check, Checked, RunMark, RunState, Tone, Typed as _};
use zephium_ui::sign::{Glyph, Sign};
use zephium_ui::tokens::{radius, size, space, text, ActiveLook as _, Look, Near, Step};

use super::example::{self, Album};
use super::gather::{Day, Done, Left, Start};
use super::plan::{listed, Item, RESULTS};
use super::DayLayer;
use crate::shell::paint;
use crate::shell::places::words::say_day;
use crate::shell::places::{DayNeed, TaskRow, TaskState};

/// How wide a finished thing's picture is, as a part of its height.
const PICTURE: f32 = 1.15;

/// Places things of the sheet in the window.
#[derive(Clone, Copy)]
struct Sheet {
    look: Look,
    near: Near,
    /// The sheet's corner in the canvas's room.
    at: Point,
}

impl Sheet {
    fn place(&self, rect: Rect) -> Div {
        let near = |length: f32| self.near.of(px(length));
        div()
            .absolute()
            .left(px(self.at.x) + near(rect.origin.x))
            .top(px(self.at.y) + near(rect.origin.y))
            .w(near(rect.size.x))
            .h(near(rect.size.y))
    }

    fn line(&self, words: impl Into<SharedString>, step: Step, ink: gpui::Hsla) -> Div {
        div()
            .one_line()
            .step(self.near.step(step))
            .text_color(ink)
            .child(words.into())
    }

    /// The room a mark stands in at the head of a row.
    fn slot(&self, mark: impl IntoElement) -> Div {
        div()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(self.near.of(size::control_s()))
            .child(mark)
    }

    /// A row's mark, its words over each other and what stands at its end.
    fn row(
        &self,
        mark: impl IntoElement,
        name: SharedString,
        over: bool,
        about: Option<SharedString>,
        end: Option<(SharedString, gpui::Hsla)>,
    ) -> Div {
        let Self { look, near, .. } = *self;
        div()
            .size_full()
            .flex()
            .items_center()
            .gap(near.of(space::s8()))
            .px(near.of(space::s8()))
            .child(self.slot(mark))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(self.line(
                        name,
                        text::label(),
                        if over {
                            look.ink.tertiary
                        } else {
                            look.ink.primary
                        },
                    ))
                    .children(
                        about
                            .filter(|about| !about.is_empty())
                            .map(|about| self.line(about, text::small(), look.ink.tertiary)),
                    ),
            )
            .children(
                end.map(|(end, ink)| self.line(end, text::small(), ink).flex_none().figures()),
            )
    }

    fn need(&self, need: &DayNeed) -> Div {
        let mark = self.near.of(size::mark());
        let mark = match need.tone {
            Tone::Wait => RunMark::new(RunState::Waiting)
                .size(mark)
                .into_any_element(),
            Tone::Bad => RunMark::new(RunState::Failed).size(mark).into_any_element(),
            Tone::Plain | Tone::Good => Glyph::new(need.sign)
                .size(self.near.of(size::icon_m()))
                .color(self.look.ink.secondary)
                .into_any_element(),
        };
        self.row(
            mark,
            need.asks.clone(),
            false,
            Some(need.about.clone()),
            None,
        )
    }

    fn task(&self, task: &TaskRow, mark: AnyElement, today: zephium_core::tasks::Date) -> Div {
        let home = task.workspace.as_ref().map(|(_, name)| name.clone());
        let about = [task.space.clone(), home, task.repeat.clone()];
        let about: Vec<_> = about
            .into_iter()
            .flatten()
            .filter(|part| !part.trim().is_empty())
            .collect();
        let late = task.due.filter(|due| *due < today && !task.is_over());
        let end = match late {
            Some(due) => Some((say_day(due, today).into(), self.look.status.wait.text)),
            None => task
                .time
                .clone()
                .map(|time| (time, self.look.ink.secondary)),
        };
        let name = task.title.clone();
        self.row(
            mark,
            name,
            task.is_over(),
            Some(about.join(" · ").into()),
            end,
        )
    }

    /// The line that leads to the rest of a list.
    fn rest(&self, words: String) -> Div {
        let mark = Glyph::new(Sign::More)
            .size(self.near.of(size::icon_m()))
            .color(self.look.ink.tertiary);
        let words = self.line(words, text::body(), self.look.ink.secondary);
        div()
            .size_full()
            .flex()
            .items_center()
            .gap(self.near.of(space::s8()))
            .px(self.near.of(space::s8()))
            .child(self.slot(mark))
            .child(words)
    }

    /// Finished work: its picture, its name and what came of it.
    fn done(&self, done: &Done, high: Pixels, hold: Hold) -> Div {
        let Self { look, near, .. } = *self;
        let inside = high - frame() * 2.;
        let corner = near.of(pane_corner());
        let picture = done.picture.clone().map(|picture| {
            let shown = canvas(
                |_, _, _| {},
                move |at, _, window, _| {
                    paint::cover(window, at, Corners::all(corner), picture.clone())
                },
            )
            .w(near.of((inside.min(size::kept() - space::s16()) * PICTURE).round()))
            .h(near.of(inside));
            pane(shown, corner, &look)
        });
        let outcome = done.task.outcome.clone().unwrap_or_default();
        // Work that says nothing about itself is told by its name alone.
        let line = Some(outcome.line).filter(|line| *line != done.task.title);
        let home = done.task.workspace.as_ref().map(|(_, name)| name.clone());
        let foot = [done.task.space.clone(), home, outcome.when];
        let foot: Vec<_> = foot
            .into_iter()
            .flatten()
            .filter(|part| !part.trim().is_empty())
            .collect();
        let words = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .h_full()
            .px(near.of(space::s12()))
            .py(near.of(space::s8()))
            .gap(near.of(space::s2()))
            .child(self.line(done.task.title.clone(), text::label(), look.ink.primary))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .step(near.step(text::small()))
                    .text_color(look.ink.secondary)
                    .lines(super::plan::RESULT_LINES)
                    .children(line),
            )
            .child(self.line(foot.join(" · "), text::caption(), look.ink.tertiary));
        let tile = piece_at(hold, near, &look)
            .size_full()
            .flex_row()
            .p(near.of(frame()))
            .children(picture)
            .child(words);
        close_at(tile, hold, near, &look)
    }

    fn left(&self, left: &Left, wide: Pixels, hold: Hold) -> Div {
        left.peek
            .tile(wide, left.about.clone(), hold, self.near, &self.look)
    }

    /// An example of what Zephium does, with the words it starts from.
    fn start(&self, start: Start, album: Option<Arc<Album>>, hold: Hold) -> Div {
        let Self { look, near, .. } = *self;
        let (name, words) = start.words();
        let corner = near.of(pane_corner());
        let picture = pane(
            example::picture(start, album, look).size_full(),
            corner,
            &look,
        )
        .flex_1()
        .min_h_0()
        .rounded(corner)
        .bg(look.tone.well);
        let tile = piece_at(hold, near, &look)
            .size_full()
            .p(near.of(frame()))
            .child(picture)
            .child(
                div()
                    .flex()
                    .flex_none()
                    .flex_col()
                    .gap(near.of(space::s2()))
                    .p(near.of(space::s8()))
                    .child(self.line(name, text::label(), look.ink.primary))
                    .child(self.line(words, text::small(), look.ink.tertiary)),
            );
        close_at(tile, hold, near, &look)
    }
}

impl DayLayer {
    /// Reads the pictures of the examples for a first day and lets them go
    /// after it.
    pub(super) fn keep_album(&mut self, shown: bool, window: &mut Window, cx: &mut Context<Self>) {
        if !shown {
            if let Some(album) = self.album.take() {
                album.forget(window, cx);
            }
        } else if self.album.is_none() {
            self.album = Album::read(cx).map(Arc::new);
        }
    }

    /// Something that can be chosen, in its place.
    fn choice(&self, sheet: &Sheet, at: Rect, item: Item, cx: &mut Context<Self>) -> Stateful<Div> {
        let shell = self.shell.clone();
        let (kind, number) = match item {
            Item::Need(i) => ("day-need", i),
            Item::MoreNeeds => ("day-needs", 0),
            Item::Task(i) => ("day-task", i),
            Item::MoreTasks => ("day-tasks", 0),
            Item::MoreDone => ("day-results", 0),
            Item::Done(i) => ("day-done", i),
            Item::Left(i) => ("day-left", i),
            Item::Start(i) => ("day-start", i),
        };
        sheet
            .place(at)
            .id((kind, number))
            .role(Role::Button)
            .on_hover(cx.listener(move |this, over: &bool, _, cx| this.point_at(item, *over, cx)))
            // The canvas below would begin a selection.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(move |_, window, cx| {
                let _ = shell.update(cx, |shell, cx| shell.take(item, window, cx));
            })
    }

    /// A row as the pointer or the keys leave it.
    fn on_row(&self, row: Div, item: Item, sheet: &Sheet) -> Div {
        let corner = sheet.near.of(radius::groove());
        let here = self.here == Some(item);
        row.relative()
            .rounded(corner)
            .when(here, |row| row.bg(sheet.look.fill.quiet))
            .when(here && self.by_keys, |row| {
                row.child(focus_ring(corner, &sheet.look))
            })
    }

    fn hold(&self, item: Item) -> Hold {
        let here = self.here == Some(item);
        Hold {
            chosen: here && self.by_keys,
            over: here,
            ..Default::default()
        }
    }

    /// The box of a person's task, the mark of an agent's.
    fn mark(&self, task: &TaskRow, sheet: &Sheet) -> AnyElement {
        if task.agent {
            return Glyph::new(Sign::Agent)
                .size(sheet.near.of(size::icon_m()))
                .color(sheet.look.ink.secondary)
                .into_any_element();
        }
        let (shell, id) = (self.shell.clone(), task.id);
        let checked = if task.state == TaskState::Done {
            Checked::Yes
        } else {
            Checked::No
        };
        Check::new(
            zephium_ui::element_id(b"day-", u128::from_be_bytes(id.bytes())),
            format!("Done: {}", task.title),
            checked,
        )
        .bare()
        .near(sheet.near)
        .on_change(move |_, window, cx| {
            let _ = shell.update(cx, |shell, cx| shell.toggle_task(id, window, cx));
        })
        .into_any_element()
    }

    fn item(
        &self,
        (item, at): (Item, Rect),
        day: &Day,
        today: zephium_core::tasks::Date,
        sheet: &Sheet,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let hold = self.hold(item);
        let (spoken, body): (SharedString, Div) = match item {
            Item::Need(i) => {
                let need = day.needs.get(i)?;
                let row = self.on_row(sheet.need(need), item, sheet);
                (need.asks.clone(), row)
            }
            Item::Task(i) => {
                let task = day.tasks.get(i)?;
                let row = sheet.task(task, self.mark(task, sheet), today);
                (task.title.clone(), self.on_row(row, item, sheet))
            }
            Item::MoreNeeds | Item::MoreTasks | Item::MoreDone => {
                let rest = match item {
                    Item::MoreNeeds => day.needs.len() - listed(day.needs.len()).0,
                    Item::MoreTasks => day.tasks.len() - listed(day.tasks.len()).0,
                    _ => day.done.len().saturating_sub(RESULTS),
                };
                let words = format!("{rest} more");
                let row = self.on_row(sheet.rest(words.clone()), item, sheet);
                (words.into(), row)
            }
            Item::Done(i) => {
                let done = day.done.get(i)?;
                let tile = sheet.done(done, px(at.size.y), hold);
                (done.task.title.clone(), tile)
            }
            Item::Left(i) => {
                let left = day.left.get(i)?;
                let tile = sheet.left(left, px(at.size.x), hold);
                (left.peek.name.clone(), tile)
            }
            Item::Start(i) => {
                let start = *day.starts.get(i)?;
                (
                    start.words().0.into(),
                    sheet.start(start, self.album.clone(), hold),
                )
            }
        };
        let choice = self.choice(sheet, at, item, cx);
        Some(choice.aria_label(spoken).child(body).into_any_element())
    }
}

impl Render for DayLayer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let root = div().absolute().inset_0();
        // The shell supplies the sheet. Camera changes only reproject it.
        let _ = self.shell.read_with(cx, |_, _| ());
        let Some(sheet) = self.sheet.clone() else {
            return root;
        };
        let (day, plan, today, corner) = (&sheet.day, &sheet.plan, sheet.today, sheet.corner);
        let (camera, view) = *self.frame.read(cx);
        if view.size.x < 1. {
            return root;
        }

        let on_screen = camera.project(
            Rect::new(corner.x, corner.y, plan.size.x, plan.size.y),
            view,
        );
        let room = Rect::new(0., 0., view.size.x, view.size.y);
        let at = on_screen.origin - view.origin;
        if !Rect::new(at.x, at.y, on_screen.size.x, on_screen.size.y).overlaps(room) {
            return root;
        }
        self.keep_album(!day.starts.is_empty(), window, cx);
        let sheet = Sheet {
            look: cx.look(),
            near: Near(camera.zoom()),
            // Text stays sharp on whole points.
            at: Point::new(at.x.round(), at.y.round()),
        };
        let (look, near) = (sheet.look, sheet.near);
        let high = f32::from(text::heading().line + space::s4() + text::body().line);
        let visible = camera.visible(view);
        let sees = |r: Rect| visible.overlaps(r.translated(corner));
        let header = Rect::new(0., 0., plan.size.x, high);
        let title = sees(header).then(|| {
            sheet
                .place(header)
                .flex()
                .flex_col()
                .gap(near.of(space::s4()))
                .child(
                    sheet
                        .line(day.name.clone(), text::heading(), look.ink.primary)
                        .id("day-name")
                        .role(Role::Heading)
                        .aria_label(day.name.clone()),
                )
                .child(sheet.line(day.about.clone(), text::body(), look.ink.tertiary))
        });
        let lists = plan
            .lists
            .iter()
            .filter(|(at, _)| sees(*at))
            .map(|(at, name)| {
                let hold = Hold::default();
                let piece = piece_at(hold, near, &look).size_full().child(
                    sheet
                        .line(*name, text::label(), look.ink.secondary)
                        .pl(near.of(space::s16()))
                        .pt(near.of(space::s12())),
                );
                sheet.place(*at).child(close_at(piece, hold, near, &look))
            });
        let heads = plan
            .heads
            .iter()
            .filter(|(at, _)| sees(*at))
            .map(|(at, name)| {
                let words = sheet.line(*name, text::label(), look.ink.secondary);
                sheet.place(*at).child(words)
            });
        let lists: Vec<_> = lists.chain(heads).collect();
        let items: Vec<_> = plan
            .items
            .iter()
            .filter(|(_, r)| sees(*r))
            .filter_map(|placed| self.item(*placed, day, today, &sheet, cx))
            .collect();
        root.children(title).children(lists).children(items)
    }
}
