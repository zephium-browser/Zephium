//! What it asks. What it would do is told by us, from the request itself.
//! What the agent says about it stands below, as its own words, for that may
//! be wrong. Nobody says yes to what cannot be seen.

use super::*;
use std::path::Path;
use zephium_host::cards::outside::asks::{self, About, Covers, Fact, Offer};
use zephium_host::cards::outside::protocol::{self as agent, OptionKind, Request, RequestKind};
use zephium_host::cards::outside::{PersonalAnswer, TaskQuestion};

/// How many lines of a command or a change are shown on the canvas.
const NEAR: usize = 10;
/// Signs in one line there, about.
const LINE: usize = 50;
/// The same of a change: it is said yes to where it stands, so more of it is
/// shown, also where the words have less room beside a page.
const CHANGE: usize = 14;
const SHORT: usize = 34;
/// A file with a longer way to it stands over its lines and not in the title.
const NAMED: usize = 60;

/// From how far it is read.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::shell) enum Reading {
    Far,
    Near,
    Whole,
}

/// A question in plain words, whoever puts it: a session in the middle of its
/// work, or a program about the task it was given. A person sees one kind.
#[derive(Clone)]
pub(in crate::shell) struct Question {
    pub words: SharedString,
    /// Each with what it means, where that is said.
    pub choices: Vec<(SharedString, SharedString)>,
}

/// What a person answered to one.
#[derive(Clone)]
pub(in crate::shell) enum Pick {
    Choice(usize),
    Words(String),
}

pub(in crate::shell) struct Asking {
    pub request: Request,
    asks: asks::Asks,
    /// What of it is shown on the canvas, before anything is cut off.
    near: String,
    /// It asks this in turn. None where it wants to do something.
    questions: Vec<Question>,
    picks: Vec<Pick>,
    since: Instant,
}

/// One command, whole, with what can be said to it from anywhere.
#[derive(Clone, PartialEq)]
pub(in crate::shell) struct Plainly {
    pub request: agent::RequestId,
    pub asks: SharedString,
    pub means: SharedString,
    /// The name, whether it is the usual one, and its place among what the
    /// program offers.
    pub answers: Vec<(SharedString, bool, usize)>,
}

pub(super) struct Told {
    pub title: SharedString,
    pub exact: SharedString,
    /// How many lines of it are left out here.
    pub more: usize,
    /// It is a change, line by line.
    pub change: bool,
    pub place: SharedString,
    pub facts: SharedString,
    /// The agent's own words about it.
    pub claims: SharedString,
    /// Its choices are answers in words, each with something to read.
    pub listed: bool,
}

pub(super) struct Choice {
    /// Its place among what the program offers.
    pub at: usize,
    pub name: SharedString,
    pub note: SharedString,
}

/// The place of a yes that is ours to keep, and not one of the program's.
const KEEP: usize = usize::MAX;

/// What the person said yes to for as long as this session is open.
#[derive(Default)]
pub(super) struct Kept {
    same: Vec<asks::Same>,
    /// It left its folder. The same words may mean something else there.
    roams: bool,
}

impl Kept {
    /// Something it runs.
    pub fn ran(&mut self, command: &str) {
        if !self.roams && asks::moves(command) {
            self.same.clear();
            self.roams = true;
        }
    }

    pub fn is_empty(&self) -> bool {
        self.same.is_empty()
    }

    pub fn forget(&mut self) {
        self.same.clear();
    }
}

impl Asking {
    /// Its plain yes to this one time.
    fn once(&self) -> Option<agent::Answer> {
        let mut each = self.request.options.iter();
        let once = each.find(|o| o.kind == OptionKind::AllowOnce)?;
        Some(agent::Answer::Option(once.native.clone()))
    }

