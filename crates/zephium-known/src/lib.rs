//! What free, open sources say about a thing of the world, and about the
//! weather of a place. Everything they say is data: it is shown with the name
//! of who said it, and nothing in it is followed.

mod about;
mod climate;
mod facts;
mod find;
mod kept;
mod net;
mod now;
mod others;
mod places;
mod say;
mod sides;
mod weather;
mod whose;
mod wiki;
mod words;

#[cfg(test)]
mod tests;

use std::{path::PathBuf, time::Duration};

use jiff::civil::Date;
use tokio::time::{timeout_at, Instant};
use zephium_core::thing::{Fact, Kind, Thing, Weather};
use zephium_public_fetch::RouteSource;

pub use about::{about, About};
pub use places::{place, Place};
pub use sides::{Side, Sides};

use kept::{Flight, Flights, Join, Kept, Once};
use net::Net;
use wiki::Wanted;

const DAY: i64 = 24 * 60 * 60;
const THING_WAIT: Duration = Duration::from_secs(3);
const WEATHER_WAIT: Duration = Duration::from_secs(5);
const MAX_ASKED: usize = 200;
const LANGUAGES: [&str; 10] = ["en", "pl", "de", "fr", "es", "it", "pt", "nl", "uk", "cs"];

/// One thing that is asked for: its name, how it is seen, and what else is
/// known of it, as "Porto" or "rust".
#[derive(Clone, Copy, Debug)]
pub struct Ask<'a> {
    pub name: &'a str,
    pub kind: Kind,
    pub near: &'a str,
}

pub struct Known {
    net: Net,
    kept: Kept,
    things: Flights<Option<Thing>>,
    weathers: Once<Option<Weather>>,
    told: Once<Option<Fact>>,
    /// Whether questions in code are asked: [`now::STACK_ON`].
    asks_stack: bool,
    /// Whether Poland's air is asked for: [`now::GIOS_ON`].
    asks_gios: bool,
    /// Whether the forecast is asked: [`weather::FORECAST_ON`].
    forecast: bool,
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
            things: Flights::default(),
            weathers: Once::default(),
            told: Once::default(),
            asks_stack: now::STACK_ON,
            asks_gios: now::GIOS_ON,
            forecast: weather::FORECAST_ON,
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
        let ask = Ask { name, kind, near };
        self.things(&[ask], language).await.pop().flatten()
    }

    /// Several things at once, answered in the order asked, for the price of
    /// little more than one.
    pub async fn things(&self, asks: &[Ask<'_>], language: &str) -> Vec<Option<Thing>> {
        let language = LANGUAGES
            .into_iter()
            .find(|known| known.eq_ignore_ascii_case(language))
            .unwrap_or("en");
        let asks: Vec<(String, String, Kind)> = asks
            .iter()
            .map(|ask| (asked(ask.name), asked(ask.near), ask.kind))
            .collect();
        let keys: Vec<String> = asks
            .iter()
            .map(|(name, near, kind)| {
                let (name, near) = (words::fold(name), words::fold(near));
                kept::key(&("thing/7", name, kind, near, language))
            })
            .collect();
        let mut things = vec![None; asks.len()];
        let mut open: Vec<usize> = (0..asks.len()).filter(|&i| !asks[i].0.is_empty()).collect();
        let deadline = Instant::now() + THING_WAIT;
        // Twice: whoever was asking for us may have given up.
        for _ in 0..2 {
            let now = self.now();
            let mut mine: Vec<(Flight<'_, Option<Thing>>, Vec<usize>)> = Vec::new();
            let mut theirs = Vec::new();
            for i in std::mem::take(&mut open) {
                if let Some((kept, true)) = self.kept.get::<Option<Thing>>(&keys[i], now) {
                    things[i] = kept;
                } else if let Some((_, same)) = mine.iter_mut().find(|(f, _)| f.key == keys[i]) {
                    same.push(i);
                } else {
                    match self.things.join(&keys[i]) {
                        Join::Mine(flight) => mine.push((flight, vec![i])),
                        Join::Theirs(other) => theirs.push((i, other)),
                    }
                }
            }
            if !mine.is_empty() {
                let wanted: Vec<Wanted> = mine
                    .iter()
                    .map(|(_, same)| wanted(&asks[same[0]]))
                    .collect();
                let answers = find::all(&self.net, &wanted, language, deadline).await;
                for ((flight, same), mut answer) in mine.into_iter().zip(answers) {
                    if let Some(thing) = &mut answer.thing {
                        thing.asked = now;
                    }
                    if let Some(life) = answer.kept {
                        self.kept.put(flight.key, &answer.thing, now + life);
                    }
                    for i in same {
                        things[i].clone_from(&answer.thing);
                    }
                    flight.land(answer.thing);
                }
            }
            // Ours are told before theirs are waited for, so nobody waits in
            // a ring.
            for (i, mut other) in theirs {
                match timeout_at(deadline, other.wait_for(Option::is_some)).await {
                    Ok(Ok(thing)) => things[i] = thing.clone().flatten(),
                    Ok(Err(_)) => open.push(i),
                    Err(_) => {}
                }
            }
            if open.is_empty() {
                break;
            }
        }
        things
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
                    weather::of(self, &spot, from, to, deadline).await.ok()
                };
                timeout_at(deadline, ask).await.ok().flatten()
            })
            .await
    }
}

fn wanted((name, near, kind): &(String, String, Kind)) -> Wanted {
    // "Market Hall, Porto" is called Market Hall, and is in Porto.
    let parts = name
        .rsplit_once(',')
        .filter(|_| near.is_empty() && *kind == Kind::Place);
    let parts = parts.map(|(name, town)| (name.trim(), town.trim()));
    let parts = parts.filter(|(name, town)| !name.is_empty() && places::place(town).is_some());
    let (name, near) = parts.unwrap_or((name, near));
    let town = *kind == Kind::Place && !near.is_empty() && !places::is_country(near);
    let town = town.then(|| places::place(near)).flatten();
    // "MAAT — Museum of Art, Architecture and Technology" is called both, and
    // the longer one is told apart better.
    let called = name.split(['—', '–']).map(str::trim);
    let called = called.max_by_key(|part| part.chars().count());
    Wanted {
        name: called.unwrap_or(name).to_owned(),
        kind: *kind,
        near: near.to_owned(),
        around: town.as_ref().map(|town| (town.lat, town.lon)),
        there: town.and_then(|town| places::spoken(&town.country)),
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
