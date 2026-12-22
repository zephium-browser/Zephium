//! What the hand and the keyboard do with the cards.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, point, px, size as area, AnyElement, Bounds, Context, InteractiveElement, IntoElement,
    KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, ParentElement, Pixels, Point,
    ScrollEvent, StatefulInteractiveElement, Styled, Window,
};

use super::cards::{self, AnswerCard, Group, Place};
use super::desks::{self, Card, Kind, REVIEWS};
use super::pages::Page;
use super::{act, pictures, press, Done, Hand, Workspace};
use zephium_ui::movement::{arrival, Opening};
use zephium_ui::parts::card::{FileCard, Hold, NoteCard};
use zephium_ui::parts::ground::{self, Layout};
use zephium_ui::parts::{Menu, MenuItem, Pointer, Touch};
use zephium_ui::sign::Sign;
use zephium_ui::tokens::{size, space, ActiveLook as _};

impl Workspace {
    /// Chooses a card and brings it into sight.
    pub(super) fn show(&mut self, card: usize, window: &Window, cx: &mut Context<Self>) {
        self.chosen = Some(card);
        let well = Layout {
            window: window.viewport_size(),
            kept: self.sidebar.part(),
            ..Layout::default()
        }
        .well();
        let desk = &mut self.desks.all[self.here];
        let Some(shown) = desk.cards.iter().find(|c| c.id == card) else {
            return;
        };
        let place = Self::place(shown, desk.pan, well);
        let gap = space::s24();
        let fit = |low: Pixels, high: Pixels, from: Pixels, to: Pixels| {
            if low < from {
                from - low
            } else if high > to {
                (to - high).max(from - low)
            } else {
                px(0.)
            }
        };
        desk.pan.x += fit(
            place.x,
            place.x + place.w,
            well.left() + gap,
            well.right() - gap,
        );
        desk.pan.y += fit(
            place.y,
            place.y + place.h,
            well.top() + size::field_bar() + gap,
            well.bottom() - gap,
        );
        cx.notify();
    }

    fn place(card: &Card, pan: Point<Pixels>, well: Bounds<Pixels>) -> Place {
        // A canvas too narrow for all of it starts with its left side.
        let middle = well.center().x.max(well.left() + desks::LAID_OUT / 2.);
        Place {
            x: middle + card.at.x + pan.x,
            y: well.top() + card.at.y + pan.y,
            w: card.size.width,
            h: card.size.height,
        }
    }

    fn card(&mut self, id: usize) -> Option<&mut Card> {
        let cards = &mut self.desks.all[self.here].cards;
        cards.iter_mut().find(|card| card.id == id)
    }

    fn remove(&mut self, id: usize, cx: &mut Context<Self>) {
        let reduce = cx.look().reduce_motion;
        if let Some(card) = self.card(id) {
            let mut leaving = Opening::leaving().opened();
            leaving.turn(false, reduce);
            card.leaving = Some(leaving);
        }
        if self.chosen == Some(id) {
            self.chosen = None;
        }
        cx.notify();
    }

    /// Takes out the cards that have gone, and keeps them for undoing.
    fn sweep(&mut self) {
        let desk = self.here;
        let cards = &mut self.desks.all[desk].cards;
        while let Some(at) = cards
            .iter()
            .position(|card| card.leaving.is_some_and(|leaving| leaving.part() <= 0.))
        {
            let mut card = cards.remove(at);
            card.leaving = None;
            self.undo.push(Done::Removed { desk, at, card });
        }
    }

    pub(super) fn undo(&mut self, window: &Window, cx: &mut Context<Self>) {
        let Some(Done::Removed { desk, at, card }) = self.undo.pop() else {
            return;
        };
        let id = card.id;
        let cards = &mut self.desks.all[desk].cards;
        cards.insert(at.min(cards.len()), card);
        self.go_to(desk, cx);
        self.show(id, window, cx);
    }

    fn move_to(&mut self, id: usize, desk: usize, cx: &mut Context<Self>) {
        let here = self.here;
        let cards = &mut self.desks.all[here].cards;
        let Some(at) = cards.iter().position(|card| card.id == id) else {
            return;
        };
        let mut card = cards.remove(at);
        card.folder = None;
        self.desks.all[desk].cards.push(card);
        self.desks.all[desk].raise(id);
        self.chosen = None;
        cx.notify();
    }

    pub(super) fn take(&mut self, id: usize, event: &MouseDownEvent) {
        // The card in the hand lies over the others.
        let cards = &mut self.desks.all[self.here].cards;
        let Some(at) = cards.iter().position(|card| card.id == id) else {
            return;
        };
        self.hand = Some(Hand {
            card: id,
            from: event.position,
            lay: cards[at].at,
            carries: false,
        });
    }

