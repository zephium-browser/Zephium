//! One piece of work of a coding agent, kept as it is told.

use gpui::SharedString;
use zephium_host::cards::outside::asks as commands;
use zephium_host::cards::outside::protocol::{
    self as agent, FileChangeKind, Item, ItemBody, ItemStatus, SessionEvent, State, TurnId,
};
use zephium_host::cards::outside::Feed;
use zephium_ui::maker::Maker;
use zephium_ui::parts::session::{Changed, Counts, DiffKind, DiffLine};
use zephium_ui::parts::{RunState, Turning};

use super::asks::Asking;
use super::pace::{Manner, Seen, Telling};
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

/// The mark of a program by the name it gave: that of who makes it where it is
/// known, and else its first letter.
pub(in crate::shell) fn maker_of(name: &str) -> Maker {
    let low = name.to_lowercase();
    let is = |all: &[&str]| all.iter().any(|w| low.contains(w));
    match () {
        _ if is(&["claude"]) => Maker::Anthropic,
        _ if is(&["codex", "chatgpt", "openai"]) => Maker::OpenAi,
        _ if is(&["gemini"]) => Maker::Google,
        _ => {
            let letter = name.chars().find(|c| c.is_alphanumeric());
            letter.map_or(Maker::Own, |c| {
                Maker::Letter(c.to_uppercase().next().unwrap_or(c))
            })
        }
    }
}

pub(super) fn capital(name: &str) -> SharedString {
    let mut letters = name.chars();
    let first = letters.next().into_iter().flat_map(char::to_uppercase);
    first.chain(letters).collect::<String>().into()
}

/// A page that shows itself to the person alone.
#[derive(Clone, PartialEq)]
pub(in crate::shell) struct Unread {
    pub page: CardId,
    pub title: SharedString,
    /// They let it be read, and it is.
    pub reads: bool,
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
    pub signs: super::SignsIn,
    /// The person answered, and it has not said yet that it heard.
    pub answered: bool,
    /// What it changed in its last turn can be taken back.
    pub undoes: bool,
    /// The turns of which the changes were taken back.
    pub undone: Vec<TurnId>,
    /// Its folder has a set-up of its own for this program. It stays off.
    pub brings: bool,
    pub copy: Copy,
    /// So many pages it was given are being read right now.
    pub reads: usize,
    /// Pages of which only the name could be given.
    pub unread: Vec<Unread>,
    /// What was said before this one went on.
    pub older: Vec<Item>,
    /// Where it serves a page, and the card that page is on.
    pub serves: Option<u16>,
    pub page: Option<CardId>,
    /// The card it began with, where it went on on others since.
    pub first: Option<CardId>,
    /// The subject it began in, until the store tells of its card.
    pub row: Option<crate::model::GroupId>,
    /// That page lies right beside it, and goes where it goes.
    pub beside: bool,
    /// It is no wider than this, where that page lies on a part of it.
    pub narrow: Option<f32>,
    /// It works in its own window and came in by itself.
    pub visitor: bool,
    pub began: Option<Instant>,
    pub used: Option<(u64, u64)>,
    /// What it says about itself beside the talk.
    pub(super) facts: Facts,
    /// Since when each thing it is at now goes on.
    pub since: HashMap<agent::ItemId, Instant>,
    /// What was read of each message, and how much of it is on the screen.
    said: HashMap<agent::ItemId, Telling>,
    /// Counts up with everything that is told.
    pub count: u64,
}

/// What a program says about itself beside the talk.
#[derive(Default)]
pub(super) struct Facts {
    /// The windows of the person's own plan with its maker.
    pub limits: Vec<agent::Limit>,
    /// What it can be told with a slash.
    pub offers: Vec<agent::Offer>,
    pub branch: Option<SharedString>,
    pub pictures: HashMap<agent::ItemId, Vec<agent::Picture>>,
    /// Where the talk stood after each turn, to go back to.
    pub points: Vec<(TurnId, String)>,
    /// So many tokens the last turn took, and how long.
    pub spent: Option<(u64, Option<u64>)>,
}

