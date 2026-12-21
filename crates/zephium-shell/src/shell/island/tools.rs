//! What the island holds at rest: choosing or moving the canvas, adding to
//! it, asking an agent, and how near the canvas is.

use gpui::{
    div, Anchor, Context, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled,
};
use zephium_canvas::model::Camera;
use zephium_ui::parts::{Body, Button, ButtonKind, ButtonSize, Menu, MenuButton, MenuItem};
use zephium_ui::sign::Sign;
use zephium_ui::tokens::{line, radius, size, space, ActiveLook as _};

use crate::shell::field::Pick;
use crate::shell::Shell;

impl Shell {
    /// Choosing things on the canvas, or moving it by hand.
    pub(super) fn pointer(&self, cx: &Context<Self>) -> Button {
        let hand = self.island.hand;
        let (sign, action) = if hand {
            (Sign::Hand, "Switch to selection")
        } else {
            (Sign::Pointer, "Switch to the hand")
        };
        Button::icon("pointer-mode", sign, action)
            .help_keys("Space")
            .on_press(self.on_shell(cx, move |s, _, cx| {
                s.island.hand = !hand;
                s.canvas.update(cx, |canvas, cx| canvas.set_hand(!hand, cx));
                cx.notify()
            }))
    }

    pub(super) fn adds(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let item = |id: &'static str, name: &'static str, sign, pick: fn() -> Pick| {
            MenuItem::new(id, name)
                .sign(sign)
                .on_press(self.on_shell(cx, move |this, window, cx| this.pick(pick(), window, cx)))
        };
        let mut items = vec![item("island-note", "A note", Sign::Note, || {
            Pick::Note(String::new())
        })];
        if !self.store.link.private {
            items.push(item("island-workflow", "A workflow", Sign::Record, || {
                Pick::Record
            }));
        }
        self.opens(
            "island-adds",
            |open, key| {
                Button::icon("island-add", Sign::Add, "Add")
                    .on(open)
                    .on_press(move |window, cx| key(window, cx))
            },
            Body::Menu(Menu::new("island-add-menu", size::menu_choices()).group(items)),
        )
        .anchor(Anchor::BottomLeft)
    }

    /// Drafts stay on the canvas. No local process is started or given access.
    pub(super) fn coding_tools(&self, cx: &Context<Self>) -> impl IntoElement {
        let look = cx.look();
        let mut group = div()
            .flex()
            .flex_none()
            .items_center()
            .rounded(radius::row())
            .bg(look.fill.quiet_hover)
            .p(space::s2());
        for (i, (name, sign)) in crate::shell::places::CODING.into_iter().enumerate() {
            if i > 0 {
                group = group.child(div().w(line::edge()).h(size::icon_s()).bg(look.guide))
            }
            group = group.child(
                Button::icon(("coding-agent", i), sign, name)
                    .on(self.places.open == Some(crate::shell::places::Panel::Brief)
                        && self.places.coder == i)
                    .on_press(self.on_shell(cx, move |s, _, cx| {
                        s.places.coder = i;
                        s.show_panel(Some(crate::shell::places::Panel::Brief), cx);
                        cx.notify()
                    })),
            );
        }
        group
    }

    /// How near the canvas is, and the ways to see more or less of it.
    pub(super) fn nearness(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let percent = self.projection.percent.clone();
        let shell = cx.weak_entity();
        let item =
            |id: &'static str, name: &'static str, act: fn(&mut Shell, &mut Context<Shell>)| {
                let shell = shell.clone();
                MenuItem::new(id, name).on_press(move |_, cx| {
                    let _ = shell.update(cx, act);
                })
            };
        let levels = [50, 75, 100, 125, 150, 200]
            .into_iter()
            .enumerate()
            .map(|(i, n)| {
                let level = MenuItem::new(("scale", i), format!("{n}%")).on_press(self.on_shell(
                    cx,
                    move |s, _, cx| {
                        s.canvas.update(cx, |canvas, cx| {
                            canvas.touch();
                            canvas
                                .glide(Camera::new(canvas.camera().center, f32::from(n) / 100.), cx)
                        })
                    },
                ));
                if *percent.read(cx) == n {
                    level.ticked()
                } else {
                    level
                }
            })
            .collect();
        let menu = Menu::new("zoom-menu", size::menu_choices())
            .titled(
                "Canvas",
                vec![
                    item("whole", "Fit everything", |s, cx| s.show_all(cx))
                        .sign(Sign::Canvas)
                        .keys(self.shortcut("zoom.reset")),
                    item("nearer", "Zoom in", |s, cx| s.zoom_by(1.25, cx))
                        .sign(Sign::Add)
                        .keys(self.shortcut("zoom.in")),
                    item("farther", "Zoom out", |s, cx| s.zoom_by(0.8, cx))
                        .sign(Sign::Minus)
                        .keys(self.shortcut("zoom.out")),
                ],
            )
            .titled("Zoom level", levels);
        self.opens(
            "zoom-opens",
            move |open, key| ZoomTrigger(Zoom { percent, open, key }),
            Body::Menu(menu),
        )
        .anchor(Anchor::BottomRight)
    }
}

/// It is drawn again by itself as the canvas grows and shrinks, so nothing
/// around it is.
#[derive(IntoElement)]
struct ZoomTrigger(Zoom);

impl gpui::RenderOnce for ZoomTrigger {
    fn render(self, w: &mut gpui::Window, cx: &mut gpui::App) -> impl IntoElement {
        // Keep hover state while the menu animates under a stationary pointer.
        let id = ("zoom-trigger", usize::from(self.0.open));
        w.use_keyed_state(id, cx, |_, _| self.0).cached(
            gpui::StyleRefinement::default()
                .w(size::control_s() * 3.)
                .h(size::control_m()),
        )
    }
}

struct Zoom {
    percent: gpui::Entity<u16>,
    open: bool,
    key: zephium_ui::parts::Handler,
}

impl gpui::Render for Zoom {
    fn render(&mut self, _: &mut gpui::Window, cx: &mut Context<Self>) -> impl IntoElement {
        let key = self.key.clone();
        div()
            .id("zoom-help")
            .tooltip(|_, cx| zephium_ui::parts::Tooltip::new("Canvas zoom").view(cx))
            .size_full()
            .flex()
            .items_center()
            .justify_end()
            .pr(space::s2())
            .child(
                MenuButton::new("zoom", format!("{}%", self.percent.read(cx)))
                    .size(ButtonSize::Small)
                    .kind(ButtonKind::Bare)
                    .open(self.open)
                    .on_press(move |window, cx| key(window, cx)),
            )
    }
}
