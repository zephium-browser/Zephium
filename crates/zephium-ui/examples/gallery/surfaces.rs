use gpui::prelude::FluentBuilder as _;
use gpui::*;
use zephium_ui::activity::{ActivityLine, AgentState};
use zephium_ui::canvas::{zoom_control, Ground, OpenCardTop};
use zephium_ui::card::{Card, CardKind, CardSize, GroupLabel};
use zephium_ui::field::{
    field_input, Field, FieldMode, FieldPlacement, FieldRow, FieldRun, FieldSection,
};
use zephium_ui::look::{radius, space, text};
use zephium_ui::sidebar::{Sidebar, SidebarActions};
use zephium_ui::style::TextStyled;
use zephium_ui::{ActiveLook, Button, ButtonKind, ButtonSize, Icon, IconName};

use crate::parts::heading;
use crate::sample::*;
use crate::Inputs;

fn note_body(cx: &App) -> Div {
    let p = cx.look().palette;
    div()
        .flex()
        .flex_col()
        .gap(space::S3)
        .text_step(text::BODY)
        .text_color(p.ink_soft)
        .child("Open on a canvas with a thousand cards and zoom out. Then show the same in a WebView app.")
        .child("Why it matters: interfaces that feel like tools, not pages.")
}

fn search_map(cx: &App) -> Div {
    let p = cx.look().palette;
    let row = |icon: IconName, label: &'static str, count: &'static str| {
        div()
            .flex()
            .items_center()
            .gap(space::S3)
            .h(px(26.))
            .text_step(text::SMALL)
            .text_color(p.ink)
            .child(Icon::new(icon).size(px(14.)).color(p.ink_faint))
            .child(div().flex_1().child(label))
            .child(div().text_color(p.ink_faint).child(count))
    };
    div()
        .flex()
        .flex_col()
        .child(row(IconName::Github, "The project", "1"))
        .child(row(IconName::File, "Documentation", "6"))
        .child(row(IconName::User, "Who uses it", "4"))
        .child(row(IconName::Video, "Videos", "12"))
        .child(row(IconName::Image, "Images", "30"))
}

fn task_body(cx: &App) -> Div {
    let p = cx.look().palette;
    div()
        .flex()
        .items_center()
        .gap(space::S3)
        .text_step(text::SMALL)
        .text_color(p.ink_soft)
        .child(zephium_ui::controls::Check::new("task-done", "Done", false))
        .child(div().flex_1())
        .child(Icon::new(IconName::Calendar).size(px(14.)).color(p.warning))
        .child(div().text_color(p.warning).medium().child("Friday"))
}

fn agent_lines(cx: &App) -> Div {
    let p = cx.look().palette;
    div()
        .flex()
        .flex_col()
        .gap(space::S3)
        .child(versions(cx))
        .child(
            div()
                .text_step(text::SMALL)
                .text_color(p.ink_soft)
                .child("Slowing the title by a third, as you asked."),
        )
}

#[derive(Clone, Copy)]
pub enum Sample {
    Page,
    Repo,
    Note,
    Answer,
    Agent,
    Image,
    Video,
    Search,
    File,
    Task,
}

