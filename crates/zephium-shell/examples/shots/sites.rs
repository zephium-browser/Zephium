//! Made-up sites drawn with real type and generated pictures, so shots show
//! pages at the density of real ones. Every name and word here is invented.

use std::sync::Arc;

use gpui::prelude::FluentBuilder as _;
use gpui::*;
use image::RgbaImage;
use zephium_shell::search::Picture;

use crate::{portrait, product, scene, thumb, Site};

pub const W: f32 = 1200.;
pub const H: f32 = 900.;

fn c(hex: u32) -> Hsla {
    rgb(hex).into()
}

fn t(size: f32, color: u32, weight: FontWeight, text: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(size))
        .line_height(px(size * 1.38))
        .font_weight(weight)
        .text_color(c(color))
        .child(text.into())
}

fn p(size: f32, color: u32, text: &str) -> Div {
    t(size, color, FontWeight::NORMAL, text.to_owned())
}

fn image(pic: &Picture, w: f32, h: f32, r: f32) -> AnyElement {
    match &pic.image {
        Some(i) => img(i.clone())
            .w(px(w))
            .h(px(h))
            .rounded(px(r))
            .object_fit(ObjectFit::Cover)
            .into_any_element(),
        None => div().w(px(w)).h(px(h)).into_any_element(),
    }
}

fn mark(color: u32, size: f32, r: f32) -> Div {
    div().size(px(size)).rounded(px(r)).bg(c(color)).flex_none()
}

struct Page(Site);

impl Render for Page {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .bg(c(0xffffff))
            .font_family(".SystemUIFont")
            .overflow_hidden()
            .child(match self.0 {
                Site::Video => video(),
                Site::Code => code(),
                Site::Docs => docs(),
                Site::Wiki => wiki(),
                Site::Shop => shop(),
                Site::Mail => mail(),
                Site::Product => product_page(),
                Site::News => news(),
            })
    }
}

/// Draws every site once, as a page picture.
pub fn draw_all() -> anyhow::Result<Vec<(Site, RgbaImage)>> {
    let mut cx = HeadlessAppContext::with_platform(
        gpui_platform::current_text_system(),
        Arc::new(zephium_ui::Assets),
        gpui_platform::current_headless_renderer,
    );
    let mut out = Vec::new();
    for site in [
        Site::Video,
        Site::Code,
        Site::Docs,
        Site::Wiki,
        Site::Shop,
        Site::Mail,
        Site::Product,
        Site::News,
    ] {
        let handle = cx.open_window(size(px(W), px(H)), |_, cx| cx.new(|_| Page(site)))?;
        let any: AnyWindowHandle = handle.into();
        for _ in 0..2 {
            cx.run_until_parked();
            cx.update_window(any, |_, window, cx| {
                window.refresh();
                window.draw(cx).clear(cx)
            })?;
        }
        out.push((site, cx.capture_screenshot(any)?));
    }
    Ok(out)
}

fn top_bar(logo: AnyElement, search: &str, right: Vec<AnyElement>) -> Div {
    div()
        .h(px(60.))
        .px(px(28.))
        .flex()
        .items_center()
        .gap(px(24.))
        .border_b_1()
        .border_color(c(0xe8e8ec))
        .child(logo)
        .child(
            div()
                .flex_1()
                .max_w(px(560.))
                .h(px(38.))
                .px(px(16.))
                .rounded(px(19.))
                .border_1()
                .border_color(c(0xd8d8de))
                .flex()
                .items_center()
                .child(p(14., 0x8a8a94, search)),
        )
        .child(div().flex_1())
        .children(right)
}

