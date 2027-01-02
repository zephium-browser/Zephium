//! What a block wants to know that whoever put it up does not have to say:
//! how a thing looks, where a place is, what the sky does there. The app asks
//! for it, once for all the blocks that want it.

use super::*;
use zephium_core::thing::{Kind, Thing, Weather};

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Want {
    /// A thing by its name, and what tells it from others of that name.
    Thing {
        name: String,
        #[serde(default)]
        kind: Kind,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        near: String,
    },
    /// How a thing looks that none of those who know of it, and no page that
    /// was read, has a picture of.
    Picture { name: String },
    /// The weather of a place from one day to another.
    Weather {
        place: String,
        from: String,
        to: String,
    },
    /// What one of another money is worth in the one they pay with.
    Money { of: String },
    /// Films or pictures of something, in the words one would search for it.
    Shown { about: String, films: bool },
}

/// A film or a picture, and the page it is on.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Clip {
    pub url: String,
    pub title: String,
    pub site: String,
    /// Who made it, and when.
    pub by: Vec<String>,
    pub length: String,
    /// Where it can be seen: itself, and a small one where that fails.
    pub pictures: Vec<Sight>,
    /// How wide it is for how high, in hundredths. Nobody may say.
    pub shape: u32,
}

/// What came of it. What is still asked for is not there at all.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Got {
    Thing(Box<Thing>),
    Weather(Box<Weather>),
    /// Where its pictures are, the one to show first.
    Seen(Vec<Sight>),
    /// So much of their own money for one.
    Worth {
        one: f64,
        unit: String,
    },
    Shown(Vec<Clip>),
    /// Nobody knows of it, or nobody answered in time.
    Nothing,
}

/// Every number in it was read from a page, so each equals itself.
impl Eq for Got {}

/// Where something can be seen: a picture by its own address, or a page that
/// shows it and says which of its pictures that is.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Sight {
    Picture(String),
    On { page: String },
}

/// Longer than any thing is called.
const NAME: usize = 120;
/// No forecast and no journey is longer.
const DAYS: usize = 16;

impl Want {
    /// It names a thing and nothing but that.
    pub fn valid(&self) -> bool {
        let named = |s: &str| safe(s, NAME) && !s.contains(['\n', '@', '/', '\\']);
        match self {
            Self::Thing { name, near, .. } => named(name) && (near.is_empty() || named(near)),
            Self::Picture { name } => named(name),
            Self::Weather { place, from, to } => {
                let days = days_between(from, to);
                named(place) && days.is_some_and(|days| days <= DAYS)
            }
            Self::Money { of } => of.len() <= 8 && money::currency(of),
            Self::Shown { about, .. } => named(about),
        }
    }

    /// Whether asking for it tells anybody what it is. The rates of a day
    /// come whole, and the same for everyone.
    pub fn leaves(&self) -> bool {
        !matches!(self, Self::Money { .. })
    }

    /// What of it would be told outside.
    pub fn told(&self) -> String {
        match self {
            Self::Thing { name, near, .. } => format!("{name} {near}").trim().to_owned(),
            Self::Picture { name } => name.clone(),
            Self::Weather { place, .. } => place.clone(),
            Self::Money { of } => of.clone(),
            Self::Shown { about, .. } => about.clone(),
        }
    }
}

pub(super) fn date(text: &str) -> Option<jiff::civil::Date> {
    text.trim().get(..10)?.parse().ok()
}

fn days_between(from: &str, to: &str) -> Option<usize> {
    let (from, to) = (date(from)?, date(to)?);
    let days = from.until(to).ok()?.get_days();
    usize::try_from(days).ok()
}

impl Show {
    pub(super) fn want(&self, what: &What) -> Want {
        Want::Shown {
            about: self.about.clone(),
            films: matches!(what, What::Films(_)),
        }
    }
}

