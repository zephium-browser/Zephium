use std::sync::Arc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, img, px, App, Bounds, Hsla, InteractiveElement, IntoElement, ParentElement, Pixels,
    RenderImage, RenderOnce, SharedString, Styled, TransformationMatrix, Window,
};

use crate::look::{size, ActiveLook};
use crate::style::TextStyled;

#[cfg(target_os = "macos")]
mod macos;

macro_rules! icon_file {
    ($path:literal) => {
        include_bytes!(concat!("../assets/icons/", $path, ".svg"))
    };
    ($path:literal, $name:literal, $size:literal) => {
        include_bytes!(concat!(
            "../assets/icons/fluent/",
            $name,
            "_",
            $size,
            "_regular.svg"
        ))
    };
}

macro_rules! icon_names {
    ($($variant:ident => $path:literal $([$symbol:literal, $file:literal, $small:literal $(, $large:literal)?])?,)*) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum IconName { $($variant),* }

        impl IconName {
            #[cfg(target_os = "macos")]
            fn symbol(self) -> Option<&'static str> {
                match self {
                    $($(Self::$variant => Some($symbol),)?)*
                    _ => None,
                }
            }

            pub fn path(self) -> &'static str {
                match self { $(Self::$variant => concat!("icons/", $path, ".svg")),* }
            }

            fn svg_path(self, size: Pixels) -> &'static str {
                match self {
                    $($($(Self::$variant if size > size::ICON =>
                        concat!("icons/", $path, "-", $large, ".svg"),)?)?)*
                    _ => self.path(),
                }
            }
        }

        pub(crate) fn icon_bytes(name: &str) -> Option<&'static [u8]> {
            match name {
                $($path => Some(icon_file!($path $(, $file, $small)?)),
                  $($(concat!($path, "-", $large) => Some(icon_file!($path, $file, $large)),)?)?)*
                _ => None,
            }
        }

        pub(crate) const ICON_FILES: &[&str] = &[$($path, $($(concat!($path, "-", $large),)?)?)*];
    };
}

