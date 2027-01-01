//! An answer that is made of blocks: what they are, and the view that keeps
//! and draws them where the answer stands.

use zephium_canvas::{Seen, Stands as _};
use zephium_host::cards::runs::blocks::{Got, Made, Planned, Want};
use zephium_host::cards::runs::{self, Hand};
use zephium_ui::tokens::space;

use super::super::layer::Sight;
use super::super::*;
use super::On;
use crate::shell::made::{Head, MadeIntent, MadeView};

/// Under the last of the blocks, before what one asks on in.
const APART: f32 = 40.;
/// About as high as that is.
const FOOT: f32 = 60.;
/// Both together.
pub(in crate::shell::answer) const ASKS_ON: f32 = APART + FOOT;
/// As wide as what one asks on in.
const ON: f32 = 720.;

/// What an answer is made of, where it is made of blocks.
#[derive(Clone)]
pub struct Blocks {
    pub made: Vec<Made>,
    pub got: Vec<(Want, Got)>,
    /// What is announced and still to come.
    pub planned: Vec<Planned>,
    /// In which order all of it stands.
    pub order: Vec<Planned>,
    /// What nobody found of it, as the app says it under the words.
    pub open: SharedString,
}

impl Blocks {
    pub fn of(doc: &runs::Document) -> Option<Arc<Self>> {
        let (made, got) = (doc.answer.made(), doc.answer.got());
        let planned = doc.answer.planned();
        (!made.is_empty() || !planned.is_empty()).then(|| {
            Arc::new(Self {
                made: made.to_vec(),
                got: got.to_vec(),
                planned: planned.to_vec(),
                order: doc.answer.order().to_vec(),
                open: doc.answer.still_open().unwrap_or_default().into(),
            })
        })
    }
}

/// The view of the blocks, and what listens to it.
pub(in crate::shell::answer) struct Kept {
    pub view: Entity<MadeView>,
    /// How large it will be with what one asks on in, before it was drawn.
    pub size: Point,
    /// Where each of its parts ends, and how large it is.
    pub parts: Vec<(Point, f32)>,
    _hears: [gpui::Subscription; 2],
}

impl Kept {
    /// What was asked for, before all else there is to it.
    pub(in crate::shell::answer) fn main(&self) -> Option<&(Point, f32)> {
        let blocks = self.parts.get(1..)?;
        blocks.iter().find(|(_, by)| *by > 1.).or(blocks.first())
    }
}

/// Who finds what the blocks show, given to the view that draws them.
#[derive(Clone, Default)]
pub struct Finds {
    pub pictures: Option<Arc<zephium_search::Pictures>>,
    pub atlas: Option<Arc<zephium_host::maps::Atlas>>,
}

impl AnswerView {
    pub(in crate::shell::answer) fn still_open(&self) -> SharedString {
        let made = self.made.as_ref();
        made.map(|made| made.open.clone()).unwrap_or_default()
    }

    /// What stands over the blocks: the sentence it comes to, or until there
    /// is one, what is being done.
    pub(in crate::shell) fn head(&self) -> (Head, bool) {
        let layout = self.stands.as_ref();
        let says = layout.and_then(|l| l.head.clone());
        let works = self.next.is_some();
        match says {
            Some(says) => {
                let why = layout.and_then(|l| l.words.first());
                let why = why.map(|words| zephium_host::cards::runs::spoken(words));
                let head = Head {
                    says: zephium_host::cards::runs::regional(&says).into(),
                    why: why
                        .map(|w| zephium_host::cards::runs::regional(&w).into())
                        .unwrap_or_default(),
                    open: self.still_open(),
                };
                (head, false)
            }
            None => (
                Head {
                    says: self.next.clone().unwrap_or_default(),
                    ..Head::default()
                },
                works,
            ),
        }
    }
}

impl AnswerLayer {
    pub fn set_finds(&mut self, finds: Finds, cx: &mut Context<Self>) {
        if let Some(Kept { view, .. }) = &self.of_blocks {
            let finds = finds.clone();
            view.update(cx, |view, _| {
                view.set_reader(finds.pictures);
                view.set_atlas(finds.atlas);
            });
        }
        self.finds = finds;
    }

    /// What stands over parts that never got their sentence. They stay, and
    /// it says why there is no more of them.
    fn unfinished(&self) -> Head {
        let why = match self.now.as_ref().map(|now| &now.1) {
            Some(Now::Failed { what, .. }) => what.clone(),
            _ => SharedString::default(),
        };
        Head {
            says: "This is how far it came".into(),
            why,
            ..Head::default()
        }
    }

