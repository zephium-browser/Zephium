//! What a sky is made of, as it comes with the app: shaped and lit once, from
//! every side the sun and the moon can stand at.

/// The size of every map, and the height its horizon lies at.
pub const WIDE: usize = 640;
pub const TALL: usize = 400;
pub const HORIZON: f32 = 0.72;
/// How bright the brightest light in a map is.
const BRIGHT: f32 = 1.4;

macro_rules! maps {
    ($($name:literal),*) => {
        fn bytes(of: u32, name: &str) -> &'static [u8] {
            match (of, name) {
                $(
                    (0, $name) => include_bytes!(concat!("../../../assets/sky/0-", $name, ".jpg")),
                    (1, $name) => include_bytes!(concat!("../../../assets/sky/1-", $name, ".jpg")),
                    (_, $name) => include_bytes!(concat!("../../../assets/sky/2-", $name, ".jpg")),
                )*
                _ => &[],
            }
        }
    };
}

maps!(
    "cover",
    "air",
    "thin",
    "strands",
    "dawn",
    "forenoon",
    "noon",
    "afternoon",
    "dusk",
    "moonrise",
    "moonset"
);

/// Something between two values, in a map of so many across.
fn between(x: f32, y: f32, (wide, tall): (usize, usize), at: impl Fn(usize) -> f32) -> f32 {
    let x = x.clamp(0., (wide - 1) as f32 - 0.001);
    let y = y.clamp(0., (tall - 1) as f32 - 0.001);
    let (i, j) = (x as usize, y as usize);
    let (u, v) = (x - i as f32, y - j as f32);
    let row = |j: usize| {
        let first = j * wide + i;
        at(first) + (at(first + 1) - at(first)) * u
    };
    row(j) + (row(j + 1) - row(j)) * v
}

pub struct Map(Vec<f32>);

impl Map {
    /// Several laid over each other, each as strong as it says.
    pub fn of(kind: u32, parts: &[(&str, f32)]) -> Option<Self> {
        let mut whole = vec![0.; WIDE * TALL];
        for (name, much) in parts.iter().filter(|(_, much)| *much > 0.) {
            let map = image::load_from_memory(bytes(kind, name))
                .ok()?
                .into_luma8();
            if map.dimensions() != (WIDE as u32, TALL as u32) {
                return None;
            }
            for (sum, here) in whole.iter_mut().zip(map.as_raw()) {
                *sum += f32::from(*here) / 255. * much;
            }
        }
        Some(Self(whole))
    }

    /// The light of several sides together.
    pub fn light(kind: u32, parts: &[(&str, f32)]) -> Option<Self> {
        let mut map = Self::of(kind, parts)?;
        map.0.iter_mut().for_each(|here| *here *= BRIGHT);
        Some(map)
    }

    pub fn at(&self, x: f32, y: f32) -> f32 {
        between(x, y, (WIDE, TALL), |i| self.0[i])
    }
}

/// The moon, with its seas and craters.
pub struct Moon {
    /// How bright its ground is, and how steep across and down.
    ground: [Vec<f32>; 3],
    side: usize,
}

/// A place on it.
pub struct OnMoon {
    /// How much of this place it takes.
    pub disc: f32,
    /// What the sun lights, and what it would if it stood behind us.
    pub lit: f32,
    pub ash: f32,
}

impl Moon {
    pub fn read() -> Option<Self> {
        let map = image::load_from_memory(include_bytes!("../../../assets/sky/moon.png"));
        let map = map.ok()?.into_rgb8();
        let channel = |n: usize, from: f32, by: f32| {
            let all = map
                .pixels()
                .map(move |p| (f32::from(p[n]) / 255. - from) * by);
            all.collect()
        };
        Some(Self {
            ground: [
                channel(0, 0., 1.2),
                channel(1, 0.5, 8.),
                channel(2, 0.5, 8.),
            ],
            side: map.width() as usize,
        })
    }

    /// At `u` and `v` from its middle, where its edge is 1, `radius` dots large.
    pub fn at(&self, u: f32, v: f32, radius: f32, age: f32) -> OnMoon {
        let away = u.hypot(v);
        let disc = ((1. - away) * radius + 0.5).clamp(0., 1.);
        if disc <= 0. {
            return OnMoon {
                disc,
                lit: 0.,
                ash: 0.,
            };
        }
        let half = self.side as f32 / 2.;
        let (x, y) = ((u + 1.) * half - 0.5, (v + 1.) * half - 0.5);
        let ground = |n: usize| between(x, y, (self.side, self.side), |i| self.ground[n][i]);
        let near = (1. - away * away).max(0.).sqrt();
        let (sun, _) = (age * std::f32::consts::TAU).sin_cos();
        let behind = -(age * std::f32::consts::TAU).cos();
        const DEEP: f32 = 0.34;
        let (nx, ny, nz) = (u - ground(1) * DEEP, v - ground(2) * DEEP, near + 0.02);
        let faces = (nx * sun + nz * behind) / (nx * nx + ny * ny + nz * nz).sqrt();
        let day = super::print::soft(-0.05, 0.10, u * sun + near * behind);
        let bright = ground(0);
        OnMoon {
            disc,
            lit: (faces * 1.5 + 0.02).clamp(0., 1.).powf(0.62) * bright * day,
            ash: bright * (0.55 + 0.45 * near),
        }
    }
}
