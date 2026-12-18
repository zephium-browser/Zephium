//! Every number of the look, once: tones, ink, light, depth, type, space,
//! sizes, corners and movement. Nothing outside this file holds a raw colour,
//! size or duration.

use gpui::{
    linear_color_stop, linear_gradient, point, px, App, Background, BoxShadow, Fill, Global, Hsla,
    Pixels,
};

/// Dark is the first design; light is its own answer, not an inversion.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Dark,
    Light,
}

/// What things are made of. The window is one sheet of `material`; the canvas
/// is cut into it down to the `well`; things that lie on the canvas are `raised`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tones {
    pub well: Hsla,
    pub material: Hsla,
    pub raised: Hsla,
    /// A card in the hand, nearer to the light.
    pub held: Hsla,
    /// Menus, tooltips and the open field, nearest to the eye.
    pub overlay: Hsla,
}

/// Text and glyphs, strongest first.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ink {
    pub primary: Hsla,
    pub secondary: Hsla,
    /// Placeholders, counts and times: the weakest text that still reads.
    pub tertiary: Hsla,
    /// Marks that carry no words: grid dots, guides, disabled glyphs.
    pub faint: Hsla,
    /// Words on the main button and on a filled mark.
    pub on_ink: Hsla,
}

/// How a raised piece takes the light: a little more at its top than at its
/// foot.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sheen {
    pub top: Hsla,
    pub bottom: Hsla,
}

impl Sheen {
    /// This one at 0, `other` at 1.
    pub fn mix(self, other: Self, part: f32) -> Self {
        Self {
            top: mix(self.top, other.top, part),
            bottom: mix(self.bottom, other.bottom, part),
        }
    }
}

/// `a` at 0, `b` at 1.
fn mix(a: Hsla, b: Hsla, part: f32) -> Hsla {
    let (a, b) = (gpui::Rgba::from(a), gpui::Rgba::from(b));
    let between = |a: f32, b: f32| a + (b - a) * part.clamp(0., 1.);
    gpui::Rgba {
        r: between(a.r, b.r),
        g: between(a.g, b.g),
        b: between(a.b, b.b),
        a: between(a.a, b.a),
    }
    .into()
}

impl From<Sheen> for Background {
    fn from(sheen: Sheen) -> Self {
        linear_gradient(
            180.,
            linear_color_stop(sheen.top, 0.),
            linear_color_stop(sheen.bottom, 1.),
        )
    }
}

impl From<Sheen> for Fill {
    fn from(sheen: Sheen) -> Self {
        Background::from(sheen).into()
    }
}

/// Fills laid over whatever is below, so a control keeps its panel's tone.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fills {
    /// A button at rest.
    pub rest: Sheen,
    pub hover: Sheen,
    /// Pushed below its panel.
    pub pressed: Hsla,
    /// A quiet ground: a row under the pointer, a badge.
    pub chosen: Hsla,
    /// The chosen row: a slip of material lying on the panel.
    pub slip: Sheen,
    /// The ground of an empty check and of a field being typed in.
    pub paper: Hsla,
    /// The floor of a groove: a switch, a slider, a choice.
    pub groove: Hsla,
    /// The part of a slider's line that has no value yet.
    pub channel: Hsla,
    /// The piece that carries a value, and the same one switched on.
    pub knob: Sheen,
    pub knob_on: Sheen,
    /// The chosen part of a choice.
    pub slab: Sheen,
    pub slab_hover: Sheen,
}

/// One colour with the wash and the words that belong to it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tint {
    pub solid: Hsla,
    pub wash: Hsla,
    /// The same colour as text on a panel.
    pub text: Hsla,
}

/// The main button: the strongest thing in its place, in ink.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MainFill {
    pub rest: Sheen,
    pub hover: Sheen,
    pub pressed: Hsla,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Status {
    pub good: Tint,
    pub wait: Tint,
    pub bad: Tint,
}

