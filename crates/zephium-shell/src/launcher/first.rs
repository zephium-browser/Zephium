//! What is there before anything is typed: a question that waits, or the two
//! places where the person was, the apps of this hour, and what goes on.

use gpui::prelude::FluentBuilder as _;
use gpui::{div, AnyElement, Context, IntoElement, ParentElement, SharedString, Styled};
use zephium_find::{Found, What};
use zephium_ui::parts::launcher::{Apps, Do, Place, Row, Stage};
use zephium_ui::parts::{ButtonKind, Lead};
use zephium_ui::sign::Sign;
use zephium_ui::tokens::{size, space, ActiveLook as _};

use super::{commands, At, Deed, Launcher};
use crate::shell::creature::State;

/// Places that are seen at once.
pub(super) const PLACES: usize = 2;
/// The most that goes on, beside each other.
const NEXT: usize = 2;
/// Answers this long together have no room beside a picture.
const LONG: usize = 36;

/// Something that goes on, waits or comes, on one row.
pub(super) enum Next {
    /// A question that waits behind the first one.
    Waits(usize),
    Thing(Found),
    /// What was copied just now is still being read. Its place is there.
    Coming,
}

impl Launcher {
    /// Nobody was anywhere with it yet.
    pub(super) fn is_first_day(&self) -> bool {
        self.waits.is_empty()
            && self.places.is_empty()
            && !self.around.private()
            && self.around.mind().habits.is_empty()
    }

    /// The two places have their pictures, so nothing stands large.
    pub(super) fn is_at_rest(&self) -> bool {
        self.waits.is_empty() && self.places.len() >= PLACES
    }

    /// What goes on, in the order somebody would want it.
    pub(super) fn see_next(&mut self, cx: &mut Context<Self>) {
        self.works = self.around.works(cx);
        self.works.sort_by_key(|work| work.going);
        let mut next = Vec::with_capacity(NEXT);
        let waiting = !self.waits.is_empty();
        next.extend(
            (0..self.waits.len())
                .filter(|i| *i != self.wait)
                .map(Next::Waits),
        );
        let others = next.len();
        match self.copied.just {
            Some(None) => next.push(Next::Coming),
            Some(Some(id)) => next.extend(self.piece_row(id).map(Next::Thing)),
            None => {}
        }
        next.extend(self.note_to_go_on(cx).map(Next::Thing));
        next.extend(self.works.iter().map(|work| {
            let thing = zephium_find::Thing::new(What::Run(work.run), work.title.to_string(), 0.);
            Next::Thing(Found::from(&thing.detail(work.line.to_string())))
        }));
        let mut due = self.due.clone();
        due.sort_by_key(|task| task.detail.is_empty());
        next.extend(due.into_iter().map(Next::Thing));
        next.truncate(others + if waiting { 3 } else { NEXT });
        self.next = next;
    }

    pub(super) fn next_thing(&self, i: usize) -> Option<&Found> {
        match self.next.get(i)? {
            Next::Thing(found) => Some(found),
            _ => None,
        }
    }

    /// Goes on with it.
    pub(super) fn do_next(&mut self, i: usize, window: &mut gpui::Window, cx: &mut Context<Self>) {
        let found = match self.next.get(i) {
            Some(Next::Waits(other)) => {
                // It comes to the front, where its answers are.
                self.wait = *other;
                self.asked = cx.background_executor().now();
                self.see_next(cx);
                self.at = At::Nowhere;
                return cx.notify();
            }
            Some(Next::Thing(found)) => found.clone(),
            _ => return,
        };
        match found.what {
            What::Copied(id) => self.open_copied(Some(id), window, cx),
            What::Task(id) => self.open_tasks_at(id, window, cx),
            _ => self.pick(found, window, cx),
        }
    }

    /// The answers as they lie: the plain next step first.
    pub(super) fn answers(&self) -> Vec<(SharedString, ButtonKind)> {
        let Some(question) = self.waits.get(self.wait) else {
            return Vec::new();
        };
        let mut all = question.answers.clone();
        let next = all.pop();
        all.splice(0..0, next);
        all
    }

