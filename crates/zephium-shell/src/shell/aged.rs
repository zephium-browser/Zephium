//! A subject nobody was at for a week rests: it stands where it stood, as its
//! cover, and opens with one press. Which ones do is settled when somebody
//! comes to a workspace, and never under their eyes. What a person put
//! somewhere stays as it is, and so does what works or waits for them.

use std::collections::{HashMap, HashSet};

use gpui::{
    div, img, px, size, App, Context, Entity, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, Styled as _, StyledImage as _, WeakEntity, Window,
};
use zephium_canvas::model::rows::{Row, Wants};
use zephium_canvas::model::{Camera, Id, Point, Rect};
use zephium_canvas::Canvas;
use zephium_ui::movement::Opening;
use zephium_ui::parts::cover::{Inside, Resting, SEEN};
use zephium_ui::parts::found::Scale;
use zephium_ui::tokens::radius;

use super::whole::{Reads, Subject};
use super::work::At;
use super::{canvas_id, search, Shell};
use crate::model::{Ask, CardId, CardKind};

const WEEK: i64 = 7 * 24 * 3_600_000;
/// A workspace with no more subjects than this shows all of them.
const FEW: usize = 6;
/// Those they were at last stay open, however long ago that was.
const LAST: usize = 3;
/// Quieter than what is open: as high as its name and a few lines need, so
/// that a handful of them are seen at once.
pub(super) const COVER: Wants = Wants::new(696., 176.);
/// Its letters can still be read from a little further away.
const LETTERS: f32 = 1.2;
/// So many names say what was found where nothing came of it yet.
const NAMES: usize = 3;
/// What is so far outside of the view is not read.
const NEAR: f32 = 200.;
/// The cover goes in this part of its way, and its picture all along it.
const WORDS: f32 = 0.5;

/// What rests here.
#[derive(Default)]
pub(super) struct Aged {
    /// How many things each held when it was left. One more, and it is open.
    rows: HashMap<Id, usize>,
    cards: HashSet<CardId>,
}

impl Aged {
    pub fn holds(&self, card: CardId) -> bool {
        self.cards.contains(&card)
    }
}

/// One that was opened, on its way.
struct Opens {
    subject: Subject,
    from: Rect,
    /// Where the thing stands that its picture shows.
    to: Option<Rect>,
    way: Opening,
}

pub(super) struct AgedLayer {
    shell: WeakEntity<Shell>,
    frame: Entity<(Camera, Rect)>,
    all: Vec<(Subject, Rect)>,
    reads: Reads,
    opens: Option<Opens>,
}

