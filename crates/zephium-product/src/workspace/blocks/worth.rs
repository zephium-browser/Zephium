//! What of a part is worth standing. A canvas full of sentences is a text
//! cut into boxes, so what cannot be looked at, counted or followed is sent
//! back to whoever put it up, with what to do in its place.

use super::*;

/// Longer, and without a figure in it, a value is what somebody thinks.
const VALUE: usize = 32;
/// What one reads of a step beside what to do.
const HOW: usize = 200;
/// What a price is for, beside it.
const PER: usize = 28;

/// The beginnings of its words, which stand for their other forms.
pub(super) fn stems(text: &str) -> std::collections::HashSet<String> {
    let words = text.split(|c: char| !c.is_alphanumeric());
    let words = words.filter(|w| w.chars().count() > 3);
    let stem = |w: &str| w.to_lowercase().chars().take(5).collect();
    words.map(stem).collect()
}

/// A name as it is written in an address: "Oceanário" is "oceanario".
pub(in crate::workspace) fn spelled(name: &str) -> String {
    let name = name.to_lowercase();
    let letters = name.chars().filter(|c| c.is_alphanumeric());
    letters.map(want::bare).collect()
}

/// What is called one thing now and was called another before: "Yearly cost"
/// is "Annual price" where it says the same of one of them, and "Family
/// sharing" is "Sharing".
pub(in crate::workspace) struct Calls(Vec<(String, String)>);

impl Calls {
    pub fn of(now: &[Item], had: &[Item]) -> Self {
        let mut out: Vec<(String, String)> = vec![];
        for (name, said) in had.iter().flat_map(|item| &item.facts) {
            let here = now.iter().flat_map(|item| &item.facts);
            let is_it = |(other, says): &&(String, Value)| {
                let words = [said, says].map(|value| key(value.words()));
                let same = !words[0].is_empty() && words[0] == words[1];
                !stems(name).is_disjoint(&stems(other)) || same
            };
            let exact = here.clone().any(|(other, _)| key(other) == key(name));
            if exact || out.iter().any(|(had, _)| had == name) {
                continue;
            }
            if let Some((other, _)) = here.clone().find(is_it) {
                out.push((name.clone(), other.clone()));
            }
        }
        Self(out)
    }

    pub fn now(&self, name: &str) -> String {
        let all = self.0.iter();
        let now = all.clone().find(|(had, _)| had == name);
        now.map_or(name, |(_, now)| now).to_owned()
    }
}

/// Whether a reason is that it costs less than another.
pub(super) fn is_for_money(why: &str) -> bool {
    const LESS: &str =
        "cheap inexpens tańs najtań oszczęd günstiger günstigst billig sparen spart \
        économ économ moins-cher barat ahorr econom risparm дешев эконом заощад";
    const SAID: [&str; 12] = [
        "costs less",
        "less money",
        "leaves money",
        "leaves more",
        "saves money",
        "lower price",
        "lowest price",
        "kosztuje mniej",
        "zostaje na",
        "kostet weniger",
        "coûte moins",
        "cuesta menos",
    ];
    let why = why.to_lowercase();
    let begins = |word: &str| LESS.split_whitespace().any(|stem| word.starts_with(stem));
    why.split(|c: char| !c.is_alphanumeric()).any(begins)
        || SAID.iter().any(|said| why.contains(said))
}

/// How somebody says it who tells another what it is: without the word that
/// sends them to take it.
pub(super) fn said_plainly(why: &mut String) {
    const SENDS: [&str; 12] = [
        "choose it for ",
        "choose this for ",
        "choose for ",
        "choose ",
        "pick it for ",
        "pick for ",
        "pick this for ",
        "take it for ",
        "take for ",
        "go for ",
        "best for ",
        "opt for ",
    ];
    // "Choose it if you cook" says for whom, and stays.
    let sends = SENDS
        .iter()
        .filter(|begins| why.to_lowercase().starts_with(**begins));
    let Some(begins) = sends.max_by_key(|begins| begins.len()) else {
        return;
    };
    let rest = why[begins.len()..].trim();
    let rest = rest
        .strip_suffix(" instead.")
        .or(rest.strip_suffix(" instead"))
        .unwrap_or(rest);
    let mut letters = rest.chars();
    let whole = ["it ", "this ", "if "]
        .iter()
        .any(|word| rest.starts_with(word));
    if let Some(first) = letters.next().filter(|_| !whole) {
        *why = first.to_uppercase().chain(letters).collect();
    }
}

