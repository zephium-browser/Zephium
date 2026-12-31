//! What is there before anything is typed, as the same rows as everything
//! else: a question that waits, where the person was, what is next, and the
//! apps of this hour as far as there is room.

use gpui::{Context, IntoElement as _, SharedString};
use zephium_ui::parts::launcher::{Asks, Beside, Do, Face, Row};
use zephium_ui::parts::{ButtonKind, Lead};
use zephium_ui::sign::Sign;

use super::dock::Place;
use super::draw::Page;
use super::shelf::Kind;
use super::{commands, At, Deed, Launcher};
use crate::shell::creature::State;
use crate::shell::places::planner::EXAMPLES;

/// Places that are seen at once, and beside a question.
const PLACES: [usize; 2] = [3, 2];
/// The most that is due.
const DUE: usize = 2;
/// The most questions, so that the rest stays in sight.
const WAITS: usize = 3;

/// What stands above the things, and is none.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Head {
    Asks(usize),
    Begins(Begin),
}

/// Something to begin with where nothing is yet.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Begin {
    Import,
    Note,
    Folder,
    /// Words that show how it goes, and are written into the line.
    Words(&'static str, &'static str),
}

impl Begin {
    pub fn name(self) -> &'static str {
        match self {
            Self::Import => "Import from another browser",
            Self::Note => "Start a note",
            Self::Folder => "Open your Downloads folder",
            Self::Words(words, _) => words,
        }
    }
}

/// What an agent is asked for, by example.
const ERRANDS: [&str; 3] = [
    "Find a quiet hotel by the sea for May",
    "How do I register a car from abroad?",
    "Compare the libraries near me",
];

impl Launcher {
    /// Nothing is typed and nothing is chosen that the list would be about.
    pub(super) fn is_at_rest(&self) -> bool {
        self.typed.trim().is_empty() && self.with.is_none() && !self.is_turned()
    }

    /// Nobody was anywhere with it yet.
    pub(super) fn is_first_day(&self) -> bool {
        self.waits.is_empty()
            && self.places.is_empty()
            && !self.around.private()
            && self.around.mind().habits.is_empty()
    }

    /// Where it is empty: what one could begin with.
    pub(super) fn beginnings(&self) -> Vec<Begin> {
        let words = !self.typed.trim().is_empty();
        if words || self.with.is_some() || self.is_done() {
            return Vec::new();
        }
        let place = self.place();
        if place.is_some() && !self.rows.is_empty() {
            return Vec::new();
        }
        match place {
            Some(Place::Tasks) => {
                let example = |(name, day): &(&'static str, &'static str)| Begin::Words(name, day);
                EXAMPLES.iter().map(example).collect()
            }
            Some(Place::Notes) if !self.notes.is_wide() => vec![Begin::Note],
            Some(Place::Shelf(Kind::Downloads)) => vec![Begin::Folder],
            Some(Place::Shelf(Kind::History)) => vec![Begin::Import],
            Some(Place::Shelf(Kind::Agents)) if self.talk.is_none() => ERRANDS
                .iter()
                .map(|words| Begin::Words(words, ""))
                .collect(),
            Some(_) => Vec::new(),
            None if self.is_at_rest() && self.is_first_day() => vec![Begin::Import],
            None => Vec::new(),
        }
    }

    /// How many rows stand above the things.
    pub(super) fn heads(&self) -> usize {
        match self.beginnings().len() {
            0 if self.is_at_rest() => self.waits.len().min(WAITS),
            begins => begins,
        }
    }

    pub(super) fn head(&self, i: usize) -> Option<Head> {
        match self.beginnings().get(i) {
            Some(begin) => Some(Head::Begins(*begin)),
            None => (i < self.heads()).then_some(Head::Asks(i)),
        }
    }

    /// The things below them, in the order somebody would want them. What an
    /// agent does or did isn't among them: only its question waits for the
    /// person.
    pub(super) fn see_next(&mut self, cx: &mut Context<Self>) {
        self.works = self.around.works(cx);
        let asks = !self.waits.is_empty();
        let mut rows = self.places.clone();
        rows.truncate(PLACES[usize::from(asks)]);
        let copied = self.copied.just.flatten();
        rows.extend(copied.and_then(|id| self.piece_row(id)));
        if self.uses(Place::Notes) {
            rows.extend(self.note_to_go_on(cx));
        }
        let mut due = self.due.clone();
        due.retain(|_| self.uses(Place::Tasks));
        due.sort_by_key(|task| task.detail.is_empty());
        rows.extend(due.into_iter().take(DUE));
        rows.extend(self.likely.iter().cloned());
        rows.truncate(Row::SEEN.saturating_sub(self.heads()));
        self.rows = rows;
    }

