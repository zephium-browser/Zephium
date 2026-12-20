use super::*;
use gpui::StatefulInteractiveElement as _;
use zephium_core::product::AppAction;
use zephium_ui::parts::sidebar::{Carry, Target};
use zephium_ui::tokens::{space, ActiveLook as _};

impl Shell {
    pub(super) fn space_marks(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let places = &self.store.state.places;
        if self.store.link.private || places.spaces.len() < 2 {
            return None;
        }
        let look = cx.look();
        let over = look.fill.quiet_on;
        let travel = self.dot_travel();
        let dots = places.spaces.iter().enumerate().map(|(i, s)| {
            let here = places.space == s.id;
            let name = s.name.clone();
            let id = s.id;
            div()
                .id(("space-mark", i))
                .relative()
                .child(
                    self.side
                        .targets
                        .area(Target::Space(u128::from_be_bytes(id.bytes()))),
                )
                .flex()
                .items_center()
                .justify_center()
                .size(size::icon_m())
                .rounded_full()
                .tooltip(move |_, cx| zephium_ui::parts::Tooltip::new(name.clone()).view(cx))
                .on_click(cx.listener(move |this, _, w, cx| this.space_at(i, w, cx)))
                .drag_over::<Carry>(move |style, d, _, _| {
                    if !here && matches!(d, Carry::Row { .. }) {
                        style.bg(over)
                    } else {
                        style
                    }
                })
                .on_drop(cx.listener(move |this, d: &Carry, w, cx| {
                    if !here {
                        this.drop_side(*d, Target::Space(u128::from_be_bytes(id.bytes())), w, cx)
                    }
                }))
                .role(gpui::Role::Button)
                .aria_label(s.name.clone())
                .aria_selected(here)
                .child(
                    div()
                        .relative()
                        .left(if here {
                            size::icon_m() * travel
                        } else {
                            px(0.)
                        })
                        .rounded_full()
                        .size(if here { space::s6() } else { space::s4() })
                        .bg(if here {
                            look.ink.primary
                        } else {
                            look.ink.tertiary
                        }),
                )
        });
        Some(
            div()
                .flex()
                .flex_wrap()
                .justify_center()
                .children(dots)
                .into_any_element(),
        )
    }

    pub(in crate::shell) fn drop_side(
        &mut self,
        from: Carry,
        to: Target,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let cards = if let Carry::Row { id, .. } = from {
            vec![id.into()]
        } else {
            Vec::new()
        };
        self.drop_cards(from, to, cards, w, cx)
    }

    pub(super) fn drop_cards(
        &mut self,
        from: Carry,
        to: Target,
        cards: Vec<CardId>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use m::{Ask, Destination, Intent};
        if !to.accepts(from) {
            return;
        }
        if cards.len() > 1 && matches!(to, Target::Tile(_) | Target::Apps) {
            return;
        }
        self.side.dropped = true;
        self.side.focus.focus(w, cx);
        let ask = match (from, to) {
            (Carry::Task(id), Target::Workspace(dest, _)) => {
                return self.drop_task(
                    id.into(),
                    zephium_core::product::TaskChange::Workspace(dest.into()),
                    cx,
                )
            }
            (Carry::Workspace(id), Target::Workspace(_, to)) => Ask::Reorder {
                workspace: id.into(),
                to,
            },
            (Carry::App(id), Target::Tile(to)) => Ask::App(AppAction::Reorder(id.into(), to)),
            (Carry::App(id), Target::Workspace(dest, _)) => {
                Ask::App(AppAction::Keep(id.into(), dest.into()))
            }
            (Carry::Row { id, page: true }, Target::Tile(_) | Target::Apps) => {
                self.then(Ask::App(AppAction::Make(id.into())), |s, d, w, cx| {
                    if let Some(id) = d.and_then(|d| d.card)
                        && s.store.state.canvas.front() == Some(id)
                    {
                        s.show_page(id, w, cx);
                    }
                });
                return;
            }
            (Carry::Row { .. }, Target::After(other)) => {
                if cards.contains(&other.into()) {
                    return;
                }
                Ask::ReorderRows(cards, Some(other.into()))
            }
            (Carry::Row { .. }, Target::Workspace(other, _))
                if self.workspace() == Some(other.into()) =>
            {
                Ask::ReorderRows(cards, None)
            }
            (Carry::Row { .. }, Target::Workspace(dest, _)) => Ask::Edit(Intent::Move {
                cards,
                to: Destination::Existing(dest.into()),
            }),
            (Carry::Row { .. }, Target::Space(space)) => Ask::Edit(Intent::Move {
                cards,
                to: Destination::New {
                    space: space.into(),
                    name: String::new(),
                },
            }),
            _ => return,
        };
        self.enqueue(ask);
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell::bench::{run, Bench};
    use gpui::{ScrollDelta, ScrollEvent, TouchPhase};

    fn here(b: &mut Bench) -> Option<usize> {
        b.read(|s| {
            let places = &s.store.state.places;
            places.spaces.iter().position(|v| v.id == places.space)
        })
    }

    fn swipe(b: &mut Bench, parts: &[(TouchPhase, f32)]) -> anyhow::Result<()> {
        b.update(|s, w, cx| {
            for (touch_phase, x) in parts {
                let delta = ScrollDelta::Pixels(gpui::point(px(*x), px(0.)));
                let event = ScrollEvent {
                    delta,
                    touch_phase: *touch_phase,
                    ..Default::default()
                };
                s.swipe_space(&event, w, cx);
            }
        })
    }

    #[test]
    fn only_the_fingers_move_between_spaces_and_not_the_glide() -> anyhow::Result<()> {
        use TouchPhase::{Ended, Moved, Started};
        run(|b| {
            b.update(Shell::create_space)?;
            b.settle(|_| true, |s| s.store.state.places.spaces.len() == 2)?;
            assert_eq!(here(b), Some(1));
            // A short swipe stays, however far it glides.
            swipe(b, &[(Started, 1.), (Moved, 2.), (Ended, 0.), (Moved, 400.)])?;
            b.settle(|_| true, |s| s.swipe_offset() == px(0.))?;
            assert_eq!(here(b), Some(1));
            // A long one moves once, as the fingers lift.
            swipe(
                b,
                &[(Started, 10.), (Moved, 200.), (Ended, 0.), (Moved, 400.)],
            )?;
            b.settle(
                |_| true,
                |s| {
                    let places = &s.store.state.places;
                    places.spaces.first().is_some_and(|v| v.id == places.space)
                },
            )?;
            b.settle(|_| true, |s| s.swipe_offset() == px(0.))?;
            Ok(())
        })
    }
}
