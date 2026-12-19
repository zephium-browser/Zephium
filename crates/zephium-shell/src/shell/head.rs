//! The line of the canvas beside the field: where you are, and what can be
//! done with the open card. And how near the canvas is, at its foot.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, px, Anchor, AnyElement, AppContext as _, Bounds, Context, Div, InteractiveElement,
    IntoElement, ParentElement, Pixels, SharedString, Stateful, Styled, WindowControlArea,
};
use zephium_canvas::model::Camera;
use zephium_ui::parts::{
    Body, Button, ButtonKind, ButtonSize, Menu, MenuButton, MenuItem, Name, Opens, Private,
    Typed as _,
};
use zephium_ui::sign::Sign;
use zephium_ui::tokens::{radius, size, space, text, ActiveLook as _};

use super::flow::FlowIntent;
use super::side;
use super::{Chrome, Command, Shell};
use crate::model::CardKind;

/// The height of the line over an open card. The closed field hangs in it.
pub(super) fn bar() -> Pixels {
    size::field_bar() + space::s4()
}

impl Shell {
    /// How much of the sidebar is away.
    fn away(&self) -> f32 {
        1. - self.sidebar.value().clamp(0., 1.)
    }

    /// The room the window's own buttons take from the line, on the left and
    /// on the right.
    fn window_buttons(&self) -> (Pixels, Pixels) {
        match self.chrome {
            Chrome::Mac => (size::window_buttons() * self.away(), px(0.)),
            Chrome::Windows => (px(0.), size::caption_button() * 3. - size::rim()),
        }
    }

    /// The room the tools take at each end of the line, with the window's own
    /// buttons and the air before the field.
    pub(super) fn tools_room(&self) -> (Pixels, Pixels) {
        let (left, right) = self.window_buttons();
        let tools = size::control_m() * (4. + self.away());
        (
            left + tools + self.private_room() + space::s24(),
            right + size::control_m() * 4. + space::s24(),
        )
    }

    /// What "Private" takes of the line while the sidebar, which says it
    /// otherwise, is away.
    fn private_room(&self) -> Pixels {
        if self.store.link.private {
            size::control_m() * 2.5 * self.away()
        } else {
            px(0.)
        }
    }

    /// What the field leaves free on each side while it is closed. The same
    /// in every place, so it never changes its width between them.
    pub(super) fn beside(&self) -> Pixels {
        let (left, right) = self.tools_room();
        left.max(right)
    }

