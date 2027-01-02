//! How something works, told by one real case: what is there at each step
//! stands large, word for word, with what is new in it lit, and the drawing
//! of all the parts below shows where one is.

use super::*;
use crate::look::text::mono;
use crate::material::{Lit as _, Reach, Relief};
use crate::parts::found::{cables, Cable};
use crate::sign::{Glyph, Sign};
use crate::tokens::Depth;
use gpui::{point, IntoElement, RenderOnce};

mod lay;
use lay::{Given, Laid};

#[derive(Clone, Default)]
pub struct Node {
    pub name: SharedString,
    /// What it does, in a few words.
    pub what: SharedString,
    pub group: Option<usize>,
}

/// What goes from one part to another.
#[derive(Clone, Default)]
pub struct WorksWay {
    pub from: usize,
    pub to: usize,
    pub says: SharedString,
}

/// Where a step of the case is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spot {
    Part(usize),
    Way(usize),
}

#[derive(Clone, Default)]
pub struct Case {
    pub at: Option<Spot>,
    pub says: SharedString,
    /// What is there at that moment, word for word.
    pub holds: SharedString,
    /// What there is to say where nothing is shown word for word.
    pub tells: SharedString,
    pub of: Whose,
}

#[derive(Clone, IntoElement)]
pub struct Works {
    pub name: SharedString,
    pub parts: Vec<Node>,
    pub ways: Vec<WorksWay>,
    pub groups: Vec<SharedString>,
    /// The case that is followed, and what it is.
    pub case: Vec<Case>,
    pub example: SharedString,
    pub step: usize,
    /// How far the step has come, from 0 to 1.
    pub came: f32,
    /// The part that is open instead, and what there is to say of it.
    pub open: Option<Case>,
    pub wide: f32,
    pub does: Option<Does>,
    pub scale: Scale,
}

const IN: f32 = 12.;
const PART: f32 = 184.;
/// How far the ground of a group stands out.
const GROUP: f32 = 0.03;

/// The case: what is said on the left, what is there on the right.
const SAYS: f32 = 0.38;
const BESIDE: f32 = 40.;
const TURN: f32 = 34.;
const PAD: f32 = 18.;
const LEAST: f32 = 188.;
const TRACK: f32 = 3.;
const ROWS: usize = 9;
/// How wide a letter of the face for code is, of its size.
const LETTER: f32 = 0.61;
/// Between the case and the drawing.
const UNDER: f32 = 36.;

/// `words` as they stand line for line in `cols` letters.
fn rows(words: &str, cols: usize) -> Vec<String> {
    let cols = cols.max(8);
    let mut out: Vec<String> = vec![];
    for line in words.lines() {
        let mut rest: Vec<char> = line.trim_end().chars().collect();
        while rest.len() > cols {
            let at = rest[..=cols].iter().rposition(|c| *c == ' ');
            let at = at.filter(|at| *at > cols / 2).unwrap_or(cols);
            let left = rest.split_off(at);
            out.push(rest.into_iter().collect());
            rest = left.into_iter().skip_while(|c| *c == ' ').collect();
        }
        out.push(rest.into_iter().collect());
        if out.len() > ROWS {
            break;
        }
    }
    if out.len() > ROWS {
        out.truncate(ROWS);
        if let Some(last) = out.last_mut() {
            last.push('…');
        }
    }
    out
}

impl Works {
    fn high(&self, wide: f32, cx: &App) -> Vec<f32> {
        let room = wide - 2. * IN;
        let each = self.parts.iter().map(|p| {
            let name = high(text::label(), lines(&p.name, text::label(), room, 2, cx));
            let what = high(text::small(), lines(&p.what, text::small(), room, 2, cx));
            name + what + 2. * 11.
        });
        each.collect()
    }

    fn laid(&self, cx: &App) -> Laid {
        let count = self.parts.len();
        let ways = self.ways.iter().filter(|w| w.from < count && w.to < count);
        let ways = ways.map(|w| {
            let says = crate::parts::found::width(&w.says, text::small(), cx);
            (w.from, w.to, says)
        });
        let ways: Vec<_> = ways.collect();
        let group: Vec<_> = self.parts.iter().map(|p| p.group).collect();
        let lay = |high: &[f32]| {
            lay::lay(&Given {
                high,
                ways: &ways,
                group: &group,
                wide: self.wide,
            })
        };
        // How high a part is depends on how wide it may be, which does not
        // depend on that.
        let first = lay(&self.high(PART, cx));
        match first.parts.first() {
            Some(part) if part.w < PART => lay(&self.high(part.w, cx)),
            _ => first,
        }
    }

    fn says_wide(&self) -> f32 {
        (self.wide * SAYS).round()
    }

    fn holds_wide(&self) -> f32 {
        self.wide - self.says_wide() - BESIDE
    }

