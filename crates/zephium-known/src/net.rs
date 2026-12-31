//! The one way out: https only, no cookies, no referrer, bounded answers, and
//! no host asked more than it would like.

use std::{
    collections::{HashMap, VecDeque},
    io::Read,
    sync::{Arc, Mutex, PoisonError},
    time::{Duration, SystemTime},
};

use reqwest::{header, redirect, Client};
use serde::de::DeserializeOwned;
use tokio::{
    sync::{OnceCell, Semaphore},
    time::Instant,
};
use url::Url;
use zephium_public_fetch::RouteSource;

/// The program and where its makers are found, which the sources ask for.
/// Nothing about the person who uses it.
const USER_AGENT: &str = "Zephium/2.0 (https://zephium.app)";

const MAX_ANSWER: u64 = 1024 * 1024;
const PER_HOST: usize = 2;
const WIKI_GAP: Duration = Duration::from_millis(100);
/// What the package registry allows.
const SLOW_GAP: Duration = Duration::from_secs(1);
const MAX_CLOSED: Duration = Duration::from_secs(24 * 60 * 60);
/// Where a source says wait and not how long.
const CLOSED: Duration = Duration::from_secs(5);
/// How long a host with a budget is left alone after it failed, was not
/// reached, or refused.
const AFTER_ERROR: Duration = Duration::from_secs(60);
const AFTER_SILENCE: Duration = Duration::from_secs(30);
const AFTER_REFUSAL: Duration = Duration::from_secs(60 * 60);
/// The one host that writes its JSON as plain text.
const AS_TEXT: &str = "raw.githubusercontent.com";

const MINUTE: Duration = Duration::from_secs(60);

/// The most requests a host is sent in how long, for those that are asked for
/// facts. Well under what each allows one who asks without a key.
fn budget(host: &str) -> Option<(usize, Duration)> {
    Some(match host {
        "openholidaysapi.org" | "www.gov.uk" => (30, MINUTE),
        "api.stackexchange.com" => (20, MINUTE),
        "world.openfoodfacts.org" | "search.openfoodfacts.org" => (10, MINUTE),
        "endoflife.date" | "api.osv.dev" => (30, MINUTE),
        "api.github.com" => (40, 60 * MINUTE),
        "luftdaten.umweltbundesamt.de" | "api.gios.gov.pl" => (20, MINUTE),
        "api.openligadb.de" | "raw.githubusercontent.com" => (20, MINUTE),
        _ => return None,
    })
}

/// No answer, or one that cannot be used. Says nothing about what was asked.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Failed;

#[derive(Debug, Default)]
pub(crate) struct Answer {
    /// 200, 304 or 404; every other one is a failure.
    pub status: u16,
    pub body: Vec<u8>,
    /// Seconds since 1970.
    pub expires: Option<i64>,
    pub modified: Option<String>,
}

pub(crate) enum Net {
    Live(Box<Live>),
    #[cfg(test)]
    Recorded(crate::tests::Recorded),
}

impl Net {
    pub fn live(routes: RouteSource) -> Self {
        Self::Live(Box::new(Live {
            routes,
            client: OnceCell::new(),
            hosts: Mutex::default(),
        }))
    }

    pub async fn get(&self, url: &Url, since: Option<&str>) -> Result<Answer, Failed> {
        match self {
            Self::Live(live) => live.send(url, since, None).await,
            #[cfg(test)]
            Self::Recorded(recorded) => recorded.get(url, since),
        }
    }

    /// A question too long for an address, sent as JSON.
    pub async fn post<T: DeserializeOwned>(
        &self,
        url: &Url,
        body: &serde_json::Value,
    ) -> Result<Option<T>, Failed> {
        let answer = match self {
            Self::Live(live) => live.send(url, None, Some(body.to_string())).await?,
            #[cfg(test)]
            Self::Recorded(recorded) => recorded.post(url, body)?,
        };
        read(&answer)
    }

    /// Whether this host asked to be left alone for now.
    pub fn closed(&self, host: &str) -> bool {
        match self {
            Self::Live(live) => live.host(host).open().is_err(),
            #[cfg(test)]
            Self::Recorded(recorded) => recorded.closed(),
        }
    }

    /// Leaves a host alone for as long as it asked inside an answer.
    pub fn rest(&self, host: &str, seconds: u64) {
        match self {
            Self::Live(live) => live.host(host).close(Duration::from_secs(seconds)),
            #[cfg(test)]
            Self::Recorded(_) => {}
        }
    }

