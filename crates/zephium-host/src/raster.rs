//! Untrusted image bytes decoded under fixed bounds: an icon to the fixed
//! 32x32 raster the chrome draws, a picture to a tab preview's JPEG. Vectors
//! and anything that does not identify itself as a raster are never decoded.

use std::io::Cursor;

use image::{ImageDecoder, ImageFormat, ImageReader};
use zephium_core::icon::{ICON_SIDE, RGBA32_BYTES};
use zephium_core::resources::MAX_MEDIA_DIMENSION;

pub(crate) const MAX_ICON_DECODED_SIDE: u32 = 1024;
pub(crate) const MAX_ICON_DECODE_ALLOC: u64 = 16 * 1024 * 1024;
/// Reject oversized dimensions before allocating any pixels.
pub(crate) const MAX_PICTURE_PIXELS: u64 = 3840 * 2400;
pub(crate) const MAX_PICTURE_DECODE_ALLOC: u64 = 8 * 1024 * 1024;
/// A tab preview's bounds.
pub(crate) const PICTURE_SIDE: u32 = 480;
pub(crate) const MAX_PICTURE_BYTES: usize = zephium_core::home::MAX_HOME_PICTURE_BYTES;
/// Tried in order until the picture fits its bytes.
const PICTURE_QUALITIES: [u8; 2] = [80, 60];

fn reader<'a>(bytes: &'a [u8], formats: &[ImageFormat]) -> Option<ImageReader<Cursor<&'a [u8]>>> {
    let reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    formats.contains(&reader.format()?).then_some(reader)
}

/// Decodes one icon and fits it, centred, into the fixed transparent 32x32
/// raster, as the renderer's canvas path does.
pub(crate) fn icon(bytes: &[u8]) -> Option<Vec<u8>> {
    let mut reader = reader(
        bytes,
        &[
            ImageFormat::Png,
            ImageFormat::Ico,
            ImageFormat::Gif,
            ImageFormat::WebP,
            ImageFormat::Jpeg,
            ImageFormat::Bmp,
        ],
    )?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_ICON_DECODED_SIDE);
    limits.max_image_height = Some(MAX_ICON_DECODED_SIDE);
    limits.max_alloc = Some(MAX_ICON_DECODE_ALLOC);
    reader.limits(limits);
    let decoded = reader.decode().ok()?.into_rgba8();
    let (width, height) = decoded.dimensions();
    if width == 0 || height == 0 {
        return None;
    }
    let side = ICON_SIDE as f64;
    let scale = (side / f64::from(width)).min(side / f64::from(height));
    let draw_width = ((f64::from(width) * scale).round() as u32).clamp(1, ICON_SIDE as u32);
    let draw_height = ((f64::from(height) * scale).round() as u32).clamp(1, ICON_SIDE as u32);
    let scaled = image::imageops::resize(
        &decoded,
        draw_width,
        draw_height,
        image::imageops::FilterType::Triangle,
    );
    let mut canvas = image::RgbaImage::new(ICON_SIDE as u32, ICON_SIDE as u32);
    image::imageops::overlay(
        &mut canvas,
        &scaled,
        i64::from((ICON_SIDE as u32 - draw_width) / 2),
        i64::from((ICON_SIDE as u32 - draw_height) / 2),
    );
    let raw = canvas.into_raw();
    (raw.len() == RGBA32_BYTES).then_some(raw)
}

fn picture_dimensions(width: u32, height: u32) -> bool {
    (1..=MAX_MEDIA_DIMENSION).contains(&width)
        && (1..=MAX_MEDIA_DIMENSION).contains(&height)
        && u64::from(width) * u64::from(height) <= MAX_PICTURE_PIXELS
}

/// Decodes a picture a page names and scales it to a tab preview: a JPEG
/// whose longest side is at most [`PICTURE_SIDE`] and whose bytes are at most
/// [`MAX_PICTURE_BYTES`]. The size it declares is checked before any pixel
/// is decoded.
fn decode_picture(bytes: &[u8], map: bool) -> Option<image::DynamicImage> {
    let mut reader = reader(
        bytes,
        &[
            ImageFormat::Png,
            ImageFormat::Jpeg,
            ImageFormat::WebP,
            ImageFormat::Gif,
        ],
    )?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_MEDIA_DIMENSION);
    limits.max_image_height = Some(MAX_MEDIA_DIMENSION);
    limits.max_alloc = Some(MAX_PICTURE_DECODE_ALLOC);
    reader.limits(limits);
    let decoder = reader.into_decoder().ok()?;
    let (width, height) = decoder.dimensions();
    if !picture_dimensions(width, height) || decoder.total_bytes() > MAX_PICTURE_DECODE_ALLOC {
        return None;
    }
    if map && (width < 240 || height < 126 || width * 2 < height || width > height * 3) {
        return None;
    }
    image::DynamicImage::from_decoder(decoder).ok()
}

