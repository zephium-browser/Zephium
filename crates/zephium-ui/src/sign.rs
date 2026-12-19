//! Icons by what they mean, at one drawn weight.
//!
//! This file is the only place that knows the icon set. To change the set,
//! change [`SET`] and the table below it.

use std::borrow::Cow;

use gpui::{
    point, size as area, svg, App, Bounds, Hsla, IntoElement, Pixels, RenderOnce, SharedString,
    Styled, TransformationMatrix, Window,
};

use crate::tokens::{glint, line, size, ActiveLook};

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
                $($file => Some(include_str!(concat!("../assets/solar/", $file, ".svg"))),)*
                _ => None,
            }
        }
    };
}

signs! {
    Add => "add",
    Agent => "agent",
    Answer => "document-text",
    Back => "arrow-left",
    Backspace => "backspace",
    Bell => "bell",
    Book => "book-minimalistic",
    Bookmark => "bookmark",
    Calendar => "calendar-minimalistic",
    Camera => "camera-minimalistic",
    Canvas => "widget-5",
    Case => "case-minimalistic",
    Clock => "clock",
    Close => "close",
    Code => "code",
    Comment => "chat-round-line",
    Company => "buildings-2",
    Copy => "copy",
    Crop => "crop-minimalistic",
    Cup => "tea-cup",
    Delete => "trash-bin-minimalistic-2",
    Done => "clipboard-check",
    Down => "alt-arrow-down",
    Download => "download-minimalistic",
    File => "file",
    Film => "clapperboard-play",
    Folder => "folder-2",
    Forward => "arrow-right",
    Game => "gamepad",
    Headphones => "headphones-round",
    Heart => "heart",
    Home => "home",
    Inbox => "inbox",
    Info => "info",
    Key => "key-minimalistic",
    Keyboard => "keyboard",
    Keys => "command",
    Leaf => "leaf",
    Link => "link",
    Lock => "lock-keyhole-minimalistic",
    Mail => "letter",
    Minus => "minus",
    Money => "graph-up",
    Monitor => "monitor",
    Moon => "moon",
    More => "more",
    Move => "move-to-folder",
    Music => "music-note",
    NeedsYou => "needs-you",
    Next => "alt-arrow-right",
    Note => "sticker-square",
    Offline => "cloud-off",
    Open => "maximize",
    Page => "global",
    Palette => "palette",
    Pdf => "file-text",
    Person => "user-rounded",
    Picture => "gallery",
    Pin => "map-point",
    Pause => "pause",
    Pip => "picture-in-picture",
    Play => "play",
    Previous => "alt-arrow-left",
    Print => "print",
    Private => "private",
    Record => "record",
    Reload => "restart",
    Rename => "pen",
    Return => "return",
    Rocket => "rocket",
    Search => "search",
    Send => "arrow-up",
    Settings => "settings",
    Share => "share",
    Shield => "shield",
    Shopping => "bag-4",
    Show => "eye",
    Sidebar => "panel-left",
    Sound => "sound",
    SoundOff => "sound-off",
    Speak => "speak",
    Split => "columns-2",
    Stop => "stop",
    Study => "square-academic-cap",
    Table => "table",
    Task => "checklist-minimalistic",
    Tick => "check",
    Today => "sun-2",
    Trip => "airplane",
    Tune => "tune",
    Unfold => "chevrons-up-down",
    Up => "alt-arrow-up",
    Video => "videocamera",
    Warning => "danger-triangle",
    Whole => "full-screen",
    WindowFill => "window-fill",
    WindowRestore => "window-restore",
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

    pub(crate) fn path(self, size: Pixels) -> SharedString {
        let stroke = line::icon() * SET.grid / f32::from(size);
        format!("drawn/{}@{stroke:.2}.svg", self.name()).into()
    }
}

/// The kit asks for icons by its own names; it gets ours.
pub(crate) fn of_kit(path: &str) -> Option<Sign> {
    let name = path.strip_prefix("icons/")?.strip_suffix(".svg")?;
    Some(match name {
        "check" => Sign::Tick,
        "close" | "x" => Sign::Close,
        "chevron-down" => Sign::Down,
        "chevron-right" => Sign::Next,
        "search" => Sign::Search,
        _ => return None,
    })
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

/// The ring of something that works, with its light at the top.
pub fn ring(side: Pixels) -> SharedString {
    let stroke = f32::from(line::mark()) * SET.grid / f32::from(side);
    format!("ring/{stroke:.2}.svg").into()
}

/// Full where the ring faces the light, fading to what is left around it.
fn draw_ring(stroke: f32) -> String {
    let side = SET.grid;
    let (middle, rest) = (side / 2., glint::around());
    let round = middle - stroke / 2.;
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{side}" height="{side}" viewBox="0 0 {side} {side}"><linearGradient id="light" gradientUnits="userSpaceOnUse" x1="0" y1="0" x2="0" y2="{middle}"><stop offset="0"/><stop offset="1" stop-opacity="{rest}"/></linearGradient><circle cx="{middle}" cy="{middle}" r="{round}" fill="none" stroke="url(#light)" stroke-width="{stroke}"/></svg>"#
    )
}

/// How many dots of the canvas stand in one drawing, each way.
const DOTS: usize = 10;

/// The side of one drawing of the canvas's dots.
pub fn dots_side() -> Pixels {
    size::grid() * DOTS as f32
}

/// A square full of the canvas's dots, drawn once and laid side by side.
pub fn dots() -> SharedString {
    "dots.svg".into()
}

fn draw_dots() -> String {
    let (step, dot) = (f32::from(size::grid()), f32::from(line::dot()));
    let side = f32::from(dots_side());
    let places = (0..DOTS * DOTS).map(|i| ((i % DOTS) as f32 * step, (i / DOTS) as f32 * step));
    let circles: String = places
        .map(|(x, y)| {
            let round = dot / 2.;
            format!(
                r#"<circle cx="{}" cy="{}" r="{round}"/>"#,
                x + round,
                y + round
            )
        })
        .collect();
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{side}" height="{side}" viewBox="0 0 {side} {side}">{circles}</svg>"#
    )
}

/// What is drawn for `path`: an icon at a given stroke, a ring or the dots.
pub(crate) fn drawn(path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
    if path == "dots.svg" {
        return Ok(Some(Cow::Owned(draw_dots().into_bytes())));
    }
    let ring = path.strip_prefix("ring/");
    if let Some(stroke) = ring.and_then(|rest| rest.strip_suffix(".svg")) {
        return Ok(Some(Cow::Owned(draw_ring(stroke.parse()?).into_bytes())));
    }
    let Some((name, stroke)) = path
        .strip_prefix("drawn/")
        .and_then(|rest| rest.strip_suffix(".svg"))
        .and_then(|rest| rest.split_once('@'))
    else {
        return Ok(None);
    };
    Ok(drawing(name).map(|drawing| {
        let drawn = drawing.replace(SET.stroke, &format!("stroke-width=\"{stroke}\""));
        Cow::Owned(drawn.into_bytes())
    }))
}
