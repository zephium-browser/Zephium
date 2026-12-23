use super::*;
use image::{DynamicImage, GenericImageView, ImageReader, Limits};
use url::Url;
use zephium_engine::{ResultsFrame, ResultsRegion};
use zephium_search::PageTile;

type Clip = (Url, [u32; 6]);

pub(super) async fn illustrate(
    page: ResultsPage,
    started: tokio::time::Instant,
    capture: impl Future<Output = Vec<PageTile>>,
) -> zephium_search::IllustratedPage {
    let tiles = if cfg!(windows) {
        // Keep the text even when the grid arrived just before the tab limit.
        let latest = started + zephium_search::TAB_TIMEOUT - Duration::from_millis(100);
        let now = tokio::time::Instant::now();
        if now >= latest {
            return (page, vec![]);
        }
        let until = latest.min(now + Duration::from_secs(3));
        tokio::time::timeout_at(until, capture)
            .await
            .unwrap_or_default()
    } else {
        capture.await
    };
    (page, tiles)
}

fn region(clips: &mut Vec<Clip>, count: usize) -> Option<ResultsRegion> {
    let [w, h, ..] = clips.first()?.1;
    if !(1..=4096).contains(&w) || !(1..=4096).contains(&h) {
        return None;
    }
    let mut seen = std::collections::HashSet::new();
    clips.retain(|(url, [vw, vh, x, y, r, b])| {
        (*vw, *vh) == (w, h)
            && *r <= w
            && *b <= h
            && r.saturating_sub(*x) >= 48
            && b.saturating_sub(*y) >= 36
            && seen.insert(url.clone())
    });
    clips.truncate(count);
    let [mut left, mut top, mut right, mut bottom] = [w, h, 0, 0];
    for (_, [_, _, x, y, r, b]) in clips {
        left = left.min(*x);
        top = top.min(*y);
        right = right.max(*r);
        bottom = bottom.max(*b);
    }
    Some(ResultsRegion {
        viewport: [w, h],
        x: left,
        y: top,
        width: right.checked_sub(left)?,
        height: bottom.checked_sub(top)?,
    })
}

pub(super) async fn capture(
    read: Read,
    url: String,
    navigation: NavigationPresentationId,
    mut clips: Vec<Clip>,
    count: usize,
) -> Vec<PageTile> {
    let Some(area) = region(&mut clips, count) else {
        return vec![];
    };
    let frame = frame(&read, url, navigation, area).await;
    // Cutting the tiles only needs the pixels. Release the hidden page now.
    #[cfg(windows)]
    drop(read);
    let Some(frame) = frame else {
        return vec![];
    };
    tokio::task::spawn_blocking(move || cut(frame, area, clips))
        .await
        .ok()
        .flatten()
        .unwrap_or_default()
}

async fn frame(
    read: &Read,
    url: String,
    navigation: NavigationPresentationId,
    area: ResultsRegion,
) -> Option<ResultsFrame> {
    let (send, recv) = oneshot::channel();
    let engine = &read.search.engine;
    engine.results_frame(read.id, url, navigation, area, move |frame| {
        let _ = send.send(frame);
    });
    #[cfg(windows)]
    let frame = recv.await.ok();
    #[cfg(not(windows))]
    let frame = tokio::time::timeout(Duration::from_millis(650), recv)
        .await
        .ok()?
        .ok();
    frame.flatten()
}

/// One picture that lies at `place` in the page, at twice its size there.
pub(super) async fn one(
    read: &Read,
    (url, navigation): (String, NavigationPresentationId),
    picture: Url,
    place: [u32; 6],
) -> Option<PageTile> {
    let mut clips = vec![(picture, place)];
    let area = region(&mut clips, 1).filter(|_| !clips.is_empty())?;
    let frame = frame(read, url, navigation, area).await?;
    let cut = tokio::task::spawn_blocking(move || cut(frame, area, clips));
    cut.await.ok()??.pop()
}

fn decode(frame: ResultsFrame) -> Option<DynamicImage> {
    match frame {
        ResultsFrame::Rgba {
            width,
            height,
            pixels,
        } => image::RgbaImage::from_raw(width, height, pixels).map(DynamicImage::ImageRgba8),
        ResultsFrame::Jpeg(bytes) => {
            if bytes.len() > 2 << 20 {
                return None;
            }
            let mut reader =
                ImageReader::with_format(std::io::Cursor::new(bytes), image::ImageFormat::Jpeg);
            let mut limits = Limits::default();
            limits.max_image_width = Some(2400);
            limits.max_image_height = Some(2400);
            limits.max_alloc = Some(u64::from(ResultsRegion::MAX_PIXELS) * 4);
            reader.limits(limits);
            reader.decode().ok()
        }
    }
}

fn cut(frame: ResultsFrame, area: ResultsRegion, clips: Vec<Clip>) -> Option<Vec<PageTile>> {
    let frame = decode(frame)?;
    let (width, height) = frame.dimensions();
    let (w, h) = (area.width, area.height);
    if width > 2 * w
        || height > 2 * h
        || width * height > ResultsRegion::MAX_PIXELS
        || (width * h).abs_diff(height * w) > 2 * w.max(h)
    {
        return None;
    }
    let channels = match frame.color() {
        image::ColorType::Rgba8 => 4,
        image::ColorType::Rgb8 => 3,
        _ => return None,
    };
    let mut left = ResultsRegion::MAX_PIXELS;
    let mut out = Vec::new();
    for (url, [_, _, x, y, r, b]) in clips {
        let x = ((x - area.x) * width).div_ceil(w);
        let y = ((y - area.y) * height).div_ceil(h);
        let cw = ((r - area.x) * width / w).saturating_sub(x);
        let ch = ((b - area.y) * height / h).saturating_sub(y);
        if cw < 40 || ch < 30 || cw * ch > left {
            continue;
        }
        let mut rgba = Vec::with_capacity((cw * ch * 4) as usize);
        for row in y..y + ch {
            let from = (row * width + x) as usize * channels;
            let pixels = &frame.as_bytes()[from..from + cw as usize * channels];
            if channels == 4 {
                rgba.extend_from_slice(pixels);
            } else {
                for &[r, g, b] in pixels.as_chunks::<3>().0 {
                    rgba.extend_from_slice(&[r, g, b, 255]);
                }
            }
        }
        // A suspended compositor can return a blank surface.
        let pixels = rgba.as_chunks::<4>().0;
        if pixels.iter().all(|p| *p == pixels[0]) {
            continue;
        }
        left -= cw * ch;
        out.push(PageTile {
            url,
            width: cw,
            height: ch,
            rgba,
        });
    }
    Some(out)
}