/// What a thing is called without its colour, its size or where it is sold.
fn plain_name(name: &str) -> String {
    let ends = [" — ", " – ", " - ", " (", ", ", " / "];
    let end = ends.iter().filter_map(|e| name.find(e)).min();
    key(&name[..end.unwrap_or(name.len())])
}

/// A time of the day, and not what somebody says about one.
fn clock(text: &str) -> bool {
    let bytes = text.as_bytes();
    let at = text.find([':', '.', 'h']);
    text.len() <= 12
        && at.is_some_and(|at| {
            let digit = |at: usize| bytes.get(at).is_some_and(u8::is_ascii_digit);
            at > 0 && digit(at - 1) && digit(at + 1) && digit(at + 2)
        })
}

fn figures(text: &str) -> bool {
    text.chars().any(|c| c.is_ascii_digit())
}

/// Whole sentences of it, as many as fit.
fn short(text: &mut String, most: usize) {
    if text.len() <= most {
        return;
    }
    let cut = truncate(text, most).0;
    let ends = cut.rmatch_indices(['.', '!', '?', ';']).map(|(at, _)| at);
    let whole = ends
        .filter(|at| {
            text[at + 1..]
                .chars()
                .next()
                .is_none_or(char::is_whitespace)
        })
        .find(|at| *at > most / 4);
    let word = cut.rfind(' ').unwrap_or(cut.len());
    *text = match whole {
        Some(at) => format!("{}.", &cut[..at]),
        None => format!("{}…", cut[..word].trim_end_matches([',', ';', '.'])),
    };
}

