//! Before a task goes to a coding agent the person sees what the agent gets,
//! and can take a part out.

use super::*;
use crate::shell::places::act;
use gpui::{div, prelude::*, AnyElement, SharedString};
use zephium_host::cards::outside::handed::{self, NOTES};
use zephium_ui::{
    material::{Lit as _, Reach, Relief},
    parts::{Button, ButtonKind, ButtonSize, Typed as _},
    sign::{Glyph, Sign},
    tokens::{radius, size, space, text, ActiveLook as _, Depth},
};

/// A task that is about to be given away.
pub(in crate::shell) struct Giving {
    pub task: ResourceId,
    pub doer: p::Doer,
    without: Vec<p::Along>,
    /// The folder has a set-up of its own for this program.
    brings: bool,
}

impl Shell {
    /// Asks before it starts, where the task itself stands.
    pub(in crate::shell) fn offer_task(
        &mut self,
        task: ResourceId,
        doer: p::Doer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.places.planner.giving = Some(Giving {
            task,
            doer: doer.clone(),
            without: vec![],
            brings: false,
        });
        if let p::Doer::Coding { agent, folder } = doer {
            cx.spawn(async move |this, cx| {
                let look = async move { handed::brings(&agent, &folder) };
                let brings = cx.background_spawn(look).await;
                let _ = this.update(cx, |s, cx| {
                    let giving = s.places.planner.giving.as_mut();
                    if let Some(giving) = giving.filter(|g| g.task == task) {
                        giving.brings = brings;
                        cx.notify();
                    }
                });
            })
            .detach();
        }
        let open = self.places.planner.editor.as_ref();
        if open.is_none_or(|e| e.task.id != task) {
            if !self.in_sight(Panel::Tasks) {
                self.show_panel(Some(Panel::Tasks), cx);
            }
            self.unfold(task, false, window, cx);
        }
        cx.notify();
    }

    pub(in crate::shell) fn leave_out(
        &mut self,
        part: p::Along,
        out: bool,
        cx: &mut Context<Self>,
    ) {
        if let Some(giving) = &mut self.places.planner.giving {
            giving.without.retain(|p| *p != part);
            if out {
                giving.without.push(part);
            }
        }
        cx.notify();
    }

    pub(in crate::shell) fn give_offered(&mut self, cx: &mut Context<Self>) {
        let Some(giving) = self.places.planner.giving.take() else {
            return;
        };
        let (id, mut without) = (giving.task, giving.without);
        // What could not be shown does not go along.
        if self.steps_before(id).is_empty() && !without.contains(&p::Along::Before) {
            without.push(p::Along::Before);
        }
        self.give_parts(id, giving.doer, without, cx);
    }

    /// The steps of its plan that came before it, by their names.
    fn steps_before(&self, task: ResourceId) -> Vec<String> {
        let after = self.work.item(task).map(|i| i.after.as_slice());
        let after = after.unwrap_or_default().iter();
        after
            .filter_map(|id| Some(self.work.item(*id)?.title.to_string()))
            .collect()
    }

