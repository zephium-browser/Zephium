//! One stationary row above the open work. Its pages and its pictures
//! remain owned by the workspace and the two bounded image caches.
use super::{
    draw::{placed, Sight},
    *,
};
use crate::model::{CanvasBounds as _, CardKind, ResourceId};
use crate::shell::{canvas_id, Board, Shell};
use gpui::{
    div, AnyElement, InteractiveElement, IntoElement, MouseButton, ParentElement, Role,
    StatefulInteractiveElement, Styled, Window,
};
use std::{cell::RefCell, rc::Weak};
use zephium_host::contract::CanvasRun;
use zephium_ui::parts::found::{Past, Shelf, Still};
use zephium_ui::tokens::{line, space};

pub(super) const STEP: f32 = 340.;
pub(in crate::shell) const REACH: f32 = 126.;
const WIDTH: f32 = 312.;
const HIGH: f32 = 84.;

#[derive(Default)]
pub(in crate::shell) struct Spine {
    pub(in crate::shell) board: Weak<RefCell<Board>>,
    pub(in crate::shell) rows: Vec<Chapter>,
    pub(in crate::shell) active: Option<CardId>,
    pub(in crate::shell) positions: HashMap<CardId, Rect>,
    pub(in crate::shell) paper: Option<Point>,
    pub(in crate::shell) folded: bool,
    pub(in crate::shell) runs: Option<Arc<zephium_host::contract::RunsView>>,
    pub(super) cursor: Option<CardId>,
    pub(in crate::shell) hidden: HashSet<CardId>,
}
pub(in crate::shell) struct Chapter {
    pub(in crate::shell) run: CanvasRun,
    agent: Option<ResourceId>,
    pub(in crate::shell) sign: zephium_ui::sign::Sign,
    pub(in crate::shell) name: SharedString,
    detail: SharedString,
    gap: SharedString,
}

impl Spine {
    fn index(&self, id: CardId) -> Option<usize> {
        self.rows.iter().position(|row| {
            row.run.root == id || row.run.requests.contains(&id) || row.run.pages.contains(&id)
        })
    }
    pub(in crate::shell) fn run(&self, id: CardId) -> Option<&CanvasRun> {
        Some(&self.rows[self.index(id)?].run)
    }
    pub(in crate::shell) fn origin(&self, id: CardId) -> Option<Point> {
        Some(Self::desk(self.index(id)?))
    }
    fn desk(index: usize) -> Point {
        Point::new(index as f32 * STEP, 0.)
    }
    pub(in crate::shell) fn active_card(&self) -> Option<Rect> {
        let origin = self.origin(self.active?)?;
        Some(Rect::new(origin.x, -REACH, WIDTH, HIGH))
    }
    pub(in crate::shell) fn next(&self) -> Point {
        Self::desk(self.rows.len())
    }
    pub(in crate::shell) fn bounds(&self) -> Option<Rect> {
        (!self.rows.is_empty()).then(|| Rect::new(0., -REACH, self.rows.len() as f32 * STEP, HIGH))
    }
}

pub(in crate::shell) struct Visit(pub CardId);
impl EventEmitter<Visit> for SearchLayer {}

impl Chapter {
    pub(in crate::shell) fn is_agent(&self) -> bool {
        self.agent.is_some()
    }

    pub(in crate::shell) fn target(&self, active: Option<CardId>) -> CardId {
        let run = &self.run;
        active
            .filter(|_| self.agent.is_none())
            .and_then(|id| run.requests.iter().position(|r| *r == id))
            .map(|n| run.requests[(n + 1) % run.requests.len()])
            .or_else(|| run.requests.last().copied())
            .unwrap_or(run.root)
    }
}

impl SearchLayer {
    pub(super) fn focus_timeline(&mut self, step: isize, cx: &mut Context<Self>) {
        let Some(last) = self.spine.rows.len().checked_sub(1) else {
            return;
        };
        let index = self
            .spine
            .cursor
            .or(self.spine.active)
            .and_then(|id| self.spine.index(id))
            .unwrap_or(last)
            .saturating_add_signed(step)
            .min(last);
        self.spine.cursor = Some(self.spine.rows[index].run.root);
        self.cursor = None;
        cx.emit(Reveal(Rect::new(index as f32 * STEP, -REACH, WIDTH, HIGH)));
        cx.notify();
    }