    fn question(&mut self, cx: &mut Context<Self>) -> Stage {
        let Some(question) = self.waits.get(self.wait).cloned() else {
            return Stage::default();
        };
        let see = question.key.clone();
        let see = move |this: &mut Self, window: &mut gpui::Window, cx: &mut Context<Self>| {
            this.deed(Deed::See(see.clone()), window, cx);
        };
        const IDS: [&str; 4] = ["answer-0", "answer-1", "answer-2", "answer-3"];
        let answers = self.answers();
        let long = answers.iter().map(|a| a.0.chars().count()).sum::<usize>() > LONG;
        let mut does: Vec<_> = answers
            .into_iter()
            .zip(IDS)
            .enumerate()
            .map(|(i, ((words, kind), id))| {
                let own = self.deed_for(id, words, "", cx, move |this, window, cx| {
                    this.give_answer(i, window, cx);
                });
                // None is filled until the keys are on it: Return says nothing
                // by itself.
                let kind = match kind {
                    _ if self.at != At::Answer(i) => ButtonKind::Soft,
                    ButtonKind::Danger => ButtonKind::Danger,
                    _ => ButtonKind::Main,
                };
                Do { kind, ..own }
            })
            .collect();
        if does.is_empty() {
            let own = self.deed_for("answer-see", "See it", "", cx, see.clone());
            does.push(Do {
                kind: if self.at == At::Answer(0) {
                    ButtonKind::Main
                } else {
                    ButtonKind::Soft
                },
                ..own
            });
        }
        let agent = matches!(
            question.lead,
            Lead::Run(_) | Lead::By(..) | Lead::Sign(Sign::Agent)
        );
        let who = if agent && !long {
            self.who_large(State::Asks)
        } else {
            None
        };
        let look = cx.look();
        Stage {
            lead: Some(match question.lead {
                _ if agent => self.who(State::Asks),
                lead => lead.draw(look.ink.secondary, &look),
            }),
            face: who,
            title: question.asks,
            lines: vec![question.means, question.about],
            does,
            press: Some(self.press(cx, see)),
            ..Stage::default()
        }
    }

    /// One that goes on, as a row.
    fn next_row(&mut self, i: usize, cx: &mut Context<Self>) -> Option<Row> {
        let look = cx.look();
        let press = self.press(cx, move |this, window, cx| this.do_next(i, window, cx));
        let row = match self.next.get(i)? {
            Next::Coming => return None,
            Next::Waits(other) => {
                let question = self.waits.get(*other)?;
                Row::new(("launcher-next", i), question.asks.clone())
                    .about(question.about.clone())
                    .lead(
                        div()
                            .size(size::waits())
                            .rounded_full()
                            .bg(look.status.wait.solid),
                    )
            }
            Next::Thing(found) => {
                let found = found.clone();
                let task = matches!(found.what, What::Task(_));
                let over = matches!(found.what, What::Task(id) if self.is_ticked(id));
                let detail = SharedString::from(found.detail.clone());
                Row::new(("launcher-next", i), found.name.clone())
                    .lead(self.mark(&found, cx))
                    .over(over)
                    .map(|row| match task {
                        // When it is, where every other time stands.
                        true => row.end((!detail.is_empty()).then(|| detail.into_any_element())),
                        false => row.about(detail),
                    })
            }
        };
        Some(
            row.chosen(self.at == At::Next(i))
                .on_press(move |_, w, cx| press(w, cx)),
        )
    }

    fn place(&mut self, i: usize, cx: &mut Context<Self>) -> Option<Place> {
        let found = self.places.get(i)?.clone();
        let over = self.press(cx, move |this, _, cx| this.goes_to(At::Place(i), cx));
        let pick = found.clone();
        let press = self.press(cx, move |this, window, cx| {
            this.pick(pick.clone(), window, cx);
        });
        let site = found.url.as_deref().and_then(crate::media::site);
        Some(Place {
            id: ("launcher-place", i).into(),
            face: self.page_face(&found, cx),
            about: site
                .filter(|site| *site != found.name)
                .unwrap_or_default()
                .into(),
            name: found.name.into(),
            chosen: self.at == At::Place(i),
            over,
            press,
        })
    }

    fn goes_to(&mut self, at: At, cx: &mut Context<Self>) {
        if self.at != at {
            self.at = at;
            self.by_keys = false;
            cx.notify();
        }
    }

