//! What there is to see, side by side at one height: pictures from pages,
//! and films that can be played.

use std::sync::Arc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, App, Div, InteractiveElement as _, IntoElement, ParentElement, RenderImage, RenderOnce,
    Role, SharedString, StatefulInteractiveElement as _, Styled, Window,
};

use super::{site_mark, words, Scale};
use crate::material::{Lit as _, Reach, Relief};
use crate::parts::found::{Pane, Still};
use crate::parts::Handler;
use crate::sign::{Glyph, Sign};
use crate::tokens::{radius, space, text, ActiveLook, Depth, Look};

#[derive(Clone)]
pub struct Shot {
    pub still: Still,
    /// What it shows.
    pub says: SharedString,
    pub site: SharedString,
    pub icon: Option<Arc<RenderImage>>,
    /// It is a film, and a press plays it.
    pub film: bool,
    pub press: Handler,
}

#[derive(IntoElement)]
pub struct Strip {
    pub id: u16,
    pub shots: Vec<Shot>,
    /// So many beside each other, all of one shape.
    pub across: Option<usize>,
    pub width: f32,
    pub scale: Scale,
}

const BETWEEN: f32 = 8.;
/// No picture is larger than it helps.
const HIGH: f32 = 300.;
const LOW: f32 = 120.;
const PLAY: f32 = 52.;
const EVEN: f32 = 1.5;

impl Shot {
    /// How wide it is for its height.
    fn shape(&self) -> f32 {
        match &self.still {
            Still::Ready { image, .. } => {
                let size = image.size(0);
                (size.width.0 as f32 / size.height.0.max(1) as f32).clamp(0.6, 2.2)
            }
            _ if self.film => 16. / 9.,
            _ => 1.4,
        }
    }
}

fn play(look: &Look, s: Scale) -> Div {
    div()
        .absolute()
        .inset_0()
        .flex()
        .items_center()
        .justify_center()
        .child(
            div()
                .size(s.at(PLAY))
                .rounded_full()
                .flex()
                .items_center()
                .justify_center()
                .bg(look.tone.raised)
                .shadow(look.shadow(Depth::Card))
                .child(
                    Glyph::new(Sign::Play)
                        .size(s.at(PLAY * 0.42))
                        .color(look.ink.primary),
                )
                .lit(s.at(PLAY / 2.), look.edge(Relief::Raised, Reach::Control)),
        )
}

impl RenderOnce for Strip {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let shape = |shot: &Shot| match self.across {
            Some(_) => EVEN,
            None => shot.shape(),
        };
        // One height for all, as high as the width allows.
        let mut rows: Vec<Vec<Shot>> = vec![vec![]];
        for shot in self.shots {
            let row = rows.last_mut();
            let full = row.as_ref().is_some_and(|row| {
                if let Some(across) = self.across {
                    return row.len() >= across;
                }
                let shapes: f32 = row.iter().map(shape).sum::<f32>() + shape(&shot);
                (self.width - BETWEEN * row.len() as f32) / shapes < LOW
            });
            match row {
                Some(row) if !full || row.is_empty() => row.push(shot),
                _ => rows.push(vec![shot]),
            }
        }
        let mut at = 0;
        div()
            .flex()
            .flex_col()
            .gap(s.of(space::s16()))
            .children(rows.into_iter().map(|row| {
                let beside = self.across.unwrap_or(row.len()).max(1);
                let shapes: f32 = match self.across {
                    Some(across) => EVEN * across as f32,
                    None => row.iter().map(shape).sum(),
                };
                let gaps = BETWEEN * (beside - 1) as f32;
                let high = ((self.width - gaps) / shapes).min(HIGH);
                div()
                    .flex()
                    .items_start()
                    .gap(s.at(BETWEEN))
                    .children(row.into_iter().map(|shot| {
                        at += 1;
                        let wide = shape(&shot) * high;
                        let (press, key) = (shot.press.clone(), shot.press.clone());
                        let ring = look.focus;
                        let name = match shot.film {
                            true => format!("Play {}", shot.says),
                            false => format!("{}, {}", shot.says, shot.site),
                        };
                        let pane = div()
                            .relative()
                            .w_full()
                            .h(s.at(high))
                            .rounded(s.of(radius::row()))
                            .bg(look.fill.quiet)
                            .child(Pane {
                                still: shot.still.clone(),
                                corner: radius::row(),
                                scale: s,
                            })
                            .when(shot.film, |el| el.child(play(&look, s)));
                        div()
                            .id(("shot", (self.id as usize) << 8 | at))
                            .role(Role::Button)
                            .aria_label(name)
                            .tab_index(0)
                            .cursor_pointer()
                            .rounded(s.of(radius::row()))
                            .focus_visible(move |el| {
                                el.shadow(vec![gpui::BoxShadow {
                                    color: ring,
                                    offset: Default::default(),
                                    blur_radius: gpui::px(0.),
                                    spread_radius: crate::tokens::line::focus(),
                                    inset: false,
                                }])
                            })
                            .on_click(move |_, window, cx| press(window, cx))
                            .on_key_down(move |e: &gpui::KeyDownEvent, window, cx| {
                                if matches!(e.keystroke.key.as_str(), "enter" | "space") {
                                    cx.stop_propagation();
                                    key(window, cx);
                                }
                            })
                            .w(s.at(wide))
                            .flex_none()
                            .flex()
                            .flex_col()
                            .gap(s.of(space::s6()))
                            .child(pane)
                            .when(!shot.says.is_empty(), |el| {
                                el.child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(s.of(space::s6()))
                                        .child(site_mark(shot.icon, &shot.site, 13., &look, s))
                                        .child(words(
                                            shot.says,
                                            text::small(),
                                            1,
                                            look.ink.tertiary,
                                            s,
                                        )),
                                )
                            })
                    }))
            }))
    }
}
