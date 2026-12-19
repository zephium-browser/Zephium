//! What lies on the canvas. Every card is a piece of the window's material.

use std::sync::Arc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    canvas, div, img, point, px, AnyElement, App, Bounds, Corners, Div, IntoElement, ObjectFit,
    ParentElement, Pixels, RenderImage, RenderOnce, SharedString, Size, Styled, StyledImage as _,
    Window,
};

use super::{Button, ButtonSize, Handler, Lead, RunMark, RunState, Typed};
use crate::material::{edge_layer, focus_ring, Edge, Lit, Reach, Relief};
use crate::sign::{Glyph, Sign};
use crate::tokens::{line, motion, radius, size, space, text, ActiveLook, Depth, Look, Near};

/// The room between a page's picture and its card's edge.
pub fn frame() -> Pixels {
    space::s4()
}

/// The height of the line with a page's name.
pub fn head() -> Pixels {
    size::control_m()
}

/// What the hand does with a card.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Hold {
    /// 0 while it lies on the canvas, 1 in the hand.
    pub lift: f32,
    /// The pointer is on it.
    pub over: bool,
    pub chosen: bool,
}

/// A card's body, for anything that is put on one.
pub fn piece(hold: Hold, look: &Look) -> Div {
    piece_at(hold, Near::HERE, look)
}

/// The same, as near as the canvas is.
pub fn piece_at(hold: Hold, near: Near, look: &Look) -> Div {
    let lift = hold.lift;
    div()
        .flex()
        .flex_col()
        .flex_none()
        .relative()
        .top(near.of(px(-motion::lift_by() * lift)))
        .bg(look.tone.raised)
        .shadow(near.shadows(look.lifted(lift)))
        .rounded(near.of(radius::card()))
}

/// Its edge, over everything on it.
pub fn close(card: Div, hold: Hold, look: &Look) -> Div {
    close_at(card, hold, Near::HERE, look)
}

/// The same, as near as the canvas is.
pub fn close_at(card: Div, hold: Hold, near: Near, look: &Look) -> Div {
    let corner = near.of(radius::card());
    let held = 1. + (look.edge.hover_gain - 1.) * hold.lift;
    let over = if hold.over { look.edge.hover_gain } else { 1. };
    let edge = look.edge(Relief::Raised, Reach::Panel).gain(held.max(over));
    card.lit(corner, edge)
        .when(hold.chosen, |el| el.child(focus_ring(corner, look)))
}

/// Something shown on a card with a thin inner line, so a white page ends
/// somewhere on a white card and a dark one on a dark card.
pub fn pane(shown: impl IntoElement, corner: Pixels, look: &Look) -> Div {
    div()
        .relative()
        .flex_none()
        .child(shown)
        .child(edge_layer(corner, pane_edge(look)))
}

/// The line itself, for what is painted by hand.
pub fn pane_edge(look: &Look) -> Edge {
    Edge::closed(look.ink.primary.opacity(look.picture_line), line::edge())
}

/// The corner of what fills a card up to its frame.
pub fn pane_corner() -> Pixels {
    radius::inner(radius::card(), frame())
}

/// A picture as large as it is shown.
fn picture(picture: Arc<RenderImage>, size: Size<Pixels>, corner: Pixels, look: &Look) -> Div {
    let shown = img(picture)
        .w(size.width)
        .h(size.height)
        .object_fit(ObjectFit::Cover)
        .rounded(corner);
    pane(shown, corner, look)
}

/// The line at the head of a card: what it is and what can be done with it.
#[derive(IntoElement)]
pub struct CardHead {
    lead: Lead,
    name: SharedString,
    end: Vec<AnyElement>,
}

impl CardHead {
    pub fn new(lead: Lead, name: impl Into<SharedString>) -> Self {
        Self {
            lead,
            name: name.into(),
            end: Vec::new(),
        }
    }
    pub fn end(mut self, end: impl IntoElement) -> Self {
        self.end.push(end.into_any_element());
        self
    }
}

impl RenderOnce for CardHead {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        // A lead stands in an icon's place, which is wider than a small mark.
        let air = (size::icon_m() - size::mark()) / 2.;
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(space::s8() - air)
            .h(head())
            .px(space::s8() + space::s2() - air)
            .child(self.lead.draw(look.ink.secondary, &look))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .one_line()
                    .step(text::small())
                    .text_color(look.ink.primary)
                    .child(self.name),
            )
            .children(self.end)
    }
}

