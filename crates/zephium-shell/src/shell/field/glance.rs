//! What the person had in front of them last: a way back to it at a glance, or
//! something that comes along with a question.

use gpui::{
    AnyElement, Context, IntoElement as _, ParentElement as _, Pixels, SharedString, Styled as _,
    Window,
};
use zephium_ui::parts::field::piece::{gap, Along};
use zephium_ui::parts::field::sites::Site;
use zephium_ui::parts::field::under::{Glance, Glances};
use zephium_ui::parts::{Body, Button, ButtonKind, Menu, MenuItem, Opens, Typed as _};
use zephium_ui::sign::{Glyph, Sign};
use zephium_ui::tokens::{size, space, text, ActiveLook as _};

use super::{card_sign, Pick};
use crate::model::CardId;
use crate::pages::runs::Selection;
use crate::shell::{Place, Shell};

/// The most things one question can be about.
const ABOUT: usize = 8;
/// How many of them have room on the piece.
const SHOWN: usize = 3;
/// The most things the menu offers; the last ones the person was at.
const OFFERED: usize = 10;

impl Shell {
    /// The things shown, the last one first. The page in front is no way
    /// back.
    pub(in crate::shell) fn glances(&self) -> Vec<CardId> {
        let front = self.page_in_front();
        let mut list = self.recent_list();
        list.retain(|id| Some(*id) != front && self.board.borrow().faces.contains_key(id));
        list.truncate(Glances::MANY);
        list
    }

    fn page_in_front(&self) -> Option<CardId> {
        let there = self.place != Place::Canvas;
        there.then(|| self.front_card()).flatten()
    }

    /// Whether the places are shown: while nothing is typed.
    pub(in crate::shell) fn glancing(&self, cx: &gpui::App) -> bool {
        self.field.target == super::Target::New
            && self.field.site.is_none()
            && self.field.against.is_none()
            && !self.agent_first()
            && self.field.text(cx).trim().is_empty()
            && !self.glances().is_empty()
    }

    pub(in crate::shell) fn glance_strip(&self, wide: Pixels, cx: &Context<Self>) -> AnyElement {
        let look = cx.look();
        let mut ids = self.glances();
        // Fewer of them, and each can be made out.
        let many = (wide / size::glance_least()).floor().max(2.) as usize;
        ids.truncate(many);
        self.field.glances.set(many);
        let board = self.board.borrow();
        let places = ids
            .iter()
            .filter_map(|id| {
                let Some(face) = board.faces.get(id) else {
                    // A search lies here without being a card.
                    let layer = self.search_of(*id, cx)?;
                    let (name, picture) = layer.read(cx).at_a_glance()?;
                    let sign = |side, ink| {
                        let sign = Glyph::new(Sign::Search).size(side).color(ink);
                        sign.into_any_element()
                    };
                    return Some(Glance {
                        name,
                        picture,
                        mark: sign(size::mark(), look.ink.secondary),
                        large: sign(space::s24(), look.ink.tertiary),
                    });
                };
                let icon = board.icon(*id, face.site.as_deref());
                let sign = self.card(*id).map_or(Sign::File, |c| card_sign(&c.kind));
                let draw = |side, ink| match (&icon, &face.site) {
                    _ if face.pdf => Glyph::new(Sign::Pdf)
                        .size(side)
                        .color(ink)
                        .into_any_element(),
                    (Some(_), _) | (None, Some(_)) => Site {
                        name: face.site.clone().unwrap_or_default().into(),
                        mark: icon.clone(),
                    }
                    .draw(side, &look),
                    _ => Glyph::new(sign).size(side).color(ink).into_any_element(),
                };
                Some(Glance {
                    name: face.title.clone(),
                    picture: board.media.picture(*id),
                    mark: draw(size::mark(), look.ink.secondary),
                    large: draw(space::s24(), look.ink.tertiary),
                })
            })
            .collect();
        let shell = cx.weak_entity();
        let over = cx.weak_entity();
        Glances::new("glances", "Where you were", places)
            .room(many)
            .chosen(self.field.glance)
            .on_over(move |at, _, cx| {
                let _ = over.update(cx, |this, cx| {
                    this.field.glance = at;
                    this.field.by_keys = false;
                    cx.notify();
                });
            })
            .on_press(move |i, window, cx| {
                if let Some(id) = ids.get(i).copied() {
                    let _ = shell.update(cx, |this, cx| this.pick(Pick::Card(id), window, cx));
                }
            })
            .into_any_element()
    }

    /// The arrows go through the places and on to the rows under them.
    pub(in crate::shell) fn glance_key(
        &mut self,
        key: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let many = self.glances().len().min(self.field.glances.get().max(1));
        let rows = self.field.rows.len();
        let next = match (key, self.field.glance) {
            ("right", Some(at)) => Some((at + 1) % many),
            ("left", Some(at)) => Some((at + many - 1) % many),
            ("right" | "left", None) => Some(0),
            ("down", Some(_)) if rows > 0 => {
                self.field.highlight = 0;
                None
            }
            ("up", None) if self.field.highlight == 0 => Some(0),
            ("down", None) if rows == 0 => Some(0),
            _ => return false,
        };
        self.field.glance = next;
        self.field.by_keys = true;
        cx.notify();
        true
    }

