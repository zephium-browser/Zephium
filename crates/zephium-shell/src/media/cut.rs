//! A thing photographed alone on a light ground, taken off it, so that it
//! stands where it is shown and not in a white box.

use image::{Rgba, RgbaImage};

/// Tones this near to the ground are the ground, where they reach the edge.
const NEAR: u8 = 16;
/// A shadow is no darker than this, has no colour and no edge: from one point
/// to the next it changes by no more than a step.
const SHADE: u8 = 120;
const STEP: u8 = 6;
const TINT: u8 = 9;
/// How far in the ground can still shine through the edge of a thing.
const RIM: usize = 2;
/// So little of a point is nothing but noise.
const FAINT: f32 = 0.08;
const LIGHT: u32 = 215;
/// Nothing but a studio is as white as this.
const WHITE: u8 = 250;
/// How much around it is left free, of its longer side.
const AROUND: f32 = 0.07;
/// How wide a place for a picture is over how high, where a part of a thing
/// goes on over the edge of it.
const PLACE: f32 = 1.47;

pub struct Cut {
    pub image: RgbaImage,
    /// How light the thing itself is, from 0 to 1.
    pub light: f32,
    /// All of it is there, and not a part that goes on over the edge.
    pub whole: bool,
}

fn off(p: &Rgba<u8>, ground: [u8; 3]) -> u8 {
    // What is lighter than the ground is the light on it.
    (0..3)
        .map(|i| {
            ground[i]
                .saturating_sub(p[i])
                .max(p[i].saturating_sub(ground[i]) / 3)
        })
        .max()
        .unwrap_or(0)
}

/// At which sides the picture ends before the thing does: left, top, right and
/// bottom. One that only reaches them, or fills all of it, is there whole.
fn ends(image: &RgbaImage) -> [bool; 4] {
    let (w, h) = image.dimensions();
    let share = |side: &mut dyn Iterator<Item = (u32, u32)>, long: u32| {
        let own = side.filter(|(x, y)| image.get_pixel(*x, *y)[3] > 24);
        own.count() as f32 / long as f32
    };
    let [left, right] = [0, w - 1].map(|x| share(&mut (0..h).map(|y| (x, y)), h));
    let [top, bottom] = [0, h - 1].map(|y| share(&mut (0..w).map(|x| (x, y)), w));
    let is_cut = |side: f32, other: f32| side > 0.3 && other < 0.15;
    [
        is_cut(left, right),
        is_cut(top, bottom),
        is_cut(right, left),
        is_cut(bottom, top),
    ]
}

/// How far every point of a picture is off its ground.
struct Tones {
    w: usize,
    h: usize,
    off: Vec<u8>,
    grey: Vec<bool>,
}

impl Tones {
    fn of(image: &RgbaImage, ground: [u8; 3]) -> Self {
        let is_grey = |p: &Rgba<u8>| {
            let less = [0, 1, 2].map(|i| ground[i].saturating_sub(p[i]));
            less.iter().max()
                <= less
                    .iter()
                    .min()
                    .map(|least| least.saturating_add(TINT))
                    .as_ref()
        };
        Self {
            w: image.width() as usize,
            h: image.height() as usize,
            off: image.pixels().map(|p| off(p, ground)).collect(),
            grey: image.pixels().map(is_grey).collect(),
        }
    }

    /// The point `n` further on from `i`, if the picture goes on that far.
    fn next(&self, i: usize, (dx, dy): (i32, i32), n: i32) -> Option<usize> {
        let x = (i % self.w).checked_add_signed((dx * n) as isize)?;
        let y = (i / self.w).checked_add_signed((dy * n) as isize)?;
        (x < self.w && y < self.h).then(|| y * self.w + x)
    }

