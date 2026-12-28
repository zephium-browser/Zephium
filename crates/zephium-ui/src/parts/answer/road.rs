//! The way there: what is left to do after an answer, who does each step,
//! and the places of what the steps will make.

use std::rc::Rc;
use std::sync::Arc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, img, AnyElement, App, Div, Hsla, ImageSource, InteractiveElement as _, IntoElement,
    MouseButton, ObjectFit, ParentElement, Pixels, Point, RenderImage, RenderOnce, Role,
    SharedString, StatefulInteractiveElement as _, Styled, StyledImage as _, Toggled, Window,
};

use super::{lifted, rule, words, Handler, Scale};
use crate::parts::todo::{Stand, StandMark};
use crate::sign::{Glyph, Sign};
use crate::tokens::{line, radius, space, text, ActiveLook, Look, Step};

/// Gives a step to somebody else, chosen where the pointer is.
pub type GiveAt = Rc<dyn Fn(Point<Pixels>, &mut Window, &mut App)>;

pub struct Leg {
    pub id: usize,
    pub title: SharedString,
    /// What it does, asks, found or failed at, and in which ink.
    pub line: Option<(SharedString, Hsla)>,
    pub stand: Stand,
    /// Who does it, by their mark and their name.
    pub mark: AnyElement,
    pub who: SharedString,
    pub tick: Option<Handler>,
    /// Gives it to somebody else, from where the pointer is.
    pub choose: Option<GiveAt>,
    pub open: Option<Handler>,
}

#[derive(IntoElement)]
pub struct Road {
    pub name: SharedString,
    /// How many of them are done.
    pub count: Option<SharedString>,
    pub legs: Vec<Leg>,
    pub foot: Option<AnyElement>,
    pub width: f32,
    pub scale: Scale,
}

const IN: f32 = 20.;
const RING: f32 = 18.;
const ROW: f32 = 48.;
/// How large the mark of who does it stands in a row.
pub const WHO: f32 = 18.;

/// The name of a step, which is read but not as loud as a head.
fn named() -> Step {
    Step {
        weight: text::label().weight,
        ..text::reading()
    }
}

impl Leg {
    fn draw(self, last: bool, look: &Look, s: Scale) -> impl IntoElement {
        let closed = self.stand.closed();
        let ink = if closed {
            look.ink.secondary
        } else {
            look.ink.primary
        };
        let ring = div()
            .id(("leg-ring", self.id))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(s.at(RING + 12.))
            .m(s.at(-6.))
            .rounded_full()
            .child(StandMark::new(self.stand).size(s.at(RING)));
        let ring = match self.tick {
            Some(tick) => ring
                .role(Role::CheckBox)
                .aria_label(self.title.clone())
                .aria_toggled(if closed {
                    Toggled::True
                } else {
                    Toggled::False
                })
                .tab_index(0)
                .focus_visible(|el| el.shadow(look.focus_shadow()))
                .cursor_pointer()
                .hover(|el| el.bg(look.fill.quiet_hover))
                .on_click(move |_, window, cx| {
                    cx.stop_propagation();
                    tick(window, cx);
                }),
            None => ring,
        };
        let said = div()
            .id(("leg", self.id))
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .child(words(self.title.clone(), named(), 2, ink, s))
            .children(
                self.line
                    .map(|(said, ink)| words(said, text::body(), 2, ink, s)),
            );
        let said = match self.open {
            Some(open) => said
                .role(Role::Button)
                .aria_label(self.title)
                .tab_index(0)
                .rounded(s.of(radius::groove()))
                .focus_visible(|el| el.shadow(look.focus_shadow()))
                .cursor_pointer()
                .on_click(move |_, window, cx| {
                    cx.stop_propagation();
                    open(window, cx);
                }),
            None => said,
        };
        let by = div()
            .id(("leg-by", self.id))
            .flex()
            .flex_none()
            .items_center()
            .gap(s.of(space::s6()))
            .h(s.at(28.))
            .px(s.of(space::s8()))
            .mr(-s.of(space::s8()))
            .rounded(s.of(radius::groove()))
            .child(self.mark)
            .child(words(
                self.who.clone(),
                text::body(),
                1,
                look.ink.secondary,
                s,
            ));
        let by = match self.choose {
            Some(choose) => {
                let arrow = Glyph::new(Sign::Down);
                let down = choose.clone();
                by.role(Role::Button)
                    .aria_label(format!("{} does this. Give it to somebody else", self.who))
                    .tab_index(0)
                    .cursor_pointer()
                    .child(arrow.size(s.at(11.)).color(look.ink.tertiary))
                    .hover(|el| el.bg(look.fill.quiet_hover))
                    .focus_visible(|el| el.bg(look.fill.quiet_hover))
                    // Opens on the way down, so the press can be held and
                    // taken to a name; a key comes as a click.
                    .on_mouse_down(MouseButton::Left, move |e, window, cx| {
                        cx.stop_propagation();
                        window.prevent_default();
                        down(e.position, window, cx);
                    })
                    .on_click(move |e, window, cx| {
                        cx.stop_propagation();
                        if e.is_keyboard() {
                            choose(e.position(), window, cx);
                        }
                    })
            }
            None => by,
        };
        div()
            .flex()
            .items_center()
            .gap(s.of(space::s12()))
            .child(ring)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .min_h(s.at(ROW))
                    .py(s.of(space::s8()))
                    .flex()
                    .items_center()
                    .gap(s.of(space::s12()))
                    .when(!last, |el| {
                        el.border_b(line::edge()).border_color(rule(look))
                    })
                    .child(said)
                    .child(by),
            )
    }
}

