//! What the person and their agent said to each other in this workspace. It
//! stands at the right, whoever began it and wherever it was asked. The
//! shell tells it what there is; nothing here is kept anywhere else.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, px, AnyElement, Context, Entity, EventEmitter, InteractiveElement as _, IntoElement,
    ParentElement, Pixels, Render, SharedString, StatefulInteractiveElement as _, Styled, Window,
};
use indexmap::IndexMap;
use zephium_host::cards::runs::{Asks, RunView, Section};
use zephium_ui::parts::answer::{self as look, citation, Marks, Scale, Trace};
use zephium_ui::parts::session::{Step, Steps};
use zephium_ui::parts::{Button, ButtonKind, ButtonSize, Turning};
use zephium_ui::sign::Sign;
use zephium_ui::tokens::{size, space, text, ActiveLook as _};

use super::pace::{self, Flow, Manner, Telling};
use super::page::{yours, Page};
use super::rows::Rows;
use super::soft::Softened;
use crate::model::{CardId, ResourceId};
use crate::shell::answer::{self, AnswerLayer, AnswerView, Block, Cite, Part, RunIntent};

/// What a person does in it. The shell knows what that leads to.
#[derive(Clone, Debug)]
pub enum TalkIntent {
    /// It comes into view and was not read yet.
    Load(ResourceId),
    /// Goes to what the words rest on, or only points at it.
    Cite(ResourceId, Cite, bool),
    Link(ResourceId, String),
    /// What they press as their answer to what it asked.
    Reply(ResourceId, String),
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
    pub view: Option<Rc<AnswerView>>,
    /// All of it, where that is a sentence or two.
    pub short: Option<Section>,
    /// It stands on the canvas, and this leads there.
    pub lies: Option<SharedString>,
    /// Words of its own before there is an answer.
    pub streaming: Arc<str>,
    /// What it has to know from them, and waits for.
    pub asks: Option<Asks>,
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
    /// The one it goes on from.
    pub after: Option<ResourceId>,
}

/// A conversation, to come back to.
pub(in crate::shell) struct Talked {
    pub first: ResourceId,
    pub last: ResourceId,
    pub asked: SharedString,
    pub shown: bool,
}

/// Which conversation is in front.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Front {
    /// The one that was spoken in last.
    #[default]
    Latest,
    /// The one that began with this.
    Of(ResourceId),
    /// One in which nothing was said yet.
    Anew,
}

/// One question and what came of it.
struct Turn {
    asked: SharedString,
    /// The first question of its conversation.
    first: ResourceId,
    /// The page it was asked beside, and what that was called then.
    page: Option<CardId>,
    about: Option<SharedString>,
    row: Option<Arc<RunView>>,
    /// It was asked for. One that is not there is not asked for again.
    wanted: bool,
    came: Came,
    /// What was said to it and is not in the run yet.
    more: Vec<SharedString>,
    flow: Flow,
    telling: Telling,
    /// Words of it are still on their way to the screen.
    comes: bool,
    /// When it was last in sight, in frames.
    seen: u64,
}

/// More than these are not kept in full. Those that were longest out of sight
/// are read again when one goes back to them.
const HELD: usize = 48;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Row {
    Asked(ResourceId),
    More(ResourceId, u16),
    Did(ResourceId),
    /// A part of what it says before there is an answer.
    Words(ResourceId, u16),
    /// A stretch of the answer.
    Part(ResourceId, answer::Stretch, Option<usize>),
    /// The answer as one thing, or what of it follows on what is told.
    Whole(ResourceId, bool),
    Short(ResourceId),
    Lies(ResourceId),
    Asks(ResourceId),
    Ended(ResourceId),
    /// The one the shell speaks of did not come to its end.
    Fault,
    After(ResourceId),
    Sending,
}

pub struct Dialogue {
    answers: Entity<AnswerLayer>,
    turns: IndexMap<ResourceId, Turn>,
    front: Front,
    /// The last one in front.
    last: Option<ResourceId>,
    /// The last that has an answer, which may stand before it.
    answered: Option<ResourceId>,
    /// What is said now goes on from this one.
    from: Option<ResourceId>,
    /// What went on from what, before the canvas says so.
    joined: HashMap<ResourceId, ResourceId>,
    sending: Option<SharedString>,
    fault: Option<Fault>,
    /// The one the shell speaks of in its own words.
    current: Option<ResourceId>,
    rows: Rows<Row>,
    told: bool,
    pub(in crate::shell) marks: Marks,
    opened: HashSet<ResourceId>,
    over: Option<ResourceId>,
    wide: Pixels,
    frames: u64,
    turning: Turning,
    /// Drawn once more, only to be seen.
    again: bool,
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
    /// The run has these words now, so they wait here no longer.
    fn heard(&mut self, said: &[SharedString]) {
        for said in said.iter().skip(self.came.said.len()) {
            if let Some(n) = self.more.iter().position(|more| more == said) {
                self.more.remove(n);
            }
        }
    }

