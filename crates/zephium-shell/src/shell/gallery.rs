//! Every interface part in every state, light and dark side by side, from
//! fixed data. `--gallery` opens it; `--gallery-out DIR` writes one PNG per
//! section through the same readback the app check uses, then quits.

use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use anyhow::Result;
use gpui::prelude::FluentBuilder as _;
use gpui::{
    canvas, div, px, size, AnyElement, App, AppContext as _, Bounds, Context, Element, ElementId,
    Entity, GlobalElementId, InspectorElementId, InteractiveElement, IntoElement, LayoutId,
    ParentElement, Pixels, Render, SharedString, StatefulInteractiveElement, Styled,
    TitlebarOptions, Window, WindowBounds, WindowOptions,
};
use gpui_component::input::InputState;
use zephium_ui::activity::{
    activity_lines, ActivityLine, AgentActivity, AgentState, Notice, NoticeTone, Spinner, StateMark,
};
use zephium_ui::card::{Card, CardKind, CardSize, GroupLabel};
use zephium_ui::controls::{Check, Progress, Segment, Segmented, Slider, Switch};
use zephium_ui::field::{self as ui, measure, FieldRow, RunDetail, TextInput};
use zephium_ui::list::{InsetGroup, ListRow, Tile};
use zephium_ui::look::{radius, space, text, with_look, ActiveLook, Look, TextStep};
use zephium_ui::overlay::{Dialog, DialogAction, Menu, MenuItem, Popover, Tooltip};
use zephium_ui::sidebar::{
    Band, Foot, Lead, OutlineRow, Pill, Pills, RowKey, Sidebar, SidebarActions, SidebarApp,
    SidebarModel, WorkspaceRow,
};
use zephium_ui::style::TextStyled;
use zephium_ui::{Appear, Appearance, Button, ButtonKind, ButtonSize, Glyph, IconName, Keys};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Section {
    Type,
    Colour,
    Buttons,
    Controls,
    Inputs,
    Menus,
    Sheets,
    Notices,
    /// The sidebar, one group of its states at a time.
    Sidebar(u8),
    /// One frame of the sidebar's motion.
    SidebarMotion,
    Lists,
    Cards,
    FarCards,
    Runs,
    /// The field, one group of its states at a time.
    Field(u8),
}

const SIDEBAR_PARTS: [(&str, &str); 4] = [
    ("Sidebar: a day's work, and a new space", "sidebar-day"),
    ("Sidebar: forty cards, and one workspace", "sidebar-forty"),
    (
        "Sidebar: runs, renaming, a menu, the keyboard",
        "sidebar-runs",
    ),
    ("Sidebar in a short window", "sidebar-short"),
];

const FIELD_PARTS: [(&str, &str); 6] = [
    ("Field at rest", "field-rest"),
    ("Field: typing", "field-typing"),
    ("Field: choosing, long words, offline", "field-more"),
    ("Field: a run at work", "field-runs"),
    ("Field: a run that stopped or ended", "field-ended"),
    ("Field in a 900-point window", "field-narrow"),
];

impl Section {
    const ALL: [Section; 22] = [
        Section::Type,
        Section::Colour,
        Section::Buttons,
        Section::Controls,
        Section::Inputs,
        Section::Menus,
        Section::Sheets,
        Section::Notices,
        Section::Sidebar(0),
        Section::Sidebar(1),
        Section::Sidebar(2),
        Section::Sidebar(3),
        Section::Lists,
        Section::Cards,
        Section::FarCards,
        Section::Runs,
        Section::Field(0),
        Section::Field(1),
        Section::Field(2),
        Section::Field(3),
        Section::Field(4),
        Section::Field(5),
    ];

    fn name(self) -> &'static str {
        match self {
            Section::Type => "Type",
            Section::Colour => "Colour",
            Section::Buttons => "Buttons",
            Section::Controls => "Controls",
            Section::Inputs => "Text fields",
            Section::Menus => "Menus and help tags",
            Section::Sheets => "Sheets",
            Section::Notices => "Notices and empty states",
            Section::Sidebar(n) => SIDEBAR_PARTS[n as usize % SIDEBAR_PARTS.len()].0,
            Section::SidebarMotion => "Sidebar motion",
            Section::Lists => "Lists",
            Section::Cards => "Cards",
            Section::FarCards => "Cards far away and up close",
            Section::Runs => "Runs",
            Section::Field(n) => FIELD_PARTS[n as usize % FIELD_PARTS.len()].0,
        }
    }

    fn has_text_fields(self) -> bool {
        matches!(
            self,
            Section::Inputs | Section::Field(_) | Section::Sidebar(2)
        )
    }

    fn file(self) -> &'static str {
        match self {
            Section::Type => "type",
            Section::Colour => "colour",
            Section::Buttons => "buttons",
            Section::Controls => "controls",
            Section::Inputs => "inputs",
            Section::Menus => "menus",
            Section::Sheets => "sheets",
            Section::Notices => "notices",
            Section::Sidebar(n) => SIDEBAR_PARTS[n as usize % SIDEBAR_PARTS.len()].1,
            Section::SidebarMotion => "sidebar-motion",
            Section::Lists => "lists",
            Section::Cards => "cards",
            Section::FarCards => "cards-far",
            Section::Runs => "runs",
            Section::Field(n) => FIELD_PARTS[n as usize % FIELD_PARTS.len()].1,
        }
    }
}

/// Each appearance needs its own inputs: the kit keeps state per entity.
struct Inputs {
    empty: Entity<InputState>,
    filled: Entity<InputState>,
    long: Entity<InputState>,
    invalid: Entity<InputState>,
    field: Entity<InputState>,
    typed: Entity<InputState>,
    address: Entity<InputState>,
    sentence: Entity<InputState>,
    steer: Entity<InputState>,
    rename: Entity<InputState>,
}

impl Inputs {
    fn new(window: &mut Window, cx: &mut App) -> Self {
        Self {
            empty: cx.new(|cx| InputState::new(window, cx).placeholder("Name this workspace")),
            filled: cx.new(|cx| InputState::new(window, cx).default_value("Trip to Lisbon")),
            long: cx.new(|cx| {
                InputState::new(window, cx).default_value(
                    "Compare the three flights to Lisbon in March and keep the cheapest one",
                )
            }),
            invalid: cx.new(|cx| InputState::new(window, cx).default_value("lisbon@")),
            field: cx.new(|cx| InputState::new(window, cx).placeholder("Search, open or ask")),
            typed: cx.new(|cx| InputState::new(window, cx).default_value("lisbon")),
            address: cx.new(|cx| {
                InputState::new(window, cx).default_value("lisbon.example/flights")
            }),
            sentence: cx.new(|cx| {
                InputState::new(window, cx).default_value(
                    "Compare the three cheapest flights to Lisbon in the second week of March and keep the one with the shortest layover",
                )
            }),
            steer: cx.new(|cx| {
                InputState::new(window, cx).placeholder("Steer now: what should change")
            }),
            rename: cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder("Name this workspace")
                    .default_value("Kitchen renovation, sec")
            }),
        }
    }
}

pub struct Gallery {
    light: Look,
    dark: Look,
    inputs: [Inputs; 2],
    /// One section alone, for writing pictures; every section otherwise.
    only: Option<Section>,
    /// The field at one frame of its motion, for writing motion pictures.
    shot: Option<Shot>,
    /// The sidebar at one frame of its motion.
    side_shot: Option<SideShot>,
    drawn: Rc<Cell<Option<Bounds<Pixels>>>>,
}

/// Opens the gallery. With `out`, writes each section to a PNG there and quits.
pub fn run(out: Option<PathBuf>) -> Result<()> {
    gpui_platform::application()
        .with_assets(zephium_ui::Assets)
        .run(move |cx| {
            gpui_component::init(cx);
            zephium_ui::theme::install(Appearance::Dark, cx);
            crate::system::watch(cx);
            zephium_ui::theme::install(Appearance::Dark, cx);
            let dark = cx.look();
            zephium_ui::theme::install(Appearance::Light, cx);
            let light = cx.look();
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                    None,
                    size(px(1440.), px(900.)),
                    cx,
                ))),
                titlebar: Some(TitlebarOptions {
                    title: Some("Zephium Gallery".into()),
                    appears_transparent: true,
                    traffic_light_position: Some(gpui::point(px(14.), px(12.))),
                }),
                ..Default::default()
            };
            let made: Rc<Cell<Option<Entity<Gallery>>>> = Rc::default();
            let slot = made.clone();
            let capture = out.is_some();
            let opened = cx.open_window(options, move |window, cx| {
                let gallery = cx.new(|cx| Gallery {
                    light,
                    dark,
                    inputs: [Inputs::new(window, cx), Inputs::new(window, cx)],
                    only: capture.then_some(Section::Type),
                    shot: None,
                    side_shot: None,
                    drawn: Rc::default(),
                });
                slot.set(Some(gallery.clone()));
                cx.new(|cx| gpui_component::Root::new(gallery, window, cx))
            });
            cx.spawn(async move |cx| {
                let Ok(handle) = opened.await else {
                    eprintln!("gallery: no window");
                    cx.update(|cx| cx.quit());
                    return;
                };
                cx.update(|cx| cx.activate(true));
                let (Some(out), Some(gallery)) = (out, made.take()) else {
                    return;
                };
                let written = write_all(handle.into(), gallery, &out, cx).await;
                if let Err(error) = &written {
                    eprintln!("gallery: {error:#}");
                }
                cx.update(|cx| cx.quit());
            })
            .detach();
        });
    Ok(())
}

fn capture(handle: gpui::AnyWindowHandle, cx: &mut gpui::AsyncApp) -> Result<image::RgbaImage> {
    handle.update(cx, |_, window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
        window.render_to_image()
    })?
}

