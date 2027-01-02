//! A sky printed in dots: what an hour does to the clouds.

use zephium_ui::parts::dots::{order, Dot, Screen, EVERY};

use super::clouds::{Map, Moon, HORIZON, TALL, WIDE};
use super::hour::Hour;

/// The largest dot: a hair of ground stays between two of them.
const MOST: f32 = 0.95;

/// What a sky is made for. The same is never made twice.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Want {
    pub columns: u32,
    pub rows: u32,
    /// Which of the skies, one for every workspace.
    pub kind: u32,
    pub hour: Hour,
    pub light: bool,
    /// What stands over it and wants it calm: the words and the tools.
    pub words: Calm,
    pub tools: Calm,
}

/// A round place, in dots: its middle, counted from the middle and the top,
/// and half its size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Calm {
    pub down: f32,
    pub half: (f32, f32),
}

/// A sky, with every dot as large as it gets.
pub(super) struct Print {
    columns: u32,
    rows: u32,
    dots: Vec<Dot>,
}

type Color = [f32; 3];

fn rgb(r: u8, g: u8, b: u8) -> Color {
    [r, g, b].map(|c| f32::from(c) / 255.)
}

fn mix(a: Color, b: Color, part: f32) -> Color {
    std::array::from_fn(|i| lerp(a[i], b[i], part))
}

/// Through three colours, the second of them halfway.
fn through(a: Color, b: Color, c: Color, part: f32) -> Color {
    let part = part.clamp(0., 1.) * 2.;
    if part < 1. {
        mix(a, b, part)
    } else {
        mix(b, c, part - 1.)
    }
}

fn lerp(a: f32, b: f32, part: f32) -> f32 {
    a + (b - a) * part
}

/// 0 before `a`, 1 after `b`, softly.
pub(super) fn soft(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0., 1.);
    t * t * (3. - 2. * t)
}

/// A hill around 0, `wide` to each side.
fn hill(x: f32, wide: f32) -> f32 {
    (-(x / wide).powi(2)).exp()
}

/// A number from 0 to 1 that always belongs to one place.
fn chance(x: u32, y: u32, more: u32) -> f32 {
    let mut n =
        x.wrapping_mul(0x9E37_79B1) ^ y.wrapping_mul(0x85EB_CA77) ^ more.wrapping_mul(0xC2B2_AE3D);
    n = (n ^ (n >> 15)).wrapping_mul(0x2C1B_3C6D);
    n = (n ^ (n >> 12)).wrapping_mul(0x297A_2D39);
    (n ^ (n >> 15)) as f32 / u32::MAX as f32
}

/// The same, softly from one place to the next.
fn cloudy(x: f32, y: f32, more: u32) -> f32 {
    let mut sum = 0.;
    let (mut x, mut y, mut much) = (x, y, 0.5);
    for turn in 0..4 {
        let (i, j) = (x.floor(), y.floor());
        let (u, v) = (soft(0., 1., x - i), soft(0., 1., y - j));
        let at = |a: f32, b: f32| chance((i + a) as u32, (j + b) as u32, more + turn);
        sum += much
            * lerp(
                lerp(at(0., 0.), at(1., 0.), u),
                lerp(at(0., 1.), at(1., 1.), u),
                v,
            );
        (x, y, much) = (x * 2.03 + 1.7, y * 2.03 + 9.2, much / 2.);
    }
    sum / 0.94
}

/// The three a sky goes through. Around the turn of one into the next both
/// are there.
#[derive(Clone, Copy, Debug, PartialEq)]
enum When {
    Day,
    Gold,
    Night,
}