    fn apps(&mut self, cx: &mut Context<Self>) -> Apps {
        let likely = self.likely.clone();
        let apps = likely
            .iter()
            .map(|found| (found.name.clone().into(), self.icon(&found.what, cx)))
            .collect();
        let (over, press) = (cx.weak_entity(), cx.weak_entity());
        Apps {
            apps,
            keys: self.held.then(|| super::draw::keys("⌘", "Ctrl ")),
            chosen: match self.at {
                At::Likely(i) => Some(i),
                _ => None,
            },
            over: std::rc::Rc::new(move |i, _, cx| {
                let _ = over.update(cx, |this, cx| this.goes_to(At::Likely(i), cx));
            }),
            press: std::rc::Rc::new(move |i, window, cx| {
                let _ = press.update(cx, |this, cx| {
                    if let Some(found) = this.likely.get(i).cloned() {
                        this.pick(found, window, cx);
                    }
                });
            }),
        }
    }

    /// What stands large where there are no two places to go back to.
    fn begins_with(&mut self, cx: &mut Context<Self>) -> Stage {
        if self.is_first_day() {
            let mut does = vec![
                self.deed_for(
                    "begin-import",
                    "Bring in your browser",
                    "",
                    cx,
                    |this, window, cx| this.begin(0, window, cx),
                ),
                self.deed_for("begin-note", "Write a note", "", cx, |this, window, cx| {
                    this.begin(1, window, cx)
                }),
            ];
            for (i, does) in does.iter_mut().enumerate() {
                if self.at == At::Begin(i) {
                    does.kind = ButtonKind::Main;
                }
            }
            return Stage {
                face: self.who_large(State::Rests),
                title: "This fills up as you use it".into(),
                lines: vec![
                    "Your pages, your notes and what comes next".into(),
                    "Until then: type an app or a question".into(),
                ],
                does,
                ..Stage::default()
            };
        }
        let large = match self.chosen() {
            Some(found) if !matches!(self.at, At::Next(_)) => Some(found.clone()),
            _ => self.places.first().or(self.likely.first()).cloned(),
        };
        let Some(large) = large else {
            return Stage {
                face: self.who_large(State::Rests),
                title: "Nothing is kept here".into(),
                lines: vec!["What you open stays out of your history".into()],
                ..Stage::default()
            };
        };
        self.looks_at(&large.what);
        let mut stage = self.large(&large, cx);
        (stage.does, stage.more) = self.does_for(&large, cx);
        if matches!(self.at, At::Next(_)) {
            // Return means the row the keys are on.
            for does in &mut stage.does {
                does.kind = ButtonKind::Soft;
            }
        }
        stage
    }

    /// Two ways to begin on the first day.
    pub(super) fn begin(&mut self, i: usize, window: &mut gpui::Window, cx: &mut Context<Self>) {
        match i {
            0 => self.deed(Deed::Settings(commands::Group::General), window, cx),
            _ => self.begin_note("", window, cx),
        }
    }

    pub(super) fn rest_page(&mut self, cx: &mut Context<Self>) -> AnyElement {
        if !self.waits.is_empty() {
            let stage = self.question(cx);
            let rows = (0..self.next.len())
                .filter_map(|i| self.next_row(i, cx))
                .collect();
            return self.page(stage, self.below(rows));
        }
        let mut next = Vec::with_capacity(NEXT);
        for i in 0..self.next.len() {
            next.push(self.next_row(i, cx));
        }
        // They begin where the two pictures do.
        let (face, _) = size::launcher_face();
        let edge = size::launcher_edge();
        let gap = size::launcher() - (edge + face) * 2.;
        let next =
            div()
                .flex()
                .flex_none()
                .h(Row::height())
                .children(next.into_iter().enumerate().map(|(i, row)| {
                    div()
                        .w(face + gap)
                        .when(i > 0, |el| el.w(size::launcher() - face - gap))
                        .children(row)
                }));
        if !self.is_at_rest() {
            let alone = self.is_first_day() || self.next.is_empty();
            let stage = self.begins_with(cx);
            let apps = self.apps(cx);
            let below = div()
                .flex()
                .flex_col()
                .flex_1()
                .min_h_0()
                .overflow_hidden()
                .pt(space::s8())
                .gap(space::s12())
                .child(apps)
                .when(!alone, |el| el.child(next))
                .into_any_element();
            return self.page(stage, below);
        }
        let mut places = Vec::with_capacity(PLACES);
        for i in 0..PLACES {
            places.extend(self.place(i, cx));
        }
        div()
            .flex()
            .flex_col()
            .size_full()
            .overflow_hidden()
            .pt(edge)
            .child(div().flex().flex_none().px(edge).gap(gap).children(places))
            .child(div().flex_none().h(space::s24()))
            .child(self.apps(cx))
            .child(div().flex_none().h(space::s12()))
            .child(next)
            .into_any_element()
    }
}
