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
                $($file => Some(include_str!(concat!("../../assets/solar/", $file, ".svg"))),)*
                _ => None,
            }
        }
    };
}

signs! {
    Add => "add",
    Agent => "cursor",
    Answer => "document-text",
    Backspace => "backspace",
    Canvas => "widget-5",
    Close => "close",
    Comment => "chat-round-line",
    Delete => "trash-bin-minimalistic-2",
    Down => "alt-arrow-down",
    Film => "clapperboard-play",
    Folder => "folder-2",
    Headphones => "headphones-round",
    Minus => "minus",
    More => "more",
    NeedsYou => "bell",
    Next => "alt-arrow-right",
    Note => "sticker-square",
    Open => "maximize",
    Pdf => "file-text",
    Return => "return",
    Search => "search",
    Send => "arrow-up",
    Settings => "settings",
    Share => "share",
    Shopping => "bag-4",
    Sidebar => "panel-left",
    Speak => "speak",
    Split => "columns-2",
    Task => "checklist-minimalistic",
    Tick => "check",
    Today => "sun-2",
    Trip => "airplane",
    Unfold => "chevrons-up-down",
    Wrong => "danger-circle",
}

impl Sign {
    /// The drawing of a key whose own letter is too small or missing in most
    /// typefaces.
    pub fn of_key(key: &str) -> Option<Self> {
        match key {
            "↩" => Some(Self::Return),
            "⌫" => Some(Self::Backspace),
            _ => None,
        }
    }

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
