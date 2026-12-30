use super::*;
use gpui::{ScrollDelta, ScrollEvent, TouchPhase};
use std::time::Instant;
use zephium_ui::motion::{self, Spring};

#[derive(Default)]
pub(super) struct Swipe {
    source: Option<m::SpaceId>,
    places: std::sync::Weak<zephium_host::contract::Places>,
    pub(super) pages: HashMap<m::SpaceId, zephium_host::contract::SidebarPage>,
    loads: HashMap<m::SpaceId, gpui::Task<()>>,
    hand: Option<Hand>,
    landing: Option<Spring>,
    destination: Option<m::SpaceId>,
    waiting: bool,
}

#[derive(Default)]
struct Hand {
    wheel: bool,
    wheel_end: Option<gpui::Task<()>>,
    x: f32,
    last: Option<Instant>,
    velocity: f32,
}

impl Swipe {
    pub(super) fn hide(&mut self) {
        if self.hand.as_ref().is_some_and(|hand| !hand.wheel) {
            self.hand = None;
        }
    }
}

impl Hand {
    fn push(&mut self, dx: f32, now: Instant, width: f32) {
        if dx == 0. {
            return;
        }
        let dt = self.last.replace(now).map_or(1. / 60., |then| {
            now.saturating_duration_since(then)
                .as_secs_f32()
                .max(1. / 120.)
        });
        let v = dx / dt;
        self.velocity = if v * self.velocity <= 0. {
            v
        } else {
            self.velocity * 0.55 + v * 0.45
        };
        self.x = (self.x + dx).clamp(-width, width);
    }
    fn release(&self, now: Instant, width: f32) -> (isize, f32) {
        // A Windows tilt is a step, even when the configured character
        // count moves less than half the sidebar. Its parts share one timer.
        if self.wheel {
            return (
                if self.x == 0. {
                    0
                } else {
                    -self.x.signum() as isize
                },
                0.,
            );
        }
        let velocity = if self
            .last
            .is_some_and(|then| now.saturating_duration_since(then) < motion::FADE)
        {
            self.velocity
        } else {
            0.
        };
        let projected = self.x + velocity * motion::FADE.as_secs_f32();
        let step = if projected * self.x > 0. && projected.abs() > width / 2. {
            -projected.signum() as isize
        } else {
            0
        };
        (step, velocity)
    }
}

