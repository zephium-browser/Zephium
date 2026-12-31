//! The one door to living answers: kept for as long as they stay true, asked
//! once however many ask, and given up after three seconds.

mod air;
mod code;
mod food;
mod holidays;
mod matches;
mod release;
mod shops;
mod support;
mod todo;
mod weak;
mod word;

#[cfg(test)]
mod tests;

use std::time::Duration;

use jiff::{civil::Date, tz::TimeZone, Timestamp};
use tokio::time::timeout;
use zephium_core::thing::Fact;

use crate::{
    about::{self, About},
    kept,
    net::Failed,
    say::Tongue,
    Known, DAY,
};

/// Stack Exchange binds whoever uses its API to an API agreement. That is the
/// owner's to accept, and until then nothing is sent there.
pub(crate) const STACK_ON: bool = false;
/// The same for GIOŚ: using its API is taken as accepting its terms.
pub(crate) const GIOS_ON: bool = false;
const WAIT: Duration = Duration::from_secs(3);
const HOUR: i64 = 60 * 60;
/// How long "there is no such thing" is believed.
const NOTHING: i64 = HOUR;
const MAX_ROWS: usize = 8;
const MAX_DAYS: usize = 12;

/// How long an answer of this sort stays true.
fn life(about: &About) -> i64 {
    match about {
        About::Holidays { .. } | About::School { .. } | About::Shops { .. } => 30 * DAY,
        About::Word { .. } => 30 * DAY,
        About::Air { .. } => HOUR / 2,
        About::Match { .. } | About::Release { .. } => 3 * HOUR,
        About::Weak { .. } => 6 * HOUR,
        About::Food { .. } | About::Support { .. } | About::ThingsToDo { .. } => 7 * DAY,
        About::Trouble { .. } => DAY,
    }
}

/// The words of a question that are written into requests.
fn said(about: &About) -> Vec<&str> {
    match about {
        About::Holidays {
            country, region, ..
        }
        | About::School {
            country, region, ..
        } => vec![country, region],
        About::Shops { country } => vec![country],
        About::Word { word, language } => vec![word, language],
        About::Food { name_or_code } if about::barcode(name_or_code) => Vec::new(),
        About::Food { name_or_code } => vec![name_or_code],
        About::Air { place } | About::ThingsToDo { place } => vec![place],
        About::Match { team } => vec![team],
        About::Support { product } => vec![product],
        About::Trouble { words } => vec![words],
        About::Release { repo_or_name } => vec![repo_or_name],
        About::Weak {
            package, version, ..
        } => vec![package, version],
    }
}

impl Known {
    /// None: nobody knows, the source did not answer in time, or the question
    /// holds what is not to be sent.
    pub async fn fact(&self, about: &About, language: &str) -> Option<Fact> {
        if !said(about).into_iter().all(about::sendable) {
            return None;
        }
        let tongue = Tongue::of(language);
        let today = self.today();
        let key = kept::key(&("fact/1", about, tongue.code()));
        let now = self.now();
        // Nothing is kept of what was not asked.
        if matches!(about, About::Trouble { .. }) && !self.asks_stack {
            return None;
        }
        let fact = match self.kept.get::<Option<Fact>>(&key, now) {
            Some((kept, true)) => kept,
            _ => {
                self.told
                    .run(&key, async {
                        let ask = self.ask_for(about, tongue, today);
                        let Ok(Ok(mut fact)) = timeout(WAIT, ask).await else {
                            return None;
                        };
                        if let Some(fact) = &mut fact {
                            fact.asked = now;
                            fact.rows.truncate(MAX_ROWS);
                        }
                        let life = if fact.is_some() { life(about) } else { NOTHING };
                        self.kept.put(&key, &fact, now + life);
                        fact
                    })
                    .await
            }
        };
        as_of(about, fact?, tongue, today)
    }

    async fn ask_for(
        &self,
        about: &About,
        tongue: Tongue,
        today: Date,
    ) -> Result<Option<Fact>, Failed> {
        match about {
            About::Holidays {
                country,
                region,
                year,
            } => holidays::public(&self.net, country, region, *year, tongue, today).await,
            About::School {
                country,
                region,
                which,
            } => holidays::school(&self.net, country, region, which, tongue, today).await,
            About::Shops { country } => Ok(shops::sundays(country, tongue, today)),
            About::Word { word, language } => word::meaning(&self.net, word, language).await,
            About::Food { name_or_code } => food::of(&self.net, name_or_code, tongue).await,
            About::Support { product } => support::until(self, product, tongue, today).await,
            About::Release { repo_or_name } => {
                release::newest(&self.net, repo_or_name, tongue).await
            }
            About::Weak {
                package,
                version,
                ecosystem,
            } => weak::holes(&self.net, package, version, ecosystem, tongue).await,
            About::Air { place } => air::now(self, place, tongue).await,
            About::Match { team } => matches::next(&self.net, team, today, &self.zone()).await,
            About::Trouble { words } if self.asks_stack => {
                code::answered(&self.net, words, tongue).await
            }
            About::Trouble { .. } => Ok(None),
            About::ThingsToDo { place } => todo::see(&self.net, place, tongue).await,
        }
    }

    /// The day it is where the person sits.
    fn today(&self) -> Date {
        Timestamp::from_second(self.now())
            .unwrap_or_default()
            .to_zoned(self.zone())
            .date()
    }

    fn zone(&self) -> TimeZone {
        #[cfg(test)]
        if self.clock.is_some() {
            return TimeZone::UTC;
        }
        TimeZone::system()
    }
}

/// An entry of `days`: its first and last day.
fn span(when: &str) -> Option<(Date, Date)> {
    let (from, to) = when.split_once('/').unwrap_or((when, when));
    Some((from.parse().ok()?, to.parse().ok()?))
}

/// A date of `days` as `span` reads it.
fn written(from: Date, to: Date) -> String {
    if from >= to {
        from.to_string()
    } else {
        format!("{from}/{to}")
    }
}

/// What depends on the day it is read: what has passed is dropped, and where
/// the answer is left open it is the first of what is to come. A `{}` in the
/// name stands for that one's name.
fn as_of(about: &About, mut fact: Fact, tongue: Tongue, today: Date) -> Option<Fact> {
    // A year that was asked for is told whole, and what has ended stays so.
    let whole = matches!(
        about,
        About::Holidays { year: Some(_), .. } | About::Support { .. }
    );
    if !whole && !fact.days.is_empty() {
        fact.days
            .retain(|(when, _)| span(when).is_some_and(|(_, to)| to >= today));
        fact.days.first()?;
    }
    fact.days.truncate(MAX_DAYS);
    // Of support the first day is the answer, passed or not.
    let next = fact.days.iter().find_map(|(when, name)| {
        let (from, to) = span(when)?;
        (to >= today || matches!(about, About::Support { .. })).then_some((from, to, name.clone()))
    });
    let first = next.or_else(|| {
        let (when, name) = fact.days.first()?;
        let (from, to) = span(when)?;
        Some((from, to, name.clone()))
    });
    if let Some((from, to, name)) = first {
        fact.name = fact.name.replace("{}", &name);
        if fact.is.is_empty() {
            fact.is = tongue.span(from, to);
        }
        if fact.also.is_empty() {
            let wait = tongue.wait(today, from, to);
            // Under a whole year it has to say which one is meant.
            fact.also = if whole && matches!(about, About::Holidays { .. }) {
                format!("{name}, {wait}")
            } else {
                wait
            };
        }
    }
    Some(fact)
}
