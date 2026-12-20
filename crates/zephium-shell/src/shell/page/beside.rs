//! Two pages side by side, with a divider that moves. The field, its tools and
//! the keys belong to the one the person is in.

use gpui::{
    div, point, px, AnyElement, Bounds, Context, CursorStyle, InteractiveElement, IntoElement,
    KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, ParentElement, Pixels, Role,
    StatefulInteractiveElement as _, Styled, Window,
};
use zephium_ui::movement::Spring;
use zephium_ui::parts::{field, Menu, MenuItem};
use zephium_ui::sign::Sign;
use zephium_ui::tokens::{line, motion, radius, size, space, ActiveLook as _};

use crate::model::{CardId, CardKind};
use crate::shell::board::FirstLaid;
use crate::shell::{head, Place, Shell};

/// How far one press of an arrow moves the divider.
const STEP: f32 = 0.05;

#[derive(Clone, Debug)]
pub(in crate::shell) struct Beside {
    pub card: CardId,
    /// How much of the width the first page has.
    part: f32,
    /// The person is in the second one.
    pub there: bool,
    held: bool,
}

fn gap() -> Pixels {
    space::s8()
}

/// The first page's share, so that both stay wide enough to be used.
fn within(part: f32, wide: Pixels) -> f32 {
    let least = (size::find() / wide.max(px(1.))).min(0.5);
    part.clamp(least, 1. - least)
}

/// How far the field's way to a side is, in the spring's own steps.
const SIDE: f32 = 1000.;

pub(super) struct Way(Spring);

impl Default for Way {
    fn default() -> Self {
        Self(Spring::at(0., motion::open()))
    }
}

/// The second page's way in and out. The first keeps its layout on it, so
/// neither page is laid out anew before both lie still.
pub(super) struct Sides {
    way: Spring,
    /// The second page, for as long as any of it is seen.
    card: Option<CardId>,
    part: f32,
}

impl Default for Sides {
    fn default() -> Self {
        Self {
            way: Spring::at(0., motion::open()),
            card: None,
            part: 0.5,
        }
    }
}

impl Sides {
    fn way(&self) -> f32 {
        self.way.value() / SIDE
    }
}

impl Shell {
    /// Moves the two sides on. Says whether they are still on their way.
    pub(in crate::shell) fn move_sides(&mut self, now: std::time::Instant) -> bool {
        let reduce = self.reduce();
        let sides = &mut self.front.sides;
        if let Some(beside) = &self.front.beside {
            (sides.card, sides.part) = (Some(beside.card), beside.part);
        }
        let aim = if self.front.beside.is_some() {
            SIDE
        } else {
            0.
        };
        if sides.way.target() != aim {
            sides.way.aim(aim, motion::open(), reduce);
        }
        let moving = sides.way.step(now);
        if !moving && aim == 0. {
            sides.card = None;
        }
        moving
    }

    /// Nothing of them is left, as in another workspace.
    pub(in crate::shell) fn drop_sides(&mut self) {
        self.front.beside = None;
        self.front.sides = Sides::default();
    }

    /// How the first page is laid out while the sides move.
    pub(in crate::shell) fn first_laid(&self, wide: Pixels) -> Option<FirstLaid> {
        let comes = self.front.beside.is_some();
        let moves = self.front.sides.way.moving();
        let seen = self.first_width(wide);
        moves.then_some(FirstLaid { wide, seen, comes })
    }

    /// How wide the first page is once the sides lie still.
    pub(in crate::shell) fn first_settled(&self, wide: Pixels) -> Pixels {
        ((wide - gap()) * within(self.front.sides.part, wide)).round()
    }

    /// Which side the field belongs to: -1 the first, 1 the second, 0 neither.
    pub(in crate::shell) fn field_side(&self) -> f32 {
        let open = matches!(self.place, Place::Open(_) | Place::Opening(_));
        match &self.front.beside {
            Some(beside) if open && beside.there => 1.,
            Some(_) if open => -1.,
            _ => 0.,
        }
    }