fn video() -> AnyElement {
    let logo = div()
        .flex()
        .items_center()
        .gap(px(6.))
        .child(
            div()
                .w(px(30.))
                .h(px(21.))
                .rounded(px(6.))
                .bg(c(0xe5322d))
                .flex()
                .items_center()
                .justify_center()
                .child(t(10., 0xffffff, FontWeight::BOLD, "▶")),
        )
        .child(t(19., 0x18181b, FontWeight::BOLD, "Streamly"))
        .into_any_element();
    let side = [
        (
            "Text shaping from scratch",
            "Typecraft",
            "312K views · 2 weeks ago",
            "24:10",
        ),
        (
            "Why your UI drops frames",
            "Frame Budget",
            "1.1M views · 3 months ago",
            "16:48",
        ),
        (
            "Glyph atlases, explained",
            "Pixel Notes",
            "88K views · 5 days ago",
            "9:07",
        ),
        (
            "A tour of a 120 fps editor",
            "Native Weekly",
            "540K views · 1 year ago",
            "31:55",
        ),
        (
            "Designing for Windows and Mac",
            "Two Platforms",
            "72K views · 1 month ago",
            "12:30",
        ),
        (
            "Rust for app developers",
            "Systems Hour",
            "2.4M views · 2 years ago",
            "58:02",
        ),
    ];
    div()
        .size_full()
        .child(top_bar(
            logo,
            "Search",
            vec![mark(0x7c8db5, 32., 16.).into_any_element()],
        ))
        .child(
            div()
                .flex()
                .gap(px(24.))
                .px(px(28.))
                .pt(px(22.))
                .child(
                    div()
                        .w(px(800.))
                        .flex()
                        .flex_col()
                        .gap(px(12.))
                        .child(
                            div()
                                .relative()
                                .child(image(&scene(800, 450, 6), 800., 450., 14.))
                                .child(
                                    div()
                                        .absolute()
                                        .left(px(0.))
                                        .right(px(0.))
                                        .bottom(px(0.))
                                        .h(px(4.))
                                        .bg(c(0x3a3a40))
                                        .child(div().w(px(310.)).h_full().bg(c(0xe5322d))),
                                ),
                        )
                        .child(t(21., 0x18181b, FontWeight::SEMIBOLD, "Building fast native apps with a GPU interface"))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(12.))
                                .child(image(&portrait(3), 40., 40., 20.))
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .child(t(15., 0x18181b, FontWeight::SEMIBOLD, "Native Weekly"))
                                        .child(p(12.5, 0x6b6b75, "418K subscribers")),
                                )
                                .child(
                                    div()
                                        .ml(px(12.))
                                        .px(px(16.))
                                        .h(px(36.))
                                        .rounded(px(18.))
                                        .bg(c(0x18181b))
                                        .flex()
                                        .items_center()
                                        .child(t(14., 0xffffff, FontWeight::SEMIBOLD, "Subscribe")),
                                )
                                .child(div().flex_1())
                                .child(
                                    div()
                                        .px(px(16.))
                                        .h(px(36.))
                                        .rounded(px(18.))
                                        .bg(c(0xf0f0f2))
                                        .flex()
                                        .items_center()
                                        .child(t(14., 0x18181b, FontWeight::MEDIUM, "▲ 24K   |   Share")),
                                ),
                        )
                        .child(
                            div()
                                .p(px(14.))
                                .rounded(px(12.))
                                .bg(c(0xf2f2f4))
                                .flex()
                                .flex_col()
                                .gap(px(4.))
                                .child(t(14., 0x18181b, FontWeight::SEMIBOLD, "214,880 views  ·  Premiered Nov 30, 2026"))
                                .child(p(14., 0x27272a, "We rebuild a small editor three times: with a web view, with a retained toolkit and with a GPU-drawn interface. Then we measure startup, memory and frame times on a mid-range laptop."))
                                .child(p(14., 0x27272a, "00:00 Why it matters · 03:12 The first build · 09:40 Frame budgets · 18:05 Text")),
                        ),
                )
                .child(
                    div().flex_1().flex().flex_col().gap(px(10.)).children(
                        side.iter().enumerate().map(|(i, (title, ch, meta, len))| {
                            div()
                                .flex()
                                .gap(px(10.))
                                .child(
                                    div()
                                        .relative()
                                        .child(image(&thumb(i as u32 + 1), 168., 94., 8.))
                                        .child(
                                            div()
                                                .absolute()
                                                .right(px(4.))
                                                .bottom(px(4.))
                                                .px(px(4.))
                                                .rounded(px(4.))
                                                .bg(c(0x18181b))
                                                .child(t(11., 0xffffff, FontWeight::SEMIBOLD, *len)),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .flex()
                                        .flex_col()
                                        .gap(px(2.))
                                        .child(t(13.5, 0x18181b, FontWeight::SEMIBOLD, *title))
                                        .child(p(12., 0x6b6b75, ch))
                                        .child(p(12., 0x6b6b75, meta)),
                                )
                        }),
                    ),
                ),
        )
        .into_any_element()
}

