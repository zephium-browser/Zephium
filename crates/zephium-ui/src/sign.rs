//! Icons by what they mean, at one drawn weight.
//!
//! This file is the only place that knows the icon set. To change the set,
//! change [`SET`] and the table below it.

use std::borrow::Cow;
use std::sync::{Arc, OnceLock};

use gpui::prelude::FluentBuilder as _;
use gpui::{
    img, point, size as area, svg, App, Bounds, Hsla, ImageSource, IntoElement, Pixels,
    RenderImage, RenderOnce, SharedString, Styled, TransformationMatrix, Window,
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

/// How the one that does the work looks.
type Face = fn() -> Option<Arc<RenderImage>>;

static FACE: OnceLock<Face> = OnceLock::new();

/// From now on the sign for who does the work is its own face, wherever that
/// sign stands.
pub fn agent_looks(face: Face) {
    let _ = FACE.set(face);
}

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
    Cloud => "cloud",
    CloudMoon => "cloud-moon",
    CloudSun => "cloud-sun",
    Code => "code",
    Bold => "text-bold",
    Italic => "text-italic",
    Strike => "text-strike",
    Heading => "heading",
    Comment => "chat-round-line",
    Company => "buildings-2",
    Copy => "copy",
    Crop => "crop-minimalistic",
    Cup => "tea-cup",
    Delete => "trash-bin-minimalistic-2",
    Done => "clipboard-check",
    Down => "alt-arrow-down",
    Download => "download-minimalistic",
    Drop => "drop",
    File => "file",
    Extensions => "widget-add",
    Film => "clapperboard-play",
    Fog => "fog",
    Folder => "folder-2",
    Forward => "arrow-right",
    Game => "gamepad",
    Hand => "hand",
    Headphones => "headphones-round",
    Heart => "heart",
    Home => "home",
    BellFull => "bell-full",
    BookmarksFull => "bookmarks-full",
    CopyFull => "copy-full",
    DownloadsFull => "downloads-full",
    ExtensionsFull => "extensions-full",
    HistoryFull => "history-full",
    HomeFull => "home-full",
    MoreFull => "more-full",
    PasswordsFull => "passwords-full",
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
    NotesFull => "notes-full",
    Offline => "cloud-off",
    Open => "maximize",
    Outside => "arrow-up-right",
    Page => "global",
    Palette => "palette",
    Pdf => "file-text",
    Person => "user-rounded",
    Picture => "gallery",
    Pin => "map-point",
    Pushpin => "pushpin",
    Pause => "pause",
    Pip => "picture-in-picture",
    Play => "play",
    Pointer => "cursor",
    Previous => "alt-arrow-left",
    Print => "print",
    Private => "private",
    Rain => "rain",
    Record => "record",
    Reload => "restart",
    Rename => "pen",
    Return => "return",
    Rocket => "rocket",
    Search => "search",
    Send => "arrow-up",
    Server => "server",
    Settings => "settings",
    Share => "share",
    Shield => "shield",
    Shopping => "bag-4",
    Show => "eye",
    Sidebar => "panel-left",
    Snow => "snow",
    Sound => "sound",
    SoundOff => "sound-off",
    Speak => "speak",
    Split => "columns-2",
    Star => "star",
    StarFull => "star-full",
    Stop => "stop",
    StopFilled => "stop-filled",
    Storm => "storm",
    Study => "square-academic-cap",
    Sunrise => "sunrise",
    Table => "table",
    Bars => "bars",
    InRow => "in-row",
    Proportions => "proportions",
    Task => "checklist-minimalistic",
    TasksFull => "tasks-full",
    Tick => "check",
    TimeFull => "time-full",
    Today => "sun-2",
    Trip => "airplane",
    Tune => "tune",
    Unfold => "chevrons-up-down",
    Up => "alt-arrow-up",
    Video => "videocamera",
    Warning => "danger-triangle",
    Whole => "full-screen",
    Wind => "wind",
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
            Self::Agent if FACE.get().is_some() => 1.25,
            _ => 1.,
        }
    }

    fn face(self) -> Option<Arc<RenderImage>> {
        (self == Self::Agent).then(|| FACE.get()?()).flatten()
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
        if let Some(face) = self.face() {
            let _ = window.paint_image(place, place, gpui::Corners::default(), face, 0, false);
            return;
        }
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

    pub fn svg(self, size: Pixels) -> gpui::Svg {
        let drawn = size * self.optical();
        svg()
            .path(self.path(drawn))
            .size(drawn)
            .m((size - drawn) / 2.)
            .flex_none()
    }

    /// The drawing and its two margins snap independently in a flex row.
    pub(crate) fn layout_width(self, size: Pixels, window: &Window) -> Pixels {
        let drawn = size * self.optical();
        window.pixel_snap(drawn) + window.pixel_snap((size - drawn) / 2.) * 2.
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
    turned: f32,
}

impl Glyph {
    pub fn new(sign: Sign) -> Self {
        Self {
            sign,
            size: size::icon_m(),
            color: None,
            turned: 0.,
        }
    }
    /// Turned this far around its middle, in radians.
    pub fn turned(mut self, angle: f32) -> Self {
        self.turned = angle;
        self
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
        let look = cx.look();
        let ink = self.color.unwrap_or(look.ink.secondary);
        if let Some(face) = self.sign.face() {
            let drawn = self.size * self.sign.optical();
            return img(ImageSource::Render(face))
                .size(drawn)
                .m((self.size - drawn) / 2.)
                .flex_none()
                // What can't be pressed is as faint as any other sign.
                .when(ink == look.ink.faint, |el| el.opacity(0.4))
                .into_any_element();
        }
        self.sign
            .svg(self.size)
            .text_color(ink)
            .when(self.turned != 0., |el| {
                el.with_transformation(gpui::Transformation::rotate(gpui::radians(self.turned)))
            })
            .into_any_element()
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

/// What is drawn for `path`: an icon at a given stroke or a ring.
pub(crate) fn drawn(path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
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
