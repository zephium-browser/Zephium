//! What the island holds at rest: choosing or moving the canvas, adding to
//! it, asking an agent, and how near the canvas is.

use gpui::{div, Anchor, AppContext as _, Context, IntoElement, ParentElement, Styled};
use zephium_canvas::model::Camera;
use zephium_ui::maker::MakerMark;
use zephium_ui::parts::{Body, Button, ButtonKind, ButtonSize, Menu, MenuButton, MenuItem, Opens};
use zephium_ui::sign::Sign;
use zephium_ui::tokens::{size, space};

use crate::shell::field::Pick;
use crate::shell::Shell;

impl Shell {
    /// Choosing things on the canvas, or moving it by hand.
    pub(super) fn pointers(&self, cx: &mut Context<Self>) -> [Button; 2] {
        let hand = self.island.hand;
        let tool = |id, sign, name: &'static str, to: bool, cx: &mut Context<Self>| {
            Button::icon(id, sign, name)
                .on(hand == to)
                .on_press(self.on_shell(cx, move |this, _, cx| {
                    this.island.hand = to;
                    this.canvas.update(cx, |canvas, cx| canvas.set_hand(to, cx));
                    cx.notify();
                }))
        };
        [
            tool("tool-select", Sign::Pointer, "Select", false, cx),
            tool("tool-hand", Sign::Hand, "Move the canvas", true, cx).help_keys("Space"),
        ]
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
        Opens::new(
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

    /// The field, ready to ask an agent.
    pub(super) fn asks(&self, cx: &mut Context<Self>) -> Button {
        Button::icon("island-agent", Sign::Agent, "Ask an agent").on_press(self.on_shell(
            cx,
            |this, window, cx| {
                this.new_field(window, cx);
                this.field.agent = Some(true);
                this.suggest(cx);
            },
        ))
    }

    /// The coding agents of this computer, joined to one. It opens the choice
    /// of who is told what to do.
    pub(super) fn starts(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        use crate::shell::sessions::known;
        let all = &self.working.installed;
        if all.is_empty() {
            return None;
        }
        let begun = self.working.new.as_ref().map(|n| &n.provider);
        let makers: Vec<_> = all.iter().map(|p| known(p).0).take(4).collect();
        let items = all.iter().enumerate().map(|(i, provider)| {
            let (maker, who) = known(provider);
            let item = MenuItem::new(("island-start", i), who)
                .lead(MakerMark::new(maker).size(size::icon_s()));
            let chosen = begun == Some(provider);
            let provider = provider.clone();
            let item = item.on_press(self.on_shell(cx, move |s, w, cx| {
                s.begin_session(provider.clone(), w, cx);
            }));
            if chosen {
                item.ticked()
            } else {
                item
            }
        });
        let items = items.collect();
        let on = begun.is_some();
        let mut menu = Menu::new("island-start-menu", size::menu_choices()).group(items);
        let earlier = self.earlier_sessions(cx);
        if !earlier.is_empty() {
            menu = menu.titled("Put away", earlier);
        }
        Some(
            Opens::new(
                "island-starts",
                move |open, key| {
                    Button::icon("island-start", Sign::Agent, "Coding agents")
                        .makers(makers.clone())
                        .on(open || on)
                        .on_press(move |window, cx| key(window, cx))
                },
                Body::Menu(menu),
            )
            .anchor(Anchor::BottomLeft),
        )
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
        let menu = Menu::new("zoom-menu", size::menu_wide()).group(vec![
            item("nearer", "Nearer", |this, cx| this.zoom_by(1.25, cx))
                .keys(self.shortcut("zoom.in")),
            item("farther", "Farther", |this, cx| this.zoom_by(0.8, cx))
                .keys(self.shortcut("zoom.out")),
            item("natural", "100%", |this, cx| {
                this.canvas.update(cx, |canvas, cx| {
                    canvas.glide(Camera::new(canvas.camera().center, 1.), cx)
                })
            }),
            item("whole", "Everything", |this, cx| this.show_all(cx))
                .keys(self.shortcut("zoom.reset")),
        ]);
        Opens::new(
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
    fn render(self, _: &mut gpui::Window, cx: &mut gpui::App) -> impl IntoElement {
        cx.new(|_| self.0).cached(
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
