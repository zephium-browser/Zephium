//! What the person and their agent said to each other in this workspace, the
//! newest at the foot, whoever began it and wherever it was asked. The one at
//! hand is large, the one before keeps its words, and what is older is one
//! line each. The shell tells it what there is; nothing here is kept anywhere
//! else. How it looks is in `said`.

use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;

use gpui::{
    Context, Entity, EventEmitter, IntoElement, Pixels, Render, SharedString, Task, Window,
};
use indexmap::IndexMap;
use zephium_host::cards::runs::own::Is;
use zephium_host::cards::runs::{Asks, RunView, Section};
use zephium_ui::movement::Opening;
use zephium_ui::parts::answer::Marks;
use zephium_ui::parts::Turning;
use zephium_ui::sign::Sign;
use zephium_ui::tokens::{motion, size, space, ActiveLook as _};

use super::gist::{self, Begins, Mark, Things};
use super::looks::Looks;
use super::moves::Spots;
use super::pace::{self, Flow, Manner, Telling};
use super::reads::Reads;
use super::rows::Rows;
use crate::model::{CardId, ResourceId};
use crate::shell::answer::{self, AnswerLayer, AnswerView, Block, Cite, Part, RunIntent};
use crate::shell::board::Board;

/// What a person does in it. The shell knows what that leads to.
#[derive(Clone, Debug)]
pub enum TalkIntent {
    /// It comes into view and was not read yet.
    Load(ResourceId),
    /// Goes to what the words rest on, or only points at it.
    Cite(ResourceId, Cite, bool),
    Link(ResourceId, String),
    /// One of the things an answer is about: opens it, or only points at it.
    Thing(Option<CardId>, Option<SharedString>, bool),
    /// The pointer left what it pointed at.
    Leave,
    /// What they press as their answer to what it asked.
    Reply(ResourceId, zephium_host::cards::runs::Reply),
    /// Goes to where the answer lies.
    Show(ResourceId),
    Copy(ResourceId),
    Keep(ResourceId),
    Kept(CardId),
    Task(ResourceId),
    /// Asks the same once more, in other words.
    Change(ResourceId),
    /// Ends this one where others work beside it.
    Stop(ResourceId),
    /// What helps where one did not come to its end.
    Help(RunIntent),
    /// Takes up one that stopped, and is not the one at hand.
    GoOn(ResourceId),
    /// Something of theirs it did something with.
    Own(Is),
    /// Takes back what it did here.
    TakeBack(ResourceId),
    /// Their yes or no to what it asks before it does it.
    Decide(ResourceId, bool),
}

/// What stands where an answer would, and what helps.
#[derive(Clone, Default)]
pub(in crate::shell) struct Fault {
    pub what: SharedString,
    pub helps: Vec<(SharedString, RunIntent)>,
}

/// Something it did on the way.
#[derive(Clone)]
pub(in crate::shell) struct Did {
    pub sign: Sign,
    pub words: SharedString,
    pub url: Option<String>,
    /// It stood in front of them, and was not looked for.
    pub given: bool,
}

/// A page it reads or has read, and the words it takes from it.
#[derive(Clone, PartialEq)]
pub(in crate::shell) struct Read {
    pub url: String,
    pub title: SharedString,
    pub site: SharedString,
    pub words: SharedString,
}

/// Something it did for them with what is theirs, as the app says it was done.
#[derive(Clone, PartialEq)]
pub(in crate::shell) struct Made {
    pub sign: Sign,
    /// The sites it was done with, for their marks.
    pub sites: Vec<String>,
    pub name: SharedString,
    pub line: Option<SharedString>,
    pub end: SharedString,
    /// Where a press on it leads.
    pub to: Option<Is>,
    /// A card of this workspace, to be pointed at.
    pub card: Option<CardId>,
    /// It is a task, and may be done by now.
    pub done: Option<bool>,
    /// It is not there any more, or it was not done.
    pub gone: bool,
}

/// What came of one question, as far as it has come.
#[derive(Default)]
pub(in crate::shell) struct Came {
    pub live: bool,
    /// It was said here or beside a page, and is answered here.
    pub aside: bool,
    /// What was said to it after it was asked, as the run has it.
    pub said: Vec<SharedString>,
    /// What it is at, for as long as it is.
    pub now: SharedString,
    /// How much it read, in a few words.
    pub read: SharedString,
    pub did: Vec<Did>,
    /// The pages it is at, the one it reads now first.
    pub reads: Vec<Read>,
    pub made: Vec<Made>,
    /// What it did here can be taken back.
    pub back: bool,
    /// It waits for their yes before it does what it says there.
    pub decide: bool,
    /// What it did says all there is.
    pub quiet: bool,
    pub view: Option<Rc<AnswerView>>,
    /// All of it, where that is a sentence or two.
    pub short: Option<Section>,
    /// It stands on the canvas, and this leads there.
    pub lies: Option<SharedString>,
    /// Words of its own before there is an answer.
    pub streaming: Arc<str>,
    /// What it has to know from them, and waits for.
    pub asks: Option<Asks>,
    /// Why it asks before it does it.
    pub why: Option<SharedString>,
    /// How it ended, where it did not come to its end.
    pub ended: Option<SharedString>,
    /// It can be taken up again where it stopped.
    pub goes_on: Option<SharedString>,
    pub kept: Option<CardId>,
}