    fn beside(&self, i: usize) -> impl Iterator<Item = usize> + '_ {
        SIDES.iter().filter_map(move |way| self.next(i, *way, 1))
    }

    fn around(&self, i: usize) -> impl Iterator<Item = usize> + '_ {
        let ways = (-1..=1).flat_map(|y| (-1..=1).map(move |x| (x, y)));
        ways.filter(|way| *way != (0, 0))
            .filter_map(move |way| self.next(i, way, 1))
    }

    /// The ground, from every point of `open` on.
    fn follow(&self, mut open: Vec<usize>) -> Vec<bool> {
        let mut bare = vec![false; self.off.len()];
        while let Some(i) = open.pop() {
            if !bare[i] && self.off[i] <= NEAR {
                bare[i] = true;
                open.extend(self.beside(i));
            }
        }
        bare
    }

    /// The shadow a thing throws goes with the ground it lies on, up to where
    /// the thing itself begins.
    fn shadow(&self, bare: &mut [bool]) -> Vec<bool> {
        let own = bare.iter().filter(|bare| !**bare).count();
        let mut with = bare.to_vec();
        let mut all = Vec::new();
        for start in (0..bare.len()).filter(|i| bare[*i]) {
            let (mut open, mut here) = (vec![start], Vec::new());
            while let Some(i) = open.pop() {
                for to in self.beside(i) {
                    let is_near = self.off[to].abs_diff(self.off[i]) <= STEP;
                    if !with[to] && is_near && self.off[to] <= SHADE && self.grey[to] {
                        with[to] = true;
                        here.push(to);
                        open.push(to);
                    }
                }
            }
            all.extend(here);
        }
        let mut shade = vec![false; bare.len()];
        // Where a thing is lit it fades into the ground as softly, but there
        // is no edge behind that, and it is left as it is.
        for part in self.parts(&all, bare.len()) {
            let mut is_part = vec![false; bare.len()];
            part.iter().for_each(|i| is_part[*i] = true);
            if part.len() * 400 > own && !self.fades(&with, |from| is_part[from]) {
                part.iter()
                    .for_each(|i| (bare[*i], shade[*i]) = (true, true));
            }
        }
        shade
    }

    /// The pieces that `of` falls into.
    fn parts(&self, of: &[usize], all: usize) -> Vec<Vec<usize>> {
        let mut left = vec![false; all];
        of.iter().for_each(|i| left[*i] = true);
        let whole = of.iter().filter_map(|start| {
            let (mut open, mut here) = (vec![*start], Vec::new());
            while let Some(i) = open.pop() {
                if std::mem::take(&mut left[i]) {
                    here.push(i);
                    open.extend(self.around(i));
                }
            }
            (!here.is_empty()).then_some(here)
        });
        whole.collect()
    }

    /// Whether what is `bare` ends somewhere inside a thing as light as that,
    /// where one comes from `part` of it. Where a thing begins there is an
    /// edge, and here is none.
    fn fades(&self, bare: &[bool], part: impl Fn(usize) -> bool) -> bool {
        let (mut ends, mut soft) = (0, 0);
        for i in (0..bare.len()).filter(|i| !bare[*i]) {
            for way in SIDES {
                let from = self.next(i, way, -1);
                if !from.is_some_and(|from| bare[from] && part(from)) {
                    continue;
                }
                if let (Some(before), Some(after)) = (self.next(i, way, -3), self.next(i, way, 2)) {
                    ends += 1;
                    soft += usize::from(self.off[after].saturating_sub(self.off[before]) < NEAR);
                }
            }
        }
        soft * 6 > ends
    }

    /// Whether the ground went on into the thing, through an outline as light
    /// as that: then a good part of it lies between the thing on all sides.
    fn eats(&self, bare: &[bool]) -> bool {
        let (w, h) = (self.w, self.h);
        let own = bare.iter().filter(|bare| !**bare).count();
        // From where to where the thing goes, along one row or column.
        let span = |long: usize, is_bare: &dyn Fn(usize) -> bool| {
            let from = (0..long).find(|n| !is_bare(*n))?;
            Some((from, (0..long).rfind(|n| !is_bare(*n)).unwrap_or(from)))
        };
        let rows: Vec<_> = (0..h).map(|y| span(w, &|x| bare[y * w + x])).collect();
        let columns: Vec<_> = (0..w).map(|x| span(h, &|y| bare[y * w + x])).collect();
        let is_in = |span: &Option<(usize, usize)>, n: usize| {
            span.is_some_and(|(from, to)| from < n && n < to)
        };
        let inside = bare.iter().enumerate().filter(|(i, bare)| {
            let (x, y) = (i % w, i / w);
            **bare && is_in(&rows[y], x) && is_in(&columns[x], y)
        });
        inside.count() * 4 > own
    }

    /// The ground also shows where one looks through the thing, as in a handle
    /// or under the band of headphones. A white label is a square, and is its
    /// own.
    fn holes(&self, bare: &mut [bool]) {
        const FLAT: u8 = 3;
        let mut seen = bare.to_vec();
        for start in 0..bare.len() {
            if seen[start] || self.off[start] > FLAT {
                continue;
            }
            let (mut open, mut here, mut flat) = (vec![start], Vec::new(), 0);
            let (mut from, mut to) = ((self.w, self.h), (0, 0));
            while let Some(i) = open.pop() {
                if seen[i] || self.off[i] > NEAR {
                    continue;
                }
                seen[i] = true;
                flat += usize::from(self.off[i] <= FLAT);
                let (x, y) = (i % self.w, i / self.w);
                (from, to) = ((from.0.min(x), from.1.min(y)), (to.0.max(x), to.1.max(y)));
                here.push(i);
                open.extend(self.beside(i));
            }
            let around = (to.0 - from.0 + 1) * (to.1 - from.1 + 1);
            let is_hole = here.len() * 50 > bare.len()
                && flat * 10 > here.len() * 8
                && here.len() * 10 < around * 8;
            if is_hole {
                here.into_iter().for_each(|i| bare[i] = true);
            }
        }
    }

    /// Takes away the specks a small file leaves around a thing. `false` where
    /// a good part of it is nothing but small pieces: that is a page or a
    /// drawing, and stays on its ground.
    fn in_one(&self, bare: &mut [bool]) -> bool {
        let own = bare.iter().filter(|bare| !**bare).count();
        let all: Vec<usize> = (0..bare.len()).filter(|i| !bare[*i]).collect();
        let mut small = 0;
        for part in self.parts(&all, bare.len()) {
            if part.len() * 1500 < own.max(18_000) {
                part.iter().for_each(|i| bare[*i] = true);
            } else if part.len() * 30 < own {
                small += part.len();
            }
        }
        small * 10 <= own
    }

    /// How much of every point at the edge is the thing's own. That is held
    /// against the thing itself, where its edge is over: a black one is half
    /// there where a white one is there whole.
    fn rim(&self, bare: &[bool], shade: &[bool]) -> Vec<(usize, f32)> {
        let mut deep = vec![0_u8; bare.len()];
        let mut row: Vec<usize> = (0..bare.len()).filter(|i| bare[*i]).collect();
        let mut seen = bare.to_vec();
        for n in 1..=RIM as u8 + 2 {
            let mut next = Vec::new();
            for i in row {
                for to in self.around(i) {
                    if !seen[to] {
                        (seen[to], deep[to]) = (true, n);
                        next.push(to);
                    }
                }
            }
            row = next;
        }
        let deep = &deep;
        let step = |i: usize, to: u8| {
            let all = self.around(i).filter(move |n| !bare[*n] && deep[*n] == to);
            all.max_by_key(|n| self.off[*n])
        };
        let edge = (0..bare.len()).filter(|i| (1..=RIM as u8).contains(&deep[*i]));
        edge.filter_map(move |i| {
            // From the outermost point through this one on into the thing.
            let mut way = vec![i];
            while let Some(out) = step(way[0], deep[way[0]] - 1).filter(|_| deep[way[0]] > 1) {
                way.insert(0, out);
            }
            let at = way.len() - 1;
            // A point that only hangs on by a corner goes in beside itself.
            while let Some(on) = {
                let end = way[way.len() - 1];
                let aside = || step(end, deep[end]).filter(|on| self.off[*on] > self.off[end]);
                step(end, deep[end] + 1).or_else(aside)
            } {
                way.push(on);
            }
            let tone = |n: usize| f32::from(self.off[way[n]]);
            // The edge is over where it hardly gets any further off, and not
            // only from one point to the next.
            let last = way.len() - 1;
            let most = (at..=last).map(tone).fold(0., f32::max);
            // As light as this, before something dark, is no edge yet: it is
            // the last of the ground or of the shadow on it.
            let light = match self.around(way[0]).any(|n| shade[n]) {
                true => f32::from(SHADE),
                false => 2. * f32::from(NEAR),
            };
            let is_over = |n: usize| {
                if tone(n) < light && tone(n) * 2. < most {
                    return false;
                }
                let still = tone(n) + 8_f32.max(tone(n) * 0.1);
                tone((n + 1).min(last)) < still && tone((n + 2).min(last)) < still
            };
            let over = (0..last).find(|n| is_over(*n)).unwrap_or(last);
            let share = tone(at) / tone(over).max(1.);
            (at < over && share < 0.97).then_some((i, share))
        })
        .collect()
    }
}

