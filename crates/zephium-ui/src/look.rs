//! The visual language of `docs/design.md`: type, geometry, colour and depth,
//! defined once. Motion lives in [`crate::motion`].

use std::time::Duration;

use gpui::{point, px, App, BoxShadow, Global, Hsla, Pixels, Rgba};

/// Light or dark.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Appearance {
    Light,
    Dark,
}

/// Text and glyph colours, strongest first.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextColors {
    pub primary: Hsla,
    pub secondary: Hsla,
    pub tertiary: Hsla,
    pub quaternary: Hsla,
    /// Text on the accent or a status fill.
    pub on_accent: Hsla,
}

/// What things stand on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Surfaces {
    /// Panes, cards, sheets: where content is read.
    pub content: Hsla,
    /// The sidebar without its material, headers and bars.
    pub chrome: Hsla,
    /// The workspace ground cards rest on.
    pub canvas: Hsla,
    /// Menus, popovers and the opened field, above everything else.
    pub overlay: Hsla,
}

/// Fills of controls and quiet wells, translucent so they read on any surface.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Controls {
    pub fill: Hsla,
    pub hover: Hsla,
    pub pressed: Hsla,
    /// The edge of a text input or a check box.
    pub border: Hsla,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Selection {
    /// Selected while the list does not have the keyboard.
    pub inactive: Hsla,
    /// Selected where the keyboard is: the system's selected-content colour.
    pub active: Hsla,
}

/// Colour that carries a state. Never decoration.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Status {
    pub positive: Hsla,
    pub warning: Hsla,
    pub danger: Hsla,
    pub positive_tint: Hsla,
    pub warning_tint: Hsla,
    pub danger_tint: Hsla,
}

/// Colours by role.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    pub text: TextColors,
    pub surface: Surfaces,
    pub separator: Hsla,
    pub control: Controls,
    pub selection: Selection,
    /// The system accent: progress, the default action, the chosen option.
    pub accent: Hsla,
    /// A faint wash of the accent behind a chosen chip.
    pub accent_tint: Hsla,
    /// The keyboard focus ring.
    pub focus: Hsla,
    pub link: Hsla,
    pub status: Status,
    pub shadow: Hsla,
    pub scrim: Hsla,
}

/// The colours the platform decides for one appearance.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SystemColors {
    pub accent: Hsla,
    pub selection: Hsla,
    pub focus: Hsla,
}

impl SystemColors {
    /// What a Mac shows with the blue accent, for when the platform says nothing.
    pub fn fallback(appearance: Appearance) -> Self {
        match appearance {
            Appearance::Light => Self {
                accent: hex(0x007aff),
                selection: hex(0x0064e1),
                focus: hexa(0x007aff, 0.5),
            },
            Appearance::Dark => Self {
                accent: hex(0x0a84ff),
                selection: hex(0x0058d0),
                focus: hexa(0x0a84ff, 0.5),
            },
        }
    }
}

fn hex(value: u32) -> Hsla {
    Rgba {
        r: ((value >> 16) & 0xff) as f32 / 255.,
        g: ((value >> 8) & 0xff) as f32 / 255.,
        b: (value & 0xff) as f32 / 255.,
        a: 1.,
    }
    .into()
}

fn hexa(value: u32, alpha: f32) -> Hsla {
    hex(value).opacity(alpha)
}

fn black(alpha: f32) -> Hsla {
    hexa(0x000000, alpha)
}

fn white(alpha: f32) -> Hsla {
    hexa(0xffffff, alpha)
}

impl Palette {
    pub fn light(system: Option<SystemColors>) -> Self {
        let s = system.unwrap_or(SystemColors::fallback(Appearance::Light));
        Self {
            text: TextColors {
                primary: black(0.85),
                secondary: black(0.5),
                tertiary: black(0.26),
                quaternary: black(0.1),
                on_accent: hex(0xffffff),
            },
            surface: Surfaces {
                content: hex(0xffffff),
                chrome: hex(0xf5f5f5),
                canvas: hex(0xf5f5f5),
                overlay: hex(0xffffff),
            },
            separator: black(0.1),
            control: Controls {
                fill: black(0.07),
                hover: black(0.1),
                pressed: black(0.13),
                border: black(0.15),
            },
            selection: Selection {
                // #DCDCDC over white, kept translucent for the sidebar material.
                inactive: black(0.137),
                active: s.selection,
            },
            accent: s.accent,
            accent_tint: s.accent.opacity(0.12),
            focus: s.focus,
            link: hex(0x0068da),
            status: Status {
                positive: hex(0x248a3d),
                warning: hex(0xb25f00),
                danger: hex(0xd70015),
                positive_tint: hexa(0x248a3d, 0.12),
                warning_tint: hexa(0xb25f00, 0.12),
                danger_tint: hexa(0xd70015, 0.1),
            },
            shadow: hex(0x000000),
            scrim: black(0.2),
        }
    }

