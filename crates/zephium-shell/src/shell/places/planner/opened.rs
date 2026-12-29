//! A task unfolded where it stands: its words, its steps, what it is about
//! and what is known of it.
use super::super::{act, act_at};
use super::*;
use crate::shell::menu::Subject;
use gpui::{
    div, prelude::FluentBuilder as _, Animation, AnimationExt as _, AnyElement, InteractiveElement,
    IntoElement, MouseButton, ParentElement, SharedString, StatefulInteractiveElement, Styled,
};
use zephium_core::tasks::TaskStep;
use zephium_ui::{
    material::{Lit as _, Reach, Relief},
    parts::{
        inline, Button, ButtonKind, ButtonSize, Check, Checked, Chip, RunState, StandButton,
        StandMark, Typed as _, Weight,
    },
    sign::{Glyph, Sign},
    tokens::{motion, radius, size, space, text, ActiveLook as _, Depth},
};

pub(super) struct Editor {
    pub(super) task: Box<p::Task>,
    base: p::Revision,
    dirty: bool,
    pub(super) title: Entity<InputState>,
    pub(super) text: Entity<TextareaState>,
    /// The step that is written, by its place. Past the last it is a new one.
    pub(super) step: Option<(usize, Entity<InputState>, gpui::Subscription)>,
    /// It is pressed outside of it.
    away: bool,
    /// Which opening this is, counted.
    turn: usize,
    _words: [gpui::Subscription; 2],
    _keep: Option<gpui::Task<()>>,
}

struct Step(ResourceId, usize);
struct Label(String);
impl gpui::Render for Label {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .p(space::s8())
            .rounded(radius::row())
            .bg(cx.look().tone.overlay)
            .step(text::body())
            .child(self.0.clone())
    }
}

/// The labels written into a name, and the name without them.
fn labels(title: &str) -> (String, Vec<String>) {
    let mut found = Vec::new();
    let words: Vec<_> = title
        .split_whitespace()
        .filter(|word| match word.strip_prefix('#') {
            Some(label) if label.chars().any(char::is_alphabetic) && label.len() <= 96 => {
                found.push(label.to_owned());
                false
            }
            _ => true,
        })
        .collect();
    if words.is_empty() || found.is_empty() {
        return (title.trim().to_owned(), Vec::new());
    }
    (words.join(" "), found)
}

impl Shell {
    /// Puts the open task away, with what was written in it.
    pub(in crate::shell) fn fold_task(&mut self, cx: &mut Context<Self>) -> bool {
        let plan = &mut self.places.planner;
        plan.opening = None;
        let open = plan.editor.as_ref().map(|e| e.task.id);
        plan.giving.take_if(|g| Some(g.task) == open);
        if plan.editor.is_none() {
            return false;
        }
        self.end_step(cx);
        if self.read_editor(true, cx).is_some()
            && let Some(editor) = self.places.planner.editor.take()
            && editor.dirty
        {
            self.send_plan(editor.base, Edit::Update(editor.task), None, cx);
        }
        let plan = &mut self.places.planner;
        if let Some(id) = self
            .places
            .hands
            .tasks
            .cursor
            .filter(|_| plan.editor.is_none() && plan.opened_at == At::Tasks)
        {
            plan.turns += 1;
            plan.folded = Some((id, plan.high.get(), plan.turns));
        }
        cx.notify();
        true
    }

    /// The name, to change it.
    pub(super) fn write_title(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(e) = &self.places.planner.editor {
            e.title.update(cx, |title, cx| {
                let end = title.value().len();
                title.focus(w, cx);
                title.set_selected_range(end..end, cx);
            });
            cx.notify();
        }
    }

    /// Saves what was written so far, and leaves the task open.
    pub(super) fn keep_opened(&mut self, cx: &mut Context<Self>) {
        if self.read_editor(false, cx).is_some()
            && let Some(editor) = &mut self.places.planner.editor
            && std::mem::take(&mut editor.dirty)
        {
            let (base, task) = (editor.base, editor.task.clone());
            self.send_plan(base, Edit::Update(task), None, cx);
        }
    }