    /// Goes to it, or does what it stands for.
    pub(super) fn do_head(
        &mut self,
        head: Head,
        window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) {
        match head {
            Head::Asks(i) => {
                if let Some(question) = self.waits.get(i) {
                    self.deed(Deed::See(question.key.clone()), window, cx);
                }
            }
            Head::Begins(Begin::Import) => {
                self.deed(Deed::Settings(commands::Group::General), window, cx);
            }
            Head::Begins(Begin::Note) => self.begin_note("", window, cx),
            Head::Begins(Begin::Folder) => {
                crate::outside::open_file(&self.around.downloads_folder());
                cx.emit(super::Asked::Away);
            }
            Head::Begins(Begin::Words(words, day)) => {
                let words = format!("{words} {day}");
                self.write(words.trim_end(), window, cx);
                self.answer(cx);
            }
        }
    }

    /// The question the keys are on, or whose answers they are on.
    fn asked_now(&self) -> Option<usize> {
        match self.at {
            At::Row(i) => match self.head(i)? {
                Head::Asks(i) => Some(i),
                Head::Begins(_) => None,
            },
            At::Answer(..) => Some(self.wait),
            At::Nowhere => None,
        }
    }

    /// Another question is seen now, and is new to them.
    fn look_at_question(&mut self, cx: &Context<Self>) {
        if let Some(i) = self.asked_now().filter(|i| *i != self.wait) {
            self.wait = i;
            self.asked = cx.background_executor().now();
        }
    }

    /// The answers as they lie: the plain next step first.
    pub(super) fn answers(&self) -> Vec<(SharedString, ButtonKind)> {
        let Some(question) = self.waits.get(self.wait) else {
            return Vec::new();
        };
        question.answers.iter().rev().cloned().collect()
    }

    /// A question whole, with its answers.
    fn question(&self, cx: &Context<Self>) -> Option<Beside> {
        let question = self.waits.get(self.wait)?;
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
        let does = answers
            .map(|(i, ((words, own), id))| Do {
                kind: kind(i, own),
                ..self.deed_for(id, words, "", cx, move |this, window, cx| {
                    this.give_answer(i, window, cx);
                })
            })
            .collect();
        Some(Beside {
            face: Face::On(
                Asks {
                    title: question.asks.clone(),
                    lines: vec![question.means.clone(), question.about.clone()],
                    does,
                }
                .into_any_element(),
            ),
            about: SharedString::default(),
        })
    }

    /// What Zephium is before anything is known.
    fn beginning(&self, cx: &Context<Self>) -> Beside {
        let (title, words) = match self.place() {
            Some(Place::Tasks) => (
                "Tasks you add are here",
                "Write one with its day and its time, as in these.",
            ),
            Some(Place::Notes) => (
                "Notes you write are here",
                "On the canvas they lie beside the pages they are about.",
            ),
            Some(Place::Copied) => (
                "What you copy is here",
                "Words, links and pictures, to find and to paste again.",
            ),
            Some(Place::Shelf(Kind::Downloads)) => (
                "Files you download are here",
                "Open one again, or see where it lies. What came before Zephium is in your folder.",
            ),
            Some(Place::Shelf(Kind::History)) => (
                "Pages you open are here",
                "Find one again by any word of its name. Import brings the pages of your other browser too.",
            ),
            Some(Place::Shelf(Kind::Agents)) => (
                "What agents do for you is here",
                "Write what you need. It is worked on while you go on, and you are asked here when \
                 it needs you.",
            ),
            None => (
                "This fills up as you use it",
                "Your pages, your notes and what comes next. Until then, type an app or a question.",
            ),
        };
        let first = self.place().is_none();
        let does = first.then(|| {
            self.deed_for("begin-note", "Write a note", "", cx, |this, window, cx| {
                this.begin_note("", window, cx);
            })
        });
        Beside {
            face: Face::On(
                Asks {
                    title: title.into(),
                    lines: vec![words.into()],
                    does: does.into_iter().collect(),
                }
                .into_any_element(),
            ),
            about: SharedString::default(),
        }
    }

