//! The sky of an empty canvas. It grows out of the canvas's own dots, stands
//! as the day does outside, and goes back into them as the first thing lands.

mod clouds;
mod hour;
mod print;

use std::time::Instant;

use gpui::{point, px, AppContext as _, Bounds, Context, Pixels, Window};
use zephium_ui::parts::dots::{Screen, EVERY};
use zephium_ui::tokens::{line, size, space, text, ActiveLook as _};

pub(super) use self::hour::Hour;
use self::print::{Calm, Print, Want};
use super::{blank, canvas_id, Shell};
use crate::model::{CanvasBounds as _, CardKind, Origin};
use zephium_canvas::model::{Camera, Point, Rect};
use zephium_ui::parts::island::Island;

/// How long it takes to rise and to settle, in seconds.
const RISES: f32 = 1.3;
const SETTLES: f32 = 1.3;
/// How many different skies there are.
const SKIES: u32 = 6;

/// What the shell knows of it.
#[derive(Default)]
pub(super) struct Sky {
    asked: Option<Want>,
    /// The canvas was in front when it was last looked at.
    here: bool,
    making: Option<gpui::Task<()>>,
    /// The hour pictures are taken at. Without one a test has no sky.
    #[cfg(test)]
    pub hour: Option<Hour>,
}

/// The sky as it lies on the canvas.
pub(super) struct Laid {
    print: Print,
    screen: Screen,
    /// How far it has gone back into the canvas.
    gone: f32,
    goes: bool,
    from: (f32, f32),
    /// Where its first dot lies from the canvas's corner.
    first: gpui::Point<Pixels>,
    tall: Pixels,
    at: Instant,
}

fn pitch() -> Pixels {
    size::grid() / EVERY as f32
}

impl Laid {
    /// How much of it is there.
    pub fn strength(&self) -> f32 {
        1. - self.gone
    }

    /// Lies on the lower edge: a canvas that grows opens at the top.
    pub fn paint(&self, area: Bounds<Pixels>, window: &mut Window) {
        let lower = area.size.height - self.tall;
        let lower =
            px((f32::from(lower) / f32::from(size::grid())).round()) * f32::from(size::grid());
        let first = area.origin + self.first + point(px(0.), lower);
        self.screen.paint(first, pitch(), window);
    }

    /// Goes on to where it is going. Whether anything changed.
    fn step(&mut self, now: Instant, reduce: bool, cx: &mut gpui::App) -> bool {
        let since = now.duration_since(self.at).as_secs_f32().min(0.05);
        self.at = now;
        let goal = if self.goes { 1. } else { 0. };
        if self.gone == goal {
            return false;
        }
        self.gone = if reduce {
            goal
        } else if self.goes {
            (self.gone + since / SETTLES).min(1.)
        } else {
            (self.gone - since / RISES).max(0.)
        };
        let screen = self.print.show(self.gone, self.from);
        std::mem::replace(&mut self.screen, screen).leave(cx);
        true
    }
}

impl Shell {
    fn sky_hour(&self) -> Option<Hour> {
        #[cfg(test)]
        return self.sky.hour;
        #[cfg(not(test))]
        Some(Hour::of(&jiff::Zoned::now()))
    }

    /// What the sky here has to be, `None` where there is none.
    fn wanted_sky(&self, cx: &gpui::App) -> Option<Want> {
        if !self.is_bare(cx) || self.store.link.private {
            return None;
        }
        let well = self.settled_well();
        let dots = |room: Pixels| ((room / size::grid()).ceil() as u32 + 1) * EVERY;
        let mut hour = self.sky_hour()?;
        // It moves on with the quarters of an hour, not with every look.
        let quarter = |part: f32| (part * 48.).round() / 48.;
        (hour.day, hour.night) = (quarter(hour.day), quarter(hour.night));
        hour.moon = (hour.moon * 30.).round() / 30.;
        let words = blank::words_from(well) + (text::display().line + size::control_m()) / 2.;
        let tools = Island::foot() / 2. + space::s16();
        let down = |above: Pixels| (well.size.height - above + size::grid()) / pitch();
        // Every workspace keeps the one it got.
        let own = self
            .workspace()
            .map(|id| id.to_string())
            .unwrap_or_default();
        let kind = own
            .bytes()
            .fold(7_u32, |n, b| n.wrapping_mul(31) ^ u32::from(b))
            % SKIES;
        Some(Want {
            columns: dots(well.size.width),
            rows: dots(well.size.height),
            kind,
            hour,
            light: !cx.look().is_dark(),
            words: Calm {
                down: down(words),
                half: (
                    size::field_open() * 0.44 / pitch(),
                    space::s32() * 3.2 / pitch(),
                ),
            },
            tools: Calm {
                down: down(tools),
                half: (
                    size::field_open() * 0.28 / pitch(),
                    space::s24() * 1.6 / pitch(),
                ),
            },
        })
    }