const SIDES: [(i32, i32); 4] = [(-1, 0), (1, 0), (0, -1), (0, 1)];

/// What is left of `image` with as much around it on every side.
fn alone(image: &RgbaImage, least: u64) -> Option<Cut> {
    let (mut left, mut top, mut right, mut bottom) = (u32::MAX, u32::MAX, 0, 0);
    let (mut light, mut own) = (0_u64, 0_u64);
    for (x, y, p) in image.enumerate_pixels().filter(|(.., p)| p[3] > 24) {
        (left, top) = (left.min(x), top.min(y));
        (right, bottom) = (right.max(x), bottom.max(y));
        light += p.0[..3].iter().map(|c| u64::from(*c)).sum::<u64>() / 3;
        own += 1;
    }
    if own == 0 || right <= left || bottom <= top {
        return None;
    }
    let (wide, high) = (right - left + 1, bottom - top + 1);
    // A thin rest is what remains of something that is as light as its
    // ground. That is shown as it was.
    let room = u64::from(wide) * u64::from(high);
    let whole = u64::from(image.width()) * u64::from(image.height());
    if own * 100 < room * least || own * 100 < whole * 3 {
        return None;
    }
    let around = (wide.max(high) as f32 * AROUND) as u32;
    let [west, north, east, south] = ends(image);
    let is_whole = !(west || north || east || south);
    let free = |is_cut: bool| if is_cut { 0 } else { around };
    let tall = free(north) + high + free(south);
    let mut broad = free(west) + wide + free(east);
    let mut from = free(west);
    if !is_whole {
        // What a camera cut off goes on over the edge of its place.
        let place = broad.max((tall as f32 * PLACE) as u32);
        from += match (west, east) {
            (true, _) => 0,
            (_, true) => place - broad,
            _ => (place - broad) / 2,
        };
        broad = place;
    }
    let mut whole = RgbaImage::new(broad, tall);
    let thing = image::imageops::crop_imm(image, left, top, wide, high).to_image();
    image::imageops::replace(&mut whole, &thing, from.into(), free(north).into());
    Some(Cut {
        image: whole,
        whole: is_whole,
        light: (light as f32 / own as f32) / 255.,
    })
}