/// One sample card at a given size and width.
pub fn sample_card(sample: Sample, size: CardSize, width: f32, cx: &App) -> Card {
    let soft = cx.look().palette.ink_soft;
    let pic_h = |ratio: f32| px(width * ratio);
    let scale = width / 260.;
    let id = |s: &str| SharedString::from(format!("{s}-{size:?}-{width}"));
    let card = match sample {
        Sample::Page => Card::new(
            id("page"),
            CardKind::Page,
            "GPUI: a fast, productive UI framework for Rust",
        )
        .source(IconName::Globe, "gpui.rs")
        .meta("2 min")
        .picture(gpui_site(scale), pic_h(0.62))
        .body(
            div()
                .text_step(text::SMALL)
                .text_color(soft)
                .child("Kept from the search for “gpui”."),
        ),
        Sample::Repo => Card::new(id("repo"), CardKind::Page, "zed-industries/gpui")
            .source(IconName::Github, "github.com")
            .meta("14k stars")
            .picture(github_repo(scale), pic_h(0.62)),
        Sample::Note => Card::new(id("note"), CardKind::Note, "First idea")
            .source(IconName::Note, "Note")
            .meta("Today")
            .summary("Open on a canvas with a thousand cards and zoom out.")
            .body(note_body(cx)),
        Sample::Answer => Card::new(
            id("answer"),
            CardKind::Answer,
            "GPUI or Tauri for a canvas app",
        )
        .source(IconName::Sparkles, "Answer · 5 sources")
        .summary("GPUI draws the canvas itself; Tauri leans on the WebView.")
        .body(comparison(cx))
        .footer(
            div()
                .flex()
                .gap(space::S2)
                .child(chip("gpui.rs", IconName::Globe, cx))
                .child(chip("tauri.app", IconName::Globe, cx))
                .child(chip("+3", IconName::Link, cx)),
        ),
        Sample::Agent => Card::new(id("agent"), CardKind::Agent, "Intro animation")
            .source(IconName::Bot, "Codex")
            .state(AgentState::Working)
            .picture(animation_frame(scale), pic_h(0.56))
            .live(true)
            .body(agent_lines(cx)),
        Sample::Image => Card::new(id("image"), CardKind::Image, "Zed, built on GPUI")
            .source(IconName::Image, "zed.dev")
            .picture(zed_shot(scale), pic_h(0.62)),
        Sample::Video => Card::new(id("video"), CardKind::Video, "I rebuilt my UI on the GPU")
            .source(IconName::Youtube, "YouTube · 18:42")
            .picture(video_thumb(scale), pic_h(0.56))
            .body(
                div()
                    .text_step(text::SMALL)
                    .text_color(soft)
                    .child("Sent from YouTube as a reference for the intro."),
            ),
        Sample::Search => Card::new(id("search"), CardKind::Search, "gpui")
            .source(IconName::Search, "Search · 53 results")
            .summary("Project, docs, who uses it, 12 videos, 30 images")
            .body(search_map(cx)),
        Sample::File => Card::new(id("file"), CardKind::File, "script-v2.md")
            .source(IconName::File, "File · 4 KB")
            .meta("Yesterday")
            .picture(document(scale), pic_h(0.6)),
        Sample::Task => Card::new(id("task"), CardKind::Task, "Record the GPUI video")
            .source(IconName::Task, "Task · you")
            .summary("Due Friday")
            .body(task_body(cx)),
    };
    card.size(size).width(px(width))
}

fn canvas_title(cx: &App) -> Div {
    let p = cx.look().palette;
    div()
        .flex()
        .flex_col()
        .child(
            div()
                .text_step(text::LEAD)
                .semibold()
                .text_color(p.ink)
                .child("The video about GPUI"),
        )
        .child(
            div()
                .text_step(text::SMALL)
                .text_color(p.ink_faint)
                .child("Making videos · Codex is working"),
        )
}

fn group(label: GroupLabel, body: impl IntoElement) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(space::S4)
        .child(div().pl(space::S2).child(label))
        .child(body)
}

