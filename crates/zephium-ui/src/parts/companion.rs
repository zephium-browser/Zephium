//! What stands in the conversation with the agent of the house: the things an
//! answer is about, the page it reads, the names of the pages it rests on,
//! what was said before as one line, and words one could say next.

use std::rc::Rc;
use std::sync::Arc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, px, AnyElement, App, ElementId, Hsla, InteractiveElement as _, IntoElement, ParentElement,
    Pixels, RenderImage, RenderOnce, Role, SharedString, StatefulInteractiveElement as _, Styled,
    Window,
};

use super::answer::Scale;
use super::found::{Pane, Still, Taken};
use super::{Button, Handler, Held, Lead, Pointer, Touch, Typed as _};
use crate::material::{edge_layer, focus_ring, Edge, Lit as _, Reach, Relief};
use crate::sign::{Glyph, Sign};
use crate::tokens::{line, radius, size, space, text, ActiveLook, Depth};

/// Hears that the pointer came to a thing, or left it.
pub type Over = Rc<dyn Fn(bool, &mut Window, &mut App)>;

/// A thing of an answer: what it looks like, what it is called, and the
/// figures that decide. It fills the place it is given.
#[derive(IntoElement)]
pub struct Thing {
    pub id: ElementId,
    pub name: SharedString,
    pub figures: SharedString,
    /// The site it is from, where it has no picture.
    pub icon: Option<Arc<RenderImage>>,
    pub site: SharedString,
    pub still: Still,
    /// The one it settles on, or `None` while none of them is.
    pub picked: Option<bool>,
    /// It is pointed at elsewhere.
    pub lit: bool,
    pub over: Option<Over>,
    pub press: Option<Handler>,
}

impl Thing {
    /// The room its words take under the picture.
    pub fn words() -> Pixels {
        space::s8() + text::label().line + text::small().line
    }
}

/// Beside the one that was chosen the others step back.
const BACK: f32 = 0.78;

/// A site's mark in a place of its own.
fn mark(icon: Option<Arc<RenderImage>>, site: &str, side: Pixels, ink: Hsla) -> AnyElement {
    match icon {
        Some(icon) => gpui::img(icon)
            .size(side)
            .rounded(side / 4.)
            .into_any_element(),
        None if !site.is_empty() => div()
            .text_color(ink)
            .step(text::label())
            .child(site.chars().take(1).collect::<String>().to_uppercase())
            .into_any_element(),
        None => Glyph::new(Sign::Page)
            .size(side)
            .color(ink)
            .into_any_element(),
    }
}

impl RenderOnce for Thing {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let touch = Touch::new(&self.id, Held::default(), window, cx);
        let warm = touch.warm(window, cx);
        let on = self.picked != Some(false);
        let corner = match self.picked {
            Some(true) => radius::card(),
            _ => radius::groove(),
        };
        let bare = self.still.is_none();
        let back = !on && !self.lit && touch.pointer(cx) == Pointer::Away;
        let shown = if back { BACK } else { 1. };
        let picture = div()
            .relative()
            .w_full()
            .flex_1()
            .min_h_0()
            .opacity(shown)
            .when(bare, |el| {
                el.flex()
                    .items_center()
                    .justify_center()
                    .rounded(corner)
                    .bg(look.fill.quiet)
                    .child(mark(
                        self.icon,
                        &self.site,
                        size::control_s(),
                        look.ink.secondary,
                    ))
            })
            .when(!bare, |el| {
                el.child(Pane {
                    still: self.still,
                    corner,
                    scale: Scale(1.),
                })
            })
            .when(self.lit, |el| el.child(ring(corner, look.ink.secondary)));
        let name = match on {
            true => look.ink.primary,
            false => warm.tone(look.ink.secondary, look.ink.primary, look.ink.primary),
        };
        let figures = match on {
            true => look.ink.secondary,
            false => look.ink.tertiary,
        };
        let over = self.over;
        let el = div()
            .id(self.id)
            .role(Role::Button)
            .aria_label(match self.figures.is_empty() {
                true => self.name.to_string(),
                false => format!("{}, {}", self.name, self.figures),
            })
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .cursor_pointer()
            .child(picture)
            .child(
                div()
                    .pt(space::s8())
                    .one_line()
                    .step(text::label())
                    .text_color(name)
                    .child(self.name),
            )
            .child(
                div()
                    .one_line()
                    .h(text::small().line)
                    .step(text::small())
                    .figures()
                    .text_color(figures)
                    .child(self.figures),
            )
            .when(touch.shows_focus(window), |el| {
                el.child(focus_ring(corner, &look))
            });
        hears(touch.wire(el, self.press), over)
    }
}