    pub fn new(request: Request, project: Option<&Path>) -> Self {
        let questions = match &request.kind {
            RequestKind::Question { questions } => questions.iter().map(Question::of).collect(),
            _ => vec![],
        };
        let asks = asks::read(&request, project.unwrap_or(Path::new("")));
        let near = match asks.about {
            About::Files if rows(&asks.exact, SHORT) > CHANGE => only_changed(&asks.exact),
            _ => asks.exact.clone(),
        };
        Self {
            asks,
            near,
            request,
            questions,
            picks: vec![],
            since: Instant::now(),
        }
    }

    /// The question that waits for an answer now.
    fn question(&self) -> Option<&Question> {
        self.questions.get(self.picks.len())
    }

    /// What is to be said to it, once everything it asked is answered.
    pub fn picked(&mut self, pick: Pick) -> Option<agent::Answer> {
        self.question()?;
        self.picks.push(pick);
        let each = self.questions.iter().zip(&self.picks);
        let said = each.map(|(question, pick)| match pick {
            Pick::Choice(n) => question.choices.get(*n).map(|c| c.0.to_string()),
            Pick::Words(words) => Some(words.clone()),
        });
        let said = said.collect::<Option<Vec<_>>>()?;
        (said.len() == self.questions.len())
            .then(|| agent::Answer::Answers(said.into_iter().map(|a| vec![a]).collect()))
    }

    /// It has waited for as long as anybody lets it.
    pub fn outlasts(&self) -> bool {
        const DAY: Duration = Duration::from_secs(24 * 60 * 60 - 60);
        self.since.elapsed() >= DAY
    }

    pub fn settled(&self) -> bool {
        self.since.elapsed() >= zephium_ui::tokens::motion::settles()
    }

    /// Everything that is asked can be seen from here.
    fn seen(&self, reading: Reading) -> bool {
        match (reading, &self.request.kind) {
            (Reading::Whole, _) => true,
            (_, RequestKind::Question { .. }) => true,
            (Reading::Near, _) if self.asks.about == About::Files => {
                rows(&self.near, SHORT) <= CHANGE
            }
            (Reading::Near, _) => rows(&self.near, LINE) <= NEAR,
            (Reading::Far, _) => {
                self.asks.about == About::Command && self.asks.told && rows(&self.near, LINE) <= 2
            }
        }
    }
}

/// How many rows of so many signs it takes.
fn rows(words: &str, line: usize) -> usize {
    let each = words.lines();
    each.map(|l| l.chars().count().div_ceil(line).max(1)).sum()
}

/// A change without the lines around it that stay as they are. Each stretch
/// of it says from which line on it is.
fn only_changed(exact: &str) -> String {
    let (mut out, mut at, mut follows) = (vec![], None, false);
    // The files stand first, up to an empty line.
    let mut change = exact;
    if let Some((files, rest)) = exact.split_once("\n\n") {
        out.extend([files.to_owned(), String::new()]);
        change = rest;
    }
    for line in change.lines() {
        if let Some(head) = line.strip_prefix("@@") {
            let from = head.split_once(" +").map(|(_, l)| l);
            let from = from.and_then(|l| l.split([',', ' ']).next()?.parse::<usize>().ok());
            (at, follows) = (from, false);
            if from.is_none() {
                out.push(line.to_owned());
            }
            continue;
        }
        if line.is_empty() || line.starts_with(' ') {
            at = at.map(|n| n + 1);
            follows = false;
            continue;
        }
        if let Some(n) = at.filter(|_| !follows) {
            out.push(format!("@@ -{n} +{n} @@"));
        }
        follows = true;
        at = at.map(|n| n + usize::from(!line.starts_with('-')));
        out.push(line.to_owned());
    }
    out.join("\n")
}

impl Question {
    fn of(asked: &agent::Question) -> Self {
        let choice = |o: &agent::QuestionChoice| {
            let note = o.description.clone().unwrap_or_default();
            (o.label.clone().into(), note.into())
        };
        Self {
            words: asked.text.clone().into(),
            choices: asked.options.iter().map(choice).collect(),
        }
    }