impl Made {
    /// Takes out what is not worth its place, or says why nothing is left.
    pub(super) fn worth(&mut self, seen: &Evidence) -> std::result::Result<(), String> {
        // The same thing in another colour is no other choice.
        if let What::Choose(Choose { items, .. }) | What::Compare(Compare { items, .. }) =
            &mut self.what
        {
            let kinds = items.iter().map(|i| plain_name(&i.name));
            let kinds: std::collections::HashSet<_> = kinds.collect();
            if kinds.len() < items.len() && kinds.len() > 1 {
                let mut had = std::collections::HashSet::new();
                items.retain(|item| {
                    let is_new = had.insert(plain_name(&item.name));
                    if !is_new {
                        seen.note(format!(
                            "{}: left out, for it stands there already",
                            item.name
                        ));
                    }
                    is_new
                });
            } else if kinds.len() < items.len() {
                return Err("Two of them are the same thing. Give them others they could take instead, that differ in what matters to them; if only one is right, put it up alone as a thing.".into());
            }
        }
        match &mut self.what {
            What::Thing(one) => {
                // A name and an opinion, and nothing one could look at, buy
                // or go to.
                let item = &one.item;
                let is_bare = item.price.is_empty() && item.facts.is_empty();
                if is_bare && item.kind.unwrap_or_default() == Kind::Thing {
                    return Err("There is nothing in that to look at or to act on. Say which one it is, what it costs or what it can do; if it only means something for a thing that stands there already, it belongs to the facts of that one. Otherwise leave it out: one good part is enough.".into());
                }
            }
            What::Costs(costs) => {
                costs.items.retain(|item| {
                    let priced = !item.price.is_empty();
                    if !priced {
                        seen.note(format!("{}: left out, for it has no amount. A page may give it for other days or as what it usually costs: that counts, named for what it is", item.name));
                    }
                    priced
                });
                if costs.items.len() < 2 {
                    return Err("One amount adds up to nothing. Put up all that belongs to the sum: what a page gives for other days, from a price on or as usual counts too, named for what it is, and small things you set aside yourself.".into());
                }
            }
            What::Compare(compare) => {
                for item in &mut compare.items {
                    let name = item.name.clone();
                    item.facts.retain(|(what, value)| {
                        let prose = matches!(value, Value::Said { text, .. }
                            if text.chars().count() > VALUE && !figures(text));
                        if prose {
                            seen.note(format!("{name}, {what}: left out, for it is a sentence and nothing one can hold against another"));
                        }
                        !prose
                    });
                }
                let items = &compare.items;
                compare.by.retain(|measure| {
                    let called = key(&measure.name);
                    let own = |item: &Item| {
                        let mut facts = item.facts.iter();
                        facts.any(|(what, v)| key(what) == called && !v.is_empty())
                            || called == "rating" && !item.rating.is_empty()
                    };
                    if !measure.value.is_empty() || called == "price" {
                        return true;
                    }
                    let without: Vec<_> = items.iter().filter(|item| !own(item)).collect();
                    // A mark that its page does not say was told of already.
                    if called != "rating" && !without.is_empty() && without.len() < items.len() {
                        let names: Vec<_> = without.iter().map(|item| item.name.as_str()).collect();
                        seen.note(format!(
                            "{}: nothing is said of {}. Say it of each, or leave the measure out",
                            measure.name,
                            names.join(", ")
                        ));
                    }
                    without.len() < items.len()
                });
                // What is the same for all of them settles nothing.
                let items = &compare.items;
                let same = |measure: &Measure| {
                    let called = key(&measure.name);
                    let said = |item: &Item| {
                        let mut facts = item.facts.iter().filter(|(what, _)| key(what) == called);
                        facts.next().map(|(_, value)| value.words().to_owned())
                    };
                    let first = said(&items[0]);
                    first.as_ref().is_some_and(|said| !said.is_empty())
                        && items.iter().all(|item| said(item) == first)
                };
                if compare.by.iter().any(|m| !same(m)) {
                    compare.by.retain(|m| {
                        if same(m) {
                            seen.note(format!("{}: left out, for it is the same for all", m.name));
                        }
                        !same(m)
                    });
                }
                if compare.by.is_empty() && compare.then.from.is_empty() {
                    return Err("Nothing here is measured, counted or priced. Compare what stands as a figure or in one or two words, work out for each what it comes to with the figures you read, or show how they differ in another part.".into());
                }
            }
            What::Choose(choose) => {
                if choose.items.len() < 2 {
                    return Err("That leaves one, and nothing to choose between. Of each other one say what would make somebody take it instead and what it costs today, from a page; if there is none, put up the one alone as a thing, with the same facts.".into());
                }
                let per = choose.per.split([',', ';', '(', '—']).next();
                choose.per = per.unwrap_or_default().trim().to_owned();
                short(&mut choose.per, PER);
            }
            What::Works(works) => {
                short(&mut works.example, HOW);
                let held = works.steps.iter().filter(|s| !s.holds.trim().is_empty());
                if works.steps.len() < 3 || held.count() * 2 < works.steps.len() {
                    return Err("Nobody can follow that yet. Take one real case through it: steps, each at a part or \"a > b\", and in holds what is there at that moment, word for word or number for number, as it changes from one to the next.".into());
                }
            }
            What::Journey(journey) => {
                journey.ways.retain(|way| {
                    let timed = |leg: &Leg| clock(leg.leaves.words()) && clock(leg.lands.words());
                    let timed = way.legs.iter().all(timed);
                    if !timed {
                        seen.note(format!(
                            "{}: left out, for a ticket has the times at which it leaves and lands",
                            way.by
                        ));
                    }
                    timed
                });
                if journey.ways.is_empty() {
                    return Err("No page you read has a time for these. Then it is no ticket: what the way costs is an amount of the whole, and how long it takes and how often it goes a fact beside it. Leave this part out, or look up one real departure.".into());
                }
            }
            What::Steps(steps) => {
                (steps.steps.iter_mut()).for_each(|step| short(&mut step.how, HOW));
            }
            _ => {}
        }
        Ok(())
    }
}

impl Made {
    /// What it shows that can be told apart: names and figures, without the
    /// words around them.
    fn stands_for(&self) -> String {
        let mut out = vec![];
        let mut add = |value: &Value| {
            if let Ok(value) = serde_json::to_string(value) {
                let figures = value.chars().filter(char::is_ascii_digit);
                out.push(match value.contains("\"sum\"") {
                    true => value,
                    false => figures.collect(),
                });
            }
        };
        for item in self.items().iter().flat_map(Item::all) {
            add(&item.price);
            add(&item.count);
            item.facts.iter().for_each(|(_, value)| add(value));
        }
        for item in self.items().iter().flat_map(Item::all) {
            out.push(item.name.clone());
        }
        if let What::Days(days) = &self.what {
            let stops = days.days.iter().flat_map(|d| &d.stops);
            out.extend(stops.map(|s| s.name.clone()));
        }
        out.join("\n")
    }

