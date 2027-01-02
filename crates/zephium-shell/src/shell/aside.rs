//! The place of the agent: its face at the right end of the bar, and the room
//! beside the page or the canvas where it answers. The face never moves, so the same spot
//! that opens its place closes it.

use gpui::{
    div, point, px, AnyElement, Bounds, Context, InteractiveElement, IntoElement, ParentElement,
    Pixels, StatefulInteractiveElement as _, Styled, Window,
};
use zephium_ui::movement::pointer_when;
use zephium_ui::parts::Button;
use zephium_ui::sign::Sign;
use zephium_ui::tokens::{size, space};

use super::tools::{passes, untouched};
use super::{creature, Chrome, Place, Shell};

/// The least a page keeps beside it. In a smaller window the page stays as
/// wide as it is and is seen less far.
const PAGE: f32 = 480.;

/// The room the card takes with its air.
fn room() -> Pixels {
    size::agent() + size::rim()
}

fn face_before(end: Pixels) -> Bounds<Pixels> {
    let side = size::control_m();
    let left = end - space::s8() - side;
    Bounds::new(
        point(left, size::rim() + (size::field_bar() - side) / 2.),
        gpui::size(side, side),
    )
}

impl Shell {
    /// The agent's card is out, or on its way.
    pub(super) fn aside_out(&self) -> bool {
        self.tools.aside.heads_open()
    }

    /// Whether the card stands beside the page rather than over it.
    fn stands_aside(&self) -> bool {
        let kept = (self.tools.settled_width() + size::rim()) * self.tools.kept.goal();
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
        let (before, sight) = (self.settled_well().size.width, self.seen_across(cx));
        self.tools.aside.turn(open, reduce);
        let reader = open.then(|| self.pages.borrow().search_pictures());
        self.dialogue.update(cx, |d, cx| match reader {
            Some(reader) => d.set_reader(reader),
            None => d.put_away(cx),
        });
        self.bear_sides(before, cx);
        self.give_way(open, sight, cx);
        self.moves(cx);
        cx.notify();
    }

    /// Whether the keyboard is in the card.
    pub(super) fn writes_aside(&self, window: &Window, cx: &gpui::App) -> bool {
        self.speaks_here(window, cx)
    }

    /// The card stays while the person goes from page to page, and is about
    /// the one in front. What it showed goes once it has slid away.
    pub(super) fn keep_aside(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.aside_out() {
            self.keep_speaking(window, cx);
            self.companion.found = false;
        }
        self.keep_picking(window, cx);
        self.tell_dialogue(cx);
        if self.aside_out() {
            self.keep_asking(window, cx);
            self.keep_hanging(window, cx);
        }
        let open = self.aside_out();
        let talks = self.front.talk.is_some();
        if !open && !self.tools.aside.moving() {
            self.companion.home = None;
        }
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
        face_before(match self.chrome {
            Chrome::Mac => width - size::rim(),
            Chrome::Windows => self.captions_at(width),
        })
    }

    /// The room the face takes from the bar over a page that ends at `right`.
    pub(super) fn face_room(&self, right: Pixels, width: Pixels) -> Pixels {
        if self.store.link.private {
            return px(0.);
        }
        (right - self.face_at(width).left()).max(px(0.))
    }

    /// Keep the face and the media controls clear of the field.
    pub(super) fn field_control(&self) -> Option<Pixels> {
        if self.chrome != Chrome::Windows {
            return None;
        }
        let media = self.media_count();
        if media > 0 {
            let end = self.well().right() - self.window_buttons().1;
            return Some(end - space::s8() - size::control_m() * media as f32);
        }
        (!self.store.link.private).then(|| self.face_at(px(self.size.0)).left())
    }

    pub(super) fn render_face(&self, width: Pixels, cx: &Context<Self>) -> Option<AnyElement> {
        // Agents are off where nothing is kept.
        if self.store.link.private {
            return None;
        }
        let at = self.face_at(width);
        let open = self.aside_out();
        let name = if open {
            format!("Close {}", creature::called())
        } else {
            creature::ask().to_string()
        };
        let face = Button::icon("agent-face", Sign::Agent, name);
        // It says how its work stands, also while its place is closed.
        let state = self.face_state();
        #[cfg(test)]
        let state = super::pictures::form::state().unwrap_or(state);
        let face = match creature::face(creature::chosen(), state) {
            Some(picture) => face.face(picture),
            None => face,
        };
        Some(
            div()
                .absolute()
                .left(at.left())
                .top(at.top())
                .block_mouse_except_scroll()
                .child(
                    face.on(open)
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

    /// Where the card stands in a window this large, as far as it is out.
    pub(super) fn aside_at(&self, whole: gpui::Size<Pixels>) -> Bounds<Pixels> {
        let top = match self.chrome {
            Chrome::Mac => size::rim(),
            // The system's buttons stand above it.
            Chrome::Windows => size::rim() + size::field_bar(),
        };
        let left = (whole.width - room() * self.tools.aside.part()).round();
        Bounds::new(
            point(left, top),
            gpui::size(size::agent(), whole.height - size::rim() - top),
        )
    }

    pub(super) fn render_aside(
        &mut self,
        whole: gpui::Size<Pixels>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if self.tools.aside.part() <= 0. {
            return None;
        }
        let card = self.aside_at(whole);
        let content = self.speaking_place(card.size, window, cx);
        #[cfg(test)]
        let content = super::pictures::form::side(cx).unwrap_or(content);
        let el = div().absolute().inset_0().child(
            div()
                .id("aside")
                .role(gpui::Role::Complementary)
                .aria_label(creature::called())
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
        Some(pointer_when(self.aside_out(), el))
    }
}

#[test]
fn open_field_clears_the_face_before_the_windows_buttons() {
    use zephium_ui::parts::{field::Hang, ground::Layout};

    for width in [900., 1602. / 1.25, 1920.].map(px) {
        let captions = width - size::caption_button() * 3.;
        let face = face_before(captions);
        for (kept, out) in [(0., 0.), (0., 1.), (1., 1.)] {
            let layout = Layout {
                window: gpui::size(width, width),
                kept,
                out,
                ..Layout::default()
            };
            let whole = layout.well();
            let well = layout.seen();
            let beside = whole.right() - face.left() + size::control_m() * 2. + space::s24();
            let right = whole.size.width - beside;
            let half = whole.size.width / 2.;
            for over in [None, Some((beside, half)), Some((half, right))] {
                let hang = Hang {
                    whole,
                    well,
                    beside,
                    over,
                    open: 1.,
                    piece: Some(size::field_piece().0),
                    tab: None,
                    grown: px(0.),
                    corners: (None, Some(captions)),
                    right_control: Some(face.left()),
                    ends: None,
                };
                let field = hang.bounds();
                assert!(field.left() >= well.left());
                assert!(field.right() + space::s24() <= face.left());
                assert!(field.size.width >= size::field_narrow() / 2.);
                assert_eq!(hang.shape().right, Some(captions));
            }
        }
    }
}
