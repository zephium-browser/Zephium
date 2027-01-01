//! What can be done with several chosen things. It stands where the tools do
//! for as long as they are chosen.

use gpui::{div, AnyElement, Context, IntoElement as _, ParentElement as _, Styled as _};
use zephium_canvas::model::{Point, Rect};
use zephium_core::notes::table::{Alignment, Column, Table};
use zephium_core::product::note_size;
use zephium_ui::parts::island::apart;
use zephium_ui::parts::{Button, ButtonKind, Typed as _};
use zephium_ui::sign::Sign;
use zephium_ui::tokens::{space, text, ActiveLook as _};

use crate::model::{Ask, Bounds, CanvasBounds as _, CardId, CardKind};
use crate::shell::{Place, Shell};

/// Two things that say more beside each other.
#[derive(Clone, Copy, PartialEq)]
enum Both {
    Pages(CardId, CardId),
    Searches(CardId, CardId),
}

impl Shell {
    /// What is chosen on the canvas, where it is more than one.
    pub(in crate::shell) fn several(&self) -> Vec<CardId> {
        match self.place {
            Place::Canvas => self.island.chosen.clone(),
            _ => Vec::new(),
        }
    }

    pub(in crate::shell) fn follow_chosen(&mut self, cx: &mut Context<Self>) {
        let mut chosen = Vec::new();
        if self.canvas.read(cx).selection.ids.len() > 1 {
            chosen = self.canvas_selection(cx);
        }
        if chosen.len() < 2 {
            chosen.clear();
        }
        if self.island.chosen != chosen {
            self.island.chosen = chosen;
            cx.notify();
        }
    }

    fn both(&self, chosen: &[CardId]) -> Option<Both> {
        let &[a, b] = chosen else { return None };
        match (&self.card(a)?.kind, &self.card(b)?.kind) {
            (CardKind::Page(_), CardKind::Page(_)) => Some(Both::Pages(a, b)),
            (CardKind::Search(_), CardKind::Search(_)) => Some(Both::Searches(a, b)),
            _ => None,
        }
    }

    /// They stand in rows of their own, or with others.
    fn can_join(&self, chosen: &[CardId]) -> bool {
        let Some(row) = chosen
            .first()
            .and_then(|id| self.card(*id))
            .map(|c| c.group)
        else {
            return false;
        };
        let of_row = self.cards().iter().filter(|card| card.group == row);
        let (mut all, mut theirs) = (0, 0);
        for card in of_row {
            all += 1;
            theirs += usize::from(chosen.contains(&card.id));
        }
        theirs < chosen.len() || all > theirs
    }