impl Facts {
    fn take(&mut self, known: &agent::Known) {
        use agent::Known as K;
        match known {
            K::Spent {
                input,
                output,
                duration_ms,
                ..
            } => self.spent = Some((input + output, *duration_ms)),
            K::Limits(limits) => self.limits = limits.clone(),
            K::Offered(offers) => self.offers = offers.clone(),
            K::Folder { branch, .. } => self.branch = branch.clone().map(Into::into),
            K::Pictures { item, pictures } => {
                self.pictures.insert(item.clone(), pictures.clone());
            }
            K::Point { turn, point } => {
                self.points.retain(|(known, _)| known != turn);
                self.points.push((turn.clone(), point.clone()));
            }
            K::Compacted => {}
        }
    }
}

/// Where the changes of one stand that works in a copy of its own.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(in crate::shell) enum Copy {
    /// It works in the folder itself.
    #[default]
    None,
    Making,
    /// What it changed is only in the copy.
    Apart,
    Joining,
    /// It is in the folder.
    In,
    /// Why it did not get there.
    Held(SharedString),
}

/// What it found when it looked over its own changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Checked {
    /// Nothing that everybody knows as a check ran since the last change.
    Not,
    Passed(&'static str),
    Failed(&'static str),
    /// How it ended was not told.
    Ran(&'static str),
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
        crate::shell::display_path(folder)
            .trim_end_matches(['/', '\\'])
            .to_owned()
            .into()
    }
    /// It is looked at and not read.
    pub fn shows(&self) -> bool {
        let end = self.language().to_lowercase();
        matches!(end.as_str(), "html" | "htm" | "svg" | "css")
    }
    /// It says how something works, and is not a test of it nor made from it.
    fn matters(&self) -> bool {
        let path = self.path.to_lowercase();
        let name = path.rsplit('/').next().unwrap_or_default();
        !["test", "spec", "fixture", "snap"]
            .iter()
            .any(|t| path.contains(t))
            && ![".lock", ".md", ".txt", ".min.js", ".map"]
                .iter()
                .any(|e| name.ends_with(e))
            && !matches!(
                name,
                "package-lock.json" | "pnpm-lock.yaml" | "package.json"
            )
    }
    /// The stretch of it that says most of what is different, in at most so
    /// many lines.
    fn stretch(&self, most: usize) -> Vec<DiffLine> {
        let changed = |l: &DiffLine| matches!(l.kind, DiffKind::Added | DiffKind::Removed);
        let lines = super::diff::read(&self.diff);
        let mut best: &[DiffLine] = &[];
        for part in lines.split(|l| l.kind == DiffKind::Gap) {
            let runs = part.split(|l| !changed(l)).filter(|r| !r.is_empty());
            for run in runs {
                // What was put in the place of something says the most.
                let worth = |r: &[DiffLine]| {
                    let both = [DiffKind::Added, DiffKind::Removed];
                    let both = both.iter().all(|k| r.iter().any(|l| l.kind == *k));
                    (both, r.len())
                };
                if worth(run) > worth(best) {
                    best = run;
                }
            }
        }
        let mut best: Vec<_> = best.iter().take(most).cloned().collect();
        // How deep it lies in the file says nothing on its own.
        let deep = |l: &DiffLine| l.words.len() - l.words.trim_start_matches(' ').len();
        let written = best.iter().filter(|l| !l.words.trim().is_empty());
        let deep = written.map(deep).min().unwrap_or_default();
        for line in &mut best {
            line.words = line.words.get(deep..).unwrap_or_default().to_owned().into();
            for mark in &mut line.marked {
                *mark = mark.start.saturating_sub(deep)..mark.end.saturating_sub(deep);
            }
        }
        best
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
        ItemBody::Tool {
            server: Some(server),
            name,
            input,
            ..
        } if server == super::visits::HERE => {
            return match (name.as_str(), item.status == ItemStatus::Running) {
                ("webfetch", true) => format!("Reading {input}"),
                ("webfetch", false) => format!("Read {input}"),
                _ => name.clone(),
            }
        }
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

/// How a look over what was made came out: well, not well, or untold.
type Check = [&'static str; 3];
const TESTED: Check = [
    "The tests passed",
    "The tests did not pass",
    "It ran the tests",
];
const BUILT: Check = ["It builds", "It could not be built", "It was built"];
const LOOKED_OVER: Check = [
    "The check found nothing",
    "The check found something",
    "It checked the code",
];

/// One command that everybody knows as a look over what was made.
fn check(command: &str) -> Option<&'static Check> {
    Some(match errand(&plain_name(command)?)?[0] {
        "Running the tests" => &TESTED,
        "Building it" => &BUILT,
        _ => &LOOKED_OVER,
    })
}

/// Whether how a line of commands ended is how its check did. In a pipe, or
/// where something comes after it, only the last of them tells.
fn tells(command: &str) -> bool {
    let command = commands::inner(command).unwrap_or_else(|| command.to_owned());
    let mut quote = None;
    let bare: String = command
        .chars()
        .filter(|c| {
            match (quote, c) {
                (Some(q), c) if q == *c => quote = None,
                (None, '\'' | '"') => quote = Some(*c),
                (None, _) => return true,
                _ => {}
            }
            false
        })
        .collect();
    let bare = bare.trim_end_matches([';', '\n', ' ']);
    !bare.contains(['|', ';', '\n']) && !bare.ends_with('&')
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
        let line = &agent::unlinked(p.lines().next()?);
        let ends = line
            .match_indices(['.', '!', '?', ':'])
            .map(|(at, _)| at + 1);
        let mut ends = ends.filter(|at| line[*at..].starts_with(' ') || *at == line.len());
        ends.next().map(|at| line[..at].to_owned())
    })?;
    let said = said.trim_end_matches(['.', ':']).replace(['*', '`'], "");
    Some(said.chars().take(96).collect())
}

/// A row of the talk, by the place of what it shows among all that was told.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::shell) enum Row {
    /// Its folder has a set-up of its own.
    Brings,
    Asked(usize),
    /// One part of what it said.
    Said(usize, usize),
    /// What was done between two things that were said, from the first to
    /// the last.
    Did(usize, usize),
    /// A helper it sent, with what that one does.
    Helper(usize),
    Plan(usize),
    Notice(usize),
    /// What was changed in the turn above was taken back.
    Undone(usize),
    /// Said to it, and it has not heard yet.
    Sending,
    /// What it asks, or what went wrong.
    Asks,
    /// What can be done with it, and what waits for it.
    After,
    /// That it goes on, while it tells nothing.
    Works,
    /// The files it changed, and the page it serves.
    Changed,
}

