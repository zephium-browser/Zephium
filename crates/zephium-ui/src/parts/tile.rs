//! Kept pages as their pictures, and folders as the pages in them.

use std::rc::Rc;
use std::sync::Arc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, img, px, AnyElement, App, Div, ElementId, Hsla, InteractiveElement, IntoElement,
    ParentElement, Pixels, RenderImage, RenderOnce, Role, SharedString,
    StatefulInteractiveElement as _, Styled, StyledImage as _, Window,
};

use super::beside::Said;
use super::place::apart;
use super::{Handler, Held, Pointer, Touch, Typed as _};
use crate::material::{edge_layer, focus_ring, Lit as _, Reach, Relief};

use crate::tokens::{radius, size, space, text, ActiveLook as _, Depth, Look};

/// The least width of one.
fn least() -> Pixels {
    size::menu_choices()
}

fn gap() -> Pixels {
    space::s16()
}

/// How many stand beside each other, and how wide each is.
pub fn across(room: Pixels) -> (usize, Pixels) {
    let many = ((room + gap()) / (least() + gap())).floor().max(1.);
    (many as usize, (room - gap() * (many - 1.)) / many)
}

fn picture_height(wide: Pixels) -> Pixels {
    wide * 0.625
}

/// One line of tiles, each saying at most so many lines under its name.
pub fn line(wide: Pixels, said: usize) -> Div {
    let words = text::label().line + space::s2() + text::small().line * said as f32;
    let high = picture_height(wide) + space::s8() + words;
    div().flex().gap(gap()).h(high + space::s16() + space::s4())
}

/// The name of what the tiles under it have in common.
pub fn head(name: impl Into<SharedString>, look: &Look) -> Div {
    div()
        .flex()
        .items_center()
        .gap(space::s8())
        .px(space::s4())
        .pt(space::s16())
        .pb(space::s12())
        .step(text::title())
        .text_color(look.ink.primary)
        .child(name.into())
}

/// So far a tray reaches past the tiles in it.
fn reach() -> Pixels {
    space::s6()
}

/// How high the line is that says what a tray is of.
fn said_height() -> Pixels {
    size::row()
}

/// A tile that belongs to no tray, beside those that do.
pub fn beside_tray(tile: impl IntoElement) -> Div {
    div().pt(said_height() + space::s2()).child(tile)
}

/// Tiles that belong together, with the line that says why.
pub fn tray(
    said: impl IntoElement,
    tiles: Vec<AnyElement>,
    across: usize,
    wide: Pixels,
    look: &Look,
) -> Div {
    let across = across.min(tiles.len()).max(1);
    let room = wide * across as f32 + gap() * (across - 1) as f32;
    div()
        .relative()
        .flex_none()
        .w(room)
        .child(
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .left(-reach())
                .right(-reach())
                .rounded(radius::card() + reach())
                .bg(look.fill.quiet),
        )
        .child(
            div()
                .relative()
                .flex()
                .flex_col()
                .pt(space::s2())
                .pb(space::s8())
                .child(div().h(said_height()).child(said))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_x(gap())
                        .gap_y(space::s12())
                        .children(tiles),
                ),
        )
}

/// Trays and tiles in one line.
pub fn trays() -> Div {
    div().flex().items_start().gap(gap()).pb(space::s16())
}

