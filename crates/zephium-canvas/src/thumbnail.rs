//! Decode off the foreground thread. Reduce JPEG blocks in the decoder and
//! consume ordinary PNGs a row at a time instead of allocating the source raster.
use image::{ImageFormat, ImageReader, Limits, RgbaImage};
use std::io::Cursor;
use zune_core::{bytestream::ZCursor, colorspace::ColorSpace, options::DecoderOptions};
use zune_jpeg::{JpegDecoder, JpegScale};

pub fn thumbnail(bytes: &[u8], side: u32, max_edge: u32, max_bytes: u64) -> Option<RgbaImage> {
    if side == 0 || max_edge > 16384 || bytes.len() > 48 << 20 {
        return None;
    }
    let mut reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let format = reader.format()?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(max_edge);
    limits.max_image_height = Some(max_edge);
    limits.max_alloc = Some(max_bytes);
    reader.limits(limits);
    if matches!(format, ImageFormat::Jpeg | ImageFormat::Png) {
        let (w, h) = ImageReader::with_format(Cursor::new(bytes), format)
            .into_dimensions()
            .ok()?;
        let longest = w.max(h);
        if w.min(h) == 0 || longest > max_edge || u64::from(w) * u64::from(h) > max_bytes / 4 {
            return None;
        }
        if longest > side {
            let scale = |n: u32| {
                ((u64::from(n) * u64::from(side) + u64::from(longest / 2)) / u64::from(longest))
                    .max(1) as u32
            };
            let (width, height) = (scale(w), scale(h));
            if format == ImageFormat::Png {
                let mut decoder = png::Decoder::new(Cursor::new(bytes));
                decoder.set_ignore_text_chunk(true);
                decoder.set_ignore_iccp_chunk(true);
                decoder.set_limits(png::Limits { bytes: 8 << 20 });
                decoder.set_transformations(png::Transformations::normalize_to_color8());
                let mut png = decoder.read_info().ok()?;
                if !png.info().interlaced && png.info().animation_control.is_none() {
                    let channels = png.output_color_type().0.samples();
                    let mut out = RgbaImage::new(width, height);
                    let mut sums = vec![[0u64; 5]; width as usize];
                    let mut y = 0;
                    for (index, row) in out.rows_mut().enumerate() {
                        let bottom = ((index as u32 + 1) * h).div_ceil(height);
                        sums.fill([0; 5]);
                        while y < bottom {
                            let line = png.next_row().ok()??;
                            if line.data().len() != w as usize * channels {
                                return None;
                            }
                            for (x, p) in line.data().chunks_exact(channels).enumerate() {
                                let [r, g, b, a] = match p {
                                    [v] => [*v, *v, *v, 255],
                                    [v, a] => [*v, *v, *v, *a],
                                    [r, g, b] => [*r, *g, *b, 255],
                                    [r, g, b, a] => [*r, *g, *b, *a],
                                    _ => return None,
                                }
                                .map(u64::from);
                                let sum = &mut sums[x * width as usize / w as usize];
                                for (dst, v) in sum.iter_mut().zip([r * a, g * a, b * a, a, 1]) {
                                    *dst += v;
                                }
                            }
                            y += 1;
                        }
                        for (pixel, &[r, g, b, a, n]) in row.zip(&sums) {
                            let color = |sum: u64| ((sum + a / 2) / a.max(1)) as u8;
                            pixel.0 = [color(r), color(g), color(b), ((a + n / 2) / n) as u8];
                        }
                    }
                    png.finish().ok()?;
                    return Some(out);
                }
            } else if longest / 2 >= side {
                let options = DecoderOptions::default()
                    .set_max_width(max_edge as usize)
                    .set_max_height(max_edge as usize)
                    .jpeg_set_out_colorspace(ColorSpace::RGBA);
                let mut jpeg = JpegDecoder::new_with_options(ZCursor::new(bytes), options);
                jpeg.decode_headers().ok()?;
                let factor = if longest / 8 >= side {
                    JpegScale::Eighth
                } else if longest / 4 >= side {
                    JpegScale::Quarter
                } else {
                    JpegScale::Half
                };
                if let Some((x, y)) = jpeg.scaled_dimensions(factor) {
                    let len = jpeg.scaled_output_buffer_size(factor)?;
                    if len != x * y * 4 || len as u64 > max_bytes {
                        return None;
                    }
                    let mut data = vec![0; len];
                    jpeg.decode_scaled_into(factor, &mut data).ok()?;
                    let reduced = RgbaImage::from_raw(x as u32, y as u32, data)?;
                    return Some(if reduced.dimensions() == (width, height) {
                        reduced
                    } else {
                        image::imageops::thumbnail(&reduced, width, height)
                    });
                }
            }
        }
    }
    let image = reader.decode().ok()?;
    Some(if image.width().max(image.height()) > side {
        image.thumbnail(side, side).into_rgba8()
    } else {
        image.into_rgba8()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn small_previews_keep_alpha_and_geometry_and_refuse_truncation() {
        for (w, h) in [(641, 403), (13, 257), (1024, 1)] {
            let image = RgbaImage::from_fn(w, h, |x, _| {
                if x % 2 == 0 {
                    image::Rgba([255, 0, 0, 0])
                } else {
                    image::Rgba([0, 255, 0, 255])
                }
            });
            let mut data = Cursor::new(Vec::new());
            image.write_to(&mut data, ImageFormat::Png).unwrap();
            let bytes = data.into_inner();
            let reduce = |data: &[u8]| thumbnail(data, 64, 2048, 4 << 20);
            let small = reduce(&bytes).unwrap();
            assert_eq!(small.width().max(small.height()), 64);
            assert!(small.pixels().all(|p| p[0] == 0 && p[2] == 0));
            assert!(reduce(&bytes[..bytes.len() / 2]).is_none());
            assert!(thumbnail(&bytes, 64, 128, 4 << 20).is_none());
        }
        let mut bytes = Vec::new();
        let image = image::RgbImage::from_pixel(1201, 801, image::Rgb([25, 80, 219]));
        image::codecs::jpeg::JpegEncoder::new(&mut bytes)
            .encode_image(&image)
            .unwrap();
        for side in [90, 225, 450] {
            let small = thumbnail(&bytes, side, 2048, 4 << 20).unwrap();
            assert_eq!(small.dimensions(), (side, side * 2 / 3));
            assert!(small
                .pixels()
                .all(|p| p[2] > 200 && p[0] < 40 && p[3] == 255));
        }
    }
}
