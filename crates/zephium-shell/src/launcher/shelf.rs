//! The lists that are only looked through: what came down, where one was, and
//! what agents do.

use gpui::{Context, Window};
use zephium_find::{Found, Thing, What};

use super::draw::Page;
use super::{At, Launcher, Was, Work};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Downloads,
    History,
    Agents,
}

struct Level {
    kind: Kind,
    was: Option<Was>,
}

#[derive(Default)]
pub(super) struct Shelf(Option<Level>);

impl Shelf {
    pub fn kind(&self) -> Option<Kind> {
        self.0.as_ref().map(|level| level.kind)
    }
    pub fn end(&mut self) -> Option<Was> {
        self.0.take()?.was
    }
}

impl Launcher {
    pub(super) fn open_shelf(&mut self, kind: Kind, window: &mut Window, cx: &mut Context<Self>) {
        let was = self.up_from_here(cx);
        self.shelf = Shelf(Some(Level {
            kind,
            was: Some(was),
        }));
        self.write("", window, cx);
        self.answer(cx);
    }

    pub(super) fn leave_shelf(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.said = None;
        if let Some(was) = self.shelf.end() {
            self.be_again(was, window, cx);
        }
    }

    /// The rows for the words as they are.
    pub(super) fn find_on_shelf(&mut self, cx: &mut Context<Self>) {
        let Some(kind) = self.shelf.kind() else {
            return;
        };
        self.under.clear();
        self.late.clear();
        self.works = self.around.works(cx);
        self.rows = self.around.shelf(kind, self.typed.trim(), cx);
        self.at = At::Row(0);
        self.scroll
            .set_offset(gpui::point(gpui::px(0.), gpui::px(0.)));
    }

    /// They were read again. What is chosen stays chosen.
    pub(super) fn shelf_came(&mut self, cx: &mut Context<Self>) {
        let Some(kind) = self.shelf.kind().filter(|_| self.with.is_none()) else {
            return;
        };
        self.works = self.around.works(cx);
        let rows = self.around.shelf(kind, self.typed.trim(), cx);
        let is = |found: &Found| (found.what.clone(), found.detail.clone());
        if rows.iter().map(is).eq(self.rows.iter().map(is)) {
            return;
        }
        let chosen = self.chosen().map(|found| found.what.clone());
        self.rows = rows;
        let same = |row: &Found| Some(&row.what) == chosen.as_ref();
        self.at = At::Row(self.rows.iter().position(same).unwrap_or_default());
        cx.notify();
    }

    pub(super) fn shelf_page(&mut self, cx: &mut Context<Self>) -> Page {
        if self.rows.is_empty() {
            self.beside(None, cx);
            return self.nothing(self.none_fits(cx).unwrap_or_default(), cx);
        }
        let looks = self.chosen().cloned();
        let beside = self.beside(looks, cx);
        let rows = self.rows_from(0, beside.is_some(), cx);
        self.page(
            zephium_ui::parts::launcher::rows("launcher-list", rows, &self.scroll),
            beside,
        )
    }
}

/// What an agent does or did, as something found.
pub fn run(work: &Work) -> Found {
    let thing = Thing::new(What::Run(work.run), work.title.to_string(), 0.);
    Found::from(&thing.detail(work.line.to_string()))
}

/// Why it is empty.
pub(super) fn none(kind: Kind) -> &'static str {
    match kind {
        Kind::Downloads => "Nothing came down yet.",
        Kind::History => "No page was opened yet.",
        Kind::Agents => "No agent does anything now. Type what one should do, and press Ask.",
    }
}

pub(super) fn hint(kind: Kind) -> &'static str {
    match kind {
        Kind::Downloads => "Find a download",
        Kind::History => "Find a page you were on",
        Kind::Agents => "Find what an agent did",
    }
}
