//! A page while it is read, as it lies on the canvas, and what is taken from
//! it, marked as with a pen.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    canvas, div, fill, point, px, size as area, App, Bounds, Hsla, IntoElement, ParentElement,
    RenderOnce, SharedString, Styled, TextRun, Window,
};

use super::{fit, high, lines, say, site_mark, Pane, Scale, Still, Whose};
use crate::material::{edge_layer, focus_ring, Outline, Reach, Relief};
use crate::parts::card::{self, pane_edge};
use crate::parts::{RunMark, RunState, Turning};
use crate::tokens::{radius, size, space, text, ActiveLook, Depth, Look, Step};

/// A page as it lies on the canvas: the line with its name, and what it looks
/// like under that where there is a picture.
#[derive(Clone, IntoElement)]
pub struct PageSeen {
    pub title: SharedString,
    pub whose: Whose,
    pub picture: Still,
    /// It is open, and drawn where it lies by the canvas itself.
    pub live: bool,
    /// It is read right now.
    pub reads: bool,
    pub over: bool,
    pub focused: bool,
    pub turning: Turning,
    pub scale: Scale,
}

impl PageSeen {
    /// A page is higher than its picture is worth in a wide place.
    const HIGH: (f32, f32) = (0.6, 216.);

    pub fn height(wide: f32, pictured: bool) -> f32 {
        let head = f32::from(card::head());
        if !pictured {
            return head;
        }
        let rim = f32::from(card::frame());
        head + rim + ((wide - 2. * rim) * Self::HIGH.0).min(Self::HIGH.1).round()
    }
}

impl RenderOnce for PageSeen {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let corner = s.of(radius::card());
        let ring = self.focused.then(|| focus_ring(corner, &look));
        let place = div().relative().size_full().rounded(corner).children(ring);
        if self.live {
            return place;
        }
        let (rim, inner) = (s.of(card::frame()), s.of(card::pane_corner()));
        let ends = s.of(space::s8() + space::s2());
        let pane = match self.picture {
            Still::None => None,
            still => {
                let edge = canvas(
                    |_, _, _| (),
                    move |at, _, window, cx| {
                        Outline::rounded(at, inner).paint(&pane_edge(&cx.look()), window)
                    },
                );
                let still = Pane {
                    still,
                    corner: card::pane_corner(),
                    scale: s,
                };
                let still = still.filled();
                let edge = edge.absolute().top_0().left_0().size_full();
                Some(
                    div()
                        .relative()
                        .flex_1()
                        .min_h_0()
                        .mx(rim)
                        .mb(rim)
                        .child(still)
                        .child(edge),
                )
            }
        };
        let mark = f32::from(size::mark());
        let turns = self.reads.then(|| {
            let ring = RunMark::new(RunState::Working(self.turning)).size(s.at(mark));
            div().flex_none().child(ring)
        });
        let head = div()
            .flex()
            .flex_none()
            .items_center()
            .h(s.of(card::head()))
            .px(ends)
            .gap(s.of(space::s8()))
            .child(site_mark(self.whose.icon, mark, &look, s))
            .child(say(self.title, text::small(), 1, look.ink.primary, s).flex_1())
            .children(turns);
        let ground = match self.over {
            true => look.tone.overlay,
            false => look.tone.raised,
        };
        // With nothing to be seen of it, its mark and its name are enough.
        let Some(pane) = pane else {
            return place
                .child(head)
                .when(self.over, |el| el.bg(look.fill.quiet));
        };
        place
            .bg(ground)
            .shadow(look.shadow(Depth::Control))
            .flex()
            .flex_col()
            .overflow_hidden()
            .child(head)
            .child(pane)
            .child(edge_layer(corner, look.edge(Relief::Raised, Reach::Panel)))
    }
}

/// Words taken from a page. A pen runs along them once.
#[derive(Clone, IntoElement)]
pub struct Taken {
    pub words: SharedString,
    pub lines: usize,
    pub wide: f32,
    /// How far the pen has come. At nought nothing is taken yet.
    pub drawn: f32,
    /// How far above the words the page ends they are from.
    pub hangs: f32,
    pub scale: Scale,
}

impl Taken {
    const STEP: fn() -> Step = text::body;
    /// What the mark reaches past the words, and how high it is in heights of
    /// a letter.
    const PAST: f32 = 3.;
    const PEN: f32 = 1.4;
    /// In the dark a marker is mud. There a line comes down from the page
    /// beside the words: so far before them, as strong and as wide as this.
    const BESIDE: f32 = 12.;
    const STRONG: f32 = 0.75;
    const LINE: f32 = 2.;

