//! A workspace as it was when they left it on another day: every subject that
//! stood there then, and one press to have all of it back.

use gpui::{div, AnyElement, Context, IntoElement as _, ParentElement as _, SharedString};
use gpui::{Styled as _, Window};
use zephium_canvas::model::Id;
use zephium_core::product::{Canvas, CardKind, Earlier};
use zephium_ui::parts::island::apart;
use zephium_ui::parts::{Button, ButtonKind, Typed as _};
use zephium_ui::sign::Sign;
use zephium_ui::tokens::{space, text, ActiveLook as _};

use super::gather::{past_subject, Subject};
use super::{camera, Shell};
use crate::model::Ask;
use crate::shell::places::words;

/// What is looked at instead of the canvas as it is now.
pub(in crate::shell) struct Past {
    at: i64,
    /// Every time they left it, the earliest first.
    left: Vec<i64>,
    subjects: Vec<Subject>,
    /// Some of it was written, and words are never another day's.
    has_notes: bool,
}

impl Past {
    fn beside(&self, before: bool) -> Option<i64> {
        let mut all = self.left.iter().copied();
        match before {
            true => all.rfind(|at| *at < self.at),
            false => all.find(|at| *at > self.at),
        }
    }
}

impl Shell {
    /// How this workspace was then, or when they left it last.
    pub(in crate::shell) fn look_back(&mut self, at: Option<i64>) {
        let here = self.workspace();
        self.then(Ask::AsItWas(at), move |s, done, _, cx| {
            if s.workspace() != here || s.place != super::Place::Canvas {
                return;
            }
            match done.and_then(|done| done.earlier) {
                Some(was) => s.show_past(*was, cx),
                None => s.notice("Nothing here is from another day yet", cx),
            }
        });
    }

    pub(in crate::shell) fn show_past(&mut self, was: Earlier, cx: &mut Context<Self>) {
        let subjects = self.past_subjects(&was.canvas);
        let mut cards = was.canvas.cards.iter();
        let has_notes = cards.any(|card| matches!(card.kind, CardKind::Note(_)));
        self.past = Some(Past {
            at: was.at,
            left: was.left,
            subjects,
            has_notes,
        });
        if self.whole.read(cx).is_open() {
            return self.follow_covers(cx);
        }
        let all = self.all_of_it();
        let far = all.map(|all| camera::fit(all, self.area(), 0.05, 1.));
        let far = far.unwrap_or_else(|| self.canvas.read(cx).heading());
        self.show_covers(far, self.reduce(), cx);
    }

    fn past_subjects(&self, was: &Canvas) -> Vec<Subject> {
        let mut rows: Vec<(_, Vec<_>)> = Vec::new();
        let place = |id| was.outline.iter().position(|card| *card == id);
        let mut cards: Vec<_> = was.cards.iter().collect();
        cards.sort_by_key(|card| place(card.id));
        for card in cards {
            match rows.iter_mut().find(|(row, _)| *row == card.group) {
                Some((_, all)) => all.push(card),
                None => rows.push((card.group, vec![card])),
            }
        }
        // In the order they stand in, which is the one they came in.
        rows.sort_by_key(|(row, _)| row.bytes());
        let board = self.board.borrow();
        let rows = rows.into_iter();
        rows.filter_map(|(row, cards)| {
            let named = was.groups.iter().find(|group| group.id == row);
            let mut subject = past_subject(row, named, &cards, was, &board)?;
            if !self.is_still_here(&subject) {
                subject.state = Some("No longer here".into());
            }
            Some(subject)
        })
        .collect()
    }

    pub(super) fn is_still_here(&self, subject: &Subject) -> bool {
        self.rows.laid.row(subject.id).is_some()
    }

    /// One of another day was pressed that is gone from here. Whether that
    /// was so: nothing opens then.
    pub(super) fn is_of_past_only(&mut self, id: Id, cx: &mut Context<Self>) -> bool {
        let Some(past) = &self.past else { return false };
        let of = past.subjects.iter().find(|subject| subject.id == id);
        let gone = of.is_some_and(|subject| !self.is_still_here(subject));
        if gone {
            self.notice("It is no longer here. “Bring this back” returns it", cx);
        }
        gone
    }

    pub(super) fn past_covers(&self) -> Option<Vec<Subject>> {
        self.past.as_ref().map(|past| past.subjects.clone())
    }

    /// What can be done with it, where the tools stand.
    pub(in crate::shell) fn past_row(
        &self,
        named: bool,
        cx: &mut Context<Self>,
    ) -> Option<Vec<AnyElement>> {
        let past = self.past.as_ref()?;
        let at = past.at;
        let turn = |id: &'static str, sign, name: &'static str, to: Option<i64>| {
            let button = Button::icon(id, sign, name).help(name).help_above();
            match to {
                Some(to) => {
                    button.on_press(self.on_shell(cx, move |s, _, _| s.look_back(Some(to))))
                }
                None => button.disabled(true),
            }
        };
        let look = cx.look();
        let when = div()
            .flex_none()
            .px(space::s8())
            .step(text::body())
            .text_color(look.ink.primary)
            .child(said(at, named));
        let words = past.has_notes.then(|| {
            let words = div().flex_none().pr(space::s8()).step(text::small());
            words
                .text_color(look.ink.tertiary)
                .child("Notes keep today’s words")
        });
        let back = Button::new("past-back", "Bring this back")
            .kind(ButtonKind::Bare)
            .sign(Sign::Return)
            .help("The canvas becomes what it was then. ⌘Z takes it back")
            .help_above()
            .on_press(self.on_shell(cx, |s, window, cx| s.bring_past(window, cx)));
        let now = Button::icon("past-now", Sign::Close, "Back to now")
            .help("Back to now")
            .help_keys("Esc")
            .help_above()
            .on_press(self.on_shell(cx, |s, _, cx| s.leave_covers(None, cx)));
        let mut row = vec![
            turn("past-before", Sign::Previous, "Earlier", past.beside(true)).into_any_element(),
            when.into_any_element(),
            turn("past-after", Sign::Next, "Later", past.beside(false)).into_any_element(),
            apart(cx).into_any_element(),
        ];
        row.extend(words.map(|words| words.into_any_element()));
        row.extend([back.into_any_element(), now.into_any_element()]);
        Some(row)
    }

    fn bring_past(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let Some(past) = self.past.take() else { return };
        self.then(Ask::GoBackTo(past.at), |s, done, _, cx| {
            if done.is_none() {
                return s.notice("It could not be brought back just now", cx);
            }
            s.leave_covers(None, cx);
        });
        cx.notify();
    }
}

/// The day and the time they left it.
fn said(ms: i64, whole: bool) -> SharedString {
    let Ok(at) = jiff::Timestamp::from_millisecond(ms) else {
        return SharedString::default();
    };
    let at = at.to_zoned(jiff::tz::TimeZone::system());
    let day = words::local_date(&at);
    let day = day.map(|day| match whole {
        true => words::say_whole_day(day),
        false => words::say_date_only(day),
    });
    let time = words::clock((at.hour() as u16) * 60 + at.minute() as u16);
    format!("{}, {time}", day.unwrap_or_default()).into()
}
