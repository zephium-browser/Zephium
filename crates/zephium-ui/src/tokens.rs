//! The look: its colours and numbers are in `look.toml`, each beside what it
//! is for, and this reads them. Nothing else holds a raw colour, size or
//! duration.

use std::cell::Cell;
use std::time::Duration;

use gpui::{point, px, App, BoxShadow, Global, Hsla, Pixels};
use serde::de::{Deserializer, Error as _};
use serde::Deserialize;

/// Dark is the first design; light is its own answer, not an inversion.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Dark,
    Light,
}

/// "grey 12", "white 0.5", "black 0.5", "#4d9ff5" or "#4d9ff5 0.5".
fn read_colour(words: &str) -> Option<Hsla> {
    let mut words = words.split_whitespace();
    let (name, part) = (words.next()?, words.next());
    if words.next().is_some() {
        return None;
    }
    let part = match part {
        Some(part) => Some(part.parse::<f32>().ok().filter(|part| *part >= 0.)?),
        None => None,
    };
    let covers = || part.filter(|part| *part <= 1.);
    match name {
        "grey" => part
            .filter(|value| *value <= 255.)
            .map(|value| gpui::hsla(0., 0., value / 255., 1.)),
        "white" => covers().map(|part| gpui::hsla(0., 0., 1., part)),
        "black" => covers().map(|part| gpui::hsla(0., 0., 0., part)),
        _ => {
            let hex = name.strip_prefix('#').filter(|hex| hex.len() == 6)?;
            let colour: Hsla = gpui::rgb(u32::from_str_radix(hex, 16).ok()?).into();
            match part {
                Some(_) => covers().map(|part| colour.opacity(part)),
                None => Some(colour),
            }
        }
    }
}

fn colour<'de, D: Deserializer<'de>>(file: D) -> Result<Hsla, D::Error> {
    let words = String::deserialize(file)?;
    read_colour(&words).ok_or_else(|| {
        D::Error::custom(format!(
            "\"{words}\" is not a colour; write \"grey 12\", \"white 0.5\" or \"#4d9ff5\""
        ))
    })
}