    fn new(asked: SharedString, page: Option<CardId>, first: ResourceId) -> Self {
        Self {
            asked,
            first,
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
        }
    }

    /// Said here as a sentence or two, or not at all because it stands on the
    /// canvas.
    fn is_short(&self) -> bool {
        !self.came.aside || self.came.short.is_some()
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
        self.telling
            .take(&self.came.streaming, !self.came.live && !self.writes());
    }

    /// The answer begins with what it said until now. That stays, and the
    /// rest follows.
    fn goes_on_from_told(&mut self) {
        let said = match (&self.came.short, &self.came.view) {
            (Some(short), _) if self.is_short() => pace::plain(short),
            (_, Some(view)) => match view.blocks.first().map(|b| &b.part) {
                Some(Part::Written(section)) => pace::plain(section),
                _ => return,
            },
            _ => return,
        };
        let told = self.telling.told();
        if !told.is_empty() && said.starts_with(&told) {
            self.flow.goes_on(&self.telling);
        }
    }

    /// Its answer stands here, and not only what it says on the way.
    fn writes(&self) -> bool {
        match self.is_short() {
            true => self.came.short.is_some(),
            false => (self.came.view.as_ref()).is_some_and(|v| !v.blocks.is_empty()),
        }
    }

    fn step(&mut self, now: std::time::Instant, manner: Manner) -> bool {
        let over = !self.came.live;
        match self.writes() {
            true => self.flow.step(now, over, manner),
            false => self.telling.step(now, over, manner),
        }
    }
}

impl Dialogue {
    pub fn new(answers: Entity<AnswerLayer>) -> Self {
        Self {
            answers,
            turns: IndexMap::new(),
            front: Front::default(),
            last: None,
            answered: None,
            from: None,
            joined: HashMap::new(),
            again: false,
            sending: None,
            fault: None,
            current: None,
            rows: Rows::new(size::ask()),
            told: false,
            marks: Marks::default(),
            opened: HashSet::new(),
            over: None,
            wide: size::agent() - space::s16() * 2.,
            frames: 0,
            turning: Turning::Going,
            #[cfg(all(debug_assertions, feature = "check-app"))]
            cited: Rc::default(),
            #[cfg(all(debug_assertions, feature = "check-app"))]
            keeps: Rc::default(),
        }
    }

    /// Whether nothing was said in the conversation in front.
    pub fn is_empty(&self) -> bool {
        self.sending.is_none() && self.runs().next().is_none()
    }

    /// The first question of the conversation in front.
    fn in_front(&self) -> Option<ResourceId> {
        // What was said elsewhere begins another one.
        if self.sending.is_some() && self.from.is_none() {
            return None;
        }
        match self.front {
            Front::Latest => self.turns.last().map(|(_, turn)| turn.first),
            Front::Of(first) => Some(first),
            Front::Anew => None,
        }
    }

    /// Which runs there are, the oldest first. Those that are gone are
    /// forgotten. One that goes on from no other begins a conversation.
    pub fn list(&mut self, mut all: Vec<Listed>) {
        // The canvas has them in the order in which they lie there.
        all.sort_by_key(|one| one.run);
        let reads = self.in_front();
        let mut before = std::mem::take(&mut self.turns);
        let newest = all.last().map(|l| l.run);
        if let Some(run) = newest.filter(|run| !before.contains_key(run)) {
            let mine = self.sending.is_some() || self.from.is_some() || self.current == Some(run);
            match (mine, reads) {
                // What comes from elsewhere takes nobody out of what they are
                // reading.
                (false, Some(first)) => self.front = Front::Of(first),
                _ => self.front = Front::Latest,
            }
            if let Some(from) = self.from.take() {
                self.joined.insert(run, from);
            }
        }
        for one in all {
            let after = one.after.or_else(|| self.joined.get(&one.run).copied());
            let after = after.and_then(|run| self.turns.get(&run)).map(|t| t.first);
            let first = after.unwrap_or(one.run);
            let turn = before.swap_remove(&one.run);
            let mut turn = turn.unwrap_or_else(|| Turn::new(one.asked, one.page, first));
            (turn.page, turn.first) = (one.page, first);
            self.turns.insert(one.run, turn);
        }
        let latest = self.turns.keys().max().copied();
        self.joined
            .retain(|run, _| self.turns.contains_key(run) || Some(*run) > latest);
        if let Front::Of(first) = self.front
            && !self.turns.contains_key(&first)
        {
            self.front = Front::Latest;
        }
        self.told = true;
    }

