//! One piece of work of a coding agent, kept as it is told.

use std::rc::Rc;

use gpui::SharedString;
use zephium_host::cards::outside::protocol::{
    self as agent, FileChangeKind, Item, ItemBody, ItemStatus, SessionEvent, State, TurnId,
};
use zephium_host::cards::outside::{read_words, Feed};
use zephium_host::cards::runs::Section;
use zephium_ui::maker::Maker;
use zephium_ui::parts::session::{Changed, Counts};
use zephium_ui::parts::{RunState, Turning};

use super::*;

/// The agents a person knows by name.
pub(in crate::shell) fn known(provider: &agent::Provider) -> (Maker, SharedString) {
    match provider {
        agent::Provider::Claude => (Maker::Anthropic, "Claude Code".into()),
        agent::Provider::Codex => (Maker::OpenAi, "Codex".into()),
        agent::Provider::Acp { preset_or_custom } => match preset_or_custom.as_str() {
            "gemini" => (Maker::Google, "Gemini".into()),
            other => (Maker::Own, capital(other)),
        },
    }
}

fn capital(name: &str) -> SharedString {
    let mut letters = name.chars();
    let first = letters.next().into_iter().flat_map(char::to_uppercase);
    first.chain(letters).collect::<String>().into()
}

pub(in crate::shell) struct Work {
    pub card: CardId,
    pub maker: Maker,
    pub who: SharedString,
    pub title: SharedString,
    pub folder: SharedString,
    pub model: SharedString,
    pub effort: SharedString,
    pub mode: SharedString,
    pub state: State,
    pub items: Vec<Item>,
    /// How the last turn ended, until the person has looked at it.
    pub ended: Option<agent::TurnOutcome>,
    pub seen: bool,
    pub request: Option<agent::Request>,
    pub queued: Vec<SharedString>,
    pub began: Option<Instant>,
    pub used: Option<(u64, u64)>,
    /// Since when each thing it is at now goes on.
    pub since: HashMap<agent::ItemId, Instant>,
    /// What was read of each message, by how much of it there was.
    read: HashMap<agent::ItemId, (usize, Rc<Vec<Section>>)>,
    /// Counts up with everything that is told.
    pub told: u64,
}

/// A file as the whole piece of work changed it.
#[derive(Clone)]
pub(in crate::shell) struct File {
    pub path: SharedString,
    pub how: Changed,
    pub counts: Counts,
    pub diff: SharedString,
}

impl File {
    pub fn name(&self) -> SharedString {
        let name = self.path.rsplit(['/', '\\']).next().unwrap_or_default();
        name.to_owned().into()
    }
    pub fn folder(&self) -> SharedString {
        let name = self.name().len();
        let folder = &self.path[..self.path.len() - name];
        folder.trim_end_matches(['/', '\\']).to_owned().into()
    }
    pub fn language(&self) -> SharedString {
        let name = self.name();
        let end = name.rsplit_once('.').map(|(_, end)| end.to_owned());
        end.unwrap_or_default().into()
    }
}

