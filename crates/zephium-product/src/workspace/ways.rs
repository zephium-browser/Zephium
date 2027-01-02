//! The ways there are to what somebody wants, and what each of them takes: the
//! few things that have to be found before anybody could go it. Each is looked
//! for by itself, and the run keeps count of what is found and what is open.
use super::blocks::{key, short};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use zephium_core::ids::CardId;

/// More ways nobody weighs, and more things nobody waits for.
const WAYS: usize = 3;
const OF_ONE: usize = 4;
const IN_ALL: usize = 6;

/// What kind of thing has to be found.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Is {
    Buy,
    Price,
    Place,
    Day,
    Rule,
    Address,
    /// What somebody measured.
    #[default]
    #[serde(other)]
    Figure,
}

impl Is {
    /// It is only found with what it costs today.
    pub fn costs(self) -> bool {
        matches!(self, Self::Buy | Self::Price)
    }
}

/// A way as it was told.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Way {
    pub name: String,
    pub takes: Vec<Take>,
}

/// One thing a way takes. What stands for it on the canvas has its id.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Take {
    pub id: String,
    pub is: Is,
    pub what: String,
    /// The others it doesn't work without.
    pub needs: Vec<String>,
    pub find: String,
    /// The searches for it, and the results of them that were read.
    #[serde(skip)]
    pub searches: Vec<CardId>,
    #[serde(skip)]
    pub read: Vec<String>,
    /// What stood in the results by its name was opened.
    #[serde(skip)]
    pub opened: bool,
}

/// All ways of one piece of work. What two of them take stands there once.
#[derive(Clone, Debug, Default)]
pub struct Ways {
    pub all: Vec<(String, Vec<usize>)>,
    pub takes: Vec<Take>,
}

impl Ways {
    pub fn read(ways: Vec<Way>) -> Self {
        let mut out = Self::default();
        for mut way in ways.into_iter().take(WAYS) {
            short(&mut way.name, 64);
            let mut of = vec![];
            way.takes.truncate(OF_ONE);
            // What one of them doesn't work without is looked for as well.
            let named: Vec<_> = way.takes.iter().map(|take| key(&take.id)).collect();
            let needs = way.takes.iter().flat_map(|take| take.needs.clone());
            let needs: Vec<_> = needs.filter(|id| !named.contains(&key(id))).collect();
            way.takes.extend(needs.into_iter().map(|what| Take {
                id: key(&what),
                is: Is::Buy,
                find: what.replace('_', " "),
                what: what.replace('_', " "),
                ..Take::default()
            }));
            for mut take in way.takes {
                take.id = key(&take.id);
                short(&mut take.what, 64);
                if take.id.is_empty() {
                    take.id = key(&take.what);
                }
                if take.id.is_empty() {
                    continue;
                }
                let there = out.takes.iter().position(|had| had.id == take.id);
                let at = there.or_else(|| {
                    (out.takes.len() < IN_ALL).then(|| {
                        out.takes.push(take);
                        out.takes.len() - 1
                    })
                });
                of.extend(at.filter(|at| !of.contains(at)));
            }
            out.all.push((way.name, of));
        }
        out
    }

    /// The search for each of them, as it is called.
    pub fn searches(&self) -> Vec<Value> {
        // With many to look for, each has to do with fewer pages.
        let pages = if self.takes.len() > 3 { 2 } else { 3 };
        let sought = self
            .takes
            .iter()
            .filter(|take| !take.find.trim().is_empty());
        sought
            .map(|t| json!({"query":t.find,"step":t.what,"pages":pages,"of":t.id}))
            .collect()
    }

    pub fn take(&mut self, id: &str) -> Option<&mut Take> {
        let id = key(id);
        self.takes.iter_mut().find(|take| take.id == id)
    }

    /// The one way most of these things belong to, where there is just one.
    pub fn of(&self, ids: &[&str]) -> Option<usize> {
        let held = |takes: &Vec<usize>| {
            let is = |at: &&usize| ids.contains(&&*self.takes[**at].id);
            takes.iter().filter(is).count()
        };
        let held: Vec<_> = self.all.iter().map(|(_, takes)| held(takes)).collect();
        let most = held.iter().max().filter(|most| **most > 0)?;
        let mut all = held.iter().enumerate().filter(|(_, n)| *n == most);
        let (way, _) = all.next()?;
        all.next().is_none().then_some(way)
    }
}

/// What the app itself says of a way that stands there as theirs while
/// something of it is open: what that is, in the words it was looked for with.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StillOpen {
    says: String,
    of: Vec<(Take, String)>,
}

impl StillOpen {
    /// `missing` with whether it stands there and only its price is open.
    pub fn new(language: &str, missing: Vec<(&Take, bool)>) -> Option<Self> {
        const MOST: usize = 2;
        let words = |(code, _, _): &&(&str, &str, &str)| *code == language;
        let (_, says, price) = WORDS.iter().find(words).unwrap_or(&WORDS[0]);
        let mut of: Vec<(Take, String)> = vec![];
        for (take, is_unpriced) in missing {
            let what = match take.what.trim() {
                "" => take.id.replace('_', " "),
                what => what.to_owned(),
            };
            let what = match is_unpriced {
                true => format!("{what} ({price})"),
                false => what,
            };
            if of.len() < MOST && !of.iter().any(|(_, had)| *had == what) {
                of.push((take.clone(), what));
            }
        }
        let says = (*says).to_owned();
        (!of.is_empty()).then_some(Self { says, of })
    }

