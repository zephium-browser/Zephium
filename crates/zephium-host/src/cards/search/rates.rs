//! No query, amount or currency leaves the device. Record the attempt
//! before sending so cancellation, failure and restarts share one limit.
use super::*;
use std::{
    fs::{File, OpenOptions},
    io::{Read, Seek, Write},
    time::{SystemTime, UNIX_EPOCH},
};
use zephium_core::preferences::Preference;
use zephium_search::{InstantAnswer, Rates};

const TABLE: &str = "https://api.frankfurter.dev/v2/rates?base=EUR&providers=ECB";

enum Daily {
    Cached(Option<Rates>),
    Fetch(File),
}
fn reserve(path: &Path, day: u64) -> Option<Daily> {
    if path.symlink_metadata().is_ok_and(|m| !m.is_file()) {
        return None;
    }
    let mut file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(path)
        .ok()?;
    file.try_lock().ok()?;
    if file.metadata().ok()?.len() > 0 {
        let mut stamp = [0; 8];
        file.read_exact(&mut stamp).ok()?;
        if u64::from_le_bytes(stamp) >= day {
            let mut body = Vec::new();
            file.take(Rates::LIMIT as u64 + 1)
                .read_to_end(&mut body)
                .ok()?;
            return Some(Daily::Cached(Rates::parse(&body)));
        }
    }
    file.rewind().ok()?;
    file.set_len(0).ok()?;
    file.write_all(&day.to_le_bytes()).ok()?;
    file.sync_data().ok()?;
    Some(Daily::Fetch(file))
}

impl Search {
    /// `asks` says whether the person still waits for it where they typed.
    pub(super) async fn currency(
        &self,
        asks: impl Fn() -> bool,
        input: &str,
    ) -> Option<InstantAnswer> {
        let generation = self.settings.borrow().revision;
        let allowed = || {
            !self.private && self.ready.load(Ordering::Acquire) && asks() && {
                let settings = self.settings.borrow();
                settings.revision == generation && settings.value.enabled(Preference::CurrencyRates)
            }
        };
        if !allowed() {
            return None;
        }
        let owner = self.owner.upgrade()?;
        let mut cache = owner.rates.lock().await;
        let day = SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs() / 86400;
        if !allowed() {
            return None;
        }
        if cache.as_ref().is_none_or(|(date, _)| *date != day) {
            let path = self.rate_path.clone();
            let daily = tokio::task::spawn_blocking(move || reserve(&path, day))
                .await
                .ok()??;
            let table = match daily {
                Daily::Cached(table) => table,
                Daily::Fetch(mut file) => {
                    let builder = reqwest::Client::builder()
                        .https_only(true)
                        .redirect(reqwest::redirect::Policy::none())
                        .retry(reqwest::retry::never())
                        .timeout(Duration::from_secs(3));
                    let client = self.routes.client(builder).await.ok()?;
                    if !allowed() {
                        return None;
                    }
                    let mut response = client.get(TABLE).send().await.ok()?;
                    if !response.status().is_success() {
                        return None;
                    }
                    let mut bytes = Vec::new();
                    while let Some(chunk) = response.chunk().await.ok()? {
                        if bytes.len() + chunk.len() > Rates::LIMIT {
                            return None;
                        }
                        bytes.extend_from_slice(&chunk)
                    }
                    let table = Rates::parse(&bytes)?;
                    if !allowed() {
                        return None;
                    }
                    tokio::task::spawn_blocking(move || file.write_all(&bytes))
                        .await
                        .ok()?
                        .ok()?;
                    Some(table)
                }
            };
            *cache = Some((day, table));
        }
        if !allowed() {
            return None;
        }
        zephium_search::instant(input, cache.as_ref()?.1.as_ref())
    }
}

impl Search {
    /// What one of a money is worth in the one the person pays with, and how
    /// that is written. Nobody is told which: the rates of a day come as one.
    pub(in crate::cards) async fn worth(&self, money: &str) -> Option<(f64, String)> {
        const MANY: f64 = 1000.;
        let home = zephium_search::Home::get()?;
        let asks = zephium_search::foreign(&format!("1000 {money}"), &home.currency)?;
        let answer = self.currency(|| true, &asks);
        let answer = tokio::time::timeout(Duration::from_secs(4), answer).await;
        let Some(InstantAnswer::Currency { number, .. }) = answer.ok()? else {
            return None;
        };
        let unit = home.signs.into_iter().next().unwrap_or(home.currency);
        Some((number.parse::<f64>().ok()? / MANY, unit))
    }
}

impl WorkspaceSearch {
    /// Run on the window's worker. Drop the future on edit. Only a
    /// complete conversion may cause a refresh, never a partial prefix.
    pub async fn answer(&self, input: &str) -> Option<InstantAnswer> {
        if self.search.visible.window_scope() != Some(self.scope)
            || self.scope.profile != self.search.partition.profile()
        {
            return None;
        }
        if zephium_search::currency_query(input) {
            return tokio::time::timeout(
                Duration::from_secs(4),
                self.search
                    .currency(|| self.search.visible.active_scope(self.scope), input),
            )
            .await
            .ok()?;
        }
        zephium_search::instant(input, None)
    }
}

#[test]
fn one_attempt_survives_concurrent_windows_cancellation_and_restart() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("rates");
    let Some(Daily::Fetch(first)) = reserve(&path, 1) else {
        panic!()
    };
    assert!(reserve(&path, 1).is_none());
    drop(first);
    assert!(matches!(reserve(&path, 1), Some(Daily::Cached(None))));
    assert!(matches!(reserve(&path, 2), Some(Daily::Fetch(_))));
    assert!(matches!(reserve(&path, 1), Some(Daily::Cached(None))));
}