/// The lights that fall on the clouds then. Seen in a mirror, what comes from
/// the left comes from the right.
fn lights(when: When, hour: &Hour, mirrored: bool) -> [(&'static str, f32); 3] {
    let late = match when {
        When::Night => soft(0.35, 0.65, hour.night),
        _ => soft(0.35, 0.65, hour.day),
    };
    let late = if mirrored { 1. - late } else { late };
    let (first, second, much, above) = match when {
        When::Day => ("forenoon", "afternoon", 0.42, 0.62),
        When::Gold => ("dawn", "dusk", 0.82, 0.34),
        When::Night => ("moonrise", "moonset", 0.72, 0.42),
    };
    [
        (first, much * (1. - late)),
        (second, much * late),
        // The open sky lights them too, from above.
        ("noon", above),
    ]
}

/// What the clouds are at one dot.
#[derive(Clone, Copy)]
struct Here {
    light: f32,
    cover: f32,
    /// How far away they are, from 0 to 1.
    far: f32,
    thin: f32,
    strands: f32,
}

/// One dot, and where it lies.
struct Place {
    x: u32,
    y: u32,
    u: f32,
    v: f32,
    /// How far above the horizon, 1 at the very top.
    up: f32,
    words: f32,
    tools: f32,
}

struct Scene {
    sun: (f32, f32),
    moon: (f32, f32),
    age: f32,
    face: Option<Moon>,
    tall: f32,
}

const ACROSS: f32 = WIDE as f32 / TALL as f32;

impl Scene {
    fn of(want: &Want, tall: f32, seen: (f32, f32)) -> Self {
        let height = want.hour.height();
        let day = want.hour.day.clamp(-0.08, 1.08);
        let night = want.hour.night;
        // Both keep clear of the words in the middle: the moon is at their
        // left before midnight and at their right after it.
        let across = |part: f32| seen.0 + (seen.1 - seen.0) * part;
        Self {
            sun: (
                across(0.5 + 0.66 * (day - 0.5)),
                0.66 - height.max(-8.) / 90. * 1.2,
            ),
            moon: (
                across(if night < 0.5 {
                    0.15 + 0.16 * night
                } else {
                    0.69 + 0.16 * night
                }),
                0.20 + 0.20 * (night - 0.5).abs(),
            ),
            age: want.hour.moon,
            face: Moon::read(),
            tall,
        }
    }

    /// How far a place is from another, in parts of the sky's height.
    fn from(&self, p: &Place, at: (f32, f32), flat: f32) -> f32 {
        ((p.u - at.0) * ACROSS).hypot((p.v - at.1) * flat)
    }

    /// The sun itself, while it is low.
    fn sun_disc(&self, p: &Place, h: &Here) -> f32 {
        let away = self.from(p, self.sun, 1.);
        ((0.055 - away) * self.tall + 0.5).clamp(0., 1.) * (1. - h.cover)
    }

    /// What stays of a tone under the words and the tools.
    fn calmed(p: &Place, tone: f32) -> f32 {
        tone * (1. - 0.85 * p.words) * (1. - 0.92 * p.tools)
    }

    /// The dark look: a dot is light, and what is dark has none.
    fn on_dark(&self, when: When, p: &Place, h: &Here) -> (Color, f32) {
        match when {
            When::Day => self.day(p, h),
            When::Gold => self.gold(p, h),
            When::Night => self.night(p, h),
        }
    }

    fn day(&self, p: &Place, h: &Here) -> (Color, f32) {
        let depth = lerp(1., 0.42, h.far);
        let lit = ((h.light - 0.20 * h.cover) / 0.80).clamp(0., 1.).powf(1.15);
        let cloud = (lit * 1.08 * depth)
            .min(1.)
            .max(h.light.clamp(0., 0.45) * h.cover * 0.34 * depth);
        let deep = 1. - 0.90 * soft(HORIZON + 0.03, 1., p.v);
        let sky = (0.030 + 0.30 * (1. - p.up).powf(2.1)) * deep * (1. - h.cover);
        let thin = (h.thin * 0.50).max(h.strands * 0.26) * (1. - h.cover);
        let tone = cloud.max(sky) + thin * 0.8;
        let blue = mix(
            rgb(70, 112, 170),
            rgb(104, 156, 214),
            (sky * 3.4).clamp(0., 1.),
        );
        let white = through(
            rgb(108, 138, 178),
            rgb(176, 198, 226),
            rgb(250, 250, 248),
            cloud * 1.5,
        );
        let part = ((cloud + thin) / tone.max(1e-3)).clamp(0., 1.);
        (mix(blue, white, part), Self::calmed(p, tone))
    }

    fn gold(&self, p: &Place, h: &Here) -> (Color, f32) {
        let away = self.from(p, self.sun, 1.2);
        let near = hill(away, 0.55);
        let depth = lerp(1., 0.46, h.far);
        let lit = ((h.light - 0.20 * h.cover) / 0.78).clamp(0., 1.).powf(1.15);
        let shade = h.light.clamp(0., 0.42) * h.cover * 0.24 * (0.4 + near);
        let cloud = (lit * 0.86 * (0.40 + near)).min(1.).max(shade) * depth;
        let low = 1. - 0.80 * soft(HORIZON, 1., p.v);
        let glow = low
            * (0.86 * (-(away / 0.21).powf(1.25)).exp()
                + 0.30 * (-(away / 0.62).powf(1.6)).exp() * hill(p.v - HORIZON, 0.17));
        // Blue and gold don't mix in the sky: one gives way to the other.
        let blue = (0.022 + 0.10 * (1. - p.up).powf(2.4))
            * (1. - (glow * 3.).min(1.))
            * (1. - 0.9 * soft(HORIZON + 0.03, 1., p.v));
        let sky = (glow + blue) * (1. - h.cover);
        let thin = (h.thin * 0.60 * (0.3 + near)).max(h.strands * 0.34 * near) * (1. - h.cover);
        let disc = self.sun_disc(p, h);
        let tone = (cloud.max(sky) + thin * 0.8).max(disc);
        let warm = mix(rgb(214, 156, 108), rgb(255, 206, 138), (glow * 1.9).min(1.));
        let air = mix(rgb(96, 120, 150), warm, glow / (glow + blue).max(1e-4));
        let dim = mix(rgb(88, 112, 146), rgb(150, 118, 98), near * 0.8);
        let bright = mix(
            rgb(178, 186, 202),
            rgb(255, 222, 180),
            (near * 1.15).min(1.),
        );
        let part = ((cloud + thin) / tone.max(1e-3)).clamp(0., 1.);
        let color = mix(air, mix(dim, bright, (cloud * 1.5).min(1.)), part);
        (mix(color, rgb(255, 244, 222), disc), Self::calmed(p, tone))
    }

    fn night(&self, p: &Place, h: &Here) -> (Color, f32) {
        let away = self.from(p, self.moon, 1.);
        let turn = (self.age * std::f32::consts::TAU).cos();
        let full = 0.72 - 0.28 * turn;
        // What lies near the moon is lit by it. The rest is only there.
        let near = hill(away, 0.62);
        let depth = lerp(1., 0.34, h.far);
        let lit = ((h.light - 0.20 * h.cover) / 0.78).clamp(0., 1.).powf(1.15);
        let cloud = (lit * 0.84 * (0.40 + near) * depth).min(1.) * full.powf(0.4);
        let cloud = cloud.max(h.light.clamp(0., 0.4) * h.cover * 0.20 * (0.35 + near) * depth);
        let sky = 0.030
            + 0.055 * (1. - p.up).powi(3) * (1. - soft(HORIZON, HORIZON + 0.10, p.v))
            + 0.040 * hill(p.v - HORIZON, 0.05);
        // The air around it shines on the side that is lit.
        let side = -(self.age - 0.5).signum() * (turn * 0.5 + 0.5) * 0.10;
        let lit_side = self.from(p, (self.moon.0 + side / ACROSS, self.moon.1), 1.);
        let wide = self.from(p, (self.moon.0 + side * 2. / ACROSS, self.moon.1), 1.);
        let halo = (0.34 * (-(lit_side - 0.05).max(0.) / 0.045).exp()
            + 0.13 * (-(wide / 0.30).powf(1.5)).exp())
            * full;
        let thin = (h.thin * 0.62 * (0.25 + near)).max(h.strands * (0.08 + 0.12 * near));
        let mut tone = cloud.max((sky + halo + thin * 0.62) * (1. - h.cover));
        let mut color = through(
            rgb(104, 128, 166),
            rgb(150, 178, 216),
            rgb(226, 234, 246),
            tone * 1.5,
        );
        let radius = MOON * self.tall;
        let (u, v) = (
            (p.u - self.moon.0) * ACROSS * self.tall / radius,
            (p.v - self.moon.1) * self.tall / radius,
        );
        let mut over = false;
        if let Some(face) = self.face.as_ref().filter(|_| u.hypot(v) < 1.1) {
            let here = face.at(u, v, radius, self.age);
            over = here.disc > 0.;
            // The wind draws its strands across it.
            let clear = 1. - (h.strands * 0.95 + h.cover).clamp(0., 1.) * 0.80;
            // The thinner it is, the more the earth lights the rest of it,
            // and the brighter its edge stands against that.
            let new = turn.max(0.);
            let day = (here.lit.powf(0.72 - 0.30 * new) * (1.1 + 0.3 * new)).min(1.);
            let seas = ((here.ash - 0.28) / 0.60).clamp(0., 1.);
            // Its dark side ends in a line of its own against the night.
            let edge = soft(0.90, 0.99, u.hypot(v)) * (0.10 + 0.14 * new);
            let ash = (0.04 + 0.16 * new) + (0.07 + 0.20 * new) * seas + edge;
            let moon = day + ash * (1. - (here.lit * 3.).min(1.));
            tone =
                tone * (1. - here.disc) + here.disc * (moon * clear + thin * 0.55 * (1. - clear));
            color = mix(
                color,
                rgb(248, 249, 252),
                here.disc * (here.lit * 2.).min(1.),
            );
        }
        let free = !over
            && h.cover < 0.04
            && p.words < 0.25
            && away > 0.17
            && h.strands < 0.25
            && h.thin < 0.3;
        if free && let Some(star) = Self::star(p, turn.max(0.)) {
            return star;
        }
        (color, Self::calmed(p, tone))
    }

    /// Many faint ones, few that are bright, and fewer the nearer the horizon.
    /// The less moon there is, the more of them are seen.
    fn star(p: &Place, dark: f32) -> Option<(Color, f32)> {
        let way = hill((p.u - 0.16) * 1.1 + (p.v - 0.02) * 0.9 - 0.20, 0.13)
            * ((cloudy(p.u * 9., p.v * 9., 4) - 0.3) * 2.2).clamp(0., 1.);
        if chance(p.x, p.y, 21) > (0.0034 + 0.020 * way) * (1. + dark) * p.up.powf(1.5) {
            return None;
        }
        let bright = chance(p.x, p.y, 22);
        let size = match bright {
            b if b > 0.985 => 1.,
            b if b > 0.90 => 0.80,
            b if b > 0.62 => 0.58,
            _ => 0.40,
        };
        let part = if bright > 0.985 {
            1.
        } else {
            0.45 + 0.5 * bright
        };
        let size = f32::powi(size, 2);
        Some((mix(rgb(120, 140, 176), rgb(240, 245, 255), part), size))
    }

    /// The light look: the ground is paper, a dot is ink, and what the sun
    /// falls on is white.
    fn on_light(&self, when: When, p: &Place, h: &Here) -> (Color, f32) {
        let lit = h.light / h.cover.max(0.25);
        let open = 1. - h.cover;
        let deep = 1. - 0.94 * soft(HORIZON + 0.02, 0.98, p.v);
        let band = hill((p.up - 0.06).clamp(0., 1.), 0.40);
        let much = match when {
            When::Day => 0.66,
            When::Gold => 0.44,
            When::Night => 0.60,
        };
        let mut sky = much * band * (1. - 0.62 * p.words) * deep * (1. - 0.95 * p.tools);
        sky = sky.max(0.018 * (1. - p.words));
        let (pale, full) = match when {
            When::Night => (rgb(128, 160, 202), rgb(74, 112, 166)),
            _ => (rgb(128, 178, 238), rgb(82, 142, 224)),
        };
        let mut blue = mix(pale, full, (sky / 0.6).min(1.));
        let mut white = ((lit - 0.36) * 1.5).clamp(0., 1.) * h.cover * (1. - 0.45 * h.far);
        let mut shade = ((0.80 - lit) * 1.25).clamp(0., 1.).powf(1.35)
            * h.cover
            * lerp(0.66, 0.26, h.far)
            * (1. - 0.75 * p.tools);
        let mut dim = mix(rgb(126, 156, 204), rgb(164, 188, 222), h.far);
        let thin = (h.thin * 0.95).max(h.strands * 0.7).min(1.) * open;
        let mut shines = [1.; 3];
        match when {
            When::Day => {}
            When::Night => {
                dim = mix(rgb(92, 122, 166), rgb(146, 168, 200), h.far);
                shade *= 1.15;
            }
            When::Gold => {
                let away = self.from(p, self.sun, 1.2);
                let near = hill(away, 0.5);
                let glow = 0.66
                    * (-(away / 0.36).powf(1.5)).exp()
                    * (1. - 0.8 * soft(HORIZON, 1., p.v))
                    * (1. - 0.5 * p.words);
                sky = (sky * (1. - (glow * 2.6).min(1.))).max(glow);
                let warm = mix(rgb(250, 206, 160), rgb(244, 164, 92), (glow * 1.7).min(1.));
                blue = mix(blue, warm, (glow * 3.2 - 0.15).clamp(0., 1.));
                let warm = mix(rgb(134, 156, 194), rgb(204, 166, 142), near * 0.8);
                dim = mix(warm, rgb(190, 190, 204), h.far * 0.5);
                shines = mix(shines, rgb(255, 240, 220), near);
                let disc = self.sun_disc(p, h);
                sky = sky.max(disc * 0.92);
                blue = mix(blue, rgb(243, 146, 74), disc);
            }
        }
        let mut ink = sky * open * (1. - thin) + shade;
        white = white.max(thin * 0.75) * (1. - 0.5 * p.words);
        let mut color = if shade > sky * open { dim } else { blue };
        if when == When::Night {
            let radius = MOON * self.tall;
            let u = (p.u - self.moon.0) * ACROSS * self.tall / radius;
            let v = (p.v - self.moon.1) * self.tall / radius;
            if let Some(face) = self.face.as_ref().filter(|_| u.hypot(v) < 1.1) {
                let here = face.at(u, v, radius, self.age);
                let seen = here.disc * (1. - (h.strands * 0.95 + h.cover).clamp(0., 1.) * 0.8);
                let lit = (here.lit.powf(0.72) * 1.5 - 0.25).clamp(0., 1.);
                white = white * (1. - here.disc) + seen * lit;
                ink = ink * (1. - here.disc) + seen * (0.52 - 0.30 * here.ash) * (1. - lit);
                if here.disc > 0.5 {
                    color = rgb(104, 136, 182);
                }
            }
        }
        let over = white * 1.1 - ink;
        if over > 0. {
            (shines, over)
        } else {
            (color, -over)
        }
    }
}

/// How large the moon is, as a part of the sky's height: half of it.
const MOON: f32 = 0.118;

impl Print {
    pub fn of(want: &Want) -> Option<Self> {
        let Want { columns, rows, .. } = *want;
        let (kind, mirrored) = (want.kind / 2, want.kind % 2 == 1);
        let map = |name| Map::of(kind, &[(name, 1.)]);
        let (cover, air, thin) = (map("cover")?, map("air")?, map("thin")?);
        let strands = map("strands")?;
        // The clouds fill the window and stand on its lower edge.
        let near = (columns as f32 / WIDE as f32).max(rows as f32 / TALL as f32);
        let left = (WIDE as f32 - columns as f32 / near) / 2.;
        let top = TALL as f32 - rows as f32 / near;
        let seen = (left / WIDE as f32, 1. - left / WIDE as f32);
        let scene = Scene::of(want, TALL as f32 * near, seen);
        let height = want.hour.height();
        let risen = soft(-8., -1., height);
        let high = soft(10., 26., height);
        let whens = [
            (When::Night, 1. - risen),
            (When::Gold, risen * (1. - high)),
            (When::Day, risen * high),
        ];
        let whens: Vec<_> = whens
            .into_iter()
            .filter(|(_, much)| *much > 0.01)
            .filter_map(|(when, much)| {
                let light = Map::light(kind, &lights(when, &want.hour, mirrored))?;
                Some((when, much, light))
            })
            .collect();
        let steps = if want.light { 9. } else { 10. };
        let calm = |calm: &Calm, x: u32, y: u32, (from, to): (f32, f32)| {
            let across = (x as f32 - columns as f32 / 2.) / calm.half.0;
            1. - soft(from, to, across.hypot((y as f32 - calm.down) / calm.half.1))
        };
        let mut dots = Vec::with_capacity((columns * rows) as usize);
        for y in 0..rows {
            for x in 0..columns {
                let sx = left + (x as f32 + 0.5) / near - 0.5;
                let sy = top + (y as f32 + 0.5) / near - 0.5;
                let mx = if mirrored { (WIDE - 1) as f32 - sx } else { sx };
                let covered = cover.at(mx, sy);
                let here = Here {
                    light: 0.,
                    cover: covered,
                    far: (air.at(mx, sy) / covered.max(0.05) / 0.68).clamp(0., 1.),
                    thin: thin.at(mx, sy),
                    strands: strands.at(mx, sy),
                };
                let v = (sy + 0.5) / TALL as f32;
                let place = Place {
                    x,
                    y,
                    u: (sx + 0.5) / WIDE as f32,
                    v,
                    up: ((HORIZON - v) / HORIZON).clamp(0., 1.),
                    words: calm(&want.words, x, y, (0.5, 1.55)),
                    tools: calm(&want.tools, x, y, (0.4, 2.2)),
                };
                let (mut color, mut tone) = ([0.; 3], 0.);
                for (when, much, light) in &whens {
                    let here = Here {
                        light: light.at(mx, sy),
                        ..here
                    };
                    let (ink, strong) = match want.light {
                        true => scene.on_light(*when, &place, &here),
                        false => scene.on_dark(*when, &place, &here),
                    };
                    let strong = strong * much;
                    color = std::array::from_fn(|i| color[i] + ink[i] * strong);
                    tone += strong;
                }
                let color = color.map(|c| c / tone.max(1e-4));
                // In steps, and between two of them the canvas's own dots come
                // first. An edge breaks up into single ones.
                let edge = (1. - (covered - 0.45).abs() / 0.45).clamp(0., 1.);
                let loose = (edge * (1. - here.far * 0.5) * 1.1).min(0.85);
                let turn = lerp(order(x, y), chance(x, y, 5), loose);
                let tone = ((tone.clamp(0., 1.) * steps + turn).floor() / steps).min(1.);
                dots.push(Dot {
                    rgb: color.map(|c| (c.clamp(0., 1.) * 255.).round() as u8),
                    size: tone.sqrt() * MOST,
                });
            }
        }
        Some(Self {
            columns,
            rows,
            dots,
        })
    }

    /// The sky `gone` of the way to the bare canvas, in a wave from `from`, a
    /// place in parts of the whole. The finest dots go first.
    pub fn show(&self, gone: f32, from: (f32, f32)) -> Screen {
        const FAR: f32 = 0.55;
        const FINE: f32 = 0.45;
        let (wide, tall) = (self.columns as f32, self.rows as f32);
        let whole = wide.hypot(tall);
        let part = gone * (1. + FAR + FINE);
        let ranks: [f32; (EVERY * EVERY) as usize] =
            std::array::from_fn(|i| FINE * order(i as u32 % EVERY, i as u32 / EVERY));
        Screen::print(self.columns, self.rows, |x, y| {
            let mut dot = self.dots[(y * self.columns + x) as usize];
            if gone <= 0. || dot.size <= 0. {
                return dot;
            }
            let away = (x as f32 - from.0 * wide).hypot(y as f32 - from.1 * tall) / whole;
            let rank = ranks[((y % EVERY) * EVERY + x % EVERY) as usize];
            dot.size *= 1. - soft(0., 1., part - away.min(1.) * FAR - rank);
            dot
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn want(day: f32, kind: u32, light: bool) -> Want {
        Want {
            columns: 120,
            rows: 80,
            kind,
            hour: Hour {
                day,
                night: 0.6,
                moon: 0.8,
            },
            light,
            words: Calm {
                down: 30.,
                half: (30., 10.),
            },
            tools: Calm {
                down: 76.,
                half: (20., 5.),
            },
        }
    }

    #[test]
    fn a_sky_has_every_dot_at_every_hour_and_leaves_none_behind() {
        for day in [-0.05, 0.1, 0.5, 1.02, 1.5] {
            for (kind, light) in [(0, false), (3, true), (4, false), (5, true)] {
                let print = Print::of(&want(day, kind, light)).expect("the clouds are there");
                assert_eq!(print.dots.len(), 120 * 80);
                assert!(print.dots.iter().any(|dot| dot.size > 0.5), "{day} {kind}");
            }
        }
    }
}