/// One question of this workspace, as the canvas knows it.
pub(in crate::shell) struct Listed {
    pub run: ResourceId,
    pub asked: SharedString,
    /// The page it was asked beside.
    pub page: Option<CardId>,
}

/// One question and what came of it.
pub(super) struct Turn {
    pub asked: SharedString,
    /// The page it was asked beside, and what that was called then.
    pub page: Option<CardId>,
    pub about: Option<SharedString>,
    pub row: Option<Arc<RunView>>,
    /// It was asked for. One that is not there is not asked for again.
    pub wanted: bool,
    pub came: Came,
    /// What was said to it and is not in the run yet.
    pub more: Vec<SharedString>,
    pub flow: Flow,
    pub telling: Telling,
    /// Words of it are still on their way to the screen.
    pub comes: bool,
    /// When it was last in sight, in frames.
    seen: u64,
    pub things: Option<Things>,
    /// What the one before was about, while this goes on from it.
    pub carried: Option<Things>,
    pub marks: Vec<Mark>,
    /// How what it says begins, once that is known.
    pub begins: Begins,
    /// It is at hand, and large.
    pub leads: Opening,
    /// It is told, and not one line only.
    pub tells: Opening,
    /// It came just now.
    pub enters: Opening,
    /// The page it reads is seen.
    pub reading: Opening,
    /// It did something here.
    pub did: Opening,
    pub reads: Reads,
}

/// More than these are not kept in full. Those that were longest out of sight
/// are read again when one goes back to them.
const HELD: usize = 48;

/// What was said and has no run yet.
pub(super) const FRESH: u128 = 0;

