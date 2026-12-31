//! Everything asked in a workspace stands in its row, each question with its
//! answer. One of them is at hand: what is said to it, what it asks and what
//! comes of it is what the window hears of. The others stand as they were
//! left, and come to hand with the first press that means them.

use std::collections::{HashMap, HashSet};

use gpui::{Entity, Subscription};
use zephium_canvas::model::rows::Distance;
use zephium_canvas::model::Id;
use zephium_canvas::Canvas;

use super::*;
use crate::shell::answer::AnswerLayer;
use crate::shell::canvas_id;
use crate::shell::searches::around;

/// One that stands there without being at hand.
struct Stood {
    run: p::ResourceId,
    layer: Entity<AnswerLayer>,
    /// What it was drawn from last.
    drawn: Option<Arc<runs::RunView>>,
    told: Vec<Subscription>,
}

#[derive(Default)]
pub(in crate::shell) struct Stands {
    all: Vec<Stood>,
    /// Those that are read right now, and those that could not be.
    reads: HashSet<p::ResourceId>,
    lost: HashSet<p::ResourceId>,
}

/// Something that was asked on the canvas.
#[derive(Clone, Copy)]
pub(in crate::shell) struct AskedHere {
    pub run: p::ResourceId,
    pub card: CardId,
    pub group: p::GroupId,
    /// Whether it was asked on the canvas or beside a page is not known yet.
    pub unsure: bool,
}

/// What draws a question with its answer, and what the window hears of it.
pub(in crate::shell) type Told = (Entity<AnswerLayer>, Vec<Subscription>);

impl Shell {
    pub(in crate::shell) fn answers_on(canvas: &Entity<Canvas>, cx: &mut Context<Self>) -> Told {
        let own = canvas.clone();
        let layer = cx.new(|cx| AnswerLayer::new(own, cx));
        // Its last height is known once nothing in it moves any more.
        let grows = cx.observe(&layer, |this: &mut Self, layer, cx| {
            this.answer_grew(&layer, cx);
            if layer == this.answer_layer {
                this.rest_again(false, cx)
            }
        });
        let says = cx.subscribe(
            &layer,
            |this: &mut Self, layer, says: &answer::AnswerIntent, cx| {
                this.hear_answer(&layer, says, cx)
            },
        );
        let seats = cx.subscribe(&layer, |this: &mut Self, _, _: &answer::Seats, cx| {
            this.with_window(cx, |this, window, cx| this.stand_again(window, cx));
        });
        (layer, vec![grows, says, seats])
    }

    /// What draws all of them, the one at hand first.
    pub(in crate::shell) fn answer_layers(&self) -> impl Iterator<Item = &Entity<AnswerLayer>> {
        let others = self.asked.all.iter().map(|stood| &stood.layer);
        std::iter::once(&self.answer_layer).chain(others)
    }

    /// The one at hand on the canvas, also while the chat has the agent.
    pub(in crate::shell) fn answer_at_hand(&self) -> Option<p::ResourceId> {
        self.canvas_agent()?.key.map(|key| key.run)
    }

    pub(in crate::shell) fn stood_run(&self, run: p::ResourceId) -> Option<&Entity<AnswerLayer>> {
        let mut all = self.asked.all.iter();
        all.find(|stood| stood.run == run).map(|stood| &stood.layer)
    }

    /// What one that is not at hand goes by in its row.
    pub(in crate::shell) fn stands_under(&self, layer: &Entity<AnswerLayer>) -> Option<Id> {
        let mut all = self.asked.all.iter();
        let stood = all.find(|stood| stood.layer == *layer)?;
        self.run_card(stood.run).map(|card| canvas_id(card.id))
    }

    /// The card it stands under. An answer goes on under the one its question
    /// had, so that nothing moves as it comes.
    pub(in crate::shell) fn run_card(&self, run: p::ResourceId) -> Option<&p::Card> {
        let is_card = |c: &&p::Card| c.kind == p::CardKind::AgentSession(run);
        self.run_cards().values().find(is_card)
    }

