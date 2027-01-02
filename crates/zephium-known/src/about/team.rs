//! When a team plays next. Only the teams whose fixtures can be had.

use super::{About, Asked};
use crate::words::fold;

pub(crate) struct Team {
    /// As the source writes it.
    pub name: &'static str,
    /// Its league: "bl1" is OpenLigaDB's, the others openfootball's.
    pub league: &'static str,
    /// What it is called in a search, folded, with "|" between.
    called: &'static str,
}

const fn team(name: &'static str, league: &'static str, called: &'static str) -> Team {
    Team {
        name,
        league,
        called,
    }
}

const TEAMS: [Team; 37] = [
    team(
        "FC Bayern München",
        "bl1",
        "bayern|fc bayern|bayern munchen|bayern munich|bayern monachium|bayernu|bayernu monachium",
    ),
    team(
        "Borussia Dortmund",
        "bl1",
        "borussia dortmund|borussii dortmund|dortmund|bvb",
    ),
    team(
        "Borussia Mönchengladbach",
        "bl1",
        "gladbach|monchengladbach|borussia monchengladbach",
    ),
    team(
        "Bayer 04 Leverkusen",
        "bl1",
        "leverkusen|bayer leverkusen|bayeru leverkusen",
    ),
    team("RB Leipzig", "bl1", "rb leipzig|leipzig|rb lipsk"),
    team(
        "Eintracht Frankfurt",
        "bl1",
        "eintracht frankfurt|eintracht|eintrachtu frankfurt",
    ),
    team("VfB Stuttgart", "bl1", "vfb stuttgart|vfb|stuttgart"),
    team("SC Freiburg", "bl1", "sc freiburg|freiburg"),
    team("1. FC Köln", "bl1", "1. fc koln|fc koln|koln"),
    team("1. FC Union Berlin", "bl1", "union berlin|fc union"),
    team("1. FSV Mainz 05", "bl1", "mainz|mainz 05"),
    team("FC Augsburg", "bl1", "fc augsburg|augsburg"),
    team("FC Schalke 04", "bl1", "schalke|schalke 04"),
    team("Hamburger SV", "bl1", "hsv|hamburger sv"),
    team("SV Werder Bremen", "bl1", "werder|werder bremen"),
    team("TSG Hoffenheim", "bl1", "hoffenheim|tsg hoffenheim"),
    team("SC Paderborn 07", "bl1", "paderborn|sc paderborn"),
    team("SV 07 Elversberg", "bl1", "elversberg|sv elversberg"),
    team("Arsenal FC", "en.1", "arsenal|arsenalu"),
    team("Liverpool FC", "en.1", "liverpool|liverpoolu"),
    team("Manchester City FC", "en.1", "manchester city|man city"),
    team(
        "Manchester United FC",
        "en.1",
        "manchester united|man united|man utd",
    ),
    team("Chelsea FC", "en.1", "chelsea"),
    team("Tottenham Hotspur FC", "en.1", "tottenham|tottenhamu|spurs"),
    team("Aston Villa FC", "en.1", "aston villa"),
    team("Newcastle United FC", "en.1", "newcastle|newcastle united"),
    team("Everton FC", "en.1", "everton"),
    team(
        "Real Madrid CF",
        "es.1",
        "real madrid|real madryt|realu madryt",
    ),
    team(
        "FC Barcelona",
        "es.1",
        "barcelona|fc barcelona|barca|barcelony",
    ),
    team(
        "Club Atlético de Madrid",
        "es.1",
        "atletico|atletico madrid|atletico madryt",
    ),
    team("Juventus FC", "it.1", "juventus|juventusu"),
    team("AC Milan", "it.1", "ac milan|milan|milanu"),
    team(
        "FC Internazionale Milano",
        "it.1",
        "inter milan|inter mediolan|interu mediolan",
    ),
    team("SSC Napoli", "it.1", "napoli|ssc napoli"),
    team("AS Roma", "it.1", "as roma"),
    team("Paris Saint-Germain FC", "fr.1", "psg|paris saint germain"),
    team(
        "Olympique de Marseille",
        "fr.1",
        "olympique marseille|olympique de marseille",
    ),
];

pub(crate) fn of(said: &str) -> Option<&'static Team> {
    let said = fold(said);
    TEAMS
        .iter()
        .find(|team| fold(team.name) == said || team.called.split('|').any(|one| one == said))
}

const ASKING: [&str; 16] = [
    "kiedy jest mecz",
    "kiedy nastepny mecz",
    "nastepny mecz",
    "kiedy mecz",
    "kiedy gra",
    "kiedy graja",
    "terminarz",
    "mecz",
    "next match",
    "next game",
    "fixtures",
    "when do",
    "when does",
    "wann spielt",
    "wann spielen",
    "nachstes spiel",
];
const BESIDE: [&str; 8] = ["play", "plays", "next", "the", "of", "von", "der", "das"];

pub(super) fn next(words: &str) -> Option<About> {
    let mut asked = Asked::new(words);
    if !asked.take(&ASKING) {
        return None;
    }
    asked.take(&BESIDE);
    let said: Vec<&str> = asked.rest().map(|w| w.plain.as_str()).collect();
    of(&said.join(" ")).map(|team| About::Match {
        team: team.name.to_owned(),
    })
}
