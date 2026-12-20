use super::*;
use gpui::{ScrollDelta, ScrollEvent, StatefulInteractiveElement as _, TouchPhase};
use zephium_core::product::AppAction;
use zephium_ui::parts::sidebar::{Carry, Target};
use zephium_ui::tokens::{space, ActiveLook as _};

impl Shell {
    pub(in crate::shell) fn space_at(&mut self, i: usize, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(space) = self.store.state.places.spaces.get(i) {
            self.select_space(space.id, w, cx);
        }
    }
    fn adjacent(&self, step: isize) -> Option<usize> {
        let places = &self.store.state.places;
        let here = places.spaces.iter().position(|v| v.id == places.space)?;
        here.checked_add_signed(step)
            .filter(|i| *i < places.spaces.len())
    }
    pub(in crate::shell) fn step_space(
        &mut self,
        step: isize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(index) = self.adjacent(step) {
            self.space_at(index, w, cx);
        }
    }
    fn end_swipe(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.side.swiping = false;
        self.side.swipe_end = None;
        let dx = std::mem::take(&mut self.side.swipe);
        if dx.abs() > f32::from(size::sidebar()) * 0.28 {
            self.step_space(-dx.signum() as isize, w, cx);
        }
        cx.notify();
    }
    pub(super) fn swipe_offset(&self) -> Pixels {
        if self.reduce() {
            return px(0.);
        }
        let dx = self.side.swipe;
        let end = self.adjacent(-dx.signum() as isize).is_none();
        let limit = f32::from(size::sidebar()) * if end { 0.1 } else { 0.85 };
        px(dx / (1. + dx.abs() / limit))
    }
    pub(super) fn swipe_space(&mut self, e: &ScrollEvent, w: &mut Window, cx: &mut Context<Self>) {
        if self.store.link.private {
            return;
        }
        // A tilted wheel supplies steps without a release.
        let wheel = cfg!(windows) && matches!(e.delta, ScrollDelta::Lines(_));
        let delta = match e.delta {
            ScrollDelta::Pixels(delta) => delta,
            ScrollDelta::Lines(_) if wheel => e.delta.pixel_delta(size::row()),
            _ => return,
        };
        if e.touch_phase == TouchPhase::Started {
            self.side.swipe = 0.;
            self.side.swiping = true;
            self.side.swipe_end = None;
        }
        if self.side.swipe == 0. && delta.x.abs() <= delta.y.abs() {
            if matches!(e.touch_phase, TouchPhase::Ended | TouchPhase::Cancelled) {
                self.side.swiping = false;
            }
            return;
        }
        // What glides on after the fingers lift moves nothing here.
        if !wheel && !self.side.swiping {
            return;
        }
        self.side.swipe += f32::from(delta.x);
        match e.touch_phase {
            TouchPhase::Cancelled => {
                self.side.swipe = 0.;
                self.side.swiping = false;
                self.side.swipe_end = None;
            }
            TouchPhase::Ended => self.end_swipe(w, cx),
            TouchPhase::Moved if wheel => {
                self.side.swipe_end = Some(cx.spawn_in(w, async move |this, cx| {
                    cx.background_executor()
                        .timer(zephium_ui::motion::REVEAL)
                        .await;
                    let _ = this.update_in(cx, |s, w, cx| s.end_swipe(w, cx));
                }));
            }
            _ => {}
        }
        cx.stop_propagation();
        cx.notify();
    }
    pub(super) fn space_marks(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let places = &self.store.state.places;
        if self.store.link.private || places.spaces.len() < 2 {
            return None;
        }
        let look = cx.look();
        let over = look.fill.quiet_on;
        let dots = places.spaces.iter().enumerate().map(|(i, s)| {
            let here = places.space == s.id;
            let name = s.name.clone();
            let id = s.id;
            div()
                .id(("space-mark", i))
                .flex()
                .items_center()
                .justify_center()
                .size(size::icon_m())
                .rounded_full()
                .tooltip(move |_, cx| zephium_ui::parts::Tooltip::new(name.clone()).view(cx))
                .on_click(cx.listener(move |this, _, w, cx| this.select_space(id, w, cx)))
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
                .child(
                    div()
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
        use m::{Ask, Destination, Intent};
        if !to.accepts(from) {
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
            (Carry::Row { id, .. }, Target::After(other)) => Ask::ReorderRow {
                card: id.into(),
                after: Some(other.into()),
            },
            (Carry::Row { id, .. }, Target::Workspace(other, _))
                if self.workspace() == Some(other.into()) =>
            {
                Ask::ReorderRow {
                    card: id.into(),
                    after: None,
                }
            }
            (Carry::Row { id, .. }, Target::Workspace(dest, _)) => Ask::Edit(Intent::Move {
                cards: vec![id.into()],
                to: Destination::Existing(dest.into()),
            }),
            (Carry::Row { id, .. }, Target::Space(space)) => Ask::Edit(Intent::Move {
                cards: vec![id.into()],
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
            swipe(
                b,
                &[(Started, 10.), (Moved, 20.), (Ended, 0.), (Moved, 400.)],
            )?;
            assert_eq!(b.read(|s| (s.side.swipe, s.side.swiping)), (0., false));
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
            assert_eq!(b.read(|s| s.side.swipe), 0.);
            Ok(())
        })
    }
}