/// A line around something that is pointed at elsewhere.
pub fn ring(corner: Pixels, ink: Hsla) -> AnyElement {
    let out = space::s2() + line::mark();
    div()
        .absolute()
        .top(-out)
        .left(-out)
        .right(-out)
        .bottom(-out)
        .child(edge_layer(corner + out, Edge::closed(ink, line::mark())))
        .into_any_element()
}

fn hears(el: gpui::Stateful<gpui::Div>, over: Option<Over>) -> gpui::Stateful<gpui::Div> {
    // The part it came from has the pointer already, so this one listens
    // around it.
    let Some(over) = over else { return el };
    div()
        .id("hears")
        .size_full()
        .on_hover(move |inside, window, cx| over(*inside, window, cx))
        .child(el)
}

/// The page it reads: whose it is, and the words it takes from it.
#[derive(IntoElement)]
pub struct Sheet {
    pub icon: Option<Arc<RenderImage>>,
    pub site: SharedString,
    pub words: SharedString,
    /// How wide the words can run.
    pub wide: f32,
    /// How far the pen has come along them.
    pub drawn: f32,
}

impl Sheet {
    const LINES: usize = 7;
    /// Lines of the page above and below what is taken, which nobody reads.
    const GREY: [f32; 2] = [0.94, 0.62];
}

impl RenderOnce for Sheet {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let corner = radius::card();
        let grey = |part: f32| {
            div()
                .w(gpui::relative(part))
                .h(space::s6())
                .rounded(space::s2())
                .bg(look.fill.quiet)
        };
        let taken = (!self.words.is_empty()).then_some(Taken {
            words: self.words,
            lines: Self::LINES,
            wide: self.wide,
            drawn: self.drawn,
            hangs: 0.,
            scale: Scale(1.),
        });
        div()
            .size_full()
            .overflow_hidden()
            .rounded(corner)
            .bg(look.tone.raised)
            .shadow(look.shadow(Depth::Card))
            .lit(corner, look.edge(Relief::Raised, Reach::Panel))
            .p(space::s12())
            .flex()
            .flex_col()
            .gap(space::s8())
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(space::s6())
                    .child(mark(
                        self.icon,
                        &self.site,
                        size::favicon(),
                        look.ink.secondary,
                    ))
                    .child(
                        div()
                            .one_line()
                            .step(text::small())
                            .text_color(look.ink.secondary)
                            .child(self.site),
                    ),
            )
            .child(grey(Self::GREY[0]))
            .children(taken)
            .child(grey(Self::GREY[0]))
            .child(grey(Self::GREY[1]))
    }
}

/// A page that waits its turn, or was read already.
#[derive(IntoElement)]
pub struct Leaf {
    pub icon: Option<Arc<RenderImage>>,
    pub site: SharedString,
}

impl RenderOnce for Leaf {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .rounded(radius::groove())
            .bg(look.fill.quiet)
            .child(mark(
                self.icon,
                &self.site,
                size::favicon(),
                look.ink.secondary,
            ))
    }
}

