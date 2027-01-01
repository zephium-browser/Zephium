//! What a person has in hand in each place: the words half written, the row
//! they are on, how far it was scrolled. Each tool keeps its own, so one can
//! stand in the card while another is in the middle, and going from one to
//! the other loses nothing.

use gpui::{Context, FocusHandle, ScrollHandle, UniformListScrollHandle, Window};

use super::listed::Of;
use super::{Line, Panel, Written};
use crate::model::ResourceId;
use crate::shell::tools::Tool;
use crate::shell::Shell;

/// Whose hand it is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::shell) enum At {
    #[default]
    Tasks,
    Notes,
    Time,
    List(Of),
    Extensions,
    /// Every other place, of which one is open at a time.
    Middle,
}

impl At {
    pub(super) const TOOLS: [Self; 8] = [
        Self::Tasks,
        Self::Notes,
        Self::Time,
        Self::List(Of::History),
        Self::List(Of::Bookmarks),
        Self::List(Of::Downloads),
        Self::List(Of::Passwords),
        Self::Extensions,
    ];

    pub(super) fn of(panel: Panel) -> Self {
        match panel {
            Panel::Tasks => Self::Tasks,
            Panel::Notes => Self::Notes,
            Panel::Time => Self::Time,
            Panel::Extensions => Self::Extensions,
            _ => Of::shown_in(panel).map_or(Self::Middle, Self::List),
        }
    }

    pub(super) fn panel(self) -> Option<Panel> {
        match self {
            Self::Tasks => Some(Panel::Tasks),
            Self::Notes => Some(Panel::Notes),
            Self::Time => Some(Panel::Time),
            Self::Extensions => Some(Panel::Extensions),
            Self::List(of) => Some(of.panel()),
            Self::Middle => None,
        }
    }
}

#[derive(Default)]
pub(super) struct Hand {
    pub scroll: ScrollHandle,
    pub list: UniformListScrollHandle,
    pub cursor: Option<ResourceId>,
    /// The line new things are written on, and what was understood.
    pub line: Option<Line>,
    pub written: Option<Written>,
    pub to_agent: bool,
    pub focus: Option<FocusHandle>,
    /// When it went out of sight.
    pub gone: Option<std::time::Instant>,
}

impl Hand {
    pub fn focus(&mut self, cx: &Context<Shell>) -> FocusHandle {
        self.focus.get_or_insert_with(|| cx.focus_handle()).clone()
    }
}

#[derive(Default)]
pub(super) struct Hands {
    pub tasks: Hand,
    pub notes: Hand,
    pub time: Hand,
    pub extensions: Hand,
    pub lists: [Hand; 4],
    pub middle: Hand,
    /// Which of the tools are to be seen.
    seen: [bool; At::TOOLS.len()],
}

impl Hands {
    pub fn at(&self, at: At) -> &Hand {
        match at {
            At::Tasks => &self.tasks,
            At::Notes => &self.notes,
            At::Time => &self.time,
            At::Extensions => &self.extensions,
            At::List(of) => &self.lists[of as usize],
            At::Middle => &self.middle,
        }
    }

    pub fn at_mut(&mut self, at: At) -> &mut Hand {
        match at {
            At::Tasks => &mut self.tasks,
            At::Notes => &mut self.notes,
            At::Time => &mut self.time,
            At::Extensions => &mut self.extensions,
            At::List(of) => &mut self.lists[of as usize],
            At::Middle => &mut self.middle,
        }
    }

    pub fn all(&self) -> impl Iterator<Item = &Hand> {
        let tools = At::TOOLS.into_iter().chain([At::Middle]);
        tools.map(|at| self.at(at))
    }
}

impl Shell {
    /// Whether a place is to be seen, in the card or in the middle.
    pub(in crate::shell) fn in_sight(&self, panel: Panel) -> bool {
        self.places.open == Some(panel) || self.card_shows(panel)
    }

    /// The place that words said or written now would be for.
    pub(super) fn at(&self) -> At {
        match (self.places.open, self.tools.tool.whole()) {
            (Some(open), _) => At::of(open),
            (None, Some(panel)) if self.card_shows(panel) => At::of(panel),
            _ => At::Middle,
        }
    }

