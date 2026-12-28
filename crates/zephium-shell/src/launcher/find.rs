//! What the words lead to. The list is there before the next frame; what takes
//! longer, files, today's rates and phrases of the search engine, comes in
//! where nothing has to move for it.

use std::collections::HashSet;
use std::time::Duration;

use gpui::Context;
use zephium_find::{everywhere, files, steady, Files, Found, Sources, Thing, What};
use zephium_search::Quick;

use super::{At, Launcher};

/// The most rows of one list. Who has to read further types a letter more.
const MOST: usize = 24;
/// Phrases of the search engine, below everything else.
const PHRASES: usize = 5;
/// Files are looked for from this many letters on.
const FILES_FROM: usize = 2;
/// The words rest when no letter came for so long.
pub(super) const RESTS: Duration = Duration::from_millis(240);

impl Launcher {
    /// The words changed: the whole list is worked out before the next frame.
    pub(super) fn find(&mut self, cx: &mut Context<Self>) {
        let Some(reader) = self.around.reader() else {
            return;
        };
        let was = self.chosen().map(|found| found.what.clone());
        let list = self.sources(|s| everywhere(&self.typed, &reader, s, MOST));
        let words = self.typed.trim().to_lowercase();
        let goes_on = words.starts_with(&self.before) || self.before.starts_with(&words);
        self.rows = if goes_on && !self.before.is_empty() {
            steady(&self.rows, list.rows)
        } else {
            list.rows
        };
        let rows = files::last(self.files.put(std::mem::take(&mut self.rows)));
        self.rows = self.sources(|s| s.beside(rows));
        let exchanged = self.exchange(cx);
        self.web = list.web;
        if !exchanged {
            self.add_pieces();
        }
        // Phrases that go on with these words stay until better ones come.
        self.phrases
            .retain(|phrase| goes_on && phrase.name.to_lowercase().starts_with(&words));
        self.before = words;
        self.at = At::Row(0);
        self.by_keys = true;
        self.under_words();
        if self.rests.is_some() || self.chosen().map(|found| &found.what) != was.as_ref() {
            self.rests = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(RESTS).await;
                let _ = this.update(cx, |this, cx| {
                    this.rests = None;
                    this.under_chosen(cx);
                    this.phrases_for_few(cx);
                    cx.notify();
                });
            }));
        }
        self.scroll
            .set_offset(gpui::point(gpui::px(0.), gpui::px(0.)));
        self.knew = !self.computer.named.borrow().0.is_empty();
        if !exchanged {
            self.look_for_files(cx);
            self.go_on(cx);
        }
    }

    /// Today's rates may take a moment. The place of the amount is held from
    /// the first frame, so nothing is pushed down when it comes.
    fn exchange(&mut self, cx: &mut Context<Self>) -> bool {
        let words = self.typed.trim().to_owned();
        if !zephium_search::currency_query(&words) {
            return false;
        }
        let Some(amount) = self.around.exchanged(&words, cx) else {
            return false;
        };
        let held = What::Answer(Box::new(Quick {
            from: None,
            label: String::new(),
            value: String::new(),
            copy: String::new(),
        }));
        // The web is one key away for these words, and not meant.
        let web = self
            .rows
            .iter()
            .position(|row| matches!(row.what, What::Search { .. }));
        let web = web.map(|at| self.rows.remove(at));
        self.rows.insert(0, Found::from(&Thing::new(held, "", 0.)));
        let others = self.other_money();
        let others: Vec<_> = others
            .iter()
            .filter_map(|words| self.around.exchanged(words, cx))
            .collect();
        self.coming = Some(cx.spawn(async move |this, cx| {
            let amount = amount.await;
            // They are worked out with the same rates, so they are there too.
            let mut more = Vec::new();
            for other in others {
                more.extend(other.await);
            }
            let _ = this.update(cx, |this, cx| {
                if this.typed.trim() != words || this.rows.is_empty() {
                    return;
                }
                match amount {
                    Some(quick) => {
                        this.rows[0].what = What::Answer(Box::new(quick));
                        this.money_came(more);
                    }
                    None => {
                        this.rows.remove(0);
                        this.rows.extend(web);
                    }
                }
                cx.notify();
            });
        }));
        true
    }

    /// Whether the words are something to look for, and not already done.
    fn open_ended(&self) -> bool {
        !matches!(
            self.rows.first().map(|r| &r.what),
            Some(What::Answer(_) | What::Focus(_) | What::NewTask(_) | What::Site(_))
        ) || self.rows.len() > 1
    }

    /// Nothing that is still on its way is wanted any more.
    pub(super) fn stop_looking(&mut self) {
        self.looking = None;
        self.looks_for = None;
        self.coming = None;
    }

    /// One look at a time; the last words are looked for after it.
    fn look_for_files(&mut self, cx: &mut Context<Self>) {
        let words = self.typed.trim().to_owned();
        if words.chars().count() < FILES_FROM
            || !self.open_ended()
            || !zephium_core::navigation::is_query(&words)
        {
            return;
        }
        if let Some((_, next)) = &mut self.looks_for {
            *next = Some(words);
            return;
        }
        self.looks_for = Some((words.clone(), None));
        let look = self.computer.look.clone();
        self.looking = Some(cx.spawn(async move |this, cx| {
            let mut words = words;
            loop {
                let (ask, look) = (words.clone(), look.clone());
                let files = cx
                    .background_executor()
                    .spawn(async move {
                        let zephium_system::files::Read { files, all } = look(&ask);
                        let folders = files.iter().filter(|f| f.folder);
                        let folders: HashSet<_> = folders.map(|f| f.path.clone()).collect();
                        (
                            Files::new(files.into_iter().map(file).collect(), all),
                            folders,
                        )
                    })
                    .await;
                let next = this.update(cx, |this, cx| {
                    this.files_came(files, &words, cx);
                    let next = this.looks_for.take().and_then(|(_, next)| next)?;
                    this.looks_for = Some((next.clone(), None));
                    Some(next)
                });
                match next {
                    Ok(Some(next)) => words = next,
                    _ => return,
                }
            }
        }));
    }

    /// Files for these words, or for the ones before them. They come in below
    /// what is there, so nothing moves; the next letter puts them in order.
    fn files_came(
        &mut self,
        (files, folders): (Files, HashSet<String>),
        words: &str,
        cx: &mut Context<Self>,
    ) {
        self.files = files;
        self.folders.extend(folders);
        if self.typed.trim() != words {
            return;
        }
        let found = self.sources(|s| {
            let only = Sources {
                memory: None,
                named: &[&self.files.named],
                ..*s
            };
            only.own(words, MOST)
        });
        let new = self.files.below(&mut self.rows, found);
        let before = self.rows.len();
        self.rows
            .extend(new.into_iter().take(MOST.saturating_sub(before)));
        let added = self.rows.len() - before;
        if let At::Row(at) = self.at
            && at >= before
        {
            self.at = At::Row(at + added);
        }
        cx.notify();
    }

    /// How the person's own engine goes on, when nothing here is meant.
    fn go_on(&mut self, cx: &mut Context<Self>) {
        self.coming = None;
        if !matches!(
            self.rows.first().map(|r| &r.what),
            Some(What::Search { .. })
        ) {
            if !self.is_few() {
                self.phrases.clear();
            }
            return;
        }
        self.ask_phrases(cx);
    }

    pub(super) fn ask_phrases(&mut self, cx: &mut Context<Self>) {
        let words = self.typed.trim().to_owned();
        let Some(phrases) = self.around.phrases(&words, cx) else {
            return;
        };
        self.coming = Some(cx.spawn(async move |this, cx| {
            let phrases = phrases.await;
            let _ = this.update(cx, |this, cx| this.phrases_came(phrases, &words, cx));
        }));
    }

    fn phrases_came(&mut self, phrases: Vec<String>, words: &str, cx: &mut Context<Self>) {
        let Some(reader) = self.around.reader() else {
            return;
        };
        if self.typed.trim() != words {
            return;
        }
        let phrases = phrases
            .into_iter()
            .filter(|p| !p.eq_ignore_ascii_case(words));
        let phrases: Vec<_> = phrases
            .filter_map(|phrase| {
                let url = reader.web(&phrase)?;
                let search = What::Search {
                    url,
                    words: phrase.clone(),
                };
                Some(Found::from(&Thing::new(search, phrase, 0.)))
            })
            .take(PHRASES.min(self.free_below(cx)))
            .collect();
        // Those that are read already stay above the new ones.
        self.phrases.retain(|there| phrases.contains(there));
        let new = |phrase: &Found| !self.phrases.contains(phrase);
        let new: Vec<_> = phrases.iter().filter(|p| new(p)).cloned().collect();
        self.phrases.extend(new);
        cx.notify();
    }
}

fn file(file: zephium_system::File) -> Thing {
    let lately = match file.used {
        Some(0..=2) => 20.,
        Some(3..=14) => 12.,
        Some(15..=90) => 4.,
        _ => -6.,
    };
    let folder = zephium_find::list::folder(&file.path);
    Thing::new(What::File(file.path), file.name, lately).detail(folder)
}