/// A page an answer rests on, by its name.
#[derive(IntoElement)]
pub struct Source {
    pub id: ElementId,
    pub icon: Option<Arc<RenderImage>>,
    pub name: SharedString,
    pub over: Option<Over>,
    pub press: Option<Handler>,
}

impl RenderOnce for Source {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let touch = Touch::new(&self.id, Held::default(), window, cx);
        let warm = touch.warm(window, cx);
        let corner = radius::mark();
        let el = div()
            .id(self.id)
            .role(Role::Link)
            .aria_label(self.name.clone())
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .gap(space::s6())
            .h(size::control_s())
            .cursor_pointer()
            .children(self.icon.map(|icon| {
                gpui::img(icon)
                    .size(size::favicon())
                    .rounded(size::favicon() / 4.)
            }))
            .child(
                div()
                    .step(text::small())
                    .text_color(warm.tone(look.ink.secondary, look.ink.primary, look.ink.primary))
                    .child(self.name),
            )
            .when(touch.shows_focus(window), |el| {
                el.child(focus_ring(corner, &look))
            });
        let el = touch.wire(el, self.press);
        match self.over {
            None => el,
            Some(over) => div()
                .id("hears")
                .flex_none()
                .on_hover(move |inside, window, cx| over(*inside, window, cx))
                .child(el),
        }
    }
}

/// What a line of what was said before begins with.
pub enum Token {
    Picture(Still),
    Site(Option<Arc<RenderImage>>, SharedString),
    Sign(Sign),
}

/// What was said before the last two, in one line: what came of it, and what
/// was asked.
#[derive(IntoElement)]
pub struct Line {
    pub id: ElementId,
    pub token: Token,
    pub came: SharedString,
    pub asked: SharedString,
    pub press: Option<Handler>,
}

impl Line {
    const THING: f32 = 32.;
}

impl RenderOnce for Line {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let touch = Touch::new(&self.id, Held::default(), window, cx);
        let warm = touch.warm(window, cx);
        let corner = radius::row();
        let thing = div()
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(Self::THING))
            .rounded(corner)
            .overflow_hidden();
        let side = size::favicon();
        let thing = match self.token {
            Token::Picture(still) => thing.child(Pane {
                still,
                corner,
                scale: Scale(1.),
            }),
            Token::Site(icon, site) => {
                let mark = mark(icon, &site, side, look.ink.secondary);
                thing.bg(look.fill.quiet).child(mark)
            }
            Token::Sign(sign) => thing
                .bg(look.fill.quiet)
                .child(Glyph::new(sign).size(side).color(look.ink.secondary)),
        };
        let came = warm.tone(look.ink.secondary, look.ink.primary, look.ink.primary);
        let asked = (!self.asked.is_empty()).then(|| {
            div()
                .one_line()
                .step(text::small())
                .text_color(look.ink.tertiary)
                .child(self.asked.clone())
        });
        let el = div()
            .id(self.id)
            .role(Role::Button)
            .aria_label(format!("{}. {}", self.asked, self.came))
            .relative()
            .flex()
            .items_center()
            .gap(space::s12())
            .cursor_pointer()
            .child(thing)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .one_line()
                            .step(text::label())
                            .text_color(came)
                            .child(self.came),
                    )
                    .children(asked),
            )
            .when(touch.shows_focus(window), |el| {
                el.child(focus_ring(corner, &look))
            });
        touch.wire(el, self.press)
    }
}

/// Something that was made or lies elsewhere, as one row that leads there.
#[derive(IntoElement)]
pub struct Made {
    pub id: ElementId,
    pub lead: AnyElement,
    pub name: SharedString,
    pub line: Option<SharedString>,
    /// When it is due, how it stands, or where it is. What is long goes under
    /// the name, which needs the room.
    pub end: SharedString,
    /// The sites of several pages, before that.
    pub marks: Vec<Arc<RenderImage>>,
    /// It is not there any more.
    pub gone: bool,
    pub lit: bool,
    pub over: Option<Over>,
    pub press: Option<Handler>,
}

