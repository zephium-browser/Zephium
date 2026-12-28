//! How the day's sheet looks.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    canvas, div, px, AnyElement, Context, Div, InteractiveElement as _, IntoElement, MouseButton,
    ParentElement, Pixels, Render, Role, SharedString, Stateful, StatefulInteractiveElement as _,
    Styled, Window,
};
use zephium_canvas::model::{Point, Rect};
use zephium_ui::material::focus_ring;
use zephium_ui::parts::card::{close_at, pane, piece_at, Hold};
use zephium_ui::parts::{Button, Stand, StandButton, StandMark, Typed as _};
use zephium_ui::sign::{Glyph, Sign};
use zephium_ui::tokens::{line, radius, size, space, text, ActiveLook as _, Look, Near, Step};

use super::gather::{Day, Left, Mark, Row};
use super::plan::{self, listed, Item, Part, ASKED};
use super::DayLayer;

use crate::shell::places::{Need, TaskRow, TaskState};
use crate::shell::work;

/// How much larger a small picture shows what is in it.
const NEARER: f32 = 1.7;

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
        div()
            .absolute()
            .left(px(self.at.x) + self.far(rect.origin.x))
            .top(px(self.at.y) + self.far(rect.origin.y))
            .w(self.far(rect.size.x))
            .h(self.far(rect.size.y))
    }

    fn far(&self, length: f32) -> Pixels {
        self.near.of(px(length))
    }

    fn line(&self, words: impl Into<SharedString>, step: Step, ink: gpui::Hsla) -> Div {
        div()
            .one_line()
            .step(self.near.step(step))
            .text_color(ink)
            .child(words.into())
    }

    /// An hour, before the line.
    fn hour(&self, hour: SharedString, ink: gpui::Hsla) -> Div {
        self.line(hour, text::body(), ink)
            .flex_none()
            .w(self.far(plan::hours()))
            .text_right()
            .figures()
    }

    /// The room a mark stands in, in the middle of the line.
    fn slot(&self, mark: impl IntoElement) -> Div {
        div()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .w(self.far((plan::words() - plan::spine()) * 2.))
            .child(mark)
    }

    /// Something on the line: its hour, its mark and its words.
    fn row(&self, row: &Row, mark: AnyElement) -> Div {
        let ink = self.look.ink;
        let over = match &row.mark {
            Mark::Task(task) => task.is_over(),
            Mark::Doer(_, at) => *at == work::At::Done,
            Mark::Sign(_) => false,
        };
        let hour = if row.late {
            self.look.status.bad.text
        } else {
            ink.tertiary
        };
        div()
            .size_full()
            .flex()
            .items_center()
            .child(self.hour(row.when.clone(), hour))
            .child(self.slot(mark))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .items_baseline()
                    .gap(self.near.of(space::s8()))
                    .pr(self.near.of(space::s8()))
                    .child(
                        self.line(
                            row.name.clone(),
                            text::reading(),
                            if over { ink.tertiary } else { ink.primary },
                        )
                        .flex_shrink(1.),
                    )
                    .when(!row.line.is_empty(), |el| {
                        el.child(
                            self.line(row.line.clone(), text::body(), ink.tertiary)
                                .flex_1()
                                .min_w(gpui::relative(0.4)),
                        )
                    }),
            )
            .children(row.picture.clone().map(|picture| self.found(picture)))
            .children((!row.end.is_empty()).then(|| {
                self.line(row.end.clone(), text::body(), ink.tertiary)
                    .figures()
                    .flex_none()
                    .pr(self.near.of(space::s8()))
            }))
    }

    /// A small picture of what came of it.
    fn found(&self, picture: std::sync::Arc<gpui::RenderImage>) -> Div {
        let high = self.near.of(size::control_l());
        let corner = self.near.of(radius::groove());
        // Its upper corner, large enough to know it again.
        let picture = canvas(
            |_, _, _| {},
            move |at, _, window, _| {
                let aspect = crate::media::aspect(&picture);
                let wide = (at.size.width * NEARER).max(at.size.height * aspect);
                let whole = gpui::size(wide, wide / aspect);
                let whole = gpui::Bounds::new(at.origin, whole);
                let round = gpui::Corners::all(corner);
                let _ = window.paint_image(at, whole, round, picture, 0, false);
            },
        )
        .size_full();
        pane(picture, corner, &self.look)
            .w(high * 1.6)
            .h(high)
            .rounded(corner)
            .bg(self.look.tone.well)
            .mr(self.near.of(space::s12()))
    }

    /// The line that leads to the rest of a list.
    fn rest(&self, words: SharedString, done: bool) -> Div {
        let mark = if done {
            StandMark::new(Stand::Done)
                .size(self.near.of(size::mark()))
                .into_any_element()
        } else {
            Glyph::new(Sign::More)
                .size(self.near.of(size::icon_m()))
                .color(self.look.ink.tertiary)
                .into_any_element()
        };
        div()
            .size_full()
            .flex()
            .items_center()
            .child(self.hour("".into(), self.look.ink.tertiary))
            .child(self.slot(mark))
            .child(self.line(words, text::reading(), self.look.ink.secondary))
    }

    fn left(&self, left: &Left, wide: Pixels, hold: Hold) -> Div {
        left.peek
            .tile(wide, left.about.clone(), hold, self.near, &self.look)
    }

    /// The hour it is.
    fn now(&self, at: Rect, hour: SharedString) -> Div {
        let ink = self.look.ink;
        let dot = self.near.of(size::dot());
        let point = div().size(dot).rounded_full().bg(ink.primary);
        let on = div()
            .flex_1()
            .h(line::edge())
            .bg(self.look.guide)
            .mr(self.near.of(space::s8()));
        self.place(at)
            .flex()
            .items_center()
            .child(self.hour(hour, ink.primary))
            .child(self.slot(point))
            .child(on)
    }
}