    pub(super) fn carry(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        let Some(hand) = &mut self.hand else { return };
        if event.pressed_button != Some(MouseButton::Left) {
            self.put_down(cx);
            return;
        }
        let way = event.position - hand.from;
        let far = way.x.abs().max(way.y.abs()) >= size::drag();
        if !hand.carries && !far {
            return;
        }
        let (id, lay, first) = (hand.card, hand.lay, !hand.carries);
        hand.carries = true;
        let reduce = cx.look().reduce_motion;
        if first {
            self.desks.all[self.here].raise(id);
        }
        if let Some(card) = self.card(id) {
            card.at = lay + way;
            if first {
                card.lift.turn(true, reduce);
            }
        }
        cx.notify();
    }

    pub(super) fn put_down(&mut self, cx: &mut Context<Self>) {
        let Some(hand) = self.hand.take() else { return };
        let reduce = cx.look().reduce_motion;
        if hand.carries {
            let desk = &mut self.desks.all[self.here];
            if let Some(card) = desk.cards.iter_mut().find(|card| card.id == hand.card) {
                card.lift.turn(false, reduce);
            }
        } else {
            self.chosen = Some(hand.card);
        }
        cx.notify();
    }

    pub(super) fn pan(&mut self, event: &ScrollEvent, window: &Window, cx: &mut Context<Self>) {
        let by = event.delta.pixel_delta(window.line_height());
        let well = Layout {
            window: window.viewport_size(),
            kept: self.sidebar.part(),
            ..Layout::default()
        }
        .well();
        let desk = &mut self.desks.all[self.here];
        let places = desk
            .cards
            .iter()
            .map(|card| Self::place(card, desk.pan + by, well));
        let Some(all) = places
            .map(|p| Bounds::new(point(p.x, p.y), area(p.w, p.h)))
            .reduce(|a, b| a.union(&b))
        else {
            return;
        };
        let kept = size::kept();
        // Some of the cards always stays in sight.
        if all.right() > well.left() + kept && all.left() < well.right() - kept {
            desk.pan.x += by.x;
        }
        if all.bottom() > well.top() + kept && all.top() < well.bottom() - kept {
            desk.pan.y += by.y;
        }
        cx.notify();
    }

    fn face(&self, card: &Card, hold: Hold, window: &Window, cx: &Context<Self>) -> AnyElement {
        let pictures = self.pictures.clone();
        match &card.kind {
            Kind::Page { page, width } => cards::page(*page, *width, &pictures, hold),
            Kind::Answer => AnswerCard {
                pictures,
                width: card.size.width,
                hold,
            }
            .into_any_element(),
            Kind::Agent => {
                let (run, time) = self.run(window, cx);
                let turn = act(&cx.entity(), |this, window, cx| this.turn_work(window, cx));
                cards::agent(&pictures, run, time.into(), turn, hold)
            }
            Kind::Note { title, lines } => NoteCard {
                title: title.clone(),
                lines: lines.clone(),
                width: card.size.width,
                hold,
            }
            .into_any_element(),
            Kind::File => FileCard {
                name: card.name(),
                detail: "PDF, 2 pages".into(),
                picture: Some(pictures.sized(Page::Ticket, pictures::FILE)),
                width: card.size.width,
                hold,
            }
            .into_any_element(),
            Kind::Reviews => Group {
                name: card.name(),
                pages: REVIEWS.to_vec(),
                pictures,
                hold,
            }
            .into_any_element(),
        }
    }

