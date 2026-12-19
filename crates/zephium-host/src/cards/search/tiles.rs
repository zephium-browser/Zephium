use super::*;
use image::{GenericImageView, ImageReader, Limits};
use url::Url;
use zephium_search::PageTile;

type Clip = (Url, [u32; 6]);

pub(super) async fn capture(
    engine: &WebviewEngine,
    id: ItemId,
    url: String,
    navigation: NavigationPresentationId,
    clips: Vec<Clip>,
) -> Vec<PageTile> {
    let Some((_, [w, h, ..])) = clips.first() else {
        return vec![];
    };
    let viewport = [*w, *h];
    if viewport.iter().any(|side| !(1..=4096).contains(side)) {
        return vec![];
    }
    let (send, recv) = oneshot::channel();
    engine.results_frame(id, url, navigation, viewport, move |bytes| {
        let _ = send.send(bytes);
    });
    let Ok(Ok(Some(bytes))) = tokio::time::timeout(Duration::from_millis(650), recv).await else {
        return vec![];
    };
    tokio::task::spawn_blocking(move || cut(&bytes, viewport, clips))
        .await
        .ok()
        .flatten()
        .unwrap_or_default()
}

fn cut(bytes: &[u8], [w, h]: [u32; 2], clips: Vec<Clip>) -> Option<Vec<PageTile>> {
    if bytes.len() > 8 << 20 || w == 0 || h == 0 {
        return None;
    }
    let mut reader = ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(1200);
    limits.max_image_height = Some(1200);
    limits.max_alloc = Some(12 << 20);
    reader.limits(limits);
    let frame = reader.decode().ok()?;
    let (width, height) = frame.dimensions();
    // Reject a resized view. Rounding to backing pixels can lose one pixel.
    if (width * h).abs_diff(height * w) > 2 * w.max(h) {
        return None;
    }
    let mut left = 768_000;
    let mut out = Vec::new();
    for (url, [vw, vh, x, y, r, b]) in clips.into_iter().take(12) {
        if (vw, vh) != (w, h) || x >= r || y >= b || r > w || b > h {
            continue;
        }
        let x = (x * width).div_ceil(w);
        let y = (y * height).div_ceil(h);
        let cw = (r * width / w).saturating_sub(x);
        let ch = (b * height / h).saturating_sub(y);
        if cw < 40 || ch < 30 || cw * ch > left || cw * ch > 240_000 {
            continue;
        }
        let tile = frame.view(x, y, cw, ch).to_image();
        // A suspended compositor can return a blank surface.
        let first = tile.get_pixel(0, 0);
        if tile.pixels().all(|p| p == first) {
            continue;
        }
        left -= cw * ch;
        out.push(PageTile {
            url,
            width: cw,
            height: ch,
            rgba: tile.into_raw(),
        });
    }
    Some(out)
}

#[test]
fn scaled_clips_stay_inside_the_tile_and_reject_stale_or_unbounded_geometry() {
    let frame = image::RgbaImage::from_fn(160, 120, |x, y| image::Rgba([x as u8, y as u8, 0, 255]));
    let mut bytes = std::io::Cursor::new(vec![]);
    frame.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
    let clips = [
        [320, 240, 39, 19, 161, 101],
        [320, 240, 0, 0, u32::MAX, 140],
        [320, 240, 5, 120, 90, 20],
        [160, 120, 0, 0, 120, 90],
    ]
    .map(|r| ("https://example.org/".parse().unwrap(), r));
    assert!(cut(bytes.get_ref(), [320, 320], clips.to_vec()).is_none());
    let tiles = cut(bytes.get_ref(), [320, 240], clips.to_vec()).unwrap();
    assert_eq!(tiles.len(), 1);
    let t = &tiles[0];
    assert_eq!((t.width, t.height), (60, 40));
    assert_eq!(&t.rgba[..2], &[20, 10]);
    assert_eq!(t.rgba.last_chunk::<4>().unwrap(), &[79, 49, 0, 255]);
}