#[test]
fn scaled_clips_stay_inside_the_tile_and_reject_stale_or_unbounded_geometry() {
    let frame = |w, h| ResultsFrame::Rgba {
        width: w,
        height: h,
        pixels: image::RgbaImage::from_fn(w, h, |x, y| image::Rgba([x as u8, y as u8, 0, 255]))
            .into_raw(),
    };
    let mut clips: Vec<_> = [
        [320, 240, 39, 19, 161, 101],
        [320, 240, 0, 0, u32::MAX, 140],
        [320, 240, 5, 120, 90, 20],
        [160, 120, 0, 0, 120, 90],
        [320, 240, 170, 20, 239, 119],
        [320, 240, 0, 120, 300, 240],
    ]
    .into_iter()
    .enumerate()
    .map(|(i, r)| (format!("https://example.org/{i}").parse().unwrap(), r))
    .collect();
    let area = region(&mut clips, 2).unwrap();
    assert_eq!(
        (area.x, area.y, area.width, area.height),
        (39, 19, 200, 100)
    );
    assert!(cut(frame(200, 200), area, clips.clone()).is_none());
    let tiles = cut(frame(400, 200), area, clips.clone()).unwrap();
    assert_eq!(tiles.len(), 2);
    let t = &tiles[1];
    assert_eq!((t.width, t.height), (138, 198));
    assert_eq!(&t.rgba[..2], &[6, 2]);
    assert_eq!(t.rgba.last_chunk::<4>().unwrap(), &[143, 199, 0, 255]);
    let mut jpeg = std::io::Cursor::new(Vec::new());
    decode(frame(400, 200))
        .unwrap()
        .into_rgb8()
        .write_to(&mut jpeg, image::ImageFormat::Jpeg)
        .unwrap();
    let windows = cut(ResultsFrame::Jpeg(jpeg.into_inner()), area, clips.clone()).unwrap();
    assert_eq!(windows.len(), 2);
    assert_eq!(windows[1].rgba.len(), t.rgba.len());
    assert!(windows[1]
        .rgba
        .as_chunks::<4>()
        .0
        .iter()
        .all(|p| p[3] == 255));
    let small = cut(frame(150, 75), area, clips).unwrap();
    assert_eq!(&small[1].rgba[..2], &[99, 1]);
}

#[cfg(windows)]
#[tokio::test(start_paused = true)]
async fn the_grid_can_take_nine_hundred_milliseconds_to_paint() {
    let url = Url::parse("https://example.org/").unwrap();
    let page = ResultsPage {
        url: url.clone(),
        truncated: false,
        html: String::new(),
    };
    let start = tokio::time::Instant::now();
    let (_, tiles) = illustrate(page, start, async {
        tokio::time::sleep(Duration::from_millis(900)).await;
        vec![PageTile {
            url,
            width: 1,
            height: 1,
            rgba: vec![0; 4],
        }]
    })
    .await;
    assert_eq!(tiles.len(), 1);
    assert_eq!(start.elapsed(), Duration::from_millis(900));
}

#[cfg(windows)]
#[tokio::test(start_paused = true)]
async fn a_late_or_missing_frame_still_delivers_the_video_titles() {
    use tokio::time::{sleep, Instant};
    use zephium_search::{Kind, Mode};

    struct Videos(u64);
    impl ResultsSource for Videos {
        fn load(&self, url: Url) -> Reading<Result<ResultsPage, PageFailure>> {
            let delay = self.0;
            Box::pin(async move {
                sleep(Duration::from_millis(delay)).await;
                Ok(ResultsPage {
                    url,
                    truncated: false,
                    html: include_str!(
                        "../../../../zephium-map/tests/fixtures/results/google-videos.html"
                    )
                    .into(),
                })
            })
        }

        fn illustrated(
            &self,
            url: Url,
            _continuation: bool,
        ) -> Reading<Result<zephium_search::IllustratedPage, PageFailure>> {
            let started = Instant::now();
            let page = self.load(url);
            Box::pin(async move {
                let (reply, frame) = oneshot::channel();
                let result =
                    illustrate(page.await?, started, async move { frame.await.unwrap() }).await;
                assert!(reply.is_closed());
                Ok(result)
            })
        }
    }

    for ready in [3700, 7700] {
        let start = Instant::now();
        let mut request = Request::new("coast", Mode::Everything);
        request.parts = vec![Kind::Video];
        let subject = HiddenPage {
            reader: &Videos(ready),
            engine: SearchEngine::Google,
        }
        .search(request, Access::Private, |_| {})
        .await
        .unwrap();
        assert_eq!(subject.hits().len(), 2);
        assert_eq!(subject.hits()[0].first.item.title, "5 Best Shore Walks");
        assert!(start.elapsed() < Duration::from_millis((ready + 3100).min(8000)));
    }
}
