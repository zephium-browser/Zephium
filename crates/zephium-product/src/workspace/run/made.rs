//! The blocks a run puts up on the canvas, what the app finds out for them
//! beside it, and the one sentence that stands over them.
use super::*;
use crate::workspace::blocks::{self, Evidence, Got, Told, Want};
use crate::workspace::comparison::contains_value;
use std::time::Duration;
use zephium_core::spoken::{self, Spoken};

/// Longer nobody waits for a picture or the weather once all else is there.
const REST: Duration = Duration::from_secs(4);
/// What is said over the blocks: a sentence, and one or two under it.
const HEAD: usize = 160;
const WHY: usize = 210;

impl<H: Host + Checkpoints + 'static> Run<H> {
    /// Whether what it makes stands on the canvas as blocks.
    pub(super) fn builds(&self) -> bool {
        self.state.request.builds()
    }

    pub(super) fn has_made(&self) -> bool {
        !self.answer().made().is_empty()
    }

    /// What a workspace is called that this was made in: the few things that
    /// are held beside each other, or what the first of the parts is. Only in
    /// words they used themselves.
    pub(super) fn made_name(&self) -> Option<String> {
        const MOST: usize = 40;
        let fits = |name: &String| {
            let is_short = !name.is_empty() && name.chars().count() <= MOST;
            is_short && self.state.may_name(name)
        };
        let all = self.answer().made();
        let first = (all.iter()).find(|m| !matches!(m.what, blocks::What::Control(_)))?;
        let beside = matches!(first.what, blocks::What::Compare(_)).then(|| {
            let names = first.items().iter().map(|i| i.name.as_str());
            names.collect::<Vec<_>>().join(", ")
        });
        (beside.filter(fits)).or(Some(first.title.clone()).filter(fits))
    }

    /// Something to look at, and not only something to move.
    pub(super) fn stands_something(&self) -> bool {
        let made = self.answer().made().iter();
        made.map(|m| &m.what)
            .any(|what| !matches!(what, blocks::What::Control(_)))
    }

    /// All of it stands, and only the sentence over it is missing.
    pub(super) fn only_says(&self) -> bool {
        let mut last = self.state.sources.iter().skip(self.state.chat.fresh);
        self.builds()
            && !self.finds
            && self.stands_something()
            && self.answer().planned().is_empty()
            && !last.any(|s| s.page.is_some())
    }

    /// Puts a block up and says what of it does not stand.
    pub(super) async fn put_up(&mut self, name: &str, args: &Value) -> Result<Value> {
        let words = self.state.words();
        let seen = Evidence::new(&self.state.sources, &words);
        let Told { mut made, notes } = match self.with_sky(name, args) {
            Some(told) => told,
            None => blocks::call(name, args, seen).map_err(why)?,
        };
        // Their own map takes the place of ours.
        let ours = blocks::Made::map_of("").id;
        let ours = (made.id != ours && matches!(made.what, blocks::What::Map(_))).then_some(ours);
        let over = made.take_days(self.answer().made()).or(ours);
        let today = jiff::Zoned::now().date();
        if let Some(days) = blocks::month_meant(&words, today) {
            made.in_month(&days);
        }
        made.follow(self.answer().made());
        if let Some(again) = made.again(self.answer().made()) {
            return Err(why(again));
        }
        if let Some(there) = made.after(&self.made_before()) {
            return Err(why(there));
        }
        let (needs, told) = (&self.needs.0, self.needs.1);
        let silent = made.silent_on(needs);
        let silent = (!silent.is_empty()).then(|| {
            format!(
                "They need it for this, and nothing here says how these are at it: {}. Say it of each under that name, from a page you read or one you look up now, and leave out what settles nothing.",
                silent.join(", ")
            )
        });
        if let Some(silent) = silent
            .as_ref()
            .filter(|_| !told && made.silent_on(needs).len() == needs.len())
        {
            let silent = silent.clone();
            self.needs.1 = true;
            return Err(why(silent));
        }
        // A letter may well be for somebody who speaks another language.
        let letter = matches!(made.what, blocks::What::Letter(_));
        if !letter && let Some(other) = self.other_language(&made.own_words()) {
            return Err(why(other));
        }
        let (id, wants) = (made.id.clone(), made.wants());
        let same = (self.answer().made().iter()).any(|old| old.same_as(&made));
        let mut answer = self.answer().clone();
        if let Some(over) = over {
            answer.take_down(&over);
        }
        answer.put_up(made)?;
        if name == "weather" {
            answer.expect_no(args["id"].as_str().unwrap_or_default(), &id);
        }
        self.stand_card().await?;
        self.state.answer = answer;
        self.writes();
        self.events.push(Event::Made);
        self.find_out(wants);
        let mut told = json!({ "shown": id });
        if same {
            told["same"] = json!("It stood there like that already. If nothing else is missing, end with your words.");
        }
        // What hangs on a block that is still to come is no fault yet.
        let board = self.answer().board(false);
        let open = board.block(&id).map_or(vec![], |m| board.unanswered(m));
        if !notes.is_empty() {
            told["left_out"] = json!(notes);
        }
        if let Some(silent) = silent {
            told["missing"] = json!(silent);
        }
        if !open.is_empty() {
            told["not_worked_out"] = json!(open);
        }
        if let Some(sum) = board.block(&id).and_then(|m| board.sum_of(m)) {
            told["comes_to"] = json!(sum);
        }
        Ok(told)
    }

    /// The part with a choice in it, and the one that is to be taken.
    fn choice(&self) -> Option<(&blocks::Made, Option<usize>)> {
        let board = self.answer().board(false);
        let mut made = self.answer().made().iter();
        let is = |m: &&blocks::Made| {
            matches!(m.what, blocks::What::Choose(_) | blocks::What::Compare(_))
        };
        let made = made.find(is)?;
        Some((made, board.taken(made)))
    }

    /// A choice is not finished while what it hangs on is open for the one
    /// they are to take. Then it is looked up, once.
    pub(super) fn unfinished(&self) -> Option<String> {
        let (made, taken) = self.choice()?;
        let (item, open) = made.open_on(taken, &self.needs.0)?;
        Some(format!(
            "Not finished. What it hangs on for them, and nothing says it of {}: {}. Look for exactly that now, one search for each and all in this turn: its name and that one thing, in a test or from somebody who lives with it, never in a shop. Then put {} up again with what they say, each in the words of how good it is at that. If another one turns out better, take that one. What nobody says even then is left out and stands in half a sentence of your second line.",
            item.name,
            open.join(", "),
            made.id,
        ))
    }

    /// What is wrong with the sentence over a choice: it names the one to
    /// take and why it is theirs, and never what could not be found.
    pub(super) fn misses_the_choice(&self, text: &str) -> Option<String> {
        let (made, taken) = self.choice()?;
        let item = match &made.what {
            blocks::What::Choose(choose) => choose.items.get(choose.taken)?.is(),
            blocks::What::Compare(compare) => compare.items.get(taken?)?,
            _ => return None,
        };
        let head = text.lines().next().unwrap_or_default();
        let wrong = !blocks::names(head, &item.name) || blocks::says_nothing(head);
        wrong.then(|| {
            format!(
                "The large sentence names the one you would take, {}, and why it is right for this person. What was not found never stands in it: that is half a sentence in the second line.",
                item.name
            )
        })
    }

    /// The sky over one of several places that are held against each other
    /// says something only beside that over the others. So it stands with
    /// them, and is no part of its own.
    fn with_sky(&self, name: &str, args: &Value) -> Option<Told> {
        let said = |of: &str| args[of].as_str().unwrap_or_default().trim().to_owned();
        let (place, from, to) = (said("place"), said("from"), said("to"));
        if name != "weather" || from.is_empty() || place.is_empty() {
            return None;
        }
        let mut all = self.answer().made().iter();
        let mut made = all.find(|made| made.holds_place(&place))?.clone();
        if !made.days_at(&from, &to) {
            return None;
        }
        let note = format!(
            "The sky over each of them stands in {} now, so it needs no part of its own.",
            made.id
        );
        Some(Told {
            made,
            notes: vec![note],
        })
    }

    /// The parts of the answers this one goes on from.
    fn made_before(&self) -> Vec<blocks::Made> {
        let said = self.state.sources.iter();
        let said = said.filter(|s| self.state.earlier.cards.contains(&s.card));
        let lines = said.flat_map(|s| s.text.lines());
        let parts = lines.filter(|line| line.starts_with('{'));
        parts
            .filter_map(|line| serde_json::from_str(line).ok())
            .collect()
    }

    /// Asks for what the app finds out by itself. A name leaves the browser
    /// only where a search with it might.
    fn find_out(&mut self, wants: Vec<Want>) {
        let wants: Vec<_> = wants
            .into_iter()
            .filter(|w| !self.answer().got().iter().any(|(had, _)| had == w))
            .filter(|w| !self.asked_for.contains(w))
            .collect();
        let (may, not): (Vec<_>, Vec<_>) = wants
            .into_iter()
            .partition(|w| self.may_leave(&w.told()).is_ok());
        for want in not {
            self.state.answer.take_in(want, Got::Nothing);
        }
        if may.is_empty() {
            return;
        }
        self.asked_for.extend(may.iter().cloned());
        let (host, key) = (self.host.clone(), self.key());
        self.work.known.spawn(async move {
            let got = host.know(key, may.clone()).await;
            let nothing = std::iter::repeat_with(|| Got::Nothing);
            let got = got.into_iter().chain(nothing);
            may.into_iter().zip(got).collect()
        });
    }

    pub(super) fn found_out(&mut self, all: Vec<(Want, Got)>) {
        let mut bare = vec![];
        for (want, got) in all {
            let is_shown = matches!(&got, Got::Thing(thing) if !thing.pictures.is_empty());
            if let Want::Thing { name, .. } = &want
                && !is_shown
            {
                bare.push(name.clone());
            }
            self.state.answer.take_in(want, got);
        }
        // The one they are to look at first comes before the others.
        bare.sort_by_key(|name| !self.is_first(name));
        for name in bare {
            self.look_for(name);
        }
        self.map_the_days();
        self.events.push(Event::Made);
    }

    /// Where the places of a day are is seen beside it, without anybody asking
    /// for a map. It needs to be known of two of them at least.
    fn map_the_days(&mut self) {
        let is_map = |what: &blocks::What| matches!(what, blocks::What::Map(_));
        let all = self.answer().made();
        if all.iter().any(|m| is_map(&m.what))
            || self.answer().planned().iter().any(|p| p.block == "map")
        {
            return;
        }
        let days = all.iter().find(|m| matches!(m.what, blocks::What::Days(_)));
        let Some(days) = days else { return };
        let map = blocks::Made::map_of(&days.id);
        let places = self.answer().board(false).places(&map);
        if places.iter().filter(|place| place.at.is_some()).count() > 1 {
            let _ = self.state.answer.put_up(map);
        }
    }

    /// Whether this one stands large, before others it was chosen from.
    fn is_first(&self, name: &str) -> bool {
        let mut made = self.answer().made().iter();
        made.any(|made| match &made.what {
            blocks::What::Choose(choose) => {
                let first = choose.items.get(choose.taken);
                first.is_some_and(|item| item.is().name == name)
            }
            blocks::What::Thing(one) => one.item.is().name == name,
            _ => false,
        })
    }

    /// Looks for how a thing looks by its name, where it stands to be seen
    /// and nobody who knows of it has a picture. Each comes by itself. It is
    /// the person's own engine that is asked, so it is asked seldom, and the
    /// last time is for one that stands large.
    fn look_for(&mut self, name: String) {
        const MOST: usize = 3;
        let stands = |made: &blocks::Made| {
            let is_seen = !matches!(made.what, blocks::What::Costs(_));
            is_seen && made.items().iter().any(|item| item.is().name == name)
        };
        let is_look = |want: &&Want| matches!(want, Want::Picture { .. });
        let had = self.asked_for.iter().filter(is_look).count();
        let looks = had < MOST - usize::from(!self.is_first(&name))
            && self.answer().made().iter().any(stands)
            && !self.is_shown_by_a_page(&name);
        let want = Want::Picture { name };
        match looks {
            true => self.find_out(vec![want]),
            false => self.state.answer.take_in(want, Got::Nothing),
        }
    }

    /// What it came to in a few words, for wherever this work is only one of
    /// many: what is taken and what that costs. And where that can be seen.
    pub(super) fn came_to(&self) -> (Option<String>, Vec<ShownAt>) {
        const MOST: usize = 3;
        let board = self.answer().board(false);
        let mut made = self.answer().made().iter();
        let first = made.find(|made| !matches!(made.what, blocks::What::Control(_)));
        let item = first.and_then(|made| match &made.what {
            blocks::What::Choose(choose) => choose.items.get(choose.taken),
            blocks::What::Compare(compare) => compare.items.get(board.taken(made)?),
            blocks::What::Thing(one) => Some(&one.item),
            _ => None,
        });
        let Some(item) = item.map(blocks::Item::is) else {
            return (None, vec![]);
        };
        let line = match board.price(item).text() {
            Some(price) => format!("{}, {price}", item.name),
            None => item.name.clone(),
        };
        let page = |(url, _): &(String, String)| ShownAt {
            url: url.clone(),
            page: true,
        };
        let known = board
            .thing(item)
            .into_iter()
            .flat_map(|thing| &thing.pictures);
        let known = known.chain(board.seen(item)).map(|url| ShownAt {
            url: url.clone(),
            page: false,
        });
        let pages = self.pages_of(&item.name).filter_map(|s| s.page.as_ref());
        let shows = pages.map(page).chain(known).take(MOST).collect();
        (Some(line), shows)
    }

    /// The pages with a picture that are about this thing and none beside it.
    fn pages_of(&self, name: &str) -> impl Iterator<Item = &Source> {
        let items = self.answer().made().iter().flat_map(|made| made.items());
        let others: Vec<_> = items.map(|item| item.is().name.clone()).collect();
        let name = name.to_owned();
        let is_other = move |title: &str| {
            let mut others = others.iter().filter(|other| !blocks::about(other, &name));
            others.any(|other| blocks::about(title, other)) || !blocks::about(title, &name)
        };
        let pages = self.state.sources.iter().filter(|s| s.pictured());
        pages.filter(move |s| s.page.as_ref().is_some_and(|(_, title)| !is_other(title)))
    }

    /// Whether a page that is about this thing and none beside it shows it.
    fn is_shown_by_a_page(&self, name: &str) -> bool {
        self.pages_of(name).next().is_some()
    }

    /// Takes in what is still on its way, and goes on without the rest.
    pub(super) async fn all_found_out(&mut self) {
        let until = tokio::time::Instant::now() + REST;
        while let Ok(Some(all)) = tokio::time::timeout_at(until, self.work.known.join_next()).await
        {
            if let Ok(all) = all {
                self.found_out(all);
            }
        }
        self.state.answer.drop_loose_controls();
        self.state.answer.plan(vec![]);
        self.prefer_seen();
    }

    /// One that nobody can show does not stand large where another can be
    /// seen, unless the sentence over them is about it.
    fn prefer_seen(&mut self) {
        let (blocks, sources) = (self.answer().blocks(), &self.state.sources);
        let layout = answer::layout::Layout::of(blocks, sources, &self.state.request.words);
        let head = layout.head.unwrap_or_default();
        let board = self.answer().board(false);
        let is_seen = |item: &blocks::Item| {
            let known = board.thing(item).is_some_and(|t| !t.pictures.is_empty());
            known || !board.seen(item).is_empty() || self.is_shown_by_a_page(&item.name)
        };
        let has_price = |item: &blocks::Item| board.price(item) != blocks::Cell::None;
        let better = |made: &blocks::Made| {
            let blocks::What::Choose(choose) = &made.what else {
                return None;
            };
            let first = choose.items.get(choose.taken)?.is();
            if is_seen(first) || blocks::about(&head, &first.name) {
                return None;
            }
            let mut all = choose.items.iter().map(blocks::Item::is);
            let other = all.position(|item| is_seen(item) && has_price(item) >= has_price(first));
            Some((made.id.clone(), other?))
        };
        let better: Vec<_> = self.answer().made().iter().filter_map(better).collect();
        for (id, at) in better {
            self.state.answer.take(&id, at);
        }
    }

    /// What they speak, as far as they said it.
    pub(super) fn spoken(&self) -> Option<Spoken> {
        let said = self.state.corrections.iter().rev();
        let mut said = said.chain(std::iter::once(&self.state.request.words));
        let before = || {
            let mut asked = self.state.sources.iter().rev();
            asked.find_map(|s| {
                let at = s.text.rfind(ASKED)? + ASKED.len();
                spoken::language(s.text[at..].lines().next()?)
            })
        };
        let own = || sys_locale::get_locale().and_then(|l| spoken::of_locale(&l));
        said.find_map(|words| spoken::language(words))
            .or_else(before)
            .or_else(own)
    }

    /// What is wrong with words in another language than theirs. The pages
    /// are often in another one, and whoever read them goes on in it.
    pub(super) fn other_language(&mut self, words: &str) -> Option<String> {
        const MOST: u8 = 2;
        let is = spoken::language(words)?;
        let theirs = self.spoken().filter(|theirs| theirs.code != is.code)?;
        self.translated += 1;
        (self.translated <= MOST).then(|| {
            format!(
                "That is in {}, and they wrote in {}. Every word of yours in {}, also the names of facts; only names of things stay as their makers write them.",
                is.name, theirs.name, theirs.name
            )
        })
    }

    /// What it has before it after it read: what stands, and whose words it is
    /// to write in, for the pages are often in another language than theirs.
    pub(super) fn what_now(&self) -> String {
        let stands: Vec<_> = self.answer().made().iter().map(|m| &*m.id).collect();
        let stands = match stands.is_empty() {
            true => "Nothing stands on the canvas yet.".into(),
            false => format!("On the canvas stand: {}.", stands.join(", ")),
        };
        let still = self.answer().planned().iter();
        let still = still.map(|p| format!("{} ({}, “{}”)", p.id, p.block, p.title));
        let still: Vec<_> = still.collect();
        let still = match still.is_empty() {
            true => String::new(),
            false => format!(" They see places kept for: {}.", still.join(", ")),
        };
        let language = self.spoken().map_or(String::new(), |theirs| {
            format!(
                " They write in {}: so is every word of yours, whatever these pages are in.",
                theirs.name
            )
        });
        format!(
            "{stands}{still} Put up now, all in one turn, every part these pages give what it needs, and after them only the searches whose outcome would change one.{language}"
        )
    }

    /// The words over the blocks, and nothing beyond them.
    pub(super) fn over_blocks(&self, text: &str) -> String {
        // One that was told so and wrote a page all the same is cut to this.
        let long = self.shortened && text.len() > 700 && self.builds();
        match self.has_made() || long {
            true => without_the_canvas(&over(text), &self.state.words()),
            false => text.to_owned(),
        }
    }

    /// What each block comes to, for the writer.
    pub(super) fn sums(&self) -> String {
        let board = self.answer().board(false);
        let sums = self.answer().made().iter();
        let sums = sums.filter_map(|m| Some(format!("{}: {}", m.id, board.sum_of(m)?)));
        let sums: Vec<_> = sums.collect();
        match sums.is_empty() {
            true => "nothing adds up in them".into(),
            false => sums.join("; "),
        }
    }

    /// Figures over the blocks that neither stand in them nor on a page.
    pub(super) fn made_up(&self, text: &str) -> Vec<String> {
        made_up(
            self.answer(),
            &self.state.sources,
            &self.state.words(),
            text,
        )
    }
}

