//! A few tasks in an order, as an agent proposes them. The person changes who
//! does each, leaves out what they don't want, and lets it begin once.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, AnyElement, Context, InteractiveElement as _, IntoElement as _, ParentElement as _,
    SharedString, Styled as _, Window,
};
use zephium_core::product::{Doer, PlanStep, PlannerEdit as Edit};
use zephium_ui::parts::{Body, Button, ButtonKind, ButtonSize, Opens, Typed as _};
use zephium_ui::sign::{Glyph, Sign};
use zephium_ui::tokens::{line, radius, size, space, text, ActiveLook as _};

use super::planner::who::{folder_name, Whose};
use super::{act, PlaceIntent};
use crate::model::ResourceId;
use crate::shell::work::{self, At};
use crate::shell::Shell;

/// Takes a step out; what came after it now comes after what it came after.
fn leave_out(steps: &mut Vec<PlanStep>, at: usize) {
    if at >= steps.len() {
        return;
    }
    let before = steps.remove(at).after;
    for step in steps.iter_mut() {
        let mut after = Vec::new();
        for &n in &step.after {
            let all = if usize::from(n) == at {
                before.as_slice()
            } else {
                std::slice::from_ref(&n)
            };
            for &n in all {
                let n = n - u8::from(usize::from(n) > at);
                if !after.contains(&n) {
                    after.push(n);
                }
            }
        }
        step.after = after;
    }
}

impl Shell {
    /// The steps as the person left them.
    pub(super) fn plan_steps(&self, plan: ResourceId) -> Option<&Vec<PlanStep>> {
        self.work.drafts.get(&plan).or_else(|| {
            let mut all = self.places.suggestions.iter();
            all.find(|s| s.id == plan).map(|s| &s.steps)
        })
    }

    pub(super) fn change_plan(
        &mut self,
        plan: ResourceId,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut Vec<PlanStep>),
    ) {
        let Some(mut steps) = self.plan_steps(plan).cloned() else {
            return;
        };
        change(&mut steps);
        self.work.drafts.insert(plan, steps);
        cx.notify();
    }

    pub(super) fn begin_plan(
        &mut self,
        plan: ResourceId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match self.work.drafts.remove(&plan) {
            Some(steps) => self.commit_plan(Edit::Approve(plan, steps), cx),
            None => {
                let decide = PlaceIntent::Decide {
                    suggestion: plan,
                    keep: true,
                };
                self.place_intent(decide, window, cx)
            }
        }
    }

    /// Its steps down one line, each with who does it.
    pub(in crate::shell) fn render_plan(
        &self,
        plan: ResourceId,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        let steps = self.plan_steps(plan)?;
        let look = cx.look();
        let last = steps.len().saturating_sub(1);
        let rows = steps.iter().enumerate().map(|(i, step)| {
            let doer = &step.assignment.doer;
            let (name, mark) = match doer {
                Doer::Person => (
                    SharedString::from("You"),
                    Glyph::new(Sign::Person)
                        .size(size::icon_m())
                        .color(look.ink.secondary)
                        .into_any_element(),
                ),
                doer => {
                    let known = self.doer(doer, plan);
                    let face = self.doer_face(&known);
                    let mark = work::mark(&face, At::Planned, size::icon_m(), &look);
                    (known.name(), mark)
                }
            };
            let who = match doer {
                Doer::Coding { folder, .. } => format!("{name} in {}", folder_name(folder)),
                _ => name.to_string(),
            };
            let who = match step.assignment.start_ms {
                Some(at) => format!("{who}, at {}", work::hour(at)),
                None => who,
            };
            let side = size::control_s();
            let line_of = |shown: bool| {
                div()
                    .flex_1()
                    .w(line::edge())
                    .when(shown, |el| el.bg(look.guide))
            };
            let menu = self.who_menu(Whose::Step(plan, i), cx);
            let button = SharedString::from(format!("plan-who-{plan}-{i}"));
            let give = Opens::new(
                SharedString::from(format!("plan-gives-{plan}-{i}")),
                move |open, press| {
                    Button::new(button, who)
                        .kind(ButtonKind::Bare)
                        .size(ButtonSize::Small)
                        .on(open)
                        .on_press(move |w, cx| press(w, cx))
                },
                Body::Menu(menu),
            );
            div()
                .id(SharedString::from(format!("plan-{plan}-{i}")))
                .group("plan-step")
                .flex()
                .gap(space::s8() + space::s2())
                .rounded(radius::row())
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_none()
                        .items_center()
                        .w(size::icon_m())
                        .child(line_of(i > 0).max_h(space::s4()))
                        .child(mark)
                        .child(line_of(i < last)),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .items_start()
                        .flex_1()
                        .min_w_0()
                        .py(space::s2())
                        .child(
                            div()
                                .w_full()
                                .step(text::body())
                                .text_color(look.ink.primary)
                                .child(step.title.clone()),
                        )
                        .child(div().ml(-(space::s8() + space::s2())).child(give)),
                )
                .when(last > 0, |el| {
                    el.child(
                        div()
                            .flex_none()
                            .size(side)
                            .invisible()
                            .group_hover("plan-step", |el| el.visible())
                            .child(
                                Button::icon(
                                    SharedString::from(format!("plan-out-{plan}-{i}")),
                                    Sign::Close,
                                    "Leave this out",
                                )
                                .kind(ButtonKind::Bare)
                                .size(ButtonSize::Small)
                                .on_press(act(
                                    cx,
                                    move |s, _, cx| {
                                        s.change_plan(plan, cx, |steps| leave_out(steps, i))
                                    },
                                )),
                            ),
                    )
                })
        });
        let rows: Vec<_> = rows.collect();
        Some(
            div()
                .flex()
                .flex_col()
                .pt(space::s4())
                .children(rows)
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zephium_core::product::{valid_plan, Assignment};

    #[test]
    fn what_is_left_out_leaves_the_order_as_it_was() {
        let step = |title: &str, after: Vec<u8>| PlanStep {
            due: None,
            title: title.into(),
            assignment: Assignment {
                doer: Doer::Zephium,
                review: true,
                start_ms: None,
                without: vec![],
            },
            after,
        };
        let mut steps = vec![
            step("a", vec![]),
            step("b", vec![0]),
            step("c", vec![0, 1]),
            step("d", vec![2]),
        ];
        leave_out(&mut steps, 1);
        assert!(valid_plan(&steps));
        let after: Vec<_> = steps.iter().map(|s| s.after.clone()).collect();
        assert_eq!(after, [vec![], vec![0], vec![1]]);
        leave_out(&mut steps, 0);
        assert!(valid_plan(&steps));
        assert_eq!(steps[1].after, [0]);
    }
}
