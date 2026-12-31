//! Amounts against each other, and against a line that they have to reach or
//! stay under. The line can be moved elsewhere; what passes it is lit.

use super::*;
use crate::tokens::line;
use gpui::{IntoElement, RenderOnce};

#[derive(Clone, Default)]
pub struct Amount {
    pub name: SharedString,
    pub note: SharedString,
    pub icon: Icon,
    pub value: Val,
    /// How long it is, of the whole width.
    pub part: f32,
    /// It is on the right side of the line.
    pub passes: bool,
}

#[derive(Clone, IntoElement)]
pub struct Amounts {
    pub name: SharedString,
    pub all: Vec<Amount>,
    /// Where the line stands, of the whole width, and what it is.
    pub line: Option<(f32, SharedString)>,
    pub wide: f32,
    pub scale: Scale,
}

const ROW: f32 = 34.;
const BAR: f32 = 10.;
const VALUE: f32 = 74.;
const OVER: f32 = 24.;

impl Amounts {
    fn names(&self, cx: &App) -> f32 {
        let wide = |a: &Amount| {
            let name = crate::parts::found::width(&a.name, text::body(), cx);
            name + if a.icon.is_some() { 24. } else { 0. }
        };
        let most = self.all.iter().map(wide).fold(60., f32::max);
        (most + 20.).min(self.wide * 0.42).round()
    }

    pub fn height(&self) -> f32 {
        let over = if self.line.is_some() { OVER } else { 0. };
        name_high(&self.name) + over + ROW * self.all.len() as f32
    }
}

impl RenderOnce for Amounts {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let names = self.names(cx);
        let run = self.wide - names - VALUE;
        let has_line = self.line.is_some();
        let rows = self.all.iter().map(|a| {
            let lit = a.passes || !has_line;
            let words = if lit {
                look.ink.primary
            } else {
                look.ink.tertiary
            };
            let bar = look.ink.primary.opacity(if lit { 0.82 } else { 0.16 });
            let long = (run * a.part.clamp(0., 1.)).max(3.);
            // Where the line would run through the figure, it stands behind it.
            let said = a
                .value
                .known()
                .map_or(40., |v| crate::parts::found::width(v, text::small(), cx));
            let stands = self.line.as_ref().map(|(at, _)| run * at);
            let in_way = stands.filter(|at| (long - 4.0..long + said + 16.).contains(at));
            let gap = in_way.map_or(10., |at| at - long + 10.);
            let value = val(&a.value, text::small(), words, 40., &look, s);
            let value = value.map(|v| v.ml(s.at(gap)));
            let name = fit(
                &a.name,
                text::body(),
                names - 16. - if a.icon.is_some() { 24. } else { 0. },
                1,
                cx,
            );
            div()
                .h(s.at(ROW))
                .flex()
                .items_center()
                .child(
                    div()
                        .w(s.at(names))
                        .flex_none()
                        .flex()
                        .items_center()
                        .gap(s.at(8.))
                        .when_some(a.icon.clone(), |el, icon| {
                            el.child(site_mark(Some(icon), 16., &look, s))
                        })
                        .child(say(name, text::body(), 1, words, s)),
                )
                .child(
                    div()
                        .w(s.at(long))
                        .h(s.at(BAR))
                        .flex_none()
                        .rounded_full()
                        .bg(bar),
                )
                .children(value)
        });
        let rows: Vec<_> = rows.collect();
        let mark = self.line.clone().map(|(at, says)| {
            let left = names + run * at.clamp(0., 1.);
            let wide = crate::parts::found::width(&says, text::small(), cx) + 4.;
            div()
                .absolute()
                .top_0()
                .left(s.at(left))
                .h_full()
                .child(
                    div()
                        .absolute()
                        .top(s.at(OVER - 4.))
                        .bottom_0()
                        .w(line::mark())
                        .rounded_full()
                        .bg(look.status.good.solid),
                )
                .child(
                    div()
                        .absolute()
                        .top_0()
                        .w(s.at(wide))
                        .when(at > 0.6, |el| el.left(s.at(-wide)))
                        .child(say(says, text::small(), 1, look.status.good.text, s).figures()),
                )
        });
        div()
            .w(s.at(self.wide))
            .children(name_of(&self.name, &look, s))
            .child(
                div()
                    .relative()
                    .when(has_line, |el| el.pt(s.at(OVER)))
                    .children(rows)
                    .children(mark),
            )
    }
}
