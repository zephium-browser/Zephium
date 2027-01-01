//! One page on the whole screen, as a video asks for it. The window only
//! draws that page meanwhile, so the rest of it comes back as it was left.

use std::time::Duration;

use gpui::{
    canvas, div, point, px, size as area, AnyElement, Bounds, Context, InteractiveElement as _,
    IntoElement, ParentElement as _, Styled as _, Task, Window,
};
use zephium_ui::parts::Notice;
use zephium_ui::sign::Sign;
use zephium_ui::tokens::{size, space, ActiveLook as _};

use crate::model::CardId;
use crate::pages::Live;
use crate::shell::ask::measured;
use crate::shell::{board, Place, Shell};

/// How long a page may take to give the screen back. Then the window takes it.
const PATIENCE: Duration = Duration::from_secs(1);
/// How long the way out is said. A page could draw a window of its own there.
const SAID: Duration = Duration::from_secs(5);

#[derive(Default)]
pub(in crate::shell) enum Screen {
    #[default]
    Free,
    /// A page has it.
    Had(Had),
    /// Ignore the same request until the page acknowledges the exit.
    Back(Request),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::shell) struct Request {
    card: CardId,
    serial: u64,
}

impl Screen {
    pub(in crate::shell) fn card(&self) -> Option<CardId> {
        match self {
            Self::Had(had) => Some(had.request.card),
            Self::Free | Self::Back(_) => None,
        }
    }

    #[cfg(test)]
    pub(in crate::shell) fn is_leaving(&self) -> bool {
        matches!(self, Self::Had(had) if had.leaving.is_some())
    }
}

pub(in crate::shell) struct Had {
    request: Request,
    /// The window filled the screen for the page, and not before.
    ours: bool,
    beside: Option<CardId>,
    leaving: Option<Task<()>>,
    late: bool,
    says: Option<Task<()>>,
    height: std::rc::Rc<std::cell::Cell<f32>>,
}

impl Shell {
    fn on_screen(&self, id: CardId) -> bool {
        matches!(self.place, Place::Open(first) if first == id || self.beside_cards().contains(&id))
            && self.card(id).is_some()
            && self.page_state(id).is_some_and(|p| !p.gone && !p.failed)
    }

    /// The window must be able to show what the person opened and any
    /// question waiting for them.
    fn over_page(&self, id: CardId) -> bool {
        self.field.open
            || self.front.find.is_some()
            || self.front.tools.reading.is_some()
            || self.menu.is_some()
            || self.switcher.is_some()
            || self.places.open.is_some()
            || self.starting()
            || !self.outside.is_empty()
            || self.asking.iter().any(|a| a.card == id)
            || self.flow.stop.is_some()
            || self.flow.review.is_some()
            || self.flow.grab.is_some()
            || self.flow.recorder.is_some()
    }

