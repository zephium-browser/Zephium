//! Small painting helpers for what the canvas draws directly.

use gpui::{
    font, point, px, size, App, Bounds, Corners, FontWeight, Hsla, Pixels, RenderImage,
    SharedString, TextAlign, TextRun, Window,
};
use gpui::{BoxShadow, TruncateFrom};
use std::sync::Arc;

use zephium_ui::look::text;

/// One line of text, cut with an ellipsis to `max`. Returns its width.
/// How one painted line of text looks, and the room it has.
pub struct Text {
    pub size: f32,
    pub weight: FontWeight,
    pub color: Hsla,
    pub max: f32,
}

pub fn line(
    window: &mut Window,
    cx: &mut App,
    text: &str,
    origin: gpui::Point<Pixels>,
    style: Text,
) -> f32 {
    let Text {
        size: size_px,
        weight,
        color,
        max,
    } = style;
    if text.is_empty() || max < size_px || size_px < 3. {
        return 0.;
    }
    let mut f = font(text::family());
    f.weight = weight;
    let run = |len| TextRun {
        len,
        font: f.clone(),
        color,
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let font_size = px(size_px);
    let runs = [run(text.len())];
    let mut wrapper = cx.text_system().line_wrapper(f.clone(), font_size);
    let (cut, runs) = wrapper.truncate_line(
        SharedString::from(text.to_owned()),
        px(max),
        "…",
        &runs,
        TruncateFrom::End,
    );
    let shaped = window.text_system().shape_line(cut, font_size, &runs, None);
    let height = px((size_px * 1.3).round());
    let _ = shaped.paint(origin, height, TextAlign::Left, None, window, cx);
    f32::from(shaped.width)
}

/// Paints `image` covering `slot`, anchored at the top, clipped to `radii`.
pub fn cover(
    window: &mut Window,
    slot: Bounds<Pixels>,
    radii: Corners<Pixels>,
    image: Arc<RenderImage>,
) {
    let aspect = crate::media::aspect(&image);
    let w = slot.size.width;
    let h = slot.size.height;
    let (iw, ih) = if f32::from(w) / f32::from(h).max(1.) > aspect {
        (w, w / aspect)
    } else {
        (h * aspect, h)
    };
    let origin = point(slot.origin.x + (w - iw) / 2., slot.origin.y);
    let _ = window.paint_image(
        slot,
        Bounds::new(origin, size(iw, ih)),
        radii,
        image,
        0,
        false,
    );
}

/// Paints `image` whole inside `slot`, centred.
pub fn contain(window: &mut Window, slot: Bounds<Pixels>, radius: Pixels, image: Arc<RenderImage>) {
    let aspect = crate::media::aspect(&image);
    let w = slot.size.width;
    let h = slot.size.height;
    let (iw, ih) = if f32::from(w) / f32::from(h).max(1.) > aspect {
        (h * aspect, h)
    } else {
        (w, w / aspect)
    };
    let b = Bounds::new(
        point(slot.origin.x + (w - iw) / 2., slot.origin.y + (h - ih) / 2.),
        size(iw, ih),
    );
    let _ = window.paint_image(b, b, Corners::all(radius), image, 0, false);
}

pub fn shadows(window: &mut Window, b: Bounds<Pixels>, radius: Pixels, layers: &[BoxShadow]) {
    window.paint_drop_shadows(b, Corners::all(radius), layers);
}

pub fn mix(a: Hsla, b: Hsla, t: f32) -> Hsla {
    let a = a.to_rgb();
    let b = b.to_rgb();
    gpui::Rgba {
        r: a.r + (b.r - a.r) * t,
        g: a.g + (b.g - a.g) * t,
        b: a.b + (b.b - a.b) * t,
        a: a.a + (b.a - a.a) * t,
    }
    .into()
}
