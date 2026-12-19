//! Pointing at part of an open page, and the small recorder while a person
//! goes through something once.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, point, px, size as area, AnyElement, Bounds, Context, InteractiveElement, IntoElement,
    ParentElement, Pixels, StatefulInteractiveElement as _, Styled,
};
use zephium_ui::material::{Lit as _, Reach, Relief};
use zephium_ui::parts::{
    Button, ButtonKind, ButtonSize, Dot, Segment, Segmented, Tone, Typed as _,
};
use zephium_ui::sign::Sign;
use zephium_ui::tokens::{line, radius, size, space, text, ActiveLook as _, Depth, Look};

use super::{FlowIntent, Follow};
use crate::shell::Shell;

/// A bar or a small panel over the page.
fn over(look: &Look) -> gpui::Div {
    // Last, since a lit edge makes its shape relative.
    div()
        .occlude()
        .bg(look.tone.overlay)
        .shadow(look.shadow(Depth::Overlay))
        .lit(radius::card(), look.edge(Relief::Raised, Reach::Panel))
        .absolute()
}

impl Shell {
    fn flow_press(
        &self,
        intent: FlowIntent,
        cx: &Context<Self>,
    ) -> impl Fn(&mut gpui::Window, &mut gpui::App) + 'static {
        let shell = cx.entity().downgrade();
        move |_, cx| {
            let _ = shell.update(cx, |this, cx| this.flow_intent(intent.clone(), cx));
        }
    }

    /// The highlight and its controls over the open page.
    pub(in crate::shell) fn render_grab(
        &mut self,
        cw: f32,
        ch: f32,
        top: f32,
        cx: &mut Context<Self>,
    ) -> Option<(AnyElement, Vec<Bounds<Pixels>>)> {
        let g = self.flow.grab.clone()?;
        if self.place.card() != Some(g.card) {
            return None;
        }
        let look = cx.look();
        let (fx, fy, fw, fh) = g.at;
        let (room_w, room_h) = (px(cw), px(ch - top));
        // The part with a little air around it, inside the page, on whole
        // points so that no line shows where the shades meet.
        let air = space::s4();
        let left = (room_w * fx - air).max(px(0.)).floor();
        let up = ((room_h * fy - air).max(px(0.)) + px(top)).floor();
        let right = (room_w * (fx + fw) + air).min(room_w).ceil();
        let down = ((room_h * (fy + fh) + air).min(room_h) + px(top)).ceil();
        let veil = gpui::black().opacity(if look.is_dark() { 0.5 } else { 0.3 });
        let shade = |x: Pixels, y: Pixels, x2: Pixels, y2: Pixels| {
            div()
                .absolute()
                .left(x)
                .top(y)
                .w((x2 - x).max(px(0.)))
                .h((y2 - y).max(px(0.)))
                .bg(veil)
        };
        let ring = div()
            .absolute()
            .left(left)
            .top(up)
            .w(right - left)
            .h(down - up)
            .border(line::focus())
            .border_color(gpui::white());
        let follow = g.list.map(|n| {
            let (chosen, top_n) = match g.follow {
                Follow::Item => (0, n.min(5)),
                Follow::Top(k) => (1, k.min(n)),
            };
            let shell = cx.entity().downgrade();
            Segmented::new(
                "grab-follow",
                "What to keep",
                vec![
                    Segment::new("This one"),
                    Segment::new(format!("Top {top_n} of the list")),
                ],
                chosen,
            )
            .on_change(move |i, _, cx| {
                let f = if i == 0 {
                    Follow::Item
                } else {
                    Follow::Top(top_n)
                };
                let _ = shell.update(cx, |this, cx| this.flow_intent(FlowIntent::Follow(f), cx));
            })
        });
        let width = (size::place() - space::s32()).min(px(cw) - space::s24());
        let height = size::table_row() + space::s8();
        let at = point((px(cw) - width) / 2., px(ch) - height - space::s24());
        // What is chosen is said where there is room, never over the page.
        let said = if g.preview.is_empty() {
            g.name.clone()
        } else {
            g.preview.clone()
        };
        let bar = over(&look)
            .left(at.x)
            .top(at.y)
            .w(width)
            .h(height)
            .pl(space::s8())
            .pr(space::s12())
            .flex()
            .items_center()
            .gap(space::s8())
            .child(
                Button::icon("grab-smaller", Sign::Minus, "Take less")
                    .help_keys("↓")
                    .on_press(self.flow_press(FlowIntent::Smaller, cx)),
            )
            .child(
                Button::icon("grab-larger", Sign::Add, "Take more")
                    .help_keys("↑")
                    .on_press(self.flow_press(FlowIntent::Larger, cx)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .one_line()
                            .step(text::label())
                            .text_color(look.ink.primary)
                            .child(said),
                    )
                    .child(
                        div()
                            .one_line()
                            .step(text::small())
                            .text_color(look.ink.secondary)
                            .child("Point at what you came for"),
                    ),
            )
            .children(follow)
            .child(
                Button::new("grab-cancel", "Cancel")
                    .kind(ButtonKind::Bare)
                    .on_press(self.flow_press(FlowIntent::CancelPointing, cx)),
            )
            .child(
                Button::new("grab-keep", "Keep")
                    .kind(ButtonKind::Main)
                    .keys("↩")
                    .on_press(self.flow_press(FlowIntent::Keep, cx)),
            );
        let (roof, floor) = (px(top), px(ch));
        let el = div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .child(shade(px(0.), roof, room_w, up))
            .child(shade(px(0.), down, room_w, floor))
            .child(shade(px(0.), up, left, down))
            .child(shade(right, up, room_w, down))
            .child(ring)
            .child(bar)
            .into_any_element();
        // The page keeps showing; only the controls are cut out of it.
        Some((el, vec![Bounds::new(at, area(width, height))]))
    }

    /// The recorder in the corner while the person goes through it once.
    pub(in crate::shell) fn render_recorder(
        &mut self,
        cw: f32,
        top: f32,
        cx: &mut Context<Self>,
    ) -> Option<(AnyElement, Bounds<Pixels>)> {
        let r = self.flow.recorder.clone()?;
        let look = cx.look();
        let width = (size::sidebar() + space::s32() * 2.).min(px(cw) - space::s24());
        let at = point(px(cw) - width - space::s12(), px(top) + space::s12());
        let n = r.steps.len();
        let first = n.saturating_sub(4);
        let head = size::table_row() + space::s8();
        let rows = (n - first) as f32;
        let row = size::control_s() + space::s4();
        let height = head
            + if n > first {
                row * rows + space::s12()
            } else {
                px(0.)
            };
        let doing = if r.paused { "Paused" } else { "Recording" };
        let el = over(&look)
            .id("recorder")
            .role(gpui::Role::Group)
            .aria_label("Recorder")
            .left(at.x)
            .top(at.y)
            .w(width)
            .h(height)
            .flex()
            .flex_col()
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(space::s8())
                    .h(head)
                    .pl(space::s16())
                    .pr(space::s8())
                    .child(Dot(if r.paused { Tone::Plain } else { Tone::Bad }))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .one_line()
                                    .step(text::label())
                                    .text_color(look.ink.primary)
                                    .child(if r.command.is_empty() {
                                        doing.into()
                                    } else {
                                        gpui::SharedString::from(format!("{doing} {}", r.command))
                                    }),
                            )
                            .child(
                                div()
                                    .one_line()
                                    .step(text::small())
                                    .text_color(look.ink.secondary)
                                    .child(match n {
                                        0 => "Do it once, as you always do".to_owned(),
                                        1 => "1 step".to_owned(),
                                        n => format!("{n} steps"),
                                    }),
                            ),
                    )
                    .child(
                        Button::icon("rec-discard", Sign::Delete, "Throw it away")
                            .size(ButtonSize::Small)
                            .on_press(self.flow_press(FlowIntent::CancelRecording, cx)),
                    )
                    .child(
                        Button::icon(
                            "rec-pause",
                            if r.paused { Sign::Play } else { Sign::Pause },
                            if r.paused { "Go on" } else { "Pause" },
                        )
                        .size(ButtonSize::Small)
                        .on_press(self.flow_press(FlowIntent::PauseRecording(!r.paused), cx)),
                    )
                    .child(
                        Button::new("rec-finish", "Finish")
                            .kind(ButtonKind::Main)
                            .on_press(self.flow_press(FlowIntent::FinishRecording, cx)),
                    ),
            )
            .when(n > first, |el| {
                el.child(
                    div()
                        .flex()
                        .flex_col()
                        .px(space::s16())
                        .pb(space::s12())
                        .children(r.steps.iter().enumerate().skip(first).map(|(i, step)| {
                            let newest = i + 1 == n;
                            div()
                                .flex()
                                .flex_none()
                                .items_center()
                                .gap(space::s8())
                                .h(row)
                                .step(text::small())
                                .text_color(if newest {
                                    look.ink.primary
                                } else {
                                    look.ink.tertiary
                                })
                                .child(
                                    div()
                                        .flex_none()
                                        .min_w(size::mark())
                                        .figures()
                                        .text_color(look.ink.tertiary)
                                        .child((i + 1).to_string()),
                                )
                                .child(div().flex_1().min_w_0().one_line().child(step.clone()))
                        })),
                )
            })
            .into_any_element();
        Some((el, Bounds::new(at, area(width, height))))
    }
}
