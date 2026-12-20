use super::super::act;
use super::*;
use gpui::{
    div, AnyElement, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement,
    Styled,
};
use zephium_ui::parts::inline;
use zephium_ui::{
    parts::{Button, ButtonKind, ButtonSize, Check, Checked, Typed as _},
    sign::Sign,
    tokens::{size, space, text, ActiveLook as _},
};

struct Step(ResourceId, usize);
struct Label(String);
impl gpui::Render for Label {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .p(space::s8())
            .bg(cx.look().tone.overlay)
            .step(text::body())
            .child(self.0.clone())
    }
}
fn check(on: bool) -> Checked {
    if on {
        Checked::Yes
    } else {
        Checked::No
    }
}

impl Shell {
    pub(super) fn task_title(e: &Editor) -> AnyElement {
        div()
            .flex_1()
            .min_w_0()
            .child(inline::line(
                &e.title,
                "Task title",
                gpui::FontWeight::SEMIBOLD,
            ))
            .into_any_element()
    }

    pub(super) fn task_note(
        &self,
        e: &Editor,
        row: Option<AnyElement>,
        cx: &Context<Self>,
    ) -> AnyElement {
        let look = cx.look();
        let id = e.task.id;
        let value = e.text.read(cx).value();
        let rows = value.lines().count().clamp(2, 8);
        let mut body = div()
            .id("task-note")
            .flex()
            .flex_col()
            .pl(space::s32())
            .pr(space::s8())
            .pb(space::s12())
            .gap(space::s4())
            .capture_key_down(cx.listener(|s, event: &KeyDownEvent, w, cx| {
                if event.keystroke.key != "enter" || event.keystroke.modifiers.modified() {
                    return;
                }
                let Some(e) = &s.places.planner.editor else {
                    return;
                };
                let text = e.text.clone();
                let input = text.read(cx);
                let raw = input.value();
                if !input.selected_range().is_empty() {
                    return;
                }
                let Some(line) = raw
                    .get(..input.cursor())
                    .and_then(|v| v.split('\n').next_back())
                else {
                    return;
                };
                let Some(prefix) = ["- [ ] ", "- [x] ", "[ ] ", "[x] ", "- ", "* "]
                    .into_iter()
                    .find(|p| line.starts_with(p))
                else {
                    return;
                };
                if line == prefix {
                    return;
                }
                text.update(cx, |v, cx| {
                    v.insert(format!("\n{}", prefix.replace('x', " ")), w, cx)
                });
                w.prevent_default();
                cx.stop_propagation();
            }))
            .child(inline::note(
                &e.text,
                if e.steps { "Steps" } else { "Notes" },
                rows,
            ));
        if !e.steps {
            for (i, url) in value
                .split_whitespace()
                .map(|s| s.trim_matches(['(', ')', '.', ',', '<', '>']))
                .filter(|s| {
                    (s.starts_with("https://") || s.starts_with("http://")) && p::valid_url(s)
                })
                .take(8)
                .enumerate()
            {
                let url = url.to_owned();
                body = body.child(
                    div()
                        .id(("note-link", i))
                        .cursor_pointer()
                        .one_line()
                        .step(text::small())
                        .text_color(look.ink.secondary)
                        .underline()
                        .child(format!("Open {}", url.split('/').nth(2).unwrap_or(&url)))
                        .on_click(cx.listener(move |s, _, _, _| {
                            s.open_page(url.clone(), p::Origin::Field)
                        })),
                );
            }
            for (i, line) in value
                .split_inclusive('\n')
                .enumerate()
                .filter(|(_, l)| {
                    l.trim_start_matches("- ").starts_with("[ ] ")
                        || l.trim_start_matches("- ").starts_with("[x] ")
                })
                .take(100)
            {
                let line = line.trim_start_matches("- ");
                let marked = line.starts_with("[x]");
                let toggle = act(cx, move |s, w, cx| {
                    let Some(e) = &s.places.planner.editor else {
                        return;
                    };
                    let text = e.text.clone();
                    let raw = text.read(cx).value();
                    let mut lines = raw.split('\n').map(str::to_owned).collect::<Vec<_>>();
                    if let Some(line) = lines.get_mut(i) {
                        *line = if marked {
                            line.replacen("[x]", "[ ]", 1)
                        } else {
                            line.replacen("[ ]", "[x]", 1)
                        };
                        text.update(cx, |t, cx| t.set_value(lines.join("\n"), w, cx));
                        cx.notify();
                    }
                });
                body = body.child(
                    Check::new(
                        ("note-check", i),
                        line[4..].trim().to_owned(),
                        check(marked),
                    )
                    .on_change(move |_, w, cx| toggle(w, cx)),
                );
            }
            let mut actions = div().flex().gap(space::s8()).items_center().mt(space::s8());
            let edit = Button::new(
                "edit-steps",
                if e.task.plan.steps.is_empty() {
                    "Add steps"
                } else {
                    "Steps"
                },
            )
            .kind(ButtonKind::Bare)
            .size(ButtonSize::Small)
            .sign(Sign::Rename)
            .on_press(act(cx, |s, w, cx| s.switch_editor(w, cx)));
            actions = actions.child(edit);
            if let Some((workspace, card)) = e
                .task
                .context
                .workspace
                .zip(e.task.context.cards.first().copied())
            {
                actions = actions.child(
                    Button::new("attached", "Open page")
                        .kind(ButtonKind::Bare)
                        .size(ButtonSize::Small)
                        .sign(Sign::Page)
                        .on_press(act(cx, move |s, w, cx| s.task_card(workspace, card, w, cx))),
                );
            }
            if !e.task.plan.labels.is_empty() {
                actions = actions.child(
                    div()
                        .step(text::small())
                        .text_color(look.ink.tertiary)
                        .one_line()
                        .child(format!("#{}", e.task.plan.labels.join("  #"))),
                );
            }
            body = body.child(actions);
            for (i, step) in e.task.plan.steps.iter().enumerate() {
                let toggle = act(cx, move |s, _, cx| {
                    if let Some(e) = &mut s.places.planner.editor
                        && let Some(step) = e.task.plan.steps.get_mut(i)
                    {
                        step.completed = !step.completed;
                        e.dirty = true;
                        cx.notify();
                    }
                });
                let title = step.title.clone();
                let mut row = div()
                    .id(("step-row", i))
                    .h(size::control_m())
                    .flex()
                    .items_center()
                    .gap(space::s8())
                    .on_drag(Step(id, i), move |_, _, _, cx| {
                        cx.new(|_| Label(title.clone()))
                    })
                    .drag_over::<Step>(move |el, _, _, _| el.border_t_1().border_color(look.focus))
                    .on_drop(cx.listener(move |s, from: &Step, _, cx| {
                        if let Some(e) = &mut s.places.planner.editor
                            && e.task.id == from.0
                            && from.1 < e.task.plan.steps.len()
                            && from.1 != i
                        {
                            let step = e.task.plan.steps.remove(from.1);
                            e.task.plan.steps.insert(i, step);
                            e.dirty = true;
                            cx.notify();
                        }
                    }))
                    .child(
                        Check::new(("step", i), step.title.clone(), check(step.completed))
                            .bare()
                            .on_change(move |_, w, cx| toggle(w, cx)),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .one_line()
                            .step(text::body())
                            .text_color(if step.completed {
                                look.ink.tertiary
                            } else {
                                look.ink.primary
                            })
                            .child(step.title.clone()),
                    );
                if !step.completed && !e.task.state.closed() {
                    let step = step.id.clone();
                    row = row.child(
                        Button::icon(("promote", i), Sign::Forward, "Turn into a task")
                            .kind(ButtonKind::Bare)
                            .size(ButtonSize::Small)
                            .on_press(act(cx, move |s, w, cx| {
                                s.save_editor(Some(step.clone()), cx);
                                s.focus_place(w, cx);
                            })),
                    );
                }
                body = body.child(row);
            }
        } else {
            body = body.child(
                Button::new("to-note", "Back to notes")
                    .kind(ButtonKind::Bare)
                    .size(ButtonSize::Small)
                    .on_press(act(cx, |s, w, cx| s.switch_editor(w, cx))),
            );
        }
        let row = row.unwrap_or_else(|| {
            div()
                .flex()
                .h(size::table_row())
                .items_center()
                .pl(space::s32())
                .child(Self::task_title(e))
                .into_any_element()
        });
        div()
            .id("edit-task")
            .w_full()
            .flex()
            .flex_col()
            .on_mouse_up_out(
                gpui::MouseButton::Left,
                cx.listener(move |s, _, _, cx| {
                    if s.places
                        .planner
                        .editor
                        .as_ref()
                        .is_some_and(|e| e.task.id == id)
                    {
                        s.fold_task(cx);
                    }
                }),
            )
            .child(row)
            .child(body)
            .into_any_element()
    }
    fn switch_editor(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(mut editor) = self.places.planner.editor.take() else {
            return;
        };
        if let Some(changed) = self.read_editor(&mut editor, cx) {
            self.edit_task(editor.task, !editor.steps, editor.base, w, cx);
            if let Some(next) = &mut self.places.planner.editor {
                next.dirty = changed || editor.dirty;
            }
        } else {
            self.places.planner.editor = Some(editor);
        }
    }
}
