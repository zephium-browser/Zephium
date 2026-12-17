//! Sample content from the GPUI video case: pictures of pages and things,
//! drawn here because the gallery has no network and no real screenshots.

use gpui::prelude::FluentBuilder as _;
use gpui::*;
use zephium_ui::activity::AgentState;
use zephium_ui::look::{radius, space, text};
use zephium_ui::sidebar::{OutlineGroup, OutlineItem, SidebarApp, SidebarModel, SidebarWorkspace};
use zephium_ui::style::TextStyled;
use zephium_ui::{ActiveLook, Icon, IconName};

fn hex(v: u32) -> Hsla {
    rgb(v).into()
}

fn bar(w: f32, h: f32, c: Hsla) -> Div {
    div()
        .w(px(w))
        .h(px(h))
        .rounded(px(h / 2.))
        .bg(c)
        .flex_none()
}

/// gpui.rs: a dark landing page.
pub fn gpui_site(scale: f32) -> Div {
    let s = move |v: f32| px(v * scale);
    div()
        .size_full()
        .bg(hex(0x0e0f13))
        .flex()
        .flex_col()
        .p(s(14.))
        .gap(s(8.))
        .child(
            div()
                .flex()
                .items_center()
                .gap(s(6.))
                .child(div().size(s(9.)).rounded(s(2.)).bg(hex(0xf5f1e8)))
                .child(
                    div()
                        .text_size(s(9.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(hex(0xf5f1e8))
                        .child("GPUI"),
                )
                .child(div().flex_1())
                .child(bar(18. * scale, 3. * scale, hex(0x5b5e6a)))
                .child(bar(18. * scale, 3. * scale, hex(0x5b5e6a)))
                .child(bar(18. * scale, 3. * scale, hex(0x5b5e6a))),
        )
        .child(
            div()
                .mt(s(8.))
                .text_size(s(16.))
                .line_height(s(18.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(hex(0xf5f1e8))
                .child("A fast, productive UI framework for Rust"),
        )
        .child(
            div()
                .text_size(s(7.5))
                .line_height(s(10.))
                .text_color(hex(0x9a9daa))
                .child(
                    "Hybrid immediate and retained mode, GPU accelerated, from the makers of Zed.",
                ),
        )
        .child(
            div()
                .flex()
                .gap(s(5.))
                .child(
                    div()
                        .px(s(8.))
                        .h(s(15.))
                        .rounded(s(4.))
                        .bg(hex(0xf5f1e8))
                        .text_size(s(7.))
                        .text_color(hex(0x0e0f13))
                        .flex()
                        .items_center()
                        .child("Get started"),
                )
                .child(
                    div()
                        .px(s(8.))
                        .h(s(15.))
                        .rounded(s(4.))
                        .border_1()
                        .border_color(hex(0x3a3d48))
                        .text_size(s(7.))
                        .text_color(hex(0xd6d3cc))
                        .flex()
                        .items_center()
                        .child("GitHub"),
                ),
        )
        .child(
            div()
                .mt(s(4.))
                .flex_1()
                .rounded(s(6.))
                .bg(hex(0x181a21))
                .border_1()
                .border_color(hex(0x262933))
                .p(s(8.))
                .flex()
                .flex_col()
                .gap(s(4.))
                .child(
                    div()
                        .flex()
                        .gap(s(4.))
                        .child(bar(22. * scale, 3.5 * scale, hex(0xc678dd)))
                        .child(bar(40. * scale, 3.5 * scale, hex(0x61afef))),
                )
                .child(
                    div()
                        .flex()
                        .gap(s(4.))
                        .pl(s(8.))
                        .child(bar(30. * scale, 3.5 * scale, hex(0xe5c07b)))
                        .child(bar(52. * scale, 3.5 * scale, hex(0x98c379))),
                )
                .child(
                    div()
                        .flex()
                        .gap(s(4.))
                        .pl(s(8.))
                        .child(bar(46. * scale, 3.5 * scale, hex(0x61afef)))
                        .child(bar(20. * scale, 3.5 * scale, hex(0xabb2bf))),
                )
                .child(div().flex().gap(s(4.)).pl(s(16.)).child(bar(
                    60. * scale,
                    3.5 * scale,
                    hex(0x98c379),
                )))
                .child(
                    div()
                        .flex()
                        .gap(s(4.))
                        .child(bar(10. * scale, 3.5 * scale, hex(0xabb2bf))),
                ),
        )
}

/// github.com/zed-industries/gpui: a light repository page.
pub fn github_repo(scale: f32) -> Div {
    let s = move |v: f32| px(v * scale);
    let ink = hex(0x1f2328);
    let faint = hex(0xd8dee4);
    div()
        .size_full()
        .bg(hex(0xffffff))
        .flex()
        .flex_col()
        .child(
            div()
                .h(s(20.))
                .bg(hex(0xf6f8fa))
                .border_b_1()
                .border_color(faint)
                .px(s(10.))
                .flex()
                .items_center()
                .gap(s(5.))
                .child(Icon::new(IconName::Github).size(s(10.)).color(ink))
                .child(
                    div()
                        .text_size(s(7.5))
                        .text_color(hex(0x0969da))
                        .child("zed-industries / "),
                )
                .child(
                    div()
                        .text_size(s(7.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(ink)
                        .child("gpui"),
                ),
        )
        .child(
            div()
                .p(s(10.))
                .flex()
                .flex_col()
                .gap(s(3.))
                .child(
                    div()
                        .flex()
                        .gap(s(6.))
                        .mb(s(4.))
                        .child(bar(26. * scale, 4. * scale, ink.opacity(0.7)))
                        .child(bar(30. * scale, 4. * scale, faint))
                        .child(bar(22. * scale, 4. * scale, faint)),
                )
                .children((0..6).map(move |i| {
                    div()
                        .flex()
                        .items_center()
                        .gap(s(5.))
                        .py(s(2.))
                        .border_b_1()
                        .border_color(hex(0xeef1f4))
                        .child(div().size(s(6.)).rounded(s(1.)).bg(if i < 3 {
                            hex(0x54aeff)
                        } else {
                            hex(0x8c959f)
                        }))
                        .child(bar(
                            [38., 52., 30., 44., 26., 48.][i] * scale,
                            3.5 * scale,
                            hex(0x57606a).opacity(0.6),
                        ))
                        .child(div().flex_1())
                        .child(bar(24. * scale, 3. * scale, faint))
                })),
        )
        .child(
            div()
                .mx(s(10.))
                .p(s(8.))
                .rounded(s(4.))
                .border_1()
                .border_color(faint)
                .flex()
                .flex_col()
                .gap(s(4.))
                .child(
                    div()
                        .text_size(s(10.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(ink)
                        .child("GPUI"),
                )
                .child(bar(120. * scale, 3. * scale, faint))
                .child(bar(96. * scale, 3. * scale, faint)),
        )
}

/// A screenshot of Zed, the editor built on GPUI.
pub fn zed_shot(scale: f32) -> Div {
    let s = move |v: f32| px(v * scale);
    let colors = [0xc678dd, 0x61afef, 0xe5c07b, 0x98c379, 0xabb2bf, 0xe06c75];
    div()
        .size_full()
        .bg(hex(0x1e2127))
        .flex()
        .child(
            div()
                .w(s(44.))
                .h_full()
                .bg(hex(0x21252b))
                .p(s(6.))
                .flex()
                .flex_col()
                .gap(s(4.))
                .children((0..8).map(move |i| {
                    bar(
                        (18 + (i * 7) % 16) as f32 * scale,
                        3. * scale,
                        hex(0x5c6370),
                    )
                })),
        )
        .child(
            div()
                .flex_1()
                .p(s(8.))
                .flex()
                .flex_col()
                .gap(s(4.))
                .children((0..12usize).map(move |i| {
                    div()
                        .flex()
                        .gap(s(3.))
                        .pl(s(((i * 3) % 4) as f32 * 6.))
                        .child(bar(
                            (10 + (i * 13) % 26) as f32 * scale,
                            3. * scale,
                            hex(colors[i % 6]),
                        ))
                        .child(bar(
                            (14 + (i * 17) % 40) as f32 * scale,
                            3. * scale,
                            hex(colors[(i + 2) % 6]),
                        ))
                })),
        )
}

/// GPUI's architecture as a little diagram.
pub fn architecture(scale: f32) -> Div {
    let s = move |v: f32| px(v * scale);
    let node = move |label: &'static str, c: u32| {
        div()
            .px(s(7.))
            .h(s(16.))
            .rounded(s(4.))
            .bg(hex(c))
            .flex()
            .items_center()
            .text_size(s(7.))
            .font_weight(FontWeight::MEDIUM)
            .text_color(hex(0x1b1c1f))
            .child(label)
    };
    div()
        .size_full()
        .bg(hex(0xf7f5ef))
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(s(6.))
        .child(node("Your app", 0xffd8a8))
        .child(div().w(px(1.)).h(s(8.)).bg(hex(0x9b978e)))
        .child(
            div()
                .flex()
                .gap(s(6.))
                .child(node("Views", 0xc3dafe))
                .child(node("Elements", 0xc3dafe))
                .child(node("Entities", 0xc3dafe)),
        )
        .child(div().w(px(1.)).h(s(8.)).bg(hex(0x9b978e)))
        .child(
            div()
                .flex()
                .gap(s(6.))
                .child(node("Metal", 0xd3f9d8))
                .child(node("DirectX", 0xd3f9d8))
                .child(node("Vulkan", 0xd3f9d8)),
        )
}

/// A canvas demo: soft shapes.
pub fn canvas_demo(scale: f32) -> Div {
    let s = move |v: f32| px(v * scale);
    div()
        .size_full()
        .bg(hex(0x233044))
        .relative()
        .child(
            div()
                .absolute()
                .left(s(20.))
                .top(s(18.))
                .size(s(52.))
                .rounded(radius::FULL)
                .bg(hex(0xff9f68)),
        )
        .child(
            div()
                .absolute()
                .left(s(58.))
                .top(s(40.))
                .w(s(78.))
                .h(s(46.))
                .rounded(s(10.))
                .bg(hex(0x6cc4ff))
                .opacity(0.9),
        )
        .child(
            div()
                .absolute()
                .left(s(118.))
                .top(s(14.))
                .size(s(30.))
                .rounded(s(6.))
                .bg(hex(0xffe08a)),
        )
        .child(
            div()
                .absolute()
                .left(s(16.))
                .bottom(s(12.))
                .text_size(s(8.))
                .text_color(hex(0xdfe7f2))
                .child("10,000 shapes · 120 fps"),
        )
}

/// A YouTube thumbnail.
pub fn video_thumb(scale: f32) -> Div {
    let s = move |v: f32| px(v * scale);
    div()
        .size_full()
        .bg(linear_gradient(
            135.,
            linear_color_stop(hex(0x1c1430), 0.),
            linear_color_stop(hex(0x3a1c2f), 1.),
        ))
        .relative()
        .p(s(12.))
        .child(
            div()
                .text_size(s(19.))
                .line_height(s(21.))
                .font_weight(FontWeight::BOLD)
                .text_color(hex(0xffe9a8))
                .child("I rebuilt my UI"),
        )
        .child(
            div()
                .text_size(s(19.))
                .line_height(s(21.))
                .font_weight(FontWeight::BOLD)
                .text_color(hex(0xffffff))
                .child("on the GPU"),
        )
        .child(
            div()
                .absolute()
                .right(s(14.))
                .bottom(s(22.))
                .size(s(44.))
                .rounded(radius::FULL)
                .bg(hex(0xf2c6a0)),
        )
        .child(
            div()
                .absolute()
                .right(s(6.))
                .bottom(s(6.))
                .px(s(4.))
                .rounded(s(3.))
                .bg(hex(0x000000).opacity(0.8))
                .text_size(s(7.))
                .text_color(hex(0xffffff))
                .child("18:42"),
        )
}

/// Codex's intro animation, a frame of version 3.
pub fn animation_frame(scale: f32) -> Div {
    let s = move |v: f32| px(v * scale);
    div()
        .size_full()
        .bg(linear_gradient(
            160.,
            linear_color_stop(hex(0x0b1026), 0.),
            linear_color_stop(hex(0x1d2a6b), 1.),
        ))
        .relative()
        .flex()
        .items_center()
        .justify_center()
        .child(
            div()
                .absolute()
                .left(s(24.))
                .top(s(30.))
                .w(s(120.))
                .h(s(2.))
                .bg(hex(0x8ea2ff))
                .opacity(0.35),
        )
        .child(
            div()
                .absolute()
                .left(s(40.))
                .top(s(38.))
                .w(s(80.))
                .h(s(2.))
                .bg(hex(0x8ea2ff))
                .opacity(0.2),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .items_center()
                .child(
                    div()
                        .text_size(s(30.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(hex(0xffffff))
                        .child("GPUI"),
                )
                .child(
                    div()
                        .text_size(s(8.))
                        .text_color(hex(0xb9c4ff))
                        .child("drawing every frame on the GPU"),
                ),
        )
        .child(
            div()
                .absolute()
                .bottom(s(8.))
                .left(s(10.))
                .right(s(10.))
                .h(s(3.))
                .rounded(s(2.))
                .bg(hex(0xffffff).opacity(0.18))
                .child(
                    div()
                        .w(relative(0.64))
                        .h_full()
                        .rounded(s(2.))
                        .bg(hex(0xffffff).opacity(0.8)),
                ),
        )
}

/// A plain document.
pub fn document(scale: f32) -> Div {
    let s = move |v: f32| px(v * scale);
    div()
        .size_full()
        .bg(hex(0xfdfcf8))
        .p(s(14.))
        .flex()
        .flex_col()
        .gap(s(5.))
        .child(
            div()
                .text_size(s(10.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(hex(0x222222))
                .child("Script · v2"),
        )
        .children(
            [110., 124., 96., 118., 60., 0., 120., 104., 112.]
                .into_iter()
                .map(move |w| {
                    if w == 0. {
                        div().h(s(3.))
                    } else {
                        bar(w * scale, 3. * scale, hex(0xc9c5bb))
                    }
                }),
        )
}

/// The open docs page, at window size.
pub fn docs_page() -> Div {
    let ink = hex(0x1d1e22);
    let soft = hex(0x5b5f69);
    let line = hex(0xe8e6e1);
    let code = |t: &'static str, c: u32| div().text_color(hex(c)).child(t);
    div()
        .size_full()
        .bg(hex(0xffffff))
        .flex()
        .child(
            div()
                .w(px(232.))
                .h_full()
                .border_r_1()
                .border_color(line)
                .p(px(24.))
                .flex()
                .flex_col()
                .gap(px(10.))
                .text_size(px(13.))
                .text_color(soft)
                .child(div().flex().items_center().gap(px(8.)).mb(px(12.)).child(div().size(px(16.)).rounded(px(4.)).bg(ink)).child(div().font_weight(FontWeight::BOLD).text_color(ink).child("GPUI")))
                .child(div().text_size(px(11.)).font_weight(FontWeight::SEMIBOLD).text_color(hex(0x9a9ca3)).child("LEARN"))
                .child("Getting started")
                .child("Views and elements")
                .child(div().text_color(ink).font_weight(FontWeight::MEDIUM).child("Animation"))
                .child("Text and fonts")
                .child("Platform windows")
                .child(div().mt(px(8.)).text_size(px(11.)).font_weight(FontWeight::SEMIBOLD).text_color(hex(0x9a9ca3)).child("REFERENCE"))
                .child("Styled")
                .child("Interactivity")
                .child("Executors"),
        )
        .child(
            div()
                .flex_1()
                .px(px(64.))
                .py(px(48.))
                .flex()
                .flex_col()
                .gap(px(16.))
                .max_w(px(820.))
                .child(div().text_size(px(13.)).text_color(hex(0x9a9ca3)).child("Learn  /  Animation"))
                .child(div().text_size(px(34.)).line_height(px(40.)).font_weight(FontWeight::BOLD).text_color(ink).child("Animation"))
                .child(div().text_size(px(16.)).line_height(px(26.)).text_color(soft).child(
                    "Any element can animate. GPUI interpolates between two states on every frame and draws the result on the GPU, so a moving card costs no more than a still one.",
                ))
                .child(
                    div()
                        .rounded(px(10.))
                        .bg(hex(0x16181d))
                        .p(px(20.))
                        .flex()
                        .flex_col()
                        .gap(px(4.))
                        .text_size(px(13.))
                        .font_family("Menlo")
                        .child(code("div()", 0x61afef))
                        .child(div().pl(px(16.)).child(code(".size(px(120.))", 0xe5c07b)))
                        .child(div().pl(px(16.)).child(code(".with_animation(\"title\", Animation::new(duration),", 0x98c379)))
                        .child(div().pl(px(32.)).child(code("|el, t| el.opacity(t))", 0xc678dd))),
                )
                .child(div().text_size(px(22.)).font_weight(FontWeight::SEMIBOLD).text_color(ink).mt(px(12.)).child("Easing"))
                .child(div().text_size(px(16.)).line_height(px(26.)).text_color(soft).child(
                    "An easing function shapes time. Ease out for things that arrive, ease in and out for things that travel between two places.",
                )),
        )
}

pub fn sidebar_model(expanded_search: bool) -> SidebarModel {
    let item = |icon: IconName, title: &str| OutlineItem {
        icon: icon.into(),
        title: SharedString::from(title.to_string()),
        state: None,
        selected: false,
    };
    SidebarModel {
        apps: vec![
            SidebarApp {
                name: "YouTube".into(),
                icon: IconName::Youtube.into(),
                unread: true,
            },
            SidebarApp {
                name: "Gmail".into(),
                icon: IconName::Mail.into(),
                unread: false,
            },
            SidebarApp {
                name: "GitHub".into(),
                icon: IconName::Github.into(),
                unread: true,
            },
            SidebarApp {
                name: "X".into(),
                icon: IconName::X.into(),
                unread: false,
            },
            SidebarApp {
                name: "Figma".into(),
                icon: IconName::Figma.into(),
                unread: false,
            },
            SidebarApp {
                name: "Discord".into(),
                icon: IconName::Discord.into(),
                unread: false,
            },
        ],
        space: "Making videos".into(),
        workspaces: vec![
            SidebarWorkspace {
                name: "Today".into(),
                icon: IconName::Calendar.into(),
                selected: false,
                state: None,
            },
            SidebarWorkspace {
                name: "The video about GPUI".into(),
                icon: IconName::Film.into(),
                selected: true,
                state: Some(AgentState::Working),
            },
            SidebarWorkspace {
                name: "Channel trailer".into(),
                icon: IconName::Film.into(),
                selected: false,
                state: None,
            },
            SidebarWorkspace {
                name: "Thumbnail system".into(),
                icon: IconName::Image.into(),
                selected: false,
                state: Some(AgentState::NeedsYou),
            },
        ],
        outline_title: "In this workspace".into(),
        outline: vec![
            OutlineGroup {
                icon: IconName::Note.into(),
                title: "First idea".into(),
                expanded: false,
                state: None,
                items: vec![item(IconName::Note, "First idea")],
            },
            OutlineGroup {
                icon: IconName::Search.into(),
                title: "gpui".into(),
                expanded: expanded_search,
                state: None,
                items: vec![
                    item(IconName::Globe, "gpui.rs"),
                    OutlineItem {
                        selected: true,
                        ..item(IconName::Github, "zed-industries/gpui")
                    },
                    item(IconName::Image, "Zed editor"),
                    item(IconName::Image, "Architecture"),
                    item(IconName::Image, "Canvas demo"),
                ],
            },
            OutlineGroup {
                icon: IconName::Sparkles.into(),
                title: "GPUI or Tauri for a canvas app".into(),
                expanded: false,
                state: None,
                items: vec![
                    item(IconName::Table, "Comparison"),
                    item(IconName::Globe, "tauri.app"),
                ],
            },
            OutlineGroup {
                icon: IconName::Bot.into(),
                title: "Intro animation".into(),
                expanded: false,
                state: Some(AgentState::Working),
                items: vec![item(IconName::Film, "Version 3")],
            },
            OutlineGroup {
                icon: IconName::Youtube.into(),
                title: "References".into(),
                expanded: false,
                state: None,
                items: vec![item(IconName::Video, "I rebuilt my UI on the GPU")],
            },
            OutlineGroup {
                icon: IconName::Task.into(),
                title: "Record it by Friday".into(),
                expanded: false,
                state: None,
                items: vec![],
            },
        ],
    }
}

/// The comparison inside the answer card.
pub fn comparison(cx: &App) -> Div {
    let p = cx.look().palette;
    let row = |label: &'static str, a: &'static str, b: &'static str, head: bool| {
        div()
            .flex()
            .py(space::S3)
            .when(!head, |el| el.border_t_1().border_color(p.line))
            .text_step(text::SMALL)
            .gap(space::S3)
            .child(
                div()
                    .w(px(72.))
                    .flex_none()
                    .text_color(p.ink_faint)
                    .child(label),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_color(p.ink)
                    .when(head, |el| el.medium())
                    .child(a),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_color(p.ink)
                    .when(head, |el| el.medium())
                    .child(b),
            )
    };
    div()
        .flex()
        .flex_col()
        .child(row("", "GPUI", "Tauri", true))
        .child(row(
            "Drawing",
            "Own GPU renderer",
            "The system WebView",
            false,
        ))
        .child(row("1,000 cards", "Smooth", "DOM gets heavy", false))
        .child(row("Ecosystem", "Young", "Large, web tools", false))
}

pub fn chip(label: &'static str, icon: IconName, cx: &App) -> Div {
    let p = cx.look().palette;
    div()
        .flex()
        .items_center()
        .gap(space::S2)
        .h(px(22.))
        .px(space::S3)
        .rounded(radius::SM)
        .bg(p.sunken)
        .border_1()
        .border_color(p.line)
        .text_step(text::MICRO)
        .text_color(p.ink_soft)
        .child(Icon::new(icon).size(px(11.)).color(p.ink_faint))
        .child(label)
}

pub fn versions(cx: &App) -> Div {
    let p = cx.look().palette;
    let v = |label: &'static str, current: bool| {
        div()
            .h(px(22.))
            .px(space::S3)
            .rounded(radius::SM)
            .flex()
            .items_center()
            .text_step(text::MICRO)
            .medium()
            .map(|el| {
                if current {
                    el.bg(p.solid).text_color(p.on_solid)
                } else {
                    el.bg(p.sunken).text_color(p.ink_soft)
                }
            })
            .child(label)
    };
    div()
        .flex()
        .gap(space::S2)
        .child(v("v1", false))
        .child(v("v2", false))
        .child(v("v3 · rendering", true))
}