/// A stretch of a turn, in its order.
pub(in crate::shell) enum Stretch<'a> {
    Words(&'a Item),
    /// What was done between two things that were said.
    Did(Vec<&'a Item>),
    Plan(&'a [agent::PlanEntry]),
    Notice(&'a str),
}

pub(in crate::shell) struct Turn<'a> {
    pub asked: Option<(&'a str, &'a [agent::AttachmentRef])>,
    pub parts: Vec<Stretch<'a>>,
}

impl Work {
    pub fn new(card: CardId, provider: &agent::Provider, title: &str, folder: &str) -> Self {
        let (maker, who) = known(provider);
        Self {
            card,
            maker,
            who,
            title: title.to_owned().into(),
            folder: folder.to_owned().into(),
            model: SharedString::default(),
            effort: SharedString::default(),
            mode: SharedString::default(),
            state: State::Starting(agent::Phase::Launching),
            items: vec![],
            ended: None,
            seen: false,
            request: None,
            queued: vec![],
            began: None,
            used: None,
            since: HashMap::new(),
            read: HashMap::new(),
            told: 0,
        }
    }

    /// All that is known now, in place of what was.
    pub fn feed(&mut self, feed: &Feed) {
        if let Some(start) = &feed.start {
            self.take(start);
        }
        self.items = feed.items.clone();
        if let Some(usage) = &feed.usage {
            self.take(usage);
        }
        self.take(&SessionEvent::State(feed.state.clone()));
    }

    pub fn take(&mut self, event: &SessionEvent) {
        self.told += 1;
        match event {
            SessionEvent::Started {
                model,
                capabilities,
                ..
            } => {
                if let Some(id) = model {
                    let named = capabilities.models.iter().find(|m| m.id == *id);
                    self.model = named.map_or(id, |m| &m.label).clone().into();
                }
            }
            SessionEvent::State(state) => {
                if !matches!(state, State::NeedsYou { .. }) {
                    self.request = None;
                }
                self.state = state.clone();
            }
            SessionEvent::TurnStarted { .. } => {
                self.began = Some(Instant::now());
                self.ended = None;
                self.seen = false;
            }
            SessionEvent::TurnEnded { outcome, .. } => {
                self.began = None;
                self.ended = Some(outcome.clone());
            }
            SessionEvent::Item(item) => {
                if item.status == ItemStatus::Running {
                    self.since
                        .entry(item.id.clone())
                        .or_insert_with(Instant::now);
                } else {
                    self.since.remove(&item.id);
                }
                let known = self.items.iter().rposition(|i| i.id == item.id);
                match known {
                    Some(n) if self.items[n].rev <= item.rev => self.items[n] = item.clone(),
                    Some(_) => {}
                    None => self.items.push(item.clone()),
                }
            }
            SessionEvent::Delta { item, append } => {
                let known = self.items.iter_mut().rfind(|i| i.id == *item);
                match known.map(|i| &mut i.body) {
                    Some(ItemBody::Agent { markdown }) => markdown.push_str(append),
                    Some(ItemBody::Reasoning { summary }) => summary.push_str(append),
                    Some(ItemBody::Command { output_tail, .. }) => output_tail.push_str(append),
                    _ => {}
                }
            }
            SessionEvent::RequestOpened(request) => self.request = Some(request.clone()),
            SessionEvent::RequestSettled { id, .. } => {
                if self.request.as_ref().is_some_and(|r| r.id == *id) {
                    self.request = None;
                }
            }
            SessionEvent::Usage {
                context_used,
                context_window,
                ..
            } => {
                if let (Some(used), Some(window)) = (context_used, context_window) {
                    self.used = Some((*used, *window));
                }
            }
            SessionEvent::LinkedInput { .. } | SessionEvent::TurnDiff { .. } => {}
        }
    }

    pub fn works(&self) -> bool {
        matches!(
            self.state,
            State::Starting(_) | State::Working { .. } | State::Stopping
        )
    }

    pub fn mark(&self, turning: Turning) -> RunState {
        match &self.state {
            State::Starting(_) => RunState::Starting,
            State::Working { .. } | State::Stopping => RunState::Working(turning),
            State::NeedsYou { .. } => RunState::Waiting,
            State::Stopped(agent::StopReason::Person) => RunState::Stopped,
            State::Failed(_) => RunState::Failed,
            State::Ready { .. } | State::Stopped(_) => match &self.ended {
                Some(agent::TurnOutcome::Interrupted) => RunState::Stopped,
                Some(agent::TurnOutcome::Failed(_)) => RunState::Failed,
                _ => RunState::Done,
            },
        }
    }

    /// Where it stands, in a few plain words.
    pub fn now(&self) -> SharedString {
        match &self.state {
            State::Starting(agent::Phase::Resuming) => "Goes on from where it was".into(),
            State::Starting(_) => "Starting".into(),
            State::Stopping => "Stopping".into(),
            State::Working { .. } => self.doing(),
            State::NeedsYou { .. } => self.wants(),
            State::Failed(failure) => self.failed(failure),
            State::Stopped(agent::StopReason::Person) => "Stopped by you".into(),
            State::Ready { .. } | State::Stopped(_) => match &self.ended {
                Some(agent::TurnOutcome::Interrupted) => "Stopped by you".into(),
                Some(agent::TurnOutcome::Failed(failure)) => self.failed(failure),
                Some(_) if !self.seen => "Ready to look at".into(),
                _ => "Done".into(),
            },
        }
    }

    /// The thing it is at right now.
    fn doing(&self) -> SharedString {
        let live = |i: &&Item| i.status == ItemStatus::Running;
        match self.items.iter().rfind(live).map(|i| (&i.body, i)) {
            Some((ItemBody::Agent { .. }, _)) => "Writing".into(),
            Some((_, item)) => item.summary().into(),
            None => "Thinking".into(),
        }
    }

    /// What it wants from the person.
    pub fn wants(&self) -> SharedString {
        use agent::RequestKind as Kind;
        let Some(request) = &self.request else {
            return "Waits for you".into();
        };
        match &request.kind {
            Kind::Question { questions } => match questions.as_slice() {
                [one] => one.text.clone().into(),
                many => format!("Has {} questions for you", many.len()).into(),
            },
            Kind::Command { .. } => "Asks to run a command".into(),
            Kind::Edit { files, .. } if files.len() > 1 => {
                format!("Asks to change {} files", files.len()).into()
            }
            Kind::Edit { .. } => "Asks to change a file".into(),
            Kind::Plan { .. } => "Has a plan for you to look at".into(),
            Kind::Elicitation { message } => message.clone().into(),
            Kind::Permission { .. } | Kind::Tool { .. } => "Asks for permission".into(),
        }
    }

    /// One plain sentence about what went wrong.
    pub fn failed(&self, failure: &agent::Failure) -> SharedString {
        use agent::Failure as F;
        let who = &self.who;
        match failure {
            F::SignedOut => format!("{who} is signed out").into(),
            F::UsageLimit {
                resets_at: Some(at),
            } => format!("The limit of {who} is reached until {at}").into(),
            F::UsageLimit { .. } => format!("The limit of {who} is reached").into(),
            F::Offline => "There is no connection. It goes on once you are back online".into(),
            F::NotInstalled => format!("{who} is not on this computer").into(),
            F::BelowFloor => format!("{who} is too old for this").into(),
            F::FolderMissing => "Its folder is no longer where it was".into(),
            F::Exited { .. } => "It ended in the middle. What it did so far is kept".into(),
            F::Storage => "This could not be saved. Is there room on the disk?".into(),
            F::Overloaded => format!("{who} is too busy right now").into(),
            F::Protocol => format!("{who} said something that could not be read").into(),
            F::Spawn | F::SpawnTimeout | F::HandshakeTimeout | F::FirstMessageTimeout => {
                format!("{who} did not start").into()
            }
        }
    }

    pub fn about(&self) -> SharedString {
        let parts = [&self.folder, &self.model, &self.effort, &self.mode];
        let parts: Vec<_> = parts.iter().filter(|p| !p.is_empty()).collect();
        let parts: Vec<&str> = parts.iter().map(|p| p.as_ref()).collect();
        parts.join("  ·  ").into()
    }

    pub fn turn(&self) -> Option<&TurnId> {
        self.items.last().map(|i| &i.turn)
    }

    /// The turns, each with what was asked and what came of it in its order.
    pub fn turns(&self) -> Vec<Turn<'_>> {
        let mut turns: Vec<(&TurnId, Turn)> = Vec::new();
        for item in &self.items {
            if turns.last().is_none_or(|(id, _)| **id != item.turn) {
                turns.push((
                    &item.turn,
                    Turn {
                        asked: None,
                        parts: vec![],
                    },
                ));
            }
            let Some((_, turn)) = turns.last_mut() else {
                continue;
            };
            match &item.body {
                ItemBody::User {
                    text, attachments, ..
                } if turn.asked.is_none() && turn.parts.is_empty() => {
                    turn.asked = Some((text, attachments));
                }
                // Said while it worked. It stands where it was said.
                ItemBody::User { .. } | ItemBody::Agent { .. } => {
                    turn.parts.push(Stretch::Words(item));
                }
                ItemBody::Plan { entries } => {
                    let last = turn
                        .parts
                        .iter_mut()
                        .rfind(|p| matches!(p, Stretch::Plan(_)));
                    match last {
                        Some(plan) => *plan = Stretch::Plan(entries),
                        None => turn.parts.push(Stretch::Plan(entries)),
                    }
                }
                ItemBody::Notice { text, .. } => turn.parts.push(Stretch::Notice(text)),
                ItemBody::Reasoning { .. } => {}
                _ => match turn.parts.last_mut() {
                    Some(Stretch::Did(items)) => items.push(item),
                    _ => turn.parts.push(Stretch::Did(vec![item])),
                },
            }
        }
        turns.into_iter().map(|(_, turn)| turn).collect()
    }

    /// What was last asked of it.
    pub fn asked(&self) -> Option<(&str, &[agent::AttachmentRef])> {
        self.items.iter().rev().find_map(|i| match &i.body {
            ItemBody::User {
                text, attachments, ..
            } => Some((text.as_str(), attachments.as_slice())),
            _ => None,
        })
    }

    /// What it said last in this turn.
    pub fn said(&self) -> Option<&Item> {
        let turn = self.turn()?;
        let mut here = self.items.iter().rev().take_while(|i| i.turn == *turn);
        here.find(|i| matches!(i.body, ItemBody::Agent { .. }))
    }

    /// Its words in sections. A message that grew is read again, the others
    /// are kept as they were read.
    pub fn sections(&mut self, id: &agent::ItemId) -> Rc<Vec<Section>> {
        let item = self.items.iter().rfind(|i| i.id == *id);
        let Some(ItemBody::Agent { markdown }) = item.map(|i| &i.body) else {
            return Rc::default();
        };
        match self.read.get(id) {
            Some((long, read)) if *long == markdown.len() => read.clone(),
            _ => {
                let read = Rc::new(read_words(markdown));
                self.read.insert(id.clone(), (markdown.len(), read.clone()));
                read
            }
        }
    }

    /// The files it changed in all of its turns, each once, the newest last.
    pub fn files(&self) -> Vec<File> {
        let mut files: Vec<File> = Vec::new();
        for item in &self.items {
            let ItemBody::FileChange { files: changed } = &item.body else {
                continue;
            };
            if matches!(item.status, ItemStatus::Failed | ItemStatus::Declined) {
                continue;
            }
            for f in changed {
                let counts = Counts {
                    added: f.added,
                    removed: f.removed,
                };
                let how = match f.kind {
                    FileChangeKind::Add => Changed::New,
                    FileChangeKind::Delete => Changed::Gone,
                    FileChangeKind::Update | FileChangeKind::Move { .. } => Changed::Different,
                };
                match files.iter_mut().find(|known| known.path == f.path) {
                    Some(known) => {
                        known.counts = known.counts + counts;
                        // A file it made is new, however often it goes back.
                        if known.how != Changed::New || how == Changed::Gone {
                            known.how = how;
                        }
                        known.diff = format!("{}\n{}", known.diff, f.diff).into();
                    }
                    None => files.push(File {
                        path: f.path.clone().into(),
                        how,
                        counts,
                        diff: f.diff.clone().into(),
                    }),
                }
            }
        }
        files
    }
}
