//! What is known of a thing in single values, and the page that says each.

use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, App, Div, InteractiveElement as _, IntoElement, KeyDownEvent, ParentElement, RenderOnce,
    Role, SharedString, StatefulInteractiveElement as _, Styled, Window,
};

use super::{fit, lines, say, site_mark, Scale, Whose};
use crate::parts::{Tooltip, Typed as _};
use crate::tokens::{line, radius, text, ActiveLook, Look};

/// The page that says something, and where it lies.
#[derive(Clone)]
pub struct Source {
    pub whose: Whose,
    pub url: SharedString,
}

#[derive(Clone, Default)]
pub struct Fact {
    pub name: SharedString,
    pub value: SharedString,
    /// Its mark stands at the value and leads there.
    pub page: Option<Source>,
}

/// What opens a page by its address.
pub type Opens = Rc<dyn Fn(SharedString, &mut Window, &mut App)>;

/// What is known of a thing: side by side with a label over each value, or
/// as rows that keep step with the prose beside them.
#[derive(Clone, IntoElement)]
pub struct Facts {
    pub facts: Vec<Fact>,
    pub rows: bool,
    /// Without it the marks only say whose words these are.
    pub open: Option<Opens>,
    pub scale: Scale,
}

impl Facts {
    const HEIGHT: f32 = 36.;
    const LABEL: f32 = 116.;
    /// As wide as a label may be before the value.
    const NAME: f32 = Self::LABEL - 12.;
    /// A few names or a school with its city need a second line.
    const LINES: usize = 2;
    const SIGN: f32 = 14.;
    const NEAR: f32 = 6.;

    /// A value that is too long for its lines ends at a whole word.
    #[must_use]
    pub fn fitted(mut self, wide: f32, cx: &App) -> Self {
        if self.rows {
            for fact in &mut self.facts {
                let mark = fact.page.as_ref().map_or(0., |_| Self::SIGN + Self::NEAR);
                let wide = wide - Self::LABEL - mark;
                let short = fit(&fact.value, text::label(), wide, Self::LINES, cx);
                fact.value = whole_names(&fact.value, &short).map_or(short, Into::into);
            }
        }
        self
    }

    pub fn height(&self, wide: f32, cx: &App) -> f32 {
        if !self.rows {
            return Self::HEIGHT;
        }
        let high = |fact: &Fact| {
            let mark = fact.page.as_ref().map_or(0., |_| Self::SIGN + Self::NEAR);
            let wide = wide - Self::LABEL - mark;
            let value = lines(&fact.value, text::label(), wide, Self::LINES, cx);
            let name = lines(&fact.name, text::body(), Self::NAME, Self::LINES, cx);
            let more = value.max(name) - 1;
            f32::from(text::reading().line) + more as f32 * f32::from(text::label().line)
        };
        self.facts.iter().map(high).sum()
    }
}

/// Of a few names one that was cut in its middle is left out, so long as two
/// are left.
fn whole_names(all: &str, short: &str) -> Option<String> {
    let kept = short.strip_suffix('…')?;
    let rest = all.strip_prefix(kept)?;
    let last = kept.rfind(", ")?;
    let names = kept[..last].matches(", ").count() + 1;
    (names > 1 && !rest.starts_with(',')).then(|| format!("{}…", &kept[..last]))
}

#[test]
fn a_name_is_not_cut_in_its_middle() {
    let all = "Ana Example, Bo Example, Cleo Maria Example, Dan Example";
    let short = |short: &str| whole_names(all, short);
    let two = Some("Ana Example, Bo Example…".to_owned());
    assert_eq!(short("Ana Example, Bo Example, Cleo…"), two);
    assert_eq!(short("Ana Example, Bo Example…"), None);
    assert_eq!(short("Ana Example, Bo…"), None);
    assert_eq!(short(all), None);
}

/// A value with the mark of its page after it. In rows the marks stand under
/// each other at the end.
fn sourced(
    value: Div,
    (fact, rows): (usize, bool),
    page: Option<Source>,
    open: Option<&Opens>,
    look: &Look,
    s: Scale,
) -> gpui::AnyElement {
    let Some(Source { whose, url }) = page else {
        return value.into_any_element();
    };
    let step = f32::from(text::label().line);
    let mark = site_mark(whose.icon, &whose.name, Facts::SIGN, look, s);
    let mark = div()
        .flex_none()
        .mt(s.at((step - Facts::SIGN) / 2.))
        .child(mark);
    let both = div()
        .max_w_full()
        .flex()
        .when(rows, |el| el.w_full().justify_between())
        .items_start()
        .gap(s.at(Facts::NEAR))
        .child(value.min_w_0())
        .child(mark);
    let Some(open) = open.cloned() else {
        return both.into_any_element();
    };
    let (key, again) = (open.clone(), url.clone());
    let (ring, hover) = (look.focus, look.fill.quiet_hover);
    let name = whose.name.clone();
    both.id(SharedString::from(format!("fact-{fact}-{url}")))
        .role(Role::Link)
        .aria_label(SharedString::from(format!("Source: {name}")))
        .tab_index(0)
        .cursor_pointer()
        .rounded(s.of(radius::mark()))
        .hover(move |el| el.bg(hover))
        .focus_visible(move |el| {
            el.shadow(vec![gpui::BoxShadow {
                color: ring,
                offset: gpui::Point::default(),
                blur_radius: gpui::px(0.),
                spread_radius: line::focus(),
                inset: false,
            }])
        })
        .tooltip(move |_, cx| Tooltip::new(name.clone()).view(cx))
        .on_click(move |_, window, cx| open(url.clone(), window, cx))
        .on_key_down(move |e: &KeyDownEvent, window, cx| {
            if e.keystroke.key == "enter" {
                cx.stop_propagation();
                key(again.clone(), window, cx);
            }
        })
        .into_any_element()
}

impl RenderOnce for Facts {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let open = self.open.as_ref();
        let facts = self.facts.into_iter().enumerate();
        if self.rows {
            let air = s.of((text::reading().line - text::label().line) / 2.);
            let row = |(i, fact): (usize, Fact)| {
                let ink = look.ink.primary;
                let value = say(fact.value, text::label(), Self::LINES, ink, s).figures();
                div()
                    .flex()
                    .py(air)
                    .child(
                        say(fact.name, text::body(), Self::LINES, look.ink.tertiary, s)
                            .flex_none()
                            .w(s.at(Self::NAME))
                            .mr(s.at(Self::LABEL - Self::NAME)),
                    )
                    .child(div().flex_1().min_w_0().flex().child(sourced(
                        value,
                        (i, self.rows),
                        fact.page,
                        open,
                        &look,
                        s,
                    )))
            };
            return div().size_full().children(facts.map(row));
        }
        div()
            .size_full()
            .flex()
            .gap(s.at(28.))
            .overflow_hidden()
            .children(facts.map(|(i, fact)| {
                let value = say(fact.value, text::title(), 1, look.ink.primary, s).figures();
                div()
                    .flex()
                    .flex_col()
                    .items_start()
                    .flex_none()
                    .max_w(s.at(240.))
                    .child(say(fact.name, text::small(), 1, look.ink.tertiary, s))
                    .child(sourced(value, (i, self.rows), fact.page, open, &look, s))
            }))
    }
}
