//! What the window says by itself: something that could not be done, changes
//! that are not saved yet, and a page that stopped.

use std::time::Duration;

use gpui::{
    div, point, px, size as area, AnyElement, Bounds, Context, IntoElement, ParentElement, Pixels,
    Styled,
};
use zephium_ui::parts::{Button, ButtonSize, Notice, Tone};
use zephium_ui::sign::Sign;
use zephium_ui::tokens::{size, space};

use super::ask::measured;
use super::conversation::ask::PassageNotice;
use super::Shell;

/// Long enough to read twice.
pub(super) const STAYS: Duration = Duration::from_secs(8);

#[cfg(all(windows, debug_assertions, feature = "check-app"))]
const CLEANUP_NOTICE: &str =
    "Some private data could not be erased yet. Zephium will try again at the next start.";

#[derive(Default)]
pub(super) struct Notices {
    pub(super) link: Option<super::links::Offer>,
    pub(super) moving: Option<gpui::Task<()>>,
    pub(super) message: Option<(gpui::SharedString, Sign, gpui::Task<()>)>,
    pub(super) undo_space: Option<crate::model::SpaceId>,
    pub(super) undo_seen: Option<(zephium_host::product::ResourceId, String)>,
    pub(super) passage: Option<PassageNotice>,
    height: std::rc::Rc<std::cell::Cell<f32>>,
}

#[cfg(all(debug_assertions, feature = "check-app"))]
impl Notices {
    pub(super) fn quiet(&self) -> bool {
        self.message.is_none()
    }
}

impl Shell {
    /// Says something once; it leaves by itself.
    pub(super) fn notice(&mut self, message: &'static str, cx: &mut Context<Self>) {
        self.say_once(message.into(), Sign::Wrong, cx);
    }

    pub(super) fn confirmed(&mut self, message: &'static str, cx: &mut Context<Self>) {
        self.say_once(message.into(), Sign::Tick, cx)
    }

