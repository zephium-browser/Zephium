//! The place of the agent: its face at the right end of the bar, and the room
//! beside the page where it answers. The face never moves, so the same spot
//! that opens its place closes it.

use gpui::{
    div, point, px, AnyElement, Bounds, Context, Focusable as _, InteractiveElement, IntoElement,
    ParentElement, Pixels, StatefulInteractiveElement as _, Styled, Window,
};
use zephium_ui::parts::tools as kit;
use zephium_ui::parts::{Button, Typed as _};
use zephium_ui::sign::Sign;
use zephium_ui::tokens::{size, space, text, ActiveLook as _};

use super::tools::{passes, untouched};
use super::{Chrome, Place, Shell};

/// The least a page keeps beside it. In a smaller window the page stays as
/// wide as it is and is seen less far.
const PAGE: f32 = 480.;

/// The room the card takes with its air.
fn room() -> Pixels {
    size::agent() + size::rim()
}

impl Shell {
    /// The agent's card is out, or on its way.
    pub(super) fn aside_out(&self) -> bool {
        self.tools.aside.heads_open()
    }

    /// Whether the card stands beside the page rather than over it.
    fn stands_aside(&self) -> bool {
        let kept = (size::card() + size::rim()) * self.tools.kept.goal();
        px(self.size.0) - size::tools() - size::rim() - kept - room() >= px(PAGE)
    }

    /// How much of the window the card takes from the page.
    pub(super) fn aside_part(&self) -> f32 {
        if self.stands_aside() {
            self.tools.aside.part()
        } else {
            0.
        }
    }

    /// The same once everything lies still.
    pub(super) fn aside_goal(&self) -> f32 {
        if self.stands_aside() {
            self.tools.aside.goal()
        } else {
            0.
        }
    }

    /// How wide the window has to be for the sidebar to stay beside a page.
    pub(super) fn asks_width(&self) -> Pixels {
        room() * self.tools.aside.goal()
    }

    pub(super) fn show_aside(&mut self, open: bool, cx: &mut Context<Self>) {
        let reduce = self.reduce();
        self.tools.aside.turn(open, reduce);
        self.moves(cx);
        cx.notify();
    }

    /// Whether the keyboard is in the card.
    pub(super) fn writes_aside(&self, window: &Window, cx: &gpui::App) -> bool {
        self.front
            .talk
            .as_ref()
            .is_some_and(|talk| talk.input.focus_handle(cx).is_focused(window))
    }

    /// The card stays while the person goes from page to page, and is about
    /// the one in front. What it showed goes once it has slid away.
    pub(super) fn keep_aside(&mut self, window: &Window, cx: &mut Context<Self>) {
        let open = self.aside_out();
        let talks = self.front.talk.is_some();
        if !open && talks && !self.tools.aside.moving() {
            self.front.talk = None;
        }
        if open && !talks && self.open_page_id().is_some() && matches!(self.place, Place::Open(_)) {
            cx.defer_in(window, |s, window, cx| s.begin_talk(false, window, cx));
        }
    }

    /// Where the window's own buttons begin, where they stand at the right.
    pub(super) fn captions_at(&self, width: Pixels) -> Pixels {
        match self.chrome {
            Chrome::Mac => width,
            #[cfg(windows)]
            Chrome::Windows if self.tools.fullscreen => width,
            Chrome::Windows => width - size::caption_button() * 3.,
        }
    }

    /// The face, always in the same place.
    fn face_at(&self, width: Pixels) -> Bounds<Pixels> {
        let side = size::control_m();
        let right = match self.chrome {
            Chrome::Mac => width - size::rim() - space::s8(),
            Chrome::Windows => self.captions_at(width) - space::s8(),
        };
        Bounds::new(
            point(right - side, size::rim() + (size::field_bar() - side) / 2.),
            gpui::size(side, side),
        )
    }

