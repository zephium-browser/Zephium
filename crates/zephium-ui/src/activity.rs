//! An agent's run as it is shown everywhere: its state in words, a quiet
//! mark, what it did; and the empty, error and offline states.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    canvas, div, point, px, App, Hsla, IntoElement, LineCap, ParentElement, PathBuilder, PathStyle,
    Pixels, RenderOnce, StrokeOptions, Styled, Window,
};

use crate::look::{radius, size, ActiveLook, Palette};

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