    pub(super) fn visit_focused(&mut self, cx: &mut Context<Self>) {
        if let Some(i) = self.spine.cursor.take().and_then(|id| self.spine.index(id)) {
            cx.emit(Visit(self.spine.rows[i].target(self.spine.active)));
        }
    }

    pub(super) fn timeline(&self, sight: &Sight, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut out = Vec::new();
        let s = sight.scale;
        let Some(board) = self.spine.board.upgrade() else {
            return out;
        };
        let board = board.borrow();
        let start = (sight.seen.origin.x / STEP).floor() as usize;
        let end = (sight.seen.end().x / STEP).ceil() as usize;
        for i in start..end.min(self.spine.rows.len()) {
            let row = &self.spine.rows[i];
            let at = Rect::new(i as f32 * STEP, -REACH, WIDTH, HIGH);
            if !sight
                .seen
                .overlaps(Rect::new(at.origin.x, -REACH, STEP, REACH))
            {
                continue;
            }
            let run = &row.run;
            let active = self.spine.active;
            let current =
                active.is_some_and(|id| run.requests.contains(&id) || run.pages.contains(&id));
            let id = row.target(active);
            let image = |image| Still::Ready {
                image,
                ground: None,
                seen: 1.,
            };
            let cover = current.then(|| self.cover()).flatten().or_else(|| {
                self.trail
                    .iter()
                    .rev()
                    .find(|f| f.card.is_some_and(|c| run.requests.contains(&c)))
                    .and_then(|f| self.reads.face(f.face?))
                    .cloned()
            });
            let mut photos = run
                .pages
                .iter()
                .rev()
                .filter_map(|id| board.media.preview(*id));
            let picture = cover.or_else(|| photos.next()).map_or(Still::None, image);
            let live = row
                .agent
                .and_then(|id| self.spine.runs.as_ref()?.entries.get(&id))
                .filter(|r| r.live);
            let face = Past {
                sign: row.sign,
                name: row.name.clone(),
                detail: live.map_or_else(
                    || row.detail.clone(),
                    |r| crate::shell::connect::agent::doing(r),
                ),
                picture,
                pages: photos.take(1).map(image).collect(),
                gap: row.gap.clone(),
                scale: s,
                shelf: Shelf {
                    marked: current,
                    focused: self.spine.cursor == Some(run.root),
                    ..Default::default()
                },
            };
            let at = sight.at(at);
            // Run a continuous rail below the cards. The current stop
            // points down to the work, even when there is only one run.
            let ink = if current {
                sight.look.link
            } else {
                sight.look.ink.secondary
            };
            let y = gpui::px(at.end().y) + s.of(space::s16());
            let x = gpui::px(at.origin.x) + s.of(space::s8()) + s.at(26.);
            let dot = s.of(if current { space::s12() } else { space::s6() });
            out.push(
                div()
                    .absolute()
                    .left(gpui::px(at.origin.x))
                    .top(y)
                    .w(s.at(if i + 1 == self.spine.rows.len() {
                        WIDTH
                    } else {
                        STEP
                    }))
                    .h(line::edge())
                    .bg(sight.look.ink.tertiary)
                    .into_any_element(),
            );
            out.push(
                div()
                    .absolute()
                    .left(x - dot / 2.)
                    .top(y - dot / 2.)
                    .size(dot)
                    .rounded_full()
                    .bg(ink)
                    .into_any_element(),
            );
            if current {
                out.push(
                    div()
                        .absolute()
                        .left(x)
                        .top(gpui::px(at.end().y))
                        .w(line::edge())
                        .h(s.at(REACH - HIGH))
                        .bg(ink)
                        .into_any_element(),
                );
            }
            out.push(
                placed(div(), at)
                    .id(("canvas-run", canvas_id(id) as u64))
                    .role(Role::Button)
                    .aria_label(format!("{}, {}", row.gap, row.name))
                    .cursor_pointer()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.spine.cursor = None;
                        cx.emit(Visit(id))
                    }))
                    .child(face)
                    .into_any_element(),
            );
        }
        out
    }
}