fn code() -> AnyElement {
    let files = [
        (
            "crates",
            "Split text shaping into its own crate",
            "3 days ago",
            true,
        ),
        (
            "docs",
            "Add a guide for the layout engine",
            "last week",
            true,
        ),
        (
            "examples",
            "Show a list with ten thousand rows",
            "2 weeks ago",
            true,
        ),
        ("src", "Cache glyph positions per line", "yesterday", true),
        (
            ".gitignore",
            "Ignore local build output",
            "4 months ago",
            false,
        ),
        (
            "Cargo.toml",
            "Bump the renderer to 0.14",
            "yesterday",
            false,
        ),
        ("LICENSE", "Apache 2.0", "2 years ago", false),
        ("README.md", "Explain the frame loop", "3 days ago", false),
    ];
    let logo = div()
        .flex()
        .items_center()
        .gap(px(10.))
        .child(mark(0x24292f, 30., 15.))
        .child(t(15., 0x1f2328, FontWeight::SEMIBOLD, "quill-ui / quill"))
        .into_any_element();
    div()
        .size_full()
        .bg(c(0xffffff))
        .child(top_bar(logo, "Type / to search", vec![mark(0x9aa6b2, 30., 15.).into_any_element()]))
        .child(
            div()
                .h(px(46.))
                .px(px(28.))
                .flex()
                .items_end()
                .gap(px(26.))
                .border_b_1()
                .border_color(c(0xd0d7de))
                .children(["Code", "Issues 214", "Pull requests 37", "Actions", "Wiki"].iter().enumerate().map(
                    |(i, l)| {
                        div()
                            .pb(px(10.))
                            .when(i == 0, |el| el.border_b_2().border_color(c(0xfd8c73)))
                            .child(t(14., 0x1f2328, if i == 0 { FontWeight::SEMIBOLD } else { FontWeight::NORMAL }, *l))
                    },
                )),
        )
        .child(
            div()
                .flex()
                .gap(px(24.))
                .p(px(28.))
                .child(
                    div()
                        .w(px(800.))
                        .flex()
                        .flex_col()
                        .gap(px(16.))
                        .child(
                            div()
                                .flex()
                                .gap(px(8.))
                                .child(
                                    div().px(px(12.)).h(px(32.)).rounded(px(6.)).border_1().border_color(c(0xd0d7de)).bg(c(0xf6f8fa)).flex().items_center()
                                        .child(t(13., 0x1f2328, FontWeight::SEMIBOLD, "main ▾")),
                                )
                                .child(p(13., 0x59636e, "  12 branches   ·   48 tags"))
                                .child(div().flex_1())
                                .child(
                                    div().px(px(12.)).h(px(32.)).rounded(px(6.)).bg(c(0x1f883d)).flex().items_center()
                                        .child(t(13., 0xffffff, FontWeight::SEMIBOLD, "Code ▾")),
                                ),
                        )
                        .child(
                            div()
                                .rounded(px(8.))
                                .border_1()
                                .border_color(c(0xd0d7de))
                                .overflow_hidden()
                                .child(
                                    div().h(px(48.)).px(px(16.)).bg(c(0xf6f8fa)).flex().items_center().gap(px(10.))
                                        .child(image(&portrait(5), 22., 22., 11.))
                                        .child(t(13., 0x1f2328, FontWeight::SEMIBOLD, "mira-k"))
                                        .child(p(13., 0x59636e, "Cache glyph positions per line"))
                                        .child(div().flex_1())
                                        .child(p(12.5, 0x59636e, "a91f3c2 · yesterday · 4,812 commits")),
                                )
                                .children(files.iter().map(|(name, msg, when, dir)| {
                                    div()
                                        .h(px(40.))
                                        .px(px(16.))
                                        .flex()
                                        .items_center()
                                        .border_t_1()
                                        .border_color(c(0xd8dee4))
                                        .child(mark(if *dir { 0x54aeff } else { 0x8c959f }, 14., 3.))
                                        .child(div().w(px(220.)).pl(px(10.)).child(p(13.5, 0x1f2328, name)))
                                        .child(div().flex_1().child(p(13.5, 0x59636e, msg)))
                                        .child(p(13., 0x59636e, when))
                                })),
                        )
                        .child(
                            div()
                                .rounded(px(8.))
                                .border_1()
                                .border_color(c(0xd0d7de))
                                .p(px(24.))
                                .flex()
                                .flex_col()
                                .gap(px(10.))
                                .child(t(26., 0x1f2328, FontWeight::SEMIBOLD, "Quill"))
                                .child(p(15., 0x1f2328, "A fast, GPU-drawn interface toolkit for desktop apps. Quill lays out text once, keeps glyphs in an atlas and redraws only what changed, so lists of thousands of rows scroll at the display's rate."))
                                .child(t(19., 0x1f2328, FontWeight::SEMIBOLD, "Getting started"))
                                .child(
                                    div().p(px(14.)).rounded(px(6.)).bg(c(0xf6f8fa)).font_family("Menlo")
                                        .child(p(13., 0x1f2328, "cargo add quill"))
                                        .child(p(13., 0x1f2328, "cargo run --example hello")),
                                ),
                        ),
                )
                .child(
                    div()
                        .flex_1()
                        .flex()
                        .flex_col()
                        .gap(px(12.))
                        .child(t(16., 0x1f2328, FontWeight::SEMIBOLD, "About"))
                        .child(p(14., 0x1f2328, "GPU-drawn interface toolkit for fast desktop apps."))
                        .child(p(14., 0x0969da, "quill.example"))
                        .child(p(13.5, 0x59636e, "★ 18.4k stars   ·   214 watching   ·   902 forks"))
                        .child(t(16., 0x1f2328, FontWeight::SEMIBOLD, "Languages"))
                        .child(
                            div().h(px(8.)).rounded(px(4.)).overflow_hidden().flex()
                                .child(div().w(px(220.)).h_full().bg(c(0xdea584)))
                                .child(div().w(px(40.)).h_full().bg(c(0x3572a5)))
                                .child(div().flex_1().h_full().bg(c(0x8c959f))),
                        )
                        .child(p(13., 0x59636e, "Rust 81.2%   Python 14.6%   Other 4.2%")),
                ),
        )
        .into_any_element()
}

