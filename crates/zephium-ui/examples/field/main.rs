//! Forms of the field, drawn with made-up content.
//!
//! `cargo run -p zephium-ui --example field -- <directory> [name …]`

mod bits;
mod forms;
#[path = "../look/studio.rs"]
#[allow(dead_code)]
mod studio;

use forms::{Form, Scene, State};
use gpui::{px, size, AppContext as _};
use image::{imageops, Rgba, RgbaImage};
use studio::Studio;
use zephium_ui::tokens::{Look, Mode};

/// The window's own material as the system draws it: the desktop, far out of
/// focus, under a tone.
fn lay_on_material(picture: &RgbaImage, dark: bool) -> RgbaImage {
    let (w, h) = (picture.width() as f32, picture.height() as f32);
    let (tone, blobs, part) = if dark {
        ([42., 42., 44.], [[74., 92., 104.], [92., 84., 80.]], 0.12)
    } else {
        (
            [247., 247., 248.],
            [[176., 204., 216.], [238., 220., 194.]],
            0.14,
        )
    };
    let mut out = picture.clone();
    for (x, y, pixel) in out.enumerate_pixels_mut() {
        let (u, v) = (x as f32 / w, y as f32 / h.max(900.));
        let left = (1. - u) * (1. - v * 0.6);
        let right = u * (1. - v * 0.6);
        let a = f32::from(pixel[3]) / 255.;
        for c in 0..3 {
            let far = tone[c] * (1. - part)
                + part * (blobs[0][c] * left + blobs[1][c] * right + tone[c] * (1. - left - right));
            pixel[c] = (f32::from(pixel[c]) + far * (1. - a))
                .round()
                .clamp(0., 255.) as u8;
        }
        pixel[3] = 255;
    }
    out
}

fn main() -> anyhow::Result<()> {
    let mut args = std::env::args().skip(1);
    let dir = std::path::PathBuf::from(args.next().unwrap_or_else(|| ".".into()));
    let wanted: Vec<String> = args.collect();
    let mut studio = Studio::new(dir.clone())?;
    let marks = bits::Marks::load()?;
    if wanted.iter().any(|w| w == "sheet") {
        return sheet(&mut studio, &marks);
    }
    for form in Form::ALL {
        let name = format!("{form:?}").to_lowercase();
        if !wanted.is_empty() && !wanted.contains(&name) {
            continue;
        }
        let mut columns = Vec::new();
        for dark in [true, false] {
            let mut cells = Vec::new();
            for state in form.states() {
                cells.push(cell(
                    &mut studio,
                    &marks,
                    form,
                    *state,
                    form.high(*state),
                    dark,
                )?);
            }
            columns.push(cells);
        }
        let picture = beside(&columns, 24, [118, 118, 120, 255]);
        studio.save(&name, &picture)?;
    }
    Ok(())
}

fn cell(
    studio: &mut Studio,
    marks: &bits::Marks,
    form: Form,
    state: State,
    high: f32,
    dark: bool,
) -> anyhow::Result<RgbaImage> {
    studio.wear(Look::new(if dark { Mode::Dark } else { Mode::Light }));
    let marks = marks.clone();
    let picture = studio.draw(size(px(forms::WIDE), px(high)), move |_, cx| {
        cx.new(|_| Scene { form, state, marks })
    })?;
    Ok(lay_on_material(&picture, dark))
}

fn beside(columns: &[Vec<RgbaImage>], gap: u32, ground: [u8; 4]) -> RgbaImage {
    let wide: u32 = columns.iter().map(|c| c[0].width() + gap).sum();
    let high = |cells: &Vec<RgbaImage>| cells.iter().map(|c| c.height() + gap).sum::<u32>();
    let tall = columns.iter().map(high).max().unwrap_or_default();
    let mut sheet = RgbaImage::from_pixel(wide + gap, tall + gap, Rgba(ground));
    let mut x = gap;
    for cells in columns {
        let mut y = gap;
        for cell in cells {
            imageops::replace(&mut sheet, cell, x.into(), y.into());
            y += cell.height() + gap;
        }
        x += cells[0].width() + gap;
    }
    sheet
}

/// All forms in the same states, dark and then light.
fn sheet(studio: &mut Studio, marks: &bits::Marks) -> anyhow::Result<()> {
    use State::{Agent, Deep, Rest, Source, Typed};
    let mut columns = Vec::new();
    for form in Form::ALL {
        let mut cells = Vec::new();
        studio.wear(Look::new(Mode::Dark));
        cells.push(studio.draw(size(px(forms::WIDE), px(56.)), move |_, cx| {
            cx.new(|_| forms::Title(form))
        })?);
        for dark in [true, false] {
            for state in [Rest, Typed, Source, Deep, Agent] {
                // A form without a list to choose from shows its row at once.
                let shown = if form == Form::Scale && state == Source {
                    State::Empty
                } else {
                    state
                };
                cells.push(cell(studio, marks, form, shown, form.high(state), dark)?);
            }
        }
        columns.push(cells);
    }
    let whole = beside(&columns, 24, [24, 24, 25, 255]);
    let (w, h) = (whole.width() * 5 / 8, whole.height() * 5 / 8);
    let small = imageops::resize(&whole, w, h, imageops::FilterType::CatmullRom);
    studio.save("sheet", &small)
}
