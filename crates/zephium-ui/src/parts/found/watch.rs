//! Something to watch: its still first, and under it what it is. The place of
//! the still is there before the still is, so nothing moves when it comes.

use std::sync::Arc;

use gpui::prelude::FluentBuilder as _;
use gpui::{div, App, IntoElement, ParentElement, RenderImage, RenderOnce, SharedString, Styled};
use gpui::{Div, Window};

use super::sheet::{ground, PAD};
use super::{fit, fit_line, high, lines, say, site_mark, Pane, Scale, Shelf, Still};
use crate::material::{Lit as _, Reach, Relief};
use crate::parts::Typed as _;
use crate::sign::{Glyph, Sign};
use crate::tokens::{opacity, radius, size, space, text, ActiveLook, Depth, Look};

/// Over and under it, inside its ground.
const ROOM: f32 = 8.;
/// From the still to the title, and from the title to who made it.
const UNDER: f32 = 10.;
const BETWEEN: f32 = 2.;
/// How long it is stands this far in from the corner of the still.
const IN: f32 = 6.;
/// The mark of the site, where there is no still.
const MARK: f32 = 32.;
const PLAY: f32 = 44.;

/// A still with its length, its title, and who made it since when.
#[derive(Clone, IntoElement)]
pub struct ClipCard {
    pub title: SharedString,
    /// Whose it is and since when, as far as there is room.
    pub by: Vec<SharedString>,
    /// How long it is, small on the still.
    pub length: SharedString,
    pub picture: Still,
    /// The mark of where it is shown, and its name.
    pub icon: Option<Arc<RenderImage>>,
    pub site: SharedString,
    /// How wide its still is.
    pub wide: f32,
    pub shelf: Shelf,
    pub scale: Scale,
}

impl ClipCard {
    /// How far in from the upper right of its place a button stands to be on
    /// the still, clear of its corner.
    pub const BUTTONS: (f32, f32) = (ROOM + IN, PAD + IN);

    /// A film's own shape.
    pub fn still_high(wide: f32) -> f32 {
        (wide * 9. / 16.).round()
    }

    fn title(&self, wide: f32, cx: &App) -> SharedString {
        fit(&self.title, text::label(), wide, 2, cx)
    }

    /// With its room above and below, for a still this wide. It does not ask
    /// whether the still is there.
    pub fn height(&self, wide: f32, cx: &App) -> f32 {
        let title = lines(&self.title(wide, cx), text::label(), wide, 2, cx);
        let words = high(text::label(), title) + BETWEEN + high(text::small(), 1);
        2. * ROOM + Self::still_high(wide) + UNDER + words
    }

    fn still(&mut self, look: &Look) -> Div {
        let s = self.scale;
        let corner = s.of(radius::card());
        let picture = std::mem::take(&mut self.picture);
        div()
            .relative()
            .flex_none()
            .w(s.at(self.wide))
            .h(s.at(Self::still_high(self.wide)))
            .rounded(corner)
            .overflow_hidden()
            .map(|el| {
                if picture.is_none() {
                    let mark = site_mark(self.icon.take(), &self.site, MARK, look, s);
                    let middle = div().size_full().flex().items_center().justify_center();
                    el.bg(look.fill.quiet).child(middle.child(mark))
                } else {
                    el.child(Pane {
                        still: picture,
                        corner: radius::card(),
                        scale: s,
                    })
                }
            })
            .when(!self.length.is_empty(), |el| {
                el.child(length(self.length.clone(), s))
            })
            .when(self.shelf.over || self.shelf.focused, |el| {
                let middle = div().absolute().top_0().left_0().size_full();
                el.child(
                    middle
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(play_mark(look, s)),
                )
            })
    }
}

/// How long it is, on the lower right of the still in both looks.
fn length(words: SharedString, s: Scale) -> Div {
    let tag = div()
        .px(s.of(space::s6()))
        .rounded(s.of(radius::mark()))
        .bg(gpui::black().opacity(opacity::on_picture()));
    div()
        .absolute()
        .right(s.at(IN))
        .bottom(s.at(IN))
        .child(tag.child(say(words, text::caption(), 1, gpui::white(), s).figures()))
}

/// What says that a still begins to move when it is pressed.
pub(super) fn play_mark(look: &Look, s: Scale) -> impl IntoElement {
    div()
        .size(s.at(PLAY))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .rounded_full()
        .bg(look.tone.raised)
        .shadow(look.shadow(Depth::Card))
        .child(
            Glyph::new(Sign::Play)
                .size(s.of(size::icon_l()))
                .color(look.ink.primary),
        )
        .lit(s.at(PLAY / 2.), look.edge(Relief::Raised, Reach::Control))
}

impl RenderOnce for ClipCard {
    fn render(mut self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let title = self.title(self.wide, cx);
        let by: Vec<&str> = self.by.iter().map(AsRef::as_ref).collect();
        let by = fit_line(&by, text::small(), self.wide, cx);
        let still = self.still(&look);
        ground(self.shelf, &look, s)
            .flex()
            .flex_col()
            .px(s.at(PAD))
            .py(s.at(ROOM))
            .child(still)
            .child(say(title, text::label(), 2, look.ink.primary, s).mt(s.at(UNDER)))
            .child(say(by, text::small(), 1, look.ink.tertiary, s).mt(s.at(BETWEEN)))
    }
}