fn docs() -> AnyElement {
    let nav = [
        ("Getting started", false),
        ("Installation", false),
        ("Your first window", false),
        ("Elements and layout", true),
        ("Styling", false),
        ("Text", false),
        ("Images", false),
        ("Input and focus", false),
        ("Animation", false),
        ("Testing", false),
        ("Platform notes", false),
    ];
    let logo = div()
        .flex()
        .items_center()
        .gap(px(8.))
        .child(mark(0x5c54e6, 26., 7.))
        .child(t(16., 0x111827, FontWeight::BOLD, "Quill docs"))
        .into_any_element();
    div()
        .size_full()
        .child(top_bar(logo, "Search the docs   ⌘K", vec![p(14., 0x4b5563, "Guides   API   Blog").into_any_element()]))
        .child(
            div()
                .flex()
                .child(
                    div()
                        .w(px(250.))
                        .h(px(840.))
                        .px(px(20.))
                        .pt(px(24.))
                        .border_r_1()
                        .border_color(c(0xe5e7eb))
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .child(div().pb(px(8.)).child(t(12., 0x6b7280, FontWeight::SEMIBOLD, "GUIDES")))
                        .children(nav.iter().map(|(l, on)| {
                            div()
                                .h(px(32.))
                                .px(px(10.))
                                .rounded(px(6.))
                                .flex()
                                .items_center()
                                .when(*on, |el| el.bg(c(0xeef0ff)))
                                .child(t(14., if *on { 0x4338ca } else { 0x374151 }, if *on { FontWeight::SEMIBOLD } else { FontWeight::NORMAL }, *l))
                        })),
                )
                .child(
                    div()
                        .w(px(680.))
                        .px(px(48.))
                        .pt(px(36.))
                        .flex()
                        .flex_col()
                        .gap(px(14.))
                        .child(p(13., 0x6b7280, "Guides  /  Layout"))
                        .child(t(34., 0x111827, FontWeight::BOLD, "Elements and layout"))
                        .child(p(16.5, 0x374151, "Every frame, Quill asks your views for a tree of elements, lays them out with flexbox and paints what changed. Elements are cheap: build them fresh each frame."))
                        .child(t(21., 0x111827, FontWeight::SEMIBOLD, "A first layout"))
                        .child(p(15.5, 0x374151, "Rows and columns are divs with flex set. Sizes come from content unless you fix them, and gaps keep spacing in one place."))
                        .child(
                            div().p(px(18.)).rounded(px(10.)).bg(c(0x0f172a)).font_family("Menlo").flex().flex_col().gap(px(3.))
                                .child(p(13., 0xc4b5fd, "fn render(&mut self) -> impl IntoElement {"))
                                .child(p(13., 0xe2e8f0, "    div().flex().gap(px(8.))"))
                                .child(p(13., 0xe2e8f0, "        .child(sidebar())"))
                                .child(p(13., 0xe2e8f0, "        .child(content())"))
                                .child(p(13., 0xc4b5fd, "}")),
                        )
                        .child(t(21., 0x111827, FontWeight::SEMIBOLD, "When layout is slow"))
                        .child(p(15.5, 0x374151, "Long lists should only build the rows you can see. Use a virtual list and give each row a fixed height so the toolkit can skip measuring."))
                        .child(
                            div().p(px(14.)).rounded(px(8.)).bg(c(0xfef9c3)).border_l_4().border_color(c(0xeab308))
                                .child(p(14.5, 0x713f12, "Note: text is measured once per frame and cached by content and width.")),
                        ),
                )
                .child(
                    div()
                        .flex_1()
                        .pt(px(36.))
                        .px(px(24.))
                        .flex()
                        .flex_col()
                        .gap(px(8.))
                        .child(t(12., 0x6b7280, FontWeight::SEMIBOLD, "ON THIS PAGE"))
                        .children(["A first layout", "Sizes", "Gaps and padding", "When layout is slow", "Next steps"].map(|l| p(13.5, 0x4b5563, l))),
                ),
        )
        .into_any_element()
}

