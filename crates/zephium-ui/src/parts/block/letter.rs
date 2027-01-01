//! Words for somebody else, as they will read them. What only the person who
//! sends it knows stands marked in its place.

use super::*;
use crate::material::{Lit as _, Reach, Relief};
use crate::parts::answer::Act;
use crate::sign::Sign;
use crate::tokens::line;
use gpui::{HighlightStyle, IntoElement, RenderOnce, StyledText};

#[derive(Clone, IntoElement)]
pub struct Letter {
    pub to: SharedString,
    pub subject: SharedString,
    pub body: SharedString,
    /// It was copied a moment ago.
    pub copied: bool,
    pub wide: f32,
    pub does: Option<Does>,
    pub scale: Scale,
}

const IN: f32 = 32.;
const TOP: f32 = 24.;
const ROW: f32 = 38.;
const NAMES: f32 = 68.;
const BLANK: f32 = 12.;
const MOST: usize = 200;

impl Letter {
    fn paragraphs(&self) -> impl Iterator<Item = SharedString> + '_ {
        let body = self.body.trim();
        body.split('\n')
            .map(|line| line.trim_end().to_owned().into())
    }

    fn rows(&self) -> f32 {
        let rows = [&self.to, &self.subject];
        ROW * rows.iter().filter(|r| !r.is_empty()).count() as f32
    }

    pub fn height(&self, cx: &App) -> f32 {
        let room = self.wide - 2. * IN;
        let each = self.paragraphs().map(|p| match p.is_empty() {
            true => BLANK,
            false => high(text::reading(), lines(&p, text::reading(), room, MOST, cx)),
        });
        self.rows() + TOP + each.sum::<f32>() + TOP
    }
}

impl RenderOnce for Letter {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let room = self.wide - 2. * IN;
        let row = |name: &'static str, value: &SharedString| {
            (!value.is_empty()).then(|| {
                div()
                    .h(s.at(ROW))
                    .px(s.at(IN))
                    .flex()
                    .items_center()
                    .border_b(line::edge())
                    .border_color(look.guide)
                    .child(
                        say(name, text::body(), 1, look.ink.tertiary, s)
                            .w(s.at(NAMES))
                            .flex_none(),
                    )
                    .child(say(value.clone(), text::label(), 1, look.ink.primary, s))
            })
        };
        let step = text::reading();
        let body = self.paragraphs().map(|words| {
            if words.is_empty() {
                return div().h(s.at(BLANK));
            }
            let n = lines(&words, step, room, MOST, cx).max(1);
            let gaps = gaps(&words).map(|gap| {
                let style = HighlightStyle {
                    color: Some(look.ink.primary),
                    background_color: Some(look.fill.on),
                    ..HighlightStyle::default()
                };
                (gap, style)
            });
            let gaps: Vec<_> = gaps.collect();
            let words = StyledText::new(words).with_highlights(gaps);
            div()
                .h(s.of(step.line) * n as f32)
                .step(s.step(step))
                .text_color(look.ink.primary)
                .child(words)
        });
        let body: Vec<_> = body.collect();
        // It is taken from here to wherever it is sent from.
        let copy = self.does.clone().map(|does| {
            let act = match self.copied {
                true => Act::done("Copied"),
                false => {
                    let copy =
                        Rc::new(move |w: &mut Window, cx: &mut App| does(Deed::Look(0), w, cx));
                    Act::new("Copy", copy).sign(Sign::Copy).bare()
                }
            };
            div()
                .absolute()
                .top(s.at(6.))
                .right(s.at(8.))
                .child(act.draw("letter-copy", &look, s))
        });
        div()
            .w(s.at(self.wide))
            .bg(look.fill.card)
            .lit(
                s.of(radius::card()),
                look.edge(Relief::Raised, Reach::Control),
            )
            .children(row("To", &self.to))
            .children(row("Subject", &self.subject))
            .child(div().px(s.at(IN)).py(s.at(TOP)).children(body))
            .children(copy)
    }
}

/// What stands in brackets: a place only they can fill.
fn gaps(words: &str) -> impl Iterator<Item = std::ops::Range<usize>> + '_ {
    words.match_indices('[').filter_map(|(at, _)| {
        let end = at + words[at..].find(']')? + 1;
        Some(at..end)
    })
}