    /// Which of the things in it a sentence speaks of first. Several of them
    /// share words, such as their maker or their town, and those say nothing.
    pub(in crate::workspace) fn named_in(&self, says: &str) -> Option<usize> {
        const STEM: usize = 5;
        let words = |text: &str| -> Vec<String> {
            let words = text.split(|c: char| !c.is_alphanumeric());
            let stem = |word: &str| match word.bytes().any(|b| b.is_ascii_digit()) {
                true => spelled(word),
                false => spelled(word).chars().take(STEM).collect(),
            };
            words.filter(|w| !w.is_empty()).map(stem).collect()
        };
        let says = words(says);
        let names = self.items().iter().map(|item| words(&item.is().name));
        let names: Vec<_> = names.collect();
        let at = |n: usize| {
            let others = || {
                names
                    .iter()
                    .enumerate()
                    .filter(move |(other, _)| *other != n)
            };
            let own = names[n].iter().filter(|word| {
                let is_shared = others().any(|(_, other)| other.contains(word));
                !is_shared && (word.chars().count() > 2 || word.bytes().any(|b| b.is_ascii_digit()))
            });
            let own: Vec<_> = own.collect();
            if own.is_empty() {
                // "iPhone 17" beside "iPhone 17 Pro": by all of it.
                let long = names[n].len().max(1);
                return says.windows(long).position(|part| part == names[n]);
            }
            // Its name begins before the word that is its own.
            let at = says.iter().position(|word| own.contains(&word))?;
            let before = says[..at].iter().rev();
            Some(at - before.take_while(|word| names[n].contains(word)).count())
        };
        let named = (0..names.len()).filter_map(|n| Some((at(n)?, names[n].len(), n)));
        // Where two begin alike, the longer name is the one that is meant.
        let first = named.min_by_key(|(at, length, _)| (*at, std::cmp::Reverse(*length)));
        first.map(|(_, _, n)| n)
    }

    /// What this has to do with things that stand on the canvas from before:
    /// they are not put up again. How they differ in something new is told
    /// without showing them once more.
    pub(in crate::workspace) fn after(&mut self, before: &[Made]) -> Option<String> {
        const ALONE: &str = "Those stand on their canvas from before, and stay there. What they ask now is something new: put up what is different because of it, by its own name and with its own picture, such as where they would go or what they would take then. How these differ in one more thing is a compare with nothing but that.";
        let names = |made: &Made| -> Vec<String> {
            let all = made.items().iter().map(|item| plain_name(&item.is().name));
            all.collect()
        };
        let own = names(self);
        let is_there = |had: &&Made| {
            let had = names(had);
            own.len() > 1 && own.iter().all(|name| had.contains(name))
        };
        let had = before.iter().find(is_there)?;
        let compare = match &mut self.what {
            What::Compare(compare) => compare,
            What::Choose(_) => return Some(ALONE.into()),
            _ => return None,
        };
        let told: Vec<_> = had.items().iter().flat_map(|item| &item.facts).collect();
        let is_new = |measure: &Measure| {
            let called = key(&measure.name);
            called != "price" && !told.iter().any(|(name, _)| key(name) == called)
        };
        if !compare.by.iter().any(is_new) {
            return Some(ALONE.into());
        }
        compare.by.retain(is_new);
        compare.known = true;
        None
    }

    /// Whether `new` in its place would show the same.
    pub(in crate::workspace) fn same_as(&self, new: &Made) -> bool {
        let told = matches!(
            self.what,
            What::Choose(_) | What::Set(_) | What::Costs(_) | What::Compare(_) | What::Days(_)
        );
        told && self.id == new.id
            && self.what.name() == new.what.name()
            && self.stands_for() == new.stands_for()
    }

