//! A thing photographed alone on a light ground, taken off it, so that it
//! stands where it is shown and not in a white box.

use image::{Rgba, RgbaImage};

/// Tones this near to the ground are the ground, where they reach the edge.
const NEAR: u8 = 16;
/// From here on a tone is all the thing's own. Between the two lies its
/// shadow and the soft edge the camera gave it.
const OWN: f32 = 52.;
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

/// Whether the ground that was followed from the edge went on into the thing,
/// through an outline as light as that: then a good part of it lies between
/// the thing on all four sides.
fn eats(bare: &[bool], w: usize) -> bool {
    let h = bare.len() / w;
    let own = bare.iter().filter(|bare| !**bare).count();
    // From where to where the thing goes, along one row or column.
    let span = |line: &mut dyn DoubleEndedIterator<Item = (usize, bool)>| {
        let from = line.find(|(_, bare)| !bare).map(|(n, _)| n);
        let to = line.rfind(|(_, bare)| !bare).map(|(n, _)| n);
        from.map(|from| (from, to.unwrap_or(from)))
    };
    let rows: Vec<_> = (0..h)
        .map(|y| span(&mut (0..w).map(|x| (x, bare[y * w + x]))))
        .collect();
    let columns: Vec<_> = (0..w)
        .map(|x| span(&mut (0..h).map(|y| (y, bare[y * w + x]))))
        .collect();
    let is_in =
        |span: &Option<(usize, usize)>, n: usize| span.is_some_and(|(from, to)| from < n && n < to);
    let inside = bare.iter().enumerate().filter(|(i, bare)| {
        let (x, y) = (i % w, i / w);
        **bare && is_in(&rows[y], x) && is_in(&columns[x], y)
    });
    inside.count() * 4 > own
}

/// The ground also shows where one looks through the thing, as in a handle or
/// under the band of headphones. A white label is a square, and is its own.
fn holes(image: &RgbaImage, ground: [u8; 3], bare: &mut [bool]) {
    const FLAT: u8 = 3;
    let (w, h) = image.dimensions();
    let at = |x: u32, y: u32| (y * w + x) as usize;
    let mut seen = bare.to_vec();
    for start in 0..w * h {
        let (x, y) = (start % w, start / w);
        if seen[at(x, y)] || off(image.get_pixel(x, y), ground) > FLAT {
            continue;
        }
        let (mut open, mut here) = (vec![(x, y)], Vec::new());
        let (mut flat, mut from, mut to) = (0, (x, y), (x, y));
        while let Some((x, y)) = open.pop() {
            let tone = off(image.get_pixel(x, y), ground);
            if seen[at(x, y)] || tone > NEAR {
                continue;
            }
            seen[at(x, y)] = true;
            flat += usize::from(tone <= FLAT);
            (from, to) = ((from.0.min(x), from.1.min(y)), (to.0.max(x), to.1.max(y)));
            here.push(at(x, y));
            for (dx, dy) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
                let (x, y) = (x.checked_add_signed(dx), y.checked_add_signed(dy));
                if let (Some(x), Some(y)) = (x.filter(|x| *x < w), y.filter(|y| *y < h)) {
                    open.push((x, y));
                }
            }
        }
        let around = (to.0 - from.0 + 1) as usize * (to.1 - from.1 + 1) as usize;
        let is_hole = here.len() * 50 > bare.len()
            && flat * 10 > here.len() * 8
            && here.len() * 10 < around * 8;
        if is_hole {
            here.into_iter().for_each(|i| bare[i] = true);
        }
    }
}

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
        return alone(image, 0);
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
    let at = |x: u32, y: u32| (y * w + x) as usize;
    let mut bare = vec![false; (w * h) as usize];
    let mut open = rim;
    while let Some((x, y)) = open.pop() {
        if bare[at(x, y)] || off(image.get_pixel(x, y), ground) > NEAR {
            continue;
        }
        bare[at(x, y)] = true;
        for (dx, dy) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
            let (x, y) = (x.checked_add_signed(dx), y.checked_add_signed(dy));
            if let (Some(x), Some(y)) = (x.filter(|x| *x < w), y.filter(|y| *y < h)) {
                open.push((x, y));
            }
        }
    }
    if eats(&bare, w as usize) {
        return None;
    }
    holes(image, ground, &mut bare);
    let mut out = image.clone();
    for (x, y, p) in out.enumerate_pixels_mut() {
        if bare[at(x, y)] {
            *p = Rgba([0; 4]);
            continue;
        }
        // Only at its rim does the ground shine through.
        let near = |d: i64| {
            let there = |x: i64, y: i64| {
                (0..i64::from(w)).contains(&x)
                    && (0..i64::from(h)).contains(&y)
                    && bare[at(x as u32, y as u32)]
            };
            let (x, y) = (i64::from(x), i64::from(y));
            there(x - d, y) || there(x + d, y) || there(x, y - d) || there(x, y + d)
        };
        if !(1..=4).any(near) {
            continue;
        }
        let alpha = (f32::from(off(p, ground)) / OWN).clamp(0.05, 1.);
        for i in 0..3 {
            let bare = (1. - alpha) * f32::from(ground[i]);
            p[i] = ((f32::from(p[i]) - bare) / alpha).clamp(0., 255.) as u8;
        }
        p[3] = (alpha * 255.) as u8;
    }
    alone(&out, 24)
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

/// A white machine on white has its panel and its feet to be known by, and its
/// body goes with the ground.
#[test]
fn what_is_as_light_as_its_ground_keeps_it() {
    let mut thing = RgbaImage::from_pixel(120, 120, Rgba([255, 255, 255, 255]));
    for (x, y, p) in thing.enumerate_pixels_mut() {
        if !(30..90).contains(&x) || !(10..110).contains(&y) {
            continue;
        }
        let is_dark = y < 25 || y > 104 || (x < 32 || x > 87) && y % 9 > 1;
        *p = match is_dark {
            true => Rgba([60, 60, 60, 255]),
            false => Rgba([250, 250, 250, 255]),
        };
    }
    assert!(cut(&thing).is_none());
}