    fn columns(&self) -> usize {
        let letter = f32::from(text::about().size) * LETTER;
        ((self.holds_wide() - 2. * PAD) / letter) as usize
    }

    /// As high as the case ever gets, so that nothing moves from step to step.
    fn stage(&self, cx: &App) -> f32 {
        let room = self.holds_wide() - 2. * PAD;
        let each = self.case.iter().chain(&self.open).map(|case| {
            let says = lines(&case.says, text::heading(), self.says_wide(), 5, cx);
            let says = 28. + high(text::heading(), says) + 24. + TURN;
            let holds = high(text::about(), rows(&case.holds, self.columns()).len());
            let tells = high(
                text::reading(),
                lines(&case.tells, text::reading(), room, 7, cx),
            );
            says.max(holds.max(tells) + 2. * PAD + 26.)
        });
        each.fold(0., f32::max).max(LEAST)
    }

    /// How wide and how high it is within the width it is given.
    pub fn size(&self, cx: &App) -> (f32, f32) {
        let stage = match self.case.is_empty() && self.open.is_none() {
            true => 0.,
            false => self.stage(cx) + 20. + TRACK + UNDER,
        };
        (
            self.wide,
            name_high(&self.name) + stage + self.laid(cx).high,
        )
    }

    /// As wide as its drawing has to be, where that is more than it was given.
    pub fn grown(mut self, cx: &App) -> Self {
        self.wide = self.laid(cx).wide.max(self.wide);
        self
    }

    fn now(&self) -> Option<&Case> {
        self.open.as_ref().or_else(|| self.case.get(self.step))
    }

    fn whereabouts(&self, spot: Option<Spot>) -> SharedString {
        let name = |n: usize| self.parts.get(n).map_or("", |p| &p.name);
        match spot {
            Some(Spot::Part(n)) => name(n).to_owned().into(),
            Some(Spot::Way(n)) => match self.ways.get(n) {
                Some(way) => format!("{}  \u{2192}  {}", name(way.from), name(way.to)).into(),
                None => SharedString::default(),
            },
            None => SharedString::default(),
        }
    }

    /// What is there now, with what was not there before standing out.
    fn holds(&self, case: &Case, look: &Look) -> Div {
        let s = self.scale;
        // What was there the last time most of this was.
        let words = |text: &SharedString| -> std::collections::HashSet<String> {
            text.split_whitespace().map(str::to_owned).collect()
        };
        let now = words(&case.holds);
        let earlier = self.case[..self.step.min(self.case.len())].iter();
        let earlier = earlier.map(|c| words(&c.holds));
        let known = earlier.max_by_key(|then| then.intersection(&now).count());
        let known = known
            .filter(|then| then.intersection(&now).count() * 3 >= now.len() && self.open.is_none())
            .unwrap_or_default();
        let step = s.step(text::about());
        let row = |words: String| {
            let mut lit = vec![];
            let mut at = 0;
            for word in words.split_inclusive(' ') {
                if !known.is_empty() && !known.contains(word.trim()) && !word.trim().is_empty() {
                    let new = gpui::HighlightStyle {
                        color: Some(look.ink.primary),
                        background_color: Some(look.ink.primary.opacity(0.1)),
                        ..Default::default()
                    };
                    lit.push((at..at + word.trim_end().len(), new));
                }
                at += word.len();
            }
            let line = div().h(step.line).whitespace_nowrap();
            line.child(gpui::StyledText::new(words).with_highlights(lit))
        };
        let ink = match known.is_empty() {
            true => look.ink.primary,
            false => look.ink.tertiary,
        };
        let all = rows(&case.holds, self.columns()).into_iter().map(row);
        div()
            .step(step)
            .when(is_code(&case.holds), |el| el.font_family(mono()))
            .text_color(ink)
            .children(all)
    }

    fn turn(&self, id: usize, sign: Sign, to: Option<usize>, look: &Look) -> gpui::AnyElement {
        let s = self.scale;
        let ink = match to {
            Some(_) => look.ink.primary,
            None => look.ink.faint,
        };
        let el = div()
            .size(s.at(TURN))
            .flex_none()
            .rounded_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(look.fill.card)
            .when(to.is_some(), |el| {
                el.hover(|el| el.bg(look.fill.quiet_hover))
            })
            .lit(s.at(TURN / 2.), look.edge(Relief::Raised, Reach::Control))
            .child(Glyph::new(sign).size(s.at(15.)).color(ink));
        let none = None;
        let does = if to.is_some() { &self.does } else { &none };
        let name = match sign {
            Sign::Previous => "The step before",
            _ => "Next step",
        };
        pressed(
            ("turn", id),
            name,
            el,
            Deed::Step(to.unwrap_or(0)),
            does,
            look,
        )
    }

