//! What is said in the chat is answered there. While it is, the canvas keeps
//! its own answer as it stood, and gets it back once the chat has none at
//! work.
use super::*;

/// What the canvas had at hand.
#[derive(Default)]
pub(in crate::shell) struct Behind(Agent, Option<answer::Running>);

impl Shell {
    /// Whether this was said in the chat, or beside a page.
    pub(in crate::shell) fn is_talk(&self, run: p::ResourceId) -> bool {
        match self.store.state.runs.entries.get(&run) {
            Some(row) => row.aside || row.beside,
            None => self.store.state.canvas.talks.contains(&run),
        }
    }

    /// Whether this lies there only for what was said in the chat.
    pub(in crate::shell) fn is_of_chat(&self, card: &p::Card) -> bool {
        let session = match (&card.kind, card.origin) {
            (p::CardKind::AgentSession(_), _) => Some(card),
            (_, p::Origin::Agent(session)) => self.run_cards().get(&session),
            _ => None,
        };
        session.is_some_and(|session| match session.kind {
            p::CardKind::AgentSession(run) => self.is_talk(run),
            _ => false,
        })
    }

    /// Whether anything stands on the canvas that an agent made there.
    pub(in crate::shell) fn has_answers(&self) -> bool {
        self.run_cards().values().any(|card| !self.is_of_chat(card))
    }

    /// The one that works on the canvas, also while the chat has another.
    pub(super) fn canvas_agent(&self) -> Option<&Agent> {
        match self.connected.agent.aside {
            true => self.connected.behind.as_ref().map(|behind| &behind.0),
            false => Some(&self.connected.agent),
        }
    }

    /// The chat takes the agent. What the canvas had stays there as it is.
    pub(super) fn turn_aside(&mut self, cx: &mut Context<Self>) {
        if self.connected.agent.permission.is_some() {
            self.stop_before(None, cx);
        }
        let fresh = Agent {
            aside: true,
            #[cfg(all(debug_assertions, feature = "check-app"))]
            script: self.connected.agent.script.clone(),
            ..Agent::default()
        };
        let own = std::mem::replace(&mut self.connected.agent, fresh);
        if !own.aside {
            self.connected.behind = Some(Behind(own, self.running.take()));
        }
        self.running = None;
    }

    /// The canvas has it again. Not while something is on its way.
    pub(in crate::shell) fn come_back(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.connected.agent.aside {
            return true;
        }
        if self.connected.agent.start.is_some() {
            self.notice("Finish the current run first", cx);
            return false;
        }
        if self.connected.agent.permission.is_some() {
            self.stop_before(None, cx);
        }
        let Behind(own, running) = self.connected.behind.take().unwrap_or_default();
        self.connected.agent = Agent {
            projected: None,
            permission: None,
            edit: None,
            load: None,
            ..own
        };
        self.running = running;
        self.capsule.open = false;
        cx.notify();
        true
    }

    /// Follows what was said in the chat. True where the canvas has the agent
    /// again.
    pub(super) fn follow_talk(&mut self, w: &mut Window, cx: &mut Context<Self>) -> bool {
        let state = self.store.state.clone();
        let Some(key) = self.connected.agent.key else {
            return false;
        };
        let row = state.runs.entries.get(&key.run);
        let Some(row) = row.filter(|r| r.key == key && key.scope() == state.canvas.scope) else {
            return false;
        };
        if self.connected.agent.is_before(row) {
            return false;
        }
        if !row.aside && !row.beside {
            // It is to stand on the canvas, and does so from here on.
            self.take_to_hand(Some(key.run), cx);
            self.connected.behind = None;
            let agent = &mut self.connected.agent;
            (agent.aside, agent.faces) = (false, true);
            (agent.projected, agent.page) = (None, None);
            return true;
        }
        if self.connected.agent.projected.is_none() {
            let page = self.connected.agent.page.filter(|_| row.beside);
            self.connected.agent.page = page.or_else(|| self.thread_page(key.run));
        }
        let (changed, _) = self.take_in(row, w, cx);
        if self.connected.agent.page.is_none() {
            self.come_to_needed(row, cx);
        }
        if changed {
            self.mark_pages(key, cx);
        }
        let agent = &self.connected.agent;
        if agent.done
            && self.awaiting_voice_answer(agent.serial)
            && let (Some(card), Some(doc)) = (agent.answer, agent.document.as_ref())
        {
            self.speak_answer(agent.serial, &self.answer_view(card, doc), cx);
        }
        if row.live {
            return false;
        }
        self.companion.found |= self.connected.agent.done && !self.aside_out();
        self.come_back(cx)
    }

    /// What the canvas has at work goes on there while the chat has the agent.
    pub(super) fn canvas_goes_on(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let has = |Behind(own, _): &mut Behind| own.key.is_some();
        let Some(Behind(own, running)) = self.connected.behind.take_if(has) else {
            return;
        };
        let chat = std::mem::replace(&mut self.connected.agent, own);
        let said = std::mem::replace(&mut self.running, running);
        self.connected.aback = true;
        self.restore_canvas(w, cx);
        self.connected.aback = false;
        let own = std::mem::replace(&mut self.connected.agent, chat);
        let running = std::mem::replace(&mut self.running, said);
        self.connected.behind = Some(Behind(own, running));
    }

    /// What the canvas follows while the chat has the agent.
    #[cfg(all(test, debug_assertions))]
    pub(in crate::shell) fn canvas_has(&self) -> Option<(runs::Key, &[String])> {
        let Behind(own, _) = self.connected.behind.as_ref()?;
        Some((own.key?, own.projected.as_ref()?.plan.as_slice()))
    }