    /// The answer read as JSON, or None where the source has no such thing.
    pub async fn json<T: DeserializeOwned>(&self, url: &Url) -> Result<Option<T>, Failed> {
        read(&self.get(url, None).await?)
    }
}

fn read<T: DeserializeOwned>(answer: &Answer) -> Result<Option<T>, Failed> {
    match answer.status {
        404 => Ok(None),
        200 => serde_json::from_slice(&answer.body)
            .map(Some)
            .map_err(|_| Failed),
        _ => Err(Failed),
    }
}

/// An address of a source with its question written into it.
pub(crate) fn url(base: &str, query: &[(&str, &str)]) -> Result<Url, Failed> {
    let mut url = Url::parse(base).map_err(|_| Failed)?;
    if !query.is_empty() {
        url.query_pairs_mut().extend_pairs(query);
    }
    Ok(url)
}

/// An address with `name` as one more step of its path.
pub(crate) fn under(base: &str, name: &str) -> Result<Url, Failed> {
    let mut url = Url::parse(base).map_err(|_| Failed)?;
    url.path_segments_mut()
        .map_err(|()| Failed)?
        .pop_if_empty()
        .push(name);
    Ok(url)
}

struct Host {
    slots: Semaphore,
    closed: Mutex<Option<Instant>>,
    /// The least time between two requests, and when the next may leave.
    gap: Duration,
    next: tokio::sync::Mutex<Instant>,
    budget: Option<(usize, Duration)>,
    /// When the requests that still count against the budget left.
    sent: Mutex<VecDeque<Instant>>,
}

impl Host {
    /// Counts one request, or refuses it where the budget is spent.
    fn spend(&self) -> Result<(), Failed> {
        let Some((most, per)) = self.budget else {
            return Ok(());
        };
        let mut sent = self.sent.lock().unwrap_or_else(PoisonError::into_inner);
        while sent.front().is_some_and(|at| at.elapsed() >= per) {
            sent.pop_front();
        }
        if sent.len() >= most {
            return Err(Failed);
        }
        sent.push_back(Instant::now());
        Ok(())
    }

    fn close(&self, wait: Duration) {
        let until = Instant::now() + wait.min(MAX_CLOSED);
        let mut closed = self.closed.lock().unwrap_or_else(PoisonError::into_inner);
        *closed = (*closed).max(Some(until));
    }

    fn open(&self) -> Result<(), Failed> {
        let closed = self.closed.lock().unwrap_or_else(PoisonError::into_inner);
        match *closed {
            Some(until) if Instant::now() < until => Err(Failed),
            _ => Ok(()),
        }
    }
}

pub(crate) struct Live {
    routes: RouteSource,
    client: OnceCell<Client>,
    hosts: Mutex<HashMap<String, Arc<Host>>>,
}

impl Live {
    async fn client(&self) -> Result<&Client, Failed> {
        self.client
            .get_or_try_init(|| async {
                let same_host = redirect::Policy::custom(|attempt| {
                    let host = attempt.previous().first().and_then(Url::host_str);
                    if attempt.previous().len() > 2 || attempt.url().host_str() != host {
                        attempt.stop()
                    } else {
                        attempt.follow()
                    }
                });
                let builder = Client::builder()
                    .https_only(true)
                    .referer(false)
                    .redirect(same_host)
                    .user_agent(USER_AGENT)
                    .connect_timeout(Duration::from_secs(4))
                    .timeout(Duration::from_secs(6));
                self.routes.client(builder).await.map_err(|_| Failed)
            })
            .await
    }

    /// The encyclopedia's languages and its pictures are one host: they are
    /// counted together.
    fn host(&self, name: &str) -> Arc<Host> {
        let wikimedia = [".wikipedia.org", ".wiktionary.org", ".wikivoyage.org"];
        let name =
            if wikimedia.iter().any(|end| name.ends_with(end)) || name == "commons.wikimedia.org" {
                "wikipedia.org"
            } else {
                name
            };
        self.hosts
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .entry(name.to_owned())
            .or_insert_with(|| {
                let gap = match name {
                    "wikipedia.org" => WIKI_GAP,
                    "crates.io" => SLOW_GAP,
                    _ => Duration::ZERO,
                };
                Arc::new(Host {
                    slots: Semaphore::new(PER_HOST),
                    closed: Mutex::default(),
                    gap,
                    next: tokio::sync::Mutex::new(Instant::now()),
                    budget: budget(name),
                    sent: Mutex::default(),
                })
            })
            .clone()
    }