    pub(super) fn giving_card(&self, e: &Editor, cx: &Context<Self>) -> Option<AnyElement> {
        let giving = self.places.planner.giving.as_ref();
        let giving = giving.filter(|g| g.task == e.task.id)?;
        let p::Doer::Coding { folder, .. } = &giving.doer else {
            return None;
        };
        let look = cx.look();
        let who = self.doer(&giving.doer, e.task.id).name();
        let place = super::who::folder_name(folder);
        let row = |part: Option<p::Along>, sign: Sign, name: SharedString, more: SharedString| {
            let out = part.is_some_and(|part| giving.without.contains(&part));
            let ink = if out {
                look.ink.tertiary
            } else {
                look.ink.primary
            };
            let key = SharedString::from(format!("gives-{part:?}"));
            div()
                .flex()
                .items_center()
                .gap(space::s8())
                .min_h(size::control_m())
                .child(Glyph::new(sign).size(size::icon_m()).color(if out {
                    look.ink.tertiary
                } else {
                    look.ink.secondary
                }))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .step(text::body())
                                .text_color(ink)
                                .when(out, |el| el.line_through())
                                .line_clamp(2)
                                .child(name),
                        )
                        .when(!more.is_empty() && !out, |el| {
                            el.child(
                                div()
                                    .step(text::small())
                                    .text_color(look.ink.tertiary)
                                    .line_clamp(2)
                                    .child(more),
                            )
                        }),
                )
                .children(part.map(|part| {
                    let press = act(cx, move |s, _, cx| s.leave_out(part, !out, cx));
                    match out {
                        true => Button::new(key, "Put back").kind(ButtonKind::Bare),
                        false => Button::icon(key, Sign::Close, "Leave it out"),
                    }
                    .kind(ButtonKind::Bare)
                    .size(ButtonSize::Small)
                    .on_press(press)
                }))
        };
        let mut rows = vec![row(
            None,
            Sign::Task,
            e.title.read(cx).value(),
            SharedString::default(),
        )];
        let notes = e.text.read(cx).value().to_string();
        let notes = notes.trim();
        if !notes.is_empty() {
            let more = match notes.len() > NOTES {
                true => "The first part of your notes",
                false => "Your notes",
            };
            let line = notes.lines().find(|l| !l.trim().is_empty());
            let line = line.unwrap_or_default().to_owned();
            rows.push(row(
                Some(p::Along::Notes),
                Sign::Note,
                line.into(),
                more.into(),
            ));
        }
        let steps = e.task.plan.steps.iter().filter(|s| !s.completed);
        let steps: Vec<_> = steps.map(|s| s.title.as_str()).collect();
        if !steps.is_empty() {
            let more = match steps.len() {
                1 => "One open step".into(),
                n => format!("{n} open steps"),
            };
            let named = steps.join(" · ");
            rows.push(row(
                Some(p::Along::Steps),
                Sign::Tick,
                named.into(),
                more.into(),
            ));
        }
        for card in &e.task.context.cards {
            let (title, site, _) = self.page_words(*card);
            // Whoever reads that a page goes along would think of all of it.
            let more = match site.is_empty() {
                true => SharedString::default(),
                false => format!("What anyone can read there, on {site}").into(),
            };
            let sign = self.sign_of(*card);
            rows.push(row(Some(p::Along::Card(*card)), sign, title, more));
        }
        let source = e.task.context.source.as_ref();
        if let Some(from) = source.filter(|p| !p.quote.is_empty()) {
            let more = format!("Noted from {}", handed::site(&from.url));
            let quote = from.quote.to_string();
            rows.push(row(
                Some(p::Along::Source),
                Sign::Page,
                quote.into(),
                more.into(),
            ));
        }
        let after = self.steps_before(e.task.id);
        if !after.is_empty() {
            rows.push(row(
                Some(p::Along::Before),
                Sign::Tick,
                after.join(" · ").into(),
                "What came out of the steps before it".into(),
            ));
        }
        let brings = giving.brings.then(|| {
            div()
                .step(text::label())
                .text_color(look.ink.secondary)
                .child(format!(
                    "This project brings a setup of its own for {who}. Its servers and hooks stay \
                     off."
                ))
        });
        let go = Button::new("gives-start", "Start")
            .kind(ButtonKind::Main)
            .size(ButtonSize::Small)
            .on_press(act(cx, |s, _, cx| s.give_offered(cx)));
        let not = Button::new("gives-not", "Not now")
            .kind(ButtonKind::Bare)
            .size(ButtonSize::Small)
            .on_press(act(cx, |s, _, cx| {
                s.places.planner.giving = None;
                cx.notify();
            }));
        Some(
            div()
                .flex()
                .flex_col()
                .gap(space::s8())
                .p(space::s16())
                .my(space::s4())
                .rounded(radius::card())
                .bg(look.tone.raised)
                .shadow(look.shadow(Depth::Card))
                .child(
                    div()
                        .step(text::title())
                        .text_color(look.ink.primary)
                        .child(format!("{who} gets this and works in {place}")),
                )
                .children(rows)
                .children(brings)
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(space::s8())
                        .pt(space::s4())
                        .child(go)
                        .child(not),
                )
                .lit(radius::card(), look.edge(Relief::Raised, Reach::Panel))
                .into_any_element(),
        )
    }
}
