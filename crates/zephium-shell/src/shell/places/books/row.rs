//! A note as one reads and writes it: its lines, one under the other.

use gpui::{
    div, prelude::FluentBuilder as _, Animation, AnimationExt as _, AnyElement, Focusable as _,
    FontWeight, InteractiveElement, IntoElement, ParentElement, Pixels, SharedString,
    StatefulInteractiveElement, Styled, StyledImage as _,
};
use words::{Face, Kind};
use zephium_ui::{
    material::{Lit as _, Reach, Relief},
    parts::{inline, Button, ButtonKind, ButtonSize, Check, Checked, Typed as _},
    sign::{Glyph, Sign},
    tokens::{motion, radius, size, space, text, ActiveLook as _, Depth},
};

use super::super::act;
use super::super::planner::page_mark;
use super::super::TaskState;
use super::note::{Picture, Prose};
use super::write::Go;
use super::*;

/// Where words stand, and in what size.
#[derive(Clone, Copy)]
pub(crate) struct Place {
    row: usize,
    cell: usize,
    step: zephium_ui::tokens::Step,
    active: bool,
}

pub(crate) fn note_width() -> Pixels {
    text::reading().size * 38.
}

/// Something that stands for a mentioned thing.
fn piece_sign(kind: &str) -> Sign {
    match kind {
        "page" => Sign::Page,
        "image" => Sign::Picture,
        "note" => Sign::Note,
        "task" => Sign::Task,
        _ => Sign::Canvas,
    }
}

fn popped(depth: Depth, cx: &gpui::App) -> gpui::Div {
    let look = cx.look();
    div()
        .occlude()
        .bg(look.tone.overlay)
        .shadow(look.shadow(depth))
        .lit(radius::card(), look.edge(Relief::Raised, Reach::Panel))
        .p(size::menu_pad())
}

fn piece_glyph(kind: &str, cx: &gpui::App) -> Glyph {
    Glyph::new(piece_sign(kind))
        .size(size::icon_s())
        .color(cx.look().ink.secondary)
}

fn icon_small(
    key: impl Into<gpui::ElementId>,
    sign: Sign,
    name: impl Into<SharedString>,
) -> Button {
    Button::icon(key, sign, name)
        .size(ButtonSize::Small)
        .kind(ButtonKind::Bare)
}

/// The note as it is drawn.
pub(crate) trait Draws: Desk {
    /// All its lines, so far away from the edges.
    fn note_lines(&self, side: Pixels, cx: &mut Context<Self>) -> Option<AnyElement> {
        let lines = gpui::list(
            self.note().list()?,
            cx.processor(move |s, i, w, cx| {
                let line = s.book_row(i, w, cx);
                let bar = s.bar_over(i, w, cx);
                let named = i == 0 && s.note().begins_with_name();
                let facts = named.then(|| s.under_name(gpui::Pixels::ZERO, cx));
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .items_center()
                    .px(side)
                    .children(bar)
                    .child(line)
                    .children(facts.flatten())
                    .children(s.under_note(i, cx))
                    .into_any_element()
            }),
        );
        Some(lines.size_full().pt(self.room_above()).into_any_element())
    }

    /// What can be done with words that are marked over several lines stands
    /// above the first of them.
    fn bar_over(&self, row: usize, w: &Window, cx: &Context<Self>) -> Option<AnyElement> {
        let d = self.note().doc.as_ref()?;
        let first = d.anchor?.row;
        if first != row || first >= d.row || d.press.is_some() {
            return None;
        }
        let (field, _) = d.input.as_ref()?;
        if !field.focus_handle(cx).is_focused(w) {
            return None;
        }
        let bar = gpui::deferred(
            gpui::anchored()
                .anchor(gpui::Anchor::BottomLeft)
                .snap_to_window_with_margin(space::s8())
                .child(self.word_bar(d.row, cx)),
        );
        // It takes no room of the line.
        let bar = div()
            .w_full()
            .max_w(self.wide())
            .h_0()
            .child(bar.with_priority(1));
        Some(bar.into_any_element())
    }

    /// The room under the last line, where a press goes on writing.
    fn under_note(&self, row: usize, cx: &Context<Self>) -> Option<AnyElement> {
        let near = self.near();
        let d = self.note().doc.as_ref()?;
        (row + 1 == d.body.lines_len()).then(|| {
            let room = div()
                .id("under-note")
                .w_full()
                .max_w(self.wide())
                .cursor_text()
                .on_click(cx.listener(move |s, _, w, cx| s.write_on(w, cx)));
            match self.under_all(cx) {
                // Some of the room goes on over what stands under it.
                Some(under) => div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .items_center()
                    .child(room.h(near.of(space::s32())))
                    .child(under)
                    .pb(self.room_below() / 2.)
                    .into_any_element(),
                None => room.h(self.room_below()).into_any_element(),
            }
        })
    }

    /// Puts the caret where the note was left.
    fn go_on(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.go_on_at_caret(w, cx);
    }

    #[cfg(test)]
    fn press_box(&mut self, row: usize, cx: &mut Context<Self>) {
        self.tick_line(row, true, cx);
    }

    fn write_on(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = &self.note().doc else {
            return;
        };
        let mut row = d.body.lines_len() - 1;
        let table = words::cells(&d.line(row)).is_some() && !d.in_code(row);
        if (self.stands_alone(row) || table)
            && let Some(d) = &mut self.note_mut().doc
        {
            let end = d.body.len();
            if d.change(end..end, "\n", false) {
                row += 1;
            }
        }
        self.paragraph(row, usize::MAX, w, cx);
    }

