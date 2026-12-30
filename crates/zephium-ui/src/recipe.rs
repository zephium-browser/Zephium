//! Portable themes select roles. They never supply paint, fonts or resources.
use crate::tokens::Look;
use gpui::Hsla;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

macro_rules! choices {
    ($($kind:ident { $($item:ident),+ })+) => {$(
        #[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
        #[serde(rename_all="lowercase")]
        pub enum $kind { $($item),+ }
        impl $kind {
            pub const ALL: &'static [Self] = &[$(Self::$item),+];
            pub fn label(self) -> &'static str {
                match self { $(Self::$item => stringify!($item)),+ }
            }
        }
    )+};
}

choices! {
    Light { System, Light, Dark }
    Accent { Blue, Moss, Rust, Ocean, Honey, Graphite }
    Warmth { Cool, Sage, Neutral, Warm }
    Contrast { Soft, Normal, High }
    Material { Blurred, Solid }
    Corners { Small, Medium, Round }
    Density { Compact, Regular, Spacious }
    Type { Small, Regular, Large }
    Face { Geist, System, Serif, Mono }
    Pattern { Dots, Grid, Plain }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Recipe {
    pub appearance: Light,
    pub accent: Accent,
    /// Optional RGB seed. The same contrast constraints apply as for presets.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "channels"
    )]
    pub custom: Option<[u8; 3]>,
    pub warmth: Warmth,
    /// Any colour for the ground: its hue in degrees and how much of it there
    /// is, of a hundred. It takes the place of the warmth.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "tint"
    )]
    pub tint: Option<[u16; 2]>,
    pub contrast: Contrast,
    pub material: Material,
    pub corners: Corners,
    pub density: Density,
    pub text: Type,
    #[serde(default = "geist")]
    pub face: Face,
    pub pattern: Pattern,
}

// Read the entire list before accepting it. A fixed-size tuple visitor
// can stop after its third item without rejecting a trailing channel.
fn channels<'de, D: serde::Deserializer<'de>>(input: D) -> Result<Option<[u8; 3]>, D::Error> {
    Vec::<u8>::deserialize(input)?
        .try_into()
        .map(Some)
        .map_err(|_| serde::de::Error::custom("expected three colour channels"))
}

fn tint<'de, D: serde::Deserializer<'de>>(input: D) -> Result<Option<[u16; 2]>, D::Error> {
    match Vec::<u16>::deserialize(input)?[..] {
        [hue, depth] if hue < 360 && depth <= 100 => Ok(Some([hue, depth])),
        _ => Err(serde::de::Error::custom("expected a hue and a strength")),
    }
}

/// A look saved before there was a choice.
fn geist() -> Face {
    Face::Geist
}

pub const ORIGINAL: Recipe = Recipe {
    appearance: Light::System,
    accent: Accent::Graphite,
    custom: None,
    warmth: Warmth::Neutral,
    tint: None,
    contrast: Contrast::Normal,
    material: Material::Blurred,
    corners: Corners::Medium,
    density: Density::Regular,
    text: Type::Regular,
    face: Face::Geist,
    pattern: Pattern::Dots,
};
pub const THEMES: [(&str, Recipe); 6] = [
    ("Slate", ORIGINAL),
    (
        "Paper",
        Recipe {
            appearance: Light::Light,
            warmth: Warmth::Warm,
            accent: Accent::Rust,
            corners: Corners::Small,
            material: Material::Solid,
            pattern: Pattern::Plain,
            text: Type::Large,
            ..ORIGINAL
        },
    ),
    (
        "Tide",
        Recipe {
            appearance: Light::Dark,
            warmth: Warmth::Cool,
            accent: Accent::Ocean,
            corners: Corners::Round,
            pattern: Pattern::Grid,
            density: Density::Spacious,
            ..ORIGINAL
        },
    ),
    (
        "Lichen",
        Recipe {
            appearance: Light::Light,
            accent: Accent::Moss,
            contrast: Contrast::Soft,
            warmth: Warmth::Sage,
            corners: Corners::Round,
            density: Density::Spacious,
            ..ORIGINAL
        },
    ),
    (
        "Carbon",
        Recipe {
            appearance: Light::Dark,
            accent: Accent::Graphite,
            contrast: Contrast::High,
            corners: Corners::Small,
            material: Material::Solid,
            density: Density::Compact,
            pattern: Pattern::Plain,
            ..ORIGINAL
        },
    ),
    (
        "Ember",
        Recipe {
            appearance: Light::Dark,
            accent: Accent::Honey,
            warmth: Warmth::Warm,
            contrast: Contrast::Soft,
            material: Material::Solid,
            text: Type::Large,
            ..ORIGINAL
        },
    ),
];

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ThemeFile {
    pub name: String,
    pub theme: Recipe,
}

