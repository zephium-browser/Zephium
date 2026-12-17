//! The visual language: every colour, size and curve the interface uses, defined once.

use std::time::Duration;

use gpui::{point, px, App, BoxShadow, Global, Hsla, Pixels, Rgba};

/// Light or dark.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Appearance {
    Light,
    Dark,
}

/// Colours by role. Depth comes from tone and line, never from blur.
#[derive(Clone, Copy, Debug)]
pub struct Palette {
    /// The sidebar and window chrome: the recessed layer.
    pub chrome: Hsla,
    /// The workspace ground the canvas is drawn on.
    pub ground: Hsla,
    /// Faint marks on the ground (the dot grid).
    pub ground_mark: Hsla,
    /// Cards and panels resting on the ground.
    pub surface: Hsla,
    /// Menus, popovers and dialogs above everything else.
    pub raised: Hsla,
    /// Wells inside a surface: inputs, code, empty slots.
    pub sunken: Hsla,
    /// Light catching the top edge of a raised surface.
    pub sheen: Hsla,

    pub ink: Hsla,
    pub ink_soft: Hsla,
    pub ink_faint: Hsla,
    /// Text and icons on `solid`.
    pub on_solid: Hsla,
    /// The strongest fill: primary buttons, the selected segment's mark.
    pub solid: Hsla,

    pub line: Hsla,
    pub line_strong: Hsla,

    pub hover: Hsla,
    pub press: Hsla,
    pub selected: Hsla,

    pub accent: Hsla,
    pub accent_soft: Hsla,
    pub accent_ink: Hsla,
    /// The second stop of the living gradient an agent at work carries.
    pub alive: Hsla,

    pub positive: Hsla,
    pub warning: Hsla,
    pub danger: Hsla,
    pub danger_soft: Hsla,
    pub warning_soft: Hsla,
    pub positive_soft: Hsla,

    pub shadow: Hsla,
    pub scrim: Hsla,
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

impl Palette {
    pub fn light() -> Self {
        let ink = 0x1c1c1b;
        Self {
            chrome: hex(0xededec),
            ground: hex(0xf6f6f5),
            ground_mark: hexa(ink, 0.07),
            surface: hex(0xffffff),
            raised: hex(0xffffff),
            sunken: hex(0xf3f3f2),
            sheen: hexa(0xffffff, 0.9),
            ink: hex(ink),
            ink_soft: hex(0x5e5e5c),
            ink_faint: hex(0x8e8e8b),
            on_solid: hex(0xfafaf9),
            solid: hex(0x1e1e1d),
            line: hexa(ink, 0.085),
            line_strong: hexa(ink, 0.15),
            hover: hexa(ink, 0.045),
            press: hexa(ink, 0.08),
            selected: hexa(ink, 0.065),
            accent: hex(0x2f5bea),
            accent_soft: hexa(0x2f5bea, 0.1),
            accent_ink: hex(0x2449c4),
            alive: hex(0x8b5cf6),
            positive: hex(0x1e8a4f),
            warning: hex(0xb26b00),
            danger: hex(0xcc3a30),
            danger_soft: hexa(0xcc3a30, 0.09),
            warning_soft: hexa(0xc77c02, 0.11),
            positive_soft: hexa(0x1e8a4f, 0.1),
            shadow: hexa(0x1c1c22, 1.),
            scrim: hexa(0x1c1c1b, 0.28),
        }
    }

