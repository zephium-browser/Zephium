//! CPU frame cost with GPUI's test platform. No OS window or application loop.
use anyhow::Result;
use gpui::AppContext as _;
use gpui::{
    div, fill, point, px, quad, rgb, size, AnyView, App, Bounds, Context, HeadlessAppContext,
    IntoElement, ParentElement, Render, SharedString, Styled, TextAlign, Window,
};
use image::{ImageFormat, Rgba, RgbaImage};
use std::{
    io::Cursor,
    sync::Arc,
    time::{Duration, Instant},
};
use zephium_canvas::{
    model::{Camera, Detail, Id, Point, Rect},
    Canvas, CardFrame, Cards, Image, Scene, Style,
};

struct Load(Vec<Image>);
struct Title(SharedString);
impl Render for Title {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .p_3()
            .text_color(rgb(0x263039))
            .child(self.0.clone())
    }
}

impl Cards for Load {
    fn label(&self, id: Id) -> SharedString {
        let kind = match id % 10 {
            0 => "Image",
            1 | 4 | 8 => "Page",
            2 | 7 => "Note",
            3 | 9 => "Search",
            _ => "Task",
        };
        format!("{kind}  {:03}", id + 1).into()
    }
    fn full(&mut self, id: Id, _: &mut Window, cx: &mut App) -> Option<AnyView> {
        let title = self.label(id);
        Some(cx.new(|_| Title(title)).into())
    }
    fn image(&self, id: Id) -> Option<Image> {
        if id.is_multiple_of(10) {
            self.0.get((id / 10) as usize).cloned()
        } else {
            None
        }
    }
    fn paint(&self, card: &CardFrame, window: &mut Window, cx: &mut App) {
        let Rect { origin, size: s } = card.bounds;
        let z = card.scale;
        let area = |x, y, w, h| {
            Bounds::new(
                point(px(origin.x + x * z), px(origin.y + y * z)),
                size(px(w * z), px(h * z)),
            )
        };
        let w = s.x / z;
        let h = s.y / z;
        let color = match card.id % 10 {
            2 | 7 => 0xfffaeb,
            5 | 6 => 0xf2f9f6,
            _ => 0xffffff,
        };
        window.paint_quad(quad(
            area(0., 0., w, h),
            px(9. * z),
            rgb(color),
            px(1.),
            rgb(0xd0d5da),
            Default::default(),
        ));
        if card.detail == Detail::Simplified
            && let Some(font) = card.text_size
        {
            let label = self.label(card.id);
            let mut run = window.text_style().to_run(label.len());
            run.color = rgb(0x263039).into();
            let line = window
                .text_system()
                .shape_line(label, px(font.max(10.)), &[run], None);
            let _ = line.paint(
                area(12., 12., w, 24.).origin,
                px(18. * z),
                TextAlign::Left,
                None,
                window,
                cx,
            );
        }
        let top = if card.detail == Detail::Far { 12. } else { 42. };
        if let Some(image) = &card.image {
            let b = area(12., top, w - 24., h - top - 12.);
            let _ = window.paint_image(b, b, px(4. * z).into(), image.clone(), 0, false);
        } else {
            for i in 0..3 {
                let width = (w - 24.) * (0.5 + ((card.id + 3 * i) % 9) as f32 * 0.055);
                window.paint_quad(fill(
                    area(12., top + 15. * i as f32, width, 5.),
                    rgb(0xdde3e6),
                ));
            }
        }
    }
}

