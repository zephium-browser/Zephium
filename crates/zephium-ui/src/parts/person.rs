//! Whose something is: a person or a profile, by picture, sign or first
//! letter, and the choice of one.

use std::rc::Rc;
use std::sync::Arc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, img, App, ElementId, Hsla, InteractiveElement, IntoElement, ParentElement, Pixels,
    RenderImage, RenderOnce, Role, SharedString, StatefulInteractiveElement as _, Styled, Window,
};

use super::marks::first_letter;
use super::{Changed, Held, Touch, Typed};
use crate::material::{focus_ring, Edge, Lit};
use crate::sign::{Glyph, Sign};
use crate::tokens::{line, radius, size, space, text, ActiveLook, Look, People};

/// What a person is known by.
#[derive(Clone, Default)]
pub enum Face {
    /// The first letter of the name, with nothing chosen.
    #[default]
    Letter,
    /// The same on one of the people's colours.
    Coloured(u8),
    /// A sign on one of them.
    Sign(Sign, u8),
    Picture(Arc<RenderImage>),
    Agent,
    /// Nobody: the window keeps nothing.
    Private,
}

impl Face {
    /// The signs a person can choose, in the order they are kept in.
    pub const SIGNS: [(Sign, &'static str); 16] = [
        (Sign::Case, "Work"),
        (Sign::Home, "Home"),
        (Sign::Heart, "Heart"),
        (Sign::Leaf, "Leaf"),
        (Sign::Code, "Code"),
        (Sign::Palette, "Palette"),
        (Sign::Music, "Music"),
        (Sign::Camera, "Camera"),
        (Sign::Book, "Book"),
        (Sign::Study, "Study"),
        (Sign::Cup, "Cup"),
        (Sign::Game, "Game"),
        (Sign::Trip, "Travel"),
        (Sign::Rocket, "Rocket"),
        (Sign::Moon, "Moon"),
        (Sign::Company, "Company"),
    ];

    /// The sign kept as `n`, on the colour `colour`.
    pub fn sign(n: u8, colour: u8) -> Self {
        Self::Sign(Self::SIGNS[usize::from(n) % Self::SIGNS.len()].0, colour)
    }

    fn inks(&self, look: &Look) -> (Hsla, Hsla) {
        match self {
            Self::Letter => (look.fill.quiet_on, look.ink.primary),
            Self::Coloured(n) | Self::Sign(_, n) => (People::of(*n), People::on()),
            Self::Picture(_) => (look.fill.quiet_on, look.ink.primary),
            Self::Agent | Self::Private => (look.ink.primary, look.ink.on_ink),
        }
    }
}

/// A person, by picture, sign or first letter.
#[derive(Clone, IntoElement)]
pub struct Avatar {
    name: SharedString,
    face: Face,
    size: Pixels,
}

impl Avatar {
    pub fn new(name: impl Into<SharedString>) -> Self {
        Self {
            name: name.into(),
            face: Face::Letter,
            size: size::control_s(),
        }
    }
    pub fn face(mut self, face: Face) -> Self {
        self.face = face;
        self
    }
    pub fn size(mut self, size: Pixels) -> Self {
        self.size = size;
        self
    }
}

impl RenderOnce for Avatar {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let (ground, ink) = self.face.inks(&look);
        let large = self.size > size::control_l();
        let step = if large {
            text::heading()
        } else {
            text::caption()
        };
        let glyph = |sign| {
            Glyph::new(sign)
                .size(if large {
                    size::icon_l() * 1.4
                } else {
                    self.size * 0.58
                })
                .color(ink)
        };
        let el = div()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(self.size)
            .rounded(self.size / 2.)
            .overflow_hidden()
            .bg(ground)
            .step(step)
            .text_color(ink);
        match self.face {
            Face::Letter | Face::Coloured(_) => el.child(first_letter(&self.name)),
            Face::Sign(sign, _) => el.child(glyph(sign)),
            Face::Agent => el.child(glyph(Sign::Agent)),
            Face::Private => el.child(glyph(Sign::Private)),
            Face::Picture(picture) => {
                el.child(img(picture).size(self.size).rounded(self.size / 2.))
            }
        }
    }
}

