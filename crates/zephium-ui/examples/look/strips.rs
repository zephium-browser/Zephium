//! Movement laid out as pictures: one row for a movement left alone, one for
//! the same movement turned back half way.

use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, img, px, size as area, AnyElement, App, AppContext as _, Bounds, Context, Entity,
    IntoElement, ParentElement, Pixels, Render, RenderImage, SharedString, Size, Styled, Window,
};
use image::imageops::{self, FilterType};
use image::RgbaImage;

use crate::controls::{
    to_render, Menu, MenuButton, MenuItem, Place, RunMark, RunState, Segment, Segmented, Slip,
    Switch, TabRow, Typed as _,
};
use crate::glyph::Sign;
use crate::material::{edge_layer, Edge};
use crate::motion::{self, Arrival, Opening, Shown};
use crate::studio::Studio;
use crate::tokens::{glint, line, radius, size, space, text, ActiveLook as _};
use crate::window::cards::{Hold, NoteCard};
use crate::window::field;
use crate::window::pictures::Pictures;
use crate::window::{self, Scene, Workspace};

/// A moment to draw, and what is done right after it.
#[derive(Clone, Copy)]
struct Moment {
    at: u64,
    turn: Option<bool>,
}

fn run(times: &[u64], turns: &[(u64, bool)]) -> Vec<Moment> {
    times
        .iter()
        .map(|at| Moment {
            at: *at,
            turn: turns.iter().find(|(t, _)| t == at).map(|(_, on)| *on),
        })
        .collect()
}

/// One frame with the words under it.
#[derive(Clone)]
struct Frame {
    picture: Arc<RenderImage>,
    time: SharedString,
    said: Option<SharedString>,
}

struct Strip {
    title: &'static str,
    frames: Vec<Frame>,
}

/// The finished picture.
struct Strips {
    strips: Vec<Strip>,
    frame: Size<Pixels>,
    columns: usize,
}

const CAPTION: Pixels = px(34.);
const TITLE: Pixels = px(44.);

impl Strips {
    fn size(&self) -> Size<Pixels> {
        let rows: usize = self
            .strips
            .iter()
            .map(|s| s.frames.len().div_ceil(self.columns))
            .sum();
        area(
            space::s32() * 2.
                + self.frame.width * self.columns as f32
                + space::s12() * (self.columns - 1) as f32,
            space::s24()
                + TITLE * self.strips.len() as f32
                + (self.frame.height + CAPTION) * rows as f32
                + space::s16(),
        )
    }
}

impl Render for Strips {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = cx.look();
        let frame = self.frame;
        div()
            .size_full()
            .flex()
            .flex_col()
            .px(space::s32())
            .pt(space::s24())
            .bg(look.tone.material)
            .children(self.strips.iter().map(|strip| {
                div()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .h(TITLE)
                            .flex()
                            .items_center()
                            .step(text::label())
                            .text_color(look.ink.primary)
                            .child(strip.title),
                    )
                    .child(div().flex().flex_wrap().gap_x(space::s12()).children(
                        strip.frames.iter().map(|f| {
                            div()
                                .w(frame.width)
                                .h(frame.height + CAPTION)
                                .child(
                                    img(f.picture.clone())
                                        .w(frame.width)
                                        .h(frame.height)
                                        .rounded(radius::row()),
                                )
                                .child(
                                    div()
                                        .pt(space::s6())
                                        .flex()
                                        .justify_between()
                                        .step(text::caption())
                                        .text_color(look.ink.tertiary)
                                        .child(f.time.clone())
                                        .children(f.said.clone().map(|said| {
                                            div().text_color(look.accent.text).child(said)
                                        })),
                                )
                        }),
                    ))
            }))
    }
}

