//! The tools beside the page as they are meant to be, drawn with our parts
//! and made-up content before anything is connected.

mod kept;
mod tasks;
mod whole;

use super::*;
use crate::shell::places::Panel;
use crate::shell::tools::{Drawing, Tool};
use gpui::{
    div, img, prelude::FluentBuilder as _, px, AnyElement, Div, Hsla, IntoElement as _, ObjectFit,
    ParentElement as _, Pixels, RenderImage, SharedString, Styled as _, StyledImage as _,
};
use std::{cell::RefCell, collections::HashMap, sync::Arc};
use zephium_ui::{
    material::{Lit as _, Reach, Relief},
    parts::{place, Button, ButtonKind, ButtonSize, Typed as _},
    sign::{Glyph, Sign},
    tokens::{radius, size, space, text, ActiveLook, Depth, Look, People},
};

type Pictures = HashMap<(String, u32, u32), Option<Arc<RenderImage>>>;

/// A picture cut from its top to a place `wide` by `high`, kept at the size it
/// is shown.
pub(super) fn shot(name: &str, wide: Pixels, high: Pixels) -> Option<Arc<RenderImage>> {
    thread_local! {
        static KEPT: RefCell<Pictures> = RefCell::default();
    }
    let (w, h) = (f32::from(wide * 2.) as u32, f32::from(high * 2.) as u32);
    KEPT.with(|kept| {
        kept.borrow_mut()
            .entry((name.to_owned(), w, h))
            .or_insert_with(|| {
                let dir = PathBuf::from(std::env::var_os("ZEPHIUM_PAGES")?);
                let bytes = std::fs::read(dir.join(format!("{name}.png"))).ok()?;
                let whole = image::load_from_memory(&bytes).ok()?.into_rgba8();
                let (from_w, from_h) = whole.dimensions();
                let part = (from_w as f32 / w as f32).min(from_h as f32 / h as f32);
                let (cut_w, cut_h) = ((w as f32 * part) as u32, (h as f32 * part) as u32);
                let left = (from_w - cut_w) / 2;
                // What a page shows starts at its top, a photograph has its
                // subject nearer to the middle.
                let top = if name.starts_with("o-") {
                    (from_h - cut_h) / 3
                } else {
                    0
                };
                let cut = image::imageops::crop_imm(&whole, left, top, cut_w, cut_h).to_image();
                let small =
                    image::imageops::resize(&cut, w, h, image::imageops::FilterType::Lanczos3);
                Some(zephium_ui::parts::to_render(small))
            })
            .clone()
    })
}

/// Whether an icon would be lost on a dark ground.
fn dark(icon: &RenderImage) -> bool {
    let (mut sum, mut all) = (0u32, 0u32);
    for pixel in icon.as_bytes(0).unwrap_or_default().as_chunks::<4>().0 {
        if pixel[3] > 100 {
            sum += u32::from(pixel[0]) + u32::from(pixel[1]) + u32::from(pixel[2]);
            all += 3;
        }
    }
    let clear = icon
        .as_bytes(0)
        .unwrap_or_default()
        .first_chunk::<4>()
        .is_some_and(|p| p[3] < 100);
    clear && all > 0 && sum / all < 70
}

/// The icon of a site.
pub(super) fn site(name: &str, look: &Look) -> AnyElement {
    match shot(&format!("f-{name}"), size::mark(), size::mark()) {
        Some(icon) => {
            let round = space::s4() - space::s2() / 2.;
            let lost = dark(&icon) && look.mode == zephium_ui::tokens::Mode::Dark;
            div()
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(size::mark())
                .rounded(round)
                .when(lost, |el| el.bg(look.ink.primary))
                .child(
                    img(icon)
                        .size(if lost { size::ring_m() } else { size::mark() })
                        .rounded(round),
                )
                .into_any_element()
        }
        None => Glyph::new(Sign::Page)
            .size(size::mark())
            .color(look.ink.tertiary)
            .into_any_element(),
    }
}

/// A page's picture, cut to its place from the top.
pub(super) fn thumb(name: &str, wide: Pixels, high: Pixels, round: Pixels, look: &Look) -> Div {
    // What the page shows of itself reads at this size, the page itself where
    // it has nothing.
    let picture = shot(&format!("o-{name}"), wide, high).or_else(|| shot(name, wide, high));
    div()
        .flex_none()
        .w(wide)
        .h(high)
        .bg(look.fill.quiet)
        .children(picture.map(|picture| {
            // Its own height never stretches its place.
            div().absolute().inset_0().child(
                img(picture)
                    .size_full()
                    .object_fit(ObjectFit::Fill)
                    .rounded(round),
            )
        }))
        .lit(round, look.edge(Relief::Level, Reach::Control))
}

pub(super) fn icon(id: &'static str, sign: Sign, name: &'static str) -> Button {
    Button::icon(id, sign, name).kind(ButtonKind::Bare)
}

pub(super) fn small(id: &'static str, sign: Sign, name: &'static str) -> Button {
    icon(id, sign, name).size(ButtonSize::Small)
}

/// The colour a list is told by.
pub(super) fn dot(ink: u8) -> Div {
    div()
        .flex_none()
        .size(size::waits())
        .rounded_full()
        .bg(People::of(ink))
}

pub(super) fn words(said: impl Into<SharedString>, ink: Hsla) -> Div {
    div()
        .min_w_0()
        .one_line()
        .text_color(ink)
        .child(said.into())
}

