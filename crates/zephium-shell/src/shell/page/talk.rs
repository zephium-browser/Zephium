//! What is asked of the page in front. Such questions are runs of the
//! workspace that begin at the page's card, and the run book owns every
//! answer. Here is only what is known of the page while it is asked about.
use std::time::Instant;

use gpui::{Entity, Window};
use zephium_ui::parts::inline::TextareaState;
use zephium_ui::tokens::motion;

use super::*;
use crate::model as m;
use crate::pages::runs;
use crate::shell::answer;
use crate::shell::connect::agent::{Whose, With};
use crate::shell::conversation::ask::How;

pub(in crate::shell) struct Talk {
    pub(in crate::shell) input: Entity<TextareaState>,
    epoch: u64,
    /// Since when the page is being read, and what wakes the card to say so
    /// where it takes long.
    reads: (Instant, gpui::Task<()>),
    pub(in crate::shell) changed: bool,
    /// The other page it is held against.
    pub(in crate::shell) compare: Option<CardId>,
    #[cfg(any(test, all(debug_assertions, feature = "check-app")))]
    pub(in crate::shell) sample: Option<(answer::AnswerView, String)>,
    #[cfg(all(debug_assertions, feature = "check-app"))]
    pub(in crate::shell) citation: crate::shell::check::Target,
    #[cfg(all(debug_assertions, feature = "check-app"))]
    pub(in crate::shell) keep: crate::shell::check::Target,
}

/// Whether these are the same page, wherever on it.
pub(in crate::shell) fn same_page(address: Option<&str>, source: &str) -> bool {
    address.is_some_and(|url| url.split(['?', '#']).next() == source.split(['?', '#']).next())
}

impl Talk {
    pub(in crate::shell) fn reads_long(&self) -> bool {
        self.reads.0.elapsed() >= motion::takes_long()
    }
}

impl Shell {
    pub(in crate::shell) fn talking_here(&self) -> bool {
        self.front.talk.is_some()
            && self.connected.agent.page.is_some()
            && self.connected.agent.page == self.open_page_id()
    }

    pub(in crate::shell) fn toggle_talk(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.aside_out() {
            let written = self.writes_aside(w, cx);
            self.show_aside(false, cx);
            if self.front.tools.presented
                && !self.store.link.private
                && let Some(id) = self.front.card
            {
                let _ = self.pages.borrow().ask_page(id, PageAsk::EndAbout);
            }
            if written {
                self.return_focus(w, cx);
            }
        } else if self.open_page_id().is_some() {
            self.open_talk(w, cx)
        } else {
            self.field.close(w, cx);
            self.dialogue.update(cx, |d, _| d.come_in());
            self.show_aside(true, cx);
            self.keep_speaking(w, cx);
            self.speak_here(w, cx);
        }
    }

    /// Opens the agent beside the page in front, and leaves the keyboard
    /// where it is.
    pub(in crate::shell) fn talk_beside(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let own = self.own_page().is_some();
        if self.open_page_id().is_none() || own || self.store.link.private {
            return;
        }
        self.end_reading(cx);
        self.follow_page(cx);
        self.dialogue.update(cx, |d, _| d.come_in());
        self.show_aside(true, cx);
        self.begin_talk(false, w, cx);
    }

    pub(in crate::shell) fn open_talk(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.show_panel(None, cx);
        self.field.close(w, cx);
        let Some(id) = self.open_page_id() else {
            return self.notice("Open a page first.", cx);
        };
        if self.own_page().is_some() {
            return self.notice("The agent stays out of an extension’s page.", cx);
        }
        self.end_reading(cx);
        self.follow_page(cx);
        self.pages.borrow_mut().blur(id, &self.focus, w, cx);
        self.dialogue.update(cx, |d, _| d.come_in());
        self.show_aside(true, cx);
        self.begin_talk(true, w, cx);
    }

    /// Turns the agent's card to the page in front. It takes the keyboard
    /// only from a person who asked for it.
    pub(in crate::shell) fn begin_talk(
        &mut self,
        writes: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.open_page_id().is_none() {
            return;
        }
        if let Some(talk) = &self.front.talk {
            if writes {
                talk.input.update(cx, |input, cx| input.focus(w, cx));
            }
            if self.front.tools.presented && !self.store.link.private {
                self.read_for_talk(cx);
            }
            return;
        }
        // One field, whatever is in front: what was begun in it stays.
        let input = self.keep_speaking(w, cx);
        if writes {
            input.update(cx, |input, cx| input.focus(w, cx));
        }
        self.front.talk = Some(Talk {
            input,
            epoch: 0,
            reads: (Instant::now(), self.say_if_long(cx)),
            changed: false,
            compare: None,
            #[cfg(any(test, all(debug_assertions, feature = "check-app")))]
            sample: None,
            #[cfg(all(debug_assertions, feature = "check-app"))]
            citation: self.dialogue.read(cx).cited.clone(),
            #[cfg(all(debug_assertions, feature = "check-app"))]
            keep: self.dialogue.read(cx).keeps.clone(),
        });
        self.refresh_talk(cx);
        cx.notify();
    }

    #[cfg(any(test, all(debug_assertions, feature = "check-app")))]
    pub fn pretend_talk(
        &mut self,
        about: zephium_host::page_tools::About,
        sample: Option<(answer::AnswerView, String)>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_talk(w, cx);
        if let Some(talk) = &mut self.front.talk {
            talk.sample = sample;
            let tools = Arc::make_mut(&mut self.front.tools);
            tools.about = Some(about);
            tools.presented = true;
            tools.epoch = 1;
        }
    }

