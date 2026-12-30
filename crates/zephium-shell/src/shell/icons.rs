//! Site icons that stay visible on light and dark grounds.
//!
//! Most icons read on either. A dark mark on a dark tile, or a white one on a
//! light tile, does not: a mark with little colour turns to the opposite tone,
//! and a coloured one gains a hairline rim that follows its own outline. Each
//! icon is looked at once, the first time it is drawn in an appearance.

use crate::media::{bytes, Cache};
use std::cell::RefCell;
use std::sync::Arc;

use gpui::RenderImage;
use image::RgbaImage;

/// An icon and its tuned version; holding the original keeps its address unique.
type Pair = (Arc<RenderImage>, Arc<RenderImage>);

/// An icon, held for the same reason, and what most of it is coloured.
type Coloured = (Arc<RenderImage>, Option<gpui::Hsla>);

#[derive(Default)]
pub struct Icons {
    tuned: RefCell<Cache<(usize, bool), Pair, { 4 << 20 }>>,
    colours: RefCell<Cache<usize, Coloured, { 2 << 20 }>>,
    /// The marks that come with the app, by site.
    marks: RefCell<std::collections::HashMap<String, Option<Arc<RenderImage>>>>,
    /// Those of places where people write, in their own colours.
    posts: RefCell<std::collections::HashMap<&'static str, Arc<RenderImage>>>,
}

impl Icons {
    /// The mark that comes with the app for a site, or for the one it is a
    /// part of: a sign-in or a question about cookies has an address of its own.
    pub fn bundled(&self, site: &str) -> Option<Arc<RenderImage>> {
        let mut marks = self.marks.borrow_mut();
        if marks.len() > 512 {
            marks.clear();
        }
        marks
            .entry(site.to_owned())
            .or_insert_with(|| {
                let whole = std::iter::successors(Some(site), |s| s.split_once('.').map(|s| s.1));
                let mut named = whole.take_while(|s| s.contains('.'));
                named.find_map(crate::media::bundled_mark).map(Arc::new)
            })
            .clone()
    }

    /// The mark of a place where people write, in the colour it is known by.
    pub fn own(&self, host: &str) -> Option<Arc<RenderImage>> {
        use zephium_ui::tokens::Posts;
        let posts = Posts::marks();
        let all = [
            ("discord.com", posts.discord),
            ("facebook.com", posts.facebook),
            ("instagram.com", posts.instagram),
            ("linkedin.com", posts.linkedin),
            ("reddit.com", posts.reddit),
            ("telegram.org", posts.telegram),
        ];
        let is = |site: &str| {
            let before = host.strip_suffix(site);
            before.is_some_and(|before| before.is_empty() || before.ends_with('.'))
        };
        let icon = self.bundled(host.strip_prefix("www.").unwrap_or(host))?;
        let Some((site, ink)) = all.into_iter().find(|(site, _)| is(site)) else {
            return Some(icon);
        };
        let mut posts = self.posts.borrow_mut();
        if !posts.contains_key(site) {
            let inked = Arc::new(crate::media::render(in_ink(&pixels(&icon)?, ink)));
            posts.insert(site, inked);
        }
        posts.get(site).cloned()
    }

    /// What a site is coloured, if its icon has a colour at all.
    pub fn colour(&self, icon: &Arc<RenderImage>) -> Option<gpui::Hsla> {
        let key = Arc::as_ptr(icon) as usize;
        if let Some((_, colour)) = self.colours.borrow().get(&key) {
            return *colour;
        }
        let colour = pixels(icon).as_ref().and_then(main_colour);
        let size = bytes(icon);
        let kept = (icon.clone(), colour);
        self.colours.borrow_mut().insert(key, kept, size, drop);
        colour
    }

