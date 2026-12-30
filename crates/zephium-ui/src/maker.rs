//! The companies whose models answer, by their own marks.
//!
//! A mark is a stack of one-ink drawings, so it is sharp at any size; those
//! without a colour of their own take the ink around them.

use std::borrow::Cow;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, svg, App, Hsla, IntoElement, ParentElement, Pixels, RenderOnce, SharedString, Styled,
    Window,
};

use crate::sign::{Glyph, Sign};
use crate::tokens::{size, ActiveLook, Makers};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Maker {
    Zephium,
    Anthropic,
    OpenAi,
    Google,
    XAi,
    Mistral,
    DeepSeek,
    Groq,
    Cerebras,
    OpenRouter,
    /// A server the person connected.
    Own,
    /// Another program, by the first letter of its name.
    Letter(char),
}

/// A layer: its ink, or the ink around it.
type Layer = Option<fn(&Makers) -> Hsla>;

macro_rules! drawings {
    ($($file:literal),* $(,)?) => {
        fn drawing(name: &str) -> Option<&'static str> {
            match name {
                $($file => Some(include_str!(concat!("../assets/makers/", $file, ".svg"))),)*
                _ => None,
            }
        }
    };
}

drawings! {
    "zephium-0", "anthropic-0", "openai-0", "google-0", "google-1", "google-2", "google-3",
    "xai-0", "mistral-0", "mistral-1", "mistral-2", "mistral-3", "mistral-4", "deepseek-0",
    "groq-0", "cerebras-0", "cerebras-1", "openrouter-0",
}

impl Maker {
    pub fn name(self) -> &'static str {
        match self {
            Self::Zephium => "Zephium",
            Self::Anthropic => "Anthropic",
            Self::OpenAi => "OpenAI",
            Self::Google => "Google",
            Self::XAi => "xAI",
            Self::Mistral => "Mistral",
            Self::DeepSeek => "DeepSeek",
            Self::Groq => "Groq",
            Self::Cerebras => "Cerebras",
            Self::OpenRouter => "OpenRouter",
            Self::Own => "Your own",
            Self::Letter(_) => "Another program",
        }
    }

    fn layers(self) -> (&'static str, &'static [Layer]) {
        match self {
            Self::Zephium => ("zephium", &[None]),
            Self::Anthropic => ("anthropic", &[Some(|m| m.anthropic)]),
            Self::OpenAi => ("openai", &[None]),
            Self::Google => (
                "google",
                &[
                    Some(|m| m.google_blue),
                    Some(|m| m.google_green),
                    Some(|m| m.google_red),
                    Some(|m| m.google_yellow),
                ],
            ),
            Self::XAi => ("xai", &[None]),
            Self::Mistral => (
                "mistral",
                &[
                    Some(|m| m.mistral_gold),
                    Some(|m| m.mistral_amber),
                    Some(|m| m.mistral_orange),
                    Some(|m| m.mistral_flame),
                    Some(|m| m.mistral_red),
                ],
            ),
            Self::DeepSeek => ("deepseek", &[Some(|m| m.deepseek)]),
            Self::Groq => ("groq", &[Some(|m| m.groq)]),
            Self::Cerebras => ("cerebras", &[Some(|m| m.cerebras), None]),
            Self::OpenRouter => ("openrouter", &[None]),
            Self::Own | Self::Letter(_) => ("", &[]),
        }
    }
}

/// What is drawn for `path`, when it is a maker's.
pub(crate) fn drawn(path: &str) -> Option<Cow<'static, [u8]>> {
    let name = path.strip_prefix("makers/")?.strip_suffix(".svg")?;
    drawing(name).map(|drawing| Cow::Borrowed(drawing.as_bytes()))
}

/// A maker's mark.
#[derive(IntoElement)]
pub struct MakerMark {
    maker: Maker,
    size: Pixels,
    ink: Option<Hsla>,
    bare: bool,
}

impl MakerMark {
    pub fn new(maker: Maker) -> Self {
        Self {
            maker,
            size: size::icon_m(),
            ink: None,
            bare: false,
        }
    }
    /// A letter has no plate of its own where the mark stands on one.
    pub fn bare(mut self) -> Self {
        self.bare = true;
        self
    }
    pub fn size(mut self, size: Pixels) -> Self {
        self.size = size;
        self
    }
    /// The ink of a mark, or of the layers of it, without its own colour.
    pub fn ink(mut self, ink: Hsla) -> Self {
        self.ink = Some(ink);
        self
    }
}

impl RenderOnce for MakerMark {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let ink = self.ink.unwrap_or(cx.look().ink.primary);
        let (name, layers) = self.maker.layers();
        let mark = div().relative().flex_none().size(self.size);
        if let Maker::Letter(letter) = self.maker {
            let look = cx.look();
            return mark
                .flex()
                .items_center()
                .justify_center()
                .when(!self.bare, |el| {
                    el.rounded(self.size * 0.3).bg(look.fill.quiet_on)
                })
                .text_size(self.size * if self.bare { 0.85 } else { 0.62 })
                .line_height(self.size)
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(ink)
                .child(SharedString::from(letter.to_string()));
        }
        if layers.is_empty() {
            return mark.child(Glyph::new(Sign::Server).size(self.size).color(ink));
        }
        mark.children(layers.iter().enumerate().map(|(i, own)| {
            let own = own.map(|of| of(Makers::marks()));
            svg()
                .path(SharedString::from(format!("makers/{name}-{i}.svg")))
                .absolute()
                .top_0()
                .left_0()
                .size(self.size)
                .text_color(own.unwrap_or(ink))
        }))
    }
}