    pub(super) fn say_once(
        &mut self,
        message: gpui::SharedString,
        sign: Sign,
        cx: &mut Context<Self>,
    ) {
        #[cfg(all(windows, debug_assertions, feature = "check-app"))]
        if &message[..] == CLEANUP_NOTICE {
            println!("NOTICE {message}");
        }
        let leaves = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(STAYS).await;
            let _ = this.update(cx, |this, cx| this.quiet(cx));
        });
        self.unsay(cx);
        self.notices.link = None;
        self.notices.undo_space = None;
        self.notices.undo_seen = None;
        self.notices.passage = None;
        self.heard.announcer.say(&message);
        self.notices.message = Some((message, sign, leaves));
        cx.notify();
    }

    /// The list that opened shows what this message was about.
    pub(super) fn quiet_bell(&mut self, cx: &mut Context<Self>) {
        if matches!(&self.notices.message, Some((_, Sign::Clock, _))) {
            self.quiet(cx);
        }
    }

    pub(super) fn quiet(&mut self, cx: &mut Context<Self>) {
        self.notices.link = None;
        self.notices.undo_space = None;
        self.notices.undo_seen = None;
        self.notices.passage = None;
        self.notices.message = None;
        cx.notify();
    }

    /// The room of the lines that stay while something is wrong. What is said
    /// for a moment stands over them.
    pub(super) fn lasting_notices(&self) -> Pixels {
        let unsaved = self.store.state.pending.warning.is_some();
        let board = self.board.borrow();
        let stays = unsaved
            || self
                .shown_card()
                .is_some_and(|card| board.interruptions.contains_key(&card));
        if !stays {
            return Pixels::ZERO;
        }
        px(self.notices.height.get()).max(size::control_l()) + space::s8()
    }

    /// Both lines in the middle of the content's foot, over a bar that may
    /// stand there.
    pub(super) fn render_notices(
        &self,
        cw: f32,
        ch: f32,
        cx: &mut Context<Self>,
    ) -> Option<(AnyElement, Bounds<Pixels>)> {
        let unsaved = self.store.state.pending.warning;
        let said = self
            .notices
            .message
            .as_ref()
            .filter(|_| {
                self.notices
                    .link
                    .as_ref()
                    .is_none_or(|offer| self.place.card() == Some(offer.card))
            })
            .map(|(words, sign, _)| (words.clone(), *sign));
        #[cfg(all(windows, debug_assertions, feature = "check-app"))]
        if let Some((words, _)) = &said
            && &words[..] == CLEANUP_NOTICE
        {
            static RENDERED: std::sync::Once = std::sync::Once::new();
            RENDERED.call_once(|| println!("PASS cleanup notice rendered"));
        }
        let interrupted = self.shown_card().and_then(|card| {
            self.board
                .borrow()
                .interruptions
                .get(&card)
                .map(|line| (card, line.words))
        });
        if unsaved.is_none() && said.is_none() && interrupted.is_none() {
            return None;
        }
        let (from, to) = self.seen_in_well();
        let width = size::ask().min(to - from - space::s24()).max(px(0.));
        let foot = if self.flow.grab.is_some() {
            size::table_row() + space::s32() + space::s12()
        } else if self.place == super::Place::Canvas
            && (self.working.chosen.is_some() || self.working.new.is_some())
        {
            // What is said to an agent stands there, and stays to be read.
            space::s16() + zephium_ui::parts::island::Island::foot() + space::s8()
        } else {
            space::s16()
        };
        let shell = cx.entity().downgrade();
        let tall = self.notices.height.clone();
        let height = px(tall.get()).max(size::control_l());
        let left = self.whole_talk(px(cw), cx).unwrap_or(from);
        let left = left.min(to - width - space::s24()).max(from);
        let at = point(left + (to - left - width) / 2., px(ch) - foot - height);
        let el = div()
            .absolute()
            .left(at.x)
            .bottom(foot)
            .w(width)
            .flex()
            .flex_col()
            .gap(space::s8())
            .children(interrupted.map(|(card, words)| {
                Notice::new("capture-ended", Sign::Wrong, words)
                    .width(width)
                    .action(
                        Button::icon("dismiss-capture", Sign::Close, "Close")
                            .size(ButtonSize::Small)
                            .on_press(
                                self.on_shell(cx, move |s, _, cx| s.dismiss_interruption(card, cx)),
                            ),
                    )
            }))
            .children(unsaved.map(|words| {
                Notice::new("unsaved", Sign::Warning, words)
                    .tone(Tone::Wait)
                    .width(width)
            }))
            .children(said.map(|(words, sign)| {
                let notice = Notice::new("said", sign, words).width(width);
                if let Some(passage) = &self.notices.passage {
                    let PassageNotice::Open(passage) = passage else {
                        return notice;
                    };
                    let passage = passage.clone();
                    return notice.action(
                        Button::new("open-passage", "Open it")
                            .size(ButtonSize::Small)
                            .on_press(self.on_shell(cx, move |s, w, cx| {
                                s.open_passage(&passage, w, cx);
                            })),
                    );
                }
                if let Some(offer) = &self.notices.link {
                    return self.link_actions(notice, offer, cx);
                }
                if let Some(id) = self.notices.undo_space {
                    return notice.action(
                        Button::new("space-undo", "Undo")
                            .size(ButtonSize::Small)
                            .on_press(self.on_shell(cx, move |s, w, cx| {
                                if s.store
                                    .state
                                    .places
                                    .removed_space
                                    .as_ref()
                                    .is_some_and(|v| v.0 == id)
                                {
                                    s.restore_space(w, cx)
                                }
                            })),
                    );
                }
                if let Some((task, id)) = &self.notices.undo_seen {
                    let (task, id) = (*task, id.clone());
                    return notice.action(
                        Button::new("undo-seen", "Undo")
                            .size(ButtonSize::Small)
                            .on_press(self.on_shell(cx, move |s, _, cx| {
                                s.quiet(cx);
                                s.undo_seen(task, &id, cx);
                            })),
                    );
                }
                notice.action(
                    Button::icon("notice", Sign::Close, "Close")
                        .size(ButtonSize::Small)
                        .on_press(move |_, cx| {
                            let _ = shell.update(cx, |this, cx| this.quiet(cx));
                        }),
                )
            }))
            .child(measured(tall))
            .into_any_element();
        Some((el, Bounds::new(at, area(width, height))))
    }
}