impl AgedLayer {
    pub fn new(shell: WeakEntity<Shell>, canvas: &Entity<Canvas>, cx: &Context<Self>) -> Self {
        let frame = canvas.read(cx).projection.frame.clone();
        Self {
            shell,
            frame,
            all: Vec::new(),
            reads: Reads::default(),
            opens: None,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.all.is_empty() && self.opens.is_none()
    }

    fn show(&mut self, all: Vec<(Subject, Rect)>, cx: &mut Context<Self>) {
        if all.is_empty() && self.all.is_empty() {
            return;
        }
        self.reads.keep(all.iter().map(|(subject, _)| subject.id));
        self.all = all;
        cx.notify();
    }

    fn open(&mut self, row: Id, to: Option<Rect>, reduce: bool, cx: &mut Context<Self>) {
        let at = self.all.iter().position(|(subject, _)| subject.id == row);
        let Some((subject, from)) = at.map(|n| self.all.remove(n)) else {
            return;
        };
        let mut way = Opening::rise().opened();
        way.turn(false, reduce);
        self.opens = Some(Opens {
            subject,
            from,
            to,
            way,
        });
        cx.notify();
    }

    /// What it is known by: its pictures, what came of it, and how it stands.
    fn cover(&self, subject: &Subject, at: Rect, scale: Scale) -> Resting {
        let (inside, said) = self.reads.inside(subject);
        let read = self.reads.get(subject.id);
        let came = read.and_then(|read| read.words.clone());
        // What they opened themselves says more than what was found.
        let holds = || {
            let own = subject.holds.iter();
            let found = subject.names.iter().map(|(_, name)| name);
            let names = own.chain(found).take(NAMES).map(|name| name.as_ref());
            names.collect::<Vec<_>>().join("\n").into()
        };
        let mut sign = None;
        let (pictures, words) = match inside {
            Inside::Pictures(all) => (all, came.unwrap_or_else(holds)),
            Inside::Words(words) if words != subject.name => (Vec::new(), words),
            Inside::Table(table) => {
                let columns = table.columns.iter().map(|column| column.name.as_str());
                (Vec::new(), columns.collect::<Vec<_>>().join(", ").into())
            }
            Inside::Mark(mark) => {
                sign = mark;
                (Vec::new(), holds())
            }
            _ => (Vec::new(), holds()),
        };
        // It is not told twice.
        let marks = match sign {
            Some(_) => Vec::new(),
            None => subject.marks.clone(),
        };
        // Its name is above that already.
        let words = Some(words).filter(|words| *words != subject.name);
        let size = size(px(at.size.x), px(at.size.y));
        Resting::new(
            ("aged", subject.id as u64),
            size,
            scale,
            subject.name.clone(),
        )
        .pictures(pictures)
        .words(words.unwrap_or_default())
        .said(said, subject.when.clone())
        .marks(marks)
        .sign(sign)
    }
}

impl Render for AgedLayer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (camera, view) = *self.frame.read(cx);
        let root = div().id("aged").absolute().inset_0();
        let seen = Rect::new(0., 0., view.size.x, view.size.y);
        let near = seen.expand(Point::new(NEAR, NEAR));
        let place = |world: Rect| {
            let at = camera.project(world, view);
            at.translated(Point::default() - view.origin)
        };
        let scale = Scale(camera.zoom() * LETTERS);
        let side = (COVER.high * SEEN * window.scale_factor()) as u32;
        let shown = self.all.iter().map(|(subject, at)| (subject, place(*at)));
        let shown = shown.filter(|(_, at)| at.overlaps(near));
        let shown: Vec<_> = shown.map(|(s, at)| (s.clone(), at)).collect();
        for (subject, _) in &shown {
            let shell = self.shell.clone();
            Reads::read(
                self,
                |this| &mut this.reads,
                &shell,
                subject.clone(),
                side,
                cx,
            );
        }
        let on = |at: Rect| div().absolute().left(px(at.origin.x)).top(px(at.origin.y));
        let covers = shown.iter().filter(|(_, at)| at.overlaps(seen));
        let covers = covers.map(|(subject, at)| {
            let (shell, row) = (self.shell.clone(), subject.id);
            let cover = self.cover(subject, *at, scale);
            let cover = cover.on_press(move |_, cx: &mut App| {
                let _ = shell.update(cx, |shell, cx| shell.open_aged(row, cx));
            });
            on(*at).child(cover)
        });
        let covers: Vec<_> = covers.collect();

        if let Some(opens) = &mut self.opens
            && opens.way.step(cx.background_executor().now())
        {
            window.request_animation_frame();
        }
        self.opens.take_if(|opens| !opens.way.moving());
        let opens = self.opens.as_ref().map(|opens| {
            let part = opens.way.part();
            let from = place(opens.from);
            let cover = self.cover(&opens.subject, from, scale);
            let words = ((part - WORDS) / (1. - WORDS)).clamp(0., 1.);
            let inside = self.reads.inside(&opens.subject).0;
            let lead = match (inside, opens.to) {
                (Inside::Pictures(all), Some(to)) => all.into_iter().next().zip(Some(to)),
                _ => None,
            };
            let lead = lead.map(|(picture, to)| {
                let first = Rect {
                    size: Point::new(from.size.y * SEEN, from.size.y),
                    ..from
                };
                let at = super::whole::between(first, place(to), 1. - part);
                let picture = img(picture)
                    .size_full()
                    .object_fit(gpui::ObjectFit::Cover)
                    .rounded(radius::card());
                on(at)
                    .w(px(at.size.x))
                    .h(px(at.size.y))
                    .opacity((part * 4.).min(1.))
                    .child(picture)
            });
            let cover = on(from).opacity(words).child(cover);
            div().absolute().inset_0().child(cover).children(lead)
        });
        root.children(covers).children(opens)
    }
}