    /// Where the field lies closed in a canvas `wide`: over the page it
    /// belongs to, as near its middle as the tools on the line leave room.
    /// Also whether it is still on its way there.
    pub(in crate::shell) fn over_side(
        &mut self,
        wide: Pixels,
        free: Pixels,
        now: std::time::Instant,
    ) -> (Option<(Pixels, Pixels)>, bool) {
        let aim = self.field_side() * SIDE;
        let reduce = self.reduce();
        let spring = &mut self.front.field.0;
        if spring.target() != aim {
            spring.aim(aim, motion::open(), reduce);
        }
        let moving = spring.step(now);
        let way = spring.value() / SIDE;
        let ends = self.tools_room();
        if way == 0. {
            return (None, moving);
        }
        let whole = field::closed(wide, free);
        let middle = ((wide - whole) / 2., (wide + whole) / 2.);
        let first = self.first_settled(wide);
        let (from, to) = if way < 0. {
            (ends.0, first)
        } else {
            (first + gap(), wide - ends.1)
        };
        // Never so short that the site can't be read.
        let width = whole.min((to - from).max(size::field_closed() / 2.));
        let side = if way < 0. {
            let left = (first - width) / 2.;
            left.max(from)
        } else {
            let left = first + gap() + (wide - first - gap() - width) / 2.;
            left.min(to - width)
        };
        let side = side.round();
        let mix = |a: Pixels, b: Pixels| a + (b - a) * way.abs();
        let over = (mix(middle.0, side), mix(middle.1, side + width));
        (Some(over), moving)
    }

    /// The page the person is in, of one or two.
    pub(in crate::shell) fn front_card(&self) -> Option<CardId> {
        match &self.front.beside {
            Some(beside) if beside.there => Some(beside.card),
            _ => self.place.card(),
        }
    }

    // An explicitly named page must be presented while it is being read.
    // Keep the composer and the thread attached to the original page.
    pub(super) fn comparison_page(&self, wide: Pixels) -> Option<CardId> {
        let id = self.front.talk.as_ref()?.compare?;
        (self.card(id).is_some()
            && self.place.card() != Some(id)
            && wide >= Self::task_width() + size::find())
        .then_some(id)
    }

    /// How wide the canvas is, which the first page fills.
    pub(in crate::shell) fn first_width(&self, wide: Pixels) -> Pixels {
        if (self.tasks_beside() || self.front.talk.is_some())
            && matches!(self.place, Place::Open(_))
            && self.front.sides.card.is_none()
            && wide >= Self::task_width() + size::find()
        {
            let room = wide - Self::task_width();
            return if self.comparison_page(wide).is_some() {
                ((room - gap()) / 2.).round()
            } else {
                room
            };
        }
        let way = self.front.sides.way();
        (wide + (self.first_settled(wide) - wide) * way).round()
    }

    /// Where each open page lies under the line, counted from the canvas's
    /// corner.
    pub(in crate::shell) fn sides(&self, cw: f32, ch: f32) -> Vec<(CardId, Bounds<Pixels>)> {
        let Some(id) = self.place.card() else {
            return Vec::new();
        };
        let (wide, top) = (px(cw), head::bar());
        let high = (px(ch) - top).max(px(0.));
        let first = self.first_width(wide);
        let mut sides = vec![(id, Bounds::new(point(px(0.), top), gpui::size(first, high)))];
        if let Some(second) = self.comparison_page(wide) {
            let at = first + gap();
            sides.push((
                second,
                Bounds::new(
                    point(at, top),
                    gpui::size(wide - Self::task_width() - at, high),
                ),
            ));
        } else if let Some(second) = self.front.sides.card.filter(|_| first < wide) {
            let room = (wide - gap() - self.first_settled(wide)).max(px(1.));
            let room = Bounds::new(point(first + gap(), top), gpui::size(room, high));
            sides.push((second, room));
        }
        sides
    }

    pub(in crate::shell) fn front_room(&self, cw: f32, ch: f32) -> Bounds<Pixels> {
        let front = self.front_card();
        let sides = self.sides(cw, ch);
        let side = sides.iter().find(|(id, _)| Some(*id) == front);
        side.map(|s| s.1).unwrap_or_default()
    }

    /// Follows where the keyboard is, and lets go of a page that is gone.
    pub(in crate::shell) fn follow_sides(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let waiting = self.pages.borrow().waiting_beside();
        if let Some(beside) = &self.front.beside
            && (self.place.card() == Some(beside.card)
                || self.card(beside.card).is_none()
                || !matches!(self.place, Place::Open(_) | Place::Opening(_)))
        {
            self.front.beside = None;
        }
        let (Some(first), Some(beside)) = (self.place.card(), &mut self.front.beside) else {
            if let Some(id) = waiting {
                self.pages.borrow_mut().cancel_focus(id);
            }
            return;
        };
        let pages = self.pages.borrow();
        if pages.has_keyboard(beside.card, window, cx) {
            beside.there = true;
        } else if pages.has_keyboard(first, window, cx) {
            beside.there = false;
        }
        drop(pages);
        if waiting.is_some() && !(self.field.open && self.field.focused(window, cx)) {
            self.give_keyboard(window, cx);
        }
    }

