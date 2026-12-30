use super::{action, items, text, Url, Value};
use crate::source::shown;
use zephium_core::search::SearchEngine;

/// Two sides that meet: how it ended, how it stands, or when it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Meet {
    pub sides: [Side; 2],
    /// How far it is: "FT", "67'". One that has not begun has none.
    pub state: Option<String>,
    pub day: Option<String>,
    pub time: Option<String>,
    /// What it is played for.
    pub cup: Option<String>,
    /// Where the best of it can be seen, and how long that is.
    pub recap: Option<(Url, Option<String>)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Side {
    pub name: String,
    pub badge: Option<Url>,
    pub score: Option<String>,
}

impl Meet {
    pub fn has_begun(&self) -> bool {
        self.sides.iter().all(|side| side.score.is_some())
    }

    /// How far it is, in words.
    pub fn stands(&self) -> String {
        let state = self.state.as_deref().unwrap_or_default();
        match state {
            "FT" => "Full time".to_owned(),
            "HT" => "Half time".to_owned(),
            "AET" => "After extra time".to_owned(),
            _ if state.ends_with(['\'', '′', '’']) => format!("Live, {state}"),
            _ => state.to_owned(),
        }
    }

    /// Whether the side at `i` has more.
    pub fn won(&self, i: usize) -> bool {
        let score = |i: usize| self.sides.get(i)?.score.as_ref()?.parse::<u16>().ok();
        score(i) > score(1 - i.min(1))
    }
}

/// The engine keeps the same badge in more than one size.
pub(super) fn badge(row: &Value) -> Option<Url> {
    let raw = row.get("badge")?.as_str().filter(|raw| raw.len() <= 512)?;
    let url = Url::parse(&raw.replace("_48x48.", "_96x96.")).ok()?;
    let plain = url.port().is_none() && url.username().is_empty() && url.query().is_none();
    (plain && shown::own(SearchEngine::Google, &url)).then_some(url)
}

pub(super) fn read(row: &Value) -> Option<Vec<Meet>> {
    let all = items(row, "all", 8, |meet| {
        let sides = items(meet, "sides", 2, |side| {
            let score = text(side, "score", 12);
            Some(Side {
                name: text(side, "name", 96)?,
                badge: badge(side),
                score: score.filter(|score| score.contains(|c: char| c.is_ascii_digit())),
            })
        });
        Some(Meet {
            sides: sides.try_into().ok()?,
            state: text(meet, "state", 48),
            day: text(meet, "day", 48).map(|day| whole_year(&day)),
            time: text(meet, "time", 24).filter(|t| t.contains(|c: char| c.is_ascii_digit())),
            cup: text(meet, "cup", 96).map(|cup| cup.replace(" · ", ", ")),
            recap: action(meet).map(|url| {
                let length = text(meet, "length", 16);
                (
                    url,
                    length.map(|l| l.trim_start_matches(['►', ' ']).to_owned()),
                )
            }),
        })
    });
    (!all.is_empty()).then_some(all)
}

/// "May 9, ’27" is "May 9, 2027".
fn whole_year(day: &str) -> String {
    day.replace([' ', '\u{a0}'], " ")
        .replace(", ’", ", 20")
        .replace(", '", ", 20")
}
