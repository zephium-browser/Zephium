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
        match &mut self.what {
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
                    };
                    !measure.value.is_empty() || called == "price" || items.iter().any(own)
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
                if compare.by.is_empty() {
                    return Err("Nothing here is measured, counted or priced. Compare what stands as a figure or in one or two words, work out for each what it comes to with the figures you read, or show how they differ in another part.".into());
                }
            }
            What::Choose(choose) => {
                let per = choose.per.split([',', ';', '(', '—']).next();
                choose.per = per.unwrap_or_default().trim().to_owned();
                short(&mut choose.per, PER);
                // The same thing in another colour is no other choice.
                let kinds = choose.items.iter().map(|i| plain_name(&i.name));
                let kinds: std::collections::HashSet<_> = kinds.collect();
                if kinds.len() < choose.items.len() {
                    return Err("Two of them are the same thing. Give them others they could take instead, that differ in what matters to them; if only one is right, put it up alone as a thing.".into());
                }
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

    /// Sums that name the one that is taken follow whichever is taken.
    pub(in crate::workspace) fn follow(&mut self, others: &[Made]) {
        for other in others {
            let What::Choose(choose) = &other.what else {
                continue;
            };
            let Some(taken) = choose.items.get(choose.taken).filter(|i| !i.id.is_empty()) else {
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
        description: "Your first call, for whatever is more than one line or a text: the parts they will get, one to five, what they came for first, and in the same call everything you look up for them. They see the places at once and each fills when you put it up under the same id. searches stays empty where you know it all. Where they go on from something that stands there, it stays as it is: only the one or two parts that come out different.".into(),
        schema: json!({
            "type":"object","additionalProperties":false,"required":["parts","searches"],
            "properties":{
            "guide":{"type":"string","description":"The name of the guide this kind of work goes by, if one fits"},
            "searches":{"type":"array","maxItems":6,"items":{
                "type":"object","additionalProperties":false,"required":["query"],
                "properties":{
                    "query":{"type":"string","description":"One question, a few plain words"},
                    "step":{"type":"string","description":"What this one finds, in their language, two to five words"},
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