impl Shell {
    pub(in crate::shell) fn refresh_runs(&self, cx: &mut Context<Self>) {
        let canvas = &self.store.state.canvas;
        let cards: HashMap<_, _> = canvas
            .cards
            .iter()
            .map(AsRef::as_ref)
            .chain(canvas.run_cards.values())
            .map(|c| (c.id, c))
            .collect();
        let zone = jiff::tz::TimeZone::system();
        let today = jiff::Timestamp::now().to_zoned(zone.clone()).date();
        let rows = canvas
            .timeline(&self.store.state.runs)
            .into_iter()
            .enumerate()
            .filter_map(|(index, run)| {
                let card = cards.get(run.requests.last().unwrap_or(&run.root))?;
                let order = index + 1;
                let gap = i64::try_from(run.started_ms)
                    .ok()
                    .and_then(|ms| jiff::Timestamp::from_millisecond(ms).ok())
                    .map(|t| t.to_zoned(zone.clone()))
                    .map_or_else(
                        || format!("{order:02}"),
                        |local| {
                            let stamp = if local.date() == today {
                                "%H:%M"
                            } else {
                                "%d %b  %H:%M"
                            };
                            format!("{order:02}   ·   {}", local.strftime(stamp))
                        },
                    );
                let agent = match card.kind {
                    CardKind::AgentSession(id) => Some(id),
                    _ => None,
                };
                let subject = canvas.searches.get(&card.id);
                let name = if agent.is_some() {
                    &cards.get(&run.root)?.title
                } else {
                    subject
                        .map(|s| s.request().query.as_str())
                        .unwrap_or(&card.title)
                };
                let name = if name.trim().is_empty() {
                    self.board
                        .borrow()
                        .faces
                        .get(&card.id)
                        .map(|f| f.title.clone())
                        .unwrap_or_else(|| "Page".into())
                } else {
                    name.split_whitespace()
                        .take(8)
                        .collect::<Vec<_>>()
                        .join(" ")
                        .into()
                };
                let count = |n, word| format!("{n} {word}{}", if n == 1 { "" } else { "s" });
                let detail = if let Some(subject) = subject {
                    count(subject.hits().len(), "result")
                } else if let Some(id) = agent {
                    if let Some(row) = self.store.state.runs.entries.get(&id)
                        && !row.live
                        && !row.status.is_empty()
                        && !self.store.state.attention.outcomes.contains_key(&id)
                    {
                        row.status.chars().take(100).collect()
                    } else {
                        let turns = count(run.requests.len(), "turn");
                        if run.pages.is_empty() {
                            turns
                        } else {
                            format!("{turns} · {}", count(run.pages.len(), "page"))
                        }
                    }
                } else {
                    self.board
                        .borrow()
                        .faces
                        .get(&card.id)
                        .and_then(|face| face.site.clone())
                        .unwrap_or_else(|| count(run.pages.len(), "page"))
                };
                Some(Chapter {
                    agent,
                    sign: match card.kind {
                        CardKind::AgentSession(_) => zephium_ui::sign::Sign::Agent,
                        CardKind::Page(_) => zephium_ui::sign::Sign::Page,
                        _ => zephium_ui::sign::Sign::Search,
                    },
                    run,
                    name,
                    detail: detail.into(),
                    gap: gap.into(),
                })
            })
            .collect();
        self.search.update(cx, |layer, cx| {
            layer.spine.runs = Some(self.store.state.runs.clone());
            layer.spine.rows = rows;
            layer.spine.cursor = layer
                .spine
                .cursor
                .filter(|id| layer.spine.index(*id).is_some());
            cx.notify();
        });
    }

