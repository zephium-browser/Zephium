//! Drawings of a form before it is built, in the real window and with the real
//! parts. `ZEPHIUM_FORM` names a directory: one `<name>.json` for each drawing,
//! kept out of the repository together with the pictures it shows.
//!
//! A drawing is a tree of pieces. Lengths are those of the canvas at 100 %, and
//! `z` makes everything inside a piece smaller, as the camera does.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    canvas, div, img, point, px, AnyElement, App, Div, Hsla, IntoElement, ParentElement as _,
    RenderImage, SharedString, Styled as _, StyledText,
};
use image::imageops::FilterType;
use serde_json::Value;
use zephium_canvas::model::Camera;
use zephium_ui::material::{edge_layer, Outline, Reach, Relief};
use zephium_ui::parts::answer::{Act, Bar, Bars, Grid, GridCell};
use zephium_ui::parts::card::pane_edge;
use zephium_ui::parts::found::{cables, site_mark, Cable, Scale};
use zephium_ui::parts::{Stand, StandMark, Typed as _};
use zephium_ui::sign::{Glyph, Sign};
use zephium_ui::tokens::{text, ActiveLook as _, Depth, Look, Step};

use super::Shots;
use crate::model::{Intent, Open, Origin};
use crate::shell::conversation::page::traceless;
use crate::shell::creature;

type Cut = (String, String, u32, u32);

thread_local! {
    static SHOWN: RefCell<Option<Rc<Value>>> = const { RefCell::new(None) };
    static CUTS: RefCell<HashMap<Cut, Arc<RenderImage>>> = RefCell::default();
}

fn dir() -> std::path::PathBuf {
    std::env::var("ZEPHIUM_FORM").unwrap_or_default().into()
}

/// What stands in the agent's place instead of the conversation.
pub(in crate::shell) fn side(cx: &App) -> Option<AnyElement> {
    let shown = SHOWN.with_borrow(Clone::clone)?;
    let nodes = shown["side"].as_array()?;
    let look = cx.look();
    let kids: Vec<_> = nodes.iter().map(|n| piece(n, 1., &look)).collect();
    let el = div().relative().size_full().overflow_hidden();
    Some(el.children(kids).into_any_element())
}

/// How the face in the bar looks.
pub(in crate::shell) fn state() -> Option<creature::State> {
    let shown = SHOWN.with_borrow(Clone::clone)?;
    Some(state_of(shown["face"].as_str()?))
}

fn state_of(name: &str) -> creature::State {
    match name {
        "reads" => creature::State::Reads,
        "asks" => creature::State::Asks,
        "found" => creature::State::Found,
        "sleeps" => creature::State::Sleeps,
        _ => creature::State::Rests,
    }
}

/// What lies over the canvas while a drawing is shown.
pub(in crate::shell) fn layer(cx: &App) -> Option<AnyElement> {
    let shown = SHOWN.with_borrow(Clone::clone)?;
    let look = cx.look();
    let ground = canvas(
        |_, _, _| (),
        move |at, _, window, _| {
            window.paint_quad(gpui::fill(at, look.tone.well));
            let step = 24.;
            let (mut x, right) = (step, f32::from(at.size.width));
            while x < right {
                let mut y = step;
                while y < f32::from(at.size.height) {
                    let dot = gpui::Bounds::new(
                        at.origin + point(px(x), px(y)),
                        gpui::size(px(1.), px(1.)),
                    );
                    window.paint_quad(gpui::fill(dot, look.grid));
                    y += step;
                }
                x += step;
            }
        },
    );
    let kids = list(&shown["nodes"]).iter().map(|n| piece(n, 1., &look));
    let kids: Vec<_> = kids.collect();
    Some(
        div()
            .absolute()
            .inset_0()
            .overflow_hidden()
            .child(ground.absolute().inset_0().size_full())
            .children(kids)
            .into_any_element(),
    )
}

fn list(v: &Value) -> &[Value] {
    v.as_array().map_or(&[], Vec::as_slice)
}

