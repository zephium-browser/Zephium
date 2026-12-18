//! Text inputs and the field, the one place where everything starts.

use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, px, AnyElement, App, ElementId, Entity, Focusable as _, InteractiveElement, IntoElement,
    ParentElement, Pixels, RenderOnce, Role, SharedString, StatefulInteractiveElement, Styled,
    Window,
};
use gpui_component::input::{Input, InputState};

use crate::activity::{activity_lines, ActivityLine, AgentState, StateMark};
use crate::button::{Button, ButtonSize, Handler, ValueHandler};
use crate::controls::{Segment, Segmented};
use crate::icon::{Icon, IconName};
use crate::look::{radius, size, space, text, ActiveLook, Elevation};
use crate::style::{focus_ring, TextStyled};

/// A framed single-line text input. The kit edits the text; this draws it.
#[derive(IntoElement)]
pub struct TextInput {
    state: Entity<InputState>,
    label: SharedString,
    icon: Option<IconName>,
    focused: bool,
    invalid: Option<SharedString>,
    width: Option<Pixels>,
}

impl TextInput {
    pub fn new(state: &Entity<InputState>, label: impl Into<SharedString>) -> Self {
        Self {
            state: state.clone(),
            label: label.into(),
            icon: None,
            focused: false,
            invalid: None,
            width: None,
        }
    }
    pub fn icon(mut self, icon: IconName) -> Self {
        self.icon = Some(icon);
        self
    }
    pub fn focused(mut self, focused: bool) -> Self {
        self.focused = focused;
        self
    }
    /// Marks the value as wrong and says why under the input.
    pub fn invalid(mut self, message: impl Into<SharedString>) -> Self {
        self.invalid = Some(message.into());
        self
    }
    pub fn width(mut self, width: Pixels) -> Self {
        self.width = Some(width);
        self
    }
}

impl RenderOnce for TextInput {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let p = look.palette;
        let focused = self.focused || self.state.read(cx).focus_handle(cx).is_focused(window);
        let border = if self.invalid.is_some() {
            p.status.danger
        } else {
            p.control.border
        };
        div()
            .flex()
            .flex_col()
            .gap(space::S4)
            .map(|el| match self.width {
                Some(w) => el.w(w),
                None => el.w_full(),
            })
            .child(
                div()
                    .relative()
                    .flex()
                    .items_center()
                    .gap(space::S6)
                    .h(size::CONTROL_LARGE)
                    .px(space::S8)
                    .rounded(radius::CONTROL)
                    .bg(if look.is_dark() {
                        p.control.fill
                    } else {
                        p.surface.content
                    })
                    .border_1()
                    .border_color(border)
                    .text_step(text::BODY)
                    .text_color(p.text.primary)
                    .when_some(self.icon, |el, icon| {
                        el.child(Icon::new(icon).size(size::ICON).color(p.text.tertiary))
                    })
                    .child(
                        div().flex_1().min_w_0().child(
                            Input::new(&self.state)
                                .appearance(false)
                                .px_0()
                                .py_0()
                                .h(size::CONTROL_LARGE - px(2.))
                                .text_size(text::BODY.size)
                                .aria_label(self.label.clone()),
                        ),
                    )
                    .when(focused, |el| el.child(focus_ring(radius::CONTROL, &look))),
            )
            .when_some(self.invalid, |el, msg| {
                el.child(
                    div()
                        .px(space::S2)
                        .text_step(text::CALLOUT)
                        .text_color(p.status.danger)
                        .child(msg),
                )
            })
    }
}