fn wiki() -> AnyElement {
    let logo = div()
        .flex()
        .items_center()
        .gap(px(10.))
        .child(mark(0xdfe1e5, 34., 17.))
        .child(t(20., 0x202122, FontWeight::NORMAL, "Openpedia"))
        .into_any_element();
    div()
        .size_full()
        .child(top_bar(logo, "Search Openpedia", vec![p(14., 0x3366cc, "Log in").into_any_element()]))
        .child(
            div()
                .px(px(48.))
                .pt(px(22.))
                .flex()
                .flex_col()
                .gap(px(6.))
                .child(div().font_family("Georgia").child(t(32., 0x202122, FontWeight::NORMAL, "Lisbon")))
                .child(div().h(px(1.)).bg(c(0xa2a9b1)))
                .child(p(13., 0x54595d, "From Openpedia, the free encyclopedia"))
                .child(
                    div()
                        .flex()
                        .gap(px(28.))
                        .pt(px(8.))
                        .child(
                            div()
                                .flex_1().min_w_0().whitespace_normal()
                                .flex()
                                .flex_col()
                                .gap(px(12.))
                                .child(p(15., 0x202122, "Lisbon is the capital and largest city of Portugal, with about 550,000 people in the city proper and close to three million in the wider metropolitan area. It sits on seven hills along the north bank of the Tagus estuary."))
                                .child(p(15., 0x202122, "It is one of the oldest cities in Western Europe. After the great earthquake of 1755 much of the lower town was rebuilt on a regular grid, which still shapes its streets today."))
                                .child(div().font_family("Georgia").pt(px(6.)).child(t(23., 0x202122, FontWeight::NORMAL, "History")))
                                .child(div().h(px(1.)).bg(c(0xa2a9b1)))
                                .child(p(15., 0x202122, "Settlements on the site go back thousands of years. The city grew as a trading port, and in the fifteenth and sixteenth centuries it was the starting point of long sea voyages that linked Europe with Africa, Asia and the Americas."))
                                .child(div().font_family("Georgia").pt(px(6.)).child(t(23., 0x202122, FontWeight::NORMAL, "Geography")))
                                .child(div().h(px(1.)).bg(c(0xa2a9b1)))
                                .child(p(15., 0x202122, "The city has a mild climate with warm, dry summers and wet winters. Its old districts climb steep slopes, served by trams and funiculars.")),
                        )
                        .child(
                            div()
                                .w(px(300.))
                                .p(px(8.))
                                .border_1()
                                .border_color(c(0xa2a9b1))
                                .bg(c(0xf8f9fa))
                                .flex()
                                .flex_col()
                                .gap(px(6.))
                                .child(div().flex().justify_center().child(t(17., 0x202122, FontWeight::SEMIBOLD, "Lisbon")))
                                .child(image(&scene(284, 190, 7), 284., 190., 0.))
                                .child(p(12., 0x54595d, "The city from across the river at dusk"))
                                .children([("Country", "Portugal"), ("Founded", "before 1200 BC"), ("Area", "100 km²"), ("Population", "548,700"), ("Time zone", "UTC+0")].map(|(a, b)| {
                                    div().flex().py(px(3.)).border_t_1().border_color(c(0xeaecf0))
                                        .child(div().w(px(110.)).child(t(13., 0x202122, FontWeight::SEMIBOLD, a)))
                                        .child(p(13., 0x202122, b))
                                })),
                        ),
                ),
        )
        .into_any_element()
}

pub const LISTING: [(&str, &str, &str, f32, u32); 8] = [
    (
        "Bambino espresso machine, brushed steel",
        "$299",
        "$349",
        4.7,
        2140,
    ),
    ("Stilosa manual espresso maker", "$119", "", 4.2, 9800),
    ("Classic Pro espresso, polished", "$449", "", 4.6, 1320),
    ("Essential 3700 with steam wand", "$139", "$179", 4.3, 5200),
    ("Compact pod machine, matte black", "$89", "", 4.1, 12600),
    ("Picopresso travel espresso", "$129", "", 4.5, 2900),
    ("Barista Express with grinder", "$599", "$699", 4.6, 18400),
    ("Dual boiler espresso, walnut", "$1,890", "", 4.8, 310),
];

fn shop_logo() -> AnyElement {
    div()
        .flex()
        .items_center()
        .gap(px(8.))
        .child(mark(0x0b3d91, 28., 7.))
        .child(t(19., 0x0b3d91, FontWeight::BOLD, "Hearth & Home"))
        .into_any_element()
}

fn stars(r: f32, n: u32) -> Div {
    div()
        .flex()
        .gap(px(6.))
        .child(t(12.5, 0xd97706, FontWeight::SEMIBOLD, format!("★ {r:.1}")))
        .child(p(12.5, 0x6b7280, &format!("({n})")))
}