    async fn send(
        &self,
        url: &Url,
        since: Option<&str>,
        body: Option<String>,
    ) -> Result<Answer, Failed> {
        let name = url.host_str().ok_or(Failed)?;
        let host = self.host(name);
        host.open()?;
        let _slot = host.slots.acquire().await.map_err(|_| Failed)?;
        if !host.gap.is_zero() {
            let mut next = host.next.lock().await;
            tokio::time::sleep_until(*next).await;
            *next = Instant::now() + host.gap;
        }
        host.open()?;
        host.spend()?;
        let client = self.client().await?;
        let request = match body {
            Some(body) => client
                .post(url.clone())
                .header(header::CONTENT_TYPE, "application/json")
                .body(body),
            None => client.get(url.clone()),
        };
        let mut request = request.header(header::ACCEPT_ENCODING, "gzip");
        if let Some(since) = since {
            request = request.header(header::IF_MODIFIED_SINCE, since);
        }
        let mut response = request.send().await.map_err(|_| {
            if host.budget.is_some() {
                host.close(AFTER_SILENCE);
            }
            Failed
        })?;
        let status = response.status().as_u16();
        let text = |name: header::HeaderName| {
            response
                .headers()
                .get(name)
                .and_then(|value| value.to_str().ok())
                .map(str::to_owned)
        };
        let counted = |name: &str| {
            let value = response.headers().get(name)?.to_str().ok()?;
            value.parse::<u64>().ok()
        };
        // A host that counts for us says when its count starts again.
        if counted("x-ratelimit-remaining") == Some(0)
            && let Some(reset) = counted("x-ratelimit-reset")
        {
            let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH);
            let now = now.map_or(0, |since| since.as_secs());
            host.close(Duration::from_secs(reset.saturating_sub(now)));
        }
        if matches!(status, 429 | 503) {
            let wait = text(header::RETRY_AFTER).and_then(|v| retry_after(&v));
            host.close(wait.unwrap_or(CLOSED));
            return Err(Failed);
        }
        if host.budget.is_some() && !matches!(status, 200 | 203 | 304 | 404) {
            let wait = if matches!(status, 401 | 403) {
                AFTER_REFUSAL
            } else {
                AFTER_ERROR
            };
            host.close(wait);
        }
        let mut answer = Answer {
            status: if status == 203 { 200 } else { status },
            expires: text(header::EXPIRES).and_then(|v| seconds(&v)),
            modified: text(header::LAST_MODIFIED),
            body: Vec::new(),
        };
        match answer.status {
            304 | 404 => return Ok(answer),
            200 => {}
            _ => return Err(Failed),
        }
        let kind = text(header::CONTENT_TYPE).unwrap_or_default();
        let kind = kind.split(';').next().unwrap_or_default().trim();
        let json = kind.eq_ignore_ascii_case("application/json") || kind.ends_with("+json");
        let as_text = name == AS_TEXT && kind.eq_ignore_ascii_case("text/plain");
        if !(json || as_text) {
            // A page where data was asked for is a check for robots or a wall.
            if host.budget.is_some() {
                host.close(AFTER_REFUSAL);
            }
            return Err(Failed);
        }
        let packed = match text(header::CONTENT_ENCODING).as_deref() {
            None | Some("identity") => false,
            Some("gzip") => true,
            Some(_) => return Err(Failed),
        };
        while let Some(chunk) = response.chunk().await.map_err(|_| Failed)? {
            if (answer.body.len() + chunk.len()) as u64 > MAX_ANSWER {
                return Err(Failed);
            }
            answer.body.extend_from_slice(&chunk);
        }
        if packed {
            let mut plain = Vec::new();
            flate2::read::GzDecoder::new(answer.body.as_slice())
                .take(MAX_ANSWER + 1)
                .read_to_end(&mut plain)
                .map_err(|_| Failed)?;
            if plain.len() as u64 > MAX_ANSWER {
                return Err(Failed);
            }
            answer.body = plain;
        }
        Ok(answer)
    }
}

fn seconds(date: &str) -> Option<i64> {
    let date = httpdate::parse_http_date(date).ok()?;
    let since = date.duration_since(SystemTime::UNIX_EPOCH).ok()?;
    i64::try_from(since.as_secs()).ok()
}

fn retry_after(value: &str) -> Option<Duration> {
    match value.trim().parse() {
        Ok(wait) => Some(Duration::from_secs(wait)),
        Err(_) => httpdate::parse_http_date(value)
            .ok()?
            .duration_since(SystemTime::now())
            .ok(),
    }
}