    pub(super) fn cards(
        &mut self,
        well: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let now = cx.background_executor().now();
        let mut moving = false;
        for card in &mut self.desks.all[self.here].cards {
            moving |= card.lift.step(now);
            if let Some(leaving) = &mut card.leaving {
                moving |= leaving.step(now);
            }
        }
        self.sweep();
        if moving {
            window.request_animation_frame();
        }
        let (view, look) = (cx.entity(), cx.look());
        let desk = &self.desks.all[self.here];
        let mut order: Vec<&Card> = desk.cards.iter().collect();
        // What the hand holds, or has just let go of, lies on top.
        order.sort_by_key(|card| (card.lift.part() > 0., card.height));
        let carried = self.hand.as_ref().filter(|hand| hand.carries);
        let mut out = Vec::new();
        let ends = |link: &desks::Link| {
            let place = |id: usize| {
                let card = desk.cards.iter().find(|card| card.id == id)?;
                let there = card.leaving.is_none();
                there.then(|| Self::place(card, desk.pan, well))
            };
            let (a, b) = (place(link.from.0)?, place(link.to.0)?);
            // The line leaves each card on the side that faces the other.
            Some(if a.x + a.w / 2. <= b.x + b.w / 2. {
                (a.right(link.from.1), b.left(link.to.1))
            } else {
                (a.left(link.from.1), b.right(link.to.1))
            })
        };
        // The lines run under every card, and each card keeps their ends on it.
        let mut pairs = Vec::new();
        let mut met = Vec::new();
        for link in &desk.links {
            if let Some((from, to)) = ends(link) {
                met.extend([(link.from.0, from), (link.to.0, to)]);
                pairs.push((from, to));
            }
        }
        out.push(ground::links(pairs).into_any_element());
        for card in order {
            let id = card.id;
            let place = Self::place(card, desk.pan, well);
            let touch = Touch::new(&("card", id).into(), Default::default(), window, cx);
            let hold = Hold {
                lift: card.lift.part(),
                over: carried.is_none() && touch.pointer(cx) != Pointer::Away,
                chosen: self.chosen == Some(id) && carried.is_none() || touch.shows_focus(window),
            };
            let there = card.leaving.map_or(1., |leaving| leaving.part());
            let (take, menu) = (view.clone(), view.clone());
            let keys = view.clone();
            let el = div()
                .id(("card", id))
                .aria_label(card.name())
                .absolute()
                .left(place.x)
                .top(place.y)
                .w(place.w)
                .when(there < 1., |el| el.opacity(arrival(there, 0.)))
                .child(self.face(card, hold, window, cx));
            let el = touch
                .wire(
                    el,
                    Some(act(&view, move |this, _, _| this.chosen = Some(id))),
                )
                .on_mouse_down(MouseButton::Left, move |event, _, cx| {
                    cx.stop_propagation();
                    take.update(cx, |this, cx| {
                        this.take(id, event);
                        cx.notify();
                    })
                })
                .on_mouse_down(MouseButton::Right, move |event, window, cx| {
                    cx.stop_propagation();
                    menu.update(cx, |this, cx| {
                        this.chosen = Some(id);
                        this.menu_for = Some(id);
                        let at = event.position;
                        this.card_menu.update(cx, |flyout, cx| {
                            flyout.open_at(at, window, cx);
                            cx.notify();
                        });
                        cx.notify();
                    })
                })
                .on_key_down(move |event, _, cx| {
                    keys.update(cx, |this, cx| this.card_keys(id, event, cx));
                });
            out.push(el.into_any_element());
            let here = met.iter().filter(|(card, _)| *card == id);
            out.extend(here.map(|(_, at)| ground::link_end(*at, &look)));
        }
        out
    }

    /// Arrows move a card from dot to dot, and Delete takes it away.
    fn card_keys(&mut self, id: usize, event: &KeyDownEvent, cx: &mut Context<Self>) {
        let way = match event.keystroke.key.as_str() {
            "left" => point(-size::grid(), px(0.)),
            "right" => point(size::grid(), px(0.)),
            "up" => point(px(0.), -size::grid()),
            "down" => point(px(0.), size::grid()),
            "backspace" | "delete" => {
                cx.stop_propagation();
                self.remove(id, cx);
                return;
            }
            _ => return,
        };
        cx.stop_propagation();
        if let Some(card) = self.card(id) {
            card.at += way;
        }
        cx.notify();
    }

    pub(super) fn menu_of(&self, id: usize, cx: &Context<Self>) -> Menu {
        let view = cx.entity();
        let watching = self.watching.contains(&id);
        let to = self.desks.all[..self.desks.workspaces()]
            .iter()
            .enumerate()
            .filter(|(i, _)| *i != self.here)
            .map(|(i, desk)| {
                let name = desk.name.clone();
                MenuItem::new(("to", i), name)
                    .sign(desk.sign)
                    .on_press(press(act(&view, move |this, _, cx| {
                        this.move_to(id, i, cx)
                    })))
            })
            .collect();
        let watch = MenuItem::new("watch", "Keep watching")
            .sign(Sign::NeedsYou)
            .on_press(press(act(&view, move |this, _, _| {
                if !this.watching.remove(&id) {
                    this.watching.insert(id);
                }
            })));
        Menu::new("card-menu", px(248.))
            .group(vec![
                MenuItem::new("show", "Show all of it")
                    .sign(Sign::Open)
                    .on_press(press(act(&view, move |this, window, cx| {
                        this.show(id, window, cx)
                    }))),
                MenuItem::new("ask", "Ask about this")
                    .sign(Sign::Comment)
                    .on_press(press(act(&view, move |this, window, cx| {
                        this.agent = true;
                        this.turn_field(true, window, cx);
                    }))),
                MenuItem::new("move", "Move to")
                    .sign(Sign::Folder)
                    .opens(Menu::new("move-to", px(200.)).group(to)),
                if watching { watch.ticked() } else { watch },
                MenuItem::new("phone", "Open on the phone")
                    .sign(Sign::Share)
                    .disabled(true),
            ])
            .group(vec![MenuItem::new("remove", "Remove")
                .sign(Sign::Delete)
                .keys("⌫")
                .danger()
                .on_press(press(act(&view, move |this, _, cx| {
                    this.remove(id, cx)
                })))])
    }
}
