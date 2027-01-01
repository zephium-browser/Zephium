//! How something is done, one thing after another. All of it can be read at
//! once; what is done is ticked off and steps back.

use super::*;
use crate::look::text::mono;
use crate::sign::{Glyph, Sign};
use crate::tokens::line;
use gpui::{IntoElement, RenderOnce};

#[derive(Clone, Default)]
pub struct StepOf {
    pub does: SharedString,
    pub how: SharedString,
    /// What is typed or pasted, word for word.
    pub code: SharedString,
    pub of: Whose,
}

impl StepOf {
    /// It is said to somebody and not to a machine.
    pub fn is_said(code: &str) -> bool {
        let code = code.trim();
        code.starts_with(char::is_uppercase)
            && !code.contains('\n')
            && code.split_whitespace().nth(5).is_some()
    }
}

#[derive(Clone, IntoElement)]
pub struct Steps {
    pub name: SharedString,
    pub steps: Vec<StepOf>,
    pub done: usize,
    pub wide: f32,
    pub does: Option<Does>,
    pub scale: Scale,
}

/// The number, and the room to the words.
const MARK: f32 = 26.;
const IN: f32 = 18.;
const GAP: f32 = 26.;
const UNDER: f32 = 6.;
const CODE: f32 = 12.;
const HOW: usize = 5;
const ROWS: usize = 8;

impl Steps {
    fn room(&self) -> f32 {
        self.wide - MARK - IN
    }

    fn code_rows(&self, code: &SharedString, cx: &App) -> usize {
        match code.trim().is_empty() {
            true => 0,
            false if StepOf::is_said(code) => {
                lines(code, text::body(), self.room() - 2. * CODE, ROWS, cx)
            }
            false => code.trim().lines().count().min(ROWS),
        }
    }

    fn step_high(&self, step: &StepOf, cx: &App) -> f32 {
        let room = self.room();
        let does = lines(&step.does, text::lead(), room, 2, cx).max(1);
        let how = lines(&step.how, text::reading(), room, HOW, cx);
        let how = match how {
            0 => 0.,
            n => high(text::reading(), n) + UNDER,
        };
        let code = match self.code_rows(&step.code, cx) {
            0 => 0.,
            n => high(text::body(), n) + 2. * CODE + UNDER + 6.,
        };
        high(text::lead(), does) + how + code
    }

    pub fn height(&self, cx: &App) -> f32 {
        let all = self.steps.iter().map(|step| self.step_high(step, cx));
        let gaps = self.steps.len().saturating_sub(1) as f32 * GAP;
        name_high(&self.name) + all.sum::<f32>() + gaps
    }
}

impl RenderOnce for Steps {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let room = self.room();
        let last = self.steps.len().saturating_sub(1);
        let steps = self.steps.iter().enumerate().map(|(n, step)| {
            let (done, now) = (n < self.done, n == self.done);
            let mark = div()
                .size(s.at(MARK))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded(s.at(MARK / 2.));
            let mark = match (done, now) {
                (true, _) => mark.bg(look.fill.quiet).child(
                    Glyph::new(Sign::Tick)
                        .size(s.at(13.))
                        .color(look.ink.secondary),
                ),
                (_, true) => mark.bg(look.ink.primary).child(
                    say((n + 1).to_string(), text::label(), 1, look.ink.on_ink, s).figures(),
                ),
                _ => mark.bg(look.fill.quiet_on).child(
                    say((n + 1).to_string(), text::label(), 1, look.ink.primary, s).figures(),
                ),
            };
            // A press on one that is done goes back to it.
            let to = if done { n } else { n + 1 };
            let mark = {
                let name = format!("{}. {}", n + 1, step.does);
                pressed(("step", n), name, mark, Deed::Take(to), &self.does, &look)
            };
            let (ink, quiet) = match done {
                true => (look.ink.tertiary, look.ink.tertiary),
                false => (look.ink.primary, look.ink.secondary),
            };
            let does = lines(&step.does, text::lead(), room, 2, cx).max(1);
            let how = lines(&step.how, text::reading(), room, HOW, cx);
            let code = self.code_rows(&step.code, cx);
            let words = div()
                .w(s.at(room))
                .flex_none()
                .child(say(step.does.clone(), text::lead(), does, ink, s))
                .when(how > 0, |el| {
                    let how = say(step.how.clone(), text::reading(), how, quiet, s);
                    el.child(how.mt(s.at(UNDER)))
                })
                .when(code > 0, |el| {
                    let is_said = StepOf::is_said(&step.code);
                    let said = is_said.then(|| {
                        let said = fit(&step.code, text::body(), room - 2. * CODE, ROWS, cx);
                        say(said, text::body(), code, ink, s)
                    });
                    let rows = step.code.trim().lines().take(ROWS).filter(|_| !is_said);
                    let rows = rows.map(|row| {
                        say(row.to_owned(), text::body(), 1, ink, s)
                            .font_family(mono())
                            .whitespace_nowrap()
                    });
                    el.child(
                        div()
                            .mt(s.at(UNDER + 6.))
                            .p(s.at(CODE))
                            .rounded(s.of(radius::groove()))
                            .bg(look.fill.quiet)
                            .overflow_hidden()
                            .children(said)
                            .children(rows),
                    )
                });
            let line = div()
                .absolute()
                .left(s.at(MARK / 2.))
                .top(s.at(MARK + 6.))
                .bottom(s.at(6. - GAP))
                .w(line::edge())
                .bg(look.guide);
            div()
                .relative()
                .h(s.at(self.step_high(step, cx)))
                .when(n < last, |el| el.mb(s.at(GAP)).child(line))
                .flex()
                .items_start()
                .gap(s.at(IN))
                .child(mark)
                .child(words)
        });
        let steps: Vec<_> = steps.collect();
        div()
            .w(s.at(self.wide))
            .children(name_of(&self.name, &look, s))
            .children(steps)
    }
}