pub(super) fn fresh() -> ResourceId {
    FRESH.into()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Row {
    Asked(ResourceId),
    /// What it asked them before, and what they said to it.
    More(ResourceId, u16),
    /// The words that lead, or what it is at until there are any.
    Head(ResourceId),
    Things(ResourceId),
    Reads(ResourceId),
    /// A part of what it says before there is an answer.
    Words(ResourceId, u16),
    /// A stretch of the answer.
    Part(ResourceId, answer::Stretch, Option<usize>),
    /// The answer as one thing, or what of it follows on what is told.
    Whole(ResourceId, bool),
    Short(ResourceId),
    Made(ResourceId),
    Lies(ResourceId),
    Asks(ResourceId),
    Ended(ResourceId),
    /// The one the shell speaks of did not come to its end.
    Fault(ResourceId),
    /// The pages it rests on, and what can be done with it.
    Marks(ResourceId),
    Did(ResourceId),
    /// The one before, in a few words.
    Brief(ResourceId),
    Line(ResourceId),
    Day(ResourceId),
}

impl Row {
    pub fn run(self) -> ResourceId {
        match self {
            Row::Asked(run)
            | Row::More(run, _)
            | Row::Head(run)
            | Row::Things(run)
            | Row::Reads(run)
            | Row::Words(run, _)
            | Row::Part(run, ..)
            | Row::Whole(run, _)
            | Row::Short(run)
            | Row::Made(run)
            | Row::Lies(run)
            | Row::Asks(run)
            | Row::Ended(run)
            | Row::Fault(run)
            | Row::Marks(run)
            | Row::Did(run)
            | Row::Brief(run)
            | Row::Line(run)
            | Row::Day(run) => run,
        }
    }
}

pub struct Dialogue {
    pub(super) answers: Entity<AnswerLayer>,
    pub(super) board: Rc<RefCell<Board>>,
    turns: IndexMap<ResourceId, Turn>,
    /// What was said last and has no run yet.
    fresh: Option<Turn>,
    /// Someone speaks, and what is heard leads.
    hears: bool,
    wakes: Option<(Instant, Task<()>)>,
    /// The last one.
    pub(super) last: Option<ResourceId>,
    /// What is said now goes on from this one.
    from: Option<ResourceId>,
    pub(super) fault: Option<Fault>,
    /// The one the shell speaks of in its own words.
    pub(super) current: Option<ResourceId>,
    pub(super) rows: Rows<Row>,
    told: bool,
    /// The runs were listed once, so what comes now is new.
    listed: bool,
    pub(in crate::shell) marks: Marks,
    /// Those one went back to, which stand in full where they are.
    opened: HashSet<ResourceId>,
    /// Those whose pages are listed.
    pub(super) listing: HashSet<ResourceId>,
    pub(super) over: Option<ResourceId>,
    /// Something was on its way in the last frame.
    moved: bool,
    pub(super) wide: Pixels,
    frames: u64,
    pub(super) turning: Turning,
    /// Drawn once more, only to be seen.
    pub(super) again: bool,
    pub(super) spots: Rc<RefCell<Spots>>,
    pub(super) looks: Looks,
    /// What is pointed at on the canvas.
    pub(super) pointed: Option<(CardId, Option<String>)>,
    #[cfg(all(debug_assertions, feature = "check-app"))]
    pub(in crate::shell) cited: Rc<std::cell::Cell<Option<gpui::Point<Pixels>>>>,
    #[cfg(all(debug_assertions, feature = "check-app"))]
    pub(in crate::shell) keeps: Rc<std::cell::Cell<Option<gpui::Point<Pixels>>>>,
}

impl EventEmitter<TalkIntent> for Dialogue {}

fn block_letters(block: &Block) -> usize {
    match &block.part {
        Part::Written(section) => pace::letters(section),
        _ => pace::WHOLE,
    }
}

impl Turn {
    fn new(asked: SharedString, page: Option<CardId>) -> Self {
        Self {
            asked,
            page,
            about: None,
            row: None,
            wanted: false,
            came: Came::default(),
            more: vec![],
            flow: Flow::default(),
            telling: Telling::default(),
            comes: false,
            seen: 0,
            things: None,
            carried: None,
            marks: vec![],
            begins: Begins::Unknown,
            leads: Opening::fold(),
            tells: Opening::fold(),
            enters: Opening::fold().opened(),
            reading: Opening::fold(),
            did: Opening::fold(),
            reads: Reads::default(),
        }
    }

    /// The run has these words now, so they wait here no longer.
    fn heard(&mut self, said: &[SharedString]) {
        for said in said.iter().skip(self.came.said.len()) {
            if let Some(n) = self.more.iter().position(|more| more == said) {
                self.more.remove(n);
            }
        }
    }

    /// Said here as a sentence or two, or not at all because it stands on the
    /// canvas.
    pub fn is_short(&self) -> bool {
        !self.came.aside || self.came.short.is_some()
    }

    /// What it is about: its own things, or those of the one before.
    pub fn about_things(&self) -> Option<&Things> {
        self.things.as_ref().or(self.carried.as_ref())
    }

    fn take(&mut self, came: Came) {
        self.came = came;
        let view = self.came.view.as_ref().filter(|_| self.came.aside);
        self.things = view.and_then(|view| gist::things(view));
        self.marks = view.map(|view| gist::marks(view)).unwrap_or_default();
        // What was done has no source, unless its words name one.
        if self.marks.is_empty() && self.came.made.is_empty() {
            let steps = self.row.as_ref().map(|row| &row.activity[..]);
            let view = view.map(|view| &**view);
            self.marks = gist::read(view, steps.unwrap_or_default(), &self.came.did);
        }
        self.count();
    }

    fn count(&mut self) {
        if self.is_short() {
            let long = self.came.short.iter().map(pace::letters);
            self.flow.set(0, long);
        } else if let Some(view) = self.came.view.as_ref().filter(|v| !v.blocks.is_empty()) {
            self.flow.set(0, view.blocks.iter().map(block_letters));
        } else {
            self.flow.set(0, std::iter::empty());
        }
        let over = !self.came.live && !self.writes();
        self.telling.take(&self.came.streaming, over);
        self.begins = match self.first() {
            Some((section, over)) => gist::begins(&section, over),
            None => Begins::Unknown,
        };
        // The one of them it takes now.
        if let Some(things) = &self.carried
            && self.begins.leads()
            && let Some((section, _)) = self.first()
        {
            let pick = gist::named(&things.all, &gist::lead(&section, self.begins));
            if let Some(things) = self.carried.as_mut().filter(|_| pick.is_some()) {
                things.pick = pick;
            }
        }
    }

    /// The part everything begins with, and whether all of it is there.
    pub fn first(&self) -> Option<(Section, bool)> {
        if self.writes() {
            if let Some(short) = self.came.short.as_ref().filter(|_| self.is_short()) {
                return Some((short.clone(), true));
            }
            let view = self.came.view.as_ref()?;
            return match &view.blocks.first()?.part {
                Part::Written(section) => Some((section.clone(), true)),
                _ => None,
            };
        }
        let parts = self.telling.parts();
        let first = parts.first()?;
        Some(((**first).clone(), parts.len() > 1 || !self.came.live))
    }

    /// The answer begins with what it said until now. That stays, and the
    /// rest follows.
    fn goes_on_from_told(&mut self) {
        let Some((first, _)) = self.first() else {
            return;
        };
        let (said, told) = (pace::plain(&first), self.telling.told());
        if !told.is_empty() && said.starts_with(&told) {
            self.flow.goes_on(&self.telling);
        }
    }

    /// Its answer stands here, and not only what it says on the way.
    pub fn writes(&self) -> bool {
        match self.is_short() {
            true => self.came.short.is_some(),
            false => (self.came.view.as_ref()).is_some_and(|v| !v.blocks.is_empty()),
        }
    }

    /// Some of its words are on the screen.
    pub fn speaks(&self) -> bool {
        if self.begins == Begins::Unknown {
            return false;
        }
        match self.writes() {
            true => self.flow.at() != (0, 0) || !self.comes,
            false => self.telling.long() > 0,
        }
    }

    fn step(&mut self, now: Instant, manner: Manner) -> bool {
        let over = !self.came.live;
        match self.writes() {
            true => self.flow.step(now, over, manner),
            false => self.telling.step(now, over, manner),
        }
    }

    fn moves(&mut self, now: Instant) -> bool {
        let mut moves = self.leads.step(now);
        moves |= self.tells.step(now);
        moves |= self.enters.step(now);
        moves |= self.did.step(now);
        self.reading.step(now) || moves
    }
}

impl Dialogue {
    /// The words of an answer are drawn by whatever draws the one at hand.
    pub fn draw_with(&mut self, answers: Entity<AnswerLayer>) {
        self.answers = answers;
    }

    pub fn new(answers: Entity<AnswerLayer>, board: Rc<RefCell<Board>>) -> Self {
        Self {
            answers,
            board,
            turns: IndexMap::new(),
            fresh: None,
            hears: false,
            last: None,
            from: None,
            again: false,
            fault: None,
            current: None,
            rows: Rows::from_the_foot(size::ask()),
            told: false,
            listed: false,
            marks: Marks::default(),
            opened: HashSet::new(),
            listing: HashSet::new(),
            over: None,
            moved: false,
            wide: size::agent() - space::s16() * 2.,
            frames: 0,
            turning: Turning::Going,
            wakes: None,
            spots: Rc::default(),
            looks: Looks::default(),
            pointed: None,
            #[cfg(all(debug_assertions, feature = "check-app"))]
            cited: Rc::default(),
            #[cfg(all(debug_assertions, feature = "check-app"))]
            keeps: Rc::default(),
        }
    }

    pub(super) fn turn(&self, run: ResourceId) -> Option<&Turn> {
        match run == fresh() {
            true => self.fresh.as_ref(),
            false => self.turns.get(&run),
        }
    }

    /// Whether nothing was said in this workspace.
    pub fn is_empty(&self) -> bool {
        self.fresh.is_none() && self.turns.is_empty()
    }

    /// Which runs there are, the oldest first. Those that are gone are
    /// forgotten.
    pub fn list(&mut self, mut all: Vec<Listed>) {
        // The canvas has them in the order in which they lie there.
        all.sort_by_key(|one| one.run);
        let mut before = std::mem::take(&mut self.turns);
        let stays = |one: &Listed| before.contains_key(&one.run);
        // Another workspace is not something that happened in this one.
        let anew = !self.listed || !before.is_empty() && !all.iter().any(stays);
        self.listed = true;
        let mut seats = false;
        for one in all {
            let turn = before.swap_remove(&one.run);
            let mut turn =
                turn.unwrap_or_else(|| match self.fresh.take_if(|f| f.asked == one.asked) {
                    Some(fresh) => {
                        self.from = None;
                        fresh
                    }
                    None => {
                        let mut turn = Turn::new(one.asked, one.page);
                        if !anew {
                            turn.enters = Opening::fold();
                            turn.enters.turn(true, false);
                            seats |= self.rows.at_foot();
                        }
                        turn
                    }
                });
            turn.page = one.page;
            self.turns.insert(one.run, turn);
        }
        if anew {
            self.opened.clear();
            self.listing.clear();
            self.settle(true);
            self.rows.follow();
        } else if seats {
            self.rows.seat();
        }
        self.told = true;
    }

    /// What is said next goes on here.
    pub fn go_on(&mut self) {
        self.from = self.turns.keys().next_back().copied();
    }

    pub(super) fn go_to_foot(&mut self) {
        self.rows.follow();
    }

    /// The one that what is said now goes on from.
    pub fn follows(&self) -> Option<ResourceId> {
        self.from
    }

    /// Whether this is what is known of it already.
    pub fn knows(&self, run: ResourceId, row: &Arc<RunView>) -> bool {
        let known = self.turns.get(&run).and_then(|t| t.row.as_ref());
        known.is_some_and(|known| Arc::ptr_eq(known, row))
    }

    pub fn tell(
        &mut self,
        run: ResourceId,
        row: Arc<RunView>,
        (about, came): (Option<SharedString>, Came),
        now: Instant,
    ) {
        let reads = self.turns.get(&run).map(|turn| turn.reads.front().cloned());
        let Some(turn) = self.turns.get_mut(&run) else {
            return;
        };
        let new = turn.row.is_none();
        // What was there before anybody looked is simply there.
        let stood = new && (!came.live || came.view.is_some() || !came.streaming.is_empty());
        if !turn.came.streaming.is_empty()
            && !came.streaming.starts_with(&*turn.came.streaming)
            && !came.streaming.is_empty()
        {
            turn.telling.anew();
        }
        turn.asked = row.words.clone().into();
        turn.heard(&came.said);
        turn.about = about;
        (turn.row, turn.wanted) = (Some(row), false);
        let (wrote, pick) = (turn.writes(), turn.about_things().and_then(|t| t.pick));
        turn.reads.come(&came.reads, Some(now));
        turn.take(came);
        if !wrote && turn.writes() {
            turn.goes_on_from_told();
        }
        if stood {
            turn.step(now, Manner::Now);
        }
        turn.comes = !stood || turn.came.live;
        turn.seen = self.frames;
        let picks = turn.about_things().and_then(|t| t.pick) != pick;
        if picks || reads != Some(turn.reads.front().cloned()) {
            self.spots.borrow_mut().stir();
        }
        self.told = true;
    }

    /// What is known of a turn changed outside of its run.
    pub fn keep(&mut self, run: ResourceId, kept: Option<CardId>) {
        if let Some(turn) = self.turns.get_mut(&run) {
            turn.came.kept = kept;
        }
    }

    pub fn stands(
        &mut self,
        current: Option<ResourceId>,
        sending: Option<SharedString>,
        fault: Option<Fault>,
        cx: &mut Context<Self>,
    ) {
        let what = |fault: &Option<Fault>| fault.as_ref().map(|f| f.what.clone());
        self.told |= self.current != current || what(&self.fault) != what(&fault);
        self.fault = fault;
        self.current = current;
        match sending {
            Some(words) if self.fresh.as_ref().is_none_or(|f| f.asked != words) => {
                self.say(words);
            }
            None if self.fresh.is_some() && current.is_none() => {
                (self.fresh, self.from) = (None, None);
                self.told = true;
            }
            _ => {}
        }
        cx.notify();
    }

    /// Something was just said. It takes the place of what is at hand, and
    /// where it goes on from that, the things stay where they are.
    fn say(&mut self, words: SharedString) {
        let mut turn = Turn::new(words.clone(), None);
        let before = self.turns.values_mut().next_back();
        turn.came.live = true;
        turn.came.aside = true;
        turn.leads = turn.leads.opened();
        turn.tells = turn.tells.opened();
        turn.enters = Opening::fold();
        turn.enters.turn(true, false);
        if let Some(before) = before
            && before.leads.heads_open()
            && let Some(things) = before.about_things()
            && things.all.len() <= gist::ABREAST
            && gist::goes_on(&things.all, &words)
        {
            let mut things = things.clone();
            (things.pick, things.rows) = (None, vec![]);
            turn.carried = Some(things);
            turn.enters = Opening::fold().opened();
            // Its words come out anew under the things.
            before.leads.jump(false);
            before.enters = Opening::fold();
            before.enters.turn(true, false);
            self.spots.borrow_mut().stir();
        }
        if self.turns.is_empty() {
            // The creature goes from where it waited to its first work.
            self.spots.borrow_mut().stir();
        }
        self.fresh = Some(turn);
        self.told = true;
        self.rows.seat();
    }

    /// Something said to the one that works.
    pub fn say_more(&mut self, run: ResourceId, words: SharedString) {
        if let Some(turn) = self.turns.get_mut(&run) {
            turn.more.push(words);
            self.told = true;
        }
        if self.runs().next() == Some(run) {
            self.go_to_foot();
        }
    }

    /// How many letters of an answer are on the screen, while it is written.
    #[cfg(all(debug_assertions, feature = "check-app"))]
    pub fn told_of(&self, run: ResourceId) -> usize {
        let of = |turn: &Turn| match turn.writes() {
            true => turn.flow.letters(),
            false => turn.telling.letters(),
        };
        self.turns.get(&run).map_or(0, of)
    }

    #[cfg(test)]
    pub fn said(&self, run: ResourceId) -> Vec<String> {
        let turn = self.turns.get(&run);
        let said = turn.map(|t| t.came.said.iter().chain(&t.more));
        said.into_iter()
            .flatten()
            .map(ToString::to_string)
            .collect()
    }

    /// It did not take it in.
    pub fn unsay(&mut self, run: ResourceId, words: &str) {
        if let Some(turn) = self.turns.get_mut(&run)
            && let Some(n) = turn.more.iter().rposition(|more| more == words)
        {
            turn.more.remove(n);
            self.told = true;
        }
    }

    /// It comes into sight. What was said meanwhile is simply there.
    pub fn come_in(&mut self) {
        for turn in self.turns.values_mut().filter(|t| t.comes) {
            turn.step(Instant::now(), Manner::Now);
        }
        self.told = true;
        self.settle(true);
        self.go_to_foot();
    }

    /// Goes to this one, wherever it stands.
    pub fn show(&mut self, run: ResourceId, cx: &mut Context<Self>) {
        self.come_in();
        if self.runs().next() != Some(run) && self.turns.contains_key(&run) {
            self.opened.insert(run);
            self.settle(true);
            self.lay();
            self.rows.show(|row| row.run() == run);
        }
        cx.notify();
    }

    /// The rows are others now.
    pub(super) fn anew(&mut self, cx: &mut Context<Self>) {
        self.told = true;
        cx.notify();
    }

    /// The last one that has an answer here.
    #[cfg(all(debug_assertions, feature = "check-app"))]
    pub(super) fn answered(&self) -> Option<ResourceId> {
        self.runs()
            .find(|run| self.turn(*run).is_some_and(Turn::writes))
    }

    /// Opens one that was only told of, or closes it.
    pub(in crate::shell) fn turn_over(&mut self, run: ResourceId, cx: &mut Context<Self>) {
        if !self.opened.remove(&run) {
            self.opened.insert(run);
        }
        self.told = true;
        cx.notify();
    }

    pub(super) fn is_opened(&self, run: ResourceId) -> bool {
        self.opened.contains(&run)
    }

    /// What is pointed at on the canvas lights up here too.
    pub fn point_at(&mut self, card: Option<(CardId, Option<String>)>, cx: &mut Context<Self>) {
        if self.pointed != card {
            self.pointed = card;
            cx.notify();
        }
    }

    /// Whether what it looks like can be read at all.
    pub fn set_reader(&mut self, reader: Option<zephium_search::Pictures>) {
        self.looks.set_reader(reader);
    }

    /// What was said before gives way to what is heard now.
    pub(super) fn hears(&mut self, hears: bool, cx: &mut Context<Self>) {
        if self.hears != hears {
            self.hears = hears;
            self.told = true;
            cx.notify();
        }
    }

    /// The place is closed, and gives back what it held to be seen.
    pub fn put_away(&mut self, cx: &mut Context<Self>) {
        self.looks.clear(cx);
    }

    /// Whether it is meant to be large, and to be told at all.
    #[cfg(test)]
    pub fn stand(&mut self, run: ResourceId) -> Option<(bool, bool)> {
        self.settle(false);
        let turn = self.turns.get(&run)?;
        Some((turn.leads.heads_open(), turn.tells.heads_open()))
    }

    /// What was done in every turn, to look at.
    #[cfg(test)]
    pub fn open_all(&mut self, cx: &mut Context<Self>) {
        self.opened.extend(self.turns.keys());
        self.listing.extend(self.turns.keys());
        (self.told, _) = (true, cx.notify());
    }

    /// A turn nobody took, to look at. Told again under the same name it goes
    /// on.
    #[cfg(any(test, all(debug_assertions, feature = "check-app")))]
    pub(in crate::shell) fn pretend(
        &mut self,
        run: ResourceId,
        asked: SharedString,
        (page, about): (Option<CardId>, Option<SharedString>),
        came: Came,
    ) {
        let new = !self.turns.contains_key(&run);
        let turn = self.turns.entry(run);
        let turn = turn.or_insert_with(|| Turn::new(asked, page));
        turn.heard(&came.said);
        turn.about = about;
        turn.reads.come(&came.reads, None);
        turn.take(came);
        if new && !turn.came.live {
            turn.step(Instant::now(), Manner::Now);
        }
        turn.comes = !new || turn.came.live;
        self.told = true;
        self.spots.borrow_mut().stir();
    }

    /// What was said has this run now, to look at.
    #[cfg(test)]
    pub fn begun(&mut self, run: ResourceId) {
        if let Some(fresh) = self.fresh.take() {
            self.turns.insert(run, fresh);
        }
    }

    /// What a page looks like, where nothing can read it.
    #[cfg(test)]
    pub fn show_look(&mut self, url: &str, image: Arc<gpui::RenderImage>, cx: &mut Context<Self>) {
        self.looks.show(url, image, cx);
    }

    /// Nothing was said, to look at.
    #[cfg(test)]
    pub fn forget(&mut self, cx: &mut Context<Self>) {
        self.turns.clear();
        self.fresh = None;
        (self.told, _) = (true, cx.notify());
    }

    /// The runs of this workspace, the newest first.
    pub fn runs(&self) -> impl Iterator<Item = ResourceId> + '_ {
        self.turns.keys().rev().copied()
    }

    pub fn came(&self, run: ResourceId) -> Option<(&SharedString, &Came)> {
        let turn = self.turns.get(&run)?;
        Some((&turn.asked, &turn.came))
    }

    /// Which of them are large, which are told, and which are one line.
    fn settle(&mut self, at_once: bool) {
        let fresh = self.fresh.is_some() || self.hears;
        let opened = &self.opened;
        let set = |way: &mut Opening, open: bool| {
            if way.heads_open() != open {
                way.turn(open, at_once);
            } else if at_once {
                way.jump(open);
            }
        };
        if let Some(turn) = &mut self.fresh {
            set(&mut turn.leads, true);
            set(&mut turn.tells, true);
        }
        for (n, (run, turn)) in self.turns.iter_mut().rev().enumerate() {
            let at = n + usize::from(fresh);
            let waits = turn.came.asks.as_ref().is_some_and(Asks::waits) && turn.more.is_empty();
            let leads = at == 0 || opened.contains(run) || waits;
            set(&mut turn.leads, leads);
            set(&mut turn.tells, leads || at == 1 || turn.came.live);
            if at_once {
                turn.enters.jump(true);
            }
            let reads = turn.came.live && !turn.speaks() && turn.reads.front().is_some();
            set(&mut turn.reading, reads && leads);
            set(&mut turn.did, !turn.came.made.is_empty());
        }
    }

    fn lay(&mut self) {
        let mut rows = vec![];
        self.last = match self.fresh {
            Some(_) => Some(fresh()),
            None => self.runs().next(),
        };
        let days = super::said::Days::now();
        let mut day = None;
        let turns = self.turns.iter().map(|(run, turn)| (*run, turn));
        let all = turns.chain(self.fresh.iter().map(|turn| (fresh(), turn)));
        for (run, turn) in all {
            // Today has no name of its own, unless another day stands above.
            let of = days.of(run);
            if of != day {
                if day.is_some() || !days.is_today(of) {
                    rows.push(Row::Day(run));
                }
                day = of;
            }
            let told = turn.tells.part() > 0. || turn.tells.heads_open();
            if turn.tells.part() < 1. && run != fresh() {
                rows.push(Row::Line(run));
            }
            if !told {
                continue;
            }
            rows.push(Row::Asked(run));
            let came = &turn.came;
            let more = (came.said.len() + turn.more.len()) as u16;
            let large = turn.leads.part() > 0. || turn.leads.heads_open();
            if large {
                rows.extend((0..more).map(|n| Row::More(run, n)));
            }
            let asks = came.asks.as_ref().is_some_and(Asks::waits) && turn.more.is_empty();
            if asks {
                rows.push(Row::Asks(run));
            } else if came.lies.is_none() && !came.quiet && turn.begins != Begins::Even {
                rows.push(Row::Head(run));
            }
            if turn.leads.part() < 1. {
                rows.push(Row::Brief(run));
            }
            let fault = self.current == Some(run) || self.current.is_none() && run == fresh();
            let ended = match self.fault.is_some() && fault {
                true => Some(Row::Fault(run)),
                false => came.ended.as_ref().map(|_| Row::Ended(run)),
            };
            if !large {
                rows.extend(ended);
                continue;
            }
            if turn.about_things().is_some() {
                rows.push(Row::Things(run));
            }
            if turn.reading.part() > 0. || turn.reading.heads_open() {
                rows.push(Row::Reads(run));
            }
            Self::lay_words(run, turn, &mut rows);
            if !came.made.is_empty() {
                rows.push(Row::Made(run));
            }
            if came.lies.is_some() {
                rows.push(Row::Lies(run));
            }
            rows.extend(ended);
            let read = came.made.is_empty() && came.did.iter().any(|did| !did.given);
            let named = !turn.marks.is_empty() || read;
            if !turn.comes && !came.live && (turn.writes() || named) {
                rows.push(Row::Marks(run));
            }
            if self.listing.contains(&run) && !came.did.is_empty() {
                rows.push(Row::Did(run));
            }
        }
        self.rows.set(rows);
    }

    fn lay_words(run: ResourceId, turn: &Turn, rows: &mut Vec<Row>) {
        if turn.begins == Begins::Unknown {
            return;
        }
        let leads = turn.begins.leads();
        let (whole, _) = turn.flow.at();
        if !turn.writes() {
            let long = turn.telling.long() as u16;
            rows.extend((0..long).map(|n| Row::Words(run, n)));
        } else if turn.is_short() {
            rows.push(Row::Short(run));
        } else if let Some(view) = &turn.came.view {
            let (parts, more) = answer::told_parts(view);
            let mut before = None;
            for part in parts.iter().take_while(|part| part.0 <= whole) {
                let title = matches!(
                    view.blocks.get(part.0).map(|b| &b.part),
                    Some(Part::Written(Section::Title { .. }))
                );
                if !(leads && part.0 == 0 && title) {
                    rows.push(Row::Part(run, *part, before));
                    before = Some(part.0);
                }
            }
            // What stands as one comes once all before it is said. Things to
            // choose from stand above already.
            let shown = turn.things.is_some() && !parts.is_empty();
            if more && !shown && (parts.len() <= whole || !turn.comes) {
                rows.push(Row::Whole(run, !parts.is_empty()));
            }
        }
    }

    /// Lets go of what was longest out of sight.
    fn let_go(&mut self) {
        let held = |t: &Turn| t.row.is_some() && !t.comes;
        let many = self.turns.values().filter(|t| held(t)).count();
        if many <= HELD {
            return;
        }
        let seen = self.turns.values().filter(|t| held(t)).map(|t| t.seen);
        let mut seen: Vec<_> = seen.collect();
        seen.sort_unstable();
        let least = seen[many - HELD];
        let frames = self.frames;
        for turn in self.turns.values_mut() {
            if held(turn) && turn.seen < least && turn.seen < frames {
                turn.row = None;
                turn.flow = Flow::default();
                turn.telling = Telling::default();
                turn.reads = Reads::default();
                turn.take(Came::default());
                self.told = true;
            }
        }
    }

    /// It is looked at, and is read again where it was let go of.
    pub(super) fn in_sight(&mut self, run: ResourceId, cx: &mut Context<Self>) {
        let frames = self.frames;
        let Some(turn) = self.turns.get_mut(&run) else {
            return;
        };
        turn.seen = frames;
        let gone = turn.row.is_none() && turn.came.view.is_none() && !turn.came.live;
        if gone && !std::mem::replace(&mut turn.wanted, true) {
            cx.emit(TalkIntent::Load(run));
        }
    }

    /// Draws again once another page is to be seen, though nothing else moves.
    fn wakes(&mut self, next: Option<Instant>, now: Instant, cx: &mut Context<Self>) {
        if self.wakes.as_ref().map(|(at, _)| *at) == next {
            return;
        }
        self.wakes = next.map(|at| {
            let wait = at.saturating_duration_since(now);
            let timer = cx.background_executor().timer(wait);
            let task = cx.spawn(async move |this, cx| {
                timer.await;
                this.update(cx, |_, cx| cx.notify()).ok();
            });
            (at, task)
        });
    }

    /// Moves everything on to now. Whether more is to come.
    fn go(&mut self, cx: &mut Context<Self>) -> bool {
        let reduce = cx.look().reduce_motion;
        let caught = matches!(self.turning, Turning::Caught(_));
        let manner = match reduce {
            _ if caught => Manner::Now,
            true => Manner::Calm,
            false => Manner::Words,
        };
        let now = cx.background_executor().now();
        let mut more = false;
        for turn in self.turns.values_mut().filter(|t| t.comes) {
            let before = (turn.flow.at().0, turn.telling.long(), turn.speaks());
            let writes = turn.step(now, manner);
            more |= writes;
            turn.comes = writes || turn.came.live;
            let is = (turn.flow.at().0, turn.telling.long(), turn.speaks());
            self.told |= !turn.comes || before != is;
        }
        let mut next: Option<Instant> = None;
        for turn in self.turns.values_mut().filter(|t| t.came.live) {
            if turn.reads.step(now) {
                self.told = true;
                self.spots.borrow_mut().stir();
            }
            next = next.into_iter().chain(turn.reads.next()).min();
        }
        self.wakes(next, now, cx);
        self.settle(reduce || caught);
        let mut moves = false;
        for turn in self.turns.values_mut().chain(&mut self.fresh) {
            moves |= turn.moves(now);
            more |= turn.reading.heads_open() && turn.reads.seen(now) < motion::pen();
        }
        // The rows are others once all of it lies still.
        self.told |= moves || std::mem::replace(&mut self.moved, moves);
        more |= self.spots.borrow_mut().frame(reduce || caught);
        more || moves || self.looks.arriving() && !reduce
    }
}

impl Render for Dialogue {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.frames += 1;
        self.looks.frame(cx);
        if self.go(cx) {
            window.request_animation_frame();
        }
        self.let_go();
        let told = std::mem::take(&mut self.told);
        if told {
            self.lay();
        }
        let comes = told || self.moved || self.turns.values().any(|t| t.comes);
        let still = cx.look().reduce_motion || matches!(self.turning, Turning::Caught(_));
        let (now, last) = (cx.background_executor().now(), self.last);
        let first = |row: &Row| Some(row.run()) == last;
        if self.rows.step(now, first, (comes, still)) || told {
            window.request_animation_frame();
        }
        self.marks.anew(false);
        self.drawn(cx)
    }
}
