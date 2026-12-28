//! Finding words in the page in front.

use std::rc::Rc;

use gpui::{
    div, point, AnyElement, AppContext as _, Bounds, Context, Entity, InteractiveElement,
    IntoElement, ParentElement, Pixels, SharedString, Styled, Subscription, Window,
};
use gpui_component::input::{InputEvent, InputState};
use zephium_core::geometry::Rect;
use zephium_ui::parts::FindBar;
use zephium_ui::tokens::{size, space};

use super::PageAsk;
use crate::shell::Shell;

pub(in crate::shell) struct Find {
    input: Entity<InputState>,
    #[cfg(windows)]
    keyboard: Option<zephium_page_surface::FindFocus>,
    /// What was looked for last.
    asked: String,
    _typed: Subscription,
}

impl Shell {
    pub(in crate::shell) fn find_words(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.open_page_id() else {
            return self.notice("Open a page first, then look for words in it.", cx);
        };
        self.field.close(window, cx);
        self.pages.borrow_mut().blur(id, &self.focus, window, cx);
        self.follow_page(cx);
        if self.front.find.is_none() {
            let input = cx.new(|cx| InputState::new(window, cx).placeholder("Find in this page"));
            let typed =
                cx.subscribe_in(&input, window, |this, _, e: &InputEvent, _w, cx| match e {
                    InputEvent::Change => this.find_typed(cx),
                    InputEvent::PressEnter { shift, .. } => this.find_next(!shift, cx),
                    #[cfg(windows)]
                    InputEvent::Focus => this.keep_find_focus(_w, cx),
                    #[cfg(windows)]
                    InputEvent::Blur => {
                        if let Some(find) = &mut this.front.find {
                            find.keyboard = None;
                        }
                    }
                    #[cfg(not(windows))]
                    _ => {}
                });
            self.front.find = Some(Find {
                input,
                #[cfg(windows)]
                keyboard: None,
                asked: String::new(),
                _typed: typed,
            });
        }
        if let Some(find) = &self.front.find {
            find.input.update(cx, |input, cx| {
                input.select_all(window, cx);
                input.focus(window, cx);
            });
        }
        #[cfg(windows)]
        self.keep_find_focus(window, cx);
        cx.notify();
    }

    #[cfg(windows)]
    fn keep_find_focus(&mut self, window: &Window, cx: &mut Context<Self>) {
        let Some(find) = &mut self.front.find else {
            return;
        };
        if let Some(keyboard) = &find.keyboard {
            keyboard.resume();
            return;
        }
        match zephium_page_surface::FindFocus::hold(window) {
            Ok(keyboard) => find.keyboard = keyboard,
            Err(_) => {
                self.front.find = None;
                self.ask_page(PageAsk::EndFind, cx);
                self.notice("Couldn’t keep the keyboard in Find. Try again.", cx);
            }
        }
    }

    #[cfg(all(windows, debug_assertions, feature = "check-app"))]
    pub(in crate::shell) fn editing_find(&self, words: &str, w: &Window, cx: &gpui::App) -> bool {
        use gpui::Focusable as _;
        self.front.find.as_ref().is_some_and(|find| {
            let input = find.input.read(cx);
            input.focus_handle(cx).is_focused(w) && input.value() == words
        })
    }

    /// Other words are looked for at once; the same ones only when asked.
    fn find_typed(&mut self, cx: &mut Context<Self>) {
        let other = |find: &Find| find.input.read(cx).value() != find.asked;
        if self.front.find.as_ref().is_some_and(other) {
            self.find_next(true, cx);
        }
    }

    /// The next one, or the one before.
    pub(in crate::shell) fn find_next(&mut self, forward: bool, cx: &mut Context<Self>) {
        let Some(find) = &mut self.front.find else {
            return;
        };
        let query = find.input.read(cx).value().to_string();
        find.asked.clone_from(&query);
        let ask = if query.is_empty() {
            PageAsk::EndFind
        } else {
            PageAsk::Find { query, forward }
        };
        self.ask_page(ask, cx);
    }

    /// Puts the line away. True when it was there.
    pub(in crate::shell) fn end_find(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.front.find.take().is_none() {
            return false;
        }
        self.ask_page(PageAsk::EndFind, cx);
        self.return_focus(window, cx);
        true
    }

    pub(in crate::shell) fn render_find(
        &mut self,
        room: Bounds<Pixels>,
        cx: &mut Context<Self>,
    ) -> Option<(AnyElement, Bounds<Pixels>)> {
        self.open_page_id()?;
        let find = self.front.find.as_ref()?;
        let typed = !find.input.read(cx).value().is_empty();
        let wide = size::find().min(room.size.width - space::s12() * 2.);
        let at = aside(room, wide, self.front.tools.found.filter(|_| typed));
        let mut bar = FindBar::new(
            &find.input,
            "Find in this page",
            Rc::new(self.on_shell(cx, |this, _, cx| this.find_next(false, cx))),
            Rc::new(self.on_shell(cx, |this, _, cx| this.find_next(true, cx))),
            Rc::new(self.on_shell(cx, |this, window, cx| {
                this.end_find(window, cx);
            })),
        );
        if let Some((many, active)) = self.front.tools.matches.filter(|_| typed) {
            let words: SharedString = match (many, active) {
                (0, _) => "Not found".into(),
                (many, Some(n)) => format!("{n} of {many}").into(),
                (1, None) => "1 found".into(),
                (many, None) => format!("{many} found").into(),
            };
            bar = bar.count(words, many == 0);
        }
        let el = div()
            .absolute()
            .left(at.left())
            .top(at.top())
            .w(at.size.width)
            .occlude()
            .child(bar)
            .into_any_element();
        Some((el, at))
    }
}

/// At the right, or at the left while the present one lies under it there.
fn aside(room: Bounds<Pixels>, wide: Pixels, found: Option<Rect>) -> Bounds<Pixels> {
    let size = gpui::size(wide, FindBar::height());
    let top = room.top() + space::s8();
    let right = Bounds::new(point(room.right() - wide - space::s12(), top), size);
    let covers = found.is_some_and(|part| {
        let of = |part: f64, all: Pixels| all * part as f32;
        let found = Bounds::new(
            point(
                room.left() + of(part.x, room.size.width),
                room.top() + of(part.y, room.size.height),
            ),
            gpui::size(
                of(part.width, room.size.width),
                of(part.height, room.size.height),
            ),
        );
        found.intersects(&right.dilate(space::s4()))
    });
    if covers {
        Bounds::new(point(room.left() + space::s12(), top), size)
    } else {
        right
    }
}

#[test]
fn the_bar_makes_way_for_what_it_found() {
    let wide = size::find();
    let room = Bounds::new(
        point(space::s12(), space::s8()),
        gpui::size(wide * 3., wide * 2.),
    );
    let at = |x, y| aside(room, wide, Some(Rect::new(x, y, 0.05, 0.02)));
    let right = aside(room, wide, None);
    assert_eq!(at(0.5, 0.02), right);
    assert_eq!(at(0.8, 0.5), right);
    let left = at(0.8, 0.02);
    assert!(left.left() < right.left() && left.top() == right.top());
}

#[cfg(debug_assertions)]
impl Shell {
    pub fn find_in_page(&mut self, words: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.find_words(window, cx);
        if let Some(find) = &self.front.find {
            let input = find.input.clone();
            input.update(cx, |i, cx| i.set_value(words.to_owned(), window, cx));
            self.find_next(true, cx);
        }
    }
}
