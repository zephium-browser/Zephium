//! What a connected program asks about its work, in the form every agent asks
//! in. The person answers here, and the program collects it.

use zephium_core::product::ResourceId;
use zephium_host::cards::outside::{PersonalAnswer, TaskQuestion};
use zephium_ui::parts::inline::{self, InputEvent, InputState};
use zephium_ui::parts::{Button, ButtonKind, ButtonSize, Reply};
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

/// An answer longer than this has a line to itself.
const SHORT: usize = 30;

/// A question as it stands wherever it is asked.
pub(in crate::shell) struct Asks {
    pub words: SharedString,
    pub answers: Vec<AnyElement>,
    /// The line to answer in, once it is wanted.
    pub own: Option<AnyElement>,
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

    pub(in crate::shell) fn set_program_questions(
        &mut self,
        asked: Vec<TaskQuestion>,
        cx: &mut Context<Self>,
    ) {
        let programs = &mut self.working.programs;
        let open = |id: &ResourceId| asked.iter().any(|q| q.id == *id && !q.answered);
        if programs.own.as_ref().is_some_and(|(id, ..)| !open(id)) {
            programs.own = None;
        }
        programs.asked = asked;
        self.tell_visits(cx);
    }

    /// The words of an answer are being written now.
    pub(in crate::shell) fn writes_answer(&self, question: ResourceId) -> bool {
        let own = self.working.programs.own.as_ref();
        own.is_some_and(|(id, ..)| *id == question)
    }

    /// The question and what it can be answered with. It has no ground of its
    /// own: it stands in a row, or in the task it is about.
    pub(in crate::shell) fn program_asks(
        &self,
        id: ResourceId,
        cx: &Context<Self>,
    ) -> Option<Asks> {
        let asked = self.asked_by_program(id).filter(|q| !q.answered)?;
        let (run, question) = (asked.run, asked.id);
        let shown = Question::from(asked);
        let sends = self.working.programs.sending.is_some();
        let long = |(name, _): &(SharedString, SharedString)| name.chars().count() > SHORT;
        let long = shown.choices.iter().any(long);
        let choices = shown.choices.iter().enumerate();
        let mut answers: Vec<_> = choices
            .map(|(n, (name, _))| {
                let press = self.on_shell(cx, move |s, _, cx| {
                    s.answer_program(run, question, Pick::Choice(n), cx)
                });
                let id = SharedString::from(format!("answer-{question}-{n}"));
                if long {
                    let reply = Reply::new(id, name.clone()).disabled(sends);
                    return reply.on_press(press).into_any_element();
                }
                Button::new(id, name.clone())
                    .size(ButtonSize::Small)
                    .disabled(sends)
                    .on_press(press)
                    .into_any_element()
            })
            .collect();
        let own = self.own_words(run, question, sends, cx);
        if own.is_none() {
            let write = self.on_shell(cx, move |s, w, cx| s.write_answer(run, question, w, cx));
            let id = SharedString::from(format!("answer-{question}-own"));
            // One answer among the others, so it stands as they do.
            let name = "Something else";
            answers.push(if long {
                let reply = Reply::new(id, name).disabled(sends);
                reply.on_press(write).into_any_element()
            } else {
                Button::new(id, name)
                    .size(ButtonSize::Small)
                    .disabled(sends)
                    .on_press(write)
                    .into_any_element()
            });
        }
        Some(Asks {
            words: shown.words,
            answers,
            own,
        })
    }

    fn own_words(
        &self,
        run: ResourceId,
        question: ResourceId,
        sends: bool,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        let look = cx.look();
        let own = self.working.programs.own.as_ref();
        let (_, input, _) = own.filter(|(id, ..)| *id == question)?;
        let typed = !input.read(cx).value().trim().is_empty();
        let send = self.on_shell(cx, move |s, _, cx| s.send_written(run, question, cx));
        let own = div()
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
            );
        Some(own.into_any_element())
    }

    pub(in crate::shell) fn write_answer(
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
                    Err(why) => {
                        if let Some(card) = s.working.card_of(run) {
                            s.visit_answered(card, false, cx);
                        }
                        s.notice(why.message(), cx);
                    }
                }
                s.tell_visits(cx);
                cx.notify();
            });
        });
        self.working.programs.sending = Some((question, sent));
        cx.notify();
    }
}