fn shop() -> AnyElement {
    div()
        .size_full()
        .child(top_bar(
            shop_logo(),
            "espresso machine",
            vec![p(14., 0x111827, "Account    Cart (2)").into_any_element()],
        ))
        .child(
            div()
                .flex()
                .child(
                    div()
                        .w(px(220.))
                        .px(px(28.))
                        .pt(px(24.))
                        .flex()
                        .flex_col()
                        .gap(px(10.))
                        .child(t(14., 0x111827, FontWeight::SEMIBOLD, "Price"))
                        .children(
                            ["Under $150", "$150 to $300", "$300 to $600", "Over $600"]
                                .map(|l| p(14., 0x374151, &format!("☐  {l}"))),
                        )
                        .child(div().pt(px(10.)).child(t(
                            14.,
                            0x111827,
                            FontWeight::SEMIBOLD,
                            "Type",
                        )))
                        .children(
                            ["Manual", "Semi-automatic", "Pod", "Super-automatic"]
                                .map(|l| p(14., 0x374151, &format!("☐  {l}"))),
                        )
                        .child(div().pt(px(10.)).child(t(
                            14.,
                            0x111827,
                            FontWeight::SEMIBOLD,
                            "Rating",
                        )))
                        .child(p(14., 0x374151, "☐  4 stars and up")),
                )
                .child(
                    div()
                        .flex_1()
                        .pt(px(22.))
                        .pr(px(28.))
                        .flex()
                        .flex_col()
                        .gap(px(14.))
                        .child(
                            div()
                                .flex()
                                .items_baseline()
                                .gap(px(10.))
                                .child(t(22., 0x111827, FontWeight::SEMIBOLD, "Espresso machines"))
                                .child(p(14., 0x6b7280, "1–24 of 318 results"))
                                .child(div().flex_1())
                                .child(p(14., 0x374151, "Sort by: Best selling ▾")),
                        )
                        .child(
                            div().flex().flex_wrap().gap(px(16.)).children(
                                LISTING
                                    .iter()
                                    .enumerate()
                                    .map(|(i, (title, price, was, r, n))| {
                                        div()
                                            .w(px(218.))
                                            .flex()
                                            .flex_col()
                                            .gap(px(6.))
                                            .child(
                                                div()
                                                    .h(px(200.))
                                                    .rounded(px(8.))
                                                    .bg(c(0xf6f6f7))
                                                    .flex()
                                                    .items_center()
                                                    .justify_center()
                                                    .child(image(
                                                        &product(i as u32),
                                                        170.,
                                                        170.,
                                                        0.,
                                                    )),
                                            )
                                            .child(t(14., 0x111827, FontWeight::MEDIUM, *title))
                                            .child(stars(*r, *n))
                                            .child(
                                                div()
                                                    .flex()
                                                    .items_baseline()
                                                    .gap(px(8.))
                                                    .child(t(
                                                        18.,
                                                        0x111827,
                                                        FontWeight::BOLD,
                                                        *price,
                                                    ))
                                                    .when(!was.is_empty(), |el| {
                                                        el.child(p(13., 0x9ca3af, was))
                                                    }),
                                            )
                                    }),
                            ),
                        ),
                ),
        )
        .into_any_element()
}

