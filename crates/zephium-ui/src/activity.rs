//! An agent's run as it is shown everywhere: its state in words, a quiet
//! mark, what it did; and the empty, error and offline states.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    canvas, div, point, px, AnyElement, App, ElementId, Hsla, InteractiveElement, IntoElement,
    LineCap, ParentElement, PathBuilder, PathStyle, Pixels, RenderOnce, Role, SharedString,
    StatefulInteractiveElement, StrokeOptions, Styled, Window,
};

use crate::icon::{Icon, IconName};
use crate::look::{radius, size, space, text, ActiveLook, Palette};
use crate::style::TextStyled;

/// A run's state. One set of words everywhere a run is shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AgentState {
    Starting,
    Working,
    /// Stopped to ask the person something.
    Waiting,
    Stopping,
    Stopped,
    Failed,
    Done,
}

impl AgentState {
    pub const ALL: [AgentState; 7] = [
        Self::Starting,
        Self::Working,
        Self::Waiting,
        Self::Stopping,
        Self::Stopped,
        Self::Failed,
        Self::Done,
    ];

    /// The colour of the state's mark: status colour where it means
    /// something, otherwise the quiet text tone.
    pub fn color(self, p: &Palette) -> Hsla {
        match self {
            Self::Starting | Self::Working | Self::Stopping => p.text.secondary,
            Self::Waiting => p.status.warning,
            Self::Stopped => p.text.tertiary,
            Self::Failed => p.status.danger,
            Self::Done => p.status.positive,
        }
    }

    pub fn word(self) -> &'static str {
        match self {
            Self::Starting => "Starting",
            Self::Working => "Working",
            Self::Waiting => "Waiting for you",
            Self::Stopping => "Stopping",
            Self::Stopped => "Stopped",
            Self::Failed => "Failed",
            Self::Done => "Done",
        }
    }

    /// Whether the run is moving, so its mark turns.
    pub fn busy(self) -> bool {
        matches!(self, Self::Starting | Self::Working | Self::Stopping)
    }
}

/// The system's spinning indicator: eight spokes that step around on the
/// loaders' shared clock, and hold still with reduced motion or in the
/// background.
#[derive(IntoElement)]
pub struct Spinner {
    size: Pixels,
    color: Option<Hsla>,
}

impl Spinner {
    pub fn new() -> Self {
        Self {
            size: size::ICON,
            color: None,
        }
    }
    pub fn size(mut self, size: Pixels) -> Self {
        self.size = size;
        self
    }
    pub fn color(mut self, color: Hsla) -> Self {
        self.color = Some(color);
        self
    }
}

impl Default for Spinner {
    fn default() -> Self {
        Self::new()
    }
}

const SPOKES: usize = 8;
/// One full turn, in seconds.
const TURN: f32 = 0.8;

impl RenderOnce for Spinner {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let color = self.color.unwrap_or(cx.look().palette.text.secondary);
        let phase = crate::motion::lease(window, cx);
        let lead = phase.map_or(0, |t| ((t / TURN).fract() * SPOKES as f32) as usize);
        let side = self.size;
        canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                let r = f32::from(side) / 2.;
                let center = bounds.center();
                let width = (r * 0.2).max(1.25);
                for i in 0..SPOKES {
                    let angle = i as f32 / SPOKES as f32 * std::f32::consts::TAU;
                    let (sin, cos) = angle.sin_cos();
                    let from = point(center.x + px(sin * r * 0.5), center.y - px(cos * r * 0.5));
                    let to = point(
                        center.x + px(sin * (r - width / 2.)),
                        center.y - px(cos * (r - width / 2.)),
                    );
                    let behind = (lead + SPOKES - i) % SPOKES;
                    let alpha = 1. - behind as f32 / SPOKES as f32 * 0.75;
                    let mut path = PathBuilder::stroke(px(width)).with_style(PathStyle::Stroke(
                        StrokeOptions {
                            line_width: width,
                            line_cap: LineCap::Round,
                            ..Default::default()
                        },
                    ));
                    path.move_to(from);
                    path.line_to(to);
                    if let Ok(path) = path.build() {
                        window.paint_path(path, color.opacity(alpha));
                    }
                }
            },
        )
        .flex_none()
        .size(side)
    }
}

/// A run's mark: the spinner while it moves, a small dot in its state's
/// colour when it rests.
#[derive(IntoElement)]
pub struct StateMark {
    state: AgentState,
    size: Pixels,
}

impl StateMark {
    pub fn new(state: AgentState) -> Self {
        Self {
            state,
            size: size::ICON_SMALL,
        }
    }
    /// The side of the box the mark sits in.
    pub fn size(mut self, size: Pixels) -> Self {
        self.size = size;
        self
    }
}