    fn then(&mut self) -> Option<(&[Item], &mut Then)> {
        match &mut self.what {
            What::Choose(choose) => Some((&choose.items, &mut choose.then)),
            What::Compare(compare) => Some((&compare.items, &mut compare.then)),
            _ => None,
        }
    }

    /// Whether this place is one of those that are chosen from here.
    pub(in crate::workspace) fn holds_place(&self, place: &str) -> bool {
        let items = match &self.what {
            What::Choose(choose) => &choose.items,
            What::Compare(compare) => &compare.items,
            _ => return false,
        };
        items.len() > 1
            && (items.iter()).any(|item| item.kind == Some(Kind::Place) && about(place, &item.name))
    }

    /// They are there on these days. `false` where that was known.
    pub(in crate::workspace) fn days_at(&mut self, from: &str, to: &str) -> bool {
        let Some((_, then)) = self.then() else {
            return false;
        };
        let days = Then {
            from: from.to_owned(),
            to: to.to_owned(),
        };
        std::mem::replace(then, days.clone()) != days
    }

    /// Somebody who asks of places in a month is there in its middle, as far
    /// as the weather goes.
    pub(in crate::workspace) fn in_month(&mut self, days: &Then) {
        let is_place = |item: &Item| item.kind == Some(Kind::Place);
        if let Some((items, then)) = self.then()
            && then.from.is_empty()
            && items.len() > 1
            && items.iter().all(is_place)
        {
            then.clone_from(days);
        }
    }

    /// Takes over the days that were said of these places before, and names
    /// the part that said them of one alone, which has to go.
    pub(in crate::workspace) fn take_days(&mut self, others: &[Made]) -> Option<String> {
        let id = self.id.clone();
        let had = others.iter().filter(|other| other.id == id);
        let had = had.filter_map(|other| match &other.what {
            What::Choose(choose) => Some(choose.then.clone()),
            What::Compare(compare) => Some(compare.then.clone()),
            _ => None,
        });
        let had = had.into_iter().find(|then| !then.from.is_empty());
        let alone = others.iter().find_map(|other| match &other.what {
            What::Weather(sky) if self.holds_place(&sky.place) => {
                let days = Then {
                    from: sky.from.clone(),
                    to: sky.to.clone(),
                };
                Some((other.id.clone(), days))
            }
            _ => None,
        });
        let (_, then) = self.then()?;
        let (over, days) = alone.map_or((None, None), |(id, days)| (Some(id), Some(days)));
        if then.from.is_empty()
            && let Some(days) = had.or(days)
        {
            *then = days;
        }
        over
    }

    /// Sums that name the one that is taken follow whichever is taken.
    pub(in crate::workspace) fn follow(&mut self, others: &[Made]) {
        for other in others {
            let taken = match &other.what {
                What::Choose(choose) => choose.items.get(choose.taken),
                What::Compare(of) => of.items.iter().find(|i| key(&i.id) == key(&of.take)),
                _ => None,
            };
            let Some(taken) = taken.filter(|i| !i.id.is_empty()) else {
                continue;
            };
            let (from, to) = (format!("{}.", key(&taken.id)), format!("{}.", other.id));
            let is = |c: char| c.is_alphanumeric() || c == '_' || c == '.';
            for item in self.items_mut() {
                let Value::Sum { sum, .. } = &mut item.price else {
                    continue;
                };
                let mut at = 0;
                while let Some(n) = sum[at..].find(&from).map(|n| n + at) {
                    let alone = !sum[..n].chars().next_back().is_some_and(is);
                    if alone {
                        sum.replace_range(n..n + from.len(), &to);
                        // It is no longer the name of one of them alone.
                        item.name = item.name.replace(&taken.name, &other.title);
                    }
                    at = n + 1;
                }
            }
        }
    }