    fn book_row(&mut self, row: usize, w: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let near = self.near();
        let look = cx.look();
        let Some(d) = &self.note().doc else {
            return div().into_any_element();
        };
        if row >= d.body.lines_len() {
            return div().into_any_element();
        }
        // A picture is a very long line, which isn't taken out of the note
        // again to be drawn.
        if d.images.contains_key(&row) {
            return self.picture_row(row, cx);
        }
        let source = d
            .prose
            .get(&row)
            .map(|p| p.source.clone())
            .unwrap_or_else(|| gpui::SharedString::from(d.body.slice_line(row).to_string()));
        let fence = d.fence(row);
        let code = d.in_code(row) || fence;
        if !code
            && let Some((_, data)) = source
                .strip_prefix("![")
                .and_then(|s| s.strip_suffix(')'))
                .and_then(|s| s.split_once("](data:image/"))
                .and_then(|(_, s)| s.split_once(";base64,"))
        {
            if let Some(d) = &mut self.note_mut().doc {
                if d.images.len() >= 8 {
                    d.images.pop_first();
                }
                let data = data.to_owned();
                let decode = cx.background_executor().spawn(async move {
                    use base64::Engine as _;
                    let bytes = base64::engine::general_purpose::STANDARD
                        .decode(data)
                        .ok()?;
                    crate::media::decode(&bytes, 1024).map(std::sync::Arc::new)
                });
                let task = cx.spawn(async move |weak, cx| {
                    let image = decode.await;
                    let _ = weak.update(cx, |s, cx| {
                        if let Some(pic) = s
                            .note_mut()
                            .doc
                            .as_mut()
                            .and_then(|d| d.images.get_mut(&row))
                        {
                            pic.image = image;
                        }
                        // It has its own shape now, and so has its line.
                        if let Some(d) = &s.note().doc {
                            d.list.remeasure();
                            cx.notify()
                        }
                    });
                });
                d.images.insert(
                    row,
                    Picture {
                        image: None,
                        _task: task,
                    },
                );
            }
            return self.picture_row(row, cx);
        }
        if !code
            && !(d.row == row && d.input.is_some())
            && let Some((url, card)) = self.lone_page(&source)
        {
            return div()
                .w_full()
                .max_w(self.wide())
                .child(self.page_in_note(row, &url, card, cx))
                .into_any_element();
        }
        if !code
            && !(d.row == row && d.input.is_some())
            && let Some(id) = belongs::lone_task(&source)
            && let Some(task) = self.draw_task(row, id, &source, cx)
        {
            return div()
                .w_full()
                .max_w(self.wide())
                .child(task)
                .into_any_element();
        }
        let active = d.row == row && d.input.is_some();
        if fence {
            // The room at both ends of a piece of code.
            let first = !d.in_code(row);
            return div()
                .id(("fence", row))
                .w_full()
                .max_w(self.wide())
                .h(near.of(space::s8()))
                .bg(look.fill.quiet)
                .when(first, |el| {
                    el.mt(near.of(space::s8()))
                        .rounded_t(near.of(radius::row()))
                })
                .when(!first, |el| {
                    el.mb(near.of(space::s8()))
                        .rounded_b(near.of(radius::row()))
                })
                .cursor_text()
                .on_click(cx.listener(move |s, _, w, cx| s.paragraph(row, 0, w, cx)))
                .into_any_element();
        }
        if !code && source.trim_end() == "---" {
            return div()
                .id(("rule", row))
                .w_full()
                .max_w(self.wide())
                .py(near.of(space::s12()))
                .cursor_text()
                .child(div().border_t_1().border_color(look.ink.faint))
                .on_click(cx.listener(move |s, _, w, cx| s.paragraph(row, 0, w, cx)))
                .into_any_element();
        }
        if !code && let Some(cells) = words::cells(&source) {
            return self.table_row(row, &source, &cells, w, cx);
        }
        if code {
            let step = near.step(text::reading());
            let line = self
                .words_row(row, 0, cx)
                .w_full()
                .max_w(self.wide())
                .min_h(step.line)
                .step(step)
                .bg(look.fill.quiet)
                .px(near.of(space::s12()))
                .font_family(zephium_ui::look::text::mono());
            let words = words::Words::plain(source);
            let place = Place {
                row,
                cell: 0,
                step,
                active,
            };
            return line
                .child(self.words_of(place, &words, w, cx))
                .into_any_element();
        }
        let step = near.step(crate::shell::note::note_step(&source));
        let mark = words::lead(&source);
        // A list or a quote stands a little away from what it is not part of.
        let above = row
            .checked_sub(1)
            .filter(|&r| !d.fence(r))
            .map(|r| d.line(r));
        let above = above.filter(|above| !above.is_empty() && !source.is_empty());
        let apart = above.is_some_and(|above| {
            let of = |kind| match kind {
                Kind::Head(_) => None,
                kind => Some(std::mem::discriminant(&kind)),
            };
            let (above, here) = (of(words::lead(&above).kind), of(mark.kind));
            above.is_some() && here.is_some() && above != here
        });
        let words = match d.prose.get(&row) {
            Some(saved) => saved.words.clone(),
            None => {
                let words = std::rc::Rc::new(self.read_words(&source[mark.mark.len()..]));
                // A page's name can change, so only words are kept.
                let plain = words.runs().all(|(_, form)| form.link.is_none());
                if plain
                    && source.len() <= 2048
                    && let Some(d) = &mut self.note_mut().doc
                {
                    if d.prose.len() >= 64 {
                        d.prose.retain(|i, _| i.abs_diff(row) < 32);
                    }
                    let saved = Prose {
                        source: source.clone(),
                        words: words.clone(),
                    };
                    d.prose.insert(row, saved);
                }
                words
            }
        };
        let short = !active && source.is_empty();
        let mut line = self
            .words_row(row, 0, cx)
            .w_full()
            .max_w(self.wide())
            .when(!short, |el| {
                el.min_h(step.line).py(near.of(space::s2())).step(step)
            })
            .when(short, |el| el.h(near.of(space::s8())))
            .when(apart, |el| el.pt(near.of(space::s8())))
            .when(mark.kind == Kind::Head(2), |el| {
                el.pt(near.of(space::s8())).pb(near.of(space::s4()))
            })
            .when(mark.kind == Kind::Head(1), |el| el.pb(near.of(space::s8())));
        for (_, form) in words.runs().filter(|(_, form)| form.picture) {
            let to = form.link.as_ref().and_then(|l| l.to.strip_prefix("image:"));
            if let Some(id) = to.and_then(p::CardId::parse)
                && let Some(image) = self.picture(id)
            {
                line = line.child(
                    gpui::img(image)
                        .w_full()
                        .h(near.of(size::menu_wide()))
                        .object_fit(gpui::ObjectFit::Contain),
                );
            }
        }
        let place = Place {
            row,
            cell: 0,
            step,
            active,
        };
        let text = self.words_of(place, &words, w, cx);
        let text = div().flex_1().min_w_0().child(text);
        let row_of = || {
            div()
                .group("check-line")
                .flex()
                .gap(near.of(space::s8()))
                .pl(near.of(size::icon_l()) * mark.deep as f32)
        };
        // Everything that stands before the words has the same room, so that
        // they stand under each other.
        let before = |el: gpui::Div| {
            el.flex_none()
                .w(near.of(size::icon_m()))
                .h(step.line)
                .flex()
                .items_center()
        };
        let line = match mark.kind {
            Kind::Text | Kind::Head(_) => {
                // A page by its name has its picture before it.
                let lead = words.runs().next().and_then(|(run, form)| {
                    let link = form.link.as_ref().filter(|l| l.shown.is_some())?;
                    Some(self.lead(&link.to, &words.text()[run]))
                });
                match lead {
                    Some(lead) => line.child(
                        row_of()
                            .child(before(div()).child(lead.draw(look.ink.secondary, &look)))
                            .child(text),
                    ),
                    None => line.child(text),
                }
            }
            Kind::Quote => line.child(
                div()
                    .border_l_2()
                    .pl(near.of(space::s12()))
                    .border_color(look.ink.faint)
                    .text_color(look.ink.secondary)
                    .child(text),
            ),
            Kind::Bullet => line.child(
                row_of()
                    .child(
                        before(div()).justify_center().child(
                            div()
                                .size(near.of(space::s4()))
                                .rounded_full()
                                .bg(look.ink.tertiary),
                        ),
                    )
                    .child(text),
            ),
            Kind::Number(n) => line.child(
                row_of()
                    .child(
                        before(div())
                            .w_auto()
                            .min_w(near.of(size::icon_m()))
                            .figures()
                            .text_color(look.ink.secondary)
                            .child(format!("{n}.")),
                    )
                    .child(text),
            ),
            Kind::Check(ticked) => {
                let task = words.runs().find_map(|(_, form)| {
                    let to = form.link.as_ref()?.to.strip_prefix("task:")?;
                    ResourceId::parse(to)
                });
                let done = task
                    .and_then(|id| self.task(id, cx))
                    .map_or(ticked, |state| state == TaskState::Done);
                line.child(
                    row_of()
                        .child(before(div()).child(self.tick_box(
                            row,
                            task,
                            done,
                            words.text(),
                            cx,
                        )))
                        .child(text.when(done, |el| el.text_color(look.ink.tertiary)))
                        // It takes no more height than the words.
                        .child(before(div()).w_auto().child(self.line_task(
                            row,
                            task,
                            words.text(),
                            w,
                            cx,
                        ))),
                )
            }
        };
        line.into_any_element()
    }