    /// Whether it was asked on the canvas: neither in the chat nor for a
    /// coding agent, which has a card of its own.
    fn is_asked_here(&self, run: p::ResourceId) -> bool {
        !self.is_talk(run) && !self.works_outside(run) && self.working.card_of(run).is_none()
    }

    /// The card of the one at hand.
    pub(in crate::shell) fn at_hand_unread(&self, cx: &gpui::App) -> Option<&p::Card> {
        let run = self.answer_at_hand()?;
        let card = self.run_card(run).filter(|_| self.is_asked_here(run))?;
        let sessions = self.session_layer.read(cx);
        sessions.work(card.id).is_none().then_some(card)
    }

    /// All that was asked on this canvas and is not at hand. What was asked on
    /// from an answer stands beside it, so only the last of those is told.
    pub(in crate::shell) fn asked_here(&self) -> Vec<AskedHere> {
        let state = &self.store.state;
        let cards = &state.canvas.run_cards;
        let session = |card: &p::Card| match card.kind {
            p::CardKind::AgentSession(run) => Some(run),
            _ => None,
        };
        let on_canvas: Vec<(p::ResourceId, &p::Card)> = cards
            .values()
            .filter_map(|card| Some((session(card)?, card)))
            .filter(|(run, _)| self.is_asked_here(*run))
            .collect();
        let before = |card: &p::Card| {
            let p::Origin::Card(id) = card.origin else {
                return None;
            };
            let answer = cards.get(&id)?;
            let p::Origin::Agent(asked) = answer.origin else {
                return None;
            };
            matches!(answer.kind, p::CardKind::Answer(_)).then(|| session(cards.get(&asked)?))?
        };
        let followed: HashMap<_, _> = (on_canvas.iter())
            .filter_map(|(run, card)| Some((before(card)?, *run)))
            .collect();
        let at_hand = self.answer_at_hand();
        // Where they went back to an earlier one, that alone stands there.
        let mut after = at_hand.and_then(|run| followed.get(&run)).copied();
        let mut left: HashSet<_> = at_hand.into_iter().collect();
        while let Some(run) = after.filter(|run| left.insert(*run)) {
            after = followed.get(&run).copied();
        }
        let pages = &state.canvas.bindings.pages;
        let here = on_canvas.into_iter().filter_map(|(run, card)| {
            if left.contains(&run) || followed.contains_key(&run) || self.asked.lost.contains(&run)
            {
                return None;
            }
            let of_page = matches!(card.origin, p::Origin::Card(id) if pages.contains(&id));
            let known = state.runs.entries.contains_key(&run) || self.stood_run(run).is_some();
            Some(AskedHere {
                run,
                card: card.id,
                group: card.group,
                unsure: of_page && !known,
            })
        });
        here.collect()
    }

    /// This one is at hand from here on, or one that has yet to be asked. The
    /// one that was stays where it stands.
    pub(super) fn take_to_hand(&mut self, run: Option<p::ResourceId>, cx: &mut Context<Self>) {
        let own = self.answer_at_hand();
        if own == run && run.is_some() {
            return;
        }
        let at = (self.asked.all.iter()).position(|stood| Some(stood.run) == run);
        let next = at.map(|at| self.asked.all.remove(at));
        let (layer, told) = match next {
            Some(stood) => (stood.layer, stood.told),
            None => Self::answers_on(&self.canvas, cx),
        };
        let layer = std::mem::replace(&mut self.answer_layer, layer);
        let told = std::mem::replace(&mut self.answer_told, told);
        if let Some(run) = own.filter(|_| !layer.read(cx).is_empty()) {
            self.asked.all.push(Stood {
                run,
                layer,
                drawn: None,
                told,
            });
        }
        let answers = self.answer_layer.clone();
        self.dialogue.update(cx, |d, _| d.draw_with(answers));
        cx.notify();
    }

    /// Nothing of this workspace stands there any more.
    pub(in crate::shell) fn leave_stands(&mut self) {
        self.asked = Stands::default();
    }