    pub(in crate::shell) fn put_beside(
        &mut self,
        card: CardId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // The page they leave would otherwise seem to be where they went.
        if let Some(was) = self.front_card().filter(|was| *was != card)
            && !self.field.focused(window, cx)
        {
            self.pages.borrow_mut().blur(was, &self.focus, window, cx);
        }
        self.front.talk = None;
        self.touch(card);
        self.pages.borrow_mut().focus_beside(card, window, cx);
        self.front.beside = Some(Beside {
            card,
            part: self.front.beside.as_ref().map_or(0.5, |b| b.part),
            there: true,
            held: false,
        });
        cx.notify();
    }

    /// Puts the second page back on the canvas. True when there was one.
    pub(in crate::shell) fn end_beside(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(beside) = self.front.beside.take() else {
            return false;
        };
        if beside.there {
            self.pages
                .borrow_mut()
                .blur(beside.card, &self.focus, window, cx);
        }
        self.return_focus(window, cx);
        cx.notify();
        true
    }

    /// The page last used beside this one, or this one alone again.
    pub(in crate::shell) fn side_by_side(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.end_beside(window, cx) {
            return;
        }
        match self.other_pages().first().copied() {
            _ if self.open_page_id().is_none() => self.notice("Open a page first.", cx),
            Some(id) => self.put_beside(id, window, cx),
            None => self.notice("Open a second page here, then put them side by side.", cx),
        }
    }

    /// Opens two pages of the canvas at once.
    pub(in crate::shell) fn open_both(
        &mut self,
        first: CardId,
        second: CardId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_card(first, window, cx);
        self.put_beside(second, window, cx);
        if let Some(beside) = &mut self.front.beside {
            beside.there = false;
            self.pages.borrow_mut().focus_on_arrival(first, window, cx);
        }
    }

    /// A card is asked for while two are open. It comes to the side the person
    /// is in. True when nothing else is left to do.
    pub(in crate::shell) fn enter_side(
        &mut self,
        id: CardId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let page = matches!(self.card(id).map(|c| &c.kind), Some(CardKind::Page(_)));
        let (Some(first), Some(beside)) = (self.place.card(), &mut self.front.beside) else {
            return false;
        };
        if !page {
            self.front.beside = None;
            return false;
        }
        let was = if beside.there { beside.card } else { first };
        if id == first {
            beside.there = false;
        } else if id == beside.card {
            beside.there = true;
        } else if beside.there {
            beside.card = id;
        } else {
            return false;
        }
        self.field.close(window, cx);
        if was != id {
            self.pages.borrow_mut().blur(was, &self.focus, window, cx);
        }
        self.pages.borrow_mut().focus_beside(id, window, cx);
        cx.notify();
        true
    }

    /// Closes the one of two the person is in; the other has the room alone.
    pub(in crate::shell) fn close_side(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let (Place::Open(first), Some(beside)) = (self.place, self.front.beside.take()) else {
            return false;
        };
        if beside.there {
            self.remove(vec![beside.card], window, cx);
            self.return_focus(window, cx);
        } else {
            self.open_card(beside.card, window, cx);
            self.remove(vec![first], window, cx);
        }
        cx.notify();
        true
    }

    /// The line of the page's menu for it.
    pub(super) fn beside_item(&self, cx: &Context<Self>) -> MenuItem {
        if self.front.beside.is_some() {
            return MenuItem::new("page-alone", "Only this page")
                .sign(Sign::Split)
                .on_press(self.on_shell(cx, |this, window, cx| {
                    this.end_beside(window, cx);
                }));
        }
        let item = MenuItem::new("page-beside", "Side by side with").sign(Sign::Split);
        let others = self.other_pages();
        if others.is_empty() {
            return item.disabled(true);
        }
        let rows = others.into_iter().enumerate().map(|(n, id)| {
            let name = self.card(id).map(|c| c.title.clone()).unwrap_or_default();
            MenuItem::new(("beside", n), name).on_press(
                self.on_shell(cx, move |this, window, cx| this.put_beside(id, window, cx)),
            )
        });
        item.opens(Menu::new("beside-menu", size::peek()).group(rows.collect()))
    }

    fn move_divider(&mut self, part: f32, cx: &mut Context<Self>) {
        let wide = self.well().size.width;
        if let Some(beside) = &mut self.front.beside {
            beside.part = within(part, wide);
            cx.notify();
        }
    }

