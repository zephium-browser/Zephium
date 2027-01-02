//! A question gets two sentences of ours from the pages that were found, once
//! somebody asks for them or has them switched on. They stand under the
//! question with the pages they are from. Nothing that was found goes for
//! them, and where the pages do not answer it, that is what is said.

use super::*;
use zephium_host::cards::runs::regional;
use zephium_search::form::{By, Computer, Form};
use zephium_search::{Door, Page};
use zephium_ui::parts::found::{coded, Scale, Shelf, Way};

/// So many pages are read for it.
const PAGES: usize = 4;

/// A question, and the pages that may answer it.
#[derive(Clone, Debug)]
pub(in crate::shell) struct Brief {
    pub question: String,
    pub pages: Vec<Read>,
}

#[derive(Clone, Debug)]
pub(in crate::shell) struct Read {
    pub door: Option<Door>,
    pub title: String,
    /// What the engine showed of it, for when it can't be read.
    pub passage: String,
}

/// One of ours, with the pages that say so by where they were in the asking.
pub(in crate::shell) type Sentence = (String, Vec<usize>);

#[derive(Clone, Debug, Default, PartialEq)]
enum State {
    #[default]
    Silent,
    /// So many pages are being read.
    Reads(usize),
    Said(Vec<String>, Vec<By>),
    /// They do not answer it.
    Nothing,
    /// It could not be asked.
    Failed,
}

#[derive(Default)]
pub(super) struct Ours {
    state: State,
    /// Dropping it stops the asking.
    _asks: Option<Task<()>>,
}

impl EventEmitter<Brief> for SearchLayer {}

impl SearchLayer {
    /// Whether two sentences could be made of what was found.
    fn may_be_brief(&self, form: &Form, sheet: &Sheet) -> bool {
        let query = self.now.as_ref().map(|now| &now.row.search.query);
        let may = query.is_some_and(|query| form.may_answer(sheet, query));
        may && self.offers_agent && self.both().is_none()
    }

    /// The likeliest pages, and before the others those that can be read: of
    /// the others there is only the line that was shown of them.
    fn brief_pages(sheet: &Sheet) -> Vec<&Page> {
        /// So far down they are still about what was asked.
        const NEAR: usize = 8;
        let says = |page: &&Page| page.ask.is_none() && page.text.is_some();
        let near = || sheet.pages.iter().filter(says).take(NEAR);
        let read = near().filter(|page| page.door.is_some());
        let shown = near().filter(|page| page.door.is_none());
        read.chain(shown).take(PAGES).collect()
    }

    fn brief(&self) -> Option<Brief> {
        let read = |page: &Page| Read {
            door: page.door.clone(),
            title: page.title.clone(),
            passage: page.text.clone().unwrap_or_default(),
        };
        let row = &self.now.as_ref()?.row;
        let pages: Vec<Read> = Self::brief_pages(&row.sheet)
            .into_iter()
            .map(read)
            .collect();
        (!pages.is_empty()).then(|| Brief {
            question: row.search.query.to_string(),
            pages,
        })
    }

    #[cfg(test)]
    pub(in crate::shell) fn brief_doors(&self) -> Option<(String, Vec<Read>)> {
        self.brief().map(|brief| (brief.question, brief.pages))
    }

    /// Asks for them, unless they are there or on their way.
    pub(in crate::shell) fn be_brief(&mut self, cx: &mut Context<Self>) {
        let Some(sheet) = self.sheet().cloned() else {
            return;
        };
        let form = Form::of(&sheet, Computer::here());
        let may = matches!(self.ours.state, State::Silent | State::Failed);
        if !may || !self.may_be_brief(&form, &sheet) {
            return;
        }
        let Some(brief) = self.brief() else { return };
        self.ours.state = State::Reads(brief.pages.len());
        cx.emit(brief);
        self.lay(cx);
        cx.notify();
    }

    pub(in crate::shell) fn briefing(&mut self, asks: Task<()>) {
        self.ours._asks = Some(asks);
    }

    /// What came of it. None where nobody could be asked.
    pub(in crate::shell) fn briefed(
        &mut self,
        said: Option<Vec<Sentence>>,
        cx: &mut Context<Self>,
    ) {
        if !matches!(self.ours.state, State::Reads(_)) {
            return;
        }
        let Some(sheet) = self.sheet() else { return };
        let pages = Self::brief_pages(sheet);
        self.ours.state = match said {
            None => State::Failed,
            Some(all) if all.is_empty() => State::Nothing,
            Some(all) => {
                let mut by: Vec<By> = Vec::new();
                for page in all.iter().flat_map(|(_, pages)| pages) {
                    let Some(page) = pages.get(*page) else {
                        continue;
                    };
                    let url = page.door.as_ref().map_or(&page.url, |door| &door.url);
                    if !by.iter().any(|(_, have)| have == url) {
                        by.push((page.site.clone(), url.clone()));
                    }
                }
                let words = all.into_iter();
                let words = words.map(|(words, _)| coded(&words, regional));
                State::Said(words.collect(), by)
            }
        };
        self.lay(cx);
        cx.notify();
    }

    /// How many of them stand there. What becomes of them stands in the place
    /// of the first.
    pub(super) fn ours_count(&self) -> usize {
        match &self.ours.state {
            State::Silent => 0,
            State::Said(all, _) => all.len(),
            _ => 1,
        }
    }

    pub(super) fn ours_words(&self, i: usize) -> Option<SharedString> {
        Some(match &self.ours.state {
            State::Silent => return None,
            State::Reads(1) => "Reading the page…".into(),
            State::Reads(n) => format!("Reading {n} pages…").into(),
            State::Said(all, _) => all.get(i)?.clone().into(),
            State::Nothing => "These pages don’t answer it.".into(),
            State::Failed => "That didn’t work just now.".into(),
        })
    }

    pub(super) fn ours_come(&self) -> bool {
        matches!(self.ours.state, State::Reads(_))
    }

    pub(super) fn has_ours(&self) -> bool {
        matches!(self.ours.state, State::Said(..))
    }

    /// The pages they are from.
    pub(super) fn ours_by(&self) -> &[By] {
        match &self.ours.state {
            State::Said(_, by) => by,
            _ => &[],
        }
    }

    /// What asks for them.
    pub(super) fn brief_way(
        &self,
        form: &Form,
        sheet: &Sheet,
        shelf: Shelf,
        scale: Scale,
    ) -> Option<Way> {
        let may = matches!(self.ours.state, State::Silent | State::Failed);
        if !may || !self.may_be_brief(form, sheet) {
            return None;
        }
        let note = match Self::brief_pages(sheet).len() {
            0 => return None,
            1 => "from one page".into(),
            n => format!("from {n} pages").into(),
        };
        Some(Way {
            main: false,
            name: match self.ours.state {
                State::Failed => "Try again".into(),
                _ => "Short answer".into(),
            },
            note,
            icon: None,
            shelf,
            scale,
        })
    }
}
