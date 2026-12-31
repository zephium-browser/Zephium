//! What free, open sources say about a thing of the world, and about the
//! weather of a place. Everything they say is data: it is shown with the name
//! of who said it, and nothing in it is followed.

mod facts;
mod kept;
mod net;
mod others;
mod places;
mod weather;
mod wiki;
mod words;

#[cfg(test)]
mod tests;

use std::{path::PathBuf, time::Duration};

use jiff::civil::Date;
use tokio::time::{timeout_at, Instant};
use zephium_core::thing::{Kind, Thing, Weather};
use zephium_public_fetch::RouteSource;

pub use places::{place, Place};

use kept::{Kept, Once};
use net::{Failed, Net};

const DAY: i64 = 24 * 60 * 60;
const THING_WAIT: Duration = Duration::from_secs(3);
const WEATHER_WAIT: Duration = Duration::from_secs(5);
/// Facts give up this long before the whole answer does, so that the rest of
/// it still arrives.
const MARGIN: Duration = Duration::from_millis(150);
const THING_KEPT: i64 = 14 * DAY;
const NOTHING_KEPT: i64 = DAY;
const MAX_ASKED: usize = 200;
const LANGUAGES: [&str; 10] = ["en", "pl", "de", "fr", "es", "it", "pt", "nl", "uk", "cs"];

pub struct Known {
    net: Net,
    kept: Kept,
    things: Once<Option<Thing>>,
    weathers: Once<Option<Weather>>,
    #[cfg(test)]
    clock: Option<i64>,
}

impl Known {
    /// `routes`: how the app reaches the net. `folder`: where answers are kept
    /// between starts, None keeps them in memory only.
    pub fn new(routes: RouteSource, folder: Option<PathBuf>) -> Self {
        Self::over(Net::live(routes), folder)
    }

    fn over(net: Net, folder: Option<PathBuf>) -> Self {
        Self {
            net,
            kept: Kept::new(folder),
            things: Once::default(),
            weathers: Once::default(),
            #[cfg(test)]
            clock: None,
        }
    }

    fn now(&self) -> i64 {
        #[cfg(test)]
        if let Some(now) = self.clock {
            return now;
        }
        jiff::Timestamp::now().as_second()
    }

    /// `language` is a two-letter code. None: nobody knows it, it is not
    /// certain which one is meant, or it took too long.
    pub async fn thing(&self, name: &str, kind: Kind, near: &str, language: &str) -> Option<Thing> {
        let name = asked(name);
        if name.is_empty() {
            return None;
        }
        let near = asked(near);
        let language = LANGUAGES
            .into_iter()
            .find(|known| known.eq_ignore_ascii_case(language))
            .unwrap_or("en");
        let key = kept::key(&(
            "thing",
            words::fold(&name),
            kind,
            words::fold(&near),
            language,
        ));
        self.things
            .run(&key, async {
                let now = self.now();
                if let Some((kept, true)) = self.kept.get::<Option<Thing>>(&key, now) {
                    return kept;
                }
                let deadline = Instant::now() + THING_WAIT;
                let ask = self.ask(&name, kind, &near, language, deadline);
                // A source that failed or was too slow is asked again.
                let (mut thing, whole) = timeout_at(deadline, ask).await.ok()?.ok()?;
                if let Some(thing) = &mut thing {
                    thing.asked = now;
                }
                let life = if thing.is_some() && whole {
                    THING_KEPT
                } else {
                    NOTHING_KEPT
                };
                self.kept.put(&key, &thing, now + life);
                thing
            })
            .await
    }

    /// The thing, and whether everything that was to be asked about it answered.
    async fn ask(
        &self,
        name: &str,
        kind: Kind,
        near: &str,
        language: &str,
        deadline: Instant,
    ) -> Result<(Option<Thing>, bool), Failed> {
        let found = wiki::find(&self.net, name, kind, near, language).await;
        let hit = match found {
            Ok(hit) => hit,
            Err(failed) => {
                return match others::find(&self.net, name, kind, near).await {
                    Ok(Some(thing)) => Ok((Some(thing), false)),
                    _ => Err(failed),
                };
            }
        };
        let Some(hit) = hit else {
            let other = others::find(&self.net, name, kind, near).await?;
            return Ok((other, true));
        };
        let (mut thing, mut whole) = (hit.thing, hit.whole);
        let facts = async {
            match (&hit.item, hit.facts) {
                (Some(_), Some(facts)) => Some(Ok(facts)),
                (Some(item), None) => {
                    let asked = facts::of(&self.net, item, kind);
                    Some(
                        timeout_at(deadline - MARGIN, asked)
                            .await
                            .unwrap_or(Err(Failed)),
                    )
                }
                (None, _) => None,
            }
        };
        // Both at once: the guide to series does not wait for the facts.
        let series = async {
            if hit.item.is_none() || kind != Kind::Film || !words::series(&thing.what) {
                return Ok(None);
            }
            let asked = others::series(&self.net, name, Some(&thing));
            timeout_at(deadline - MARGIN, asked)
                .await
                .unwrap_or(Err(Failed))
        };
        let (facts, series) = tokio::join!(facts, series);
        match (facts, &hit.item) {
            (Some(Ok(facts)), Some(item)) => facts.tell(item, &mut thing),
            (Some(Err(Failed)), _) => whole = false,
            _ => {}
        }
        match series {
            Ok(Some(more)) => {
                thing.learn(more);
                thing.facts.truncate(facts::MOST);
            }
            Ok(None) => {}
            Err(Failed) => whole = false,
        }
        Ok((Some(thing), whole))
    }

    /// Dates are jiff::civil::Date, at most 16 days.
    pub async fn weather(&self, place: &str, from: Date, to: Date) -> Option<Weather> {
        let place = asked(place);
        let days = from.until(to).ok()?.get_days();
        if place.is_empty() || !(0..weather::MAX_DAYS).contains(&days) {
            return None;
        }
        let key = kept::key(&(
            "weather",
            words::fold(&place),
            from.to_string(),
            to.to_string(),
        ));
        self.weathers
            .run(&key, async {
                let deadline = Instant::now() + WEATHER_WAIT;
                let ask = async {
                    let spot = match places::place(&place) {
                        Some(found) => weather::Spot::from(found),
                        None => {
                            let (town, within) = place.split_once(',').unwrap_or((&place, ""));
                            let thing = self.thing(town, Kind::Place, within, "en").await?;
                            weather::Spot::at(thing.name, thing.at?)
                        }
                    };
                    weather::of(self, &spot, from, to).await.ok()
                };
                timeout_at(deadline, ask).await.ok().flatten()
            })
            .await
    }
}

/// A name as it may be sent: one line, bounded, and never two of them.
fn asked(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| match c {
            '|' => ' ',
            c if c.is_control() => ' ',
            c => c,
        })
        .take(MAX_ASKED)
        .collect();
    cleaned.split_whitespace().collect::<Vec<_>>().join(" ")
}
