//! One thing of the world, whatever knows of it: a search, an agent, an open
//! encyclopedia, a shop. It is the same everywhere it is seen, so what one
//! place learns of it the next one shows too.

use serde::{Deserialize, Serialize};

/// Who says so, and where that can be read.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Credit {
    pub name: String,
    pub url: String,
}

impl Credit {
    pub fn new(name: &str, url: impl Into<String>) -> Self {
        Self {
            name: name.to_owned(),
            url: url.into(),
        }
    }
}

/// Something that is so just now, from whoever keeps count of it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Fact {
    /// "Winter holidays in Mazowieckie".
    pub name: String,
    /// The answer itself, as one says it: "1 to 14 February 2027".
    pub is: String,
    /// One more line, or empty: "in 32 days".
    pub also: String,
    /// What stands under it, a label and its value; at most 8.
    pub rows: Vec<(String, String)>,
    /// A date ("2027-02-01", or "from/to") and its name; at most 12.
    pub days: Vec<(String, String)>,
    /// An answered question in code, piece by piece; at most 12.
    pub steps: Vec<Said>,
    /// Where one reads more.
    pub url: String,
    pub picture: String,
    /// Everybody who says so, with the licence where it has to be named.
    pub from: Vec<Credit>,
    /// When it was asked, in seconds since 1970.
    pub asked: i64,
}

/// One piece of an answer: words, or code to be shown as written.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Said {
    pub text: String,
    pub code: bool,
}

/// How something is seen. It decides only what stands first and which shape
/// its picture has.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    #[default]
    Thing,
    /// Something one buys.
    Ware,
    Place,
    Person,
    /// Who makes or runs something.
    House,
    Film,
    Book,
    Music,
    Game,
    /// A program, a library, a site.
    Program,
    Dish,
    Living,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Thing {
    pub kind: Kind,
    /// As those who know it call it.
    pub name: String,
    /// What it is, in a few words: "river in Poland".
    pub what: String,
    /// Two or three sentences, for a closer look.
    pub words: String,
    /// Addresses of pictures, the one that shows it best first.
    pub pictures: Vec<String>,
    /// Whose each picture is and where that can be read, in the order of
    /// `pictures`. A licence may ask that it is shown with the picture.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub shown_by: Vec<Credit>,
    /// Its own place on the web.
    pub home: String,
    pub price: String,
    /// "4.7", and of how many.
    pub rating: String,
    pub facts: Vec<(String, String)>,
    /// North and east.
    pub at: Option<(f64, f64)>,
    pub address: String,
    /// Everybody who said something of the above.
    pub from: Vec<Credit>,
    /// When it was asked, in seconds since 1970.
    pub asked: i64,
}

impl Thing {
    /// Takes from another who knows of it what is not known yet.
    pub fn learn(&mut self, other: Self) {
        fn take(own: &mut String, other: String) -> bool {
            let takes = own.is_empty() && !other.is_empty();
            if takes {
                *own = other;
            }
            takes
        }
        let mut learned = [
            take(&mut self.what, other.what),
            take(&mut self.words, other.words),
            take(&mut self.home, other.home),
            take(&mut self.price, other.price),
            take(&mut self.rating, other.rating),
            take(&mut self.address, other.address),
        ]
        .contains(&true);
        if self.kind == Kind::Thing {
            self.kind = other.kind;
        }
        if self.at.is_none() && other.at.is_some() {
            (self.at, learned) = (other.at, true);
        }
        for (at, picture) in other.pictures.into_iter().enumerate() {
            if !self.pictures.contains(&picture) {
                // Whose it is stands at the same place as the picture.
                let whose = other.shown_by.get(at).cloned();
                if whose.is_some() || !self.shown_by.is_empty() {
                    self.shown_by.resize(self.pictures.len(), Credit::default());
                    self.shown_by.push(whose.unwrap_or_default());
                }
                self.pictures.push(picture);
                learned = true;
            }
        }
        for (name, value) in other.facts {
            if !self.facts.iter().any(|(n, _)| *n == name) {
                self.facts.push((name, value));
                learned = true;
            }
        }
        for credit in other.from.into_iter().filter(|_| learned) {
            if !self.from.contains(&credit) {
                self.from.push(credit);
            }
        }
    }
}

/// How the sky is, as far as one looks for it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Sky {
    Clear,
    #[default]
    Broken,
    Cloudy,
    Rain,
    Snow,
    Storm,
    Fog,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Day {
    /// Year, month, day: "2027-03-12".
    pub date: String,
    pub low: f32,
    pub high: f32,
    /// How likely it rains, from 0 to 1.
    pub rain: Option<f32>,
    pub sky: Sky,
}

/// The weather of a place over some days.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Weather {
    pub place: String,
    pub at: Option<(f64, f64)>,
    pub days: Vec<Day>,
    /// None of it is forecast. It is what these days were like in the years
    /// before.
    pub usual: bool,
    pub from: Credit,
    pub asked: i64,
}

#[test]
fn what_is_known_stays_and_who_added_something_is_named() {
    let of = |name: &str| vec![Credit::new(name, "")];
    let mut thing = Thing {
        name: "Vistula".into(),
        what: "river in Poland".into(),
        from: of("one"),
        ..Thing::default()
    };
    thing.learn(Thing {
        what: "a river".into(),
        from: of("two"),
        ..Thing::default()
    });
    assert_eq!(
        (thing.what.as_str(), thing.from.len()),
        ("river in Poland", 1)
    );
    thing.learn(Thing {
        at: Some((54.3, 18.9)),
        from: of("three"),
        ..Thing::default()
    });
    assert!(thing.at.is_some());
    assert_eq!(thing.from.len(), 2);
}

#[test]
fn whose_a_picture_is_stays_with_it() {
    let picture = |url: &str, by: &str| Thing {
        pictures: vec![url.into()],
        shown_by: Vec::from_iter((!by.is_empty()).then(|| Credit::new(by, ""))),
        ..Thing::default()
    };
    let mut thing = picture("one", "");
    thing.learn(picture("two", "Jane"));
    thing.learn(picture("three", ""));
    thing.learn(picture("two", "another"));
    let by: Vec<&str> = thing.shown_by.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(thing.pictures, ["one", "two", "three"]);
    assert_eq!(by, ["", "Jane", ""]);
}