/// `None` where it is no thing on a light ground, or where taking the ground
/// away would take some of the thing with it.
pub fn cut(image: &RgbaImage) -> Option<Cut> {
    let (w, h) = image.dimensions();
    if w < 48 || h < 48 {
        return None;
    }
    let rim = (0..w)
        .flat_map(|x| [(x, 0), (x, h - 1)])
        .chain((0..h).flat_map(|y| [(0, y), (w - 1, y)]));
    let rim: Vec<(u32, u32)> = rim.collect();
    let clear = rim.iter().filter(|(x, y)| image.get_pixel(*x, *y)[3] < 32);
    if clear.count() * 3 > rim.len() {
        // A white box with nothing around it is still a white box.
        return within(image)
            .and_then(|own| cut(&own))
            .or_else(|| alone(image, 0));
    }
    let mut tones: Vec<[u8; 3]> = rim
        .iter()
        .map(|(x, y)| image.get_pixel(*x, *y))
        .filter(|p| p[3] > 250)
        .map(|p| [p[0], p[1], p[2]])
        .collect();
    if tones.len() * 10 < rim.len() * 9 {
        return None;
    }
    tones.sort_unstable_by_key(|t| t.iter().map(|c| u32::from(*c)).sum::<u32>());
    let ground = tones[tones.len() / 2];
    // Many a shop cuts its pictures so close that the thing touches the edge.
    let is_white = |x: u32, y: u32| image.get_pixel(x, y).0.iter().all(|c| *c >= WHITE);
    let corners = [(0, 0), (w - 1, 0), (0, h - 1), (w - 1, h - 1)];
    let is_bare = corners.iter().filter(|(x, y)| is_white(*x, *y)).count() > 2;
    let ground = if is_bare { [255; 3] } else { ground };
    let least = match ground.iter().all(|c| *c >= WHITE) {
        true if is_bare => 0,
        true => 50,
        false => 86,
    };
    let even = tones
        .iter()
        .filter(|t| off(&Rgba([t[0], t[1], t[2], 255]), ground) <= NEAR);
    if even.count() * 100 < tones.len() * least
        || ground.iter().map(|c| u32::from(*c)).sum::<u32>() / 3 < LIGHT
    {
        return None;
    }
    let all = Tones::of(image, ground);
    let mut bare = all.follow(rim.iter().map(|(x, y)| (y * w + x) as usize).collect());
    if all.eats(&bare) {
        return None;
    }
    all.holes(&mut bare);
    let shade = all.shadow(&mut bare);
    if all.fades(&bare, |_| true) || !all.in_one(&mut bare) {
        return None;
    }
    let mut out = image.clone();
    let points = out.pixels_mut().zip(&bare).filter(|(_, bare)| **bare);
    points.for_each(|(p, _)| *p = Rgba([0; 4]));
    for (i, share) in all.rim(&bare, &shade) {
        let p = out.get_pixel_mut(i as u32 % w, i as u32 / w);
        if share < FAINT {
            *p = Rgba([0; 4]);
            continue;
        }
        // What shone through is taken out of its colour too.
        for c in 0..3 {
            let bare = (1. - share) * f32::from(ground[c]);
            p[c] = ((f32::from(p[c]) - bare) / share).clamp(0., 255.) as u8;
        }
        p[3] = (share * 255.) as u8;
    }
    alone(&out, 24)
}