    /// The words half written there.
    #[cfg(any(test, all(debug_assertions, feature = "check-app")))]
    pub(in crate::shell) fn line_at_hand(&self, cx: &Context<Self>) -> Option<String> {
        if let Some(words) = self
            .places
            .planner
            .words()
            .filter(|_| self.at() == At::Tasks)
        {
            return Some(words.read(cx).value().to_string());
        }
        let (line, _) = self.places.hands.at(self.at()).line.as_ref()?;
        Some(line.read(cx).value().to_string())
    }

    /// Reads a tool anew when it comes into sight, and lets go of what it
    /// followed once it is gone.
    pub(in crate::shell) fn follow_tools(&mut self, cx: &mut Context<Self>) {
        let scope = self.store.scope().0;
        self.places.keep_scope(scope);
        for (i, at) in At::TOOLS.into_iter().enumerate() {
            let seen = at.panel().is_some_and(|panel| self.in_sight(panel));
            if std::mem::replace(&mut self.places.hands.seen[i], seen) == seen {
                continue;
            }
            match at {
                At::Tasks if !seen => self.places.planner.pause(),
                At::Notes => self.places.books.turn(seen),
                At::Time if seen => self.places.hours.refresh(),
                At::Time => self.places.planner.pause_calendar(),
                At::List(of) if seen => self.tool_here(of, cx),
                At::List(of) => self.tool_gone(of, cx),
                At::Tasks if !seen => self.leave_pictures(cx),
                At::Extensions if seen => self.arrive_extensions(cx),
                At::Extensions => self.everyday.added.open = None,
                _ => {}
            }
        }
    }

    /// Brings a tool with the keyboard in it: into the card, or where it
    /// stands whole already.
    pub(in crate::shell) fn bring(&mut self, panel: Panel, cx: &mut Context<Self>) {
        match Tool::of(panel).filter(|_| self.places.open != Some(panel)) {
            Some(tool) => self.call_card(tool, cx),
            None => self.show_panel(Some(panel), cx),
        }
        self.places.arriving = Some(panel);
        cx.notify();
    }

    /// Takes a tool from the card to the middle, or back.
    pub fn split_panel(&mut self, panel: Panel, cx: &mut Context<Self>) {
        if self.places.open != Some(panel) {
            return self.show_panel(Some(panel), cx);
        }
        let Some(tool) = Tool::of(panel) else {
            return;
        };
        let note = panel == Panel::Notes && !self.places.books.lists();
        self.call_card(tool, cx);
        self.show_panel(None, cx);
        self.places.books.list_first(!note);
        self.places.arriving = Some(panel);
    }

    /// Escape in a tool of the card: first out of what is written there.
    /// Whether there was something to leave.
    pub(in crate::shell) fn card_escape(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.side.card_focus.contains_focused(window, cx) {
            return false;
        }
        let Some(panel) = self.tools.tool.whole().filter(|p| self.card_shows(*p)) else {
            return false;
        };
        let at = At::of(panel);
        let left = match at {
            At::Tasks => {
                let words = self.places.planner.words();
                let writes = words.is_some_and(|words| {
                    let hand = gpui::Focusable::focus_handle(words.read(cx), cx);
                    hand.is_focused(window)
                });
                // What only came out goes with the words, one that stays shows its list.
                self.step_back(at, cx) || (writes && !self.card_over())
            }
            At::Time => self.cancel_slot(window, cx) || self.step_back(at, cx),
            At::Notes if self.leave_note(window, cx) => return true,
            At::Notes => {
                let line = self.places.hands.notes.line.as_ref();
                let some = line.is_some_and(|(line, _)| !line.read(cx).value().is_empty());
                if some {
                    self.clear_line(at, window, cx);
                }
                some
            }
            At::List(of) => return self.list_escape(of, window, cx),
            At::Extensions => self.everyday.added.open.take().is_some(),
            At::Middle => false,
        };
        if left {
            self.focus_at(at, window, cx);
            cx.notify();
        }
        left
    }
}
