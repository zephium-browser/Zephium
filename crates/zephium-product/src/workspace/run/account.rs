//! What each way takes, and what of it is found. The run keeps this account
//! itself: whatever stands in the results by its name is opened before anybody
//! writes, the writer hears what is still open, and nobody is told to go a way
//! that something is missing for.
use super::*;
use crate::workspace::blocks::{self, Cell};
use crate::workspace::evidence::{self, Terms};
use crate::workspace::ways::{StillOpen, Take};

/// How far one thing has come.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Found {
    /// No page that was read has it.
    Open,
    /// A page has it, and nothing stands on the canvas for it.
    On(Citation),
    /// What costs something stands there, without what it costs.
    Unpriced,
    /// It stands there, or needs no page.
    Stands,
}

impl<H: Host + Checkpoints + 'static> Run<H> {
    /// A search was made for this one.
    pub(super) fn looks_for(&mut self, id: Option<&str>, search: CardId) {
        let Some(id) = id else { return };
        if let Some(take) = self.ways.take(id) {
            take.searches.push(search);
        }
    }

    /// These results of a search are read.
    pub(super) fn reads_for(&mut self, search: CardId, url: &str) {
        let of = |take: &&mut Take| take.searches.contains(&search);
        for take in self.ways.takes.iter_mut().filter(of) {
            take.read.push(url.to_owned());
        }
    }

    /// What a search was for, in the words that tell its pages from others.
    pub(super) fn terms_of(&self, search: CardId) -> Option<Terms> {
        let mut takes = self.ways.takes.iter();
        takes
            .find(|take| take.searches.contains(&search))
            .map(words_of)
    }

    /// Without the codes of other things: a search for what goes under a
    /// machine finds its spare parts once it has the number of the machine.
    pub(super) fn of_its_own(&self, query: &str, id: Option<&str>) -> String {
        let id = id.map(blocks::key);
        let made = self.answer().made().iter();
        let items = made.flat_map(|made| made.items()).map(blocks::Item::is);
        let (own, others): (Vec<_>, Vec<_>) = items.partition(|item| Some(item.called()) == id);
        let is_code = |word: &str| {
            let has = |is: fn(&char) -> bool| word.chars().any(|c| is(&c));
            word.len() > 4 && has(char::is_ascii_digit) && has(char::is_ascii_alphabetic)
        };
        let bears = |items: &[&blocks::Item], word: &str| {
            let mut names = items.iter().flat_map(|item| item.name.split_whitespace());
            names.any(|name| name.eq_ignore_ascii_case(word))
        };
        let words = query.split_whitespace().filter(|word| {
            id.is_none() || !is_code(word) || bears(&own, word) || !bears(&others, word)
        });
        words.collect::<Vec<_>>().join(" ")
    }

    /// The pages that were read for it, and say what they have to.
    fn page_for(&self, take: &Take) -> Option<Citation> {
        let home = zephium_search::Home::get();
        let signs = home
            .iter()
            .flat_map(|h| h.signs.iter().chain([&h.currency]));
        let signs: Vec<_> = signs.collect();
        let theirs = |text: &str| signs.is_empty() || signs.iter().any(|s| text.contains(&***s));
        let says = |source: &Source| {
            let is_read = |(url, _): &(String, String)| take.read.contains(url);
            let prices = || evidence::priced(&source.text) && theirs(&source.text);
            source.page.as_ref().is_some_and(is_read) && (!take.is.costs() || prices())
        };
        let at = self.state.sources.iter().position(says)?;
        Citation::try_from(at + 1).ok()
    }

    fn found(&self, take: &Take) -> Found {
        let board = self.answer().board(false);
        let made = self.answer().made();
        let part = made.iter().find(|made| made.id == take.id);
        let mut items = made.iter().flat_map(|made| made.items());
        let item = items.find(|item| item.is().called() == take.id);
        // Several to choose from stand for it by the one that is taken.
        let item = item.or_else(|| part?.items().get(self.first_of(part?)));
        if let Some(item) = item {
            let priced = || matches!(board.price(item.is()), Cell::Is { .. });
            return match !take.is.costs() || priced() {
                true => Found::Stands,
                false => Found::Unpriced,
            };
        }
        let known = take.find.trim().is_empty() && !take.is.costs();
        if known || part.is_some() {
            return Found::Stands;
        }
        self.page_for(take).map_or(Found::Open, Found::On)
    }

    /// The one of a part that they are to take.
    fn first_of(&self, made: &blocks::Made) -> usize {
        match &made.what {
            blocks::What::Choose(choose) => choose.taken,
            blocks::What::Compare(_) => self.answer().board(false).taken(made).unwrap_or(0),
            _ => 0,
        }
    }

    /// Whether somebody could go on with it. What one buys has to stand there
    /// with its price; a rule or an hour may stand in any of the parts.
    fn is_settled(&self, take: &Take) -> bool {
        match self.found(take) {
            Found::Stands => true,
            Found::On(_) => !take.is.costs(),
            Found::Open | Found::Unpriced => false,
        }
    }

    /// Opens what stands in the results by its name and was not read, for
    /// whatever is still open. Once for each, before anybody writes.
    pub(super) fn open_what_is_named(&mut self) -> bool {
        const MOST: usize = 2;
        if !self.host.reads_results() || self.spent() || self.ways.takes.is_empty() {
            return false;
        }
        let lists = self.state.sources.iter();
        let lists = lists.filter(|s| s.page.is_none() && matches!(s.kind, CardKind::Search(_)));
        let lists: Vec<_> = lists.map(|s| (s.card, evidence::hits(&s.text))).collect();
        let open = |take: &&Take| {
            !take.opened && !take.searches.is_empty() && self.found(take) == Found::Open
        };
        let open: Vec<_> = self.ways.takes.iter().filter(open).cloned().collect();
        let mut chosen = vec![];
        for take in &open {
            let named = lists.iter().flat_map(|(search, hits)| {
                let named = hits
                    .iter()
                    .filter(|hit| evidence::names(&hit.title, &take.what));
                named.map(|hit| (*search, &hit.url))
            });
            let fresh = named.filter(|(_, url)| !self.state.seen(url));
            for (search, url) in fresh.take(MOST) {
                chosen.push((take.id.clone(), search, url.to_string()));
            }
        }
        for take in &open {
            if let Some(take) = self.ways.take(&take.id) {
                take.opened = true;
            }
        }
        let mut any = false;
        for (id, search, url) in chosen {
            if self.state.fetches.len() >= MAX_FETCHES
                || self.state.fetches.iter().any(|(_, had)| *had == url)
            {
                continue;
            }
            self.trace(|| format!("{id} stands in the results, so it is opened"));
            if let Some(take) = self.ways.take(&id) {
                take.read.push(url.clone());
            }
            self.events
                .push(Event::Result(search, url.clone(), Fetch::Reading));
            self.state.fetches.push((search, url));
            any = true;
        }
        any
    }

    /// The account as the writer hears it.
    pub(super) fn account(&self) -> String {
        let takes = self.ways.takes.iter();
        let takes = takes.filter(|take| take.is.costs() || !take.find.trim().is_empty());
        let each: Vec<_> = takes
            .map(|take| {
                let how = match self.found(take) {
                    Found::Stands => "stands".to_owned(),
                    Found::On(page) => format!("on page {page}"),
                    Found::Unpriced => "stands without its price, open".into(),
                    Found::Open => "open".into(),
                };
                format!("{} ({}): {how}", take.id, take.what)
            })
            .collect();
        match each.is_empty() {
            true => String::new(),
            false => format!(
                " What it takes: {}. Each stands there under that id.",
                each.join("; ")
            ),
        }
    }

    /// Whether anything is still to be looked for.
    pub(super) fn has_open(&self) -> bool {
        let mut takes = self.ways.takes.iter();
        takes.any(|take| !self.is_settled(take) && !matches!(self.found(take), Found::On(_)))
    }

    /// The way that stands there as theirs.
    fn way_there(&self) -> Option<usize> {
        // What they came for stands first, so the first part that belongs to
        // one of the ways and to no other says which one it is.
        let of = |made: &blocks::Made| {
            let items = made.items();
            let taken = match &made.what {
                blocks::What::Set(_) | blocks::What::Costs(_) => items,
                _ => items
                    .get(self.first_of(made))
                    .map_or(&[][..], std::slice::from_ref),
            };
            let ids = taken.iter().map(|item| item.is().called());
            let ids: Vec<_> = ids.chain([made.id.clone()]).collect();
            self.ways
                .of(&ids.iter().map(String::as_str).collect::<Vec<_>>())
        };
        self.answer().made().iter().find_map(of)
    }

    /// What is missing of that one, or of the first where none can be told.
    fn way_taken(&self) -> Option<(usize, Vec<&Take>)> {
        let way = self.way_there();
        let way = way.or_else(|| (!self.ways.all.is_empty()).then_some(0))?;
        Some((way, self.missing(way)))
    }

    /// Whether anything is missing of what they are told to take.
    pub(super) fn lacks_something(&self) -> bool {
        self.way_taken()
            .is_some_and(|(_, missing)| !missing.is_empty())
    }

    /// Says itself under the words what of their way nobody found, and says
    /// it no more once that stands there. True where that changed.
    pub(super) fn says_what_is_open(&mut self) -> bool {
        let open = match self.way_there() {
            Some(way) => {
                let missing = self.missing(way).into_iter();
                let missing = missing.map(|take| (take, self.found(take) == Found::Unpriced));
                let language = self.spoken().map_or("en", |spoken| spoken.code);
                StillOpen::new(language, missing.collect())
            }
            // Taken up again, the account is gone and what was open is not.
            None => {
                let open = self.answer().open.clone();
                open.and_then(|open| open.without(|take| self.is_settled(take)))
            }
        };
        let changed = self.answer().open != open;
        self.state.answer.open = open;
        changed
    }

    fn missing(&self, way: usize) -> Vec<&Take> {
        let takes = self.ways.all[way].1.iter().map(|at| &self.ways.takes[*at]);
        takes.filter(|take| !self.is_settled(take)).collect()
    }

    /// Nobody is told to go a way that something is open for. The writer hears
    /// that first with the time to look for it, and then to write without it.
    pub(super) fn way_is_open(&mut self) -> Option<String> {
        let (way, missing) = self.way_taken()?;
        if missing.is_empty() || self.told_open > 1 {
            if !missing.is_empty() {
                self.trace(|| "a way with something open stands as theirs all the same".into());
            }
            return None;
        }
        let list = |takes: &[&Take]| {
            let each = takes.iter().map(|t| format!("{} ({})", t.id, t.what));
            each.collect::<Vec<_>>().join(", ")
        };
        let (name, missing) = (self.ways.all[way].0.clone(), list(&missing));
        let others = 0..self.ways.all.len();
        let whole = others.filter(|other| *other != way && self.missing(*other).is_empty());
        let whole: Vec<_> = whole
            .map(|way| format!("“{}”", self.ways.all[way].0))
            .collect();
        let first = self.told_open == 0 && !self.spent();
        self.told_open += 1;
        self.trace(|| format!("{name} lacks {missing}, told so"));
        if first {
            (self.finds, self.rounds) = (true, self.rounds.max(self.looked + 1));
            return Some(format!(
                "“{name}” stands there as theirs, and nobody could go it yet: {missing} is open. If a page you read has it, put it up under that id. If not, look for just that in this turn, each by itself and in other words than before."
            ));
        }
        let then = match whole.is_empty() {
            false => format!(
                "So theirs is {}, which has all it takes: put that first and write your words for it. What is open of the other one is the half sentence that says why not.",
                whole.join(" or ")
            ),
            true => format!("No other way has all it takes either. Then that is what you say: what they can settle on today, and in the second line that {missing} is still missing, and where one gets it."),
        };
        Some(format!(
            "{missing} was not found, and “{name}” is not complete without it. {then}"
        ))
    }
}

fn words_of(take: &Take) -> Terms {
    Terms::new([take.what.as_str(), take.find.as_str()].into_iter())
}
