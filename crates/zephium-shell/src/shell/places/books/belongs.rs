//! What a note belongs to: the tasks it speaks of, as they are now, where it
//! lies, and the other notes that speak of it.

use gpui::{
    div, prelude::FluentBuilder as _, AnyElement, InteractiveElement, IntoElement, ParentElement,
    Pixels, SharedString, StatefulInteractiveElement, Styled,
};
use zephium_ui::{
    parts::{Button, ButtonKind, ButtonSize, StandButton, Typed as _},
    sign::{Glyph, Sign},
    tokens::{radius, size, space, text, ActiveLook as _},
};

use super::super::{
    act,
    planner::stand,
    words::{clock, local_date, say_day},
};
use super::*;

/// What is known around the open note.
#[derive(Default)]
pub(super) struct Around {
    key: Option<(p::Scope, p::Revision, Vec<ResourceId>)>,
    tasks: Vec<p::Task>,
    reading: Option<gpui::Task<()>>,
    /// The note whose mentions these are.
    of: Option<String>,
    mentions: Vec<NoteSummary>,
    asking: Option<gpui::Task<()>>,
    /// The open task, and the notes that speak of it.
    task: Option<ResourceId>,
    notes: Vec<NoteSummary>,
    looking: Option<gpui::Task<()>>,
}

impl Around {
    /// Another note may speak of it by now.
    pub(super) fn is_old(&mut self) {
        self.of = None;
        self.task = None;
    }
}

/// A line that is nothing but a task.
pub(super) fn lone_task(line: &str) -> Option<ResourceId> {
    let line = line.trim();
    let (name, id) = line
        .strip_prefix('[')?
        .strip_suffix(')')?
        .rsplit_once("](task:")?;
    (!name.contains("](")).then(|| ResourceId::parse(id))?
}

/// "Today 14:20", or the day alone when that was long ago.
pub(super) fn when(at: &str, today: zephium_core::tasks::Date) -> Option<String> {
    let at = jiff::Timestamp::from_millisecond(at.parse().ok()?).ok()?;
    let at = at.to_zoned(jiff::tz::TimeZone::system());
    let day = local_date(&at)?;
    let hour = clock(at.hour() as u16 * 60 + at.minute() as u16);
    Some(match say_day(day, today) {
        said if today.add_days(-7).is_some_and(|week| day > week) => format!("{said} {hour}"),
        said => said,
    })
}

impl Shell {
    /// Reads what stands around the open note, once for each change of it.
    pub(super) fn look_around(&mut self, cx: &mut Context<Self>) {
        let (scope, revision) = self.store.scope();
        let b = &mut self.places.books;
        let Some(d) = &b.note.doc else {
            b.around.key = None;
            b.around.of = None;
            return;
        };
        let tasks = &d.summary.glance.tasks;
        let same = b
            .around
            .key
            .as_ref()
            .is_some_and(|(s, r, of)| (*s, *r) == (scope, revision) && of == tasks);
        if !same {
            let tasks = tasks.clone();
            b.around.key = Some((scope, revision, tasks.clone()));
            b.around.reading = (!tasks.is_empty()).then(|| {
                cx.spawn(async move |weak, cx| {
                    let mut known = Vec::new();
                    for id in tasks {
                        let read = super::super::load(&weak, cx, scope, |link| {
                            link.read(p::Query::TaskDetail(id))
                        });
                        if let Ok(p::View::Task(task)) = read.await {
                            known.push(*task);
                        }
                    }
                    let _ = weak.update(cx, |s, cx| {
                        let b = &mut s.places.books;
                        b.around.tasks = known;
                        if let Some(d) = &b.note.doc {
                            d.list.remeasure();
                        }
                        cx.notify();
                    });
                })
            });
        }
        let id = d.summary.id.clone();
        if b.around.of.as_ref() != Some(&id) {
            b.around.of = Some(id.clone());
            b.around.mentions.retain(|note| note.id != id);
            if id.is_empty() {
                b.around.mentions.clear();
                return;
            }
            b.around.asking = Some(cx.spawn(async move |weak, cx| {
                let call = Call::Backlinks { id: id.clone() };
                let answer = load_note(&weak, cx, scope, call).await;
                let _ = weak.update(cx, |s, cx| {
                    let b = &mut s.places.books;
                    if let Ok(Reply::Page { items, .. }) = answer
                        && b.around.of.as_ref() == Some(&id)
                        && b.around.mentions != items
                    {
                        b.around.mentions = items;
                        if let Some(d) = &b.note.doc {
                            d.list.remeasure();
                        }
                        cx.notify();
                    }
                });
            }));
        }
    }