async fn write_all(
    handle: gpui::AnyWindowHandle,
    gallery: Entity<Gallery>,
    out: &std::path::Path,
    cx: &mut gpui::AsyncApp,
) -> Result<()> {
    std::fs::create_dir_all(out)?;
    for (i, section) in Section::ALL.into_iter().enumerate() {
        handle.update(cx, |_, window, cx| {
            gallery.update(cx, |g, cx| {
                g.only = Some(section);
                g.drawn.set(None);
                cx.notify();
            });
            window.refresh();
        })?;
        // Let the window draw the section, and the plates come to rest.
        cx.background_executor()
            .timer(Duration::from_millis(400))
            .await;
        let drawn = gallery.read_with(cx, |g, _| g.drawn.clone());
        let mut image = capture(handle, cx)?;
        // Kit text fields take their colours from the app theme, which is one
        // for the whole window: draw the dark half again under the dark theme.
        if section.has_text_fields() {
            handle.update(cx, |_, window, cx| {
                zephium_ui::theme::install(Appearance::Dark, cx);
                window.refresh();
            })?;
            cx.background_executor()
                .timer(Duration::from_millis(200))
                .await;
            let dark = capture(handle, cx);
            handle.update(cx, |_, window, cx| {
                zephium_ui::theme::install(Appearance::Light, cx);
                window.refresh();
            })?;
            let dark = dark?;
            let from = image.width() / 2;
            for (x, y, px) in dark.enumerate_pixels() {
                if x >= from && x < image.width() && y < image.height() {
                    image.put_pixel(x, y, *px);
                }
            }
        }
        let scale =
            image.width() as f32 / f32::from(handle.update(cx, |_, w, _| w.viewport_size().width)?);
        let bounds = drawn.get();
        let bounds = bounds.ok_or_else(|| anyhow::anyhow!("{} not drawn", section.file()))?;
        let file = out.join(format!("{:02}-{}.png", i + 1, section.file()));
        let crop = |v: Pixels| (f32::from(v) * scale).round().max(0.) as u32;
        let (x, y) = (crop(bounds.origin.x), crop(bounds.origin.y));
        let w = crop(bounds.size.width).min(image.width().saturating_sub(x));
        let h = crop(bounds.size.height).min(image.height().saturating_sub(y));
        anyhow::ensure!(w > 0 && h > 0, "{} is empty", section.file());
        let mut part = image::imageops::crop_imm(&image, x, y, w, h).to_image();
        // Nothing in the gallery is meant to be see-through.
        for px in part.pixels_mut() {
            px[3] = 255;
        }
        part.save(&file)?;
        println!("{}", file.display());
    }
    write_motion(handle, gallery.clone(), out, cx)?;
    write_side_motion(handle, gallery, out, cx)
}

/// When the field is told to open or close, frame by frame at 60 frames a
/// second.
struct Plan {
    name: &'static str,
    /// Open before the first frame.
    from_open: bool,
    /// At these frames, aim open (true) or closed, with reduced motion or not.
    aims: &'static [(usize, bool, bool)],
}

const PLANS: [Plan; 4] = [
    Plan {
        name: "open",
        from_open: false,
        aims: &[(0, true, false)],
    },
    Plan {
        name: "close",
        from_open: true,
        aims: &[(0, false, false)],
    },
    Plan {
        name: "close-reversed",
        from_open: true,
        aims: &[(0, false, false), (6, true, false)],
    },
    Plan {
        name: "reduced",
        from_open: false,
        aims: &[
            (0, true, true),
            (3, false, true),
            (6, true, true),
            (9, false, true),
        ],
    },
];

/// Draws each plan's frames, writes one picture per frame and a contact
/// sheet of them all.
fn write_motion(
    handle: gpui::AnyWindowHandle,
    gallery: Entity<Gallery>,
    out: &std::path::Path,
    cx: &mut gpui::AsyncApp,
) -> Result<()> {
    let tick = Duration::from_micros(16_667);
    let open = ui::open_height(measure::SWITCH + measure::MODES + ui::rows_height(5));
    for (n, plan) in PLANS.iter().enumerate() {
        let dir = out.join(format!("motion-{}", plan.name));
        std::fs::create_dir_all(&dir)?;
        let mut motion = ui::Motion::default();
        if plan.from_open {
            motion.aim(open, true);
        }
        let start = std::time::Instant::now();
        let last = plan.aims.iter().map(|a| a.0).max().unwrap_or(0);
        let mut frames = Vec::new();
        let mut reduce = false;
        for frame in 0..48 {
            for &(at, opening, r) in plan.aims {
                if at == frame {
                    motion.aim(if opening { open } else { measure::BAR }, r);
                    reduce = r;
                }
            }
            let now = start + tick * frame as u32;
            let moving = motion.step(now);
            let shot = Shot {
                motion,
                frame,
                ms: (tick * frame as u32).as_secs_f32() * 1000.,
                reduce,
            };
            handle.update(cx, |_, window, cx| {
                gallery.update(cx, |g, cx| {
                    g.only = Some(Section::Field(1));
                    g.shot = Some(shot);
                    g.drawn.set(None);
                    cx.notify();
                });
                window.refresh();
            })?;
            let image = capture(handle, cx)?;
            let drawn = gallery.read_with(cx, |g, _| g.drawn.get());
            let bounds = drawn.ok_or_else(|| anyhow::anyhow!("motion not drawn"))?;
            let scale = image.width() as f32
                / f32::from(handle.update(cx, |_, w, _| w.viewport_size().width)?);
            let crop = |v: Pixels| (f32::from(v) * scale).round().max(0.) as u32;
            // The light half only: the frames are about time, not colour.
            let (x, y) = (crop(bounds.origin.x), crop(bounds.origin.y));
            let w = (crop(bounds.size.width) / 2).min(image.width().saturating_sub(x));
            let h = crop(bounds.size.height).min(image.height().saturating_sub(y));
            let mut part = image::imageops::crop_imm(&image, x, y, w, h).to_image();
            for px in part.pixels_mut() {
                px[3] = 255;
            }
            part.save(dir.join(format!("{frame:02}.png")))?;
            frames.push(part);
            if !moving && frame > last + 1 {
                break;
            }
        }
        let sheet = contact_sheet(&frames, 4);
        let file = out.join(format!(
            "{:02}-motion-{}.png",
            Section::ALL.len() + n + 1,
            plan.name
        ));
        sheet.save(&file)?;
        println!("{}", file.display());
    }
    handle.update(cx, |_, _, cx| {
        gallery.update(cx, |g, cx| {
            g.shot = None;
            cx.notify();
        })
    })?;
    Ok(())
}

/// Frames side by side, `columns` to a row, at half size, in order.
fn contact_sheet(frames: &[image::RgbaImage], columns: u32) -> image::RgbaImage {
    let Some(first) = frames.first() else {
        return image::RgbaImage::new(1, 1);
    };
    let (w, h) = (first.width() / 2, first.height() / 2);
    let rows = (frames.len() as u32).div_ceil(columns);
    let gap = 8;
    let mut sheet = image::RgbaImage::from_pixel(
        columns * (w + gap) + gap,
        rows * (h + gap) + gap,
        image::Rgba([200, 200, 204, 255]),
    );
    for (i, frame) in frames.iter().enumerate() {
        let small = image::imageops::resize(frame, w, h, image::imageops::FilterType::Triangle);
        let (c, r) = (i as u32 % columns, i as u32 / columns);
        image::imageops::overlay(
            &mut sheet,
            &small,
            (gap + c * (w + gap)) as i64,
            (gap + r * (h + gap)) as i64,
        );
    }
    sheet
}

impl Render for Gallery {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let sections: Vec<Section> = match self.only {
            Some(s) => vec![s],
            None => Section::ALL.to_vec(),
        };
        let drawn = self.drawn.clone();
        let one = self.only.is_some();
        let body = div()
            .flex()
            .flex_col()
            .children(sections.into_iter().map(|s| self.section(s, cx)));
        div()
            .id("gallery")
            .size_full()
            .bg(self.light.palette.surface.content)
            .font_family(text::family())
            .when(!one, |el| el.overflow_y_scroll())
            .child(
                div().relative().child(body).child(
                    canvas(move |b, _, _| drawn.set(Some(b)), |_, _, _, _| {})
                        .absolute()
                        .top_0()
                        .left_0()
                        .size_full(),
                ),
            )
    }
}

impl Gallery {
    fn section(&self, section: Section, cx: &App) -> AnyElement {
        let half = |look: Look, inputs: &Inputs| {
            let content = match section {
                Section::SidebarMotion => side_motion_frame(&look, self.side_shot),
                _ => build(section, &look, inputs, self.shot, cx),
            };
            Scoped::new(
                look,
                div()
                    .flex_1()
                    .min_w_0()
                    .p(space::S24)
                    .pt(px(52.))
                    .bg(look.palette.surface.content)
                    .text_color(look.palette.text.primary)
                    .font_family(text::family())
                    .text_step(text::BODY)
                    .child(
                        div()
                            .mb(space::S16)
                            .text_step(text::TITLE3)
                            .semibold()
                            .child(format!(
                                "{} · {}",
                                section.name(),
                                if look.is_dark() { "Dark" } else { "Light" }
                            )),
                    )
                    .child(content)
                    .into_any_element(),
            )
        };
        let light = half(self.light, &self.inputs[0]);
        let dark = half(self.dark, &self.inputs[1]);
        div()
            .flex()
            .w_full()
            .child(light)
            .child(dark)
            .into_any_element()
    }
}

/// Lays out, prepaints and paints its child under another look.
struct Scoped {
    look: Look,
    child: AnyElement,
}

impl Scoped {
    fn new(look: Look, child: AnyElement) -> Self {
        Self { look, child }
    }
}

