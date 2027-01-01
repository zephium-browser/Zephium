use image::{ImageFormat, ImageReader};
use std::io::Cursor;

pub(crate) const RAW_BYTES: usize = 16 * 1024 * 1024;
pub(crate) const INPUT_SIDE: u32 = 4096;
pub(crate) const DECODE_BYTES: u64 = 48 * 1024 * 1024;
const INPUT_PIXELS: u64 = 3840 * 2400;
/// A page stands this wide on a canvas that is seen at its own size, and the
/// store takes no more than so much for a picture of it.
const OUTPUT_SIDE: u32 = 1024;
const OUTPUT_BYTES: usize = 128 * 1024;

pub(crate) fn input_dimensions(width: u32, height: u32) -> bool {
    width > 0
        && height > 0
        && width <= INPUT_SIDE
        && height <= INPUT_SIDE
        && u64::from(width) * u64::from(height) <= INPUT_PIXELS
}

pub(crate) fn thumbnail(jpeg: Vec<u8>, stopped: impl Fn() -> bool) -> Option<Vec<u8>> {
    if stopped() || jpeg.len() > RAW_BYTES {
        return None;
    }
    let mut reader = ImageReader::with_format(Cursor::new(jpeg.as_slice()), ImageFormat::Jpeg);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(INPUT_SIDE);
    limits.max_image_height = Some(INPUT_SIDE);
    limits.max_alloc = Some(DECODE_BYTES);
    reader.limits(limits);
    let decoder = reader.into_decoder().ok()?;
    let (width, height) = image::ImageDecoder::dimensions(&decoder);
    if !input_dimensions(width, height) {
        return None;
    }
    let decoded = image::DynamicImage::from_decoder(decoder).ok()?;
    drop(jpeg);
    if stopped() {
        return None;
    }
    let small = decoded.thumbnail(OUTPUT_SIDE, OUTPUT_SIDE).to_rgb8();
    drop(decoded);
    [80, 60, 35].into_iter().find_map(|quality| {
        if stopped() {
            return None;
        }
        let mut output = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut output, quality)
            .encode_image(&small)
            .ok()?;
        (output.len() <= OUTPUT_BYTES).then_some(output)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preview_is_jpeg_preserves_aspect_and_refuses_invalid_capture() {
        let source = image::RgbImage::from_pixel(1200, 800, image::Rgb([30, 50, 90]));
        let mut jpeg = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 80)
            .encode_image(&source)
            .unwrap();
        let preview = thumbnail(jpeg, || false).unwrap();
        let decoded = image::load_from_memory(&preview).unwrap();
        assert_eq!((decoded.width(), decoded.height()), (1024, 683));
        assert_eq!(image::guess_format(&preview).unwrap(), ImageFormat::Jpeg);
        assert!(thumbnail(vec![0; 10], || false).is_none());
        assert!(thumbnail(vec![0; RAW_BYTES + 1], || false).is_none());
        assert!(!input_dimensions(4096, 4096));
        assert!(!input_dimensions(0, 10));
    }
}