    /// A picture lies in the note as wide as the words, in its own shape.
    fn picture_row(&self, row: usize, cx: &Context<Self>) -> AnyElement {
        let near = self.near();
        let look = cx.look();
        let doc = self.note().doc.as_ref();
        let image = doc.and_then(|d| d.images.get(&row)?.image.clone());
        let shape = image.as_deref().map_or(1.6, crate::media::aspect).max(1.);
        let mut slot = div()
            .id(("picture", row))
            .relative()
            .flex_none()
            .w_full()
            .max_w(self.wide())
            .my(near.of(space::s8()))
            .rounded(near.of(radius::row()))
            .overflow_hidden()
            .bg(look.fill.quiet);
        slot.style().aspect_ratio = Some(shape);
        slot.children(image.map(|image| {
            gpui::img(image)
                .absolute()
                .inset_0()
                .size_full()
                .rounded(near.of(radius::row()))
                .object_fit(gpui::ObjectFit::Cover)
        }))
        .into_any_element()
    }

    /// The box of a line to tick.
    fn tick_box(
        &self,
        row: usize,
        task: Option<ResourceId>,
        done: bool,
        name: &str,
        cx: &Context<Self>,
    ) -> AnyElement {
        let near = self.near();
        let toggle = act(cx, move |s, _, cx| {
            cx.stop_propagation();
            match task {
                Some(id) => {
                    if let Some(d) = &mut s.note_mut().doc {
                        d.checked = (!done).then_some(row);
                    }
                    Desk::tick(s, id, done, cx)
                }
                None => s.tick_line(row, !done, cx),
            }
        });
        let mark = Check::new(
            ("check", row),
            name.to_owned(),
            if done { Checked::Yes } else { Checked::No },
        )
        .bare()
        .in_list()
        .near(near)
        .on_change(move |_, w, cx| toggle(w, cx));
        let just = self.note().doc.as_ref().and_then(|d| d.checked);
        let side = near.of(size::control_s()) - near.of(space::s8());
        if done && just == Some(row) && !self.still() {
            div()
                .size(side)
                .child(div().overflow_hidden().h(side).child(mark).with_animation(
                    ("ink-check", row),
                    Animation::new(motion::menu_seen()),
                    move |el, t| el.w(side * t),
                ))
                .into_any_element()
        } else {
            mark.into_any_element()
        }
    }