/// Sets of colours.
macro_rules! colours {
    ($($(#[$about:meta])* $Name:ident { $($field:ident,)* })*) => {$(
        $(#[$about])*
        #[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
        #[serde(deny_unknown_fields)]
        pub struct $Name {
            $(#[serde(deserialize_with = "colour")] pub $field: Hsla,)*
        }
    )*};
}

colours! {
    /// What things are made of. The window is one sheet of `material`; the
    /// canvas is cut into it down to the `well`; things that lie on the canvas
    /// are `raised`.
    Tones { well, material, raised, overlay, }
    /// Text and glyphs, strongest first.
    Ink { primary, name, secondary, tertiary, hint, faint, on_ink, }
    /// Fills laid over whatever is below, so a control keeps its panel's tone.
    Fills {
        quiet, quiet_hover, quiet_pressed, quiet_on, slip, card, launcher, plate,
        rest, hover, pressed, on,
        paper, groove, slab, slab_hover, slab_bare, slab_bare_hover, slab_off, slab_on,
    }
    /// The main button: the strongest thing in its place, in ink.
    MainFill { top, bottom, hover_top, hover_bottom, pressed, }
    /// The sidebar's own pieces while they lie on it.
    Raised { tile, tile_hover, tile_pressed, tile_on, slip, }
    /// What a person can be told by. The order is kept with each profile.
    People {
        ink, graphite, blue, slate, heather, rose, brick, clay, amber, fern, teal,
    }
    /// What a map is drawn in, so quiet that the things on it are seen first.
    MapInks { land, water, green, built, road, main_road, rail, edge, }
    /// Places where people write, in the colours of their own marks.
    Posts { discord, facebook, instagram, linkedin, reddit, telegram, }
    /// The makers of models, in the colours of their own marks.
    Makers {
        anthropic, google_blue, google_green, google_red, google_yellow,
        mistral_gold, mistral_amber, mistral_orange, mistral_flame, mistral_red,
        deepseek, groq, cerebras,
    }
}

impl Posts {
    pub fn marks() -> &'static Self {
        &now().posts
    }
}

impl Makers {
    pub fn marks() -> &'static Self {
        &now().makers
    }
}

impl People {
    pub const COUNT: u8 = 10;
    /// The ink on any of them.
    pub fn on() -> Hsla {
        now().people.ink
    }
    /// The colour kept as `n`, in both looks.
    pub fn of(n: u8) -> Hsla {
        let p = &now().people;
        let all = [
            p.graphite, p.blue, p.slate, p.heather, p.rose, p.brick, p.clay, p.amber, p.fern,
            p.teal,
        ];
        all[usize::from(n) % all.len()]
    }
}

/// One colour with the wash and the words that belong to it.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(from = "TintFile")]
pub struct Tint {
    pub solid: Hsla,
    pub wash: Hsla,
    /// The same colour as text on a panel.
    pub text: Hsla,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TintFile {
    #[serde(deserialize_with = "colour")]
    solid: Hsla,
    #[serde(deserialize_with = "colour")]
    text: Hsla,
    wash: f32,
}

impl From<TintFile> for Tint {
    fn from(file: TintFile) -> Self {
        Self {
            solid: file.solid,
            wash: file.solid.opacity(file.wash),
            text: file.text,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Status {
    pub good: Tint,
    pub wait: Tint,
    pub bad: Tint,
}

/// What tells the parts of written code apart. Quiet on purpose: code is
/// read, and most of it is words.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CodeInks {
    #[serde(deserialize_with = "colour")]
    pub word: Hsla,
    #[serde(deserialize_with = "colour")]
    pub string: Hsla,
    #[serde(deserialize_with = "colour")]
    pub value: Hsla,
}

/// How an edge takes the light, as opacities of its two inks.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EdgeStrength {
    /// Where the edge faces the light.
    pub near: f32,
    /// Where it faces away.
    pub far: f32,
    /// All the way round, whatever it faces.
    pub base: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Edges {
    #[serde(deserialize_with = "colour")]
    pub near_ink: Hsla,
    #[serde(deserialize_with = "colour")]
    pub far_ink: Hsla,
    #[serde(deserialize_with = "colour")]
    pub base_ink: Hsla,
    pub raised: EdgeStrength,
    pub sheet: EdgeStrength,
    pub level: EdgeStrength,
    pub sunken: EdgeStrength,
    /// The field, which has to stand off the canvas it hangs in.
    pub field: EdgeStrength,
    pub hover_gain: f32,
    pub panel_gain: f32,
    pub window_gain: f32,
}

/// One layer of a shadow.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Cast {
    pub y: f32,
    pub blur: f32,
    pub spread: f32,
    pub dark: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Casts {
    pub slab: [Cast; 1],
    pub control: [Cast; 2],
    pub card: [Cast; 2],
    pub field: [Cast; 2],
    pub overlay: [Cast; 2],
    pub alone: [Cast; 2],
}

/// How the app tiles of the sidebar, or its chosen row, look.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Pieces {
    Quiet,
    Raised,
}

/// How every button with a ground looks, and every chip.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Buttons {
    Lit,
    Quiet,
}

/// The active look.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Look {
    #[serde(skip)]
    pub mode: Mode,
    pub tone: Tones,
    pub ink: Ink,
    pub launcher_ink: Ink,
    pub fill: Fills,
    pub edge: Edges,
    pub main: MainFill,
    pub main_edge: EdgeStrength,
    /// Links, and nothing else.
    pub accent: Tint,
    /// What falls from the sky, and nothing else.
    pub water: Tint,
    pub sky: Tint,
    pub code: CodeInks,
    pub map: MapInks,
    /// The ring around what the keyboard is on.
    #[serde(deserialize_with = "colour")]
    pub focus: Hsla,
    /// Behind words that are marked.
    #[serde(deserialize_with = "colour")]
    pub marked: Hsla,
    /// Behind words taken from a page, as they are marked on the page itself.
    #[serde(deserialize_with = "colour")]
    pub taken: Hsla,
    pub status: Status,
    pub raised: Raised,
    pub shadow: Casts,
    pub acrylic_cover: f32,
    pub sidebar_cover: f32,
    pub launcher_cover: f32,
    pub launcher_line: [f32; 3],
    pub launcher_piece: [f32; 3],
    pub buttons: Buttons,
    pub sidebar_pieces: Pieces,
    pub chosen_row: Pieces,
    #[serde(deserialize_with = "colour")]
    pub guide: Hsla,
    #[serde(deserialize_with = "colour")]
    pub stem: Hsla,
    #[serde(deserialize_with = "colour")]
    pub stem_lit: Hsla,
    #[serde(deserialize_with = "colour")]
    pub grid: Hsla,
    #[serde(deserialize_with = "colour")]
    pub link: Hsla,
    #[serde(deserialize_with = "colour")]
    pub link_end: Hsla,
    pub check_line: f32,
    pub picture_line: f32,
    /// Close, minimise and zoom, as the system colours them.
    #[serde(skip, default = "window_buttons")]
    pub window_buttons: [Hsla; 3],
    #[serde(skip)]
    pub reduce_motion: bool,
}

fn window_buttons() -> [Hsla; 3] {
    [0xff5f57, 0xfebc2e, 0x28c840].map(|colour| gpui::rgb(colour).into())
}

impl Global for Look {}

impl Look {
    /// Measured the active sidebar over black and white on Windows 11,
    /// then took out the wash. Allow for error towards less contrast.
    #[cfg(any(windows, test))]
    pub(crate) fn acrylic_base(&self, desktop: f32) -> Hsla {
        let (black, white) = if self.is_dark() {
            (54. + 4., 147. + 4.)
        } else {
            (133.5 - 2., 226.5 - 2.)
        };
        gpui::opaque_grey((black + (white - black) * desktop) / 255., 1.)
    }

    pub fn new(mode: Mode) -> Self {
        let file = now();
        let look = match mode {
            Mode::Dark => file.dark,
            Mode::Light => file.light,
        };
        Self { mode, ..look }
    }

    /// The same look where the system has no blurred desktop to offer.
    pub fn solid(mut self) -> Self {
        self.sidebar_cover = 1.;
        self.launcher_cover = 1.;
        self
    }

    /// On the launcher, unless it is a sheet of its own.
    pub fn over_anything(mut self) -> Self {
        if self.launcher_cover < 1. {
            self.ink = self.launcher_ink;
        }
        self
    }

    pub fn is_dark(&self) -> bool {
        self.mode == Mode::Dark
    }

    /// The keyboard's ring, for a shape that can only restyle itself. It lies
    /// just inside the edge: a shadow cast outwards fills a shape that has no
    /// fill of its own. Where a child can stand, `material::focus_ring` sets
    /// the ring off the shape instead.
    pub fn focus_shadow(&self) -> Vec<BoxShadow> {
        vec![BoxShadow {
            color: self.focus,
            offset: point(px(0.), px(0.)),
            blur_radius: px(0.),
            spread_radius: line::focus(),
            inset: true,
        }]
    }

    /// The same ring cast outwards, for a shape whose fill or picture would
    /// hide one inside its edge.
    pub fn focus_halo(&self) -> Vec<BoxShadow> {
        vec![BoxShadow {
            color: self.focus,
            offset: point(px(0.), px(0.)),
            blur_radius: px(0.),
            spread_radius: line::focus(),
            inset: false,
        }]
    }

    /// An empty check has only its edge to be seen by.
    pub fn check_line(&self) -> Hsla {
        self.ink.primary.opacity(self.check_line)
    }

    /// In the dark a raised slip is told by its tone and edge alone.
    pub fn slip_depth(&self) -> Depth {
        if self.is_dark() {
            Depth::Level
        } else {
            Depth::Control
        }
    }

    /// What a progress bar has still to cover.
    pub fn track(&self) -> Hsla {
        self.ink.faint.opacity(0.75)
    }

    /// The shadow under a card on its way from lying on the canvas, at 0, to
    /// being held, at 1.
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
        let casts: &[Cast] = match depth {
            Depth::Level => &[],
            Depth::Slab => &self.shadow.slab,
            Depth::Control => &self.shadow.control,
            Depth::Card => &self.shadow.card,
            Depth::Field => &self.shadow.field,
            Depth::Overlay => &self.shadow.overlay,
            Depth::Alone => &self.shadow.alone,
        };
        let shadows = casts.iter().map(|cast| BoxShadow {
            color: gpui::hsla(0., 0., 0., cast.dark),
            offset: point(px(cast.y * depth::lean()), px(cast.y)),
            blur_radius: px(cast.blur),
            spread_radius: px(cast.spread),
            inset: false,
        });
        shadows.collect()
    }
}