    /// Every conversation of this workspace, the latest first.
    pub fn conversations(&self) -> Vec<Talked> {
        let mut all: IndexMap<ResourceId, Talked> = IndexMap::new();
        let shown = self.in_front();
        for (run, turn) in self.turns.iter().rev() {
            let one = all.entry(turn.first).or_insert_with(|| Talked {
                first: turn.first,
                last: *run,
                asked: turn.asked.clone(),
                shown: shown == Some(turn.first),
            });
            one.asked = turn.asked.clone();
        }
        all.into_values().collect()
    }

    /// Brings one of them to the front, or a new one.
    pub fn bring(&mut self, first: Option<ResourceId>, cx: &mut Context<Self>) {
        self.front = first.map_or(Front::Anew, Front::Of);
        self.from = None;
        self.told = true;
        self.rows.follow();
        cx.notify();
    }

    /// The first question of the conversation this belongs to.
    pub fn first_of(&self, run: ResourceId) -> Option<ResourceId> {
        self.turns.get(&run).map(|turn| turn.first)
    }

    /// Whether this belongs to what is in front.
    pub fn shows(&self, run: ResourceId) -> bool {
        self.turns.get(&run).map(|t| t.first) == self.in_front()
    }

    /// What is said next goes on here.
    pub fn go_on(&mut self) {
        let last = self.runs().next();
        self.from = last;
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
        now: std::time::Instant,
    ) {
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
        let wrote = turn.writes();
        turn.came = came;
        turn.count();
        if !wrote && turn.writes() {
            turn.goes_on_from_told();
        }
        if stood {
            turn.step(now, Manner::Now);
        }
        turn.comes = !stood || turn.came.live;
        turn.seen = self.frames;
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
        self.told |= self.current != current || self.sending != sending;
        self.told |= what(&self.fault) != what(&fault);
        self.fault = fault;
        // The run is known by now, and the canvas may be told of it later.
        if let Some(run) = current.filter(|run| !self.turns.contains_key(run))
            && let Some(from) = self.from.take()
        {
            self.joined.insert(run, from);
        }
        if sending.is_none() && self.sending.is_some() && current.is_none() {
            self.from = None;
        }
        self.current = current;
        self.sending = sending;
        cx.notify();
    }