/// How an edge takes the light, as opacities of its two inks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EdgeStrength {
    /// Where the edge faces the light.
    pub near: f32,
    /// Where it faces away.
    pub far: f32,
    /// All the way round, whatever it faces.
    pub base: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Edges {
    pub near_ink: Hsla,
    pub far_ink: Hsla,
    pub base_ink: Hsla,
    pub raised: EdgeStrength,
    pub level: EdgeStrength,
    pub sunken: EdgeStrength,
    /// The piece that slides in a groove: it stands highest.
    pub slab: EdgeStrength,
    /// What the pointer adds, and what the hand adds to a card.
    pub hover_gain: f32,
    pub held_gain: f32,
    /// A panel's edge against a control's: long edges need less.
    pub panel_gain: f32,
    pub window_gain: f32,
}

/// The active look.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    pub mode: Mode,
    pub tone: Tones,
    pub ink: Ink,
    pub fill: Fills,
    pub edge: Edges,
    pub main: MainFill,
    pub main_edge: EdgeStrength,
    pub accent: Tint,
    pub status: Status,
    /// How much of the sidebar is material and not the desktop behind it. At 1
    /// the window needs nothing from the system; a system that can show a
    /// blurred desktop may go lower.
    pub sidebar_cover: f32,
    /// The line that ties the rows of a group together.
    pub guide: Hsla,
    /// The canvas's dots.
    pub grid: Hsla,
    /// The line between two cards, and the dot it ends in.
    pub link: Hsla,
    pub link_end: Hsla,
    /// How strong the line of an empty check is.
    pub check_line: f32,
    /// How strong the thin line around a picture is.
    pub picture_line: f32,
    /// Close, minimise and zoom, as the system colours them.
    pub window_buttons: [Hsla; 3],
    pub reduce_motion: bool,
}

fn window_buttons() -> [Hsla; 3] {
    [rgb(0xff5f57), rgb(0xfebc2e), rgb(0x28c840)]
}

impl Global for Look {}

fn grey(value: u8) -> Hsla {
    gpui::hsla(0., 0., value as f32 / 255., 1.)
}

fn white(alpha: f32) -> Hsla {
    gpui::hsla(0., 0., 1., alpha)
}

fn black(alpha: f32) -> Hsla {
    gpui::hsla(0., 0., 0., alpha)
}

fn sheen(top: Hsla, bottom: Hsla) -> Sheen {
    Sheen { top, bottom }
}

fn rgb(value: u32) -> Hsla {
    gpui::rgb(value).into()
}

fn tint(solid: u32, text: u32, wash: f32) -> Tint {
    Tint {
        solid: rgb(solid),
        wash: rgb(solid).opacity(wash),
        text: rgb(text),
    }
}

impl Look {
    pub fn new(mode: Mode) -> Self {
        match mode {
            Mode::Dark => Self::dark(),
            Mode::Light => Self::light(),
        }
    }

    /// In the dark, edges catch light.
    fn dark() -> Self {
        Self {
            mode: Mode::Dark,
            tone: Tones {
                well: grey(12),
                material: grey(22),
                raised: grey(24),
                held: grey(33),
                overlay: grey(30),
            },
            ink: Ink {
                primary: white(0.93),
                secondary: white(0.64),
                tertiary: white(0.47),
                faint: white(0.16),
                on_ink: grey(14),
            },
            fill: Fills {
                rest: sheen(white(0.075), white(0.035)),
                hover: sheen(white(0.12), white(0.07)),
                pressed: black(0.28),
                chosen: white(0.07),
                slip: sheen(white(0.115), white(0.055)),
                paper: black(0.28),
                groove: black(0.42),
                channel: white(0.15),
                knob: sheen(grey(122), grey(92)),
                knob_on: sheen(grey(255), grey(226)),
                slab: sheen(grey(68), grey(47)),
                slab_hover: sheen(grey(80), grey(57)),
            },
            edge: Edges {
                near_ink: white(1.),
                far_ink: white(1.),
                base_ink: white(1.),
                raised: EdgeStrength {
                    near: 0.34,
                    far: 0.11,
                    base: 0.03,
                },
                level: EdgeStrength {
                    near: 0.17,
                    far: 0.17,
                    base: 0.,
                },
                sunken: EdgeStrength {
                    near: 0.,
                    far: 0.2,
                    base: 0.03,
                },
                slab: EdgeStrength {
                    near: 0.46,
                    far: 0.12,
                    base: 0.05,
                },
                hover_gain: 1.45,
                held_gain: 1.9,
                panel_gain: 0.72,
                window_gain: 0.9,
            },
            main: MainFill {
                rest: sheen(grey(250), grey(222)),
                hover: sheen(grey(255), grey(240)),
                pressed: grey(204),
            },
            main_edge: EdgeStrength {
                near: 1.,
                far: 0.,
                base: 0.,
            },
            accent: tint(0x4d9ff5, 0x78b7fa, 0.16),
            status: Status {
                good: tint(0x45b37a, 0x62c894, 0.15),
                wait: tint(0xe0a13e, 0xebb45c, 0.15),
                bad: tint(0xe5625a, 0xf2837b, 0.15),
            },
            sidebar_cover: 0.8,
            guide: white(0.07),
            grid: white(0.1),
            link: white(0.2),
            link_end: grey(120),
            check_line: 0.4,
            picture_line: 0.08,
            window_buttons: window_buttons(),
            reduce_motion: false,
        }
    }