fn num(v: &Value) -> Option<f32> {
    v.as_f64().map(|n| n as f32)
}

fn said(v: &Value) -> SharedString {
    v.as_str().unwrap_or_default().to_owned().into()
}

fn ink(name: &str, look: &Look) -> Hsla {
    match name {
        "secondary" => look.ink.secondary,
        "tertiary" => look.ink.tertiary,
        "faint" => look.ink.faint,
        "on" => look.ink.on_ink,
        "white" => gpui::white(),
        "good" => look.status.good.text,
        "wait" => look.status.wait.text,
        "link" => look.link,
        "stem" => look.stem,
        "lit" => look.stem_lit,
        "well" => look.tone.well,
        "raised" => look.tone.raised,
        "overlay" => look.tone.overlay,
        "material" => look.tone.material,
        "quiet" => look.fill.quiet,
        "hover" => look.fill.quiet_hover,
        "rest" => look.fill.rest,
        "taken" => look.taken,
        "dark" => gpui::black().opacity(0.52),
        "slip" => look.fill.slip,
        "card" => look.fill.card,
        "plate" => look.fill.plate,
        _ => look.ink.primary,
    }
}

fn step(v: &Value) -> Step {
    let mut step = match v["step"].as_str().unwrap_or("body") {
        "caption" => text::caption(),
        "small" => text::small(),
        "label" => text::label(),
        "reading" => text::reading(),
        "title" => text::title(),
        "lead" => text::lead(),
        "heading" => text::heading(),
        "large" => text::large(),
        "display" => text::display(),
        "figure" => text::figure(),
        _ => text::body(),
    };
    if let Some(size) = num(&v["size"]) {
        step.size = px(size);
        step.line = px((size * if size < 20. { 1.4 } else { 1.18 }).round());
    }
    if let Some(line) = num(&v["line"]) {
        step.line = px(line);
    }
    if let Some(weight) = num(&v["weight"]) {
        step.weight = weight;
    }
    step
}

fn sign(name: &str) -> Sign {
    match name {
        "add" => Sign::Add,
        "answer" => Sign::Answer,
        "book" => Sign::Book,
        "case" => Sign::Case,
        "download" => Sign::Download,
        "down" => Sign::Down,
        "extensions" => Sign::Extensions,
        "film" => Sign::Film,
        "forward" => Sign::Forward,
        "info" => Sign::Info,
        "link" => Sign::Link,
        "laptop" => Sign::Monitor,
        "money" => Sign::Money,
        "more" => Sign::More,
        "next" => Sign::Next,
        "open" => Sign::Open,
        "outside" => Sign::Outside,
        "page" => Sign::Page,
        "person" => Sign::Person,
        "pause" => Sign::Pause,
        "play" => Sign::Play,
        "search" => Sign::Search,
        "tick" => Sign::Tick,
        "close" => Sign::Close,
        "bell" => Sign::Bell,
        "calendar" => Sign::Calendar,
        "canvas" => Sign::Canvas,
        "clock" => Sign::Clock,
        "copy" => Sign::Copy,
        "cup" => Sign::Cup,
        "done" => Sign::Done,
        "keyboard" => Sign::Keyboard,
        "mail" => Sign::Mail,
        "note" => Sign::Note,
        "pin" => Sign::Pin,
        "rename" => Sign::Rename,
        "return" => Sign::Return,
        "send" => Sign::Send,
        "speak" => Sign::Speak,
        "stop" => Sign::StopFilled,
        _ => Sign::Agent,
    }
}

