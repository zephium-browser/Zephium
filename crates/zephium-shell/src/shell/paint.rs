//! Small painting helpers for what the canvas draws directly.

use gpui::{
    font, point, px, size, App, Bounds, Corners, FontWeight, Hsla, Pixels, RenderImage,
    SharedString, TextAlign, TextRun, Window,
};
use gpui::{BoxShadow, TruncateFrom};
use std::sync::Arc;

use zephium_ui::look::text;
use zephium_ui::parts::whole_words;

/// One line of text, cut with an ellipsis to `max`. Returns its width.
/// How one painted line of text looks, and the room it has.
pub struct Text {
    pub size: f32,
    pub weight: FontWeight,
    pub color: Hsla,
    pub max: f32,
}

/// One letter that stands for something, in the middle of its place.
pub fn letter(
    window: &mut Window,
    cx: &mut App,
    letter: SharedString,
    middle: gpui::Point<Pixels>,
    size: Pixels,
    color: Hsla,
) {
    let mut f = font(text::family());
    f.weight = FontWeight::MEDIUM;
    let run = TextRun {
        len: letter.len(),
        font: f,
        color,
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let system = window.text_system();
    let line = system.shape_line(letter, size, &[run], None);
    let high = size * 1.3;
    let from = point(middle.x - line.width() / 2., middle.y - high / 2.);
    let _ = line.paint(from, high, gpui::TextAlign::Left, None, window, cx);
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
    // Reuse GPUI's window line cache for both fitting and painting. A
    // wrapper would measure every character again at each new size.
    let font_size = zephium_ui::tokens::canvas_text_size(px(size_px));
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
            let room = px(max) - shape("…".into()).width;
            let end = line.index_for_x(room).unwrap_or(text.len());
            shape(format!("{}…", &text[..whole_words(&text, end)]).into())
        }
        _ => {
            let mut wrapper = cx.text_system().line_wrapper(f.clone(), font_size);
            match wrapper.truncation_range(&text, px(max), "…", TruncateFrom::End) {
                Some(cut) => shape(format!("{}…", &text[..whole_words(&text, cut.start)]).into()),
                None => shape(text),
            }
        }
    };
    if color.a > 0. {
        let height = px(size_px * 1.3);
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

pub fn first_page(
    window: &mut Window,
    slot: Bounds<Pixels>,
    radii: Corners<Pixels>,
    image: Arc<RenderImage>,
) {
    let width = slot.size.width;
    let height = width / crate::media::aspect(&image);
    let bounds = Bounds::new(slot.origin, size(width, height));
    let _ = window.paint_image(bounds.intersect(&slot), bounds, radii, image, 0, false);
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