    pub fn dark(system: Option<SystemColors>) -> Self {
        let s = system.unwrap_or(SystemColors::fallback(Appearance::Dark));
        Self {
            text: TextColors {
                primary: white(0.85),
                secondary: white(0.55),
                tertiary: white(0.25),
                quaternary: white(0.1),
                on_accent: hex(0xffffff),
            },
            surface: Surfaces {
                content: hex(0x1e1e1e),
                chrome: hex(0x252525),
                canvas: hex(0x141414),
                overlay: hex(0x2a2a2a),
            },
            separator: white(0.12),
            control: Controls {
                fill: white(0.08),
                hover: white(0.11),
                pressed: white(0.15),
                border: white(0.15),
            },
            selection: Selection {
                // #464646 over #1E1E1E.
                inactive: white(0.178),
                active: s.selection,
            },
            accent: s.accent,
            accent_tint: s.accent.opacity(0.2),
            focus: s.focus,
            link: hex(0x419cff),
            status: Status {
                positive: hex(0x30d158),
                warning: hex(0xff9f0a),
                danger: hex(0xff453a),
                positive_tint: hexa(0x30d158, 0.16),
                warning_tint: hexa(0xff9f0a, 0.16),
                danger_tint: hexa(0xff453a, 0.16),
            },
            shadow: hex(0x000000),
            scrim: black(0.45),
        }
    }
}

/// One step of the type ramp: size and line height in points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextStep {
    pub size: Pixels,
    pub line: Pixels,
}

const fn step(size: f32, line: f32) -> TextStep {
    TextStep {
        size: px(size),
        line: px(line),
    }
}

/// The type ramp on the system's own face: SF Pro on macOS, Segoe UI
/// Variable on Windows. Measured from `NSFont.preferredFont`, macOS 27.2.1.
pub mod text {
    use std::sync::OnceLock;

    use super::{step, TextStep};

    static FAMILY: OnceLock<&'static str> = OnceLock::new();
    static MONO: OnceLock<&'static str> = OnceLock::new();

    /// The interface face.
    pub fn family() -> &'static str {
        FAMILY.get().copied().unwrap_or(".SystemUIFont")
    }

    /// The face for code and addresses typed by hand.
    pub fn mono() -> &'static str {
        MONO.get()
            .copied()
            .unwrap_or(if cfg!(windows) { "Consolas" } else { "Menlo" })
    }

    /// Picks the faces once, from what the system has.
    pub(crate) fn choose(installed: impl Fn(&str) -> bool) {
        if cfg!(windows) {
            let _ = FAMILY.set(if installed("Segoe UI Variable Text") {
                "Segoe UI Variable Text"
            } else {
                ".SystemUIFont"
            });
            let _ = MONO.set(if installed("Cascadia Mono") {
                "Cascadia Mono"
            } else {
                "Consolas"
            });
        } else {
            let _ = FAMILY.set(".SystemUIFont");
            let _ = MONO.set("Menlo");
        }
    }

    /// The largest words on a screen: a workspace's or a map's heading.
    pub const LARGE_TITLE: TextStep = step(26., 32.);
    /// Page and answer titles.
    pub const TITLE1: TextStep = step(22., 26.);
    /// Section titles in an answer.
    pub const TITLE2: TextStep = step(17., 22.);
    /// Card titles, sheet titles, the field's typed text.
    pub const TITLE3: TextStep = step(15., 20.);
    /// All interface text: rows, menus, buttons.
    pub const BODY: TextStep = step(13., 16.);
    /// Supporting text under a row or a title.
    pub const CALLOUT: TextStep = step(12., 15.);
    /// Section headers (Semibold), help tags, counts.
    pub const SUBHEAD: TextStep = step(11., 14.);
    /// Timestamps and key hints, the smallest text.
    pub const FOOTNOTE: TextStep = step(10., 13.);
    /// Long answer prose only.
    pub const READING: TextStep = step(14., 21.);
}