/// A web page, as it looked or live.
#[derive(IntoElement)]
pub struct PageCard {
    pub head: CardHead,
    /// What fills it, as large as [`PageCard::inside`] says.
    pub page: AnyElement,
    pub width: Pixels,
    pub hold: Hold,
}

impl PageCard {
    /// The width left for the page.
    pub fn inside(width: Pixels) -> Pixels {
        width - frame() * 2.
    }
    /// Its height over a page `page` high.
    pub fn height(page: Pixels) -> Pixels {
        head() + page + frame()
    }
    /// A picture of a page, ready for [`PageCard::page`]. It fills its room
    /// from the page's top.
    pub fn picture(shown: Arc<RenderImage>, size: Size<Pixels>) -> AnyElement {
        let corners = Corners::all(pane_corner());
        canvas(
            |_, _, _| {},
            move |at, (), window, _| {
                let own = shown.size(0).map(|n| n.0 as f32);
                let near = (f32::from(at.size.width) / own.width)
                    .max(f32::from(at.size.height) / own.height);
                let whole = own.map(|n| px(n * near));
                let left = at.left() + (at.size.width - whole.width) / 2.;
                let whole = Bounds::new(point(left, at.top()), whole);
                let _ = window.paint_image(at, whole, corners, shown, 0, false);
            },
        )
        .w(size.width)
        .h(size.height)
        .into_any_element()
    }
}

impl RenderOnce for PageCard {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let page = pane(self.page, pane_corner(), &look);
        let card = piece(self.hold, &look)
            .w(self.width)
            .child(self.head)
            .child(div().px(frame()).pb(frame()).child(page));
        close(card, self.hold, &look)
    }
}

/// The name over cards that belong together.
#[derive(IntoElement)]
pub struct GroupName {
    pub name: SharedString,
    pub count: usize,
}

impl RenderOnce for GroupName {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(space::s6())
            .pl(space::s4())
            .step(text::label())
            .text_color(look.ink.secondary)
            .child(Glyph::new(Sign::Folder))
            .child(self.name)
            .child(
                div()
                    .figures()
                    .text_color(look.ink.tertiary)
                    .child(self.count.to_string()),
            )
    }
}

/// A note in your own words.
#[derive(IntoElement)]
pub struct NoteCard {
    pub title: SharedString,
    pub lines: Vec<SharedString>,
    pub width: Pixels,
    pub hold: Hold,
}

impl NoteCard {
    /// The body of a note, for one that is written in.
    pub fn body(width: Pixels, hold: Hold, look: &Look) -> Div {
        piece(hold, look)
            .w(width)
            .px(space::s16())
            .pt(space::s12() + space::s2())
            .pb(space::s16())
            .gap(space::s6())
    }
}

impl RenderOnce for NoteCard {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let card = Self::body(self.width, self.hold, &look)
            .child(
                div()
                    .step(text::title())
                    .text_color(look.ink.primary)
                    .child(self.title),
            )
            .children(self.lines.into_iter().map(|line| {
                div()
                    .step(text::body())
                    .text_color(look.ink.secondary)
                    .child(line)
            }));
        close(card, self.hold, &look)
    }
}

/// A file, with its first page or the sign of its kind.
#[derive(IntoElement)]
pub struct FileCard {
    pub name: SharedString,
    pub detail: SharedString,
    pub picture: Option<(Arc<RenderImage>, Size<Pixels>)>,
    pub width: Pixels,
    pub hold: Hold,
}

impl RenderOnce for FileCard {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let corner = radius::inner(radius::card(), space::s8());
        let first = match self.picture {
            Some((first, size)) => picture(first, size, corner, &look),
            None => div()
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(size::control_l())
                .rounded(corner)
                .bg(look.fill.quiet)
                .child(Glyph::new(Sign::Pdf).size(size::icon_l())),
        };
        let card = piece(self.hold, &look)
            .w(self.width)
            .flex_row()
            .items_center()
            .gap(space::s12())
            .p(space::s8())
            .child(first)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .one_line()
                            .step(text::label())
                            .text_color(look.ink.primary)
                            .child(self.name),
                    )
                    .child(
                        div()
                            .one_line()
                            .step(text::small())
                            .text_color(look.ink.tertiary)
                            .child(self.detail),
                    ),
            );
        close(card, self.hold, &look)
    }
}

