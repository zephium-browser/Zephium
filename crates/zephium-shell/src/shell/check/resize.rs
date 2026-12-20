//! Triangle filter for check pictures. The general image resize stores the
//! entire vertical pass in RGBA32F. Here each row is consumed immediately.
use image::RgbaImage;

struct Kernel {
    start: usize,
    weights: Vec<f32>,
}

fn kernels(from: u32, to: u32) -> impl Iterator<Item = Kernel> {
    let ratio = from as f32 / to as f32;
    let radius = ratio.max(1.);
    (0..to).map(move |out| {
        let center = (out as f32 + 0.5) * ratio;
        let start = (center - radius).floor() as usize;
        let end = ((center + radius).ceil() as usize).min(from as usize);
        let mut weights = (start..end)
            .map(|i| (1. - ((i as f32 - (center - 0.5)) / radius).abs()).max(0.))
            .collect::<Vec<_>>();
        let sum: f32 = weights.iter().sum();
        for w in &mut weights {
            *w /= sum;
        }
        Kernel { start, weights }
    })
}

pub(super) fn resize(image: RgbaImage, width: u32, height: u32) -> RgbaImage {
    if image.dimensions() == (width, height) {
        return image;
    }
    let columns = kernels(image.width(), width).collect::<Vec<_>>();
    let mut row = vec![[0.; 4]; image.width() as usize];
    let mut frame = RgbaImage::new(width, height);
    for (out, vertical) in frame.rows_mut().zip(kernels(image.height(), height)) {
        row.fill([0.; 4]);
        for (dy, weight) in vertical.weights.iter().enumerate() {
            let start = (vertical.start + dy) * row.len() * 4;
            for (dst, src) in row
                .iter_mut()
                .zip(image.as_raw()[start..].as_chunks::<4>().0)
            {
                for i in 0..4 {
                    dst[i] += f32::from(src[i]) * weight;
                }
            }
        }
        for (pixel, horizontal) in out.zip(&columns) {
            let mut value = [0.; 4];
            for (src, weight) in row[horizontal.start..].iter().zip(&horizontal.weights) {
                for i in 0..4 {
                    value[i] += src[i] * weight;
                }
            }
            pixel.0 = value.map(|v| v.round() as u8);
        }
    }
    frame
}

#[test]
fn check_pictures_match_triangle_at_edges_and_fractional_scales() {
    use image::imageops::{self, FilterType};
    for (w, h) in [(1, 23), (257, 165), (128, 82), (150, 96)] {
        let image = RgbaImage::from_fn(w, h, |x, y| {
            image::Rgba([x as u8, y as u8, (x * y) as u8, (x ^ y) as u8])
        });
        let expected = imageops::resize(&image, 150, 96, FilterType::Triangle);
        assert_eq!(resize(image, 150, 96), expected);
    }
}