    /// In the light, the near edge is the paper itself at full white and the
    /// far edge falls into shade.
    fn light() -> Self {
        Self {
            mode: Mode::Light,
            tone: Tones {
                well: grey(236),
                material: grey(246),
                raised: grey(253),
                held: grey(255),
                overlay: grey(254),
            },
            ink: Ink {
                primary: black(0.88),
                secondary: black(0.62),
                tertiary: black(0.56),
                faint: black(0.16),
                on_ink: grey(255),
            },
            fill: Fills {
                rest: sheen(grey(255), grey(249)),
                hover: sheen(grey(255), grey(255)),
                pressed: black(0.07),
                chosen: black(0.055),
                slip: sheen(white(1.), white(0.82)),
                paper: white(1.),
                groove: black(0.085),
                channel: black(0.13),
                knob: sheen(grey(255), grey(244)),
                knob_on: sheen(grey(255), grey(244)),
                slab: sheen(grey(255), grey(247)),
                slab_hover: sheen(grey(255), grey(255)),
            },
            edge: Edges {
                near_ink: white(1.),
                far_ink: black(1.),
                base_ink: black(1.),
                raised: EdgeStrength {
                    near: 0.9,
                    far: 0.2,
                    base: 0.07,
                },
                level: EdgeStrength {
                    near: 0.,
                    far: 0.12,
                    base: 0.09,
                },
                sunken: EdgeStrength {
                    near: 0.,
                    far: 0.,
                    base: 0.07,
                },
                slab: EdgeStrength {
                    near: 0.9,
                    far: 0.2,
                    base: 0.07,
                },
                hover_gain: 1.35,
                held_gain: 1.2,
                panel_gain: 0.75,
                window_gain: 0.8,
            },
            main: MainFill {
                rest: sheen(grey(64), grey(28)),
                hover: sheen(grey(82), grey(44)),
                pressed: grey(18),
            },
            main_edge: EdgeStrength {
                near: 0.4,
                far: 0.,
                base: 0.,
            },
            accent: tint(0x1670d6, 0x0f5fb8, 0.1),
            status: Status {
                good: tint(0x2c8f5b, 0x1f7549, 0.11),
                wait: tint(0xb9741a, 0x8a5208, 0.12),
                bad: tint(0xd0433a, 0xb3312a, 0.1),
            },
            sidebar_cover: 0.74,
            guide: black(0.08),
            grid: black(0.1),
            link: black(0.2),
            link_end: grey(150),
            check_line: 0.52,
            picture_line: 0.08,
            window_buttons: window_buttons(),
            reduce_motion: false,
        }
    }

    /// The same look where the system has no blurred desktop to offer.
    pub fn solid(mut self) -> Self {
        self.sidebar_cover = 1.;
        self
    }

    pub fn is_dark(&self) -> bool {
        self.mode == Mode::Dark
    }

    /// The line on a knob that is off, or that carries a value.
    pub fn knob_index(&self) -> Hsla {
        if self.is_dark() {
            self.ink.primary
        } else {
            self.ink.tertiary
        }
    }

    /// An empty check has only its edge to be seen by.
    pub fn check_line(&self) -> Hsla {
        self.ink.primary.opacity(self.check_line)
    }

    /// What a progress bar has still to cover.
    pub fn track(&self) -> Hsla {
        self.ink.faint.opacity(0.75)
    }

