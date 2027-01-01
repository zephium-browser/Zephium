//! How something goes over a time, hour by hour: a line through its values,
//! and under it how likely something falls then and how it blows.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    canvas, div, point, App, Div, InteractiveElement as _, IntoElement, ParentElement, PathBuilder,
    Pixels, Point, RenderOnce, Role, SharedString, StatefulInteractiveElement as _, Styled, Window,
};

use super::{say, Scale};
use crate::parts::Typed as _;
use crate::sign::{Glyph, Sign};
use crate::tokens::{line, radius, text, ActiveLook, Look};

/// One step of it.
#[derive(Clone, Default)]
pub struct Moment {
    pub at: SharedString,
    pub value: f32,
    pub shown: SharedString,
    /// How likely something falls, from 0 to 1.
    pub falls: Option<f32>,
    /// How strong it blows, and which way where that is known: turned from the
    /// east, in radians.
    pub blows: Option<(SharedString, Option<f32>)>,
    /// All of it in one line, for who points at it.
    pub told: SharedString,
    /// A day begins with it.
    pub begins: bool,
}

#[derive(Clone, IntoElement)]
pub struct Course {
    /// What time it is that is shown.
    pub name: SharedString,
    /// Its name stands over it already.
    pub bare: bool,
    pub moments: Vec<Moment>,
    /// How far apart the least and the most of the values are at least, so
    /// that a day on which nothing changes looks like one.
    pub least: f32,
    /// How far a value may be from what it was rounded to. The line keeps
    /// within that and is as smooth as it lets it be.
    pub rounded: f32,
    /// How wide it stands there.
    pub wide: f32,
    pub scale: Scale,
}

/// Its name and the line under that.
const TOP: f32 = 24.;
/// Before the first step stand the signs of what its rows are.
const LEAD: f32 = 26.;
/// The height of each row under the line, from below.
const HOURS: f32 = 22.;
const BLOWS: f32 = 26.;
const FALLS: f32 = 62.;
/// As high as what is certain to fall.
const SURE: f32 = 40.;
/// What is as good as nothing is not drawn, and only from the second on is
/// there anything to look at or to say.
const SOME: f32 = 0.1;
const TOLD: f32 = 0.2;
/// The room a word of a row needs, and the steps from one to the next.
const WORD: f32 = 56.;
const STEPS: [usize; 7] = [1, 2, 3, 4, 6, 8, 12];
const SIGN: f32 = 14.;
/// The room of what is said over a bar.
const SAID: f32 = 34.;
/// Over the line stand its values.
const VALUE: f32 = 24.;

/// Where everything of it is, at its natural size.
struct Laid {
    column: f32,
    step: usize,
    falls: bool,
    blows: bool,
    /// The middle of each step on the line.
    points: Vec<(f32, f32)>,
    /// Where what falls begins to stand, and where the words under it are.
    ground: f32,
    wind: f32,
    hours: f32,
}

impl Course {
    /// What is free over it where its name stands elsewhere.
    pub const BARE: f32 = TOP - 10.;
    /// As high as a list of eight days beside it.
    pub const HEIGHT: f32 = 264.;

    fn lay(&self) -> Laid {
        let falls = self
            .moments
            .iter()
            .any(|m| m.falls.is_some_and(|f| f >= TOLD));
        let blows = self.moments.iter().any(|m| m.blows.is_some());
        let lead = if falls || blows { LEAD } else { 0. };
        let count = self.moments.len().max(1);
        let column = (self.wide - lead) / count as f32;
        let step = STEPS.into_iter().find(|n| *n as f32 * column >= WORD);
        let hours = Self::HEIGHT - HOURS;
        let wind = hours - if blows { BLOWS } else { 0. };
        let ground = wind - 6.;
        let floor = if falls { ground - FALLS } else { ground } - 10.;
        let told: Vec<f32> = self.moments.iter().map(|m| m.value).collect();
        let line = eased(&told, self.rounded);
        let (top, values) = (TOP + VALUE, line.iter().copied());
        let low = values.clone().fold(f32::INFINITY, f32::min);
        let high = values.fold(f32::NEG_INFINITY, f32::max);
        let span = (high - low).max(self.least).max(f32::EPSILON);
        let middle = (high + low) / 2.;
        let y = |value: f32| {
            let up = (value - middle) / span + 0.5;
            floor - (floor - top) * up
        };
        let points = line.iter().enumerate().map(|(i, value)| {
            let x = lead + (i as f32 + 0.5) * column;
            (x, y(*value))
        });
        Laid {
            column,
            step: step.unwrap_or(12),
            falls,
            blows,
            points: points.collect(),
            ground,
            wind,
            hours,
        }
    }

