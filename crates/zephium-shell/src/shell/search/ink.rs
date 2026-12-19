//! Drawing helpers of the look before this one, for the answers and the
//! workflow board until those screens move over. Nothing new uses them.

use std::sync::Arc;

use gpui::prelude::FluentBuilder as _;
use gpui::StyledImage as _;
use gpui::{
    canvas, div, point, px, AnyElement, FontWeight, Hsla, IntoElement, ParentElement, Pixels,
    RenderImage, SharedString, Styled,
};
use zephium_canvas::model::{Point, Rect};
use zephium_ui::look::{Look, TextStep};

/// A picture with its own proportions.
#[derive(Clone)]
pub struct Picture {
    pub image: Option<Arc<RenderImage>>,
    pub width: u32,
    pub height: u32,
}

impl Picture {
    pub(in crate::shell) fn aspect(&self) -> f32 {
        if self.height == 0 {
            1.
        } else {
            (self.width as f32 / self.height as f32).clamp(0.4, 3.)
        }
    }
}

#[derive(Clone, Copy)]
pub(in crate::shell) struct Z(pub f32);

impl Z {
    pub(in crate::shell) fn u(self, v: f32) -> Pixels {
        px(v * self.0)
    }
    /// A token's length at this zoom.
    pub(in crate::shell) fn of(self, v: Pixels) -> Pixels {
        v * self.0
    }
    /// Text is drawn while it can be read; below that it becomes a bar.
    pub(in crate::shell) fn reads(self, size: f32) -> bool {
        size * self.0 >= 6.5
    }
}

pub(in crate::shell) struct Ink {
    pub look: Look,
    pub z: Z,
}

impl Ink {
    /// Words on a step of the type scale, at this zoom.
    pub(in crate::shell) fn step(
        &self,
        s: impl Into<SharedString>,
        step: TextStep,
        lines: usize,
        color: Hsla,
        weight: FontWeight,
    ) -> AnyElement {
        self.text(
            s,
            f32::from(step.size),
            f32::from(step.line),
            lines,
            color,
            weight,
        )
    }

    /// A site's mark at this zoom: its icon, or its first letter.
    pub(in crate::shell) fn site_mark(
        &self,
        icon: Option<std::sync::Arc<gpui::RenderImage>>,
        site: &str,
        size: Pixels,
    ) -> AnyElement {
        let size = self.z.of(size);
        match icon {
            Some(icon) => {
                zephium_ui::Glyph::Image(icon).render(size, self.look.palette.text.primary)
            }
            None => zephium_ui::Glyph::letter(site).render(size, self.look.palette.text.primary),
        }
    }

    pub(in crate::shell) fn text(
        &self,
        s: impl Into<SharedString>,
        size: f32,
        line: f32,
        lines: usize,
        color: Hsla,
        weight: FontWeight,
    ) -> AnyElement {
        let z = self.z;
        let s = s.into();
        if !z.reads(size) {
            let p = self.look.palette;
            let w = (s.len() as f32 * size * 0.5).min(600.);
            return div()
                .h(z.u(line * lines.min(2) as f32))
                .flex()
                .flex_col()
                .justify_center()
                .gap(z.u(line - size * 0.7))
                .children((0..lines.min(2)).map(|i| {
                    div()
                        .h(z.u(size * 0.62))
                        .w(z.u(if i == 0 { w } else { w * 0.6 }))
                        .max_w_full()
                        .rounded(z.u(size * 0.3))
                        .bg(p
                            .text
                            .tertiary
                            .opacity(if weight.0 >= 600. { 0.55 } else { 0.32 }))
                }))
                .into_any_element();
        }
        div()
            .text_size(z.u(size))
            .line_height(z.u(line))
            .font_weight(weight)
            .text_color(color)
            .when(lines == 1, |el| el.truncate())
            .when(lines > 1, |el| el.line_clamp(lines).text_ellipsis())
            .child(s)
            .into_any_element()
    }
}

pub(in crate::shell) fn picture(
    pic: &Picture,
    w: Pixels,
    h: Pixels,
    round: Pixels,
    look: &Look,
) -> AnyElement {
    let p = look.palette;
    match &pic.image {
        Some(img) => gpui::img(img.clone())
            .w(w)
            .h(h)
            .rounded(round)
            .object_fit(gpui::ObjectFit::Cover)
            .into_any_element(),
        None => div()
            .w(w)
            .h(h)
            .rounded(round)
            .bg(p.control.fill)
            .into_any_element(),
    }
}

pub(in crate::shell) fn spark(series: Vec<f32>, color: Hsla, fill: bool) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |b, _, window, _| {
            if series.len() < 2 {
                return;
            }
            let (lo, hi) = series
                .iter()
                .fold((f32::MAX, f32::MIN), |(l, h), v| (l.min(*v), h.max(*v)));
            let span = (hi - lo).max(1e-3);
            let w = f32::from(b.size.width);
            let h = f32::from(b.size.height);
            let at = |i: usize, v: f32| {
                point(
                    b.origin.x + px(w * i as f32 / (series.len() - 1) as f32),
                    b.origin.y + px(2. + (h - 4.) * (1. - (v - lo) / span)),
                )
            };
            if fill {
                let mut area = gpui::PathBuilder::fill();
                area.move_to(point(b.origin.x, b.origin.y + b.size.height));
                for (i, v) in series.iter().enumerate() {
                    area.line_to(at(i, *v));
                }
                area.line_to(point(b.origin.x + b.size.width, b.origin.y + b.size.height));
                area.close();
                if let Ok(path) = area.build() {
                    window.paint_path(path, color.opacity(0.10));
                }
            }
            let mut line = gpui::PathBuilder::stroke(px((w / 180.).clamp(1., 2.)));
            line.move_to(at(0, series[0]));
            for (i, v) in series.iter().enumerate().skip(1) {
                line.line_to(at(i, *v));
            }
            if let Ok(path) = line.build() {
                window.paint_path(path, color);
            }
        },
    )
    .size_full()
}