impl Row {
    /// What it shows first, where it shows something that was told.
    pub fn item(self) -> Option<usize> {
        match self {
            Self::Asked(n)
            | Self::Said(n, _)
            | Self::Did(n, _)
            | Self::Helper(n)
            | Self::Plan(n)
            | Self::Notice(n)
            | Self::Undone(n) => Some(n),
            Self::Brings => None,
            Self::Sending | Self::Asks | Self::After | Self::Works | Self::Changed => {
                Some(usize::MAX)
            }
        }
    }
}

/// It said this itself. What its helpers say is told to it, not here.
fn is_said(item: &Item) -> bool {
    matches!(item.body, ItemBody::Agent { .. }) && item.parent.is_none()
}

const FULL: &str = "Full access";

/// How a way of working is called. The usual ones have the same plain name for
/// every maker.
/// How thorough it can be told to be follows from the model it takes.
pub(super) fn fits(can: &mut agent::Capabilities, model: Option<&String>) {
    let chosen = can.models.iter().find(|m| Some(&m.id) == model);
    if let Some(own) = chosen.filter(|m| !m.efforts.is_empty()) {
        can.efforts = own.efforts.clone();
    }
}

/// What a program calls the model it takes by itself.
const USUAL: &str = "default";

/// One model as a person looks for it.
#[derive(Debug, PartialEq)]
pub(super) struct Listed {
    pub id: String,
    pub name: SharedString,
    pub about: Option<SharedString>,
    /// A newer one of its kind is there.
    pub older: bool,
}

