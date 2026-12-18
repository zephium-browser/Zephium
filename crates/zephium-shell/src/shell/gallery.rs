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
    ParentElement, Pixels, Render, StatefulInteractiveElement, Styled, TitlebarOptions, Window,
    WindowBounds, WindowOptions,
};
use gpui_component::input::InputState;
use zephium_ui::activity::{
    activity_lines, ActivityLine, AgentActivity, AgentState, Notice, NoticeTone, Spinner, StateMark,
};
use zephium_ui::card::{Card, CardKind, CardSize, GroupLabel};
use zephium_ui::controls::{Check, Progress, Segment, Segmented, Slider, Switch};
use zephium_ui::field::{
    Field, FieldMode, FieldPlacement, FieldRow, FieldRun, FieldSection, TextInput,
};
use zephium_ui::list::{InsetGroup, ListRow, Tile};
use zephium_ui::look::{radius, space, text, with_look, ActiveLook, Look, TextStep};
use zephium_ui::overlay::{Dialog, DialogAction, Menu, MenuItem, Popover, Tooltip};
use zephium_ui::sidebar::{app_tile, row_count, section_title, Mark, SideRow};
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
    Sidebar,
    Lists,
    Cards,
    FarCards,
    Runs,
    Field,
}

impl Section {
    const ALL: [Section; 14] = [
        Section::Type,
        Section::Colour,
        Section::Buttons,
        Section::Controls,
        Section::Inputs,
        Section::Menus,
        Section::Sheets,
        Section::Notices,
        Section::Sidebar,
        Section::Lists,
        Section::Cards,
        Section::FarCards,
        Section::Runs,
        Section::Field,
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
            Section::Sidebar => "Sidebar",
            Section::Lists => "Lists",
            Section::Cards => "Cards",
            Section::FarCards => "Cards far away and up close",
            Section::Runs => "Runs",
            Section::Field => "Field",
        }
    }

    fn has_text_fields(self) -> bool {
        matches!(self, Section::Inputs | Section::Field)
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
            Section::Sidebar => "sidebar",
            Section::Lists => "lists",
            Section::Cards => "cards",
            Section::FarCards => "cards-far",
            Section::Runs => "runs",
            Section::Field => "field",
        }
    }
}

/// Each appearance needs its own inputs: the kit keeps state per entity.
struct Inputs {
    empty: Entity<InputState>,
    filled: Entity<InputState>,
    long: Entity<InputState>,
    invalid: Entity<InputState>,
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
        }
    }
}

