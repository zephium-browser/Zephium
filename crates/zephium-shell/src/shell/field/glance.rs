//! What the person had in front of them last, at a glance: a way back to it,
//! or something to ask about.

use gpui::{div, AnyElement, Context, IntoElement, ParentElement as _, Styled as _, Window};
use zephium_ui::parts::field::sites::Site;
use zephium_ui::parts::field::under::{Glance, Glances};
use zephium_ui::sign::{Glyph, Sign};
use zephium_ui::tokens::{size, space, ActiveLook as _};

use super::{card_sign, Pick};
use crate::model::CardId;
use crate::pages::runs::Selection;
use crate::shell::{Place, Shell};

/// The most things one question can be about.
const ABOUT: usize = 8;

impl Shell {
    /// The things shown, the last one first. The page in front is no way
    /// back, but it is what a question is about most often.
    pub(in crate::shell) fn glances(&self) -> Vec<CardId> {
        let asks = self.agent_first();
        let front = (self.place != Place::Canvas)
            .then(|| self.front_card())
            .flatten();
        let mut list = self.recent_list();
        list.retain(|id| self.board.borrow().faces.contains_key(id));
        if let Some(front) = front {
            list.retain(|id| *id != front);
            if asks {
                list.insert(0, front);
            }
        }
        // What was added stays in sight, and nothing else moves for it.
        let first: Vec<_> = list.iter().copied().take(Glances::MANY).collect();
        let hidden = self.field.attached.iter().filter(|id| !first.contains(id));
        let mut shown: Vec<_> = hidden.copied().collect();
        shown.extend(first);
        shown.truncate(Glances::MANY);
        shown
    }

    /// Whether the places are shown: while nothing is typed, and beside a
    /// question for as long as it is written.
    pub(in crate::shell) fn glancing(&self, cx: &gpui::App) -> bool {
        self.field.target == super::Target::New
            && self.field.site.is_none()
            && self.field.against.is_none()
            && (self.agent_first() || self.field.text(cx).trim().is_empty())
            && !self.glances().is_empty()
    }

    pub(in crate::shell) fn glance_strip(&self, cx: &Context<Self>) -> AnyElement {
        let look = cx.look();
        let asks = self.agent_first();
        let ids = self.glances();
        let board = self.board.borrow();
        let search = self.search.read(cx);
        let places = ids
            .iter()
            .filter_map(|id| {
                let ticked = asks && self.field.attached.contains(id);
                let Some(face) = board.faces.get(id) else {
                    // A search lies here without being a card.
                    let (name, picture) = search.at_a_glance(*id)?;
                    let sign = |side, ink| {
                        let sign = Glyph::new(Sign::Search).size(side).color(ink);
                        sign.into_any_element()
                    };
                    return Some(Glance {
                        name,
                        picture,
                        mark: sign(size::mark(), look.ink.secondary),
                        large: sign(space::s24(), look.ink.tertiary),
                        ticked,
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
                    ticked,
                })
            })
            .collect();
        let shell = cx.weak_entity();
        let over = cx.weak_entity();
        Glances::new(
            "glances",
            if asks { "Ask about" } else { "Where you were" },
            places,
        )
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
                let _ = shell.update(cx, |this, cx| this.press_glance(id, window, cx));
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
        let many = self.glances().len();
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

    /// Goes back there, or asks about it.
    pub(in crate::shell) fn press_glance(
        &mut self,
        id: CardId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.agent_first() {
            return self.pick(Pick::Card(id), window, cx);
        }
        let added = &mut self.field.attached;
        match added.iter().position(|a| *a == id) {
            Some(at) => {
                added.remove(at);
            }
            None if added.len() < ABOUT => added.push(id),
            None => return self.notice("A question can be about eight things.", cx),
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

    /// What is added, small, beside the model.
    pub(in crate::shell) fn attached_marks(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let look = cx.look();
        let added = &self.field.attached;
        if added.is_empty() {
            return None;
        }
        let board = self.board.borrow();
        let marks = added.iter().take(3).map(|id| {
            let Some(face) = board.faces.get(id) else {
                let sign = Glyph::new(Sign::Search).size(size::mark());
                return sign.color(look.ink.secondary).into_any_element();
            };
            let site = Site {
                name: face
                    .site
                    .clone()
                    .unwrap_or_else(|| face.title.to_string())
                    .into(),
                mark: board.icon(*id, face.site.as_deref()),
            };
            site.draw(size::mark(), &look)
        });
        Some(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(space::s4())
                .px(space::s6())
                .children(marks)
                .into_any_element(),
        )
    }
}