impl Then {
    /// What the sky does then, for a town or a stretch of land. What stands
    /// in one town has the same.
    pub(super) fn weather(&self, item: &Item) -> Option<Want> {
        let is_place = item.kind == Some(Kind::Place) && !self.from.is_empty();
        let to = if self.to.is_empty() {
            &self.from
        } else {
            &self.to
        };
        is_place.then(|| Want::Weather {
            place: item.name.clone(),
            from: self.from.clone(),
            to: to.clone(),
        })
    }
}

impl Made {
    pub fn wants(&self) -> Vec<Want> {
        let mut out = vec![];
        let mut add = |want: Want| {
            if want.valid() && !out.contains(&want) {
                out.push(want);
            }
        };
        match &self.what {
            What::Films(show) | What::Pictures(show) => add(show.want(&self.what)),
            What::Weather(ask) => add(Want::Weather {
                place: ask.place.clone(),
                from: ask.from.clone(),
                to: ask.to.clone(),
            }),
            What::Compare(Compare { items, then, .. })
            | What::Choose(Choose { items, then, .. }) => {
                for item in items {
                    if let Some(want) = then.weather(item) {
                        add(want);
                    }
                }
            }
            What::Days(days) => {
                let mut dates = days.days.iter().filter_map(|d| date(&d.date));
                if let Some(first) = dates.next().filter(|_| !days.place.is_empty()) {
                    let last = dates.next_back().unwrap_or(first);
                    add(Want::Weather {
                        place: days.place.clone(),
                        from: first.to_string(),
                        to: last.to_string(),
                    });
                }
                let stops = days.days.iter().flat_map(|d| &d.stops);
                for stop in stops.filter(|s| s.seen) {
                    add(stop.item(&days.place).wants());
                }
            }
            _ => {}
        }
        for item in self.items() {
            for item in item.all() {
                add(item.wants());
            }
        }
        if let Some(place) = self.reach() {
            add(place.wants());
        }
        for value in self.values() {
            let paid = match value {
                Value::Said { text, .. } => asked::amounts(text).map(|n| n.unit).collect(),
                Value::Sum { unit, .. } => vec![unit.clone()],
            };
            for of in paid {
                add(Want::Money { of });
            }
        }
        out
    }
}

/// Whether these words name this thing.
pub fn about(title: &str, name: &str) -> bool {
    let words = |text: &str| -> Vec<String> {
        let parts = text.split(|c: char| !c.is_alphanumeric());
        let parts = parts.filter(|w| !w.is_empty());
        parts
            .map(|w| w.to_lowercase().chars().map(bare).collect())
            .collect()
    };
    let (title, name) = (words(title), words(name));
    // The A16 is no picture of the A17, whatever else they share.
    let is_model = |w: &&String| {
        let unit = w.trim_start_matches(|c: char| c.is_ascii_digit());
        let is_measure = unit.len() < w.len() && matches!(unit, "g" | "gb" | "tb" | "mb" | "mah");
        w.contains(|c: char| c.is_ascii_digit()) && !is_measure
    };
    let whole = title.concat();
    let has = |w: &String| title.contains(w) || w.len() > 3 && whole.contains(w.as_str());
    let there = name.iter().filter(|w| title.contains(w)).count();
    !name.is_empty() && there * 3 >= name.len() * 2 && name.iter().filter(is_model).all(has)
}

/// Whether a page with this title holds many against each other. Its picture is
/// a drawing of its own, or any of them, even where it names only one.
pub fn ranks(title: &str) -> bool {
    const MANY: [&str; 14] = [
        "ranking",
        "bestenliste",
        "zestawienie",
        "porownanie",
        "vergleich",
        "comparatif",
        "comparativa",
        "confronto",
        "comparison",
        "compared",
        "versus",
        "vs",
        "top",
        "roundup",
    ];
    const MOST: [&str; 8] = [
        "best",
        "beste",
        "besten",
        "najlepsze",
        "najlepszy",
        "najlepsza",
        "meilleurs",
        "mejores",
    ];
    // "Best price" is said by who sells one.
    const SOLD: [&str; 9] = [
        "buy", "price", "prices", "deal", "deals", "cen", "preis", "prix", "ofert",
    ];
    let words: Vec<String> = { title.split(|c: char| !c.is_alphanumeric()) }
        .filter(|w| !w.is_empty())
        .map(|w| w.to_lowercase().chars().map(bare).collect())
        .collect();
    words.iter().enumerate().any(|(n, word)| {
        let next = words.get(n + 1).map_or("", String::as_str);
        match word.as_str() {
            "top" => next.parse::<u8>().is_ok(),
            word if MANY.contains(&word) => true,
            word => MOST.contains(&word) && !SOLD.iter().any(|sold| next.starts_with(*sold)),
        }
    })
}