    fn offered(&self) -> Vec<Choice> {
        let each = self.choices.iter().enumerate();
        each.map(|(at, (name, note))| Choice {
            at,
            name: name.clone(),
            note: note.clone(),
        })
        .collect()
    }
}

impl From<&TaskQuestion> for Question {
    fn from(asked: &TaskQuestion) -> Self {
        let choice = |c: &String| (c.clone().into(), SharedString::default());
        Self {
            words: asked.words.clone().into(),
            choices: asked.choices.iter().map(choice).collect(),
        }
    }
}

impl From<Pick> for PersonalAnswer {
    fn from(pick: Pick) -> Self {
        match pick {
            // It has four choices at most.
            Pick::Choice(n) => Self::Choice(n.min(usize::from(u8::MAX)) as u8),
            Pick::Words(words) => Self::Words(words),
        }
    }
}

fn fact(fact: &Fact) -> String {
    match fact {
        Fact::Deletes => "It deletes files.".into(),
        Fact::Discards => "It throws away changes.".into(),
        Fact::Network => "It reaches the network.".into(),
        Fact::Outside => "It reaches outside the project.".into(),
        Fact::Administrator => "It runs with administrator rights.".into(),
        Fact::Grants(folder) => format!("From then on it may change everything in {folder}."),
        Fact::Hidden => "Part of what it does is only known once it runs.".into(),
    }
}

fn covers(all: &[Covers]) -> String {
    let each = all.iter().map(|c| match c {
        Covers::Begins(words) => format!("“{words} …”"),
        Covers::Exactly(words) => format!("“{words}”"),
        Covers::Tool(name) => name.clone(),
        Covers::Folder(folder) => format!("all of {folder}"),
        Covers::Edits => "every change of a file".into(),
        Covers::Other(words) => words.clone(),
    });
    each.collect::<Vec<_>>().join(", ")
}

impl Work {
    pub fn request(&self) -> Option<&Request> {
        self.asking.as_ref().map(|a| &a.request)
    }

    pub(super) fn tells(&self, reading: Reading) -> Option<Told> {
        let asking = self.asking.as_ref()?;
        let asks = &asking.asks;
        // One file is named where it is asked, and its lines stand alone.
        let one = (asks.about == About::Files)
            .then(|| asks.exact.split_once("\n\n"))
            .flatten()
            .map(|(file, _)| file.to_owned())
            .filter(|file| !file.contains('\n') && file.chars().count() <= NAMED);
        let title = match (asking.question(), &asks.about) {
            (Some(question), _) => question.words.to_string(),
            _ if one.is_some() => {
                format!(
                    "{} wants to change {}",
                    self.who,
                    one.as_deref().unwrap_or("")
                )
            }
            (_, About::Command) => format!("{} wants to run this", self.who),
            (_, About::Files) => format!("{} wants to change this", self.who),
            (_, About::Tool(name)) => format!("{} wants to use {name}", self.who),
            (_, About::Access) => format!("{} wants more access", self.who),
            (_, About::Plan) => format!("{} has a plan. Shall it go on like this?", self.who),
            (_, About::Question | About::Words) => format!("{} asks", self.who),
        };
        let mut facts: Vec<String> = asks.facts.iter().map(fact).collect();
        if !asks.told {
            facts.insert(0, "It doesn’t say exactly what it would do.".into());
        }
        let place = asks.place.as_ref().map(|p| {
            let name = p.trim_end_matches(['/', '\\']);
            format!("in {}", name.rsplit(['/', '\\']).next().unwrap_or(name))
        });
        let (exact, more) = match asking.seen(reading) {
            true if reading == Reading::Near => (asking.near.clone(), 0),
            true => (asks.exact.clone(), 0),
            false => {
                let mut room = NEAR - 2;
                let mut out = vec![];
                for line in asks.exact.lines() {
                    if room == 0 {
                        break;
                    }
                    out.push(line.chars().take(room * LINE).collect::<String>());
                    room = room.saturating_sub(line.chars().count().div_ceil(LINE).max(1));
                }
                let more = asks.exact.lines().count().saturating_sub(out.len());
                (out.join("\n"), more.max(1))
            }
        };
        let exact = match one.and_then(|file| exact.strip_prefix(&format!("{file}\n\n"))) {
            Some(lines) => lines.to_owned(),
            None => exact,
        };
        Some(Told {
            title: title.into(),
            exact: exact.into(),
            more,
            change: asks.about == About::Files,
            place: place.unwrap_or_default().into(),
            facts: facts.join(" ").into(),
            claims: asks.claims.join("\n").into(),
            listed: asks.about == About::Question,
        })
    }

