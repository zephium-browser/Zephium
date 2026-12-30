//! The files it changed, as one thing that can be opened, and the lines of
//! one of them.

use std::ops::Range;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, AnyElement, App, Div, HighlightStyle, InteractiveElement as _, IntoElement, ParentElement,
    Pixels, RenderOnce, Role, SharedString, StatefulInteractiveElement as _, Styled, StyledText,
    Window,
};

use super::Scale;
use crate::look::text::mono;
use crate::material::{Lit as _, Reach, Relief};
use crate::parts::answer::words;
use crate::parts::{Handler, Typed as _};
use crate::sign::{Glyph, Sign};
use crate::tokens::{radius, size, space, text, ActiveLook, Depth, Look};

/// Lines that came and lines that went.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    pub added: u32,
    pub removed: u32,
}

impl std::ops::Add for Counts {
    type Output = Self;
    fn add(self, other: Self) -> Self {
        Self {
            added: self.added + other.added,
            removed: self.removed + other.removed,
        }
    }
}

impl Counts {
    pub fn is_empty(self) -> bool {
        self == Self::default()
    }
    pub(super) fn quiet(self) -> CountsMark {
        CountsMark {
            counts: self,
            scale: Scale(1.),
        }
    }
    pub fn at(self, scale: Scale) -> CountsMark {
        CountsMark {
            counts: self,
            scale,
        }
    }
}

/// The two numbers, in the inks a change is known by.
#[derive(IntoElement)]
pub struct CountsMark {
    counts: Counts,
    scale: Scale,
}

impl RenderOnce for CountsMark {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let Counts { added, removed } = self.counts;
        let s = self.scale;
        let say = |n: String, ink| words(n, text::small(), 1, ink, s).flex_none().figures();
        div()
            .flex()
            .flex_none()
            .gap(s.of(space::s6()))
            .when(added > 0, |el| {
                el.child(say(format!("+{added}"), look.status.good.text))
            })
            .when(removed > 0, |el| {
                el.child(say(format!("−{removed}"), look.status.bad.text))
            })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Changed {
    New,
    Gone,
    Different,
}

#[derive(Clone)]
pub struct ChangedFile {
    pub name: SharedString,
    pub folder: SharedString,
    pub how: Changed,
    pub counts: Counts,
    pub open: Option<Handler>,
}

/// The changes of one piece of work.
#[derive(IntoElement)]
pub struct Changes {
    pub id: SharedString,
    /// Said over the files where there are many.
    pub title: SharedString,
    pub files: Vec<ChangedFile>,
    /// As many as this are named.
    pub most: usize,
    /// The part of them that matters most.
    pub lines: Option<DiffLines>,
    /// What was checked, and what can be done with them.
    pub foot: Option<AnyElement>,
    pub open: Option<Handler>,
    pub scale: Scale,
}

impl RenderOnce for Changes {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let all = self
            .files
            .iter()
            .fold(Counts::default(), |sum, f| sum + f.counts);
        let more = self.files.len().saturating_sub(self.most);
        let corner = s.of(radius::card());
        let open = self.open.clone();
        let spoken = match self.title.is_empty() {
            true => "What was changed".into(),
            false => self.title.clone(),
        };
        div()
            .id(self.id.clone())
            .relative()
            .flex()
            .flex_col()
            .bg(look.tone.raised)
            .shadow(look.shadow(Depth::Card))
            .p(s.of(space::s6()))
            .when(!self.title.is_empty(), |el| {
                el.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(s.of(space::s8()))
                        .h(s.of(size::control_m()))
                        .px(s.of(space::s8()))
                        .child(div().flex_1().min_w_0().child(words(
                            self.title.clone(),
                            text::label(),
                            1,
                            look.ink.primary,
                            s,
                        )))
                        .child(all.at(s)),
                )
            })
            .children(
                self.files
                    .into_iter()
                    .take(self.most)
                    .enumerate()
                    .map(|(i, file)| file.row((self.id.clone(), i), &look, s)),
            )
            .when(more > 0, |el| {
                el.child(div().px(s.of(space::s8())).h(s.at(24.)).child(words(
                    format!("and {more} more"),
                    text::small(),
                    1,
                    look.ink.tertiary,
                    s,
                )))
            })
            .children(self.lines.map(|lines| {
                div()
                    .my(s.of(space::s4()))
                    .mx(s.of(-space::s6()))
                    .py(s.of(space::s6()))
                    .border_y_1()
                    .border_color(look.guide)
                    .child(lines)
            }))
            .children(self.foot)
            .lit(corner, look.edge(Relief::Raised, Reach::Panel))
            .when_some(open, |el, open| {
                el.role(Role::Button)
                    .aria_label(spoken)
                    .tab_index(0)
                    .focus_visible(|el| el.shadow(look.focus_shadow()))
                    .cursor_pointer()
                    .on_click(move |_, window, cx| {
                        cx.stop_propagation();
                        open(window, cx);
                    })
            })
    }
}