/// Spacing, named by its value in points. The steps are 4 to 24; 2 and 6
/// are for insets inside controls, 32 and 48 between large regions.
pub mod space {
    use gpui::{px, Pixels};
    pub const S2: Pixels = px(2.);
    pub const S4: Pixels = px(4.);
    pub const S6: Pixels = px(6.);
    pub const S8: Pixels = px(8.);
    pub const S12: Pixels = px(12.);
    pub const S16: Pixels = px(16.);
    pub const S20: Pixels = px(20.);
    pub const S24: Pixels = px(24.);
    pub const S32: Pixels = px(32.);
    pub const S48: Pixels = px(48.);
}

/// Corner radii from a base of 8. A shape inset inside another uses
/// [`inset_radius`] so both corners share a centre.
pub mod radius {
    use gpui::{px, Pixels};
    pub const BASE: Pixels = px(8.);
    /// Check boxes, key caps, the smallest marks.
    pub const SMALL: Pixels = px(4.);
    /// Inputs, small buttons, rows (base × 0.75).
    pub const CONTROL: Pixels = px(6.);
    /// Buttons (base).
    pub const BUTTON: Pixels = px(8.);
    /// Menus, popovers, inset groups (base × 1.25).
    pub const PANEL: Pixels = px(10.);
    /// Cards, sheets and other window-like surfaces (base × 1.5).
    pub const WINDOW: Pixels = px(12.);
    /// Fully round ends.
    pub const CAPSULE: Pixels = px(999.);

    /// The radius of a shape inset by `inset` inside one with radius `outer`.
    pub fn inset_radius(outer: Pixels, inset: Pixels) -> Pixels {
        (outer - inset).max(px(2.))
    }
}

/// Lines between and around things.
pub mod line {
    use gpui::{px, Pixels};
    /// Separators and overlay edges: one device pixel on a Retina display.
    pub const HAIRLINE: Pixels = px(0.5);
    /// Edges that must hold on any display.
    pub const EDGE: Pixels = px(1.);
    /// The keyboard focus ring and selection edges.
    pub const RING: Pixels = px(2.);
    /// The gap between a control and its focus ring.
    pub const RING_OFFSET: Pixels = px(2.);
}

/// Geometry measured from AppKit, macOS 27.2.1.
pub mod size {
    use gpui::{px, Pixels};
    pub const CONTROL_SMALL: Pixels = px(20.);
    pub const CONTROL: Pixels = px(24.);
    pub const CONTROL_LARGE: Pixels = px(28.);
    /// A toolbar button as drawn, and the area that takes the pointer.
    pub const TOOLBAR: Pixels = px(28.);
    pub const TOOLBAR_HIT: Pixels = px(36.);
    pub const MENU_ROW: Pixels = px(24.);
    /// Space above the first and below the last menu row.
    pub const MENU_CHROME: Pixels = px(5.);
    pub const MENU_SEPARATOR: Pixels = px(11.);
    pub const SIDEBAR_ROW: Pixels = px(28.);
    pub const SIDEBAR_INDENT: Pixels = px(16.);
    /// How far a sidebar selection sits in from the sidebar's edges.
    pub const SELECTION_INSET: Pixels = px(6.);
    pub const ICON_SMALL: Pixels = px(14.);
    pub const ICON: Pixels = px(16.);
    pub const ICON_LARGE: Pixels = px(20.);
    pub const SIDEBAR: Pixels = px(240.);
    pub const INSPECTOR: Pixels = px(280.);
    pub const INSPECTOR_MIN: Pixels = px(240.);
    /// The window's top band with a toolbar.
    pub const HEADER: Pixels = px(52.);
}

/// How far a surface stands above what is under it. Only real overlays cast
/// a shadow; everything else rests flat on a hairline.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Elevation {
    Flat,
    /// The knob of a switch or slider, the chosen segment: a contact shadow.
    Control,
    /// Menus, popovers, help tags, the opened field, a card being dragged.
    Popover,
    /// Sheets and alerts.
    Sheet,
    /// A panel that floats like a window of its own.
    Window,
}