    /// Nothing they were asked may wait unseen because another one has the
    /// agent. One that asks nothing goes on without it.
    pub(super) fn turn_to_whoever_asks(&mut self, cx: &mut Context<Self>) {
        let agent = &self.connected.agent;
        if agent.permission.is_some() || self.flow.stop.is_some() || self.connected.workflow.busy()
        {
            return;
        }
        let scope = self.store.state.canvas.scope;
        let asks = |r: &&std::sync::Arc<runs::RunView>| {
            r.live && r.by.is_none() && r.permission.is_some() && r.key.scope() == scope
        };
        let mut asking = self.store.state.runs.entries.values().filter(asks);
        let Some(first) = asking.next() else { return };
        // The one at hand comes before the others.
        if Some(first.key) == agent.key || asking.any(|r| Some(r.key) == agent.key) {
            return;
        }
        let (key, talks) = (first.key, first.aside || first.beside);
        let own = self.connected.behind.as_ref();
        if talks {
            self.turn_aside(cx);
            self.question_serial += 1;
            let agent = &mut self.connected.agent;
            (agent.key, agent.serial) = (Some(key), self.question_serial);
        } else if own.is_some_and(|Behind(own, _)| own.key == Some(key)) {
            self.come_back(cx);
        }
    }

    /// An answer that came while the chat was closed is told of, whichever of
    /// its questions it is for.
    pub(super) fn hear_talks(&mut self) {
        let runs = &self.store.state.runs.entries;
        let talks = runs.values().filter(|r| r.by.is_none() && r.aside);
        let live: std::collections::HashSet<_> =
            talks.filter(|r| r.live).map(|r| r.key.run).collect();
        let before = std::mem::replace(&mut self.connected.talks, live);
        let came = before
            .iter()
            .any(|run| (runs.get(run)).is_some_and(|r| !r.live && r.state == p::TaskState::Done));
        self.companion.found |= came && !self.aside_out();
    }

    /// One the chat waits for goes on while the canvas works. It is taken up
    /// once the canvas rests.
    pub(super) fn take_up_talk(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let agent = &self.connected.agent;
        if agent.aside
            || agent.live
            || agent.start.is_some()
            || agent.edit.is_some()
            || self.connected.workflow.busy()
        {
            return;
        }
        let state = self.store.state.clone();
        let rows = state.runs.entries.values().rev();
        let mut rows = rows.filter(|r| r.live && r.by.is_none() && (r.aside || r.beside));
        let Some(row) = rows.find(|r| r.key.scope() == state.canvas.scope) else {
            return;
        };
        self.turn_aside(cx);
        self.question_serial += 1;
        let agent = &mut self.connected.agent;
        (agent.key, agent.serial) = (Some(row.key), self.question_serial);
        self.follow_talk(w, cx);
    }

    /// Tells it what it asked them. False where nothing waits for that.
    pub(in crate::shell) fn replies(
        &mut self,
        words: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let agent = &self.connected.agent;
        let run = match self.aside_out() {
            true => self.dialogue.read(cx).runs().next(),
            false => agent.key.filter(|_| !agent.aside).map(|key| key.run),
        };
        let row = run.and_then(|run| self.store.state.runs.entries.get(&run));
        let Some(row) = row.filter(|row| row.waits_for().is_some()) else {
            return false;
        };
        let reply = self.reply_now(row.key, words.to_owned());
        self.reply_to(row.key, reply, w, cx);
        true
    }

    /// Their words to it as it stands now, with what it asks.
    pub(in crate::shell) fn reply_now(&self, key: runs::Key, words: String) -> runs::Reply {
        let row = self.store.state.runs.entries.get(&key.run);
        let to = row.and_then(|row| row.waits_for().cloned());
        runs::Reply { words, to }
    }

    /// Their reply to what this one asked or answered. It is given where they
    /// talk with it.
    pub(in crate::shell) fn reply_to(
        &mut self,
        key: runs::Key,
        reply: runs::Reply,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.connected.agent.start.is_some() || self.connected.workflow.busy() {
            return self.notice("Finish the current run first", cx);
        }
        if self.is_talk(key.run) {
            self.turn_aside(cx);
            let page = self.thread_page(key.run);
            let row = self.store.state.runs.entries.get(&key.run).cloned();
            let agent = &mut self.connected.agent;
            (agent.key, agent.page) = (Some(key), page);
            agent.words = row.map_or_else(String::new, |row| row.words.clone());
        } else if !self.come_back(cx) {
            return;
        } else if self.connected.agent.key != Some(key) {
            self.select_agent(key.run, w, cx);
        }
        let said = reply.words.clone().into();
        self.dialogue.update(cx, |d, _| d.say_more(key.run, said));
        self.go_through_again(reply, w, cx);
    }

    /// Opens the chat where this was said.
    pub(super) fn show_talk(&mut self, run: p::ResourceId, w: &mut Window, cx: &mut Context<Self>) {
        self.field.close(w, cx);
        self.dialogue.update(cx, |d, cx| d.show(run, cx));
        self.show_aside(true, cx);
        self.keep_speaking(w, cx);
        self.speak_here(w, cx);
    }

    /// It did not take their reply, so that is theirs to send again.
    pub(super) fn send_again(&mut self, words: &str, w: &mut Window, cx: &mut Context<Self>) {
        self.come_back(cx);
        if self.aside_out() {
            self.write_here(words, w, cx);
        }
        self.notice("That did not get through. Send it once more.", cx);
        self.restore_agent(w, cx);
    }
}
