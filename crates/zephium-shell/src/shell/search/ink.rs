//! Drawing helpers of the look before this one, for the workflow
//! board until it moves over. Nothing new uses them.

use std::sync::Arc;

use gpui::prelude::FluentBuilder as _;
use gpui::StyledImage as _;
use gpui::{
    canvas, div, point, px, AnyElement, FontWeight, Hsla, IntoElement, ParentElement, Pixels,
    RenderImage, SharedString, Styled,
};
use zephium_ui::look::Look;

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