impl Element for Scoped {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let child = &mut self.child;
        (
            with_look(self.look, || child.request_layout(window, cx)),
            (),
        )
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let child = &mut self.child;
        with_look(self.look, || child.prepaint(window, cx));
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let child = &mut self.child;
        with_look(self.look, || child.paint(window, cx));
    }
}

fn build(
    section: Section,
    look: &Look,
    inputs: &Inputs,
    shot: Option<Shot>,
    cx: &App,
) -> AnyElement {
    match section {
        Section::Type => type_ramp(look),
        Section::Colour => colours(look),
        Section::Buttons => buttons(look),
        Section::Controls => controls(look),
        Section::Inputs => text_fields(look, inputs),
        Section::Menus => menus(look),
        Section::Sheets => sheets(look),
        Section::Notices => notices(look),
        Section::Sidebar(n) => sidebar(look, inputs, n),
        Section::SidebarMotion => side_motion_frame(look, None),
        Section::Lists => lists(look),
        Section::Cards => cards(look),
        Section::FarCards => far_cards(look),
        Section::Runs => runs(look),
        Section::Field(n) => fields(look, inputs, shot, n, cx),
    }
}

/// A labelled column of examples.
fn group(label: &str, look: &Look, body: impl IntoElement) -> gpui::Div {
    div()
        .flex()
        .flex_col()
        .gap(space::S8)
        .child(
            div()
                .text_step(text::SUBHEAD)
                .semibold()
                .text_color(look.palette.text.tertiary)
                .child(label.to_uppercase()),
        )
        .child(body)
}

/// One labelled state beside its example. The label names it, so two
/// examples of one part keep their own state.
fn state(label: &str, look: &Look, el: impl IntoElement) -> gpui::Stateful<gpui::Div> {
    div()
        .id(SharedString::from(label.to_string()))
        .flex()
        .flex_col()
        .items_start()
        .gap(space::S6)
        .child(el)
        .child(
            div()
                .text_step(text::SUBHEAD)
                .text_color(look.palette.text.secondary)
                .child(label.to_string()),
        )
}

fn row() -> gpui::Div {
    div().flex().flex_wrap().items_start().gap(space::S16)
}

fn column() -> gpui::Div {
    div().flex().flex_col().gap(space::S24)
}

fn type_ramp(look: &Look) -> AnyElement {
    let steps: [(&str, TextStep, bool); 9] = [
        ("Large title", text::LARGE_TITLE, true),
        ("Title 1", text::TITLE1, true),
        ("Title 2", text::TITLE2, true),
        ("Title 3", text::TITLE3, true),
        ("Body", text::BODY, false),
        ("Callout", text::CALLOUT, false),
        ("Subhead", text::SUBHEAD, false),
        ("Footnote", text::FOOTNOTE, false),
        ("Reading", text::READING, false),
    ];
    let p = look.palette;
    column()
        .gap(space::S12)
        .children(steps.into_iter().map(|(name, step, strong)| {
            div()
                .flex()
                .items_baseline()
                .gap(space::S16)
                .child(
                    div()
                        .w(px(150.))
                        .flex_none()
                        .text_step(text::CALLOUT)
                        .text_color(p.text.tertiary)
                        .child(format!(
                            "{name} {}/{}",
                            f32::from(step.size),
                            f32::from(step.line)
                        )),
                )
                .child(
                    div()
                        .text_step(step)
                        .when(strong, |el| el.semibold())
                        .text_color(p.text.primary)
                        .one_line()
                        .child("Flights to Lisbon in March"),
                )
        }))
        .child(
            row()
                .mt(space::S8)
                .gap(space::S20)
                .child(div().text_color(p.text.primary).child("Primary"))
                .child(div().text_color(p.text.secondary).child("Secondary"))
                .child(div().text_color(p.text.tertiary).child("Tertiary"))
                .child(div().text_color(p.link).child("Link")),
        )
        .into_any_element()
}

fn swatch(name: &str, color: gpui::Hsla, look: &Look) -> gpui::Div {
    div()
        .flex()
        .items_center()
        .gap(space::S8)
        .w(px(196.))
        .child(
            div()
                .size(px(28.))
                .flex_none()
                .rounded(radius::CONTROL)
                .bg(color)
                .border_1()
                .border_color(look.palette.separator),
        )
        .child(
            div()
                .text_step(text::CALLOUT)
                .text_color(look.palette.text.secondary)
                .child(name.to_string()),
        )
}

fn colours(look: &Look) -> AnyElement {
    let p = look.palette;
    let groups: Vec<(&str, Vec<(&str, gpui::Hsla)>)> = vec![
        (
            "Text",
            vec![
                ("Primary", p.text.primary),
                ("Secondary", p.text.secondary),
                ("Tertiary", p.text.tertiary),
                ("Quaternary", p.text.quaternary),
            ],
        ),
        (
            "Surfaces",
            vec![
                ("Content", p.surface.content),
                ("Chrome", p.surface.chrome),
                ("Canvas", p.surface.canvas),
                ("Overlay", p.surface.overlay),
            ],
        ),
        (
            "Controls",
            vec![
                ("Separator", p.separator),
                ("Fill", p.control.fill),
                ("Hover", p.control.hover),
                ("Pressed", p.control.pressed),
                ("Border", p.control.border),
            ],
        ),
        (
            "System",
            vec![
                ("Accent", p.accent),
                ("Selection", p.selection.active),
                ("Inactive selection", p.selection.inactive),
                ("Focus", p.focus),
                ("Link", p.link),
            ],
        ),
        (
            "Status",
            vec![
                ("Positive", p.status.positive),
                ("Warning", p.status.warning),
                ("Danger", p.status.danger),
            ],
        ),
    ];
    column()
        .gap(space::S16)
        .children(groups.into_iter().map(|(name, colours)| {
            group(
                name,
                look,
                row()
                    .gap(space::S8)
                    .children(colours.into_iter().map(|(n, c)| swatch(n, c, look))),
            )
        }))
        .into_any_element()
}

fn buttons(look: &Look) -> AnyElement {
    let kinds = [
        ("Primary", ButtonKind::Primary, "Save"),
        ("Secondary", ButtonKind::Secondary, "Duplicate"),
        ("Ghost", ButtonKind::Ghost, "Share"),
        ("Danger", ButtonKind::Danger, "Delete"),
    ];
    let mut id = 0u64;
    let mut next = || {
        id += 1;
        ElementId::NamedInteger("button".into(), id)
    };
    let mut grid = column().gap(space::S12);
    for (name, kind, label) in kinds {
        let b = |id: ElementId| Button::new(id, label).kind(kind);
        grid = grid.child(group(
            name,
            look,
            row()
                .child(state("Rest", look, b(next())))
                .child(state("Hover", look, b(next()).appear(Appear::Hover)))
                .child(state("Pressed", look, b(next()).appear(Appear::Pressed)))
                .child(state("Focused", look, b(next()).focused(true)))
                .child(state("Disabled", look, b(next()).disabled(true)))
                .child(state("With icon", look, b(next()).leading(IconName::Share)))
                .child(state(
                    "Long label",
                    look,
                    Button::new(next(), "Keep the cheapest flight and close the rest").kind(kind),
                )),
        ));
    }
    grid.child(group(
        "Sizes",
        look,
        row()
            .items_end()
            .child(state(
                "Small 20",
                look,
                Button::new(next(), "Small").size(ButtonSize::Small),
            ))
            .child(state("Regular 24", look, Button::new(next(), "Regular")))
            .child(state(
                "Large 28",
                look,
                Button::new(next(), "Large").size(ButtonSize::Large),
            ))
            .child(state(
                "Icon",
                look,
                Button::icon(next(), IconName::Add, "New workspace"),
            ))
            .child(state(
                "Icon selected",
                look,
                Button::icon(next(), IconName::Sidebar, "Sidebar").selected(true),
            ))
            .child(state(
                "Icon focused",
                look,
                Button::icon(next(), IconName::More, "More").focused(true),
            ))
            .child(state(
                "Shortcut",
                look,
                Button::new(next(), "Search").shortcut("⌘L"),
            ))
            .child(state("Keys", look, Keys("⌘K".into()))),
    ))
    .into_any_element()
}