    /// The task behind a line, or the way to make it one.
    fn line_task(
        &self,
        row: usize,
        task: Option<ResourceId>,
        title: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if self.held().is_some() {
            return div().into_any_element();
        }
        let near = self.near();
        if let Some(id) = task {
            let (sign, name) = match self.task(id, cx) {
                Some(TaskState::Stopped) => (Sign::Close, "Open stopped task"),
                Some(TaskState::Running) => (Sign::Play, "Open running task"),
                Some(TaskState::Waiting) => (Sign::Clock, "Open waiting task"),
                Some(TaskState::Failed) => (Sign::NeedsYou, "Open failed task"),
                Some(TaskState::Paused) => (Sign::Pause, "Open paused task"),
                Some(TaskState::Done) => (Sign::Done, "Open completed task"),
                None => (Sign::Info, "Task unavailable"),
                _ => (Sign::Task, "Open task"),
            };
            return Button::icon(("linked-task", row), sign, name)
                .size(ButtonSize::Small)
                .kind(ButtonKind::Bare)
                .near(near)
                .on_press(act(cx, move |s, w, cx| {
                    cx.stop_propagation();
                    s.follow(&format!("task:{id}"), w, cx)
                }))
                .into_any_element();
        }
        if title.trim().is_empty() {
            return div().into_any_element();
        }
        let title = title.to_owned();
        let handle = w
            .use_keyed_state(("check-actions", row), cx, |_, cx| cx.focus_handle())
            .read(cx)
            .clone();
        let focused = handle.contains_focused(w, cx) && w.last_input_was_keyboard();
        div()
            .track_focus(&handle)
            .opacity(if focused { 1. } else { 0. })
            .group_hover("check-line", |e| e.opacity(1.))
            .child(
                Button::icon(("make-task", row), Sign::Task, "Make a task")
                    .size(ButtonSize::Small)
                    .kind(ButtonKind::Bare)
                    .near(near)
                    .on_press(act(cx, move |s, _, cx| {
                        cx.stop_propagation();
                        s.make_check_task(row, title.clone(), cx)
                    })),
            )
            .into_any_element()
    }

    /// A line that takes the pointer for its words.
    fn words_row(&self, row: usize, cell: usize, cx: &Context<Self>) -> gpui::Stateful<gpui::Div> {
        let up = |s: &mut Self, cx: &mut Context<Self>| {
            let doc = s.note_mut().doc.as_mut();
            if doc.is_some_and(|d| d.press.take().is_some()) {
                cx.notify()
            }
        };
        let line = div().id(("paragraph", row * 64 + cell.min(63)));
        if self.held().is_some() {
            return line;
        }
        line.cursor_text()
            .on_mouse_move(cx.listener(move |s, e, w, cx| s.drag_words(row, e, w, cx)))
            .on_mouse_up(
                gpui::MouseButton::Left,
                cx.listener(move |s, _, _, cx| up(s, cx)),
            )
            .on_mouse_up_out(
                gpui::MouseButton::Left,
                cx.listener(move |s, _, _, cx| up(s, cx)),
            )
    }

    fn table_row(
        &mut self,
        row: usize,
        source: &str,
        cells: &[std::ops::Range<usize>],
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let near = self.near();
        let look = cx.look();
        if words::rule(source) {
            return div().into_any_element();
        }
        let Some(d) = &self.note().doc else {
            return div().into_any_element();
        };
        let table = |row: usize| {
            row < d.body.lines_len() && d.body.slice_line(row).chars().next() == Some('|')
        };
        let first = row == 0 || !table(row - 1);
        let last = !table(row + 1);
        let head = first && table(row + 1) && words::rule(&d.line(row + 1));
        let writing = d
            .input
            .as_ref()
            .filter(|_| d.row == row)
            .and(d.writing.cell);
        let mut step = near.step(text::body());
        if head {
            step.weight = text::label().weight;
        }
        let mut line = div()
            .w_full()
            .max_w(self.wide())
            .flex()
            .border_b_1()
            .border_color(look.ink.faint)
            .when(first, |el| el.mt(near.of(space::s8())))
            .when(last, |el| el.mb(near.of(space::s8())).border_b_0());
        for (i, cell) in cells.iter().enumerate() {
            let words = self.read_words(&source[cell.clone()]);
            let place = Place {
                row,
                cell: i,
                step,
                active: writing == Some(i),
            };
            line = line.child(
                self.words_row(row, i, cx)
                    .flex_1()
                    .min_w_0()
                    .min_h(step.line)
                    .py(near.of(space::s6()))
                    .pr(near.of(space::s12()))
                    .step(step)
                    .when(head, |el| el.text_color(look.ink.secondary))
                    .child(self.words_of(place, &words, w, cx)),
            );
        }
        line.into_any_element()
    }