    /// What it would run and what can be said to that, for where all of that
    /// is read in one line. None where a person has to look at more first.
    pub(in crate::shell) fn plainly(&self) -> Option<Plainly> {
        let asking = self.asking.as_ref()?;
        let told = self.tells(Reading::Far)?;
        let runs = asking.asks.about == About::Command && told.more == 0;
        let usual = self.usual();
        let answers = self.choices(Reading::Far).into_iter().enumerate();
        let answers: Vec<_> = answers
            .map(|(n, choice)| (choice.name, n == 0 && usual, choice.at))
            .collect();
        (runs && !answers.is_empty()).then(|| Plainly {
            request: asking.request.id.clone(),
            asks: format!("Wants to run {}", told.exact).into(),
            means: [told.place, told.facts]
                .into_iter()
                .filter(|words| !words.is_empty())
                .map(|words| match words.strip_prefix("in ") {
                    Some(place) => format!("In {place}."),
                    None => words.to_string(),
                })
                .collect::<Vec<_>>()
                .join(" ")
                .into(),
            answers,
        })
    }

    /// Whether this is what it asks now.
    pub(in crate::shell) fn asks_this(&self, request: &agent::RequestId) -> bool {
        self.request().is_some_and(|r| r.id == *request)
    }

    /// The same in a few words, for where it is not shown.
    pub fn wants(&self) -> SharedString {
        let Some(asking) = &self.asking else {
            return "Waits for you".into();
        };
        match &asking.asks.about {
            About::Command => "Wants to run a command".into(),
            About::Files => "Wants to change a file".into(),
            About::Tool(name) => format!("Wants to use {name}").into(),
            About::Access => "Wants more access".into(),
            About::Plan => "Has a plan for you to look at".into(),
            About::Question | About::Words => self
                .tells(Reading::Far)
                .map_or_else(|| "Waits for you".into(), |t| t.title),
        }
    }

    /// What can be answered from here. The program's own choices, named after
    /// what they really allow.
    pub(super) fn choices(&self, reading: Reading) -> Vec<Choice> {
        let Some(asking) = self
            .asking
            .as_ref()
            .filter(|a| !self.answered && a.seen(reading))
        else {
            return vec![];
        };
        if !asking.questions.is_empty() {
            return asking.question().map(Question::offered).unwrap_or_default();
        }
        let asks = &asking.asks;
        let offers = &asks.offers;
        // Stopping it is at hand anyway, next to where one speaks to it.
        let declines = offers.iter().any(|o| o.kind == OptionKind::Deny);
        let each = offers.iter().enumerate().filter(|(_, o)| match o.kind {
            // A lasting yes says for how long, and there is no room for that
            // from far.
            OptionKind::AllowSession | OptionKind::AllowAlways => {
                asks.holds(o) && reading != Reading::Far
            }
            OptionKind::DenyAndStop | OptionKind::Cancel => !declines,
            _ => true,
        });
        let mut choices: Vec<_> = each
            .map(|(at, offer)| {
                let alone = offers.iter().filter(|o| o.kind == offer.kind).count() == 1;
                let (name, note) = match alone {
                    true => named(offer, &asking.asks.about),
                    // Only its own words tell them apart.
                    false => (offer.name.clone(), covers(&offer.covers)),
                };
                Choice {
                    at,
                    name: name.into(),
                    note: note.into(),
                }
            })
            .collect();
        // The program would remember more than this one command, so it is
        // kept here and the program is told yes each time.
        let keeps = !self.kept.roams && asking.once().is_some() && asks.same().is_some();
        if keeps && reading != Reading::Far {
            let keep = Choice {
                at: KEEP,
                name: "Always run exactly this".into(),
                note: "for as long as this session is open".into(),
            };
            choices.insert(1.min(choices.len()), keep);
        }
        choices
    }

