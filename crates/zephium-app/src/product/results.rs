//! Bridge an admitted search to the shell's profile-bound hidden tab.
use crate::{
    home::{HomeCommand, Reply, ResultsRefusal},
    CallbackHandle, Command, ImportDestination,
};
use std::time::Duration;
use tokio::sync::oneshot;
use url::Url;
use zephium_core::{
    home::{MapId, SearchId},
    search::SearchEngine,
};
use zephium_search::{inspect_results, PageFailure, Reading, ResultsPage, ResultsSource};

pub struct PageReader {
    shell: CallbackHandle,
    search: SearchId,
    owner: ImportDestination,
}

impl PageReader {
    pub fn new(shell: CallbackHandle, search: SearchId, owner: ImportDestination) -> Self {
        Self {
            shell,
            search,
            owner,
        }
    }
}

struct Read(CallbackHandle, MapId);
impl Drop for Read {
    fn drop(&mut self) {
        self.0
            .dispatch(Command::Home(Box::new(HomeCommand::ReadAbandoned {
                map: self.1,
            })));
    }
}

impl ResultsSource for PageReader {
    fn load(&self, url: Url) -> Reading<Result<ResultsPage, PageFailure>> {
        let shell = self.shell.clone();
        let owner = self.owner;
        let search = self.search;
        Box::pin(async move {
            let engine = SearchEngine::of_results_url(&url).ok_or(PageFailure::External)?;
            let query = url
                .query_pairs()
                .find(|(k, _)| k == "q")
                .ok_or(PageFailure::External)?
                .1
                .into_owned();
            let read = Read(shell, MapId(SearchId::generate().0));
            for attempt in 0..=8 {
                let (send, recv) = oneshot::channel();
                let command = HomeCommand::ReadDeskResults {
                    reread: attempt != 0,
                    search,
                    owner,
                    map: read.1,
                    url: url.clone(),
                    ready: Reply::new(|_| {}),
                    done: Reply::new(move |result| {
                        let _ = send.send(result);
                    }),
                };
                if !read.0.dispatch(Command::Home(Box::new(command))) {
                    return Err(PageFailure::Unavailable);
                }
                let doc =
                    recv.await
                        .map_err(|_| PageFailure::Unavailable)?
                        .map_err(|why| match why {
                            ResultsRefusal::Challenge => PageFailure::Challenge,
                            ResultsRefusal::Redirected => PageFailure::External,
                            ResultsRefusal::Document(_) => PageFailure::Unreadable,
                            _ => PageFailure::Unavailable,
                        })?;
                let page = ResultsPage {
                    url: doc.url,
                    html: doc.html.0,
                    truncated: doc.truncated,
                };
                if !engine.shows_results_for(&page.url, &query) {
                    return Err(PageFailure::External);
                }
                let words = query.clone();
                let (page, pending) = tokio::task::spawn_blocking(move || {
                    let pending = inspect_results(&page, engine, &words).pending;
                    (page, pending)
                })
                .await
                .map_err(|_| PageFailure::Unavailable)?;
                if !pending || attempt == 8 {
                    return Ok(page);
                }
                tokio::time::sleep(Duration::from_millis(750)).await;
            }
            Err(PageFailure::Timeout)
        })
    }
}