pub(crate) fn picture(bytes: &[u8]) -> Option<Vec<u8>> {
    let decoded = decode_picture(bytes, false)?;
    let small = decoded.thumbnail(PICTURE_SIDE, PICTURE_SIDE).to_rgb8();
    drop(decoded);
    PICTURE_QUALITIES.into_iter().find_map(|quality| {
        let mut output = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut output, quality)
            .encode(
                small.as_raw(),
                small.width(),
                small.height(),
                image::ExtendedColorType::Rgb8,
            )
            .ok()?;
        (!output.is_empty() && output.len() <= MAX_PICTURE_BYTES).then_some(output)
    })
}

pub(crate) fn dominant_colour(rgba: &[u8]) -> Option<String> {
    let pixels = zephium_core::icon::validated_rgba32(rgba)?;
    let mut bins = [0u32; 512];
    let bin = |p: &[u8]| {
        (usize::from(p[0] >> 5) << 6) | (usize::from(p[1] >> 5) << 3) | usize::from(p[2] >> 5)
    };
    for p in pixels.as_chunks::<4>().0 {
        bins[bin(p)] += u32::from(p[3]);
    }
    let (index, weight) = bins.iter().enumerate().max_by_key(|(_, v)| *v)?;
    if *weight == 0 {
        return None;
    }
    let mut sum = [0u32; 3];
    for p in pixels
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|p| bin(*p) == index)
    {
        for (sum, channel) in sum.iter_mut().zip(p) {
            *sum += u32::from(*channel) * u32::from(p[3]);
        }
    }
    let [r, g, b] = sum.map(|s| s / weight);
    Some(format!("#{r:02x}{g:02x}{b:02x}"))
}

pub(crate) struct MapPictures {
    pub(crate) node: Vec<u8>,
    pub(crate) card: Vec<u8>,
}