/// The one frame of everything in the card: its name on the first line, or
/// the way back from what is open in it, then what one writes in.
pub(super) fn frame(s: &Shell, head: Div, below: Vec<AnyElement>, look: &Look) -> AnyElement {
    div()
        .size_full()
        .flex()
        .flex_col()
        .px(space::s8())
        .pb(space::s8())
        .overflow_hidden()
        .step(text::body())
        .text_color(look.ink.primary)
        .child(
            place::toolbar()
                .min_h(size::field_bar())
                .pl(space::s8())
                .ml(s.side_inset())
                .gap(space::s2())
                .child(head.flex_1().min_w_0()),
        )
        .child(div().flex_none().h(space::s6()))
        .children(below)
        .into_any_element()
}

pub(super) fn named(name: &'static str, look: &Look) -> Div {
    title(name, look).child(icon("whole", Sign::Open, "Open whole"))
}

/// The same while the rest of it stands in the middle.
pub(super) fn title(name: &'static str, look: &Look) -> Div {
    div()
        .flex()
        .items_center()
        .gap(space::s2())
        .child(
            div()
                .flex_1()
                .min_w_0()
                .one_line()
                .step(text::title())
                .text_color(look.ink.primary)
                .child(name),
        )
        .child(icon("more", Sign::More, "More"))
}

/// The way back, by the name of where one came from.
pub(super) fn back(from: &'static str, end: Vec<AnyElement>, look: &Look) -> Div {
    div()
        .flex()
        .items_center()
        .gap(space::s2())
        .child(
            div()
                .flex()
                .flex_1()
                .min_w_0()
                .items_center()
                .gap(space::s4())
                .ml(-space::s6())
                .step(text::label())
                .text_color(look.ink.secondary)
                .child(
                    Glyph::new(Sign::Previous)
                        .size(size::icon_m())
                        .color(look.ink.tertiary),
                )
                .child(from),
        )
        .children(end)
}

/// Where one looks for something in it.
pub(super) fn find(said: &'static str, typed: Option<&'static str>, look: &Look) -> AnyElement {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(space::s8())
        .h(size::control_l())
        .px(space::s12())
        .mb(space::s4())
        .rounded(radius::groove())
        .bg(look.fill.quiet)
        .child(
            Glyph::new(Sign::Search)
                .size(size::icon_s())
                .color(look.ink.tertiary),
        )
        .child(match typed {
            Some(typed) => words(typed, look.ink.primary),
            None => words(said, look.ink.tertiary),
        })
        .into_any_element()
}

/// The head of a group, with what can be done with all of it at the end.
pub(super) fn group(
    name: impl Into<SharedString>,
    count: usize,
    end: Option<AnyElement>,
    look: &Look,
) -> AnyElement {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(space::s6())
        .h(size::control_m())
        .mt(space::s8())
        .px(space::s8())
        .step(text::label())
        .text_color(look.ink.secondary)
        .child(name.into())
        .when(count > 0, |el| {
            el.child(
                div()
                    .step(text::caption())
                    .figures()
                    .text_color(look.ink.tertiary)
                    .child(count.to_string()),
            )
        })
        .child(div().flex_1())
        .children(end)
        .into_any_element()
}

/// A piece that lies on the card.
pub(super) fn piece(look: &Look) -> Div {
    div()
        .flex_none()
        .bg(look.raised.tile)
        .shadow(look.shadow(Depth::Control))
        .lit(radius::card(), look.edge(Relief::Raised, Reach::Panel))
}

pub(super) fn scenes(shots: &mut Shots) -> anyhow::Result<()> {
    field::pages(shots)?;
    tools::page(shots)?;
    let wanted = std::env::var("ZEPHIUM_DRAWN").unwrap_or_default();
    let mut draw = |step: &str, tool: Tool, side: Drawing, whole: Option<(Panel, Drawing)>| {
        if !step.contains(&wanted) {
            return Ok(());
        }
        shots.bench.update(|s, _, cx| {
            s.tools.pins = Vec::from_iter((tool != Tool::Tasks).then_some(tool));
            s.show_panel(whole.map(|w| w.0), cx);
            s.tools.tool = tool;
            s.tools.drawn = [Some(side), whole.map(|w| w.1)];
            cx.notify();
        })?;
        shots.take(step)
    };
    draw("a1-empty", Tool::Tasks, tasks::empty, None)?;
    draw("a2-twelve", Tool::Tasks, tasks::twelve, None)?;
    draw("a3-adding", Tool::Tasks, tasks::adding, None)?;
    draw("a4-adding-week", Tool::Tasks, tasks::adding_week, None)?;
    draw("a5-adding-day", Tool::Tasks, tasks::adding_day, None)?;
    draw("a6-open", Tool::Tasks, tasks::open, None)?;
    draw(
        "b1-list",
        Tool::Tasks,
        tasks::lists,
        Some((Panel::Tasks, whole::list)),
    )?;
    draw(
        "b2-board",
        Tool::Tasks,
        tasks::lists,
        Some((Panel::Tasks, whole::board)),
    )?;
    draw("c1-shelves", Tool::Bookmarks, kept::shelves, None)?;
    draw("c2-wall", Tool::Bookmarks, kept::wall, None)?;
    draw("c3-shelf", Tool::Bookmarks, kept::shelf, None)?;
    draw(
        "c4-whole",
        Tool::Bookmarks,
        kept::places,
        Some((Panel::Bookmarks, whole::library)),
    )?;
    draw("d1-history", Tool::History, kept::history, None)?;
    draw("d2-found", Tool::History, kept::found, None)?;
    draw("e1-downloads", Tool::Downloads, kept::downloads, None)?;
    draw("f1-extensions", Tool::Extensions, kept::extensions, None)?;
    draw("f2-extension", Tool::Extensions, kept::extension, None)?;
    Ok(())
}