fn controls(look: &Look) -> AnyElement {
    let segments = |n: usize| {
        ["Day", "Week", "Month"]
            .into_iter()
            .take(n)
            .map(Segment::new)
            .collect::<Vec<_>>()
    };
    column()
        .child(group(
            "Switch",
            look,
            row()
                .child(state(
                    "Off",
                    look,
                    Switch::new("sw-off", "Off", false).hide_label(),
                ))
                .child(state(
                    "On",
                    look,
                    Switch::new("sw-on", "On", true).hide_label(),
                ))
                .child(state(
                    "Focused",
                    look,
                    Switch::new("sw-focus", "Focused", true)
                        .hide_label()
                        .focused(true),
                ))
                .child(state(
                    "Disabled",
                    look,
                    Switch::new("sw-off-d", "Disabled", false)
                        .hide_label()
                        .disabled(true),
                ))
                .child(state(
                    "With label",
                    look,
                    Switch::new("sw-label", "Block trackers", true),
                )),
        ))
        .child(group(
            "Check box",
            look,
            row()
                .child(state("Off", look, Check::new("ch-off", "Remember", false)))
                .child(state("On", look, Check::new("ch-on", "Remember", true)))
                .child(state(
                    "Focused",
                    look,
                    Check::new("ch-focus", "Remember", true).focused(true),
                ))
                .child(state(
                    "Disabled",
                    look,
                    Check::new("ch-dis", "Remember", false).disabled(true),
                )),
        ))
        .child(group(
            "Segmented",
            look,
            row()
                .child(state(
                    "Two",
                    look,
                    Segmented::new("seg-2", "Mode", segments(2), 0),
                ))
                .child(state(
                    "Three",
                    look,
                    Segmented::new("seg-3", "Range", segments(3), 1),
                ))
                .child(state(
                    "Small",
                    look,
                    Segmented::new("seg-s", "Range", segments(3), 2).compact(),
                ))
                .child(state(
                    "Focused",
                    look,
                    Segmented::new("seg-f", "Range", segments(3), 0).focused(true),
                )),
        ))
        .child(group(
            "Slider",
            look,
            row()
                .child(state("Value", look, Slider::new("sl", "Zoom", 0.35)))
                .child(state(
                    "Focused",
                    look,
                    Slider::new("sl-f", "Zoom", 0.7).focused(true),
                ))
                .child(state(
                    "Disabled",
                    look,
                    Slider::new("sl-d", "Zoom", 0.5).disabled(true),
                )),
        ))
        .child(group(
            "Progress and loading",
            look,
            row()
                .items_center()
                .child(state(
                    "Empty",
                    look,
                    Progress::new("p0", Some(0.)).width(px(140.)),
                ))
                .child(state(
                    "Partial",
                    look,
                    Progress::new("p1", Some(0.42)).width(px(140.)),
                ))
                .child(state(
                    "Full",
                    look,
                    Progress::new("p2", Some(1.)).width(px(140.)),
                ))
                .child(state(
                    "Indeterminate",
                    look,
                    Progress::new("p3", None).width(px(140.)),
                ))
                .child(state("Spinner 12", look, Spinner::new().size(px(12.))))
                .child(state("Spinner 16", look, Spinner::new()))
                .child(state("Spinner 20", look, Spinner::new().size(px(20.)))),
        ))
        .into_any_element()
}

fn text_fields(look: &Look, inputs: &Inputs) -> AnyElement {
    let w = px(260.);
    row()
        .gap(space::S20)
        .child(state(
            "Empty",
            look,
            TextInput::new(&inputs.empty, "Name").width(w),
        ))
        .child(state(
            "Filled",
            look,
            TextInput::new(&inputs.filled, "Name").width(w),
        ))
        .child(state(
            "Focused",
            look,
            TextInput::new(&inputs.filled, "Name")
                .focused(true)
                .width(w),
        ))
        .child(state(
            "With icon",
            look,
            TextInput::new(&inputs.empty, "Search")
                .icon(IconName::Search)
                .width(w),
        ))
        .child(state(
            "Long text",
            look,
            TextInput::new(&inputs.long, "Task").width(w),
        ))
        .child(state(
            "Error",
            look,
            TextInput::new(&inputs.invalid, "Email")
                .invalid("Enter a whole address, like name@example.com")
                .width(w),
        ))
        .into_any_element()
}

fn menus(look: &Look) -> AnyElement {
    let menu = Menu::new(
        "menu",
        "Card",
        vec![
            MenuItem::header("Card"),
            MenuItem::action("Open")
                .icon(IconName::Maximize)
                .shortcut("↩"),
            MenuItem::action("Copy link")
                .icon(IconName::Link)
                .shortcut("⌘C")
                .highlighted(),
            MenuItem::action("Show in sidebar").checked(true),
            MenuItem::action("Keep on top").checked(false),
            MenuItem::Separator,
            MenuItem::action("Move to another workspace with a long name").icon(IconName::Cards),
            MenuItem::action("Print").icon(IconName::File).disabled(),
            MenuItem::Separator,
            MenuItem::action("Delete").icon(IconName::Delete).danger(),
        ],
    );
    let danger = Menu::new(
        "menu-danger",
        "Workspace",
        vec![
            MenuItem::action("Rename").icon(IconName::Rename),
            MenuItem::action("Delete workspace")
                .icon(IconName::Delete)
                .danger()
                .highlighted(),
        ],
    );
    row()
        .gap(space::S24)
        .child(state("Menu, one row highlighted", look, menu))
        .child(state("Destructive row highlighted", look, danger))
        .child(
            column()
                .gap(space::S16)
                .child(state("Help tag", look, Tooltip::new("New workspace")))
                .child(state(
                    "Help tag with keys",
                    look,
                    Tooltip::new("Search").keys("⌘L"),
                ))
                .child(state(
                    "Popover",
                    look,
                    Popover::new("pop").title("Zoom").width(px(220.)).child(
                        div()
                            .flex()
                            .items_center()
                            .gap(space::S8)
                            .child(Slider::new("pop-sl", "Zoom", 0.5).width(px(140.)))
                            .child(
                                div()
                                    .text_step(text::CALLOUT)
                                    .text_color(look.palette.text.secondary)
                                    .child("100%"),
                            ),
                    ),
                )),
        )
        .into_any_element()
}

fn sheets(look: &Look) -> AnyElement {
    let ask = Dialog::new(
        "dialog",
        "Close 3 cards?",
        "The pages stay in your history. You can open them again from there.",
    )
    .action(DialogAction::new("Cancel", ButtonKind::Secondary))
    .action(DialogAction::new("Close cards", ButtonKind::Primary));
    let delete = Dialog::new(
        "dialog-danger",
        "Delete “Trip to Lisbon”?",
        "Its cards and notes are deleted too. This cannot be undone.",
    )
    .icon(IconName::Delete, true)
    .action(DialogAction::new("Cancel", ButtonKind::Secondary))
    .action(DialogAction::new("Delete", ButtonKind::Danger));
    row()
        .gap(space::S24)
        .child(state("Sheet", look, ask.width(px(340.))))
        .child(state("Destructive sheet", look, delete.width(px(340.))))
        .into_any_element()
}

fn notices(look: &Look) -> AnyElement {
    column()
        .child(group(
            "Notices",
            look,
            column()
                .gap(space::S8)
                .w(px(520.))
                .child(
                    Notice::new(
                        NoticeTone::Quiet,
                        IconName::Download,
                        "Downloaded “itinerary.pdf”",
                        "In Downloads",
                    )
                    .compact()
                    .action(Button::new("show", "Show").size(ButtonSize::Small)),
                )
                .child(
                    Notice::new(
                        NoticeTone::Error,
                        IconName::Alert,
                        "The page could not be opened",
                        "The site did not answer.",
                    )
                    .compact()
                    .action(Button::new("retry", "Try again").size(ButtonSize::Small)),
                )
                .child(
                    Notice::new(
                        NoticeTone::Offline,
                        IconName::WifiOff,
                        "You are offline",
                        "Pages open again when you are back online.",
                    )
                    .compact(),
                ),
        ))
        .child(group(
            "Empty states",
            look,
            row()
                .gap(space::S48)
                .child(
                    Notice::new(
                        NoticeTone::Quiet,
                        IconName::Cards,
                        "Nothing here yet",
                        "Search, open a site or write a note to start.",
                    )
                    .action(Button::new("start", "New note").kind(ButtonKind::Primary)),
                )
                .child(Notice::new(
                    NoticeTone::Error,
                    IconName::Alert,
                    "Could not load this workspace",
                    "Its cards are safe. Try again in a moment.",
                )),
        ))
        .into_any_element()
}

/// A sidebar's two scroll positions: its workspaces and its outline.
type Lists = (gpui::ScrollHandle, gpui::ScrollHandle);