impl RenderOnce for Made {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        Deeds {
            rows: vec![self],
            undo: None,
        }
        .render(window, cx)
    }
}

impl Made {
    /// So many letters fit beside a name in the narrowest talk.
    const BESIDE: usize = 15;

    fn row(self, window: &mut Window, cx: &mut App) -> AnyElement {
        let look = cx.look();
        let touch = Touch::new(&self.id, Held::default(), window, cx);
        let warm = touch.warm(window, cx);
        let corner = radius::card();
        let leads = self.press.is_some();
        let line = self.line.filter(|line| !line.is_empty()).map(|words| {
            div()
                .lines(3)
                .step(text::small())
                .text_color(look.ink.secondary)
                .child(words)
        });
        let long = self.end.chars().count() > Self::BESIDE;
        let (under, end) = match long {
            true => (Some(self.end), None),
            false => (None, Some(self.end).filter(|end| !end.is_empty())),
        };
        let under = under.map(|words| {
            div()
                .one_line()
                .step(text::small())
                .text_color(look.ink.secondary)
                .child(words)
        });
        let el = div()
            .id(self.id)
            .aria_label(self.name.clone())
            .relative()
            .flex()
            .items_center()
            .gap(space::s12())
            .min_h(size::table_row())
            .px(space::s12())
            .py(space::s8())
            .rounded(corner)
            .when(leads, |el| {
                let clear = look.fill.quiet_hover.alpha(0.);
                let ground = warm.tone(clear, look.fill.quiet_hover, look.fill.quiet_pressed);
                el.role(Role::Button).cursor_pointer().bg(ground)
            })
            .child(self.lead)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .lines(2)
                            .step(text::body())
                            .text_color(match self.gone {
                                true => look.ink.secondary,
                                false => look.ink.primary,
                            })
                            .child(self.name),
                    )
                    .children(under)
                    .children(line),
            )
            .when(!self.marks.is_empty(), |el| el.child(Marks(self.marks)))
            .children(end.map(|end| {
                div()
                    .flex_none()
                    .step(text::small())
                    .figures()
                    .text_color(look.ink.secondary)
                    .child(end)
            }))
            .when(self.lit, |el| el.child(ring(corner, look.ink.secondary)))
            .when(touch.shows_focus(window), |el| {
                el.child(focus_ring(corner, &look))
            });
        let el = match self.press {
            Some(press) => touch.wire(el, Some(press)).into_any_element(),
            None => el.into_any_element(),
        };
        match self.over {
            None => el,
            Some(over) => div()
                .id("hears")
                .on_hover(move |inside, window, cx| over(*inside, window, cx))
                .child(el)
                .into_any_element(),
        }
    }
}

/// What was done at once, as one piece with one way back.
#[derive(IntoElement)]
pub struct Deeds {
    pub rows: Vec<Made>,
    pub undo: Option<Button>,
}

impl RenderOnce for Deeds {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let corner = radius::card();
        let alone = self.rows.len() == 1;
        let rows: Vec<_> = (self.rows.into_iter())
            .map(|made| made.row(window, cx))
            .collect();
        let whole = div()
            .relative()
            .rounded(corner)
            .bg(look.fill.quiet)
            .lit(corner, look.edge(Relief::Level, Reach::Control));
        // One thing and its way back share a line.
        let end = self
            .undo
            .map(|undo| div().flex_none().pr(space::s6()).child(undo));
        if alone {
            let row = rows
                .into_iter()
                .map(|row| div().flex_1().min_w_0().child(row));
            return whole.flex().items_center().children(row).children(end);
        }
        whole
            .flex()
            .flex_col()
            .children(rows)
            .children(end.map(|end| end.pb(space::s6()).flex().justify_end()))
    }
}