    /// The icon as it should be drawn on this appearance's tiles.
    pub fn tune(&self, icon: Arc<RenderImage>, dark: bool) -> Arc<RenderImage> {
        let key = (Arc::as_ptr(&icon) as usize, dark);
        if let Some((_, done)) = self.tuned.borrow().get(&key) {
            return done.clone();
        }
        let done = adapt(&icon, dark)
            .map(Arc::new)
            .unwrap_or_else(|| icon.clone());
        let mut map = self.tuned.borrow_mut();
        let size = bytes(&icon) + bytes(&done);
        map.insert(key, (icon, done.clone()), size, drop);
        done
    }
}

struct Read {
    light: f32,
    colour: f32,
    cover: f32,
}

/// Straight RGBA from a painted image, which holds BGRA.
fn pixels(icon: &RenderImage) -> Option<RgbaImage> {
    let size = icon.size(0);
    let (w, h) = (size.width.0 as u32, size.height.0 as u32);
    if w == 0 || h == 0 || w > 512 || h > 512 {
        return None;
    }
    let mut raw = icon.as_bytes(0)?.to_vec();
    for px in raw.as_chunks_mut::<4>().0 {
        px.swap(0, 2);
    }
    RgbaImage::from_raw(w, h, raw)
}

fn read(img: &RgbaImage) -> Read {
    let (mut weight, mut light, mut colour) = (0f32, 0f32, 0f32);
    let mut seen = 0usize;
    for p in img.pixels() {
        let a = p[3] as f32 / 255.;
        if a < 0.3 {
            continue;
        }
        seen += 1;
        let [r, g, b] = [p[0], p[1], p[2]].map(|c| c as f32 / 255.);
        let max = r.max(g).max(b);
        let min = r.min(g).min(b);
        weight += a;
        light += a * (0.2126 * r + 0.7152 * g + 0.0722 * b);
        colour += a * if max > 0. { (max - min) / max } else { 0. };
    }
    let total = (img.width() * img.height()).max(1) as f32;
    Read {
        light: if weight > 0. { light / weight } else { 0.5 },
        colour: if weight > 0. { colour / weight } else { 0. },
        cover: seen as f32 / total,
    }
}

/// The colour most of an icon has. Black, white and greys are none.
fn main_colour(img: &RgbaImage) -> Option<gpui::Hsla> {
    const HUES: usize = 12;
    let mut hues = [(0f32, [0f32; 3]); HUES];
    let mut seen = 0f32;
    for p in img.pixels() {
        let a = f32::from(p[3]) / 255.;
        let [r, g, b] = [p[0], p[1], p[2]].map(|c| f32::from(c) / 255.);
        let own = gpui::Hsla::from(gpui::Rgba { r, g, b, a: 1. });
        let strong = a * own.s * (1. - (2. * own.l - 1.).abs());
        seen += a;
        let (weight, sum) = &mut hues[(own.h * HUES as f32) as usize % HUES];
        *weight += strong;
        for (sum, c) in sum.iter_mut().zip([r, g, b]) {
            *sum += c * strong;
        }
    }
    let (weight, sum) = hues.into_iter().max_by(|a, b| a.0.total_cmp(&b.0))?;
    (weight > seen * 0.05).then(|| {
        let [r, g, b] = sum.map(|c| c / weight);
        gpui::Hsla::from(gpui::Rgba { r, g, b, a: 1. })
    })
}

/// A version of `icon` that reads on the tile, if the original does not.
pub fn adapt(icon: &RenderImage, dark: bool) -> Option<RenderImage> {
    let img = pixels(icon)?;
    let r = read(&img);
    let lost = if dark {
        r.light < 0.2
    } else {
        r.light > 0.88 && r.cover < 0.92
    };
    if !lost {
        return None;
    }
    // A tile keeps its own colours; only a bare mark changes its tone.
    let out = if r.colour < 0.32 && r.cover < 0.92 {
        flip(&img)
    } else {
        rim(
            &img,
            if dark {
                [255, 255, 255, 200]
            } else {
                [0, 0, 0, 70]
            },
        )
    };
    Some(crate::media::render(out))
}