pub struct Gallery {
    light: Look,
    dark: Look,
    inputs: [Inputs; 2],
    /// One section alone, for writing pictures; every section otherwise.
    only: Option<Section>,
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
    Ok(())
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
    fn section(&self, section: Section, cx: &mut Context<Self>) -> AnyElement {
        let mut half = |look: Look, inputs: &Inputs| {
            let content = build(section, &look, inputs, cx);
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

fn build(section: Section, look: &Look, inputs: &Inputs, cx: &mut App) -> AnyElement {
    match section {
        Section::Type => type_ramp(look),
        Section::Colour => colours(look),
        Section::Buttons => buttons(look),
        Section::Controls => controls(look),
        Section::Inputs => text_fields(look, inputs),
        Section::Menus => menus(look),
        Section::Sheets => sheets(look),
        Section::Notices => notices(look),
        Section::Sidebar => sidebar(look),
        Section::Lists => lists(look),
        Section::Cards => cards(look),
        Section::FarCards => far_cards(look),
        Section::Runs => runs(look),
        Section::Field => fields(look, inputs, cx),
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

/// One labelled state beside its example.
fn state(label: &str, look: &Look, el: impl IntoElement) -> gpui::Div {
    div()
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

fn sidebar(look: &Look) -> AnyElement {
    let p = look.palette;
    let rows = div()
        .w(px(240.))
        .p(px(6.))
        .rounded(radius::PANEL)
        .bg(p.surface.chrome)
        .flex()
        .flex_col()
        .child(section_title("Workspaces", &p))
        .child(
            SideRow::new("r1", "Trip to Lisbon")
                .glyph(IconName::Cards)
                .mark(Mark::Selected)
                .build(look),
        )
        .child(
            SideRow::new("r2", "Kitchen renovation")
                .glyph(IconName::Cards)
                .mark(Mark::Here)
                .build(look)
                .child(row_count(12, &p)),
        )
        .child(
            SideRow::new("r3", "Reading list")
                .glyph(Glyph::letter("Reading"))
                .build(look)
                .child(super::side::badge(3, look)),
        )
        .child(
            SideRow::new("r4", "A workspace whose name is too long for the row")
                .glyph(IconName::Cards)
                .build(look),
        )
        .child(SideRow::new("r5", "Research").fold(true).build(look))
        .child(
            SideRow::new("r6", "Compare the flights")
                .glyph(IconName::Task)
                .indent(px(16.))
                .build(look)
                .child(StateMark::new(AgentState::Working)),
        )
        .child(
            SideRow::new("r7", "Book the hotel")
                .glyph(IconName::Task)
                .indent(px(16.))
                .build(look)
                .child(StateMark::new(AgentState::Waiting)),
        )
        .child(
            SideRow::new("r8", "Find a restaurant")
                .glyph(IconName::Task)
                .indent(px(16.))
                .build(look)
                .child(StateMark::new(AgentState::Failed)),
        )
        .child(SideRow::new("r9", "Archive").fold(false).build(look));
    let apps = div()
        .flex()
        .gap(space::S6)
        .child(app_tile("a1", "Mail".into(), IconName::Mail.into(), look))
        .child(app_tile(
            "a2",
            "Calendar".into(),
            IconName::Calendar.into(),
            look,
        ))
        .child(app_tile("a3", "Figma".into(), IconName::Figma.into(), look))
        .child(app_tile("a4", "Notes".into(), Glyph::letter("Notes"), look));
    row()
        .gap(space::S24)
        .child(state(
            "Rows: selected, here, count, badge, long, folds, runs",
            look,
            rows,
        ))
        .child(
            column()
                .child(state("Apps", look, apps))
                .child(state(
                    "Shell heading",
                    look,
                    super::side::section_label("Today", look),
                ))
                .child(state(
                    "Space switcher",
                    look,
                    zephium_ui::sidebar::space_title("space", "Personal".into(), look),
                )),
        )
        .into_any_element()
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
    let field_marks = row()
        .items_center()
        .child(state(
            "Field: working",
            look,
            super::field::working_mark(false),
        ))
        .child(state(
            "Field: waiting",
            look,
            super::field::working_mark(true),
        ));
    column()
        .child(group("States", look, marks))
        .child(field_marks)
        .child(group("Runs", look, activities))
        .child(group(
            "Steps",
            look,
            div().w(px(360.)).child(activity_lines(lines, look.palette)),
        ))
        .into_any_element()
}

fn fields(look: &Look, inputs: &Inputs, _cx: &mut App) -> AnyElement {
    let results = vec![
        FieldSection {
            title: "Suggestions".into(),
            rows: vec![
                FieldRow::new(IconName::Search, "flights to lisbon")
                    .matched(7)
                    .hint("Search")
                    .highlighted(),
                FieldRow::new(IconName::Task, "flights to lisbon")
                    .matched(7)
                    .detail("Agent"),
                FieldRow::new(IconName::Globe, "flights.example")
                    .matched(0)
                    .detail("Open the site"),
            ],
        },
        FieldSection {
            title: "Open cards".into(),
            rows: vec![FieldRow::new(IconName::Cards, "Flights to Lisbon in March").matched(7)],
        },
    ];
    let run = FieldRun {
        agent: "Agent".into(),
        task: "Compare the three flights to Lisbon".into(),
        state: AgentState::Working,
        lines: vec![
            ActivityLine::done("Opened flights.example"),
            ActivityLine::now("Comparing three flights"),
        ],
        progress: Some(0.5),
    };
    let w = px(560.);
    column()
        .child(state(
            "At rest",
            look,
            Field::new("f1", FieldPlacement::Center, FieldMode::Search)
                .placeholder("Search, open a site or ask the agent")
                .width(w),
        ))
        .child(state(
            "Typing, with suggestions",
            look,
            Field::new("f2", FieldPlacement::Center, FieldMode::Search)
                .input(zephium_ui::field::field_input(
                    &inputs.filled,
                    FieldPlacement::Center,
                ))
                .sections(results)
                .focused(true)
                .width(w),
        ))
        .child(state(
            "Agent working",
            look,
            Field::new("f3", FieldPlacement::Bottom, FieldMode::Agent)
                .placeholder("Tell the agent what to do")
                .run(run)
                .width(w),
        ))
        .into_any_element()
}