    /// Something said to the one that works.
    pub fn say_more(&mut self, run: ResourceId, words: SharedString) {
        if let Some(turn) = self.turns.get_mut(&run) {
            turn.more.push(words);
            self.told = true;
        }
        self.rows.follow();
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
            turn.step(std::time::Instant::now(), Manner::Now);
            self.told = true;
        }
        self.rows.follow();
    }

    /// What was done in every turn, to look at.
    #[cfg(test)]
    pub fn open_all(&mut self, cx: &mut Context<Self>) {
        self.opened.extend(self.turns.keys());
        self.rows.follow();
        cx.notify();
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
        let first = self.turns.last().map_or(run, |(_, turn)| turn.first);
        let turn = self.turns.entry(run);
        let turn = turn.or_insert_with(|| Turn::new(asked, page, first));
        turn.heard(&came.said);
        (turn.about, turn.came) = (about, came);
        turn.count();
        if new && !turn.came.live {
            turn.step(std::time::Instant::now(), Manner::Now);
        }
        turn.comes = !new || turn.came.live;
        self.told = true;
    }

    /// The runs in front, the newest first.
    pub fn runs(&self) -> impl Iterator<Item = ResourceId> + '_ {
        let first = self.in_front();
        let turns = self.turns.iter().rev();
        turns.filter_map(move |(run, turn)| (Some(turn.first) == first).then_some(*run))
    }

    pub fn came(&self, run: ResourceId) -> Option<(&SharedString, &Came)> {
        let turn = self.turns.get(&run)?;
        Some((&turn.asked, &turn.came))
    }

    fn lay(&mut self) {
        let first = self.in_front();
        let mut rows = vec![];
        let last = self.runs().next();
        self.last = last;
        self.answered = None;
        for (&run, turn) in self.turns.iter().filter(|(_, t)| Some(t.first) == first) {
            rows.push(Row::Asked(run));
            let came = &turn.came;
            let more = (came.said.len() + turn.more.len()) as u16;
            let mut answered = 0;
            // What they said first is their answer to it.
            if came.asks.is_some() {
                rows.push(Row::Asks(run));
                answered = more.min(1);
                rows.extend((0..answered).map(|n| Row::More(run, n)));
            }
            if came.live || !came.read.is_empty() {
                rows.push(Row::Did(run));
            }
            rows.extend((answered..more).map(|n| Row::More(run, n)));
            let short = turn.is_short();
            let (whole, _) = turn.flow.at();
            if !turn.writes() {
                let long = turn.telling.long() as u16;
                rows.extend((0..long).map(|n| Row::Words(run, n)));
            } else if short {
                rows.push(Row::Short(run));
            } else if let Some(view) = &came.view {
                let (parts, more) = answer::told_parts(view);
                let mut before = None;
                for part in parts.iter().take_while(|part| part.0 <= whole) {
                    rows.push(Row::Part(run, *part, before));
                    before = Some(part.0);
                }
                // What stands as one comes once all before it is said.
                if more && (parts.len() <= whole || !turn.comes) {
                    rows.push(Row::Whole(run, !parts.is_empty()));
                }
            }
            let all = !turn.comes;
            if came.lies.is_some() {
                rows.push(Row::Lies(run));
            }
            if self.current == Some(run) && self.fault.is_some() {
                rows.push(Row::Fault);
            } else if came.ended.is_some() && self.current != Some(run) {
                rows.push(Row::Ended(run));
            }
            let said = came.view.as_ref().is_some_and(|v| !v.blocks.is_empty());
            if all && !came.live && came.aside && said {
                rows.push(Row::After(run));
                self.answered = Some(run);
            }
        }
        if self.sending.is_some() {
            rows.push(Row::Sending);
            rows.extend(self.fault.is_some().then_some(Row::Fault));
        }
        self.rows.set(rows);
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
                turn.came = Came::default();
                turn.flow = Flow::default();
                turn.telling = Telling::default();
                self.told = true;
            }
        }
    }

    fn trace(&self, run: ResourceId, n: usize, cx: &Context<Self>) -> Trace {
        let (open, over, marking) = (cx.weak_entity(), cx.weak_entity(), cx.weak_entity());
        Trace {
            marks: match self.again {
                true => Marks::default(),
                false => self.marks.row(n),
            },
            lit: None,
            open: Rc::new(move |n, _, cx| {
                let _ = open.update(cx, |_, cx| cx.emit(TalkIntent::Cite(run, n, true)));
            }),
            over: Rc::new(move |n, _window, cx| {
                let Some(n) = n else { return };
                let _ = over.update(cx, |_this, cx| {
                    #[cfg(all(debug_assertions, feature = "check-app"))]
                    _this.cited.set(Some(_window.mouse_position()));
                    cx.emit(TalkIntent::Cite(run, n, false));
                });
            }),
            marking: Rc::new(move |cx| {
                let _ = marking.update(cx, |_, cx| cx.notify());
            }),
        }
    }

    fn page(&self, run: ResourceId, n: usize, cx: &Context<Self>) -> Page {
        let open = cx.weak_entity();
        Page {
            scale: Scale(1.),
            look: cx.look(),
            trace: self.trace(run, n, cx),
            open: Rc::new(move |url: SharedString, _, cx| {
                let _ = open.update(cx, |_, cx| {
                    cx.emit(TalkIntent::Link(run, url.to_string()));
                });
            }),
        }
    }

    fn does(
        &self,
        intent: TalkIntent,
        cx: &Context<Self>,
    ) -> impl Fn(&mut Window, &mut gpui::App) + 'static {
        let this = cx.weak_entity();
        move |_, cx| {
            let _ = this.update(cx, |_, cx| cx.emit(intent.clone()));
        }
    }

    fn row(&mut self, n: usize, cx: &mut Context<Self>) -> Option<AnyElement> {
        let row = self.rows.get(n)?;
        let before = self.rows.before(n);
        let run = match row {
            Row::Sending | Row::Fault => None,
            Row::Asked(run)
            | Row::More(run, _)
            | Row::Did(run)
            | Row::Words(run, _)
            | Row::Part(run, ..)
            | Row::Whole(run, _)
            | Row::Short(run)
            | Row::Lies(run)
            | Row::Asks(run)
            | Row::Ended(run)
            | Row::After(run) => Some(run),
        };
        let drawn = match run {
            Some(run) => {
                let frames = self.frames;
                let turn = self.turns.get_mut(&run)?;
                turn.seen = frames;
                let gone = turn.row.is_none() && turn.came.view.is_none() && !turn.came.live;
                if gone && !std::mem::replace(&mut turn.wanted, true) {
                    cx.emit(TalkIntent::Load(run));
                }
                self.of_turn(run, row, n, cx)?
            }
            None if row == Row::Fault => self.fault(cx)?,
            None => self.asked(self.sending.as_ref()?, None, n, cx),
        };
        let asks = |row: Row| matches!(row, Row::Asked(_) | Row::Sending);
        let gap = match (before, row) {
            (None, _) => px(0.),
            // The signs under an answer have room of their own.
            (Some(Row::After(_)), row) if asks(row) => space::s12(),
            (_, row) if asks(row) => space::s32(),
            // The parts of one answer know their own room.
            (Some(Row::Part(..)), Row::Part(..)) => px(0.),
            (Some(Row::Words(..)), Row::Words(..)) => px(0.),
            (_, Row::After(_)) => space::s6(),
            _ => space::s12(),
        };
        let hears = cx.listener(move |this, over: &bool, _, cx| {
            let now = match over {
                true => run,
                false => None,
            };
            if this.over != now {
                this.over = now;
                cx.notify();
            }
        });
        Some(
            div()
                .id(("talk-row", n))
                .w_full()
                .pt(gap)
                .when(!self.again, |el| el.on_hover(hears))
                .child(drawn)
                .into_any_element(),
        )
    }

    /// What the person said, at the side the page is not.
    fn asked(
        &self,
        words: &SharedString,
        turn: Option<(ResourceId, Option<SharedString>)>,
        n: usize,
        cx: &Context<Self>,
    ) -> AnyElement {
        let look = cx.look();
        let words = SharedString::from(words.trim().to_owned());
        let (run, about) = turn.map_or((None, None), |(run, about)| (Some(run), about));
        let trace = match run {
            Some(run) => self.trace(run, n, cx),
            None => super::page::traceless(),
        };
        let change = run.filter(|run| self.over == Some(*run)).map(|run| {
            Button::icon("talk-change", Sign::Rename, "Change what you asked")
                .size(ButtonSize::Small)
                .on_press(self.does(TalkIntent::Change(run), cx))
        });
        let words = trace.words(words, text::reading(), 12, look.ink.primary, Scale(1.));
        div()
            .flex()
            .items_start()
            .justify_end()
            .gap(space::s4())
            .child(
                div()
                    .flex_none()
                    .w(size::control_s())
                    .pt(space::s6())
                    .children(change),
            )
            .child(yours(words, about, &look).flex_shrink_1().min_w_0())
            .into_any_element()
    }

    fn of_turn(
        &self,
        run: ResourceId,
        row: Row,
        n: usize,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let look = cx.look();
        let turn = self.turns.get(&run)?;
        let came = &turn.came;
        let wide = f32::from(self.wide);
        Some(match row {
            Row::Asked(_) => {
                // Said once, for as long as it stays the same page.
                let before = self.before(run);
                let before =
                    before.is_some_and(|before| before.came.aside && before.page == turn.page);
                let about = turn.about.clone().filter(|_| !before);
                self.asked(&turn.asked, Some((run, about)), n, cx)
            }
            Row::More(_, at) => {
                let mut said = came.said.iter().chain(&turn.more);
                self.asked(said.nth(usize::from(at))?, None, n, cx)
            }
            Row::Did(_) => self.did(run, turn, cx),
            Row::Words(_, at) => {
                let page = self.page(run, n, cx);
                page.part(0, usize::from(at), &turn.telling.seen())?
            }
            Row::Short(_) => {
                let page = self.page(run, n, cx);
                let said = came.short.as_ref()?;
                let (whole, into) = turn.flow.at();
                let cut = match whole {
                    0 => Some(pace::cut(said, into, turn.flow.is_calm())?),
                    _ => None,
                };
                let said = cut.as_ref().unwrap_or(said);
                match (said, &came.view) {
                    // It leads to its pages here.
                    (Section::Text { words }, Some(view)) => {
                        page.told(self.answers.read(cx).margin_words(view, words, cx))
                    }
                    _ => page.said(said)?,
                }
            }
            Row::Asks(_) => {
                let asks = came.asks.as_ref()?;
                let waits = asks.waits() && turn.more.is_empty();
                self.asks(run, asks, waits, n, cx)
            }
            Row::Part(_, part, before) => {
                let view = came.view.clone()?;
                let trace = self.trace(run, n, cx);
                let (whole, into) = turn.flow.at();
                let last = (part.0 == whole)
                    .then(|| view.blocks.get(whole))
                    .flatten()
                    .and_then(|block| {
                        let Part::Written(section) = &block.part else {
                            return None;
                        };
                        let cut = pace::cut(section, into, turn.flow.is_calm())?;
                        Some(Block {
                            id: block.id,
                            part: Part::Written(cut),
                        })
                    });
                // It is begun, and no word of it is there yet.
                if part.0 == whole && last.is_none() && turn.comes {
                    return Some(div().into_any_element());
                }
                self.answers.update(cx, |layer, cx| {
                    layer.margin_part(&view, (part, before, last.as_ref()), wide, &trace, cx)
                })?
            }
            Row::Whole(_, led) => {
                let view = came.view.clone()?;
                let trace = self.trace(run, n, cx);
                let marks = match view.written() {
                    true => vec![],
                    false => self.links(&view, &trace, cx),
                };
                let parts = self.answers.update(cx, |layer, cx| {
                    layer.margin(&view, wide, trace, (marks, led), cx)
                });
                div()
                    .flex()
                    .flex_col()
                    .gap(space::s12())
                    .children(parts)
                    .into_any_element()
            }
            Row::Lies(_) => {
                let go = self.does(TalkIntent::Show(run), cx);
                let line = Step {
                    sign: Sign::Canvas,
                    words: came.lies.clone()?,
                    end: SharedString::default(),
                    now: None,
                    failed: false,
                    press: Some(Rc::new(go)),
                };
                let line = Steps {
                    id: format!("talk-lies-{n}").into(),
                    steps: vec![line],
                    scale: Scale(1.),
                };
                line.into_any_element()
            }
            // The last one can be taken up again, also after a restart.
            Row::Ended(_)
                if came.goes_on.is_some() && self.last == Some(run) && self.sending.is_none() =>
            {
                let again = vec![(came.goes_on.clone()?, TalkIntent::GoOn(run))];
                self.stopped(came.ended.clone()?, again, cx)
            }
            Row::Ended(_) => look::words(
                came.ended.clone()?,
                text::small(),
                3,
                look.ink.tertiary,
                Scale(1.),
            )
            .into_any_element(),
            Row::After(_) => self.after(run, came, cx),
            Row::Sending | Row::Fault => return None,
        })
    }

    /// What it has to know from them, with the likely answers. Their own words
    /// go into the field below.
    fn asks(
        &self,
        run: ResourceId,
        asks: &Asks,
        waits: bool,
        n: usize,
        cx: &Context<Self>,
    ) -> AnyElement {
        let look = cx.look();
        let trace = self.trace(run, n, cx);
        let says = SharedString::from(asks.question.clone());
        let says = trace.words(says, text::reading(), 6, look.ink.primary, Scale(1.));
        let answers = asks.answers.iter().filter(|_| waits);
        let answers = answers.enumerate().map(|(i, answer)| {
            let reply = TalkIntent::Reply(run, answer.clone());
            Button::new(("talk-reply", i), answer.clone())
                .kind(ButtonKind::Usual)
                .size(ButtonSize::Small)
                .on_press(self.does(reply, cx))
        });
        let answers: Vec<_> = answers.collect();
        div()
            .flex()
            .flex_col()
            .gap(space::s12())
            .child(says)
            .children(waits.then(|| {
                // Room for what a button casts, which the list would cut.
                let line = div().flex().flex_wrap().gap(space::s8());
                line.pl(space::s2()).pb(space::s8()).children(answers)
            }))
            .into_any_element()
    }

    /// The one before it in its conversation.
    fn before(&self, run: ResourceId) -> Option<&Turn> {
        let at = self.turns.get_index_of(&run)?;
        let first = self.turns.get(&run)?.first;
        let mut before = self.turns.values().take(at).rev();
        before.find(|turn| turn.first == first)
    }

    /// Why there is no answer, where it would have been, and what helps.
    fn fault(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let fault = self.fault.as_ref()?;
        let helps = fault.helps.iter();
        let helps = helps.map(|(name, intent)| (name.clone(), TalkIntent::Help(intent.clone())));
        Some(self.stopped(fault.what.clone(), helps.collect(), cx))
    }

    fn stopped(
        &self,
        what: SharedString,
        helps: Vec<(SharedString, TalkIntent)>,
        cx: &Context<Self>,
    ) -> AnyElement {
        let ink = cx.look().ink.secondary;
        let helps = helps.into_iter().enumerate();
        let helps = helps.map(|(n, (name, intent))| {
            Button::new(("talk-help", n), name)
                .kind(ButtonKind::Usual)
                .size(ButtonSize::Small)
                .on_press(self.does(intent, cx))
        });
        let helps: Vec<_> = helps.collect();
        let what = look::words(what, text::reading(), 4, ink, Scale(1.));
        div()
            .flex()
            .flex_col()
            .gap(space::s12())
            .child(what)
            .when(!helps.is_empty(), |el| {
                // Room for what a button casts, which the list would cut.
                let row = div().flex().flex_wrap().gap(space::s8());
                el.child(row.pl(space::s2()).pb(space::s8()).children(helps))
            })
            .into_any_element()
    }

    /// What it is at, or what it did: one line that opens.
    fn did(&self, run: ResourceId, turn: &Turn, cx: &Context<Self>) -> AnyElement {
        let came = &turn.came;
        let opened = self.opened.contains(&run);
        let words = match came.live && !came.now.is_empty() {
            true => came.now.clone(),
            false => came.read.clone(),
        };
        let this = cx.weak_entity();
        let press: zephium_ui::parts::Handler = Rc::new(move |_, cx| {
            let _ = this.update(cx, |this, cx| {
                this.rows.stay();
                if !this.opened.remove(&run) {
                    this.opened.insert(run);
                }
                cx.notify();
            });
        });
        let line = Step {
            sign: Sign::Book,
            words,
            end: SharedString::default(),
            now: came.live.then_some(self.turning),
            failed: false,
            press: (!came.did.is_empty()).then_some(press),
        };
        let each = came.did.iter().map(|did| Step {
            sign: did.sign,
            words: did.words.clone(),
            end: SharedString::default(),
            now: None,
            failed: false,
            press: did.url.clone().map(|url| {
                let go = self.does(TalkIntent::Link(run, url), cx);
                Rc::new(go) as zephium_ui::parts::Handler
            }),
        });
        let each: Vec<_> = match opened {
            true => each.collect(),
            false => vec![],
        };
        // One alone is stopped at the foot of the conversation.
        let lives = |run: &ResourceId| self.turns.get(run).is_some_and(|t| t.came.live);
        let several = came.live && self.runs().filter(lives).count() > 1;
        let stop = several.then(|| {
            let id = zephium_ui::element_id(b"stop", u128::from_be_bytes(run.bytes()));
            Button::icon(id, Sign::Stop, "Stop this one")
                .size(ButtonSize::Small)
                .on_press(self.does(TalkIntent::Stop(run), cx))
        });
        let line = Steps {
            id: "talk-did".into(),
            steps: vec![line],
            scale: Scale(1.),
        };
        let line = div().flex_1().min_w_0().child(line);
        div()
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap(space::s8())
                    .child(line)
                    .children(stop),
            )
            .when(!each.is_empty(), |el| {
                el.child(div().pl(space::s24()).child(Steps {
                    id: "talk-each".into(),
                    steps: each,
                    scale: Scale(1.),
                }))
            })
            .into_any_element()
    }

    /// The numbers under a part that was not written as a page.
    fn links(&self, view: &AnswerView, trace: &Trace, cx: &Context<Self>) -> Vec<Vec<AnyElement>> {
        let look = cx.look();
        #[cfg(all(debug_assertions, feature = "check-app"))]
        let first = std::cell::Cell::new(false);
        let links = |block: &Block| {
            let mut seen = Vec::new();
            for n in block.citations() {
                if !seen.contains(&n) {
                    seen.push(n);
                }
            }
            seen.into_iter()
                .filter_map(|n| Some((n, view.sources.get(usize::from(n).wrapping_sub(1))?)))
                .map(|(n, s)| {
                    let mark = citation(n, s.title.clone(), trace, &look);
                    #[cfg(all(debug_assertions, feature = "check-app"))]
                    if !first.replace(true) {
                        return located(mark, self.cited.clone()).into_any_element();
                    }
                    mark.into_any_element()
                })
                .collect()
        };
        view.blocks.iter().map(links).collect()
    }

    /// What can be done with an answer. Under the last one it is seen at
    /// once, under the others when one points at them.
    fn after(&self, run: ResourceId, came: &Came, cx: &Context<Self>) -> AnyElement {
        let last = self.answered == Some(run);
        let icon = |id: &'static str, sign, name: &'static str, intent| {
            Button::icon(id, sign, name)
                .size(ButtonSize::Small)
                .on_press(self.does(intent, cx))
        };
        let keep = match came.kept {
            Some(note) => Button::new("talk-note", "Kept")
                .kind(ButtonKind::Bare)
                .size(ButtonSize::Small)
                .on_press(self.does(TalkIntent::Kept(note), cx)),
            None => icon(
                "talk-note",
                Sign::Note,
                "Keep as a note with source",
                TalkIntent::Keep(run),
            ),
        };
        #[cfg(all(debug_assertions, feature = "check-app"))]
        let keep = match last {
            true => located(keep, self.keeps.clone()).into_any_element(),
            false => keep.into_any_element(),
        };
        let shows = last || self.over == Some(run);
        div()
            .flex()
            .items_center()
            .gap(space::s2())
            // The first sign stands under the words, not its button.
            .ml(-space::s4())
            .opacity(if shows { 1. } else { 0. })
            .child(icon(
                "talk-copy",
                Sign::Copy,
                "Copy answer with source",
                TalkIntent::Copy(run),
            ))
            .child(keep)
            .child(icon(
                "talk-task",
                Sign::Task,
                "Make a task from this answer",
                TalkIntent::Task(run),
            ))
            .into_any_element()
    }
}