/// The marks of a few sites, one behind the other.
#[derive(IntoElement)]
pub struct Marks(pub Vec<Arc<RenderImage>>);

impl RenderOnce for Marks {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let ink = cx.look().ink.secondary;
        div().flex().flex_none().gap(space::s4()).children(
            self.0
                .into_iter()
                .map(|icon| mark(Some(icon), "", size::favicon(), ink)),
        )
    }
}

/// How something stands, in a sentence that leads there: what it is about in
/// ink, and the rest of it quieter.
#[derive(IntoElement)]
pub struct Says {
    id: ElementId,
    of: SharedString,
    is: SharedString,
    press: Option<Handler>,
}

impl Says {
    pub fn new(
        id: impl Into<ElementId>,
        of: impl Into<SharedString>,
        is: impl Into<SharedString>,
    ) -> Self {
        Self {
            id: id.into(),
            of: of.into(),
            is: is.into(),
            press: None,
        }
    }
    pub fn on_press(mut self, press: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.press = Some(Rc::new(press));
        self
    }
}

impl RenderOnce for Says {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let touch = Touch::new(&self.id, Held::default(), window, cx);
        let warm = touch.warm(window, cx);
        let words = format!("{} {}", self.of, self.is);
        let rest = match self.press.is_some() {
            true => warm.tone(look.ink.tertiary, look.ink.secondary, look.ink.primary),
            false => look.ink.tertiary,
        };
        // The inks are one colour at several strengths, and a colour laid over
        // another keeps the strength of what lies below.
        let quiet = gpui::HighlightStyle {
            fade_out: Some(1. - rest.a / look.ink.primary.a),
            ..Default::default()
        };
        let styled = gpui::StyledText::new(words.clone())
            .with_highlights([(self.of.len()..words.len(), quiet)]);
        let el = div()
            .id(self.id)
            .aria_label(words)
            .relative()
            .step(text::heading())
            .text_color(look.ink.primary)
            .child(styled)
            .when(touch.shows_focus(window), |el| {
                el.child(focus_ring(radius::row(), &look))
            });
        match self.press {
            Some(press) => touch
                .wire(el.role(Role::Button).cursor_pointer(), Some(press))
                .into_any_element(),
            None => el.into_any_element(),
        }
    }
}

/// Something it could do, or words somebody could say and has not said.
#[derive(IntoElement)]
pub struct Offer {
    id: ElementId,
    lead: Lead,
    words: SharedString,
    press: Option<Handler>,
}

impl Offer {
    pub fn new(id: impl Into<ElementId>, lead: Lead, words: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            lead,
            words: words.into(),
            press: None,
        }
    }
    pub fn on_press(mut self, press: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.press = Some(Rc::new(press));
        self
    }
}

impl RenderOnce for Offer {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let touch = Touch::new(&self.id, Held::default(), window, cx);
        let warm = touch.warm(window, cx);
        let corner = radius::row();
        let sign = warm.tone(look.ink.tertiary, look.ink.secondary, look.ink.primary);
        let el = div()
            .id(self.id)
            .role(Role::Button)
            .aria_label(self.words.clone())
            .relative()
            .flex()
            .items_center()
            .gap(space::s12())
            .min_h(size::menu_tall())
            // Its sign stands under the words above, and its ground reaches past.
            .mx(-space::s8())
            .px(space::s8())
            .py(space::s6())
            .rounded(corner)
            .cursor_pointer()
            .bg(warm.tone(
                gpui::transparent_black(),
                look.fill.quiet,
                look.fill.quiet_pressed,
            ))
            .child(self.lead.draw(sign, &look))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .lines(2)
                    .step(text::body())
                    .text_color(warm.tone(look.ink.secondary, look.ink.primary, look.ink.primary))
                    .child(self.words),
            )
            .when(touch.shows_focus(window), |el| {
                el.child(focus_ring(corner, &look))
            });
        touch.wire(el, self.press)
    }
}