    /// The divider, what shows which page the keys belong to, and while it is
    /// held, the cover that keeps the pages from taking the pointer.
    pub(in crate::shell) fn render_divider(
        &self,
        cw: f32,
        ch: f32,
        cx: &mut Context<Self>,
    ) -> Option<(AnyElement, Vec<Bounds<Pixels>>)> {
        let beside = self.front.beside.as_ref()?;
        if self.front.sides.way.moving() {
            return None;
        }
        let sides = self.sides(cw, ch);
        let [(_, first), (_, second)] = sides.as_slice() else {
            return None;
        };
        let look = cx.look();
        let part = within(beside.part, px(cw));
        let front = if beside.there { second } else { first };
        let grip = Bounds::new(
            point(first.right(), first.top()),
            gpui::size(gap(), first.size.height),
        );
        let divider = div()
            .id("divider")
            .role(Role::Splitter)
            .aria_label("Width of the two pages")
            .tab_index(0)
            .absolute()
            .left(grip.left())
            .top(grip.top())
            .w(grip.size.width)
            .h(grip.size.height)
            .flex()
            .items_center()
            .justify_center()
            .cursor(CursorStyle::ResizeLeftRight)
            .group("divider")
            .child(
                div()
                    .w(line::coming())
                    .h(size::control_l())
                    .rounded_full()
                    .bg(if beside.held {
                        look.ink.secondary
                    } else {
                        look.ink.faint
                    })
                    .group_hover("divider", |el| el.bg(look.ink.secondary)),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, e: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    if e.click_count > 1 {
                        return this.move_divider(0.5, cx);
                    }
                    if let Some(beside) = &mut this.front.beside {
                        beside.held = true;
                        cx.notify();
                    }
                }),
            )
            .on_key_down(cx.listener(move |this, e: &KeyDownEvent, _, cx| {
                let by = match e.keystroke.key.as_str() {
                    "left" => -STEP,
                    "right" => STEP,
                    _ => return,
                };
                cx.stop_propagation();
                this.move_divider(part + by, cx);
            }));
        let light = div()
            .absolute()
            .left(front.left())
            .top(front.top() - line::coming())
            .w(front.size.width)
            .h(line::coming())
            .rounded_full()
            .bg(look.ink.tertiary);
        let mut covers = vec![grip];
        let mut el = div()
            .absolute()
            .top_0()
            .left_0()
            .child(light)
            .child(divider);
        if beside.held {
            let whole = Bounds::new(point(px(0.), px(0.)), gpui::size(px(cw), px(ch)));
            covers.push(whole);
            let left = self.well().left();
            el = el.child(
                div()
                    .id("divider-held")
                    .absolute()
                    .top_0()
                    .left_0()
                    .w(whole.size.width)
                    .h(whole.size.height)
                    .occlude()
                    .cursor(CursorStyle::ResizeLeftRight)
                    .on_mouse_move(cx.listener(move |this, e: &MouseMoveEvent, _, cx| {
                        if e.pressed_button != Some(MouseButton::Left) {
                            return this.let_go_divider(cx);
                        }
                        let part = (e.position.x - left - gap() / 2.) / (px(cw) - gap());
                        this.move_divider(part, cx);
                    }))
                    .on_mouse_up(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| this.let_go_divider(cx)),
                    ),
            );
        }
        Some((el.into_any_element(), covers))
    }

    fn let_go_divider(&mut self, cx: &mut Context<Self>) {
        if let Some(beside) = &mut self.front.beside {
            beside.held = false;
            cx.notify();
        }
    }

    /// The ground both pages lie on.
    pub(in crate::shell) fn beside_ground(&self, cx: &Context<Self>) -> Option<AnyElement> {
        self.front.sides.card?;
        let ground = div().absolute().top_0().left_0().size_full();
        Some(
            ground
                .rounded(radius::well())
                .bg(cx.look().tone.well)
                .into_any_element(),
        )
    }
}

#[cfg(debug_assertions)]
impl Shell {
    pub fn command_open(&mut self, url: &str, cx: &mut Context<Self>) {
        self.open_page(url.to_owned(), crate::model::Origin::Field);
        cx.notify();
    }
    pub fn open_first_two(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let pages: Vec<_> = self.cards().iter().map(|c| c.id).collect();
        if let [first, second, ..] = pages.as_slice() {
            self.open_both(*first, *second, window, cx);
        }
    }
}
