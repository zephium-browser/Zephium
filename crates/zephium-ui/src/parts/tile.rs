//! Kept pages as their pictures, and folders as the pages in them.

use std::rc::Rc;
use std::sync::Arc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, img, px, AnyElement, App, Div, ElementId, Hsla, InteractiveElement, IntoElement,
    ParentElement, Pixels, RenderImage, RenderOnce, Role, SharedString,
    StatefulInteractiveElement as _, Styled, StyledImage as _, Window,
};

use super::place::apart;
use super::{Handler, Held, Pointer, Touch, Typed as _};
use crate::material::{edge_layer, focus_ring, Lit as _, Reach, Relief};
use crate::sign::{Glyph, Sign};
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

/// The height of a line of them, with the room under it.
pub fn line_height(wide: Pixels) -> Pixels {
    picture_height(wide) + space::s8() + text::label().line + text::small().line + space::s24()
}

/// One line of tiles.
pub fn line(wide: Pixels) -> Div {
    div().flex().gap(gap()).h(line_height(wide))
}

/// What stands on a tile.
pub enum Shown {
    Page {
        picture: Option<Arc<RenderImage>>,
        /// Its site's icon, for as long as there is no picture.
        icon: Option<Arc<RenderImage>>,
        name: SharedString,
    },
    Folder(Vec<Option<Arc<RenderImage>>>),
}

#[derive(IntoElement)]
pub struct Tile {
    id: ElementId,
    wide: Pixels,
    shown: Shown,
    name: SharedString,
    under: SharedString,
    editor: Option<AnyElement>,
    actions: Vec<AnyElement>,
    cursor: bool,
    ring: bool,
    press: Option<Handler>,
}

impl Tile {
    pub fn new(
        id: impl Into<ElementId>,
        wide: Pixels,
        shown: Shown,
        name: impl Into<SharedString>,
        under: impl Into<SharedString>,
    ) -> Self {
        Self {
            id: id.into(),
            wide,
            shown,
            name: name.into(),
            under: under.into(),
            editor: None,
            actions: Vec::new(),
            cursor: false,
            ring: false,
            press: None,
        }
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

/// The colour of a site's icon, where it has one.
fn colour(icon: &RenderImage) -> Option<Hsla> {
    let (mut sum, mut all) = ([0u32; 3], 0);
    // Its pixels are blue, green, red and how much is seen.
    for pixel in icon.as_bytes(0)?.as_chunks::<4>().0.iter().step_by(3) {
        let [b, g, r, seen] = [pixel[0], pixel[1], pixel[2], pixel[3]].map(u32::from);
        let strong = r.max(g).max(b) - r.min(g).min(b);
        if seen > 200 && strong > 60 {
            sum = [sum[0] + r, sum[1] + g, sum[2] + b];
            all += 1;
        }
    }
    (all > 12).then(|| crate::tokens::met(sum.map(|part| (part / all) as u8)))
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
        .when_some(icon.as_deref().and_then(colour), |el, ink| {
            el.bg(ink.opacity(0.14))
        })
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
        let folder = matches!(self.shown, Shown::Folder(_));
        let middle = || div().size_full().flex().items_center().justify_center();
        let shown = match self.shown {
            Shown::Page {
                picture: Some(picture),
                ..
            } => fill(picture, round).into_any_element(),
            Shown::Page { icon, name, .. } => stand_in(icon, &name, (round, px(0.)), &look),
            Shown::Folder(inside) if inside.is_empty() => middle()
                .child(
                    Glyph::new(Sign::Folder)
                        .size(size::icon_l())
                        .color(look.ink.tertiary),
                )
                .into_any_element(),
            Shown::Folder(inside) => {
                let mut inside = inside.into_iter();
                let mut place = || {
                    let picture = inside.next();
                    div()
                        .flex_1()
                        .h_full()
                        .min_w_0()
                        .rounded(radius::row())
                        .when(picture.is_some(), |el| el.bg(look.fill.quiet))
                        .relative()
                        .children(picture.flatten().map(|p| {
                            // Its own height never stretches the line.
                            let seen = div().absolute().inset_0();
                            seen.child(fill(p, radius::row()))
                        }))
                };
                let lines = [(); 2].map(|()| {
                    let line = div().flex().flex_1().min_h_0().gap(space::s6());
                    line.child(place()).child(place())
                });
                let pad = space::s8();
                div()
                    .size_full()
                    .flex()
                    .flex_col()
                    .gap(space::s6())
                    .p(pad)
                    .children(lines)
                    .into_any_element()
            }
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
                    .when(folder, |el| {
                        el.child(
                            Glyph::new(Sign::Folder)
                                .size(size::icon_s())
                                .color(look.ink.secondary),
                        )
                    })
                    .child(name),
            )
            .child(
                div()
                    .px(space::s4())
                    .one_line()
                    .step(text::small())
                    .text_color(look.ink.tertiary)
                    .child(self.under),
            );
        touch.wire(el, self.press)
    }
}