impl RenderOnce for StateMark {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = cx.look().palette;
        let dot = (self.size * 0.5).round().max(px(6.));
        div()
            .flex_none()
            .size(self.size)
            .flex()
            .items_center()
            .justify_center()
            .map(|el| {
                if self.state.busy() {
                    el.child(Spinner::new().size(self.size))
                } else {
                    el.child(
                        div()
                            .size(dot)
                            .rounded(radius::CAPSULE)
                            .bg(self.state.color(&p)),
                    )
                }
            })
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

/// The steps of a run, newest last: done ones quiet with a tick, the current
/// one in full ink with the spinner.
pub fn activity_lines(lines: Vec<ActivityLine>, p: Palette) -> gpui::Div {
    div()
        .flex()
        .flex_col()
        .gap(space::S4)
        .children(lines.into_iter().map(move |line| {
            div()
                .flex()
                .items_center()
                .gap(space::S8)
                .text_step(text::CALLOUT)
                .text_color(if line.current {
                    p.text.primary
                } else {
                    p.text.secondary
                })
                .child(
                    div()
                        .flex_none()
                        .size(size::ICON_SMALL)
                        .flex()
                        .items_center()
                        .justify_center()
                        .map(|el| {
                            if line.current {
                                el.child(Spinner::new().size(px(12.)))
                            } else {
                                el.child(
                                    Icon::new(IconName::Tick)
                                        .size(px(12.))
                                        .color(p.text.tertiary),
                                )
                            }
                        }),
                )
                .child(div().flex_1().min_w_0().one_line().child(line.text))
                .when_some(line.detail, |el, d| {
                    el.child(div().flex_none().text_color(p.text.tertiary).child(d))
                })
        }))
}

/// What an agent is doing, in plain words: what it was asked, its state, the
/// last steps, and progress.
#[derive(IntoElement)]
pub struct AgentActivity {
    id: ElementId,
    task: SharedString,
    state: AgentState,
    lines: Vec<ActivityLine>,
    progress: Option<f32>,
    actions: Vec<AnyElement>,
}

impl AgentActivity {
    pub fn new(id: impl Into<ElementId>, task: impl Into<SharedString>, state: AgentState) -> Self {
        Self {
            id: id.into(),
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
        let indent = size::ICON_SMALL + space::S8;
        div()
            .id(self.id)
            .role(Role::Status)
            .aria_label(format!("Agent: {}, {}", self.task, state.word()))
            .flex()
            .flex_col()
            .gap(space::S12)
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap(space::S8)
                    .child(div().pt(px(1.)).child(StateMark::new(state)))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(space::S2)
                            .child(
                                div()
                                    .text_step(text::BODY)
                                    .medium()
                                    .text_color(p.text.primary)
                                    .clamp_lines(2)
                                    .child(self.task),
                            )
                            .child(
                                div()
                                    .text_step(text::CALLOUT)
                                    .text_color(
                                        if matches!(state, AgentState::Waiting | AgentState::Failed)
                                        {
                                            state.color(&p)
                                        } else {
                                            p.text.secondary
                                        },
                                    )
                                    .one_line()
                                    .child(format!("Agent · {}", state.word())),
                            ),
                    )
                    .when(!self.actions.is_empty(), |el| {
                        el.child(
                            div()
                                .flex_none()
                                .flex()
                                .items_center()
                                .gap(space::S6)
                                .children(self.actions),
                        )
                    }),
            )
            .when_some(self.progress, |el, v| {
                el.child(
                    div()
                        .pl(indent)
                        .child(crate::controls::Progress::new("Progress", Some(v))),
                )
            })
            .when(!self.lines.is_empty(), |el| {
                el.child(div().pl(indent).child(activity_lines(self.lines, p)))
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
            NoticeTone::Quiet => (p.control.fill, p.text.secondary),
            NoticeTone::Error => (p.status.danger_tint, p.status.danger),
            NoticeTone::Offline => (p.status.warning_tint, p.status.warning),
        };
        if self.compact {
            return div()
                .id("notice")
                .role(Role::Alert)
                .flex()
                .items_center()
                .gap(space::S8)
                .px(space::S12)
                .py(space::S8)
                .rounded(radius::BUTTON)
                .bg(tint)
                .child(Icon::new(self.icon).size(size::ICON).color(fg))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_step(text::CALLOUT)
                        .text_color(p.text.primary)
                        .child(div().medium().child(self.title))
                        .child(div().text_color(p.text.secondary).child(self.body)),
                )
                .children(self.actions)
                .into_any_element();
        }
        let mark = if self.tone == NoticeTone::Quiet {
            p.text.tertiary
        } else {
            fg
        };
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
            .max_w(px(260.))
            .child(Icon::new(self.icon).size(px(28.)).color(mark))
            .child(
                div()
                    .mt(space::S12)
                    .text_step(text::TITLE3)
                    .semibold()
                    .text_color(p.text.primary)
                    .child(self.title),
            )
            .child(
                div()
                    .mt(space::S4)
                    .text_step(text::BODY)
                    .text_color(p.text.secondary)
                    .child(self.body),
            )
            .when(!self.actions.is_empty(), |el| {
                el.child(
                    div()
                        .mt(space::S16)
                        .flex()
                        .gap(space::S8)
                        .children(self.actions),
                )
            })
            .into_any_element()
    }
}

/// A placeholder shape while content loads. Tone only, still.
pub fn skeleton(width: Pixels, height: Pixels, cx: &App) -> gpui::Div {
    div()
        .w(width)
        .h(height)
        .rounded(radius::SMALL)
        .bg(cx.look().palette.control.fill)
}
