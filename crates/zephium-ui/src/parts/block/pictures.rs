//! Several pictures of something, each in its own shape, in rows that end at
//! one edge. Where one of them is from stands on it while it is looked at.

use super::*;
use crate::parts::found::Pane;
use crate::tokens::{opacity, space};
use gpui::{IntoElement, RenderOnce};

#[derive(Clone)]
pub struct Shot {
    /// Which of all that were found it is: those that do not come stand
    /// nowhere.
    pub at: usize,
    pub title: SharedString,
    pub site: SharedString,
    pub picture: Still,
    /// How wide it is for how high.
    pub shape: f32,
}

#[derive(Clone, IntoElement)]
pub struct Pictures {
    pub name: SharedString,
    pub all: Vec<Shot>,
    pub does: Option<Does>,
    pub scale: Scale,
}

const GAP: f32 = 8.;
/// About how high a row is.
const ROW: f32 = 210.;
const MOST: f32 = 300.;
const SHAPES: (f32, f32) = (0.62, 2.1);

impl Pictures {
    pub const WIDE: f32 = 880.;

    /// Where each of them is: from the left, from above, its width and height.
    fn places(&self) -> Vec<[f32; 4]> {
        let shapes = self
            .all
            .iter()
            .map(|shot| shot.shape.clamp(SHAPES.0, SHAPES.1));
        let shapes: Vec<_> = shapes.collect();
        let whole: f32 = shapes.iter().sum();
        let rows = (whole * ROW / Self::WIDE).round().max(1.);
        let (mut out, mut top, mut from, mut had) = (vec![], 0., 0, 0.);
        for row in 1..=rows as usize {
            // Each row takes its part of all the widths.
            let until = whole * row as f32 / rows;
            let mut end = from;
            while end < shapes.len() && (had + shapes[end] / 2. <= until || end == from) {
                had += shapes[end];
                end += 1;
            }
            if row == rows as usize {
                end = shapes.len();
            }
            let in_row = &shapes[from..end];
            if in_row.is_empty() {
                continue;
            }
            let room = Self::WIDE - GAP * (in_row.len() - 1) as f32;
            let high = (room / in_row.iter().sum::<f32>()).min(MOST).round();
            let mut left = 0.;
            for shape in in_row {
                out.push([left, top, high * shape, high]);
                left += high * shape + GAP;
            }
            (top, from) = (top + high + GAP, end);
        }
        out
    }

    pub fn height(&self) -> f32 {
        let ends = self
            .places()
            .into_iter()
            .map(|[_, top, _, high]| top + high);
        name_high(&self.name) + ends.fold(0., f32::max)
    }
}

impl RenderOnce for Pictures {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        const IN: f32 = 8.;
        let look = cx.look();
        let s = self.scale;
        let places = self.places();
        let high = self.height() - name_high(&self.name);
        let all = self.all.iter().zip(places).map(|(shot, place)| {
            let (n, [left, top, wide, high]) = (shot.at, place);
            let pane = Pane {
                still: shot.picture.clone(),
                corner: radius::card(),
                scale: s,
            };
            let group = SharedString::from(format!("shot-{n}"));
            let site = fit(&shot.site, text::small(), wide - 4. * IN, 1, cx);
            let site = div()
                .absolute()
                .left(s.at(IN))
                .bottom(s.at(IN))
                .px(s.of(space::s6()))
                .rounded(s.of(radius::mark()))
                .bg(gpui::black().opacity(opacity::on_picture()))
                .opacity(0.)
                .group_hover(group.clone(), |el| el.opacity(1.))
                .child(say(site, text::small(), 1, gpui::white(), s));
            let el = div()
                .group(group)
                .absolute()
                .left(s.at(left))
                .top(s.at(top))
                .w(s.at(wide))
                .h(s.at(high))
                .rounded(s.of(radius::card()))
                .child(pane.filled())
                .when(!shot.site.is_empty(), |el| el.child(site));
            let name = match shot.site.is_empty() {
                true => shot.title.clone(),
                false => format!("{}, {}", shot.title, shot.site).into(),
            };
            pressed(("shot", n), name, el, Deed::Open(n), &self.does, &look)
        });
        let all: Vec<_> = all.collect();
        div()
            .w(s.at(Self::WIDE))
            .children(name_of(&self.name, &look, s))
            .child(div().relative().h(s.at(high)).children(all))
    }
}

#[test]
fn every_row_ends_at_the_edge_and_none_is_lost() {
    for shapes in [
        vec![1.5; 8],
        vec![0.7, 1.8, 1., 1.5, 0.6, 1.33, 1.],
        vec![1.3, 0.8, 1.6],
        vec![3.],
    ] {
        let many = shapes.len();
        let shot = |shape| Shot {
            at: 0,
            title: "".into(),
            site: "".into(),
            picture: Still::None,
            shape,
        };
        let all = Pictures {
            name: "".into(),
            all: shapes.into_iter().map(shot).collect(),
            does: None,
            scale: Scale(1.),
        };
        let places = all.places();
        assert_eq!(places.len(), many);
        let over = |[left, _, wide, _]: &[f32; 4]| left + wide > Pictures::WIDE + 2.;
        assert!(!places.iter().any(over), "{places:?}");
        let lasts = places.windows(2).filter(|two| two[1][0] == 0.);
        for last in lasts.map(|two| two[0][0] + two[0][2]) {
            assert!((last - Pictures::WIDE).abs() < 3., "{places:?}");
        }
    }
}