    /// The row of a menu under the pointer: a slip in the dark; on a white
    /// menu nothing can be whiter, so there it is a tone.
    pub fn menu_slip(&self) -> Background {
        if self.is_dark() {
            self.fill.slip.into()
        } else {
            self.fill.chosen.into()
        }
    }

    /// In the dark a slip is told by its tone and edge alone.
    pub fn slip_depth(&self) -> Depth {
        if self.is_dark() {
            Depth::Level
        } else {
            Depth::Control
        }
    }

    /// The tone of a card on its way from lying on the canvas, at 0, to being
    /// held, at 1.
    pub fn held_tone(&self, part: f32) -> Hsla {
        mix(self.tone.raised, self.tone.held, part)
    }

    /// And the shadow under it.
    pub fn lifted(&self, part: f32) -> Vec<BoxShadow> {
        let faded = |depth: Depth, by: f32| {
            self.shadow(depth).into_iter().map(move |mut shadow| {
                shadow.color = shadow.color.opacity(by);
                shadow
            })
        };
        if part <= 0. {
            return self.shadow(Depth::Card);
        }
        faded(Depth::Card, 1. - part)
            .chain(faded(Depth::Overlay, part))
            .collect()
    }

    /// The shadow a thing casts. It falls away from the light, so every
    /// shadow leans to the same side as every lit edge.
    pub fn shadow(&self, depth: Depth) -> Vec<BoxShadow> {
        let cast = |y: f32, blur: f32, spread: f32, alpha: f32| BoxShadow {
            color: black(alpha),
            offset: point(px(y * depth::LEAN), px(y)),
            blur_radius: px(blur),
            spread_radius: px(spread),
            inset: false,
        };
        let dark = self.is_dark();
        match depth {
            Depth::Level => vec![],
            Depth::Sunken => vec![BoxShadow {
                inset: true,
                ..cast(1., 3., 0., if dark { 0.5 } else { 0.1 })
            }],
            Depth::Control if dark => vec![cast(1., 2., 0., 0.35)],
            Depth::Control => vec![cast(1., 2., 0., 0.09)],
            Depth::Card if dark => vec![cast(2., 6., 0., 0.28), cast(10., 24., -4., 0.3)],
            Depth::Card => vec![cast(1., 2., 0., 0.05), cast(8., 22., -6., 0.1)],
            Depth::Overlay if dark => vec![cast(4., 10., 0., 0.3), cast(20., 44., -10., 0.5)],
            Depth::Overlay => vec![cast(2., 6., 0., 0.05), cast(20., 44., -12., 0.17)],
        }
    }
}

/// How far a thing stands above what is under it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Depth {
    /// Below it: the near wall throws its shade on the floor.
    Sunken,
    Level,
    Control,
    Card,
    Overlay,
}

pub mod depth {
    /// How far a shadow leans sideways for each point it falls.
    pub const LEAN: f32 = 0.35;
}

/// Where the light stands.
pub mod light {
    use std::f32::consts::FRAC_PI_4;
    /// From above and to the left, as an angle with y pointing down.
    pub const REST: f32 = -3. * FRAC_PI_4;
    /// The furthest a moving piece turns its light.
    pub const LEAN_MAX: f32 = FRAC_PI_4 * 1.6;
    /// Radians the light turns for each point a second of travel.
    pub const LEAN_PER_SPEED: f32 = 0.0022;
    /// The light stands on one of this many places around a circle; between
    /// two of them no eye sees a step.
    pub const STEPS: f32 = 128.;
    /// One turn of the light around something that works, in seconds.
    pub const TURN: f32 = 1.6;
    /// What is left of the light on the sides it is not on.
    pub const AROUND: f32 = 0.2;
}

pub trait ActiveLook {
    fn look(&self) -> Look;
}

impl ActiveLook for App {
    fn look(&self) -> Look {
        self.try_global::<Look>()
            .copied()
            .unwrap_or_else(|| Look::new(Mode::Dark))
    }
}

/// One step of the type ramp.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Step {
    pub size: Pixels,
    pub line: Pixels,
    pub weight: f32,
}

const fn step(size: f32, line: f32, weight: f32) -> Step {
    Step {
        size: px(size),
        line: px(line),
        weight,
    }
}