impl RenderOnce for Road {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let corner = s.of(radius::card());
        let last = self.legs.len().saturating_sub(1);
        let legs = self.legs.into_iter().enumerate();
        let head = div()
            .flex()
            .items_center()
            .justify_between()
            .pb(s.of(space::s4()))
            .child(words(self.name, text::title(), 1, look.ink.primary, s))
            .children(
                self.count
                    .map(|count| words(count, text::body(), 1, look.ink.secondary, s)),
            );
        lifted(corner, &look)
            .w(s.at(self.width))
            .rounded(corner)
            .bg(look.tone.raised)
            .flex()
            .flex_col()
            .px(s.at(IN))
            .pt(s.of(space::s16()))
            .pb(s.of(space::s8()))
            .child(head)
            .children(legs.map(|(i, leg)| leg.draw(i == last, &look, s)))
            .children(self.foot.map(|foot| {
                // Where the card is higher than its steps, this stands lowest.
                div()
                    .mt_auto()
                    .flex()
                    .items_center()
                    .gap(s.of(space::s12()))
                    .pt(s.of(space::s4()))
                    .pb(s.of(space::s8()))
                    .child(foot)
            }))
    }
}

/// The place of something that is still to come, with its name. It is as
/// large as what will stand there, so that nothing moves when it does.
pub fn place(
    name: SharedString,
    line: SharedString,
    mark: AnyElement,
    (wide, high): (f32, f32),
    look: &Look,
    s: Scale,
) -> Div {
    let corner = s.of(radius::card());
    let badge = s.at(28.);
    div()
        .relative()
        .w(s.at(wide))
        .h(s.at(high))
        .rounded(corner)
        .bg(look.tone.raised.opacity(0.5))
        .border(line::edge())
        .border_color(rule(look))
        .px(s.at(IN))
        .py(s.of(space::s16()))
        .child(
            div()
                .pr(badge + s.of(space::s12()))
                .flex()
                .flex_col()
                .child(words(name, named(), 1, look.ink.secondary, s))
                .child(words(line, text::body(), 2, look.ink.tertiary, s)),
        )
        .child(
            div().absolute().top(s.at(12.)).right(s.at(12.)).child(
                lifted(badge / 2., look)
                    .size(badge)
                    .rounded_full()
                    .bg(look.tone.raised)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(mark),
            ),
        )
}

/// What a step made, where its place was.
pub struct Made {
    pub id: usize,
    pub mark: AnyElement,
    pub name: SharedString,
    pub head: SharedString,
    pub words: SharedString,
    pub picture: Option<Arc<RenderImage>>,
    pub size: (f32, f32),
    pub open: Handler,
}

impl Made {
    pub fn draw(self, look: &Look, s: Scale) -> impl IntoElement {
        let (wide, high) = self.size;
        let corner = s.of(radius::card());
        let hover = look.fill.quiet_hover;
        let open = self.open;
        let picture = self.picture.map(|picture| {
            img(ImageSource::Render(picture))
                .flex_none()
                .w(s.at(wide * 0.4))
                .h_full()
                .object_fit(ObjectFit::Cover)
                .rounded_r(corner)
        });
        let by = div()
            .flex()
            .items_center()
            .gap(s.of(space::s6()))
            .child(self.mark)
            .child(words(self.name, text::label(), 1, look.ink.secondary, s));
        lifted(corner, look)
            .id(("made", self.id))
            .role(Role::Button)
            .aria_label(self.head.clone())
            .tab_index(0)
            .w(s.at(wide))
            .h(s.at(high))
            .rounded(corner)
            .bg(look.tone.raised)
            .overflow_hidden()
            .cursor_pointer()
            .flex()
            .on_click(move |_, window, cx| {
                cx.stop_propagation();
                open(window, cx);
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .px(s.at(IN))
                    .py(s.of(space::s16()))
                    .hover(move |el| el.bg(hover))
                    .flex()
                    .flex_col()
                    .gap(s.of(space::s6()))
                    .child(by)
                    .child(words(self.head, text::heading(), 2, look.ink.primary, s))
                    .child(words(self.words, text::reading(), 4, look.ink.secondary, s)),
            )
            .children(picture)
    }
}
