//! The pages that look out of a folder. The renderer can't turn a picture, so
//! each is turned once, at the size it is seen, away from the window's thread.
//! With them comes the light they leave on the folder's front: the same
//! pages, so small that drawing them large again is a soft blur.

use std::sync::Arc;

use gpui::{px, App, AppContext as _, ElementId, Entity, Pixels, RenderImage, Task, Window};
use image::{Frame, RgbaImage};

use crate::movement::Spring;
use crate::tokens::{motion, radius, ActiveLook as _};

/// How each lies, in degrees: the first in the middle, and one at each side.
const TURNED: [f32; 3] = [0., -6., 7.];
/// Two that lie side by side.
const PAIR: [f32; 2] = [-4., 5.];
/// Across, as a part of the folder, and down, as a part of that.
const WIDE: f32 = 0.44;
const SHAPE: f32 = 0.86;
/// How large a mark stands on its paper, as a part of its height.
const MARK: f32 = 0.34;
/// How far its shadow goes, in corners of it.
const SHADE: f32 = 2.4;
/// The light on the front, in pixels.
const LIGHT: (u32, u32) = (20, 10);

/// What is drawn of them now.
pub(super) struct Papers {
    pub pages: Vec<Arc<RenderImage>>,
    pub light: Option<Arc<RenderImage>>,
    /// Each picture with the room it needs to be turned in, and how high the
    /// page in it is.
    pub size: (Pixels, Pixels),
    pub flat: Pixels,
    /// How far they have come out.
    pub out: f32,
}

type Key = (Vec<gpui::ImageId>, u32, bool);
type Page = Arc<RenderImage>;

struct Kept {
    of: Key,
    pages: Vec<Arc<RenderImage>>,
    light: Option<Arc<RenderImage>>,
    out: Spring,
    making: Option<Task<()>>,
}

impl Papers {
    pub fn of(
        id: &ElementId,
        pages: Vec<Page>,
        wide: Pixels,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<Self> {
        if pages.is_empty() {
            return None;
        }
        let scale = window.scale_factor();
        let page = f32::from(wide) * WIDE * scale;
        let ids = pages.iter().map(|page| page.id).collect();
        let key: Key = (ids, page.round() as u32, cx.look().is_dark());
        let kept: Entity<Kept> = window.use_keyed_state((id.clone(), "papers"), cx, |_, cx| {
            cx.on_release(|kept: &mut Kept, cx| kept.give_back(cx))
                .detach();
            Kept {
                of: Default::default(),
                pages: Vec::new(),
                light: None,
                out: Spring::at(0., motion::open()),
                making: None,
            }
        });
        if kept.read(cx).of != key {
            kept.update(cx, |kept, cx| kept.make(key, pages, page, scale, cx));
        }
        let (now, reduce) = (cx.background_executor().now(), cx.look().reduce_motion);
        let (papers, moving) = kept.update(cx, |kept, _| {
            let there = !kept.pages.is_empty();
            kept.out
                .aim(f32::from(u8::from(there)), motion::open(), reduce);
            let moving = kept.out.step(now);
            let size = kept.pages.first().map(|page| page.size(0));
            let size = size.unwrap_or_default();
            let of = |side: gpui::DevicePixels| px(i32::from(side) as f32 / scale);
            let papers = Papers {
                pages: kept.pages.clone(),
                light: kept.light.clone(),
                size: (of(size.width), of(size.height)),
                flat: wide * WIDE * SHAPE,
                out: kept.out.value(),
            };
            (papers, moving)
        });
        if moving {
            window.request_animation_frame();
        }
        Some(papers)
    }
}

impl Kept {
    fn give_back(&mut self, cx: &mut App) {
        let light = self.light.take();
        for picture in self.pages.drain(..).chain(light) {
            cx.drop_image(picture, None);
        }
    }