impl Shell {
    /// Somebody comes to this canvas: what nobody was at for a while rests.
    pub(super) fn let_rest(&mut self, cx: &mut Context<Self>) {
        self.let_rest_at(jiff::Timestamp::now().as_millisecond(), cx);
    }

    fn let_rest_at(&mut self, now: i64, cx: &mut Context<Self>) {
        let rows = self.left_alone(now, cx);
        if rows.is_empty() && self.rows.aged.rows.is_empty() {
            return;
        }
        self.rows.aged.rows = rows;
        self.settle_rows(cx);
    }

    fn left_alone(&self, now: i64, cx: &App) -> HashMap<Id, usize> {
        let canvas = &self.store.state.canvas;
        // A day is done with the day.
        if self.store.link.private || self.day_here().is_some() {
            return HashMap::new();
        }
        let order = self.rows_now(cx);
        let mut rows: Vec<(i64, &Row)> = order
            .iter()
            .filter(|row| row.put.is_none())
            .map(|row| {
                let cards = self.cards_in(row);
                let made = cards.iter().map(|card| search::made(card.id));
                let used = cards.iter().filter_map(|card| canvas.used.get(&card.group));
                (made.chain(used.copied()).max().unwrap_or(i64::MAX), row)
            })
            .collect();
        if rows.len() <= FEW {
            return HashMap::new();
        }
        rows.sort_by_key(|(at, _)| std::cmp::Reverse(*at));
        let before = now - WEEK;
        // Where they were last, and what they come for now.
        let seen = canvas.workspace.camera.at;
        let seen = seen.and_then(|at| self.card_row_of(at.card));
        let wanted = self.coming.wanted().map(|row| self.row_it_joins(row));
        let held = self.weights(cx);
        let by_hand = self
            .cards()
            .iter()
            .filter(|c| self.put_by_hand(c).is_some());
        let by_hand: HashSet<Id> = by_hand.map(|c| self.row_it_joins(c.group)).collect();
        let rests = rows.into_iter().skip(LAST).filter(|(at, row)| {
            *at < before
                && ![seen, wanted].contains(&Some(row.id))
                && !by_hand.contains(&row.id)
                && !self.is_at_work(row)
        });
        let rests = rests.filter_map(|(_, row)| Some((row.id, *held.get(&row.id)?)));
        rests.collect()
    }

    /// The row a card stands in.
    pub(super) fn card_row_of(&self, id: CardId) -> Option<Id> {
        let card = self.card(id).or_else(|| self.run_cards().get(&id))?;
        Some(self.row_it_joins(card.group))
    }

    fn is_at_work(&self, row: &Row) -> bool {
        self.cards_in(row).iter().any(|card| match card.kind {
            CardKind::AgentSession(run) | CardKind::Answer(run) => {
                let job = self.job_of(run);
                job.is_some_and(|job| matches!(job.at, At::Asks | At::Working))
            }
            CardKind::WorkflowBoard(_) => true,
            _ => false,
        })
    }

    /// How much the workspace has in each row.
    fn weights(&self, cx: &App) -> HashMap<Id, usize> {
        let mut rows = HashMap::new();
        let all = self.cards().iter().map(|card| &**card);
        for card in all.chain(self.run_cards().values()) {
            let row = self.row_it_joins(self.row_of_card(card, cx));
            *rows.entry(row).or_default() += 1;
        }
        rows
    }

