//! The look of Zephium 2.0, every part and surface in light and dark.
//!
//! `cargo run -p zephium-ui --example gallery` opens a window.
//! `cargo run -p zephium-ui --example gallery -- --render <dir>` writes PNG
//! files through the headless renderer and opens nothing.

mod parts;
mod sample;
mod surfaces;

use std::path::PathBuf;

use gpui::prelude::FluentBuilder as _;
use gpui::*;
use gpui_component::input::InputState;
use zephium_ui::style::TextStyled;
use zephium_ui::{look::space, look::text, ActiveLook, Appearance, Button, ButtonKind, ButtonSize};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    Language,
    Parts,
    Workspace,
    Cards,
    MoreCards,
    OpenCard,
    Field,
    Narrow,
}

impl Page {
    const ALL: [Page; 8] = [
        Page::Language,
        Page::Parts,
        Page::Workspace,
        Page::Cards,
        Page::MoreCards,
        Page::OpenCard,
        Page::Field,
        Page::Narrow,
    ];
    fn name(self) -> &'static str {
        match self {
            Page::Language => "language",
            Page::Parts => "parts",
            Page::Workspace => "workspace",
            Page::Cards => "cards",
            Page::MoreCards => "more-cards",
            Page::OpenCard => "open-card",
            Page::Field => "field",
            Page::Narrow => "narrow",
        }
    }
    fn size(self) -> Size<Pixels> {
        match self {
            Page::Language => size(px(1280.), px(980.)),
            Page::Parts => size(px(1560.), px(1160.)),
            Page::Workspace => size(px(1440.), px(900.)),
            Page::Cards => size(px(1440.), px(1000.)),
            Page::MoreCards => size(px(1440.), px(1120.)),
            Page::OpenCard => size(px(1280.), px(820.)),
            Page::Field => size(px(1336.), px(1150.)),
            Page::Narrow => size(px(760.), px(820.)),
        }
    }
}

pub struct Inputs {
    pub plain: Entity<InputState>,
    pub filled: Entity<InputState>,
    pub invalid: Entity<InputState>,
    pub field: Entity<InputState>,
    pub agent: Entity<InputState>,
}

impl Inputs {
    fn new(window: &mut Window, cx: &mut App) -> Self {
        Self {
            plain: cx.new(|cx| InputState::new(window, cx).placeholder("Name this workspace")),
            filled: cx.new(|cx| InputState::new(window, cx).default_value("The video about GPUI")),
            invalid: cx.new(|cx| InputState::new(window, cx).default_value("gpui video/intro")),
            field: cx.new(|cx| InputState::new(window, cx).default_value("gpui")),
            agent: cx.new(|cx| {
                InputState::new(window, cx)
                    .default_value("Make a short intro animation for the GPUI video")
            }),
        }
    }
}

struct Gallery {
    page: Page,
    inputs: Inputs,
    interactive: bool,
}

impl Render for Gallery {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.look().palette;
        let body = match self.page {
            Page::Language => parts::language(cx).into_any_element(),
            Page::Parts => parts::parts(&self.inputs, cx).into_any_element(),
            Page::Workspace => surfaces::workspace(&self.inputs, false, cx).into_any_element(),
            Page::Cards => surfaces::cards(0, cx).into_any_element(),
            Page::MoreCards => surfaces::cards(1, cx).into_any_element(),
            Page::OpenCard => surfaces::open_card(cx).into_any_element(),
            Page::Field => surfaces::field_states(&self.inputs, cx).into_any_element(),
            Page::Narrow => surfaces::workspace(&self.inputs, true, cx).into_any_element(),
        };
        let _ = window;
        div()
            .size_full()
            .bg(p.ground)
            .text_color(p.ink)
            .ui_font()
            .flex()
            .flex_col()
            .when(self.interactive, |el| {
                let entity = cx.entity();
                el.child(
                    div()
                        .flex()
                        .gap(space::S2)
                        .p(space::S3)
                        .bg(p.chrome)
                        .border_b_1()
                        .border_color(p.line)
                        .text_step(text::SMALL)
                        .children(Page::ALL.into_iter().map(|page| {
                            let entity = entity.clone();
                            Button::new(page.name(), page.name())
                                .size(ButtonSize::Small)
                                .kind(ButtonKind::Ghost)
                                .selected(page == self.page)
                                .on_click(move |_, cx| {
                                    entity.update(cx, |g, cx| {
                                        g.page = page;
                                        cx.notify();
                                    })
                                })
                        }))
                        .child(div().flex_1())
                        .child(
                            Button::new("appearance", "Light / dark")
                                .size(ButtonSize::Small)
                                .on_click(|window, cx| {
                                    let next = if cx.look().is_dark() {
                                        Appearance::Light
                                    } else {
                                        Appearance::Dark
                                    };
                                    zephium_ui::theme::install(next, cx);
                                    window.refresh();
                                }),
                        ),
                )
            })
            .child(div().flex_1().min_h_0().child(body))
    }
}

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    match args.iter().position(|a| a == "--render") {
        Some(i) => {
            let dir = args
                .get(i + 1)
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from("gallery-png"));
            let only = args.get(i + 2).cloned();
            render(&dir, only.as_deref())
        }
        None => {
            run_window();
            Ok(())
        }
    }
}

fn run_window() {
    gpui_platform::application()
        .with_assets(zephium_ui::Assets)
        .run(|cx| {
            gpui_component::init(cx);
            zephium_ui::theme::install(Appearance::Light, cx);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::centered(None, size(px(1440.), px(940.)), cx)),
                ..Default::default()
            };
            cx.open_window(options, |window, cx| {
                let inputs = Inputs::new(window, cx);
                cx.new(|_| Gallery {
                    page: Page::Workspace,
                    inputs,
                    interactive: true,
                })
            })
            .detach();
            cx.activate(true);
        });
}

fn render(dir: &std::path::Path, only: Option<&str>) -> anyhow::Result<()> {
    std::fs::create_dir_all(dir)?;
    for page in Page::ALL {
        if only.is_some_and(|o| o != page.name()) {
            continue;
        }
        for appearance in [Appearance::Light, Appearance::Dark] {
            let mut cx = HeadlessAppContext::with_platform(
                gpui_platform::current_text_system(),
                std::sync::Arc::new(zephium_ui::Assets),
                gpui_platform::current_headless_renderer,
            );
            cx.update(|cx| {
                gpui_component::init(cx);
                zephium_ui::theme::install(appearance, cx);
            });
            let handle = cx.open_window(page.size(), |window, cx| {
                let inputs = Inputs::new(window, cx);
                cx.new(|_| Gallery {
                    page,
                    inputs,
                    interactive: false,
                })
            })?;
            for _ in 0..3 {
                cx.run_until_parked();
                cx.update_window(handle.into(), |_, window, cx| window.draw(cx).clear(cx))?;
            }
            let image = cx.capture_screenshot(handle.into())?;
            let suffix = if appearance == Appearance::Dark {
                "dark"
            } else {
                "light"
            };
            let path = dir.join(format!("{}-{}.png", page.name(), suffix));
            image.save(&path)?;
            println!("{}", path.display());
        }
    }
    Ok(())
}