    fn make(
        &mut self,
        key: Key,
        pages: Vec<Page>,
        wide: f32,
        scale: f32,
        cx: &mut gpui::Context<Self>,
    ) {
        self.of = key.clone();
        let round = f32::from(radius::mark()) * 1.5 * scale;
        let dark = key.2;
        let made = cx.background_spawn(async move { made(&pages, wide, round, dark) });
        self.making = Some(cx.spawn(async move |this, cx| {
            let (pages, light) = made.await;
            let _ = this.update(cx, |this, cx| {
                if this.of == key {
                    this.give_back(cx);
                    (this.pages, this.light) = (pages, light);
                    cx.notify();
                }
            });
        }));
    }
}

fn made(
    pages: &[Page],
    wide: f32,
    round: f32,
    dark: bool,
) -> (Vec<Arc<RenderImage>>, Option<Arc<RenderImage>>) {
    let turns = |n: usize| match pages.len() {
        2 => PAIR[n.min(1)],
        _ => TURNED[n.min(2)],
    };
    let high = wide * SHAPE;
    // All of them get the room the one that is turned most needs.
    let most = (0..pages.len()).map(|n| turns(n).abs()).fold(0., f32::max);
    let (sin, cos) = most.to_radians().sin_cos();
    // And each lies on what is behind it.
    let shade = round * SHADE * 2.;
    let room = (
        (wide * cos + high * sin + shade).ceil() as u32 + 2,
        (high * cos + wide * sin + shade).ceil() as u32 + 2,
    );
    let seen: Vec<Seen> = pages.iter().filter_map(|page| Seen::of(page)).collect();
    let papers = seen
        .iter()
        .enumerate()
        .map(|(n, page)| picture(turned(page, (wide, high), room, turns(n), round)))
        .collect();
    (papers, light(&seen, dark).map(picture))
}

fn picture(pixels: RgbaImage) -> Arc<RenderImage> {
    Arc::new(RenderImage::new(vec![Frame::new(pixels)]))
}

/// The pixels of a picture, blue first as the renderer has them.
struct Seen<'a> {
    bytes: &'a [u8],
    wide: usize,
    high: usize,
}

impl<'a> Seen<'a> {
    fn of(page: &'a RenderImage) -> Option<Self> {
        let size = page.size(0);
        let (wide, high) = (
            i32::from(size.width) as usize,
            i32::from(size.height) as usize,
        );
        let bytes = page.as_bytes(0)?;
        (wide > 0 && high > 0 && bytes.len() >= wide * high * 4).then_some(Self {
            bytes,
            wide,
            high,
        })
    }

    /// The mark of a site, where nobody has seen the page yet.
    fn is_mark(&self) -> bool {
        self.wide == self.high && self.wide <= 256
    }

    fn at(&self, u: f32, v: f32) -> [f32; 4] {
        let x = ((u * self.wide as f32) as usize).min(self.wide - 1);
        let y = ((v * self.high as f32) as usize).min(self.high - 1);
        let pixel = &self.bytes[(y * self.wide + x) * 4..][..4];
        [0, 1, 2, 3].map(|n| f32::from(pixel[n]))
    }

    /// Paper with a breath of the colour of its mark.
    fn ground(&self) -> [f32; 3] {
        let (mut sum, mut all) = ([0.; 3], 0f32);
        for n in 0..64 {
            let [b, g, r, a] = self.at((n % 8) as f32 / 8. + 0.06, (n / 8) as f32 / 8. + 0.06);
            if a > 100. {
                all += 1.;
                for (sum, part) in sum.iter_mut().zip([b, g, r]) {
                    *sum += part;
                }
            }
        }
        let mean = sum.map(|sum| sum / all.max(1.));
        // A white mark would be gone on white paper.
        let bright = all < 56. && mean.iter().all(|part| *part > 200.);
        let paper = if bright { 58. } else { 236. };
        mean.map(|part| paper + (part - paper) * if bright { 0.04 } else { 0.16 })
    }

    /// The mark on its paper, softly, from four points around.
    fn over(&self, ground: [f32; 3], (u, v): (f32, f32), near: f32) -> [f32; 3] {
        let mut out = [0.; 3];
        for (du, dv) in [(-1., -1.), (1., -1.), (-1., 1.), (1., 1.)] {
            let [b, g, r, a] = self.at(
                (u + du * near / 2.).clamp(0., 1.),
                (v + dv * near / 2.).clamp(0., 1.),
            );
            let a = a / 255.;
            for ((out, part), ground) in out.iter_mut().zip([b, g, r]).zip(ground) {
                *out += (part * a + ground * (1. - a)) / 4.;
            }
        }
        out
    }

    /// The mean of what lies in a box, in parts of the picture.
    fn mean(&self, (x0, x1): (f32, f32), (y0, y1): (f32, f32)) -> [f32; 3] {
        let span = |from: f32, to: f32, all: usize| {
            let first = ((from * all as f32) as usize).min(all - 1);
            let last = ((to * all as f32).ceil() as usize).clamp(first + 1, all);
            first..last
        };
        let (across, down) = (span(x0, x1, self.wide), span(y0, y1, self.high));
        let count = (across.len() * down.len()) as f32;
        let mut sum = [0u32; 3];
        for y in down {
            let row = &self.bytes[(y * self.wide + across.start) * 4..][..across.len() * 4];
            for pixel in row.as_chunks::<4>().0 {
                for (sum, part) in sum.iter_mut().zip(pixel) {
                    *sum += u32::from(*part);
                }
            }
        }
        sum.map(|sum| sum as f32 / count)
    }
}