    /// What rests shows its cover. Something new in it, and it is open.
    pub(super) fn cover_aged(&mut self, order: &mut [Row], cx: &App) {
        if self.rows.aged.rows.is_empty() {
            self.rows.aged.cards.clear();
            return;
        }
        let held = self.weights(cx);
        let aged = &mut self.rows.aged;
        aged.rows.retain(|row, had| {
            let now = held.get(row).copied().unwrap_or_default();
            let rests = (1..=*had).contains(&now);
            *had = now;
            rests
        });
        for row in order.iter_mut() {
            row.cover = aged.rows.contains_key(&row.id).then_some(COVER);
        }
        let cards = self.cards().iter().map(|card| &**card);
        let cards = cards.chain(self.run_cards().values());
        let rests = |card: &&crate::model::Card| {
            let row = self.row_it_joins(self.row_of_card(card, cx));
            self.put_by_hand(card).is_none() && self.rows.aged.rows.contains_key(&row)
        };
        self.rows.aged.cards = cards.filter(rests).map(|card| card.id).collect();
    }

    /// The covers, once it is known where they stand.
    pub(super) fn show_aged(&mut self, cx: &mut Context<Self>) {
        let rows = self.rows.order.iter().filter(|row| row.cover.is_some());
        let covers = rows.filter_map(|row| {
            let at = self.rows.laid.row(row.id)?.rect;
            Some((self.cover_of(row, cx)?, at))
        });
        let covers: Vec<_> = covers.collect();
        self.aged.update(cx, |layer, cx| layer.show(covers, cx));
    }

    /// Opens the row this card rests in. Whoever goes to it finds it there.
    pub(super) fn wake(&mut self, card: CardId, cx: &mut Context<Self>) {
        if self.rows.aged.holds(card)
            && let Some(row) = self.card_row_of(card)
        {
            self.wake_row(row, cx);
        }
    }

    pub(super) fn wake_row(&mut self, row: Id, cx: &mut Context<Self>) -> Option<Rect> {
        self.rows.aged.rows.remove(&row)?;
        let order = self.rows.order.iter().find(|r| r.id == row)?;
        let cards = self.cards_in(order);
        let card = cards.first()?.id;
        let first = canvas_id(card);
        let shows = self.cover_lead(order);
        self.rows.opens = Some(row);
        self.settle_rows(cx);
        let things = &self.rows.laid.things;
        let to = shows.and_then(|id| things.get(&id)).copied();
        let first = to.or_else(|| things.get(&first).copied());
        let reduce = self.reduce();
        self.aged
            .update(cx, |layer, cx| layer.open(row, to, reduce, cx));
        self.enqueue(Ask::Used(card));
        self.near_searches_anew(cx);
        first
    }

