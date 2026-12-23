//! What others do for the person in the same hours. Work leaves the person's
//! own day where it was given away, runs down beside it with the mark of who
//! does it, and comes back where it needs them.

use super::*;
use crate::shell::places::act;
use crate::shell::work::{self, At, Job};
use gpui::{canvas, div, prelude::*, AnyElement, Hsla, PathBuilder, Window};
use zephium_ui::parts::{Body, Handler, Menu, MenuItem, Opens, Tooltip, Typed as _};
use zephium_ui::tokens::{line, radius, text, ActiveLook as _, Look};

/// More pieces of work than this stand together by who does them.
const APART: usize = 5;

/// One way down the day: a piece of work, or all of one doer's.
struct Thread {
    jobs: Vec<Job>,
    /// It holds several, and a press takes them apart.
    folded: bool,
    from: u16,
    to: u16,
    /// It goes on now.
    live: bool,
    lane: usize,
}

impl Thread {
    fn first(&self) -> &Job {
        &self.jobs[0]
    }
    fn asks(&self) -> bool {
        self.jobs.iter().any(|job| job.at == At::Asks)
    }
    fn name(&self) -> SharedString {
        if self.folded {
            self.first().doer.name()
        } else {
            self.first().title.clone()
        }
    }
    /// What it does, or how it stands with each of them.
    fn about(&self) -> SharedString {
        if !self.folded {
            return self.first().line.clone();
        }
        let count = |at: &[At]| self.jobs.iter().filter(|job| at.contains(&job.at)).count();
        let parts = [
            (count(&[At::Working]), "at work"),
            (count(&[At::Ready]), "ready"),
            (count(&[At::Failed]), "not finished"),
            (count(&[At::Planned]), "to come"),
            (count(&[At::Done, At::Stopped]), "over"),
        ];
        // What is over says nothing beside what still goes on.
        let going = parts[..4].iter().any(|(n, _)| *n > 0);
        let parts = parts
            .iter()
            .filter(|(n, w)| *n > 0 && !(going && *w == "over"));
        let parts: Vec<_> = parts.map(|(n, word)| format!("{n} {word}")).collect();
        parts.join(", ").into()
    }
}

/// How far down a line is before it goes straight.
fn bend() -> Pixels {
    space::s12()
}
/// How far one way is from the next: their marks stand beside each other.
fn step() -> Pixels {
    size::icon_l() + space::s6()
}
/// What the name and the line under it take.
fn told() -> Pixels {
    text::label().line + text::small().line + space::s12()
}

/// Which way down each of these takes: outside of everything that leaves
/// while it still goes on, so that no line crosses another.
fn lanes(spans: &[(u16, u16)]) -> (Vec<usize>, usize) {
    let mut order: Vec<_> = (0..spans.len()).collect();
    order.sort_by_key(|&i| (spans[i].0, std::cmp::Reverse(spans[i].1)));
    let mut lanes = vec![0; spans.len()];
    for (n, &i) in order.iter().enumerate().rev() {
        let later = order[n + 1..].iter().filter(|&&j| spans[j].0 < spans[i].1);
        lanes[i] = later.map(|&j| lanes[j] + 1).max().unwrap_or(0);
    }
    let most = lanes.iter().map(|lane| lane + 1).max().unwrap_or(0);
    (lanes, most)
}

impl Shell {
    /// The part of the room the person's own hours keep.
    pub(super) fn own_part(&self, day: Date) -> f32 {
        match self.threads(day).1 {
            0 => 1.,
            1 | 2 => 0.6,
            _ => 0.55,
        }
    }

    /// The ways of this day and how many run beside each other.
    fn threads(&self, day: Date) -> (Vec<Thread>, usize) {
        let mut threads: Vec<Thread> = Vec::new();
        let jobs: Vec<_> = self
            .jobs()
            .into_iter()
            .filter_map(|job| Some((self.span_of(&job, day)?, job)))
            .collect();
        let many = jobs.len() > APART;
        for ((from, to, live), job) in jobs {
            // What waits for the person is never put away.
            let folds = many && job.at != At::Asks;
            let with = threads
                .iter_mut()
                .find(|t| folds && t.folded && t.first().doer == job.doer);
            match with {
                Some(thread) => {
                    thread.from = thread.from.min(from);
                    thread.to = thread.to.max(to);
                    thread.live |= live;
                    thread.jobs.push(job);
                }
                None => threads.push(Thread {
                    jobs: vec![job],
                    folded: folds,
                    from,
                    to,
                    live,
                    lane: 0,
                }),
            }
        }
        for thread in &mut threads {
            thread.folded = thread.jobs.len() > 1;
        }
        threads.sort_by_key(|t| (t.from, std::cmp::Reverse(t.to)));
        let spans: Vec<_> = threads.iter().map(|t| (t.from, t.to)).collect();
        let (ways, most) = lanes(&spans);
        for (thread, lane) in threads.iter_mut().zip(ways) {
            thread.lane = lane;
        }
        (threads, most)
    }