impl Shell {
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
        if let Some(i) = self.adjacent(step) {
            self.space_at(i, w, cx);
        }
    }

    pub(in crate::shell) fn space_at(&mut self, i: usize, w: &mut Window, cx: &mut Context<Self>) {
        let Some(space) = self.store.state.places.spaces.get(i).map(|s| s.id) else {
            return;
        };
        if self.store.link.private || self.side.swipe.waiting {
            return;
        }
        // Nothing slides where nobody sees it.
        if !self.shows_home() {
            self.side.swipe = Swipe::default();
            self.select_space(space, w, cx);
            return;
        }
        self.prepare_neighbours(cx);
        let Some(here) = self.adjacent(0) else { return };
        let amount = (here as f32 - i as f32).signum();
        let amount = if i == here { 0. } else { amount };
        let mut spring = Spring::with(f32::from(self.swipe_offset()), motion::SELECT);
        spring.set(f32::from(self.tools.width()) * amount, false);
        self.side.swipe.hand = None;
        self.side.swipe.destination = (i != here).then_some(space);
        self.side.swipe.landing = Some(spring);
        self.schedule_landing(w, cx);
    }

    pub(super) fn prepare_neighbours(&mut self, cx: &mut Context<Self>) {
        if self.store.link.private {
            return;
        }
        let here = self.store.state.places.space;
        if self.side.swipe.source != Some(here) {
            self.side.swipe = Swipe {
                source: Some(here),
                ..Default::default()
            };
        }
        let places = Arc::downgrade(&self.store.state.places);
        if !self.side.swipe.places.ptr_eq(&places) {
            self.side.swipe.places = places;
            self.side.swipe.loads.clear();
            self.side.swipe.pages.clear();
        }
        let targets: Vec<_> = [-1, 1]
            .into_iter()
            .filter_map(|step| self.adjacent(step))
            .map(|i| self.store.state.places.spaces[i].id)
            .chain(self.side.swipe.destination)
            .chain(self.side.drag.as_ref().and_then(|d| d.space))
            .collect();
        let swipe = &mut self.side.swipe;
        swipe.pages.retain(|id, _| targets.contains(id));
        swipe.loads.retain(|id, _| targets.contains(id));
        for id in targets {
            if swipe.loads.contains_key(&id) || swipe.pages.contains_key(&id) {
                continue;
            }
            let read = self.store.link.sidebar_rows(id);
            swipe.loads.insert(
                id,
                cx.spawn(async move |this, cx| {
                    let Ok(rows) = read.await else { return };
                    let _ = this.update(cx, |s, cx| {
                        if s.side.swipe.source == Some(here) && s.store.state.places.space == here {
                            s.side.swipe.pages.insert(id, rows);
                            if s.side.swipe.hand.is_some()
                                || s.side.swipe.landing.is_some()
                                || s.side.drag.is_some()
                            {
                                gpui::App::notify(cx, s.side.layer.entity_id());
                            }
                        }
                    });
                }),
            );
        }
    }

    // A landing belongs to the window. The sidebar can disappear between
    // release and arrival, or a new hand can catch the spring in flight.
    fn schedule_landing(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.side.swipe_frame, true) {
            return;
        }
        let owner = cx.weak_entity();
        w.on_next_frame(move |w, cx| {
            let _ = owner.update(cx, |s, cx| {
                s.side.swipe_frame = false;
                s.advance_swipe(w, cx);
            });
        });
    }

    fn advance_swipe(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let swipe = &mut self.side.swipe;
        if self.store.link.private || swipe.source != Some(self.store.state.places.space) {
            self.side.swipe = Swipe::default();
            return;
        }
        let Some(spring) = &mut swipe.landing else {
            return;
        };
        gpui::App::notify(cx, self.side.layer.entity_id());
        if spring.step(cx.background_executor().now()) {
            self.schedule_landing(w, cx);
        } else if let Some(id) = swipe.destination {
            swipe.waiting = true;
            self.leave_space(w, cx);
            self.then(m::Ask::Today(id), |s, done, w, cx| {
                s.side.swipe = Swipe::default();
                s.switched(done, w, cx);
                cx.notify();
            });
        } else {
            swipe.landing = None;
        }
    }

    pub(in crate::shell) fn swipe_offset(&self) -> Pixels {
        let swipe = &self.side.swipe;
        if let Some(spring) = &swipe.landing {
            return px(spring.value());
        }
        let Some(hand) = &swipe.hand else {
            return px(0.);
        };
        let dx = hand.x;
        if self.adjacent(-dx.signum() as isize).is_none() {
            let limit = f32::from(self.tools.width()) * 0.16;
            return px(dx / (1. + dx.abs() / limit));
        }
        px(dx)
    }

    pub(super) fn dot_travel(&self) -> f32 {
        let offset = -self.swipe_offset() / self.tools.width();
        let places = &self.store.state.places;
        if let Some(dest) = self.side.swipe.destination
            && let Some(i) = places.spaces.iter().position(|s| s.id == dest)
            && let Some(here) = self.adjacent(0)
        {
            return offset.abs() * (i as f32 - here as f32);
        }
        offset
    }

    pub(super) fn neighbour(&self) -> Option<SidebarModel> {
        let dx = f32::from(self.swipe_offset());
        if dx == 0. {
            return None;
        }
        let places = &self.store.state.places;
        let space = if let Some(id) = self.side.swipe.destination {
            places.spaces.iter().find(|s| s.id == id)?
        } else {
            places.spaces.get(self.adjacent(-dx.signum() as isize)?)?
        };
        self.space_preview(space.id)
    }

    pub(super) fn space_preview(&self, id: m::SpaceId) -> Option<SidebarModel> {
        let space = self.store.state.places.spaces.iter().find(|s| s.id == id)?;
        let mut rows = Vec::new();
        if let Some(page) = self.side.swipe.pages.get(&space.id) {
            let list = page.rows();
            rows = list
                .iter()
                .map(|w| self.workspace_row(w, self.name_of(w), None))
                .collect();
            outline::distinguish(&mut rows, list);
        }
        if !rows.iter().any(|r| !r.moves) {
            rows.insert(
                0,
                SidebarRow::new(
                    RowKey::Item(OutlineKey::Slot(2)),
                    self.tr("Today"),
                    Lead::Sign(Sign::Today),
                ),
            );
        }
        Some(SidebarModel {
            width: Some(self.tools.width()),
            space: space.name.clone().into(),
            rows,
            ..Default::default()
        })
    }

    fn end_swipe(&mut self, cancel: bool, w: &mut Window, cx: &mut Context<Self>) {
        let x = f32::from(self.swipe_offset());
        let Some(hand) = self.side.swipe.hand.take() else {
            return;
        };
        let width = f32::from(self.tools.width());
        let (step, speed) = hand.release(cx.background_executor().now(), width);
        let dest = self
            .adjacent(step)
            .filter(|_| step != 0 && !cancel)
            .map(|i| self.store.state.places.spaces[i].id);
        let target = if dest.is_some() {
            -width * step as f32
        } else {
            0.
        };
        let mut spring = Spring::new(x);
        let speed = if speed * (target - x) > 0. {
            speed.clamp(-width * 5., width * 5.)
        } else {
            0.
        };
        spring.fling(target, speed, false);
        self.side.swipe.destination = dest;
        self.side.swipe.landing = Some(spring);
        self.schedule_landing(w, cx);
    }

    pub(in crate::shell) fn swipe_space(
        &mut self,
        e: &ScrollEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.store.link.private || self.side.swipe.waiting {
            return;
        }
        // Windows sends line steps without a release. Touchpads send pixel
        // phases, including Ended before inertia, even after a long pause.
        let wheel = cfg!(windows) && matches!(e.delta, ScrollDelta::Lines(_));
        let delta = match e.delta {
            ScrollDelta::Pixels(delta) => delta,
            ScrollDelta::Lines(_) if wheel => e.delta.pixel_delta(size::row()),
            _ => return,
        };
        let width = f32::from(self.tools.width());
        if e.touch_phase == TouchPhase::Started
            && delta.y != px(0.)
            && delta.x.abs() <= delta.y.abs()
        {
            return;
        }
        if e.touch_phase == TouchPhase::Started
            || (wheel && self.side.swipe.hand.is_none() && delta.x.abs() > delta.y.abs())
        {
            self.prepare_neighbours(cx);
            let x = f32::from(self.swipe_offset());
            self.side.swipe.hand = Some(Hand {
                wheel,
                x,
                ..Default::default()
            });
            self.side.swipe.landing = None;
            self.side.swipe.destination = None;
        }
        let Some(hand) = &mut self.side.swipe.hand else {
            return;
        };
        if hand.wheel != wheel {
            return;
        }
        if hand.last.is_none() && delta.x.abs() <= delta.y.abs() {
            if delta.y != px(0.)
                || matches!(e.touch_phase, TouchPhase::Ended | TouchPhase::Cancelled)
            {
                self.end_swipe(true, w, cx);
            }
            return;
        }
        hand.push(f32::from(delta.x), cx.background_executor().now(), width);
        match e.touch_phase {
            TouchPhase::Cancelled => self.end_swipe(true, w, cx),
            TouchPhase::Ended => self.end_swipe(false, w, cx),
            _ if wheel => {
                hand.wheel_end = Some(cx.spawn_in(w, async move |this, cx| {
                    cx.background_executor().timer(motion::FADE).await;
                    let _ = this.update_in(cx, |s, w, cx| s.end_swipe(false, w, cx));
                }));
            }
            _ => {}
        }
        cx.stop_propagation();
        gpui::App::notify(cx, self.side.layer.entity_id());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn turning_back_before_release_cancels_the_crossing() {
        let mut hand = Hand::default();
        let now = Instant::now();
        hand.push(-160., now, 250.);
        assert_eq!(hand.release(now, 250.).0, 1);
        hand.push(48., now + motion::PRESS_IN, 250.);
        assert_eq!(hand.release(now + motion::PRESS_IN, 250.).0, 0);
        hand.push(200., now + motion::PRESS_OUT, 250.);
        assert_eq!(hand.release(now + motion::PRESS_OUT, 250.).0, -1);
    }
}
