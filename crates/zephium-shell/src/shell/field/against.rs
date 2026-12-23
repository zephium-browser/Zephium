//! Looking for something to hold an answer against: the answers that are here
//! already, and a search for another one.

use gpui::{AnyElement, Context, IntoElement as _, Window};
use zephium_ui::parts::field::sites::Token;
use zephium_ui::parts::Lead;
use zephium_ui::sign::Sign;
use zephium_ui::tokens::ActiveLook as _;

use super::{Pick, Row};
use crate::model::CardId;
use crate::shell::Shell;

/// More answers than these are a list, and typing finds the others.
const FOUND: usize = 6;

impl Shell {
    /// The field for whatever is to stand beside the answer of `card`.
    pub(in crate::shell) fn compare_in_field(
        &mut self,
        card: CardId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.new_field(window, cx);
        self.field.against = Some(card);
        self.write_in_field("", window, cx);
    }

    /// The words are for the answer beside this one no more.
    pub(in crate::shell) fn compare_no_more(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.field.against = None;
        self.field.focus(window, cx);
        self.suggest(cx);
    }

    /// What the field looks for something to compare with.
    pub(in crate::shell) fn compared(&self, cx: &gpui::App) -> Option<gpui::SharedString> {
        let card = self.field.against?;
        let (name, _) = self.search.read(cx).at_a_glance(card)?;
        Some(name)
    }

    /// The first of the two before the words, and the sign before that.
    pub(in crate::shell) fn against_token(
        &self,
        cx: &Context<Self>,
    ) -> Option<(AnyElement, AnyElement)> {
        let name = self.compared(cx)?;
        let look = (**cx).look();
        let sign = Lead::Sign(Sign::Split).draw(look.ink.secondary, &look);
        let token = Token::new(
            format!("{name} and"),
            self.on_shell(cx, |this, window, cx| this.compare_no_more(window, cx)),
        );
        Some((sign.into_any_element(), token.into_any_element()))
    }

    /// The answers that can stand beside it, and a search for `words`.
    pub(in crate::shell) fn offer_against(&mut self, words: &str, cx: &gpui::App) -> Vec<Row> {
        let layer = self.search.read(cx);
        let card = self.field.against;
        let there = layer.comparable().into_iter();
        let asked = words.to_lowercase();
        let found = there
            .filter(|(id, name, _)| Some(*id) != card && name.to_lowercase().contains(&asked))
            .take(FOUND)
            .map(|(id, name, about)| Row {
                pick: Pick::Beside(id),
                lead: Lead::Sign(Sign::Search),
                name,
                detail: about,
                tag: None,
            });
        let mut rows: Vec<Row> = found.collect();
        if words.is_empty() {
            return rows;
        }
        // Return takes what is here only where it is what was typed.
        let is_there = |row: &Row| row.name.to_lowercase() == asked;
        let at = usize::from(rows.first().is_some_and(is_there));
        let more = self.offer(words, true, None).into_iter();
        let searches = more.filter(|row| matches!(row.pick, Pick::Search { .. }));
        let searches: Vec<Row> = searches.collect();
        rows.splice(at..at, searches);
        self.field.other = None;
        rows
    }
}
