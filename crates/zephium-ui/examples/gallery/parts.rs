use gpui::*;
use zephium_ui::activity::{ActivityLine, AgentActivity, AgentState, Notice, NoticeTone, StateDot};
use zephium_ui::controls::{Check, Progress, Segment, Segmented, Slider, Switch};
use zephium_ui::field::TextInput;
use zephium_ui::list::{InsetGroup, ListRow, Tile};
use zephium_ui::look::{radius, space, text, Elevation};
use zephium_ui::overlay::{Dialog, DialogAction, Menu, MenuItem, Popover, Tooltip};
use zephium_ui::style::TextStyled;
use zephium_ui::{ActiveLook, Button, ButtonKind, ButtonSize, IconName, Keys};

use crate::Inputs;

pub fn heading(title: &'static str, cx: &App) -> Div {
    let p = cx.look().palette;
    div()
        .text_step(text::SMALL)
        .medium()
        .text_color(p.ink_faint)
        .child(title)
}

fn block(title: &'static str, cx: &App) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(space::S5)
        .child(heading(title, cx))
}

fn row() -> Div {
    div().flex().items_center().gap(space::S5).flex_wrap()
}

pub fn language(cx: &App) -> impl IntoElement {
    let look = cx.look();
    let p = look.palette;
    let swatch = |name: &'static str, color: Hsla, on: Hsla| {
        div()
            .flex()
            .flex_col()
            .gap(space::S3)
            .w(px(128.))
            .child(
                div()
                    .h(px(64.))
                    .rounded(radius::LG)
                    .bg(color)
                    .border_1()
                    .border_color(p.line)
                    .p(space::S4)
                    .text_step(text::SMALL)
                    .text_color(on)
                    .child("Aa"),
            )
            .child(
                div()
                    .text_step(text::SMALL)
                    .text_color(p.ink_soft)
                    .child(name),
            )
    };
    let type_row = |name: &'static str,
                    step: zephium_ui::look::TextStep,
                    weight: FontWeight,
                    sample: &'static str| {
        div()
            .flex()
            .items_baseline()
            .gap(space::S8)
            .child(
                div()
                    .w(px(120.))
                    .flex_none()
                    .text_step(text::SMALL)
                    .text_color(p.ink_faint)
                    .child(format!("{name} · {}", f32::from(step.size))),
            )
            .child(
                div()
                    .text_step(step)
                    .font_weight(weight)
                    .text_color(p.ink)
                    .child(sample),
            )
    };
    let depth = |name: &'static str, e: Elevation| {
        div()
            .flex()
            .flex_col()
            .gap(space::S4)
            .child(
                div()
                    .w(px(148.))
                    .h(px(96.))
                    .rounded(radius::LG)
                    .bg(if e == Elevation::Flat {
                        p.ground
                    } else {
                        p.surface
                    })
                    .border_1()
                    .border_color(p.line)
                    .shadow(look.depth(e)),
            )
            .child(
                div()
                    .text_step(text::SMALL)
                    .text_color(p.ink_soft)
                    .child(name),
            )
    };
    let radius_box = |r: Pixels, inner: Pixels, name: &'static str| {
        div()
            .flex()
            .flex_col()
            .gap(space::S4)
            .child(
                div()
                    .size(px(88.))
                    .rounded(r)
                    .bg(p.surface)
                    .border_1()
                    .border_color(p.line)
                    .p(px(8.))
                    .child(
                        div()
                            .size_full()
                            .rounded(inner)
                            .bg(p.sunken)
                            .border_1()
                            .border_color(p.line),
                    ),
            )
            .child(
                div()
                    .text_step(text::SMALL)
                    .text_color(p.ink_soft)
                    .child(name),
            )
    };

    div()
        .size_full()
        .p(px(56.))
        .flex()
        .flex_col()
        .gap(px(44.))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(space::S3)
                .child(div().text_step(text::DISPLAY).semibold().child("Paper, ink and one living colour"))
                .child(
                    div().max_w(px(640.)).text_step(text::BODY).text_color(p.ink_soft).child(
                        "Warm neutral surfaces carry the work. Ink is the strongest mark. Blue appears only where something is alive or chosen: an agent at work, focus, a switch that is on.",
                    ),
                ),
        )
        .child(
            block("Surfaces, from the recessed chrome up to the floating panels", cx).child(
                row()
                    .child(swatch("Chrome", p.chrome, p.ink))
                    .child(swatch("Ground", p.ground, p.ink))
                    .child(swatch("Sunken", p.sunken, p.ink))
                    .child(swatch("Surface", p.surface, p.ink))
                    .child(swatch("Raised", p.raised, p.ink))
                    .child(swatch("Solid", p.solid, p.on_solid)),
            ),
        )
        .child(
            block("Ink and meaning", cx).child(
                row()
                    .child(swatch("Ink", p.ink, p.surface))
                    .child(swatch("Soft ink", p.ink_soft, p.surface))
                    .child(swatch("Faint ink", p.ink_faint, p.surface))
                    .child(swatch("Alive", p.accent, gpui::white()))
                    .child(swatch("Done", p.positive, gpui::white()))
                    .child(swatch("Needs you", p.warning, gpui::white()))
                    .child(swatch("Cannot undo", p.danger, gpui::white())),
            ),
        )
        .child(
            div()
                .flex()
                .gap(px(72.))
                .child(
                    block("Type: the system interface font, seven sizes, three weights", cx).child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(space::S5)
                            .child(type_row("Display", text::DISPLAY, FontWeight::SEMIBOLD, "The video about GPUI"))
                            .child(type_row("Title", text::TITLE, FontWeight::SEMIBOLD, "GPUI compared with Tauri"))
                            .child(type_row("Lead", text::LEAD, FontWeight::MEDIUM, "Intro animation, version 3"))
                            .child(type_row("Body", text::BODY, FontWeight::NORMAL, "A canvas application needs its own renderer."))
                            .child(type_row("Interface", text::UI, FontWeight::NORMAL, "Open in workspace"))
                            .child(type_row("Small", text::SMALL, FontWeight::NORMAL, "gpui.rs · 2 minutes ago"))
                            .child(type_row("Micro", text::MICRO, FontWeight::MEDIUM, "NEEDS YOU · 3")),
                    ),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(44.))
                        .child(
                            block("Depth from tone, line and light", cx).child(
                                row()
                                    .gap(space::S8)
                                    .child(depth("Flat", Elevation::Flat))
                                    .child(depth("Resting card", Elevation::Rest))
                                    .child(depth("Lifted", Elevation::Lifted))
                                    .child(depth("Floating", Elevation::Float)),
                            ),
                        )
                        .child(
                            block("Concentric radii: outer = inner + inset", cx).child(
                                row()
                                    .gap(space::S8)
                                    .child(radius_box(px(14.), px(6.), "14 · 6"))
                                    .child(radius_box(px(20.), px(12.), "20 · 12"))
                                    .child(radius_box(px(28.), px(20.), "28 · 20"))
                                    .child(radius_box(px(44.), px(36.), "44 · 36")),
                            ),
                        ),
                ),
        )
}

