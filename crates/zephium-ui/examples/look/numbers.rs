//! The look in numbers: contrast of words and control boundaries, and what
//! the lit edge costs to draw.

use std::time::{Duration, Instant};

use gpui::{
    canvas, div, fill, px, size as area, AppContext as _, Bounds, Context, Hsla, IntoElement,
    ParentElement, Render, Rgba, Styled, Window,
};

use crate::material::{Outline, Reach, Relief};
use crate::studio::Studio;
use crate::tokens::{radius, size, ActiveLook as _, Look, Mode};

fn luminance(color: Hsla) -> f32 {
    let c = Rgba::from(color);
    let part = |v: f32| {
        if v <= 0.040_45 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * part(c.r) + 0.7152 * part(c.g) + 0.0722 * part(c.b)
}

/// The contrast of `ink` as it comes out over `ground`.
fn contrast(ink: Hsla, ground: Hsla) -> f32 {
    let (a, b) = (luminance(ground.blend(ink)), luminance(ground));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// Prints the contrast of everything that has to be read or found.
pub fn contrasts() {
    for mode in [Mode::Dark, Mode::Light] {
        let look = Look::new(mode);
        let tones = [
            ("canvas", look.tone.well),
            ("window", look.tone.material),
            ("card", look.tone.raised),
            ("menu", look.tone.overlay),
        ];
        println!(
            "\n{mode:?}{:>21}{:>9}{:>9}{:>9}",
            "canvas", "window", "card", "menu"
        );
        let row = |name: &str, ink: Hsla| {
            let cells: String = tones
                .iter()
                .map(|(_, ground)| format!("{:>9.2}", contrast(ink, *ground)))
                .collect();
            println!("{name:<16}{cells}");
        };
        row("primary", look.ink.primary);
        row("secondary", look.ink.secondary);
        row("tertiary", look.ink.tertiary);
        row("link", look.accent.text);
        row("good", look.status.good.text);
        row("wait", look.status.wait.text);
        row("bad", look.status.bad.text);
        row("focus ring", look.accent.solid);
        row("main button", look.main.rest.bottom);
        let e = &look.edge;
        row("button, near", e.near_ink.opacity(e.raised.near));
        row(
            "button, far",
            e.far_ink.opacity(e.raised.far + e.raised.base),
        );
        row("field, rest", e.far_ink.opacity(e.level.far + e.level.base));
        row("empty check", look.check_line());
        let groove = look.tone.raised.blend(look.fill.groove);
        println!(
            "slab on groove {:.2}, index on slab {:.2}, accent on groove {:.2}, words on main {:.2}",
            contrast(look.fill.slab.bottom, groove),
            contrast(look.ink.primary, look.fill.slab.top),
            contrast(look.accent.solid, groove),
            contrast(look.ink.on_ink, look.main.rest.bottom),
        );
        for (name, tint) in [
            ("accent", look.accent),
            ("good", look.status.good),
            ("wait", look.status.wait),
            ("bad", look.status.bad),
        ] {
            let ground = look.tone.raised.blend(tint.wash);
            println!("{name} badge {:.2}", contrast(tint.text, ground));
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Bare,
    Border,
    Lit,
}

/// A wall of buttons' bodies, with one kind of edge.
struct Wall(Kind);

const ACROSS: usize = 20;
const DOWN: usize = 20;

impl Render for Wall {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = cx.look();
        let kind = self.0;
        div().size_full().bg(look.tone.raised).child(
            canvas(
                |_, _, _| (),
                move |_, _, window, _| {
                    let edge = look.edge(Relief::Raised, Reach::Control);
                    let body = area(px(56.), size::CONTROL_M);
                    for i in 0..ACROSS * DOWN {
                        let at = gpui::point(
                            px(8.) + (body.width + px(8.)) * (i % ACROSS) as f32,
                            px(8.) + (body.height + px(8.)) * (i / ACROSS) as f32,
                        );
                        let bounds = Bounds::new(at, body);
                        let mut quad = fill(bounds, look.fill.rest).corner_radii(radius::GROOVE);
                        if kind == Kind::Border {
                            quad = quad.border_widths(px(1.)).border_color(look.ink.faint);
                        }
                        window.paint_quad(quad);
                        if kind == Kind::Lit {
                            Outline::rounded(bounds, radius::GROOVE).paint(&edge, window);
                        }
                    }
                },
            )
            .size_full(),
        )
    }
}

/// Times a frame with and without the edge. The difference, shared out, is
/// the cost of one.
pub fn cost(studio: &mut Studio) -> anyhow::Result<()> {
    const FRAMES: u32 = 60;
    let walls = (ACROSS * DOWN) as f64;
    println!("\n{walls} shapes, middle of {FRAMES} frames");
    let mut base = [0.; 2];
    for kind in [Kind::Bare, Kind::Border, Kind::Lit] {
        let window = studio
            .cx
            .open_window(area(px(1300.), px(780.)), move |_, cx| {
                cx.new(|_| Wall(kind))
            })?;
        studio.cx.run_until_parked();
        let (mut built, mut shown) = (Vec::new(), Vec::new());
        for _ in 0..FRAMES {
            let start = Instant::now();
            studio.refresh(window.into())?;
            built.push(start.elapsed());
            let start = Instant::now();
            studio.cx.capture_screenshot(window.into())?;
            shown.push(start.elapsed());
        }
        let middle = |times: &mut Vec<Duration>| {
            times.sort();
            times[times.len() / 2].as_secs_f64() * 1e6
        };
        let now = [middle(&mut built), middle(&mut shown)];
        if kind == Kind::Bare {
            base = now;
        }
        println!(
            "{kind:?}: build {:.0} us, draw and read back {:.0} us; one edge {:.2} us and {:.2} us",
            now[0],
            now[1],
            (now[0] - base[0]) / walls,
            (now[1] - base[1]) / walls,
        );
        studio
            .cx
            .update_window(window.into(), |_, window, _| window.remove_window())?;
    }
    Ok(())
}
