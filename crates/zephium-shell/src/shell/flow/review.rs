//! The review of a recording: its name, the steps in order, what is kept of
//! what they read, and when it runs by itself.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, point, px, size as area, AnyElement, Bounds, Context, InteractiveElement, IntoElement,
    ParentElement, Pixels, StatefulInteractiveElement as _, Styled,
};
use gpui_component::input::Input;
use zephium_ui::material::{Lit as _, Reach, Relief};
use zephium_ui::parts::place::PlaceRow;
use zephium_ui::parts::{
    Button, ButtonKind, ButtonSize, Check, Checked, Chip, Switch, TextField, Typed as _,
};
use zephium_ui::sign::Sign;
use zephium_ui::tokens::{radius, size, space, text, ActiveLook as _, Depth};

use super::{clock, FlowIntent, ReviewState, StepKind};
use crate::shell::Shell;

const DAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];

/// When it runs, the way a person would say it back.
fn said(hour: u8, minute: u8) -> String {
    let part = match hour {
        0 => "at night",
        1..=11 => "in the morning",
        12 if minute == 0 => return "noon".into(),
        12..=17 => "in the afternoon",
        _ => "in the evening",
    };
    let twelve = match hour % 12 {
        0 => 12,
        h => h,
    };
    format!("{twelve}:{minute:02} {part}")
}

