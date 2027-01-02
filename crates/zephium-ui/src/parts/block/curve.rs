//! How amounts go from step to step. One reads each step by going over it,
//! and where two lines meet is marked.

use super::*;
use crate::tokens::line;
use gpui::{canvas, point, px, IntoElement, PathBuilder, RenderOnce};

#[derive(Clone)]
pub struct Course {
    pub name: SharedString,
    /// How high it is at each step, of the whole height, and how that is
    /// written.
    pub points: Vec<(f32, SharedString)>,
}

#[derive(Clone, IntoElement)]
pub struct Curve {
    pub name: SharedString,
    pub lines: Vec<Course>,
    /// What each step is called.
    pub steps: Vec<SharedString>,
    /// The step where the first two have met.
    pub meets: Option<usize>,
    /// The amount at the upper edge.
    pub most: SharedString,
    pub scale: Scale,
}

const HIGH: f32 = 236.;
/// Over the lines, for what stands at the place where they meet.
const OVER: f32 = 26.;
const UNDER: f32 = 30.;
/// At the right, for what each line is and comes to.
const ENDS: f32 = 148.;
const AWAY: f32 = 14.;
const DOT: f32 = 9.;
/// What is read at one step: at most so wide, its edge, and what keeps a name
/// from its amount.
const READS: f32 = 240.;
const IN: f32 = 10.;
const APART: f32 = 16.;

impl Curve {
    pub const WIDE: f32 = 760.;
    const RUN: f32 = Self::WIDE - ENDS;

    pub fn height(&self) -> f32 {
        name_high(&self.name) + OVER + HIGH + UNDER
    }

    fn many(&self) -> usize {
        self.steps.len()
    }

    fn left(&self, step: usize) -> f32 {
        Self::RUN * step as f32 / (self.many().max(2) - 1) as f32
    }

    fn top(high: f32) -> f32 {
        OVER + HIGH * (1. - high.clamp(0., 1.))
    }

    /// Where the words of each line stand at its end, so that none lies over
    /// another.
    fn ends(&self) -> Vec<f32> {
        let apart = f32::from(text::label().line) + f32::from(text::small().line) + 6.;
        let last = |line: &Course| line.points.last().map_or(0., |(high, _)| Self::top(*high));
        let mut all: Vec<_> = self.lines.iter().map(last).enumerate().collect();
        all.sort_by(|a, b| a.1.total_cmp(&b.1));
        let mut from = 0.;
        for (_, top) in &mut all {
            *top = (*top - apart / 2.).max(from);
            from = *top + apart;
        }
        // Those that would stand under the lowest line make room upwards.
        let mut until = OVER + HIGH + UNDER;
        let mut out = vec![0.; all.len()];
        for (n, top) in all.into_iter().rev() {
            out[n] = top.min(until - apart);
            until = out[n];
        }
        out
    }

    /// The same in words, for whoever does not see it.
    fn said(&self) -> SharedString {
        let line = |line: &Course| {
            let ends =
                [line.points.first(), line.points.last()].map(|end| end.map_or("", |e| &e.1));
            format!("{}: {} to {}", line.name, ends[0], ends[1])
        };
        let mut all: Vec<_> = self.lines.iter().map(line).collect();
        let meets = self.meets.and_then(|at| self.steps.get(at));
        all.extend(meets.map(|at| format!("they meet at {at}")));
        format!("{}. {}", self.name, all.join("; ")).into()
    }
}

/// How strong each line is: the first is what one looks at.
fn inks(look: &Look) -> [(Hsla, f32); 3] {
    [
        (look.ink.primary, 2.5),
        (look.ink.secondary.opacity(0.7), 2.),
        (look.ink.tertiary.opacity(0.7), 2.),
    ]
}