/// Notes where something came to stand, for a check that points at it.
#[cfg(all(debug_assertions, feature = "check-app"))]
fn located(
    el: impl IntoElement,
    at: Rc<std::cell::Cell<Option<gpui::Point<Pixels>>>>,
) -> impl IntoElement {
    div().relative().child(el).child(
        gpui::canvas(
            move |bounds, _, _| at.set(Some(bounds.center())),
            |_, _, _, _| (),
        )
        .absolute()
        .inset_0(),
    )
}

impl Render for Dialogue {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.frames += 1;
        let manner = match cx.look().reduce_motion {
            _ if matches!(self.turning, Turning::Caught(_)) => Manner::Now,
            true => Manner::Calm,
            false => Manner::Words,
        };
        let now = cx.background_executor().now();
        let mut writes = false;
        for turn in self.turns.values_mut().filter(|t| t.comes) {
            let before = (turn.flow.at().0, turn.telling.long());
            let more = turn.step(now, manner);
            writes |= more;
            turn.comes = more || turn.came.live;
            self.told |= !turn.comes || before != (turn.flow.at().0, turn.telling.long());
        }
        if writes {
            window.request_animation_frame();
        }
        self.let_go();
        if std::mem::take(&mut self.told) {
            self.lay();
        }
        self.marks.anew(false);
        let this = cx.weak_entity();
        let rows = self.rows.list(move |n, _, cx| {
            let row = this.update(cx, |this, cx| this.row(n, cx)).ok().flatten();
            row.unwrap_or_else(|| div().into_any_element())
        });
        let this = cx.weak_entity();
        let rows = Softened {
            rows: rows.size_full().into_any_element(),
            upper: Rc::new(self.rows.upper()),
            again: Rc::new(move |n, _, cx| {
                let row = this.update(cx, |this, cx| {
                    this.again = true;
                    let row = this.row(n, cx);
                    this.again = false;
                    row
                });
                let row = row.ok().flatten();
                row.unwrap_or_else(|| div().into_any_element())
            }),
        };
        let latest = (!self.rows.follows()).then(|| {
            let to = cx.weak_entity();
            let button = Button::icon("talk-latest", Sign::Down, "Jump to latest")
                .kind(ButtonKind::Usual)
                .on_press(move |_, cx| {
                    let _ = to.update(cx, |this, cx| {
                        this.rows.follow();
                        cx.notify();
                    });
                });
            div()
                .absolute()
                .bottom(space::s8())
                .left_0()
                .right_0()
                .flex()
                .justify_center()
                .child(button)
        });
        div()
            .id("page-talk")
            .role(gpui::Role::Log)
            .aria_label("Conversation with the agent")
            .relative()
            .size_full()
            .child(rows)
            .children(latest)
    }
}