    pub(in crate::shell) fn focus_run(&self, active: Option<CardId>, cx: &mut Context<Self>) {
        let spine = &self.search.read(cx).spine;
        let index = active.and_then(|id| spine.index(id));
        let hidden: HashSet<_> = spine
            .rows
            .iter()
            .enumerate()
            .filter(|(i, _)| Some(*i) != index)
            .flat_map(|(_, row)| row.run.pages.iter().copied())
            .filter(|id| self.place.card() != Some(*id))
            .collect();
        let (paper, positions) = index
            .and_then(|i| {
                let row = &spine.rows[i];
                row.agent?;
                Some(Shell::arrange_thread(
                    self.cards(),
                    &row.run,
                    Spine::desk(i),
                    &hidden,
                ))
            })
            .unzip();
        let positions = positions.unwrap_or_default();
        if spine.hidden == hidden
            && spine.active == active
            && spine.positions == positions
            && spine.paper == paper
        {
            return;
        }
        let mut restored: Vec<_> = spine
            .hidden
            .difference(&hidden)
            .filter(|id| !positions.contains_key(id))
            .filter_map(|id| Some((canvas_id(*id), self.card(*id)?.bounds.rect())))
            .collect();
        restored.extend(
            spine
                .positions
                .keys()
                .filter(|id| !hidden.contains(id) && !positions.contains_key(id))
                .filter_map(|id| Some((canvas_id(*id), self.card(*id)?.bounds.rect()))),
        );
        restored.extend(
            positions
                .iter()
                .filter(|(id, rect)| spine.positions.get(id) != Some(rect))
                .map(|(id, rect)| (canvas_id(*id), *rect)),
        );
        let previous = self
            .board
            .borrow_mut()
            .in_use
            .take_if(|id| hidden.contains(id));
        if let Some(id) = previous {
            let mut pages = self.pages.borrow_mut();
            pages.cancel_focus(id);
            pages.capture(id);
        }
        let removed: Vec<_> = hidden
            .difference(&spine.hidden)
            .copied()
            .map(canvas_id)
            .collect();
        self.search.update(cx, |layer, cx| {
            layer.spine.active = active;
            if active.is_some() {
                layer.spine.folded = false;
            }
            layer.spine.positions = positions;
            layer.spine.paper = paper;
            layer.spine.hidden = hidden;
            cx.notify();
        });
        if !restored.is_empty() || !removed.is_empty() {
            self.update_shapes(&restored, &removed, cx);
        } else if paper.is_some() {
            self.move_answer(&[], &[], cx);
        }
    }

    pub(in crate::shell) fn fold_agent(&mut self, cx: &mut Context<Self>) -> bool {
        let spine = &self.search.read(cx).spine;
        let Some(card) = spine
            .active_card()
            .filter(|_| spine.paper.is_some() && self.shows_answer(cx))
        else {
            return false;
        };
        self.connected.agent.preview = None;
        self.canvas.update(cx, |c, _| c.touch());
        self.search.update(cx, |l, _| l.spine.folded = true);
        self.focus_run(None, cx);
        self.look_at(card, cx);
        true
    }

    pub(in crate::shell) fn visit_run(
        &mut self,
        id: CardId,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.answer_in_field()
            && self.search.read(cx).spine.active == Some(id)
            && let Some(serial) = self.connected.agent.preview
        {
            return self.open_reply(serial, false, w, cx);
        }
        let Some(card) = self.store.state.canvas.row(id) else {
            return;
        };
        self.connected.agent.preview = None;
        match card.kind {
            CardKind::Search(_) => {
                self.show_panel(None, cx);
                self.go_back(w, cx);
                self.go_to(id, cx);
            }
            CardKind::AgentSession(run) => {
                if self.connected.agent.start.is_some() || self.connected.workflow.busy() {
                    return self.notice("Finish the current run first", cx);
                }
                if self.place == crate::shell::Place::Canvas
                    && self.places.open.is_none()
                    && self.search.read(cx).spine.active == Some(id)
                    && self.fold_agent(cx)
                {
                    self.focus_canvas(w, cx);
                    return;
                }
                self.show_panel(None, cx);
                self.go_back(w, cx);
                self.fold_map(cx);
                self.focus_run(Some(id), cx);
                self.lead_view(cx);
                self.select_agent(run, w, cx);
                self.face_answer(cx);
            }
            CardKind::Page(_) => {
                self.fold_map(cx);
                self.focus_run(Some(id), cx);
                self.go_to(id, cx);
            }
            _ => {}
        }
        cx.notify();
    }
}