/// How far a thing stands above what is under it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Depth {
    Level,
    /// A piece in a groove.
    Slab,
    Control,
    Card,
    /// The field at rest.
    Field,
    Overlay,
    /// In a window of its own, which ends where the shadow does.
    Alone,
}

pub trait ActiveLook {
    fn look(&self) -> Look;
}

impl ActiveLook for App {
    fn look(&self) -> Look {
        #[cfg(windows)]
        if let Some(look) = crate::material::acrylic::current(self) {
            return look;
        }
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

/// Keep advances stable through zoom without caching every float size.
/// The canvas rasterizes glyphs on a separate, coarser grid.
pub fn canvas_text_size(size: Pixels) -> Pixels {
    (size * 32.).round() / 32.
}

/// How near the canvas is: what lies on it is drawn this many times its size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Near(pub f32);

impl Near {
    /// Its own size, for what is not on the canvas.
    pub const HERE: Self = Self(1.);

    pub fn of(self, length: Pixels) -> Pixels {
        length * self.0
    }
    pub fn step(self, step: Step) -> Step {
        Step {
            size: canvas_text_size(self.of(step.size)),
            line: self.of(step.line),
            weight: step.weight,
        }
    }
    pub fn shadows(self, shadows: Vec<BoxShadow>) -> Vec<BoxShadow> {
        let scaled = shadows.into_iter().map(|shadow| BoxShadow {
            offset: point(self.of(shadow.offset.x), self.of(shadow.offset.y)),
            blur_radius: self.of(shadow.blur_radius),
            spread_radius: self.of(shadow.spread_radius),
            ..shadow
        });
        scaled.collect()
    }
}

/// A number the file may hold: how it is written, and whether it makes sense.
trait Number: Sized {
    type Written;
    fn read(written: Self::Written) -> Result<Self, &'static str>;
}

impl Number for f32 {
    type Written = f32;
    fn read(written: f32) -> Result<Self, &'static str> {
        if written.is_finite() && written >= 0. {
            Ok(written)
        } else {
            Err("a number here can't be below 0")
        }
    }
}

impl Number for Pixels {
    type Written = f32;
    fn read(written: f32) -> Result<Self, &'static str> {
        f32::read(written).map(px)
    }
}