impl RenderOnce for Curve {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let inks = inks(&look);
        let lines: Vec<Vec<(f32, f32)>> = { self.lines.iter() }
            .map(|line| {
                let at =
                    |(step, (high, _)): (usize, &(f32, _))| (self.left(step), Self::top(*high));
                line.points.iter().enumerate().map(at).collect()
            })
            .collect();
        let drawn = canvas(
            |_, _, _| {},
            move |bounds, (), window, _| {
                for (points, (ink, wide)) in lines.iter().zip(inks).rev() {
                    let mut path = PathBuilder::stroke(px(wide * s.0));
                    for (n, (left, top)) in points.iter().enumerate() {
                        let to = bounds.origin + point(s.at(*left), s.at(*top));
                        match n {
                            0 => path.move_to(to),
                            _ => path.line_to(to),
                        }
                    }
                    if let Ok(path) = path.build() {
                        window.paint_path(path, ink);
                    }
                }
            },
        );
        let edge = |top: f32| {
            div()
                .absolute()
                .left_0()
                .top(s.at(top))
                .w(s.at(Self::RUN))
                .h(line::edge())
                .bg(look.guide)
        };
        let ends = self.ends();
        let ends = self
            .lines
            .iter()
            .zip(ends)
            .zip(inks)
            .map(|((line, top), (ink, _))| {
                let comes_to = line
                    .points
                    .last()
                    .map(|(_, said)| said.clone())
                    .unwrap_or_default();
                let room = ENDS - AWAY;
                div()
                    .absolute()
                    .left(s.at(Self::RUN + AWAY))
                    .top(s.at(top))
                    .w(s.at(room))
                    .child(
                        say(
                            fit(&comes_to, text::label(), room, 1, cx),
                            text::label(),
                            1,
                            ink,
                            s,
                        )
                        .figures(),
                    )
                    .child(say(
                        fit(&line.name, text::small(), room, 1, cx),
                        text::small(),
                        1,
                        look.ink.tertiary,
                        s,
                    ))
            });
        let ends: Vec<_> = ends.collect();
        let dot = |left: f32, top: f32, ink| {
            div()
                .absolute()
                .left(s.at(left - DOT / 2.))
                .top(s.at(top - DOT / 2.))
                .size(s.at(DOT))
                .rounded_full()
                .border_2()
                .border_color(look.tone.well)
                .bg(ink)
        };
        let meets = self.meets.and_then(|at| {
            let (high, _) = self.lines.first()?.points.get(at)?;
            let name = self.steps.get(at)?;
            let (left, top) = (self.left(at), Self::top(*high));
            let wide = room_for(name, text::label(), cx);
            // On the side where the upper of the two lines is lower.
            let upper = |at: usize| {
                let two = self.lines.iter().take(2);
                let highs = two.filter_map(|line| Some(line.points.get(at)?.0));
                highs.fold(0., f32::max)
            };
            let from = match upper(at.saturating_sub(1)) > upper(at + 1) {
                true => left - DOT / 2.,
                false => left + DOT / 2. - wide,
            };
            let from = from.clamp(0., Self::RUN - wide);
            let over = (top - DOT - f32::from(text::label().line)).max(0.);
            Some([
                dot(left, top, look.ink.primary),
                div().absolute().left(s.at(from)).top(s.at(over)).child(say(
                    name.clone(),
                    text::label(),
                    1,
                    look.ink.primary,
                    s,
                )),
            ])
        });
        // One goes over it and reads what each line is at that step.
        let wide = |words: &SharedString| room_for(words, text::small(), cx);
        let said = self.lines.iter().flat_map(|line| &line.points);
        let said = said.map(|(_, said)| wide(said)).fold(0., f32::max);
        let names = self.lines.iter().map(|line| wide(&line.name));
        let names = names.fold(0., f32::max);
        let names = names.min(READS - 2. * IN - APART - said);
        let reads_wide = names + APART + said + 2. * IN;
        let many = self.many();
        let strip = Self::RUN / (many.max(2) - 1) as f32;
        let strips = (0..many).map(|at| {
            let group = SharedString::from(format!("step-{at}"));
            let left = self.left(at);
            let begins = (left - strip / 2.).max(0.);
            let shown = |el: Div| {
                el.opacity(0.)
                    .group_hover(group.clone(), |el| el.opacity(1.))
            };
            let reads = self.lines.iter().zip(inks).filter_map(|(line, (ink, _))| {
                let (_, said) = line.points.get(at)?;
                let row = div().flex().justify_between().gap(s.at(APART));
                let name = fit(&line.name, text::small(), names, 1, cx);
                let name = say(name, text::small(), 1, look.ink.tertiary, s);
                let said = say(said.clone(), text::small(), 1, ink, s).figures();
                Some(row.child(name).child(said))
            });
            let reads: Vec<_> = reads.collect();
            let from = match left + reads_wide + AWAY > Self::RUN {
                true => left - reads_wide - AWAY,
                false => left + AWAY,
            };
            let dots = { self.lines.iter().zip(inks) }.filter_map(|(line, (ink, _))| {
                let (high, _) = line.points.get(at)?;
                Some(shown(dot(left - begins, Self::top(*high) - OVER, ink)))
            });
            let dots: Vec<_> = dots.collect();
            let stand = div()
                .absolute()
                .left(s.at(left - begins))
                .top_0()
                .w(line::edge())
                .h_full()
                .bg(look.ink.tertiary.opacity(0.5));
            let card = div()
                .absolute()
                .left(s.at(from - begins))
                .top(s.at(8.))
                .w(s.at(reads_wide))
                .p(s.at(IN))
                .rounded(s.of(radius::groove()))
                .bg(look.tone.raised)
                .shadow(look.shadow(crate::tokens::Depth::Card))
                .child(say(
                    self.steps[at].clone(),
                    text::label(),
                    1,
                    look.ink.primary,
                    s,
                ))
                .children(reads);
            div()
                .group(group.clone())
                .absolute()
                .left(s.at(begins))
                .top(s.at(OVER))
                .w(s.at(strip))
                .h(s.at(HIGH))
                .child(shown(stand))
                .children(dots)
                .child(shown(card))
        });
        let strips: Vec<_> = strips.collect();
        let under = |at: usize, right: bool| {
            let name = self.steps.get(at).cloned().unwrap_or_default();
            let el = div().absolute().top(s.at(OVER + HIGH + 8.));
            let el = match right {
                true => el.right(s.at(ENDS)),
                false => el.left_0(),
            };
            el.child(say(name, text::small(), 1, look.ink.tertiary, s))
        };
        let most = say(self.most.clone(), text::small(), 1, look.ink.tertiary, s).figures();
        div()
            .id("curve")
            .role(Role::Image)
            .aria_label(self.said())
            .w(s.at(Self::WIDE))
            .children(name_of(&self.name, &look, s))
            .child(
                div()
                    .relative()
                    .h(s.at(OVER + HIGH + UNDER))
                    .child(edge(OVER))
                    .child(edge(OVER + HIGH))
                    .child(div().absolute().left_0().top(s.at(OVER + 4.)).child(most))
                    .child(drawn.absolute().inset_0())
                    .children(ends)
                    .children(meets.into_iter().flatten())
                    .child(under(0, false))
                    .child(under(many.saturating_sub(1), true))
                    .children(strips),
            )
    }
}

#[test]
fn what_the_lines_come_to_never_lies_over_each_other() {
    let line = |high: f32| Course {
        name: "".into(),
        points: vec![(0., "".into()), (high, "".into())],
    };
    let ends = |all: [f32; 3]| {
        let curve = Curve {
            name: "".into(),
            lines: all.map(line).into(),
            steps: vec!["".into(), "".into()],
            meets: None,
            most: "".into(),
            scale: Scale(1.),
        };
        let mut ends = curve.ends();
        ends.sort_by(f32::total_cmp);
        ends
    };
    let apart = f32::from(text::label().line) + f32::from(text::small().line);
    for all in [[0.5, 0.5, 0.5], [0., 0., 0.01], [1., 0.98, 0.]] {
        let ends = ends(all);
        assert!(
            ends.windows(2).all(|two| two[1] - two[0] >= apart),
            "{ends:?}"
        );
        assert!(ends[2] + apart <= OVER + HIGH + UNDER, "{ends:?}");
    }
}
