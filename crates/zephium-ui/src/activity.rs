//! Agent activity and the empty, error and offline states.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, linear_color_stop, linear_gradient, px, AnyElement, App, ElementId, Hsla,
    InteractiveElement, IntoElement, ParentElement, Pixels, RenderOnce, Role, SharedString,
    StatefulInteractiveElement, Styled, Window,
};

use crate::icon::{Icon, IconName};
use crate::look::{radius, size, space, text, ActiveLook, Palette};
use crate::style::TextStyled;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AgentState {
    Working,
    NeedsYou,
    Paused,
    Done,
    Failed,
}

impl AgentState {
    pub fn color(self, p: &Palette) -> Hsla {
        match self {
            Self::Working => p.accent,
            Self::NeedsYou => p.warning,
            Self::Paused => p.ink_faint,
            Self::Done => p.positive,
            Self::Failed => p.danger,
        }
    }
    pub fn word(self) -> &'static str {
        match self {
            Self::Working => "Working",
            Self::NeedsYou => "Needs you",
            Self::Paused => "Paused",
            Self::Done => "Done",
            Self::Failed => "Stopped",
        }
    }
}

/// A small state mark. Working agents get a halo of the living colour.
#[derive(IntoElement)]
pub struct StateDot {
    state: AgentState,
    size: Pixels,
}

impl StateDot {
    pub fn new(state: AgentState) -> Self {
        Self {
            state,
            size: px(7.),
        }
    }
    pub fn size(mut self, size: Pixels) -> Self {
        self.size = size;
        self
    }
}

impl RenderOnce for StateDot {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = cx.look().palette;
        let color = self.state.color(&p);
        let halo = self.size + px(6.);
        div()
            .flex_none()
            .size(halo)
            .flex()
            .items_center()
            .justify_center()
            .rounded(radius::FULL)
            .when(self.state == AgentState::Working, |el| {
                el.bg(color.opacity(0.16))
            })
            .when(self.state == AgentState::NeedsYou, |el| {
                el.bg(color.opacity(0.16))
            })
            .child(
                div()
                    .size(self.size)
                    .rounded(radius::FULL)
                    .map(|el| match self.state {
                        AgentState::Working => el.bg(linear_gradient(
                            135.,
                            linear_color_stop(p.accent, 0.),
                            linear_color_stop(p.alive, 1.),
                        )),
                        _ => el.bg(color),
                    }),
            )
    }
}

/// One plain-words line of what an agent did.
#[derive(Clone)]
pub struct ActivityLine {
    pub text: SharedString,
    pub detail: Option<SharedString>,
    pub current: bool,
}

impl ActivityLine {
    pub fn done(text: impl Into<SharedString>) -> Self {
        Self {
            text: text.into(),
            detail: None,
            current: false,
        }
    }
    pub fn now(text: impl Into<SharedString>) -> Self {
        Self {
            text: text.into(),
            detail: None,
            current: true,
        }
    }
    pub fn detail(mut self, detail: impl Into<SharedString>) -> Self {
        self.detail = Some(detail.into());
        self
    }
}

/// What an agent is doing, in plain words: who, what, the last steps, and progress.
#[derive(IntoElement)]
pub struct AgentActivity {
    id: ElementId,
    agent: SharedString,
    task: SharedString,
    state: AgentState,
    lines: Vec<ActivityLine>,
    progress: Option<f32>,
    actions: Vec<AnyElement>,
}

impl AgentActivity {
    pub fn new(
        id: impl Into<ElementId>,
        agent: impl Into<SharedString>,
        task: impl Into<SharedString>,
        state: AgentState,
    ) -> Self {
        Self {
            id: id.into(),
            agent: agent.into(),
            task: task.into(),
            state,
            lines: Vec::new(),
            progress: None,
            actions: Vec::new(),
        }
    }
    pub fn lines(mut self, lines: Vec<ActivityLine>) -> Self {
        self.lines = lines;
        self
    }
    pub fn progress(mut self, progress: f32) -> Self {
        self.progress = Some(progress);
        self
    }
    pub fn action(mut self, action: impl IntoElement) -> Self {
        self.actions.push(action.into_any_element());
        self
    }
}