    fn told(&self, look: &Look, cx: &App) -> Option<Div> {
        let s = self.scale;
        let case = self.now()?;
        let count = self.case.len();
        let high = self.stage(cx);
        let (back, on) = match self.open.is_some() {
            true => (None, Some(self.step).filter(|n| *n < count)),
            false => (
                self.step.checked_sub(1),
                Some(self.step + 1).filter(|n| *n < count),
            ),
        };
        let quiet = match (&self.open, self.example.is_empty()) {
            (Some(_), _) => self.whereabouts(case.at),
            (None, true) => format!("{} of {count}", self.step + 1).into(),
            (None, false) => {
                format!("{} of {count}  \u{00b7}  {}", self.step + 1, self.example).into()
            }
        };
        let quiet = fit(&quiet, text::body(), self.says_wide(), 1, cx);
        let says = fit(&case.says, text::heading(), self.says_wide(), 5, cx);
        let left = div()
            .w(s.at(self.says_wide()))
            .flex_none()
            .flex()
            .flex_col()
            .child(say(quiet, text::body(), 1, look.ink.tertiary, s).figures())
            .child(
                say(says, text::heading(), 5, look.ink.primary, s)
                    .mt(s.at(10.))
                    .opacity(0.4 + 0.6 * self.came),
            )
            .when(count > 1, |el| {
                el.child(
                    div()
                        .mt_auto()
                        .flex()
                        .gap(s.at(8.))
                        .child(self.turn(0, Sign::Previous, back, look))
                        .child(self.turn(1, Sign::Next, on, look)),
                )
            });
        let corner = s.of(radius::card());
        let place = div()
            .flex()
            .justify_between()
            .mb(s.at(8.))
            .child(say(
                match self.open.is_some() {
                    true => SharedString::default(),
                    false => self.whereabouts(case.at),
                },
                text::small(),
                1,
                look.ink.tertiary,
                s,
            ))
            .child(whose(&case.of, 180., look, s, cx));
        let held = match case.holds.is_empty() {
            true => say(
                case.tells.clone(),
                text::reading(),
                7,
                look.ink.secondary,
                s,
            ),
            false => self.holds(case, look),
        };
        let right = div()
            .flex_1()
            .min_w_0()
            .p(s.at(PAD))
            .bg(look.fill.card)
            .lit(corner, look.edge(Relief::Raised, Reach::Control))
            .child(place)
            .child(held.opacity(self.came));
        let track = (0..count).map(|n| {
            let ink = match n.cmp(&self.step) {
                _ if self.open.is_some() => look.ink.primary.opacity(0.12),
                std::cmp::Ordering::Less => look.ink.primary.opacity(0.4),
                std::cmp::Ordering::Equal => look.ink.primary,
                std::cmp::Ordering::Greater => look.ink.primary.opacity(0.12),
            };
            let bar = div().h(s.at(TRACK)).w_full().rounded_full().bg(ink);
            // It is thin to look at and not to press.
            let el = div().flex_1().py(s.at(10.)).my(s.at(-10.)).child(bar);
            let name = format!("Step {}", n + 1);
            pressed(("step", n), name, el, Deed::Step(n), &self.does, look)
        });
        let track: Vec<_> = track.collect();
        Some(
            div()
                .mb(s.at(UNDER))
                .child(
                    div()
                        .h(s.at(high))
                        .flex()
                        .gap(s.at(BESIDE))
                        .child(left)
                        .child(right),
                )
                .child(
                    div()
                        .mt(s.at(20.))
                        .h(s.at(TRACK))
                        .flex()
                        .gap(s.at(5.))
                        .children(track),
                ),
        )
    }
}

/// The first part of a line, as far as `came` of it.
fn begun(points: &[lay::At], came: f32) -> Vec<lay::At> {
    let long = |a: lay::At, b: lay::At| (a.0 - b.0).abs() + (a.1 - b.1).abs();
    let all: f32 = points.windows(2).map(|two| long(two[0], two[1])).sum();
    let mut left = all * came.clamp(0., 1.);
    let mut out = vec![points[0]];
    for two in points.windows(2) {
        let run = long(two[0], two[1]);
        if left < run {
            let part = if run > 0. { left / run } else { 0. };
            let on = |a: f32, b: f32| a + (b - a) * part;
            out.push((on(two[0].0, two[1].0), on(two[0].1, two[1].1)));
            return out;
        }
        out.push(two[1]);
        left -= run;
    }
    out
}

