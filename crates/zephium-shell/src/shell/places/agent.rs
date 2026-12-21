//! A workspace draft owns its attachments. Page conversations keep their own margin.
use super::*;
use crate::{model::CardKind, pages::runs::Selection, shell::side::agent_state};
use gpui::{Anchor, StatefulInteractiveElement as _};
use zephium_ui::{
    material::{Edge, Lit, Reach, Relief},
    parts::{
        field::controls,
        inline::{self, InputEvent, TextareaState},
        Avatar, Body, Button, ButtonKind, ButtonSize, Face, ListRow, Menu, MenuButton, RunMark,
        Typed as _,
    },
    sign::Glyph,
    tokens::{line, text},
};

pub(super) struct Draft {
    input: Entity<TextareaState>,
    _subscription: gpui::Subscription,
    attached: Vec<Selection>,
    submitted: Option<u64>,
}

impl Shell {
    pub(in crate::shell) fn agent_input(&self) -> Option<Entity<TextareaState>> {
        let places = &self.places;
        (places.open == Some(Panel::Agent) && places.scope == Some(self.store.scope().0))
            .then(|| places.conversation.as_ref().map(|d| d.input.clone()))
            .flatten()
    }

    fn send_workspace(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(input) = self.agent_input() else {
            return;
        };
        let words = input.read(cx).value().trim().to_owned();
        if words.is_empty() || self.store.link.private {
            return;
        }
        if self.connected.agent.live
            || self.connected.agent.start.is_some()
            || self.connected.workflow.busy()
        {
            return self.notice("Finish the current run first", cx);
        }
        let Some(draft) = &self.places.conversation else {
            return;
        };
        if draft
            .attached
            .iter()
            .any(|a| self.store.state.canvas.bindings.cards.get(&a.card) != Some(&a.changed))
        {
            return self.notice("An attachment changed. Remove it and attach it again.", cx);
        }
        self.begin_agent(words, None, draft.attached.clone(), w, cx);
        if self.connected.agent.start.is_some() {
            if let Some(draft) = &mut self.places.conversation {
                draft.submitted = Some(self.question_serial);
            }
            self.places.scroll.scroll_to_bottom();
            self.focus_line(w, cx);
        }
    }

    /// Keep a refused request editable. A delayed acceptance cannot clear newer words.
    pub(in crate::shell) fn workspace_accepted(
        &mut self,
        serial: u64,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.places.scope == Some(self.store.scope().0)
            && let Some(draft) = &mut self.places.conversation
            && draft.submitted == Some(serial)
            && draft.input.read(cx).value().trim() == self.connected.agent.words
        {
            draft.submitted = None;
            draft.attached.clear();
            draft
                .input
                .update(cx, |input, cx| input.set_value("", w, cx));
            cx.notify();
        }
    }

    fn attach_to_draft(
        &mut self,
        id: crate::model::CardId,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.places.scope == Some(self.store.scope().0)
            && let Some(draft) = &mut self.places.conversation
        {
            draft.submitted = None;
            Self::toggle_attachment(id, &mut draft.attached, &self.store.state.canvas);
            self.focus_line(w, cx);
            cx.notify();
        }
    }