    /// What was asked beside this page, the newest first.
    pub(in crate::shell) fn turns(&self, page: CardId) -> Vec<runs::Key> {
        let canvas = &self.store.state.canvas;
        let scope = canvas.scope;
        let Some(workspace) = scope.workspace else {
            return vec![];
        };
        canvas
            .run_cards
            .values()
            .rev()
            .filter_map(|c| {
                let CardKind::AgentSession(run) = c.kind else {
                    return None;
                };
                (c.origin == m::Origin::Card(page)).then_some(runs::Key {
                    profile: scope.profile,
                    space: scope.space,
                    workspace,
                    run,
                })
            })
            .take(answer::HISTORY)
            .collect()
    }

    fn say_if_long(&self, cx: &mut Context<Self>) -> gpui::Task<()> {
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(motion::takes_long()).await;
            let _ = this.update(cx, |_, cx| cx.notify());
        })
    }

    fn read_for_talk(&mut self, cx: &mut Context<Self>) -> bool {
        let wake = self.say_if_long(cx);
        if let Some(talk) = &mut self.front.talk {
            talk.reads = (Instant::now(), wake);
        }
        self.ask_page(PageAsk::About, cx)
    }

    pub(super) fn refresh_talk(&mut self, cx: &mut Context<Self>) {
        if self.store.link.sealed() {
            return;
        }
        if self.open_page_id().is_none() {
            return;
        }
        let epoch = self.front.tools.epoch;
        let Some(talk) = &self.front.talk else {
            return;
        };
        if self.front.tools.presented
            && epoch != 0
            && (epoch != talk.epoch || self.front.tools.needs_about())
            && !self.store.link.private
            && self.read_for_talk(cx)
            && let Some(talk) = &mut self.front.talk
        {
            talk.changed |= talk.epoch != 0 && talk.epoch != epoch;
            talk.epoch = epoch;
        }
    }

    /// Asks the page in front, in words that were spoken or stand in the
    /// field.
    pub(in crate::shell) fn submit_talk(
        &mut self,
        said: Option<(String, Whose)>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(id) = self.open_page_id() else {
            return;
        };
        let Some(talk) = &self.front.talk else { return };
        let compare = talk.compare;
        let typed = said.is_none();
        let (words, whose) = said.unwrap_or_else(|| {
            let words = talk.input.read(cx).value().trim().to_owned();
            (words, Whose::Typed)
        });
        if let Some(condition) = crate::shell::watch::request(&words) {
            if typed {
                self.sent_here(w, cx);
            }
            return self.watch_card(id, condition, None, w, cx);
        }
        if words.is_empty() {
            return;
        }
        if self.store.link.private {
            return self.notice("Agents are off in private windows.", cx);
        }
        if self.replies(&words, w, cx) {
            if typed {
                self.sent_here(w, cx);
            }
            return;
        }
        if !self.front.tools.presented || self.front.tools.about.is_none() {
            return self.notice("Wait for the page to finish opening.", cx);
        }
        if self.connected.workflow.busy() {
            return self.notice("Finish the current run first.", cx);
        }
        if words.len() > zephium_host::cards::runs::MOST_WORDS {
            return self.notice(crate::shell::connect::agent::TOO_LONG, cx);
        }
        let mut ids = vec![id];
        let words = self.named(words, &mut ids);
        if compare.is_some_and(|other| ids.contains(&other))
            && self.comparison_page(self.well().size.width).is_none()
        {
            return self.notice("Widen the window to show both pages.", cx);
        }
        let previous = self.answer_before(cx);
        ids.extend(previous);
        let mut selected = Vec::new();
        for card in ids {
            let Some(&changed) = self.store.state.canvas.bindings.cards.get(&card) else {
                return self.notice("This card is no longer available.", cx);
            };
            selected.push(runs::Selection {
                card,
                changed,
                quote: None,
            });
        }
        if let Some(marked) = self
            .front
            .tools
            .about
            .as_ref()
            .and_then(|a| a.marked.as_ref())
        {
            selected[0].quote = Some(marked.to_string());
        }
        let meant = std::mem::take(&mut self.voice.meant);
        if let Some(quote) = meant.quote {
            selected[0].quote = Some(quote);
        }
        self.dialogue.update(cx, |d, _| d.go_on());
        // What a conversation made of their words is not what they asked for
        // there by a press.
        let by_press = !matches!(whose, Whose::Put | Whose::Told);
        let how = self.companion.how.clone().filter(|_| by_press);
        let picked = match &how {
            Some(How::Piece { page, is, .. }) if *page == id => Some(is.clone()),
            _ => meant.picked,
        };
        let with = With {
            selected,
            whose,
            aside: true,
            does: matches!(how, Some(How::Look | How::Do)),
            picked,
        };
        if typed {
            self.sent_here(w, cx);
        }
        self.begin_agent(words, None, with, w, cx);
    }

    /// Beside a page the note opens in the sidebar, and the page stays.
    pub(in crate::shell) fn open_kept(
        &mut self,
        card: CardId,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match self.card(card).map(|c| &c.kind) {
            Some(CardKind::Note(note)) if self.open_page_id().is_some() => {
                self.open_notebook(*note, Default::default(), w, cx)
            }
            _ => self.open_card(card, w, cx),
        }
    }

    pub(in crate::shell) fn kept_note(&self, answer: CardId) -> Option<CardId> {
        self.cards()
            .iter()
            .find(|c| matches!(c.kind, CardKind::Note(_)) && c.origin == m::Origin::Card(answer))
            .map(|c| c.id)
    }
}