impl Number for Duration {
    type Written = u32;
    fn read(written: u32) -> Result<Self, &'static str> {
        if written > 0 {
            Ok(Self::from_millis(written.into()))
        } else {
            Err("a time has to be at least 1")
        }
    }
}

impl<T: Number> Number for (T, T, T) {
    type Written = (T::Written, T::Written, T::Written);
    fn read(written: Self::Written) -> Result<Self, &'static str> {
        Ok((
            T::read(written.0)?,
            T::read(written.1)?,
            T::read(written.2)?,
        ))
    }
}

impl<T: Number> Number for (T, T) {
    type Written = (T::Written, T::Written);
    fn read(written: Self::Written) -> Result<Self, &'static str> {
        Ok((T::read(written.0)?, T::read(written.1)?))
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StepFile {
    size: f32,
    line: f32,
    weight: f32,
}

impl Number for Step {
    type Written = StepFile;
    fn read(written: StepFile) -> Result<Self, &'static str> {
        if written.size < 1. || written.line < 1. {
            return Err("text has to be at least 1 point large");
        }
        Ok(Self {
            size: Pixels::read(written.size)?,
            line: Pixels::read(written.line)?,
            weight: f32::read(written.weight)?,
        })
    }
}

impl Number for &'static str {
    type Written = String;
    fn read(written: String) -> Result<Self, &'static str> {
        // Kept for as long as the window is open, like the file it is from.
        Ok(written.leak())
    }
}