impl DayLayer {
    /// Something that can be chosen, in its place.
    fn choice(&self, sheet: &Sheet, at: Rect, item: Item, cx: &mut Context<Self>) -> Stateful<Div> {
        let shell = self.shell.clone();
        let (kind, number) = match item {
            Item::Need(i) => ("day-need", i),
            Item::MoreNeeds => ("day-needs", 0),
            Item::Offer => ("day-offer", 0),
            Item::Row(part, i) => (part.id(), i),
            Item::More(part) => (part.id(), usize::MAX),
            Item::Left(i) => ("day-left", i),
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
        let ground = || {
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .right_0()
                .left(sheet.far(plan::words() - plan::pad() / 2.))
                .rounded(corner)
        };
        div()
            .size_full()
            .relative()
            .when(here, |el| el.child(ground().bg(sheet.look.fill.quiet)))
            .child(row)
            .when(here && self.by_keys, |el| {
                el.child(ground().child(focus_ring(corner, &sheet.look)))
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

    /// The box of the person's own, the mark of who does it otherwise.
    fn mark(&self, mark: &Mark, sheet: &Sheet) -> AnyElement {
        let near = sheet.near;
        match mark {
            Mark::Task(task) => self.check(task, sheet),
            Mark::Doer(doer, at) => work::mark(doer, *at, near.of(size::icon_l()), &sheet.look),
            Mark::Sign(sign) => Glyph::new(*sign)
                .size(near.of(size::icon_m()))
                .color(sheet.look.ink.secondary)
                .into_any_element(),
        }
    }

    fn check(&self, task: &TaskRow, sheet: &Sheet) -> AnyElement {
        let (shell, id) = (self.shell.clone(), task.id);
        let stand = match task.state {
            TaskState::Done => Stand::Done,
            TaskState::Stopped => Stand::Dropped,
            TaskState::Running => Stand::Doing,
            _ => Stand::Todo,
        };
        StandButton::new(
            zephium_ui::element_id(b"day-", u128::from_be_bytes(id.bytes())),
            format!("Done: {}", task.title),
            stand,
        )
        .near(sheet.near)
        .on_press(move |window, cx| {
            let _ = shell.update(cx, |shell, cx| shell.toggle_task(id, window, cx));
        })
        .into_any_element()
    }

    /// A question with its answers.
    fn asked(&self, i: usize, need: &Need, sheet: &Sheet) -> Div {
        let (look, near) = (sheet.look, sheet.near);
        let hold = self.hold(Item::Need(i));
        let lead = div()
            .flex()
            .items_center()
            .gap(near.of(space::s6()))
            .child(
                div()
                    .flex_none()
                    .size(near.of(size::dot()))
                    .rounded_full()
                    .bg(look.status.wait.solid),
            )
            .child(sheet.line(
                if need.about.is_empty() {
                    "Waits for you".into()
                } else {
                    need.about.clone()
                },
                text::small(),
                look.ink.secondary,
            ));
        let words = |words: &SharedString, step: Step, ink| {
            div()
                .step(near.step(step))
                .text_color(ink)
                .line_clamp(3)
                .text_ellipsis()
                .child(words.clone())
        };
        let told = need.told();
        let answers = need.answers.iter().enumerate().rev();
        let answers = answers.map(|(j, (name, kind, act))| {
            let (shell, act) = (self.shell.clone(), act.clone());
            Button::new(("day-answer", i * 8 + j), name.clone())
                .kind(*kind)
                .near(near)
                .on_press(move |window, cx| {
                    let _ = shell.update(cx, |shell, cx| shell.need_act(&act, window, cx));
                })
        });
        let card = piece_at(hold, near, &look)
            .size_full()
            .p(sheet.far(plan::pad()))
            .child(lead)
            .child(div().h(near.of(space::s6())))
            .child(words(&need.asks, text::title(), look.ink.primary))
            .when(!told.is_empty(), |el| {
                el.child(div().h(near.of(space::s4()))).child(words(
                    &told,
                    text::body(),
                    look.ink.secondary,
                ))
            })
            .child(div().flex_1())
            .child(div().flex().gap(near.of(space::s8())).children(answers));
        close_at(card, hold, near, &look)
    }

    /// What the free time could be for.
    fn offer(&self, task: &TaskRow, day: &Day, sheet: &Sheet) -> Div {
        let (look, near) = (sheet.look, sheet.near);
        let hold = self.hold(Item::Offer);
        let free = match &day.until {
            Some(until) => format!("Free until {until}"),
            None => "Nothing else has an hour today".into(),
        };
        let (shell, id) = (self.shell.clone(), task.id);
        let words = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .child(sheet.line(free, text::small(), look.ink.secondary))
            .child(sheet.line(task.title.clone(), text::title(), look.ink.primary));
        let begin = Button::new("day-begin", "Begin")
            .near(near)
            .on_press(move |_, cx| {
                let _ = shell.update(cx, |shell, cx| shell.begin(id, cx));
            });
        let card = piece_at(hold, near, &look)
            .size_full()
            .flex_row()
            .items_center()
            .gap(near.of(space::s12()))
            .px(sheet.far(plan::pad()))
            .child(self.check(task, sheet))
            .child(words)
            .child(begin);
        close_at(card, hold, near, &look)
    }

    fn item(
        &self,
        (item, at): (Item, Rect),
        (day, plan): (&Day, &plan::Plan),
        sheet: &Sheet,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let (spoken, body): (SharedString, Div) = match item {
            Item::Need(i) => {
                let need = day.needs.get(i)?;
                (need.asks.clone(), self.asked(i, need, sheet))
            }
            Item::Offer => {
                let task = day.offer.as_ref()?;
                (task.title.clone(), self.offer(task, day, sheet))
            }
            Item::Row(part, i) => {
                let row = day.rows(part).get(i)?;
                let drawn = sheet.row(row, self.mark(&row.mark, sheet));
                (row.name.clone(), self.on_row(drawn, item, sheet))
            }
            Item::MoreNeeds | Item::More(_) => {
                let mut done = false;
                let words: SharedString = match item {
                    Item::More(part) => {
                        let all = day.rows(part).len();
                        let rest = all - plan.shown(part, all).0;
                        done = part == Part::Past && rest == all;
                        if done {
                            format!("{rest} done").into()
                        } else if part == Part::Past {
                            format!("{rest} earlier").into()
                        } else {
                            format!("{rest} more").into()
                        }
                    }
                    _ => {
                        let all = day.needs.len();
                        format!("{} more wait", all - listed(all, ASKED).0).into()
                    }
                };
                let row = self.on_row(sheet.rest(words.clone(), done), item, sheet);
                (words, row)
            }
            Item::Left(i) => {
                let left = day.left.get(i)?;
                let tile = sheet.left(left, px(at.size.x), self.hold(item));
                (left.peek.name.clone(), tile)
            }
        };
        let choice = self.choice(sheet, at, item, cx);
        Some(choice.aria_label(spoken).child(body).into_any_element())
    }
}

impl Render for DayLayer {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let root = div().quantize_glyphs().absolute().inset_0();
        // The shell supplies the sheet. Camera changes only reproject it.
        let _ = self.shell.read_with(cx, |_, _| ());
        let Some(sheet) = self.sheet.clone() else {
            return root;
        };
        let (day, plan, corner) = (&sheet.day, &sheet.plan, sheet.corner);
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

        let sheet = Sheet {
            look: cx.look(),
            near: Near(camera.zoom()),
            // Text stays sharp on whole points.
            at,
        };
        let (look, near) = (sheet.look, sheet.near);
        let visible = camera.visible(view);
        let sees = |r: Rect| visible.overlaps(r.translated(corner));
        let header = Rect::new(0., 0., plan.size.x, plan::title());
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
                .child(sheet.line(day.about.clone(), text::body(), look.ink.secondary))
        });
        let line = plan.line.iter().map(|(from, long, ahead)| {
            let wide = near.of(line::edge());
            let at = Rect::new(from.x, from.y, 0., *long);
            sheet
                .place(at)
                .ml(-wide / 2.)
                .w(wide)
                .rounded_full()
                .bg(if *ahead { look.guide } else { look.link })
        });
        let line: Vec<_> = line.collect();
        let now = plan.now.filter(|at| sees(*at));
        let now = now.map(|at| sheet.now(at, day.now.clone()));
        let heads = plan
            .heads
            .iter()
            .filter(|(at, _)| sees(*at))
            .map(|(at, name)| {
                let words = sheet.line(*name, text::body(), look.ink.tertiary);
                sheet.place(*at).child(words)
            });
        let heads: Vec<_> = heads.collect();
        let items: Vec<_> = plan
            .items
            .iter()
            .filter(|(_, r)| sees(*r))
            .filter_map(|placed| self.item(*placed, (day, plan), &sheet, cx))
            .collect();
        root.children(title)
            .children(line)
            .children(now)
            .children(heads)
            .children(items)
    }
}