/// `page`, `wide` by `high` and seen from its top, turned by so many degrees
/// around the middle of `room`, with soft edges.
fn turned(
    page: &Seen,
    (wide, high): (f32, f32),
    room: (u32, u32),
    degrees: f32,
    round: f32,
) -> RgbaImage {
    let (sin, cos) = degrees.to_radians().sin_cos();
    let mark = page.is_mark();
    let ground = mark.then(|| page.ground());
    let side = high * MARK;
    // As much of the picture as fills the page, from its top.
    let scale = (page.wide as f32 / wide).min(page.high as f32 / high);
    let left = (page.wide as f32 - wide * scale) / 2.;
    let (sx, sy) = (1. / page.wide as f32, 1. / page.high as f32);
    // One paper ends where the next begins, also between two white ones.
    let line = (round / 9.).max(1.);
    let edge = |away: f32| 1. - 0.2 * (1. + away / line).clamp(0., 1.);
    let half = (scale / 2.).max(0.5);
    RgbaImage::from_fn(room.0, room.1, |x, y| {
        let (x, y) = (
            x as f32 + 0.5 - room.0 as f32 / 2.,
            y as f32 + 0.5 - room.1 as f32 / 2.,
        );
        let (x, y) = (x * cos + y * sin, y * cos - x * sin);
        // How far outside the rounded page this is.
        let (dx, dy) = (x.abs() - (wide / 2. - round), y.abs() - (high / 2. - round));
        let away = dx.max(0.).hypot(dy.max(0.)) + dx.max(dy).min(0.) - round;
        let seen = (0.5 - away).clamp(0., 1.);
        if seen <= 0. {
            let fades = (1. - away / (round * SHADE)).max(0.);
            return image::Rgba([0, 0, 0, (fades.powi(3) * 0.22 * 255.) as u8]);
        }
        if let Some(ground) = ground {
            let part = |at: f32| ((at + side / 2.) / side, 0.5 / page.wide as f32);
            let ((u, near), (v, _)) = (part(x), part(y));
            let paper = match (0. ..1.).contains(&u) && (0. ..1.).contains(&v) {
                true => page.over(ground, (u, v), near),
                false => ground,
            };
            let edge = edge(away);
            let [b, g, r] = paper.map(|part| (part * edge) as u8);
            return image::Rgba([b, g, r, ((0.3 + 0.7 * seen) * 255.) as u8]);
        }
        let edge = edge(away);
        let (u, v) = (
            (x + wide / 2.).clamp(0., wide) * scale + left,
            (y + high / 2.).clamp(0., high) * scale,
        );
        let [b, g, r] = page.mean(
            ((u - half).max(0.) * sx, (u + half) * sx),
            ((v - half).max(0.) * sy, (v + half) * sy),
        );
        let [b, g, r] = [b, g, r].map(|part| (part * edge) as u8);
        image::Rgba([b, g, r, ((0.3 + 0.7 * seen) * 255.) as u8])
    })
}

/// What the front of the folder catches of the pages behind it: strongest at
/// its upper edge and gone before the words.
fn light(pages: &[Seen], dark: bool) -> Option<RgbaImage> {
    let first = pages.first()?;
    let (left, right) = match pages {
        [_, left, right, ..] => (left, right),
        [first, second] => (first, second),
        _ => (first, first),
    };
    let (wide, high) = LIGHT;
    Some(RgbaImage::from_fn(wide, high, |x, y| {
        let at = x as f32 / (wide - 1) as f32;
        // The left page, the middle one and the right one run into each other.
        let near = |centre: f32| (1. - ((at - centre) / 0.42).abs()).max(0.).powi(2);
        let of = [(left, near(0.14)), (first, near(0.5)), (right, near(0.86))];
        let all: f32 = of.iter().map(|(_, near)| near).sum::<f32>().max(0.001);
        let down = 0.35 + 0.35 * (1. - y as f32 / high as f32);
        let mut sum = [0.; 3];
        for (page, near) in of {
            let u = (at * 0.8 + 0.1).clamp(0., 1.);
            let mean = match page.is_mark() {
                true => page.ground(),
                false => page.mean((u - 0.12, u + 0.12), (down - 0.2, down + 0.2)),
            };
            for (sum, part) in sum.iter_mut().zip(mean) {
                *sum += part * near / all;
            }
        }
        let fades = (1. - (y as f32 + 0.5) / (high as f32 * 0.8)).clamp(0., 1.);
        // On a dark front it is light and never a shadow.
        let bright = sum.iter().fold(1f32, |most, part| most.max(*part));
        let lift = if dark { (170. / bright).max(1.) } else { 1. };
        let [b, g, r] = sum.map(|part| (part * lift).min(255.) as u8);
        let most = if dark { 0.26 } else { 0.4 };
        image::Rgba([b, g, r, (fades.powf(1.5) * most * 255.) as u8])
    }))
}