/// Whether the picture a page names is its sign, or stands for all its pages
/// alike: that shows nothing of what the page is about.
pub fn is_sign(picture: &str) -> bool {
    const SIGNS: [&str; 7] = [
        "logo",
        "og-image",
        "og_image",
        "og-default",
        "placeholder",
        "default",
        "fb-image",
    ];
    let file = picture.rsplit('/').next().unwrap_or(picture).to_lowercase();
    SIGNS.iter().any(|sign| file.contains(sign))
}

/// Whether a word is the number a maker gave a model.
fn is_code(word: &str) -> bool {
    let digits = word.chars().filter(char::is_ascii_digit).count();
    word.len() > 4 && digits > 1 && digits < word.len()
}

/// What one calls a thing, and the number of its model apart from that:
/// nobody says "Electrolux 600 SensiCare EW6SMB326SP". Where there is only the
/// maker beside the number, the number is what it is called by.
pub fn called(name: &str) -> (String, String) {
    const LONG: usize = 7;
    let mut words: Vec<&str> = name.split_whitespace().collect();
    let mut code = vec![];
    while let Some(last) = words.last().map(|w| w.trim_matches(['(', ')', ','])) {
        if words.len() < 3 || last.len() < LONG || !is_code(last) {
            break;
        }
        code.insert(0, last);
        words.pop();
    }
    let name = words.join(" ");
    (
        name.trim_end_matches([',', '-', '–']).trim().to_owned(),
        code.join(" "),
    )
}

#[test]
fn a_thing_is_called_as_one_calls_it() {
    for (name, short, code) in [
        (
            "Electrolux 600 SensiCare EW6SMB326SP",
            "Electrolux 600 SensiCare",
            "EW6SMB326SP",
        ),
        ("Bosch Serie 6 (WGG244Z9PL)", "Bosch Serie 6", "WGG244Z9PL"),
        ("Beko TB622EBCWPL", "Beko TB622EBCWPL", ""),
        ("Sony WH-1000XM6", "Sony WH-1000XM6", ""),
        ("Nikon Z50 II", "Nikon Z50 II", ""),
        ("Hotel Pod Różą", "Hotel Pod Różą", ""),
    ] {
        assert_eq!(called(name), (short.to_owned(), code.to_owned()));
    }
}

/// Whether two names are of one model, by the code its maker gave it: what is
/// around that is written in many ways.
pub fn same_model(one: &str, other: &str) -> bool {
    let codes = |name: &str| -> Vec<String> {
        let parts = name.split(|c: char| !c.is_alphanumeric());
        let codes = parts.filter(|part| is_code(part));
        codes.map(str::to_lowercase).collect()
    };
    let other = codes(other);
    codes(one).iter().any(|code| other.contains(code))
}

/// A letter without its accent: the same place is written both ways.
pub(super) fn bare(letter: char) -> char {
    const ALL: [(&str, char); 14] = [
        ("áàâäãåą", 'a'),
        ("çćč", 'c'),
        ("ď", 'd'),
        ("éèêëęě", 'e'),
        ("ğ", 'g'),
        ("íìîïı", 'i'),
        ("ł", 'l'),
        ("ñńň", 'n'),
        ("óòôöõøő", 'o'),
        ("ř", 'r'),
        ("śšş", 's'),
        ("ť", 't'),
        ("úùûüůű", 'u'),
        ("źżž", 'z'),
    ];
    let of = ALL.iter().find(|(marked, _)| marked.contains(letter));
    of.map_or(letter, |(_, bare)| *bare)
}