/// The part of a picture that is seen in a place, at the pixels it takes.
fn cut(v: &Value, wide: f32, high: f32) -> Option<Arc<RenderImage>> {
    let (w, h) = ((wide * 2.).round() as u32, (high * 2.).round() as u32);
    let (src, fit) = (v["src"].as_str()?, v["fit"].as_str().unwrap_or("cover"));
    let at = [num(&v["fx"]).unwrap_or(0.5), num(&v["fy"]).unwrap_or(0.5)];
    let key = (src.to_owned(), format!("{fit}{at:?}{}", v["part"]), w, h);
    if let Some(known) = CUTS.with_borrow(|c| c.get(&key).cloned()) {
        return Some(known);
    }
    let bytes = std::fs::read(dir().join(src)).ok()?;
    let mut whole = image::load_from_memory(&bytes).ok()?;
    if let [x, y, w, h] = list(&v["part"]) {
        let of = |v: &Value, all: u32| (num(v).unwrap_or(0.) * all as f32) as u32;
        let (all_w, all_h) = (whole.width(), whole.height());
        whole = whole.crop_imm(of(x, all_w), of(y, all_h), of(w, all_w), of(h, all_h));
    }
    let (iw, ih) = (whole.width() as f32, whole.height() as f32);
    let scale = match fit {
        "top" => w as f32 / iw,
        _ => (w as f32 / iw).max(h as f32 / ih),
    };
    let (cw, ch) = ((w as f32 / scale).min(iw), (h as f32 / scale).min(ih));
    let top = if fit == "top" { 0. } else { (ih - ch) * at[1] };
    let part = whole.crop_imm(
        ((iw - cw) * at[0]) as u32,
        top as u32,
        cw.round() as u32,
        ch.round() as u32,
    );
    let mut pixels = part.resize_exact(w, h, FilterType::Lanczos3).to_rgba8();
    pixels.pixels_mut().for_each(|p| p.0.swap(0, 2));
    let image = Arc::new(RenderImage::new(vec![image::Frame::new(pixels)]));
    CUTS.with_borrow_mut(|c| c.insert(key, image.clone()));
    Some(image)
}

fn icon(v: &Value) -> Option<Arc<RenderImage>> {
    let name = v.as_str()?;
    CUTS.with_borrow_mut(|cuts| {
        let key = (name.to_owned(), "icon".to_owned(), 0, 0);
        if let Some(known) = cuts.get(&key) {
            return Some(known.clone());
        }
        let made = std::fs::read(dir().join(name))
            .ok()
            .and_then(|b| crate::media::decode(&b, 256))
            .or_else(|| crate::media::bundled_mark(name))?;
        let made = Arc::new(made);
        cuts.insert(key, made.clone());
        Some(made)
    })
}

/// Where a piece stands, how it holds what is in it, and what it is made of.
fn dressed(mut el: Div, v: &Value, z: f32, look: &Look) -> Div {
    let at = |key: &str| num(&v[key]).map(|n| px(n * z));
    let placed = ["x", "y", "right", "bottom"]
        .iter()
        .any(|k| !v[*k].is_null());
    if placed {
        el = el.absolute();
    }
    if let Some(n) = at("x") {
        el = el.left(n);
    }
    if let Some(n) = at("y") {
        el = el.top(n);
    }
    if let Some(n) = at("right") {
        el = el.right(n);
    }
    if let Some(n) = at("bottom") {
        el = el.bottom(n);
    }
    if let Some(n) = at("w") {
        el = el.w(n).flex_none();
    }
    if let Some(n) = at("h") {
        el = el.h(n).flex_none();
    }
    match v["dir"].as_str() {
        Some("row") => el = el.flex().flex_row(),
        Some("col") => el = el.flex().flex_col(),
        _ => {}
    }
    if let Some(n) = at("gap") {
        el = el.gap(n);
    }
    match list(&v["pad"]) {
        [t, r, b, l] => {
            let of = |v: &Value| px(num(v).unwrap_or(0.) * z);
            el = el.pt(of(t)).pr(of(r)).pb(of(b)).pl(of(l));
        }
        _ => {
            if let Some(n) = at("pad") {
                el = el.p(n);
            }
        }
    }
    el = match v["align"].as_str() {
        Some("center") => el.items_center(),
        Some("end") => el.items_end(),
        Some("base") => el.items_baseline(),
        Some("start") => el.items_start(),
        _ => el,
    };
    el = match v["just"].as_str() {
        Some("between") => el.justify_between(),
        Some("center") => el.justify_center(),
        Some("end") => el.justify_end(),
        _ => el,
    };
    el = el
        .when(v["grow"] == true, |el| el.flex_1().min_w_0())
        .when(v["fixed"] == true, |el| el.flex_none())
        .when(v["wrap"] == true, |el| el.flex_wrap())
        .when(v["clip"] == true, |el| el.overflow_hidden());
    if let Some(o) = num(&v["o"]) {
        el = el.opacity(o);
    }
    let round = at("round").unwrap_or_default();
    el = el.rounded(round);
    if let Some(bg) = v["bg"].as_str() {
        let tone = ink(bg, look);
        el = el.bg(tone.opacity(num(&v["bga"]).unwrap_or(1.)));
    }
    match v["shadow"].as_str() {
        Some("card") => el = el.shadow(look.shadow(Depth::Card)),
        Some("overlay") => el = el.shadow(look.shadow(Depth::Overlay)),
        Some(_) => el = el.shadow(look.shadow(Depth::Control)),
        None => {}
    }
    for (side, key) in ["top", "bottom", "left"]
        .into_iter()
        .zip(["lt", "lb", "ll"])
    {
        if v[key] == true {
            let hair = zephium_ui::parts::answer::rule(look);
            el = el.border_color(hair);
            el = match side {
                "top" => el.border_t_1(),
                "left" => el.border_l_1(),
                _ => el.border_b_1(),
            };
        }
    }
    el
}