    /// Keeps the sky to the canvas in front: it rises over an empty one and
    /// settles from where the first thing lands.
    pub(super) fn follow_sky(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (now, reduce) = (cx.background_executor().now(), self.reduce());
        let want = if self.place == super::Place::Canvas {
            self.wanted_sky(cx)
        } else {
            // Under another place it waits as it is.
            self.sky.asked
        };
        if want.is_some() && want != self.sky.asked {
            self.make_sky(want, cx);
        }
        if want.is_none() {
            self.sky.making = None;
        }
        self.sky.asked = want;
        let here = self.place == super::Place::Canvas;
        let was_here = std::mem::replace(&mut self.sky.here, here);
        let stands = |laid: &Laid| !laid.goes;
        let leaves = want.is_none() && self.board.borrow().sky.as_ref().is_some_and(stands);
        // Who comes back from a page finds its card where it is.
        if leaves && here && was_here {
            self.land_first(cx);
        }
        let from = leaves.then(|| self.sky_lands(cx));
        let mut board = self.board.borrow_mut();
        let Some(laid) = &mut board.sky else { return };
        if let Some(from) = from {
            laid.from = from;
        }
        laid.goes = want.is_none();
        let moved = laid.step(now, reduce, cx);
        if laid.goes && laid.gone >= 1. {
            if let Some(laid) = board.sky.take() {
                laid.screen.leave(cx);
            }
        } else if moved {
            window.request_animation_frame();
        }
        drop(board);
        if moved {
            self.canvas.update(cx, |_, cx| cx.notify());
        }
    }

    fn make_sky(&mut self, want: Option<Want>, cx: &mut Context<Self>) {
        let Some(want) = want else { return };
        let print = cx.background_spawn(async move { Print::of(&want) });
        self.sky.making = Some(cx.spawn(async move |this, cx| {
            let Some(print) = print.await else { return };
            let _ = this.update(cx, |this, cx| {
                if this.sky.asked == Some(want) {
                    this.lay_sky(print, &want, cx);
                }
            });
        }));
    }

    fn lay_sky(&mut self, print: Print, want: &Want, cx: &mut Context<Self>) {
        let area = self.area().view;
        let origin = self
            .canvas
            .read(cx)
            .camera()
            .screen(Default::default(), area)
            - area.origin;
        let step = f32::from(size::grid());
        // Its dots lie on the canvas's own, from one step before its corner.
        let on = |v: f32| px(v.rem_euclid(step) - step) + line::dot() / 2.;
        let mut board = self.board.borrow_mut();
        let old = board.sky.take();
        // A new sky comes up from below; one that only changes is there.
        let (gone, from) = old
            .as_ref()
            .map_or((1., (0.5, 0.)), |old| (old.gone, old.from));
        let gone = if self.reduce() { 0. } else { gone };
        board.sky = Some(Laid {
            screen: print.show(gone, from),
            print,
            gone,
            goes: false,
            from,
            first: point(on(origin.x), on(origin.y)),
            tall: pitch() * (want.rows - EVERY) as f32,
            at: cx.background_executor().now(),
        });
        drop(board);
        if let Some(old) = old {
            old.screen.leave(cx);
        }
        self.canvas.update(cx, |_, cx| cx.notify());
        cx.notify();
    }

    /// The first page comes out of the field it was asked for in and takes the
    /// middle of the view. Nothing else lies there yet, so the canvas is
    /// under it at once, a whole number of its dots away.
    fn land_first(&self, cx: &mut Context<Self>) {
        let [card] = self.cards() else { return };
        if !matches!(card.kind, CardKind::Page(_)) || card.origin != Origin::Field {
            return;
        }
        let (id, area) = (canvas_id(card.id), self.area().view);
        let middle = card.bounds.rect().center();
        let camera = self.canvas.read(cx).camera();
        let step = f32::from(size::grid());
        let whole = |far: f32| (far / step).round() * step;
        let center = Point::new(
            camera.center.x + whole(middle.x - camera.center.x),
            camera.center.y + whole(middle.y - camera.center.y),
        );
        let camera = Camera::new(center, camera.zoom());
        let (zero, zoom) = (camera.screen(Default::default(), area), camera.zoom());
        // A little narrower than the field, so that it comes from behind it.
        let (wide, high) = (
            f32::from(size::field_open()) * 0.8,
            f32::from(size::control_l()),
        );
        let left = area.origin.x + (area.size.x - wide) / 2.;
        let from = Rect {
            origin: Point::new((left - zero.x) / zoom, (area.origin.y - zero.y) / zoom),
            size: Point::new(wide / zoom, high / zoom),
        };
        self.canvas.update(cx, |c, cx| {
            c.set_camera(camera, cx);
            c.grow(id, from, cx);
        });
    }

    /// Where what landed lies, in parts of the canvas.
    fn sky_lands(&self, cx: &gpui::App) -> (f32, f32) {
        let area = self.area().view;
        let camera = self.canvas.read(cx).camera();
        let Some(card) = self.cards().last() else {
            return (0.5, 0.5);
        };
        let at = camera.project(card.bounds.rect(), area).center() - area.origin;
        (
            (at.x / area.size.x).clamp(0., 1.),
            (at.y / area.size.y).clamp(0., 1.),
        )
    }

    /// How much of a sky there is, from 0 to 1.
    pub(super) fn sky_part(&self) -> f32 {
        self.board.borrow().sky.as_ref().map_or(0., Laid::strength)
    }
}