pub fn workspace(inputs: &Inputs, narrow: bool, cx: &App) -> impl IntoElement {
    let _ = inputs;
    let mut ground = Ground::new();
    if narrow {
        ground = ground
            .place(
                point(px(32.), px(119.)),
                sample_card(Sample::Note, CardSize::Full, 300., cx),
            )
            .place(
                point(px(372.), px(92.)),
                group(
                    GroupLabel::new(IconName::Search, "gpui").count(5),
                    div()
                        .flex()
                        .gap(space::S5)
                        .child(sample_card(Sample::Page, CardSize::Simplified, 172., cx))
                        .child(sample_card(Sample::Repo, CardSize::Simplified, 172., cx)),
                ),
            )
            .place(
                point(px(32.), px(352.)),
                sample_card(Sample::Agent, CardSize::Simplified, 300., cx),
            )
            .place(
                point(px(372.), px(352.)),
                sample_card(Sample::Answer, CardSize::Simplified, 300., cx),
            );
    } else {
        ground = ground
            .place(
                point(px(40.), px(127.)),
                sample_card(Sample::Note, CardSize::Full, 264., cx),
            )
            .place(
                point(px(40.), px(348.)),
                sample_card(Sample::Agent, CardSize::Full, 264., cx),
            )
            .place(
                point(px(352.), px(100.)),
                group(
                    GroupLabel::new(IconName::Search, "gpui").count(5),
                    div()
                        .flex()
                        .flex_col()
                        .gap(space::S5)
                        .child(
                            div()
                                .flex()
                                .items_start()
                                .gap(space::S5)
                                .child(sample_card(Sample::Page, CardSize::Simplified, 236., cx))
                                .child(
                                    sample_card(Sample::Repo, CardSize::Simplified, 236., cx)
                                        .selected(true),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .gap(space::S5)
                                .child(sample_card(Sample::Image, CardSize::Simplified, 152., cx))
                                .child(
                                    Card::new("arch", CardKind::Image, "Architecture")
                                        .source(IconName::Image, "gpui.rs")
                                        .picture(architecture(152. / 260.), px(94.))
                                        .size(CardSize::Simplified)
                                        .width(px(152.)),
                                )
                                .child(
                                    Card::new("demo", CardKind::Image, "Canvas demo")
                                        .source(IconName::Image, "github.com")
                                        .picture(canvas_demo(152. / 260.), px(94.))
                                        .size(CardSize::Simplified)
                                        .width(px(152.)),
                                ),
                        ),
                ),
            )
            .place(
                point(px(866.), px(127.)),
                sample_card(Sample::Answer, CardSize::Full, 290., cx),
            )
            .place(
                point(px(866.), px(432.)),
                group(
                    GroupLabel::new(IconName::Youtube, "References"),
                    sample_card(Sample::Video, CardSize::Simplified, 230., cx),
                ),
            );
    }
    ground = ground.place(point(px(32.), px(26.)), canvas_title(cx));

    let field_w = if narrow { px(600.) } else { px(620.) };
    let field = Field::new("field", FieldPlacement::Bottom, FieldMode::Search).width(field_w);

    div()
        .size_full()
        .flex()
        .when(!narrow, |el| {
            el.child(Sidebar::new(sample_sidebar(), SidebarActions::default()))
        })
        .child(
            div()
                .flex_1()
                .h_full()
                .relative()
                .child(ground)
                .child(
                    div()
                        .absolute()
                        .top(px(22.))
                        .right(px(24.))
                        .flex()
                        .gap(space::S3)
                        .when(narrow, |el| {
                            el.child(
                                Button::icon("show-sidebar", IconName::Sidebar, "Show sidebar")
                                    .kind(ButtonKind::Secondary)
                                    .size(ButtonSize::Small),
                            )
                        })
                        .child(zoom_control(100, cx)),
                )
                .child(
                    div()
                        .absolute()
                        .bottom(px(24.))
                        .left_0()
                        .right_0()
                        .flex()
                        .justify_center()
                        .child(field),
                ),
        )
}

fn sample_sidebar() -> zephium_ui::sidebar::SidebarModel {
    sidebar_model(true)
}

fn kind_block(title: &'static str, sample: Sample, cx: &App) -> Div {
    let p = cx.look().palette;
    let col = |label: &'static str, el: Card| {
        div()
            .flex()
            .flex_col()
            .gap(space::S4)
            .child(
                div()
                    .text_step(text::MICRO)
                    .text_color(p.ink_faint)
                    .child(label),
            )
            .child(el)
    };
    div()
        .flex()
        .flex_col()
        .gap(space::S5)
        .child(
            div()
                .text_step(text::UI)
                .semibold()
                .text_color(p.ink)
                .child(title),
        )
        .child(
            div()
                .flex()
                .items_start()
                .gap(px(24.))
                .child(col("Full", sample_card(sample, CardSize::Full, 264., cx)))
                .child(col(
                    "Simplified",
                    sample_card(sample, CardSize::Simplified, 184., cx),
                ))
                .child(col("Far", sample_card(sample, CardSize::Far, 140., cx))),
        )
}

pub fn cards(part: u8, cx: &App) -> impl IntoElement {
    let kinds: Vec<(&'static str, Sample)> = if part == 0 {
        vec![
            ("Page", Sample::Page),
            ("Note", Sample::Note),
            ("Answer", Sample::Answer),
            ("Agent at work", Sample::Agent),
        ]
    } else {
        vec![
            ("Image", Sample::Image),
            ("Video", Sample::Video),
            ("Search", Sample::Search),
            ("File", Sample::File),
            ("Task", Sample::Task),
        ]
    };
    div().size_full().relative().child(Ground::new()).child(
        div()
            .absolute()
            .inset_0()
            .p(px(48.))
            .flex()
            .flex_wrap()
            .content_start()
            .gap_x(px(56.))
            .gap_y(px(44.))
            .children(
                kinds
                    .into_iter()
                    .map(|(title, sample)| kind_block(title, sample, cx)),
            ),
    )
}

pub fn open_card(_: &App) -> impl IntoElement {
    div()
        .size_full()
        .flex()
        .flex_col()
        .child(
            OpenCardTop::new("The video about GPUI", "Animation · GPUI")
                .address("gpui.rs/docs/animation", true)
                .leading_inset(px(72.))
                .action(
                    Button::new("give", "Give to agent")
                        .kind(ButtonKind::Ghost)
                        .size(ButtonSize::Small)
                        .leading(IconName::Sparkles),
                )
                .action(
                    Button::icon("beside", IconName::Split, "Open beside").size(ButtonSize::Small),
                )
                .action(Button::icon("more", IconName::More, "More").size(ButtonSize::Small)),
        )
        .child(div().flex_1().min_h_0().child(docs_page()))
}