    fn workspace_composer(
        &mut self,
        busy: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let draft = self.places.conversation.get_or_insert_with(|| {
            let input = cx.new(|cx| {
                TextareaState::new(w, cx)
                    .auto_grow(1, 6)
                    .submit_on_enter(true)
                    .placeholder("Ask Zephium")
            });
            let sub = cx.subscribe_in(&input, w, |s, editor, event: &InputEvent, w, cx| {
                if s.agent_input().as_ref() != Some(editor) {
                    return;
                }
                match event {
                    InputEvent::PressEnter { .. } => s.send_workspace(w, cx),
                    InputEvent::Change => {
                        if let Some(draft) = &mut s.places.conversation {
                            draft.submitted = None;
                        }
                        cx.notify();
                    }
                    InputEvent::Focus | InputEvent::Blur => cx.notify(),
                }
            });
            Draft {
                input,
                _subscription: sub,
                attached: Vec::new(),
                submitted: None,
            }
        });
        let input = draft.input.clone();
        let attached = self
            .places
            .conversation
            .as_ref()
            .map_or(&[][..], |draft| draft.attached.as_slice());
        let summary = attached.first().map(|a| {
            let title = self
                .store
                .state
                .canvas
                .row(a.card)
                .and_then(|c| {
                    if matches!(c.kind, CardKind::Answer(_)) {
                        Some("Follow-up to answer")
                    } else {
                        (!c.title.is_empty()).then_some(c.title.as_str())
                    }
                })
                .unwrap_or("Attached item");
            if attached.len() == 1 {
                title.to_owned()
            } else {
                format!("{} items attached", attached.len())
            }
        });
        let items = self.attachment_items(attached, Self::attach_to_draft, cx);
        let model = self
            .opens(
                "workspace-model",
                |open, key| {
                    MenuButton::new("model", "Model")
                        .kind(ButtonKind::Bare)
                        .open(open)
                        .on_press(move |w, cx| key(w, cx))
                },
                Body::Menu(self.field_models(cx)),
            )
            .anchor(Anchor::BottomLeft);
        let dictate = Button::icon("workspace-dictate", Sign::Speak, "Dictate")
            .on(self.island.voice.is_some())
            .on_press(act(cx, |s, w, cx| {
                s.focus_line(w, cx);
                s.toggle_voice(w, cx);
            }));
        let mut right = Vec::new();
        if !items.is_empty() {
            let has = summary.is_some();
            let add = self
                .opens(
                    "workspace-add",
                    move |open, key| {
                        Button::icon("attach", Sign::Add, "Attach from workspace")
                            .on(open || has)
                            .on_press(move |w, cx| key(w, cx))
                    },
                    Body::Menu(
                        Menu::new("agent-attachments", size::menu_choices())
                            .titled("Attach from this workspace", items),
                    ),
                )
                .anchor(Anchor::BottomRight);
            right.push(add.into_any_element());
        }
        let ready = !busy && !input.read(cx).value().trim().is_empty();
        right.push(
            Button::icon("ask-workspace", Sign::Send, "Send to Zephium")
                .size(ButtonSize::Large)
                .kind(if ready {
                    ButtonKind::Main
                } else {
                    ButtonKind::Usual
                })
                .disabled(!ready)
                .on_press(act(cx, |s, w, cx| s.send_workspace(w, cx)))
                .into_any_element(),
        );
        let look = cx.look();
        let edge = if input.focus_handle(cx).is_focused(w) {
            Edge::closed(look.focus, line::edge())
        } else {
            look.edge(Relief::Level, Reach::Panel)
        };
        div()
            .flex()
            .flex_none()
            .flex_col()
            .gap(space::s8())
            .px(space::s12())
            .pt(space::s16())
            .bg(look.tone.raised)
            .lit(radius::card(), edge)
            .children(summary.map(|summary| {
                div()
                    .flex()
                    .items_center()
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .truncate()
                            .step(text::small())
                            .text_color(look.ink.secondary)
                            .child(summary),
                    )
                    .child(
                        Button::icon("clear-context", Sign::Close, "Remove attachments").on_press(
                            act(cx, |s, w, cx| {
                                if let Some(draft) = &mut s.places.conversation {
                                    draft.submitted = None;
                                    draft.attached.clear();
                                }
                                s.focus_line(w, cx);
                                cx.notify();
                            }),
                        ),
                    )
            }))
            .child(inline::composer(&input, "Ask Zephium"))
            .child(
                controls(
                    vec![model.into_any_element(), dictate.into_any_element()],
                    right,
                )
                .h(size::control_l()),
            )
            .into_any_element()
    }

    pub(super) fn render_agent_panel(
        &mut self,
        wide: gpui::Pixels,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if self.places.scope != Some(self.store.scope().0) {
            return div().into_any_element();
        }
        let busy = self.connected.agent.start.is_some()
            || self.connected.agent.live
            || self.connected.workflow.busy();
        let composer = self.workspace_composer(busy, w, cx);
        let look = cx.look();
        let mut feed = div()
            .id("workspace-conversation")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.places.scroll)
            .flex()
            .flex_col()
            .gap(space::s24());
        let recent: Vec<_> = self
            .workspace_agents()
            .into_iter()
            .filter(|(id, _)| {
                let origin = self.run_cards().get(id).map(|card| card.origin);
                !matches!(origin, Some(crate::model::Origin::Card(page))
                    if self.store.state.canvas.bindings.pages.contains(&page))
            })
            .take(6)
            .collect();
        let submitted = self
            .places
            .conversation
            .as_ref()
            .and_then(|draft| draft.submitted);
        let pending = self
            .running
            .as_ref()
            .filter(|run| Some(run.view.id) == submitted);
        if recent.is_empty() && pending.is_none() {
            let mut cards = self.attachment_cards().take(3).peekable();
            let mut choices = div().flex().flex_none().flex_col().gap(space::s4());
            let heading = if cards.peek().is_some() {
                for (i, card) in cards.enumerate() {
                    let row = self.card_row(card);
                    let id = card.id;
                    let chosen = self
                        .places
                        .conversation
                        .as_ref()
                        .is_some_and(|d| d.attached.iter().any(|a| a.card == id));
                    choices = choices.child(
                        ListRow::new(("workspace-source", i), row.name)
                            .lead(row.lead.draw(look.ink.primary, &look))
                            .end(Glyph::new(if chosen { Sign::Tick } else { Sign::Add }))
                            .chosen(chosen)
                            .on_press(act(cx, move |s, w, cx| s.attach_to_draft(id, w, cx))),
                    );
                }
                "Attach from this workspace"
            } else {
                let drafting = self
                    .agent_input()
                    .is_some_and(|input| !input.read(cx).value().is_empty());
                for (i, (sign, prompt)) in [
                    (Sign::Search, "Compare two options"),
                    (Sign::Note, "Draft a project plan"),
                    (Sign::Today, "Plan my day"),
                ]
                .into_iter()
                .enumerate()
                {
                    choices = choices.child(
                        ListRow::new(("workspace-starter", i), prompt)
                            .disabled(drafting)
                            .lead(Glyph::new(sign))
                            .on_press(act(cx, move |s, w, cx| {
                                if s.agent_input()
                                    .is_some_and(|input| input.read(cx).value().is_empty())
                                {
                                    s.write_in_place(&format!("{prompt} "), w, cx);
                                } else {
                                    s.focus_line(w, cx);
                                }
                            })),
                    );
                }
                "Start a draft"
            };
            feed = feed.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(space::s8())
                    .child(div().step(text::navigation()).child(heading))
                    .child(choices),
            );
        } else if !recent.is_empty() {
            feed = feed.child(div().step(text::navigation()).child("Recent work"));
        }
        let last = recent.first().and_then(|(_, r)| r.answer);
        for (card, row) in recent.into_iter().rev() {
            let turn = self.turn_body(&row, last, None, wide, cx);
            let follow = row
                .answer
                .filter(|_| !row.live && row.document.is_some())
                .map(|answer| {
                    Button::new("follow-answer", "Follow up")
                        .size(ButtonSize::Small)
                        .on_press(act(cx, move |s, w, cx| {
                            if let Some(draft) = &mut s.places.conversation {
                                draft.submitted = None;
                                draft.attached.retain(|a| {
                                    !s.store.state.canvas.run_cards.contains_key(&a.card)
                                });
                                Self::toggle_attachment(
                                    answer,
                                    &mut draft.attached,
                                    &s.store.state.canvas,
                                );
                            }
                            s.focus_line(w, cx);
                            cx.notify();
                        }))
                });
            feed = feed.child(
                div()
                    .id(SharedString::from(format!("workspace-turn-{card}")))
                    .flex_none()
                    .flex()
                    .flex_col()
                    .gap(space::s8())
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(space::s8())
                            .step(text::small())
                            .text_color(look.ink.secondary)
                            .child(RunMark::new(agent_state(&row)))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .child(row.status.clone()),
                            ),
                    )
                    .child(turn)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(space::s8())
                            .children(follow)
                            .child(
                                Button::new("run-on-canvas", "Show on canvas")
                                    .sign(Sign::Canvas)
                                    .kind(ButtonKind::Bare)
                                    .size(ButtonSize::Small)
                                    .on_press(act(cx, move |s, w, cx| s.visit_run(card, w, cx))),
                            ),
                    ),
            );
        }
        // The canvas island yields its room to the panel. Keep a refused
        // start visible here even though no session card was created.
        if let Some(run) = pending {
            use crate::shell::answer::Now;
            match &run.view.now {
                Now::Starting => feed = feed.child(div().step(text::body()).child("Starting…")),
                Now::Failed { what, .. } => {
                    feed = feed.child(div().step(text::body()).child(what.clone()));
                }
                Now::NotSetUp => {
                    feed = feed.child(
                        Button::new("workspace-setup", "Open agent settings")
                            .sign(Sign::Settings)
                            .on_press(act(cx, |s, _, cx| {
                                s.show_settings(SettingsGroup::Agent, cx)
                            })),
                    );
                }
                _ => {}
            }
        }
        let scroll = self.places.scroll.clone();
        let at_end = scroll.max_offset().y + scroll.offset().y <= space::s2();
        if at_end {
            scroll.scroll_to_bottom();
        }
        self.place_frame("agent-panel", cx)
            .px(space::s24())
            .pb(space::s16())
            .gap(space::s12())
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(space::s12())
                    .py(space::s12())
                    .child(
                        Avatar::new("Zephium")
                            .face(Face::Agent)
                            .size(size::table_row()),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(div().step(text::heading()).child("Zephium"))
                            .child(
                                div()
                                    .truncate()
                                    .step(text::body())
                                    .text_color(look.ink.secondary)
                                    .child(self.workspace_name()),
                            ),
                    ),
            )
            .child(feed)
            .children((!at_end).then(|| {
                Button::new("workspace-end", "Jump to latest")
                    .size(ButtonSize::Small)
                    .on_press(act(cx, move |_, _, cx| {
                        scroll.scroll_to_bottom();
                        cx.notify();
                    }))
            }))
            .child(composer)
            .into_any_element()
    }
}

#[test]
fn late_acceptance_preserves_the_next_draft_and_scope_changes_discard_it() -> anyhow::Result<()> {
    crate::shell::bench::run(|b| {
        b.update(|s, w, cx| {
            s.show_panel(Some(Panel::Agent), cx);
            s.workspace_composer(false, w, cx);
            s.write_in_place("First question", w, cx);
        })?;
        b.update(|s, w, cx| {
            s.connected.agent.words = "First question".into();
            s.places.conversation.as_mut().unwrap().submitted = Some(1);
            s.write_in_place("Next question", w, cx);
        })?;
        b.update(|s, w, cx| {
            s.workspace_accepted(1, w, cx);
            assert_eq!(
                s.agent_input().unwrap().read(cx).value().as_ref(),
                "Next question"
            );
            let mut elsewhere = s.store.scope().0;
            elsewhere.workspace = Some(WorkspaceId::generate());
            s.places.move_to(None, elsewhere, cx);
            s.show_panel(Some(Panel::Agent), cx);
            s.workspace_composer(false, w, cx);
            assert!(s.agent_input().unwrap().read(cx).value().is_empty());
        })
    })
}