/// What a program can take, each once: the one it takes by itself first, and
/// those a newer one took the place of last.
pub(super) fn listed(models: &[agent::ModelChoice]) -> Vec<Listed> {
    let (usual, others): (Vec<_>, Vec<_>) = models.iter().partition(|m| m.id == USUAL);
    let mut all: Vec<Listed> = vec![];
    for model in usual.into_iter().chain(others) {
        let name = called(model);
        if all.iter().any(|known| known.name == *name) {
            continue;
        }
        let about = match behind(model) {
            Some(_) => model.about.split_once(" · ").map_or("", |(_, about)| about),
            None => &model.about,
        };
        let about = about.trim().trim_end_matches('.');
        all.push(Listed {
            id: model.id.clone(),
            name: name.to_owned().into(),
            about: (!about.is_empty()).then(|| about.to_owned().into()),
            older: false,
        });
    }
    let kinds: Vec<_> = all.iter().map(|one| kind(&one.name)).collect();
    for (one, (of, which)) in all.iter_mut().zip(&kinds) {
        one.older = kinds
            .iter()
            .any(|(kind, newer)| kind == of && newer > which);
    }
    all.sort_by_key(|one| one.older);
    all
}

/// What it is of, and which one of those: "Opus 4.6" is the 4.6 of Opus.
fn kind(name: &str) -> (String, Vec<u32>) {
    let (mut of, mut which) = (String::new(), vec![]);
    for word in name.split([' ', '-']) {
        let numbers: Result<Vec<u32>, _> = word.split('.').map(str::parse).collect();
        match numbers {
            Ok(numbers) if which.is_empty() => which = numbers,
            _ => {
                of.push_str(&word.to_lowercase());
                of.push(' ');
            }
        }
    }
    (of, which)
}

/// Its name with which one it is, wherever its program says that.
fn called(model: &agent::ModelChoice) -> &str {
    let label = model.label.trim();
    let numbered = |name: &str| name.contains(|c: char| c.is_ascii_digit());
    match behind(model) {
        Some(name) if model.id == USUAL || !numbered(label) && name.starts_with(label) => name,
        _ => label,
    }
}

/// The model behind one that only stands for another, as its maker says it:
/// "Opus 4.6 · For most work".
fn behind(model: &agent::ModelChoice) -> Option<&str> {
    let (name, _) = model.about.split_once(" · ")?;
    (name.len() <= 32).then_some(name)
}

/// What a model is called. Never the name programs know it by.
pub(super) fn model_name(can: &agent::Capabilities, id: &str) -> SharedString {
    match can.models.iter().find(|m| m.id == id) {
        Some(m) if !called(m).is_empty() => called(m).to_owned().into(),
        _ => spoken(id).into(),
    }
}

