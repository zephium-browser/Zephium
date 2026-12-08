use std::io::Cursor;

use base64::{engine::general_purpose::STANDARD, Engine};
use image::{imageops, DynamicImage, ImageFormat, Rgba, RgbaImage};
use zephium_agentic::{ContextOwnedViewport, SemanticRect, SemanticScreenshot};
use zephium_control::{catalog::browser::BrowserSnapshotResult, wire::Error};

use super::browser_projection::Observation;

const MAX_IMAGE_BYTES: usize = 160 * 1024;
const MAX_MARKS: usize = 50;
const INK: Rgba<u8> = Rgba([255, 255, 255, 255]);
const MARK: Rgba<u8> = Rgba([20, 34, 50, 255]);

pub(super) fn encode(
    screenshot: SemanticScreenshot,
    marks: &[(String, SemanticRect)],
) -> Result<String, Error> {
    let source = image::load_from_memory_with_format(screenshot.as_png(), ImageFormat::Png)
        .map_err(|_| Error::Unavailable)?
        .to_rgba8();
    for width in [960, 720, 480] {
        let width = source.width().min(width);
        let height = source.height() * width / source.width();
        let mut pixels = imageops::resize(&source, width, height, imageops::FilterType::Triangle);
        for (reference, rect) in marks {
            draw_mark(&mut pixels, reference, *rect);
        }
        let mut output = Cursor::new(Vec::new());
        DynamicImage::ImageRgba8(pixels)
            .write_to(&mut output, ImageFormat::Png)
            .map_err(|_| Error::Unavailable)?;
        let bytes = output.into_inner();
        if bytes.len() <= MAX_IMAGE_BYTES {
            return Ok(STANDARD.encode(bytes));
        }
    }
    Err(Error::TooLarge)
}

pub(super) fn marks(
    observation: &Observation,
    projection: &BrowserSnapshotResult,
) -> Vec<(String, SemanticRect)> {
    let Some(frame) = observation.tree.frames().first() else {
        return Vec::new();
    };
    projection
        .nodes
        .iter()
        .filter(|node| !node.actions.is_empty())
        .filter_map(|node| {
            let reference = observation.reference(&node.reference).ok()?;
            let element = observation
                .tree
                .resolve_node(reference, frame.frame())
                .ok()?;
            Some((node.reference.as_str().to_owned(), element.geometry()?))
        })
        .take(MAX_MARKS)
        .collect()
}

fn draw_mark(image: &mut RgbaImage, reference: &str, rect: SemanticRect) {
    let viewport = ContextOwnedViewport::STANDARD;
    let sx = f64::from(image.width()) / f64::from(viewport.width());
    let sy = f64::from(image.height()) / f64::from(viewport.height());
    let xy = |x: f64, y: f64| ((x * sx).round() as i32, (y * sy).round() as i32);
    let (left, top) = xy(f64::from(rect.x()), f64::from(rect.y()));
    let (right, bottom) = xy(
        f64::from(rect.x()) + f64::from(rect.width()),
        f64::from(rect.y()) + f64::from(rect.height()),
    );
    let (width, height) = (image.width() as i32, image.height() as i32);
    if right <= 0 || bottom <= 0 || left >= width || top >= height {
        return;
    }
    let left = left.max(0);
    let top = top.max(0);
    let right = right.min(width - 1).max(left);
    let bottom = bottom.min(height - 1).max(top);
    for x in left..=right {
        image.put_pixel(x as u32, top as u32, MARK);
        image.put_pixel(x as u32, bottom as u32, MARK);
    }
    for y in top..=bottom {
        image.put_pixel(left as u32, y as u32, MARK);
        image.put_pixel(right as u32, y as u32, MARK);
    }

    let label_width = reference.len() as i32 * 8 + 4;
    let x = left.min((width - label_width).max(0));
    let y = top.min((height - 14).max(0));
    for dx in x..(x + label_width).min(width) {
        for dy in y..(y + 14).min(height) {
            image.put_pixel(dx as u32, dy as u32, MARK);
        }
    }
    for (index, letter) in reference.bytes().enumerate() {
        let start = x + index as i32 * 8 + 2;
        for (row, bits) in glyph(letter).into_iter().enumerate() {
            for column in 0..3 {
                if bits & (1 << (2 - column)) == 0 {
                    continue;
                }
                for dx in 0..2 {
                    for dy in 0..2 {
                        let px = start + column * 2 + dx;
                        let py = y + row as i32 * 2 + 2 + dy;
                        if px < width && py < height {
                            image.put_pixel(px as u32, py as u32, INK);
                        }
                    }
                }
            }
        }
    }
}

fn glyph(letter: u8) -> [u8; 5] {
    match letter {
        b'@' => [7, 5, 7, 4, 7],
        b'e' => [0, 7, 7, 4, 7],
        b'0' => [7, 5, 5, 5, 7],
        b'1' => [2, 6, 2, 2, 7],
        b'2' => [7, 1, 7, 4, 7],
        b'3' => [7, 1, 7, 1, 7],
        b'4' => [5, 5, 7, 1, 1],
        b'5' => [7, 4, 7, 1, 7],
        b'6' => [7, 4, 7, 5, 7],
        b'7' => [7, 1, 1, 1, 1],
        b'8' => [7, 5, 7, 5, 7],
        b'9' => [7, 5, 7, 1, 7],
        _ => [0; 5],
    }
}