    /// Everything it shows, for who does not see it.
    fn spoken(&self) -> SharedString {
        let each = self.moments.iter().step_by(3).map(|m| &*m.told);
        let each = each.collect::<Vec<_>>().join(". ");
        format!("{}. {each}", self.name).into()
    }
}

/// The same values without the steps that rounding them left: of all lines
/// that are as true as they are, about the one that bends least.
fn eased(told: &[f32], rounded: f32) -> Vec<f32> {
    const TURNS: usize = 240;
    let mut line = told.to_vec();
    let count = line.len();
    if count < 3 || rounded <= 0. {
        return line;
    }
    for _ in 0..TURNS {
        for i in 0..count {
            // Past an end it goes on as straight as it came.
            let at = |j: isize| match j {
                j if j < 0 => line[0] + j as f32 * (line[1] - line[0]),
                j if j as usize >= count => {
                    let past = (j as usize + 1 - count) as f32;
                    line[count - 1] + past * (line[count - 1] - line[count - 2])
                }
                j => line[j as usize],
            };
            let i = i as isize;
            let near = at(i - 1) + at(i + 1);
            let far = at(i - 2) + at(i + 2);
            let i = i as usize;
            line[i] = ((4. * near - far) / 6.).clamp(told[i] - rounded, told[i] + rounded);
        }
    }
    line
}

/// The slope at each point, so that the line through them is smooth and goes
/// no higher and no lower than they do.
fn slopes(points: &[(f32, f32)]) -> Vec<f32> {
    let steps: Vec<f32> = points
        .windows(2)
        .map(|two| (two[1].1 - two[0].1) / (two[1].0 - two[0].0))
        .collect();
    let inner = steps.windows(2).map(|two| {
        let (a, b) = (two[0], two[1]);
        if a * b <= 0. {
            0.
        } else {
            2. * a * b / (a + b)
        }
    });
    let first = steps.first().copied().unwrap_or_default();
    let last = steps.last().copied().unwrap_or_default();
    std::iter::once(first)
        .chain(inner)
        .chain(std::iter::once(last))
        .collect()
}

fn trace(
    points: &[(f32, f32)],
    thick: Pixels,
    at: impl Fn(f32, f32) -> Point<Pixels>,
) -> PathBuilder {
    let mut path = PathBuilder::stroke(thick);
    let slopes = slopes(points);
    let Some(first) = points.first() else {
        return path;
    };
    path.move_to(at(first.0, first.1));
    for (i, two) in points.windows(2).enumerate() {
        let [(ax, ay), (bx, by)] = [two[0], two[1]];
        let third = (bx - ax) / 3.;
        path.cubic_bezier_to(
            at(bx, by),
            at(ax + third, ay + slopes[i] * third),
            at(bx - third, by - slopes[i + 1] * third),
        );
    }
    path
}

/// A word in the middle of a step.
fn over(x: f32, y: f32, high: f32, s: Scale) -> Div {
    div()
        .absolute()
        .left(s.at(x - WORD / 2.))
        .top(s.at(y))
        .w(s.at(WORD))
        .h(s.at(high))
        .flex()
        .items_center()
        .justify_center()
}

