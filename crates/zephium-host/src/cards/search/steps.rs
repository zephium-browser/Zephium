//! Opens one page for its steps, at the person's wish, out of sight and in
//! the window's own partition, and closes it once they are read.

use super::*;
use zephium_search::steps::{told, Told};

/// How long the page has for all of it.
const WHOLE: Duration = Duration::from_secs(16);
const LOOKS: Duration = Duration::from_millis(280);
/// What its scripts still write after it has loaded.
const SETTLES: Duration = Duration::from_millis(1800);

/// The page as it was read, and how it says the thing is done, if it does.
#[derive(Clone, Debug, PartialEq)]
pub struct Guide {
    pub url: url::Url,
    pub told: Option<Told>,
}

impl WorkspaceSearch {
    /// How something is done, from the page at `link`. None if it can't be
    /// opened. Dropping this closes the page.
    pub async fn steps(&self, link: &url::Url) -> Option<Guide> {
        let search = &self.search;
        let active = || {
            search.visible.active_scope(self.scope)
                && self.scope.profile == search.partition.profile()
                && search.ready.load(Ordering::Acquire)
        };
        if !active() || !zephium_core::navigation::is_allowed(link) {
            return None;
        }
        let begun = Read::begin(search, link.as_str(), For::Person, None).await;
        let (lease, _send, recv) = begun.ok()?;
        // Nobody sees where a sound would come from.
        let _ = search.engine.set_muted(lease.id, true);
        let mut last = None;
        let read = async {
            let mut loaded: Option<tokio::time::Instant> = None;
            let (mut number, mut waits) = (0, false);
            loop {
                match tokio::time::timeout(LOOKS, recv.recv()).await {
                    _ if !active() => return None,
                    Ok(Err(_)) => return None,
                    Ok(Ok(event)) => match event {
                        EngineEvent::LoadingChanged { .. } => {
                            loaded.get_or_insert_with(tokio::time::Instant::now);
                        }
                        EngineEvent::DocumentRead { read, result, .. }
                            if read == DocumentReadId(number) =>
                        {
                            waits = false;
                            let Some(guide) = guide(result, link).await else {
                                continue;
                            };
                            // Half of a list is no answer: it is there once it
                            // stays as it is.
                            let is_told = matches!(guide.told, Some(Told::Steps(_)));
                            let stays = last.as_ref() == Some(&guide);
                            let is_settled = loaded.is_some_and(|at| at.elapsed() >= SETTLES);
                            if is_told && stays || is_settled {
                                return Some(guide);
                            }
                            last = Some(guide);
                        }
                        EngineEvent::ViewCreationFailed { .. }
                        | EngineEvent::Crashed { .. }
                        | EngineEvent::NavigationFailureReported { .. } => return None,
                        _ => {}
                    },
                    Err(_) if waits => {}
                    Err(_) => {
                        number += 1;
                        let sent = search
                            .engine
                            .read_document(lease.id, DocumentReadId(number));
                        waits = sent == NativeDispatch::Scheduled;
                    }
                }
            }
        };
        match tokio::time::timeout(WHOLE, read).await {
            Ok(guide) => guide,
            // It never stops loading, and what is there is there.
            Err(_) => last,
        }
    }
}

async fn guide(
    read: Result<zephium_core::ports::engine::DocumentSnapshot, DocumentReadRefusal>,
    link: &url::Url,
) -> Option<Guide> {
    let doc = read.ok()?;
    let url = url::Url::parse(&doc.url).ok()?;
    // The engine's own address on the way there is not the page.
    let is_way = zephium_search::is_result_redirect(&url)
        || zephium_search::is_result_redirect(link) && SearchEngine::of_results_url(&url).is_some();
    if is_way || !zephium_core::navigation::is_allowed(&url) {
        return None;
    }
    let read = tokio::task::spawn_blocking(move || {
        let told = told(&url, doc.html.0.as_bytes());
        Guide { url, told }
    });
    read.await.ok()
}
