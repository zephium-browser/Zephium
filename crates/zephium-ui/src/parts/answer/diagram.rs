//! How things hang together: what leads to what, read from left to right, or
//! from the top where there are too many steps for one line.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, point, px, App, InteractiveElement as _, IntoElement, ParentElement, RenderOnce,
    SharedString, Styled, Window,
};

use super::{words, Cite, Scale, Trace};
use crate::material::{Lit as _, Reach, Relief};
use crate::parts::found::{cables, Cable};
use crate::tokens::{radius, space, text, ActiveLook, Depth};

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

const HIGH: f32 = 62.;
const APART: f32 = 18.;
const WAY: f32 = 64.;
const LEAST: f32 = 138.;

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

    /// Where everything is, and how high it all is.
    fn places(&self) -> (Vec<[f32; 4]>, bool, f32) {
        let steps = self.steps();
        let many = steps.iter().max().map_or(1, |m| m + 1);
        let across = many as f32 * LEAST + (many - 1) as f32 * WAY <= self.width;
        let most = (0..many)
            .map(|step| steps.iter().filter(|s| **s == step).count())
            .max()
            .unwrap_or(1);
        let (along, beside) = (many as f32, most as f32);
        let mut taken = vec![0f32; many];
        let shared = |step: usize| steps.iter().filter(|s| **s == step).count() as f32;
        if across {
            let w = ((self.width - (along - 1.) * WAY) / along).min(220.);
            let height = beside * HIGH + (beside - 1.) * APART;
            let places = steps
                .iter()
                .map(|&step| {
                    let own = shared(step) * (HIGH + APART) - APART;
                    let y = (height - own) / 2. + taken[step];
                    taken[step] += HIGH + APART;
                    [step as f32 * (w + WAY), y, w, HIGH]
                })
                .collect();
            (places, true, height)
        } else {
            let gap = 40.;
            let places = steps
                .iter()
                .map(|&step| {
                    let n = shared(step);
                    let w = (self.width - (n - 1.) * APART) / n;
                    let x = taken[step];
                    taken[step] += w + APART;
                    [x, step as f32 * (HIGH + gap), w, HIGH]
                })
                .collect();
            (places, false, along * HIGH + (along - 1.) * gap)
        }
    }
}

impl RenderOnce for Diagram {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let (places, across, height) = self.places();
        let trace = self.trace;
        let mut says = Vec::new();
        let mut lines = Vec::new();
        for (a, b, label) in self.links {
            let (Some(a), Some(b)) = (places.get(a), places.get(b)) else {
                continue;
            };
            let points = if across {
                let (x, y) = (a[0] + a[2], a[1] + a[3] / 2.);
                let (to, end) = (b[0] - 5., b[1] + b[3] / 2.);
                let middle = (x + to) / 2.;
                says.push((middle, (y + end) / 2., label));
                vec![(x, y), (middle, y), (middle, end), (to, end)]
            } else {
                let (x, y) = (a[0] + a[2] / 2., a[1] + a[3]);
                let (end, to) = (b[0] + b[2] / 2., b[1] - 5.);
                let middle = (y + to) / 2.;
                says.push(((x + end) / 2., middle, label));
                vec![(x, y), (x, middle), (end, middle), (end, to)]
            };
            lines.push(Cable {
                points: points
                    .into_iter()
                    .map(|(x, y)| point(s.at(x), s.at(y)))
                    .collect(),
                ink: look.link,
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
                    .filter(|l| !l.2.is_empty())
                    .map(|(x, y, label)| {
                        div()
                            .absolute()
                            .left(s.at(x - 60.))
                            .w(s.at(120.))
                            .top(s.at(y - f32::from(text::caption().line) / 2.))
                            .flex()
                            .justify_center()
                            .child(
                                // On its line, which it interrupts.
                                words(label, text::caption(), 1, look.ink.tertiary, s)
                                    .px(s.of(space::s4()))
                                    .bg(look.tone.well),
                            )
                    }),
            )
            .children(self.joints.into_iter().zip(places).enumerate().map(
                |(i, (joint, [x, y, w, h]))| {
                    let spoken = format!("{} {}", joint.name, joint.note).into();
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
                            text::label(),
                            if joint.note.is_empty() { 2 } else { 1 },
                            look.ink.primary,
                            s,
                        ))
                        .when(!joint.note.is_empty(), |el| {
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