/// What stands at a step only while it is pointed at.
fn pointed_at(i: usize, moment: &Moment, laid: &Laid, wide: f32, look: &Look, s: Scale) -> Div {
    let (x, y) = laid.points[i];
    let group = SharedString::from(format!("moment-{i}"));
    let shown = |el: Div| {
        let group = group.clone();
        el.absolute()
            .invisible()
            .group_hover(group, |el| el.visible())
    };
    let (dot, middle) = (line::dot() * 2., laid.column / 2.);
    let left = x - middle;
    div()
        .group(group.clone())
        .absolute()
        .left(s.at(left))
        .top(s.at(TOP))
        .w(s.at(laid.column))
        .h(s.at(Course::HEIGHT - TOP))
        .child(
            shown(div())
                .left(s.at(middle) - line::edge() / 2.)
                .top_0()
                .w(line::edge())
                .h(s.at(laid.ground - TOP))
                .bg(look.link),
        )
        .child(
            shown(div())
                .left(s.at(middle) - s.of(dot))
                .top(s.at(y - TOP) - s.of(dot))
                .size(s.of(dot) * 2.)
                .rounded_full()
                .bg(look.ink.primary),
        )
        .child(
            shown(div())
                .top(-s.at(TOP))
                .right(-s.at(wide - left - laid.column))
                .whitespace_nowrap()
                .child(say(moment.told.clone(), text::label(), 1, look.ink.primary, s).figures()),
        )
}

impl RenderOnce for Course {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let laid = self.lay();
        let spoken = self.spoken();
        let wide = self.wide;
        let quiet = |words: SharedString, step| say(words, step, 1, look.ink.tertiary, s);
        let sign = |sign: Sign, middle: f32| {
            div()
                .absolute()
                .left_0()
                .top(s.at(middle - SIGN / 2.))
                .child(Glyph::new(sign).size(s.at(SIGN)).color(look.ink.tertiary))
        };
        let named = |i: usize| i.is_multiple_of(laid.step);
        let points = laid.points.clone();
        let ink = look.ink.primary;
        let curve = canvas(
            |_, _, _| (),
            move |bounds, _, window, _: &mut App| {
                let at = |x: f32, y: f32| bounds.origin + point(s.at(x), s.at(y));
                if let Ok(path) = trace(&points, s.of(line::mark()), at).build() {
                    window.paint_path(path, ink);
                }
            },
        );
        // The most that falls is always said, the others where they do not
        // touch it.
        let sure = |m: &Moment| m.falls.unwrap_or_default();
        let most = self.moments.iter().map(sure).fold(0., f32::max);
        let most = self.moments.iter().position(|m| sure(m) >= most);
        let most = most.unwrap_or_default();
        let says = |i: usize, sure: f32| {
            sure >= TOLD && (i == most || named(i) && i.abs_diff(most) as f32 * laid.column >= SAID)
        };
        let falls = self.moments.iter().zip(&laid.points).enumerate();
        let falls = falls.filter_map(|(i, (moment, (x, _)))| {
            let sure = moment.falls.filter(|f| laid.falls && *f >= SOME)?;
            let bar = (laid.column - 3.).max(2.);
            let high = SURE * sure;
            let corner = s.of(radius::mark()).min(s.at(bar / 2.));
            let stands = div()
                .absolute()
                .left(s.at(x - bar / 2.))
                .top(s.at(laid.ground - high))
                .w(s.at(bar))
                .h(s.at(high))
                .rounded_t(corner)
                .bg(look.water.solid);
            let words = says(i, sure).then(|| {
                let words = format!("{:.0}%", sure * 100.);
                let words = say(words, text::caption(), 1, look.water.text, s).figures();
                over(*x, laid.ground - high - 17., 14., s).child(words)
            });
            Some([Some(stands), words])
        });
        let falls: Vec<Div> = falls.flatten().flatten().collect();
        let steps = self.moments.iter().zip(&laid.points).enumerate();
        let words = steps
            .filter(|(i, _)| named(*i))
            .flat_map(|(_, (moment, (x, y)))| {
                let value = say(moment.shown.clone(), text::label(), 1, look.ink.primary, s);
                let blows = moment.blows.clone().map(|(words, turned)| {
                    over(*x, laid.wind, BLOWS, s)
                        .gap(s.at(3.))
                        .children(turned.map(|turned| {
                            Glyph::new(Sign::Forward)
                                .size(s.at(12.))
                                .color(look.ink.tertiary)
                                .turned(turned)
                        }))
                        .child(say(words, text::small(), 1, look.ink.secondary, s).figures())
                });
                [
                    Some(over(*x, y - VALUE, 18., s).child(value.figures())),
                    blows,
                    Some(
                        over(*x, laid.hours + 4., 16., s)
                            .child(quiet(moment.at.clone(), text::small()).figures()),
                    ),
                ]
            });
        let words: Vec<Div> = words.flatten().collect();
        let begins = self.moments.iter().zip(&laid.points).skip(1);
        let begins = begins.filter(|(moment, _)| moment.begins);
        let begins = begins.map(|(_, (x, _))| {
            div()
                .absolute()
                .left(s.at(x - laid.column / 2.))
                .top(s.at(TOP))
                .w(line::edge())
                .h(s.at(laid.ground - TOP))
                .bg(look.guide)
        });
        let begins: Vec<Div> = begins.collect();
        let pointed = self.moments.iter().enumerate();
        let pointed: Vec<Div> = pointed
            .map(|(i, moment)| pointed_at(i, moment, &laid, wide, &look, s))
            .collect();
        div()
            .id("course")
            .role(Role::Image)
            .aria_label(spoken)
            .relative()
            .size_full()
            .when(!self.bare, |el| {
                el.child(quiet(self.name.clone(), text::label()))
            })
            .children(begins)
            .children(falls)
            .when(laid.falls, |el| {
                el.child(sign(Sign::Drop, laid.ground - SIGN / 2.))
            })
            .when(laid.blows, |el| {
                el.child(sign(Sign::Wind, laid.wind + BLOWS / 2.))
            })
            .child(curve.absolute().top_0().left_0().size_full())
            .children(words)
            .children(pointed)
    }
}