thread_local! {
    /// Each drawn sidebar keeps its scroll positions from frame to frame.
    static SIDE_LISTS: std::cell::RefCell<std::collections::HashMap<(&'static str, bool), Lists>> =
        Default::default();
}

fn side_lists(name: &'static str, look: &Look) -> (gpui::ScrollHandle, gpui::ScrollHandle) {
    SIDE_LISTS.with_borrow_mut(|l| l.entry((name, look.is_dark())).or_default().clone())
}

fn side_apps() -> Vec<SidebarApp> {
    [
        ("YouTube", Glyph::from(IconName::Youtube)),
        ("GitHub", IconName::Github.into()),
        ("Wikipedia", Glyph::letter("Wikipedia")),
        ("Gmail", IconName::Mail.into()),
    ]
    .into_iter()
    .map(|(name, icon)| SidebarApp {
        name: name.into(),
        icon,
    })
    .collect()
}

fn ws(key: u128, name: &str) -> WorkspaceRow {
    WorkspaceRow {
        key,
        name: name.to_owned().into(),
        today: None,
        run: None,
    }
}

fn today() -> WorkspaceRow {
    WorkspaceRow {
        today: Some("18 Dec".into()),
        ..ws(1, "Today")
    }
}

fn card(key: u128, title: &str, kind: &'static str, glyph: Glyph) -> OutlineRow {
    OutlineRow {
        key: zephium_ui::sidebar::OutlineKey::Record(key),
        title: title.to_owned().into(),
        described: false,
        kind,
        lead: Lead::Glyph(glyph),
        depth: 0,
        fold: None,
        run: None,
        selected: false,
    }
}

fn page(key: u128, title: &str, site: &str) -> OutlineRow {
    card(key, title, "page", Glyph::letter(site))
}

fn note(key: u128, title: &str) -> OutlineRow {
    card(key, title, "note", IconName::Note.into())
}

fn inside(mut row: OutlineRow) -> OutlineRow {
    row.depth = 1;
    row
}

fn folded(mut row: OutlineRow, open: bool, rest: usize) -> OutlineRow {
    row.fold = Some((open, rest));
    row
}

fn agent(key: u128, asked: &str, state: AgentState) -> OutlineRow {
    OutlineRow {
        lead: Lead::Run(state),
        run: Some(state),
        ..card(key, asked, "agent", IconName::Task.into())
    }
}

fn side_model(
    workspaces: Vec<WorkspaceRow>,
    current: u128,
    outline: Vec<OutlineRow>,
) -> SidebarModel {
    let cards = outline
        .iter()
        .map(|r| match r.fold {
            Some((false, rest)) => rest + 1,
            _ => usize::from(r.kind != "agent" && r.kind != "search"),
        })
        .sum();
    SidebarModel {
        apps: side_apps(),
        space: "Personal".into(),
        workspaces,
        current: Some(current),
        outline,
        cards,
        foot: Foot {
            needs_you: 0,
            tasks: 0,
            tasks_open: false,
            system_open: false,
            person: "Crynta Ames".into(),
        },
        cursor: None,
        menu: None,
        renaming: None,
    }
}

/// A day in Today: an agent at work, a search's pages, a note, and things
/// waiting elsewhere.
fn side_day() -> SidebarModel {
    let mut lisbon = ws(2, "Trip to Lisbon");
    lisbon.run = Some(AgentState::Waiting);
    let mut video = ws(3, "GPUI video");
    video.run = Some(AgentState::Working);
    let mut m = side_model(
        vec![
            today(),
            lisbon,
            video,
            ws(4, "Kitchen renovation"),
            ws(5, "Reading list"),
        ],
        1,
        vec![
            agent(
                90,
                "Compare the three cheapest flights to Lisbon in March",
                AgentState::Working,
            ),
            folded(page(10, "Flights to Lisbon in March", "Google"), true, 3),
            inside(page(11, "TAP Air Portugal: Lisbon", "TAP")),
            inside(OutlineRow {
                selected: true,
                ..page(12, "Skyscanner: London to Lisbon", "Skyscanner")
            }),
            inside(page(13, "Hotels in Alfama", "Booking")),
            note(20, "Packing list"),
            folded(page(30, "Restaurants in Alfama", "Time Out"), false, 6),
            OutlineRow {
                described: true,
                ..note(40, "Empty note")
            },
        ],
    );
    m.foot.needs_you = 2;
    m.foot.tasks = 5;
    m
}

/// A new space: its Today, nothing in it yet.
fn side_empty() -> SidebarModel {
    let mut m = side_model(vec![today()], 1, vec![]);
    m.space = "Making videos".into();
    m.apps.clear();
    m
}

/// One workspace beside Today, named after the page it started from.
fn side_one() -> SidebarModel {
    let mut m = side_model(
        vec![today(), ws(2, "Lisbon - Wikipedia")],
        2,
        vec![page(10, "Lisbon - Wikipedia", "Wikipedia")],
    );
    m.foot.tasks = 1;
    m
}

const FORTY_WORKSPACES: [&str; 13] = [
    "Trip to Lisbon",
    "GPUI video",
    "Kitchen renovation",
    "Reading list",
    "Tax return 2026",
    "Wedding in May",
    "Zephium launch",
    "Research for the GPUI video: rendering, memory and the feel of a fast interface",
    "Running shoes",
    "Japanese lessons",
    "Garden",
    "Podcast guests",
    "New laptop",
];

/// Forty cards in five groups under a long name, in a space of fourteen
/// workspaces: the list holds its room and the outline reads as five lines.
fn side_forty() -> SidebarModel {
    let mut list = vec![today()];
    list.extend(
        FORTY_WORKSPACES
            .iter()
            .enumerate()
            .map(|(i, n)| ws(2 + i as u128, n)),
    );
    list[3].run = Some(AgentState::Failed);
    let outline = vec![
        folded(note(100, "Frame timing on GPUI"), false, 8),
        folded(note(200, "Thumbnail ideas"), false, 10),
        folded(
            OutlineRow {
                selected: true,
                ..note(300, "Script, second pass")
            },
            false,
            5,
        ),
        folded(
            page(400, "Memory at rest: what an idle browser keeps", "Apple"),
            false,
            5,
        ),
        folded(note(500, "Music, sponsors and chapters"), false, 7),
    ];
    let mut m = side_model(list, 9, outline);
    m.cards = 40;
    m.foot.needs_you = 1;
    m.foot.tasks = 3;
    m
}

/// Every state a run can be in, a workspace being renamed, and the keyboard
/// on the run that waits.
fn side_runs() -> SidebarModel {
    let mut m = side_model(
        vec![
            today(),
            ws(2, "Trip to Lisbon"),
            ws(3, "Kitchen renovation"),
        ],
        2,
        vec![
            agent(1, "Find flights to Lisbon under €200", AgentState::Starting),
            agent(
                2,
                "Compare the three cheapest hotels in Alfama",
                AgentState::Working,
            ),
            agent(3, "Send the itinerary to Anna", AgentState::Waiting),
            agent(4, "Book a table for Friday", AgentState::Stopping),
            agent(5, "Check the museum hours", AgentState::Stopped),
            agent(6, "Buy the train tickets to Sintra", AgentState::Failed),
            agent(7, "Summarise the travel insurance", AgentState::Done),
        ],
    );
    m.cursor = Some(RowKey::Item(zephium_ui::sidebar::OutlineKey::Record(3)));
    m.renaming = Some(RowKey::Workspace(3));
    m.foot.needs_you = 2;
    m
}

fn reveal_current(m: &SidebarModel, list: &gpui::ScrollHandle, height: f32) {
    let shown = f32::from(Sidebar::workspaces_height(m.workspaces.len(), px(height)));
    if let Some(y) = m.current.and_then(|c| m.row_y(RowKey::Workspace(c))) {
        Sidebar::reveal(list, y, shown);
    }
}

/// The pills where they rest: on the workspace you are in and the card selected.
fn side_pills(m: &SidebarModel) -> Pills {
    Pills {
        workspace: m.current.and_then(|c| m.row_y(RowKey::Workspace(c))),
        card: m.selected().and_then(|c| m.row_y(RowKey::Item(c))),
    }
}

/// A sidebar as the window draws it, with a strip of canvas beside it.
/// How a sidebar is framed for a picture.
struct Framing {
    pills: Pills,
    height: f32,
    /// How far it is shown, 0 hidden to 1.
    shown: f32,
    editor: Option<AnyElement>,
    over: Option<AnyElement>,
    /// Canvas shown beside it.
    strip: f32,
}

impl Framing {
    fn new(pills: Pills, height: f32) -> Self {
        Self {
            pills,
            height,
            shown: 1.,
            editor: None,
            over: None,
            strip: 0.,
        }
    }
}

fn side_frame(name: &'static str, look: &Look, model: SidebarModel, f: Framing) -> gpui::Div {
    let Framing {
        pills,
        height,
        shown,
        editor,
        over,
        strip,
    } = f;
    let p = look.palette;
    let (ws, outline) = side_lists(name, look);
    let w = super::SIDEBAR;
    div()
        .relative()
        .w(px(w + strip))
        .h(px(height))
        .flex()
        .rounded(radius::WINDOW)
        .border_1()
        .border_color(p.separator)
        .overflow_hidden()
        .bg(p.surface.canvas)
        .child(
            div()
                .relative()
                .flex_none()
                .h_full()
                .w(px(w * shown))
                .overflow_hidden()
                .bg(p.surface.chrome)
                .child(
                    // It slides out with its edge, as the app's does.
                    div()
                        .absolute()
                        .top_0()
                        .bottom_0()
                        .left(px(-w * (1. - shown)))
                        .child(
                            Sidebar::new(model, SidebarActions::default())
                                .pills(pills)
                                .editor(editor)
                                .lists(ws, outline)
                                .size(px(w), px(height))
                                .band(Band::Still, px(38.)),
                        ),
                ),
        )
        .child(
            div()
                .flex_1()
                .h_full()
                .when(shown > 0.01, |el| el.border_l_1().border_color(p.separator)),
        )
        .children(over)
}

const SIDE_H: f32 = 620.;

fn sidebar(look: &Look, inputs: &Inputs, part: u8) -> AnyElement {
    let framed = |name: &'static str, m: SidebarModel, h: f32| {
        let pills = side_pills(&m);
        side_frame(name, look, m, Framing::new(pills, h))
    };
    match part {
        0 => row()
            .gap(space::S24)
            .child(state(
                "Today: a run, an open group, a card chosen",
                look,
                framed("day", side_day(), SIDE_H),
            ))
            .child(state(
                "A new space, nothing in it yet",
                look,
                framed("empty", side_empty(), SIDE_H),
            ))
            .into_any_element(),
        1 => {
            let m = side_forty();
            let (ws, _) = side_lists("forty", look);
            // Scrolled to the workspace you are in, as the app keeps it.
            reveal_current(&m, &ws, SIDE_H);
            row()
                .gap(space::S24)
                .child(state(
                    "Fourteen workspaces, forty cards",
                    look,
                    framed("forty", m, SIDE_H),
                ))
                .child(state(
                    "One workspace, named by its page",
                    look,
                    framed("one", side_one(), SIDE_H),
                ))
                .into_any_element()
        }
        2 => {
            let m = side_runs();
            let editor = Some(
                gpui_component::input::Input::new(&inputs.rename)
                    .appearance(false)
                    .px_0()
                    .py_0()
                    .h(text::BODY.line)
                    .text_size(text::BODY.size)
                    .aria_label("Workspace name")
                    .into_any_element(),
            );
            let pills = side_pills(&m);
            let runs = side_frame(
                "runs",
                look,
                m,
                Framing {
                    editor,
                    ..Framing::new(pills, SIDE_H)
                },
            );
            let mut menu_model = side_day();
            menu_model.menu = Some(RowKey::Item(zephium_ui::sidebar::OutlineKey::Record(20)));
            let pills = side_pills(&menu_model);
            let y = 220.;
            let menu = Menu::new(
                "side-menu",
                "Packing list",
                vec![
                    MenuItem::action("Open").icon(IconName::Maximize),
                    MenuItem::action("Show on canvas").icon(IconName::Canvas),
                    MenuItem::header("Move to"),
                    MenuItem::action("Trip to Lisbon").highlighted(),
                    MenuItem::action("GPUI video"),
                    MenuItem::action("Kitchen renovation"),
                    MenuItem::action("New workspace").icon(IconName::Plus),
                    MenuItem::Separator,
                    MenuItem::action("Remove")
                        .icon(IconName::Delete)
                        .shortcut("⌘⌫"),
                ],
            )
            .width(px(200.));
            let over = div()
                .absolute()
                .left(px(36.))
                .top(px(y))
                .child(menu)
                .into_any_element();
            row()
                .gap(space::S24)
                .child(state("Each run state, keyboard, renaming", look, runs))
                .child(state(
                    "A card's menu",
                    look,
                    side_frame(
                        "menu",
                        look,
                        menu_model,
                        Framing {
                            over: Some(over),
                            ..Framing::new(pills, SIDE_H)
                        },
                    ),
                ))
                .into_any_element()
        }
        _ => {
            let m = side_forty();
            reveal_current(&m, &side_lists("short", look).0, 560.);
            reveal_current(&m, &side_lists("short-mid", look).0, 560.);
            let (_, outline) = side_lists("short-mid", look);
            outline.set_offset(gpui::point(px(0.), px(-84.)));
            // The first group open, so the outline runs past both edges.
            let mut open = m.clone();
            open.outline[0].fold = Some((true, 8));
            for (i, t) in [
                "Metal command buffers",
                "Why text shaping is cached",
                "Damage regions",
                "Retina scale factors",
                "Glyph atlas sizes",
                "Questions for the interview",
                "Frame drops on open",
                "Scene graph versus immediate mode",
            ]
            .into_iter()
            .enumerate()
            {
                open.outline.insert(1 + i, inside(note(101 + i as u128, t)));
            }
            row()
                .gap(space::S24)
                .child(state(
                    "560 tall: each list keeps room",
                    look,
                    framed("short", m.clone(), 560.),
                ))
                .child(state(
                    "Scrolled: both edges fade",
                    look,
                    framed("short-mid", open, 560.),
                ))
                .into_any_element()
        }
    }
}