    /// `named` where there is room for what each of them is called.
    pub(super) fn chosen_row(
        &self,
        chosen: &[CardId],
        named: bool,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let look = cx.look();
        let does = |id: &'static str, name: &'static str, sign: Sign, help: &'static str| {
            let button = match named {
                true => Button::new(id, name).sign(sign).kind(ButtonKind::Bare),
                false => Button::icon(id, sign, name),
            };
            button.help(help).help_above()
        };
        let mut row = vec![div()
            .flex_none()
            .px(space::s8())
            .step(text::body())
            .text_color(look.ink.secondary)
            .child(format!("{} chosen", chosen.len()))
            .into_any_element()];
        row.push(apart(cx).into_any_element());
        if let Some(both) = self.both(chosen) {
            let (name, help) = match both {
                Both::Pages(..) => ("Side by side", "Open both at once"),
                Both::Searches(..) => ("Compare", "Hold one against the other"),
            };
            let press = self.on_shell(cx, move |s, window, cx| match both {
                Both::Pages(a, b) => s.open_both(a, b, window, cx),
                Both::Searches(a, b) => {
                    s.choose_nothing(cx);
                    s.hold_beside(a, b, cx);
                }
            });
            let button = does("chosen-both", name, Sign::Split, help).on_press(press);
            row.push(button.into_any_element());
        }
        if self.can_join(chosen) {
            let all = chosen.to_vec();
            let press = self.on_shell(cx, move |s, _, cx| s.make_row(all.clone(), cx));
            let button = does(
                "chosen-row",
                "In one row",
                Sign::InRow,
                "Put them in one row",
            );
            row.push(button.on_press(press).into_any_element());
        }
        let all = chosen.to_vec();
        let press = self.on_shell(cx, move |s, window, cx| s.make_table(&all, window, cx));
        let table = does("chosen-table", "Table", Sign::Table, "Make a table of them");
        row.push(table.on_press(press).into_any_element());
        if !self.store.link.private {
            let press = self.on_shell(cx, |s, window, cx| {
                s.field.close(window, cx);
                s.show_aside(true, cx);
                s.keep_speaking(window, cx);
                s.speak_here(window, cx);
            });
            let ask = does("chosen-ask", "Ask", Sign::Comment, "Ask about just these");
            row.push(ask.on_press(press).into_any_element());
        }
        row.push(apart(cx).into_any_element());
        let pages = |id: &CardId| {
            let card = self.card(*id);
            card.is_some_and(|card| matches!(card.kind, CardKind::Page(_)))
        };
        let goes = match chosen.iter().all(pages) {
            true => "Close them",
            false => "Remove them",
        };
        let remove = Button::icon("chosen-remove", Sign::Delete, goes)
            .help(goes)
            .help_keys(if cfg!(windows) { "Delete" } else { "⌫" })
            .help_above()
            .on_press(self.on_shell(cx, |s, window, cx| s.close_card(window, cx)));
        let nothing = Button::icon("chosen-nothing", Sign::Close, "Choose nothing")
            .help("Choose nothing")
            .help_keys("Esc")
            .help_above()
            .on_press(self.on_shell(cx, |s, _, cx| s.choose_nothing(cx)));
        row.extend([remove.into_any_element(), nothing.into_any_element()]);
        row
    }

    fn choose_nothing(&mut self, cx: &mut Context<Self>) {
        self.canvas.update(cx, |canvas, cx| canvas.choose([], cx));
        cx.notify();
    }

    /// A row of just these, in the order they stand in. Those that somebody
    /// put elsewhere come along.
    fn make_row(&mut self, chosen: Vec<CardId>, cx: &mut Context<Self>) {
        self.group(chosen);
        cx.notify();
    }

    /// A table with a line for each of them, and room to write beside it.
    pub(in crate::shell) fn make_table(
        &mut self,
        chosen: &[CardId],
        window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) {
        let board = self.board.borrow();
        let lines = chosen.iter().filter_map(|id| {
            let face = board.faces.get(id)?;
            let card = self.card(*id)?;
            let title = match card.title.trim() {
                "" => face.title.trim(),
                title => title,
            };
            let from = face.site.clone().unwrap_or_default();
            Some(vec![title.to_owned(), from, String::new()])
        });
        let rows: Vec<_> = lines.collect();
        drop(board);
        let column = |name: &str| Column {
            name: name.to_owned(),
            align: Alignment::None,
        };
        let table = Table {
            title: "Table".to_owned(),
            columns: ["Name", "From", "Notes"].map(column).to_vec(),
            rows,
            rest: String::new(),
        };
        let words = table.to_markdown();
        let (wide, high) = note_size(&words);
        let size = (f32::from(wide), f32::from(high));
        let laid = &self.rows.laid.things;
        let at = chosen
            .iter()
            .filter_map(|id| laid.get(&crate::shell::canvas_id(*id)));
        let Some(around) = at.copied().reduce(Rect::union) else {
            return;
        };
        let middle = Point::new(
            around.end().x + zephium_canvas::model::rows::BESIDE + size.0 / 2.,
            around.origin.y + size.1 / 2.,
        );
        let at = self.clear_place(middle, size, &[], cx);
        self.see_all_of(at, cx);
        let drop = Ask::DropText(words, Bounds::from_rect(at), chosen.first().copied());
        self.then(drop, |s, done, _, cx| {
            if let Some(card) = done.and_then(|done| done.card) {
                let id = crate::shell::canvas_id(card);
                s.canvas.update(cx, |canvas, cx| canvas.choose([id], cx));
            }
        });
        self.focus_canvas(window, cx);
        cx.notify();
    }
}