    fn room(look: &Look) -> f32 {
        if look.is_dark() {
            Self::BESIDE
        } else {
            0.
        }
    }

    pub fn height(words: &SharedString, wide: f32, most: usize, cx: &App) -> f32 {
        let wide = wide - Self::room(&cx.look());
        let words = fit(words, Self::STEP(), wide, most, cx);
        high(Self::STEP(), lines(&words, Self::STEP(), wide, most, cx))
    }
}

/// How wide each line of `words` runs, shaped as it is drawn.
fn runs(words: &str, step: Step, wide: gpui::Pixels, window: &Window) -> Vec<gpui::Pixels> {
    let run = TextRun {
        len: words.len(),
        font: step.font(),
        color: gpui::black(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let text = words.to_owned().into();
    let shaped = window
        .text_system()
        .shape_text(text, step.size, &[run], Some(wide), None);
    let mut out = Vec::new();
    for line in shaped.iter().flatten() {
        let laid = &line.unwrapped_layout;
        let index = |at: &gpui::WrapBoundary| laid.runs[at.run_ix].glyphs[at.glyph_ix].index;
        let mut from = 0;
        let ends = line.wrap_boundaries().iter().map(index);
        for end in ends.chain([laid.len]) {
            let said = words.get(from..end).unwrap_or_default().trim_end().len();
            out.push(laid.x_for_index(from + said) - laid.x_for_index(from));
            from = end;
        }
    }
    out
}

/// The part of each line the pen has passed, once it has come `drawn` of the
/// way along all of them.
fn passed(lines: &[f32], drawn: f32) -> Vec<f32> {
    let mut left = lines.iter().sum::<f32>() * drawn.clamp(0., 1.);
    let mut out = Vec::with_capacity(lines.len());
    for wide in lines {
        let here = left.min(*wide).max(0.);
        left -= here;
        out.push(here);
    }
    out
}

impl RenderOnce for Taken {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let (s, step, most) = (self.scale, Self::STEP(), self.lines);
        let room = Self::room(&look);
        let words = fit(&self.words, step, self.wide - room, most, cx);
        let (drawn, marked): (f32, Hsla) = (self.drawn, look.taken);
        let ink = match drawn > 0. {
            true => look.ink.primary,
            false => look.ink.tertiary,
        };
        let shown = s.step(step);
        let said = words.clone();
        let pen = canvas(
            |_, _, _| (),
            move |at, _, window, _| {
                let wide = runs(&said, shown, at.size.width, window);
                let wide: Vec<f32> = wide.into_iter().take(most).map(f32::from).collect();
                let past = s.at(Self::PAST);
                let high = shown.size * Self::PEN;
                for (i, wide) in passed(&wide, drawn).into_iter().enumerate() {
                    if wide <= 0. {
                        break;
                    }
                    let y = shown.line * i as f32 + (shown.line - high) / 2.;
                    let line = Bounds::new(
                        at.origin + point(-past, y),
                        area(px(wide) + past * 2., high),
                    );
                    window.paint_quad(fill(line, marked).corner_radii(past));
                }
            },
        );
        if room > 0. {
            let hangs = s.at(self.hangs);
            let line = canvas(
                |_, _, _| (),
                move |at, _, window, _| {
                    let high = (at.size.height + hangs) * drawn.clamp(0., 1.);
                    let wide = s.at(Self::LINE);
                    let line = Bounds::new(at.origin - point(px(0.), hangs), area(wide, high));
                    let ink = marked.alpha(Self::STRONG);
                    window.paint_quad(fill(line, ink).corner_radii(wide / 2.));
                },
            );
            return div()
                .relative()
                .w(s.at(self.wide))
                .pl(s.at(room))
                .child(line.absolute().top_0().left_0().size_full())
                .child(say(words, step, most, ink, s));
        }
        div()
            .relative()
            .w(s.at(self.wide))
            .when(drawn > 0. && s.reads(step), |el| {
                el.child(pen.absolute().top_0().left_0().size_full())
            })
            .child(say(words, step, most, ink, s).relative())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pen_runs_along_one_line_after_the_other() {
        assert_eq!(passed(&[100., 60.], 0.), vec![0., 0.]);
        assert_eq!(passed(&[100., 60.], 0.5), vec![80., 0.]);
        assert_eq!(passed(&[100., 60.], 0.75), vec![100., 20.]);
        assert_eq!(passed(&[100., 60.], 1.), vec![100., 60.]);
    }
}