fn product_page() -> AnyElement {
    div()
        .size_full()
        .child(top_bar(shop_logo(), "Search everything", vec![p(14., 0x111827, "Account    Cart (2)").into_any_element()]))
        .child(div().px(px(40.)).pt(px(16.)).child(p(13., 0x6b7280, "Kitchen  /  Coffee  /  Espresso machines")))
        .child(
            div()
                .flex()
                .gap(px(40.))
                .px(px(40.))
                .pt(px(18.))
                .child(
                    div().flex().gap(px(12.))
                        .child(div().flex().flex_col().gap(px(10.)).children((0..4).map(|i| {
                            div().size(px(64.)).rounded(px(8.)).border_1().border_color(c(if i == 0 { 0x0b3d91 } else { 0xe5e7eb })).bg(c(0xf6f6f7)).flex().items_center().justify_center()
                                .child(image(&product(i), 50., 50., 0.))
                        })))
                        .child(
                            div().size(px(500.)).rounded(px(12.)).bg(c(0xf6f6f7)).flex().items_center().justify_center()
                                .child(image(&product(0), 420., 420., 0.)),
                        ),
                )
                .child(
                    div()
                        .flex_1()
                        .flex()
                        .flex_col()
                        .gap(px(12.))
                        .child(p(14., 0x0b3d91, "Brewline"))
                        .child(t(28., 0x111827, FontWeight::SEMIBOLD, "Bambino espresso machine, brushed steel"))
                        .child(stars(4.7, 2140))
                        .child(
                            div().flex().items_baseline().gap(px(10.)).pt(px(6.))
                                .child(t(34., 0x111827, FontWeight::BOLD, "$279"))
                                .child(p(16., 0x9ca3af, "$349"))
                                .child(t(14., 0xb91c1c, FontWeight::SEMIBOLD, "Save 20%")),
                        )
                        .child(p(14., 0x15803d, "In stock. Delivered Friday, Dec 19."))
                        .child(p(15., 0x374151, "Heats in three seconds and steams milk on its own. A 54 mm portafilter, a quiet pump and a small footprint for a narrow counter."))
                        .child(
                            div().flex().gap(px(10.)).pt(px(8.))
                                .child(div().px(px(22.)).h(px(46.)).rounded(px(23.)).bg(c(0x0b3d91)).flex().items_center().child(t(15., 0xffffff, FontWeight::SEMIBOLD, "Add to cart")))
                                .child(div().px(px(22.)).h(px(46.)).rounded(px(23.)).border_1().border_color(c(0x0b3d91)).flex().items_center().child(t(15., 0x0b3d91, FontWeight::SEMIBOLD, "Buy now"))),
                        )
                        .child(
                            div().pt(px(12.)).flex().flex_col().gap(px(6.))
                                .children([("Pressure", "15 bar"), ("Water tank", "1.9 l"), ("Weight", "3.2 kg"), ("Warranty", "2 years")].map(|(a, b)| {
                                    div().flex().py(px(6.)).border_b_1().border_color(c(0xf0f0f2))
                                        .child(div().w(px(140.)).child(p(14., 0x6b7280, a)))
                                        .child(t(14., 0x111827, FontWeight::MEDIUM, b))
                                })),
                        ),
                ),
        )
        .into_any_element()
}

pub const HEADLINES: [(&str, &str, &str); 7] = [
    (
        "City council approves a new tram line to the airport",
        "Local",
        "18 min",
    ),
    (
        "Chip makers report a strong quarter as demand for laptops returns",
        "Business",
        "42 min",
    ),
    (
        "A quiet winter: forecasters expect mild weeks ahead",
        "Weather",
        "1 h",
    ),
    ("The bakery that only opens at dawn", "Food", "2 h"),
    (
        "Researchers map the oldest streets beneath the river district",
        "Science",
        "3 h",
    ),
    (
        "Rail strike called off after late-night talks",
        "Local",
        "4 h",
    ),
    (
        "Five small museums worth a rainy afternoon",
        "Culture",
        "6 h",
    ),
];

fn news() -> AnyElement {
    let logo = div()
        .child(div().font_family("Georgia").child(t(
            26.,
            0x111111,
            FontWeight::BOLD,
            "The Morning Ledger",
        )))
        .into_any_element();
    div()
        .size_full()
        .child(top_bar(logo, "Search", vec![p(14., 0x111111, "Subscribe").into_any_element()]))
        .child(
            div().h(px(40.)).px(px(28.)).flex().items_center().gap(px(22.)).border_b_1().border_color(c(0xe5e5e5))
                .children(["Top stories", "Local", "Business", "Science", "Culture", "Food", "Weather"].map(|l| p(14., 0x333333, l))),
        )
        .child(
            div()
                .flex()
                .gap(px(28.))
                .px(px(28.))
                .pt(px(22.))
                .child(
                    div()
                        .w(px(560.))
                        .flex()
                        .flex_col()
                        .gap(px(10.))
                        .child(image(&scene(560, 315, 9), 560., 315., 4.))
                        .child(div().font_family("Georgia").child(t(28., 0x111111, FontWeight::BOLD, "Harbour towns brace for the busiest market week in a decade")))
                        .child(p(15.5, 0x444444, "Stall holders expect record crowds as the winter market returns to the waterfront, with longer hours and a new night ferry."))
                        .child(p(12.5, 0x777777, "By Inês Carvalho  ·  12 min ago")),
                )
                .child(
                    div()
                        .flex_1()
                        .flex()
                        .flex_col()
                        .child(t(12., 0xb00020, FontWeight::BOLD, "LATEST"))
                        .children(HEADLINES.iter().enumerate().map(|(i, (h, sec, age))| {
                            div()
                                .py(px(11.))
                                .flex()
                                .gap(px(12.))
                                .border_b_1()
                                .border_color(c(0xeeeeee))
                                .child(
                                    div().flex_1().flex().flex_col().gap(px(3.))
                                        .child(div().font_family("Georgia").child(t(17., 0x111111, FontWeight::SEMIBOLD, *h)))
                                        .child(p(12.5, 0x777777, &format!("{sec}  ·  {age}"))),
                                )
                                .when(i % 3 == 0, |el| el.child(image(&thumb(i as u32 + 4), 96., 64., 4.)))
                        })),
                ),
        )
        .into_any_element()
}

