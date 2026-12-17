//! Text inputs and the field, the one place where everything starts.

use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, linear_color_stop, linear_gradient, px, AnyElement, App, ElementId, Entity,
    InteractiveElement, IntoElement, ParentElement, Pixels, RenderOnce, Role, SharedString,
    StatefulInteractiveElement, Styled, Window,
};
use gpui_component::input::{Input, InputState};

use crate::activity::{ActivityLine, AgentState, StateDot};
use crate::button::{Button, ButtonSize, Handler, ValueHandler};
use crate::controls::{Segment, Segmented};
use crate::icon::{Icon, IconName};
use crate::look::{radius, size, space, text, ActiveLook, Elevation};
use crate::style::TextStyled;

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
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let p = look.palette;
        let mut depth = vec![gpui::BoxShadow {
            color: p.shadow.opacity(if look.is_dark() { 0.3 } else { 0.04 }),
            offset: gpui::point(px(0.), px(1.)),
            blur_radius: px(1.),
            spread_radius: px(0.),
            inset: true,
        }];
        let border = if self.invalid.is_some() {
            p.danger
        } else if self.focused {
            p.accent
        } else {
            p.line_strong
        };
        if self.focused {
            depth.push(gpui::BoxShadow {
                color: if self.invalid.is_some() {
                    p.danger
                } else {
                    p.accent
                }
                .opacity(0.3),
                offset: gpui::point(px(0.), px(0.)),
                blur_radius: px(0.),
                spread_radius: px(1.),
                inset: false,
            });
        }
        div()
            .flex()
            .flex_col()
            .gap(space::S2)
            .map(|el| match self.width {
                Some(w) => el.w(w),
                None => el.w_full(),
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(space::S3)
                    .h(size::CONTROL)
                    .px(space::S4)
                    .rounded(radius::MD)
                    .bg(if look.is_dark() { p.sunken } else { p.surface })
                    .border_1()
                    .border_color(border)
                    .shadow(depth)
                    .text_step(text::UI)
                    .text_color(p.ink)
                    .when_some(self.icon, |el, icon| {
                        el.child(Icon::new(icon).size(size::ICON).color(p.ink_faint))
                    })
                    .child(
                        div().flex_1().min_w_0().child(
                            Input::new(&self.state)
                                .appearance(false)
                                .px_0()
                                .py_0()
                                .h(size::CONTROL - px(2.))
                                .text_size(text::UI.size)
                                .aria_label(self.label.clone()),
                        ),
                    ),
            )
            .when_some(self.invalid, |el, msg| {
                el.child(
                    div()
                        .px(space::S1)
                        .text_step(text::SMALL)
                        .text_color(p.danger)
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
        text::LEAD.size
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
        let working = self
            .run
            .as_ref()
            .is_some_and(|r| r.state == AgentState::Working);

        let mode_icon = if agent {
            IconName::Sparkles
        } else {
            IconName::Search
        };
        let mode_color = if agent { p.accent } else { p.ink_faint };

        let on_mode = self.on_mode.clone();
        let mut switch = Segmented::new(
            "field-mode",
            "Search or agent",
            vec![
                Segment::new("Search").icon(IconName::Search),
                Segment::new("Agent").icon(IconName::Sparkles),
            ],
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

        let mut voice = Button::icon("field-voice", IconName::Mic, "Talk to Zephium")
            .size(ButtonSize::Small)
            .selected(self.listening);
        if let Some(h) = self.on_voice.clone() {
            voice = voice.on_click(move |w, cx| h(w, cx));
        }

        let bar = div()
            .flex()
            .items_center()
            .gap(space::S4)
            .h(bar_h)
            .pl(if center { space::S7 } else { space::S6 })
            .pr(space::S4)
            .child(Icon::new(mode_icon).size(size::ICON_LG).color(mode_color))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_step(text::LEAD)
                    .text_color(p.ink)
                    .map(|el| match self.input {
                        Some(input) => el.child(input),
                        None => el.child(
                            div()
                                .text_color(p.ink_faint)
                                .one_line()
                                .child(self.placeholder.clone()),
                        ),
                    }),
            )
            .child(switch)
            .child(voice);

        let has_results = !self.sections.is_empty();
        let depth = look.depth(if self.focused || center {
            Elevation::Float
        } else {
            Elevation::Lifted
        });

        let on_pick = self.on_pick.clone();
        let results =
            has_results.then(|| {
                div()
                    .border_t_1()
                    .border_color(p.line)
                    .p(space::S3)
                    .flex()
                    .flex_col()
                    .gap(space::S2)
                    .children(self.sections.into_iter().enumerate().map(|(si, section)| {
                        let on_pick = on_pick.clone();
                        div()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .px(space::S4)
                                    .pt(space::S3)
                                    .pb(space::S2)
                                    .text_step(text::MICRO)
                                    .medium()
                                    .text_color(p.ink_faint)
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
                .size(ButtonSize::Small)
                .leading(IconName::Stop);
            if let Some(h) = self.on_stop.clone() {
                stop = stop.on_click(move |w, cx| h(w, cx));
            }
            div()
                .border_t_1()
                .border_color(p.line)
                .px(space::S6)
                .pt(space::S5)
                .pb(space::S5)
                .flex()
                .flex_col()
                .gap(space::S4)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(space::S4)
                        .child(StateDot::new(run.state))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(
                                    div()
                                        .text_step(text::UI)
                                        .medium()
                                        .text_color(p.ink)
                                        .one_line()
                                        .child(run.task),
                                )
                                .child(
                                    div()
                                        .text_step(text::SMALL)
                                        .text_color(p.ink_faint)
                                        .child(format!("{} · {}", run.agent, run.state.word())),
                                ),
                        )
                        .when(run.state == AgentState::Working, |el| el.child(stop)),
                )
                .child(div().flex().flex_col().gap(space::S2).pl(px(19.)).children(
                    run.lines.into_iter().map(|line| {
                        div()
                            .flex()
                            .items_center()
                            .gap(space::S4)
                            .text_step(text::SMALL)
                            .text_color(if line.current { p.ink } else { p.ink_soft })
                            .child(if line.current {
                                Icon::new(IconName::Refresh).size(px(12.)).color(p.accent)
                            } else {
                                Icon::new(IconName::Tick).size(px(12.)).color(p.ink_faint)
                            })
                            .child(div().flex_1().one_line().child(line.text))
                            .when_some(line.detail, |el, d| {
                                el.child(div().text_color(p.ink_faint).child(d))
                            })
                    }),
                ))
                .when_some(run.progress, |el, v| {
                    el.child(crate::controls::Progress::new("Run progress", Some(v)).alive())
                })
        });

        div()
            .id(self.id)
            .role(Role::Search)
            .aria_label("Field")
            .w(self.width)
            .max_w_full()
            .rounded(outer_r)
            .bg(p.raised)
            .border_1()
            .border_color(if look.is_dark() {
                p.line_strong
            } else {
                p.line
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
            .when(working, |el| {
                // The living edge: a thin band of the agent's gradient along the top.
                el.child(
                    div()
                        .absolute()
                        .top_0()
                        .left(px(24.))
                        .right(px(24.))
                        .h(px(2.))
                        .rounded(radius::FULL)
                        .bg(linear_gradient(
                            90.,
                            linear_color_stop(p.accent.opacity(0.), 0.),
                            linear_color_stop(p.alive, 0.5),
                        )),
                )
            })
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
        .gap(space::S5)
        .h(px(40.))
        .px(space::S4)
        .rounded(radius::MD + px(2.))
        .when(row.highlighted, |el| el.bg(p.selected))
        .cursor_pointer()
        .hover(move |s| s.bg(p.hover))
        .child(
            div()
                .size(px(26.))
                .flex_none()
                .rounded(radius::SM + px(1.))
                .bg(if row.highlighted { p.surface } else { p.sunken })
                .border_1()
                .border_color(p.line)
                .flex()
                .items_center()
                .justify_center()
                .child(Icon::new(row.icon).size(size::ICON_SM).color(p.ink_soft)),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .items_baseline()
                .gap(space::S4)
                .child(
                    div()
                        .flex_none()
                        .text_step(text::UI)
                        .text_color(p.ink_soft)
                        .child(
                            div()
                                .flex()
                                .child(div().text_color(p.ink).semibold().child(matched))
                                .child(div().text_color(p.ink).child(rest)),
                        ),
                )
                .when_some(row.detail, |el, d| {
                    el.child(
                        div()
                            .min_w_0()
                            .text_step(text::SMALL)
                            .text_color(p.ink_faint)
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
                    .gap(space::S2)
                    .text_step(text::SMALL)
                    .text_color(p.ink_faint)
                    .child(hint)
                    .child(crate::button::Keys("↵".into())),
            )
        })
        .when_some(on_pick, |el, h| {
            el.on_click(move |_, w, cx| h((section, index), w, cx))
        })
}
