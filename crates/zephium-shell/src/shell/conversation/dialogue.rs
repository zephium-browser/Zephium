//! What the person and their agent said to each other in this workspace. It
//! stands at the right, whoever began it and wherever it was asked. The
//! shell tells it what there is; nothing here is kept anywhere else.

use std::collections::HashSet;
use std::rc::Rc;
use std::sync::Arc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, px, AnyElement, Context, Entity, EventEmitter, InteractiveElement as _, IntoElement,
    ParentElement, Pixels, Render, RenderImage, SharedString, StatefulInteractiveElement as _,
    Styled, Window,
};
use indexmap::IndexMap;
use zephium_host::cards::runs::{RunView, Section};
use zephium_ui::parts::answer::{self as look, citation, Marks, Scale, Trace};
use zephium_ui::parts::companion::Piece;
use zephium_ui::parts::session::{Step, Steps};
use zephium_ui::parts::{Button, ButtonKind, ButtonSize, RunState, Turning};
use zephium_ui::sign::Sign;
use zephium_ui::tokens::{line, size, space, text, ActiveLook as _};

use super::pace::{self, Flow, Manner, Telling};
use super::page::{yours, Page};
use super::rows::Rows;
use crate::model::{CardId, ResourceId};
use crate::shell::answer::{self, AnswerLayer, AnswerView, Block, Cite, Part};
use crate::shell::creature;

/// What a person does in it. The shell knows what that leads to.
#[derive(Clone, Debug)]
pub enum TalkIntent {
    /// It comes into view and was not read yet.
    Load(ResourceId),
    /// Goes to what the words rest on, or only points at it.
    Cite(ResourceId, Cite, bool),
    Link(ResourceId, String),
    /// Goes to where the answer lies.
    Show(ResourceId),
    Copy(ResourceId),
    Keep(ResourceId),
    Kept(CardId),
    Task(ResourceId),
    /// Asks the same once more, in other words.
    Change(ResourceId),
    Earlier,
}

/// Something it did on the way.
#[derive(Clone)]
pub(in crate::shell) struct Did {
    pub sign: Sign,
    pub words: SharedString,
    pub url: Option<String>,
}

/// What lies on the canvas for it.
#[derive(Clone, Default)]
pub(in crate::shell) struct Lies {
    pub name: SharedString,
    pub line: SharedString,
    pub picture: Option<Arc<RenderImage>>,
}

/// What came of one question, as far as it has come.
#[derive(Default)]
pub(in crate::shell) struct Came {
    pub live: bool,
    /// What it is at, for as long as it is.
    pub now: SharedString,
    /// How much it read, in a few words.
    pub read: SharedString,
    pub did: Vec<Did>,
    pub view: Option<Rc<AnswerView>>,
    /// The same in a sentence or two, for where the answer lies in sight.
    pub short: Option<Section>,
    pub lies: Option<Lies>,
    /// Words of its own before there is an answer.
    pub streaming: Arc<str>,
    /// What it asks back.
    pub asks: Option<Section>,
    /// How it ended, where it did not come to its end.
    pub ended: Option<SharedString>,
    pub kept: Option<CardId>,
}

/// One question and what came of it.
struct Turn {
    asked: SharedString,
    /// The page it was asked beside, and what that was called then.
    page: Option<CardId>,
    about: Option<SharedString>,
    row: Option<Arc<RunView>>,
    came: Came,
    /// What was said to it while it worked.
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
    Earlier,
    /// Another page than the one before.
    Asked(ResourceId),
    More(ResourceId, u16),
    Did(ResourceId),
    /// A part of what it says before there is an answer.
    Words(ResourceId, u16),
    /// A stretch of the answer.
    Part(ResourceId, answer::Stretch, Option<usize>),
    /// The answer as one thing.
    Whole(ResourceId),
    Short(ResourceId),
    Lies(ResourceId),
    Asks(ResourceId),
    Ended(ResourceId),
    After(ResourceId),
    Sending,
}

