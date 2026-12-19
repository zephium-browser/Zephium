//! Things that can be had: a product, a place to stay, somewhere to go. Each
//! with what it looks like, what it costs and where it is from, and one press
//! leads there.

use std::sync::Arc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, App, Div, InteractiveElement as _, IntoElement, ParentElement, RenderImage, RenderOnce,
    SharedString, Styled, Window,
};

use super::{rule, site_mark, words, Cite, Scale, Trace};
use crate::parts::found::{Pane, Still};
use crate::parts::Typed as _;
use crate::sign::{Glyph, Sign};
use crate::tokens::{line, radius, size, space, text, ActiveLook, Look};

#[derive(Clone)]
pub struct Listed {
    pub id: u16,
    pub name: SharedString,
    /// The facts that decide, in one line.
    pub about: SharedString,
    pub price: SharedString,
    pub source: Option<Cite>,
    pub site: SharedString,
    pub icon: Option<Arc<RenderImage>>,
    pub picture: Still,
}

/// What was found, beside each other.
#[derive(IntoElement)]
pub struct Listings {
    pub items: Vec<Listed>,
    /// A picture that belongs to all of them, when they are from one page.
    pub cover: Still,
    pub width: f32,
    pub trace: Trace,
    pub scale: Scale,
}

/// Between two of them.
const BETWEEN: f32 = 16.;
/// The picture of one that stands alone, and of several from one page.
const ALONE: (f32, f32) = (232., 152.);
const MOST: usize = 3;

impl Listed {
    fn spoken(&self) -> SharedString {
        let says = [&self.name, &self.price, &self.about, &self.site];
        let says: Vec<&str> = says
            .into_iter()
            .map(AsRef::as_ref)
            .filter(|s: &&str| !s.is_empty())
            .collect();
        says.join(", ").into()
    }

    /// Whose it is, and that a press leads there.
    fn from(&self, lit: bool, look: &Look, s: Scale) -> Div {
        let ink = if lit {
            look.ink.primary
        } else {
            look.ink.tertiary
        };
        div()
            .flex()
            .items_center()
            .gap(s.of(space::s6()))
            .child(site_mark(self.icon.clone(), &self.site, 14., look, s))
            .child(words(self.site.clone(), text::small(), 1, ink, s))
            .child(
                Glyph::new(Sign::Next)
                    .size(s.of(size::key_sign()))
                    .color(ink),
            )
    }

    fn says(&self, lines: usize, look: &Look, s: Scale) -> Div {
        div()
            .flex()
            .flex_col()
            .min_w_0()
            .gap(s.of(space::s2()))
            .child(words(
                self.name.clone(),
                text::label(),
                lines,
                look.ink.primary,
                s,
            ))
            .when(!self.about.is_empty(), |el| {
                el.child(words(
                    self.about.clone(),
                    text::small(),
                    2,
                    look.ink.secondary,
                    s,
                ))
            })
    }

    fn price(&self, look: &Look, s: Scale) -> Option<Div> {
        (!self.price.is_empty()).then(|| {
            words(self.price.clone(), text::title(), 1, look.ink.primary, s)
                .figures()
                .flex_none()
        })
    }
}

impl Listings {
    fn pane(still: Still, s: Scale) -> Pane {
        Pane {
            still,
            corner: radius::groove(),
            scale: s,
        }
    }

    /// What takes the place of a picture beside others that have one.
    fn blank(item: &Listed, look: &Look, s: Scale) -> Div {
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .rounded(s.of(radius::groove()))
            .bg(look.fill.quiet)
            .child(site_mark(item.icon.clone(), &item.site, 28., look, s))
    }

