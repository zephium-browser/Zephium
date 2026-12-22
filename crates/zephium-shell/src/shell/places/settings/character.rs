//! Who does the work: its character, its feathers and its name.

use super::*;
use crate::shell::creature::{chosen, tile, Creature, Kin, State};
use zephium_ui::parts::Word;

/// A long name would push away what it does.
pub(super) const NAME: usize = 24;

/// One picture's own size, so that nothing of it is lost.
fn large() -> gpui::Pixels {
    gpui::px(196.)
}

impl Shell {
    pub(super) fn character_part(&mut self, w: &mut Window, cx: &mut Context<Self>) -> Part {
        let now = Kin::named(&self.word(P::Character, "")).unwrap_or_else(chosen);
        let works = self.is_on(P::Agents, true) && self.is_on(P::Work, true);
        let still = cx.look().reduce_motion;
        let it = match &self.everyday.settings.creature {
            Some(it) => it.clone(),
            None => {
                // It wakes when somebody comes to see it.
                let it = cx.new(|_| Creature::new(now, State::Sleeps, large()));
                if works {
                    it.update(cx, |it, cx| it.to(State::Rests, still, cx));
                }
                self.everyday.settings.creature = Some(it.clone());
                it
            }
        };
        let (other, state) = it.update(cx, |it, cx| {
            let other = it.become_kin(now, cx);
            if !works {
                it.to(State::Sleeps, still, cx);
            } else if self.everyday.settings.slept {
                it.to(State::Rests, still, cx);
            }
            (other, it.state())
        });
        if other {
            // The name it goes by, unless it was given one.
            self.everyday.settings.typed.remove("character-name");
        }
        self.everyday.settings.slept = !works;
        let look = cx.look();

        let words = State::ALL.into_iter().map(|one| {
            let it = it.clone();
            let press = act(cx, move |_, _, cx| {
                it.update(cx, |it, cx| it.to(one, still, cx));
                cx.notify();
            });
            Word::new(("character-state", one as usize), one.label(), one == state)
                .disabled(!works)
                .on_press(press)
        });
        let stage = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .items_center()
            .child(
                div()
                    .flex_1()
                    .flex()
                    .items_center()
                    .pt(space::s12())
                    .child(it.clone()),
            )
            .child(div().flex().children(words));

        let pick = |kin: Kin, label: &'static str, cx: &mut Context<Self>| {
            let press = act(cx, move |this, _, cx| {
                this.set(P::Character, V::Text(kin.id().into()), cx)
            });
            let chosen = if label == kin.who() {
                kin.who() == now.who()
            } else {
                kin == now
            };
            PictureTile::new(
                gpui::SharedString::from(format!("character-{}-{label}", kin.id())),
                label,
                chosen,
            )
            .child(tile(kin, size::control_l() + space::s8()))
            .on_press(press)
        };
        let mut seen = Vec::new();
        for kin in Kin::all() {
            if !seen.iter().any(|one: &Kin| one.who() == kin.who()) {
                seen.push(kin);
            }
        }
        let who: Vec<_> = seen.into_iter().map(|k| pick(k, k.who(), cx)).collect();
        let coats: Vec<_> = Kin::all()
            .filter(|kin| kin.who() == now.who())
            .filter_map(|kin| Some(pick(kin, kin.feathers()?, cx)))
            .collect();
        let row = |words: &'static str, now: &'static str, tiles: Vec<PictureTile>| {
            div()
                .flex()
                .flex_col()
                .gap(space::s8())
                .child(
                    div()
                        .flex()
                        .gap(space::s6())
                        .step(text::label())
                        .child(words)
                        .child(div().text_color(look.ink.tertiary).child(now)),
                )
                .child(div().flex().gap(space::s6()).children(tiles))
        };
        let called = match self.word(P::CharacterName, "") {
            name if name.is_empty() => now.who().to_owned(),
            name => name,
        };
        let name = self.typed(
            "character-name",
            now.who(),
            called,
            move |this, words, cx| {
                let name: String = words.chars().take(NAME).collect();
                // Its own name is not something to keep.
                let name = if name == now.who() {
                    String::new()
                } else {
                    name
                };
                this.set(P::CharacterName, V::Text(name), cx);
                false
            },
            w,
            cx,
        );
        let wide = size::kept() * 2.08;
        let choices = div()
            .flex_none()
            .w(wide)
            .flex()
            .flex_col()
            .gap(space::s16())
            .child(TextField::new(&name, "Name", wide))
            .child(
                div()
                    .step(text::small())
                    .text_color(look.ink.secondary)
                    .child(now.about()),
            )
            .child(row("Character", now.who(), who))
            .children(now.feathers().map(|now| row("Feathers", now, coats)));
        let whole = div()
            .w_full()
            // As high for those without feathers, so nothing under it moves.
            .min_h(size::kept() * 2.6)
            .p(space::s12())
            .flex()
            .gap(space::s16())
            .child(stage)
            .child(
                div()
                    .flex_none()
                    .w(gpui::px(1.))
                    .bg(look.ink.faint.opacity(0.5)),
            )
            .child(choices);
        Part::new(
            "",
            vec![(
                "character face agent pip puff pebble kite bird cloud stone name feathers look"
                    .into(),
                whole.into_any_element(),
            )],
        )
    }
}

#[cfg(test)]
impl Shell {
    /// What it does on the page, for a picture of it.
    pub(in crate::shell) fn pose(&mut self, state: State, still: bool, cx: &mut Context<Self>) {
        if let Some(it) = self.everyday.settings.creature.clone() {
            it.update(cx, |it, cx| it.to(state, still, cx));
            cx.notify();
        }
    }
}