pub const FILE_LIMIT: u64 = 2048;

pub fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.trim() == name
        && name.chars().count() <= 32
        && name
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_'))
}

impl ThemeFile {
    pub fn parse(bytes: &[u8]) -> Option<Self> {
        if bytes.len() > FILE_LIMIT as usize {
            return None;
        }
        let source = std::str::from_utf8(bytes).ok()?;
        // Only a flat name and one table of plain words. No comments,
        // escaped payloads, array nesting or external references.
        if source
            .chars()
            .any(|c| !(c.is_alphanumeric() || " _-=[],\"\r\n\t".contains(c)))
        {
            return None;
        }
        let file: Self = toml::from_str(source).ok()?;
        valid_name(&file.name).then_some(file)
    }
    pub fn encode(&self) -> Option<String> {
        valid_name(&self.name)
            .then(|| toml::to_string(self).ok())
            .flatten()
    }
}

pub(crate) fn luminance(color: Hsla) -> f32 {
    let c = color.to_rgb();
    let linear = |v: f32| {
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * linear(c.r) + 0.7152 * linear(c.g) + 0.0722 * linear(c.b)
}

fn ratio(bg: Hsla, fg: Hsla) -> f32 {
    let a = luminance(bg) + 0.05;
    let b = luminance(bg.blend(fg)) + 0.05;
    a.max(b) / a.min(b)
}

fn readable(mut ink: Hsla, dark: bool, ground: Hsla, minimum: f32) -> Hsla {
    for _ in 0..50 {
        if ratio(ground, ink) >= minimum {
            break;
        }
        if ink.a < 1. {
            ink.a = (ink.a + 0.025).min(1.);
        } else {
            ink.l = (ink.l + if dark { 0.025 } else { -0.025 }).clamp(0., 1.);
        }
    }
    ink
}

impl Recipe {
    /// The hue of the ground in degrees and how much of it there is, of a
    /// hundred.
    pub fn ground(self) -> [u16; 2] {
        self.tint.unwrap_or(match self.warmth {
            Warmth::Neutral => [30, 0],
            Warmth::Warm => [30, 54],
            Warmth::Sage => [90, 42],
            Warmth::Cool => [205, 48],
        })
    }

    pub(crate) fn apply(self, look: &mut Look, high: bool) {
        self.apply_on(look, high, false);
    }

    pub(crate) fn apply_on(self, look: &mut Look, high: bool, acrylic: bool) {
        let dark = look.is_dark();
        let high = high || self.contrast == Contrast::High;
        let soft = self.contrast == Contrast::Soft && !high;
        let acrylic = acrylic && !high && self.material == Material::Blurred;
        if high || self.material == Material::Solid {
            look.sidebar_cover = 1.;
            look.launcher_cover = 1.;
        } else if acrylic {
            look.sidebar_cover = look.acrylic_cover;
        }
        let tone = |c: &mut Hsla| {
            let [h, s] = self.ground();
            let (h, s) = (h as f32 / 360., s as f32 / 200.);
            let offset = if high {
                -0.055
            } else if soft {
                0.055
            } else {
                0.
            };
            c.l = (c.l + if dark { offset } else { -offset }).clamp(0., 1.);
            if s > 0. {
                let light = luminance(*c);
                c.h = h;
                c.s = s;
                if !dark {
                    c.l = c.l.min(0.97);
                }
                // Yellow is far brighter than blue at the same lightness. A
                // colour somebody mixed is as bright as the grey it replaces.
                if self.tint.is_some() {
                    let (mut low, mut high) = (0., 1.);
                    for _ in 0..12 {
                        c.l = (low + high) / 2.;
                        if luminance(*c) < light {
                            low = c.l;
                        } else {
                            high = c.l;
                        }
                    }
                    if !dark {
                        c.l = c.l.min(0.98);
                    }
                }
            }
        };
        let t = &mut look.tone;
        let f = &mut look.fill;
        for c in [
            &mut t.well,
            &mut t.material,
            &mut t.raised,
            &mut t.overlay,
            &mut f.rest,
            &mut f.hover,
            &mut f.pressed,
            &mut f.on,
            &mut f.slab,
            &mut f.slab_hover,
        ] {
            tone(c);
        }
        let mut ground = if acrylic {
            // On black, light starts at 144 and dark reaches 67. With the
            // same desktop share, white adds at most 255 - 144 to either.
            let grey = if dark { 67. + (255. - 144.) } else { 144. };
            let base = grey_of(grey);
            base.blend(t.material.opacity(look.sidebar_cover))
        } else {
            t.well
        };
        for bg in [
            t.well,
            t.material,
            t.raised,
            t.overlay,
            f.rest,
            f.hover,
            f.on,
            t.raised.blend(f.slip),
        ] {
            if (luminance(bg) > luminance(ground)) == dark {
                ground = bg;
            }
        }
        let min = if high { 7. } else { 4.5 };
        let check = |c| readable(c, dark, ground, min);
        look.ink.primary = check(look.ink.primary);
        look.ink.secondary = readable(look.ink.secondary, dark, ground, min + 1.);
        look.ink.name = check(look.ink.name);
        look.ink.tertiary = check(look.ink.tertiary);
        if acrylic {
            look.ink.hint = check(look.ink.hint);
        }
        if high {
            look.focus = look.ink.primary;
            look.edge.level.base = 0.6;
            look.edge.raised.base = 0.6;
            look.edge.sunken.base = 0.6;
        }
        let accent = check(crate::tokens::accent_colour(self.accent, self.custom, dark));
        if self.accent == Accent::Graphite && self.custom.is_none() {
            // Plain ink. A link stays the colour everyone knows a link by.
            look.accent.text = check(look.accent.text);
            look.accent.solid = look.ink.primary;
        } else {
            look.accent.text = accent;
            look.accent.solid = accent;
        }
        look.accent.wash = accent.opacity(look.accent.wash.a);
        look.marked = accent.opacity(0.22);
        for tint in [
            &mut look.status.good,
            &mut look.status.wait,
            &mut look.status.bad,
        ] {
            tint.text = check(tint.text);
        }
        #[cfg(windows)]
        launcher_tint(look);
    }
}

/// A grey as the screen counts it, from 0 to 255.
fn grey_of(step: f32) -> Hsla {
    Hsla {
        l: step / 255.,
        ..gpui::black()
    }
}

/// The host brush supplies blur alone. Check the brightest desktop in dark
/// mode and the darkest in light mode, including the selected row.
#[cfg(windows)]
fn launcher_tint(look: &mut Look) {
    if look.launcher_cover >= 1. {
        return;
    }
    let mut veil = look.fill.launcher;
    let mut desktop = veil.alpha(1.);
    desktop.l = if look.is_dark() { 1. } else { 0. };
    let ink = [
        look.ink.primary,
        look.ink.name,
        look.ink.secondary,
        look.ink.tertiary,
        look.ink.hint,
        look.accent.text,
        look.status.good.text,
        look.status.wait.text,
        look.status.bad.text,
    ];
    for step in 0..10 {
        veil.a = 0.8 + step as f32 * 0.02;
        let ground = desktop.blend(veil);
        if [ground, ground.blend(look.fill.slip)]
            .into_iter()
            .all(|bg| ink.iter().all(|&text| ratio(bg, text) >= 4.5))
        {
            look.fill.launcher = veil;
            return;
        }
    }
    look.launcher_cover = 1.;
}

/// Keep a snapshot so removing or changing a saved copy never alters another space.
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Selection {
    pub name: Option<String>,
    pub recipe: Recipe,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Library {
    pub default: Selection,
    pub spaces: BTreeMap<String, Selection>,
    pub saved: BTreeMap<String, Recipe>,
    /// The person has picked a text size themselves.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub sized: bool,
}

impl Library {
    pub fn new(recipe: Recipe) -> Self {
        Self {
            default: Selection { name: None, recipe },
            spaces: BTreeMap::new(),
            saved: BTreeMap::new(),
            sized: false,
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        if raw.len() > 65_536 {
            return None;
        }
        let book: Self = toml::from_str(raw).ok()?;
        (book.saved.len() <= 32
            && book.saved.keys().all(|n| valid_name(n))
            && book.spaces.len() <= 128
            && book
                .spaces
                .values()
                .chain([&book.default])
                .all(|s| s.name.as_deref().is_none_or(valid_name)))
        .then_some(book)
    }

    pub fn encode(&self) -> Option<String> {
        toml::to_string(self).ok().filter(|s| s.len() <= 65_536)
    }

    pub fn current(&self, id: &str) -> &Selection {
        self.spaces.get(id).unwrap_or(&self.default)
    }
    /// What is put on: the chosen recipe, and large text where the computer
    /// asks for it and nobody has picked a size here.
    pub fn worn(&self, id: &str, large_text: bool) -> Recipe {
        let mut recipe = self.current(id).recipe;
        if large_text && !self.sized && recipe.text == Type::Regular {
            recipe.text = Type::Large;
        }
        recipe
    }

    pub fn choose_size(&mut self, id: &str, text: Type) {
        self.sized = true;
        self.adjust(id, |recipe| recipe.text = text);
    }

    /// A named choice keeps its source through edits, including across relaunch.
    pub fn source(&self, id: &str) -> (&str, Recipe) {
        let selection = self.current(id);
        let all = THEMES
            .into_iter()
            .chain(self.saved.iter().map(|(n, r)| (n.as_str(), *r)));
        all.clone()
            .find(|(n, _)| Some(*n) == selection.name.as_deref())
            .or_else(|| all.into_iter().find(|(_, r)| *r == selection.recipe))
            .unwrap_or(THEMES[0])
    }

    pub fn adjust(&mut self, id: &str, edit: impl FnOnce(&mut Recipe)) {
        let mut current = self.current(id).recipe;
        let name = self.source(id).0.to_owned();
        edit(&mut current);
        self.select(id, current, Some(name));
    }

    pub fn select(&mut self, id: &str, recipe: Recipe, name: Option<String>) {
        *self.spaces.get_mut(id).unwrap_or(&mut self.default) = Selection { recipe, name };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tokens::Mode;
    #[test]
    fn files_are_small_closed_and_inert() {
        let text = ThemeFile {
            name: "My paper".into(),
            theme: ORIGINAL,
        }
        .encode()
        .unwrap();
        assert_eq!(ThemeFile::parse(text.as_bytes()).unwrap().theme, ORIGINAL);
        let mut file = ThemeFile::parse(text.as_bytes()).unwrap();
        file.theme.custom = Some([255, 0, 127]);
        file.theme.tint = Some([359, 100]);
        file.theme.face = Face::Serif;
        assert_eq!(
            ThemeFile::parse(file.encode().unwrap().as_bytes())
                .unwrap()
                .theme,
            file.theme
        );
        for bad in [
            text.replace("graphite", "unknown"),
            format!("{text}custom = [0, 0, 256]"),
            format!("{text}custom = [1, 2, 3, 4]"),
            format!("{text}tint = [360, 40]"),
            format!("{text}tint = [20, 101]"),
            format!("{text}tint = [20]"),
            text.replace("My paper", "https://example.org"),
            text.replace("regular", "999"),
            format!("{text}\nscript = \"run\""),
            format!("{text}# link"),
            " ".repeat(2049),
        ] {
            assert!(ThemeFile::parse(bad.as_bytes()).is_none(), "{bad}");
        }
    }
    #[test]
    fn separate_spaces_keep_their_own_snapshot_after_removal_and_reopen() {
        let mut book = Library::new(ORIGINAL);
        let paper = THEMES[1].1;
        book.saved.insert("Notebook".into(), paper);
        book.spaces.insert("work".into(), book.default.clone());
        book.select("work", paper, Some("Notebook".into()));
        let mut next = Library::parse(&book.encode().unwrap()).unwrap();
        assert_eq!(next.current("work").name.as_deref(), Some("Notebook"));
        next.adjust("work", |r| r.text = Type::Small);
        let mut next = Library::parse(&next.encode().unwrap()).unwrap();
        assert_eq!(next.source("work"), ("Notebook", paper));
        assert_ne!(next.current("work").recipe, paper);
        next.adjust("work", |r| r.text = paper.text);
        next.saved.clear();
        assert_eq!(next.current("work").recipe, paper);
        assert_eq!(next.current("home").recipe, ORIGINAL);
        next.spaces.remove("work");
        assert_eq!(next.current("work").recipe, ORIGINAL);
    }
    #[test]
    fn a_size_picked_here_wins_over_the_computers_large_text() {
        let mut book = Library::new(ORIGINAL);
        assert_eq!(book.worn("home", true).text, Type::Large);
        assert_eq!(book.worn("home", false), ORIGINAL);
        book.choose_size("home", Type::Regular);
        let book = Library::parse(&book.encode().unwrap()).unwrap();
        assert_eq!(book.worn("home", true).text, Type::Regular);
    }
    #[cfg(windows)]
    #[test]
    fn launcher_text_reads_over_both_ends_of_the_desktop_range() {
        for mode in [Mode::Dark, Mode::Light] {
            let mut look = Look::new(mode);
            ORIGINAL.apply(&mut look, false);
            assert_eq!(look.launcher_cover, 0.);
            assert!(look.fill.launcher.a < 1.);
            for desktop in [gpui::black(), gpui::white()] {
                let ground = desktop.blend(look.fill.launcher);
                for bg in [ground, ground.blend(look.fill.slip)] {
                    for ink in [
                        look.ink.primary,
                        look.ink.secondary,
                        look.ink.tertiary,
                        look.ink.hint,
                        look.accent.text,
                        look.status.bad.text,
                    ] {
                        assert!(ratio(bg, ink) >= 4.5);
                    }
                }
            }
        }
    }

    #[test]
    fn text_reads_through_one_windows_wash() {
        for mode in [Mode::Light, Mode::Dark] {
            let mut plain = Look::new(mode);
            ORIGINAL.apply(&mut plain, false);
            let mut look = Look::new(mode);
            ORIGINAL.apply_on(&mut look, false, true);
            let wash = crate::material::Frame::of(&look).cover;
            assert!(wash.a > 0. && wash.a < 1.);
            assert_eq!(look.launcher_cover, plain.launcher_cover);
            // The wash alone must carry the usual text.
            let ink = plain.ink;
            let start = if look.is_dark() { 67. } else { 144. };
            for desktop in 0..=255 {
                let grey = start + 111. * desktop as f32 / 255.;
                let bg = grey_of(grey).blend(wash);
                for text in [
                    ink.primary,
                    ink.name,
                    ink.secondary,
                    ink.tertiary,
                    ink.hint,
                    look.accent.text,
                    look.status.good.text,
                    look.status.wait.text,
                    look.status.bad.text,
                ] {
                    assert!(ratio(bg, text) >= 4.5, "{mode:?} {desktop} {text:?}");
                }
            }
        }
    }

    #[test]
    fn acrylic_leaves_solid_and_high_contrast_looks_alone() {
        for mode in [Mode::Light, Mode::Dark] {
            let solid = Recipe {
                material: Material::Solid,
                ..ORIGINAL
            };
            let high = Recipe {
                contrast: Contrast::High,
                ..ORIGINAL
            };
            for (recipe, system) in [(solid, false), (high, false), (ORIGINAL, true)] {
                let mut look = Look::new(mode);
                recipe.apply_on(&mut look, system, true);
                assert_eq!(look.sidebar_cover, 1.);
                assert_eq!(look.launcher_cover, 1.);
            }
        }
    }

    #[test]
    fn text_survives_every_surface_and_extreme() {
        for mode in [Mode::Dark, Mode::Light] {
            for recipe in THEMES
                .map(|(_, r)| r)
                .into_iter()
                .chain(
                    [[0; 3], [255; 3], [0, 255, 0], [0, 0, 255]].map(|rgb| Recipe {
                        custom: Some(rgb),
                        ..ORIGINAL
                    }),
                )
                .chain((0..12).flat_map(|i| {
                    [40, 100].map(|depth| Recipe {
                        tint: Some([i * 30, depth]),
                        custom: Some([200, 40, i as u8 * 20]),
                        ..ORIGINAL
                    })
                }))
            {
                for &warmth in Warmth::ALL {
                    for &contrast in Contrast::ALL {
                        let mut l = Look::new(mode);
                        Recipe {
                            warmth,
                            contrast,
                            ..recipe
                        }
                        .apply(&mut l, false);
                        for bg in [
                            l.tone.well,
                            l.tone.material,
                            l.tone.raised,
                            l.tone.overlay,
                            l.fill.rest,
                            l.fill.hover,
                            l.fill.on,
                            l.tone.raised.blend(l.fill.slip),
                        ] {
                            for ink in [
                                l.ink.primary,
                                l.ink.secondary,
                                l.ink.tertiary,
                                l.accent.text,
                                l.status.good.text,
                                l.status.wait.text,
                                l.status.bad.text,
                            ] {
                                assert!(
                                    ratio(bg, ink)
                                        >= if contrast == Contrast::High { 7. } else { 4.5 },
                                    "{mode:?} {recipe:?} {bg:?} {ink:?}"
                                );
                            }
                        }
                        // What is written on a colour, not on the ground.
                        let page = l.tone.raised;
                        for (name, bg, ink) in [
                            ("slab", l.fill.slab, l.ink.primary),
                            ("slab", l.fill.slab_hover, l.ink.primary),
                            ("marked", page.blend(l.marked), l.ink.primary),
                            ("wash", page.blend(l.accent.wash), l.ink.primary),
                            ("solid", l.accent.solid, l.tone.well),
                        ] {
                            assert!(
                                ratio(bg, ink) >= 4.5,
                                "{name} {} {mode:?} {recipe:?}",
                                ratio(bg, ink)
                            );
                        }
                    }
                }
            }
        }
    }
}