    fn span_of(&self, job: &Job, day: Date) -> Option<(u16, u16, bool)> {
        let now = self.clock_ms();
        let from = work::spot(job.from?)?;
        let live = matches!(job.at, At::Working | At::Asks);
        let to = match job.at {
            // Nobody said how long: only enough to hang its words on.
            At::Planned => work::spot(job.to.unwrap_or(job.from? + 20 * 60 * 1000))?,
            _ if live => work::spot(now)?,
            _ => work::spot(job.to.unwrap_or(now))?,
        };
        if from.0 > day || to.0 < day {
            return None;
        }
        let first = if from.0 < day { 0 } else { from.1 };
        let last = if to.0 > day { DAY } else { to.1 };
        Some((first, last.max(first + 1), live))
    }

    /// The ways down the day, from `left` to the end of `room`.
    pub(super) fn render_threads(
        &self,
        cal: &Calendar,
        (left, room): (Pixels, Pixels),
        top: Pixels,
        cx: &Context<Self>,
    ) -> AnyElement {
        let look = cx.look();
        let (threads, most) = self.threads(cal.day);
        let mark = size::icon_l();
        let across = |lane: usize| step() * lane as f32 + bend() + mark / 2.;
        // All names begin on one line, right of every way.
        let words = across(most.saturating_sub(1)) + mark / 2. + space::s8();
        // Those that leave together stand under each other, the outermost
        // first, so that no way runs past a name on its way down.
        let mut order: Vec<_> = (0..threads.len()).collect();
        order.sort_by_key(|&i| (threads[i].from, std::cmp::Reverse(threads[i].lane)));
        let mut lines = Vec::new();
        let mut heads = Vec::new();
        let mut free = Pixels::ZERO;
        for i in order {
            let thread = &threads[i];
            let x = across(thread.lane);
            let start = y(thread.from);
            let at = (start + bend()).max(free);
            free = at + told();
            let end = y(thread.to).max(at + mark + space::s4());
            let planned = thread.jobs.iter().all(|job| job.at == At::Planned);
            let ink = if thread.asks() {
                look.status.wait.solid
            } else if thread.live {
                look.ink.tertiary
            } else {
                look.guide
            };
            lines.push(Line {
                x,
                start,
                at,
                end,
                mark,
                back: thread.asks(),
                live: thread.live,
                planned,
                ink,
            });
            let wide = (room - words).min(size::menu_wide() * 1.5);
            heads.push(self.thread_head(i, thread, (x, at), (mark, words - x, wide), &look, cx));
        }
        let drawn = canvas(
            |_, _, _| (),
            move |bounds, _, window, _| {
                for line in &lines {
                    line.paint(bounds.origin, window);
                }
            },
        )
        .absolute()
        .inset_0()
        .size_full();
        div()
            .id("others")
            .absolute()
            .left(left)
            .top(top)
            .w(room)
            .h(y(DAY))
            .occlude()
            .child(drawn)
            .children(heads)
            .into_any_element()
    }

    /// Who does it, where it begins, with its name where that has room.
    fn thread_head(
        &self,
        i: usize,
        thread: &Thread,
        (x, at): (Pixels, Pixels),
        (mark, apart, wide): (Pixels, Pixels, Pixels),
        look: &Look,
        cx: &Context<Self>,
    ) -> AnyElement {
        let job = thread.first();
        let (name, about) = (thread.name(), thread.about());
        let ink = if thread.live || job.at == At::Ready {
            look.ink.primary
        } else {
            look.ink.tertiary
        };
        let words = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .child(
                div()
                    .one_line()
                    .step(text::label())
                    .text_color(ink)
                    .child(name.clone()),
            )
            .child(
                div()
                    .one_line()
                    .step(text::small())
                    .text_color(if thread.asks() {
                        look.status.wait.text
                    } else {
                        look.ink.tertiary
                    })
                    .child(about.clone()),
            );
        let tip: SharedString = if about.is_empty() {
            name.clone()
        } else {
            format!("{name}. {about}").into()
        };
        let face = work::mark(&self.doer_face(&job.doer), job.at, mark, look);
        let pad = space::s4();
        // From its mark on, over the ways between, to its last word.
        let wide = mark / 2. + apart + wide;
        let apart = apart - mark / 2.;
        let quiet = look.fill.quiet;
        let head = move |open: bool| {
            div()
                .id(("thread", i))
                .role(gpui::Role::Button)
                .aria_label(tip.clone())
                .w(wide)
                .flex()
                .items_start()
                .gap(apart)
                .p(pad)
                .rounded(radius::row())
                .cursor_pointer()
                .when(open, |el| el.bg(quiet))
                .hover(|el| el.bg(quiet))
                .when(!open, |el| {
                    el.tooltip(move |_, cx| Tooltip::new(tip.clone()).view(cx))
                })
                .child(div().flex_none().child(face))
                .child(words)
        };
        let head = if thread.folded {
            let menu = Menu::new(("thread-jobs", i), size::menu_choices() + space::s32());
            let rows = thread.jobs.iter().enumerate();
            let rows = rows.map(|(n, job)| self.thread_job(n, job, look, cx));
            let trigger =
                move |open, press: Handler| head(open).on_click(move |_, w, cx| press(w, cx));
            let menu = Body::Menu(menu.group(rows.collect()));
            Opens::new(("thread-opens", i), trigger, menu).into_any_element()
        } else {
            let id = job.id;
            let press = act(cx, move |s: &mut Self, w, cx| s.open_work(id, w, cx));
            head(false)
                .on_click(move |_, w, cx| press(w, cx))
                .into_any_element()
        };
        div()
            .absolute()
            .left(x - mark / 2. - pad)
            .top(at - pad)
            .child(head)
            .into_any_element()
    }