    /// What of it whoever put it up says in their own words. Names, and what
    /// stands on a page, are in whatever language they are.
    pub(in crate::workspace) fn own_words(&self) -> String {
        let mut out = vec![self.title.as_str()];
        for item in self.items().iter().flat_map(Item::all) {
            out.extend([item.why.as_str(), item.role.as_str()]);
            out.extend(item.facts.iter().map(|(name, _)| name.as_str()));
        }
        match &self.what {
            What::Compare(compare) => out.extend(compare.by.iter().map(|m| m.name.as_str())),
            What::Control(control) => out.push(&control.says),
            What::Due(due) => {
                out.push(&due.says);
                for falls in &due.then {
                    out.extend([falls.name.as_str(), &falls.note]);
                }
            }
            What::Days(days) => {
                for day in &days.days {
                    out.extend([day.name.as_str(), day.about.as_str()]);
                    out.extend(day.stops.iter().map(|s| s.why.as_str()));
                }
            }
            What::Works(works) => {
                out.extend(works.parts.iter().flat_map(|p| [p.what.as_str(), &p.more]));
                out.extend(works.steps.iter().map(|s| s.says.as_str()));
            }
            What::FindOut(find) => {
                out.extend(
                    find.questions
                        .iter()
                        .flat_map(|q| [q.asks.as_str(), &q.how]),
                );
                out.extend(find.ends.iter().flat_map(|e| [e.says.as_str(), &e.does]));
            }
            What::Steps(steps) => {
                out.extend(steps.steps.iter().flat_map(|s| [s.does.as_str(), &s.how]));
            }
            _ => {}
        }
        out.join("\n")
    }

    /// Why this would only say once more what another part says already.
    pub(in crate::workspace) fn again(&self, others: &[Made]) -> Option<String> {
        let plain = |s: &str| s.to_lowercase();
        let alike = |a: &str, b: &str| {
            let (a, b) = (plain(a), plain(b));
            a.contains(&b) || b.contains(&a)
        };
        let shows = |m: &&Made| matches!(m.what, What::Choose(_) | What::Compare(_));
        let others = others.iter().filter(|m| m.id != self.id).filter(shows);
        let twice = |other: &&Made| match &self.what {
            What::Choose(_) | What::Compare(_) => {
                let there = |item: &&Item| other.items().iter().any(|o| alike(&o.name, &item.name));
                self.items().iter().filter(there).count() > 1
            }
            What::Chart(chart) => chart.rows.iter().all(|row| {
                let mut items = other.items().iter();
                let price = |o: &Item| {
                    let (a, b) = (o.price.words(), row.value.words());
                    figure(a).is_some() && figure(a) == figure(b)
                };
                items.any(|o| alike(&o.name, &row.name) && price(o))
            }),
            _ => false,
        };
        let other = others.into_iter().find(twice)?;
        Some(format!("Those stand in {} already. What sets them apart belongs to their facts there: put {} up again with it, or leave this one out.", other.id, other.id))
    }
}

/// A part that is still to come, as it was announced at the beginning.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Planned {
    pub id: String,
    /// The function that will put it up.
    #[serde(alias = "part", alias = "kind", alias = "type")]
    pub block: String,
    pub title: String,
    pub of: String,
}

/// How a piece of work begins: what is going to stand there, so that somebody
/// sees what they will get before the first page is read, and everything that
/// is looked up for it, at once.
pub fn begin() -> ToolSpec {
    use serde_json::json;
    let names: Vec<_> = tools::tools().iter().map(|t| t.name).collect();
    ToolSpec {
        name: "begin",
        description: "Your first call, for whatever is more than one line or a text: the parts they will get, one to three, what they came for first and a second only for what that can't show, and in the same call everything you look up for them. They see the places at once and each fills when you put it up under the same id. searches stays empty where you know it all. Where they go on from something that stands there, it stays as it is: only the one or two parts that come out different.".into(),
        schema: json!({
            "type":"object","additionalProperties":false,"required":["parts","searches"],
            "properties":{
            "needs":{"type":"array","maxItems":4,"items":{"type":"string"},"description":"Where something is chosen: what it hangs on for this person, two to four, each one to three words as they would say it themselves: \"Photos\", \"Easy to use\", \"Loud enough\", \"Weather in March\". First what they said, every device, person, place and limit they named among it, then what somebody who knows the field would ask them. Not what a shop lists. Look up exactly these: each thing you put up answers every one of them under this name"},
            "ways":{"type":"array","maxItems":3,"items":{"type":"string"},"description":"Where something is chosen or done: the ways there are to it, different in kind and not in brand, two to six words each, and first the one that fits everything they told you: \"Raised, loaded from the front\", \"Loaded from above\". Each of them has a search of its own, in the words of what one would take for it there. What stands there in the end is the best of the first, and beside it the best of another with what that one asks of them, never two of one kind"},
            "guide":{"type":"string","description":"The name of the guide this kind of work goes by, if one fits"},
            "searches":{"type":"array","maxItems":6,"items":{
                "type":"object","additionalProperties":false,"required":["query","step"],
                "properties":{
                    "query":{"type":"string","description":"One question in a few plain words, as people there type it: no quotes, no signs, no address"},
                    "step":{"type":"string","description":"What this one finds, in the language they wrote in, two to five words: \"What the law says\""},
                    "pages":{"type":"integer","minimum":1,"maximum":8}
                }
            }},
            "parts":{"type":"array","minItems":1,"maxItems":6,"items":{
                "type":"object","additionalProperties":false,"required":["id","block","title"],
                "properties":{
                    "id":{"type":"string","description":"The id it will have"},
                    "block":{"enum":names},
                    "title":{"type":"string","description":"What it will show, two to five words"},
                    "of":{"type":"string","description":"The id of the one it belongs to"}
                }
            }}}
        }),
    }
}