pub(crate) fn reading_picture(bytes: &[u8]) -> Option<Vec<u8>> {
    let source = decode_picture(bytes, false)?;
    let rgb = source.thumbnail(760, 760).into_rgb8();
    drop(source);
    for quality in [80, 65] {
        let mut out = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality)
            .encode(
                rgb.as_raw(),
                rgb.width(),
                rgb.height(),
                image::ExtendedColorType::Rgb8,
            )
            .ok()?;
        if out.len() <= 120 * 1024 {
            return Some(out);
        }
    }
    None
}
pub(crate) fn map_pictures(bytes: &[u8]) -> Option<MapPictures> {
    use image::{imageops::FilterType, GenericImageView, Pixel};
    let source = decode_picture(bytes, true)?;
    let (w, h) = source.dimensions();
    let mut sum = 0_u64;
    let mut squares = 0_u64;
    for y in 0..32 {
        for x in 0..32 {
            let pixel = source.get_pixel((2 * x + 1) * w / 64, (2 * y + 1) * h / 64);
            let luma = u64::from(pixel.to_luma()[0]) * u64::from(pixel[3]) / 255;
            sum += luma;
            squares += luma * luma;
        }
    }
    if squares * 1024 - sum * sum < 36 * 1024 * 1024 {
        return None;
    }
    let card = if w * 10 >= h * 13 {
        let cw = w.min(h * 16 / 9);
        let ch = h.min(w * 9 / 16);
        let crop = source.view((w - cw) / 2, (h - ch) / 2, cw, ch);
        image::DynamicImage::ImageRgba8(image::imageops::thumbnail(&*crop, 640, 360)).into_rgb8()
    } else {
        let mut border = [0_u32; 3];
        let mut weight = 0;
        for (x, y) in (0..w)
            .flat_map(|x| [(x, 0), (x, h - 1)])
            .chain((1..h - 1).flat_map(|y| [(0, y), (w - 1, y)]))
        {
            let pixel = source.get_pixel(x, y);
            let alpha = u32::from(pixel[3]);
            weight += alpha;
            for (sum, channel) in border.iter_mut().zip(pixel.0) {
                *sum += u32::from(channel) * alpha;
            }
        }
        let fill = border.map(|v| v.checked_div(weight).unwrap_or(255) as u8);
        let mut canvas = image::RgbaImage::from_pixel(640, 360, image::Rgb(fill).to_rgba());
        let scaled = image::imageops::thumbnail(&source, ((w * 360 + h / 2) / h).max(1), 360);
        image::imageops::overlay(&mut canvas, &scaled, i64::from(640 - scaled.width()) / 2, 0);
        image::DynamicImage::ImageRgba8(canvas).into_rgb8()
    };
    drop(source);
    let node = image::imageops::resize(&card, 384, 216, FilterType::Triangle);
    fn encode(rgb: &image::RgbImage, quality: u8, limit: usize) -> Option<Vec<u8>> {
        let mut jpeg = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, quality)
            .encode(
                rgb.as_raw(),
                rgb.width(),
                rgb.height(),
                image::ExtendedColorType::Rgb8,
            )
            .ok()?;
        (jpeg.len() <= limit).then_some(jpeg)
    }
    Some(MapPictures {
        node: encode(&node, 78, 28 * 1024)?,
        card: encode(&card, 80, 72 * 1024)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn encoded(image: &image::DynamicImage, format: ImageFormat) -> Vec<u8> {
        let mut bytes = Vec::new();
        image
            .write_to(&mut Cursor::new(&mut bytes), format)
            .unwrap();
        bytes
    }

    fn png(width: u32, height: u32) -> Vec<u8> {
        encoded(
            &image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(
                width,
                height,
                image::Rgba([10, 120, 200, 255]),
            )),
            ImageFormat::Png,
        )
    }

    /// A PNG whose header declares `width` x `height` with almost no data:
    /// a decompression bomb's shape.
    fn declared_png(width: u32, height: u32) -> Vec<u8> {
        let mut header = Vec::new();
        header.extend_from_slice(&width.to_be_bytes());
        header.extend_from_slice(&height.to_be_bytes());
        header.extend_from_slice(&[8, 6, 0, 0, 0]);
        let mut chunk = b"IHDR".to_vec();
        chunk.extend_from_slice(&header);
        let mut bytes = b"\x89PNG\r\n\x1a\n".to_vec();
        bytes.extend_from_slice(&13_u32.to_be_bytes());
        bytes.extend_from_slice(&chunk);
        bytes.extend_from_slice(&crc32(&chunk).to_be_bytes());
        bytes.extend_from_slice(&[0, 0, 0, 0]);
        bytes.extend_from_slice(b"IEND");
        bytes.extend_from_slice(&crc32(b"IEND").to_be_bytes());
        bytes
    }

    #[test]
    fn maps_crop_landscapes_contain_portraits_and_reject_unusable_pictures() {
        for (width, height) in [(800, 400), (300, 500)] {
            let source = image::RgbImage::from_fn(width, height, |x, y| {
                if x < 4 || x + 4 >= width || y < 4 || y + 4 >= height {
                    image::Rgb([30, 50, 90])
                } else {
                    image::Rgb([(x % 256) as u8, (y % 256) as u8, 42])
                }
            });
            let pair = map_pictures(&encoded(&source.into(), ImageFormat::Png)).unwrap();
            println!(
                "{width}x{height}: node={} card={}",
                pair.node.len(),
                pair.card.len()
            );
            for (jpeg, w, h, cap) in [
                (pair.node, 384, 216, 28 * 1024),
                (pair.card, 640, 360, 72 * 1024),
            ] {
                assert!(jpeg.len() <= cap);
                let decoded = image::load_from_memory(&jpeg).unwrap().to_rgb8();
                assert_eq!(decoded.dimensions(), (w, h));
                if width < height {
                    assert!(decoded
                        .get_pixel(10, h / 2)
                        .0
                        .iter()
                        .zip([30, 50, 90])
                        .all(|(x, y)| x.abs_diff(y) < 4));
                }
            }
        }
        for (w, h) in [(240, 126), (239, 200), (600, 125), (900, 200), (250, 600)] {
            assert!(map_pictures(&png(w, h)).is_none());
        }
        assert!(map_pictures(&declared_png(30000, 30000)).is_none());
    }

    fn crc32(bytes: &[u8]) -> u32 {
        let mut crc = 0xffff_ffff_u32;
        for byte in bytes {
            crc ^= u32::from(*byte);
            for _ in 0..8 {
                crc = if crc & 1 == 1 {
                    (crc >> 1) ^ 0xedb8_8320
                } else {
                    crc >> 1
                };
            }
        }
        !crc
    }

    #[test]
    fn icons_decode_to_the_fixed_centred_raster() {
        let rgba = icon(&png(64, 32)).unwrap();
        assert_eq!(rgba.len(), RGBA32_BYTES);
        let alpha = |x: usize, y: usize| rgba[(y * ICON_SIDE + x) * 4 + 3];
        assert_eq!(alpha(16, 16), 255);
        assert_eq!(alpha(16, 2), 0);
        assert!(icon(&png(MAX_ICON_DECODED_SIDE, 1)).is_some());
        assert!(icon(&png(MAX_ICON_DECODED_SIDE + 1, 1)).is_none());
        assert!(icon(b"<svg xmlns='http://www.w3.org/2000/svg'/>").is_none());
        assert!(icon(&declared_png(60_000, 60_000)).is_none());
        assert!(icon(b"").is_none());
    }

    #[test]
    fn a_picture_is_a_preview_sized_jpeg_whatever_raster_it_came_as() {
        for format in [
            ImageFormat::Png,
            ImageFormat::Jpeg,
            ImageFormat::Gif,
            ImageFormat::WebP,
        ] {
            let source =
                image::DynamicImage::ImageRgb8(image::RgbImage::from_fn(960, 504, |x, y| {
                    image::Rgb([(x % 256) as u8, (y % 256) as u8, 90])
                }));
            let fitted = picture(&encoded(&source, format)).unwrap();
            assert!(fitted.len() <= MAX_PICTURE_BYTES, "{format:?}");
            assert_eq!(image::guess_format(&fitted).unwrap(), ImageFormat::Jpeg);
            let decoded = image::load_from_memory(&fitted).unwrap();
            assert_eq!(decoded.width(), PICTURE_SIDE, "{format:?}");
            assert!(decoded.height() <= PICTURE_SIDE);
        }
    }

    #[test]
    fn an_image_over_the_decoded_byte_budget_is_refused_before_scaling() {
        let input = png(1920, 1200);
        assert!(input.len() < zephium_map_driver::media::MAX_PICTURE_BYTES);
        assert!(picture_dimensions(1920, 1200));
        assert!(picture(&input).is_none());
        let thumbnail = picture(&png(1920, 1080)).unwrap();
        let decoded = image::load_from_memory(&thumbnail).unwrap();
        assert_eq!((decoded.width(), decoded.height()), (480, 270));
        assert!(thumbnail.len() <= MAX_PICTURE_BYTES);
        println!("1920x1080 RGBA -> 480x270 JPEG: {} bytes", thumbnail.len());
    }

    #[test]
    fn a_picture_past_its_pixels_a_vector_an_icon_or_a_bomb_is_never_decoded() {
        assert!(picture_dimensions(3840, 2400));
        assert!(!picture_dimensions(3840, 2401));
        assert!(!picture_dimensions(MAX_MEDIA_DIMENSION + 1, 1));
        assert!(picture_dimensions(MAX_MEDIA_DIMENSION, 1));
        assert!(!picture_dimensions(0, 10));
        assert!(picture(&png(MAX_MEDIA_DIMENSION, 1)).is_some());
        assert!(picture(&png(MAX_MEDIA_DIMENSION + 1, 1)).is_none());
        assert!(picture(&declared_png(3840, 2401)).is_none());
        assert!(picture(&declared_png(60_000, 60_000)).is_none());
        assert!(picture(b"<svg xmlns='http://www.w3.org/2000/svg' width='9000'/>").is_none());
        assert!(picture(&encoded(
            &image::DynamicImage::ImageRgba8(image::RgbaImage::new(16, 16)),
            ImageFormat::Ico
        ))
        .is_none());
        assert!(picture(b"\xff\xd8\xff\xe0 not a jpeg").is_none());
        assert!(picture(b"").is_none());
    }
}