/// What stands on a clear ground, if that is a box again.
fn within(image: &RgbaImage) -> Option<RgbaImage> {
    let own = image.enumerate_pixels().filter(|(.., p)| p[3] > 250);
    let (mut from, mut to, mut full) = ((u32::MAX, u32::MAX), (0, 0), 0_u64);
    for (x, y, _) in own {
        (from, to) = ((from.0.min(x), from.1.min(y)), (to.0.max(x), to.1.max(y)));
        full += 1;
    }
    let (w, h) = (
        (to.0 + 1).checked_sub(from.0)?,
        (to.1 + 1).checked_sub(from.1)?,
    );
    (full * 100 > u64::from(w) * u64::from(h) * 97)
        .then(|| image::imageops::crop_imm(image, from.0, from.1, w, h).to_image())
}

#[test]
fn a_thing_leaves_its_ground_and_a_photograph_keeps_it() {
    let white = Rgba([255, 255, 255, 255]);
    let mut thing = RgbaImage::from_pixel(100, 100, white);
    for (x, y, p) in thing.enumerate_pixels_mut() {
        if (30..70).contains(&x) && (20..80).contains(&y) {
            *p = Rgba([30, 30, 30, 255]);
        }
        // Something as light as the ground, inside of it.
        if (40..50).contains(&x) && (40..50).contains(&y) {
            *p = white;
        }
    }
    let cut = cut(&thing).unwrap();
    assert!(cut.light < 0.3);
    assert_eq!(cut.image.get_pixel(0, 0)[3], 0);
    let inside = cut
        .image
        .get_pixel(cut.image.width() / 2 - 6, cut.image.height() / 2 - 6);
    assert_eq!(inside[3], 255);
    // The same where the picture ends with the thing.
    let close = image::imageops::crop_imm(&thing, 30, 10, 45, 80).to_image();
    let close = image::imageops::resize(&close, 90, 160, image::imageops::FilterType::Nearest);
    assert_eq!(super::cut::cut(&close).unwrap().image.get_pixel(0, 0)[3], 0);
    let photo = RgbaImage::from_fn(100, 100, |x, y| Rgba([x as u8 * 2, y as u8 * 2, 90, 255]));
    assert!(super::cut::cut(&photo).is_none());
}