    /// What comes along with the question: the page that is open, unless it
    /// was left out, and what was added.
    pub(in crate::shell) fn comes_along(&self) -> Vec<CardId> {
        let front = self.page_in_front().filter(|_| !self.field.alone);
        let added = self.field.attached.iter().copied();
        let mut all: Vec<_> = front.into_iter().collect();
        all.extend(added.filter(|id| Some(*id) != front));
        all
    }

    /// Takes something along, or leaves it out.
    pub(in crate::shell) fn turn_along(
        &mut self,
        id: CardId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let there = self.comes_along();
        self.field.attached.retain(|added| *added != id);
        if there.contains(&id) {
            self.field.alone |= self.page_in_front() == Some(id);
        } else if there.len() >= ABOUT {
            self.notice("A question can be about eight things.", cx);
        } else if self.page_in_front() == Some(id) {
            self.field.alone = false;
        } else {
            self.field.attached.push(id);
        }
        self.field.focus(window, cx);
        cx.notify();
    }

    /// The things a question is about, as they are now.
    pub(in crate::shell) fn attached(&mut self) -> Vec<Selection> {
        let bindings = &self.store.state.canvas.bindings;
        std::mem::take(&mut self.field.attached)
            .into_iter()
            .filter_map(|card| {
                Some(Selection {
                    card,
                    changed: *bindings.cards.get(&card)?,
                    quote: None,
                })
            })
            .collect()
    }

    /// Its name and its mark.
    fn name_and_mark(
        &self,
        id: CardId,
        side: gpui::Pixels,
        cx: &Context<Self>,
    ) -> (SharedString, AnyElement) {
        let look = cx.look();
        let sign = |sign| {
            let sign = Glyph::new(sign).size(side).color(look.ink.secondary);
            sign.into_any_element()
        };
        let board = self.board.borrow();
        let Some(face) = board.faces.get(&id) else {
            let layer = self.search_of(id, cx);
            let name = layer.and_then(|layer| layer.read(cx).at_a_glance());
            let name = name.map_or("A search".into(), |(name, _)| name);
            return (name, sign(Sign::Search));
        };
        let icon = board.icon(id, face.site.as_deref());
        let mark = match (&icon, &face.site) {
            _ if face.pdf => sign(Sign::Pdf),
            (None, None) => sign(self.card(id).map_or(Sign::File, |c| card_sign(&c.kind))),
            (_, site) => Site {
                name: site.clone().unwrap_or_default().into(),
                mark: icon,
            }
            .draw(side, &look),
        };
        (face.title.clone(), mark)
    }

    /// What comes along, each to be left out with one press. One says its
    /// name, several only show their marks.
    pub(super) fn along(&self, short: bool, cx: &Context<Self>) -> Vec<AnyElement> {
        let all = self.comes_along();
        let short = short || all.len() > 1;
        let shown = all.iter().take(SHOWN).enumerate().map(|(i, id)| {
            let (name, mark) = self.name_and_mark(*id, size::mark(), cx);
            let id = *id;
            Along::new(
                ("along", i),
                name,
                mark,
                self.on_shell(cx, move |this, window, cx| this.turn_along(id, window, cx)),
            )
            .short(short)
            .into_any_element()
        });
        let more = all.len().saturating_sub(SHOWN);
        let more = (more > 0).then(|| {
            gpui::div()
                .flex_none()
                .step(text::small())
                .text_color(cx.look().ink.tertiary)
                .child(format!("+{more}"))
                .into_any_element()
        });
        shown.chain(more).collect()
    }

    /// What else can come along.
    pub(super) fn attach_choice(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let along = self.comes_along();
        let mut list = self.recent_list();
        list.retain(|id| self.board.borrow().faces.contains_key(id));
        // The page in front and what was added stand first.
        list.retain(|id| !along.contains(id));
        let list: Vec<_> = along.iter().copied().chain(list).take(OFFERED).collect();
        if list.is_empty() {
            return None;
        }
        let lines = list.into_iter().enumerate().map(|(i, id)| {
            let (name, mark) = self.name_and_mark(id, size::mark(), cx);
            let line = MenuItem::new(("attach", i), name).lead(mark).on_press(
                self.on_shell(cx, move |this, window, cx| this.turn_along(id, window, cx)),
            );
            if along.contains(&id) {
                line.ticked()
            } else {
                line
            }
        });
        let menu = Menu::new("attach-menu", size::menu_wide());
        let menu = menu.titled("Ask about", lines.collect());
        let opens = Opens::new(
            "attach-opens",
            |open, key| {
                Button::icon("attach-choice", Sign::Add, "Ask about something else")
                    .kind(ButtonKind::Bare)
                    .on(open)
                    .on_press(move |window, cx| key(window, cx))
            },
            Body::Menu(menu),
        );
        Some(
            opens
                .anchor(gpui::Anchor::TopRight)
                .gap(gap())
                .into_any_element(),
        )
    }
}