/// The kit's text editor dressed for the field.
pub fn field_input(state: &Entity<InputState>, placement: FieldPlacement) -> Input {
    let step = if placement == FieldPlacement::Center {
        px(17.)
    } else {
        text::TITLE3.size
    };
    Input::new(state)
        .appearance(false)
        .px_0()
        .py_0()
        .h(px(28.))
        .text_size(step)
        .aria_label("Field")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FieldMode {
    Search,
    Agent,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FieldPlacement {
    /// Large, in the middle of an empty workspace.
    Center,
    /// Docked at the bottom of a working canvas.
    Bottom,
}

/// One suggestion under the field.
#[derive(Clone)]
pub struct FieldRow {
    pub icon: IconName,
    pub title: SharedString,
    /// How many leading characters of the title match what was typed.
    pub matched: usize,
    pub detail: Option<SharedString>,
    pub hint: Option<SharedString>,
    pub highlighted: bool,
}

impl FieldRow {
    pub fn new(icon: IconName, title: impl Into<SharedString>) -> Self {
        Self {
            icon,
            title: title.into(),
            matched: 0,
            detail: None,
            hint: None,
            highlighted: false,
        }
    }
    pub fn matched(mut self, chars: usize) -> Self {
        self.matched = chars;
        self
    }
    pub fn detail(mut self, detail: impl Into<SharedString>) -> Self {
        self.detail = Some(detail.into());
        self
    }
    pub fn hint(mut self, hint: impl Into<SharedString>) -> Self {
        self.hint = Some(hint.into());
        self
    }
    pub fn highlighted(mut self) -> Self {
        self.highlighted = true;
        self
    }
}

#[derive(Clone)]
pub struct FieldSection {
    pub title: SharedString,
    pub rows: Vec<FieldRow>,
}

/// An agent run shown in the field while it works.
#[derive(Clone)]
pub struct FieldRun {
    pub agent: SharedString,
    pub task: SharedString,
    pub state: AgentState,
    pub lines: Vec<ActivityLine>,
    pub progress: Option<f32>,
}

/// The field. It holds no text itself: pass the input element (usually
/// `Input::new(&state)`) or, when nothing is typed, nothing.
#[derive(IntoElement)]
pub struct Field {
    id: ElementId,
    placement: FieldPlacement,
    mode: FieldMode,
    input: Option<AnyElement>,
    placeholder: SharedString,
    sections: Vec<FieldSection>,
    run: Option<FieldRun>,
    focused: bool,
    listening: bool,
    width: Pixels,
    on_mode: Option<ValueHandler<FieldMode>>,
    on_voice: Option<Handler>,
    on_stop: Option<Handler>,
    on_pick: Option<ValueHandler<(usize, usize)>>,
}

impl Field {
    pub fn new(id: impl Into<ElementId>, placement: FieldPlacement, mode: FieldMode) -> Self {
        Self {
            id: id.into(),
            placement,
            mode,
            input: None,
            placeholder: "Search, ask, or type an address".into(),
            sections: Vec::new(),
            run: None,
            focused: false,
            listening: false,
            width: px(640.),
            on_mode: None,
            on_voice: None,
            on_stop: None,
            on_pick: None,
        }
    }
    pub fn input(mut self, input: impl IntoElement) -> Self {
        self.input = Some(input.into_any_element());
        self
    }
    pub fn placeholder(mut self, text: impl Into<SharedString>) -> Self {
        self.placeholder = text.into();
        self
    }
    pub fn sections(mut self, sections: Vec<FieldSection>) -> Self {
        self.sections = sections;
        self
    }
    pub fn run(mut self, run: FieldRun) -> Self {
        self.run = Some(run);
        self
    }
    pub fn focused(mut self, focused: bool) -> Self {
        self.focused = focused;
        self
    }
    pub fn listening(mut self, listening: bool) -> Self {
        self.listening = listening;
        self
    }
    pub fn width(mut self, width: Pixels) -> Self {
        self.width = width;
        self
    }
    pub fn on_mode(mut self, h: impl Fn(FieldMode, &mut Window, &mut App) + 'static) -> Self {
        self.on_mode = Some(Rc::new(h));
        self
    }
    pub fn on_voice(mut self, h: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_voice = Some(Rc::new(h));
        self
    }
    pub fn on_stop(mut self, h: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_stop = Some(Rc::new(h));
        self
    }
    /// Receives (section, row) of the chosen suggestion.
    pub fn on_pick(mut self, h: impl Fn((usize, usize), &mut Window, &mut App) + 'static) -> Self {
        self.on_pick = Some(Rc::new(h));
        self
    }
}

impl RenderOnce for Field {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let p = look.palette;
        let center = self.placement == FieldPlacement::Center;
        let bar_h = if center { px(56.) } else { px(48.) };
        let outer_r = if center { px(20.) } else { px(18.) };
        let agent = self.mode == FieldMode::Agent;

        let mode_icon = if agent {
            IconName::Task
        } else {
            IconName::Search
        };
        let mode_color = p.text.tertiary;

        let on_mode = self.on_mode.clone();
        let mut switch = Segmented::new(
            "field-mode",
            "Search or agent",
            vec![Segment::new("Search"), Segment::new("Agent")],
            if agent { 1 } else { 0 },
        )
        .compact();
        if let Some(h) = on_mode {
            switch = switch.on_change(move |i, w, cx| {
                h(
                    if i == 1 {
                        FieldMode::Agent
                    } else {
                        FieldMode::Search
                    },
                    w,
                    cx,
                )
            });
        }

        let mut voice = Button::icon("field-voice", IconName::Mic, "Talk to the agent")
            .size(ButtonSize::Regular)
            .selected(self.listening);
        if let Some(h) = self.on_voice.clone() {
            voice = voice.on_click(move |w, cx| h(w, cx));
        }

        let bar = div()
            .flex()
            .items_center()
            .gap(space::S8)
            .h(bar_h)
            .pl(if center { space::S20 } else { space::S16 })
            .pr(space::S8)
            .child(
                Icon::new(mode_icon)
                    .size(size::ICON_LARGE)
                    .color(mode_color),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_step(text::TITLE3)
                    .text_color(p.text.primary)
                    .map(|el| match self.input {
                        Some(input) => el.child(input),
                        None => el.child(
                            div()
                                .text_color(p.text.tertiary)
                                .one_line()
                                .child(self.placeholder.clone()),
                        ),
                    }),
            )
            .child(switch)
            .child(voice);

        let has_results = !self.sections.is_empty();
        let depth = look.depth(Elevation::Popover);

        let on_pick = self.on_pick.clone();
        let results =
            has_results.then(|| {
                div()
                    .border_t_1()
                    .border_color(p.separator)
                    .p(space::S6)
                    .flex()
                    .flex_col()
                    .gap(space::S4)
                    .children(self.sections.into_iter().enumerate().map(|(si, section)| {
                        let on_pick = on_pick.clone();
                        div()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .px(space::S8)
                                    .pt(space::S6)
                                    .pb(space::S4)
                                    .text_step(text::SUBHEAD)
                                    .medium()
                                    .text_color(p.text.tertiary)
                                    .child(section.title),
                            )
                            .children(
                                section.rows.into_iter().enumerate().map(move |(ri, row)| {
                                    field_row(row, si, ri, on_pick.clone(), p)
                                }),
                            )
                    }))
            });

        let run = self.run.map(|run| {
            let mut stop = Button::new("field-stop", "Stop")
                .size(ButtonSize::Regular)
                .leading(IconName::Stop);
            if let Some(h) = self.on_stop.clone() {
                stop = stop.on_click(move |w, cx| h(w, cx));
            }
            div()
                .border_t_1()
                .border_color(p.separator)
                .px(space::S16)
                .pt(space::S12)
                .pb(space::S12)
                .flex()
                .flex_col()
                .gap(space::S8)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(space::S8)
                        .child(StateMark::new(run.state))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(
                                    div()
                                        .text_step(text::BODY)
                                        .medium()
                                        .text_color(p.text.primary)
                                        .one_line()
                                        .child(run.task),
                                )
                                .child(
                                    div()
                                        .text_step(text::CALLOUT)
                                        .text_color(p.text.tertiary)
                                        .child(format!("{} · {}", run.agent, run.state.word())),
                                ),
                        )
                        .when(run.state.busy(), |el| el.child(stop)),
                )
                .child(
                    div()
                        .pl(size::ICON_SMALL + space::S8)
                        .child(activity_lines(run.lines, p)),
                )
                .when_some(run.progress, |el, v| {
                    el.child(
                        div()
                            .pl(size::ICON_SMALL + space::S8)
                            .child(crate::controls::Progress::new("Run progress", Some(v))),
                    )
                })
        });

        div()
            .id(self.id)
            .role(Role::Search)
            .aria_label("Field")
            .w(self.width)
            .max_w_full()
            .rounded(outer_r)
            .bg(p.surface.overlay)
            .border_1()
            .border_color(if look.is_dark() {
                p.control.border
            } else {
                p.separator
            })
            .shadow(depth)
            .overflow_hidden()
            .ui_font()
            .flex()
            .map(|el| {
                if self.placement == FieldPlacement::Bottom {
                    el.flex_col_reverse()
                } else {
                    el.flex_col()
                }
            })
            .relative()
            .child(bar)
            .children(results)
            .children(run)
    }
}