    fn faces(
        &self,
        words: &words::Words,
        cx: &gpui::App,
    ) -> Vec<(std::ops::Range<usize>, gpui::HighlightStyle)> {
        let look = cx.look();
        let line = zephium_ui::tokens::line::edge();
        // Where it is only read, its own letters say that it is code.
        let writes = self.writes_in();
        words
            .runs()
            .filter(|(_, form)| **form != Default::default())
            .map(|(run, form)| {
                let style = gpui::HighlightStyle {
                    strikethrough: form.strike.then_some(gpui::StrikethroughStyle {
                        thickness: line,
                        color: None,
                    }),
                    underline: form.link.is_some().then_some(gpui::UnderlineStyle {
                        thickness: line,
                        color: Some(look.ink.tertiary),
                        ..Default::default()
                    }),
                    font_weight: form.bold.then_some(FontWeight::BOLD),
                    font_style: form.italic.then_some(gpui::FontStyle::Italic),
                    color: (form.code && !writes).then_some(look.ink.primary),
                    background_color: (form.code && writes).then_some(look.fill.quiet_on),
                    ..Default::default()
                };
                (run, style)
            })
            .collect()
    }

    fn writes_in(&self) -> bool {
        let doc = self.note().doc.as_ref();
        doc.is_some_and(|doc| doc.summary.editable)
    }