    /// The engine reports one owner. A new owner can arrive before the
    /// window draws the old one's exit.
    pub(in crate::shell) fn follow_screen(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<CardId> {
        // WebKit presents the element in its own window.
        if !cfg!(any(windows, test)) {
            return None;
        }
        if !window.is_visible() {
            return self.screen.card();
        }
        let asks = self
            .store
            .state
            .pages
            .cards
            .iter()
            .find_map(|(&card, page)| {
                page.fills_screen.then_some(Request {
                    card,
                    serial: page.screen_request,
                })
            });
        let previous = match &self.screen {
            Screen::Back(old) if Some(*old) == asks => return None,
            Screen::Had(had) => {
                let id = had.request.card;
                if Some(had.request) == asks && self.on_screen(id) && !had.late {
                    if had.beside != self.front.beside.as_ref().map(|b| b.card)
                        || self.over_page(id)
                    {
                        self.leave_screen(cx);
                    }
                    return Some(id);
                }
                Some((had.request, had.ours))
            }
            Screen::Free | Screen::Back(_) => None,
        };

        if let Some(request) = asks {
            let id = request.card;
            let same = previous.is_some_and(|(old, _)| old == request);
            if !same && self.on_screen(id) && !self.over_page(id) {
                // A handover keeps the original window and starts fresh timers.
                let ours = previous.map_or_else(|| !window.is_fullscreen(), |(_, ours)| ours);
                if previous.is_none() && ours {
                    window.toggle_fullscreen();
                }
                self.take_screen(request, ours, cx);
                return Some(id);
            }
            if !same || matches!(&self.screen, Screen::Had(had) if had.leaving.is_none()) {
                self.pages.borrow().leave_screen(id, request.serial);
            }
            self.screen = Screen::Back(request);
        } else {
            self.screen = Screen::Free;
        }
        if let Some((old, true)) = previous {
            window.toggle_fullscreen();
            // Windows restores the bounds asynchronously. Keep the sidebar
            // at its old width until the next frame, without polling.
            if asks.is_none() && self.on_screen(old.card) {
                window.request_animation_frame();
                return Some(old.card);
            }
        }
        None
    }

    fn take_screen(&mut self, request: Request, ours: bool, cx: &mut Context<Self>) {
        // A press on either side can reach the page before the next draw.
        // Address and close commands must follow the page now in front.
        if let Some(beside) = &mut self.front.beside {
            if let Some(first) = self.place.card() {
                beside.focus(first, request.card);
            }
            let waiting = self.pages.borrow().waiting_beside();
            if let Some(id) = waiting {
                self.pages.borrow_mut().cancel_focus(id);
            }
        }
        let says = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SAID).await;
            let _ = this.update(cx, |this, cx| {
                if let Screen::Had(had) = &mut this.screen
                    && had.request == request
                {
                    had.says = None;
                    cx.notify();
                }
            });
        });
        self.screen = Screen::Had(Had {
            request,
            ours,
            beside: self.front.beside.as_ref().map(|b| b.card),
            leaving: None,
            late: false,
            says: Some(says),
            height: Default::default(),
        });
    }

    /// Takes the screen back from the page that has it. True when one had.
    pub(in crate::shell) fn has_screen(&self) -> bool {
        matches!(self.screen, Screen::Had(_))
    }

    pub(in crate::shell) fn leave_screen(&mut self, cx: &mut Context<Self>) -> bool {
        let Screen::Had(had) = &mut self.screen else {
            return false;
        };
        if had.leaving.is_none() {
            let request = had.request;
            self.pages
                .borrow()
                .leave_screen(request.card, request.serial);
            had.leaving = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(PATIENCE).await;
                let _ = this.update(cx, |this, cx| {
                    if let Screen::Had(had) = &mut this.screen
                        && had.request == request
                    {
                        had.late = true;
                        cx.notify();
                    }
                });
            }));
        }
        true
    }

    pub(in crate::shell) fn page_surfaces(
        &self,
        sides: Vec<(CardId, Bounds<gpui::Pixels>)>,
        fullscreen: bool,
    ) -> AnyElement {
        let (pages, board) = (self.pages.clone(), self.board.clone());
        canvas(
            move |whole, window, cx| {
                let board = board.borrow();
                let mut pages = pages.borrow_mut();
                let needed = board
                    .needed
                    .filter(|id| !sides.iter().any(|(page, _)| page == id));
                pages.begin_place(
                    sides.iter().map(|(id, _)| *id).chain(needed).collect(),
                    window,
                    cx,
                );
                let hidden = needed.map(|id| (id, board::out_of_sight(board.doc_width, window)));
                let visible = sides.into_iter().map(|(id, room)| {
                    let bounds = room + whole.origin;
                    (
                        id,
                        Live {
                            bounds,
                            clip: bounds.intersect(&whole),
                            within: (!fullscreen).then_some(board.seen),
                            radius: if fullscreen {
                                0.
                            } else {
                                f32::from(zephium_ui::tokens::radius::well())
                            },
                            foot: !fullscreen,
                            opened: true,
                            scale: 1.,
                            laid: None,
                            order: 1,
                            under: None,
                        },
                    )
                });
                let mut drawn = Vec::new();
                if let Some((id, live)) = hidden
                    && let Some(page) = pages.place(id, live, window, cx)
                {
                    board::keep_awake(page, window, cx);
                }
                for (id, live) in visible {
                    if let Some(mut el) = pages.place(id, live, window, cx) {
                        el.prepaint_as_root(
                            gpui::Point::default(),
                            window.viewport_size().into(),
                            window,
                            cx,
                        );
                        drawn.push(el);
                    }
                }
                pages.placed();
                if !fullscreen {
                    pages.end_frame(window, cx);
                }
                drawn
            },
            |_, drawn, window, cx| {
                for mut el in drawn {
                    el.paint(window, cx);
                }
            },
        )
        .size_full()
        .into_any_element()
    }

    /// The page alone in the window.
    pub(in crate::shell) fn render_screen(
        &mut self,
        id: CardId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let says = self.render_way_out(id, window, cx);
        let (says, covers) = says.unzip();
        let voice = self
            .capsule
            .voice
            .is_some()
            .then(|| {
                let whole = window.viewport_size();
                self.render_capsule(whole, (gpui::px(0.), whole.width), &mut None, window, cx)
            })
            .flatten();
        let (voice, voice_bounds) = voice.unzip();
        let mut covers = covers.into_iter().chain(voice_bounds).collect::<Vec<_>>();
        let media = self.media_buttons(cx).map(|buttons| {
            let side = size::control_m();
            let width = side * self.media_count() as f32;
            let at = point(
                window.viewport_size().width - width - space::s16(),
                space::s16(),
            );
            covers.push(Bounds::new(at, area(width, side)));
            div()
                .absolute()
                .left(at.x)
                .top(at.y)
                .bg(cx.look().tone.well)
                .rounded(side / 2.)
                .child(buttons)
                .into_any_element()
        });
        let notice = if self.board.borrow().interruptions.contains_key(&id) {
            let size = window.viewport_size();
            self.render_notices(size.width.into(), size.height.into(), None, cx)
                .map(|(el, bounds)| {
                    covers.push(bounds);
                    el
                })
        } else {
            None
        };
        let page = self.page_surfaces(
            vec![(
                id,
                Bounds::new(gpui::Point::default(), window.viewport_size()),
            )],
            true,
        );
        let shown = self.pages.clone();
        let end = canvas(
            move |_, window, cx| shown.borrow_mut().end_frame(window, cx),
            {
                let pages = self.pages.clone();
                move |_, (), _, _| pages.borrow_mut().overlays(covers.as_slice())
            },
        );
        let mut parts = vec![div()
            .id("screen")
            .absolute()
            .inset_0()
            .bg(cx.look().tone.well)
            .child(page)
            .into_any_element()];
        parts.extend(says);
        parts.extend(voice);
        parts.extend(media);
        parts.extend(notice);
        parts.push(end.absolute().inset_0().into_any_element());
        parts
    }

    /// Says whose page it is and how to leave it.
    fn render_way_out(
        &self,
        id: CardId,
        window: &Window,
        cx: &Context<Self>,
    ) -> Option<(AnyElement, Bounds<gpui::Pixels>)> {
        let Screen::Had(had) = &self.screen else {
            return None;
        };
        had.says.as_ref()?;
        let who =
            crate::media::site(&self.page_state(id)?.url).unwrap_or_else(|| "This page".into());
        let wide = window.viewport_size().width;
        let width = size::ask().min(wide - space::s24());
        let at = point((wide - width) / 2., space::s24());
        let shell = cx.entity().downgrade();
        let el = div()
            .absolute()
            .left(at.x)
            .top(at.y)
            .w(width)
            .child(
                Notice::new("way-out", Sign::Monitor, format!("{who} fills the screen"))
                    .detail("Press Esc to leave.")
                    .width(width)
                    .on_press(move |_, cx| {
                        let _ = shell.update(cx, |this, cx| this.leave_screen(cx));
                    }),
            )
            .child(measured(had.height.clone()))
            .into_any_element();
        let height = px(had.height.get()).max(size::control_l());
        Some((el, Bounds::new(at, area(width, height))))
    }
}