fn mail() -> AnyElement {
    let rows = [
        (
            "Ana Lima",
            "Thursday's review",
            "I moved the review to 3 pm. Can you bring the frame numbers from the new build?",
            "9:41",
            true,
        ),
        (
            "Hearth & Home",
            "Your order has shipped",
            "Your grinder is on its way and should arrive on Friday.",
            "9:12",
            true,
        ),
        (
            "Kenji Mori",
            "Re: text atlas sizes",
            "I tried 2048 and 4096; the bigger one wins only at very large zoom.",
            "8:30",
            true,
        ),
        (
            "Studio calendar",
            "Updated: design sync",
            "The weekly sync moves to the small room from next week.",
            "Yesterday",
            false,
        ),
        (
            "Northwind Air",
            "Your trip to Lisbon",
            "Check-in opens 24 hours before departure. Seat 14A is saved.",
            "Yesterday",
            false,
        ),
        (
            "Sara Okafor",
            "Photos from the workshop",
            "Here are the pictures from Saturday. The light was great.",
            "Mon",
            false,
        ),
        (
            "Bank of Avalon",
            "Your monthly statement",
            "Your December statement is ready to view.",
            "Mon",
            false,
        ),
        (
            "Lena Fischer",
            "Coffee next week?",
            "I'm in town from Tuesday. Would Wednesday morning work?",
            "Sun",
            false,
        ),
        (
            "Open Type Club",
            "Meetup: shaping for Arabic",
            "Join us on the 18th for a talk on joining and marks.",
            "Sat",
            false,
        ),
    ];
    let logo = div()
        .flex()
        .items_center()
        .gap(px(8.))
        .child(mark(0xd9443a, 28., 6.))
        .child(t(19., 0x202124, FontWeight::NORMAL, "Postbox"))
        .into_any_element();
    div()
        .size_full()
        .child(top_bar(
            logo,
            "Search mail",
            vec![mark(0xa78bfa, 32., 16.).into_any_element()],
        ))
        .child(
            div()
                .flex()
                .child(
                    div()
                        .w(px(220.))
                        .px(px(14.))
                        .pt(px(16.))
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .child(
                            div()
                                .mb(px(12.))
                                .px(px(18.))
                                .h(px(48.))
                                .rounded(px(16.))
                                .bg(c(0xc2e7ff))
                                .flex()
                                .items_center()
                                .child(t(14., 0x001d35, FontWeight::SEMIBOLD, "✎  Compose")),
                        )
                        .children(
                            [
                                ("Inbox", "3"),
                                ("Starred", ""),
                                ("Snoozed", ""),
                                ("Sent", ""),
                                ("Drafts", "2"),
                                ("Spam", ""),
                            ]
                            .iter()
                            .enumerate()
                            .map(|(i, (l, n))| {
                                div()
                                    .h(px(32.))
                                    .px(px(14.))
                                    .rounded(px(16.))
                                    .flex()
                                    .items_center()
                                    .when(i == 0, |el| el.bg(c(0xd3e3fd)))
                                    .child(div().flex_1().child(t(
                                        14.,
                                        0x202124,
                                        if i == 0 {
                                            FontWeight::SEMIBOLD
                                        } else {
                                            FontWeight::NORMAL
                                        },
                                        *l,
                                    )))
                                    .child(t(12.5, 0x202124, FontWeight::SEMIBOLD, *n))
                            }),
                        ),
                )
                .child(
                    div()
                        .flex_1()
                        .pr(px(16.))
                        .pt(px(8.))
                        .children(rows.iter().map(|(from, subject, snippet, when, unread)| {
                            let w = if *unread {
                                FontWeight::BOLD
                            } else {
                                FontWeight::NORMAL
                            };
                            div()
                                .h(px(44.))
                                .px(px(16.))
                                .flex()
                                .items_center()
                                .gap(px(14.))
                                .border_b_1()
                                .border_color(c(0xf1f3f4))
                                .when(!*unread, |el| el.bg(c(0xf6f8fc)))
                                .child(p(14., 0xc4c7c5, "☆"))
                                .child(div().w(px(170.)).child(t(14., 0x202124, w, *from)))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .overflow_hidden()
                                        .flex()
                                        .gap(px(6.))
                                        .child(t(14., 0x202124, w, *subject))
                                        .child(p(14., 0x5f6368, &format!("– {snippet}"))),
                                )
                                .child(t(12.5, 0x202124, w, *when))
                        })),
                ),
        )
        .into_any_element()
}