impl RenderOnce for AgentActivity {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = cx.look().palette;
        let state = self.state;
        div()
            .id(self.id)
            .role(Role::Status)
            .aria_label(format!("{}: {}, {}", self.agent, self.task, state.word()))
            .flex()
            .flex_col()
            .gap(space::S4)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(space::S4)
                    .child(StateDot::new(state))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .text_step(text::UI)
                                    .medium()
                                    .text_color(p.ink)
                                    .one_line()
                                    .child(self.task),
                            )
                            .child(
                                div()
                                    .text_step(text::SMALL)
                                    .text_color(p.ink_faint)
                                    .one_line()
                                    .child(format!("{} · {}", self.agent, state.word())),
                            ),
                    )
                    .children(self.actions),
            )
            .when_some(self.progress, |el, v| {
                el.child(crate::controls::Progress::new("Progress", Some(v)).alive())
            })
            .when(!self.lines.is_empty(), |el| {
                el.child(div().flex().flex_col().gap(space::S2).pl(px(19.)).children(
                    self.lines.into_iter().map(|line| {
                        div()
                            .flex()
                            .items_center()
                            .gap(space::S3)
                            .text_step(text::SMALL)
                            .text_color(if line.current { p.ink } else { p.ink_soft })
                            .child(div().flex_none().size(px(4.)).rounded(radius::FULL).bg(
                                if line.current {
                                    state.color(&p)
                                } else {
                                    p.line_strong
                                },
                            ))
                            .child(div().one_line().child(line.text))
                            .when_some(line.detail, |el, d| {
                                el.child(div().flex_none().text_color(p.ink_faint).child(d))
                            })
                    }),
                ))
            })
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum NoticeTone {
    Quiet,
    Error,
    Offline,
}

/// What a place shows when it has nothing, failed, or is offline.
#[derive(IntoElement)]
pub struct Notice {
    tone: NoticeTone,
    icon: IconName,
    title: SharedString,
    body: SharedString,
    actions: Vec<AnyElement>,
    compact: bool,
}

impl Notice {
    pub fn new(
        tone: NoticeTone,
        icon: IconName,
        title: impl Into<SharedString>,
        body: impl Into<SharedString>,
    ) -> Self {
        Self {
            tone,
            icon,
            title: title.into(),
            body: body.into(),
            actions: Vec::new(),
            compact: false,
        }
    }
    pub fn action(mut self, action: impl IntoElement) -> Self {
        self.actions.push(action.into_any_element());
        self
    }
    /// A single line, for the top of a card or page.
    pub fn compact(mut self) -> Self {
        self.compact = true;
        self
    }
}

impl RenderOnce for Notice {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = cx.look().palette;
        let (tint, fg) = match self.tone {
            NoticeTone::Quiet => (p.sunken, p.ink_soft),
            NoticeTone::Error => (p.danger_soft, p.danger),
            NoticeTone::Offline => (p.warning_soft, p.warning),
        };
        if self.compact {
            return div()
                .id("notice")
                .role(Role::Alert)
                .flex()
                .items_center()
                .gap(space::S4)
                .px(space::S5)
                .py(space::S3)
                .rounded(radius::MD)
                .bg(tint)
                .child(Icon::new(self.icon).size(size::ICON).color(fg))
                .child(
                    div()
                        .flex_1()
                        .text_step(text::SMALL)
                        .text_color(p.ink)
                        .child(div().medium().child(self.title))
                        .child(div().text_color(p.ink_soft).child(self.body)),
                )
                .children(self.actions)
                .into_any_element();
        }
        div()
            .id("notice")
            .role(if self.tone == NoticeTone::Quiet {
                Role::Status
            } else {
                Role::Alert
            })
            .flex()
            .flex_col()
            .items_center()
            .text_center()
            .max_w(px(232.))
            .child(
                div()
                    .size(px(44.))
                    .rounded(radius::LG)
                    .bg(tint)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(Icon::new(self.icon).size(size::ICON_LG).color(fg)),
            )
            .child(
                div()
                    .mt(space::S6)
                    .text_step(text::LEAD)
                    .semibold()
                    .text_color(p.ink)
                    .child(self.title),
            )
            .child(
                div()
                    .mt(space::S2)
                    .text_step(text::UI)
                    .text_color(p.ink_soft)
                    .child(self.body),
            )
            .when(!self.actions.is_empty(), |el| {
                el.child(
                    div()
                        .mt(space::S7)
                        .flex()
                        .gap(space::S4)
                        .children(self.actions),
                )
            })
            .into_any_element()
    }
}

/// A placeholder shape while content loads. Tone only.
pub fn skeleton(width: Pixels, height: Pixels, cx: &App) -> gpui::Div {
    div()
        .w(width)
        .h(height)
        .rounded(radius::SM)
        .bg(cx.look().palette.press.opacity(0.7))
}
