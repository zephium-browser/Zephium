//! Study: the lit edge, drawn by the app itself. `cargo run -p zephium-ui --example edge -- <dir>`

use std::{f32::consts::PI, sync::Arc};

use gpui::*;

/// Strokes a rounded rectangle whose brightness follows the way the edge faces:
/// brightest towards and away from the light, nothing where it runs along it.
fn lit_edge(bounds: Bounds<Pixels>, radius: f32, ink: Hsla, strength: f32, window: &mut Window) {
    let line = 1.0_f32;
    let (x0, y0) = (
        f32::from(bounds.left()) + line / 2.,
        f32::from(bounds.top()) + line / 2.,
    );
    let (x1, y1) = (
        f32::from(bounds.right()) - line / 2.,
        f32::from(bounds.bottom()) - line / 2.,
    );
    let r = (radius - line / 2.).min((x1 - x0) / 2.).min((y1 - y0) / 2.);
    let light = |a: f32| (a.cos() + a.sin()).abs() / 2f32.sqrt();
    let mut stroke = |points: &[(f32, f32)], alpha: f32| {
        let mut path = PathBuilder::stroke(px(line));
        path.move_to(point(px(points[0].0), px(points[0].1)));
        for p in &points[1..] {
            path.line_to(point(px(p.0), px(p.1)));
        }
        if let Ok(path) = path.build() {
            window.paint_path(path, ink.opacity(strength * alpha));
        }
    };
    let side = light(0.);
    if x1 - x0 > 2. * r {
        stroke(&[(x0 + r, y0), (x1 - r, y0)], side);
        stroke(&[(x0 + r, y1), (x1 - r, y1)], side);
    }
    if y1 - y0 > 2. * r {
        stroke(&[(x0, y0 + r), (x0, y1 - r)], side);
        stroke(&[(x1, y0 + r), (x1, y1 - r)], side);
    }
    const STEPS: usize = 14;
    for (cx, cy, from) in [
        (x1 - r, y1 - r, 0.),
        (x0 + r, y1 - r, PI / 2.),
        (x0 + r, y0 + r, PI),
        (x1 - r, y0 + r, 1.5 * PI),
    ] {
        for i in 0..STEPS {
            let at = |t: f32| from + PI / 2. * t / STEPS as f32;
            let (a, m, b) = (at(i as f32), at(i as f32 + 0.5), at(i as f32 + 1.));
            let p = |a: f32| (cx + r * a.cos(), cy + r * a.sin());
            stroke(&[p(a), p(m), p(b)], light(m));
        }
    }
}

#[derive(Clone, Copy)]
struct Tone {
    back: Hsla,
    panel: Hsla,
    ink: Hsla,
    strength: f32,
}

fn shape(w: f32, h: f32, radius: f32, fill: Hsla, tone: Tone, lit: bool) -> Div {
    let edge = canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            if lit {
                lit_edge(bounds, radius, tone.ink, tone.strength, window);
            }
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full();
    let base = div()
        .relative()
        .flex()
        .items_center()
        .w(px(w))
        .h(px(h))
        .rounded(px(radius))
        .bg(fill);
    let base = if lit {
        base
    } else {
        base.border_1()
            .border_color(tone.ink.opacity(tone.strength * 0.7))
    };
    base.child(edge)
}

struct Study;

impl Study {
    fn half(tone: Tone) -> impl IntoElement {
        let text = move |s: &'static str, o: f32| {
            div()
                .text_size(px(13.))
                .text_color(tone.ink.opacity(o))
                .child(s)
        };
        let row = move |lit: bool| {
            div()
                .flex()
                .items_center()
                .gap(px(12.))
                .child(
                    shape(36., 36., 18., tone.panel, tone, lit)
                        .justify_center()
                        .child(text("+", 0.8)),
                )
                .child(
                    shape(236., 36., 18., tone.panel, tone, lit)
                        .px(px(14.))
                        .child(text("Ask or enter an address", 0.4)),
                )
                .child(
                    shape(72., 28., 14., tone.ink.opacity(0.05), tone, lit)
                        .justify_center()
                        .child(text("Review", 0.85)),
                )
        };
        div().flex_1().h_full().bg(tone.back).p(px(16.)).child(
            shape(420., 268., 16., tone.panel, tone, true)
                .flex_col()
                .items_start()
                .justify_center()
                .gap(px(10.))
                .px(px(20.))
                .child(text("Plain line", 0.45))
                .child(row(false))
                .child(div().h(px(14.)))
                .child(text("Lit edge", 0.45))
                .child(row(true)),
        )
    }
}

impl Render for Study {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let grey = |v: f32| hsla(0., 0., v, 1.);
        div()
            .flex()
            .size_full()
            .child(Self::half(Tone {
                back: grey(0.05),
                panel: grey(0.094),
                ink: grey(1.),
                strength: 0.17,
            }))
            .child(Self::half(Tone {
                back: grey(0.90),
                panel: grey(0.965),
                ink: grey(0.),
                strength: 0.2,
            }))
    }
}

fn main() -> anyhow::Result<()> {
    let dir = std::env::args().nth(1).unwrap_or_else(|| ".".into());
    let mut cx = HeadlessAppContext::with_platform(
        gpui_platform::current_text_system(),
        Arc::new(zephium_ui::Assets),
        gpui_platform::current_headless_renderer,
    );
    cx.update(|cx| {
        gpui_component::init(cx);
        zephium_ui::theme::install(zephium_ui::Appearance::Dark, cx);
    });
    let handle = cx.open_window(size(px(904.), px(300.)), |_, cx| cx.new(|_| Study))?;
    let any: AnyWindowHandle = handle.into();
    for _ in 0..3 {
        cx.run_until_parked();
        cx.update_window(any, |_, window, cx| {
            window.refresh();
            window.draw(cx).clear(cx)
        })?;
    }
    let image = cx.capture_screenshot(any)?;
    let path = std::path::Path::new(&dir).join("edge.png");
    image.save(&path)?;
    println!("{} {}x{}", path.display(), image.width(), image.height());
    Ok(())
}