#[derive(Debug)]
struct Checked<T>(T);

impl<'de, T> Deserialize<'de> for Checked<T>
where
    T: Number,
    T::Written: Deserialize<'de>,
{
    fn deserialize<D: Deserializer<'de>>(file: D) -> Result<Self, D::Error> {
        let written = T::Written::deserialize(file)?;
        T::read(written).map(Self).map_err(D::Error::custom)
    }
}

thread_local! {
    static RECIPE: Cell<crate::recipe::Recipe> = const { Cell::new(crate::recipe::ORIGINAL) };
}

pub(crate) fn set_recipe(value: crate::recipe::Recipe) {
    RECIPE.set(value);
}
pub(crate) fn recipe() -> crate::recipe::Recipe {
    RECIPE.get()
}

macro_rules! adjusted {
    (text, family, $value:expr) => {{
        use crate::recipe::Face;
        let mac = cfg!(target_os = "macos");
        match recipe().face {
            Face::Geist => $value,
            Face::System => ".SystemUIFont",
            // Both systems have it.
            Face::Serif => "Georgia",
            Face::Mono if mac => "Menlo",
            Face::Mono => "Consolas",
        }
    }};
    (text, $name:ident, $value:expr) => {{
        use crate::recipe::Type;
        let mut step = $value;
        let delta = match recipe().text {
            Type::Small => -1.,
            Type::Regular => 0.,
            Type::Large => 2.,
        };
        step.size = (step.size + px(delta)).max(px(10.));
        step.line += px(delta);
        step
    }};
    (radius, $name:ident, $value:expr) => {{
        use crate::recipe::Corners;
        $value
            * match recipe().corners {
                Corners::Small => 0.65,
                Corners::Medium => 1.,
                Corners::Round => 1.35,
            }
    }};
    (space, $name:ident, $value:expr) => {{
        use crate::recipe::Density;
        let base = $value;
        if base < px(8.) {
            base
        } else {
            (base
                * match recipe().density {
                    Density::Compact => 0.8,
                    Density::Regular => 1.,
                    Density::Spacious => 1.2,
                })
            .round()
        }
    }};
    ($module:ident, $name:ident, $value:expr) => {
        $value
    };
}
/// Sets of numbers: `size::row()` is what `row` says under `[size]`.
macro_rules! numbers {
    ($($module:ident: $Set:ident { $($name:ident: $Type:ty,)* } $(+ { $($more:item)* })?)*) => {$(
        #[derive(Debug, Deserialize)]
        #[serde(deny_unknown_fields)]
        struct $Set { $($name: Checked<$Type>,)* }
        pub mod $module {
            use super::*;
            $(pub fn $name() -> $Type { adjusted!($module,$name,now().$module.$name.0) })*
            $($($more)*)?
        }
    )*};
}