fn field_row(
    row: FieldRow,
    section: usize,
    index: usize,
    on_pick: Option<ValueHandler<(usize, usize)>>,
    p: crate::look::Palette,
) -> impl IntoElement {
    let matched: String = row.title.chars().take(row.matched).collect();
    let rest: String = row.title.chars().skip(row.matched).collect();
    div()
        .id(ElementId::NamedInteger(
            "field-row".into(),
            (section * 100 + index) as u64,
        ))
        .role(Role::ListBoxOption)
        .aria_label(row.title.clone())
        .aria_selected(row.highlighted)
        .flex()
        .items_center()
        .gap(space::S12)
        .h(px(40.))
        .px(space::S8)
        .rounded(radius::BUTTON + px(2.))
        .when(row.highlighted, |el| el.bg(p.selection.inactive))
        .cursor_pointer()
        .hover(move |s| s.bg(p.control.fill))
        .child(
            div()
                .size(px(26.))
                .flex_none()
                .rounded(radius::CONTROL + px(1.))
                .bg(if row.highlighted {
                    p.surface.content
                } else {
                    p.control.fill
                })
                .border_1()
                .border_color(p.separator)
                .flex()
                .items_center()
                .justify_center()
                .child(
                    Icon::new(row.icon)
                        .size(size::ICON_SMALL)
                        .color(p.text.secondary),
                ),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .items_baseline()
                .gap(space::S8)
                .child(
                    div()
                        .flex_none()
                        .text_step(text::BODY)
                        .text_color(p.text.secondary)
                        .child(
                            div()
                                .flex()
                                .child(div().text_color(p.text.primary).semibold().child(matched))
                                .child(div().text_color(p.text.primary).child(rest)),
                        ),
                )
                .when_some(row.detail, |el, d| {
                    el.child(
                        div()
                            .min_w_0()
                            .text_step(text::CALLOUT)
                            .text_color(p.text.tertiary)
                            .one_line()
                            .child(d),
                    )
                }),
        )
        .when_some(row.hint.filter(|_| row.highlighted), |el, hint| {
            el.child(
                div()
                    .flex()
                    .items_center()
                    .gap(space::S4)
                    .text_step(text::CALLOUT)
                    .text_color(p.text.tertiary)
                    .child(hint)
                    .child(crate::button::Keys("↵".into())),
            )
        })
        .when_some(on_pick, |el, h| {
            el.on_click(move |_, w, cx| h((section, index), w, cx))
        })
}