    /// The words of a line or a cell, to read or to write in.
    fn words_of(
        &self,
        place: Place,
        words: &words::Words,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let near = self.near();
        let Place {
            row,
            cell,
            step,
            active,
        } = place;
        if active {
            return self.writing(row, step, w, cx);
        }
        let look = cx.look();
        let mut faces = self.faces(words, cx);
        let text = words.text();
        let mut whole = None;
        if let Some((from, to)) = self.chosen(cx)
            && (from.row..=to.row).contains(&row)
        {
            let start = if row == from.row { from.at } else { 0 };
            let end = if row == to.row { to.at } else { text.len() };
            let range = start.min(text.len())..end.min(text.len());
            if text.is_empty() {
                whole = Some(look.marked)
            } else if !range.is_empty() {
                let marked = gpui::HighlightStyle {
                    background_color: Some(look.marked),
                    ..Default::default()
                };
                faces = gpui::combine_highlights(faces, [(range, marked)]).collect();
            }
        }
        let codes: Vec<_> = words
            .runs()
            .filter(|(_, form)| form.code && !self.writes_in())
            .map(|(run, _)| (run, SharedString::from(zephium_ui::look::text::mono())))
            .collect();
        let shown = gpui::StyledText::new(SharedString::from(text.to_owned()))
            .with_highlights(faces)
            .with_font_family_overrides(codes);
        if let Some(rows) = self.held() {
            return div()
                .min_h(step.line)
                .lines(rows)
                .child(shown)
                .into_any_element();
        }
        let layout = shown.layout().clone();
        let known = self.note().doc.as_ref().map(|d| d.places.clone());
        let links: Vec<_> = words
            .runs()
            .filter_map(|(run, form)| Some((run, form.link.as_ref()?.to.clone())))
            .collect();
        let pressed = {
            let (layout, links) = (layout.clone(), links.clone());
            cx.listener(move |s, e: &gpui::MouseDownEvent, w, cx| {
                let on = |range: &std::ops::Range<usize>| {
                    let at = layout.index_for_position(e.position);
                    at.is_ok_and(|at| range.contains(&at))
                };
                // A press on a link follows it.
                if !e.modifiers.shift && links.iter().any(|(range, _)| on(range)) {
                    return;
                }
                cx.stop_propagation();
                s.press_words(row, cell, e, w, cx)
            })
        };
        let words = if links.is_empty() {
            shown.into_any_element()
        } else {
            let (ranges, to): (Vec<_>, Vec<_>) = links.into_iter().unzip();
            let weak = cx.weak_entity();
            gpui::InteractiveText::new(("words", row * 64 + cell.min(63)), shown)
                .on_click(ranges, move |i, w, cx| {
                    if let Some(url) = to.get(i) {
                        let _ = weak.update(cx, |s, cx| s.follow(url, w, cx));
                        cx.stop_propagation()
                    }
                })
                .into_any_element()
        };
        div()
            .relative()
            .min_h(if text.is_empty() && whole.is_none() && cell == 0 {
                near.of(space::s8())
            } else {
                step.line
            })
            .on_mouse_down(gpui::MouseButton::Left, pressed)
            .child(words)
            .children(whole.map(|tone| div().w(near.of(space::s4())).h(step.line).bg(tone)))
            // Known once it stands, for the caret to find its way.
            .when(cell == 0, |el| {
                el.child(
                    gpui::canvas(
                        move |_, _, _| {
                            if let Some(known) = known {
                                known.borrow_mut().insert(row, layout);
                            }
                        },
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .size_0(),
                )
            })
            .into_any_element()
    }

    /// The field one writes in, with what it offers at the caret.
    fn writing(
        &self,
        row: usize,
        step: zephium_ui::tokens::Step,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let look = cx.look();
        let Some(d) = &self.note().doc else {
            return div().into_any_element();
        };
        let Some((field, _)) = &d.input else {
            return div().into_any_element();
        };
        inline::formed(field, self.faces(&d.writing.words, cx), cx);
        let mut line = div()
            .relative()
            .capture_any_mouse_down(
                cx.listener(move |s, e: &gpui::MouseDownEvent, w, cx| s.press_line(row, e, w, cx)),
            )
            .capture_key_down(cx.listener(|s, e, w, cx| {
                if s.paragraph_key(e, w, cx) {
                    w.prevent_default();
                    cx.stop_propagation()
                }
            }));
        // Bound actions run before key capture, and the field would keep each
        // of these to its own line.
        macro_rules! goes {
            ($($action:ident => $go:ident),* $(,)?) => {$(
                line = line.capture_action(cx.listener(|s, _: &inline::$action, w, cx| {
                    if s.asking_link() {
                        return;
                    }
                    let key = match Go::$go {
                        Go::Up => "up",
                        Go::Down => "down",
                        Go::In => "tab",
                        _ => "",
                    };
                    if !key.is_empty() && s.slash_key(key, w, cx) || s.go(Go::$go, w, cx) {
                        cx.stop_propagation()
                    }
                }));
            )*};
        }
        goes! {
            MoveUp => Up, MoveDown => Down, MoveLeft => Left, MoveRight => Right,
            SelectUp => MoreUp, SelectDown => MoreDown, SelectLeft => MoreLeft,
            SelectRight => MoreRight, MoveToStart => Top, MoveToEnd => Bottom,
            SelectToStart => MoreTop, SelectToEnd => MoreBottom, SelectAll => All,
            MoveHome => Else, MoveEnd => Else, MoveToPreviousWord => Else,
            MoveToNextWord => Else, Backspace => Back, Delete => Forward,
            IndentInline => In, OutdentInline => Out,
        }
        line = line
            .capture_action(cx.listener(|s, _: &inline::Enter, w, cx| {
                if !s.asking_link() && s.slash_key("enter", w, cx) {
                    cx.stop_propagation()
                }
            }))
            .capture_action(cx.listener(|s, _: &inline::Undo, w, cx| {
                if !s.asking_link() {
                    cx.stop_propagation();
                    s.step_paragraph(true, w, cx)
                }
            }))
            .capture_action(cx.listener(|s, _: &inline::Redo, w, cx| {
                if !s.asking_link() {
                    cx.stop_propagation();
                    s.step_paragraph(false, w, cx)
                }
            }))
            .capture_action(cx.listener(|s, _: &inline::Copy, w, cx| {
                if !s.asking_link() && s.copy_marked(false, w, cx) {
                    cx.stop_propagation()
                }
            }))
            .capture_action(cx.listener(|s, _: &inline::Cut, w, cx| {
                if !s.asking_link() && s.copy_marked(true, w, cx) {
                    cx.stop_propagation()
                }
            }))
            .capture_action(cx.listener(|s, _: &inline::Paste, w, cx| {
                if !s.asking_link()
                    && let Some(item) = cx.read_from_clipboard()
                {
                    cx.stop_propagation();
                    s.paste_here(&item, w, cx)
                }
            }));
        let weak = cx.weak_entity();
        let target = field.clone();
        let editor = move |step| {
            let weak = weak.clone();
            inline::paragraph(&target, step, move |item, w, cx| {
                let _ = weak.update(cx, |s, cx| s.paste_here(item, w, cx));
            })
            .into_any_element()
        };
        let base = self.near().step(text::reading());
        if d.growing && step.size > base.size && !self.still() {
            line = line.child(div().with_animation(
                ("grow-heading", row),
                Animation::new(motion::open()),
                move |el, t| {
                    let mut scaled = step;
                    scaled.size = base.size + (step.size - base.size) * t;
                    scaled.line = base.line + (step.line - base.line) * t;
                    el.child(editor(scaled))
                },
            ));
        } else {
            line = line.child(editor(step))
        }
        let input = field.read(cx);
        let at = input.prepaint_caret_geometry().map(|g| {
            let caret = g.cursor_bounds();
            let top = caret.top() + g.scroll_offset().y;
            let below = top + g.line_height() + space::s4();
            (caret.left() - space::s8(), top - space::s4(), below)
        });
        let Some((left, top, below)) = at else {
            return line.into_any_element();
        };
        // What can be done with marked words stands above the first of them,
        // so all of them are seen.
        // Words left alone show no mark, and have none of it over them.
        let marked = field.focus_handle(cx).is_focused(w)
            && (!input.selected_range().is_empty() || d.anchor.is_some());
        let up = d.linking.is_some() || marked;
        let first = {
            let start = input.selected_range().start;
            let first = input.range_to_bounds(&(start..start));
            first
                .map(|b| b.top() - space::s4())
                .filter(|_| d.anchor.is_none())
        };
        let top = first.unwrap_or(top).min(top);
        // Nor does it leave the lines it belongs to.
        let edge = input.input_bounds().right();
        let over = |wide: gpui::Pixels, el: AnyElement| {
            let left = left.min(edge - wide).max(input.input_bounds().left());
            gpui::deferred(
                gpui::anchored()
                    .anchor(if up {
                        gpui::Anchor::BottomLeft
                    } else {
                        gpui::Anchor::TopLeft
                    })
                    .position(gpui::point(left, if up { top } else { below }))
                    .snap_to_window_with_margin(space::s8())
                    .child(el),
            )
            .with_priority(1)
        };
        // Over several lines it stands at the first, see `note_lines`.
        if d.anchor.is_some_and(|anchor| anchor.row < row) {
            return line.into_any_element();
        }
        if d.linking.is_some() || marked && d.press.is_none() {
            let wide = if d.linking.is_some() {
                size::menu_wide() + size::control_l()
            } else {
                size::control_s() * 8. + space::s4()
            };
            return line
                .child(over(wide, self.word_bar(row, cx)))
                .into_any_element();
        }
        let Some((mention, items)) = self.note_offers(cx) else {
            return line.into_any_element();
        };
        let choice = d.choice % items.len();
        let wide = zephium_ui::parts::Menu::choice_width(
            "pieces",
            items.iter().map(|(name, kind, _)| (name, !kind.is_empty())),
            w,
        );
        let mut choices = div()
            .id("pieces")
            .track_scroll(&d.choices)
            .w(wide)
            .max_h(size::menu_row() * 7.5)
            .overflow_y_scroll();
        for (i, (name, kind, mark)) in items.into_iter().enumerate() {
            choices = choices.child(
                div()
                    .id(("piece", i))
                    .flex()
                    .items_center()
                    .gap(space::s8())
                    .h(size::menu_row())
                    .px(space::s8())
                    .rounded(radius::row())
                    .when(i == choice, |el| el.bg(look.fill.quiet_on))
                    .cursor_pointer()
                    .step(text::body())
                    .text_color(look.ink.primary)
                    .hover(|el| el.bg(look.fill.quiet))
                    .when(!kind.is_empty(), |el| el.child(piece_glyph(kind, cx)))
                    .child(div().min_w_0().one_line().child(name))
                    .on_click(cx.listener(move |s, _, w, cx| {
                        if mention {
                            s.insert_piece(&mark, w, cx)
                        } else {
                            s.apply_block(&mark, true, w, cx)
                        }
                    })),
            );
        }
        line.child(over(
            wide + space::s8(),
            popped(Depth::Overlay, cx).child(choices).into_any_element(),
        ))
        .into_any_element()
    }

    fn asking_link(&self) -> bool {
        let doc = self.note().doc.as_ref();
        doc.is_some_and(|d| d.linking.is_some())
    }

    /// What can be done with the marked words.
    fn word_bar(&self, row: usize, cx: &Context<Self>) -> AnyElement {
        let Some(d) = &self.note().doc else {
            return div().into_any_element();
        };
        let icon = |key: &'static str, sign, name: &'static str, keys: &'static str| {
            Button::icon(key, sign, name)
                .size(ButtonSize::Small)
                .kind(ButtonKind::Bare)
                .help_keys(keys)
        };
        let keys = |mac, windows| if cfg!(windows) { windows } else { mac };
        let mut bar = div().flex().items_center().gap(space::s2());
        if let Some((field, range, _)) = &d.linking {
            let range = range.clone();
            let there = d.writing.words.link_at(range.start).is_some();
            bar = bar
                .child(
                    div()
                        .w(size::menu_wide())
                        .px(space::s8())
                        .child(inline::words(field, "Address", text::body())),
                )
                .when(there, |el| {
                    el.child(
                        icon("no-link", Sign::Close, "Take the link away", "")
                            .on_press(act(cx, move |s, w, cx| {
                                s.link_words(range.clone(), None, w, cx)
                            })),
                    )
                });
        } else {
            let kind = self.kind_marked(cx);
            let code = d.in_code(d.row) && d.anchor.is_none();
            let cell = d.writing.cell.is_some();
            let mut lines = vec![];
            if !code && !cell {
                for (key, sign, name, keys, mark, on) in [
                    (
                        "mark-heading",
                        Sign::Heading,
                        "Heading",
                        keys("⌥⌘2", "Ctrl Alt 2"),
                        "## ",
                        matches!(kind, Some(Kind::Head(_))),
                    ),
                    (
                        "mark-ticks",
                        Sign::Task,
                        "Tick list",
                        keys("⇧⌘L", "Ctrl Shift L"),
                        "- [ ] ",
                        matches!(kind, Some(Kind::Check(_))),
                    ),
                ] {
                    // Pressed again, any heading is plain words.
                    let mark = if on && mark == "## " { "" } else { mark };
                    lines.push(
                        icon(key, sign, name, keys)
                            .on(on)
                            .on_press(act(cx, move |s, w, cx| s.set_block(mark, w, cx))),
                    );
                }
            }
            let split = !lines.is_empty();
            bar = bar.children(lines).when(split, |el| {
                el.child(
                    div()
                        .mx(space::s4())
                        .h(size::icon_m())
                        .border_l_1()
                        .border_color(cx.look().ink.faint),
                )
            });
            if !code {
                for (key, sign, name, keys, face) in [
                    (
                        "strong",
                        Sign::Bold,
                        "Bold",
                        keys("⌘B", "Ctrl B"),
                        Face::Bold,
                    ),
                    (
                        "em",
                        Sign::Italic,
                        "Italic",
                        keys("⌘I", "Ctrl I"),
                        Face::Italic,
                    ),
                    (
                        "strike",
                        Sign::Strike,
                        "Struck through",
                        keys("⇧⌘X", "Ctrl Shift X"),
                        Face::Strike,
                    ),
                    ("code", Sign::Code, "Code", keys("⌘E", "Ctrl E"), Face::Code),
                ] {
                    let on = self.has_face(face, cx);
                    bar = bar.child(
                        icon(key, sign, name, keys)
                            .on(on)
                            .on_press(act(cx, move |s, w, cx| s.toggle_face(face, w, cx))),
                    );
                }
                if d.anchor.is_none() {
                    let on = d.writing.words.link_at(self.marked(cx).start).is_some();
                    bar = bar.child(
                        icon("link", Sign::Link, "Link", keys("⌘K", "Ctrl K"))
                            .on(on)
                            .on_press(act(cx, |s, w, cx| s.ask_link(w, cx))),
                    );
                }
            } else {
                return div().into_any_element();
            }
        }
        // The words keep the caret while one presses here.
        let writes = d.linking.is_some();
        let bar = popped(Depth::Control, cx)
            .when(!writes, |el| {
                el.capture_any_mouse_down(|_, w, _| w.prevent_default())
            })
            .child(bar);
        if self.still() {
            return bar.into_any_element();
        }
        bar.with_animation(
            ("selection", row),
            Animation::new(motion::menu_seen()),
            |el, t| el.opacity(t).mt(space::s4() * (1. - t)),
        )
        .into_any_element()
    }