    /// One of several that stand together.
    fn thread_job(&self, n: usize, job: &Job, look: &Look, cx: &Context<Self>) -> MenuItem {
        let id = job.id;
        let hour = |ms: Option<i64>| ms.map(work::hour).unwrap_or_default();
        let when = match job.at {
            At::Working | At::Asks => format!("since {}", hour(job.from)),
            At::Planned => hour(job.from).to_string(),
            _ => format!("{} – {}", hour(job.from), hour(job.to)),
        };
        let press =
            move |s: &mut Self, w: &mut Window, cx: &mut Context<Self>| s.open_work(id, w, cx);
        self.item(("thread-job", n), job.title.clone(), cx, press)
            .lead(work::mark(
                &self.doer_face(&job.doer),
                job.at,
                size::icon_m(),
                look,
            ))
            .end(when)
    }
}

struct Line {
    x: Pixels,
    start: Pixels,
    /// Where its mark stands on it.
    at: Pixels,
    end: Pixels,
    /// How high the mark on it is.
    mark: Pixels,
    /// It comes back to the person.
    back: bool,
    live: bool,
    planned: bool,
    ink: Hsla,
}

impl Line {
    fn paint(&self, from: Point<Pixels>, window: &mut Window) {
        let at = |x: Pixels, y: Pixels| from + point(x, y);
        let bend = bend();
        let wide = if self.live {
            line::mark()
        } else {
            line::edge()
        };
        let stroke = || {
            let path = PathBuilder::stroke(wide);
            if self.planned {
                path.dash_array(&[wide * 3., wide * 3.])
            } else {
                path
            }
        };
        let mut paint = |path: PathBuilder| {
            if let Ok(path) = path.build() {
                window.paint_path(path, self.ink);
            }
        };
        // It leaves along the hour, and turns down to its mark.
        let mut path = stroke();
        path.move_to(at(Pixels::ZERO, self.start));
        path.line_to(at(self.x - bend, self.start));
        path.curve_to(at(self.x, self.start + bend), at(self.x, self.start));
        path.line_to(at(self.x, self.at - space::s4()));
        paint(path);
        let below = self.at + self.mark + space::s4();
        let turn = if self.back { self.end - bend } else { self.end };
        if turn > below {
            let mut path = stroke();
            path.move_to(at(self.x, below));
            path.line_to(at(self.x, turn));
            if self.back {
                path.curve_to(at(self.x - bend, self.end), at(self.x, self.end));
                path.line_to(at(Pixels::ZERO, self.end));
            }
            paint(path);
        }
        // What has only just begun has no way behind it yet.
        if self.live && turn > below {
            let end = if self.back { Pixels::ZERO } else { self.x };
            let side = size::dot();
            let middle = at(end, self.end) - point(side / 2., side / 2.);
            let dot = gpui::Bounds::new(middle, gpui::size(side, side));
            window.paint_quad(gpui::fill(dot, self.ink).corner_radii(side / 2.));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::lanes;

    #[test]
    fn nothing_crosses_what_still_goes_on() {
        let spans = [(60, 300), (120, 300), (180, 240), (250, 290)];
        let (ways, most) = lanes(&spans);
        assert_eq!(most, 3);
        assert_eq!(ways, [2, 1, 0, 0]);
        // One that began when another was over still leaves inside the rest.
        assert_eq!(lanes(&[(0, 50), (10, 90), (60, 90)]).0, [2, 1, 0]);
    }
}