/// A mark of one tone, in another. Its light parts stay light.
fn in_ink(img: &RgbaImage, ink: gpui::Hsla) -> RgbaImage {
    let ink = gpui::Rgba::from(ink);
    let mut out = img.clone();
    for p in out.pixels_mut() {
        let light = f32::from(p[0].max(p[1]).max(p[2])) / 255.;
        for (c, own) in p.0.iter_mut().zip([ink.r, ink.g, ink.b]) {
            *c = ((own + (1. - own) * light) * 255.) as u8;
        }
    }
    out
}

/// A mark with little colour, in the opposite tone.
fn flip(img: &RgbaImage) -> RgbaImage {
    let mut out = img.clone();
    for p in out.pixels_mut() {
        for c in 0..3 {
            p[c] = 255 - p[c];
        }
    }
    out
}

/// A hairline around the icon's own outline, under it.
fn rim(img: &RgbaImage, color: [u8; 4]) -> RgbaImage {
    let (w, h) = img.dimensions();
    let reach = (w.max(h) as f32 / 22.).ceil().max(1.) as i32;
    let mut out = RgbaImage::new(w, h);
    for y in 0..h as i32 {
        for x in 0..w as i32 {
            let mut near = 0u8;
            for dy in -reach..=reach {
                for dx in -reach..=reach {
                    if dx * dx + dy * dy > reach * reach {
                        continue;
                    }
                    let (nx, ny) = (x + dx, y + dy);
                    if nx >= 0 && ny >= 0 && nx < w as i32 && ny < h as i32 {
                        near = near.max(img.get_pixel(nx as u32, ny as u32)[3]);
                    }
                }
            }
            let own = img.get_pixel(x as u32, y as u32);
            let a = own[3] as f32 / 255.;
            let ring = near as f32 / 255. * color[3] as f32 / 255.;
            // The icon over its rim.
            let out_a = a + ring * (1. - a);
            let mix = |c: usize| {
                if out_a <= 0. {
                    0
                } else {
                    ((own[c] as f32 * a + color[c] as f32 * ring * (1. - a)) / out_a) as u8
                }
            };
            out.put_pixel(
                x as u32,
                y as u32,
                image::Rgba([mix(0), mix(1), mix(2), (out_a * 255.) as u8]),
            );
        }
    }
    // The rim sits inside the icon's square, so shrink nothing: an opaque
    // square icon gets its rim only where its own corners are rounded.
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_site_has_the_colour_most_of_its_icon_has_and_greys_have_none() {
        let half = |a: [u8; 4], b: [u8; 4]| {
            RgbaImage::from_fn(32, 32, |x, _| image::Rgba(if x < 22 { a } else { b }))
        };
        let red = main_colour(&half([220, 30, 30, 255], [255, 255, 255, 255]));
        assert!(red.is_some_and(|c| c.h < 0.05 || c.h > 0.95));
        let blue = main_colour(&half([20, 90, 230, 255], [240, 200, 20, 255]));
        assert!(blue.is_some_and(|c| (0.55..0.7).contains(&c.h)));
        assert!(main_colour(&half([20, 20, 20, 255], [240, 240, 240, 255])).is_none());
    }

    #[test]
    fn a_black_mark_turns_light_on_dark_and_a_coloured_one_is_left_alone() {
        let mut black = RgbaImage::new(32, 32);
        for (x, y, p) in black.enumerate_pixels_mut() {
            if (x as i32 - 16).pow(2) + (y as i32 - 16).pow(2) < 144 {
                *p = image::Rgba([20, 20, 20, 255]);
            }
        }
        let icon = crate::media::render(black);
        let dark = adapt(&icon, true).and_then(|i| pixels(&i));
        assert!(dark.is_some_and(|i| i.get_pixel(16, 16)[0] > 200));
        assert!(adapt(&icon, false).is_none());
        let red = crate::media::render(RgbaImage::from_pixel(
            32,
            32,
            image::Rgba([220, 30, 30, 255]),
        ));
        assert!(adapt(&red, true).is_none());
    }
}
