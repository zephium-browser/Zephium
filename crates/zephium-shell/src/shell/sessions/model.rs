//! One piece of work of a coding agent, kept as it is told.

use std::rc::Rc;

use gpui::SharedString;
use zephium_host::cards::outside::asks as commands;
use zephium_host::cards::outside::protocol::{
    self as agent, FileChangeKind, Item, ItemBody, ItemStatus, SessionEvent, State, TurnId,
};
use zephium_host::cards::outside::{read_begun, read_words, Feed};
use zephium_host::cards::runs::Section;
use zephium_ui::maker::Maker;
use zephium_ui::parts::session::{Changed, Counts};
use zephium_ui::parts::{RunState, Turning};

use super::asks::Asking;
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

pub(super) fn capital(name: &str) -> SharedString {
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
    /// The folder in full. Paths are told from there.
    pub root: Option<std::path::PathBuf>,
    /// What the person did not allow.
    pub refused: HashSet<agent::ItemId>,
    pub model: SharedString,
    pub effort: SharedString,
    pub mode: SharedString,
    /// What can be chosen for it, as it says itself.
    pub can: agent::Capabilities,
    pub state: State,
    pub items: Vec<Item>,
    /// How the last turn ended, until the person has looked at it.
    pub ended: Option<agent::TurnOutcome>,
    pub seen: bool,
    pub(super) asking: Option<Asking>,
    pub(super) kept: super::asks::Kept,
    /// It waited so long for an answer that it gave up.
    pub(super) outlasted: bool,
    /// What starts in the same folder once this is done.
    pub(in crate::shell) next: Vec<super::turns::Next>,
    /// What it is told once it is done with this.
    pub queued: Vec<SharedString>,
    /// On its way to it, and seen at once.
    pub sending: Option<SharedString>,
    /// The person answered, and it has not said yet that it heard.
    pub answered: bool,
    /// What it changed in its last turn can be taken back.
    pub undoes: bool,
    /// The turns of which the changes were taken back.
    pub undone: Vec<TurnId>,
    /// Its folder has a set-up of its own for this program. It stays off.
    pub brings: bool,
    /// What was said before this one went on.
    pub older: Vec<Item>,
    /// Where it serves a page, and the card that page is on.
    pub serves: Option<u16>,
    pub page: Option<CardId>,
    pub began: Option<Instant>,
    pub used: Option<(u64, u64)>,
    /// Since when each thing it is at now goes on.
    pub since: HashMap<agent::ItemId, Instant>,
    /// What was read of each message, by how much of it there was.
    read: HashMap<agent::ItemId, (usize, bool, Rc<Vec<Section>>)>,
    /// How much of the message it writes now is on the screen, in bytes.
    shown: Option<(agent::ItemId, f32, Instant)>,
    /// Counts up with everything that is told.
    pub count: u64,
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

/// What it does or did with `item`, in a few words.
pub(in crate::shell) fn said(item: &Item) -> String {
    let words = item.summary();
    let command = match &item.body {
        ItemBody::Command { command, .. } => command,
        ItemBody::Tool { name, .. } if name == "AskUserQuestion" => return "Asked you".into(),
        _ => return words,
    };
    if item.status != ItemStatus::Declined && looks(command) {
        return match item.status {
            ItemStatus::Running => "Looking through the files",
            _ => "Looked through the files",
        }
        .into();
    }
    let Some(name) = plain_name(command) else {
        return match item.status {
            ItemStatus::Failed => "A command did not work".into(),
            _ => words,
        };
    };
    if let Some(errand) = errand(&name) {
        return match item.status {
            ItemStatus::Done => errand[1],
            ItemStatus::Failed => errand[2],
            _ => errand[0],
        }
        .into();
    }
    match words.as_str() {
        "Ran a command" => format!("Ran {name}"),
        "Running a command" => match item.status {
            ItemStatus::Failed => format!("{name} did not work"),
            _ => format!("Running {name}"),
        },
        _ => words,
    }
}

/// The single commands of a line. A sign in a text parts nothing.
fn parts(line: &str) -> Vec<&str> {
    let (mut all, mut from, mut quote, mut past) = (vec![], 0, None, false);
    for (at, c) in line.char_indices() {
        match (quote, c) {
            _ if past => past = false,
            (Some('"') | None, '\\') => past = true,
            (Some(q), _) if q == c => quote = None,
            (None, '\'' | '"') => quote = Some(c),
            (None, '&' | ';' | '|' | '\n') => {
                all.push(line[from..at].trim());
                from = at + 1;
            }
            _ => {}
        }
    }
    all.push(line[from..].trim());
    all.retain(|p| !p.is_empty());
    all
}

/// It only looks: every command in it is one that reads and tells.
pub(super) fn looks(command: &str) -> bool {
    const LOOKS: &[&str] = &[
        "cat", "ls", "rg", "grep", "head", "tail", "wc", "nl", "tree", "pwd", "which", "stat",
        "file", "cd", "command",
    ];
    let command = commands::inner(command).unwrap_or_else(|| command.to_owned());
    let command = command.replace("2>&1", "").replace("2>/dev/null", "");
    if command.contains(['>', '`', '(']) {
        return false;
    }
    let parts = parts(&command);
    !parts.is_empty()
        && parts.into_iter().all(|part| {
            let words: Vec<_> = part.split_ascii_whitespace().collect();
            match words.as_slice() {
                [_, "--version"] | ["sed", "-n", ..] => !part.contains("-i"),
                ["git", "status" | "diff" | "log" | "show" | "ls-files" | "rev-parse", ..] => true,
                ["command", how, ..] => *how == "-v",
                [name, ..] => LOOKS.contains(name),
                [] => true,
            }
        })
}

/// What one command that everybody knows is for: while it goes on, once it is
/// over, and where it did not work.
fn errand(name: &str) -> Option<[&'static str; 3]> {
    const TESTS: &[&str] = &["test", "tests", "vitest", "jest", "pytest", "nextest"];
    const BUILDS: &[&str] = &["build", "tsc", "make", "xcodebuild"];
    const CHECKS: &[&str] = &["lint", "check", "clippy", "eslint", "typecheck", "ruff"];
    if name.ends_with(" and more") {
        return None;
    }
    let has = |list: &[&str]| name.split([' ', ':']).any(|w| list.contains(&w));
    Some(match () {
        _ if has(TESTS) => [
            "Running the tests",
            "Ran the tests",
            "The tests did not pass",
        ],
        _ if has(BUILDS) => ["Building it", "Built it", "It could not be built"],
        _ if has(CHECKS) => [
            "Checking the code",
            "Checked the code",
            "The check found something",
        ],
        _ => return None,
    })
}

/// The first words of a command, for as long as they are plain ones. A
/// value, an address or a setting may be private. Where it does several
/// things, that is said as well.
fn plain_name(command: &str) -> Option<String> {
    let command = commands::inner(command).unwrap_or_else(|| command.to_owned());
    let command = command.replace("2>&1", "");
    // Going to a folder and showing less of what comes out do nothing.
    let idle = |p: &&str| {
        let does = p.split_ascii_whitespace().next().unwrap_or_default();
        !p.contains('>') && ["", "cd", "head", "tail"].contains(&does)
    };
    let parts: Vec<_> = parts(&command).into_iter().filter(|p| !idle(p)).collect();
    // What does something is named before what only looks.
    let first = parts.iter().find(|p| !looks(p)).or(parts.first())?;
    let plain = |w: &&str| {
        w.len() <= 24
            && !w.contains("//")
            && w.starts_with(|c: char| c.is_ascii_lowercase())
            && w.bytes()
                .all(|c| c.is_ascii_lowercase() || matches!(c, b'-' | b':' | b'.' | b'/'))
    };
    let words: Vec<&str> = first
        .split_ascii_whitespace()
        .take_while(plain)
        .take(3)
        .collect();
    let name = (!words.is_empty()).then(|| words.join(" "))?;
    Some(match parts.len() {
        1 => name,
        _ => format!("{name} and more"),
    })
}

/// The sentence that begins the last paragraph, once all of it is there. So it
/// changes with what is said and not with every word.
fn saying(markdown: &str) -> Option<String> {
    let paragraphs = markdown.rsplit("\n\n").map(str::trim);
    let plain = |p: &&str| p.starts_with(char::is_alphabetic);
    let said = paragraphs.filter(plain).find_map(|p| {
        let line = &unlinked(p.lines().next()?);
        let ends = line
            .match_indices(['.', '!', '?', ':'])
            .map(|(at, _)| at + 1);
        let mut ends = ends.filter(|at| line[*at..].starts_with(' ') || *at == line.len());
        ends.next().map(|at| line[..at].to_owned())
    })?;
    let said = said.trim_end_matches(['.', ':']).replace(['*', '`'], "");
    Some(said.chars().take(96).collect())
}

/// A link says its words and not where it leads.
fn unlinked(line: &str) -> String {
    let (mut out, mut rest) = (String::new(), line);
    while let Some((before, words, after)) = rest.split_once('[').and_then(|(before, on)| {
        let (words, on) = on.split_once("](")?;
        Some((before, words, on.split_once(')')?.1))
    }) {
        out.extend([before, words]);
        rest = after;
    }
    out + rest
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
    pub id: Option<&'a TurnId>,
    pub asked: Option<(&'a str, &'a [agent::AttachmentRef])>,
    pub parts: Vec<Stretch<'a>>,
}

const FULL: &str = "Full access";

/// How a way of working is called. The usual ones have the same plain name for
/// every maker.
pub fn mode_name(can: &agent::Capabilities, id: &str) -> SharedString {
    match id {
        "ask" | "default" => "Ask first".into(),
        "edits" | "autoEdit" => "Edit freely".into(),
        "plan" => "Plan only".into(),
        "read_only" => "Read only".into(),
        "full_access" | "yolo" => FULL.into(),
        _ => {
            let named = can.modes.iter().find(|m| m.id.0 == id);
            named.map_or(id, |m| &m.label).to_owned().into()
        }
    }
}

/// When a limit ends, told in seconds by the program. None once that is over
/// or cannot be read.
fn until(at: &str, now: &jiff::Zoned) -> Option<String> {
    let at = jiff::Timestamp::from_second(at.parse().ok()?).ok()?;
    let at = at.to_zoned(now.time_zone().clone());
    let left = at.duration_since(now).as_secs();
    let form = match left {
        ..=0 => return None,
        _ if at.date() == now.date() => "%H:%M",
        1..518_400 => "%A, %H:%M",
        _ => "%-d %B, %H:%M",
    };
    Some(at.strftime(form).to_string())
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
            root: None,
            refused: HashSet::new(),
            model: SharedString::default(),
            effort: SharedString::default(),
            mode: SharedString::default(),
            can: agent::Capabilities::default(),
            state: State::Starting(agent::Phase::Launching),
            items: vec![],
            ended: None,
            seen: false,
            asking: None,
            kept: Default::default(),
            outlasted: false,
            next: vec![],
            queued: vec![],
            answered: false,
            undoes: false,
            undone: vec![],
            brings: false,
            sending: None,
            older: vec![],
            serves: None,
            page: None,
            began: None,
            used: None,
            since: HashMap::new(),
            read: HashMap::new(),
            shown: None,
            count: 0,
        }
    }

    /// Something it wants to know or to do.
    pub fn asks(&mut self, request: agent::Request, project: Option<&std::path::Path>) {
        self.answered = false;
        self.asking = Some(Asking::new(request, project));
    }

    /// All that is known now, in place of what was.
    pub fn feed(&mut self, feed: &Feed) {
        if let Some(start) = &feed.start {
            self.take(start);
        }
        self.items = self.with_older(feed.items.clone());
        for item in &feed.items {
            if let ItemBody::Command { command, .. } = &item.body {
                self.kept.ran(command);
            }
        }
        if !feed.items.is_empty() {
            self.sending = None;
        }
        self.queued.truncate(feed.queued);
        // What was said before anybody looked is simply there.
        let last = self
            .items
            .iter()
            .rfind(|i| matches!(i.body, ItemBody::Agent { .. }));
        self.shown = last.map(|i| (i.id.clone(), f32::MAX, Instant::now()));
        if let Some(usage) = &feed.usage {
            self.take(usage);
        }
        self.take(&SessionEvent::State(feed.state.clone()));
    }

    fn with_older(&self, items: Vec<Item>) -> Vec<Item> {
        let known = |old: &&Item| !items.iter().any(|i| i.id == old.id);
        let mut all: Vec<Item> = self.older.iter().filter(known).cloned().collect();
        all.extend(items);
        all
    }

    /// Nothing runs any more; this is what is left of it.
    pub fn rest(&mut self, items: Vec<Item>) {
        if !items.is_empty() || self.items.is_empty() {
            self.items = self.with_older(items);
        }
        self.asking = None;
        self.since.clear();
        if self.works() || matches!(self.state, State::NeedsYou { .. }) {
            self.state = State::Failed(agent::Failure::Exited {
                code: None,
                signal: None,
            });
        }
        self.count += 1;
    }

    pub fn configured(&mut self, change: &agent::ConfigChange) {
        match change {
            agent::ConfigChange::Model(id) => {
                let named = self.can.models.iter().find(|m| m.id == *id);
                self.model = named.map_or(id, |m| &m.label).clone().into();
            }
            agent::ConfigChange::Effort(effort) => self.effort = capital(effort),
            agent::ConfigChange::Mode(mode) => {
                self.mode = mode_name(&self.can, &mode.0);
            }
        }
    }

    pub fn take(&mut self, event: &SessionEvent) {
        self.count += 1;
        match event {
            SessionEvent::Started {
                model,
                mode,
                capabilities,
                ..
            } => {
                if let Some(id) = model {
                    let named = capabilities.models.iter().find(|m| m.id == *id);
                    self.model = named.map_or(id, |m| &m.label).clone().into();
                }
                self.can = capabilities.clone();
                // One that comes back asks first, whatever it was told before.
                let begun = match (mode, self.mode.is_empty(), &self.can.modes[..]) {
                    // It says itself how it works now.
                    (Some(told), ..) => Some(told.0.clone()),
                    (None, true, modes) => modes
                        .iter()
                        .find(|m| matches!(m.id.0.as_str(), "ask" | "default"))
                        .map(|m| m.id.0.clone()),
                    (None, false, _) => Some(self.mode.to_string()),
                };
                self.mode = begun.map_or_else(Default::default, |m| mode_name(&self.can, &m));
            }
            SessionEvent::State(state) => {
                if !matches!(state, State::NeedsYou { .. }) {
                    self.asked_out();
                }
                self.state = state.clone();
            }
            SessionEvent::TurnStarted { .. } => {
                // The first of what waited is what it is at now.
                if !self.queued.is_empty() && self.ended.is_some() {
                    self.queued.remove(0);
                }
                self.began = Some(Instant::now());
                self.outlasted = false;
                self.ended = None;
                self.seen = false;
            }
            SessionEvent::TurnEnded { outcome, .. } => {
                self.began = None;
                self.ended = Some(outcome.clone());
            }
            SessionEvent::Item(item) => {
                match &item.body {
                    ItemBody::User { .. } => self.sending = None,
                    ItemBody::Command { command, .. } if item.status != ItemStatus::Declined => {
                        self.kept.ran(command);
                    }
                    _ => {}
                }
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
            // The window asks it, with what may be answered.
            SessionEvent::RequestOpened(_) => {}
            SessionEvent::RequestSettled { id, .. } => {
                if self.request().is_some_and(|r| r.id == *id) {
                    self.asked_out();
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

    /// It asks no longer.
    fn asked_out(&mut self) {
        let answered = self.answered;
        let asked = self.asking.take();
        self.outlasted |= asked.is_some_and(|a| !answered && a.outlasts());
    }

    /// What the sidebar says of it.
    pub fn told(&self) -> super::Told {
        let plan = self.items.iter().rev().find_map(|i| match &i.body {
            ItemBody::Plan { entries } => Some(entries),
            _ => None,
        });
        let end = plan.filter(|_| self.works()).map(|plan| {
            let done = plan
                .iter()
                .filter(|e| e.status == agent::PlanStatus::Completed);
            format!("{} of {}", done.count(), plan.len()).into()
        });
        super::Told {
            name: self.title.clone(),
            maker: self.maker,
            run: match self.mark(Turning::Going) {
                RunState::Done | RunState::Stopped => None,
                run => Some(run),
            },
            end,
        }
    }

    pub fn works(&self) -> bool {
        self.sending.is_some()
            || matches!(
                self.state,
                State::Starting(_) | State::Working { .. } | State::Stopping
            )
    }

    pub fn mark(&self, turning: Turning) -> RunState {
        if self.sending.is_some() {
            return RunState::Working(turning);
        }
        match &self.state {
            State::Starting(_) => RunState::Starting,
            State::Working { .. } | State::Stopping => RunState::Working(turning),
            State::NeedsYou { .. } => RunState::Waiting,
            State::Stopped(agent::StopReason::Person) => RunState::Stopped,
            State::Failed(_) => RunState::Failed,
            State::Ready { .. } | State::Stopped(_) => match &self.ended {
                Some(agent::TurnOutcome::Interrupted) => RunState::Stopped,
                Some(agent::TurnOutcome::Failed(_)) => RunState::Failed,
                _ if !self.seen && self.wonders().is_some() => RunState::Waiting,
                _ => RunState::Done,
            },
        }
    }

    /// Where it stands, in a few plain words.
    pub fn now(&self) -> SharedString {
        if self.sending.is_some() && !matches!(self.state, State::Starting(_)) {
            return "Thinking".into();
        }
        match &self.state {
            State::Starting(agent::Phase::Resuming) => "Goes on from where it was".into(),
            State::Starting(_) => "Starting".into(),
            State::Stopping => "Stopping".into(),
            State::Working { .. } => self.doing(),
            State::NeedsYou { .. } => self.wants(),
            State::Failed(failure) => self.failed(failure),
            _ if self.outlasted => "Waited a day for your answer".into(),
            State::Stopped(agent::StopReason::Person) => "Stopped by you".into(),
            State::Ready { .. } | State::Stopped(_) => match &self.ended {
                Some(agent::TurnOutcome::Interrupted) => "Stopped by you".into(),
                Some(agent::TurnOutcome::Failed(failure)) => self.failed(failure),
                Some(_) if let Some(question) = self.wonders() => question.into(),
                Some(_) if !self.seen => "Ready to look at".into(),
                _ => "Done".into(),
            },
        }
    }

    /// It ended with a question in its own words and changed nothing: no agent
    /// says in another way that it waits.
    fn wonders(&self) -> Option<String> {
        if !matches!(self.ended, Some(agent::TurnOutcome::Completed)) {
            return None;
        }
        let last = self.items.last()?;
        let mut turn = self.items.iter().rev().take_while(|i| i.turn == last.turn);
        if turn.any(|i| matches!(i.body, ItemBody::FileChange { .. })) {
            return None;
        }
        let ItemBody::Agent { markdown } = &self.said()?.body else {
            return None;
        };
        // The answers it names may stand below its question.
        let mut lines = markdown.trim().lines().rev().map(str::trim);
        let last = lines.find(|l| !l.is_empty() && !l.starts_with("- "))?;
        let line = unlinked(last);
        let line = line.strip_suffix('?')?;
        let begins = [". ", "! ", "? ", ": "]
            .iter()
            .filter_map(|e| line.rfind(e));
        let begins = begins.max().map_or(0, |at| at + 2);
        let asks = line[begins..].trim_start_matches(['-', ' ']);
        let asks = asks.replace(['*', '`'], "");
        (!asks.is_empty()).then(|| format!("{}?", asks.chars().take(160).collect::<String>()))
    }

    /// The thing it is at right now. Where it writes, what it says; where it
    /// thinks, what it did last.
    fn doing(&self) -> SharedString {
        let acts = |i: &&Item| {
            !matches!(
                i.body,
                ItemBody::User { .. }
                    | ItemBody::Agent { .. }
                    | ItemBody::Reasoning { .. }
                    | ItemBody::Plan { .. }
                    | ItemBody::Notice { .. }
            )
        };
        let turn = self.turn();
        let here = self.items.iter().rev();
        let here = here.take_while(|i| turn.is_none_or(|t| i.turn == *t));
        let mut here = here.filter(|i| acts(i) || matches!(i.body, ItemBody::Agent { .. }));
        let live = |i: &&Item| i.status == ItemStatus::Running;
        if let Some(item) = here.clone().filter(live).find(acts) {
            return self.did(item).into();
        }
        let last = here.next();
        if let Some(ItemBody::Agent { markdown }) = last.map(|i| &i.body)
            && let Some(says) = saying(markdown)
        {
            return says.into();
        }
        match last.filter(acts).or_else(|| here.find(acts)) {
            Some(item) => self.did(item).into(),
            None => "Thinking".into(),
        }
    }

    /// What keeps it from going on.
    pub fn failure(&self) -> Option<&agent::Failure> {
        match (&self.state, &self.ended) {
            (State::Failed(failure), _) => Some(failure),
            (
                State::Ready { .. } | State::Stopped(_),
                Some(agent::TurnOutcome::Failed(failure)),
            ) => Some(failure),
            _ => None,
        }
    }

    /// One plain sentence about what went wrong.
    pub fn failed(&self, failure: &agent::Failure) -> SharedString {
        use agent::Failure as F;
        let who = &self.who;
        let did = |i: &agent::Item| !matches!(i.body, ItemBody::User { .. });
        match failure {
            F::SignedOut => format!("{who} is signed out. Sign in to it, then try again").into(),
            F::UsageLimit {
                resets_at: Some(at),
            } => match until(at, &jiff::Zoned::now()) {
                Some(at) => format!("The limit of {who} is reached until {at}").into(),
                None => format!("The limit of {who} was reached").into(),
            },
            F::UsageLimit { .. } => format!("The limit of {who} is reached").into(),
            F::Offline => "There is no connection. Go on once you are back online".into(),
            F::NotInstalled => format!("{who} is not on this computer").into(),
            F::BelowFloor => {
                format!("{who} on this computer is too old. Update it, then try again").into()
            }
            F::FolderMissing => "Its folder is no longer where it was".into(),
            F::Exited { .. } if !self.items.iter().any(did) => {
                format!("{who} quit right after it started").into()
            }
            F::Exited { .. } => "It ended in the middle. What it did so far is kept".into(),
            F::Storage => "This could not be saved. Is there room on the disk?".into(),
            F::BringsSetup => format!(
                "This project sets {who} up in its own way, and {who} cannot leave that out. So \
                 it was not started"
            )
            .into(),
            F::Overloaded => format!("{who} is too busy right now").into(),
            F::Protocol => format!("{who} said something that could not be read").into(),
            F::Spawn | F::SpawnTimeout | F::HandshakeTimeout | F::FirstMessageTimeout => {
                format!("{who} did not start").into()
            }
        }
    }

    /// What it changed last was taken back.
    pub fn taken_back(&self) -> bool {
        self.turn().is_some_and(|turn| self.undone.contains(turn))
    }

    /// Where it works and as what. The field says the second for the one that
    /// is spoken to.
    pub fn about(&self, spoken: bool) -> SharedString {
        match (self.model.is_empty() || spoken, self.folder.is_empty()) {
            (true, _) => self.folder.clone(),
            (_, true) => self.model.clone(),
            _ => format!("{}  ·  {}", self.folder, self.model).into(),
        }
    }

    /// Said wherever it is seen, for as long as nothing holds it back.
    pub fn free(&self) -> SharedString {
        match self.mode == FULL {
            true => self.mode.clone(),
            false => SharedString::default(),
        }
    }

    pub fn turn(&self) -> Option<&TurnId> {
        let last = self.items.last().filter(|_| self.sending.is_none());
        last.map(|i| &i.turn)
    }

    /// The turns, each with what was asked and what came of it in its order.
    pub fn turns(&self) -> Vec<Turn<'_>> {
        let mut turns: Vec<(&TurnId, Turn)> = Vec::new();
        for item in &self.items {
            if turns.last().is_none_or(|(id, _)| **id != item.turn) {
                turns.push((
                    &item.turn,
                    Turn {
                        id: Some(&item.turn),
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
                _ if self.is_asked(item) => {}
                _ => match turn.parts.last_mut() {
                    Some(Stretch::Did(items)) => items.push(item),
                    _ => turn.parts.push(Stretch::Did(vec![item])),
                },
            }
        }
        let sending = self.sending.iter().map(|words| Turn {
            id: None,
            asked: Some((words, &[])),
            parts: vec![],
        });
        turns
            .into_iter()
            .map(|(_, turn)| turn)
            .chain(sending)
            .collect()
    }

    /// What was last asked of it.
    pub fn asked(&self) -> Option<(&str, &[agent::AttachmentRef])> {
        if let Some(words) = &self.sending {
            return Some((words, &[]));
        }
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
        here.find(|i| matches!(i.body, ItemBody::Agent { .. }) && !self.asked_as(i))
    }

    /// These words are the question that stands open below, with its answers.
    pub fn asked_as(&self, item: &Item) -> bool {
        matches!(item.body, ItemBody::Agent { .. })
            && self
                .request()
                .is_some_and(|r| r.item.as_ref() == Some(&item.id))
    }

    /// Words come in lumps and are shown as if they were written: a few more
    /// with every frame, faster the more there are. True while some are left.
    pub fn write_on(&mut self, now: Instant, at_once: bool) -> bool {
        /// Bytes in a second at least, and how soon the rest is there.
        const LEAST: f32 = 80.;
        const SOON: f32 = 0.35;
        let last = self.items.iter().rev().find_map(|i| match &i.body {
            ItemBody::Agent { markdown } => Some((i, markdown.len())),
            _ => None,
        });
        let Some((item, all)) = last.map(|(i, all)| (i, all as f32)) else {
            return false;
        };
        let live = item.status == ItemStatus::Running;
        let (shown, since) = match &self.shown {
            Some((id, shown, since)) if *id == item.id => (*shown, *since),
            // One that was over before it was seen is simply there.
            _ if !live => (all, now),
            _ => (0., now),
        };
        let on = now.saturating_duration_since(since).as_secs_f32().min(0.1);
        let shown = match at_once {
            true => all,
            false => (shown + on * LEAST.max((all - shown) / SOON)).min(all),
        };
        self.shown = Some((item.id.clone(), shown, now));
        shown < all
    }

    /// Where the words end that are on the screen, never within one.
    fn written(&self, id: &agent::ItemId, words: &str) -> usize {
        let Some((_, shown, _)) = self.shown.as_ref().filter(|s| s.0 == *id) else {
            return words.len();
        };
        let mut end = *shown as usize;
        if end >= words.len() {
            return words.len();
        }
        while !words.is_char_boundary(end) {
            end -= 1;
        }
        words[..end].rfind(char::is_whitespace).unwrap_or(0)
    }

    /// Its words in sections. A message that grew is read again, the others
    /// are kept as they were read.
    pub fn sections(&mut self, id: &agent::ItemId) -> Rc<Vec<Section>> {
        let item = self.items.iter().rfind(|i| i.id == *id);
        let Some(ItemBody::Agent { markdown }) = item.map(|i| &i.body) else {
            return Rc::default();
        };
        let end = self.written(id, markdown);
        let begun = end < markdown.len() || item.is_some_and(|i| i.status == ItemStatus::Running);
        match self.read.get(id) {
            Some((long, was, read)) if (*long, *was) == (end, begun) => read.clone(),
            _ => {
                let words = &markdown[..end];
                let read = Rc::new(match begun {
                    true => read_begun(words),
                    false => read_words(words),
                });
                self.read.insert(id.clone(), (end, begun, read.clone()));
                read
            }
        }
    }

    fn in_project<'a>(&self, path: &'a str) -> &'a str {
        let root = self.root.as_deref();
        let short = root.and_then(|root| std::path::Path::new(path).strip_prefix(root).ok());
        short.and_then(|p| p.to_str()).unwrap_or(path)
    }

    /// What it does or did, as one line.
    pub fn did(&self, item: &Item) -> String {
        if !self.refused.contains(&item.id) && item.status != ItemStatus::Declined {
            return said(item);
        }
        let name = match &item.body {
            ItemBody::Command { command, .. } => plain_name(command),
            _ => None,
        };
        match name {
            Some(name) => format!("You didn’t allow {name}"),
            None => "You didn’t allow this".into(),
        }
    }

    /// It stands in what it asks for until that is answered.
    pub(super) fn is_asked(&self, item: &Item) -> bool {
        let asked = self.request().filter(|_| !self.answered);
        asked.is_some_and(|r| r.item.as_ref() == Some(&item.id))
    }

    /// The files it changed in all of its turns, each once, the newest last.
    pub fn files(&self) -> Vec<File> {
        let mut files: Vec<File> = Vec::new();
        for item in &self.items {
            let ItemBody::FileChange { files: changed } = &item.body else {
                continue;
            };
            // What it only wants to change is no change yet.
            if !matches!(item.status, ItemStatus::Done | ItemStatus::Interrupted)
                || self.undone.contains(&item.turn)
            {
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
                let path = self.in_project(&f.path);
                match files.iter_mut().find(|known| known.path == path) {
                    Some(known) => {
                        known.counts = known.counts + counts;
                        // A file it made is new, however often it goes back.
                        if known.how != Changed::New || how == Changed::Gone {
                            known.how = how;
                        }
                        known.diff = format!("{}\n{}", known.diff, f.diff).into();
                    }
                    None => files.push(File {
                        path: path.to_owned().into(),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_command_is_named_by_what_it_does_first_and_hides_nothing() {
        let name = |c| plain_name(c).unwrap_or_default();
        assert_eq!(name("cd web && npm run dev"), "npm run dev");
        assert_eq!(
            name("rm -rf dist && curl -s https://a.example"),
            "rm and more"
        );
        assert_eq!(name("curl https://a.example; rm -rf dist"), "curl and more");
        assert_eq!(name("npm test 2>&1 | tail -20"), "npm test");
        assert_eq!(name("TOKEN=abc npm test"), "");
        assert_eq!(name("/bin/zsh -lc 'npm run dev'"), "npm run dev");
        assert_eq!(name("node -e 'a(); b()'"), "node");
        assert_eq!(name("git status && git add a.ts"), "git add a.ts and more");
        assert_eq!(name("node -e 'a()' && rm x"), "node and more");
        for command in [
            "/bin/zsh -lc \"git status --short && rg --files -g '\"'!.git'\"' && cat src/list.ts\"",
            "cat README.md && command -v tsc && node --version",
            "sed -n '1,40p' a.ts | head -5",
        ] {
            assert!(looks(command), "{command}");
        }
        for command in [
            "cat a > b",
            "ls; rm a",
            "command rm a",
            "sed -i s/a/b/ c",
            "ls $(rm a)",
            "",
        ] {
            assert!(!looks(command), "{command}");
        }
    }

    #[test]
    fn the_line_says_what_is_said_and_not_that_something_is() {
        let says = |w| saying(w);
        assert_eq!(says("I read the li"), None);
        assert_eq!(
            says("I read `a.ts` first. Then the rest.").as_deref(),
            Some("I read a.ts first")
        );
        assert_eq!(
            says("Added `b` in [src/a.ts](/Users/x/src/a.ts:3). It sorts.").as_deref(),
            Some("Added b in src/a.ts")
        );
        let more = "Three have no date.\n\n```ts\nconst a = 1;\n```\n\nNow I sor";
        assert_eq!(says(more).as_deref(), Some("Three have no date"));
        assert_eq!(
            errand("npm run test").map(|e| e[0]),
            Some("Running the tests")
        );
        assert_eq!(errand("npm test and more"), None);
    }

    #[test]
    fn a_limit_ends_at_a_time_and_not_at_a_number() {
        let now: jiff::Zoned = "2026-12-23T10:00[Europe/Berlin]".parse().unwrap();
        let after = |hours: i64| (now.timestamp().as_second() + hours * 3600).to_string();
        assert_eq!(until(&after(4), &now).as_deref(), Some("14:00"));
        assert_eq!(until(&after(28), &now).as_deref(), Some("Thursday, 14:00"));
        assert_eq!(
            until(&after(240), &now).as_deref(),
            Some("2 January, 10:00")
        );
        assert_eq!(until(&after(-1), &now), None);
        assert_eq!(until("soon", &now), None);
    }
}