/// Runs a view through `moments` on the test clock and draws each.
fn film<V: Render + 'static>(
    studio: &mut Studio,
    canvas: Size<Pixels>,
    build: impl FnOnce(&mut Window, &mut App) -> Entity<V>,
    turn: impl Fn(&mut V, bool, &mut Window, &mut Context<V>),
    moments: &[Moment],
    shot: impl Fn(RgbaImage) -> RgbaImage,
    words: [&'static str; 2],
) -> anyhow::Result<Vec<Frame>> {
    let window = studio.cx.open_window(canvas, build)?;
    studio.cx.run_until_parked();
    studio.refresh(window.into())?;
    let mut clock = 0;
    let mut frames = Vec::new();
    for moment in moments {
        studio
            .cx
            .advance_clock(Duration::from_millis(moment.at - clock));
        clock = moment.at;
        studio.refresh(window.into())?;
        let image = studio.cx.capture_screenshot(window.into())?;
        frames.push(Frame {
            picture: to_render(shot(image)),
            time: format!("{} ms", moment.at).into(),
            said: moment.turn.map(|on| words[usize::from(!on)].into()),
        });
        if let Some(on) = moment.turn {
            studio.cx.update_window(window.into(), |view, window, cx| {
                if let Ok(view) = view.downcast::<V>() {
                    view.update(cx, |view, cx| turn(view, on, window, cx));
                }
            })?;
            studio.refresh(window.into())?;
        }
    }
    studio
        .cx
        .update_window(window.into(), |_, window, _| window.remove_window())?;
    Ok(frames)
}

/// One control on a panel.
struct Stage {
    on: bool,
    show: fn(bool) -> AnyElement,
}

impl Render for Stage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(cx.look().tone.raised)
            .child((self.show)(self.on))
    }
}

fn magnify(by: u32) -> impl Fn(RgbaImage) -> RgbaImage {
    move |image| {
        let (w, h) = image.dimensions();
        imageops::resize(&image, w * by, h * by, FilterType::CatmullRom)
    }
}

const TIMES: [u64; 8] = [0, 30, 60, 90, 130, 180, 250, 400];
const BACK: [u64; 8] = [0, 40, 80, 100, 120, 160, 220, 400];
/// When the second row is turned back.
const TURNED: u64 = 80;