numbers! {
    text: Texts {
        caption: Step,
        small: Step,
        body: Step,
        label: Step,
        reading: Step,
        title: Step,
        heading: Step,
        large: Step,
        display: Step,
        lead: Step,
        typed: Step,
        about: Step,
        named: Step,
        figure: Step,
        grand: Step,
        tale: Step,
        family: &'static str,
    }
    space: Spaces {
        s2: Pixels,
        s4: Pixels,
        s6: Pixels,
        s8: Pixels,
        s12: Pixels,
        s16: Pixels,
        s24: Pixels,
        s32: Pixels,
    }
    radius: Corners {
        mark: Pixels,
        badge: Pixels,
        row: Pixels,
        groove: Pixels,
        card: Pixels,
        well: Pixels,
        window: Pixels,
        launcher: Pixels,
        launcher_row: Pixels,
        field_turn: Pixels,
    } + {
        pub fn inner(outer: Pixels, inset: Pixels) -> Pixels {
            (outer - inset).max(gpui::px(2.))
        }
    }
    size: Sizes {
        control_s: Pixels,
        control_m: Pixels,
        control_l: Pixels,
        icon_s: Pixels,
        icon_m: Pixels,
        icon_l: Pixels,
        mark: Pixels,
        favicon: Pixels,
        dot: Pixels,
        waits: Pixels,
        ring_s: Pixels,
        ring_m: Pixels,
        row: Pixels,
        table_row: Pixels,
        column_least: Pixels,
        column_most: Pixels,
        column_widest: Pixels,
        menu_row: Pixels,
        menu_tall: Pixels,
        menu_about: Pixels,
        menu_pad: Pixels,
        menu_slop: Pixels,
    named_room: Pixels,
        menu_choices: Pixels,
        menu_wide: Pixels,
        menu_minds: Pixels,
        menu_max: Pixels,
        peek: Pixels,
        notices: Pixels,
        notices_high: Pixels,
        indent: Pixels,
        pad_s: (Pixels, Pixels),
        pad_m: (Pixels, Pixels),
        pad_l: (Pixels, Pixels),
        gap_s: Pixels,
        badge: Pixels,
        badge_pad: Pixels,
        key: Pixels,
        key_sign: Pixels,
        switch_w: Pixels,
        switch_slab: Pixels,
        switch_stretch: Pixels,
        switch_h: Pixels,
        switch_mark: Pixels,
        groove_inset: Pixels,
        track_inset: Pixels,
        segment_pad: (Pixels, Pixels),
        channel: Pixels,
        slider: Pixels,
        slider_slab_w: Pixels,
        slider_slab_h: Pixels,
        sidebar: Pixels,
        sidebar_top: Pixels,
        window_button: Pixels,
        window_buttons: Pixels,
        caption_button: Pixels,
        tools: Pixels,
        tool: Pixels,
        tool_step: Pixels,
        tool_icon: Pixels,
        card: Pixels,
        card_least: Pixels,
        card_most: Pixels,
        agent: Pixels,
        corner: Pixels,
        rim: Pixels,
        app: Pixels,
        app_icon: Pixels,
        greeting: Pixels,
        find: Pixels,
        site: Pixels,
        reading: Pixels,
        place: Pixels,
        ask: Pixels,
        face: Pixels,
        capsule_face: Pixels,
        voice: Pixels,
        field_open: Pixels,
        field_rest: Pixels,
        field_bar: Pixels,
        field_narrow: Pixels,
        field_least: Pixels,
        glance_least: Pixels,
        field_piece: (Pixels, Pixels),
        field_alone: Pixels,
        field_sources: Pixels,
        glance: Pixels,
        launcher: Pixels,
        launcher_line: Pixels,
        launcher_gap: Pixels,
        launcher_piece: Pixels,
        launcher_list: Pixels,
        launcher_dock: Pixels,
        launcher_air: (Pixels, Pixels, Pixels),
        launcher_in: Pixels,
        launcher_edge: Pixels,
        launcher_words: Pixels,
        launcher_face: (Pixels, Pixels),
        launcher_row: Pixels,
        launcher_lead: Pixels,
        launcher_day: (Pixels, Pixels),
        launcher_key: Pixels,
        grid: Pixels,
        drag: Pixels,
        kept: Pixels,
        in_hand: Pixels,
        creature: Pixels,
    }
    line: Lines {
        edge: Pixels,
        focus: Pixels,
        focus_gap: Pixels,
        coming: Pixels,
        dot: Pixels,
        link: Pixels,
        mark: Pixels,
        icon: f32,
    }
    motion: Motions {
        switch: Duration,
        lead: Duration,
        trail: Duration,
        open: Duration,
        close: Duration,
        foot: Duration,
        menu_open: Duration,
        menu_seen: Duration,
        to_rest: Duration,
        menu_close: Duration,
        menu_rise: Pixels,
        menu_light: f32,
        menu_next: Duration,
        fresh: Duration,
        settles: Duration,
        pen: Duration,
        takes_long: Duration,
        peek: Duration,
        near: Duration,
        near_page: Duration,
        points: Duration,
        near_edge: Duration,
        near_along: Duration,
        card_stays: Duration,
        warm: Duration,
        cool: Duration,
        rise: Duration,
        fold: Duration,
        lift: Duration,
        lift_by: f32,
        arrive: f32,
        beside_gone: f32,
        width_ahead: f32,
        hint_gone: f32,
        words_come: f32,
        rows_from: f32,
        rows_by: f32,
        under_from: f32,
        under_by: f32,
        coming: Duration,
        came: Duration,
        greets: Duration,
        greeted: Duration,
        letter: Duration,
        ink_comes: f32,
    }
    glint: Lights {
        lean_max: f32,
        lean_per_speed: f32,
        turn: Duration,
        frames: f32,
        around: f32,
        fall: f32,
        fall_by: Pixels,
    } + {
        /// From above and to the left, as an angle with y pointing down.
        pub const REST: f32 = -3. * std::f32::consts::FRAC_PI_4;
        /// The light stands on one of this many places around a circle;
        /// between two of them no eye sees a step.
        pub const STEPS: f32 = 128.;
    }
    depth: Depths {
        lean: f32,
    }
    opacity: Opacities {
        disabled: f32,
        busy_words: f32,
        on_picture: f32,
    }
}

