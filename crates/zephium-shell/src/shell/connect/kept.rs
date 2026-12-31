//! What is done with pages that were chosen in a search: they open beside
//! each other, or are kept with where they are from.

use super::super::places::{everyday::Run, Panel};
use super::*;
use std::rc::Rc;
use zephium_host::bookmarks::BookmarkAsk;
use zephium_host::contract::Content;
use zephium_ui::sign::Sign;

/// Pages that open beside each other once all of them have a card. Each by
/// what stands for it in its search.
#[derive(Default)]
pub(in crate::shell) struct Together(Vec<(u64, Option<CardId>)>);

/// What of `words` is not in the note yet, as someone may have written on
/// around it.
fn new_in(text: &str, words: &str) -> String {
    let there: std::collections::HashSet<_> = text.lines().map(str::trim_end).collect();
    let parts = words.split("\n\n").map(|part| {
        let lines = part.lines().filter(|line| !there.contains(line.trim_end()));
        lines.collect::<Vec<_>>().join("\n")
    });
    let parts: Vec<_> = parts.filter(|part| !part.is_empty()).collect();
    parts.join("\n\n")
}

impl Shell {
    /// The address of a page that is a card here.
    pub(in crate::shell) fn page_url(&self, id: CardId) -> Option<String> {
        let pages = &self.store.state.pages.cards;
        let live = pages.get(&id).map(|page| page.url.clone());
        live.filter(|url| !url.is_empty())
            .or_else(|| self.store.address(id).map(str::to_owned))
    }

    pub(in crate::shell) fn open_together(
        &mut self,
        of: &gpui::Entity<search::SearchLayer>,
        pages: &[search::Chosen],
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.connected.together.0 = pages.iter().map(|page| (page.key, None)).collect();
        for page in pages {
            self.choose_result(of, page, w, cx);
        }
    }

    /// One of the pages that open together has its card, or never gets one.
    pub(super) fn page_came(
        &mut self,
        key: u64,
        page: Option<CardId>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let waiting = &mut self.connected.together.0;
        let Some(at) = waiting.iter().position(|(there, _)| *there == key) else {
            return;
        };
        match page {
            Some(page) => waiting[at].1 = Some(page),
            None => {
                waiting.remove(at);
            }
        }
        if waiting.iter().any(|(_, page)| page.is_none()) {
            return;
        }
        let pages: Vec<_> = waiting.drain(..).filter_map(|(_, page)| page).collect();
        // The person has gone somewhere else meanwhile. They lie there.
        if matches!(self.place, Place::Canvas | Place::Closing(_)) {
            self.open_all(&pages, w, cx);
        }
    }

    /// Writes down what was found. It goes on in the note that search has.
    pub(in crate::shell) fn note_found(
        &mut self,
        noted: &search::Noted,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (search, words) = (noted.search, noted.words.clone());
        let Some(note) = self.kept_note(search) else {
            let text = format!("# {}\n\n{words}", noted.name);
            return self.then(m::Ask::KeepNote(search, text), move |this, done, _, cx| {
                if done.is_some() {
                    this.say_noted(search, cx);
                }
            });
        };
        let Some(CardKind::Note(id)) = self.card(note).map(|card| card.kind.clone()) else {
            return;
        };
        let read = self.store.link.content(note);
        cx.spawn_in(w, async move |this, cx| {
            let text = read.await;
            let _ = this.update_in(cx, |this, w, cx| {
                let Ok(Content::Note(text)) = text else {
                    return this.notice("Couldn’t open the note", cx);
                };
                let words = new_in(&text, &words);
                if words.is_empty() {
                    return this.open_card(note, w, cx);
                }
                let text = format!("{}\n\n{words}", text.trim_end());
                let ask = m::Ask::Note {
                    note: Some(id),
                    text: text.into(),
                };
                this.then(ask, move |this, done, _, cx| {
                    if done.is_some() {
                        this.say_noted(search, cx);
                    }
                });
            });
        })
        .detach();
    }

    fn say_noted(&mut self, search: CardId, cx: &mut Context<Self>) {
        self.link_search(cx);
        let show: Run = Rc::new(move |this: &mut Shell, w, cx| {
            this.unsay(cx);
            if let Some(note) = this.kept_note(search) {
                this.open_card(note, w, cx);
            }
        });
        self.say(Sign::Note, "In a note", Some(("Show", show)), cx);
    }

    /// Keeps pages among the bookmarks. One that only the engine knows the
    /// way to has no address to keep yet.
    pub(in crate::shell) fn bookmark_found(
        &mut self,
        pages: &[(gpui::SharedString, String)],
        cx: &mut Context<Self>,
    ) {
        if self.store.link.private {
            return self.notice("A private window keeps no bookmarks.", cx);
        }
        let Some((last, others)) = pages.split_last() else {
            return self.notice("Open this page first to keep it in the bookmarks", cx);
        };
        let add = |(title, url): &(gpui::SharedString, String)| {
            m::Ask::Bookmarks(BookmarkAsk::Add {
                parent: None,
                title: title.to_string(),
                url: url.clone(),
            })
        };
        for page in others {
            self.browse(add(page), cx);
        }
        let words = match pages.len() {
            1 => "In your bookmarks".to_owned(),
            n => format!("{n} pages in your bookmarks"),
        };
        self.browse_then(
            add(last),
            move |this, done, cx| match done {
                Ok(()) => this.say_bookmarked(words, cx),
                Err(words) => this.notice(words, cx),
            },
            cx,
        );
    }

    pub(in crate::shell) fn say_bookmarked(
        &mut self,
        words: impl Into<gpui::SharedString>,
        cx: &mut Context<Self>,
    ) {
        let show: Run = Rc::new(|this: &mut Shell, _, cx| {
            this.unsay(cx);
            this.bring(Panel::Bookmarks, cx);
        });
        self.say(Sign::Bookmark, words, Some(("Show", show)), cx);
    }
}

#[cfg(test)]
mod tests {
    use super::new_in;

    #[test]
    fn a_note_goes_on_with_what_it_does_not_have() {
        let words = "Tower in Moor\n\n**Height** 30 m\n**Opened** 1889";
        let text = "# The tower\n\nMine\nTower in Moor\n\n**Height** 30 m\n";
        assert_eq!(new_in(text, words), "**Opened** 1889");
        assert_eq!(new_in(words, words), "");
        assert_eq!(new_in("# The tower", words), words);
    }
}
