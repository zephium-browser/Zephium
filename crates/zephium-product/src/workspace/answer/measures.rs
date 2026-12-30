//! What a row of values can be drawn by. A longer bar says that there is more
//! of something, so it is drawn only where more of it is better, or where it
//! fills what they have for it. The row says so itself, behind its name.
use super::known::{sought, stated, Amount, Place};
use super::written::{spoken, Pages};
use super::*;

/// How the values of a row are held against each other.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Drawn {
    /// The row, by its name.
    pub what: String,
    pub by: By,
}

#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum By {
    /// The more of it, the better.
    More,
    /// It has to fit into this, which the person gave.
    Within(String),
}

/// Parts a name from the sign behind it: "Nights on one charge ↑" and
/// "Height ≤ 9 cm".
fn parted(name: &str) -> Option<(String, Option<By>)> {
    let name = name.trim().trim_end_matches(')').trim_end();
    let bare = |name: &str| name.trim_end_matches([' ', '(', '\u{a0}']).to_owned();
    let (what, by) = match name.strip_suffix('↑') {
        Some(what) => (bare(what), Some(By::More)),
        None => {
            let (what, most) = name.rsplit_once('≤').or_else(|| name.rsplit_once("<="))?;
            let most = most.trim();
            // With nothing behind it, the sign alone goes.
            let within = Amount::of(most).map(|_| By::Within(most.to_owned()));
            if within.is_none() && !most.is_empty() {
                return None;
            }
            (bare(what), within)
        }
    };
    (!what.is_empty()).then_some((what, by))
}

/// Takes these signs off the names of a table's rows, whichever way its
/// things stand.
pub(super) fn taken(columns: &mut [String], rows: &mut [Row], across: bool) -> Vec<Drawn> {
    let mut out = vec![];
    if across {
        for row in rows {
            let Some(name) = row.cells.first_mut() else {
                continue;
            };
            if let Some((what, by)) = parted(&spoken(name)) {
                *name = vec![Span::Plain(what.clone())];
                out.extend(by.map(|by| Drawn { what, by }));
            }
        }
        return out;
    }
    for name in columns.iter_mut().skip(1) {
        if let Some((what, by)) = parted(name) {
            name.clone_from(&what);
            out.extend(by.map(|by| Drawn { what, by }));
        }
    }
    out
}

/// What they have for it is their own figure, or it is none.
pub(super) fn given(by: &By, pages: &Pages) -> bool {
    match by {
        By::More => true,
        By::Within(most) => stated(most, "", &pages.request),
    }
}

/// As a cell says that nobody states it.
pub(super) const UNSAID: &str = "not stated";

/// Whether a cell says that nobody measured this one, or states it.
pub(super) fn is_open(said: &str) -> bool {
    is_unsaid(said) || says(said, "not measured")
}

pub(super) fn is_unsaid(said: &str) -> bool {
    says(said, UNSAID)
}

fn says(said: &str, open: &str) -> bool {
    let said = said.trim_matches(|c: char| !c.is_alphanumeric());
    said.eq_ignore_ascii_case(open)
}

fn is_figure(place: &Place) -> bool {
    matches!(place, Place::Known(known) if !sought(&spoken(known.words())).is_empty())
}

/// That one was not measured says something only beside one that was, and
/// that nobody states it only beside one of which it is stated.
pub(super) fn beside(things: &mut [Vec<Place>]) {
    let most = things.iter().map(Vec::len).max().unwrap_or(0);
    for at in 0..most {
        let of = |t: &Vec<Place>| t.get(at).is_some_and(is_figure);
        if things.iter().any(of) {
            continue;
        }
        let said = |t: &Vec<Place>| matches!(t.get(at), Some(Place::Known(_) | Place::Said(_)));
        let silent = match things.iter().any(said) {
            true => Place::Unsaid,
            false => Place::Empty,
        };
        let places = things.iter_mut().filter_map(|t| t.get_mut(at));
        for place in places.filter(|p| matches!(p, Place::Open | Place::Unsaid)) {
            *place = silent.clone();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::layout::{Layout, Stands};
    use super::super::written::{read, tests::page};
    use super::*;

    fn stands(words: &str, asked: &str) -> (Vec<Thing>, Vec<Drawn>) {
        let sources = [
            page(
                "https://a.example/one",
                "Fold One is 7.98 cm high, picks up 92% and costs €640.",
                true,
            ),
            page(
                "https://b.example/two",
                "Fold Two is 7.2 cm high. The brush collects hair. It costs €410.",
                true,
            ),
        ];
        let mut answer = Answer::default();
        let pages = Pages::new(&sources, asked).shown();
        answer.write(read(words, &pages)).unwrap();
        match Layout::of(answer.blocks(), &sources, asked).stands {
            Stands::Choice {
                things, measures, ..
            } => (things, measures),
            _ => panic!("things to choose from"),
        }
    }

    const TABLE: &str = "# Take one\n\nIt fits.\n\n| Fold One; Fold Two | Price | Height ≤ 9 cm | Hair picked up ↑ |\n|---|---|---|---|\n| **Fold One** [1] | €640 [1] | 7.98 cm [1] | 92% [1] |\n| Fold Two [2] | €410 [2] | 7.2 cm [2] | not measured |\n";

    #[test]
    fn a_row_is_drawn_only_where_its_length_says_something() {
        let (things, drawn) = stands(TABLE, "It has 9 cm under the sofa.");
        let names: Vec<_> = things[0].places.iter().map(|p| p.0.as_str()).collect();
        assert_eq!(names, ["Price", "Height", "Hair picked up"]);
        let by = |what: &str| drawn.iter().find(|d| d.what == what).map(|d| d.by.clone());
        assert_eq!(by("Price"), None);
        assert_eq!(by("Height"), Some(By::Within("9 cm".into())));
        assert_eq!(by("Hair picked up"), Some(By::More));
        // Nobody asked for such a height.
        let (_, drawn) = stands(TABLE, "Which one is flat?");
        assert_eq!(drawn.len(), 1);
    }

    #[test]
    fn what_nobody_measured_says_so_beside_what_was() {
        let (things, _) = stands(TABLE, "");
        assert_eq!(things[1].places[2].1, Place::Open);
        // Where none was, there is nothing to say.
        let none = TABLE.replace("92% [1]", "not measured");
        let (things, _) = stands(&none, "");
        assert!(things.iter().all(|t| t.places.len() == 2));
        // Beside words, nobody states it.
        let words = TABLE.replace("92% [1]", "picks up fur [1 \"picks up 92%\"]");
        let (things, _) = stands(&words, "");
        assert_eq!(things[1].places[2].1, Place::Unsaid);
        assert!(
            matches!(&things[0].places[2].1, Place::Known(k) if spoken(k.words()) == "Picks up fur")
        );
        // A sign with nothing behind it is none.
        let (things, drawn) = stands(&TABLE.replace("≤ 9 cm", "≤"), "");
        assert!(things[0].places[1].0 == "Height" && drawn.len() == 1);
    }
}
