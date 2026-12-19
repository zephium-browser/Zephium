//! Two places beside the canvas: Tasks, with what runs, waits and is done
//! (outside agents included), and what Zephium knows, fact by fact.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, px, AnyElement, AppContext as _, Context, Entity, FontWeight, Hsla, InteractiveElement,
    IntoElement, ParentElement, SharedString, StatefulInteractiveElement as _, Styled, Window,
};
use gpui_component::input::{Input, InputState};
use zephium_ui::look::{radius, space, text, Elevation};
use zephium_ui::style::TextStyled;
use zephium_ui::{Button, ButtonKind, ButtonSize, Icon, IconName};

use super::Shell;
use crate::model::{ResourceId, WorkspaceId};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Panel {
    Tasks,
    Knows,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TaskState {
    Running,
    /// Stopped for the person: a step to allow, a sign-in, a choice.
    Waiting,
    Failed,
    Done,
}

#[derive(Clone)]
pub struct TaskRow {
    pub id: ResourceId,
    pub title: SharedString,
    pub state: TaskState,
    /// Where it stands, in words: "Reading 3 pages", "Send the email to Anna?".
    pub detail: SharedString,
    pub workspace: Option<(WorkspaceId, SharedString)>,
    /// An outside agent's own name, when one runs it.
    pub by: Option<SharedString>,
}

/// An agent from outside Zephium that works through it.
#[derive(Clone)]
pub struct Outside {
    pub id: ResourceId,
    /// The name it gives itself.
    pub name: SharedString,
    /// What it may touch, each as a short phrase.
    pub may: Vec<SharedString>,
    pub seen: SharedString,
    pub cut: bool,
}

#[derive(Clone, Default)]
pub struct TasksView {
    pub tasks: Vec<TaskRow>,
    pub outside: Vec<Outside>,
}

#[derive(Clone)]
pub struct Fact {
    pub id: ResourceId,
    pub text: SharedString,
    /// Where it came from: "You said it, 4 Dec", "Read on the flights page".
    pub from: SharedString,
    pub workspace: Option<WorkspaceId>,
}

/// What Zephium knows in one space.
#[derive(Clone)]
pub struct Known {
    pub space: SharedString,
    pub facts: Vec<Fact>,
}

/// What the person did in these places, for the host.
#[derive(Clone, Debug)]
pub enum PlaceIntent {
    OpenTask(ResourceId),
    OpenWorkspace(WorkspaceId),
    CutAccess(ResourceId),
    Correct { fact: ResourceId, text: String },
    Forget(ResourceId),
}

#[derive(Default)]
pub struct PlacesState {
    pub(super) open: Option<Panel>,
    tasks: TasksView,
    known: Vec<Known>,
    editing: Option<(ResourceId, Entity<InputState>)>,
}

impl gpui::EventEmitter<PlaceIntent> for Shell {}

impl Shell {
    pub fn set_tasks(&mut self, tasks: TasksView, cx: &mut Context<Self>) {
        self.places.tasks = tasks;
        cx.notify();
    }

    pub fn set_known(&mut self, known: Vec<Known>, cx: &mut Context<Self>) {
        self.places.known = known;
        cx.notify();
    }

    /// Opens Tasks or what Zephium knows over the canvas, or closes it.
    pub fn show_panel(&mut self, panel: Option<Panel>, cx: &mut Context<Self>) {
        self.places.open = panel;
        self.places.editing = None;
        cx.notify();
    }

    /// How many things wait for the person, for the sidebar.
    pub(super) fn waiting(&self) -> usize {
        self.places
            .tasks
            .tasks
            .iter()
            .filter(|t| matches!(t.state, TaskState::Waiting | TaskState::Failed))
            .count()
    }

    /// What waits for the person, newest first, for an empty Today.
    pub(super) fn places_waiting(&self) -> Vec<ResourceId> {
        self.places
            .tasks
            .tasks
            .iter()
            .rev()
            .filter(|t| matches!(t.state, TaskState::Waiting | TaskState::Failed))
            .map(|t| t.id)
            .collect()
    }

    pub(super) fn places_task(&self, id: ResourceId) -> Option<TaskRow> {
        self.places.tasks.tasks.iter().find(|t| t.id == id).cloned()
    }

    /// How many tasks there are, for the sidebar.
    /// The most pressing state of what runs in each workspace: waiting for
    /// the person first, then failed, then working.
    pub(super) fn workspace_runs(
        &self,
    ) -> std::collections::HashMap<WorkspaceId, zephium_ui::parts::RunState> {
        use zephium_ui::parts::{RunState, Turning};
        let rank = |s: RunState| match s {
            RunState::Waiting => 3,
            RunState::Failed => 2,
            _ => 1,
        };
        let mut runs = std::collections::HashMap::new();
        for t in &self.places.tasks.tasks {
            let state = match t.state {
                TaskState::Running => RunState::Working(Turning::Going),
                TaskState::Waiting => RunState::Waiting,
                TaskState::Failed => RunState::Failed,
                TaskState::Done => continue,
            };
            if let Some((w, _)) = &t.workspace {
                let slot = runs.entry(*w).or_insert(state);
                if rank(state) > rank(*slot) {
                    *slot = state;
                }
            }
        }
        runs
    }

    pub(super) fn task_count(&self) -> usize {
        self.places.tasks.tasks.len()
    }

    #[cfg(feature = "check-app")]
    pub(super) fn has_places(&self) -> (bool, bool) {
        (
            !self.places.tasks.tasks.is_empty() || !self.places.tasks.outside.is_empty(),
            !self.places.known.is_empty(),
        )
    }

    pub(super) fn place_intent(
        &mut self,
        i: PlaceIntent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match &i {
            PlaceIntent::OpenWorkspace(w) => {
                self.places.open = None;
                self.enter_workspace(*w, window, cx);
            }
            PlaceIntent::Correct { .. } => self.places.editing = None,
            PlaceIntent::Forget(_) | PlaceIntent::CutAccess(_) => {}
            PlaceIntent::OpenTask(_) => self.places.open = None,
        }
        cx.emit(i);
        cx.notify();
    }

    /// Starts correcting a fact in place.
    pub fn correct_fact(&mut self, id: ResourceId, window: &mut Window, cx: &mut Context<Self>) {
        let text = self
            .places
            .known
            .iter()
            .flat_map(|k| &k.facts)
            .find(|f| f.id == id)
            .map(|f| f.text.to_string())
            .unwrap_or_default();
        let input = cx.new(|cx| {
            let mut s = InputState::new(window, cx);
            s.set_value(text, window, cx);
            s.focus(window, cx);
            s
        });
        self.places.editing = Some((id, input));
        cx.notify();
    }

    pub(super) fn render_panel(
        &mut self,
        cw: f32,
        ch: f32,
        cx: &mut Context<Self>,
    ) -> Option<(AnyElement, gpui::Bounds<gpui::Pixels>)> {
        let panel = self.places.open?;
        let look = self.look;
        let p = look.palette;
        let w = (cw - 64.).min(720.);
        let x = (cw - w) / 2.;
        let y = 48.;
        let h = ch - y - 120.;
        let (title, lead, body) = match panel {
            Panel::Tasks => (
                "Tasks",
                "What runs for you, what waits for you, and what is done.",
                self.tasks_body(cx),
            ),
            Panel::Knows => (
                "What Zephium knows",
                "Facts it keeps to answer you, and where each came from. Correct or forget any of them.",
                self.knows_body(cx),
            ),
        };
        let el = div()
            .id("panel")
            .absolute()
            .left(px(x))
            .top(px(y))
            .w(px(w))
            .h(px(h))
            .rounded(px(22.))
            .bg(if look.is_dark() {
                p.surface.overlay
            } else {
                p.surface.content
            })
            .border_1()
            .border_color(if look.is_dark() {
                p.control.border
            } else {
                p.separator
            })
            .shadow(look.depth(Elevation::Popover))
            .occlude()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex_none()
                    .px(space::S24)
                    .pt(space::S20)
                    .pb(space::S12)
                    .flex()
                    .items_start()
                    .gap(space::S12)
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .gap(space::S4)
                            .child(
                                div()
                                    .text_step(text::TITLE2)
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(p.text.primary)
                                    .child(title),
                            )
                            .child(
                                div()
                                    .text_step(text::BODY)
                                    .text_color(p.text.secondary)
                                    .child(lead),
                            ),
                    )
                    .child(
                        Button::icon("panel-close", IconName::Cancel, "Close")
                            .size(ButtonSize::Regular)
                            .on_click({
                                let shell = cx.entity().downgrade();
                                move |_, cx| {
                                    let _ = shell.update(cx, |this, cx| this.show_panel(None, cx));
                                }
                            }),
                    ),
            )
            .child(
                div()
                    .id("panel-body")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px(space::S24)
                    .pb(space::S24)
                    .child(body),
            )
            .into_any_element();
        Some((
            el,
            gpui::Bounds::new(gpui::point(px(x), px(y)), gpui::size(px(w), px(h))),
        ))
    }

    fn tasks_body(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let look = self.look;
        let p = look.palette;
        let view = self.places.tasks.clone();
        let group = |state: &[TaskState]| -> Vec<TaskRow> {
            view.tasks
                .iter()
                .filter(|t| state.contains(&t.state))
                .cloned()
                .collect()
        };
        let sections = [
            (
                "Waits for you",
                group(&[TaskState::Waiting, TaskState::Failed]),
            ),
            ("Running", group(&[TaskState::Running])),
            ("Done", group(&[TaskState::Done])),
        ];
        let mut col = div().flex().flex_col().gap(space::S20);
        if view.tasks.is_empty() {
            col = col.child(quiet(
                "Nothing is running. Ask something in the field and it shows here while it works.",
                p.text.tertiary,
            ));
        }
        for (name, rows) in sections {
            if rows.is_empty() {
                continue;
            }
            col = col.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(space::S4)
                    .child(heading(name, rows.len(), &look))
                    .children(rows.into_iter().map(|t| self.task_row(t, cx))),
            );
        }
        if !view.outside.is_empty() {
            col = col.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(space::S4)
                    .child(heading("Outside agents", view.outside.len(), &look))
                    .child(div().pb(space::S4).child(quiet(
                        "Access granted to programs working through Zephium.",
                        p.text.tertiary,
                    )))
                    .children(view.outside.into_iter().map(|o| self.outside_row(o, cx))),
            );
        }
        col.into_any_element()
    }

    fn task_row(&self, t: TaskRow, cx: &mut Context<Self>) -> AnyElement {
        let look = self.look;
        let p = look.palette;
        let (tone, glyph): (Hsla, Option<IconName>) = match t.state {
            TaskState::Running => (p.accent, None),
            TaskState::Waiting => (p.status.warning, Some(IconName::Alert)),
            TaskState::Failed => (p.status.warning, Some(IconName::AlertCircle)),
            TaskState::Done => (p.status.positive, Some(IconName::Tick)),
        };
        let id = t.id;
        let shell = cx.entity().downgrade();
        let target = t.workspace.as_ref().map(|w| w.0);
        div()
            .id(zephium_ui::element_id(
                b"task",
                u128::from_be_bytes(id.bytes()),
            ))
            .role(gpui::Role::Button)
            .aria_label(t.title.clone())
            .mx(px(-12.))
            .px(px(12.))
            .py(space::S6)
            .rounded(radius::PANEL)
            .flex()
            .items_center()
            .gap(space::S12)
            .cursor_pointer()
            .hover(move |s| s.bg(p.control.fill))
            .on_click(move |_, window, cx| {
                let i = match target {
                    Some(w) => PlaceIntent::OpenWorkspace(w),
                    None => PlaceIntent::OpenTask(id),
                };
                let _ = shell.update(cx, |this, cx| this.place_intent(i, window, cx));
            })
            .child(
                div()
                    .flex_none()
                    .size(px(30.))
                    .rounded(radius::BUTTON)
                    .bg(tone.opacity(if look.is_dark() { 0.16 } else { 0.1 }))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(match glyph {
                        Some(g) => Icon::new(g).size(px(15.)).color(tone).into_any_element(),
                        None => div()
                            .size(px(8.))
                            .rounded_full()
                            .bg(tone)
                            .into_any_element(),
                    }),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(
                        div()
                            .flex()
                            .items_baseline()
                            .gap(space::S6)
                            .child(
                                div()
                                    .min_w_0()
                                    .one_line()
                                    .text_step(text::BODY)
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(p.text.primary)
                                    .child(t.title.clone()),
                            )
                            .when_some(t.by.clone(), |el, by| {
                                el.child(
                                    div()
                                        .flex_none()
                                        .text_step(text::SUBHEAD)
                                        .text_color(p.text.tertiary)
                                        .child(format!("by {by}")),
                                )
                            }),
                    )
                    .child(
                        div()
                            .one_line()
                            .text_step(text::CALLOUT)
                            .text_color(if t.state == TaskState::Waiting {
                                p.text.secondary
                            } else {
                                p.text.tertiary
                            })
                            .child(t.detail.clone()),
                    ),
            )
            .when_some(t.workspace.map(|w| w.1), |el, name| {
                el.child(
                    div()
                        .flex_none()
                        .max_w(px(200.))
                        .flex()
                        .items_center()
                        .gap(px(4.))
                        .text_step(text::CALLOUT)
                        .text_color(p.text.tertiary)
                        .child(div().one_line().child(name))
                        .child(
                            Icon::new(IconName::ArrowRight)
                                .size(px(12.))
                                .color(p.text.tertiary),
                        ),
                )
            })
            .into_any_element()
    }

    fn outside_row(&self, o: Outside, cx: &mut Context<Self>) -> AnyElement {
        let look = self.look;
        let p = look.palette;
        let id = o.id;
        let shell = cx.entity().downgrade();
        let initial: String = o.name.chars().take(1).collect();
        div()
            .py(space::S6)
            .flex()
            .items_start()
            .gap(space::S12)
            .opacity(if o.cut { 0.6 } else { 1. })
            .child(
                div()
                    .flex_none()
                    .size(px(30.))
                    .rounded(radius::BUTTON)
                    .bg(p.control.fill)
                    .border_1()
                    .border_color(p.separator)
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_step(text::CALLOUT)
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(p.text.secondary)
                    .child(initial),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .child(
                        div()
                            .flex()
                            .items_baseline()
                            .gap(space::S6)
                            .child(
                                div()
                                    .text_step(text::BODY)
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(p.text.primary)
                                    .child(o.name.clone()),
                            )
                            .child(
                                div()
                                    .text_step(text::SUBHEAD)
                                    .text_color(p.text.tertiary)
                                    .child(o.seen.clone()),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap(px(6.))
                            .children(o.may.iter().map(|m| {
                                div()
                                    .h(px(22.))
                                    .px(space::S6)
                                    .rounded(px(6.))
                                    .bg(p.control.fill.opacity(0.8))
                                    .flex()
                                    .items_center()
                                    .text_step(text::SUBHEAD)
                                    .text_color(p.text.secondary)
                                    .child(m.clone())
                            })),
                    ),
            )
            .child(if o.cut {
                div()
                    .flex_none()
                    .pt(px(6.))
                    .text_step(text::CALLOUT)
                    .text_color(p.text.tertiary)
                    .child("Access cut")
                    .into_any_element()
            } else {
                Button::new(
                    zephium_ui::element_id(b"cut-", u128::from_be_bytes(id.bytes())),
                    "Cut access",
                )
                .kind(ButtonKind::Ghost)
                .size(ButtonSize::Regular)
                .on_click(move |window, cx| {
                    let _ = shell.update(cx, |this, cx| {
                        this.place_intent(PlaceIntent::CutAccess(id), window, cx)
                    });
                })
                .into_any_element()
            })
            .into_any_element()
    }

    fn knows_body(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let look = self.look;
        let p = look.palette;
        let known = self.places.known.clone();
        let editing = self.places.editing.clone();
        let mut col = div().flex().flex_col().gap(space::S20);
        if known.iter().all(|k| k.facts.is_empty()) {
            col = col.child(quiet(
                "Nothing yet. What you tell it and what it reads for you will show here, with where it came from.",
                p.text.tertiary,
            ));
        }
        for k in known.into_iter().filter(|k| !k.facts.is_empty()) {
            let rows =
                k.facts.into_iter().map(|f| {
                    let id = f.id;
                    let s1 = cx.entity().downgrade();
                    let s2 = cx.entity().downgrade();
                    let s3 = cx.entity().downgrade();
                    let s4 = cx.entity().downgrade();
                    let open = f.workspace;
                    let editing = editing
                        .as_ref()
                        .filter(|(e, _)| *e == id)
                        .map(|e| e.1.clone());
                    let body: AnyElement =
                        match editing {
                            Some(input) => {
                                let save = input.clone();
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(space::S6)
                                    .child(
                                        div()
                                            .h(px(38.))
                                            .px(space::S8)
                                            .rounded(radius::BUTTON)
                                            .border_1()
                                            .border_color(p.accent)
                                            .flex()
                                            .items_center()
                                            .child(
                                                Input::new(&input)
                                                    .appearance(false)
                                                    .text_size(px(14.))
                                                    .aria_label("Correct what Zephium knows"),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .gap(space::S4)
                                            .child(
                                                Button::new(
                                                    zephium_ui::element_id(
                                                        b"cncl",
                                                        u128::from_be_bytes(id.bytes()),
                                                    ),
                                                    "Cancel",
                                                )
                                                .kind(ButtonKind::Ghost)
                                                .size(ButtonSize::Regular)
                                                .on_click(move |_, cx| {
                                                    let _ = s1.update(cx, |this, cx| {
                                                        this.places.editing = None;
                                                        cx.notify();
                                                    });
                                                }),
                                            )
                                            .child(
                                                Button::new(
                                                    zephium_ui::element_id(
                                                        b"save",
                                                        u128::from_be_bytes(id.bytes()),
                                                    ),
                                                    "Save",
                                                )
                                                .kind(ButtonKind::Primary)
                                                .size(ButtonSize::Regular)
                                                .on_click(move |window, cx| {
                                                    let text =
                                                        save.read(cx).value().trim().to_string();
                                                    if text.is_empty() {
                                                        return;
                                                    }
                                                    let _ = s2.update(cx, |this, cx| {
                                                        this.place_intent(
                                                            PlaceIntent::Correct { fact: id, text },
                                                            window,
                                                            cx,
                                                        )
                                                    });
                                                }),
                                            ),
                                    )
                                    .into_any_element()
                            }
                            None => div()
                                .flex()
                                .flex_col()
                                .gap(px(3.))
                                .child(
                                    div()
                                        .text_step(text::BODY)
                                        .text_color(p.text.primary)
                                        .child(f.text.clone()),
                                )
                                .child(
                                    div()
                                        .id(zephium_ui::element_id(
                                            b"from",
                                            u128::from_be_bytes(id.bytes()),
                                        ))
                                        .text_step(text::CALLOUT)
                                        .text_color(p.text.tertiary)
                                        .when(open.is_some(), |el| {
                                            el.cursor_pointer()
                                                .hover(move |s| s.text_color(p.text.secondary))
                                        })
                                        .on_click(move |_, window, cx| {
                                            if let Some(w) = open {
                                                let _ = s3.update(cx, |this, cx| {
                                                    this.place_intent(
                                                        PlaceIntent::OpenWorkspace(w),
                                                        window,
                                                        cx,
                                                    )
                                                });
                                            }
                                        })
                                        .child(f.from.clone()),
                                )
                                .into_any_element(),
                        };
                    let s5 = s4.clone();
                    div()
                        .id(zephium_ui::element_id(
                            b"fact",
                            u128::from_be_bytes(id.bytes()),
                        ))
                        .group("fact")
                        .py(space::S6)
                        .border_t_1()
                        .border_color(p.separator)
                        .flex()
                        .items_start()
                        .gap(space::S12)
                        .child(div().flex_1().min_w_0().child(body))
                        .when(
                            self.places.editing.as_ref().is_none_or(|(e, _)| *e != id),
                            |el| {
                                el.child(
                                    div()
                                        .flex_none()
                                        .flex()
                                        .gap(px(2.))
                                        .child(
                                            Button::new(
                                                zephium_ui::element_id(
                                                    b"edit",
                                                    u128::from_be_bytes(id.bytes()),
                                                ),
                                                "Correct",
                                            )
                                            .kind(ButtonKind::Ghost)
                                            .size(ButtonSize::Regular)
                                            .on_click(
                                                move |window, cx| {
                                                    let _ = s4.update(cx, |this, cx| {
                                                        this.correct_fact(id, window, cx)
                                                    });
                                                },
                                            ),
                                        )
                                        .child(
                                            Button::new(
                                                zephium_ui::element_id(
                                                    b"frgt",
                                                    u128::from_be_bytes(id.bytes()),
                                                ),
                                                "Forget",
                                            )
                                            .kind(ButtonKind::Ghost)
                                            .size(ButtonSize::Regular)
                                            .on_click(
                                                move |window, cx| {
                                                    let _ = s5.update(cx, |this, cx| {
                                                        this.place_intent(
                                                            PlaceIntent::Forget(id),
                                                            window,
                                                            cx,
                                                        )
                                                    });
                                                },
                                            ),
                                        ),
                                )
                            },
                        )
                });
            col = col.child(
                div()
                    .flex()
                    .flex_col()
                    .child(div().pb(space::S6).child(heading(&k.space, 0, &look)))
                    .children(rows),
            );
        }
        col.into_any_element()
    }
}

fn heading(name: &str, count: usize, look: &zephium_ui::look::Look) -> AnyElement {
    let p = look.palette;
    div()
        .flex()
        .items_baseline()
        .gap(space::S6)
        .child(
            div()
                .text_step(text::CALLOUT)
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(p.text.secondary)
                .child(name.to_string()),
        )
        .when(count > 0, |el| {
            el.child(
                div()
                    .text_step(text::CALLOUT)
                    .text_color(p.text.tertiary)
                    .child(count.to_string()),
            )
        })
        .into_any_element()
}

fn quiet(s: &'static str, color: Hsla) -> AnyElement {
    div()
        .text_step(text::BODY)
        .text_color(color)
        .child(s)
        .into_any_element()
}