/// The colours and signs a face is made of, the chosen ones ringed.
#[derive(IntoElement)]
pub struct FaceChoice {
    id: ElementId,
    /// The letter's own place stands first among the signs.
    letter: SharedString,
    colour: Option<u8>,
    /// None while a picture is used; the letter is `Some(None)`.
    sign: Option<Option<u8>>,
    on_colour: Changed<u8>,
    on_sign: Changed<Option<u8>>,
}

impl FaceChoice {
    pub fn new(
        id: impl Into<ElementId>,
        name: &str,
        colour: Option<u8>,
        sign: Option<Option<u8>>,
        on_colour: impl Fn(u8, &mut Window, &mut App) + 'static,
        on_sign: impl Fn(Option<u8>, &mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            id: id.into(),
            letter: first_letter(name).into(),
            colour,
            sign,
            on_colour: Rc::new(on_colour),
            on_sign: Rc::new(on_sign),
        }
    }

    /// How wide the signs stand, nine beside each other.
    pub fn width() -> Pixels {
        size::control_m() * 9. + space::s2() * 8.
    }
}

const COLOURS: [&str; People::COUNT as usize] = [
    "Graphite", "Blue", "Slate", "Heather", "Rose", "Brick", "Clay", "Amber", "Fern", "Teal",
];

impl RenderOnce for FaceChoice {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let (dot, around) = (size::badge(), size::control_s() + space::s2());
        let colours: Vec<_> = (0..People::COUNT)
            .map(|n| {
                let id = ElementId::from((self.id.clone(), format!("colour-{n}")));
                let touch = Touch::new(&id, Held::default(), window, cx);
                let warm = touch.warm(window, cx);
                let chosen = self.colour == Some(n);
                let ring = if chosen {
                    look.ink.primary.opacity(0.75)
                } else {
                    look.ink.primary.opacity(0.22 * warm.heat)
                };
                let pick = self.on_colour.clone();
                let el = div()
                    .id(id)
                    .role(Role::RadioButton)
                    .aria_label(COLOURS[usize::from(n)])
                    .aria_selected(chosen)
                    .relative()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .size(around)
                    .lit(around / 2., Edge::closed(ring, line::focus()))
                    .child(div().size(dot).rounded(dot / 2.).bg(People::of(n)))
                    .when(touch.shows_focus(window), |el| {
                        el.child(focus_ring(around / 2., &look))
                    });
                touch.wire(el, Some(Rc::new(move |window, cx| pick(n, window, cx))))
            })
            .collect();
        let signs = std::iter::once(None).chain((0..Face::SIGNS.len() as u8).map(Some));
        let signs: Vec<_> = signs
            .map(|sign| {
                let key = sign.map_or("letter".to_owned(), |n| format!("sign-{n}"));
                let id = ElementId::from((self.id.clone(), key));
                let touch = Touch::new(&id, Held::default(), window, cx);
                let warm = touch.warm(window, cx);
                let chosen = self.sign == Some(sign);
                let ground = if chosen {
                    look.fill.quiet_on
                } else {
                    warm.tone(
                        gpui::transparent_black(),
                        look.fill.quiet,
                        look.fill.quiet_pressed,
                    )
                };
                let ink = if chosen {
                    look.ink.primary
                } else {
                    look.ink.secondary
                };
                let pick = self.on_sign.clone();
                let name = sign.map_or("First letter", |n| Face::SIGNS[usize::from(n)].1);
                let el = div()
                    .id(id)
                    .role(Role::RadioButton)
                    .aria_label(name)
                    .aria_selected(chosen)
                    .relative()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .size(size::control_m())
                    .rounded(radius::row())
                    .bg(ground)
                    .step(text::label())
                    .text_color(ink)
                    .map(|el| match sign {
                        Some(n) => {
                            let (sign, _) = Face::SIGNS[usize::from(n)];
                            el.child(Glyph::new(sign).size(size::icon_m()).color(ink))
                        }
                        None => el.child(self.letter.clone()),
                    })
                    .when(touch.shows_focus(window), |el| {
                        el.child(focus_ring(radius::row(), &look))
                    });
                touch.wire(el, Some(Rc::new(move |window, cx| pick(sign, window, cx))))
            })
            .collect();
        div()
            .id(self.id)
            .role(Role::RadioGroup)
            .aria_label("Picture")
            .flex()
            .flex_col()
            .gap(space::s12())
            .w(Self::width())
            .child(div().flex().justify_between().children(colours))
            .child(div().flex().flex_wrap().gap(space::s2()).children(signs))
    }
}