    /// Under its name, in one quiet line: when it was written, where it lies
    /// and how much of it is done.
    pub(super) fn note_facts(&self, away: Pixels, cx: &Context<Self>) -> Option<AnyElement> {
        let look = cx.look();
        let d = self.places.books.note.doc.as_ref()?;
        let note = &d.summary;
        if note.id.is_empty() {
            return None;
        }
        let written = when(&note.modified_at, self.today());
        let here = ResourceId::parse(&note.id).and_then(|id| self.note_here(id));
        let place = here.map(|card| {
            let name = self.workspace_name();
            div()
                .id("note-place")
                .role(gpui::Role::Button)
                .aria_label(format!("Show it on {name}"))
                .tab_index(0)
                .focus_visible(|el| el.shadow(look.focus_shadow()))
                .flex()
                .min_w_0()
                .items_center()
                .gap(space::s4())
                .cursor_pointer()
                .hover(|el| el.text_color(look.ink.secondary))
                .child(
                    Glyph::new(Sign::Canvas)
                        .size(size::ring_m())
                        .color(look.ink.tertiary),
                )
                .child(div().min_w_0().one_line().child(name))
                .on_click(cx.listener(move |s, _, _, cx| {
                    s.show_panel(None, cx);
                    s.bring_into_view(card, cx);
                }))
        });
        let glance = &note.glance;
        let done = (glance.lines > 0).then(|| format!("{}/{}", glance.ticked, glance.lines));
        let facts = div()
            .w_full()
            .max_w(super::note_width())
            .flex()
            .items_center()
            .gap(space::s12())
            .pb(space::s12())
            .step(text::small())
            .figures()
            .text_color(look.ink.tertiary)
            .children(written.map(|at| div().flex_none().child(at)))
            .children(done.map(|done| {
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(space::s4())
                    .child(
                        Glyph::new(Sign::Task)
                            .size(size::ring_m())
                            .color(look.ink.tertiary),
                    )
                    .child(done)
            }))
            .children(place);
        Some(
            div()
                .w_full()
                .flex()
                .justify_center()
                .px(away)
                .child(facts)
                .into_any_element(),
        )
    }

