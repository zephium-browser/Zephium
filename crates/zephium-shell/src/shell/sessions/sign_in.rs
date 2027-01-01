//! Signing in to a coding agent with its own program, and going on with what
//! it was asked. It begins with a press of the person and with nothing else.

use super::*;
use futures_util::future::Either;
use protocol::{ItemBody, Launch, TurnOutcome};

/// For so long nothing but the page is spoken of.
const ALONE: Duration = Duration::from_secs(20);

/// Where a person is with that.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::shell) enum SignsIn {
    #[default]
    No,
    /// They are at it, in the page that came up.
    Now,
    /// The same for a while now, and perhaps no page came up. This does it in
    /// a terminal.
    Long(Option<&'static str>),
    /// It came to no end there.
    Failed(Option<&'static str>),
}

/// Where the turn begins that came to nothing, and what was said there.
/// Neither where it could not even begin.
fn unanswered(work: &Work) -> (Option<usize>, Option<String>) {
    let failed = matches!(work.ended, Some(TurnOutcome::Failed(_)));
    let turn = work.items.last().filter(|_| failed).map(|i| &i.turn);
    let at = turn.and_then(|turn| work.items.iter().position(|i| i.turn == *turn));
    let said = at.and_then(|at| {
        work.items[at..].iter().find_map(|i| match &i.body {
            ItemBody::User { text, .. } => Some(text.trim().to_owned()),
            _ => None,
        })
    });
    (at, said)
}

impl Shell {
    fn signs(&mut self, card: CardId, now: SignsIn, cx: &mut Context<Self>) {
        self.session_layer
            .update(cx, |l, cx| l.change(card, |w| w.signs = now, cx));
        cx.notify();
    }

    /// Has the program of this one sign them in. What it was asked goes on
    /// by itself after that.
    pub(super) fn sign_in_to(&mut self, card: CardId, cx: &mut Context<Self>) {
        let (Some(outside), Some(live)) =
            (self.connected.outside.clone(), self.working.live.get(&card))
        else {
            return;
        };
        let who = live.provider.clone();
        // One at a time. That of another one ends here.
        if let Some((other, _)) = self.working.signing.take() {
            self.signs(other, SignsIn::No, cx);
        }
        self.signs(card, SignsIn::Now, cx);
        let (page, named) = tokio::sync::oneshot::channel();
        let mut opens = cx.spawn({
            let who = who.clone();
            async move |this, cx| {
                let library = &outside.discovery;
                let signed = library.sign_in(who, page);
                let opened = async {
                    // Some open it themselves. It is the person's own page.
                    if let Ok(url) = named.await {
                        let field = crate::model::Origin::Field;
                        let _ = this.update(cx, |s: &mut Shell, _| s.open_page(url, field));
                    }
                };
                tokio::join!(signed, opened).0.is_ok()
            }
        });
        let ends = cx.spawn(async move |this, cx| {
            let alone = cx.background_executor().timer(ALONE);
            let done = match futures_util::future::select(&mut opens, alone).await {
                Either::Left((done, _)) => done,
                Either::Right(_) => {
                    let _ = this.update(cx, |s, cx| s.signs_long(card, &who, cx));
                    opens.await
                }
            };
            let _ = this.update(cx, |s, cx| s.signed_in(card, &who, done, cx));
        });
        self.working.signing = Some((card, ends));
    }

    /// It takes long, so what else there is stands beside it. It is waited
    /// for all the same.
    fn signs_long(&mut self, card: CardId, who: &protocol::Provider, cx: &mut Context<Self>) {
        let command = protocol::sign_in_command(who);
        self.signs(card, SignsIn::Long(command), cx);
    }

    /// They do not want to, or not now.
    pub(super) fn sign_in_no_more(&mut self, card: CardId, cx: &mut Context<Self>) {
        self.working.signing.take_if(|(of, _)| *of == card);
        self.signs(card, SignsIn::No, cx);
    }

    pub(in crate::shell) fn signed_in(
        &mut self,
        card: CardId,
        who: &protocol::Provider,
        done: bool,
        cx: &mut Context<Self>,
    ) {
        self.working.signing = None;
        if !done {
            let command = protocol::sign_in_command(who);
            return self.signs(card, SignsIn::Failed(command), cx);
        }
        // Its word for it is not enough: whether it is so shows when it works.
        self.working.signed.push(who.clone());
        self.working.able.retain(|(of, _)| of != who);
        self.ask_able(who, cx);
        if !self.say_again(card, cx) {
            self.signs(card, SignsIn::No, cx);
        }
    }

    /// Says once more what nothing came of. False where that is not known.
    pub(super) fn say_again(&mut self, card: CardId, cx: &mut Context<Self>) -> bool {
        let layer = self.session_layer.read(cx);
        let (Some(work), Some(live)) = (layer.work(card), self.working.live.get(&card)) else {
            return false;
        };
        let (at, said) = unanswered(work);
        let said = said.map(|words| (words, vec![]));
        let Some((words, given)) = live.asked.clone().or(said) else {
            return false;
        };
        match (at, &live.home) {
            (Some(at), _) => self.go_on_anew((card, at), words, given, cx),
            (None, Some(folder)) if live.native.is_none() => {
                let (asks, _) = live.comes_back();
                let start = Starting {
                    place: Some(live.place),
                    provider: live.provider.clone(),
                    folder: folder.clone(),
                    launch: Launch::New { prompt: None },
                    model: None,
                    effort: None,
                    mode: asks.clone(),
                    begins: asks,
                    words,
                    given,
                    instead: Some((live.key, work.items.clone())),
                    over: None,
                };
                self.launch_session(start, cx);
            }
            (None, _) => self.go_on(card, words, given, cx),
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::{Failure, Provider, SessionEvent, State};

    fn user(turn: &str, seq: u64, text: &str) -> SessionEvent {
        SessionEvent::Item(protocol::Item {
            id: protocol::ItemId(seq.to_string()),
            turn: protocol::TurnId(turn.into()),
            seq,
            rev: 0,
            status: protocol::ItemStatus::Done,
            body: ItemBody::User {
                text: text.into(),
                attachments: vec![],
                handoff: None,
            },
            parent: None,
        })
    }

    #[test]
    fn only_the_turn_that_came_to_nothing_is_said_again() {
        let mut work = Work::new(CardId::from(1), &Provider::Claude, "Rain", "rain");
        work.take(&user("1", 1, "Make it rain"));
        let ended = |turn: &str, outcome| SessionEvent::TurnEnded {
            turn: protocol::TurnId(turn.into()),
            outcome,
        };
        work.take(&ended("1", TurnOutcome::Completed));
        // The next one could not even begin, so nothing of the talk goes.
        work.take(&SessionEvent::State(State::Failed(Failure::SignedOut)));
        assert_eq!(unanswered(&work), (None, None));
        work.take(&user("2", 2, " More of it "));
        work.take(&ended("2", TurnOutcome::Failed(Failure::SignedOut)));
        assert_eq!(unanswered(&work), (Some(1), Some("More of it".into())));
    }

    /// Nothing in here starts a program.
    #[test]
    fn a_sign_in_that_came_to_no_end_says_what_else_there_is() -> anyhow::Result<()> {
        crate::shell::bench::run(|b| {
            let card = CardId::from(1);
            let who = Provider::Claude;
            b.update(|s, _, cx| {
                let mut work = Work::new(card, &who, "Rain", "rain");
                s.working
                    .has_told(who.clone(), Default::default(), "opus-5-5");
                s.working.will_be(&mut work, &who);
                assert_eq!(work.model, "Opus 5.5");
                work.take(&SessionEvent::State(State::Failed(Failure::SignedOut)));
                // What was chosen stays, also after a failure.
                assert_eq!(work.model, "Opus 5.5");
                s.session_layer.update(cx, |l, cx| l.add(work, cx));
                let says = |s: &Shell, cx: &gpui::App| {
                    let work = s.session_layer.read(cx).work(card);
                    work.map(|w| w.failed(&Failure::SignedOut).to_string())
                };
                assert_eq!(says(s, cx).as_deref(), Some("Claude Code is signed out"));
                // Nothing of it is an error: it waits for them.
                let marked = |s: &Shell, cx: &gpui::App| {
                    let work = s.session_layer.read(cx).work(card);
                    work.map(|w| w.mark(zephium_ui::parts::Turning::Going))
                };
                assert_eq!(marked(s, cx), Some(zephium_ui::parts::RunState::Waiting));
                let command =
                    |says: Option<String>| says.is_some_and(|s| s.contains("claude auth login"));
                s.signs(card, SignsIn::Now, cx);
                assert!(!command(says(s, cx)));
                s.signs_long(card, &who, cx);
                assert!(command(says(s, cx)));
                s.signed_in(card, &who, false, cx);
                assert!(command(says(s, cx)));
                assert_eq!(marked(s, cx), Some(zephium_ui::parts::RunState::Waiting));
                s.sign_in_no_more(card, cx);
                assert_eq!(says(s, cx).as_deref(), Some("Claude Code is signed out"));
                // It says that it is done, and the next one is signed out
                // all the same: not the same offer again.
                s.signed_in(card, &who, true, cx);
                let mut next = Work::new(card, &who, "Rain", "rain");
                s.working.will_be(&mut next, &who);
                let says = next.failed(&Failure::SignedOut).to_string();
                assert!(command(Some(says)));
            })
        })
    }
}