    fn tiles(self, look: &Look) -> Div {
        let s = self.scale;
        let across = self.items.len().min(MOST);
        let wide = (self.width - BETWEEN * (across as f32 - 1.)) / across as f32;
        let mut items = self.items.into_iter().peekable();
        let mut rows = Vec::new();
        while items.peek().is_some() {
            let row: Vec<_> = items.by_ref().take(across).collect();
            rows.push(
                div()
                    .flex()
                    .items_start()
                    .gap(s.at(BETWEEN))
                    .children(row.into_iter().map(|item| {
                        let lit = self.trace.is(item.source);
                        let shown = if item.picture.is_none() {
                            Self::blank(&item, look, s)
                        } else {
                            div().size_full().child(Self::pane(item.picture.clone(), s))
                        };
                        let el = div()
                            .id(("listed", item.id as usize))
                            .w(s.at(wide))
                            .flex_none()
                            .flex()
                            .flex_col()
                            .gap(s.of(space::s8()))
                            .child(div().flex_none().h(s.at(wide * 0.64)).child(shown))
                            .child(
                                div()
                                    .flex()
                                    .items_start()
                                    .gap(s.of(space::s12()))
                                    .child(item.says(2, look, s).flex_1())
                                    .children(item.price(look, s)),
                            )
                            .child(item.from(lit, look, s));
                        let corner = s.of(radius::groove());
                        self.trace
                            .wire(el, item.source, item.spoken(), corner, look)
                    })),
            );
        }
        div()
            .flex()
            .flex_col()
            .gap(s.of(space::s24()))
            .children(rows)
    }

    fn alone(item: Listed, trace: &Trace, look: &Look, s: Scale) -> impl IntoElement {
        let lit = trace.is(item.source);
        let (w, h) = ALONE;
        let pictured = !item.picture.is_none();
        let el = div()
            .id(("listed", item.id as usize))
            .flex()
            .items_center()
            .gap(s.of(space::s16()))
            .when(pictured, |el| {
                el.child(
                    div()
                        .flex_none()
                        .w(s.at(w))
                        .h(s.at(h))
                        .child(Self::pane(item.picture.clone(), s)),
                )
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(s.of(space::s8()))
                    .children(item.price(look, s))
                    .child(item.says(3, look, s))
                    .child(item.from(lit, look, s)),
            );
        trace.wire(el, item.source, item.spoken(), s.of(radius::groove()), look)
    }

    /// Several without a picture of their own: lines to read down.
    fn lines(self, look: &Look) -> Div {
        let s = self.scale;
        let (w, _) = ALONE;
        let covered = !self.cover.is_none();
        // One page says whose they are once; several say it on each line.
        let one = self
            .items
            .windows(2)
            .all(|pair| pair[0].source == pair[1].source);
        let whose = one.then(|| self.items.first().cloned()).flatten();
        let last = self.items.len().saturating_sub(1);
        let rows = self.items.into_iter().enumerate().map(|(i, item)| {
            let lit = self.trace.is(item.source);
            let el = div()
                .id(("listed", item.id as usize))
                .flex()
                .items_center()
                .gap(s.of(space::s16()))
                .py(s.of(space::s12()))
                .when(i < last, |el| {
                    el.border_b(line::edge()).border_color(rule(look))
                })
                .child(
                    item.says(2, look, s)
                        .flex_1()
                        .when(!one, |el| el.child(item.from(lit, look, s))),
                )
                .children(item.price(look, s));
            let corner = s.of(radius::mark());
            self.trace
                .wire(el, item.source, item.spoken(), corner, look)
        });
        div()
            .flex()
            .items_stretch()
            .gap(s.of(space::s24()))
            .when(covered, |el| {
                el.child(
                    div()
                        .flex_none()
                        .w(s.at(w))
                        .min_h(s.at(ALONE.1))
                        .child(Self::pane(self.cover, s)),
                )
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .justify_center()
                    .children(rows)
                    .children(whose.map(|item| item.from(false, look, s).pt(s.of(space::s4())))),
            )
    }
}

impl RenderOnce for Listings {
    fn render(mut self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        if self.items.len() == 1 {
            if let Some(mut item) = self.items.pop() {
                if item.picture.is_none() {
                    item.picture = self.cover;
                }
                return div().child(Self::alone(item, &self.trace, &look, s));
            }
            return div();
        }
        if self.items.iter().all(|item| item.picture.is_none()) {
            return self.lines(&look);
        }
        self.tiles(&look)
    }
}