pub fn parts(inputs: &Inputs, cx: &App) -> impl IntoElement {
    let look = cx.look();
    let p = look.palette;
    let col = || div().flex().flex_col().gap(px(40.)).flex_1().min_w_0();

    let buttons = block("Buttons", cx)
        .child(
            row()
                .child(Button::new("b1", "Keep three").kind(ButtonKind::Primary))
                .child(Button::new("b2", "Compare").leading(IconName::Table))
                .child(
                    Button::new("b3", "Ask Codex")
                        .kind(ButtonKind::Agent)
                        .leading(IconName::Sparkles),
                )
                .child(Button::new("b4", "Later").kind(ButtonKind::Ghost)),
        )
        .child(
            row()
                .child(Button::new("b5", "Focused").focused(true))
                .child(
                    Button::new("b6", "Selected")
                        .kind(ButtonKind::Ghost)
                        .selected(true),
                )
                .child(Button::new("b7", "Unavailable").disabled(true))
                .child(Button::new("b8", "Delete workspace").kind(ButtonKind::Danger)),
        )
        .child(
            row()
                .child(Button::new("b9", "Small").size(ButtonSize::Small))
                .child(
                    Button::new("b10", "Large")
                        .size(ButtonSize::Large)
                        .kind(ButtonKind::Primary),
                )
                .child(Button::icon("b11", IconName::Share, "Share").kind(ButtonKind::Secondary))
                .child(Button::icon("b12", IconName::More, "More"))
                .child(
                    Button::new("b13", "New note")
                        .leading(IconName::Note)
                        .shortcut("⌘N"),
                ),
        );

    let inputs_block = block("Inputs", cx)
        .child(TextInput::new(&inputs.plain, "Workspace name").width(px(320.)))
        .child(
            TextInput::new(&inputs.filled, "Workspace name")
                .focused(true)
                .width(px(320.)),
        )
        .child(
            TextInput::new(&inputs.invalid, "Folder name")
                .icon(IconName::Folder)
                .invalid("A name cannot contain “/”.")
                .width(px(320.)),
        );

    let toggles = block("Switches, checks, sliders, segments", cx)
        .child(
            row()
                .gap(space::S8)
                .child(Switch::new("s1", "Keep agents running overnight", true))
                .child(Switch::new("s2", "Focus", false).focused(true).hide_label()),
        )
        .child(
            row()
                .gap(space::S8)
                .child(Check::new("c1", "Use as context", true))
                .child(Check::new("c2", "Include comments", false)),
        )
        .child(
            row()
                .child(Slider::new("sl1", "Budget", 0.62).width(px(240.)))
                .child(
                    Slider::new("sl2", "Zoom", 0.25)
                        .width(px(120.))
                        .focused(true),
                ),
        )
        .child(
            row()
                .child(Segmented::new(
                    "seg1",
                    "View",
                    vec![
                        Segment::new("Canvas"),
                        Segment::new("Outline"),
                        Segment::new("Timeline"),
                    ],
                    0,
                ))
                .child(
                    Segmented::new(
                        "seg2",
                        "Mode",
                        vec![
                            Segment::new("Search").icon(IconName::Search),
                            Segment::new("Agent").icon(IconName::Sparkles),
                        ],
                        1,
                    )
                    .compact(),
                ),
        );

    let progress = block("Progress and agent activity", cx)
        .child(Progress::new("Download", Some(0.42)).width(px(320.)))
        .child(
            Progress::new("Rendering", Some(0.7))
                .alive()
                .width(px(320.)),
        )
        .child(
            div()
                .w(px(360.))
                .p(space::S6)
                .rounded(radius::LG)
                .bg(p.surface)
                .border_1()
                .border_color(p.line)
                .shadow(look.depth(Elevation::Rest))
                .child(
                    AgentActivity::new(
                        "act",
                        "Codex",
                        "Intro animation for the GPUI video",
                        AgentState::Working,
                    )
                    .progress(0.64)
                    .lines(vec![
                        ActivityLine::done("Read the script note").detail("2 min"),
                        ActivityLine::done("Rendered version 2").detail("40 s"),
                        ActivityLine::now("Rendering version 3, slower title"),
                    ])
                    .action(
                        Button::icon("act-stop", IconName::Stop, "Stop").size(ButtonSize::Small),
                    ),
                ),
        )
        .child(
            row()
                .gap(space::S7)
                .child(state_pill(AgentState::Working, cx))
                .child(state_pill(AgentState::NeedsYou, cx))
                .child(state_pill(AgentState::Done, cx))
                .child(state_pill(AgentState::Failed, cx)),
        );

    let menu = Menu::new(
        "menu",
        "Card",
        vec![
            MenuItem::action("Open")
                .icon(IconName::Maximize)
                .shortcut("↵"),
            MenuItem::action("Open beside")
                .icon(IconName::Split)
                .shortcut("⌥↵")
                .highlighted(),
            MenuItem::action("Give to an agent").icon(IconName::Sparkles),
            MenuItem::Separator,
            MenuItem::header("Show as"),
            MenuItem::action("Full").checked(true),
            MenuItem::action("Simplified").checked(false),
            MenuItem::Separator,
            MenuItem::action("Remove from canvas")
                .icon(IconName::Delete)
                .danger()
                .shortcut("⌫"),
        ],
    );

    let popover = Popover::new("pop")
        .title("Watch this search")
        .width(px(300.))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(space::S5)
                .child(
                    div()
                        .text_step(text::UI)
                        .text_color(p.ink_soft)
                        .child("Zephium tells you only when something new matters."),
                )
                .child(
                    Segmented::new(
                        "pop-seg",
                        "How often",
                        vec![
                            Segment::new("Hourly"),
                            Segment::new("Daily"),
                            Segment::new("Weekly"),
                        ],
                        1,
                    )
                    .compact(),
                )
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .gap(space::S3)
                        .child(
                            Button::new("pop-c", "Cancel")
                                .kind(ButtonKind::Ghost)
                                .size(ButtonSize::Small),
                        )
                        .child(
                            Button::new("pop-ok", "Watch")
                                .kind(ButtonKind::Primary)
                                .size(ButtonSize::Small),
                        ),
                ),
        );

    let overlays = block("Menus, popovers, tooltips", cx)
        .child(
            div().flex().gap(space::S7).items_start().child(menu).child(
                div()
                    .flex()
                    .flex_col()
                    .gap(space::S4)
                    .child(Tooltip::new("Open beside").keys("⌥↵"))
                    .child(Tooltip::new("Talk to Zephium")),
            ),
        )
        .child(popover);

    let dialog = block("Dialogs", cx).child(
        Dialog::new(
            "dlg",
            "Send the reply to @gpui_rs?",
            "Zephium asks before anything that reaches other people. The reply posts from your X account.",
        )
        .icon(IconName::Share, false)
        .action(DialogAction::new("Edit first", ButtonKind::Ghost))
        .action(DialogAction::new("Send reply", ButtonKind::Primary)),
    );

    let lists = block("Grouped lists", cx).child(
        div().w(px(400.)).child(
            InsetGroup::new()
                .title("What needs you")
                .row(
                    ListRow::new("l1", "Codex is waiting for a choice")
                        .detail("Intro animation · pick a title speed")
                        .leading(Tile::new(IconName::Sparkles).tint(p.warning))
                        .chevron(),
                )
                .row(
                    ListRow::new("l2", "Record the GPUI video")
                        .detail("Task · due Friday")
                        .leading(Tile::new(IconName::Task))
                        .trailing(Keys("F".into())),
                )
                .row(
                    ListRow::new("l3", "4 comments worth answering")
                        .detail("YouTube · from /morning")
                        .leading(Tile::new(IconName::Comment))
                        .chevron(),
                )
                .footnote("Agents ask only before something they cannot undo."),
        ),
    );

    let states = block("Empty, error and offline", cx).child(
        div()
            .flex()
            .gap(space::S6)
            .child(
                state_panel(cx).child(
                    Notice::new(NoticeTone::Quiet, IconName::Cards, "Nothing here yet", "Start in the field below. What you open lands here, next to what it came from.")
                        .action(Button::new("e1", "New note").leading(IconName::Note).size(ButtonSize::Small)),
                ),
            )
            .child(
                state_panel(cx).child(
                    Notice::new(NoticeTone::Error, IconName::AlertCircle, "The render stopped", "Codex lost access to the project folder. Nothing was changed.")
                        .action(Button::new("e2", "Try again").kind(ButtonKind::Primary).size(ButtonSize::Small))
                        .action(Button::new("e3", "Show log").kind(ButtonKind::Ghost).size(ButtonSize::Small)),
                ),
            ),
    )
    .child(
        div().child(
            Notice::new(NoticeTone::Offline, IconName::WifiOff, "You are offline", "Pages show as you left them. Agents continue when you are back.").compact(),
        ),
    );

    div()
        .size_full()
        .p(px(48.))
        .flex()
        .gap(px(56.))
        .child(
            col()
                .child(buttons)
                .child(inputs_block)
                .child(toggles)
                .child(lists),
        )
        .child(col().child(progress).child(states))
        .child(col().child(overlays).child(dialog))
}

fn state_panel(cx: &App) -> Div {
    let p = cx.look().palette;
    div()
        .flex_1()
        .h(px(264.))
        .rounded(radius::XL)
        .bg(p.sunken)
        .border_1()
        .border_color(p.line)
        .flex()
        .items_center()
        .justify_center()
}

fn state_pill(state: AgentState, cx: &App) -> impl IntoElement {
    let p = cx.look().palette;
    div()
        .flex()
        .items_center()
        .gap(space::S2)
        .text_step(text::SMALL)
        .text_color(p.ink_soft)
        .child(StateDot::new(state))
        .child(state.word())
}