#[test]
fn the_line_never_leaves_what_it_joins() {
    let points = [(0., 5.), (1., 5.), (2., 1.), (3., 4.), (4., 4.)];
    let slopes = slopes(&points);
    assert_eq!(slopes.len(), points.len());
    // Flat where it turns, and where nothing changes.
    assert_eq!(slopes[1..4], [0., 0., 0.]);
    assert_eq!((slopes[0], slopes[4]), (0., 0.));
}

#[test]
fn a_line_is_smooth_and_as_true_as_what_was_rounded() {
    let told = vec![4., 4., 4., 5., 6., 7., 8., 8., 8., 8., 7., 6., 5., 5., 4.];
    let line = eased(&told, 0.5);
    let near = |(a, b): (&f32, &f32)| (a - b).abs() <= 0.5;
    assert!(line.iter().zip(&told).all(near));
    // No two steps are level any more where it rises.
    assert!(line[1..7].windows(2).all(|two| two[1] > two[0]));
    assert_eq!(eased(&told, 0.), told);
    assert_eq!(eased(&[3., 4.], 0.5), [3., 4.]);
}

#[test]
fn what_stands_at_a_step_fits_there() {
    let moment = |i: usize, falls: f32| Moment {
        value: i as f32,
        falls: Some(falls),
        blows: Some(("9".into(), Some(0.))),
        ..Moment::default()
    };
    for (wide, wet) in [(664., 0.), (664., 1.), (400., 1.), (320., 0.4)] {
        let course = Course {
            name: "Today".into(),
            bare: false,
            moments: (0..24).map(|i| moment(i, wet)).collect(),
            least: 6.,
            rounded: 0.5,
            wide,
            scale: Scale(1.),
        };
        let laid = course.lay();
        assert!(laid.step as f32 * laid.column >= WORD && laid.step < 12);
        assert_eq!(laid.falls, wet > 0.);
        let floor = laid.ground - if laid.falls { FALLS } else { 0. };
        assert!(laid.points.iter().all(|(x, y)| {
            *x >= laid.column / 2. && *x < wide && *y >= TOP + VALUE - 0.01 && *y <= floor
        }));
    }
}