    pub fn dark() -> Self {
        Self {
            chrome: hex(0x111112),
            ground: hex(0x1b1b1c),
            ground_mark: hexa(0xffffff, 0.07),
            surface: hex(0x29292b),
            raised: hex(0x333335),
            sunken: hex(0x161617),
            sheen: hexa(0xffffff, 0.06),
            ink: hex(0xededec),
            ink_soft: hex(0xa8a8a5),
            ink_faint: hex(0x777775),
            on_solid: hex(0x1c1c1b),
            solid: hex(0xededec),
            line: hexa(0xffffff, 0.08),
            line_strong: hexa(0xffffff, 0.15),
            hover: hexa(0xffffff, 0.055),
            press: hexa(0xffffff, 0.09),
            selected: hexa(0xffffff, 0.08),
            accent: hex(0x7090ff),
            accent_soft: hexa(0x7090ff, 0.15),
            accent_ink: hex(0x9db2ff),
            alive: hex(0xb18cff),
            positive: hex(0x4cc283),
            warning: hex(0xe3a63e),
            danger: hex(0xf26b61),
            danger_soft: hexa(0xf26b61, 0.13),
            warning_soft: hexa(0xe3a63e, 0.13),
            positive_soft: hexa(0x4cc283, 0.13),
            shadow: hexa(0x000000, 1.),
            scrim: hexa(0x000000, 0.5),
        }
    }
}

/// One step of the type scale.
#[derive(Clone, Copy, Debug)]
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

/// Type scale. One family: the system interface font.
pub mod text {
    use super::{step, TextStep};
    pub const FAMILY: &str = ".SystemUIFont";
    pub const MONO: &str = "Menlo";
    /// Counts, timestamps, the smallest labels.
    pub const MICRO: TextStep = step(11., 14.);
    /// Secondary lines, metadata.
    pub const SMALL: TextStep = step(12., 16.);
    /// Controls, rows, menus: the interface's own voice.
    pub const UI: TextStep = step(13., 18.);
    /// Reading text inside cards and answers.
    pub const BODY: TextStep = step(14., 21.);
    /// The field's typed text and card titles at full size.
    pub const LEAD: TextStep = step(16., 22.);
    pub const TITLE: TextStep = step(20., 26.);
    /// The empty workspace's heading.
    pub const DISPLAY: TextStep = step(28., 34.);
}

/// A 4 px rhythm.
pub mod space {
    use gpui::{px, Pixels};
    pub const S1: Pixels = px(2.);
    pub const S2: Pixels = px(4.);
    pub const S3: Pixels = px(6.);
    pub const S4: Pixels = px(8.);
    pub const S5: Pixels = px(12.);
    pub const S6: Pixels = px(16.);
    pub const S7: Pixels = px(20.);
    pub const S8: Pixels = px(24.);
    pub const S9: Pixels = px(32.);
    pub const S10: Pixels = px(48.);
}

/// Corner radii. Nested shapes step down one radius per level of inset.
pub mod radius {
    use gpui::{px, Pixels};
    pub const XS: Pixels = px(4.);
    pub const SM: Pixels = px(6.);
    pub const MD: Pixels = px(8.);
    pub const LG: Pixels = px(12.);
    pub const XL: Pixels = px(16.);
    pub const FULL: Pixels = px(999.);
}

/// Control heights.
pub mod size {
    use gpui::{px, Pixels};
    pub const CONTROL_SM: Pixels = px(26.);
    pub const CONTROL: Pixels = px(32.);
    pub const CONTROL_LG: Pixels = px(40.);
    pub const ROW: Pixels = px(30.);
    pub const ICON_SM: Pixels = px(14.);
    pub const ICON: Pixels = px(16.);
    pub const ICON_LG: Pixels = px(20.);
    pub const SIDEBAR: Pixels = px(252.);
}

/// Motion. Short and soft; nothing bounces. With reduced motion every
/// duration becomes zero and live indicators hold still.
pub mod motion {
    use std::time::Duration;
    pub const QUICK: Duration = Duration::from_millis(120);
    pub const STEADY: Duration = Duration::from_millis(200);
    pub const GENTLE: Duration = Duration::from_millis(320);
    /// One breath of a live agent indicator.
    pub const BREATH: Duration = Duration::from_millis(1800);
    /// Ease-out used for everything that arrives.
    pub fn arrive(t: f32) -> f32 {
        1. - (1. - t).powi(3)
    }
    /// Ease-in-out for things that move between two places.
    pub fn travel(t: f32) -> f32 {
        if t < 0.5 {
            4. * t * t * t
        } else {
            1. - (-2. * t + 2.).powi(3) / 2.
        }
    }
}

/// How far a surface sits above the ground.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Elevation {
    /// Flat on the ground: hairline only.
    Flat,
    /// A card resting on the canvas.
    Rest,
    /// A card being hovered or dragged, the field at the bottom.
    Lifted,
    /// Menus, popovers, tooltips.
    Float,
    /// Dialogs.
    Modal,
}

/// The active look: appearance, palette and motion preference.
#[derive(Clone, Copy, Debug)]
pub struct Look {
    pub appearance: Appearance,
    pub palette: Palette,
    pub reduce_motion: bool,
}

impl Global for Look {}

impl Look {
    pub fn new(appearance: Appearance) -> Self {
        Self {
            appearance,
            palette: match appearance {
                Appearance::Light => Palette::light(),
                Appearance::Dark => Palette::dark(),
            },
            reduce_motion: false,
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

    /// Layered shadows for an elevation, plus the inner top sheen.
    pub fn depth(&self, elevation: Elevation) -> Vec<BoxShadow> {
        let p = &self.palette;
        let k = if self.is_dark() { 3.2 } else { 1. };
        let s = |y: f32, blur: f32, spread: f32, a: f32| BoxShadow {
            color: p.shadow.opacity((a * k).min(0.7)),
            offset: point(px(0.), px(y)),
            blur_radius: px(blur),
            spread_radius: px(spread),
            inset: false,
        };
        let sheen = BoxShadow {
            color: p.sheen,
            offset: point(px(0.), px(1.)),
            blur_radius: px(0.),
            spread_radius: px(0.),
            inset: true,
        };
        let mut layers = match elevation {
            Elevation::Flat => vec![],
            Elevation::Rest => vec![s(1., 2., 0., 0.05), s(2., 6., -1., 0.05)],
            Elevation::Lifted => vec![s(1., 3., 0., 0.06), s(6., 14., -3., 0.1)],
            Elevation::Float => vec![s(1., 3., 0., 0.07), s(6., 16., -4., 0.12)],
            Elevation::Modal => vec![s(2., 6., 0., 0.08), s(12., 28., -8., 0.18)],
        };
        if elevation != Elevation::Flat {
            layers.push(sheen);
        }
        layers
    }

    /// The keyboard focus ring: one thin line just outside the control.
    pub fn focus_ring(&self) -> Vec<BoxShadow> {
        vec![BoxShadow {
            color: self.palette.accent.opacity(0.75),
            offset: point(px(0.), px(0.)),
            blur_radius: px(0.),
            spread_radius: px(1.5),
            inset: false,
        }]
    }
}

/// Reads the active look.
pub trait ActiveLook {
    fn look(&self) -> Look;
}

impl ActiveLook for App {
    fn look(&self) -> Look {
        self.try_global::<Look>()
            .copied()
            .unwrap_or_else(|| Look::new(Appearance::Light))
    }
}