/// A name for programs as a person would say it: "maker/opus-4-6-20260205"
/// is Opus 4.6.
pub(in crate::shell) fn spoken(id: &str) -> String {
    let id = id.rsplit('/').next().unwrap_or(id);
    let id = id.split(['[', ':', '@']).next().unwrap_or(id);
    let mut said = String::new();
    let mut number = false;
    for word in id.split(['-', '_']).filter(|w| !w.is_empty()) {
        let digits = word.bytes().all(|b| b.is_ascii_digit());
        // The day it came out.
        if word == "claude" || digits && word.len() >= 6 {
            continue;
        }
        match (said.is_empty(), number && digits) {
            (true, _) => {}
            (_, true) => said.push('.'),
            _ => said.push(' '),
        }
        number = word.bytes().any(|b| b.is_ascii_digit());
        // What nobody can say as a word is said letter by letter.
        match !word.contains(['a', 'e', 'i', 'o', 'u', 'y']) && !number {
            true => said.push_str(&word.to_uppercase()),
            false => said.push_str(&capital(word)),
        }
    }
    said
}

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
            copy: Copy::None,
            reads: 0,
            unread: vec![],
            sending: None,
            signs: Default::default(),
            older: vec![],
            serves: None,
            page: None,
            first: None,
            row: None,
            beside: false,
            narrow: None,
            visitor: false,
            began: None,
            used: None,
            facts: Facts::default(),
            since: HashMap::new(),
            said: HashMap::new(),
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
        self.said.clear();
        self.write_on(Instant::now(), Manner::Now);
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
            self.said.clear();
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
                self.model = model_name(&self.can, id);
                fits(&mut self.can, Some(id));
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
                    self.model = model_name(capabilities, id);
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
                    Some(n) if self.items[n].rev <= item.rev => {
                        // Told once more in full, it may say something else.
                        if let (ItemBody::Agent { markdown: was }, ItemBody::Agent { markdown }) =
                            (&self.items[n].body, &item.body)
                            && !markdown.starts_with(was.as_str())
                            && let Some(said) = self.said.get_mut(&item.id)
                        {
                            said.anew();
                        }
                        self.items[n] = item.clone();
                    }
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
            SessionEvent::Known(known) => {
                // How full it is, it says anew with its next turn.
                if matches!(known, agent::Known::Compacted) {
                    self.used = None;
                }
                self.facts.take(known);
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
            plainly: self.plainly(),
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
            // That is for the person to do, and nothing went wrong.
            State::Failed(agent::Failure::SignedOut) => RunState::Waiting,
            State::Failed(_) => RunState::Failed,
            State::Ready { .. } | State::Stopped(_) => match &self.ended {
                Some(agent::TurnOutcome::Interrupted) => RunState::Stopped,
                Some(agent::TurnOutcome::Failed(agent::Failure::SignedOut)) => RunState::Waiting,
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
        let line = agent::unlinked(last);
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
        let here = self.items.iter().rev().filter(|i| i.parent.is_none());
        let here = here.take_while(|i| turn.is_none_or(|t| i.turn == *t));
        let mut here = here.filter(|i| acts(i) || is_said(i));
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
        if self.visitor {
            return "It stopped before this was done".into();
        }
        match failure {
            F::SignedOut => match self.signs {
                SignsIn::No => format!("{who} is signed out").into(),
                SignsIn::Now => format!(
                    "Sign in to {who} in the page that came up. It goes on by itself after that"
                )
                .into(),
                SignsIn::Long(Some(command)) => format!(
                    "Sign in to {who} in the page that came up. If there is none, “{command}” in a terminal does the same"
                )
                .into(),
                SignsIn::Long(None) => format!("Still waiting for the sign-in to {who}").into(),
                SignsIn::Failed(None) => format!("The sign-in to {who} did not finish").into(),
                SignsIn::Failed(Some(command)) => format!(
                    "Sign in to {who} in a terminal with “{command}”, then try again"
                )
                .into(),
            },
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

    /// The folder it works for with its branch, and that it does so apart
    /// from it.
    pub fn place(&self) -> SharedString {
        match (&self.copy, &self.facts.branch) {
            (Copy::None, None) => self.folder.clone(),
            (Copy::None, Some(branch)) => format!("{}  ·  {branch}", self.folder).into(),
            _ => format!("{}, in its own copy", self.folder).into(),
        }
    }

    /// What is left of the person's own plan with its maker: the window it is
    /// counted in, and how much of that is used.
    pub fn limits(&self) -> Vec<(SharedString, SharedString)> {
        let now = jiff::Zoned::now();
        let limits = self.facts.limits.iter().filter_map(|limit| {
            let used = limit.used_percent?;
            let name = match limit.window_minutes {
                Some(m) if m >= 2 * 1440 => format!("{} days", m / 1440),
                Some(m) if m >= 120 => format!("{} hours", m / 60),
                Some(m) => format!("{m} minutes"),
                None => limit.name.clone(),
            };
            let new = limit.resets_at.map(|at| at.to_string());
            let new = new.and_then(|at| until(&at, &now));
            let says = match new {
                Some(new) => format!("{used} % used, new {new}"),
                None => format!("{used} % used"),
            };
            Some((name.into(), says.into()))
        });
        limits.collect()
    }

    /// What its line is for now.
    pub fn hint(&self) -> SharedString {
        match (self.request(), self.works()) {
            (Some(r), _) if matches!(r.kind, agent::RequestKind::Question { .. }) => {
                "Or say it in your own words".into()
            }
            (Some(_), _) => "It waits for your answer first".into(),
            (None, true) => format!("Tell {} something while it works", self.who).into(),
            (None, false) => format!("What should {} do next?", self.who).into(),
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

    /// The first of what it said last, in plain words.
    pub fn last_words(&self) -> Option<SharedString> {
        let said = self.items.iter().rev().filter(|i| is_said(i));
        let said = said.into_iter().find_map(|i| match &i.body {
            ItemBody::Agent { markdown } => agent::first_words(markdown),
            _ => None,
        });
        said.map(Into::into)
    }

    /// What it said last in this turn.
    pub fn said(&self) -> Option<&Item> {
        let turn = self.turn()?;
        let mut here = self.items.iter().rev().take_while(|i| i.turn == *turn);
        here.find(|i| is_said(i) && !self.asked_as(i))
    }

    /// These words are the question that stands open below, with its answers.
    pub fn asked_as(&self, item: &Item) -> bool {
        matches!(item.body, ItemBody::Agent { .. })
            && self
                .request()
                .is_some_and(|r| r.item.as_ref() == Some(&item.id))
    }

    /// Brings the words it writes onto the screen, a few more with every
    /// frame. True while some are left.
    pub fn write_on(&mut self, now: Instant, manner: Manner) -> bool {
        let Some(item) = self.items.iter().rev().find(|i| is_said(i)) else {
            return false;
        };
        let ItemBody::Agent { markdown } = &item.body else {
            return false;
        };
        let over = item.status != ItemStatus::Running;
        // One that was over before it was seen is simply there.
        let manner = match self.said.contains_key(&item.id) || !over {
            true => manner,
            false => Manner::Now,
        };
        let said = self.said.entry(item.id.clone()).or_default();
        said.take(markdown, over);
        said.step(now, over, manner)
    }

    /// Reads the messages that nobody has read yet. They stand there in full.
    fn read(&mut self) {
        let last = self.items.iter().rposition(is_said);
        for (n, item) in self.items.iter().enumerate() {
            let ItemBody::Agent { markdown } = &item.body else {
                continue;
            };
            if Some(n) == last && self.said.contains_key(&item.id) {
                continue;
            }
            let said = self.said.entry(item.id.clone()).or_default();
            said.take(markdown, true);
            said.step(Instant::now(), true, Manner::Now);
        }
    }

    /// What of its words is on the screen.
    pub fn seen(&self, id: &agent::ItemId) -> Option<Seen<'_>> {
        self.said.get(id).map(Telling::seen)
    }

    /// So many parts of what it writes now are on the screen.
    pub fn grown(&self) -> usize {
        let last = self.items.iter().rev().find(|i| is_said(i));
        let said = last.and_then(|i| self.said.get(&i.id));
        said.map_or(0, Telling::long)
    }

    /// Everything it was asked, said and did, row by row in its order.
    pub fn rows(&mut self) -> Vec<Row> {
        self.read();
        let mut rows = vec![];
        rows.extend(self.brings.then_some(Row::Brings));
        let mut turn: Option<&TurnId> = None;
        let mut plan = None;
        let undone = |turn: Option<&TurnId>| turn.is_some_and(|t| self.undone.contains(t));
        for (n, item) in self.items.iter().enumerate() {
            let begins = turn != Some(&item.turn);
            if begins {
                rows.extend(undone(turn).then_some(Row::Undone(n)));
                (turn, plan) = (Some(&item.turn), None);
            }
            if item.parent.is_some() {
                continue;
            }
            match &item.body {
                ItemBody::User { .. } => rows.push(Row::Asked(n)),
                ItemBody::Subagent { .. } => rows.push(Row::Helper(n)),
                ItemBody::Agent { .. } if self.asked_as(item) => {}
                ItemBody::Agent { .. } => {
                    let long = self.said.get(&item.id).map_or(0, Telling::long);
                    rows.extend((0..long).map(|part| Row::Said(n, part)));
                }
                // A plan stands once in a turn, as it is now.
                ItemBody::Plan { .. } => match plan {
                    Some(at) => rows[at] = Row::Plan(n),
                    None => {
                        plan = Some(rows.len());
                        rows.push(Row::Plan(n));
                    }
                },
                ItemBody::Notice { .. } => rows.push(Row::Notice(n)),
                ItemBody::Reasoning { .. } => {}
                _ if self.is_asked(item) => {}
                _ => match rows.last_mut() {
                    Some(Row::Did(_, last)) if !begins => *last = n,
                    _ => rows.push(Row::Did(n, n)),
                },
            }
        }
        rows.extend(undone(turn).then_some(Row::Undone(self.items.len())));
        rows.extend(self.sending.is_some().then_some(Row::Sending));
        rows
    }

    /// What was done from the `first` to the `last` thing.
    pub fn stretch(&self, first: usize, last: usize) -> Vec<&Item> {
        let all = self.items.get(first..=last).unwrap_or_default().iter();
        let own = all.filter(|i| i.parent.is_none());
        own.filter(|i| !matches!(i.body, ItemBody::Reasoning { .. }) && !self.is_asked(i))
            .collect()
    }

    /// What the helper that began with `n` did, and what it said last.
    pub fn helped(&self, n: usize) -> (Vec<&Item>, Option<&Item>) {
        let Some(helper) = self.items.get(n) else {
            return (vec![], None);
        };
        let under = self.items[n..].iter();
        let under = under.filter(|i| i.parent.as_deref() == Some(&helper.id));
        let (said, did): (Vec<_>, Vec<_>) = under
            .filter(|i| !matches!(i.body, ItemBody::Reasoning { .. } | ItemBody::User { .. }))
            .partition(|i| matches!(i.body, ItemBody::Agent { .. }));
        (did, said.last().copied())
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

    /// What it found when it last looked over what it changed.
    pub(super) fn checked(&self) -> Checked {
        let since = |i: &&Item| !matches!(i.body, ItemBody::FileChange { .. });
        let mut known: Vec<&Check> = vec![];
        let mut found = Checked::Not;
        for item in self.items.iter().rev().take_while(since) {
            let ItemBody::Command {
                command, exit_code, ..
            } = &item.body
            else {
                continue;
            };
            let Some(check) = check(command).filter(|c| !known.contains(c)) else {
                continue;
            };
            let failed = item.status == ItemStatus::Failed || exit_code.is_some_and(|n| n != 0);
            let over = item.status == ItemStatus::Done;
            if failed {
                return Checked::Failed(check[1]);
            }
            if over {
                known.push(check);
                // The tests say more than that it can be built.
                if found == Checked::Not || check == &TESTED {
                    found = match tells(command) {
                        true => Checked::Passed(check[0]),
                        false => Checked::Ran(check[2]),
                    };
                }
            }
        }
        found
    }

    /// The lines that say most of what it changed, and which file they are of.
    pub(super) fn gist(&self, files: &[File], most: usize) -> Option<(usize, Vec<DiffLine>)> {
        let size = |f: &File| f.counts.added + f.counts.removed;
        let matters = files.iter().enumerate();
        let matters = matters.filter(|(_, f)| f.matters() && f.how == Changed::Different);
        let (at, file) = matters.max_by_key(|(_, f)| size(f))?;
        let lines = file.stretch(most);
        (!lines.is_empty()).then_some((at, lines))
    }

    /// The files that are there since it was asked this.
    pub fn born(&self, turn: &TurnId) -> HashSet<SharedString> {
        let own = self.items.iter().filter(|i| i.turn == *turn);
        let own = own.filter(|i| i.status == ItemStatus::Done);
        let files = own.filter_map(|i| match &i.body {
            ItemBody::FileChange { files } => Some(files),
            _ => None,
        });
        let new = files.flatten().filter(|f| f.kind == FileChangeKind::Add);
        new.map(|f| self.in_project(&f.path).to_owned().into())
            .collect()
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
    fn a_model_is_never_called_by_the_name_programs_know() {
        for (id, said) in [
            ("claude-opus-4-6-20260205", "Opus 4.6"),
            ("claude-haiku-4-5[1m]", "Haiku 4.5"),
            ("maker/gpt-6.2-sol", "GPT 6.2 Sol"),
            ("sonnet", "Sonnet"),
        ] {
            assert_eq!(model_name(&Default::default(), id), said);
        }
    }

    #[test]
    fn a_model_stands_once_and_an_older_one_behind_the_new() {
        let model = |id: &str, label: &str, about: &str| agent::ModelChoice {
            id: id.into(),
            label: label.into(),
            about: about.into(),
            efforts: vec![],
        };
        let all = [
            model("opus", "Opus 5.5", "Opus 5.5 · For complex work"),
            model("default", "Default", "Opus 5.5 · For complex work."),
            model("sonnet-5", "Sonnet 5", ""),
            model("haiku", "Haiku", "Haiku 5.5 · Fastest for quick answers"),
            model("haiku-4-5", "Haiku 4.5", "Fast"),
            model("sonnet", "Sonnet 5.5", "For most work"),
            model("sol", "GPT-6.2 Sol", ""),
            model("luna", "GPT-6 Luna", ""),
        ];
        let listed = listed(&all);
        let told = listed.iter().map(|l| (&*l.id, &*l.name, l.older));
        assert_eq!(
            told.collect::<Vec<_>>(),
            [
                ("default", "Opus 5.5", false),
                ("haiku", "Haiku 5.5", false),
                ("sonnet", "Sonnet 5.5", false),
                ("sol", "GPT-6.2 Sol", false),
                ("luna", "GPT-6 Luna", false),
                ("sonnet-5", "Sonnet 5", true),
                ("haiku-4-5", "Haiku 4.5", true),
            ]
        );
        assert_eq!(listed[0].about.as_deref(), Some("For complex work"));
        assert_eq!(
            listed[1].about.as_deref(),
            Some("Fastest for quick answers")
        );
    }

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
    fn what_was_checked_is_told_only_where_it_is_known() {
        use ItemStatus::{Done, Failed};
        let edit = ItemBody::FileChange { files: vec![] };
        let run = |command: &str| ItemBody::Command {
            command: command.into(),
            cwd: String::new(),
            exit_code: None,
            duration_ms: None,
            output_tail: String::new(),
        };
        let found = |all: Vec<(ItemBody, ItemStatus)>| {
            let mut work = Work::new(CardId::from(1), &agent::Provider::Codex, "a", "b");
            work.items = all
                .into_iter()
                .enumerate()
                .map(|(n, (body, status))| Item {
                    id: agent::ItemId(n.to_string()),
                    turn: TurnId("1".into()),
                    seq: n as u64,
                    rev: 0,
                    status,
                    body,
                    parent: None,
                })
                .collect();
            work.checked()
        };
        let passed = Checked::Passed("The tests passed");
        let bad = Checked::Failed("The tests did not pass");
        let before = (run("npm test"), Done);
        assert_eq!(
            found(vec![before.clone(), (edit.clone(), Done)]),
            Checked::Not
        );
        assert_eq!(found(vec![(edit.clone(), Done), before.clone()]), passed);
        // The one before the last run does not count any more.
        assert_eq!(
            found(vec![(run("npm test"), Failed), before.clone()]),
            passed
        );
        assert_eq!(found(vec![before.clone(), (run("npm test"), Failed)]), bad);
        assert_eq!(
            found(vec![
                (run("npm test"), Failed),
                (run("npm run build"), Done)
            ]),
            bad
        );
        assert_eq!(found(vec![before, (run("npm run build"), Done)]), passed);
        // Whoever counts the lines at the end always does well.
        assert_eq!(
            found(vec![(run("npm test 2>&1 | tail -20"), Done)]),
            Checked::Ran("It ran the tests")
        );
        assert_eq!(found(vec![(run("cat a.test.js"), Done)]), Checked::Not);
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