    /// Whether one of the ways on is the usual one. To what deletes, reaches
    /// the network or is more than one plain command, none is.
    pub(super) fn usual(&self) -> bool {
        let asks = self.asking.as_ref().map(|a| &a.asks);
        asks.is_some_and(|a| a.about != About::Command || a.told && a.plain)
    }

    /// The yes to exactly this that was given before.
    pub(super) fn before(&self) -> Option<agent::Answer> {
        let asking = self.asking.as_ref()?;
        let same = asking.asks.same()?;
        let known = !self.kept.roams && self.kept.same.contains(&same);
        asking.once().filter(|_| known)
    }

    /// The person chose the `n`th of what the program offers.
    pub fn pick(&mut self, n: usize) -> Option<agent::Answer> {
        let asking = self.asking.as_mut().filter(|a| a.settled())?;
        if !asking.questions.is_empty() {
            asking.question()?.choices.get(n)?;
            return asking.picked(Pick::Choice(n));
        }
        if n == KEEP {
            let same = asking.asks.same().filter(|_| !self.kept.roams)?;
            let once = asking.once()?;
            self.kept.same.push(same);
            return Some(once);
        }
        let option = asking.request.options.get(n)?;
        let offer = asking.asks.offers.get(n)?;
        if !asking.asks.holds(offer) {
            return None;
        }
        Some(agent::Answer::Option(option.native.clone()))
    }

    /// It asks something that can be answered in words of their own.
    pub fn asks_words(&self) -> bool {
        self.asking.as_ref().is_some_and(|a| a.question().is_some())
    }
}

fn named(offer: &Offer, about: &About) -> (String, String) {
    let still = "for as long as this session is open".to_owned();
    match offer.kind {
        OptionKind::AllowOnce => {
            let name = match about {
                About::Command => "Run it",
                About::Files => "Change it",
                About::Plan => "Go on like this",
                _ => "Allow it",
            };
            (name.into(), String::new())
        }
        OptionKind::AllowSession | OptionKind::AllowAlways => {
            let what = covers(&offer.covers);
            let note = match offer.kind {
                OptionKind::AllowSession => still,
                _ => "in every session from now on".into(),
            };
            match what.is_empty() {
                true => ("Always allow this".into(), note),
                // What is too long for a button is said beside it in full.
                false if what.chars().count() > 40 => {
                    ("Always allow these".into(), format!("{what}, {note}"))
                }
                false => (format!("Always allow {what}"), note),
            }
        }
        OptionKind::Deny => ("Don’t".into(), String::new()),
        OptionKind::DenyAndStop | OptionKind::Cancel => ("Don’t, and stop".into(), String::new()),
    }
}

#[cfg(test)]
mod tests {
    use super::super::{layer::SessionIntent, whole::Stage};
    use super::*;
    use zephium_host::cards::outside::protocol::{RequestId, RequestOption};

    const HERE: &str = "/Users/ada/site";

    fn card() -> CardId {
        CardId::from(1u128)
    }