    /// Draws those the view is near to as they are now, and lets go of those
    /// it has left. What is not in memory is read first.
    pub(in crate::shell) fn follow_stands(&mut self, cx: &mut Context<Self>) {
        let here = self.asked_here();
        let was = self.asked.all.len();
        let is_here = |stood: &Stood| here.iter().any(|asked| asked.run == stood.run);
        self.asked.all.retain(is_here);
        let mut changed = self.asked.all.len() != was;
        let Some((seen, distance)) = self.rows.near else {
            if changed {
                self.settle_rows(cx);
            }
            return;
        };
        let (comes, goes) = around(seen);
        for asked in here {
            let laid = &self.rows.laid;
            let at = match asked.unsure {
                false => laid.things.get(&canvas_id(asked.card)).copied(),
                true => laid.row(self.row_it_joins(asked.group)).map(|r| r.rect),
            };
            // One that was not laid yet may be close by.
            let near = |to| distance != Distance::Cover && at.is_none_or(|at| at.overlaps(to));
            let stands = self.stood_run(asked.run).is_some();
            if !near(if stands { goes } else { comes }) {
                self.asked.all.retain(|stood| stood.run != asked.run);
                continue;
            }
            let row = self.store.state.runs.entries.get(&asked.run).cloned();
            match row.filter(|row| row.key.scope() == self.store.state.canvas.scope) {
                Some(row) => changed |= self.stand(asked, row, cx),
                None if !stands => self.read_run(asked.run, cx),
                None => {}
            }
        }
        if changed {
            self.settle_rows(cx);
        }
    }

    fn read_run(&mut self, run: p::ResourceId, cx: &mut Context<Self>) {
        let Some(key) = self.run_key(run) else { return };
        if !self.asked.reads.insert(run) {
            return;
        }
        let scope = self.store.state.canvas.scope;
        self.then(m::Ask::Run(RunAsk::Inspect(key)), move |s, _, _, cx| {
            if s.store.state.canvas.scope != scope {
                return;
            }
            s.asked.reads.remove(&run);
            if !s.store.state.runs.entries.contains_key(&run) {
                s.asked.lost.insert(run);
            }
            s.follow_stands(cx);
        });
        cx.notify();
    }

    /// Draws one of them. Whether that is new.
    fn stand(&mut self, asked: AskedHere, row: Arc<runs::RunView>, cx: &mut Context<Self>) -> bool {
        let AskedHere { run, card, .. } = asked;
        let known = self.asked.all.iter().find(|stood| stood.run == run);
        let same = |stood: &Stood| stood.drawn.as_ref().is_some_and(|d| Arc::ptr_eq(d, &row));
        if known.is_some_and(same) {
            return false;
        }
        let layer = match known {
            Some(stood) => stood.layer.clone(),
            None => {
                let (layer, told) = Self::answers_on(&self.canvas, cx);
                self.asked.all.push(Stood {
                    run,
                    layer: layer.clone(),
                    drawn: None,
                    told,
                });
                layer
            }
        };
        let at = layer.read(cx).question.as_ref().map(|q| q.at);
        let (question, _, mut missing) = self.question_of(&row, card, at.unwrap_or_default());
        let bindings = &self.store.state.canvas.bindings;
        let answer = row.answer.filter(|id| bindings.cards.contains_key(id));
        let way = Way {
            next: row.live.then(|| doing(&row, &self.store)),
            said: None,
            done: has_come(&row),
        };
        let drawn = answer
            .zip(row.document.as_ref())
            .and_then(|(card, doc)| self.answer_of(Some(run), card, doc, way));
        let pages = self.pages_of(row.document.as_deref(), Some(&row));
        let now = self.now_of(&row, false, pages);
        let reader = self.pages.borrow().search_pictures();
        let laid = self.cards().iter().filter(|c| self.laid(c));
        let laid = laid.map(|c| (c.id, c.bounds.rect())).collect();
        let note = answer.and_then(|answer| self.note_of(answer, cx));
        layer.update(cx, |l, cx| {
            l.set_reader(reader);
            l.goes_by(run_number(run));
            l.set_now(Some((run_number(run), now)), cx);
            l.set_question(Some(question), cx);
            l.set_cards(laid, cx);
            let doc = drawn.map(|drawn| {
                missing.extend(drawn.missing);
                l.set_choices(drawn.written, drawn.picks);
                let held = l.place().map(|(_, at)| at);
                let at = l.at_its_end(&drawn.view).or(held).unwrap_or_default();
                (drawn.view, at)
            });
            l.set_answer(doc, cx);
            l.set_note(note, cx);
        });
        let origin = self.run_cards().get(&card).map(|card| card.origin);
        if let Some(origin) = origin {
            self.earlier_turns(&layer, (row.key, &row.words), origin, cx);
        }
        self.ask_icons(missing);
        if let Some(stood) = self.asked.all.iter_mut().find(|stood| stood.run == run) {
            stood.drawn = Some(row);
        }
        true
    }