pub(in crate::shell) struct Line {
    from: Point,
    to: Point,
    color: Hsla,
    bends: Option<[Point; 2]>,
}

/// Use an empty channel between the cards or around their outside edges.
/// If a card is boxed in, leave just the highlight.
pub(in crate::shell) fn source_line(
    a: Rect,
    b: Rect,
    others: impl Iterator<Item = Rect>,
    color: Hsla,
) -> Option<Line> {
    let mut blocked: Vec<_> = others.map(|r| r.expand(Point::new(4., 4.))).collect();
    blocked.extend([a, b]);
    let all = blocked.iter().copied().fold(a, super::super::join);
    let mut best = None;
    let mut length = f32::INFINITY;
    for vertical in [true, false] {
        let axis = |p: Point| if vertical { p.x } else { p.y };
        let cross = |p: Point| if vertical { p.y } else { p.x };
        let point = |u, v| {
            if vertical {
                Point::new(u, v)
            } else {
                Point::new(v, u)
            }
        };
        let mid = (axis(a.center()) + axis(b.center())) * 0.5;
        let edge = |r: Rect, u: f32| {
            if u < axis(r.center()) {
                axis(r.origin)
            } else {
                axis(r.end())
            }
        };
        let channels = [
            (edge(a, mid) + edge(b, mid)) * 0.5,
            axis(all.origin) - 12.,
            axis(all.end()) + 12.,
            axis(a.origin).min(axis(b.origin)) - 12.,
            axis(a.end()).max(axis(b.end())) + 12.,
        ];
        for u in channels {
            let v = cross(a.center());
            let w = cross(b.center());
            let from = point(edge(a, u), v);
            let to = point(edge(b, u), w);
            let bends = [point(u, v), point(u, w)];
            let distance = (axis(from) - u).abs() + (v - w).abs() + (u - axis(to)).abs();
            if distance >= length
                || [from, bends[0], bends[1], to]
                    .windows(2)
                    .any(|s| blocked.iter().any(|r| segment_hits(s[0], s[1], *r)))
            {
                continue;
            }
            best = Some(Line {
                from,
                to,
                bends: Some(bends),
                color,
            });
            length = distance;
        }
    }
    best
}

fn segment_hits(a: Point, b: Point, r: Rect) -> bool {
    a.x.max(b.x) > r.origin.x
        && a.x.min(b.x) < r.end().x
        && a.y.max(b.y) > r.origin.y
        && a.y.min(b.y) < r.end().y
}

#[test]
fn a_citation_goes_around_the_middle_card() {
    let a = Rect::new(0., 0., 100., 100.);
    let b = Rect::new(400., 0., 100., 100.);
    let card = Rect::new(200., -50., 100., 200.);
    let l = source_line(a, b, [card].into_iter(), gpui::black()).unwrap();
    let [x, y] = l.bends.unwrap();
    assert!(x.y == y.y && (x.y < -50. || x.y > 150.));
    assert!(source_line(a, b, [a].into_iter(), gpui::black()).is_none());
}

pub(in crate::shell) fn lines_element(lines: Vec<Line>) -> AnyElement {
    canvas(
        |_, _, _| {},
        move |b, _, window, _| {
            for l in &lines {
                let o = b.origin;
                let a = point(o.x + px(l.from.x), o.y + px(l.from.y));
                let e = point(o.x + px(l.to.x), o.y + px(l.to.y));
                let dx = (l.to.x - l.from.x) * 0.5;
                let dy = (l.to.y - l.from.y) * 0.5;
                // Leave along the longer direction, so lines read as calm arcs.
                let (c1, c2) = if dx.abs() >= dy.abs() {
                    (point(a.x + px(dx), a.y), point(e.x - px(dx), e.y))
                } else {
                    (point(a.x, a.y + px(dy)), point(e.x, e.y - px(dy)))
                };
                let mut path = gpui::PathBuilder::stroke(zephium_ui::tokens::line::link());
                path.move_to(a);
                if l.bends.is_some() {
                    for v in l.bends.iter().flatten() {
                        path.line_to(point(o.x + px(v.x), o.y + px(v.y)));
                    }
                    path.line_to(e);
                } else {
                    path.cubic_bezier_to(e, c1, c2);
                }
                if let Ok(path) = path.build() {
                    window.paint_path(path, l.color);
                }
                let r = zephium_ui::tokens::line::link() * 2.;
                let mut dot = gpui::PathBuilder::fill();
                dot.move_to(point(e.x + r, e.y));
                dot.arc_to(point(r, r), px(0.), false, true, point(e.x - r, e.y));
                dot.arc_to(point(r, r), px(0.), false, true, point(e.x + r, e.y));
                if let Ok(path) = dot.build() {
                    window.paint_path(path, l.color);
                }
            }
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
    .into_any_element()
}