/// Everything the look file says.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct File {
    dark: Look,
    light: Look,
    text: Texts,
    space: Spaces,
    radius: Corners,
    size: Sizes,
    line: Lines,
    motion: Motions,
    #[serde(rename = "moving_light")]
    glint: Lights,
    depth: Depths,
    opacity: Opacities,
    people: People,
    makers: Makers,
    posts: Posts,
}

const CLOSEST_DOTS: Pixels = px(4.);

/// The file as it was when this was built.
const BUILT_IN: &str = include_str!("look.toml");

thread_local! {
    static NOW: Cell<Option<&'static File>> = const { Cell::new(None) };
}

/// What the file says now.
fn now() -> &'static File {
    NOW.get().unwrap_or_else(|| {
        let file = File::read(BUILT_IN).expect("the built-in look can be read");
        file.take_effect()
    })
}

impl File {
    pub fn read(words: &str) -> Result<Self, toml::de::Error> {
        let file: Self = toml::from_str(words)?;
        // The canvas is filled dot by dot, so they have to lie apart.
        if file.size.grid.0 < CLOSEST_DOTS {
            return Err(toml::de::Error::custom(format!(
                "under [size], grid has to be at least {}",
                f32::from(CLOSEST_DOTS)
            )));
        }
        Ok(file)
    }

    /// Everything drawn from here on follows it. Looks are small and few are
    /// tried, so each is kept to the end.
    pub fn take_effect(self) -> &'static Self {
        let file: &'static Self = Box::leak(Box::new(self));
        NOW.set(Some(file));
        file
    }
}

/// A colour by its place on the wheel, from 0 to 1.
pub fn shade(hue: f32, saturation: f32, lightness: f32) -> Hsla {
    gpui::hsla(hue.min(0.999), saturation, lightness, 1.)
}

/// A colour met in a picture.
pub fn met([r, g, b]: [u8; 3]) -> Hsla {
    gpui::rgb(u32::from_be_bytes([0, r, g, b])).into()
}

/// Where a colour is on the wheel.
pub fn hue_of([r, g, b]: [u8; 3]) -> f32 {
    met([r, g, b]).h
}

pub(crate) fn accent_colour(
    accent: crate::recipe::Accent,
    custom: Option<[u8; 3]>,
    dark: bool,
) -> Hsla {
    if let Some([r, g, b]) = custom {
        return gpui::rgb(u32::from_be_bytes([0, r, g, b])).into();
    }
    use crate::recipe::Accent;
    let (h, s) = match accent {
        Accent::Blue => (0.585, 0.81),
        Accent::Moss => (0.39, 0.45),
        Accent::Rust => (0.042, 0.64),
        Accent::Ocean => (0.51, 0.58),
        Accent::Honey => (0.106, 0.72),
        Accent::Graphite => (0., 0.),
    };
    gpui::hsla(h, s, if dark { 0.65 } else { 0.38 }, 1.)
}
