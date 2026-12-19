use std::sync::Arc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, img, px, svg, App, Hsla, InteractiveElement, IntoElement, ParentElement, Pixels,
    RenderImage, RenderOnce, SharedString, Styled, Window,
};

use crate::look::{size, ActiveLook};
use crate::sign::Sign;
use crate::style::TextStyled;

macro_rules! icon_names {
    ($($name:ident => $sign:ident),* $(,)?) => {
        /// The icons of the screens before [`crate::sign`], drawn from it.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum IconName { $($name),* }

        impl IconName {
            pub fn sign(self) -> Sign {
                match self { $(Self::$name => Sign::$sign),* }
            }
            pub fn path(self) -> SharedString {
                self.sign().path(size::ICON)
            }
        }
    };
}

icon_names! {
    Add => Add,
    Alert => Warning,
    AlertCircle => Wrong,
    ArrowDown => Down,
    ArrowLeft => Previous,
    ArrowRight => Next,
    ArrowUp => Up,
    Back => Back,
    Bell => NeedsYou,
    Calendar => Calendar,
    Cancel => Close,
    Canvas => Canvas,
    Cards => Folder,
    Command => Keys,
    Comment => Comment,
    Delete => Delete,
    Download => Download,
    File => File,
    Film => Film,
    Fit => Whole,
    Folder => Folder,
    Forward => Forward,
    Globe => Page,
    Grid => Canvas,
    Image => Picture,
    Inbox => Inbox,
    Link => Link,
    Lock => Lock,
    Mail => Mail,
    Maximize => Open,
    Mic => Speak,
    Minus => Minus,
    More => More,
    Note => Note,
    Play => Play,
    Plus => Add,
    Refresh => Reload,
    Rename => Rename,
    Restore => Copy,
    Search => Search,
    Settings => Settings,
    Share => Share,
    Sidebar => Sidebar,
    Split => Split,
    Square => Stop,
    Stop => Stop,
    Table => Table,
    Task => Task,
    TaskDone => Done,
    Tick => Tick,
    Today => Today,
    Unfold => Unfold,
    User => Person,
    Video => Video,
    WifiOff => Offline,
}

/// A tinted icon. Decorative by default; the control that holds it carries the name.
#[derive(IntoElement)]
pub struct Icon {
    name: IconName,
    size: Pixels,
    color: Option<Hsla>,
    group_color: Option<(SharedString, Hsla)>,
}

impl Icon {
    pub fn new(name: IconName) -> Self {
        Self {
            name,
            size: size::ICON,
            color: None,
            group_color: None,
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

    /// Takes `color` while the pointer is over the element named `group`,
    /// as icons in a highlighted menu row turn white with its text.
    pub fn group_color(mut self, group: impl Into<SharedString>, color: Hsla) -> Self {
        self.group_color = Some((group.into(), color));
        self
    }
}

impl RenderOnce for Icon {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let color = self.color.unwrap_or(cx.look().palette.text.secondary);
        svg()
            .path(self.name.path())
            .size(self.size)
            .flex_none()
            .text_color(color)
            .when_some(self.group_color, |el, (group, color)| {
                el.group_hover(group, move |s| s.text_color(color))
            })
    }
}

/// What stands for a thing: one of our icons, the site's own picture, or its
/// first letter on a quiet tile when it has neither yet.
#[derive(Clone)]
pub enum Glyph {
    Icon(IconName),
    Image(Arc<RenderImage>),
    Letter(SharedString),
}

impl From<IconName> for Glyph {
    fn from(name: IconName) -> Self {
        Self::Icon(name)
    }
}

impl Glyph {
    /// The first letter of `name`, for a thing without an icon yet.
    pub fn letter(name: &str) -> Self {
        let first: String = name
            .chars()
            .find(|c| c.is_alphanumeric())
            .map(|c| c.to_uppercase().collect())
            .unwrap_or_else(|| "·".into());
        Self::Letter(first.into())
    }

    /// Draws at `size`. Icons and letters take `color`; pictures keep their own.
    pub fn render(self, size: Pixels, color: Hsla) -> gpui::AnyElement {
        match self {
            Self::Icon(name) => Icon::new(name).size(size).color(color).into_any_element(),
            Self::Image(image) => img(image)
                .size(size)
                .flex_none()
                .rounded(px((f32::from(size) * 0.22).round()))
                .into_any_element(),
            Self::Letter(letter) => div()
                .size(size)
                .flex_none()
                .rounded(px((f32::from(size) * 0.25).round()))
                .bg(color.opacity(0.12))
                .flex()
                .items_center()
                .justify_center()
                .text_size(size * 0.6)
                .line_height(size)
                .semibold()
                .text_color(color)
                .child(letter)
                .into_any_element(),
        }
    }
}
