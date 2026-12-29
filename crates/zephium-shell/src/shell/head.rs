//! The line of the canvas beside the field: where you are, and what can be
//! done with the open card.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, px, Bounds, Context, Div, InteractiveElement, IntoElement, ParentElement, Pixels,
    SharedString, Stateful, Styled, WindowControlArea,
};
use zephium_ui::parts::{Button, Name, Private, Typed as _};
use zephium_ui::sign::Sign;
use zephium_ui::tokens::{size, space, text, ActiveLook as _};

use super::side;
use super::{Chrome, Command, Shell};
use crate::model::CardKind;

/// The height of the line over an open card. The closed field hangs in it.
pub(super) fn bar() -> Pixels {
    size::field_bar() + space::s4()
}

impl Shell {
    /// How much of the card at the left is away.
    fn away(&self) -> f32 {
        1. - self.tools.kept.part()
    }

    /// The room the window's own buttons and the agent's face take from the
    /// line, on the left and on the right.
    fn window_buttons(&self) -> (Pixels, Pixels) {
        let (well, width) = (self.well(), px(self.size.0));
        let right = well.right() - self.captions_at(width);
        (
            (self.tools.corner - well.left()).max(px(0.)),
            right.max(self.face_room(well.right(), width)).max(px(0.)),
        )
    }

    /// Where the corners of the canvas end that belong to the window's own
    /// buttons.
    pub(super) fn cut_corners(&self) -> (Option<Pixels>, Option<Pixels>) {
        let well = self.seen();
        let captions = self.captions_at(px(self.size.0));
        (
            Some(self.tools.corner).filter(|&end| end > well.left()),
            Some(captions).filter(|&at| at < well.right()),
        )
    }

    /// The room the tools take at each end of the line, with the window's own
    /// buttons and the air before the field.
    pub(super) fn tools_room(&self) -> (Pixels, Pixels) {
        let (left, right) = self.window_buttons();
        (
            left + size::control_m() * 4. + self.private_room() + space::s24(),
            right + size::control_m() * (2. + self.media_count() as f32) + space::s24(),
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
        let media = self.media_buttons(cx);
        let width = size::control_m() * self.media_count() as f32;
        let line =
            || {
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
                    .children(media.map(|controls| {
                        div().absolute().right(right + space::s8()).child(controls)
                    }))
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
            let field = zephium_ui::parts::field::closed(well.size.width, self.beside());
            let room = (well.size.width - field) / 2. - left - space::s24();
            let room = room - private;
            // Less than this says nothing.
            let fits = room > size::control_l() * 2.;
            let over = self.session_layer.read(cx).whole.is_some();
            let mut name =
                (fits && !over && self.dock.target() > 0.5).then(|| self.workspace_name());
            let pad = space::s8();
            let step = text::title();
            // Alone it goes on until just before the field.
            let mut across = room + space::s16();
            let mut stands = None;
            // The words leave as soon as the field begins to open.
            let quiet = (1. - self.field_part() * 4.).clamp(0., 1.);
            if let Some(name) = name.as_mut().filter(|_| quiet > 0.) {
                let whole = Name::seen(name, step, Pixels::MAX, cx).1 + pad * 2.;
                if let Some((words, el)) = self.standing_short(room, whole, cx) {
                    // They follow the last word that is seen of it.
                    let (seen, wide) = Name::seen(name, step, room - words - pad * 2., cx);
                    (*name, across) = (seen, wide + pad * 2.);
                    stands = Some(div().flex_none().opacity(beside * quiet).child(el));
                }
            }
            // The name itself goes as the field comes over it.
            let clear = name.as_ref().map_or(1., |name| {
                let words = Name::seen(name, step, Pixels::MAX, cx)
                    .1
                    .min(across - pad * 2.);
                let ends = well.left() + space::s8() + left + private + pad + words;
                match self.field_bounds {
                    field if field.is_empty() => 1.,
                    field => ((field.left() - ends) / space::s8()).clamp(0., 1.),
                }
            });
            if name.is_some() {
                head = head.bg(cx.look().tone.well.opacity(beside));
            }
            // What stands beside the name takes of its room, not of the field's.
            let mut names = div().flex().items_center().min_w_0().max_w(room);
            names = names.children(name.map(|name| {
                div()
                    .opacity(beside * clear)
                    .min_w_0()
                    .max_w(across)
                    .px(pad)
                    .py(space::s4())
                    .ml(-space::s2())
                    .step(step)
                    .text_color(cx.look().ink.primary)
                    .child(Name::new(name))
            }));
            if over && self.dock.target() > 0.5 {
                names = names.child(
                    tool(
                        "from-session",
                        Sign::Canvas,
                        "Back to the canvas",
                        Command::Escape,
                    )
                    .help_keys("Esc"),
                );
            }
            head = head.child(names).children(stands);
        }
        let shown = self.top.value().clamp(0., 1.);
        let card = self.front_card().and_then(|id| Some((id, self.card(id)?)));
        let Some((id, card)) = card.filter(|_| shown > 0.) else {
            return head;
        };
        let page = matches!(card.kind, CardKind::Page(_));
        let info = self.page_state(id).cloned().unwrap_or_default();
        // One the field comes over is gone before it is cut.
        let from = well.left() + space::s8() + left + private;
        let field = match self.field_bounds {
            field if field.is_empty() => well.right(),
            field => field.left(),
        };
        let clear = move |n: f32, el: Button| {
            let ends = from + size::control_m() * n;
            let seen = ((field - ends) / space::s8()).clamp(0., 1.);
            div()
                .flex_none()
                .size(size::control_m())
                .when(seen > 0., |place| place.opacity(seen).child(el))
        };
        let tools = div()
            .absolute()
            .inset_0()
            .pl(space::s8() + left + private)
            .pr(space::s8() + right + width)
            .flex()
            .items_center()
            .opacity(shown)
            .child(clear(
                1.,
                tool(
                    "to-canvas",
                    Sign::Canvas,
                    "Back to the canvas",
                    Command::Escape,
                )
                .help_keys("Esc"),
            ))
            .when(page, |el| {
                el.child(clear(
                    2.,
                    tool("back", Sign::Back, "Back", Command::Back)
                        .help_keys(self.shortcut("nav.back"))
                        .disabled(!self.can_travel(id, false, info.back)),
                ))
                .child(clear(
                    3.,
                    tool("forward", Sign::Forward, "Forward", Command::Forward)
                        .help_keys(self.shortcut("nav.forward"))
                        .disabled(!self.can_travel(id, true, info.forward)),
                ))
                .child(clear(
                    4.,
                    if info.loading {
                        tool(
                            "stop-loading",
                            Sign::Close,
                            "Stop loading",
                            Command::StopLoading,
                        )
                        .help_keys(self.shortcut("nav.stop"))
                    } else {
                        tool("reload", Sign::Reload, "Reload", Command::Reload)
                            .help_keys(self.shortcut("nav.reload"))
                    },
                ))
            })
            .child(div().flex_1())
            .when(page, |el| {
                el.child(
                    tool(
                        "side-by-side",
                        Sign::Split,
                        "Side by side",
                        Command::SideBySide,
                    )
                    .on(self.front.beside.is_some())
                    .help_keys(self.shortcut("split.choose")),
                )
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
