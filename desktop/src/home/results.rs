use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use tokio::sync::oneshot;
use tokio::time::{self, Instant};
use zephium_app::home::{HomeCommand, Reply, ResultsDocument, ResultsRefusal, SpreadPage};
use zephium_core::home::MapId;
use zephium_core::ports::engine::DocumentReadRefusal;
use zephium_core::search::SearchEngine;
use zephium_map::session::{Expect, Failure};
use zephium_map_driver::{
    inspect_results, FetchRequest, Fetcher, Reading, ResultsPage, ResultsSource,
};

use super::{Command, Dispatch};

const RESULTS_LOAD_TIMEOUT: Duration = Duration::from_secs(12);
pub(super) const RESULTS_READ_TIMEOUT: Duration = Duration::from_secs(8);
const RESULTS_REREAD_INTERVAL: Duration = Duration::from_millis(750);
pub(super) const MAX_RESULTS_REREADS: u32 = 8;

#[derive(Clone, Copy)]
pub(super) struct Budgets {
    pub(super) load: Duration,
    pub(super) read: Duration,
    pub(super) interval: Duration,
}

impl Default for Budgets {
    fn default() -> Self {
        Self {
            load: RESULTS_LOAD_TIMEOUT,
            read: RESULTS_READ_TIMEOUT,
            interval: RESULTS_REREAD_INTERVAL,
        }
    }
}

#[derive(Default)]
pub(super) struct ReadStats {
    pub(super) results_ms: u32,
    pub(super) load_ms: u32,
    pub(super) first_read_ms: u32,
    pub(super) asked: u32,
    pub(super) answered: u32,
    pub(super) rereads: u32,
    pub(super) dropped: BTreeMap<&'static str, u32>,
    pub(super) parse_limits: BTreeMap<&'static str, u32>,
}

#[derive(Clone)]
pub(super) struct ShellResults {
    pub(super) dispatch: Dispatch,
    pub(super) desk: Option<(zephium_core::home::SearchId, zephium_app::ImportDestination)>,
    pub(super) map: MapId,
    pub(super) engine: SearchEngine,
    pub(super) query: String,
    pub(super) budgets: Budgets,
    pub(super) stats: Arc<Mutex<ReadStats>>,
}

struct Abandon(Dispatch, MapId);

impl Drop for Abandon {
    fn drop(&mut self) {
        let _ = (self.0)(Command::Home(Box::new(HomeCommand::ReadAbandoned {
            map: self.1,
        })));
    }
}

type Answer = Result<ResultsDocument, ResultsRefusal>;

fn reply() -> (Reply<Answer>, oneshot::Receiver<Answer>) {
    let (send, receive) = oneshot::channel();
    let done = Reply::new(move |answer| {
        let _ = send.send(answer);
    });
    (done, receive)
}

fn spent(started: Instant) -> u32 {
    u32::try_from(started.elapsed().as_millis()).unwrap_or(u32::MAX)
}

fn refusal(refusal: ResultsRefusal) -> (&'static str, Failure) {
    match refusal {
        ResultsRefusal::Challenge => ("challenge", Failure::Challenge),
        ResultsRefusal::Redirected => ("redirected", Failure::Consent),
        ResultsRefusal::Unknown => ("unknown", Failure::Unavailable),
        ResultsRefusal::Unavailable => ("unavailable", Failure::Unavailable),
        ResultsRefusal::Dispatch => ("dispatch", Failure::Unavailable),
        ResultsRefusal::Document(reason) => match reason {
            DocumentReadRefusal::NoView => ("no_view", Failure::Unavailable),
            DocumentReadRefusal::NotCommitted => ("not_committed", Failure::Unavailable),
            DocumentReadRefusal::DocumentChanged => ("document_changed", Failure::Unavailable),
            DocumentReadRefusal::Evaluation => ("evaluation", Failure::Unavailable),
            DocumentReadRefusal::Empty => ("empty", Failure::Unreadable),
            DocumentReadRefusal::Invalid => ("invalid", Failure::Unreadable),
            DocumentReadRefusal::Limit => ("snapshot_limit", Failure::Limit),
            DocumentReadRefusal::CallbackDropped => ("callback_dropped", Failure::Unavailable),
        },
    }
}

impl ShellResults {
    fn stats(&self) -> MutexGuard<'_, ReadStats> {
        self.stats.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn dropped(&self, class: &'static str, failure: Failure) -> Failure {
        *self.stats().dropped.entry(class).or_default() += 1;
        failure
    }

    fn decode_answer(
        &self,
        answer: Result<Answer, oneshot::error::RecvError>,
    ) -> Result<ResultsPage, Failure> {
        match answer {
            Ok(Ok(document)) => {
                self.stats().answered += 1;
                Ok(ResultsPage {
                    url: document.url,
                    html: document.html.0,
                    truncated: document.truncated,
                })
            }
            Ok(Err(error)) => {
                let (class, failure) = refusal(error);
                Err(self.dropped(class, failure))
            }
            Err(_) => Err(self.dropped("reply_dropped", Failure::Unavailable)),
        }
    }

