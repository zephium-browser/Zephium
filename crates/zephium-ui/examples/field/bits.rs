//! Small things every form is made of.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use anyhow::Context as _;
use gpui::prelude::FluentBuilder as _;
use gpui::{
    canvas, div, img, px, AnyElement, Bounds, Div, Hsla, IntoElement, ParentElement, Pixels,
    RenderImage, SharedString, Styled,
};
use image::{imageops::FilterType, RgbaImage};
use zephium_ui::material::{edge_layer, Edge, Outline, Reach, Relief};
use zephium_ui::parts::{to_render, Typed as _};
use zephium_ui::sign::{Glyph, Sign};
use zephium_ui::tokens::{text, Depth, Look};

#[derive(Clone)]
pub struct Marks(Arc<HashMap<&'static str, [Arc<RenderImage>; 2]>>);

const SITES: [&str; 10] = [
    "duckduckgo",
    "youtube",
    "wikipedia",
    "google-maps",
    "reddit",
    "github",
    "amazon",
    "stackoverflow",
    "apple",
    "spotify",
];

impl Marks {
    pub fn load() -> anyhow::Result<Self> {
        let kept = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/kept-sites");
        let mut all = HashMap::new();
        for name in SITES {
            let raw = kept.join(format!("{name}.rgba"));
            let image = if raw.exists() {
                let bytes = std::fs::read(&raw)?;
                let side = ((bytes.len() / 4) as f32).sqrt() as u32;
                RgbaImage::from_raw(side, side, bytes).context("a square icon")?
            } else {
                image::open(kept.join(format!("{name}.png")))?.into_rgba8()
            };
            let image = image::imageops::resize(&image, 64, 64, FilterType::Lanczos3);
            // A mark in black alone is drawn in white on the dark.
            let mut seen = image.pixels().filter(|p| p[3] > 128);
            let mut dark = image.clone();
            if seen.all(|p| p[0].max(p[1]).max(p[2]) < 90 || p[0].min(p[1]).min(p[2]) > 200) {
                for p in dark.pixels_mut() {
                    for c in 0..3 {
                        p[c] = 255 - p[c];
                    }
                }
            }
            all.insert(name, [to_render(dark), to_render(image)]);
        }
        Ok(Self(Arc::new(all)))
    }
    pub fn of(&self, look: &Look, name: &str, side: f32) -> AnyElement {
        img(self.0[name][usize::from(!look.is_dark())].clone())
            .flex_none()
            .size(px(side))
            .rounded(px(side * 0.24))
            .into_any_element()
    }
}

pub fn at(x: f32, y: f32, w: f32, h: f32) -> Div {
    div().absolute().left(px(x)).top(px(y)).w(px(w)).h(px(h))
}

pub fn row() -> Div {
    div().flex().flex_none().items_center().whitespace_nowrap()
}

pub fn sign(sign: Sign, side: f32, ink: Hsla) -> Glyph {
    Glyph::new(sign).size(px(side)).color(ink)
}

/// A raised piece with the lit edge.
pub fn lit(look: &Look, fill: Hsla, round: Pixels) -> Div {
    let edge = look.edge(Relief::Raised, Reach::Control);
    div()
        .relative()
        .rounded(round)
        .bg(fill)
        .shadow(look.shadow(Depth::Slab))
        .child(edge_layer(round, edge))
}

/// The white key that costs something, or sends.
pub fn ink_key(look: &Look, round: Pixels) -> Div {
    div()
        .relative()
        .rounded(round)
        .bg(gpui::linear_gradient(
            180.,
            gpui::linear_color_stop(look.main.top, 0.),
            gpui::linear_color_stop(look.main.bottom, 1.),
        ))
        .child(edge_layer(round, look.main_edge()))
}

/// A sheet of its own under the field.
pub fn card(look: &Look, x: f32, y: f32, w: f32, h: f32, round: Pixels) -> Div {
    let edge: Edge = look.edge(Relief::Raised, Reach::Panel);
    at(x, y, w, h)
        .rounded(round)
        .bg(look.tone.overlay)
        .shadow(look.shadow(Depth::Overlay))
        .child(
            canvas(
                |_, _, _| (),
                move |bounds: Bounds<Pixels>, _, window, _| {
                    Outline::rounded(bounds, round).paint(&edge, window);
                },
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full(),
        )
}

/// A choice that opens: what is chosen and a small arrow.
pub fn opens(look: &Look, lead: impl IntoElement, name: impl Into<SharedString>, on: bool) -> Div {
    row()
        .h(px(28.))
        .pl(px(8.))
        .pr(px(6.))
        .gap(px(8.))
        .rounded_full()
        .when(on, |el| el.bg(look.fill.quiet_on))
        .step(text::label())
        .text_color(look.ink.name)
        .child(lead)
        .child(name.into())
        .child(
            div()
                .ml(px(-3.))
                .child(sign(Sign::Down, 12., look.ink.tertiary)),
        )
}

/// The bar one types at.
pub fn caret(look: &Look, high: f32) -> Div {
    div()
        .flex_none()
        .w(px(1.5))
        .h(px(high))
        .rounded_full()
        .bg(look.ink.primary)
}

/// One row of what the words lead to.
pub fn hit(
    look: &Look,
    lead: impl IntoElement,
    own: &'static str,
    rest: &'static str,
    detail: &'static str,
    here: bool,
) -> Div {
    row()
        .h(px(36.))
        .px(px(12.))
        .gap(px(12.))
        .rounded(px(12.))
        .when(here, |el| el.bg(look.fill.quiet_hover))
        .step(text::body())
        .child(
            div()
                .flex()
                .flex_none()
                .w(px(18.))
                .justify_center()
                .child(lead),
        )
        .child(
            row()
                .child(
                    div()
                        .text_color(if rest.is_empty() {
                            look.ink.primary
                        } else {
                            look.ink.tertiary
                        })
                        .child(own),
                )
                .child(div().text_color(look.ink.primary).child(rest)),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .one_line()
                .text_color(look.ink.tertiary)
                .child(detail),
        )
}