    /// Hands the blocks of `doc` to the view that draws them, which stays
    /// the same for as long as the answer is.
    pub(in crate::shell::answer) fn keep_blocks(
        &mut self,
        doc: Option<&AnswerView>,
        cx: &mut Context<Self>,
    ) {
        let blocks = doc.and_then(|doc| Some((doc, doc.made.clone()?)));
        // Parts that were only announced when it ended never come.
        let is_there = |(doc, blocks): &(&AnswerView, Arc<Blocks>)| {
            let (head, works) = doc.head();
            works || !head.says.is_empty() || !blocks.made.is_empty()
        };
        let Some((doc, blocks)) = blocks.filter(is_there) else {
            self.of_blocks = None;
            return;
        };
        if self.of_blocks.is_none() {
            let view = cx.new(MadeView::new);
            let finds = self.finds.clone();
            view.update(cx, |view, _| {
                view.set_reader(finds.pictures);
                view.set_atlas(finds.atlas);
            });
            self.hold_blocks(view, cx);
        }
        let Some(Kept { view, .. }) = &self.of_blocks else {
            return;
        };
        let (mut head, works) = doc.head();
        if head.says.is_empty() && !works {
            head = self.unfinished();
        }
        let sources = doc.sources.clone();
        view.update(cx, |view, cx| {
            let Blocks {
                made,
                got,
                planned,
                order,
                ..
            } = (*blocks).clone();
            view.announce(planned, order);
            view.show(head, made, got, sources, works, cx);
        });
        // The view goes to it before it was ever drawn.
        let read = view.read(cx);
        let (ends, parts, wants) = (read.ends(), read.parts(), read.wants(cx));
        self.ends.replace(ends);
        if let Some(kept) = &mut self.of_blocks {
            kept.parts = parts;
            kept.size = Point::new(wants.wide, wants.high + ASKS_ON);
        }
    }

    #[cfg(test)]
    pub(in crate::shell) fn made_view(&self) -> Option<Entity<MadeView>> {
        self.of_blocks.as_ref().map(|kept| kept.view.clone())
    }

    /// From now on this answer is the one that hears of what is done to them.
    pub(in crate::shell::answer) fn hold_blocks(
        &mut self,
        view: Entity<MadeView>,
        cx: &mut Context<Self>,
    ) {
        let _hears = [
            cx.subscribe(&view, |this, _, intent: &MadeIntent, cx| {
                this.on_blocks(intent, cx)
            }),
            cx.observe(&view, |_, _, cx| cx.notify()),
        ];
        self.of_blocks = Some(Kept {
            view,
            size: Point::default(),
            parts: Vec::new(),
            _hears,
        });
    }

    fn on_blocks(&mut self, intent: &MadeIntent, cx: &mut Context<Self>) {
        let Some((doc, _)) = self.doc.clone() else {
            return;
        };
        match intent {
            MadeIntent::Turned { block, turn } => {
                let hand = Hand::Turn {
                    block: block.clone(),
                    turn: turn.clone(),
                };
                cx.emit(AnswerIntent::Hand(doc.card, hand));
            }
            MadeIntent::Open(url) => {
                let of = |s: &Source| s.url.as_deref() == Some(url.as_str());
                match doc.sources.iter().position(of) {
                    Some(n) => self.open_source(n as Cite + 1, cx),
                    None => cx.emit(AnswerIntent::OpenLink(doc.card, url.clone())),
                }
            }
        }
    }

    /// Those that are out of sight give their pictures back.
    pub(in crate::shell::answer) fn blocks_away(&self, cx: &mut Context<Self>) {
        if let Some(Kept { view, .. }) = &self.of_blocks {
            let away = Seen {
                near: false,
                ..Seen::default()
            };
            view.update(cx, |view, cx| view.seen(away, cx));
        }
    }

    /// The blocks with the sentence over them, and below them the steps to
    /// take and where one asks on.
    pub(in crate::shell::answer) fn drawn_blocks(
        &mut self,
        doc: &AnswerView,
        sight: &Sight,
        window: Option<&mut Window>,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let view = self.of_blocks.as_ref()?.view.clone();
        let s = sight.scale;
        let wants = view.update(cx, |view, cx| {
            let seen = Seen {
                zoom: s.0,
                near: true,
                ..Seen::default()
            };
            view.seen(seen, cx);
            view.wants(cx)
        });
        self.ends.replace(view.read(cx).ends());
        let parts = view.read(cx).parts();
        if let Some(kept) = &mut self.of_blocks {
            kept.parts = parts;
        }
        let trace = self.trace(cx);
        self.free = true;
        let on = On {
            doc,
            sight,
            trace: &trace,
            width: ON,
            free: true,
            led: false,
            way: self.question.is_some(),
            apart: true,
        };
        let road = doc.road.clone();
        let steps = road.map(|road| self.steps((doc.card, &road), None, on, cx));
        let steps = steps.into_iter().flatten();
        let steps: Vec<_> = steps.map(|own| own.drawn).collect();
        let live = window.is_some();
        let foot = (self.has_foot(on, live)).then(|| self.foot_of(None, on, window, cx));
        let below = steps.into_iter().chain(foot);
        let below = below.map(|el| {
            div()
                .w(s.at(ON))
                .pt(s.at(APART))
                .child(el)
                .into_any_element()
        });
        Some(
            div()
                .flex()
                .flex_col()
                .gap(s.of(space::s2()))
                .child(div().w(s.at(wants.wide)).h(s.at(wants.high)).child(view))
                .children(below)
                .into_any_element(),
        )
    }
}