pub struct Dialogue {
    answers: Entity<AnswerLayer>,
    turns: IndexMap<ResourceId, Turn>,
    /// The ones before this one are put away.
    since: Option<ResourceId>,
    sending: Option<SharedString>,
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
    #[cfg(debug_assertions)]
    pub(in crate::shell) cited: Rc<std::cell::Cell<Option<gpui::Point<Pixels>>>>,
    #[cfg(debug_assertions)]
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
            came: Came::default(),
            more: vec![],
            flow: Flow::default(),
            telling: Telling::default(),
            comes: false,
            seen: 0,
        }
    }

    /// Said shortly here, because the answer itself is in sight.
    fn is_short(&self) -> bool {
        self.page.is_none()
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
            since: None,
            sending: None,
            current: None,
            rows: Rows::new(size::ask()),
            told: false,
            marks: Marks::default(),
            opened: HashSet::new(),
            over: None,
            wide: size::agent() - space::s16() * 2.,
            frames: 0,
            turning: Turning::Going,
            #[cfg(debug_assertions)]
            cited: Rc::default(),
            #[cfg(debug_assertions)]
            keeps: Rc::default(),
        }
    }

    /// Whether anything was said since it was begun anew.
    pub fn is_empty(&self) -> bool {
        self.sending.is_none() && self.first() >= self.turns.len()
    }

    /// The place of the first one that is not put away.
    fn first(&self) -> usize {
        let since = self.since.and_then(|run| self.turns.get_index_of(&run));
        since.map_or(0, |n| n + 1)
    }

    /// Which runs there are, the oldest first, with what was asked and the
    /// page it was asked beside. Those that are gone are forgotten.
    pub fn list(&mut self, all: Vec<(ResourceId, SharedString, Option<CardId>)>) {
        let mut before = std::mem::take(&mut self.turns);
        for (run, asked, page) in all {
            let turn = before.swap_remove(&run);
            let mut turn = turn.unwrap_or_else(|| Turn::new(asked, page));
            turn.page = page;
            self.turns.insert(run, turn);
        }
        self.since = self.since.filter(|run| self.turns.contains_key(run));
        self.told = true;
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
        turn.about = about;
        turn.row = Some(row);
        turn.came = came;
        turn.count();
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
        cx: &mut Context<Self>,
    ) {
        self.told |= self.current != current || self.sending != sending;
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
    #[cfg(debug_assertions)]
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
        (turn.about, turn.came) = (about, came);
        turn.count();
        if new && !turn.came.live {
            turn.step(std::time::Instant::now(), Manner::Now);
        }
        turn.comes = !new || turn.came.live;
        self.told = true;
    }

    /// What was just said is seen, wherever one was reading.
    pub fn follow(&mut self) {
        self.rows.follow();
    }

    /// Begins anew, or shows again what was before.
    pub fn begin_anew(&mut self, anew: bool, cx: &mut Context<Self>) {
        self.since = anew
            .then(|| self.turns.last().map(|(run, _)| *run))
            .flatten();
        self.told = true;
        self.rows.follow();
        cx.notify();
    }

    pub fn is_anew(&self) -> bool {
        self.since.is_some()
    }

    /// The runs that are not put away, the newest first.
    pub fn runs(&self) -> impl Iterator<Item = ResourceId> + '_ {
        let first = self.first();
        self.turns.keys().skip(first).rev().copied()
    }

    pub fn came(&self, run: ResourceId) -> Option<(&SharedString, &Came)> {
        let turn = self.turns.get(&run)?;
        Some((&turn.asked, &turn.came))
    }

    fn lay(&mut self) {
        let first = self.first();
        let mut rows = vec![];
        rows.extend((first > 0).then_some(Row::Earlier));
        for (&run, turn) in self.turns.iter().skip(first) {
            rows.push(Row::Asked(run));
            let came = &turn.came;
            if came.live || !came.read.is_empty() {
                rows.push(Row::Did(run));
            }
            let more = 0..turn.more.len() as u16;
            rows.extend(more.map(|n| Row::More(run, n)));
            let short = turn.is_short();
            let (whole, _) = turn.flow.at();
            if !turn.writes() {
                let long = turn.telling.long() as u16;
                rows.extend((0..long).map(|n| Row::Words(run, n)));
            } else if short {
                rows.push(Row::Short(run));
            } else if let Some(view) = &came.view {
                if view.stands.is_some() || !view.written() {
                    rows.push(Row::Whole(run));
                } else {
                    let mut before = None;
                    for part in answer::stretches(view) {
                        if part.0 > whole {
                            break;
                        }
                        rows.push(Row::Part(run, part, before));
                        before = Some(part.0);
                    }
                }
            }
            let all = !turn.comes;
            if all && short && came.lies.is_some() {
                rows.push(Row::Lies(run));
            }
            // The whole answer says it itself.
            if all && came.asks.is_some() && (short || came.live) {
                rows.push(Row::Asks(run));
            }
            if came.ended.is_some() && self.current != Some(run) {
                rows.push(Row::Ended(run));
            }
            if all && !came.live && came.view.as_ref().is_some_and(|v| !v.blocks.is_empty()) {
                rows.push(Row::After(run));
            }
        }
        rows.extend(self.sending.is_some().then_some(Row::Sending));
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
            marks: self.marks.row(n),
            lit: None,
            open: Rc::new(move |n, _, cx| {
                let _ = open.update(cx, |_, cx| cx.emit(TalkIntent::Cite(run, n, true)));
            }),
            over: Rc::new(move |n, _window, cx| {
                let Some(n) = n else { return };
                let _ = over.update(cx, |_this, cx| {
                    #[cfg(debug_assertions)]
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
            Row::Earlier => {
                let earlier = Button::new("talk-earlier", "Earlier")
                    .size(ButtonSize::Small)
                    .kind(ButtonKind::Bare)
                    .on_press(self.does(TalkIntent::Earlier, cx));
                return Some(div().flex().child(earlier).into_any_element());
            }
            Row::Sending => None,
            Row::Asked(run)
            | Row::More(run, _)
            | Row::Did(run)
            | Row::Words(run, _)
            | Row::Part(run, ..)
            | Row::Whole(run)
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
                if turn.row.is_none() && turn.came.view.is_none() && !turn.came.live {
                    cx.emit(TalkIntent::Load(run));
                }
                self.of_turn(run, row, n, cx)?
            }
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
                .on_hover(hears)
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
            Row::Asked(_) => self.asked(&turn.asked, Some((run, turn.about.clone())), n, cx),
            Row::More(_, at) => self.asked(turn.more.get(usize::from(at))?, None, n, cx),
            Row::Did(_) => self.did(run, turn, cx),
            Row::Words(_, at) => {
                let page = self.page(run, n, cx);
                page.part(0, usize::from(at), &turn.telling.seen())?
            }
            Row::Short(_) => {
                let page = self.page(run, n, cx);
                let said = came.short.as_ref()?;
                let (whole, into) = turn.flow.at();
                match whole {
                    0 => page.said(&pace::cut(said, into, turn.flow.is_calm())?)?,
                    _ => page.said(said)?,
                }
            }
            Row::Asks(_) => self.page(run, n, cx).said(came.asks.as_ref()?)?,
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
            Row::Whole(_) => {
                let view = came.view.clone()?;
                let trace = self.trace(run, n, cx);
                let marks = match view.written() {
                    true => vec![],
                    false => self.links(&view, &trace, cx),
                };
                let parts = self
                    .answers
                    .update(cx, |layer, cx| layer.margin(&view, wide, trace, marks, cx));
                div()
                    .flex()
                    .flex_col()
                    .gap(space::s12())
                    .children(parts)
                    .into_any_element()
            }
            Row::Lies(_) => {
                let lies = came.lies.clone()?;
                let piece = Piece::new(
                    "talk-lies",
                    creature::at_work(RunState::Done),
                    lies.name,
                    lies.line,
                )
                .picture(lies.picture)
                .on_press(self.does(TalkIntent::Show(run), cx));
                // Its picture stands under the words, its ground around it.
                div().mx(-space::s8()).child(piece).into_any_element()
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
            Row::Earlier | Row::Sending => return None,
        })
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
        div()
            .child(Steps {
                id: "talk-did".into(),
                steps: vec![line],
                scale: Scale(1.),
            })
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
        #[cfg(debug_assertions)]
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
                    #[cfg(debug_assertions)]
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
        let last = self.turns.last().is_some_and(|(last, _)| *last == run);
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
        #[cfg(debug_assertions)]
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
#[cfg(debug_assertions)]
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
            .child(rows.size_full())
            .when(self.rows.is_above(), |el| {
                let edge = div().absolute().top_0().left_0().right_0();
                el.child(edge.h(line::edge()).bg(cx.look().ink.faint))
            })
            .children(latest)
    }
}