/// The sentence over the parts and what is said under it, out of all that
/// was written for it.
pub(super) fn over(text: &str) -> String {
    let mut lines = text.lines().map(str::trim).filter(|l| !l.is_empty());
    let taken = lines.clone().find(|l| l.starts_with("by:"));
    let mut lines = lines
        .by_ref()
        .filter(|l| !l.starts_with("by:") && !l.starts_with(['|', '`', '>', '!', '-', '*']));
    let Some(first) = lines.next() else {
        return String::new();
    };
    let head = first.trim_start_matches('#').trim();
    let (head, rest) = match first.starts_with('#') {
        true => (head, ""),
        // It forgot to say which one is the sentence.
        false => sentence(head),
    };
    let mut out = format!("# {}", within(head, HEAD));
    let under = lines.find(|l| !l.starts_with('#')).unwrap_or(rest);
    if !under.is_empty() {
        out.push_str("\n\n");
        out.push_str(&within(under, WHY));
    }
    if let Some(taken) = taken {
        out.push_str("\n\n");
        out.push_str(taken);
    }
    out
}

/// Nobody speaks of what the answer stands on: "the canvas shows both".
fn without_the_canvas(text: &str, asked: &str) -> String {
    const IT: [&str; 4] = ["canvas", "leinwand", "płótn", "полотн"];
    let speaks = |text: &str| {
        let text = text.to_lowercase();
        IT.iter().any(|it| text.contains(it))
    };
    if speaks(asked) || !speaks(text) {
        return text.to_owned();
    }
    let line = |line: &str| {
        if line.starts_with('#') {
            return line.to_owned();
        }
        let sentences = line.split_inclusive(". ").filter(|s| !speaks(s));
        sentences.collect::<String>().trim_end().to_owned()
    };
    text.lines()
        .map(line)
        .collect::<Vec<_>>()
        .join("\n")
        .trim_end()
        .to_owned()
}