    pub(super) fn open_aged(&mut self, row: Id, cx: &mut Context<Self>) {
        self.canvas.update(cx, |canvas, _| canvas.touch());
        if let Some(at) = self.wake_row(row, cx) {
            self.see_all_of(at, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Intent;
    use crate::shell::bench::{run, Bench};
    use crate::shell::rows::tests::draw;
    use crate::shell::CanvasIntent;
    use zephium_canvas::model::rows::{APART, UNDER};

    /// Eight notes, one under the other, in a workspace with a name.
    fn notes(b: &mut Bench) -> anyhow::Result<Vec<Id>> {
        b.update(|s, _, cx| {
            s.set_travel(std::time::Duration::ZERO, cx);
            let make = Ask::Edit(Intent::CreateWorkspace("Move".into()));
            s.then(make, Shell::switched);
        })?;
        b.settle(
            |_| true,
            |s| s.store.state.canvas.workspace.name == "Move" && s.cards().is_empty(),
        )?;
        for n in 0..8 {
            b.update(|s, _, _| s.new_note(format!("Note {n}")))?;
            b.settle(
                |_| true,
                |s| s.cards().len() == n + 1 && s.waiting_edits.borrow().is_empty(),
            )?;
        }
        b.update(|s, w, cx| s.go_back(w, cx))?;
        draw(b)?;
        Ok(b.read(|s| s.rows.order.iter().map(|row| row.id).collect()))
    }

    fn resting(s: &Shell) -> Vec<Id> {
        let rows = s.rows.order.iter().filter(|row| row.cover.is_some());
        rows.map(|row| row.id).collect()
    }

    fn comes_back(b: &mut Bench, days: i64) -> anyhow::Result<()> {
        b.update(|s, _, cx| {
            let now = jiff::Timestamp::now().as_millisecond() + days * 86_400_000;
            s.let_rest_at(now, cx);
        })?;
        draw(b)
    }

    #[test]
    fn what_nobody_was_at_for_a_week_rests_and_opens_in_its_place() -> anyhow::Result<()> {
        run(|b| {
            let rows = notes(b)?;
            assert_eq!(rows.len(), 8);
            comes_back(b, 6)?;
            assert!(b.read(resting).is_empty());
            // One lies where they put it.
            b.update(|s, _, cx| {
                let row = s.rows.order.iter().find(|row| row.id == rows[1]).unwrap();
                let card = CardId::from(row.things[0].id);
                let at = Rect::new(4000., 90., 280., 200.);
                s.canvas.update(cx, |_, cx| {
                    cx.emit(CanvasIntent::Place(vec![(canvas_id(card), at)]));
                });
            })?;
            b.settle(|_| true, |s| s.waiting_edits.borrow().is_empty())?;
            comes_back(b, 9)?;
            let rest = b.read(resting);
            assert!(rest.len() >= 3, "{rest:?}");
            assert!(!rest.contains(&rows[1]));
            // The last ones stay open.
            assert!(rows[5..].iter().all(|row| !rest.contains(row)));
            let stands = |s: &Shell, row: Id| s.rows.laid.row(row).unwrap().rect;
            let before = b.read(|s| rest.iter().map(|row| stands(s, *row)).collect::<Vec<_>>());
            assert!(before.iter().all(|at| at.size.y == COVER.high));
            // One press, and nothing over it moves.
            b.update(|s, _, cx| s.open_aged(rest[1], cx))?;
            draw(b)?;
            b.update(|s, _, _| {
                assert_eq!(stands(s, rest[0]), before[0]);
                // It has the room of an open one, and the view goes with it.
                let by = stands(s, rest[1]).origin - before[1].origin;
                assert_eq!(by, Point::new(0., APART - UNDER));
                let still = resting(s);
                assert!(still.contains(&rest[0]) && !still.contains(&rest[1]));
            })
        })
    }

    #[test]
    fn a_resting_row_opens_when_something_new_comes_into_it() -> anyhow::Result<()> {
        run(|b| {
            notes(b)?;
            comes_back(b, 9)?;
            let row = b.read(resting)[0];
            let held = b.read(|s| s.rows.aged.rows[&row]);
            b.update(|s, _, cx| {
                s.rows.aged.rows.insert(row, held - 1);
                s.settle_rows(cx);
                assert!(!resting(s).contains(&row));
            })
        })
    }

    #[test]
    fn a_day_keeps_everything_open() -> anyhow::Result<()> {
        run(|b| {
            b.update(|s, _, _| {
                for n in 0..8 {
                    s.new_note(format!("Note {n}"));
                }
            })?;
            b.settle(
                |_| true,
                |s| s.cards().len() == 8 && s.waiting_edits.borrow().is_empty(),
            )?;
            assert!(b.read(|s| s.day_here().is_some()));
            comes_back(b, 30)?;
            assert!(b.read(resting).is_empty());
            Ok(())
        })
    }
}