/// In place of a tile: how many more there are.
pub fn more(
    id: impl Into<ElementId>,
    wide: Pixels,
    (name, marks): (impl Into<SharedString>, Vec<AnyElement>),
    ring: bool,
    look: &Look,
    press: impl Fn(&mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let name = name.into();
    let (round, hover) = (radius::card(), look.fill.quiet_hover);
    div()
        .id(id.into())
        .role(Role::Button)
        .aria_label(name.clone())
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .w(wide)
        .h(picture_height(wide))
        .rounded(round)
        .cursor_pointer()
        .step(text::label())
        .text_color(look.ink.secondary)
        .hover(move |el| el.bg(hover))
        .gap(space::s6())
        .children(marks)
        .child(name)
        .child(edge_layer(round, look.edge(Relief::Level, Reach::Panel)))
        .when(ring, |el| el.child(focus_ring(round, look)))
        .on_click(move |_, window, cx| press(window, cx))
}

/// What stands on a tile.
pub struct Shown {
    pub picture: Option<Arc<RenderImage>>,
    /// Its site's icon, for as long as there is no picture.
    pub icon: Option<Arc<RenderImage>>,
    pub name: SharedString,
}

#[derive(IntoElement)]
pub struct Tile {
    id: ElementId,
    wide: Pixels,
    shown: Shown,
    name: SharedString,
    under: Said,
    /// In place of a picture.
    face: Option<AnyElement>,
    /// The site it is of, before its name.
    mark: Option<AnyElement>,
    ink: Option<Hsla>,
    editor: Option<AnyElement>,
    actions: Vec<AnyElement>,
    cursor: bool,
    ring: bool,
    fresh: bool,
    press: Option<Handler>,
}

impl Tile {
    pub fn new(
        id: impl Into<ElementId>,
        wide: Pixels,
        shown: Shown,
        name: impl Into<SharedString>,
        under: impl Into<Said>,
    ) -> Self {
        Self {
            id: id.into(),
            wide,
            shown,
            name: name.into(),
            under: under.into().lines(2),
            face: None,
            mark: None,
            ink: None,
            editor: None,
            actions: Vec::new(),
            cursor: false,
            ring: false,
            fresh: false,
            press: None,
        }
    }
    pub fn mark(mut self, mark: impl IntoElement) -> Self {
        self.mark = Some(mark.into_any_element());
        self
    }
    /// What stands for it as long as there is no picture.
    pub fn face(mut self, face: impl IntoElement) -> Self {
        self.face = Some(face.into_any_element());
        self
    }
    /// The colour of what is said under its name.
    pub fn ink(mut self, ink: Hsla) -> Self {
        self.ink = Some(ink);
        self
    }
    /// What its name is written in, while it is changed.
    pub fn editor(mut self, editor: impl IntoElement) -> Self {
        self.editor = Some(editor.into_any_element());
        self
    }
    pub fn action(mut self, action: impl IntoElement) -> Self {
        self.actions.push(action.into_any_element());
        self
    }
    /// Nobody has looked at it yet.
    pub fn fresh(mut self, fresh: bool) -> Self {
        self.fresh = fresh;
        self
    }
    pub fn cursor(mut self, cursor: bool, ring: bool) -> Self {
        self.cursor = cursor;
        self.ring = ring;
        self
    }
    pub fn on_press(mut self, press: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.press = Some(Rc::new(press));
        self
    }
}

/// A picture that fills its place, from its top.
fn fill(picture: Arc<RenderImage>, round: Pixels) -> impl IntoElement {
    img(picture)
        .size_full()
        .object_fit(gpui::ObjectFit::Cover)
        .rounded(round)
}

/// So many hues are told apart.
const HUES: usize = 12;

/// The colours of a site's icon, what there is most of first.
pub fn colours(icon: &RenderImage) -> Vec<Hsla> {
    let mut hues = [([0u32; 3], 0u32); HUES];
    // Its pixels are blue, green, red and how much is seen.
    let pixels = icon.as_bytes(0).unwrap_or_default().as_chunks::<4>().0;
    for &[b, g, r, seen] in pixels.iter().step_by(3) {
        if seen < 200 || r.max(g).max(b) - r.min(g).min(b) < 60 {
            continue;
        }
        let hue = crate::tokens::met([r, g, b]).h;
        let (sum, all) = &mut hues[(hue * HUES as f32).round() as usize % HUES];
        for (sum, part) in sum.iter_mut().zip([r, g, b]) {
            *sum += u32::from(part);
        }
        *all += 1;
    }
    hues.sort_by_key(|(_, all)| std::cmp::Reverse(*all));
    let some = hues.into_iter().filter(|(_, all)| *all > 12);
    some.map(|(sum, all)| crate::tokens::met(sum.map(|part| (part / all) as u8)))
        .collect()
}

/// What stands for a page as long as there is no picture of it: its site's
/// icon on the icon's own colour, in the middle of all but what is `under`.
pub fn stand_in(
    icon: Option<Arc<RenderImage>>,
    name: &str,
    (round, under): (Pixels, Pixels),
    look: &Look,
) -> AnyElement {
    div()
        .size_full()
        .pb(under)
        .flex()
        .items_center()
        .justify_center()
        .rounded(round)
        .when_some(
            icon.as_deref()
                .map(colours)
                .and_then(|all| all.first().copied()),
            |el, ink| el.bg(ink.opacity(0.14)),
        )
        .child(match icon {
            Some(icon) => img(icon)
                .size(size::control_m())
                .rounded(radius::row())
                .into_any_element(),
            None => div()
                .step(text::heading())
                .text_color(look.ink.tertiary)
                .child(super::marks::first_letter(name))
                .into_any_element(),
        })
        .into_any_element()
}

impl RenderOnce for Tile {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let touch = Touch::new(&self.id, Held::default(), window, cx).part();
        let warm = touch.warm(window, cx);
        let here = touch.pointer(cx) != Pointer::Away || self.cursor;
        let round = radius::card();
        let level = look.edge(Relief::Level, Reach::Panel);
        let lit = level.gain(look.edge.hover_gain);
        let edge = if self.cursor {
            lit
        } else {
            warm.edge(level, lit, lit)
        };
        let shown = match (self.shown.picture, self.face) {
            (Some(picture), _) => fill(picture, round).into_any_element(),
            (None, Some(face)) => face,
            (None, None) => stand_in(self.shown.icon, &self.shown.name, (round, px(0.)), &look),
        };
        let name = match self.editor {
            Some(editor) => div().flex_1().min_w_0().child(editor),
            None => div().flex_1().min_w_0().one_line().child(self.name.clone()),
        };
        let el = div()
            .id(self.id)
            .role(Role::ListItem)
            .aria_label(self.name)
            .aria_selected(self.cursor)
            .flex()
            .flex_col()
            .flex_none()
            .w(self.wide)
            .child(
                div()
                    .relative()
                    .flex_none()
                    .w_full()
                    .h(picture_height(self.wide))
                    .rounded(round)
                    .bg(look.fill.quiet)
                    .child(shown)
                    .child(edge_layer(round, edge))
                    .when(self.ring, |el| el.child(focus_ring(round, &look)))
                    .when(here && !self.actions.is_empty(), |el| {
                        el.child(
                            // What is lit places itself, so its place is around it.
                            div().absolute().top(space::s6()).right(space::s6()).child(
                                apart(div())
                                    .flex()
                                    .gap(space::s2())
                                    .p(space::s2())
                                    .bg(look.tone.overlay)
                                    .shadow(look.shadow(Depth::Control))
                                    .lit(
                                        radius::groove(),
                                        look.edge(Relief::Raised, Reach::Control),
                                    )
                                    .children(self.actions),
                            ),
                        )
                    }),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(space::s6())
                    .pt(space::s8())
                    .px(space::s4())
                    .step(text::label())
                    .text_color(look.ink.primary)
                    .children(self.mark)
                    .when(self.fresh, |el| el.child(super::Dot(super::Tone::Good)))
                    .child(name),
            )
            .child(div().px(space::s4()).pt(space::s2()).child(match self.ink {
                Some(ink) => self.under.ink(ink).draw(&look),
                None => self.under.draw(&look),
            }));
        touch.wire(el, self.press)
    }
}