/// What the platform says about the person's settings.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Platform {
    pub light: Option<SystemColors>,
    pub dark: Option<SystemColors>,
    pub reduce_motion: bool,
    pub reduce_transparency: bool,
}

/// The active look: appearance, palette and the person's preferences.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    pub appearance: Appearance,
    pub palette: Palette,
    pub reduce_motion: bool,
    pub reduce_transparency: bool,
    /// The sidebar stands on the system's material, so it draws no ground.
    pub material: bool,
}

impl Global for Look {}

impl Look {
    pub fn new(appearance: Appearance) -> Self {
        Self::with(appearance, &Platform::default())
    }

    pub fn with(appearance: Appearance, platform: &Platform) -> Self {
        Self {
            appearance,
            palette: match appearance {
                Appearance::Light => Palette::light(platform.light),
                Appearance::Dark => Palette::dark(platform.dark),
            },
            reduce_motion: platform.reduce_motion,
            reduce_transparency: platform.reduce_transparency,
            material: false,
        }
    }

    pub fn is_dark(&self) -> bool {
        self.appearance == Appearance::Dark
    }

    /// A duration, or zero when motion is reduced.
    pub fn duration(&self, duration: Duration) -> Duration {
        if self.reduce_motion {
            Duration::ZERO
        } else {
            duration
        }
    }

    /// What the sidebar paints under its content: nothing over the material,
    /// the chrome colour where there is none or transparency is reduced.
    pub fn sidebar(&self) -> Hsla {
        if self.material && !self.reduce_transparency {
            gpui::transparent_black()
        } else {
            self.palette.surface.chrome
        }
    }

    /// The edge of an overlay or a resting card.
    pub fn edge(&self) -> Hsla {
        self.palette.separator
    }

    /// The keyboard focus ring for a part that can only restyle itself, as a
    /// state style: it hugs the shape. Parts that can hold a child use
    /// `style::focus_ring`, which stands off the shape.
    pub fn focus_ring(&self) -> Vec<BoxShadow> {
        vec![BoxShadow {
            color: self.palette.focus,
            offset: point(px(0.), px(0.)),
            blur_radius: px(0.),
            spread_radius: line::RING + px(1.),
            inset: false,
        }]
    }

    /// The shadow of an elevation. Values from `docs/design.md`.
    pub fn depth(&self, elevation: Elevation) -> Vec<BoxShadow> {
        let dark = self.is_dark();
        let shadow = |y: f32, blur: f32, light: f32, dark_alpha: f32| BoxShadow {
            color: self
                .palette
                .shadow
                .opacity(if dark { dark_alpha } else { light }),
            offset: point(px(0.), px(y)),
            blur_radius: px(blur),
            spread_radius: px(0.),
            inset: false,
        };
        match elevation {
            Elevation::Flat => vec![],
            Elevation::Control => vec![shadow(0.5, 1.5, 0.16, 0.4)],
            Elevation::Popover => vec![shadow(4., 16., 0.18, 0.38)],
            Elevation::Sheet => vec![shadow(8., 28., 0.22, 0.44)],
            Elevation::Window => vec![shadow(12., 40., 0.24, 0.48)],
        }
    }
}

/// Reads the active look.
pub trait ActiveLook {
    fn look(&self) -> Look;
}

impl ActiveLook for App {
    fn look(&self) -> Look {
        if let Some(look) = SCOPED.get() {
            return look;
        }
        self.try_global::<Look>()
            .copied()
            .unwrap_or_else(|| Look::new(Appearance::Light))
    }
}

thread_local! {
    static SCOPED: std::cell::Cell<Option<Look>> = const { std::cell::Cell::new(None) };
}

/// Runs `f` with `look` in place of the active look, for parts drawn in an
/// appearance other than the window's (a light and a dark copy side by
/// side). Leaves the app's globals alone.
pub fn with_look<R>(look: Look, f: impl FnOnce() -> R) -> R {
    let before = SCOPED.replace(Some(look));
    let out = f();
    SCOPED.set(before);
    out
}

/// Colours that belong to the platform, not to Zephium.
pub mod platform {
    use gpui::Rgba;

    /// The close button of a Windows caption under the pointer.
    pub const CLOSE_HOVER: Rgba = Rgba {
        r: 0xc4 as f32 / 255.,
        g: 0x2b as f32 / 255.,
        b: 0x1c as f32 / 255.,
        a: 1.,
    };
}
