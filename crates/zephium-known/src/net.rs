//! The one way out: https only, no cookies, no referrer, bounded answers, and
//! no host asked more than it would like.

use std::{
    collections::HashMap,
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

const USER_AGENT: &str = "Zephium/2.0 (desktop browser)";
/// Wikimedia and MET Norway ask that the name also carry a way to reach who
/// makes the program: a web address or a mail address. It has to be set before
/// this ships; without one Wikipedia answers about ten requests a minute.
const CONTACT: &str = "";

const MAX_ANSWER: u64 = 1024 * 1024;
const PER_HOST: usize = 2;
const WIKI_GAP: Duration = Duration::from_millis(100);
const MAX_CLOSED: Duration = Duration::from_secs(24 * 60 * 60);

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
            wiki: tokio::sync::Mutex::new(Instant::now()),
        }))
    }

    pub async fn get(&self, url: &Url, since: Option<&str>) -> Result<Answer, Failed> {
        match self {
            Self::Live(live) => live.get(url, since).await,
            #[cfg(test)]
            Self::Recorded(recorded) => recorded.get(url, since),
        }
    }

    /// The answer read as JSON, or None where the source has no such thing.
    pub async fn json<T: DeserializeOwned>(&self, url: &Url) -> Result<Option<T>, Failed> {
        let answer = self.get(url, None).await?;
        match answer.status {
            404 => Ok(None),
            200 => serde_json::from_slice(&answer.body)
                .map(Some)
                .map_err(|_| Failed),
            _ => Err(Failed),
        }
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
}

impl Host {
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
    /// When the encyclopedia may be asked next.
    wiki: tokio::sync::Mutex<Instant>,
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
                    .user_agent(user_agent())
                    .connect_timeout(Duration::from_secs(4))
                    .timeout(Duration::from_secs(6));
                self.routes
                    .service_client(builder)
                    .await
                    .map_err(|_| Failed)
            })
            .await
    }

    async fn get(&self, url: &Url, since: Option<&str>) -> Result<Answer, Failed> {
        let name = url.host_str().ok_or(Failed)?;
        let host = self
            .hosts
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .entry(name.to_owned())
            .or_insert_with(|| {
                Arc::new(Host {
                    slots: Semaphore::new(PER_HOST),
                    closed: Mutex::default(),
                })
            })
            .clone();
        host.open()?;
        let _slot = host.slots.acquire().await.map_err(|_| Failed)?;
        if name.ends_with(".wikipedia.org") {
            let mut next = self.wiki.lock().await;
            tokio::time::sleep_until(*next).await;
            *next = Instant::now() + WIKI_GAP;
        }
        host.open()?;
        let mut request = self
            .client()
            .await?
            .get(url.clone())
            .header(header::ACCEPT_ENCODING, "gzip");
        if let Some(since) = since {
            request = request.header(header::IF_MODIFIED_SINCE, since);
        }
        let mut response = request.send().await.map_err(|_| Failed)?;
        let status = response.status().as_u16();
        let text = |name: header::HeaderName| {
            response
                .headers()
                .get(name)
                .and_then(|value| value.to_str().ok())
                .map(str::to_owned)
        };
        if matches!(status, 429 | 503) {
            if let Some(wait) = text(header::RETRY_AFTER).and_then(|v| retry_after(&v)) {
                *host.closed.lock().unwrap_or_else(PoisonError::into_inner) =
                    Some(Instant::now() + wait.min(MAX_CLOSED));
            }
            return Err(Failed);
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
        if !(kind.eq_ignore_ascii_case("application/json") || kind.ends_with("+json")) {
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

fn user_agent() -> String {
    if CONTACT.is_empty() {
        USER_AGENT.to_owned()
    } else {
        format!("{USER_AGENT} {CONTACT}")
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
