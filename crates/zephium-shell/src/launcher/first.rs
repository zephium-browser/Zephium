//! What is there before anything is typed: a question that waits, or the
//! places where the person was, the apps of this hour, and what is next.

use gpui::prelude::FluentBuilder as _;
use gpui::{div, AnyElement, Context, IntoElement, ParentElement, Pixels, SharedString, Styled};
use zephium_find::{Found, What};
use zephium_ui::parts::launcher::{Apps, Do, Place, Row, Says};
use zephium_ui::parts::{ButtonKind, Lead};
use zephium_ui::sign::Sign;
use zephium_ui::tokens::{size, space, ActiveLook as _};

use super::draw::Page;
use super::{commands, At, Deed, Launcher};
use crate::shell::creature::State;

/// Places that are seen at once.
pub(super) const PLACES: usize = Place::MANY;
/// The most that is next, one below the other.
const NEXT: usize = 2;

/// Something that waits, was just begun or comes, on one row.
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

    /// What is next, in the order somebody would want it. What an agent does
    /// or did isn't among it: only its question waits for the person.
    pub(super) fn see_next(&mut self, cx: &mut Context<Self>) {
        self.works = self.around.works(cx);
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
        question.answers.iter().rev().cloned().collect()
    }

    fn question(&mut self, cx: &mut Context<Self>) -> Says {
        let Some(question) = self.waits.get(self.wait).cloned() else {
            return Says::default();
        };
        let see = question.key.clone();
        let see = move |this: &mut Self, window: &mut gpui::Window, cx: &mut Context<Self>| {
            this.deed(Deed::See(see.clone()), window, cx);
        };
        const IDS: [&str; 4] = ["answer-0", "answer-1", "answer-2", "answer-3"];
        // None is filled until the keys are on it: Return says nothing by
        // itself.
        let kind = |i: usize, own: ButtonKind| match own {
            ButtonKind::Danger if self.at == At::Answer(i) => ButtonKind::Danger,
            _ if self.at == At::Answer(i) => ButtonKind::Main,
            ButtonKind::Bare => ButtonKind::Bare,
            _ => ButtonKind::Soft,
        };
        let answers = self.answers().into_iter().zip(IDS).enumerate();
        let mut does: Vec<_> = answers
            .map(|(i, ((words, own), id))| Do {
                kind: kind(i, own),
                ..self.deed_for(id, words, "", cx, move |this, window, cx| {
                    this.give_answer(i, window, cx);
                })
            })
            .collect();
        if does.is_empty() {
            does.push(Do {
                kind: kind(0, ButtonKind::Soft),
                ..self.deed_for("answer-see", "See it", "", cx, see.clone())
            });
        }
        let agent = matches!(
            question.lead,
            Lead::Run(_) | Lead::By(..) | Lead::Sign(Sign::Agent)
        );
        let look = cx.look();
        Says {
            lead: Some(match question.lead {
                _ if agent => self.who(State::Asks),
                lead => lead.draw(look.ink.secondary, &look),
            }),
            title: question.asks,
            lines: vec![question.means, question.about],
            does,
            press: Some(self.press(cx, see)),
            ..Says::default()
        }
    }

    /// One that is next, as a row.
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
                        true => row.end(Some(match detail.is_empty() {
                            true => "Today".into_any_element(),
                            false => detail.into_any_element(),
                        })),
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
        Some(Place {
            id: ("launcher-place", i).into(),
            face: self.page_face(&found, cx),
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

    /// What is said while there is nothing to go back to.
    fn begins_with(&self, cx: &Context<Self>) -> Option<Says> {
        if self.is_first_day() {
            let mut does = vec![
                self.deed_for(
                    "begin-import",
                    "Import from another browser",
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
            return Some(Says {
                lead: Some(self.who(State::Rests)),
                title: "This fills up as you use it".into(),
                lines: vec![
                    "Your pages, your notes and what comes next. Until then: type an app or a question."
                        .into(),
                ],
                does,
                ..Says::default()
            });
        }
        self.around.private().then(|| Says {
            lead: Some(self.sign_lead(Sign::Lock, cx)),
            title: "Nothing is kept here".into(),
            lines: vec!["What you open stays out of your history.".into()],
            ..Says::default()
        })
    }

    /// Two ways to begin on the first day.
    pub(super) fn begin(&mut self, i: usize, window: &mut gpui::Window, cx: &mut Context<Self>) {
        match i {
            0 => self.deed(Deed::Settings(commands::Group::General), window, cx),
            _ => self.begin_note("", window, cx),
        }
    }

    pub(super) fn rest_page(&mut self, window: &gpui::Window, cx: &mut Context<Self>) -> Page {
        let rows = (0..self.next.len()).filter_map(|i| self.next_row(i, cx));
        let rows: Vec<_> = rows.collect();
        if !self.waits.is_empty() {
            let says = self.question(cx);
            return self.says(says, rows, window);
        }
        let inset = size::launcher_in();
        let mut parts: Vec<(AnyElement, Pixels)> = Vec::with_capacity(3);
        let mut above = inset;
        if let Some(says) = self.begins_with(cx) {
            let high = says.height(window);
            parts.push((says.into_any_element(), high));
            above = gpui::px(0.);
        } else if !self.places.is_empty() {
            let places = (0..self.places.len()).filter_map(|i| self.place(i, cx));
            let places: Vec<_> = places.collect();
            let row = div()
                .flex()
                .flex_none()
                .px(inset)
                .gap(Place::gap())
                .children(places);
            parts.push((row.into_any_element(), Place::height()));
        }
        if !self.likely.is_empty() {
            parts.push((self.apps(cx).into_any_element(), Apps::height()));
        }
        if !rows.is_empty() {
            let high = Row::height() * rows.len() as f32;
            let rows = div().flex().flex_col().flex_none().px(inset).children(rows);
            parts.push((rows.into_any_element(), high));
        }
        if parts.is_empty() {
            // The line alone is all there is to begin with.
            return (div().into_any_element(), gpui::px(0.));
        }
        let gap = space::s12();
        let gaps = gap * (parts.len() - 1) as f32;
        let high = parts
            .iter()
            .map(|part| part.1)
            .fold(gaps, |all, one| all + one);
        let page = div()
            .flex()
            .flex_col()
            .w_full()
            .pt(above)
            .gap(gap)
            .children(parts.into_iter().map(|part| part.0));
        (page.into_any_element(), high + above + inset)
    }
}
