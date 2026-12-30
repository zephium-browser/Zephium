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
        adding::{Fact, Field},
        beside::{dot, thumb},
        inline, Button, ButtonKind, ButtonSize, Check, Checked, RunState, StandButton, StandMark,
        Typed as _, Weight,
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
        cx.notify();
        true
    }

    /// Keeps what was written in the open task, which stays until another one
    /// takes its place.
    fn settle_opened(&mut self, cx: &mut Context<Self>) -> bool {
        self.end_step(cx);
        self.places.planner.giving = None;
        if self.read_editor(true, cx).is_none() {
            return false;
        }
        if let Some(e) = &mut self.places.planner.editor
            && std::mem::take(&mut e.dirty)
        {
            let (base, task) = (e.base, e.task.clone());
            self.send_plan(base, Edit::Update(task), None, cx);
        }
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
        let stays = self.places.planner.opened(at).is_some();
        if !(stays && self.settle_opened(cx)) {
            self.fold_task(cx);
            if self.places.planner.editor.is_some() {
                return;
            }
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
            .child({
                let close = Button::icon("fold-task", Sign::Close, "Close")
                    .kind(ButtonKind::Bare)
                    .size(ButtonSize::Small)
                    .help_keys("Esc")
                    .on_press(act(cx, |s, w, cx| {
                        s.fold_task(cx);
                        s.focus_opened(w, cx);
                    }));
                div().p(space::s8()).child(self.opened_task(
                    e,
                    Some(close.into_any_element()),
                    window,
                    cx,
                ))
            })
            .child({
                let high = high.clone();
                gpui::canvas(move |b, _, _| high.set(b.size.height), |_, _, _, _| ())
                    .absolute()
                    .inset_0()
            });
        // Beside the hours it lies on the same ground as they do.
        let beside = self.places.planner.calendar.as_ref();
        let depth = if beside.is_some_and(|cal| cal.whole && cal.beside) {
            Depth::Card
        } else {
            Depth::Overlay
        };
        let card = div()
            .id("opened-task")
            .w_full()
            // In a list it is the row itself, grown. Only what lies over
            // something else is a piece of its own.
            .map(|el| {
                if self.places.planner.lies_over() {
                    el.bg(look.tone.raised)
                        .shadow(look.shadow(depth))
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

    /// All of one task: what it is called and says, its steps, the pages it
    /// belongs to, and what is known of it.
    pub(super) fn opened_task(
        &self,
        e: &Editor,
        end: Option<AnyElement>,
        window: &Window,
        cx: &Context<Self>,
    ) -> AnyElement {
        let look = cx.look();
        let id = e.task.id;
        let done = e.task.state.closed();
        let ticking = self.ticking(id, done);
        let step = text::title();
        // The whole name shows until it is written in.
        let written = gpui::Focusable::focus_handle(e.title.read(cx), cx).is_focused(window);
        let name = if written {
            inline::words(&e.title, "Task name", step).into_any_element()
        } else {
            div()
                .id("opened-name")
                .cursor_text()
                .step(step)
                .text_color(if done {
                    look.ink.tertiary
                } else {
                    look.ink.primary
                })
                .child(e.title.read(cx).value())
                .on_click(cx.listener(|s, _, w, cx| s.write_title(w, cx)))
                .into_any_element()
        };
        let weak = cx.weak_entity();
        // The mark stays with the first line of a long name.
        let head = div()
            .flex()
            .items_start()
            .gap(space::s8() + space::s2())
            .px(space::s8())
            .pt(space::s6())
            .child(
                div().h(step.line).flex().items_center().child(
                    StandButton::new(
                        "opened-done",
                        format!("Done: {}", e.task.title),
                        self.stand_of(id, e.task.state, ticking),
                    )
                    .fresh(ticking)
                    .on_press(act(cx, move |s, _, cx| s.tick_task(id, done, cx))),
                ),
            )
            .child(div().flex_1().min_w_0().child(name))
            .children(end);
        let mut about: Vec<_> = self.render_pages(e, cx).into_iter().collect();
        about.extend(self.notes_of_task(id, cx));
        about.extend(self.render_about(e, cx));
        div()
            .w_full()
            .flex()
            .flex_col()
            .child(head)
            .child(
                div()
                    .px(space::s8())
                    .pt(space::s6())
                    .pb(space::s8())
                    .text_color(look.ink.secondary)
                    .child(inline::note(&e.text, "Notes", move |url, _, cx| {
                        let _ = weak.update(cx, |s, _| s.open_page(url, p::Origin::Field));
                    })),
            )
            .child(div().px(space::s8()).child(self.render_steps(e, cx)))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(space::s8())
                    .pt(space::s12())
                    .when(!about.is_empty(), |el| el.pb(space::s12()))
                    .children(about),
            )
            .child(self.render_facts(e, cx))
            .into_any_element()
    }

    /// The pages and the workspace it belongs to, as they were left.
    fn render_pages(&self, e: &Editor, cx: &Context<Self>) -> Option<AnyElement> {
        let look = cx.look();
        let context = &e.task.context;
        let first = context.cards.first().copied();
        let workspace = context.workspace?;
        let name = self.name_of_workspace(workspace);
        let here = self.workspace() == Some(workspace);
        let mut cards = context.cards.clone();
        if let Some(Some(kept)) = self.store.previews.get(&workspace) {
            let pages = kept
                .cards
                .iter()
                .filter(|c| matches!(c.kind, p::CardKind::Page(_)));
            cards.extend(pages.map(|c| c.id));
        }
        let mut seen = std::collections::HashSet::new();
        cards.retain(|card| seen.insert(*card));
        // One page says its name, more of them what they are together.
        let title = match (&name, first) {
            (_, Some(card)) if cards.len() == 1 => self.page_words(card).0,
            (Some(name), _) => name.clone().into(),
            (None, Some(card)) => self.page_words(card).0,
            (None, None) => return None,
        };
        let left = self.store.state.places.visits.get(&workspace).copied();
        let left = left.or_else(|| {
            let mut rows = self.store.state.places.active.iter();
            rows.find(|row| row.id == workspace)?.opened_ms
        });
        let left = left.filter(|_| !here).and_then(|ms| {
            let at = jiff::Timestamp::from_millisecond(ms).ok()?;
            let day = at.to_zoned(jiff::tz::TimeZone::system()).date();
            let day: Date = day.to_string().parse().ok()?;
            Some(words::say_day(day, self.today()).to_lowercase())
        });
        let mut said = Vec::new();
        if cards.len() == 1 {
            said.extend(name.filter(|name| **name != *title));
        } else {
            said.push(format!("{} pages", cards.len()));
        }
        said.extend(left.map(|day| format!("left {day}")));
        let pictures: Vec<_> = {
            let board = self.board.borrow();
            let shown = cards.iter().take(3);
            shown
                .map(|card| (*card, board.media.clear_picture(*card)))
                .collect()
        };
        let gap = space::s6();
        let wide = self.places.planner.wide.min(size::menu_wide() * 1.6);
        let each = (wide - space::s8() * 2. - gap * 2.) / 3.;
        // Marks alone say no more than the line under them.
        let any = pictures.iter().any(|(_, picture)| picture.is_some());
        let row = any.then(|| {
            div()
                .flex()
                .gap(gap)
                .children(pictures.into_iter().map(|(card, picture)| {
                    let mark = self.mark_of(card, size::icon_m(), cx);
                    let round = radius::badge();
                    thumb(picture, mark, (each, each * 0.66), round, &look)
                }))
        });
        let press = act(cx, move |s, w, cx| {
            s.fold_task(cx);
            match first {
                Some(card) => s.task_card(workspace, card, w, cx),
                None => s.enter_workspace(workspace, w, cx),
            }
        });
        let mark = first.filter(|_| !any);
        let mark = mark.map(|card| self.mark_of(card, size::icon_m(), cx));
        Some(
            div()
                .flex()
                .flex_col()
                .gap(space::s8())
                .p(space::s8())
                .bg(look.raised.tile)
                .lit(radius::card(), look.edge(Relief::Raised, Reach::Panel))
                .children(row)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(space::s8())
                        .children(mark)
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(
                                    div()
                                        .one_line()
                                        .step(text::label())
                                        .text_color(look.ink.primary)
                                        .child(title),
                                )
                                .when(!said.is_empty(), |el| {
                                    el.child(
                                        div()
                                            .one_line()
                                            .step(text::small())
                                            .figures()
                                            .text_color(look.ink.tertiary)
                                            .child(said.join(", ")),
                                    )
                                }),
                        )
                        .child(
                            Button::new("task-continue", if here { "Show" } else { "Continue" })
                                .size(ButtonSize::Small)
                                .on_press(press),
                        ),
                )
                .into_any_element(),
        )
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

    /// The work somebody else does on it.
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

    /// What is known of it, a line for each to press and change. Under them
    /// what could be said about it as well.
    fn render_facts(&self, e: &Editor, cx: &Context<Self>) -> AnyElement {
        let look = cx.look();
        let today = self.today();
        let t = &e.task;
        let id = t.id;
        let on = |menu: TaskMenu| self.menu_subject(cx) == Some(Subject::Task(menu));
        // Where it stands comes from the line itself, not the pointer.
        let open = |menu: TaskMenu| act_at(cx, move |s, _, w, cx| s.task_menu(menu, w, cx));
        let mut lines: Vec<AnyElement> = Vec::new();
        let mut could: Vec<AnyElement> = Vec::new();
        let glyph = |sign: Sign| {
            let glyph = Glyph::new(sign).size(size::icon_s());
            glyph.color(look.ink.secondary).into_any_element()
        };
        let mut line = |menu: TaskMenu, name: &'static str, lead: AnyElement, said: String| {
            let quiet = said.is_empty();
            let said = match menu {
                TaskMenu::Day(_) if quiet => "No day".into(),
                TaskMenu::Project(_) if quiet => "Inbox".into(),
                _ => said,
            };
            let fact = Fact::new(menu.key(), name, said, open(menu))
                .lead(lead)
                .quiet(quiet)
                .on(on(menu));
            let fact = self.spot(menu.key(), fact.into_any_element());
            lines.push(fact.into_any_element());
        };
        // Given away it is being done, whoever does it.
        let stands = match t.state {
            p::TaskState::Inbox | p::TaskState::Ready if self.work.is_away(id) => {
                p::TaskState::Running
            }
            state => state,
        };
        let mark = StandMark::new(draw::stand(stands, false)).size(size::icon_s());
        let said = draw::say_state(stands).into();
        line(TaskMenu::State(id), "Status", mark.into_any_element(), said);
        let when = match (t.due, &t.due_time) {
            (Some(day), Some(time)) => format!("{}, {time}", words::say_day(day, today)),
            (Some(day), None) => words::say_day(day, today),
            (None, _) if t.plan.someday => "Someday".into(),
            (None, _) => String::new(),
        };
        line(TaskMenu::Day(id), "Day", glyph(Sign::Calendar), when);
        let mut missing = Vec::new();
        let by = t.deadline.map(|d| words::say_day(d, today));
        match by {
            Some(by) => line(TaskMenu::Deadline(id), "Deadline", glyph(Sign::Warning), by),
            None => missing.push((TaskMenu::Deadline(id), "Deadline", Sign::Warning)),
        }
        match &t.repeat {
            Some(repeat) => {
                let said = words::say_repeat(repeat);
                line(TaskMenu::Repeat(id), "Repeat", glyph(Sign::Reload), said)
            }
            None => missing.push((TaskMenu::Repeat(id), "Repeat", Sign::Reload)),
        }
        match t.plan.duration {
            Some(m) => {
                let said = menus::say_minutes(m);
                line(TaskMenu::Length(id), "Length", glyph(Sign::Clock), said)
            }
            None => missing.push((TaskMenu::Length(id), "Length", Sign::Clock)),
        }
        // It rings at its hour by itself.
        if t.due_time.is_some() {
            let said = menus::say_remind(reminds(t).unwrap_or(0));
            line(TaskMenu::Remind(id), "Remind", glyph(Sign::Bell), said);
        }
        let (name, lead) = match self.places.planner.list_named(t.project) {
            Some((name, ink)) => (name.to_string(), dot(ink).into_any_element()),
            None => (String::new(), glyph(Sign::Inbox)),
        };
        line(TaskMenu::Project(id), "List", lead, name);
        let level = menus::level(t.plan.priority);
        if level > 0 {
            let said = menus::say_priority(t.plan.priority).into();
            let lead = Weight::new(level).into_any_element();
            line(TaskMenu::Priority(id), "Priority", lead, said);
        } else {
            missing.insert(0, (TaskMenu::Priority(id), "Priority", Sign::Bars));
        }
        if t.plan.labels.is_empty() {
            missing.push((TaskMenu::Labels(id), "Label", Sign::Bookmark));
        } else {
            let labels: Vec<_> = t.plan.labels.iter().map(|l| format!("#{l}")).collect();
            let lead = glyph(Sign::Bookmark);
            line(TaskMenu::Labels(id), "Labels", lead, labels.join(" "));
        }
        let row = self.places.planner.rows().iter().find(|r| r.id == id);
        if row.is_some_and(|r| r.run.is_none())
            && t.state == p::TaskState::Ready
            && t.repeat.is_none()
            && self.work.item(id).is_none()
            && self.others_help()
        {
            missing.push((TaskMenu::Who(id), "Give to an agent", Sign::Agent));
        }
        if !self.store.link.private {
            let title = t.title.clone();
            let field = Field::new("write-note", Sign::Note, "Write a note about it", "Note")
                .on_press(act(cx, move |s, w, cx| s.note_for_task(id, &title, w, cx)));
            could.push(field.into_any_element());
        }
        for (menu, name, sign) in missing {
            let field = Field::new(menu.key(), sign, name, name)
                .on(on(menu))
                .on_open(open(menu));
            could.push(
                self.spot(menu.key(), field.into_any_element())
                    .into_any_element(),
            );
        }
        div()
            .flex()
            .flex_col()
            .children(lines)
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(space::s2())
                    .pt(space::s8())
                    .children(could),
            )
            .on_mouse_down(MouseButton::Left, |_, _, _| {})
            .into_any_element()
    }
}

/// How long before its hour it rings.
pub(super) fn reminds(t: &p::Task) -> Option<u16> {
    t.plan.reminders.iter().find_map(|r| match r {
        zephium_core::tasks::Reminder::BeforeDue { minutes } => Some(*minutes),
        _ => None,
    })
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
