use std::sync::Arc;

use gpui::{
    div, img, px, svg, App, Hsla, IntoElement, ParentElement, Pixels, RenderImage, RenderOnce,
    SharedString, Styled, Window,
};

use crate::look::{size, ActiveLook};
use crate::style::TextStyled;

macro_rules! icon_names {
    ($($variant:ident => $file:literal),* $(,)?) => {
        /// The Hugeicons (Stroke Rounded, MIT) this interface uses.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum IconName { $($variant),* }

        impl IconName {
            pub fn path(self) -> &'static str {
                match self { $(Self::$variant => concat!("icons/", $file, ".svg")),* }
            }
        }

        pub(crate) fn icon_bytes(name: &str) -> Option<&'static [u8]> {
            match name {
                $($file => Some(include_bytes!(concat!("../assets/icons/", $file, ".svg"))),)*
                _ => None,
            }
        }

        pub(crate) const ICON_FILES: &[&str] = &[$($file),*];
    };
}

icon_names! {
    Add => "add-01",
    AiBrain => "ai-brain-01",
    Alert => "alert-02",
    AlertCircle => "alert-circle",
    ArrowDown => "arrow-down-01",
    ArrowUp => "arrow-up-01",
    ArrowLeft => "arrow-left-01",
    Back => "arrow-left-02",
    Forward => "arrow-right-02",
    Canvas => "dashboard-square-01",
    Restore => "copy-01",
    Rename => "pencil-edit-01",
    Square => "square",
    Today => "sun-03",
    ArrowRight => "arrow-right-01",
    Bot => "bot",
    Calendar => "calendar-03",
    Cancel => "cancel-01",
    Cards => "cards-01",
    Command => "command",
    Comment => "comment-01",
    Delete => "delete-02",
    Discord => "discord",
    Figma => "figma",
    Download => "download-01",
    File => "file-01",
    Film => "film-01",
    Folder => "folder-01",
    Github => "github",
    Globe => "globe-02",
    Image => "image-01",
    Inbox => "inbox",
    Link => "link-01",
    Lock => "lock",
    Mail => "mail-01",
    Maximize => "maximize-01",
    Mic => "mic-01",
    Minus => "minus-sign",
    More => "more-horizontal",
    Note => "note-01",
    Play => "play",
    Refresh => "refresh",
    Search => "search-01",
    Settings => "settings-01",
    Share => "share-08",
    Sidebar => "sidebar-left",
    Sparkles => "sparkles",
    Split => "split",
    Stop => "stop",
    Table => "table-01",
    Task => "task-01",
    TaskDone => "task-done-01",
    Tick => "tick-02",
    User => "user-circle",
    Video => "video-01",
    WifiOff => "wifi-disconnected-01",
    X => "new-twitter",
    Youtube => "youtube",
    Bell => "notification-01",
    Unfold => "unfold-more",
    Plus => "plus-sign",
    Fit => "fit-to-screen",
    Grid => "layout-grid",
}

/// A tinted icon. Decorative by default; the control that holds it carries the name.
#[derive(IntoElement)]
pub struct Icon {
    name: IconName,
    size: Pixels,
    color: Option<Hsla>,
}

impl Icon {
    pub fn new(name: IconName) -> Self {
        Self {
            name,
            size: size::ICON,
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

impl RenderOnce for Icon {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let color = self.color.unwrap_or(cx.look().palette.ink_soft);
        svg()
            .path(self.name.path())
            .size(self.size)
            .flex_none()
            .text_color(color)
    }
}

/// What stands for a thing: one of our icons, the site's own picture, or its
/// first letter on a tint when it has neither yet.
#[derive(Clone)]
pub enum Glyph {
    Icon(IconName),
    Image(Arc<RenderImage>),
    Letter(SharedString, Hsla),
}

impl From<IconName> for Glyph {
    fn from(name: IconName) -> Self {
        Self::Icon(name)
    }
}

impl Glyph {
    /// A letter for `name` on a tint derived from it, so it stays the same everywhere.
    pub fn letter(name: &str) -> Self {
        let first: String = name
            .chars()
            .find(|c| c.is_alphanumeric())
            .map(|c| c.to_uppercase().collect())
            .unwrap_or_else(|| "·".into());
        let hash = name
            .bytes()
            .fold(2166136261u32, |h, b| (h ^ b as u32).wrapping_mul(16777619));
        let hue = (hash % 360) as f32 / 360.;
        Self::Letter(first.into(), gpui::hsla(hue, 0.45, 0.48, 1.))
    }

    /// Draws at `size`. Icons take `color`; pictures keep their own.
    pub fn render(self, size: Pixels, color: Hsla) -> gpui::AnyElement {
        match self {
            Self::Icon(name) => Icon::new(name).size(size).color(color).into_any_element(),
            Self::Image(image) => img(image)
                .size(size)
                .flex_none()
                .rounded(px((f32::from(size) * 0.22).round()))
                .into_any_element(),
            Self::Letter(letter, tint) => div()
                .size(size)
                .flex_none()
                .rounded(px((f32::from(size) * 0.26).round()))
                .bg(tint)
                .flex()
                .items_center()
                .justify_center()
                .text_size(size * 0.62)
                .line_height(size)
                .semibold()
                .text_color(gpui::white())
                .child(letter)
                .into_any_element(),
        }
    }
}
