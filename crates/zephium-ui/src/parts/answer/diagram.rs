//! How things hang together: what leads to what, read from left to right, or
//! from the top where there are too many steps for one line.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, point, px, App, InteractiveElement as _, IntoElement, ParentElement, RenderOnce,
    SharedString, Styled, Window,
};

use super::{words, Cite, Scale, Trace};
use crate::material::{mix, Lit as _, Reach, Relief};
use crate::parts::found::{cables, Cable};
use crate::tokens::{radius, space, text, ActiveLook, Depth, Step};

#[derive(Clone)]
pub struct Joint {
    pub name: SharedString,
    pub note: SharedString,
    pub source: Option<Cite>,
}

#[derive(IntoElement)]
pub struct Diagram {
    pub id: u16,
    pub joints: Vec<Joint>,
    /// From, to, and what the line says.
    pub links: Vec<(usize, usize, SharedString)>,
    pub width: f32,
    pub trace: Trace,
    pub scale: Scale,
}

/// How high a thing is, and one that has only a name.
const HIGH: f32 = 62.;
const LOW: f32 = 46.;
const APART: f32 = 18.;
/// The way between two steps: at least, at most, and what a letter of what
/// is said on it takes.
const WAY: f32 = 64.;
const FAR: f32 = 180.;
/// The way between two steps where no line says anything.
const BARE: f32 = 36.;
const LETTER: f32 = 6.2;
const LEAST: f32 = 138.;
/// The least room where every name is short, and what a letter of one takes.
const SMALL: f32 = 84.;
const NAMED: f32 = 8.4;
/// From here on a name is read at the size of the words around it.
const ROOMY: f32 = 200.;
const WIDEST: f32 = 300.;
/// What is said on a line runs no wider than this, in two lines.
const SAYS: f32 = 128.;
/// The straight piece at the end where many meet in one.
const STUB: f32 = 26.;

/// Where a line turns and where what it says stands. Lines that part from one
/// thing turn early and lines that meet in one turn late, so that every word
/// has a piece of its own line.
fn turns(from: f32, to: f32, parts: bool, meets: bool) -> (f32, f32) {
    let (turn, says) = match (parts, meets) {
        (true, _) => (from + STUB.min((to - from) / 2.), to),
        (false, true) => (to - STUB.min((to - from) / 2.), from),
        (false, false) => return ((from + to) / 2., (from + to) / 2.),
    };
    (turn, (turn + says) / 2.)
}

impl Diagram {
    /// The step each thing comes at: after everything that leads to it.
    fn steps(&self) -> Vec<usize> {
        let count = self.joints.len();
        let mut at = vec![0usize; count];
        // A round trip would go on for ever, so as often as there are things.
        for _ in 0..count {
            let mut moved = false;
            for &(a, b, _) in &self.links {
                if a < count && b < count && a < b && at[b] < at[a] + 1 {
                    at[b] = at[a] + 1;
                    moved = true;
                }
            }
            if !moved {
                break;
            }
        }
        at
    }

    /// How far apart the steps want to be, for what is said between them.
    fn way(&self) -> f32 {
        let said = self.links.iter().map(|l| l.2.chars().count()).max();
        let forks = self.links.iter().any(|a| {
            let same = |b: &&(usize, usize, SharedString)| a.0 == b.0 || a.1 == b.1;
            self.links.iter().filter(same).count() > 1
        });
        let turns = if forks { STUB } else { 0. };
        let said = said.unwrap_or(0) as f32 * LETTER;
        let least = if said + turns > 0. { WAY } else { BARE };
        (said + 28. + turns).clamp(least, FAR)
    }

    /// Where everything is, and how high it all is.
    fn places(&self) -> (Vec<[f32; 4]>, bool, f32) {
        let noted = self.joints.iter().any(|j| !j.note.is_empty());
        let high = if noted { HIGH } else { LOW };
        let steps = self.steps();
        let many = steps.iter().max().map_or(1, |m| m + 1);
        let long = self.joints.iter().map(|j| j.name.chars().count()).max();
        let least = match noted {
            true => LEAST,
            false => (long.unwrap_or(0) as f32 * NAMED + 24.).clamp(SMALL, LEAST),
        };
        let between = self.way().min(WAY);
        let across = many as f32 * least + (many - 1) as f32 * between <= self.width;
        let most = (0..many)
            .map(|step| steps.iter().filter(|s| **s == step).count())
            .max()
            .unwrap_or(1);
        let (along, beside) = (many as f32, most as f32);
        let mut taken = vec![0f32; many];
        let shared = |step: usize| steps.iter().filter(|s| **s == step).count() as f32;
        if across {
            let ways = (along - 1.).max(1.);
            // First room for what the lines say, then for the things.
            let way = self.way().min((self.width - along * least) / ways);
            let w = ((self.width - (along - 1.) * way) / along).min(WIDEST);
            let way = ((self.width - along * w) / ways).min(way.max(FAR));
            let height = beside * high + (beside - 1.) * APART;
            let places = steps
                .iter()
                .map(|&step| {
                    let own = shared(step) * (high + APART) - APART;
                    let y = (height - own) / 2. + taken[step];
                    taken[step] += high + APART;
                    [step as f32 * (w + way), y, w, high]
                })
                .collect();
            (places, true, height)
        } else {
            let gap = 48.;
            let wide = |n: f32| {
                let w = (self.width - (n - 1.) * APART) / n;
                // In a column they fill it, and in a wide place they stand
                // in its middle.
                if self.width > WIDEST * 2. {
                    w.min(WIDEST)
                } else {
                    w
                }
            };
            let places = steps
                .iter()
                .map(|&step| {
                    let n = shared(step);
                    let w = wide(n);
                    let x = (self.width - n * w - (n - 1.) * APART) / 2. + taken[step];
                    taken[step] += w + APART;
                    [x, step as f32 * (high + gap), w, high]
                })
                .collect();
            (places, false, along * high + (along - 1.) * gap)
        }
    }
}