/// Figures over the parts that neither stand in them nor on a page.
pub(super) fn made_up(answer: &Answer, sources: &[Source], words: &str, text: &str) -> Vec<String> {
    let shown = answer.board(false).says();
    let plain = [plainly(&shown), plainly(words)];
    let said = |figure: &str| {
        let alone = plainly(figure);
        let there = |all: &String| {
            all.split_whitespace()
                .any(|w| figures_of(w) == figures_of(&alone))
        };
        (!figures_of(&alone).is_empty() && plain.iter().any(there))
            || contains_value(&shown, figure)
            || contains_value(words, figure)
            || (sources.iter()).any(|s| contains_value(&s.text, figure))
    };
    let line = text.lines().filter(|l| !l.starts_with("by:"));
    let parts = line.flat_map(|l| l.split_whitespace());
    let figure = |w: &str| {
        let w = w.trim_matches(|c: char| !c.is_alphanumeric() && !"€$£%°".contains(c));
        // One or two of something is counted at a glance.
        (w.chars().filter(char::is_ascii_digit).count() > 1).then(|| w.to_owned())
    };
    let mut out: Vec<_> = parts.filter_map(figure).filter(|f| !said(f)).collect();
    out.dedup();
    out
}

/// Without what only sets the thousands apart: "1,500 zł" and "1 500" are
/// both "1500".
fn plainly(text: &str) -> String {
    let all: Vec<char> = text.chars().collect();
    let digit = |at: usize| all.get(at).is_some_and(char::is_ascii_digit);
    let apart = |at: usize| {
        matches!(all[at], ',' | '.' | ' ' | '\u{a0}' | '\u{202f}' | '\'')
            && at > 0
            && digit(at - 1)
            && (1..=3).all(|n| digit(at + n))
            && !digit(at + 4)
    };
    let kept = (0..all.len()).filter(|at| !apart(*at));
    kept.map(|at| all[at]).collect()
}

fn figures_of(word: &str) -> String {
    let figure = |c: &char| c.is_ascii_digit() || matches!(c, '.' | ',');
    let figures: String = word.chars().filter(figure).collect();
    figures.trim_matches(['.', ',']).to_owned()
}

/// The first sentence, and what follows it.
fn sentence(text: &str) -> (&str, &str) {
    let end = text
        .match_indices(['.', '!', '?'])
        .map(|(at, _)| at + 1)
        .find(|at| text[*at..].starts_with(' '));
    match end {
        Some(at) => (text[..at].trim_end_matches('.'), text[at..].trim()),
        None => (text, ""),
    }
}

/// As many whole sentences as fit, or the first one cut at a word.
fn within(text: &str, most: usize) -> String {
    if text.len() <= most {
        return text.to_owned();
    }
    let cut = truncate(text, most).0;
    let whole = cut.rmatch_indices(['.', '!', '?']).find(|(at, _)| {
        let next = text[at + 1..].chars().next();
        next.is_none_or(char::is_whitespace)
    });
    match whole {
        Some((at, _)) if at > most / 3 => cut[..=at].to_owned(),
        _ => format!("{}…", &cut[..cut.rfind(' ').unwrap_or(cut.len())]),
    }
}