impl RenderOnce for Works {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let laid = self.laid(cx);
        let at = self.now().and_then(|case| case.at);
        let corner = s.of(radius::groove());
        let to = |(x, y): lay::At| point(s.at(x), s.at(y));
        let mut drawn: Vec<Cable> = laid
            .lines
            .iter()
            .map(|l| Cable {
                points: l.points.iter().map(|p| to(*p)).collect(),
                ink: look.link,
                dot: true,
            })
            .collect();
        if let Some(Spot::Way(way)) = at
            && let Some(l) = laid.lines.get(way)
        {
            drawn.push(Cable {
                points: begun(&l.points, self.came).into_iter().map(to).collect(),
                ink: look.ink.primary,
                dot: true,
            });
        }
        let groups = laid.groups.iter().filter_map(|(g, b)| {
            let name = self.groups.get(*g)?.clone();
            let name = say(name, text::small(), 1, look.ink.tertiary, s);
            Some(
                div()
                    .absolute()
                    .left(s.at(b.x))
                    .top(s.at(b.y))
                    .w(s.at(b.w))
                    .h(s.at(b.h))
                    .rounded(s.of(radius::card()))
                    .bg(look.ink.primary.opacity(GROUP))
                    .px(s.at(14.))
                    .pt(s.at(6.))
                    .child(name),
            )
        });
        let groups: Vec<_> = groups.collect();
        let parts = self.parts.iter().zip(&laid.parts).enumerate().map(|(i, (part, b))| {
            let room = b.w - 2. * IN;
            let on = at == Some(Spot::Part(i));
            let dim = at.is_some() && !on && !matches!(at, Some(Spot::Way(w)) if self.ways.get(w).is_some_and(|w| w.from == i || w.to == i));
            let (ink, second) = match (on, dim) {
                (true, _) => (look.ink.on_ink, look.ink.on_ink.opacity(0.7)),
                (_, true) => (look.ink.secondary, look.ink.tertiary),
                _ => (look.ink.primary, look.ink.secondary),
            };
            let ground = if on { look.ink.primary } else { look.tone.raised };
            let name = lines(&part.name, text::label(), room, 2, cx);
            let el = div()
                .w(s.at(b.w))
                .h(s.at(b.h))
                .px(s.at(IN))
                .flex()
                .flex_col()
                .justify_center()
                .bg(ground)
                .when(!on, |el| {
                    el.shadow(look.shadow(Depth::Control))
                        .lit(corner, look.edge(Relief::Raised, Reach::Control))
                })
                .rounded(corner)
                .child(say(part.name.clone(), text::label(), name, ink, s))
                .when(!part.what.is_empty(), |el| {
                    el.child(say(part.what.clone(), text::small(), 2, second, s))
                });
            let el = pressed(("part", i), part.name.clone(), el, Deed::Look(i), &self.does, &look);
            div().absolute().left(s.at(b.x)).top(s.at(b.y)).child(el)
        });
        let parts: Vec<_> = parts.collect();
        let real = self
            .ways
            .iter()
            .filter(|w| w.from < self.parts.len() && w.to < self.parts.len());
        let said = real
            .zip(&laid.lines)
            .enumerate()
            .filter(|(_, (w, _))| !w.says.is_empty());
        let said = said.filter_map(|(i, (way, l))| {
            let on = at == Some(Spot::Way(i));
            let ink = match (on, at.is_some()) {
                (true, _) => look.ink.on_ink,
                (_, true) => look.ink.tertiary,
                _ => look.ink.secondary,
            };
            // Longer than the line, it is told where one stands on it.
            let wide = crate::parts::found::width(&way.says, text::small(), cx);
            if wide > l.room {
                return None;
            }
            let wide = wide + 12.;
            // It lies on the line, so it has the ground of where it stands.
            let ground = look.tone.well;
            let within = |(_, b): &(usize, lay::Box)| b.has(l.says);
            let ground = match laid.groups.iter().any(within) {
                true => ground.blend(look.ink.primary.opacity(GROUP)),
                false => ground,
            };
            let ground = if on { look.ink.primary } else { ground };
            let wide = if on { wide + 8. } else { wide };
            let el = div()
                .absolute()
                .left(s.at(l.says.0 - wide / 2.))
                .top(s.at(l.says.1 - 11.))
                .w(s.at(wide))
                .h(s.at(22.))
                .flex()
                .items_center()
                .justify_center()
                .bg(ground)
                .rounded_full()
                .child(say(way.says.clone(), text::small(), 1, ink, s));
            Some(el)
        });
        let said: Vec<_> = said.collect();
        let told = self.told(&look, cx);
        div()
            .w(s.at(self.wide))
            .children(name_of(&self.name, &look, s))
            .children(told)
            .child(
                div()
                    .relative()
                    .h(s.at(laid.high))
                    .w(s.at(laid.wide))
                    .children(groups)
                    .child(cables(drawn, s))
                    .children(said)
                    .children(parts),
            )
    }
}

/// Whether this is read letter by letter, as figures and code are, and not
/// as a sentence.
fn is_code(text: &str) -> bool {
    let sign = |c: char| c.is_ascii_digit() || "=[]{}()<>|/\\_".contains(c);
    text.chars().filter(|c| sign(*c)).count() * 8 >= text.chars().count()
}