fn edge(v: &Value, z: f32, look: &Look) -> Option<AnyElement> {
    let reach = match v["edge"].as_str()? {
        "control" => Reach::Control,
        _ => Reach::Panel,
    };
    let round = px(num(&v["round"]).unwrap_or(0.) * z);
    Some(edge_layer(round, look.edge(Relief::Raised, reach)).into_any_element())
}

fn piece(v: &Value, z: f32, look: &Look) -> AnyElement {
    let z = z * num(&v["z"]).unwrap_or(1.);
    let s = Scale(z);
    let own = || dressed(div(), v, z, look);
    let kids = || -> Vec<AnyElement> {
        let kids = list(&v["kids"]).iter();
        kids.map(|k| piece(k, z, look)).collect()
    };
    match v["k"].as_str().unwrap_or("box") {
        "text" => {
            let step = step(v);
            let words = said(&v["t"]);
            let tone = ink(v["ink"].as_str().unwrap_or(""), look);
            let lines = v["lines"].as_u64().unwrap_or(1) as usize;
            let mut marks = Vec::new();
            for (key, taken) in [("hl", true), ("strong", false)] {
                for part in list(&v[key]).iter().filter_map(Value::as_str) {
                    if let Some(from) = words.find(part) {
                        let style = match taken {
                            true => gpui::HighlightStyle {
                                color: Some(look.ink.primary),
                                background_color: Some(look.taken),
                                ..Default::default()
                            },
                            false => gpui::HighlightStyle {
                                color: Some(look.ink.primary),
                                font_weight: Some(gpui::FontWeight(600.)),
                                ..Default::default()
                            },
                        };
                        marks.push((from..from + part.len(), style));
                    }
                }
            }
            marks.sort_by_key(|(at, _)| at.start);
            own()
                .min_w_0()
                .step(Step {
                    size: step.size * z,
                    line: step.line * z,
                    weight: step.weight,
                })
                .text_color(tone)
                .lines(lines)
                .when(v["figures"] == true, |el| el.figures())
                .child(StyledText::new(words).with_highlights(marks))
                .into_any_element()
        }
        "img" => {
            let (w, h) = (
                num(&v["w"]).unwrap_or(0.) * z,
                num(&v["h"]).unwrap_or(0.) * z,
            );
            let round = px(num(&v["round"]).unwrap_or(0.) * z);
            let picture = cut(v, w, h);
            let missing = picture.is_none();
            let rim = canvas(
                |_, _, _| (),
                move |at, _, window, cx| {
                    Outline::rounded(at, round).paint(&pane_edge(&cx.look()), window)
                },
            );
            own()
                .when(missing, |el| el.bg(look.fill.quiet))
                .children(picture.map(|p| img(p).w(px(w)).h(px(h)).rounded(round)))
                .when(v["rim"] != false, |el| {
                    el.child(rim.absolute().top_0().left_0().size_full())
                })
                .children(kids())
                .into_any_element()
        }
        "sign" => {
            let side = num(&v["side"]).unwrap_or(16.) * z;
            let tone = ink(v["ink"].as_str().unwrap_or("secondary"), look);
            let name = v["name"].as_str().unwrap_or_default();
            own()
                .flex_none()
                .child(Glyph::new(sign(name)).size(px(side)).color(tone))
                .into_any_element()
        }
        "mark" => {
            let side = num(&v["side"]).unwrap_or(16.);
            let name = v["name"].as_str().unwrap_or_default();
            own()
                .flex_none()
                .child(site_mark(icon(&v["src"]), name, side, look, s))
                .into_any_element()
        }
        "face" => {
            let state = state_of(v["state"].as_str().unwrap_or_default());
            let side = px(num(&v["side"]).unwrap_or(24.) * z);
            own()
                .flex_none()
                .child(creature::small(state, side))
                .into_any_element()
        }
        "stand" => {
            let side = num(&v["side"]).unwrap_or(16.) * z;
            let stand = match v["stand"].as_str() {
                Some("done") => Stand::Done,
                Some("doing") => Stand::Doing,
                Some("waiting") => Stand::Waiting,
                _ => Stand::Todo,
            };
            own()
                .flex_none()
                .child(StandMark::new(stand).size(px(side)))
                .into_any_element()
        }
        "act" => {
            let name = said(&v["t"]);
            let mut act = Act::new(name.clone(), Rc::new(|_, _| {}));
            if let Some(name) = v["name"].as_str() {
                act = act.sign(sign(name));
            }
            if v["main"] == true {
                act = act.main();
            }
            if v["bare"] == true {
                act = act.bare();
            }
            own()
                .flex_none()
                .child(act.draw(name, look, s))
                .into_any_element()
        }
        "bars" => {
            let bars = list(&v["rows"]).iter().map(|row| Bar {
                name: said(&row[0]),
                value: said(&row[1]),
                long: num(&row[2]).unwrap_or(0.),
                source: None,
                picked: row[3] == true,
                new: 0.,
            });
            let bars = Bars {
                id: 1,
                bars: bars.collect(),
                unit: said(&v["unit"]),
                dense: v["dense"] == true,
                trace: traceless(),
                scale: s,
            };
            own().child(bars).into_any_element()
        }
        "grid" => {
            let cell = |c: &Value| GridCell {
                figure: num(&c[1]).map(|n| 0..n as usize),
                words: said(if c.is_array() { &c[0] } else { c }),
                source: None,
                new: 0.,
            };
            let rows = list(&v["rows"]).iter().map(|row| {
                let cells = list(row).iter().skip(1).map(cell);
                (said(&row[0]), cells.collect())
            });
            let grid = Grid {
                id: 2,
                heads: list(&v["heads"]).iter().map(said).collect(),
                pictures: vec![],
                rows: rows.collect(),
                sums: vec![],
                pick: num(&v["pick"]).map(|n| n as usize),
                from: None,
                trace: traceless(),
                scale: s,
            };
            own().child(grid).into_any_element()
        }
        "cables" => {
            let tone = ink(v["ink"].as_str().unwrap_or("link"), look);
            let lines = list(&v["lines"]).iter().map(|line| Cable {
                points: list(line)
                    .iter()
                    .map(|p| {
                        let of = |n: &Value| px(num(n).unwrap_or(0.) * z);
                        point(of(&p[0]), of(&p[1]))
                    })
                    .collect(),
                ink: tone,
                dot: v["dot"] == true,
            });
            div()
                .absolute()
                .inset_0()
                .child(cables(lines.collect(), Scale(1.)))
                .into_any_element()
        }
        "shade" => {
            let ground = ink(v["bg"].as_str().unwrap_or("well"), look);
            let turn = num(&v["turn"]).unwrap_or(180.);
            own()
                .bg(gpui::linear_gradient(
                    turn,
                    gpui::linear_color_stop(ground.opacity(0.), 0.),
                    gpui::linear_color_stop(ground, 1.),
                ))
                .into_any_element()
        }
        _ => own()
            .children(kids())
            .children(edge(v, z, look))
            .into_any_element(),
    }
}

