use std::{
    collections::HashMap,
    sync::{Mutex, PoisonError},
    time::{Duration, SystemTime},
};

use tokio::time::Instant;
use url::{Origin, Url};
use zephium_core::search::SearchEngine;

use crate::{ReadRefusal, StatusRefusal};

const MAX_ORIGINS: usize = 512;
const SEARCH_GAP: Duration = Duration::from_secs(2);
const DEFAULT_RETRY: Duration = Duration::from_secs(60);
const MAX_RETRY: Duration = Duration::from_secs(24 * 60 * 60);

#[derive(Default)]
pub(crate) struct Pacing(Mutex<HashMap<Origin, Entry>>);

#[derive(Default)]
struct Entry {
    cooldown: Option<Instant>,
    next_search: Option<Instant>,
}

impl Pacing {
    fn update<T>(
        &self,
        url: &Url,
        now: Instant,
        apply: impl FnOnce(&mut HashMap<Origin, Entry>, Origin) -> T,
    ) -> T {
        let mut entries = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        entries.retain(|_, entry| {
            entry.cooldown.is_some_and(|until| until > now)
                || entry.next_search.is_some_and(|until| until > now)
        });
        apply(&mut entries, url.origin())
    }

    pub(crate) async fn admit(&self, url: &Url, search: bool) -> Result<(), ReadRefusal> {
        let search = search
            || SearchEngine::of_results_url(url).is_some()
            || (url.host_str() == Some("html.duckduckgo.com") && url.path() == "/html/");
        loop {
            let now = Instant::now();
            let wait = self.update(url, now, |entries, origin| {
                let entry = if let Some(entry) = entries.get_mut(&origin) {
                    entry
                } else if entries.len() == MAX_ORIGINS {
                    return Err(ReadRefusal::Status(StatusRefusal::RateLimited));
                } else if search {
                    entries.entry(origin).or_default()
                } else {
                    return Ok(None);
                };
                if entry.cooldown.is_some_and(|until| until > now) {
                    return Err(ReadRefusal::Status(StatusRefusal::RateLimited));
                }
                if search {
                    if let Some(until) = entry.next_search.filter(|&until| until > now) {
                        return Ok(Some(until));
                    }
                    entry.next_search = Some(now + SEARCH_GAP);
                }
                Ok(None)
            })?;
            match wait {
                Some(until) => tokio::time::sleep_until(until).await,
                None => return Ok(()),
            }
        }
    }

    pub(crate) fn back_off(&self, url: &Url, retry_after: Option<&str>) {
        let now = Instant::now();
        let until = now + retry_delay(retry_after, SystemTime::now());
        self.update(url, now, |entries, origin| {
            if entries.len() < MAX_ORIGINS || entries.contains_key(&origin) {
                let entry = entries.entry(origin).or_default();
                entry.cooldown = entry.cooldown.max(Some(until));
            }
        });
    }
}

fn retry_delay(value: Option<&str>, wall_time: SystemTime) -> Duration {
    value
        .and_then(|value| {
            let value = value.trim();
            if !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_digit()) {
                Some(Duration::from_secs(value.parse().unwrap_or(u64::MAX)))
            } else {
                Some(
                    httpdate::parse_http_date(value)
                        .ok()?
                        .duration_since(wall_time)
                        .unwrap_or_default(),
                )
            }
        })
        .unwrap_or(DEFAULT_RETRY)
        .min(MAX_RETRY)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retry_after_has_delta_and_date_forms_with_bounded_fallbacks() {
        let time = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000_000);
        let date = httpdate::fmt_http_date(time + Duration::from_secs(120));
        assert_eq!(retry_delay(Some(&date), time), Duration::from_secs(120));
        assert_eq!(retry_delay(Some("31"), time), Duration::from_secs(31));
        assert_eq!(retry_delay(Some("bad"), time), DEFAULT_RETRY);
        assert_eq!(retry_delay(Some("99999999999999999999"), time), MAX_RETRY);
    }

    #[tokio::test(start_paused = true)]
    async fn cooldown_is_exact_origin_and_searches_are_spaced() {
        let pacing = Pacing::default();
        let url = Url::parse("https://duckduckgo.com/?q=test").unwrap();
        let other_port = Url::parse("https://duckduckgo.com:8000/?q=test").unwrap();
        pacing.admit(&url, true).await.unwrap();
        let first = Instant::now();
        pacing.admit(&url, true).await.unwrap();
        assert_eq!(first.elapsed(), SEARCH_GAP);
        pacing.back_off(&url, Some("120"));
        pacing.back_off(&url, Some("5"));
        assert!(pacing.admit(&url, false).await.is_err());
        assert!(pacing.admit(&other_port, false).await.is_ok());
        tokio::time::advance(Duration::from_secs(119)).await;
        assert!(pacing.admit(&url, false).await.is_err());
        tokio::time::advance(Duration::from_secs(1)).await;
        assert!(pacing.admit(&url, false).await.is_ok());
    }
}