impl RenderOnce for Diagram {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let (places, across, height) = self.places();
        let trace = self.trace;
        // Lines run over each other where they part and meet, and must not
        // get darker there.
        let ink = mix(look.tone.well, look.link.alpha(1.), look.link.a);
        let mut says = Vec::new();
        let mut lines = Vec::new();
        let ends = self.links.iter().map(|l| (l.0, l.1)).collect::<Vec<_>>();
        for (a, b, label) in self.links {
            let parts = ends.iter().filter(|e| e.0 == a).count() > 1;
            let meets = ends.iter().filter(|e| e.1 == b).count() > 1;
            let (Some(a), Some(b)) = (places.get(a), places.get(b)) else {
                continue;
            };
            let points = if across {
                let (x, y) = (a[0] + a[2], a[1] + a[3] / 2.);
                let (to, end) = (b[0] - 5., b[1] + b[3] / 2.);
                let (turn, at) = turns(x, to, parts, meets);
                let beside = if parts { end } else { y };
                let beside = if parts || meets {
                    beside
                } else {
                    (y + end) / 2.
                };
                let room = match (parts, meets) {
                    (true, _) => to - turn,
                    (false, true) => turn - x,
                    (false, false) => to - x,
                };
                says.push((at, beside, room - 12., label));
                vec![(x, y), (turn, y), (turn, end), (to, end)]
            } else {
                let (x, y) = (a[0] + a[2] / 2., a[1] + a[3]);
                let (end, to) = (b[0] + b[2] / 2., b[1] - 5.);
                let middle = (y + to) / 2.;
                let beside = if parts { end } else { x };
                let (beside, at) = match parts || meets {
                    true if parts => (beside, (middle + to) / 2.),
                    true => (beside, (y + middle) / 2.),
                    false => ((x + end) / 2., middle),
                };
                says.push((beside, at, SAYS, label));
                vec![(x, y), (x, middle), (end, middle), (end, to)]
            };
            lines.push(Cable {
                points: points
                    .into_iter()
                    .map(|(x, y)| point(s.at(x), s.at(y)))
                    .collect(),
                ink,
                dot: true,
            });
        }
        let corner = s.of(radius::groove());
        div()
            .relative()
            .h(s.at(height))
            .child(cables(lines, s))
            .children(
                says.into_iter()
                    .filter(|l| !l.3.is_empty())
                    .map(|(x, y, room, label)| {
                        let room = room.min(SAYS);
                        let line = f32::from(text::caption().line);
                        div()
                            .absolute()
                            .left(s.at(x - room / 2.))
                            .w(s.at(room))
                            .top(s.at(y - line))
                            .h(s.at(line * 2.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(
                                // On its line, which it interrupts.
                                words(label, text::caption(), 2, look.ink.tertiary, s)
                                    .px(s.of(space::s4()))
                                    .text_center()
                                    .bg(look.tone.well),
                            )
                    }),
            )
            .children(self.joints.into_iter().zip(places).enumerate().map(
                |(i, (joint, [x, y, w, h]))| {
                    let spoken = format!("{} {}", joint.name, joint.note).into();
                    let bare = joint.note.is_empty();
                    let name = match w >= ROOMY {
                        true => Step {
                            weight: text::label().weight,
                            ..text::reading()
                        },
                        false => text::label(),
                    };
                    let el = div()
                        .id(("joint", (self.id as usize) << 8 | i))
                        .size_full()
                        .px(s.of(space::s12()))
                        .flex()
                        .flex_col()
                        .justify_center()
                        .bg(look.tone.raised)
                        .shadow(look.shadow(Depth::Control))
                        .child(words(
                            joint.name,
                            name,
                            if bare { 2 } else { 1 },
                            look.ink.primary,
                            s,
                        ))
                        .when(bare, |el| el.items_center().text_center())
                        .when(!bare, |el| {
                            el.child(words(joint.note, text::small(), 2, look.ink.tertiary, s))
                        })
                        .lit(corner, look.edge(Relief::Raised, Reach::Control));
                    // The edge makes the box its own place, so what holds it is put.
                    div()
                        .absolute()
                        .left(s.at(x))
                        .top(s.at(y))
                        .w(s.at(w))
                        .h(s.at(h))
                        .child(trace.wire(el, joint.source, spoken, corner, &look))
                },
            ))
            .min_w(px(0.))
    }
}