/// How one control is filmed.
struct Take {
    canvas: Size<Pixels>,
    /// How much larger than life it is shown.
    zoom: u32,
    columns: usize,
    words: [&'static str; 2],
    titles: [&'static str; 2],
    show: fn(bool) -> AnyElement,
}

fn control(studio: &mut Studio, name: &str, take: Take) -> anyhow::Result<()> {
    let Take {
        canvas,
        zoom,
        columns,
        words,
        titles,
        show,
    } = take;
    let mut strips = Vec::new();
    for (title, moments) in titles.into_iter().zip([
        run(&TIMES, &[(0, true)]),
        run(&BACK, &[(0, true), (TURNED, false)]),
    ]) {
        let frames = film(
            studio,
            canvas,
            move |_, cx| cx.new(|_| Stage { on: false, show }),
            |stage, on, _, cx| {
                stage.on = on;
                cx.notify();
            },
            &moments,
            magnify(zoom),
            words,
        )?;
        strips.push(Strip { title, frames });
    }
    save(
        studio,
        name,
        strips,
        canvas.map(|v| v * zoom as f32),
        columns,
    )
}

fn save(
    studio: &mut Studio,
    name: &str,
    strips: Vec<Strip>,
    frame: Size<Pixels>,
    columns: usize,
) -> anyhow::Result<()> {
    let sheet = Strips {
        strips,
        frame,
        columns,
    };
    studio.picture(name, sheet.size(), move |_, cx| cx.new(|_| sheet))
}

/// Writes every strip.
pub fn write(studio: &mut Studio, pictures: &Pictures, tag: &str) -> anyhow::Result<()> {
    control(
        studio,
        &format!("motion-switch-{tag}"),
        Take {
            canvas: area(px(56.), px(36.)),
            zoom: 3,
            columns: 8,
            words: ["turned on", "turned off"],
            titles: ["Switch, turned on", "Turned off again on the way"],
            show: |on| Switch::new("switch", "Blocking", on).into_any_element(),
        },
    )?;
    control(
        studio,
        &format!("motion-choice-{tag}"),
        Take {
            canvas: area(px(184.), px(46.)),
            zoom: 2,
            columns: 4,
            words: ["Agent", "Search"],
            titles: ["Choice, from Search to Agent", "Back to Search on the way"],
            show: |on| {
                Segmented::new(
                    "choice",
                    "Who answers",
                    vec![
                        Segment::new("Search").sign(Sign::Search),
                        Segment::new("Agent").sign(Sign::Agent),
                    ],
                    usize::from(on),
                )
                .into_any_element()
            },
        },
    )?;
    control(
        studio,
        &format!("motion-selection-{tag}"),
        Take {
            canvas: area(px(252.), px(150.)),
            zoom: 1,
            columns: 4,
            words: ["Zephium 2.0", "Today"],
            titles: [
                "Selection, from Today to Zephium 2.0",
                "Back to Today on the way",
            ],
            show: |on| places(if on { 3 } else { 0 }),
        },
    )?;
    parting(
        studio,
        &format!("motion-menu-{tag}"),
        area(px(268.), px(212.)),
        Moves::Comes(Arrival::new()),
        ["Menu, opened from its button", "Closed again on the way"],
        ["opened", "closed"],
        |shown| {
            let modes = [
                ("Shopping", Sign::Shopping),
                ("Pages", Sign::Pdf),
                ("Videos", Sign::Film),
            ];
            div()
                .size_full()
                .p(space::s24())
                .flex()
                .flex_col()
                .gap(space::s4())
                .child(
                    div().flex().child(
                        MenuButton::new("mode", "Shopping")
                            .sign(Sign::Shopping)
                            .open(shown.seen > 0.),
                    ),
                )
                .when(shown.seen > 0., |el| {
                    el.child(
                        Menu::new("modes", px(200.)).shown(shown).group(
                            modes
                                .into_iter()
                                .map(|(name, sign)| MenuItem::new(name, name).sign(sign))
                                .collect(),
                        ),
                    )
                })
                .into_any_element()
        },
    )?;
    parting(
        studio,
        &format!("motion-card-{tag}"),
        area(px(290.), px(190.)),
        Moves::Opens(Opening::lift()),
        ["Card, taken in the hand", "Put down again on the way"],
        ["taken", "put down"],
        |shown| {
            div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .child(NoteCard {
                    title: "What matters".into(),
                    lines: vec!["Has to sit over my glasses and fold into a small bag.".into()],
                    width: window::pictures::CARD,
                    hold: Hold {
                        lift: shown.way,
                        ..Hold::default()
                    },
                })
                .into_any_element()
        },
    )?;
    opening(studio, pictures, tag)?;
    working(studio, pictures, tag)
}

/// The places of a sidebar, with one slip under the chosen one.
fn places(chosen: usize) -> AnyElement {
    let place = Place::default();
    let names = [
        ("Today", Sign::Today),
        ("Headphones", Sign::Headphones),
        ("Tokyo in January", Sign::Trip),
        ("Zephium 2.0", Sign::Canvas),
    ];
    div()
        .relative()
        .w(px(220.))
        .flex()
        .flex_col()
        .child(Slip::new("places", &place, radius::groove()))
        .children(names.into_iter().enumerate().map(|(i, (name, sign))| {
            TabRow::new(name, name)
                .sign(sign)
                .chosen(i == chosen)
                .place(&place, i)
        }))
        .into_any_element()
}

/// Something that comes and goes, drawn from how far it has come.
struct Parting {
    moves: Moves,
    show: fn(Shown) -> AnyElement,
}

/// How it moves.
#[derive(Clone, Copy)]
enum Moves {
    Opens(Opening),
    Comes(Arrival),
}

impl Moves {
    fn turn(&mut self, on: bool, reduce: bool) {
        match self {
            Self::Opens(opening) => opening.turn(on, reduce),
            Self::Comes(arrival) => arrival.turn(on, reduce),
        }
    }
    fn step(&mut self, now: Instant) -> bool {
        match self {
            Self::Opens(opening) => opening.step(now),
            Self::Comes(arrival) => arrival.step(now),
        }
    }
    fn shown(&self) -> Shown {
        match self {
            Self::Opens(opening) => Shown {
                way: opening.part(),
                seen: 1.,
            },
            Self::Comes(arrival) => arrival.shown(),
        }
    }
}

impl Render for Parting {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.moves.step(cx.background_executor().now()) {
            window.request_animation_frame();
        }
        div()
            .size_full()
            .bg(cx.look().tone.well)
            .child((self.show)(self.moves.shown()))
    }
}

fn parting(
    studio: &mut Studio,
    name: &str,
    canvas: Size<Pixels>,
    moves: Moves,
    titles: [&'static str; 2],
    words: [&'static str; 2],
    show: fn(Shown) -> AnyElement,
) -> anyhow::Result<()> {
    let mut strips = Vec::new();
    for (title, moments) in titles.into_iter().zip([
        run(&TIMES, &[(0, true)]),
        run(&BACK, &[(0, true), (TURNED, false)]),
    ]) {
        let frames = film(
            studio,
            canvas,
            move |_, cx| cx.new(|_| Parting { moves, show }),
            |parting, on, _, cx| {
                parting.moves.turn(on, cx.look().reduce_motion);
                cx.notify();
            },
            &moments,
            |image| image,
            words,
        )?;
        strips.push(Strip { title, frames });
    }
    save(studio, name, strips, canvas, 4)
}

/// The field, opened and turned back.
fn opening(studio: &mut Studio, pictures: &Pictures, tag: &str) -> anyhow::Result<()> {
    const SCALE: f32 = 0.5;
    let well = window::well(window::SIZE, 1.);
    let part = Bounds::centered_at(
        gpui::point(well.center().x, (field::open_height() + space::s32()) / 2.),
        area(
            size::field_open() + space::s32() * 2.,
            field::open_height() + space::s32(),
        ),
    );
    let shown = part.size.map(|v| (v * SCALE).round());
    let mut strips = Vec::new();
    for (title, moments) in [
        (
            "The field, opened",
            run(&[0, 40, 80, 120, 170, 230, 300, 440], &[(0, true)]),
        ),
        (
            "Closed again on the way",
            run(
                &[0, 60, 120, 140, 170, 210, 270, 420],
                &[(0, true), (120, false)],
            ),
        ),
    ] {
        let pictures = pictures.clone();
        let frames = film(
            studio,
            window::SIZE,
            move |window, cx| {
                cx.new(|cx| Workspace::pictured(Scene::Quiet, false, pictures, window, cx))
            },
            |workspace, on, window, cx| workspace.turn_field(on, window, cx),
            &moments,
            move |image| {
                let device = |v: Pixels| (f32::from(v) * 2.).round() as u32;
                let cut = imageops::crop_imm(
                    &image,
                    device(part.left()),
                    device(part.top().max(px(0.))),
                    device(part.size.width),
                    device(part.size.height),
                )
                .to_image();
                imageops::resize(
                    &cut,
                    device(shown.width),
                    device(shown.height),
                    FilterType::Lanczos3,
                )
            },
            ["opened", "closed"],
        )?;
        strips.push(Strip { title, frames });
    }
    save(studio, &format!("motion-field-{tag}"), strips, shown, 4)
}

/// Work: the light goes round, and nothing else moves.
struct Work {
    seconds: f32,
    page: Arc<RenderImage>,
}

impl Render for Work {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = cx.look();
        div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(space::s12())
            .bg(look.tone.raised)
            .child(
                div()
                    .relative()
                    .child(
                        img(self.page.clone())
                            .w(window::pictures::THUMB)
                            .h(window::pictures::page_height(window::pictures::THUMB))
                            .rounded(radius::groove()),
                    )
                    .child(edge_layer(
                        radius::groove(),
                        Edge::travelling(
                            look.accent.solid,
                            glint::around(),
                            line::focus(),
                            motion::turning(self.seconds),
                        ),
                    )),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(space::s8())
                    .step(text::small())
                    .text_color(look.ink.primary)
                    .child(RunMark::new(RunState::Working(self.seconds)))
                    .child("Fit with glasses"),
            )
    }
}

fn working(studio: &mut Studio, pictures: &Pictures, tag: &str) -> anyhow::Result<()> {
    const FRAMES: usize = 8;
    let canvas = area(px(174.), px(150.));
    let page = pictures.page(window::pages::Page::Review, window::pictures::THUMB);
    let mut frames = Vec::new();
    for i in 0..FRAMES {
        let seconds = glint::turn().as_secs_f32() * i as f32 / FRAMES as f32;
        let page = page.clone();
        let image = studio.draw(canvas, move |_, cx| cx.new(|_| Work { seconds, page }))?;
        frames.push(Frame {
            picture: to_render(image),
            time: format!("{:.1} s", seconds).into(),
            said: None,
        });
    }
    save(
        studio,
        &format!("motion-working-{tag}"),
        vec![Strip {
            title: "An agent reading a page, one turn of the light",
            frames,
        }],
        canvas,
        FRAMES,
    )
}
