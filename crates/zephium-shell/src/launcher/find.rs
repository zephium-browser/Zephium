//! What the words lead to. The list is there before the next frame; what takes
//! longer, files, today's rates and phrases of the search engine, comes in
//! where nothing has to move for it.

use std::collections::HashSet;
use std::time::Duration;

use gpui::Context;
use zephium_find::{everywhere, steady, Files, Found, Sources, Thing, What};
use zephium_search::Quick;

use super::meaning::Meaning;
use super::{At, Launcher};

/// The most that is found. Who has to read further types a letter more.
const MOST: usize = 12;
/// So many of them come before the ways the words can go from here, so that
/// everything that matters is in sight.
const FIRST: usize = 4;
/// Phrases of the search engine. One row less than are in sight, so that the
/// way to the files is seen below them.
const PHRASES: usize = 4;
/// Files are looked for from this many letters on.
const FILES_FROM: usize = 2;
/// The words rest when no letter came for so long.
pub(super) const RESTS: Duration = Duration::from_millis(240);
/// Files wait for the phrases, which come above them, but not for longer.
const WAITS: Duration = Duration::from_millis(700);

impl Launcher {
    /// The words changed: the whole list is worked out before the next frame.
    pub(super) fn find(&mut self, cx: &mut Context<Self>) {
        let Some(reader) = self.around.reader() else {
            return;
        };
        self.tidy();
        self.meaning = None;
        let list = self.sources(|s| everywhere(&self.typed, &reader, s, MOST));
        let words = self.typed.trim().to_lowercase();
        let goes_on = words.starts_with(&self.before) || self.before.starts_with(&words);
        self.rows = if goes_on && !self.before.is_empty() {
            steady(&self.rows, list.rows)
        } else {
            list.rows
        };
        let mut rows = std::mem::take(&mut self.rows);
        let files = self.files.part(&words, &mut rows);
        self.rows = self.sources(|s| s.beside(rows));
        let exchanged = self.exchange(cx) || self.explain(cx);
        self.web = list.web;
        if !exchanged {
            self.add_pieces();
        }
        // Phrases that go on with these words stay until better ones come.
        let searches = self.is_search();
        self.late.retain(|late| {
            let is_phrase = matches!(late.what, What::Search { .. });
            let fits = late.name.to_lowercase().starts_with(&words);
            is_phrase && searches && goes_on && fits
        });
        self.after = None;
        if searches {
            self.after = Some(files);
        } else if !exchanged {
            self.late.extend(files);
        }
        self.before = words;
        self.at = At::Row(0);
        self.by_keys = true;
        if !exchanged {
            self.under_words();
        }
        self.rests = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(RESTS).await;
            let _ = this.update(cx, |this, cx| {
                this.rests = None;
                this.go_on(cx);
                cx.notify();
            });
        }));
        self.scroll
            .set_offset(gpui::point(gpui::px(0.), gpui::px(0.)));
        self.knew = !self.computer.named.borrow().0.is_empty();
        if !exchanged {
            self.coming = None;
            self.look_for_files(cx);
        }
    }

    /// The list as it was found, without what was put among it.
    fn tidy(&mut self) {
        let found = |row: &Found| {
            use What::{Again, Answer, Ask, Search};
            !matches!(row.what, Again(_) | Answer(_) | Ask(_) | Search { .. })
        };
        self.rows.extend(self.under.drain(..).filter(found));
    }

    /// Nothing of theirs is meant: the words themselves stand large.
    fn is_search(&self) -> bool {
        matches!(
            self.rows.first().map(|row| &row.what),
            Some(What::Search { .. })
        )
    }

    /// What is less likely comes after the ways the words can go from here.
    pub(super) fn split(&mut self) -> Vec<Found> {
        self.rows.split_off(self.rows.len().min(FIRST))
    }

    /// The meaning of a word. Its place is there from the first frame.
    fn explain(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(word) = super::meaning::asked(&self.typed) else {
            return false;
        };
        let Some(look) = self.computer.meaning else {
            return false;
        };
        let typed = self.typed.clone();
        let web = self.hold_figure();
        self.under = self.ways_on();
        self.meaning = Some(Meaning::coming(&word));
        self.coming = Some(cx.spawn(async move |this, cx| {
            let asked = word.clone();
            let text = cx.background_executor().spawn(async move { look(&asked) });
            let text = text.await;
            let _ = this.update(cx, |this, cx| {
                if this.typed != typed || this.rows.is_empty() {
                    return;
                }
                match text.and_then(|text| Meaning::read(&word, &text)) {
                    Some(meaning) => {
                        this.rows[0].name = word;
                        this.rows[0].what = What::Answer(Box::new(Quick {
                            from: None,
                            label: String::new(),
                            value: meaning.word.to_string(),
                            copy: meaning.says.to_string(),
                        }));
                        this.meaning = Some(meaning);
                    }
                    None => {
                        this.meaning = None;
                        this.no_figure(web);
                    }
                }
                cx.notify();
            });
        }));
        true
    }

    /// Holds the first place for what is still worked out. The web is one key
    /// away for such words, and not meant.
    fn hold_figure(&mut self) -> Option<Found> {
        let held = What::Answer(Box::new(Quick {
            from: None,
            label: String::new(),
            value: String::new(),
            copy: String::new(),
        }));
        let search = |row: &Found| matches!(row.what, What::Search { .. });
        let web = self.rows.iter().position(search);
        let web = web.map(|at| self.rows.remove(at));
        self.rows.insert(0, Found::from(&Thing::new(held, "", 0.)));
        web
    }

    /// Nothing came of it: the words are what they are.
    fn no_figure(&mut self, web: Option<Found>) {
        self.rows.remove(0);
        self.rows.splice(0..0, web);
        self.under = self.ways_on();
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
        let web = self.hold_figure();
        // Each other currency has its row at once, and its amount when that
        // is known.
        let others: Vec<_> = self
            .other_money()
            .into_iter()
            .filter_map(|(code, words)| Some((code, self.around.exchanged(&words, cx)?)))
            .collect();
        self.under = others.iter().map(|(code, _)| money(code, None)).collect();
        self.under.extend(self.ways_on());
        self.coming = Some(cx.spawn(async move |this, cx| {
            let amount = amount.await;
            // They are worked out with the same rates, so they are there too.
            let mut more = Vec::new();
            for (code, other) in others {
                more.push(money(&code, other.await));
            }
            let _ = this.update(cx, |this, cx| {
                if this.typed.trim() != words || this.rows.is_empty() {
                    return;
                }
                match amount {
                    Some(quick) => {
                        this.rows[0].what = What::Answer(Box::new(quick));
                        let many = more.len();
                        this.under.splice(0..many, more);
                    }
                    None => this.no_figure(web),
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
        self.after = None;
        self.waiting = None;
    }

    /// Nothing comes above them any more.
    fn let_files_in(&mut self, cx: &mut Context<Self>) {
        self.waiting = None;
        if let Some(files) = self.after.take() {
            self.late.extend(files);
            cx.notify();
        }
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
    /// what is there, so nothing moves.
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
        if self.after.is_some() {
            self.after = Some(self.files.beside(words, &self.rows, found));
            return;
        }
        let is_all = |row: &Found| row.what == What::Files;
        let there: Vec<_> = self.rows.iter().chain(&self.late).cloned().collect();
        let mut new = self.files.beside(words, &there, found);
        // The way to all of them stays where it is, and nothing comes there.
        if let Some(all) = self.late.iter_mut().find(|row| is_all(row)) {
            if let Some(now) = new.pop().filter(is_all) {
                *all = now;
            }
        } else {
            self.late.extend(new);
        }
        cx.notify();
    }

    /// How the person's own engine goes on. The words leave the computer for
    /// it, so only when a search is what stands large, and not for every
    /// letter.
    pub(super) fn go_on(&mut self, cx: &mut Context<Self>) {
        let words = self.typed.trim().to_owned();
        let search = match self.chosen().map(|row| &row.what) {
            Some(What::Search { words: of, .. }) => *of == words,
            _ => false,
        };
        let phrase = |row: &Found| matches!(row.what, What::Search { .. });
        let known = !self.is_search() && self.late.iter().any(phrase);
        if self.rests.is_some() || self.is_listed() {
            return;
        }
        let phrases = if !search || known || self.around.private() {
            None
        } else {
            self.around.phrases(&words, cx)
        };
        let Some(phrases) = phrases else {
            return self.let_files_in(cx);
        };
        if self.after.is_some() {
            self.waiting = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(WAITS).await;
                let _ = this.update(cx, |this, cx| this.let_files_in(cx));
            }));
        }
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
            .take(PHRASES)
            .collect();
        // Those that are read already stay above the new ones, and files stay.
        let is_phrase = |row: &Found| matches!(row.what, What::Search { .. });
        self.late
            .retain(|there| !is_phrase(there) || phrases.contains(there));
        let new = |phrase: &&Found| !self.late.contains(phrase);
        let new: Vec<_> = phrases.iter().filter(new).cloned().collect();
        self.late.extend(new);
        self.let_files_in(cx);
        cx.notify();
    }
}

/// The same amount in this currency, or the place for it.
fn money(code: &str, quick: Option<Quick>) -> Found {
    let quick = quick.unwrap_or_else(|| Quick {
        from: None,
        label: String::new(),
        value: String::new(),
        copy: String::new(),
    });
    // Its name is said before it.
    let value = quick.value.trim_end_matches(code).trim_end().to_owned();
    let row = Thing::new(What::Answer(Box::new(quick)), code.to_owned(), 0.);
    Found::from(&row.detail(value))
}

fn file(file: zephium_system::File) -> (Thing, bool) {
    let lately = match file.used {
        Some(0..=2) => 20.,
        Some(3..=14) => 12.,
        Some(15..=90) => 4.,
        _ => -6.,
    };
    let folder = zephium_find::list::folder(&file.path);
    let thing = Thing::new(What::File(file.path), file.name, lately).detail(folder);
    (thing, file.theirs)
}