    fn wants(work: &mut Work, command: &str) {
        let option = |native: &str, kind| RequestOption {
            native: native.into(),
            kind,
            label: native.into(),
        };
        let request = Request {
            id: RequestId("1".into()),
            item: None,
            kind: RequestKind::Command {
                command: command.into(),
                cwd: HERE.into(),
                reason: None,
                alone: true,
            },
            options: vec![
                option("once", OptionKind::AllowOnce),
                option("always", OptionKind::AllowAlways),
                option("no", OptionKind::Deny),
            ],
        };
        work.asks(request, Some(Path::new(HERE)));
        let asking = work.asking.as_mut().unwrap();
        asking.since = Instant::now() - Duration::from_secs(9);
    }

    #[test]
    fn a_command_is_answered_anywhere_only_where_all_of_it_is_read() {
        let mut work = Work::new(card(), &agent::Provider::Codex, "", "");
        wants(&mut work, r#"/bin/zsh -lc "rg tide""#);
        let plainly = work.plainly().unwrap();
        // In the words of the section, without the shell it goes through.
        assert_eq!(plainly.asks, "Wants to run rg tide");
        assert_eq!(work.tells(Reading::Far).unwrap().exact, "rg tide");
        let names: Vec<_> = plainly.answers.iter().map(|(name, ..)| &**name).collect();
        assert_eq!(names.first(), Some(&"Run it"));
        assert!(work.asks_this(&plainly.request));
        // It asks something else by the time the press arrives.
        let other = Request {
            id: RequestId("2".into()),
            ..work.request().unwrap().clone()
        };
        work.asks(other, Some(Path::new(HERE)));
        assert!(!work.asks_this(&plainly.request));
        // More than one line shows is looked at first.
        let lines = "cat <<'E'\none\ntwo\nthree\nfour\nfive\nsix\nseven\nE";
        for more in [lines, &format!("echo {}", "tide ".repeat(400))] {
            wants(&mut work, more);
            assert!(work.plainly().is_none(), "{more}");
        }
    }

    /// Opens it, does `also`, and says yes. What is open then?
    fn after_yes(
        b: &mut crate::shell::bench::Bench,
        opens: SessionIntent,
        also: fn(&mut Shell, &mut Window, &mut Context<Shell>),
    ) -> anyhow::Result<Option<Stage>> {
        b.update(|s, w, cx| {
            let mut work = Work::new(card(), &agent::Provider::Codex, "", "");
            wants(&mut work, "npm test");
            s.session_layer.update(cx, |l, cx| l.add(work, cx));
            s.session_intent(&opens, w, cx);
            also(s, w, cx);
            s.session_intent(&SessionIntent::Answer(card(), 0), w, cx);
            let open = s.session_layer.read(cx).whole.as_ref().map(|o| o.stage);
            s.close_whole(w, cx);
            open
        })
    }

    #[test]
    fn opened_only_to_answer_it_goes_back() -> anyhow::Result<()> {
        crate::shell::bench::run(|b| {
            let look = || SessionIntent::Look(card());
            assert_eq!(after_yes(b, look(), |_, _, _| ())?, None);
            // It was opened to be read, or they did something else there.
            let stays = Some(Stage::Changes);
            let open = SessionIntent::Open(card());
            assert_eq!(after_yes(b, open, |_, _, _| ())?, stays);
            let unfolds = |s: &mut Shell, _: &mut Window, cx: &mut Context<Shell>| {
                s.session_layer.update(cx, |l, cx| l.unfold(card(), 1, cx));
            };
            assert_eq!(after_yes(b, look(), unfolds)?, stays);
            let writes = |s: &mut Shell, w: &mut Window, cx: &mut Context<Shell>| {
                s.set_field("And then".into(), w, cx);
            };
            assert_eq!(after_yes(b, look(), writes)?, stays);
            Ok(())
        })
    }

    #[test]
    fn the_page_comes_first_also_where_it_comes_later() -> anyhow::Result<()> {
        crate::shell::bench::run(|b| {
            for (opens, comes) in [
                (SessionIntent::Open(card()), Stage::Page),
                (SessionIntent::File(card(), 0), Stage::Changes),
            ] {
                let stages = b.update(|s, w, cx| {
                    let work = Work::new(card(), &agent::Provider::Codex, "", "");
                    s.session_layer.update(cx, |l, cx| l.add(work, cx));
                    s.session_intent(&opens, w, cx);
                    let stages = s.session_layer.update(cx, |l, cx| {
                        let before = l.whole.as_ref().map(|whole| whole.stage);
                        let page = Some(CardId::from(2u128));
                        l.change(card(), |w| w.page = page, cx);
                        (before, l.whole.as_ref().map(|whole| whole.stage))
                    });
                    s.close_whole(w, cx);
                    stages
                })?;
                assert_eq!(stages, (Some(Stage::Changes), Some(comes)));
            }
            Ok(())
        })
    }

    #[test]
    fn a_small_change_is_shown_whole_without_what_stays() {
        let long = "x".repeat(SHORT * 2);
        let same = |n: usize| format!(" {long}{n}\n").repeat(6);
        let diff = format!(
            "@@ -36,14 +36,15 @@\n{}-a\n+b\n+{long}\n{}-c\n@@ -80 +81 @@\n-d\n+e\n",
            same(1),
            same(2)
        );
        let asking = |diff: &str| {
            let request = Request {
                id: RequestId("1".into()),
                item: None,
                kind: RequestKind::Edit {
                    files: vec!["index.html".into()],
                    diff: Some(diff.into()),
                    reason: None,
                },
                options: vec![RequestOption {
                    native: "once".into(),
                    kind: OptionKind::AllowOnce,
                    label: "Allow".into(),
                }],
            };
            let mut work = Work::new(CardId::from(1u128), &agent::Provider::Codex, "", "");
            work.asks(request, Some(Path::new(HERE)));
            work
        };
        let work = asking(&diff);
        let told = work.tells(Reading::Near).unwrap();
        let shown =
            format!("@@ -42 +42 @@\n-a\n+b\n+{long}\n@@ -50 +50 @@\n-c\n@@ -81 +81 @@\n-d\n+e");
        assert_eq!((&*told.exact, told.more), (shown.as_str(), 0));
        assert_eq!(told.title, "Codex wants to change index.html");
        assert_eq!(work.choices(Reading::Near)[0].name, "Change it");
        // In full there is all of it.
        let whole = work.tells(Reading::Whole).unwrap().exact;
        assert!(whole.contains(&long) && whole.contains("36,14"));
        // What changes in more lines than that is looked at first.
        let work = asking(&format!("@@ -0,0 +1,40 @@\n{}", "+a\n".repeat(40)));
        assert!(work.tells(Reading::Near).unwrap().more > 0);
        assert!(work.choices(Reading::Near).is_empty());
    }

    #[test]
    fn a_kept_yes_answers_only_the_very_same_command() {
        let once = Some(agent::Answer::Option("once".into()));
        let mut work = Work::new(CardId::from(1u128), &agent::Provider::Codex, "", "");
        wants(&mut work, "npm test");
        assert_eq!(work.before(), None);
        assert_eq!(work.pick(1), None, "the program's own lasting yes");
        assert_eq!(work.pick(KEEP), once);
        wants(&mut work, "npm test");
        assert_eq!(work.before(), once);
        for other in ["npm test && rm -rf dist", "npm test -- a", "npm run test"] {
            wants(&mut work, other);
            assert_eq!(work.before(), None, "{other}");
        }
        for never in ["rm -rf dist", "curl https://a.example", "npm test | tee a"] {
            wants(&mut work, never);
            assert_eq!(work.pick(KEEP), None, "{never}");
            assert!(!work.usual(), "{never}");
            assert!(work.choices(Reading::Near).iter().all(|c| c.at != KEEP));
        }
        work.kept.ran("cd elsewhere");
        wants(&mut work, "npm test");
        assert_eq!((work.before(), work.pick(KEEP)), (None, None));
    }
}