/// The sidebar at one frame of its motion.
#[derive(Clone, Copy)]
struct SideShot {
    pills: Pills,
    shown: f32,
    height: f32,
    strip: f32,
}

thread_local! {
    /// Where the light sidebar of a motion frame was drawn, to crop to it.
    static SIDE_SPOT: Cell<Option<Bounds<Pixels>>> = const { Cell::new(None) };
}

fn side_motion_frame(look: &Look, shot: Option<SideShot>) -> AnyElement {
    let shot = shot.unwrap_or(SideShot {
        pills: Pills::default(),
        shown: 1.,
        height: 260.,
        strip: 0.,
    });
    let mut m = side_day();
    m.apps.clear();
    let light = !look.is_dark();
    side_frame(
        "motion",
        look,
        m,
        Framing {
            shown: shot.shown,
            strip: shot.strip,
            ..Framing::new(shot.pills, shot.height)
        },
    )
    .child(
        canvas(
            move |b, _, _| {
                if light {
                    SIDE_SPOT.set(Some(b));
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .inset_0(),
    )
    .into_any_element()
}

/// The sidebar's motion plans: what changes at which frame.
enum SidePlan {
    /// Pointer (true) or keyboard choices of a workspace row, by index.
    Select(&'static [(usize, usize, bool)]),
    /// Hide (false) or show the sidebar at these frames.
    Pane(&'static [(usize, bool)]),
}

const SIDE_PLANS: [(&str, SidePlan); 4] = [
    (
        "sidebar-select",
        SidePlan::Select(&[(0, 0, true), (1, 3, true)]),
    ),
    (
        "sidebar-select-reversed",
        SidePlan::Select(&[(0, 0, true), (1, 4, true), (6, 1, true)]),
    ),
    (
        "sidebar-keyboard",
        SidePlan::Select(&[(0, 0, false), (2, 1, false), (4, 2, false), (6, 3, false)]),
    ),
    (
        "sidebar-hide-show",
        SidePlan::Pane(&[(0, false), (7, true)]),
    ),
];

/// Frame by frame at 60 a second, the same springs the app runs.
fn write_side_motion(
    handle: gpui::AnyWindowHandle,
    gallery: Entity<Gallery>,
    out: &std::path::Path,
    cx: &mut gpui::AsyncApp,
) -> Result<()> {
    let tick = Duration::from_micros(16_667);
    let start = std::time::Instant::now();
    for (n, (name, plan)) in SIDE_PLANS.iter().enumerate() {
        let dir = out.join(format!("motion-{name}"));
        std::fs::create_dir_all(&dir)?;
        let mut pill = Pill::default();
        let mut pane = zephium_ui::motion::Spring::new(1.);
        let mut frames = Vec::new();
        let last = match plan {
            SidePlan::Select(a) => a.iter().map(|a| a.0).max(),
            SidePlan::Pane(a) => a.iter().map(|a| a.0).max(),
        }
        .unwrap_or(0);
        for frame in 0..48 {
            let now = start + tick * (n * 100 + frame) as u32;
            match plan {
                SidePlan::Select(aims) => {
                    for &(at, row, pointer) in *aims {
                        if at == frame {
                            let key = RowKey::Workspace(row as u128 + 1);
                            pill.aim(Some(key), Some(row as f32 * 28.), pointer, false);
                        }
                    }
                }
                SidePlan::Pane(aims) => {
                    for &(at, show) in *aims {
                        if at == frame {
                            pane.set(if show { 1. } else { 0. }, false);
                        }
                    }
                }
            }
            let moving = pill.step(now) | pane.step(now);
            let pane_plan = matches!(plan, SidePlan::Pane(_));
            let shot = SideShot {
                pills: Pills {
                    workspace: pill.y().or(Some(0.)),
                    card: None,
                },
                shown: pane.value().clamp(0., 1.),
                height: if pane_plan { 340. } else { 260. },
                strip: if pane_plan { 200. } else { 0. },
            };
            handle.update(cx, |_, window, cx| {
                gallery.update(cx, |g, cx| {
                    g.only = Some(Section::SidebarMotion);
                    g.side_shot = Some(shot);
                    SIDE_SPOT.set(None);
                    cx.notify();
                });
                window.refresh();
            })?;
            let image = capture(handle, cx)?;
            let bounds = SIDE_SPOT
                .get()
                .ok_or_else(|| anyhow::anyhow!("sidebar motion not drawn"))?;
            let scale = image.width() as f32
                / f32::from(handle.update(cx, |_, w, _| w.viewport_size().width)?);
            let crop = |v: Pixels| (f32::from(v) * scale).round().max(0.) as u32;
            let (x, y) = (crop(bounds.origin.x), crop(bounds.origin.y));
            let w = crop(bounds.size.width).min(image.width().saturating_sub(x));
            let h = crop(bounds.size.height).min(image.height().saturating_sub(y));
            let mut part = image::imageops::crop_imm(&image, x, y, w, h).to_image();
            for px in part.pixels_mut() {
                px[3] = 255;
            }
            part.save(dir.join(format!("{frame:02}.png")))?;
            frames.push(part);
            if !moving && frame > last + 1 {
                break;
            }
        }
        let sheet = contact_sheet(&frames, 6);
        let file = out.join(format!(
            "{:02}-motion-{name}.png",
            Section::ALL.len() + PLANS.len() + n + 1
        ));
        sheet.save(&file)?;
        println!("{}", file.display());
    }
    handle.update(cx, |_, _, cx| {
        gallery.update(cx, |g, cx| {
            g.side_shot = None;
            cx.notify();
        })
    })?;
    Ok(())
}

fn lists(look: &Look) -> AnyElement {
    let group_a = InsetGroup::new()
        .title("Privacy")
        .footnote("Trackers are blocked on every site unless you allow one.")
        .row(
            ListRow::new("l1", "Block trackers")
                .leading(Tile::new(IconName::Lock))
                .trailing(Switch::new("l1-sw", "Block trackers", true).hide_label()),
        )
        .row(
            ListRow::new("l2", "Allowed sites")
                .detail("3 sites")
                .leading(Tile::new(IconName::Globe))
                .chevron(),
        )
        .row(
            ListRow::new("l3", "Clear history")
                .leading(Tile::new(IconName::Delete).tint(look.palette.status.danger))
                .selected(true),
        );
    let picks = div().w(px(320.)).flex().flex_col().gap(space::S4).children(
        [
            (Glyph::from(IconName::Search), "Flights to Lisbon"),
            (Glyph::from(IconName::Task), "Compare the three flights"),
            (Glyph::letter("Wikipedia"), "Lisbon - Wikipedia"),
        ]
        .into_iter()
        .map(|(glyph, title)| {
            div()
                .flex()
                .items_center()
                .gap(space::S8)
                .child(super::field::row_tile(glyph, look))
                .child(title)
        }),
    );
    row()
        .gap(space::S24)
        .child(state("Inset group", look, div().w(px(380.)).child(group_a)))
        .child(state("Field suggestion tiles", look, picks))
        .into_any_element()
}

fn picture(look: &Look, tone: f32) -> AnyElement {
    let p = look.palette;
    div()
        .size_full()
        .bg(p.control.fill)
        .p(space::S12)
        .flex()
        .flex_col()
        .gap(space::S6)
        .child(
            div()
                .h(px(10.))
                .w(px(120.))
                .rounded(px(3.))
                .bg(p.text.quaternary),
        )
        .child(
            div()
                .h(px(56.))
                .rounded(px(4.))
                .bg(p.text.primary.opacity(tone)),
        )
        .child(
            div()
                .h(px(6.))
                .w_full()
                .rounded(px(3.))
                .bg(p.text.quaternary),
        )
        .child(
            div()
                .h(px(6.))
                .w(px(140.))
                .rounded(px(3.))
                .bg(p.text.quaternary),
        )
        .into_any_element()
}

fn cards(look: &Look) -> AnyElement {
    let w = px(260.);
    let h = px(140.);
    row()
        .gap(space::S20)
        .child(state(
            "Page",
            look,
            Card::new("c1", CardKind::Page, "Lisbon - Wikipedia")
                .source(IconName::Globe, "wikipedia.org")
                .picture(picture(look, 0.08), h)
                .width(w),
        ))
        .child(state(
            "Selected",
            look,
            Card::new("c2", CardKind::Page, "Cheap flights to Lisbon in March")
                .source(IconName::Globe, "flights.example")
                .picture(picture(look, 0.12), h)
                .selected(true)
                .width(w),
        ))
        .child(state(
            "Lifted, agent working in it",
            look,
            Card::new("c3", CardKind::Page, "Hotel Avenida - Rooms")
                .source(IconName::Globe, "hotel.example")
                .picture(picture(look, 0.1), h)
                .state(AgentState::Working)
                .live(true)
                .lifted(true)
                .width(w),
        ))
        .child(state(
            "Note, no picture",
            look,
            Card::new(
                "c4",
                CardKind::Note,
                "Packing list for the trip, with the long title that wraps",
            )
            .source(IconName::Note, "Note")
            .summary("Passport, adapter, the blue jacket, the book Ana lent me.")
            .meta("2 min ago")
            .width(w),
        ))
        .child(state(
            "Waiting for you",
            look,
            Card::new("c5", CardKind::Task, "Book the hotel")
                .source(IconName::Task, "Agent")
                .summary("Asks which dates to book.")
                .state(AgentState::Waiting)
                .width(w),
        ))
        .child(state(
            "Failed",
            look,
            Card::new("c6", CardKind::Agent, "Find a restaurant")
                .source(IconName::Task, "Agent")
                .summary("The booking site did not answer.")
                .state(AgentState::Failed)
                .width(w),
        ))
        .into_any_element()
}

fn far_cards(look: &Look) -> AnyElement {
    row()
        .gap(space::S20)
        .child(state(
            "Far, with picture",
            look,
            Card::new("c7", CardKind::Page, "Lisbon - Wikipedia")
                .picture(picture(look, 0.08), px(150.))
                .size(CardSize::Far)
                .width(px(220.)),
        ))
        .child(state(
            "Far, no picture",
            look,
            Card::new("c8", CardKind::Note, "Packing list")
                .size(CardSize::Far)
                .width(px(220.)),
        ))
        .child(state(
            "Full",
            look,
            Card::new("c9", CardKind::Note, "Packing list")
                .source(IconName::Note, "Note")
                .size(CardSize::Full)
                .body(
                    div()
                        .text_step(text::READING)
                        .text_color(look.palette.text.secondary)
                        .child("Passport, adapter, the blue jacket, the book Ana lent me."),
                )
                .footer(Button::new("c9-open", "Open").size(ButtonSize::Small))
                .width(px(300.)),
        ))
        .child(state(
            "Group label",
            look,
            GroupLabel::new(IconName::Search, "Flights to Lisbon")
                .count(6)
                .state(AgentState::Working),
        ))
        .into_any_element()
}

fn runs(look: &Look) -> AnyElement {
    let lines = vec![
        ActivityLine::done("Opened flights.example").detail("2 s"),
        ActivityLine::done("Searched March 12 to 19"),
        ActivityLine::now("Comparing three flights"),
    ];
    let marks = row().gap(space::S20).children(AgentState::ALL.map(|s| {
        div()
            .flex()
            .items_center()
            .gap(space::S6)
            .child(StateMark::new(s))
            .child(
                div()
                    .text_step(text::CALLOUT)
                    .text_color(look.palette.text.secondary)
                    .child(s.word()),
            )
    }));
    let activities = div().grid().grid_cols(2).gap(space::S24).children(
        AgentState::ALL.into_iter().enumerate().map(|(i, s)| {
            let mut a = AgentActivity::new(
                ElementId::NamedInteger("run".into(), i as u64),
                "Compare the three flights to Lisbon and keep the cheapest",
                s,
            );
            if s == AgentState::Working {
                a = a
                    .lines(lines.clone())
                    .progress(0.6)
                    .action(Button::new("stop", "Stop").size(ButtonSize::Small));
            }
            if s == AgentState::Waiting {
                a = a.action(
                    Button::new("answer", "Answer")
                        .size(ButtonSize::Small)
                        .kind(ButtonKind::Primary),
                );
            }
            if s == AgentState::Failed {
                a = a.action(Button::new("again", "Try again").size(ButtonSize::Small));
            }
            div()
                .p(space::S12)
                .rounded(radius::PANEL)
                .border_1()
                .border_color(look.palette.separator)
                .child(a)
        }),
    );
    column()
        .child(group("States", look, marks))
        .child(group("Runs", look, activities))
        .child(group(
            "Steps",
            look,
            div().w(px(360.)).child(activity_lines(lines, look.palette)),
        ))
        .into_any_element()
}

/// One frame of the field opening or closing, for the motion pictures.
#[derive(Clone, Copy)]
struct Shot {
    motion: ui::Motion,
    frame: usize,
    ms: f32,
    reduce: bool,
}

/// The field as the app draws it at `width`, opened to show `parts`.
fn field_at(
    width: f32,
    bar: AnyElement,
    parts: Vec<(AnyElement, f32)>,
    raise: ui::Raise,
) -> AnyElement {
    let tall: f32 = parts.iter().map(|p| p.1).sum();
    let mut motion = ui::Motion::default();
    motion.aim(ui::open_height(tall), true);
    stage(
        width,
        ui::Field::new(width, bar)
            .motion(&motion)
            .raise(raise)
            .panel(parts.into_iter().map(|p| p.0)),
    )
}

/// A piece of canvas under the window's top edge, where the field hangs.
fn stage(width: f32, field: impl IntoElement) -> AnyElement {
    Stage {
        width,
        field: field.into_any_element(),
    }
    .into_any_element()
}

#[derive(IntoElement)]
struct Stage {
    width: f32,
    field: AnyElement,
}

impl gpui::RenderOnce for Stage {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = cx.look().palette;
        div()
            .w(px(self.width + measure::SHOULDER * 2.))
            .flex()
            .justify_center()
            .pb(space::S24)
            .overflow_hidden()
            .bg(p.surface.canvas)
            .border_t_1()
            .border_color(p.separator)
            .rounded_b(radius::PANEL)
            .child(self.field)
    }
}

fn typed_bar(input: &Entity<InputState>, focused: bool) -> AnyElement {
    ui::input_bar(ui::field_input(input), focused, None)
}

/// What "lisbon" brings up: searching first, the agent a key away, and the
/// cards and workspace it matches.
fn lisbon_rows(highlight: usize, agent: bool, count: usize) -> (AnyElement, f32) {
    let search = FieldRow::new(IconName::Search, "lisbon")
        .kind("Search")
        .verb("Search");
    let mut ask = FieldRow::new(IconName::Task, "lisbon")
        .kind("Agent")
        .verb("Ask the agent");
    if !agent {
        ask = ask.key("⌘↩");
    }
    let mut rows = vec![search, ask];
    if agent {
        rows.swap(0, 1);
    }
    rows.extend([
        FieldRow::new(IconName::Globe, "Flights to Lisbon in March")
            .matching("lisbon")
            .kind("Card")
            .verb("Show"),
        FieldRow::new(IconName::Canvas, "Lisbon trip")
            .matching("lisbon")
            .kind("Workspace")
            .verb("Switch"),
        FieldRow::new(IconName::Note, "lisbon")
            .kind("Note")
            .verb("Write a note"),
    ]);
    rows.truncate(count);
    let n = rows.len();
    (ui::rows(rows, highlight, None), ui::rows_height(n))
}

fn switch(agent: bool) -> Vec<(AnyElement, f32)> {
    let mut parts = vec![(ui::switch_row(agent, None), measure::SWITCH)];
    if !agent {
        let modes = [
            "Everything",
            "Shopping",
            "Companies",
            "People",
            "Finance",
            "Research",
            "Pictures",
        ]
        .iter()
        .enumerate()
        .map(|(i, m)| (SharedString::from(*m), i == 0))
        .collect();
        parts.push((ui::modes_row(modes, None), measure::MODES));
    }
    parts
}

fn reading() -> Vec<(Glyph, SharedString)> {
    ["flights.example", "fares.example", "airline.example"]
        .into_iter()
        .map(|h| (Glyph::Icon(IconName::Globe), SharedString::from(h)))
        .collect()
}

fn small(id: &'static str, label: &'static str) -> Button {
    Button::new(id, label)
        .kind(ButtonKind::Secondary)
        .size(ButtonSize::Regular)
}

fn close(id: &'static str, name: &'static str) -> AnyElement {
    Button::icon(id, IconName::Cancel, name)
        .size(ButtonSize::Regular)
        .into_any_element()
}

fn stop() -> AnyElement {
    Button::icon("stop-quick", IconName::Stop, "Stop")
        .size(ButtonSize::Regular)
        .into_any_element()
}

fn line(state: AgentState, step: &str, pages: bool) -> ui::RunLine {
    ui::RunLine {
        state,
        step: SharedString::from(step.to_string()),
        pages: if pages { reading() } else { Vec::new() },
    }
}

const ASKED: &str = "Compare the three cheapest flights to Lisbon in March";

/// Every state of the field, at the app's own widths: a wide window, and one
/// 900 points wide.
fn fields(look: &Look, inputs: &Inputs, shot: Option<Shot>, part: u8, cx: &App) -> AnyElement {
    let room = super::field::room(false, super::Chrome::Mac);
    let wide = ui::width(1440. - super::SIDEBAR, room);
    let narrow = ui::width(900. - super::SIDEBAR, room);
    if let Some(shot) = shot {
        return motion_stage(look, inputs, shot, wide);
    }
    let toggle = |open: bool| Some((open, ui::handler(|_, _| {})));
    let run = |w: f32, l: ui::RunLine, open: Option<bool>, actions: Vec<AnyElement>| {
        ui::run_bar(l, w, open.and_then(toggle), actions)
    };
    let rest = |w: f32| {
        let bar = ui::input_bar(
            ui::field_input(&inputs.field),
            false,
            Some(Keys("⌘L".into()).into_any_element()),
        );
        field_at(w, bar, vec![], ui::Raise::Rest)
    };
    let many = |w: f32, agent: bool| {
        let mut parts = switch(agent);
        parts.push(lisbon_rows(0, agent, 5));
        field_at(w, typed_bar(&inputs.typed, true), parts, ui::Raise::Lifted)
    };
    let working = |w: f32| {
        field_at(
            w,
            run(
                w,
                line(AgentState::Working, "Reading the fare rules", true),
                Some(false),
                vec![stop()],
            ),
            vec![],
            ui::Raise::Rest,
        )
    };

    let at_rest = column()
        .child(state("At rest on the canvas", look, rest(wide)))
        .child(state(
            "At rest over a page",
            look,
            field_at(
                wide,
                ui::address_bar(
                    Glyph::Icon(IconName::Globe),
                    "en.wikipedia.org".into(),
                    "/wiki/Lisbon_Portela_Airport_and_its_terminals_since_1942".into(),
                ),
                vec![],
                ui::Raise::Quiet,
            ),
        ))
        .child(state(
            "Focused, nothing typed",
            look,
            field_at(
                wide,
                typed_bar(&inputs.field, true),
                vec![],
                ui::Raise::Lifted,
            ),
        ));

    let editing = state(
        "Editing a page’s address: one suggestion",
        look,
        field_at(
            wide,
            typed_bar(&inputs.address, true),
            vec![(
                ui::rows(
                    vec![FieldRow::new(IconName::Globe, "lisbon.example/flights")
                        .address()
                        .kind("Site")
                        .verb("Open")],
                    0,
                    None,
                ),
                ui::rows_height(1),
            )],
            ui::Raise::Lifted,
        ),
    );
    let typing = column()
        .child(state(
            "Many suggestions, searching",
            look,
            many(wide, false),
        ))
        .child(state(
            "Switched to the agent with Tab",
            look,
            many(wide, true),
        ));
    let more = column()
        .child(state(
            "A card chosen with the arrow keys",
            look,
            field_at(
                wide,
                typed_bar(&inputs.typed, true),
                vec![lisbon_rows(2, false, 5)],
                ui::Raise::Lifted,
            ),
        ))
        .child(state(
            "Long words and addresses",
            look,
            field_at(
                wide,
                typed_bar(&inputs.sentence, true),
                vec![
                    (ui::switch_row(false, None), measure::SWITCH),
                    (
                        ui::rows(
                            vec![
                                FieldRow::new(
                                    IconName::Search,
                                    "Compare the three cheapest flights to Lisbon in the second week of March and keep the one with the shortest layover",
                                )
                                .kind("Search")
                                .verb("Search"),
                                FieldRow::new(
                                    IconName::Globe,
                                    "fares.example/search/outbound/LHR-LIS/2027-03-08/return/LIS-LHR/2027-03-15/cabin/economy",
                                )
                                .address()
                                .matching("fares")
                                .kind("Site")
                                .verb("Open"),
                                FieldRow::new(
                                    IconName::Globe,
                                    "Cheap flights to Lisbon from London, Paris and Berlin in March: every fare compared",
                                )
                                .matching("Lisbon")
                                .kind("Card")
                                .verb("Show"),
                            ],
                            0,
                            None,
                        ),
                        ui::rows_height(3),
                    ),
                ],
                ui::Raise::Lifted,
            ),
        ))
        .child(state(
            "Offline",
            look,
            field_at(
                wide,
                typed_bar(&inputs.typed, true),
                vec![
                    (
                        ui::note_row(
                            IconName::WifiOff,
                            "The last search couldn’t connect. Check your connection.",
                        ),
                        measure::NOTE,
                    ),
                    lisbon_rows(0, false, 2),
                ],
                ui::Raise::Lifted,
            ),
        ));

    let steer = ui::steer_line(
        gpui_component::input::Input::new(&inputs.steer)
            .appearance(false)
            .px_0()
            .py_0()
            .text_size(text::BODY.size)
            .aria_label("Steer now"),
        Button::icon("say", IconName::Forward, "Send to the run")
            .size(ButtonSize::Regular)
            .into_any_element(),
    );
    let (panel, panel_h) = ui::run_panel(
        RunDetail {
            asked: ASKED.into(),
            detail: None,
        },
        wide,
        Some(steer),
        vec![Button::new("stop-run", "Stop")
            .leading(IconName::Stop)
            .kind(ButtonKind::Secondary)
            .size(ButtonSize::Regular)
            .into_any_element()],
        cx,
    );
    let runs = column()
        .child(state(
            "Starting",
            look,
            field_at(
                wide,
                run(
                    wide,
                    line(AgentState::Starting, ASKED, false),
                    Some(false),
                    vec![stop()],
                ),
                vec![],
                ui::Raise::Rest,
            ),
        ))
        .child(state(
            "Working: the pages it reads, newest first",
            look,
            working(wide),
        ))
        .child(state(
            "Working, opened: steer it or stop it",
            look,
            field_at(
                wide,
                run(
                    wide,
                    line(AgentState::Working, "Reading the fare rules", true),
                    Some(true),
                    vec![],
                ),
                vec![(panel, panel_h)],
                ui::Raise::Lifted,
            ),
        ))
        .child(state(
            "Waiting for you: a page asks something",
            look,
            field_at(
                wide,
                run(
                    wide,
                    line(
                        AgentState::Waiting,
                        "airline.example asks you something",
                        false,
                    ),
                    None,
                    vec![small("show", "Show").into_any_element()],
                ),
                vec![],
                ui::Raise::Rest,
            ),
        ))
        .child(state(
            "Stopping: the same frame Stop is pressed",
            look,
            field_at(
                wide,
                run(
                    wide,
                    line(AgentState::Stopping, "Finishing the current step", true),
                    Some(false),
                    vec![],
                ),
                vec![],
                ui::Raise::Rest,
            ),
        ));
    let ended = column()
        .child(state(
            "Stopped: what it finished and kept",
            look,
            field_at(
                wide,
                run(
                    wide,
                    line(
                        AgentState::Stopped,
                        "Read 4 pages; 2 parts of the answer are kept",
                        false,
                    ),
                    Some(false),
                    vec![
                        small("continue", "Continue").into_any_element(),
                        close("dismiss", "Close"),
                    ],
                ),
                vec![],
                ui::Raise::Rest,
            ),
        ))
        .child(state(
            "Failed: what happened, and Try again",
            look,
            field_at(
                wide,
                run(
                    wide,
                    line(
                        AgentState::Failed,
                        "Can’t reach the answer service. Check your connection.",
                        false,
                    ),
                    Some(false),
                    vec![
                        small("again", "Try again").into_any_element(),
                        close("leave", "Leave it"),
                    ],
                ),
                vec![],
                ui::Raise::Rest,
            ),
        ))
        .child(state(
            "Done: names what it made; Return opens it",
            look,
            field_at(
                wide,
                run(
                    wide,
                    line(AgentState::Done, "An answer from 6 pages", false),
                    Some(false),
                    vec![
                        small("open", "Open").into_any_element(),
                        close("dismiss-done", "Close"),
                    ],
                ),
                vec![],
                ui::Raise::Rest,
            ),
        ))
        .child(state(
            "Keyboard focus on Continue",
            look,
            field_at(
                wide,
                run(
                    wide,
                    line(
                        AgentState::Stopped,
                        "Read 4 pages; nothing written yet",
                        false,
                    ),
                    Some(false),
                    vec![
                        small("continue-focus", "Continue")
                            .focused(true)
                            .into_any_element(),
                        close("dismiss-focus", "Close"),
                    ],
                ),
                vec![],
                ui::Raise::Rest,
            ),
        ));

    let narrow_row = column()
        .child(state("900-point window: at rest", look, rest(narrow)))
        .child(state("900-point window: typing", look, many(narrow, false)))
        .child(state("900-point window: working", look, working(narrow)));

    match part {
        0 => group(&format!("{wide} points wide"), look, at_rest.child(editing)),
        1 => group("Typing", look, typing),
        2 => group("Choosing and edge cases", look, more),
        3 => group("Working", look, runs),
        4 => group("Ended", look, ended),
        _ => group(&format!("{narrow} points wide"), look, narrow_row),
    }
    .into_any_element()
}

/// One frame of the field opening or closing over its suggestions, with
/// where it is in time.
fn motion_stage(look: &Look, inputs: &Inputs, shot: Shot, width: f32) -> AnyElement {
    let mut parts = switch(false);
    parts.push(lisbon_rows(0, false, 5));
    let field = stage(
        width,
        ui::Field::new(width, typed_bar(&inputs.typed, true))
            .motion(&shot.motion)
            .raise(ui::Raise::Lifted)
            .panel(parts.into_iter().map(|p| p.0)),
    );
    div()
        .flex()
        .flex_col()
        .gap(space::S8)
        .h(px(420.))
        .child(
            div()
                .text_step(text::SUBHEAD)
                .text_color(look.palette.text.secondary)
                .child(format!(
                    "Frame {:02} · {:.0} ms · {:.0} points{}",
                    shot.frame,
                    shot.ms,
                    shot.motion.height(),
                    if shot.reduce {
                        " · reduced motion"
                    } else {
                        ""
                    }
                )),
        )
        .child(field)
        .into_any_element()
}