    /// The box of a task that isn't there yet.
    fn no_box() -> gpui::AnyElement {
        zephium_ui::parts::StandMark::new(zephium_ui::parts::Stand::default()).into_any_element()
    }

    /// A question or a beginning, as a row.
    fn head_row(&mut self, i: usize, cx: &mut Context<Self>) -> Option<Row> {
        let head = self.head(i)?;
        let press = self.press(cx, move |this, window, cx| {
            this.at = At::Row(i);
            this.do_head(head, window, cx);
        });
        let chosen = match head {
            Head::Asks(_) if matches!(self.at, At::Answer(_)) => self.wait == i,
            _ => self.at == At::Row(i),
        };
        let row = match head {
            Head::Asks(n) => {
                let question = self.waits.get(n)?.clone();
                let lead = match question.lead {
                    Lead::Run(_) | Lead::By(..) | Lead::Sign(Sign::Agent) => self.who(State::Asks),
                    lead => {
                        let look = zephium_ui::parts::launcher::glass(cx);
                        lead.draw(look.ink.secondary, &look)
                    }
                };
                Row::new(("launcher-row", i), question.asks)
                    // Beside it stands all of it.
                    .about(if chosen { "".into() } else { question.about })
                    .lead(lead)
                    .waits(true)
            }
            Head::Begins(begin) => {
                let (day, lead) = match begin {
                    Begin::Import => ("", self.sign_lead(Sign::Download, cx)),
                    Begin::Note => ("", self.sign_lead(Sign::Note, cx)),
                    Begin::Folder => ("", self.sign_lead(Sign::Folder, cx)),
                    Begin::Words(_, "") => ("", self.who(State::Rests)),
                    Begin::Words(_, day) => (day, Self::no_box()),
                };
                Row::new(("launcher-row", i), begin.name())
                    .about(day)
                    .lead(lead)
            }
        };
        Some(
            row.chosen(chosen)
                .on_press(move |_, window, cx| press(window, cx)),
        )
    }

    /// Where nothing is yet: what will stand here, and what to begin with. Words
    /// that nothing fits get one line.
    pub(super) fn empty_page(&mut self, cx: &mut Context<Self>) -> Page {
        self.beside(None, cx);
        if self.heads() > 0 {
            return self.rest_page(cx);
        }
        if let Some(none) = self.none_fits(cx) {
            return self.nothing(none, cx);
        }
        let beside = Some(self.beginning(cx));
        let rows = zephium_ui::parts::launcher::rows("launcher-list", Vec::new(), &self.scroll);
        self.page(rows, beside)
    }

    pub(super) fn rest_page(&mut self, cx: &mut Context<Self>) -> Page {
        self.look_at_question(cx);
        let own = match self.at {
            At::Row(i) => self.head(i),
            At::Answer(_) => Some(Head::Asks(self.wait)),
            At::Nowhere => self.beginnings().first().copied().map(Head::Begins),
        };
        let beside = match own {
            Some(Head::Asks(_)) => self.question(cx),
            Some(Head::Begins(_)) => Some(self.beginning(cx)),
            None => {
                let looks = self.chosen().cloned();
                self.beside(looks, cx)
            }
        };
        let heads = self.heads();
        let mut rows: Vec<_> = (0..heads).filter_map(|i| self.head_row(i, cx)).collect();
        rows.extend(self.rows_from(heads, beside.is_some(), cx));
        self.page(
            zephium_ui::parts::launcher::rows("launcher-list", rows, &self.scroll),
            beside,
        )
    }

    /// What is said of a thing that was found before anything was typed.
    pub(super) fn verb_of_head(&self, head: Head) -> &'static str {
        match head {
            Head::Asks(_) => "See it",
            Head::Begins(Begin::Import) => "Import",
            Head::Begins(Begin::Note) => "Start",
            Head::Begins(Begin::Folder) => "Open",
            Head::Begins(Begin::Words(..)) => "Write it",
        }
    }
}