impl Planned {
    /// Those of an announcement that can stand.
    pub fn read(all: Vec<Self>) -> std::result::Result<Vec<Self>, String> {
        let mut out: Vec<Self> = vec![];
        for mut one in all.into_iter().take(6) {
            (one.id, one.of) = (key(&one.id), key(&one.of));
            short(&mut one.title, 48);
            // What is moved by hand is only seen beside what it moves.
            let seen = is_block(&one.block) && !matches!(&*one.block, "control" | "letter");
            if seen && !one.id.is_empty() && !out.iter().any(|o| o.id == one.id) {
                out.push(one);
            }
        }
        match out.is_empty() {
            true => Err("Nothing of it is one of the parts.".into()),
            false => Ok(out),
        }
    }
}

/// The month somebody names, as four days of its middle: "in march".
pub(in crate::workspace) fn month_meant(words: &str, today: jiff::civil::Date) -> Option<Then> {
    const NAMES: [&str; 12] = [
        "january januar styczeń styczniu stycznia janvier enero gennaio",
        "february februar luty lutym lutego février febrero febbraio",
        "march märz marzec marcu marca mars marzo",
        "april kwiecień kwietniu kwietnia avril abril aprile",
        "mai maj maju maja mayo maggio",
        "june juni czerwiec czerwcu czerwca juin junio giugno",
        "july juli lipiec lipcu lipca juillet julio luglio",
        "august sierpień sierpniu sierpnia août agosto",
        "september wrzesień wrześniu września septembre septiembre settembre",
        "october oktober październik październiku października octobre octubre ottobre",
        "november listopad listopadzie listopada novembre noviembre",
        "december dezember grudzień grudniu grudnia décembre diciembre dicembre",
    ];
    let words = words.to_lowercase();
    let mut words = words.split(|c: char| !c.is_alphanumeric());
    let mut before = "";
    let at = words.find_map(|word| {
        let is = |names: &&str| names.split(' ').any(|name| name == word);
        // "May" is a month only where something is in it.
        let is_may = word == "may" && matches!(before, "in" | "early" | "late" | "mid");
        before = word;
        match is_may {
            true => Some(4),
            false => NAMES.iter().position(is),
        }
    })?;
    let month = i8::try_from(at + 1).ok()?;
    let year = today.year() + i16::from(month < today.month());
    let day = |day: i8| jiff::civil::Date::new(year, month, day).ok();
    Some(Then {
        from: day(13)?.to_string(),
        to: day(16)?.to_string(),
    })
}

#[test]
fn a_month_is_known_by_its_name() {
    let today = jiff::civil::date(2027, 4, 2);
    let from = |words: &str| month_meant(words, today).map(|then| then.from);
    let next = Some("2028-03-13".to_owned());
    assert_eq!(
        from("compare lisbon and porto for a weekend in march"),
        next
    );
    assert_eq!(from("Lizbona czy Porto w marcu?"), next);
    assert_eq!(from("Rome in May").as_deref(), Some("2027-05-13"));
    assert_eq!(from("which may be warmer"), None);
}