    /// Without those that stand there by now.
    pub fn without(mut self, stands: impl Fn(&Take) -> bool) -> Option<Self> {
        self.of.retain(|(take, _)| !stands(take));
        (!self.of.is_empty()).then_some(self)
    }

    pub fn line(&self) -> String {
        let all: Vec<_> = self.of.iter().map(|(_, what)| &**what).collect();
        format!("{}: {}", self.says, all.join(", "))
    }
}

/// "Still open" and "price" in every language that is told from its words.
const WORDS: [(&str, &str, &str); 13] = [
    ("en", "Still open", "price"),
    ("pl", "Do ustalenia", "cena"),
    ("de", "Noch offen", "Preis"),
    ("fr", "Reste à vérifier", "prix"),
    ("es", "Falta por aclarar", "precio"),
    ("it", "Ancora da chiarire", "prezzo"),
    ("pt", "Falta esclarecer", "preço"),
    ("nl", "Nog open", "prijs"),
    ("cs", "Zbývá zjistit", "cena"),
    ("sv", "Återstår att ta reda på", "pris"),
    ("tr", "Henüz belli değil", "fiyat"),
    ("uk", "Ще треба з’ясувати", "ціна"),
    ("ru", "Ещё нужно выяснить", "цена"),
];

pub fn schema() -> Value {
    let string = |says: &str| json!({"type":"string","description":says});
    json!({"type":"array","maxItems":WAYS,"description":"The two or three ways to what they want, different in kind and not in brand, first the one that fits all they told you. Only one where the law, a body or a thing leaves no other, none only where they could do it this minute with what every home has, or want to understand something","items":{
    "type":"object","additionalProperties":false,"required":["name","takes"],"properties":{
        "name":string("Two to six words: \"Lent from a library\""),
        "takes":{"type":"array","maxItems":OF_ONE,"description":"Everything that has to be found before somebody could go this way tomorrow, each by itself: what one buys, what has to be paid, until when, the rule it hangs on, whom one turns to. Never advice, or what a page says of it in general. What two ways take has the same id in both","items":{
            "type":"object","additionalProperties":false,"required":["id","is","what","needs","find"],"properties":{
                "id":string("One word. What you put up for it bears this id"),
                "is":{"enum":["buy","price","place","day","rule","address","figure"],"description":"figure is what somebody measured"},
                "what":string("The thing itself as it would stand on a receipt, a ticket, a form or in a law, in their language, one to four words: \"Night train\", \"Parking permit\". Never a guide, tips or an overview"),
                "needs":{"type":"array","items":{"type":"string"},"description":"Ids of the others it doesn't work without and doesn't come with: what it burns, stands on, plugs into or is held by, a permit, a form. Each of those is one of takes. Empty only where it works as it comes"},
                "find":string("The search for just this one, as somebody types it who wants to have it, in the language of where it is sold or holds: three to six plain words, without the name of another. Empty where you know it for certain")
            }}}}}})
}

#[cfg(test)]
mod tests {
    use super::*;

    fn told(way: Value) -> Ways {
        Ways::read(serde_json::from_value(way).unwrap())
    }

    #[test]
    fn each_thing_is_looked_for_once_and_by_itself() {
        let ways = told(json!([
            {"name":"By boat","takes":[
                {"id":"Ferry","is":"price","what":"The ferry","needs":["bed"],"find":"ferry fares"},
                {"id":"bed","is":"place","what":"A bed","find":"rooms at the harbour"}]},
            {"name":"By air","takes":[
                {"id":"flight","is":"price","what":"The flight","find":"flights"},
                {"id":"bed","is":"place","what":"A bed","find":"hotels"},
                {"id":"tide","is":"moon","what":"The tide"}]}
        ]));
        let ids: Vec<_> = ways.takes.iter().map(|take| &*take.id).collect();
        assert_eq!(ids, ["ferry", "bed", "flight", "tide"]);
        assert_eq!(ways.takes[3].is, Is::Figure);
        // What is known for certain is not looked for.
        assert_eq!(ways.searches().len(), 3);
        assert_eq!(ways.searches()[1]["of"], "bed");
        assert_eq!(ways.of(&["flight", "bed"]), Some(1));
        assert_eq!(ways.of(&["bed"]), None);
        assert_eq!(ways.of(&[]), None);
        assert_eq!(Ways::default().of(&["bed"]), None);
    }

    #[test]
    fn what_it_does_not_work_without_is_looked_for_as_well() {
        let ways = told(json!([{"name":"By the fire","takes":[
            {"id":"stove","is":"buy","what":"A stove","needs":["Dry wood","grate"],"find":"stove"},
            {"id":"grate","is":"buy","what":"A grate","needs":[],"find":"grate"}]}]));
        let ids: Vec<_> = ways.takes.iter().map(|take| &*take.id).collect();
        assert_eq!(ids, ["stove", "grate", "dry_wood"]);
        assert_eq!(ways.searches()[2]["query"], "Dry wood");
        assert_eq!(ways.all[0].1, [0, 1, 2]);
    }
}