    /// Those that are drawn are asked for the same look again.
    pub(in crate::shell) fn draw_answers_anew(&self, cx: &mut Context<Self>) {
        for layer in self.answer_layers() {
            layer.update(cx, |_, cx| cx.notify());
        }
    }

    fn hear_answer(
        &mut self,
        layer: &Entity<AnswerLayer>,
        says: &answer::AnswerIntent,
        cx: &mut Context<Self>,
    ) {
        use answer::AnswerIntent as I;
        let stood = self.asked.all.iter().find(|stood| stood.layer == *layer);
        let Some(run) = stood.map(|stood| stood.run) else {
            return self.tell_answer(says, cx);
        };
        match says {
            I::Seen => {}
            I::Run(_)
            | I::Road(..)
            | I::Said(_)
            | I::Further { .. }
            | I::Reply { .. }
            | I::Tasks(..)
            | I::Set { .. }
            | I::Hand(..) => {
                let says = says.clone();
                self.with_window(cx, move |s, window, cx| {
                    s.mean(run, says, window, cx);
                });
            }
            _ => self.tell_answer(says, cx),
        }
    }

    /// A press meant this one, so it comes to hand and then hears of it.
    fn mean(
        &mut self,
        run: p::ResourceId,
        says: answer::AnswerIntent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.store.state.runs.entries.contains_key(&run) {
            let Some(key) = self.run_key(run) else { return };
            return self.then(m::Ask::Run(RunAsk::Inspect(key)), move |s, done, w, cx| {
                if done.is_some() && s.store.state.runs.entries.contains_key(&run) {
                    s.mean(run, says, w, cx);
                }
            });
        }
        self.select_agent(run, w, cx);
        if self.answer_at_hand() != Some(run) {
            return;
        }
        let says = match says {
            answer::AnswerIntent::Run(says) => {
                answer::AnswerIntent::Run(says.of(self.connected.agent.serial))
            }
            says => says,
        };
        self.tell_answer(&says, cx);
    }

    fn tell_answer(&mut self, says: &answer::AnswerIntent, cx: &mut Context<Self>) {
        use crate::shell::camera;
        if let answer::AnswerIntent::OpenSource(card) = says
            && let Some(rect) = self.card(*card).map(|c| c.bounds.rect())
        {
            let to = camera::reveal(self.canvas.read(cx).camera(), rect, self.area());
            self.canvas.update(cx, |c, cx| c.glide(to, cx));
        }
        match says {
            answer::AnswerIntent::Look(rect) => {
                self.canvas.update(cx, |canvas, _| canvas.touch());
                self.look_at(*rect, cx)
            }
            answer::AnswerIntent::Run(i) => cx.emit(i.clone()),
            _ => cx.emit(says.clone()),
        }
    }
}

/// A number for what one of them says of itself. Those that are at hand count
/// from one.
fn run_number(run: p::ResourceId) -> u64 {
    let bytes = run.bytes();
    let last = bytes[8..].iter().fold(0, |n, b| n << 8 | u64::from(*b));
    last | 1 << 63
}

#[cfg(all(test, debug_assertions))]
mod tests;