    async fn first_reply(
        &self,
        url: tauri::Url,
        reread: bool,
    ) -> Result<oneshot::Receiver<Answer>, Failure> {
        let (done, mut answer) = reply();
        let (ready, loaded) = oneshot::channel();
        let ready = Reply::new(move |()| {
            let _ = ready.send(());
        });
        let command = match self.desk {
            Some((search, owner)) => HomeCommand::ReadDeskResults {
                reread,
                search,
                owner,
                map: self.map,
                url,
                ready,
                done,
            },
            None => HomeCommand::ReadResults {
                map: self.map,
                url,
                ready,
                done,
            },
        };
        if !(self.dispatch)(Command::Home(Box::new(command))) {
            return Err(self.dropped("load_dispatch", Failure::Unavailable));
        }
        let load = async {
            tokio::select! {
                biased;
                Ok(()) = loaded => Ok(answer),
                reply = &mut answer => Err(match reply {
                    Ok(Err(error)) => {
                        let (class, failure) = refusal(error);
                        self.dropped(class, failure)
                    }
                    _ => self.dropped("load_reply_dropped", Failure::Unavailable),
                }),
            }
        };
        time::timeout(self.budgets.load, load)
            .await
            .map_err(|_| self.dropped("load_timeout", Failure::Timeout))?
    }

    async fn read(&self, url: tauri::Url, started: Instant) -> Result<ResultsPage, Failure> {
        let first = self.first_reply(url.clone(), false).await;
        self.stats().load_ms = spent(started);
        let mut answer = first?;
        let first_read = Instant::now();
        let deadline = first_read + self.budgets.read;
        let mut rereads = 0;
        loop {
            {
                let mut stats = self.stats();
                stats.asked += 1;
                stats.rereads = rereads;
            }
            let response = time::timeout_at(deadline, answer).await;
            if rereads == 0 {
                self.stats().first_read_ms = spent(first_read);
            }
            let page = self.decode_answer(
                response.map_err(|_| self.dropped("read_timeout", Failure::Timeout))?,
            )?;
            let engine = self.engine;
            let query = self.query.clone();
            let (page, inspection) = time::timeout_at(
                deadline,
                tokio::task::spawn_blocking(move || {
                    let inspection = inspect_results(&page, engine, &query);
                    (page, inspection)
                }),
            )
            .await
            .map_err(|_| self.dropped("parse_timeout", Failure::Timeout))?
            .map_err(|_| self.dropped("parse_worker", Failure::Unavailable))?;
            {
                let mut stats = self.stats();
                for reason in inspection.truncations.iter() {
                    *stats.parse_limits.entry(reason.class()).or_default() += 1;
                }
            }
            if !inspection.pending || rereads == MAX_RESULTS_REREADS {
                return Ok(page);
            }
            time::timeout_at(deadline, time::sleep(self.budgets.interval))
                .await
                .map_err(|_| self.dropped("retry_timeout", Failure::Timeout))?;
            rereads += 1;
            if self.desk.is_some() {
                answer = time::timeout_at(deadline, self.first_reply(url.clone(), true))
                    .await
                    .map_err(|_| self.dropped("retry_timeout", Failure::Timeout))??;
                continue;
            }
            let (done, receive) = reply();
            if !(self.dispatch)(Command::Home(Box::new(HomeCommand::ReadAgain {
                map: self.map,
                done,
            }))) {
                return Err(self.dropped("retry_dispatch", Failure::Unavailable));
            }
            answer = receive;
        }
    }
}

impl ResultsSource for ShellResults {
    fn load(&self, url: tauri::Url) -> Reading<Result<ResultsPage, Failure>> {
        let source = self.clone();
        Box::pin(async move {
            let started = Instant::now();
            let _abandon = Abandon(source.dispatch.clone(), source.map);
            let result = source.read(url, started).await;
            source.stats().results_ms = spent(started);
            result
        })
    }
}

#[derive(Clone)]
pub(super) struct MapResults {
    pub(super) public: Arc<dyn Fetcher>,
    pub(super) opened: ShellResults,
}

impl MapResults {
    async fn opened_page(&self) -> Result<ResultsPage, Failure> {
        let (done, receive) = reply();
        if !(self.opened.dispatch)(Command::Home(Box::new(HomeCommand::ReadOpenedResults {
            map: self.opened.map,
            done,
        }))) {
            return Err(Failure::Unavailable);
        }
        self.opened.decode_answer(
            time::timeout(self.opened.budgets.read, receive)
                .await
                .map_err(|_| Failure::Timeout)?,
        )
    }