    fn written_in_task(&mut self, cx: &mut Context<Self>) {
        let later = cx.spawn(async move |weak, cx| {
            cx.background_executor().timer(motion::peek() * 2).await;
            let _ = weak.update(cx, |s, cx| s.keep_opened(cx));
        });
        if let Some(editor) = &mut self.places.planner.editor {
            editor._keep = Some(later);
        }
        cx.notify();
    }

    /// Takes over what is in the fields. None where it can't be kept.
    fn read_editor(&mut self, settled: bool, cx: &mut Context<Self>) -> Option<()> {
        let editor = self.places.planner.editor.as_mut()?;
        let raw = editor.title.read(cx).value();
        let (title, found) = if settled {
            labels(&raw)
        } else {
            (raw.trim().to_owned(), Vec::new())
        };
        let notes = editor.text.read(cx).value();
        let wrong = if title.len() > 1024 {
            Some("Use a shorter name")
        } else if notes.len() > 16384 {
            Some("Use a shorter note")
        } else {
            None
        };
        if let Some(wrong) = wrong {
            self.notice(wrong, cx);
            return None;
        }
        let task = &mut editor.task;
        for label in found {
            if !task.plan.labels.contains(&label) && task.plan.labels.len() < 32 {
                task.plan.labels.push(label);
                editor.dirty = true;
            }
        }
        // Without a name it keeps the one it had.
        if !title.is_empty() && title != task.title {
            task.title = title;
            editor.dirty = true;
        }
        if notes.as_ref() != task.notes {
            task.notes = notes.to_string();
            editor.dirty = true;
        }
        Some(())
    }