fn field_stage(title: &'static str, field: Field, center: bool, cx: &App) -> Div {
    let p = cx.look().palette;
    div()
        .flex()
        .flex_col()
        .gap(space::S4)
        .child(heading(title, cx))
        .child(
            div()
                .w(px(560.))
                .h(px(440.))
                .rounded(radius::XL)
                .overflow_hidden()
                .border_1()
                .border_color(p.line)
                .relative()
                .child(Ground::new())
                .child(
                    div()
                        .absolute()
                        .inset_0()
                        .p(space::S8)
                        .flex()
                        .flex_col()
                        .items_center()
                        .map(|el| {
                            if center {
                                el.justify_center()
                            } else {
                                el.justify_end()
                            }
                        })
                        .child(field),
                ),
        )
}

fn field_stage_with(title: &'static str, above: Div, field: Field, cx: &App) -> Div {
    let p = cx.look().palette;
    div()
        .flex()
        .flex_col()
        .gap(space::S4)
        .child(heading(title, cx))
        .child(
            div()
                .w(px(560.))
                .h(px(440.))
                .rounded(radius::XL)
                .overflow_hidden()
                .border_1()
                .border_color(p.line)
                .relative()
                .child(Ground::new())
                .child(
                    div()
                        .absolute()
                        .inset_0()
                        .flex()
                        .flex_col()
                        .items_center()
                        .justify_center()
                        .child(above)
                        .child(field),
                ),
        )
}

pub fn field_states(inputs: &Inputs, cx: &App) -> impl IntoElement {
    let empty =
        Field::new("field-empty", FieldPlacement::Center, FieldMode::Search).width(px(480.));
    let p = cx.look().palette;
    let welcome = div()
        .flex()
        .flex_col()
        .items_center()
        .gap(space::S2)
        .mb(space::S8)
        .child(
            div()
                .text_step(text::TITLE)
                .semibold()
                .text_color(p.ink)
                .child("Thumbnail system"),
        )
        .child(
            div()
                .text_step(text::UI)
                .text_color(p.ink_faint)
                .child("A new workspace in Making videos"),
        );
    let typing = Field::new("field-typing", FieldPlacement::Center, FieldMode::Search)
        .width(px(480.))
        .focused(true)
        .input(field_input(&inputs.field, FieldPlacement::Center))
        .sections(vec![FieldSection {
            title: "Suggestions".into(),
            rows: vec![
                FieldRow::new(IconName::Search, "gpui")
                    .matched(4)
                    .detail("Search the web")
                    .hint("Search")
                    .highlighted(),
                FieldRow::new(IconName::Globe, "gpui.rs")
                    .matched(4)
                    .detail("Go to the site"),
                FieldRow::new(IconName::Sparkles, "gpui vs tauri for a canvas app")
                    .matched(4)
                    .detail("Ask"),
            ],
        }]);
    let results = Field::new("field-results", FieldPlacement::Bottom, FieldMode::Search)
        .width(px(480.))
        .focused(true)
        .input(field_input(&inputs.field, FieldPlacement::Bottom))
        .sections(vec![
            FieldSection {
                title: "In this workspace".into(),
                rows: vec![
                    FieldRow::new(IconName::Github, "gpui · zed-industries")
                        .matched(4)
                        .detail("Page, kept 2 days ago")
                        .hint("Open")
                        .highlighted(),
                    FieldRow::new(IconName::Sparkles, "GPUI or Tauri for a canvas app")
                        .matched(4)
                        .detail("Answer"),
                ],
            },
            FieldSection {
                title: "Everywhere".into(),
                rows: vec![
                    FieldRow::new(IconName::Search, "gpui")
                        .matched(4)
                        .detail("Search · map of results"),
                    FieldRow::new(IconName::Youtube, "gpui tutorial")
                        .matched(4)
                        .detail("Search in YouTube"),
                    FieldRow::new(IconName::Command, "/morning").detail("Workflow · 7 places"),
                ],
            },
        ]);
    let agent = Field::new("field-agent", FieldPlacement::Bottom, FieldMode::Agent)
        .width(px(480.))
        .input(field_input(&inputs.agent, FieldPlacement::Bottom))
        .run(FieldRun {
            agent: "Codex".into(),
            task: "Intro animation for the GPUI video".into(),
            state: AgentState::Working,
            lines: vec![
                ActivityLine::done("Read your note “First idea”").detail("1 min"),
                ActivityLine::done("Rendered version 2").detail("40 s"),
                ActivityLine::now("Rendering version 3 with a slower title"),
            ],
            progress: Some(0.64),
        });
    div()
        .size_full()
        .p(px(48.))
        .flex()
        .flex_wrap()
        .content_start()
        .gap(px(40.))
        .child(field_stage_with("Empty workspace", welcome, empty, cx))
        .child(field_stage("Typing", typing, true, cx))
        .child(field_stage(
            "Results, at the bottom of a working canvas",
            results,
            false,
            cx,
        ))
        .child(field_stage("An agent at work", agent, false, cx))
}