    async fn public_page(&self, url: tauri::Url) -> Result<ResultsPage, Failure> {
        let robots = zephium_map_driver::media::read_robots(self.public.as_ref(), &url).await?;
        if !robots.allows_url(&url) {
            return Err(Failure::Robots);
        }
        self.public.learn_robots(&url, &robots);
        let doc = self
            .public
            .fetch(FetchRequest {
                url: url.clone(),
                expect: Expect::Html,
                max_bytes: zephium_map::DocLimits::RESULTS.input_bytes,
                timeout: self.opened.budgets.load,
            })
            .await?;
        if !doc.media(Expect::Html) || !robots.allows_url(&doc.final_url) {
            return Err(Failure::Unreadable);
        }
        let canonical = self
            .opened
            .engine
            .shows_results_for(&doc.final_url, &self.opened.query)
            || doc.final_url == url;
        if !canonical {
            return Err(search_redirect(&doc.final_url));
        }
        Ok(ResultsPage {
            html: String::from_utf8_lossy(&doc.bytes).into_owned(),
            url: doc.final_url,
            truncated: doc.truncated,
        })
    }

    async fn read(&self, url: tauri::Url) -> Result<ResultsPage, Failure> {
        if let Ok(page) = self.opened_page().await {
            return Ok(page);
        }
        let page = self.public_page(url.clone()).await?;
        if self.opened.engine != SearchEngine::DuckDuckGo {
            return Ok(page);
        }
        let query = self.opened.query.clone();
        let (page, pending) = tokio::task::spawn_blocking(move || {
            let pending = inspect_results(&page, SearchEngine::DuckDuckGo, &query).pending;
            (page, pending)
        })
        .await
        .map_err(|_| Failure::Unavailable)?;
        if !pending {
            return Ok(page);
        }
        let mut html = tauri::Url::parse("https://html.duckduckgo.com/html/")
            .map_err(|_| Failure::Unavailable)?;
        html.set_query(url.query());
        self.public_page(html).await
    }
}

fn search_redirect(url: &tauri::Url) -> Failure {
    match (url.host_str(), url.path()) {
        (Some("search.brave.com"), "/captcha" | "/challenge") => Failure::Challenge,
        (Some("www.google.com"), path) if path.starts_with("/sorry/") => Failure::Challenge,
        (Some("consent.google.com" | "consent.youtube.com"), _) => Failure::Consent,
        (Some("accounts.google.com" | "login.live.com"), _) => Failure::LoginRequired,
        _ => Failure::External,
    }
}

impl ResultsSource for MapResults {
    fn load(&self, url: tauri::Url) -> Reading<Result<ResultsPage, Failure>> {
        let source = self.clone();
        Box::pin(async move {
            let started = Instant::now();
            let _abandon = Abandon(source.opened.dispatch.clone(), source.opened.map);
            let result = time::timeout(source.opened.budgets.load, source.read(url))
                .await
                .map_err(|_| Failure::Timeout)?;
            source.opened.stats().results_ms = spent(started);
            result
        })
    }
}

/// The page a person spread, as their own tab shows it: read once, never
/// loaded again, and refused once the tab shows anything else.
#[derive(Clone)]
pub(super) struct SpreadSource {
    pub(super) dispatch: Dispatch,
    pub(super) map: MapId,
    pub(super) page: SpreadPage,
    pub(super) stats: Arc<Mutex<ReadStats>>,
}

impl SpreadSource {
    fn dropped(&self, class: &'static str, failure: Failure) -> Failure {
        *self
            .stats
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .dropped
            .entry(class)
            .or_default() += 1;
        failure
    }

    async fn read(&self, url: tauri::Url) -> Result<ResultsPage, Failure> {
        if url != self.page.url {
            return Err(self.dropped("not_spread", Failure::Unavailable));
        }
        let (done, answer) = reply();
        if !(self.dispatch)(Command::Home(Box::new(HomeCommand::ReadPage {
            map: self.map,
            page: self.page.clone(),
            done,
        }))) {
            return Err(self.dropped("load_dispatch", Failure::Unavailable));
        }
        match time::timeout(RESULTS_READ_TIMEOUT, answer).await {
            Err(_) => Err(self.dropped("read_timeout", Failure::Timeout)),
            Ok(Err(_)) => Err(self.dropped("reply_dropped", Failure::Unavailable)),
            Ok(Ok(Err(error))) => {
                let (class, failure) = refusal(error);
                Err(self.dropped(class, failure))
            }
            Ok(Ok(Ok(document))) if document.url == self.page.url => Ok(ResultsPage {
                url: document.url,
                html: document.html.0,
                truncated: document.truncated,
            }),
            Ok(Ok(Ok(_))) => Err(self.dropped("redirected", Failure::Unavailable)),
        }
    }
}

impl ResultsSource for SpreadSource {
    fn load(&self, url: tauri::Url) -> Reading<Result<ResultsPage, Failure>> {
        let source = self.clone();
        Box::pin(async move {
            let started = Instant::now();
            let result = source.read(url).await;
            source
                .stats
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .results_ms = spent(started);
            result
        })
    }
}
