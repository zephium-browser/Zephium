//! The places of the app at the foot, and what Return does. A place that is
//! open is left the same way.

use gpui::{Context, Window};
use zephium_core::preferences::Preference as P;
use zephium_ui::parts::launcher::{Do, Dock, Tab, TabLead};
use zephium_ui::parts::{Lead, RunState};
use zephium_ui::sign::Sign;

use super::shelf::Kind;
use super::{At, Launcher};
use crate::shell::creature;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Place {
    Tasks,
    Notes,
    Copied,
    Shelf(Kind),
}

impl Place {
    pub const ALL: [Self; 6] = [
        Self::Tasks,
        Self::Notes,
        Self::Copied,
        Self::Shelf(Kind::Downloads),
        Self::Shelf(Kind::History),
        Self::Shelf(Kind::Agents),
    ];

    /// The switch in Settings that puts it away.
    fn switch(self) -> Option<P> {
        match self {
            Self::Tasks => Some(P::Tasks),
            Self::Notes => Some(P::Notes),
            Self::Shelf(Kind::Agents) => Some(P::Agents),
            Self::Copied | Self::Shelf(_) => None,
        }
    }

    pub fn sign(self) -> Sign {
        self.drawn().2
    }

    fn drawn(self) -> (&'static str, &'static str, Sign) {
        match self {
            Self::Tasks => ("dock-tasks", "Tasks", Sign::TasksFull),
            Self::Notes => ("dock-notes", "Notes", Sign::NotesFull),
            Self::Copied => ("dock-copied", "Copied", Sign::CopyFull),
            Self::Shelf(Kind::Downloads) => ("dock-downloads", "Downloads", Sign::DownloadsFull),
            Self::Shelf(Kind::History) => ("dock-history", "History", Sign::HistoryFull),
            Self::Shelf(Kind::Agents) => ("dock-agents", "Agents", Sign::Agent),
        }
    }
}

impl Launcher {
    /// It stands under every list. What is written, read or asked in the piece
    /// has its own ways on.
    pub(super) fn has_dock(&self) -> bool {
        let own = self.pastes.is_some()
            || self.is_done()
            || self.gives.is_some()
            || (self.with.is_none() && self.notes.is_wide())
            || (self.with.is_none() && self.talk.is_some());
        !own
    }

    /// The person uses this place.
    pub(super) fn uses(&self, place: Place) -> bool {
        let switch = place.switch();
        switch.is_none_or(|switch| self.here.settings.enabled(switch))
    }

    /// Those that stand at the foot.
    fn used(&self) -> Vec<Place> {
        let all = Place::ALL.into_iter();
        all.filter(|place| self.uses(*place)).collect()
    }

    /// The list belongs to this place.
    pub(super) fn place(&self) -> Option<Place> {
        if self.tasks.is_open() {
            Some(Place::Tasks)
        } else if self.notes.is_open() {
            Some(Place::Notes)
        } else if self.copied.level.is_some() {
            Some(Place::Copied)
        } else {
            self.shelf.kind().map(Place::Shelf)
        }
    }

    /// Opens it with the words as they are, or leaves it.
    pub(super) fn turn_to(&mut self, to: Place, window: &mut Window, cx: &mut Context<Self>) {
        let open = self.with.is_none() && self.place() == Some(to);
        let words = match self.with {
            Some(_) => String::new(),
            None => self.typed.clone(),
        };
        match to {
            Place::Tasks if open => self.leave_tasks(window, cx),
            Place::Notes if open => self.leave_notes(window, cx),
            Place::Copied if open => self.leave_copied(window, cx),
            Place::Shelf(_) if open => self.leave_shelf(window, cx),
            Place::Tasks => self.open_tasks(window, cx),
            Place::Notes => self.open_notes(window, cx),
            Place::Copied => self.open_copied(None, window, cx),
            Place::Shelf(kind) => self.open_shelf(kind, window, cx),
        }
        if !open && self.place() == Some(to) && !words.trim().is_empty() {
            self.write(&words, window, cx);
            self.answer(cx);
        }
        cx.notify();
    }

    /// Tab leads through them, as nothing is typed that it could be for.
    pub(super) fn turns(&self) -> bool {
        self.typed.is_empty() && self.with.is_none() && self.has_dock() && !self.around.private()
    }

    /// To the next of them or the one before. Behind the last one is where it
    /// began.
    pub(super) fn turn_on(&mut self, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        let used = self.used();
        let all = used.len();
        let now = self.place();
        let now = now.and_then(|now| used.iter().position(|place| *place == now));
        let next = match (now, on) {
            (None, true) => Some(0),
            (None, false) => Some(all - 1),
            (Some(at), true) => Some(at + 1).filter(|at| *at < all),
            (Some(at), false) => at.checked_sub(1),
        };
        match (next, now) {
            (Some(next), _) => self.turn_to(used[next], window, cx),
            (None, Some(now)) => self.turn_to(used[now], window, cx),
            (None, None) => {}
        }
    }

    /// Whether a number with the key that is held comes here. The system keeps
    /// some of them, to change desktops for one.
    pub(super) fn is_ours(&self, n: usize) -> bool {
        self.numbers
            .get(n.wrapping_sub(1))
            .copied()
            .unwrap_or(false)
    }

    /// Asks the system which numbers it leaves.
    pub(super) fn ask_numbers(&mut self) {
        let held = [
            cfg!(target_os = "macos"),
            false,
            false,
            !cfg!(target_os = "macos"),
        ];
        self.numbers =
            std::array::from_fn(|i| !zephium_system::keyboard::is_kept(&(i + 1).to_string(), held));
    }

    /// The one with this number, while nothing is typed.
    pub(super) fn numbered(&self, n: usize) -> Option<Place> {
        let free = self.typed.is_empty() && self.with.is_none() && !self.around.private();
        self.used().get(n.checked_sub(1)?).copied().filter(|_| free)
    }

    /// What Return does with what is chosen.
    fn does_now(&self, cx: &Context<Self>) -> Option<Do> {
        let At::Row(i) = self.at else { return None };
        if let Some(head) = self.head(i) {
            let press = move |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
                this.do_head(head, window, cx);
            };
            return Some(self.deed_for("do-main", self.verb_of_head(head), "↩", cx, press));
        }
        let found = self.row(i)?;
        self.main_deed(found, cx)
    }

    pub(super) fn dock(&self, cx: &Context<Self>) -> Dock {
        let open = self.place();
        let tabs = self.used().into_iter().enumerate().map(|(i, place)| {
            let (id, name, sign) = place.drawn();
            Tab {
                id,
                name: name.into(),
                lead: match creature::leads(RunState::Done) {
                    Lead::By(_, who) if place == Place::Shelf(Kind::Agents) => TabLead::Who(who),
                    _ => TabLead::Sign(sign),
                },
                nth: i + 1,
                on: open == Some(place),
                held: self.held && self.is_ours(i + 1) && self.numbered(i + 1).is_some(),
                press: self.press(cx, move |this, window, cx| this.turn_to(place, window, cx)),
            }
        });
        Dock {
            // Nothing of theirs is shown in a private window.
            tabs: match self.around.private() {
                true => Vec::new(),
                false => tabs.collect(),
            },
            turns: self.turns(),
            does: self.does_now(cx),
            held: self.held,
        }
    }
}