/// Seven steps of one face. No step is told apart by size alone.
pub mod text {
    use super::{step, Step};
    /// Counts, times, key hints.
    pub const CAPTION: Step = step(11., 14., 500.);
    /// Supporting lines and small controls.
    pub const SMALL: Step = step(12., 16., 400.);
    /// All interface text.
    pub const BODY: Step = step(13., 18., 400.);
    /// Names of things: buttons, rows that are chosen, table heads.
    pub const LABEL: Step = step(13., 18., 500.);
    /// What you type in the field, and prose in an answer.
    pub const READING: Step = step(15., 22., 400.);
    /// Card titles.
    pub const TITLE: Step = step(15., 20., 600.);
    /// The heading of an answer or a workspace.
    pub const HEADING: Step = step(22., 28., 600.);

    /// The one name of the typeface, bundled so the look is the same on every
    /// platform, and of its fixed-width sibling for code.
    pub const FAMILY: &str = "Geist";
    pub const CODE: &str = "Geist Mono";

    /// The files of both, at the three weights the steps use.
    pub const FILES: [&[u8]; 6] = [
        include_bytes!("../../assets/fonts/Geist_400Regular.ttf"),
        include_bytes!("../../assets/fonts/Geist_500Medium.ttf"),
        include_bytes!("../../assets/fonts/Geist_600SemiBold.ttf"),
        include_bytes!("../../assets/fonts/GeistMono_400Regular.ttf"),
        include_bytes!("../../assets/fonts/GeistMono_500Medium.ttf"),
        include_bytes!("../../assets/fonts/GeistMono_600SemiBold.ttf"),
    ];
}

/// Distances. 2 and 6 live inside controls; 24 and 32 between regions.
pub mod space {
    use gpui::{px, Pixels};
    pub const S2: Pixels = px(2.);
    pub const S4: Pixels = px(4.);
    pub const S6: Pixels = px(6.);
    pub const S8: Pixels = px(8.);
    pub const S12: Pixels = px(12.);
    pub const S16: Pixels = px(16.);
    pub const S24: Pixels = px(24.);
    pub const S32: Pixels = px(32.);
}

/// Corners. What you press is round; what holds or slides is cut square with
/// soft corners. A shape inside another shares its centre: [`inner`].
pub mod radius {
    use gpui::{px, Pixels};
    /// Checks and key hints.
    pub const MARK: Pixels = px(5.);
    pub const BADGE: Pixels = px(7.);
    /// Rows, and the slab inside a groove.
    pub const ROW: Pixels = px(8.);
    /// Grooves, text fields, menus' rows.
    pub const GROOVE: Pixels = px(10.);
    /// Cards and menus.
    pub const CARD: Pixels = px(14.);
    /// The canvas, sharing its centre with the window's corner.
    pub const WELL: Pixels = px(10.);
    /// The window and the field.
    pub const WINDOW: Pixels = px(18.);

    pub fn inner(outer: Pixels, inset: Pixels) -> Pixels {
        (outer - inset).max(px(2.))
    }
}

/// Sizes of things that are pressed, and of the icons in them.
pub mod size {
    use gpui::{px, Pixels};
    pub const CONTROL_S: Pixels = px(24.);
    pub const CONTROL_M: Pixels = px(30.);
    pub const CONTROL_L: Pixels = px(36.);
    pub const ICON_S: Pixels = px(15.);
    pub const ICON_M: Pixels = px(17.);
    pub const ICON_L: Pixels = px(20.);
    /// The mark of a state: an agent's ring, a check's tick.
    pub const MARK: Pixels = px(14.);
    pub const DOT: Pixels = px(6.);
    pub const ROW: Pixels = px(30.);
    /// A row of a table, which carries a picture.
    pub const TABLE_ROW: Pixels = px(44.);
    pub const MENU_ROW: Pixels = px(30.);
    /// Between a menu's edge and its rows.
    pub const MENU_PAD: Pixels = px(5.);
    pub const INDENT: Pixels = px(18.);

