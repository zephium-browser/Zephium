//! Icons by what they mean, at one drawn weight.
//!
//! This file is the only place that knows the icon set. To change the set,
//! change [`GRID`], [`STROKE`] and the table below them.

use std::borrow::Cow;

use gpui::{
    point, size as area, svg, App, AssetSource, Bounds, Hsla, IntoElement, Pixels, RenderOnce,
    SharedString, Styled, TransformationMatrix, Window,
};

use crate::tokens::{line, size, ActiveLook};

/// The side of the square every icon is drawn on.
const GRID: f32 = 24.;
/// The line of an icon, as its file writes it.
const STROKE: &str = "stroke-width=\"2\"";

macro_rules! signs {
    ($($sign:ident => $file:literal $(, filled $filled:literal)?);* $(;)?) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Sign { $($sign),* }
        impl Sign {
            pub const ALL: &[Self] = &[$(Self::$sign),*];
            /// The drawing's name, and that of its filled form if it has one.
            fn files(self) -> (&'static str, Option<&'static str>) {
                match self { $(Self::$sign => ($file, None$(.or(Some($filled)))?)),* }
            }
        }
        fn drawing(name: &str) -> Option<&'static str> {
            match name {
                $(
                    $file => Some(include_str!(concat!("../../assets/", $file, ".svg"))),
                    $($filled => Some(include_str!(concat!("../../assets/", $filled, ".svg"))),)?
                )*
                _ => None,
            }
        }
    };
}

// `signs/` is our own drawing, `lucide/` the set. A place you can be in also
// has a filled form, worn while you are there.
signs! {
    Add => "lucide/plus";
    Agent => "signs/agent", filled "signs/agent-filled";
    Answer => "lucide/file-check", filled "signs/file-check-filled";
    Beside => "lucide/columns-2";
    Canvas => "signs/canvas", filled "signs/canvas-filled";
    Close => "lucide/x";
    Comment => "lucide/message-square";
    Delete => "lucide/trash-2";
    Down => "lucide/chevron-down";
    Film => "lucide/clapperboard", filled "signs/clapperboard-filled";
    Folder => "lucide/folder", filled "signs/folder-filled";
    Headphones => "lucide/headphones", filled "signs/headphones-filled";
    KeyBack => "lucide/delete";
    KeyCommand => "lucide/command";
    KeyControl => "lucide/chevron-up";
    KeyOption => "lucide/option";
    KeyReturn => "lucide/corner-down-left";
    KeyShift => "lucide/arrow-big-up";
    Minus => "lucide/minus";
    More => "lucide/ellipsis";
    NeedsYou => "lucide/bell", filled "signs/bell-filled";
    Next => "lucide/chevron-right";
    Note => "lucide/sticky-note", filled "signs/sticky-note-filled";
    Open => "lucide/maximize-2";
    Pdf => "lucide/file-text";
    Search => "lucide/search";
    Send => "lucide/arrow-up";
    Settings => "lucide/settings", filled "signs/settings-filled";
    Share => "lucide/share-2";
    Shopping => "lucide/shopping-bag";
    Sidebar => "lucide/panel-left";
    Speak => "lucide/mic";
    Task => "lucide/list-todo", filled "signs/list-todo-filled";
    Tick => "lucide/check";
    Today => "signs/today", filled "signs/today-filled";
    Trip => "lucide/plane", filled "signs/plane-filled";
    Unfold => "lucide/chevrons-up-down";
    Workspace => "signs/workspace", filled "signs/workspace-filled";
    Wrong => "lucide/circle-alert";
}

impl Sign {
    /// The sign on a key's cap, for keys that carry no letter.
    pub fn key(symbol: char) -> Option<Self> {
        Some(match symbol {
            '⌘' => Self::KeyCommand,
            '⌥' => Self::KeyOption,
            '⌃' => Self::KeyControl,
            '⇧' => Self::KeyShift,
            '↩' => Self::KeyReturn,
            '⌫' => Self::KeyBack,
            _ => return None,
        })
    }

    /// Signs that leave most of their square empty are drawn larger, so all
    /// look one size.
    fn optical(self) -> f32 {
        match self {
            Self::Add | Self::Close | Self::Minus => 1.18,
            Self::More | Self::Tick | Self::Send => 1.1,
            // Drawn wider than the rest of the set.
            Self::Folder | Self::Comment => 0.94,
            _ => 1.,
        }
    }

    pub fn has_filled(self) -> bool {
        self.files().1.is_some()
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
            self.path(drawn, false),
            None,
            TransformationMatrix::default(),
            ink,
            cx,
        );
    }

    fn path(self, size: Pixels, filled: bool) -> SharedString {
        let stroke = line::ICON * GRID / f32::from(size);
        let (outline, solid) = self.files();
        let file = solid.filter(|_| filled).unwrap_or(outline);
        format!("drawn/{file}@{stroke:.2}.svg").into()
    }
}

/// An icon at the weight of the words beside it, whatever its size.
#[derive(IntoElement)]
pub struct Glyph {
    sign: Sign,
    size: Pixels,
    color: Option<Hsla>,
    filled: bool,
}

impl Glyph {
    pub fn new(sign: Sign) -> Self {
        Self {
            sign,
            size: size::ICON_M,
            color: None,
            filled: false,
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
    /// The filled form, for the place you are in.
    pub fn filled(mut self, filled: bool) -> Self {
        self.filled = filled;
        self
    }
}

impl RenderOnce for Glyph {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let drawn = self.size * self.sign.optical();
        svg()
            .path(self.sign.path(drawn, self.filled))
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
            let drawn = drawing.replace(STROKE, &format!("stroke-width=\"{stroke}\""));
            Cow::Owned(drawn.into_bytes())
        }))
    }

    fn list(&self, path: &str) -> gpui::Result<Vec<SharedString>> {
        zephium_ui::Assets.list(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_drawing_has_a_line_to_set() {
        for sign in Sign::ALL {
            let (outline, filled) = sign.files();
            for file in [Some(outline), filled].into_iter().flatten() {
                assert!(drawing(file).is_some_and(|d| d.contains(STROKE)), "{file}");
            }
        }
    }
}
