//! What a person has in hand in each place: the words half written, the row
//! they are on, how far it was scrolled. Tasks, Notes and Time each keep
//! their own, so one can stand in the card while another is in the middle,
//! and going from one to the other loses nothing.

use gpui::{Context, FocusHandle, ScrollHandle, UniformListScrollHandle, Window};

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
    Bell,
    /// Every other place, of which one is open at a time.
    Middle,
}

impl At {
    pub(super) const TOOLS: [Self; 4] = [Self::Tasks, Self::Notes, Self::Time, Self::Bell];

    pub(super) fn of(panel: Panel) -> Self {
        match panel {
            Panel::Tasks => Self::Tasks,
            Panel::Notes => Self::Notes,
            Panel::Time => Self::Time,
            Panel::Needs => Self::Bell,
            _ => Self::Middle,
        }
    }

    pub(super) fn panel(self) -> Option<Panel> {
        match self {
            Self::Tasks => Some(Panel::Tasks),
            Self::Notes => Some(Panel::Notes),
            Self::Time => Some(Panel::Time),
            Self::Bell => Some(Panel::Needs),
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
    pub bell: Hand,
    pub middle: Hand,
    /// Which of the tools are to be seen.
    seen: [bool; 4],
}

impl Hands {
    pub fn at(&self, at: At) -> &Hand {
        match at {
            At::Tasks => &self.tasks,
            At::Notes => &self.notes,
            At::Time => &self.time,
            At::Bell => &self.bell,
            At::Middle => &self.middle,
        }
    }

    pub fn at_mut(&mut self, at: At) -> &mut Hand {
        match at {
            At::Tasks => &mut self.tasks,
            At::Notes => &mut self.notes,
            At::Time => &mut self.time,
            At::Bell => &mut self.bell,
            At::Middle => &mut self.middle,
        }
    }

    pub fn all(&self) -> [&Hand; 5] {
        [
            &self.tasks,
            &self.notes,
            &self.time,
            &self.bell,
            &self.middle,
        ]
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
        let (line, _) = self.places.hands.at(self.at()).line.as_ref()?;
        Some(line.read(cx).value().to_string())
    }

    /// Reads a tool anew when it comes into sight, and lets go of what it
    /// followed once it is gone.
    pub(in crate::shell) fn follow_tools(&mut self) {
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
                // What left while nobody looked leaves no gap.
                At::Bell => self.places.lines = Default::default(),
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
            At::Tasks => self.step_back(at, cx),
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
            _ => false,
        };
        if left {
            self.focus_at(at, window, cx);
            cx.notify();
        }
        left
    }
}