    /// The line itself, in the canvas's own coordinates.
    pub(super) fn render_head(
        &mut self,
        well: Bounds<Pixels>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let away = self.away();
        let (left, right) = self.window_buttons();
        let shell = cx.weak_entity();
        let tool = |id: &'static str, sign: Sign, name: &'static str, command: Command| {
            let shell = shell.clone();
            Button::icon(id, sign, name).on_press(move |window, cx| {
                let _ = shell.update(cx, |this, cx| this.command(command, window, cx));
            })
        };
        let private = self.private_room();
        let show = (away > 0.).then(|| {
            div()
                .flex_none()
                .mr(-size::control_m() * (1. - away))
                .opacity(away)
                .child(
                    tool(
                        "show-sidebar",
                        Sign::Sidebar,
                        "Show sidebar",
                        Command::Sidebar,
                    )
                    .help_keys(self.shortcut("sidebar.toggleCompact")),
                )
        });
        let line = || {
            div()
                .id("head")
                .absolute()
                .top_0()
                .left_0()
                .w(well.size.width)
                .h(size::field_bar())
                .pl(space::s8() + left)
                .pr(space::s8() + right)
                .flex()
                .items_center()
                .map(|el| side::drag_area(el, self.chrome))
                .children(show)
                .children((private > px(0.)).then(|| {
                    div()
                        .flex_none()
                        .w(private)
                        .overflow_hidden()
                        .opacity(away)
                        .child(Private::new())
                }))
        };
        if self.places.open.is_some() {
            return line();
        }
        // What belongs to the canvas goes as a card comes to the front, and
        // what belongs to its page comes once it is there.
        let beside = self.beside_card(cx);
        let mut head = line();
        if beside > 0. {
            // An empty canvas says where you are in its middle.
            // The open field is wider, and the name gives way to it.
            let open = size::field_open().min(well.size.width - space::s32() * 2.);
            let closed = size::field_closed();
            let field = closed + (open - closed).max(px(0.)) * self.field_part();
            let room = (well.size.width - field) / 2. - left - space::s24();
            let room = room - size::control_m() * away - private;
            // Less than this says nothing.
            let fits = room > size::control_l() * 2.;
            let name = (fits && self.dock.target() > 0.5).then(|| self.workspace_name());
            head = head.children(name.map(|name| {
                div()
                    .opacity(beside)
                    .min_w_0()
                    .max_w(room)
                    .px(space::s8())
                    .py(space::s4())
                    .ml(-space::s2())
                    // Cards that pass beneath it don't run into it.
                    .rounded(radius::row())
                    .bg(cx.look().tone.well)
                    .step(text::title())
                    .text_color(cx.look().ink.primary)
                    .child(Name::new(name))
            }));
        }
        let shown = self.top.value().clamp(0., 1.);
        let card = self.front_card().and_then(|id| Some((id, self.card(id)?)));
        let Some((id, card)) = card.filter(|_| shown > 0.) else {
            return head;
        };
        let page = matches!(card.kind, CardKind::Page(_));
        let info = self.page_state(id).cloned().unwrap_or_default();
        let pointing = self.flow.grab.is_some() || self.connected.workflow.pointing;
        let flow = |id: &'static str, sign: Sign, name: &'static str, intent: FlowIntent| {
            let shell = shell.clone();
            Button::icon(id, sign, name).on_press(move |_, cx| {
                let _ = shell.update(cx, |this, cx| this.flow_intent(intent.clone(), cx));
            })
        };
        let tools = div()
            .absolute()
            .inset_0()
            .pl(space::s8() + left + size::control_m() * away + private)
            .pr(space::s8() + right)
            .flex()
            .items_center()
            .opacity(shown)
            .child(
                tool(
                    "to-canvas",
                    Sign::Canvas,
                    "Back to the canvas",
                    Command::Escape,
                )
                .help_keys("Esc"),
            )
            .when(page, |el| {
                el.child(
                    tool("back", Sign::Back, "Back", Command::Back)
                        .help_keys(self.shortcut("nav.back"))
                        .disabled(!info.back),
                )
                .child(
                    tool("forward", Sign::Forward, "Forward", Command::Forward)
                        .help_keys(self.shortcut("nav.forward"))
                        .disabled(!info.forward),
                )
                .child(if info.loading {
                    tool(
                        "stop-loading",
                        Sign::Close,
                        "Stop loading",
                        Command::StopLoading,
                    )
                } else {
                    tool("reload", Sign::Reload, "Reload", Command::Reload)
                        .help_keys(self.shortcut("nav.reload"))
                })
            })
            .child(div().flex_1())
            .when(self.front.beside.is_some(), |el| {
                el.child(tool("alone", Sign::Split, "Only this page", Command::SideBySide).on(true))
            })
            .when(page && !pointing, |el| {
                el.when(self.flow.recorder.is_none(), |el| {
                    el.child(flow(
                        "record-page",
                        Sign::Record,
                        "Record a workflow here",
                        FlowIntent::Record,
                    ))
                })
                .child(flow(
                    "grab-page",
                    Sign::Crop,
                    "Take a piece of this page",
                    FlowIntent::Grab,
                ))
            })
            .children(page.then(|| self.page_menu(cx)));
        head.child(tools)
    }

    /// The name of the open workspace, as the sidebar says it.
    pub(super) fn workspace_name(&self) -> SharedString {
        let current = &self.store.state.canvas.workspace;
        if current.name.is_empty()
            && let Some((_, name)) = self.workspace_names().find(|(w, _)| w.id == current.id)
        {
            return name;
        }
        self.name_of(&current.into())
    }

    /// How near the canvas is, and the ways to see more or less of it.
    pub(super) fn render_zoom(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let beside = self.beside_card(cx);
        if beside <= 0.
            || self.places.open.is_some()
            || self.dock.target() < 0.5 && !self.is_today()
        {
            return None;
        }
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
        let button = Opens::new(
            "zoom-opens",
            move |open, key| ZoomTrigger(Zoom { percent, open, key }),
            Body::Menu(menu),
        )
        .anchor(Anchor::BottomRight);
        Some(
            div()
                .absolute()
                .right(space::s16())
                .bottom(space::s16())
                .occlude()
                .opacity(beside)
                .child(button)
                .into_any_element(),
        )
    }
}

/// The rim over the canvas moves the window.
pub(super) fn rim(chrome: Chrome) -> impl IntoElement {
    let rim = div()
        .id("rim")
        .absolute()
        .top_0()
        .left_0()
        .right_0()
        .h(size::rim());
    match chrome {
        Chrome::Windows => rim.window_control_area(WindowControlArea::Drag),
        Chrome::Mac => side::drag_area(rim, chrome),
    }
}

#[derive(IntoElement)]
struct ZoomTrigger(Zoom);

impl gpui::RenderOnce for ZoomTrigger {
    fn render(self, _: &mut gpui::Window, cx: &mut gpui::App) -> impl IntoElement {
        cx.new(|_| self.0).cached(
            gpui::StyleRefinement::default()
                .w(size::control_s() * 3. + space::s8())
                .h(size::control_s()),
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
        div().size_full().flex().justify_end().child(
            MenuButton::new("zoom", format!("{}%", self.percent.read(cx)))
                .size(ButtonSize::Small)
                .kind(ButtonKind::Usual)
                .open(self.open)
                .on_press(move |window, cx| key(window, cx)),
        )
    }
}
