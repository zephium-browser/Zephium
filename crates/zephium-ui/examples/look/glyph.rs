//! Icons by what they mean, at one drawn weight.
//!
//! This file is the only place that knows the icon set. To change the set,
//! change [`SET`] and the table below it.

use std::borrow::Cow;

use gpui::{
    point, size as area, svg, App, AssetSource, Bounds, Hsla, IntoElement, Pixels, RenderOnce,
    SharedString, Styled, TransformationMatrix, Window,
};

use crate::tokens::{line, size, ActiveLook};

/// How the set in use is drawn.
struct Set {
    /// The side of the square its icons are drawn on.
    grid: f32,
    /// Its line, as its files write it.
    stroke: &'static str,
}

const SET: Set = Set {
    grid: 24.,
    stroke: "stroke-width=\"1.5\"",
};

macro_rules! signs {
    ($($sign:ident => $file:literal),* $(,)?) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Sign { $($sign),* }
        impl Sign {
            fn name(self) -> &'static str { match self { $(Self::$sign => $file),* } }
        }
        fn drawing(name: &str) -> Option<&'static str> {
            match name {
                $($file => Some(include_str!(concat!("../../assets/icons/", $file, ".svg"))),)*
                _ => None,
            }
        }
    };
}

signs! {
    Add => "plus-sign",
    Agent => "cards-01",
    Answer => "task-done-01",
    Canvas => "dashboard-square-01",
    Close => "cancel-01",
    Comment => "comment-01",
    Delete => "delete-02",
    Down => "arrow-down-01",
    Film => "film-01",
    Folder => "folder-01",
    Headphones => "headphones",
    Minus => "minus-sign",
    More => "more-horizontal",
    NeedsYou => "notification-01",
    Next => "arrow-right-01",
    Note => "note-01",
    Open => "maximize-01",
    Pdf => "pdf-01",
    Search => "search-01",
    Send => "arrow-up-02",
    Settings => "settings-01",
    Share => "share-08",
    Shopping => "shopping-bag-01",
    Sidebar => "sidebar-left",
    Speak => "mic-01",
    Split => "split",
    Task => "task-01",
    Tick => "tick-02",
    Today => "sun-03",
    Trip => "airplane-01",
    Unfold => "unfold-more",
    Wrong => "alert-circle",
}

impl Sign {
    /// Signs that leave most of their square empty are drawn larger, so they
    /// stand as tall as their neighbours.
    fn optical(self) -> f32 {
        match self {
            Self::Add | Self::Close | Self::Minus => 1.18,
            Self::More | Self::Tick | Self::Send => 1.1,
            _ => 1.,
        }
    }

    /// Paints the sign straight onto the window, its left side at `x`.
    pub fn paint(
        self,
        x: Pixels,
        middle: Pixels,
        size: Pixels,
        ink: Hsla,
        window: &mut Window,
        cx: &App,
    ) {
        let drawn = size * self.optical();
        let place = Bounds::new(
            point(x + (size - drawn) / 2., middle - drawn / 2.),
            area(drawn, drawn),
        );
        // A drawing that can't be read leaves its place empty.
        let _ = window.paint_svg(
            place,
            self.path(drawn),
            None,
            TransformationMatrix::default(),
            ink,
            cx,
        );
    }

    fn path(self, size: Pixels) -> SharedString {
        let stroke = line::icon() * SET.grid / f32::from(size);
        format!("drawn/{}@{stroke:.2}.svg", self.name()).into()
    }
}

/// An icon at the weight of the words beside it, whatever its size.
#[derive(IntoElement)]
pub struct Glyph {
    sign: Sign,
    size: Pixels,
    color: Option<Hsla>,
}

impl Glyph {
    pub fn new(sign: Sign) -> Self {
        Self {
            sign,
            size: size::icon_m(),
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

impl RenderOnce for Glyph {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let drawn = self.size * self.sign.optical();
        svg()
            .path(self.sign.path(drawn))
            .size(drawn)
            .m((self.size - drawn) / 2.)
            .flex_none()
            .text_color(self.color.unwrap_or(cx.look().ink.secondary))
    }
}

/// Serves icons redrawn at a given stroke, and everything the crate serves.
pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
        let Some((name, stroke)) = path
            .strip_prefix("drawn/")
            .and_then(|rest| rest.strip_suffix(".svg"))
            .and_then(|rest| rest.split_once('@'))
        else {
            return zephium_ui::Assets.load(path);
        };
        Ok(drawing(name).map(|drawing| {
            let drawn = drawing.replace(SET.stroke, &format!("stroke-width=\"{stroke}\""));
            Cow::Owned(drawn.into_bytes())
        }))
    }

    fn list(&self, path: &str) -> gpui::Result<Vec<SharedString>> {
        zephium_ui::Assets.list(path)
    }
}