    /// A page that stands in a note on a line of its own, as it is now.
    fn page_in_note(
        &self,
        row: usize,
        url: &str,
        card: Option<p::CardId>,
        cx: &Context<Self>,
    ) -> AnyElement {
        let near = self.near();
        let look = cx.look();
        let site: SharedString = crate::media::site_name(url).unwrap_or_default().into();
        let Known {
            title,
            picture,
            icon,
            watched,
        } = self.known(url, card);
        let title = title.unwrap_or_else(|| site.clone());
        let bare = picture.is_none();
        let high = if bare {
            near.of(size::table_row()) + near.of(space::s4())
        } else {
            near.of(size::table_row()) + near.of(space::s16())
        };
        let front: AnyElement = match picture {
            Some(picture) => gpui::img(picture)
                .w(high * 1.25)
                .h(high)
                .flex_none()
                .object_fit(gpui::ObjectFit::Cover)
                .into_any_element(),
            None => div()
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .pl(near.of(space::s12()))
                .child(page_mark(icon.clone(), &site, near.of(size::icon_l()), cx))
                .into_any_element(),
        };
        let target = match card {
            Some(id) => format!("page:{id}"),
            None => url.to_owned(),
        };
        let line = div()
            .id(("page-in-note", row))
            .role(gpui::Role::Link)
            .aria_label(format!("{title}, {site}"))
            .group("page-in-note")
            .my(near.of(space::s4()))
            .relative()
            .w_full()
            .h(high)
            .flex()
            .items_center()
            .overflow_hidden()
            .bg(look.tone.raised)
            .lit(
                near.of(radius::card()),
                look.edge(Relief::Raised, Reach::Panel),
            )
            .child(front)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .px(near.of(space::s12()))
                    .child(
                        div()
                            .one_line()
                            .step(near.step(text::label()))
                            .text_color(look.ink.primary)
                            .child(title),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(near.of(space::s6()))
                            .step(near.step(text::small()))
                            .text_color(look.ink.tertiary)
                            .when(!bare, |el| {
                                el.child(page_mark(icon, &site, near.of(size::ring_m()), cx))
                            })
                            .child(div().min_w_0().one_line().child(site)),
                    ),
            )
            .children(watched.map(|value| {
                div()
                    .flex_none()
                    .max_w(near.of(size::menu_choices()) / 2.)
                    .pr(near.of(space::s12()))
                    .one_line()
                    .step(near.step(text::label()))
                    .figures()
                    .text_color(look.ink.primary)
                    .child(value)
            }));
        if self.held().is_some() {
            return line.into_any_element();
        }
        line.tab_index(0)
            .focus_visible(|el| el.shadow(look.focus_halo()))
            .cursor_pointer()
            .child(
                div()
                    // Over the words, which have the room until then.
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .right_0()
                    .flex()
                    .items_center()
                    .px(near.of(space::s8()))
                    .bg(look.tone.raised)
                    .invisible()
                    .group_hover("page-in-note", |el| el.visible())
                    .child(
                        icon_small(("page-out", row), Sign::Close, "Take it out of the note")
                            .on_press(act(cx, move |s, _, cx| {
                                cx.stop_propagation();
                                s.drop_line(row, cx)
                            })),
                    ),
            )
            .on_click(cx.listener(move |s, _, w, cx| s.follow(&target, w, cx)))
            .into_any_element()
    }

    /// What went wrong with the open note, and the ways out.
    fn note_ways_out(&self, cx: &Context<Self>) -> Option<(SharedString, Vec<Button>)> {
        let b = self.note();
        let dirty = b.doc.as_ref().is_some_and(|d| d.dirty);
        let button =
            |key: &'static str, name: &'static str| Button::new(key, name).size(ButtonSize::Small);
        let (words, ways): (SharedString, Vec<Button>) = if let Some(other) = &b.conflict {
            let there = if other.summary.preview.is_empty() {
                other.summary.title.clone()
            } else {
                other.summary.preview.clone()
            };
            (
                format!("This note was also changed somewhere else, where it says “{there}”.")
                    .into(),
                vec![
                    button("mine", "Keep mine").on_press(act(cx, |s, _, cx| {
                        let b = s.note_mut();
                        if let (Some(d), Some(other)) = (&mut b.doc, b.conflict.take()) {
                            d.summary = other.summary;
                            b.error = None;
                            s.save_note(cx)
                        }
                    })),
                    button("disk", "Take the other").on_press(act(cx, |s, _, cx| {
                        let b = s.note_mut();
                        if let Some(other) = b.conflict.take() {
                            b.doc = Some(Document::new(other));
                            b.error = None;
                            cx.notify()
                        }
                    })),
                    button("both", "Keep both").on_press(act(cx, |s, _, cx| {
                        let b = s.note_mut();
                        b.conflict = None;
                        b.copy = true;
                        b.error = None;
                        s.save_note(cx)
                    })),
                ],
            )
        } else {
            let retry = button("retry-notes", "Try again").on_press(act(cx, |s, w, cx| {
                if s.note().doc.as_ref().is_some_and(|d| d.dirty) {
                    s.save_note(cx)
                } else {
                    s.note_mut().error = None;
                    s.try_again(w, cx)
                }
            }));
            let copy = button("save-copy", "Save a copy").on_press(act(cx, |s, _, cx| {
                s.note_mut().copy = true;
                s.save_note(cx);
            }));
            let mut ways = vec![retry];
            if dirty && !b.copy {
                ways.push(copy);
            }
            (b.error?.into(), ways)
        };
        Some((words, ways))
    }

    fn note_trouble(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let look = cx.look();
        let (words, ways) = self.note_ways_out(cx)?;
        Some(
            div()
                .flex_none()
                .w_full()
                .max_w(note_width() + space::s12() * 2.)
                .mx_auto()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(space::s8())
                .my(space::s4())
                .p(space::s12())
                .bg(look.tone.raised)
                .lit(radius::card(), look.edge(Relief::Raised, Reach::Panel))
                .step(text::body())
                .text_color(look.ink.primary)
                .child(div().flex_grow(1.).max_w_full().child(words))
                .child(div().flex().flex_wrap().gap(space::s8()).children(ways))
                .into_any_element(),
        )
    }
}

impl<T: Desk> Draws for T {}