    /// A task that stands in a note on a line of its own, as it is now.
    pub(super) fn task_in_note(
        &self,
        row: usize,
        id: ResourceId,
        source: &str,
        cx: &Context<Self>,
    ) -> AnyElement {
        let look = cx.look();
        let known = self.places.books.around.tasks.iter().find(|t| t.id == id);
        let name: SharedString = match known {
            Some(task) => task.title.clone().into(),
            None => {
                let words = self.read_words(source.trim());
                words.text().to_owned().into()
            }
        };
        let state = known.map_or(p::TaskState::Ready, |t| t.state);
        let done = state.closed();
        let ticking = self.ticking(id, done);
        let over = done != ticking;
        let today = self.today();
        let (when, late) = match known {
            Some(t) => {
                let day = t.due.map(|day| say_day(day, today));
                let said = [day, t.due_time.clone()].into_iter().flatten();
                let late = !over && t.due.is_some_and(|day| day < today);
                (said.collect::<Vec<_>>().join(" "), late)
            }
            None => (String::new(), false),
        };
        let name_of = name.clone();
        let narrow = self.places.books.narrow;
        let mut said = (!when.is_empty()).then(|| {
            div()
                .flex_none()
                .step(text::small())
                .figures()
                .text_color(if late {
                    look.status.bad.text
                } else {
                    look.ink.tertiary
                })
                .child(when.clone())
        });
        let under = said.take_if(|_| narrow);
        div()
            .id(("task-in-note", row))
            .group("task-in-note")
            .role(gpui::Role::Button)
            .aria_label(format!("{name}, {when}"))
            .tab_index(0)
            .focus_visible(|el| el.shadow(look.focus_shadow()))
            .relative()
            .my(space::s4())
            .w_full()
            .min_h(size::control_l())
            .flex()
            .items_center()
            .gap(space::s8() + space::s2())
            .px(space::s12())
            .py(space::s6())
            .overflow_hidden()
            .rounded(radius::groove())
            .bg(look.fill.quiet)
            .cursor_pointer()
            .hover(|el| el.bg(look.fill.quiet_hover))
            .child(
                StandButton::new(
                    ("task-in-note-done", row),
                    format!("Done: {name_of}"),
                    stand(state, ticking),
                )
                .fresh(ticking)
                .on_press(act(cx, move |s, _, cx| {
                    cx.stop_propagation();
                    s.tick_task(id, done, cx)
                })),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .line_clamp(2)
                            .text_ellipsis()
                            .step(text::label())
                            .text_color(if over {
                                look.ink.tertiary
                            } else {
                                look.ink.primary
                            })
                            .child(name),
                    )
                    .children(under),
            )
            .children(said.map(|said| said.group_hover("task-in-note", |el| el.opacity(0.))))
            .child(
                div()
                    .absolute()
                    .right(space::s6())
                    .invisible()
                    .group_hover("task-in-note", |el| el.visible())
                    .child(
                        Button::icon(("task-out", row), Sign::Close, "Take it out of the note")
                            .size(ButtonSize::Small)
                            .kind(ButtonKind::Bare)
                            .on_press(act(cx, move |s, _, cx| {
                                cx.stop_propagation();
                                s.drop_line(row, cx)
                            })),
                    ),
            )
            .on_click(cx.listener(move |s, _, w, cx| s.open_pin(id, w, cx)))
            .into_any_element()
    }

    /// The notes that speak of this one, under its last line.
    pub(super) fn mentioned_in(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let look = cx.look();
        let around = &self.places.books.around;
        if around.mentions.is_empty() {
            return None;
        }
        let rows = around.mentions.iter().take(8).enumerate().map(|(i, note)| {
            let (name, _) = said(&note.title, &note.preview);
            let id = note.id.clone();
            zephium_ui::parts::beside::Row::new(("mentioned", i), name.to_owned())
                .lead(
                    Glyph::new(Sign::Note)
                        .size(size::icon_s())
                        .color(look.ink.tertiary),
                )
                .on_press(act(cx, move |s, w, cx| {
                    s.read_note(Call::Get { id: id.clone() }, w, cx)
                }))
        });
        Some(
            div()
                .w_full()
                .max_w(super::note_width())
                .child(
                    div().mx(-space::s8()).child(
                        div()
                            .pt(space::s24())
                            .child(zephium_ui::parts::beside::part(
                                "Mentioned in",
                                0,
                                None,
                                &look,
                            ))
                            .children(rows),
                    ),
                )
                .into_any_element(),
        )
    }

    /// The headings of a long note, to go to each of them.
    pub(super) fn note_contents(&mut self, cx: &Context<Self>) -> Option<AnyElement> {
        let look = cx.look();
        let d = self.places.books.note.doc.as_mut()?;
        let heads = d.heads();
        if heads.len() < 3 {
            return None;
        }
        let seen = d.list.logical_scroll_top().item_ix;
        let now = heads.iter().rposition(|(row, ..)| *row <= seen);
        let now = now.unwrap_or(0);
        let rows = heads.iter().enumerate().map(|(i, (row, deep, name))| {
            let row = *row;
            div()
                .id(("contents", i))
                .role(gpui::Role::Link)
                .aria_label(name.clone())
                .flex_none()
                .pl(space::s12() * f32::from(deep.saturating_sub(1)))
                .py(space::s4())
                .one_line()
                .step(text::small())
                .cursor_pointer()
                .text_color(if i == now {
                    look.ink.primary
                } else {
                    look.ink.tertiary
                })
                .hover(|el| el.text_color(look.ink.secondary))
                .child(name.clone())
                .on_click(cx.listener(move |s, _, _, cx| {
                    if let Some(d) = &s.places.books.note.doc {
                        d.list.scroll_to(gpui::ListOffset {
                            item_ix: row,
                            offset_in_item: Pixels::ZERO,
                        });
                        cx.notify();
                    }
                }))
        });
        Some(
            div()
                .id("contents")
                .role(gpui::Role::List)
                .aria_label("Headings")
                .flex()
                .flex_col()
                .max_h_full()
                .overflow_y_scroll()
                .children(rows)
                .into_any_element(),
        )
    }

    /// Looks for the notes of the open task, once for each change of a note.
    pub(in crate::shell::places) fn look_for_notes(
        &mut self,
        task: Option<ResourceId>,
        cx: &mut Context<Self>,
    ) {
        let b = &mut self.places.books;
        if b.around.task == task || self.store.link.private {
            return;
        }
        if b.hears.is_none() {
            b.hears = Some(cx.observe_global::<Written>(Self::note_written));
        }
        b.around.task = task;
        let Some(task) = task else {
            b.around.notes.clear();
            return;
        };
        if !b
            .around
            .notes
            .iter()
            .any(|n| n.glance.tasks.contains(&task))
        {
            b.around.notes.clear();
        }
        let scope = self.store.scope().0;
        self.places.books.around.looking = Some(cx.spawn(async move |weak, cx| {
            let answer = load_note(&weak, cx, scope, Call::OfTask { task }).await;
            let _ = weak.update(cx, |s, cx| {
                let around = &mut s.places.books.around;
                if let Ok(Reply::Page { items, .. }) = answer
                    && around.task == Some(task)
                    && around.notes != items
                {
                    around.notes = items;
                    cx.notify();
                }
            });
        }));
    }

    /// The notes of a task, among what is known of it.
    pub(in crate::shell::places) fn notes_of_task(
        &self,
        task: ResourceId,
        cx: &Context<Self>,
    ) -> Vec<AnyElement> {
        let look = cx.look();
        let around = &self.places.books.around;
        let notes = around.notes.iter().filter(|_| around.task == Some(task));
        let rows = notes.take(6).enumerate().map(|(i, note)| {
            let (name, preview) = said(&note.title, &note.preview);
            let id = note.id.clone();
            div()
                .id(("note-of-task", i))
                .role(gpui::Role::Button)
                .aria_label(format!("Note: {name}"))
                .tab_index(0)
                .focus_visible(|el| el.shadow(look.focus_shadow()))
                .flex()
                .items_start()
                .gap(space::s8())
                .px(space::s8())
                .py(space::s6())
                .rounded(radius::row())
                .bg(look.fill.quiet)
                .cursor_pointer()
                .hover(|el| el.bg(look.fill.quiet_hover))
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .h(text::label().line)
                        .child(
                            Glyph::new(Sign::Note)
                                .size(size::icon_s())
                                .color(look.ink.tertiary),
                        ),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .one_line()
                                .step(text::label())
                                .text_color(look.ink.primary)
                                .child(name.to_owned()),
                        )
                        .when(!preview.is_empty(), |el| {
                            el.child(
                                div()
                                    .lines(2)
                                    .step(text::small())
                                    .text_color(look.ink.tertiary)
                                    .child(preview.to_owned()),
                            )
                        }),
                )
                .on_click(cx.listener(move |s, _, w, cx| {
                    s.bring(Panel::Notes, cx);
                    s.places.arriving = None;
                    s.read_note(Call::Get { id: id.clone() }, w, cx)
                }))
                .into_any_element()
        });
        rows.collect()
    }

    /// A note that belongs to a task from its first line on.
    pub(in crate::shell::places) fn note_for_task(
        &mut self,
        task: ResourceId,
        title: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let title = literal(title);
        self.bring(Panel::Notes, cx);
        self.places.arriving = None;
        self.read_note(
            command(format!("# {title}\n[{title}](task:{task})\n")),
            w,
            cx,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_line_of_its_own_is_a_task() {
        let id = ResourceId::generate();
        let of = |line: &str| lone_task(&line.replace("ID", &id.to_string()));
        assert_eq!(of("[Hang the room](task:ID) "), Some(id));
        assert_eq!(of("See [it](task:ID)"), None);
        assert_eq!(of("[a](task:ID) [b](task:ID)"), None);
        assert_eq!(of("- [ ] [it](task:ID)"), None);
    }
}