impl ChangedFile {
    fn row(self, id: (SharedString, usize), look: &Look, s: Scale) -> impl IntoElement {
        let (sign, ink) = match self.how {
            Changed::New => (Sign::Add, look.status.good.text),
            Changed::Gone => (Sign::Minus, look.status.bad.text),
            Changed::Different => (Sign::File, look.ink.tertiary),
        };
        let spoken = self.name.clone();
        div()
            .id(id)
            .flex()
            .items_center()
            .gap(s.of(space::s8()))
            .h(s.at(28.))
            .px(s.of(space::s8()))
            .rounded(s.of(radius::row()))
            .child(Glyph::new(sign).size(s.of(size::icon_s())).color(ink))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .items_center()
                    .gap(s.of(space::s6()))
                    .child(words(self.name, text::body(), 1, look.ink.primary, s).flex_none())
                    .child(words(self.folder, text::small(), 1, look.ink.tertiary, s)),
            )
            .child(self.counts.at(s))
            .when_some(self.open, |el, open| {
                el.role(Role::Button)
                    .aria_label(spoken)
                    .tab_index(0)
                    .cursor_pointer()
                    .hover(|el| el.bg(look.fill.quiet_hover))
                    .on_click(move |_, window, cx| {
                        cx.stop_propagation();
                        open(window, cx);
                    })
            })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiffKind {
    Same,
    Added,
    Removed,
    /// Lines that are left out, and how many.
    Gap,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DiffLine {
    pub kind: DiffKind,
    pub number: Option<u32>,
    pub words: SharedString,
    /// The parts of it that changed, where only some did.
    pub marked: Vec<Range<usize>>,
    /// It begins inside a comment or a text that runs over lines.
    pub inside: super::Told,
}

/// Lines of a file, one under the other.
#[derive(IntoElement)]
pub struct DiffLines {
    pub language: SharedString,
    pub lines: Vec<DiffLine>,
    /// How far they are moved to the left.
    pub across: Pixels,
    /// A few of them on their own: a long one goes on below, and none has
    /// its number.
    pub few: bool,
    pub scale: Scale,
}

impl DiffLines {
    pub const ROW: f32 = 20.;
    const NUMBER: f32 = 44.;
    /// As far in as the names of the files over them.
    const INSET: f32 = 11.;

    fn line(&self, at: &DiffLine, look: &Look) -> Div {
        let s = self.scale;
        let step = s.step(text::small());
        let row = div()
            .flex()
            .flex_none()
            .map(|el| match self.few {
                true => el.min_h(s.at(Self::ROW)),
                false => el.h(s.at(Self::ROW)),
            })
            .line_height(s.at(Self::ROW))
            .text_size(step.size)
            .font_family(mono());
        if at.kind == DiffKind::Gap {
            return row
                .items_center()
                .my(s.of(space::s4()))
                .pl(s.at(Self::NUMBER + 22.))
                .child(words(
                    at.words.clone(),
                    text::small(),
                    1,
                    look.ink.tertiary,
                    s,
                ));
        }
        let (ground, edge) = match at.kind {
            DiffKind::Added => (Some(look.status.good), look.status.good.solid),
            DiffKind::Removed => (Some(look.status.bad), look.status.bad.solid),
            _ => (None, look.ink.tertiary),
        };
        let mut styles: Vec<(Range<usize>, HighlightStyle)> = Vec::new();
        for (range, told) in super::inks(&at.words, &self.language, at.inside) {
            let ink = match told {
                super::Told::Word => look.code.word,
                super::Told::Quoted => look.code.string,
                super::Told::Value => look.code.value,
                // It is laid over the ink of the line, so it is told as it
                // looks there.
                super::Told::Aside => look.tone.raised.blend(look.ink.tertiary),
                super::Told::Plain => continue,
            };
            styles.push((range, HighlightStyle::color(ink)));
        }
        if let Some(ground) = ground {
            let marks = at.marked.iter().cloned().map(|range| {
                let style = HighlightStyle {
                    background_color: Some(ground.solid.opacity(0.26)),
                    ..Default::default()
                };
                (range, style)
            });
            styles = gpui::combine_highlights(styles, marks).collect();
        }
        let row = row
            .when_some(ground, |el, ground| el.bg(ground.wash.opacity(0.75)))
            .child(
                div()
                    .flex_none()
                    .w(s.at(2.5))
                    .map(|el| match self.few {
                        true => el.self_stretch(),
                        false => el.h_full(),
                    })
                    .when(ground.is_some(), |el| el.bg(edge)),
            );
        if self.few {
            return row.child(
                div()
                    .flex_1()
                    .min_w_0()
                    .pl(s.at(Self::INSET))
                    .pr(s.of(space::s12()))
                    .text_color(look.ink.primary)
                    .child(StyledText::new(at.words.clone()).with_highlights(styles)),
            );
        }
        row.child(
            div()
                .flex_none()
                .w(s.at(Self::NUMBER))
                .pr(s.of(space::s12()))
                .text_right()
                .text_color(look.ink.faint)
                .children(at.number.map(|n| n.to_string())),
        )
        .child(
            div().flex_1().min_w_0().overflow_hidden().child(
                div()
                    .relative()
                    .left(-self.across)
                    .whitespace_nowrap()
                    .text_color(look.ink.primary)
                    .child(StyledText::new(at.words.clone()).with_highlights(styles)),
            ),
        )
    }
}

impl RenderOnce for DiffLines {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        div()
            .flex()
            .flex_col()
            .children(self.lines.iter().map(|at| self.line(at, &look)))
    }
}