// Keep the public asset paths stable. Brackets give the SF Symbol and the
// Regular cuts from @fluentui/svg-icons 1.1.348. Brand marks keep their SVGs.
icon_names! {
    Add => "add-01" ["plus", "add", 16, 20],
    Alert => "alert-02" ["exclamationmark.triangle", "warning", 16, 20],
    AlertCircle => "alert-circle" ["exclamationmark.circle", "error_circle", 16, 20],
    ArrowDown => "arrow-down-01" ["chevron.down", "chevron_down", 16, 20],
    ArrowUp => "arrow-up-01" ["chevron.up", "chevron_up", 16, 20],
    ArrowLeft => "arrow-left-01" ["chevron.left", "chevron_left", 16, 20],
    Back => "arrow-left-02" ["chevron.backward", "arrow_left", 16, 20],
    Forward => "arrow-right-02" ["chevron.forward", "arrow_right", 16, 20],
    Canvas => "dashboard-square-01" ["rectangle.3.group", "board", 16, 20],
    Restore => "copy-01" ["macwindow.on.rectangle", "square_multiple", 16, 20],
    Rename => "pencil-edit-01" ["pencil", "edit", 16, 20],
    Square => "square" ["square", "square", 16, 20],
    Today => "sun-03" ["sun.max", "weather_sunny", 16, 20],
    ArrowRight => "arrow-right-01" ["chevron.right", "chevron_right", 16, 20],
    Calendar => "calendar-03" ["calendar", "calendar_ltr", 16, 20],
    Cancel => "cancel-01" ["xmark", "dismiss", 16, 20],
    Cards => "cards-01" ["rectangle.stack", "stack", 16, 20],
    Command => "command" ["command", "key_command", 16, 20],
    Comment => "comment-01" ["bubble.left", "comment", 16, 20],
    Delete => "delete-02" ["trash", "delete", 16, 20],
    Discord => "discord",
    Figma => "figma",
    Download => "download-01" ["arrow.down.circle", "arrow_download", 16, 20],
    File => "file-01" ["doc", "document", 16, 20],
    Film => "film-01" ["film", "filmstrip", 16, 20],
    Folder => "folder-01" ["folder", "folder", 16, 20],
    Github => "github",
    Globe => "globe-02" ["globe", "globe", 16, 20],
    Image => "image-01" ["photo", "image", 16, 20],
    Inbox => "inbox" ["tray", "mail_inbox", 16, 20],
    Link => "link-01" ["link", "link", 16, 20],
    Lock => "lock" ["lock", "lock_closed", 16, 20],
    Mail => "mail-01" ["envelope", "mail", 16, 20],
    Maximize => "maximize-01" ["arrow.up.left.and.arrow.down.right", "arrow_maximize", 16, 20],
    Mic => "mic-01" ["mic", "mic", 16, 20],
    Minus => "minus-sign" ["minus", "subtract", 16, 20],
    More => "more-horizontal" ["ellipsis", "more_horizontal", 16, 20],
    Note => "note-01" ["note.text", "note", 16, 20],
    Play => "play" ["play", "play", 16, 20],
    Refresh => "refresh" ["arrow.clockwise", "arrow_clockwise", 16, 20],
    Search => "search-01" ["magnifyingglass", "search", 16, 20],
    Settings => "settings-01" ["gearshape", "settings", 16, 20],
    Share => "share-08" ["square.and.arrow.up", "share", 16, 20],
    Sidebar => "sidebar-left" ["sidebar.left", "panel_left", 16, 20],
    Split => "split" ["rectangle.split.2x1", "layout_column_two", 16, 20],
    Stop => "stop" ["stop.fill", "stop", 16, 20],
    Table => "table-01" ["tablecells", "table", 16, 20],
    Task => "task-01" ["list.bullet", "text_bullet_list_ltr", 16, 20],
    TaskDone => "task-done-01" ["checkmark.circle", "checkmark_circle", 16, 20],
    Tick => "tick-02" ["checkmark", "checkmark", 16, 20],
    User => "user-circle" ["person.crop.circle", "person_circle", 16, 20],
    Video => "video-01" ["video", "video", 16, 20],
    WifiOff => "wifi-disconnected-01" ["wifi.slash", "wifi_off", 20],
    X => "new-twitter",
    Youtube => "youtube",
    Bell => "notification-01" ["bell", "alert", 16, 20],
    Unfold => "unfold-more" ["chevron.up.chevron.down", "chevron_up_down", 16, 20],
    Plus => "plus-sign" ["plus", "add", 16, 20],
    Fit => "fit-to-screen" ["arrow.up.left.and.down.right.magnifyingglass", "arrow_fit", 16, 20],
    Grid => "layout-grid" ["square.grid.2x2", "grid", 16, 20],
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
        #[cfg(target_os = "macos")]
        let element = div().child(
            gpui::canvas(
                |_, _, _| (),
                move |bounds, (), window, cx| {
                    paint_icon(self.name, bounds, None, window, cx);
                },
            )
            .size_full(),
        );
        #[cfg(not(target_os = "macos"))]
        let element = gpui::svg().path(self.name.svg_path(self.size));

        element
            .size(self.size)
            .flex_none()
            .text_color(color)
            .when_some(self.group_color, |el, (group, color)| {
                el.group_hover(group, move |s| s.text_color(color))
            })
    }
}

/// For canvas surfaces that paint directly into the window.
pub fn paint_icon(
    name: IconName,
    bounds: Bounds<Pixels>,
    color: Option<Hsla>,
    window: &mut Window,
    cx: &App,
) {
    if bounds.is_empty() || !bounds.intersects(&window.content_mask().bounds) {
        return;
    }
    let mut style = window.text_style();
    if let Some(color) = color {
        style.color = color;
    }
    if style.color.a == 0. {
        return;
    }
    #[cfg(target_os = "macos")]
    if let Some(symbol) = name.symbol()
        && macos::paint(symbol, bounds, &style, window)
    {
        return;
    }
    let _ = window.paint_svg(
        bounds,
        name.svg_path(bounds.size.width).into(),
        None,
        TransformationMatrix::unit(),
        style.color,
        cx,
    );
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

#[test]
fn embedded_icons_render_visible_pixels() {
    use gpui::AssetSource as _;
    let assets = crate::Assets;
    let renderer = gpui::SvgRenderer::new(Arc::new(crate::Assets));
    for path in assets.list("icons").unwrap() {
        let bytes = assets.load(&path).unwrap().unwrap();
        let image = renderer.render_single_frame(&bytes, 1.).unwrap();
        let (pixels, _) = image.as_bytes(0).unwrap().as_chunks::<4>();
        assert!(pixels.iter().any(|p| p[3] != 0), "{path}");
    }
}
