//! Small painting helpers for what the canvas draws directly.

use gpui::{
    font, point, px, size, App, Bounds, Corners, FontWeight, Hsla, Pixels, RenderImage,
    SharedString, TextAlign, TextRun, Window,
};
use gpui::{BoxShadow, TruncateFrom};
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

use zephium_ui::look::text;
use zephium_ui::parts::whole_words;

thread_local! {
    static ELLIPSIS_WIDTH: RefCell<HashMap<(&'static str, u32, u32), Pixels>> = RefCell::default();
}

fn ellipsis_width(
    window: &Window,
    family: &'static str,
    f: &gpui::Font,
    font_size: Pixels,
    color: Hsla,
) -> Pixels {
    let key = (family, f.weight.0.to_bits(), f32::from(font_size).to_bits());
    ELLIPSIS_WIDTH.with_borrow_mut(|cache| {
        if let Some(&width) = cache.get(&key) {
            return width;
        }
        if cache.len() > 256 {
            cache.clear();
        }
        let runs = [TextRun {
            len: "…".len(),
            font: f.clone(),
            color,
            background_color: None,
            underline: None,
            strikethrough: None,
        }];
        let width = window
            .text_system()
            .shape_line(SharedString::new_static("…"), font_size, &runs, None)
            .width;
        cache.insert(key, width);
        width
    })
}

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
    text: SharedString,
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
    let family = text::family();
    let mut f = font(family);
    f.weight = weight;
    let run = |len| TextRun {
        len,
        font: f.clone(),
        color,
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    // Reuse GPUI's window line cache for both fitting and painting. A
    // wrapper would measure every character again at each new size.
    let font_size = px((size_px * 2.).round() / 2.);
    let shape = |words: SharedString| {
        let runs = [run(words.len())];
        window
            .text_system()
            .shape_line(words, font_size, &runs, None)
    };
    let text = match text.find(['\n', '\r']) {
        Some(end) => text[..end].to_owned().into(),
        None => text,
    };
    // Avoid shaping a whole long note to find its first visible words.
    let full = (text.len() <= 1024).then(|| shape(text.clone()));
    let shaped = match full {
        Some(line) if line.width <= px(max) => line,
        Some(line) if text.is_ascii() => {
            let room = px(max) - ellipsis_width(window, family, &f, font_size, color);
            let end = line.index_for_x(room).unwrap_or(text.len());
            let cut = whole_words(&text, end);
            let mut truncated = String::with_capacity(cut + "…".len());
            truncated.push_str(&text[..cut]);
            truncated.push('…');
            shape(truncated.into())
        }
        _ => {
            let mut wrapper = cx.text_system().line_wrapper(f.clone(), font_size);
            match wrapper.truncation_range(&text, px(max), "…", TruncateFrom::End) {
                Some(cut) => {
                    let cut = whole_words(&text, cut.start);
                    let mut truncated = String::with_capacity(cut + "…".len());
                    truncated.push_str(&text[..cut]);
                    truncated.push('…');
                    shape(truncated.into())
                }
                None => shape(text),
            }
        }
    };
    if color.a > 0. {
        let height = px((size_px * 1.3).round());
        let _ = shaped.paint(origin, height, TextAlign::Left, None, window, cx);
    }
    f32::from(shaped.width)
}

/// Paints `image` covering `slot`, clipped to `radii`. What does not fit is
/// cut at the right and the foot: a page begins at its top left.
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
    let _ = window.paint_image(
        slot,
        Bounds::new(slot.origin, size(iw, ih)),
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