    /// The room the face takes from the bar over a page that ends at `right`.
    pub(super) fn face_room(&self, right: Pixels, width: Pixels) -> Pixels {
        if self.store.link.private {
            return px(0.);
        }
        (right - self.face_at(width).left()).max(px(0.))
    }

    pub(super) fn render_face(&self, width: Pixels, cx: &Context<Self>) -> Option<AnyElement> {
        // Agents are off where nothing is kept.
        if self.store.link.private {
            return None;
        }
        let at = self.face_at(width);
        let open = self.aside_out();
        let name = if open { "Close the agent" } else { "Agent" };
        Some(
            div()
                .absolute()
                .left(at.left())
                .top(at.top())
                .block_mouse_except_scroll()
                .child(
                    Button::icon("agent-face", Sign::Agent, name)
                        .on(open)
                        .help_keys(if cfg!(target_os = "macos") {
                            "⌥⌘P"
                        } else {
                            "Ctrl Alt P"
                        })
                        .on_press(self.on_shell(cx, |s, w, cx| s.toggle_talk(w, cx))),
                )
                .into_any_element(),
        )
    }

    pub(super) fn render_aside(
        &mut self,
        whole: gpui::Size<Pixels>,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let part = self.tools.aside.part();
        if part <= 0. {
            return None;
        }
        let top = match self.chrome {
            Chrome::Mac => size::rim(),
            // The system's buttons stand above it.
            Chrome::Windows => size::rim() + size::field_bar(),
        };
        let left = (whole.width - room() * part).round();
        let card = Bounds::new(
            point(left, top),
            gpui::size(size::agent(), whole.height - size::rim() - top),
        );
        let content = self.aside_card(card.size, cx);
        let el = div().absolute().inset_0().child(
            div()
                .id("aside")
                .role(gpui::Role::Complementary)
                .aria_label("Agent")
                .absolute()
                .left(card.left())
                .top(card.top())
                .w(card.size.width)
                .h(card.size.height)
                .overflow_hidden()
                .occlude()
                .child(content)
                .children(passes(&self.tools.aside).then(untouched)),
        );
        Some(el.into_any_element())
    }

    /// What stands in the card. Its first line leaves the face's place free.
    fn aside_card(&mut self, room: gpui::Size<Pixels>, cx: &mut Context<Self>) -> AnyElement {
        if let Some(talk) = self.render_talk(room, cx) {
            return talk;
        }
        self.work_here(cx)
    }

    /// Where no page is in front: what the agent has done and does here, and
    /// the way to ask for more.
    fn work_here(&self, cx: &Context<Self>) -> AnyElement {
        const MOST: usize = 12;
        let look = cx.look();
        let here = self.workspace();
        let tasks = self.places.tasks.tasks.iter();
        let rows: Vec<_> = tasks
            .filter(|t| t.run && t.workspace.as_ref().map(|w| w.0) == here)
            .take(MOST)
            .map(|task| self.work_row(b"here", task, cx).into_any_element())
            .collect();
        let quiet = rows.is_empty().then(|| {
            div()
                .px(space::s8())
                .pt(space::s8())
                .step(text::body())
                .text_color(look.ink.tertiary)
                .child(self.tr("Nothing here yet. What you ask for is done on the canvas."))
        });
        div()
            .size_full()
            .px(space::s8())
            .pb(space::s16())
            .flex()
            .flex_col()
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .h(size::field_bar())
                    .px(space::s8())
                    .step(text::title())
                    .text_color(look.ink.primary)
                    .child(self.tr("Agent")),
            )
            .children(quiet)
            .child(
                div()
                    .id("work-here")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .children(rows),
            )
            .child(
                div().px(space::s8()).child(
                    kit::AskLine::new(self.tr("Ask for something"))
                        .on_press(self.on_shell(cx, |s, w, cx| s.ask_in_field(w, cx))),
                ),
            )
            .into_any_element()
    }
}