/// What was opened that day, as the list at the side holds it.
fn open(shots: &mut Shots, page: &Value) -> anyhow::Result<()> {
    let (title, url) = (said(&page[0]), said(&page[1]));
    let before = shots.bench.read(|s| s.cards().len());
    shots.bench.update(|s, _, cx| {
        if let (Some(site), Some(mark)) = (crate::media::site(&url), icon(&page[2])) {
            let media = &mut s.board.borrow_mut().media;
            media.set_site_icon(site, mark, cx);
        }
        s.enqueue(crate::model::Ask::Edit(Intent::Open {
            content: Open::Page {
                url: url.to_string(),
                title: title.to_string(),
            },
            origin: Origin::Field,
        }));
    })?;
    shots.bench.settle(
        |_| true,
        |s| s.cards().len() > before && s.waiting_edits.borrow().is_empty(),
    )
}

pub(super) fn scenes(shots: &mut Shots) -> anyhow::Result<()> {
    if dir().as_os_str().is_empty() {
        return Ok(());
    }
    // The agent's place as wide as it is asked for.
    if let Ok(wide) = std::env::var("ZEPHIUM_SIDE") {
        let look = std::fs::read_to_string(zephium_ui::dress::LOOK_FILE)?;
        let look: String = look
            .lines()
            .map(|line| match line.starts_with("agent = ") {
                true => format!("agent = {wide}\n"),
                false => format!("{line}\n"),
            })
            .collect();
        zephium_ui::tokens::File::read(&look)?.take_effect();
    }
    let only = std::env::var("ZEPHIUM_ASKED").unwrap_or_default();
    let mut files: Vec<_> = std::fs::read_dir(dir())?
        .filter_map(|f| Some(f.ok()?.path()))
        .filter(|f| f.extension().is_some_and(|e| e == "json"))
        .collect();
    files.sort();
    shots.bench.update(|s, _, cx| {
        s.quiet(cx);
        s.set_travel(Duration::ZERO, cx)
    })?;
    let wide = shots.name.ends_with("light");
    let mut asked = false;
    for file in files {
        let name = file.file_stem().unwrap_or_default().to_string_lossy();
        if !only.is_empty() && !only.split(',').any(|o| name == o) {
            continue;
        }
        let drawing: Value = serde_json::from_slice(&std::fs::read(&file)?)?;
        if drawing["light"] != wide {
            continue;
        }
        if !std::mem::replace(&mut asked, true) {
            for page in list(&drawing["pages"]) {
                open(shots, page)?;
            }
        }
        let zoom = num(&drawing["zoom"]).unwrap_or(1.);
        let talks = drawing["side"].is_array();
        shots.bench.update(|s, w, cx| {
            if s.aside_out() != talks {
                s.toggle_talk(w, cx);
            }
        })?;
        shots.bench.update(|s, _, cx| {
            let from = s.canvas.read(cx).camera().center;
            s.canvas.update(cx, |c, cx| {
                c.frame_view(Camera::new(from, zoom), Duration::ZERO, cx)
            });
        })?;
        SHOWN.set(Some(Rc::new(drawing)));
        shots.take(&name)?;
        SHOWN.set(None);
    }
    Ok(())
}