/// A thing on white as a small file has it: its edge is half the ground.
#[cfg(test)]
fn photographed(tone: u8, shade: bool) -> RgbaImage {
    let edge = |x: u32, y: u32| {
        let (x, y) = (x as f32 - 79.5, y as f32 - 79.5);
        (x * x + y * y).sqrt() - 40.
    };
    RgbaImage::from_fn(160, 160, |x, y| {
        let under = edge(x, y.saturating_sub(14)).max(0.);
        let dark = if shade {
            (70. - under * 3.).max(0.)
        } else {
            0.
        };
        let own = (0.5 - edge(x, y)).clamp(0., 1.);
        let c = f32::from(tone) * own + (255. - dark) * (1. - own);
        Rgba([c as u8, c as u8, c as u8, 255])
    })
}

/// On a dark card nothing light is left around it, whatever it is made of.
#[test]
fn the_edge_of_a_thing_is_as_dark_as_the_thing() {
    for (tone, shade) in [(12, false), (226, false), (110, true)] {
        let mut whole = photographed(tone, shade);
        // What a small file leaves beside it.
        whole.put_pixel(30, 40, Rgba([225, 225, 225, 255]));
        let cut = cut(&whole).unwrap();
        let seen = cut.image.pixels().filter(|p| p[3] > 24);
        let lightest = seen.map(|p| p[0]).max().unwrap();
        assert!(lightest <= tone + 24, "{tone}: {lightest}");
        let own = cut.image.pixels().filter(|p| p[3] == 255).count();
        assert!((4_500..5_400).contains(&own), "{tone}: {own}");
        // The speck went, so that the thing fills its place.
        assert!(cut.image.width() < 96, "{tone}: {}", cut.image.width());
    }
}

/// A white box that has nothing around it is taken off as well.
#[test]
fn a_box_within_a_clear_picture_is_no_thing() {
    let mut whole = RgbaImage::new(260, 200);
    image::imageops::replace(&mut whole, &photographed(12, false), 50, 20);
    let cut = cut(&whole).unwrap();
    assert!(cut.image.pixels().all(|p| p[3] < 200 || p[0] < 60));
}

/// A white machine on white has its panel and its feet to be known by, and its
/// body goes with the ground.
#[test]
fn what_is_as_light_as_its_ground_keeps_it() {
    let mut thing = RgbaImage::from_pixel(120, 120, Rgba([255, 255, 255, 255]));
    for (x, y, p) in thing.enumerate_pixels_mut() {
        if !(30..90).contains(&x) || !(10..110).contains(&y) {
            continue;
        }
        let is_dark = !(25..=104).contains(&y) || !(32..=87).contains(&x) && y % 9 > 1;
        *p = match is_dark {
            true => Rgba([60, 60, 60, 255]),
            false => Rgba([250, 250, 250, 255]),
        };
    }
    assert!(cut(&thing).is_none());
}