impl Shell {
    /// A change to the review, if it is still open.
    fn change_review(
        &self,
        cx: &Context<Self>,
        change: impl Fn(&mut ReviewState) + 'static,
    ) -> impl Fn(&mut gpui::Window, &mut gpui::App) + 'static {
        let shell = cx.entity().downgrade();
        move |_, cx| {
            let _ = shell.update(cx, |this, cx| {
                if let Some(review) = &mut this.flow.review {
                    change(review);
                }
                cx.notify();
            });
        }
    }

    pub(in crate::shell) fn render_review(
        &mut self,
        cw: f32,
        ch: f32,
        _: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) -> Option<(AnyElement, Bounds<Pixels>)> {
        let review = self.flow.review.as_ref()?;
        let look = cx.look();
        let width = (size::place() - space::s32() * 2.).min(px(cw) - space::s24());
        let pad = space::s24();
        let inner = width - pad * 2.;
        let shell = cx.entity().downgrade();
        let count = review.steps.len();
        let rows = review.steps.iter().enumerate().map(|(i, step)| {
            let s = shell.clone();
            let mut row = PlaceRow::new(("step", i), step.sentence.clone())
                .lead(
                    div()
                        .step(text::small())
                        .figures()
                        .text_color(look.ink.tertiary)
                        .child((i + 1).to_string()),
                )
                .on_press(move |window, cx| {
                    let _ = s.update(cx, |this, cx| this.edit_step(i, window, cx));
                });
            row = match step.kind {
                StepKind::Changes => row.home("Asks you first"),
                StepKind::Ask => row.home("Waits for you"),
                StepKind::Visit | StepKind::Read | StepKind::Note => row,
            };
            if let Some((_, input)) = review.editing.as_ref().filter(|(e, _)| *e == i) {
                row = row.editor(
                    Input::new(input)
                        .appearance(false)
                        .px_0()
                        .py_0()
                        .h(text::body().line)
                        .text_size(text::body().size)
                        .line_height(text::body().line)
                        .aria_label("Step"),
                );
            }
            if let Some(on) = step.collect {
                let s = shell.clone();
                row = row.answer(
                    div().flex().items_center().mr(space::s6()).child(
                        Check::new(
                            ("collect", i),
                            "Keep",
                            if on { Checked::Yes } else { Checked::No },
                        )
                        .on_change(move |on, _, cx| {
                            let _ = s.update(cx, |this, cx| {
                                if let Some(review) = &mut this.flow.review
                                    && let Some(step) = review.steps.get_mut(i)
                                {
                                    step.collect = Some(on);
                                }
                                cx.notify();
                            });
                        }),
                    ),
                );
            }
            let step_by = |by: i32| {
                let s = shell.clone();
                move |_: &mut gpui::Window, cx: &mut gpui::App| {
                    let _ = s.update(cx, |this, cx| this.move_step(i, by, cx));
                }
            };
            row.answer(
                div()
                    .flex()
                    .child(
                        Button::icon(("step-up", i), Sign::Up, "Move up")
                            .size(ButtonSize::Small)
                            .disabled(i == 0)
                            .on_press(step_by(-1)),
                    )
                    .child(
                        Button::icon(("step-down", i), Sign::Down, "Move down")
                            .size(ButtonSize::Small)
                            .disabled(i + 1 == count)
                            .on_press(step_by(1)),
                    )
                    .child(
                        Button::icon(("step-remove", i), Sign::Close, "Remove step")
                            .size(ButtonSize::Small)
                            .on_press(self.change_review(cx, move |review| {
                                if i < review.steps.len() {
                                    review.steps.remove(i);
                                    review.editing = None;
                                }
                            })),
                    ),
            )
        });
        let read = clock(&review.time.read(cx).value());
        let s = shell.clone();
        let hour_w = size::kept() - space::s24();
        let timed = div()
            .flex()
            .items_center()
            .gap(space::s12())
            .min_h(size::control_m() + space::s2())
            .child(
                Switch::new("timed", "Runs by itself", review.timed).on_change(move |on, _, cx| {
                    let _ = s.update(cx, |this, cx| {
                        if let Some(review) = &mut this.flow.review {
                            review.timed = on;
                        }
                        cx.notify();
                    });
                }),
            )
            .child(
                div()
                    .step(text::body())
                    .text_color(look.ink.primary)
                    .child(if review.timed {
                        "Runs by itself at"
                    } else {
                        "Runs by itself"
                    }),
            )
            .when(review.timed, |el| {
                el.child(TextField::new(&review.time, "Time", hour_w))
                    .child(
                        div()
                            .step(text::small())
                            .text_color(if read.is_some() {
                                look.ink.tertiary
                            } else {
                                look.status.wait.text
                            })
                            .child(
                                read.map_or("Write it like 8:30".to_owned(), |(h, m)| said(h, m)),
                            ),
                    )
            });
        let days = review.timed.then(|| {
            div()
                .flex()
                .flex_wrap()
                .gap(space::s6())
                .children(DAYS.iter().enumerate().map(|(d, day)| {
                    Chip::new(("day", d), *day)
                        .on(review.days[d])
                        .on_press(self.change_review(cx, move |review| {
                            review.days[d] = !review.days[d];
                        }))
                }))
        });
        let label = |words: &'static str| {
            div()
                .step(text::small())
                .text_color(look.ink.tertiary)
                .child(words)
        };
        let command_w = size::kept() * 1.5;
        let none_kept = count == 0;
        let (save, discard) = (shell.clone(), shell.clone());
        let panel = div()
            .id("review")
            .role(gpui::Role::Dialog)
            .aria_label("Check the workflow")
            .w(width)
            .max_h(px(ch) - size::field_bar() * 2.)
            .flex()
            .flex_col()
            .bg(look.tone.overlay)
            .shadow(look.shadow(Depth::Overlay))
            .lit(radius::window(), look.edge(Relief::Raised, Reach::Panel))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_none()
                    .gap(space::s16())
                    .px(pad)
                    .pt(pad)
                    .pb(space::s12())
                    .child(
                        div()
                            .step(text::heading())
                            .text_color(look.ink.primary)
                            .child("Check the steps"),
                    )
                    .child(
                        div()
                            .flex()
                            .gap(space::s12())
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(space::s4())
                                    .child(label("Name"))
                                    .child(TextField::new(
                                        &review.name,
                                        "Name",
                                        inner - command_w - space::s12(),
                                    )),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(space::s4())
                                    .child(label("What you type to run it"))
                                    .child(TextField::new(&review.command, "Command", command_w)),
                            ),
                    ),
            )
            .child(
                div()
                    .id("review-steps")
                    .role(gpui::Role::List)
                    .aria_label("Steps")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px(pad - space::s12())
                    .py(space::s4())
                    .border_t_1()
                    .border_b_1()
                    .border_color(look.guide)
                    .when(none_kept, |el| {
                        el.child(
                            div()
                                .px(space::s12())
                                .py(space::s12())
                                .step(text::body())
                                .text_color(look.ink.tertiary)
                                .child("No steps are left. Record it again, or throw it away."),
                        )
                    })
                    .children(rows),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_none()
                    .gap(space::s12())
                    .px(pad)
                    .py(space::s16())
                    .child(timed)
                    .children(days),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(space::s8())
                    .px(pad)
                    .pb(space::s16() + space::s4())
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .step(text::small())
                            .text_color(look.ink.tertiary)
                            .child("It always asks before it sends, buys or deletes."),
                    )
                    .child(
                        Button::new("review-discard", "Throw away")
                            .kind(ButtonKind::Bare)
                            .on_press(move |_, cx| {
                                let _ = discard.update(cx, |this, cx| {
                                    this.flow_intent(FlowIntent::Discard, cx)
                                });
                            }),
                    )
                    .child(
                        Button::new("review-save", "Save")
                            .kind(ButtonKind::Main)
                            .disabled(none_kept)
                            .on_press(move |_, cx| {
                                let _ = save.update(cx, |this, cx| this.save_review(cx));
                            }),
                    ),
            );
        let el = div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .occlude()
            .bg(gpui::black().opacity(if look.is_dark() { 0.42 } else { 0.16 }))
            .child(panel)
            .into_any_element();
        let room = Bounds::new(point(px(0.), px(0.)), area(px(cw), px(ch)));
        Some((el, room))
    }
}
