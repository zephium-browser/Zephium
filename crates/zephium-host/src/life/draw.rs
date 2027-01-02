//! Stand-ins for what pages and photographs look like. Nothing is fetched.
use super::Dice;
use image::{Rgb, RgbImage};
use std::io::Cursor;

const PAPER: [[u8; 3]; 6] = [
    [250, 249, 246],
    [255, 255, 255],
    [24, 26, 31],
    [244, 238, 228],
    [236, 242, 247],
    [32, 30, 28],
];
const HUE: [[u8; 3]; 8] = [
    [176, 92, 60],
    [58, 110, 165],
    [88, 134, 96],
    [196, 148, 66],
    [132, 96, 156],
    [70, 72, 82],
    [186, 70, 88],
    [52, 138, 140],
];

fn fill(on: &mut RgbImage, x: u32, y: u32, w: u32, h: u32, ink: [u8; 3]) {
    for yy in y..(y + h).min(on.height()) {
        for xx in x..(x + w).min(on.width()) {
            on.put_pixel(xx, yy, Rgb(ink));
        }
    }
}

/// Lighter at the top, with a soft round shape: enough to read as a photograph.
fn photo(on: &mut RgbImage, x: u32, y: u32, w: u32, h: u32, dice: &mut Dice) {
    let hue = HUE[dice.below(HUE.len())];
    let (cx, cy) = (
        x + w / 4 + dice.below(w as usize / 2 + 1) as u32,
        y + h / 2 + dice.below(h as usize / 3 + 1) as u32,
    );
    let round = (w.min(h) / 3).max(1) as i64;
    for yy in y..(y + h).min(on.height()) {
        let light = 70 - (i64::from(yy - y) * 90 / i64::from(h.max(1)));
        for xx in x..(x + w).min(on.width()) {
            let (dx, dy) = (i64::from(xx) - i64::from(cx), i64::from(yy) - i64::from(cy));
            let inside = dx * dx + dy * dy < round * round;
            let by = light + if inside { 38 } else { 0 };
            let ink = hue.map(|c| (i64::from(c) + by).clamp(0, 255) as u8);
            on.put_pixel(xx, yy, Rgb(ink));
        }
    }
}

fn jpeg(of: &RgbImage) -> Vec<u8> {
    let mut out = Cursor::new(Vec::new());
    let encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 82);
    let _ = of.write_with_encoder(encoder);
    out.into_inner()
}

/// A page as a small picture of it: a head, lines of words, a photograph.
pub fn page(dice: &mut Dice) -> Vec<u8> {
    let (w, h) = [(640, 400), (640, 480), (600, 420), (512, 640)][dice.below(4)];
    let paper = PAPER[dice.below(PAPER.len())];
    let dark = paper[0] < 80;
    let ink: [u8; 3] = if dark { [208, 208, 212] } else { [48, 48, 52] };
    let faint: [u8; 3] = if dark { [96, 98, 104] } else { [186, 186, 190] };
    let mut on = RgbImage::from_pixel(w, h, Rgb(paper));
    let hue = HUE[dice.below(HUE.len())];
    fill(
        &mut on,
        0,
        0,
        w,
        36,
        if dice.below(3) == 0 { hue } else { paper },
    );
    fill(&mut on, 24, 13, 72, 10, ink);
    for n in 0..3 {
        fill(&mut on, w - 200 + n * 62, 14, 42, 8, faint);
    }
    fill(&mut on, 0, 36, w, 1, faint);
    let tall = dice.below(3) == 0;
    if tall {
        photo(&mut on, 0, 37, w, h * 2 / 5, dice);
    }
    let mut y = if tall { 37 + h * 2 / 5 + 24 } else { 64 };
    fill(&mut on, 32, y, w * 3 / 5, 20, ink);
    y += 36;
    let beside = !tall && dice.below(2) == 0;
    let wide = if beside { w / 2 } else { w - 80 };
    if beside {
        photo(&mut on, w - w / 3 - 24, y, w / 3, h / 3, dice);
    }
    while y + 8 < h {
        let short = dice.below(wide as usize / 3) as u32;
        fill(&mut on, 32, y, wide - short, 7, faint);
        y += if dice.below(5) == 0 { 30 } else { 16 };
    }
    // No larger than a picture of a page is ever kept: 480 by 360.
    let (wide, high) = match w * 360 > h * 480 {
        true => (480, h * 480 / w),
        false => (w * 360 / h, 360),
    };
    jpeg(&image::imageops::thumbnail(&on, wide, high))
}

/// A photograph somebody put into a note.
pub fn shot(dice: &mut Dice) -> Vec<u8> {
    let (w, h) = [(640, 420), (640, 360), (480, 600), (560, 560)][dice.below(4)];
    let mut on = RgbImage::new(w, h);
    photo(&mut on, 0, 0, w, h, dice);
    let floor = h - h / 5;
    let ink = HUE[dice.below(HUE.len())].map(|c| c / 2);
    fill(&mut on, 0, floor, w, h - floor, ink);
    fill(&mut on, w / 8, floor - h / 6, w / 7, h / 6, ink);
    jpeg(&on)
}