fn fixtures() -> Result<(Scene, Load)> {
    let mut scene = Scene::default();
    let mut images = Vec::new();
    for id in 0_u128..500 {
        let x = (id % 25) as f32 * 228.;
        let y = (id / 25) as f32 * 172.;
        let h = if id.is_multiple_of(10) { 152. } else { 124. };
        scene.cards.set(id, Rect::new(x, y, 196., h));
        if !id.is_multiple_of(5) {
            scene.connections.push((id - 1, id));
        }
        if id.is_multiple_of(10) {
            let mut data = Cursor::new(Vec::new());
            RgbaImage::from_fn(320, 200, |x, y| {
                let wave = (((x + id as u32) as f32 * 0.03).sin() * 32. + 108.) as u32;
                if y > wave {
                    Rgba([48 + (id % 70) as u8, 108, 124, 255])
                } else {
                    Rgba([170 + (x / 5) as u8, 202, 224 - (y / 3) as u8, 255])
                }
            })
            .write_to(&mut data, ImageFormat::Png)?;
            images.push(Image {
                key: images.len() as u64,
                bytes: data.into_inner().into(),
            });
        }
    }
    Ok((scene, Load(images)))
}

fn memory(label: &str) {
    if let Some(stats) = memory_stats::memory_stats() {
        println!(
            "{label} RSS {:.1} MiB",
            stats.physical_mem as f64 / 1048576.
        );
    }
}

fn main() -> Result<()> {
    let (scene, load) = fixtures()?;
    let style = Style {
        label: "Load".into(),
        ground: rgb(0xeceff1).into(),
        connection: rgb(0x939fa7).into(),
        selection: rgb(0x407aa8).into(),
        grid: None,
        lift: Duration::ZERO,
        drag: 0.,
        connects: true,
        text_size: 16.,
        travel: Duration::ZERO,
    };
    memory("before canvas");
    let mut cx = HeadlessAppContext::with_platform(
        gpui_platform::current_text_system(),
        Arc::new(()),
        || {
            gpui_platform::current_headless_renderer().or_else(|e| {
                eprintln!("Offscreen renderer unavailable: {e}");
                Ok(None)
            })
        },
    );
    let handle = cx.open_window(size(px(1280.), px(800.)), |window, cx| {
        cx.new(|cx| Canvas::new(scene, load, style, 32 * 1024 * 1024, window, cx))
    })?;
    handle.update(&mut cx, |canvas, _, cx| {
        canvas.set_camera(Camera::new(Point::new(555., 350.), 1.), cx);
    })?;
    cx.run_until_parked();
    match cx.capture_screenshot(handle.into()) {
        Ok(frame) => {
            frame.save("canvas-load.png")?;
            println!("Wrote canvas-load.png");
        }
        Err(e) => eprintln!("No PNG: {e}"),
    }
    let mut times = Vec::new();
    let mut peak = 0;
    for frame in 0..360 {
        let t = frame as f32 / 359.;
        let center = Point::new(555. + 4500. * t, 350. + 2700. * t);
        let zoom = 0.82 + 0.48 * (t * std::f32::consts::TAU).cos();
        let start = Instant::now();
        handle.update(&mut cx, |canvas, _, cx| {
            canvas.set_camera(Camera::new(center, canvas.camera().zoom()), cx);
            canvas.zoom_at(
                Point::new(640., 400.),
                zoom / canvas.camera().zoom(),
                frame == 359,
                cx,
            );
            peak = peak.max(canvas.image_bytes());
        })?;
        times.push(start.elapsed().as_secs_f64() * 1000.);
        cx.run_until_parked();
    }
    times.sort_by(f64::total_cmp);
    let p = |n: usize| times[(times.len() * n).div_ceil(100) - 1];
    println!(
        "500 cards, 50 images, 360 CPU frames (ms) p50 {:.2} p95 {:.2} p99 {:.2}",
        p(50),
        p(95),
        p(99)
    );
    println!("Peak decoded cache {:.2} MiB", peak as f64 / 1048576.);
    memory("after script");
    handle.update(&mut cx, |canvas, _, cx| {
        canvas.set_scene(Scene::default(), cx)
    })?;
    cx.run_until_parked();
    println!(
        "Released scene, decoded bytes {}",
        handle.read_with(&cx, |canvas, _| canvas.image_bytes())?
    );
    memory("after release");
    Ok(())
}
