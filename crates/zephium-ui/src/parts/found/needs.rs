//! What the results are chosen by: what one may cost, and what sets them
//! apart. It stands under the subject and grows with the canvas.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, App, ElementId, InteractiveElement, IntoElement, ParentElement, RenderOnce, Role,
    SharedString, StatefulInteractiveElement, Styled, TextRun, Window,
};

use super::{high, say, Scale};
use crate::material::focus_ring;
use crate::parts::{Changed, Handler, Held, Slider, Touch, Typed as _};
use crate::tokens::{radius, space, text, ActiveLook};

const PAD: f32 = 16.;
/// The column of names, as wide as the one in the card over it.
const NAME: f32 = 88.;
const CHIP: f32 = 24.;
const GAP: f32 = 6.;
const ROW: f32 = 10.;

/// One thing to choose by, and what there is of it.
#[derive(Clone)]
pub struct Choice {
    pub name: SharedString,
    pub values: Vec<(SharedString, bool)>,
}

/// What one may cost.
pub struct Budget {
    pub words: SharedString,
    /// From 0 to 1, where the slider stands.
    pub part: f32,
}

#[derive(IntoElement)]
pub struct Needs {
    /// Its place is this wide at its natural size.
    pub width: f32,
    pub budget: Option<(Budget, Changed<f32>)>,
    pub choices: Vec<Choice>,
    /// Which of the choices, and which of its values.
    pub press: Changed<(usize, usize)>,
    /// How many are left.
    pub said: SharedString,
    pub clear: Option<Handler>,
    pub scale: Scale,
}

/// How wide `words` are at their natural size.
fn wide(words: &SharedString, cx: &App) -> f32 {
    let step = text::small();
    let run = TextRun {
        len: words.len(),
        font: step.font(),
        color: gpui::black(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let system = gpui::WindowTextSystem::new(cx.text_system().clone());
    let line = system.shape_line(words.clone(), step.size, &[run], None);
    f32::from(line.width).ceil() + 20.
}

/// Where each chip stands beside the names, and how high they are together.
fn chips(choice: &Choice, width: f32, cx: &App) -> (Vec<(f32, f32, f32)>, f32) {
    let room = width - PAD * 2. - NAME;
    let (mut x, mut y) = (0., 0.);
    let places = choice
        .values
        .iter()
        .map(|(words, _)| {
            let w = wide(words, cx).min(room);
            if x > 0. && x + w > room {
                x = 0.;
                y += CHIP + GAP;
            }
            let at = (x, y, w);
            x += w + GAP;
            at
        })
        .collect();
    (places, y + CHIP)
}

impl Needs {
    pub fn height(budget: bool, choices: &[Choice], width: f32, cx: &App) -> f32 {
        let rows: f32 = choices.iter().map(|c| chips(c, width, cx).1 + ROW).sum();
        let budget = if budget { CHIP + ROW } else { 0. };
        PAD * 2. + budget + rows + high(text::small(), 1)
    }
}

impl RenderOnce for Needs {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let width = self.width;
        let name = |words: SharedString| {
            say(words, text::small(), 1, look.ink.tertiary, s)
                .flex_none()
                .w(s.at(NAME))
        };
        let line = || div().flex().flex_none().items_center().h(s.at(CHIP));
        let budget = self.budget.map(|(budget, change)| {
            line().mb(s.at(ROW)).child(name(budget.words)).child(
                Slider::new("budget", "What it may cost", budget.part)
                    .width(s.at(width - PAD * 2. - NAME))
                    .scale(s.0)
                    .on_change(move |part, window, cx| change(part, window, cx)),
            )
        });
        let mut rows = Vec::new();
        for (c, choice) in self.choices.iter().enumerate() {
            let (places, tall) = chips(choice, width, cx);
            let mut field = div().relative().flex_1().h_full();
            for (v, ((words, on), (x, y, w))) in choice.values.iter().zip(places).enumerate() {
                let press = self.press.clone();
                let press: Handler = std::rc::Rc::new(move |window, cx| press((c, v), window, cx));
                let id = ElementId::from(("need", c * 100 + v));
                let chip = chip(id, words.clone(), *on, press, s, window, cx);
                field = field.child(
                    div()
                        .absolute()
                        .left(s.at(x))
                        .top(s.at(y))
                        .w(s.at(w))
                        .h(s.at(CHIP))
                        .child(chip),
                );
            }
            rows.push(
                div()
                    .flex()
                    .flex_none()
                    .h(s.at(tall))
                    .mb(s.at(ROW))
                    .child(line().child(name(choice.name.clone())))
                    .child(field),
            );
        }
        let clear = self.clear.map(|clear| {
            let id = ElementId::from("clear-needs");
            let touch = Touch::new(&id, Held::default(), window, cx);
            let warm = touch.warm(window, cx);
            let ink = warm.tone(look.ink.secondary, look.ink.primary, look.ink.primary);
            let corner = s.of(radius::badge());
            let el = div()
                .id(id)
                .role(Role::Button)
                .aria_label("Clear")
                .relative()
                .rounded(corner)
                .child(say("Clear", text::small(), 1, ink, s))
                .when(touch.shows_focus(window), |el| {
                    el.child(focus_ring(corner, &look))
                });
            touch.wire(el, Some(clear))
        });
        div()
            .size_full()
            .flex()
            .flex_col()
            .p(s.at(PAD))
            .rounded(s.of(radius::card()))
            .bg(look.fill.quiet)
            .children(budget)
            .children(rows)
            .child(
                div()
                    .flex()
                    .flex_none()
                    .child(
                        say(self.said, text::small(), 1, look.ink.tertiary, s)
                            .figures()
                            .flex_1(),
                    )
                    .children(clear),
            )
    }
}

/// One value: quiet until it is wanted, then in ink.
fn chip(
    id: ElementId,
    words: SharedString,
    on: bool,
    press: Handler,
    scale: Scale,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement {
    let look = cx.look();
    let touch = Touch::new(&id, Held::default(), window, cx);
    let warm = touch.warm(window, cx);
    let round = scale.at(CHIP / 2.);
    let (ground, ink) = if on {
        (look.main.bottom, look.ink.on_ink)
    } else {
        let ground = warm.tone(look.fill.quiet, look.fill.slip, look.fill.slip);
        let ink = &look.ink;
        (ground, warm.tone(ink.secondary, ink.primary, ink.primary))
    };
    let el = div()
        .id(id)
        .role(Role::Button)
        .aria_label(words.clone())
        .aria_selected(on)
        .relative()
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .px(scale.of(space::s4()))
        .rounded(round)
        .bg(ground)
        .child(say(words, text::small(), 1, ink, scale))
        .when(touch.shows_focus(window), |el| {
            el.child(focus_ring(round, &look))
        });
    touch.wire(el, Some(press))
}