    /// The room at a button's end: beside an icon, then beside words, which
    /// need more of it in a round end.
    pub const PAD_S: (Pixels, Pixels) = (px(7.), px(10.));
    pub const PAD_M: (Pixels, Pixels) = (px(9.), px(14.));
    pub const PAD_L: (Pixels, Pixels) = (px(12.), px(18.));
    /// Between an icon and its word in the smallest things.
    pub const GAP_S: Pixels = px(5.);
    pub const BADGE: Pixels = px(20.);
    pub const BADGE_PAD: Pixels = px(7.);
    pub const KEY: Pixels = px(18.);
    pub const KEY_SIGN: Pixels = px(12.);

    pub const SWITCH_W: Pixels = px(40.);
    pub const SWITCH_H: Pixels = px(22.);
    /// How far a slab stands in from its groove.
    pub const GROOVE_INSET: Pixels = px(2.);
    /// The bright line every slab carries: "this is where it stands".
    pub const INDEX_W: Pixels = px(2.);
    pub const INDEX_H: Pixels = px(8.);
    pub const CHANNEL: Pixels = px(6.);
    pub const SLIDER_SLAB_W: Pixels = px(22.);
    pub const SLIDER_SLAB_H: Pixels = px(18.);

    pub const SIDEBAR: Pixels = px(252.);
    /// The room the window's own buttons take at the top. Its middle lies on
    /// the same line as the middle of the closed field.
    pub const SIDEBAR_TOP: Pixels = px(56.);
    pub const WINDOW_BUTTON: Pixels = px(12.);
    /// The rim of material around the canvas.
    pub const RIM: Pixels = px(8.);
    pub const FIELD_CLOSED: Pixels = px(440.);
    pub const FIELD_OPEN: Pixels = px(640.);
    pub const FIELD_BAR: Pixels = px(40.);
    pub const GRID: Pixels = px(24.);
}

/// Lines.
pub mod line {
    use gpui::{px, Pixels};
    /// A lit edge.
    pub const EDGE: Pixels = px(1.);
    /// The closed edge of keyboard focus, and of what is chosen on the canvas.
    pub const FOCUS: Pixels = px(2.);
    /// The line between two cards.
    pub const LINK: Pixels = px(1.25);
    /// The ring of a working mark.
    pub const MARK: Pixels = px(1.75);
    /// The drawn weight of every icon, whatever its size: the weight of the
    /// words beside it.
    pub const ICON: f32 = 1.25;
}

/// Opacity of a control that can't be used.
pub const DISABLED: f32 = 0.38;

/// How long things take. A response is the time a critically damped spring
/// needs to cover most of its way.
pub mod motion {
    use std::time::Duration;
    /// The side of a slab that leads.
    pub const LEAD: Duration = Duration::from_millis(170);
    /// The side that follows, so a slab stretches as it goes.
    pub const TRAIL: Duration = Duration::from_millis(270);
    /// The field and panes.
    pub const OPEN: Duration = Duration::from_millis(260);
    pub const CLOSE: Duration = Duration::from_millis(200);
    /// A menu, which opens and closes many times an hour.
    pub const MENU_OPEN: Duration = Duration::from_millis(170);
    pub const MENU_CLOSE: Duration = Duration::from_millis(120);
    /// How large a menu is when it leaves its button, as a part of itself.
    pub const MENU_FROM: (f32, f32) = (0.88, 0.5);
    /// The part of its opening by which a menu is whole to the eye.
    pub const SEEN_BY: f32 = 0.4;
    /// A card, lifted and put down.
    pub const LIFT: Duration = Duration::from_millis(170);
    /// How far it rises, in points.
    pub const LIFT_BY: f32 = 2.;
    /// The field's width runs ahead of its height by this much.
    pub const WIDTH_AHEAD: f32 = 0.8;
    /// The part of the opening by which the typed words have taken the place
    /// of the hint.
    pub const WORDS_BY: f32 = 0.4;
    /// How far the hint and the typed words roll past each other, in points.
    pub const ROLL: f32 = 17.;
    /// The part of the opening after which rows begin to show.
    pub const ROWS_FROM: f32 = 0.35;
    /// How far apart neighbouring rows arrive, as a part of the opening.
    pub const ROW_STAGGER: f32 = 0.05;
    /// How far a row rises as it arrives, in points.
    pub const ROW_RISE: f32 = 6.;
}
