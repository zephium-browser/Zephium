//! A team's next matches: the Bundesliga's clubs from OpenLigaDB (ODbL), the
//! rest from openfootball's season files (public domain), which name the
//! local hour and are kept by hand.

use jiff::{
    civil::{Date, DateTime},
    tz::TimeZone,
    Timestamp,
};
use serde::Deserialize;
use zephium_core::thing::{Credit, Fact};

use super::MAX_DAYS;
use crate::{
    about::{self, Team},
    net::{self, Failed, Net},
    wiki::clip,
};

const LIGA: &str = "https://api.openligadb.de/getmatchesbyteam";
const LIGA_PAGE: &str = "https://www.openligadb.de";
const SEASONS: &str = "https://raw.githubusercontent.com/openfootball/football.json/master";
const SEASONS_PAGE: &str = "https://github.com/openfootball/football.json";
/// Far enough to see past a winter's break.
const WEEKS: &str = "8";
const SHORT: usize = 60;

/// A match to come: its day, its hour where one is set, and who meets.
struct Match {
    day: Date,
    at: Option<Timestamp>,
    pair: String,
}

pub(super) async fn next(
    net: &Net,
    team: &str,
    today: Date,
    here: &TimeZone,
) -> Result<Option<Fact>, Failed> {
    let Some(team) = about::team(team) else {
        return Ok(None);
    };
    let german = team.league == "bl1";
    let mut matches = if german {
        liga(net, team).await?
    } else {
        season(net, team, today).await?
    };
    // Told in the hours of the person who asks.
    for one in &mut matches {
        if let Some(at) = one.at {
            let at = at.to_zoned(here.clone());
            one.day = at.date();
            one.pair = format!("{}, {:02}:{:02}", one.pair, at.hour(), at.minute());
        }
    }
    matches.retain(|one| one.day >= today);
    matches.sort_by_key(|one| (one.day, one.at));
    if matches.is_empty() {
        return Ok(None);
    }
    let (url, by) = if german {
        (LIGA_PAGE, "OpenLigaDB, ODbL")
    } else {
        (SEASONS_PAGE, "openfootball, CC0")
    };
    Ok(Some(Fact {
        name: "{}".to_owned(),
        days: matches
            .into_iter()
            .take(MAX_DAYS)
            .map(|one| (one.day.to_string(), one.pair))
            .collect(),
        url: url.to_owned(),
        from: vec![Credit::new(by, url)],
        ..Fact::default()
    }))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Fixture {
    #[serde(rename = "matchDateTimeUTC")]
    at: Option<String>,
    team1: Side,
    team2: Side,
    #[serde(default)]
    match_is_finished: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Side {
    team_name: String,
}

fn pair(home: &str, away: &str) -> String {
    format!("{} – {}", clip(home, SHORT), clip(away, SHORT))
}

async fn liga(net: &Net, team: &Team) -> Result<Vec<Match>, Failed> {
    let mut url = net::under(LIGA, team.name)?;
    url.path_segments_mut()
        .map_err(|()| Failed)?
        .extend(["0", WEEKS]);
    let fixtures: Vec<Fixture> = net.json(&url).await?.ok_or(Failed)?;
    Ok(fixtures
        .into_iter()
        // The name is looked for as a part: the women's side holds it too.
        .filter(|f| f.team1.team_name == team.name || f.team2.team_name == team.name)
        .filter(|f| !f.match_is_finished)
        .filter_map(|f| {
            let at: Timestamp = f.at?.parse().ok()?;
            Some(Match {
                day: at.to_zoned(TimeZone::UTC).date(),
                at: Some(at),
                pair: pair(&f.team1.team_name, &f.team2.team_name),
            })
        })
        .collect())
}

#[derive(Deserialize)]
struct Season {
    matches: Vec<Played>,
}

#[derive(Deserialize)]
struct Played {
    date: String,
    #[serde(default)]
    time: Option<String>,
    team1: String,
    team2: String,
    #[serde(default)]
    score: Option<serde_json::Value>,
}

async fn season(net: &Net, team: &Team, today: Date) -> Result<Vec<Match>, Failed> {
    // A season is named by the two years it runs over, from the summer.
    let from = i32::from(today.year()) - i32::from(today.month() < 7);
    let zone = match team.league {
        "en.1" => "Europe/London",
        "es.1" => "Europe/Madrid",
        "it.1" => "Europe/Rome",
        _ => "Europe/Paris",
    };
    let zone = TimeZone::get(zone).map_err(|_| Failed)?;
    let path = format!("{from}-{:02}/{}.json", (from + 1) % 100, team.league);
    let url = net::url(&format!("{SEASONS}/{path}"), &[])?;
    let season: Season = net.json(&url).await?.ok_or(Failed)?;
    Ok(season
        .matches
        .into_iter()
        .filter(|m| m.score.is_none() && (m.team1 == team.name || m.team2 == team.name))
        .filter_map(|m| {
            let day: Date = m.date.parse().ok()?;
            let at = m.time.and_then(|time| {
                let local: DateTime = format!("{day}T{time}").parse().ok()?;
                Some(local.to_zoned(zone.clone()).ok()?.timestamp())
            });
            Some(Match {
                day,
                at,
                pair: pair(&m.team1, &m.team2),
            })
        })
        .collect())
}
