//! What a connected program asks about its work, in the form every agent asks
//! in. The person answers here, and the program collects it.

use zephium_core::product::ResourceId;
use zephium_host::cards::outside::{PersonalAnswer, TaskQuestion};
use zephium_ui::parts::answer::Scale;
use zephium_ui::parts::inline::{self, InputEvent, InputState};
use zephium_ui::parts::session::{Answered, Asked};
use zephium_ui::parts::{Button, ButtonKind, ButtonSize};
use zephium_ui::tokens::{radius, size, space, text, ActiveLook as _};

use super::asks::{Pick, Question};
use super::*;
use gpui::AppContext as _;

/// The questions that wait, and the words that are written for one.
#[derive(Default)]
pub(in crate::shell) struct Programs {
    pub(in crate::shell) asked: Vec<TaskQuestion>,
    /// The question it is for, its words and what listens to them.
    own: Option<(ResourceId, Entity<InputState>, gpui::Subscription)>,
    sending: Option<(ResourceId, Task<()>)>,
}

impl Shell {
    /// What is asked about this task, or by this run.
    pub(in crate::shell) fn asked_by_program(&self, id: ResourceId) -> Option<&TaskQuestion> {
        let run = self.work.item(id).and_then(|item| item.run);
        let mut asked = self.working.programs.asked.iter();
        asked.find(|q| q.run == id || run == Some(q.run))
    }

    pub(in crate::shell) fn program_name(&self, client: ResourceId) -> SharedString {
        let known = self.programs().find(|(id, _)| *id == client);
        known.map_or_else(|| "The program".into(), |(_, name)| name)
    }

    pub(in crate::shell) fn set_program_questions(&mut self, asked: Vec<TaskQuestion>) {
        let programs = &mut self.working.programs;
        let open = |id: &ResourceId| asked.iter().any(|q| q.id == *id && !q.answered);
        if programs.own.as_ref().is_some_and(|(id, ..)| !open(id)) {
            programs.own = None;
        }
        programs.asked = asked;
    }

    /// The question and what it can be answered with.
    pub(in crate::shell) fn program_card(
        &self,
        id: ResourceId,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        let asked = self.asked_by_program(id).filter(|q| !q.answered)?;
        let (run, question) = (asked.run, asked.id);
        let shown = Question::from(asked);
        let sends = self.working.programs.sending.is_some();
        let choices = shown.choices.iter().enumerate();
        let answers = choices.map(|(n, (name, note))| Answered {
            name: name.clone(),
            note: note.clone(),
            // None is better than another, as far as anybody here knows.
            main: false,
            key: None,
            press: (!sends).then(|| {
                let press = self.on_shell(cx, move |s, _, cx| {
                    s.answer_program(run, question, Pick::Choice(n), cx)
                });
                std::rc::Rc::new(press) as zephium_ui::parts::Handler
            }),
        });
        let card = Asked {
            title: shown.words.clone(),
            exact: SharedString::default(),
            more: 0,
            change: false,
            place: SharedString::default(),
            facts: SharedString::default(),
            who: SharedString::default(),
            claims: SharedString::default(),
            listed: false,
            tall: None,
            answers: answers.collect(),
            own: Some(self.own_words(run, question, sends, cx)),
            scale: Scale(1.),
        };
        Some(card.into_any_element())
    }

    fn own_words(
        &self,
        run: ResourceId,
        question: ResourceId,
        sends: bool,
        cx: &Context<Self>,
    ) -> AnyElement {
        let look = cx.look();
        let own = self.working.programs.own.as_ref();
        let Some((_, input, _)) = own.filter(|(id, ..)| *id == question) else {
            let write = self.on_shell(cx, move |s, w, cx| s.write_answer(run, question, w, cx));
            return div()
                .flex()
                .child(
                    Button::new("own-answer", "Answer in your own words")
                        .kind(ButtonKind::Bare)
                        .size(ButtonSize::Small)
                        .disabled(sends)
                        .on_press(write),
                )
                .ml(-space::s6())
                .into_any_element();
        };
        let typed = !input.read(cx).value().trim().is_empty();
        let send = self.on_shell(cx, move |s, _, cx| s.send_written(run, question, cx));
        div()
            .flex()
            .items_center()
            .gap(space::s8())
            .child(
                div()
                    .flex()
                    .items_center()
                    .flex_1()
                    .min_w_0()
                    .h(size::control_m())
                    .px(space::s12())
                    .rounded(radius::row())
                    .bg(look.fill.quiet)
                    .child(inline::words(input, "Your answer", text::body())),
            )
            .child(
                Button::new("own-send", "Send")
                    .kind(ButtonKind::Main)
                    .size(ButtonSize::Small)
                    .disabled(!typed || sends)
                    .on_press(send),
            )
            .into_any_element()
    }

    fn write_answer(
        &mut self,
        run: ResourceId,
        question: ResourceId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let input = cx.new(|cx| {
            let input = InputState::new(window, cx).placeholder("Your answer");
            input.focus(window, cx);
            input
        });
        let hears = cx.subscribe_in(&input, window, move |s, _, e: &InputEvent, _, cx| match e {
            InputEvent::PressEnter { .. } => s.send_written(run, question, cx),
            _ => cx.notify(),
        });
        self.working.programs.own = Some((question, input, hears));
        cx.notify();
    }

    fn send_written(&mut self, run: ResourceId, question: ResourceId, cx: &mut Context<Self>) {
        let own = self.working.programs.own.as_ref();
        let Some((_, input, _)) = own.filter(|(id, ..)| *id == question) else {
            return;
        };
        let words = input.read(cx).value().trim().to_owned();
        if !words.is_empty() {
            self.answer_program(run, question, Pick::Words(words), cx);
        }
    }

    /// Only for the question that was in sight: another one that came in its
    /// place is not answered with it.
    pub(in crate::shell) fn answer_program(
        &mut self,
        run: ResourceId,
        question: ResourceId,
        pick: Pick,
        cx: &mut Context<Self>,
    ) {
        let Some(outside) = self.connected.outside.clone() else {
            return;
        };
        if self.working.programs.sending.is_some() {
            return;
        }
        let scope = self.store.scope().0;
        let answer = PersonalAnswer::from(pick);
        let sent = cx.spawn(async move |this, cx| {
            let done = outside.answer(scope, run, question, answer).await;
            let _ = this.update(cx, |s, cx| {
                let programs = &mut s.working.programs;
                programs.sending = None;
                match done {
                    Ok(()) => {
                        programs.own = None;
                        let mut asked = programs.asked.iter_mut();
                        if let Some(q) = asked.find(|q| q.id == question) {
                            q.answered = true;
                        }
                    }
                    Err(why) => s.notice(why.message(), cx),
                }
                cx.notify();
            });
        });
        self.working.programs.sending = Some((question, sent));
        cx.notify();
    }
}