    /// After an edit the open task shows what the store made of it.
    pub(super) fn refresh_opened(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.places.planner.editor.as_ref().map(|e| e.task.id) else {
            return;
        };
        let read = self.store.link.read(p::Query::TaskDetail(id));
        cx.spawn_in(w, async move |weak, cx| {
            let Ok(p::View::Task(task)) = read.await else {
                return;
            };
            let _ = weak.update_in(cx, |s, w, cx| {
                let sending = &s.places.sending;
                let (idle, last) = (!sending.busy && sending.waiting.is_empty(), sending.last);
                if let Some(e) = &mut s.places.planner.editor
                    && e.task.id == id
                    && !e.dirty
                    && idle
                {
                    e.base = e.base.max(last);
                    if e.task.title != task.title {
                        let title = task.title.clone();
                        e.title.update(cx, |t, cx| t.set_value(title, w, cx));
                    }
                    e.task = task;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(in crate::shell) fn unfold(
        &mut self,
        id: ResourceId,
        steps: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_in(At::Tasks, id, steps, window, cx);
    }

    /// The same where it stands in the hours.
    pub(in crate::shell) fn unfold_at(
        &mut self,
        at: At,
        id: ResourceId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_in(at, id, false, window, cx);
    }

    /// The keyboard goes back to what the open task is of.
    fn focus_opened(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.focus_at(self.places.planner.opened_at, w, cx);
    }

    fn open_in(
        &mut self,
        at: At,
        id: ResourceId,
        steps: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.fold_task(cx);
        if self.places.planner.editor.is_some() {
            return;
        }
        self.places.planner.opened_at = at;
        let scope = self.store.scope().0;
        let plan = &mut self.places.planner;
        let base = plan
            .page
            .as_ref()
            .map_or(self.store.state.revision, |p| p.revision);
        self.places.hands.at_mut(at).cursor = Some(id);
        plan.opening = Some(cx.spawn_in(window, async move |weak, cx| {
            let task =
                super::super::load(&weak, cx, scope, |link| link.read(p::Query::TaskDetail(id)))
                    .await;
            let _ = weak.update_in(cx, |s, w, cx| {
                s.places.planner.opening = None;
                if s.store.scope().0 != scope
                    || !at.panel().is_some_and(|panel| s.in_sight(panel))
                    || s.places.hands.at(at).cursor != Some(id)
                {
                    return;
                }
                let Ok(p::View::Task(task)) = task else {
                    return s.notice("Couldn’t open this task", cx);
                };
                s.edit_task(task, steps, base, w, cx);
            });
        }));
    }

    pub fn edit_task(
        &mut self,
        task: Box<p::Task>,
        steps: bool,
        base: p::Revision,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let at = self.places.planner.opened_at;
        self.places.hands.at_mut(at).cursor = Some(task.id);
        let title = cx.new(|cx| {
            InputState::new(w, cx)
                .placeholder("Name")
                .default_value(task.title.clone())
        });
        let named = cx.subscribe_in(&title, w, |s, title, event: &InputEvent, w, cx| {
            let ours = |s: &Self| {
                let editor = s.places.planner.editor.as_ref();
                editor.is_some_and(|e| e.title == *title)
            };
            match event {
                InputEvent::Change if ours(s) => s.written_in_task(cx),
                InputEvent::PressEnter { .. } if ours(s) => {
                    s.keep_opened(cx);
                    s.focus_opened(w, cx);
                }
                InputEvent::Blur => cx.notify(),
                _ => {}
            }
        });
        let text = cx.new(|cx| {
            let mut input = TextareaState::new(w, cx)
                .placeholder("Notes")
                .auto_grow(1, 14)
                .default_value(task.notes.clone());
            inline::links(&mut input, p::valid_url, cx);
            input
        });
        let noted = cx.subscribe_in(&text, w, |s, text, event: &InputEvent, w, cx| {
            let editor = s.places.planner.editor.as_ref();
            if !editor.is_some_and(|e| e.text == *text) {
                return;
            }
            match event {
                InputEvent::Change => {
                    text.update(cx, |input, cx| inline::links(input, p::valid_url, cx));
                    s.written_in_task(cx);
                }
                InputEvent::PressEnter {
                    secondary: true, ..
                } => {
                    s.fold_task(cx);
                    s.focus_opened(w, cx);
                }
                _ => {}
            }
        });
        let count = task.plan.steps.len();
        let id = task.id;
        let plan = &mut self.places.planner;
        plan.high.take();
        plan.folded = None;
        plan.turns += 1;
        let turn = plan.turns;
        if !steps {
            self.focus_opened(w, cx);
        }
        cx.spawn(async move |weak, cx| {
            cx.background_executor().timer(motion::fold()).await;
            let _ = weak.update(cx, |s, cx| {
                let plan = &mut s.places.planner;
                if plan.editor.as_ref().is_some_and(|e| e.turn == turn) {
                    plan.reveal(id);
                    cx.notify();
                }
            });
        })
        .detach();
        self.places.planner.editor = Some(Editor {
            task,
            base,
            dirty: false,
            title,
            text,
            step: None,
            away: false,
            turn,
            _words: [named, noted],
            _keep: None,
        });
        if steps {
            self.write_step(count, w, cx);
        }
        cx.notify();
    }

    /// Writes the step at `at`, or a new one past the last.
    fn write_step(&mut self, at: usize, w: &mut Window, cx: &mut Context<Self>) {
        self.end_step(cx);
        let Some(editor) = &self.places.planner.editor else {
            return;
        };
        let words = editor.task.plan.steps.get(at).map(|s| s.title.clone());
        let at = at.min(editor.task.plan.steps.len());
        let input = cx.new(|cx| {
            let input = InputState::new(w, cx)
                .placeholder("Add a step")
                .default_value(words.unwrap_or_default());
            input.focus(w, cx);
            input
        });
        let sub = cx.subscribe_in(&input, w, |s, input, event: &InputEvent, w, cx| {
            let step = |s: &Self| {
                let step = s.places.planner.editor.as_ref()?.step.as_ref()?;
                (step.1 == *input).then_some(step.0)
            };
            let Some(at) = step(s) else { return };
            match event {
                InputEvent::PressEnter { .. } if input.read(cx).value().trim().is_empty() => {
                    s.end_step(cx);
                    s.focus_opened(w, cx);
                }
                InputEvent::PressEnter { .. } => s.write_step(at + 1, w, cx),
                InputEvent::Blur => s.end_step(cx),
                _ => {}
            }
        });
        if let Some(editor) = &mut self.places.planner.editor {
            editor.step = Some((at, input, sub));
        }
        cx.notify();
    }

    /// Keeps the step that was written. Without words it goes.
    fn end_step(&mut self, cx: &mut Context<Self>) {
        let Some(editor) = &mut self.places.planner.editor else {
            return;
        };
        let Some((at, input, _)) = editor.step.take() else {
            return;
        };
        let words = input.read(cx).value().trim().to_owned();
        let steps = &mut editor.task.plan.steps;
        let room = steps.len() < 100;
        match steps.get_mut(at) {
            Some(_) if words.is_empty() => {
                steps.remove(at);
            }
            Some(step) if step.title != words && words.len() <= 1024 => step.title = words,
            None if !words.is_empty() && words.len() <= 1024 && room => steps.push(TaskStep {
                id: ResourceId::generate().to_string(),
                title: words,
                completed: false,
            }),
            _ => return cx.notify(),
        }
        self.changed_steps(cx);
    }

    fn changed_steps(&mut self, cx: &mut Context<Self>) {
        if let Some(editor) = &mut self.places.planner.editor {
            editor.dirty = true;
        }
        self.keep_opened(cx);
        cx.notify();
    }

    /// The open task, coming out of the row it was.
    pub(super) fn render_opened(
        &self,
        e: &Editor,
        two_lines: bool,
        window: &Window,
        cx: &Context<Self>,
    ) -> AnyElement {
        let look = cx.look();
        let high = self.places.planner.high.clone();
        let row = draw::row_height(two_lines);
        let content = div()
            .relative()
            .w_full()
            .flex_none()
            .child(self.opened_card(e, two_lines, window, cx))
            .child({
                let high = high.clone();
                gpui::canvas(move |b, _, _| high.set(b.size.height), |_, _, _, _| ())
                    .absolute()
                    .inset_0()
            });
        let card = div()
            .id("opened-task")
            .w_full()
            // In a list it is the row itself, grown. Only what lies over
            // something else is a piece of its own.
            .map(|el| {
                if self.places.planner.lies_over() {
                    el.bg(look.tone.raised)
                        .shadow(look.shadow(Depth::Overlay))
                        .lit(radius::card(), look.edge(Relief::Raised, Reach::Panel))
                } else {
                    el.bg(look.fill.quiet).rounded(radius::groove())
                }
            })
            // Not before the press ends: what is pressed would move away.
            .on_mouse_down_out(cx.listener(|s, _, _, cx| {
                let menu = s.menu_subject(cx).is_some();
                if let Some(e) = &mut s.places.planner.editor {
                    e.away = !menu;
                }
            }))
            .capture_any_mouse_up(cx.listener(move |s, _, _, cx| {
                let editor = s.places.planner.editor.as_mut();
                if editor.is_some_and(|e| std::mem::take(&mut e.away)) {
                    s.fold_task(cx);
                }
            }))
            .child(content);
        let card = if self.reduce() {
            card.into_any_element()
        } else {
            card.with_animation(
                ("unfold", e.turn),
                Animation::new(motion::fold()),
                move |el, t| {
                    if t >= 1. {
                        return el;
                    }
                    let way = 1. - (1. - t).powi(3);
                    let whole = high.get().max(row);
                    el.overflow_hidden().h(row + (whole - row) * way)
                },
            )
            .into_any_element()
        };
        div()
            .w_full()
            .py(space::s4())
            .child(card)
            .into_any_element()
    }

    fn opened_card(
        &self,
        e: &Editor,
        two_lines: bool,
        window: &Window,
        cx: &Context<Self>,
    ) -> AnyElement {
        let look = cx.look();
        let id = e.task.id;
        let done = e.task.state.closed();
        let ticking = self.ticking(id);
        let step = if two_lines {
            text::label()
        } else {
            zephium_ui::tokens::Step {
                weight: text::label().weight,
                ..text::reading()
            }
        };
        // The whole name shows until it is written in.
        let written = gpui::Focusable::focus_handle(e.title.read(cx), cx).is_focused(window);
        let name = if written {
            inline::words(&e.title, "Task name", step).into_any_element()
        } else {
            div()
                .id("opened-name")
                .cursor_text()
                .step(step)
                .text_color(look.ink.primary)
                .child(e.title.read(cx).value())
                .on_click(cx.listener(|s, _, w, cx| s.write_title(w, cx)))
                .into_any_element()
        };
        let weak = cx.weak_entity();
        // The mark stays with the first line of a long name.
        let head = div()
            .flex()
            .items_start()
            .gap(space::s12())
            .child(
                div().h(size::control_s()).flex().items_center().child(
                    StandButton::new(
                        "opened-done",
                        format!("Done: {}", e.task.title),
                        self.stand_of(id, e.task.state, ticking),
                    )
                    .fresh(ticking)
                    .on_press(act(cx, move |s, _, cx| s.tick_task(id, done, cx))),
                ),
            )
            .child(div().flex_1().min_w_0().py(space::s2()).child(name))
            .child(
                Button::icon("fold-task", Sign::Up, "Close")
                    .kind(ButtonKind::Bare)
                    .size(ButtonSize::Small)
                    .help_keys("Esc")
                    .on_press(act(cx, |s, w, cx| {
                        s.fold_task(cx);
                        s.focus_opened(w, cx);
                    })),
            );
        let body = div()
            .flex()
            .flex_col()
            .pl(size::mark() + space::s12())
            .gap(space::s8())
            .child(inline::note(&e.text, "Notes", move |url, _, cx| {
                let _ = weak.update(cx, |s, _| s.open_page(url, p::Origin::Field));
            }))
            .child(self.render_steps(e, cx))
            .children(self.render_about(e, cx));
        div()
            .w_full()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(space::s8())
                    .px(space::s8())
                    .pt(space::s6())
                    .pb(space::s8())
                    .child(head)
                    .child(body)
                    .child(
                        div()
                            .pl(size::mark() + space::s12())
                            .pt(space::s4())
                            .child(self.render_facts(e, cx)),
                    ),
            )
            .into_any_element()
    }

    fn render_steps(&self, e: &Editor, cx: &Context<Self>) -> AnyElement {
        let look = cx.look();
        let id = e.task.id;
        let done = e.task.state.closed();
        let mut list = div().flex().flex_col();
        let line = |i: usize| {
            div()
                .id(("step-row", i))
                .group("step")
                .min_h(size::control_m())
                .flex()
                .items_center()
                .gap(space::s8())
        };
        let writes = |at: usize| {
            let step = e.step.as_ref().filter(|s| s.0 == at)?;
            Some(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(inline::words(&step.1, "Step", text::body())),
            )
        };
        for (i, step) in e.task.plan.steps.iter().enumerate() {
            let toggle = act(cx, move |s, _, cx| {
                let step = s.places.planner.editor.as_mut();
                if let Some(step) = step.and_then(|e| e.task.plan.steps.get_mut(i)) {
                    step.completed = !step.completed;
                    s.changed_steps(cx);
                }
            });
            let title = step.title.clone();
            let check = Check::new(
                ("step", i),
                step.title.clone(),
                if step.completed {
                    Checked::Yes
                } else {
                    Checked::No
                },
            )
            .bare()
            .on_change(move |_, w, cx| toggle(w, cx));
            let mut row = line(i)
                .on_drag(Step(id, i), move |_, _, _, cx| {
                    cx.new(|_| Label(title.clone()))
                })
                .drag_over::<Step>(move |el, _, _, _| {
                    el.border_t_1().border_color(look.ink.secondary)
                })
                .on_drop(cx.listener(move |s, from: &Step, _, cx| {
                    if let Some(e) = &mut s.places.planner.editor
                        && e.task.id == from.0
                        && from.1 < e.task.plan.steps.len()
                        && from.1 != i
                    {
                        let step = e.task.plan.steps.remove(from.1);
                        e.task.plan.steps.insert(i, step);
                        s.changed_steps(cx);
                    }
                }))
                .child(check);
            if let Some(input) = writes(i) {
                list = list.child(row.child(input));
                continue;
            }
            row = row.child(
                div()
                    .id(("step-words", i))
                    .role(gpui::Role::Button)
                    .aria_label(format!("Edit step: {}", step.title))
                    .tab_index(0)
                    .focus_visible(|el| el.shadow(look.focus_shadow()))
                    .cursor_text()
                    .min_w_0()
                    .flex_1()
                    .py(space::s2())
                    .step(text::body())
                    .text_color(if step.completed {
                        look.ink.tertiary
                    } else {
                        look.ink.primary
                    })
                    .child(step.title.clone())
                    .on_click(cx.listener(move |s, _, w, cx| s.write_step(i, w, cx))),
            );
            if !step.completed && !done {
                let step = step.id.clone();
                row = row.child(
                    div()
                        .invisible()
                        .group_hover("step", |el| el.visible())
                        .child(
                            Button::icon(
                                ("promote", i),
                                Sign::Outside,
                                "Make it a task of its own",
                            )
                            .kind(ButtonKind::Bare)
                            .size(ButtonSize::Small)
                            .on_press(act(cx, move |s, _, cx| s.promote_step(step.clone(), cx))),
                        ),
                );
            }
            list = list.child(row);
        }
        let count = e.task.plan.steps.len();
        let side = size::control_s() - space::s8();
        let plus = div().flex().flex_none().justify_center().w(side).child(
            Glyph::new(Sign::Add)
                .size(size::icon_s())
                .color(look.ink.tertiary),
        );
        list.child(match writes(count) {
            Some(input) => line(count).child(plus).child(input),
            None => line(count)
                .role(gpui::Role::Button)
                .aria_label("Add a step")
                .tab_index(0)
                .focus_visible(|el| el.shadow(look.focus_shadow()))
                .cursor_text()
                .child(plus)
                .child(
                    div()
                        .step(text::body())
                        .text_color(look.ink.tertiary)
                        .child("Add a step"),
                )
                .on_click(cx.listener(move |s, _, w, cx| s.write_step(count, w, cx))),
        })
        .into_any_element()
    }

    fn promote_step(&mut self, step: String, cx: &mut Context<Self>) {
        self.end_step(cx);
        self.keep_opened(cx);
        if let Some(e) = &self.places.planner.editor {
            let edit = Edit::Promote(e.task.clone(), step);
            self.send_plan(e.base, edit, None, cx);
        }
    }

    /// The pages it came from, and the work an agent does on it.
    fn render_about(&self, e: &Editor, cx: &Context<Self>) -> Vec<AnyElement> {
        let look = cx.look();
        let mut about = Vec::new();
        let plate = |id: SharedString| {
            div()
                .id(id)
                .flex()
                .items_center()
                .gap(space::s8())
                .px(space::s8())
                .h(size::control_l())
                .rounded(radius::row())
                .bg(look.fill.quiet)
                .cursor_pointer()
                .hover(|el| el.bg(look.fill.quiet_hover))
                .role(gpui::Role::Button)
                .tab_index(0)
                .focus_visible(|el| el.shadow(look.focus_shadow()))
        };
        let words = |title: SharedString, detail: SharedString| {
            div()
                .flex()
                .flex_1()
                .min_w_0()
                .items_center()
                .gap(space::s8())
                .child(
                    div()
                        .min_w_0()
                        .one_line()
                        .step(text::body())
                        .text_color(look.ink.primary)
                        .child(title),
                )
                .child(
                    div()
                        .flex_none()
                        .step(text::small())
                        .text_color(look.ink.tertiary)
                        .child(detail),
                )
        };
        let workspace = e.task.context.workspace;
        for card in e.task.context.cards.iter().copied().take(4) {
            let (title, site, _) = self.page_words(card);
            let Some(workspace) = workspace else { continue };
            about.push(
                plate(format!("about-{card}").into())
                    .aria_label(format!("{title}, {site}"))
                    .child(self.mark_of(card, size::icon_m(), cx))
                    .child(words(title, site))
                    .on_click(cx.listener(move |s, _, w, cx| {
                        s.fold_task(cx);
                        s.task_card(workspace, card, w, cx)
                    }))
                    .into_any_element(),
            );
        }
        let row = self
            .places
            .planner
            .rows()
            .iter()
            .find(|r| r.id == e.task.id);
        if let Some(card) = self.giving_card(e, cx) {
            about.push(card);
        } else if let Some(line) = self.who_line(e.task.id, cx) {
            about.push(line);
        } else if let Some((run, state)) = row.and_then(|r| r.run) {
            let (mark, doing) = self.say_work(run, state);
            let go = match mark {
                RunState::Waiting => "Answer",
                _ => "Show the work",
            };
            about.push(
                plate("about-run".into())
                    .aria_label(format!("{doing}, {go}"))
                    .child(crate::shell::creature::at_work(mark))
                    .child(words(doing, go.into()))
                    .on_click(cx.listener(move |s, _, w, cx| {
                        s.fold_task(cx);
                        s.open_work(run, w, cx)
                    }))
                    .into_any_element(),
            );
        }
        about
    }

    /// What is known of it, each to press and change. The rest has one place
    /// to be added from.
    fn render_facts(&self, e: &Editor, cx: &Context<Self>) -> AnyElement {
        let look = cx.look();
        let today = self.today();
        let t = &e.task;
        let id = t.id;
        let mut facts = div().flex().flex_wrap().items_center().gap(space::s4());
        // Where it stands comes from the chip itself, not the pointer.
        let open = |menu: TaskMenu| act_at(cx, move |s, _, w, cx| s.task_menu(menu, w, cx));
        let chip = |menu: TaskMenu, words: String| {
            Chip::new(menu.key(), words)
                .flat()
                .on(self.menu_subject(cx) == Some(Subject::Task(menu)))
                .on_open(open(menu))
        };
        let bare = |menu: TaskMenu, sign, name: &'static str| {
            Button::icon(menu.key(), sign, name)
                .kind(ButtonKind::Bare)
                .size(ButtonSize::Small)
                .on(self.menu_subject(cx) == Some(Subject::Task(menu)))
                .on_open(open(menu))
        };
        // Given away it is being done, whoever does it.
        let stands = match t.state {
            p::TaskState::Inbox | p::TaskState::Ready if self.work.is_away(id) => {
                p::TaskState::Running
            }
            state => state,
        };
        let state = StandMark::new(draw::stand(stands, false));
        let menu = TaskMenu::State(id);
        let mut parts = vec![(
            menu,
            Some(
                chip(menu, draw::say_state(stands).into())
                    .picture(state.size(size::icon_s() - space::s2())),
            ),
        )];
        parts.push((
            TaskMenu::Who(id),
            self.who_chip(id, cx).map(|chip| {
                let menu = TaskMenu::Who(id);
                chip.on(self.menu_subject(cx) == Some(Subject::Task(menu)))
                    .on_open(open(menu))
            }),
        ));
        let when = match (t.due, &t.due_time) {
            (Some(day), Some(time)) => Some(format!("{} {time}", words::say_day(day, today))),
            (Some(day), None) => Some(words::say_day(day, today)),
            (None, _) if t.plan.someday => Some("Someday".into()),
            (None, _) => None,
        };
        let when = when.map(|when| match &t.repeat {
            Some(repeat) => format!("{when}, {}", words::say_repeat(repeat).to_lowercase()),
            None => when,
        });
        let menu = TaskMenu::Day(id);
        parts.push((menu, when.map(|w| chip(menu, w).sign(Sign::Calendar))));
        let menu = TaskMenu::Deadline(id);
        let by = t
            .deadline
            .map(|d| format!("By {}", words::say_day(d, today)));
        parts.push((menu, by.map(|by| chip(menu, by).sign(Sign::Bell))));
        let menu = TaskMenu::Length(id);
        let takes = t.plan.duration.map(menus::say_minutes);
        parts.push((menu, takes.map(|m| chip(menu, m).sign(Sign::Clock))));
        let menu = TaskMenu::Project(id);
        let mut projects = self.places.planner.projects.iter();
        let project = projects.find(|p| Some(p.id) == t.project);
        let project = project.map(|p| chip(menu, p.title.clone()).sign(Sign::Folder));
        parts.push((menu, project));
        let menu = TaskMenu::Priority(id);
        let level = menus::level(t.plan.priority);
        let priority = (level > 0).then(|| {
            chip(menu, menus::say_priority(t.plan.priority).into()).picture(Weight::new(level))
        });
        parts.push((menu, priority));
        let menu = TaskMenu::Labels(id);
        let labels = t.plan.labels.iter().map(|l| format!("#{l}"));
        let labels = labels.collect::<Vec<_>>().join(" ");
        parts.push((menu, (!labels.is_empty()).then(|| chip(menu, labels))));
        let known = |(menu, chip): &(TaskMenu, Option<Chip>)| {
            chip.is_some() || matches!(menu, TaskMenu::Who(_))
        };
        let whole = parts.iter().all(known);
        for (menu, chip) in parts {
            match chip {
                Some(chip) => facts = facts.child(self.spot(menu.key(), chip.into_any_element())),
                None => {
                    // Its menu opens from where it is added.
                    let mut spots = self.places.planner.spots.borrow_mut();
                    spots.remove(menu.key());
                }
            }
        }
        if !whole {
            let menu = TaskMenu::Add(id);
            let add = bare(menu, Sign::Add, "Add a day, a project and more");
            facts = facts.child(self.spot(menu.key(), add.into_any_element()));
        }
        let menu = TaskMenu::Task(id);
        let row = self.places.planner.rows().iter().find(|r| r.id == id);
        facts
            .child(div().flex_1())
            .when(
                row.is_some_and(|r| r.run.is_none())
                    && t.state == p::TaskState::Ready
                    && t.repeat.is_none()
                    && self.work.item(id).is_none()
                    && self.others_help(),
                |el| {
                    let who = TaskMenu::Who(id);
                    let give = Button::new("give", "Give it to…")
                        .size(ButtonSize::Small)
                        .kind(ButtonKind::Bare)
                        .sign(Sign::Person)
                        .on_open(open(who));
                    el.child(self.spot(who.key(), give.into_any_element()))
                },
            )
            .child(self.spot(
                menu.key(),
                bare(menu, Sign::More, "More").into_any_element(),
            ))
            .text_color(look.ink.secondary)
            .on_mouse_down(MouseButton::Left, |_, _, _| {})
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn labels_leave_the_name_only_where_a_name_is_left() {
        let read = |s: &str| super::labels(s);
        assert_eq!(
            read("Call Anna #home  #calls"),
            ("Call Anna".into(), vec!["home".into(), "calls".into()])
        );
        assert_eq!(read("Fix issue #42"), ("Fix issue #42".into(), vec![]));
        assert_eq!(read("#home"), ("#home".into(), vec![]));
    }
}
