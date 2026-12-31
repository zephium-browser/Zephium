//! A town named in a search.

use super::Word;
use crate::{places, words::fold};

/// Towns as Polish names them after "w".
const IN: [(&str, &str); 33] = [
    ("warszawie", "Warszawa"),
    ("krakowie", "Kraków"),
    ("lodzi", "Łódź"),
    ("wroclawiu", "Wrocław"),
    ("poznaniu", "Poznań"),
    ("gdansku", "Gdańsk"),
    ("gdyni", "Gdynia"),
    ("sopocie", "Sopot"),
    ("szczecinie", "Szczecin"),
    ("bydgoszczy", "Bydgoszcz"),
    ("toruniu", "Toruń"),
    ("lublinie", "Lublin"),
    ("katowicach", "Katowice"),
    ("gliwicach", "Gliwice"),
    ("bialymstoku", "Białystok"),
    ("czestochowie", "Częstochowa"),
    ("radomiu", "Radom"),
    ("kielcach", "Kielce"),
    ("rzeszowie", "Rzeszów"),
    ("olsztynie", "Olsztyn"),
    ("opolu", "Opole"),
    ("zakopanem", "Zakopane"),
    ("berlinie", "Berlin"),
    ("monachium", "München"),
    ("paryzu", "Paris"),
    ("rzymie", "Rome"),
    ("londynie", "London"),
    ("pradze", "Prague"),
    ("wiedniu", "Vienna"),
    ("lizbonie", "Lisbon"),
    ("barcelonie", "Barcelona"),
    ("wenecji", "Venice"),
    ("amsterdamie", "Amsterdam"),
];

/// The town these words name, if all of them do.
pub(super) fn town<'a>(words: impl Iterator<Item = &'a Word>) -> Option<String> {
    let said: Vec<&str> = words.map(|w| w.raw.as_str()).take(4).collect();
    if !(1..=3).contains(&said.len()) {
        return None;
    }
    let said = said.join(" ");
    let folded = fold(&said);
    let name = IN
        .iter()
        .find(|(locative, _)| *locative == folded)
        .map_or(said, |(_, name)| (*name).to_owned());
    places::place(&name).is_some().then_some(name)
}
