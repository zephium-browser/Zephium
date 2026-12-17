//! The visual language: every colour, size and curve the interface uses, defined once.

use std::time::Duration;

use gpui::{point, px, App, BoxShadow, Global, Hsla, Pixels, Rgba};

/// Light or dark.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Appearance {
    Light,
    Dark,
}

/// Colours by role. Depth comes from tone, hairlines and soft shadow.
#[derive(Clone, Copy, Debug)]
pub struct Palette {
    /// The sidebar where the system material is not available.
    pub chrome: Hsla,
    /// A faint tone laid over the system material so the sidebar keeps our
    /// character on any wallpaper.
    pub material_tint: Hsla,
    /// The workspace ground the canvas is drawn on.
    pub ground: Hsla,
    /// Faint marks on the ground (the dot grid).
    pub ground_mark: Hsla,
    /// Cards and panels resting on the ground.
    pub surface: Hsla,
    /// Menus, popovers, the open field and dialogs above everything else.
    pub raised: Hsla,
    /// Wells inside a surface: inputs, code, empty slots.
    pub sunken: Hsla,
    /// A group's tray on the canvas.
    pub tray: Hsla,
    /// Light catching the top edge of a raised surface.
    pub sheen: Hsla,

    pub ink: Hsla,
    pub ink_soft: Hsla,
    pub ink_faint: Hsla,
    /// Text and icons on `solid`.
    pub on_solid: Hsla,
    /// The strongest fill: primary buttons.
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
        let ink = 0x1d1d1f;
        let accent = 0x2f6bf0;
        Self {
            chrome: hex(0xebebea),
            material_tint: hexa(0xf6f6f4, 0.42),
            ground: hex(0xf7f7f6),
            ground_mark: hexa(ink, 0.085),
            surface: hex(0xffffff),
            raised: hex(0xffffff),
            sunken: hex(0xf2f2f1),
            tray: hexa(ink, 0.03),
            sheen: hexa(0xffffff, 0.9),
            ink: hex(ink),
            ink_soft: hex(0x66666b),
            ink_faint: hex(0x98989d),
            on_solid: hex(0xfbfbfa),
            solid: hex(0x1d1d1f),
            line: hexa(ink, 0.08),
            line_strong: hexa(ink, 0.14),
            hover: hexa(ink, 0.045),
            press: hexa(ink, 0.085),
            selected: hexa(ink, 0.075),
            accent: hex(accent),
            accent_soft: hexa(accent, 0.1),
            accent_ink: hex(0x2457d1),
            alive: hex(0x8b5cf6),
            positive: hex(0x1f8a50),
            warning: hex(0xb46a00),
            danger: hex(0xd23a2f),
            danger_soft: hexa(0xd23a2f, 0.09),
            warning_soft: hexa(0xc77c02, 0.12),
            positive_soft: hexa(0x1f8a50, 0.1),
            shadow: hex(0x15151a),
            scrim: hexa(0x1d1d1f, 0.24),
        }
    }

    pub fn dark() -> Self {
        let accent = 0x5e8bff;
        Self {
            chrome: hex(0x1f1f21),
            material_tint: hexa(0x161618, 0.4),
            ground: hex(0x19191b),
            ground_mark: hexa(0xffffff, 0.075),
            surface: hex(0x252527),
            raised: hex(0x2c2c2f),
            sunken: hex(0x141415),
            tray: hexa(0xffffff, 0.028),
            sheen: hexa(0xffffff, 0.07),
            ink: hex(0xf0f0f1),
            ink_soft: hex(0xa3a3a8),
            ink_faint: hex(0x6f6f75),
            on_solid: hex(0x1d1d1f),
            solid: hex(0xf0f0f1),
            line: hexa(0xffffff, 0.075),
            line_strong: hexa(0xffffff, 0.13),
            hover: hexa(0xffffff, 0.055),
            press: hexa(0xffffff, 0.095),
            selected: hexa(0xffffff, 0.085),
            accent: hex(accent),
            accent_soft: hexa(accent, 0.16),
            accent_ink: hex(0x9cb6ff),
            alive: hex(0xb18cff),
            positive: hex(0x4cc283),
            warning: hex(0xe6a940),
            danger: hex(0xf2685e),
            danger_soft: hexa(0xf2685e, 0.14),
            warning_soft: hexa(0xe6a940, 0.14),
            positive_soft: hexa(0x4cc283, 0.14),
            shadow: hex(0x000000),
            scrim: hexa(0x000000, 0.48),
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

/// Type scale on the system's own interface face: SF Pro on macOS, Segoe UI
/// Variable on Windows.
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

    /// Counts, timestamps, keys, the smallest labels.
    pub const MICRO: TextStep = step(11., 14.);
    /// Secondary lines, metadata, section headers.
    pub const SMALL: TextStep = step(12., 16.);
    /// Controls, rows, menus: the interface's own voice.
    pub const UI: TextStep = step(13., 18.);
    /// Reading text inside cards and answers.
    pub const BODY: TextStep = step(14., 21.);
    /// The field's typed text and card titles at full size.
    pub const LEAD: TextStep = step(15., 20.);
    /// Panel and sheet titles.
    pub const TITLE: TextStep = step(17., 22.);
    /// An answer's or empty workspace's heading.
    pub const HEADLINE: TextStep = step(22., 28.);
    /// The largest words on a screen.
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

/// Corner radii. A shape inside another uses the outer radius minus the gap
/// between them, so the curves run parallel.
pub mod radius {
    use gpui::{px, Pixels};
    pub const XS: Pixels = px(4.);
    pub const SM: Pixels = px(6.);
    pub const MD: Pixels = px(8.);
    pub const LG: Pixels = px(12.);
    pub const XL: Pixels = px(16.);
    /// Sheets, the field's opened panel, dialogs.
    pub const PANEL: Pixels = px(20.);
    pub const FULL: Pixels = px(999.);

    /// The radius of a shape inset by `gap` inside one with radius `outer`.
    pub fn inner(outer: Pixels, gap: Pixels) -> Pixels {
        (outer - gap).max(px(2.))
    }
}

/// Lines between and around things.
pub mod line {
    use gpui::{px, Pixels};
    /// Separators and card edges. One device pixel on a Retina display.
    pub const HAIRLINE: Pixels = px(0.5);
    /// Edges that must hold on any display.
    pub const EDGE: Pixels = px(1.);
    /// The keyboard focus ring and selection.
    pub const RING: Pixels = px(2.);
}

/// Control and layout sizes.
pub mod size {
    use gpui::{px, Pixels};
    pub const CONTROL_SM: Pixels = px(24.);
    pub const CONTROL: Pixels = px(28.);
    pub const CONTROL_LG: Pixels = px(36.);
    /// A row in a list, a menu or the sidebar.
    pub const ROW: Pixels = px(28.);
    pub const ICON_SM: Pixels = px(14.);
    pub const ICON: Pixels = px(16.);
    pub const ICON_LG: Pixels = px(20.);
    pub const SIDEBAR: Pixels = px(248.);
    /// The band at the top of the window: traffic lights, the field at rest,
    /// the open card's controls.
    pub const TOP: Pixels = px(44.);
    /// Height of the field at rest, hanging from the top edge.
    pub const FIELD: Pixels = px(34.);
}

/// Motion. Things that move use springs and keep their velocity when
/// retargeted; things that appear fade. Nothing bounces. With reduced motion
/// every movement is a cut and live indicators hold still.
pub mod motion {
    use std::time::{Duration, Instant};

    pub const QUICK: Duration = Duration::from_millis(120);
    pub const STEADY: Duration = Duration::from_millis(200);
    pub const GENTLE: Duration = Duration::from_millis(320);
    /// The camera flying between places on the canvas.
    pub const TRAVEL: Duration = Duration::from_millis(460);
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

    /// Stiffness and damping of a spring.
    #[derive(Clone, Copy, Debug, PartialEq)]
    pub struct Tension {
        pub stiffness: f32,
        pub damping: f32,
    }

    /// Panels opening and closing, the sidebar, the field: responsive, settles
    /// in about a quarter of a second with no overshoot.
    pub const SNAPPY: Tension = Tension {
        stiffness: 520.,
        damping: 46.,
    };
    /// Larger moves such as a card filling the window.
    pub const SMOOTH: Tension = Tension {
        stiffness: 300.,
        damping: 35.,
    };

    #[derive(Clone, Copy, Debug)]
    pub struct Spring {
        value: f32,
        velocity: f32,
        target: f32,
        tension: Tension,
        last: Option<Instant>,
    }

    impl Spring {
        pub fn new(value: f32) -> Self {
            Self::with(value, SNAPPY)
        }

        pub fn with(value: f32, tension: Tension) -> Self {
            Self {
                value,
                velocity: 0.,
                target: value,
                tension,
                last: None,
            }
        }

        pub fn value(&self) -> f32 {
            self.value
        }

        pub fn target(&self) -> f32 {
            self.target
        }

        /// Moves toward `target`, keeping the current velocity. With reduced
        /// motion it is there at once.
        pub fn set(&mut self, target: f32, reduce: bool) {
            if reduce {
                self.jump(target);
                return;
            }
            if target != self.target || self.moving() {
                self.target = target;
                self.last.get_or_insert_with(Instant::now);
            }
        }

        pub fn jump(&mut self, value: f32) {
            self.value = value;
            self.target = value;
            self.velocity = 0.;
            self.last = None;
        }

        pub fn moving(&self) -> bool {
            self.last.is_some()
        }

        /// Advances to now. Returns whether it is still moving.
        pub fn step(&mut self) -> bool {
            let Some(last) = self.last else {
                return false;
            };
            let now = Instant::now();
            let mut left = now.duration_since(last).as_secs_f32().min(1. / 20.);
            self.last = Some(now);
            let Tension { stiffness, damping } = self.tension;
            while left > 0. {
                let dt = left.min(1. / 240.);
                left -= dt;
                let force = -stiffness * (self.value - self.target) - damping * self.velocity;
                self.velocity += force * dt;
                self.value += self.velocity * dt;
            }
            let span = 1f32.max(self.target.abs());
            if (self.value - self.target).abs() < 0.0005 * span
                && self.velocity.abs() < 0.005 * span
            {
                self.jump(self.target);
                return false;
            }
            true
        }
    }

    /// A short eased fade from 0 to 1 that starts when asked.
    #[derive(Clone, Copy, Debug, Default)]
    pub struct Fade {
        start: Option<Instant>,
        duration: Duration,
    }

    impl Fade {
        pub fn start(duration: Duration) -> Self {
            Self {
                start: Some(Instant::now()),
                duration,
            }
        }

        pub fn done() -> Self {
            Self::default()
        }

        /// Progress from 0 to 1, eased out, and whether it still runs.
        pub fn progress(&self) -> (f32, bool) {
            let Some(start) = self.start else {
                return (1., false);
            };
            if self.duration.is_zero() {
                return (1., false);
            }
            let t = (start.elapsed().as_secs_f32() / self.duration.as_secs_f32()).min(1.);
            (arrive(t), t < 1.)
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
    /// A card being hovered or dragged, the field at rest.
    Lifted,
    /// Menus, popovers, tooltips, the opened field.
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
    /// The sidebar stands on the system's material, so it draws no ground.
    pub material: bool,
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

    /// What the sidebar paints under its content.
    pub fn sidebar(&self) -> Hsla {
        if self.material {
            self.palette.material_tint
        } else {
            self.palette.chrome
        }
    }

    /// The edge of a raised surface: a hairline that holds on both grounds.
    pub fn edge(&self) -> Hsla {
        if self.is_dark() {
            self.palette.line_strong
        } else {
            self.palette.line
        }
    }

    /// Layered shadows for an elevation: a tight contact shadow and a soft
    /// ambient one, plus the inner top sheen.
    pub fn depth(&self, elevation: Elevation) -> Vec<BoxShadow> {
        let p = &self.palette;
        let k = if self.is_dark() { 3. } else { 1. };
        let s = |y: f32, blur: f32, spread: f32, a: f32| BoxShadow {
            color: p.shadow.opacity((a * k).min(0.6)),
            offset: point(px(0.), px(y)),
            blur_radius: px(blur),
            spread_radius: px(spread),
            inset: false,
        };
        let sheen = BoxShadow {
            color: p.sheen,
            offset: point(px(0.), px(0.5)),
            blur_radius: px(0.),
            spread_radius: px(0.),
            inset: true,
        };
        let mut layers = match elevation {
            Elevation::Flat => vec![],
            Elevation::Rest => vec![s(0.5, 1., 0., 0.05), s(2., 8., -2., 0.05)],
            Elevation::Lifted => vec![s(1., 2., 0., 0.05), s(8., 20., -6., 0.1)],
            Elevation::Float => vec![
                s(0.5, 1., 0., 0.05),
                s(4., 10., -2., 0.06),
                s(16., 36., -10., 0.14),
            ],
            Elevation::Modal => vec![
                s(1., 2., 0., 0.06),
                s(8., 20., -4., 0.08),
                s(28., 64., -16., 0.2),
            ],
        };
        if elevation != Elevation::Flat {
            layers.push(sheen);
        }
        layers
    }

    /// The keyboard focus ring: the accent, just outside the control.
    pub fn focus_ring(&self) -> Vec<BoxShadow> {
        vec![BoxShadow {
            color: self.palette.accent.opacity(0.55),
            offset: point(px(0.), px(0.)),
            blur_radius: px(0.),
            spread_radius: px(3.),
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
