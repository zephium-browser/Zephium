//! Only a completed look moves the deadline. The evidence, edge and result
//! are one product transaction, so an interrupted look is safe to repeat.
use super::*;
use records::safe;
use serde::{Deserialize, Serialize};
use zephium_search::{Money, PriceReading, Request, Subject};

mod findings;
mod passages;
mod plan;
#[cfg(test)]
mod tests;
mod worker;
pub use plan::*;

pub const HOURLY: u32 = 60;
const HISTORY: usize = 32;
const MAX_WATCHES: usize = 128;
const MAX_SEEN: usize = 1024;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Start {
    pub card: CardId,
    pub changed: Revision,
    pub target: Target,
    pub minutes: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Target {
    Place(Watch),
    Price {
        url: String,
        /// A guide names several products on one page.
        product: Option<String>,
        currency: String,
        below: i64,
    },
    Search {
        query: String,
    },
}

pub(super) fn valid_place(w: &Watch) -> bool {
    w.at.valid()
        && safe(&w.at.url, 8192)
        && safe(&w.at.selector, 2048)
        && (w.at.quote.is_empty() || safe(&w.at.quote, 4096))
        && !matches!(&w.condition, Condition::TextEquals(s) if !safe(s,4096))
}

impl Target {
    fn valid(&self) -> bool {
        match self {
            Self::Place(w) => valid_place(w),
            Self::Price {
                url,
                product,
                currency,
                below,
            } => {
                valid_url(url)
                    && watch_address(url)
                    && safe(url, 8192)
                    && *below > 0
                    && currency.len() == 3
                    && currency.bytes().all(|c| c.is_ascii_uppercase())
                    && product.as_ref().is_none_or(|name| safe(name, 320))
            }
            Self::Search { query } => safe(query, 2048),
        }
    }
}

impl Start {
    pub fn description(&self) -> String {
        match &self.target {
            Target::Search { query } => format!("Tell you about new results for “{query}”"),
            Target::Price {
                currency,
                below,
                product,
                ..
            } => format!(
                "Tell you when {} costs less than {below} {currency}",
                product.as_deref().unwrap_or("this product")
            ),
            Target::Place(w) => format!("Watch “{}”", w.at.quote),
        }
    }
    pub fn source_name(&self) -> String {
        let url = match &self.target {
            Target::Price { url, .. } => url,
            Target::Place(w) => &w.at.url,
            Target::Search { .. } => return "Web search".into(),
        };
        sites::host_of(url).unwrap_or_default()
    }
}

#[derive(Clone)]
pub enum WatchAsk {
    Start(Start),
    Pin(Revision, Box<Options>),
    Edit(Key, Box<Options>),
    Seen(Key, String, bool),
    UndoSeen(Key, String),
    MakeTask(Key, String),
    Interval(Key, u32),
    Limit(Key, i64),
    Pause(Key, bool),
    UseSignIn(Key, bool),
    Stop(Key),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Key {
    pub task: ResourceId,
    pub generation: ResourceId,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Method {
    PublicPlace,
    SignedInPlace,
    Price(PriceReading),
    Search,
}

impl Method {
    pub fn description(self) -> &'static str {
        match self {
            Self::PublicPlace => "Public page",
            Self::SignedInPlace => "Signed-in page",
            Self::Price(PriceReading::ProductPage) => "Product page",
            Self::Price(PriceReading::Guide) => "Buying guide",
            Self::Price(PriceReading::Result) => "Search result",
            Self::Search => "New search result",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sample {
    pub captured_ms: i64,
    pub method: Method,
    pub value: String,
    pub url: Option<String>,
    pub matched: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Watching {
    #[serde(default)]
    pub plan: Option<Plan>,
    pub key: Key,
    pub scope: Scope,
    pub target: Target,
    pub request: Option<Request>,
    pub minutes: u32,
    pub signed_in: bool,
    pub paused: bool,
    pub next_ms: i64,
    pub last_look_ms: Option<i64>,
    pub last_error: Option<String>,
    pub history: Vec<Sample>,
    failures: u8,
    seen: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Waiting {
    Battery,
    Ended,
    Paused,
    Offline,
    Disabled,
    Looking,
    Until(i64),
    Retry(i64),
    Due,
}

impl Watching {
    pub(crate) fn new(
        scope: Scope,
        task: ResourceId,
        target: Target,
        minutes: u32,
        now: i64,
    ) -> Self {
        let spread = u128::from_be_bytes(task.bytes()) % 60_000;
        Self {
            plan: None,
            key: Key {
                task,
                generation: ResourceId::generate(),
            },
            scope,
            target,
            request: None,
            minutes,
            signed_in: false,
            paused: false,
            next_ms: now.saturating_add(spread as i64 + 1),
            last_look_ms: None,
            last_error: None,
            history: vec![],
            failures: 0,
            seen: vec![],
        }
    }

    #[cfg(debug_assertions)]
    pub fn preview(scope: Scope, options: Options, now: i64) -> Option<Self> {
        let mut row = Self::new(
            scope,
            ResourceId::generate(),
            options.target()?,
            options.minutes,
            now,
        );
        row.plan = Some(Plan::new(options));
        Some(row)
    }

    pub fn last_value(&self) -> Option<&Sample> {
        self.history.last()
    }

    pub fn waiting(&self, now: i64, online: bool) -> Waiting {
        if self.ended(now) {
            Waiting::Ended
        } else if self.paused {
            Waiting::Paused
        } else if self.next_ms <= now && !online {
            Waiting::Offline
        } else if self.next_ms <= now {
            Waiting::Due
        } else if self.failures > 0 {
            Waiting::Retry(self.next_ms)
        } else {
            Waiting::Until(self.next_ms)
        }
    }

    fn delay(&self) -> i64 {
        let normal = i64::from(self.minutes) * 60_000;
        normal
            .saturating_mul(1 << self.failures.min(8))
            .min(normal.max(86_400_000))
    }

    fn record(&mut self, now: i64, result: Result<Sample, Problem>) -> bool {
        self.last_look_ms = Some(now);
        let mut notify = false;
        match result {
            Err(why) => {
                self.failures = self.failures.saturating_add(1);
                self.last_error = Some(why.words().into());
            }
            Ok(sample) => {
                self.failures = 0;
                self.last_error = None;
                notify = sample.matched && self.last_value().is_none_or(|last| !last.matched);
                if self.history.len() >= HISTORY {
                    self.history.remove(0);
                }
                self.history.push(sample);
            }
        }
        self.next_ms = now.saturating_add(self.delay());
        notify
    }

    pub(super) fn valid(&self, profile: ProfileId, id: ResourceId) -> bool {
        self.key.task == id
            && self.plan.as_ref().is_none_or(|p| p.valid(self))
            && self.target.valid()
            && match &self.target {
                Target::Place(_) => self.request.is_none(),
                Target::Price { .. } => true,
                Target::Search { query } => {
                    self.request.as_ref().is_some_and(|r| r.query == *query)
                }
            }
            && self.last_error.as_ref().is_none_or(|msg| safe(msg, 256))
            && self.history.iter().all(|sample| {
                safe(&sample.value, 1024)
                    && sample
                        .url
                        .as_ref()
                        .is_none_or(|url| valid_url(url) && safe(url, 8192))
            })
            && self
                .seen
                .iter()
                .all(|key| key.len() == 64 && key.bytes().all(|b| b.is_ascii_hexdigit()))
            && self.scope.profile == profile
            && self.minutes >= 10
            && self.history.len() <= HISTORY
            && self.seen.len() <= MAX_SEEN
            && (!self.signed_in || matches!(self.target, Target::Place(_)))
            && self
                .request
                .as_ref()
                .is_none_or(|r| r.check().is_ok() && safe(&r.query, 2048))
    }
}

pub enum Reading {
    Passages(Vec<String>),
    Sync(Box<Sync>),
    Place(Observation, String),
    Absent,
    Price(Money, PriceReading),
    Results(Box<Subject>),
}

#[derive(Clone, Copy, Debug)]
pub enum Problem {
    Account,
    Cloud,
    Allowance,
    Conflict,
    Gone,
    Person,
    SignIn,
    Blocked,
    Changed,
    Currency,
    Unavailable,
    Timeout,
    Search,
    Unsafe,
}

impl Problem {
    pub fn words(self) -> &'static str {
        match self {
            Self::Account => "Sign back into the same account to sync. Local watches still work.",
            Self::Cloud => "Cloud watching is unavailable. You can still watch locally.",
            Self::Allowance => "Monthly checks used up. Local watches still work.",
            Self::Conflict => "This watch changed on another device. Check your account.",
            Self::Gone => "This page is gone. I kept the last value.",
            Self::Person => "This page needs you to confirm you’re a person.",
            Self::SignIn => "This page asks you to sign in.",
            Self::Blocked => "This site won’t let Zephium read the page.",
            Self::Changed => "I couldn’t find the same item on this page.",
            Self::Currency => "The currency changed. I kept the last price.",
            Self::Unavailable => "I couldn’t read this page. I’ll try again later.",
            Self::Timeout => "The page took too long to answer.",
            Self::Search => "I couldn’t check all the results. I’ll try again later.",
            Self::Unsafe => "I can’t safely read or keep this value.",
        }
    }
}

fn results(
    subject: &Subject,
    baseline: bool,
) -> impl Iterator<Item = (String, &zephium_search::Item)> {
    subject.hits().iter().filter_map(move |hit| {
        // Saved session links carry only a title and address. They were
        // already shown, even if their price or date is no longer available.
        if !baseline && !hit.fits(&subject.request().refine) {
            return None;
        }
        let item = &hit.first.item;
        let key = hit.page_identity()?;
        (safe(&key, 1024) && safe(&item.title, 1024) && safe(item.url.as_str(), 2048))
            .then(|| (zephium_core::work::context::url_revision(&key), item))
    })
}

impl Watching {
    fn sample(&mut self, now: i64, reading: Reading) -> Result<Sample, Problem> {
        let (method, value, url, matched) = match (&self.target, reading) {
            (Target::Place(w), Reading::Place(value, text)) => {
                let method = if self.signed_in {
                    Method::SignedInPlace
                } else {
                    Method::PublicPlace
                };
                (
                    method,
                    text.clone(),
                    Some(w.at.url.clone()),
                    match self
                        .plan
                        .as_ref()
                        .and_then(|p| Rule::parse(&p.options.words))
                    {
                        Some(Rule::Change) => self.last_value().is_some_and(|s| s.value != text),
                        Some(Rule::Price(..)) | None => w.satisfied(&w.at, &value),
                        Some(rule) => rule.matches(&text),
                    },
                )
            }
            (Target::Place(w), Reading::Absent) if w.condition == Condition::Appeared => {
                let method = if self.signed_in {
                    Method::SignedInPlace
                } else {
                    Method::PublicPlace
                };
                (method, "Not present".into(), Some(w.at.url.clone()), false)
            }
            (
                Target::Price {
                    currency,
                    below,
                    url,
                    product,
                },
                Reading::Price(money, method),
            ) => {
                if money.currency != *currency {
                    return Err(Problem::Currency);
                }
                if !money.valid() || product.is_some() != (method == PriceReading::Guide) {
                    return Err(Problem::Changed);
                }
                let whole = money
                    .amount
                    .split('.')
                    .next()
                    .and_then(|v| v.parse::<u64>().ok())
                    .ok_or(Problem::Changed)?;
                (
                    Method::Price(method),
                    format!("{} {}", money.amount, currency),
                    Some(url.clone()),
                    whole < *below as u64,
                )
            }
            (Target::Search { .. }, Reading::Results(subject)) => {
                if self.request.as_ref() != Some(subject.request())
                    || !subject.failures().is_empty()
                {
                    return Err(Problem::Search);
                }
                let mut new = None;
                for (key, item) in results(&subject, false) {
                    if !self.seen.contains(&key) {
                        new.get_or_insert(item);
                    }
                    self.seen.retain(|v| v != &key);
                    self.seen.push(key);
                }
                if self.seen.len() > MAX_SEEN {
                    self.seen.drain(..self.seen.len() - MAX_SEEN);
                }
                match new {
                    Some(item) => (
                        Method::Search,
                        item.title.clone(),
                        Some(item.url.to_string()),
                        true,
                    ),
                    None => (Method::Search, "No new results".into(), None, false),
                }
            }
            _ => return Err(Problem::Changed),
        };
        if !safe(&value, 1024) {
            return Err(Problem::Unsafe);
        }
        Ok(Sample {
            captured_ms: now,
            method,
            value,
            url,
            matched,
        })
    }
}

pub fn watch_address(url: &str) -> bool {
    if url.starts_with("https://") {
        return true;
    }
    #[cfg(all(debug_assertions, feature = "watch-check"))]
    if fixture_url(url) {
        return true;
    }
    false
}

#[cfg(all(debug_assertions, feature = "watch-check"))]
pub fn fixture_url(url: &str) -> bool {
    std::env::var("ZEPHIUM_CHECK_ONLY").as_deref() == Ok("watch")
        && std::env::var("ZEPHIUM_CHECK_PORT")
            .ok()
            .and_then(|s| s.parse::<u16>().ok())
            .is_some_and(|port| port > 0 && url == format!("http://127.0.0.1:{port}/watch"))
}

#[cfg(all(debug_assertions, feature = "watch-check"))]
impl ProductService {
    pub async fn check_price(&self, scope: Scope, title: String) -> Result<(), Error> {
        self.on_worker(move |w| {
            let row = w
                .watches(Some(scope.space))?
                .into_iter()
                .next()
                .ok_or(Error::Missing)?;
            if !matches!(&row.target,Target::Price{url,..} if fixture_url(url)) {
                return Err(Error::Invalid);
            }
            let amount = title
                .strip_prefix("Camera · $")
                .ok_or(Error::Invalid)?
                .to_string();
            w.now = row.next_ms;
            w.finish_look(
                row.key,
                row.next_ms,
                Ok(Reading::Price(
                    Money {
                        currency: "USD".into(),
                        amount,
                    },
                    PriceReading::ProductPage,
                )),
            )
        })
        .await
    }
}
