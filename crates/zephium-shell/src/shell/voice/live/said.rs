//! What was said and answered in a live talk. It stands in the talk like what
//! they write, whether the voice goes on or not.
use super::*;
use zephium_host::cards::runs::{RunAsk, Said};

/// Heard, and never written down.
const UNHEARD: &str = "What you said wasn’t written down";

/// Words of one of the two, as they come in.
#[derive(Default)]
struct Words {
    whole: Vec<String>,
    /// Still being said. What comes next takes its place.
    draft: Option<String>,
}

impl Words {
    fn come(&mut self, words: &str, complete: bool) {
        self.draft = None;
        let words = words.split_whitespace().collect::<Vec<_>>().join(" ");
        match complete {
            true => self.whole.push(words),
            false => self.draft = Some(words),
        }
    }
    fn any(&self) -> bool {
        !self.whole.is_empty() || self.draft.is_some()
    }
    fn all(self) -> String {
        let all: Vec<_> = self.whole.into_iter().chain(self.draft).collect();
        all.join(" ")
    }
}

/// What they said, and what came of it.
#[derive(Default)]
pub(super) struct Exchange {
    own: Words,
    told: Words,
    did: Vec<&'static str>,
    /// Somebody was heard speaking.
    spoke: bool,
    /// Somebody speaks again. Until the words of it come, it may be a cough.
    again: bool,
    /// It stands in the talk already, as a question to the agent.
    asked: bool,
    /// It names something nobody keeps.
    secret: bool,
}

impl Exchange {
    fn replied(&self) -> bool {
        self.told.any() || !self.did.is_empty() || self.asked
    }
}

/// What was done, where nothing was said to it.
fn done(action: Action) -> Option<&'static str> {
    Some(match action {
        Action::Find => "Here it is.",
        Action::Search => "Searched for it.",
        Action::Open | Action::Result => "Opened.",
        Action::Close => "Closed.",
        Action::Hide => "Out of your sight.",
        Action::Note => "Added as a note.",
        Action::Task => "Added to your tasks.",
        Action::Arrange => "Moved.",
        Action::Answer => "Your answer was passed on.",
        Action::Save | Action::Assign | Action::Coding => "Asked you to look at it first.",
        Action::Read | Action::Agent | Action::Status => return None,
    })
}

impl Shell {
    pub(super) fn said_again(&mut self) {
        if let Some(active) = &mut self.voice.live {
            (active.now.spoke, active.now.again) = (true, true);
        }
    }

    /// Words of a turn that may be the next one.
    pub(super) fn said_words(
        &mut self,
        own: bool,
        words: &str,
        complete: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(active) = &mut self.voice.live else {
            return;
        };
        let now = &mut active.now;
        if now.again {
            let goes_on = match own {
                // What was heard is written down slowly, and may still be
                // about what was answered already.
                true => !now.own.any() && !now.asked,
                false => {
                    let draft = now.told.draft.as_deref();
                    draft.is_some_and(|told| words.starts_with(told))
                }
            };
            if now.replied() && !goes_on {
                self.keep_said(true, cx);
            } else if !(own && now.replied()) {
                now.again = false;
            }
        }
        let Some(active) = &mut self.voice.live else {
            return;
        };
        match own {
            true => active.now.own.come(words, complete),
            false => active.now.told.come(words, complete),
        }
    }

    pub(super) fn said_secret(&mut self, own: bool, cx: &mut Context<Self>) {
        self.said_words(own, "", false, cx);
        if let Some(active) = &mut self.voice.live {
            active.now.secret = true;
        }
    }

    /// What it was told to do belongs to what was said last.
    pub(super) fn said_call(&mut self, cx: &mut Context<Self>) {
        let again = |a: &Active| a.now.again && a.now.replied();
        if self.voice.live.as_ref().is_some_and(again) {
            self.keep_said(true, cx);
        }
    }

    pub(super) fn said_done(&mut self, action: Action, status: Status) {
        let Some(active) = &mut self.voice.live else {
            return;
        };
        if matches!(status, Status::Unavailable | Status::NeedsPermission) {
            return active.now.did.push(REFUSED);
        }
        active.now.asked |= matches!(action, Action::Agent | Action::Read);
        active.private |= matches!(action, Action::Read);
        if let Some(done) = done(action).filter(|done| !active.now.did.contains(done)) {
            active.now.did.push(done);
        }
    }

    /// An answer that stands in the talk is read out.
    pub(in crate::shell) fn said_answer(&mut self, cx: &mut Context<Self>) {
        self.keep_said(true, cx);
        if let Some(active) = &mut self.voice.live {
            // It may name what is theirs, and what is said to it from now on
            // may do so too.
            (active.now.asked, active.private) = (true, true);
        }
    }

    /// Puts what was said last into the talk, and begins anew.
    pub(in crate::shell) fn keep_said(&mut self, goes_on: bool, _: &mut Context<Self>) {
        let Some(active) = &mut self.voice.live else {
            return;
        };
        let said = std::mem::take(&mut active.now);
        active.now.spoke = goes_on && said.again;
        if said.asked || said.secret || !(said.own.any() || said.spoke && said.told.any()) {
            return;
        }
        let words = match said.own.any() {
            true => said.own.all(),
            false => UNHEARD.to_owned(),
        };
        let told = match said.told.any() {
            true => said.told.all(),
            false => said.did.join(" "),
        };
        let secret = zephium_host::voice::contains_recognized_secret;
        if words.is_empty() || secret(&words) || secret(&told) {
            return;
        }
        let end = words.floor_char_boundary(crate::pages::runs::MOST_WORDS);
        let said = Said {
            scope: active.scope,
            words: words[..end].to_owned(),
            told,
            private: active.private,
        };
        #[cfg(test)]
        self.voice.kept.push(said.clone());
        self.enqueue(crate::shell::m::Ask::Run(RunAsk::Keep(said)));
    }
}
