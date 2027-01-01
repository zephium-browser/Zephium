//! Opens one page for its steps, at the person's wish, out of sight and in
//! the window's own partition, and closes it once they are read. Its pictures
//! of them are taken from the page itself, as it shows them.

use super::*;
use zephium_search::steps::{told, Told};
use zephium_search::{form::By, PageTile, Row};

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

/// How long its pictures have, all of them and each.
const PICTURES: Duration = Duration::from_secs(8);
const PICTURE: Duration = Duration::from_millis(2500);
/// No page shows more of them, and so many bytes hold all.
const MOST: usize = 24;
const BYTES: f32 = (24 << 20) as f32;

/// The page the steps were read from, still open for its pictures. Dropping
/// it closes the page.
pub struct Visit {
    page: drawn::Drawn,
    scope: Scope,
    wanted: Vec<url::Url>,
    next: usize,
    until: tokio::time::Instant,
}

impl Visit {
    /// The pictures that are wanted of it, the most needed first.
    pub fn ask(&mut self, wanted: Vec<url::Url>) {
        let asked = &wanted[..wanted.len().min(MOST)];
        self.page.ask(asked, side(asked.len()));
        self.wanted = wanted;
        self.next = 0;
        self.until = tokio::time::Instant::now() + PICTURES;
    }

    /// The next of them, once it is there. The page may not have it.
    pub async fn next(&mut self) -> Option<(url::Url, Option<PageTile>)> {
        let picture = self.wanted.get(self.next)?.clone();
        let at = self.next;
        self.next += 1;
        let until = self.until.min(tokio::time::Instant::now() + PICTURE);
        let is_open = || self.page.read.search.is_open_for(self.scope);
        let read = self.page.picture(at, picture.clone(), is_open);
        let read = tokio::time::timeout_at(until, read);
        let is_asked = at < self.page.names.len();
        let tile = if is_asked {
            read.await.ok().flatten()
        } else {
            None
        };
        Some((picture, tile))
    }
}

/// How long the longer side of each of `count` pictures is in the page. It is
/// taken at twice that.
fn side(count: usize) -> u32 {
    let pixels = BYTES / 4. / count.max(1) as f32;
    // Most are three wide and two or more high.
    ((pixels / 0.8).sqrt() / 2.).clamp(240., 480.) as u32
}

impl Search {
    fn is_open_for(&self, scope: Scope) -> bool {
        self.visible.active_scope(scope)
            && scope.profile == self.partition.profile()
            && self.ready.load(Ordering::Acquire)
    }
}

impl WorkspaceSearch {
    /// What an open encyclopedia has of both of these where they differ, and
    /// where that can be read. From a private window nothing is asked.
    pub async fn apart(&self, two: &[String; 2], kind: thing::Kind) -> Option<(Vec<Row>, Vec<By>)> {
        super::apart(self.search.known.as_ref()?, two, kind).await
    }

    /// What these prices come to, about, in the money the person pays with.
    /// Those in that money are not among them.
    pub async fn sums(&self, prices: &[String]) -> Vec<(String, String)> {
        let Some(home) = zephium_search::Home::get() else {
            return Vec::new();
        };
        let mut sums = Vec::new();
        for price in prices {
            let asks = zephium_search::foreign(price, &home.currency);
            let Some(asks) = asks else { continue };
            let Some(answer) = self.answer(&asks).await else {
                break;
            };
            sums.extend(answer.rough().map(|sum| (price.clone(), sum)));
        }
        sums
    }

    /// Where the clocks of a town are set. It is known here, and asked nowhere.
    pub async fn zone(&self, town: &str) -> Option<String> {
        let town = town.to_owned();
        tokio::task::spawn_blocking(move || super::zone_of(&town))
            .await
            .ok()?
    }

    /// What open sources know of these, in their order. Only their names leave
    /// here, and from a private window nothing does.
    pub async fn things(
        &self,
        asks: &[(String, zephium_core::thing::Kind)],
    ) -> Vec<zephium_core::thing::Thing> {
        let Some(known) = self.search.known.as_ref() else {
            return Vec::new();
        };
        let mut here = zephium_search::Request::new("", zephium_search::Mode::Everything);
        here.system_languages();
        super::named(known, asks, &here.language).await
    }

    /// How something is done, from the page at `link`, and the page itself.
    /// None if it can't be opened. Dropping either closes it.
    pub async fn steps(&self, link: &url::Url) -> Option<(Guide, Visit)> {
        let search = &self.search;
        let active = || search.is_open_for(self.scope);
        if !active() || !zephium_core::navigation::is_allowed(link) {
            return None;
        }
        let begun = Read::begin(search, link.as_str(), For::Person, None).await;
        let (lease, send, recv) = begun.ok()?;
        // Nobody sees where a sound would come from.
        let _ = search.engine.set_muted(lease.id, true);
        let mut last: Option<(Guide, _)> = None;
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
                            let is_told = matches!(guide.0.told, Some(Told::Steps(_)));
                            let stays = last.as_ref().is_some_and(|last| last.0 == guide.0);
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
        let (guide, at) = match tokio::time::timeout(WHOLE, read).await {
            Ok(guide) => guide,
            // It never stops loading, and what is there is there.
            Err(_) => last,
        }?;
        let visit = Visit {
            page: drawn::Drawn {
                read: lease,
                events: send,
                at,
                names: Arc::default(),
                side: 0,
            },
            scope: self.scope,
            wanted: vec![],
            next: 0,
            until: tokio::time::Instant::now(),
        };
        Some((guide, visit))
    }
}

async fn guide(
    read: Result<zephium_core::ports::engine::DocumentSnapshot, DocumentReadRefusal>,
    link: &url::Url,
) -> Option<(Guide, (String, NavigationPresentationId))> {
    let doc = read.ok()?;
    let at = (doc.url.clone(), doc.navigation);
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
    Some((read.await.ok()?, at))
}

#[test]
fn many_pictures_are_taken_smaller_and_none_beyond_what_is_kept() {
    assert_eq!((side(1), side(7), side(8)), (480, 480, 480));
    let held = |count: usize| count as f32 * (2 * side(count)).pow(2) as f32 * 0.8 * 4.;
    for count in 8..=MOST {
        assert!(side(count) <= side(count - 1) && held(count) <= BYTES * 1.02);
    }
}