/// A picture, up to the card's edge.
#[derive(IntoElement)]
pub struct PictureCard {
    pub picture: Arc<RenderImage>,
    pub size: Size<Pixels>,
    pub hold: Hold,
}

impl RenderOnce for PictureCard {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let shown = img(self.picture)
            .w(self.size.width)
            .h(self.size.height)
            .rounded(radius::card());
        close(piece(self.hold, &look).child(shown), self.hold, &look)
    }
}

/// One thing an agent does on its way.
#[derive(Clone)]
pub struct AgentStep {
    pub state: RunState,
    pub words: SharedString,
    pub site: Option<SharedString>,
}

/// An agent at work: what it is doing, the pages it has open, and a way to
/// stop it.
#[derive(IntoElement)]
pub struct AgentCard {
    pub name: SharedString,
    pub detail: SharedString,
    /// The page it reads, then those that lie behind it; each with its size.
    pub pages: Vec<(Arc<RenderImage>, Size<Pixels>)>,
    pub steps: Vec<AgentStep>,
    /// How long it has worked.
    pub time: SharedString,
    /// What its button says and does.
    pub turn: Option<(SharedString, Handler)>,
    pub width: Pixels,
    pub hold: Hold,
}

impl AgentCard {
    /// How far each page behind looks out over the one before it, from the
    /// front one back.
    fn looks_out() -> [Pixels; 3] {
        [space::s24(), space::s8() + space::s2(), px(0.)]
    }

    fn stack(&self, look: &Look) -> Option<Div> {
        let (front, _) = self.pages.split_first()?;
        let ups = Self::looks_out();
        let shown = self.pages.iter().zip(ups).enumerate().rev();
        let pages = shown.map(|(i, ((page, size), up))| {
            let page = picture(page.clone(), *size, pane_corner(), look);
            let place = div()
                .absolute()
                .left((self.width - size.width) / 2.)
                .top(up);
            if i == 0 {
                return place
                    .rounded(pane_corner())
                    .shadow(look.shadow(Depth::Card))
                    .child(page);
            }
            // Behind, it lies in the card's own shade.
            place.child(
                page.child(
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .size_full()
                        .rounded(pane_corner())
                        .bg(look.tone.raised.opacity(BEHIND)),
                ),
            )
        });
        Some(
            div()
                .relative()
                .flex_none()
                .w(self.width)
                .h(front.1.height + ups[0] + space::s4())
                .children(pages),
        )
    }
}

/// How much of the card's tone lies over a page behind another.
const BEHIND: f32 = 0.35;

impl RenderOnce for AgentCard {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let pad = space::s12() + space::s2();
        let pages = self.stack(&look);
        let steps = self.steps.into_iter().map(|step| {
            div()
                .flex()
                .items_center()
                .gap(space::s8())
                .h(space::s24())
                .step(text::small())
                .text_color(if step.state == RunState::Done {
                    look.ink.secondary
                } else {
                    look.ink.primary
                })
                .child(RunMark::new(step.state))
                .child(div().flex_1().min_w_0().one_line().child(step.words))
                .children(step.site.map(|site| {
                    let site = div().flex_none().child(site);
                    site.text_color(look.ink.tertiary)
                }))
        });
        let name = div()
            .px(pad)
            .pb(space::s12())
            .child(
                div()
                    .one_line()
                    .step(text::label())
                    .text_color(look.ink.primary)
                    .child(self.name),
            )
            .child(
                div()
                    .one_line()
                    .step(text::small())
                    .text_color(look.ink.tertiary)
                    .child(self.detail),
            );
        let foot = div()
            .flex()
            .items_center()
            .pt(space::s8())
            .pl(pad)
            .pr(space::s8())
            .step(text::small())
            .figures()
            .text_color(look.ink.tertiary)
            .child(self.time)
            .child(div().flex_1())
            .children(self.turn.map(|(words, press)| {
                Button::new("turn-agent", words)
                    .size(ButtonSize::Small)
                    .on_press(move |window, cx| press(window, cx))
            }));
        let card = piece(self.hold, &look)
            .w(self.width)
            .pt(space::s12())
            .pb(space::s8())
            .child(name)
            .children(pages)
            .child(div().px(pad).pt(space::s12()).children(steps))
            .child(foot);
        close(card, self.hold, &look)
    }
}
