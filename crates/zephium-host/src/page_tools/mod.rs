//! A document owns its outstanding reads. Navigation retires their identities.
use crate::{
    owner::{Feed, Owner, Result, STALE},
    settings::Settings,
    spot::Spot,
};
use std::sync::{
    atomic::{AtomicU64, Ordering},
    Arc, Weak,
};
use tokio::sync::watch;
use zephium_core::{
    ids::{ItemId, ProfileId},
    ports::{engine::*, store::Store},
    zoom,
};
pub use zephium_engine::page_reader::{PageKind, PagePassage, PageRole};
use zephium_engine::{
    page_reader::{self, PageReadFailure},
    WebviewEngine,
};
use zephium_store::SqliteStore;

pub enum PageAsk {
    About,
    EndAbout,
    Passage {
        quote: String,
        scroll: bool,
        epoch: u64,
    },
    /// Goes to words that stood in this page before and marks them, once
    /// they are there; says nothing when they aren't.
    Spot {
        spot: Spot,
        epoch: u64,
    },
    Find {
        query: String,
        forward: bool,
    },
    EndFind,
    Zoom(u16),
    /// One step larger, or smaller, than what was asked for last.
    ZoomStep(bool),
    ResetZoom,
    Print,
    Save,
    Source,
    Reader,
    CloseReading,
    PictureInPicture,
    /// Only in response to a person's explicit request in the focused page.
    PasswordSuggestions,
}
#[derive(Clone, Default)]
pub struct PageState {
    pub revision: u64,
    pub query: String,
    pub refused_leaf_sha256: Option<[u8; 32]>,
    failure_id: Option<u64>,
    pub certificate_failure: Option<(
        zephium_core::permissions::PageOrigin,
        zephium_core::certificates::CertificateProblem,
    )>,
    pub matches: Option<(u32, Option<u32>)>,
    /// Where the present one is seen, in parts of the page's view.
    pub found: Option<zephium_core::geometry::Rect>,
    pub zoom: Option<u16>,
    pub in_picture: Option<bool>,
    pub reading: Option<Reading>,
    pub error: Option<&'static str>,
    pub epoch: u64,
    pub presented: bool,
    pub about: Option<About>,
    pub passage: Option<PassageResult>,
    about_id: Option<u64>,
    passage_id: Option<u64>,
    pending: Option<u64>,
    zoom_request: Option<(ZoomRequestId, bool)>,
    /// What the person asked for and the page doesn't show yet.
    zoom_wanted: Option<u16>,
    /// The page goes back to the size it was left at. What a site or the
    /// setting asks for waits for its next change.
    restored: bool,
}
impl PageState {
    /// Where the next step starts. Presses come faster than the page answers.
    fn zoom_from(&self, usual: u16) -> u16 {
        self.zoom_wanted.or(self.zoom).unwrap_or(usual)
    }
    pub fn needs_about(&self) -> bool {
        self.presented && self.about.is_none() && self.about_id.is_none()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PassageResult {
    Previewed,
    Scrolled,
    Missing,
}

#[derive(Clone, Default)]
pub struct About {
    pub failure: Option<PageReadFailure>,
    pub marked: Option<Arc<str>>,
    /// There are words on it.
    pub readable: bool,
    pub kind: Option<PageKind>,
}

// A presentation acknowledgement can precede the reader's document handshake.
// Wait off the UI thread, bounded by the owner and cancelled on hide or navigation.
async fn read_about(
    engine: Weak<WebviewEngine>,
    id: ItemId,
    epoch: u64,
    url: &str,
) -> std::result::Result<About, PageReadFailure> {
    use tokio::{
        sync::oneshot,
        time::{sleep, Duration},
    };
    use PageReadFailure::*;
    let mut delay = Duration::from_millis(32);
    let mut empty = 0;
    loop {
        if page_reader::committed_epoch(id).is_some_and(|e| e != epoch) {
            return Err(PageChanged);
        }
        if page_reader::readable(id) {
            let engine = engine.upgrade().ok_or(Unavailable)?;
            let (send, read) = oneshot::channel();
            engine.page_read(id, epoch, move |v| {
                let _ = send.send(v);
            });
            match read.await.map_err(|_| Unavailable)? {
                Ok(r) if r.epoch != epoch => return Err(PageChanged),
                Ok(r) if r.passages.is_empty() && empty < 3 => empty += 1,
                Ok(r) => {
                    let (send, selection) = oneshot::channel();
                    engine.page_selection(id, epoch, move |v| {
                        let _ = send.send(v);
                    });
                    let marked = tokio::time::timeout(Duration::from_secs(1), selection)
                        .await
                        .ok()
                        .and_then(|v| v.ok())
                        .flatten();
                    let kind = if marked.is_some() {
                        None
                    } else {
                        let (send, kind) = oneshot::channel();
                        engine.page_kind(id, epoch, move |v| {
                            let _ = send.send(v);
                        });
                        tokio::time::timeout(Duration::from_secs(1), kind)
                            .await
                            .ok()
                            .and_then(|v| v.ok())
                            .flatten()
                    };
                    return Ok(about(url, &r.passages, kind, marked));
                }
                Err(NotReady) => (),
                Err(failure) => return Err(failure),
            }
        }
        sleep(delay).await;
        delay = (delay * 2).min(Duration::from_millis(400));
    }
}

// A page may build itself after it has loaded: ask a few times, waiting
// longer each time. The caller bounds it and ends it with the document.
async fn seek(engine: Weak<WebviewEngine>, id: ItemId, epoch: u64, spot: Spot) {
    use tokio::time::{sleep, Duration};
    let words = [spot.before, spot.text, spot.after];
    let mut delay = Duration::from_millis(100);
    loop {
        if page_reader::committed_epoch(id).is_some_and(|e| e != epoch) {
            return;
        }
        if page_reader::readable(id) {
            let Some(engine) = engine.upgrade() else {
                return;
            };
            let (send, found) = tokio::sync::oneshot::channel();
            engine.page_mark_spot(id, epoch, words.clone(), move |found| {
                let _ = send.send(found);
            });
            if !matches!(found.await, Ok(false)) {
                return;
            }
        }
        sleep(delay).await;
        delay = (delay * 2).min(Duration::from_secs(1));
    }
}

/// The front page of a repository: whose it is and its name, on a site that
/// holds nothing else.
fn is_repository(path: &str) -> bool {
    repository(path).is_some()
}

/// The repository whose first page this is, as `owner/name`.
pub fn repository(url: &str) -> Option<&str> {
    let path = url.split(['?', '#']).next()?;
    let sites = [
        "https://github.com/",
        "https://gitlab.com/",
        "https://codeberg.org/",
    ];
    let rest = sites.iter().find_map(|site| path.strip_prefix(site));
    let own = [
        "about",
        "features",
        "marketplace",
        "orgs",
        "settings",
        "topics",
        "explore",
    ];
    let rest = rest?.trim_end_matches('/');
    let mut parts = rest.split('/');
    let whose = parts.next().unwrap_or_default();
    let names = parts.next().is_some_and(|name| !name.is_empty());
    (names && parts.next().is_none() && !own.contains(&whose)).then_some(rest)
}

fn inferred_kind(url: &str, parts: &[PagePassage]) -> Option<PageKind> {
    use page_reader::PageFieldKind;
    use PageKind::*;
    let path = url.split(['?', '#']).next().unwrap_or_default();
    let mut fields = 0;
    let mut hint = None;
    for part in parts {
        let words = part.text.to_ascii_lowercase();
        let has = |terms: &[&str]| terms.iter().any(|term| words.contains(term));
        if (has(&["product:", "sku:"]) && has(&["price:", "cost:"]))
            || (matches!(part.role, PageRole::Button | PageRole::Link { .. })
                && has(&["add to cart", "add to bag", "buy now"]))
        {
            return Some(Product);
        }
        if part.region == 0 && matches!(part.role,PageRole::Field(k) if k != PageFieldKind::Search)
        {
            fields += 1;
        }
        if hint.is_none() {
            hint = if has(&["add to cart", "buy now", "in stock", "list price:"]) {
                Some(Product)
            } else if has(&["transcript", "captions"]) {
                Some(Video)
            } else if has(&["reply all", "inbox"]) {
                Some(Mail)
            } else if has(&["fn ", "function ", "import ", "git clone ", "readme.md"]) {
                Some(Repository)
            } else {
                None
            };
        }
    }
    if path.contains("/watch") {
        Some(Video)
    } else if path.contains("://mail.") || path.contains("/mail/") {
        Some(Mail)
    } else if path.contains("/blob/") || path.contains("/tree/") || is_repository(path) {
        Some(Repository)
    } else if fields >= 2 {
        Some(Form)
    } else {
        hint
    }
}

/// What a person may well want of a page of this kind, as they would say it.
/// Nothing where only something could be said that fits every page.
pub fn questions(kind: Option<PageKind>) -> &'static [&'static str] {
    use PageKind::*;
    match kind {
        Some(Product) => &[
            "Is it any good?",
            "Where is it cheaper?",
            "What speaks against it?",
        ],
        Some(Video) => &["What is said in it?", "Write it down as notes"],
        Some(Article) => &["What does it come down to?", "What do others say about it?"],
        Some(Repository) => &["Explain how it works", "How do I try it?"],
        Some(Mail) => &["What do they want from me?", "Draft a reply"],
        Some(Form) => &[
            "What do I need to fill this in?",
            "What do I agree to here?",
        ],
        None => &[],
    }
}

/// The same for a document.
pub const OF_A_DOCUMENT: &[&str] = &["What does it come down to?", "What do I have to do?"];

/// What an address alone says about what is there.
pub fn kind_of(url: &str) -> Option<PageKind> {
    inferred_kind(url, &[])
}

/// Whether this is a document and not a page.
pub fn is_document(url: &str) -> bool {
    let path = url.split(['?', '#']).next();
    path.is_some_and(|p| p.to_ascii_lowercase().ends_with(".pdf"))
}

fn about(
    url: &str,
    parts: &[PagePassage],
    kind: Option<PageKind>,
    marked: Option<String>,
) -> About {
    let marked = marked
        .filter(|q| !zephium_agentic::contains_recognized_secret(q))
        .map(Arc::from);
    About {
        marked,
        readable: !parts.is_empty(),
        kind: kind.or_else(|| inferred_kind(url, parts)),
        failure: None,
    }
}

#[derive(Clone)]
pub enum Reading {
    Loading,
    Source { html: Arc<str>, truncated: bool },
    Reader(Arc<[PagePassage]>),
}
pub type PageFeed = watch::Receiver<Arc<PageState>>;
type Sender = watch::Sender<Arc<PageState>>;
type Levels = Vec<zoom::SavedLevel>;
pub(crate) enum ZoomChange {
    Save(String, Option<u16>),
    Reset(zoom::SavedLevel),
    Reload,
}
pub(crate) type Zoom = Owner<ZoomChange, Levels>;
pub(crate) fn levels(store: Arc<SqliteStore>, id: ProfileId) -> Zoom {
    Owner::new(store.zoom_levels(id), move |change, levels| {
        let (site, percent) = match change {
            ZoomChange::Save(site, percent) => (site, percent),
            ZoomChange::Reset(level) => {
                let Some(at) = levels.iter().position(|row| row == &level) else {
                    return Err(STALE);
                };
                if !store.save_zoom_level(id, level.site, None, 0) {
                    return Err("Couldn’t reset this site’s zoom.");
                }
                let mut kept = levels.clone();
                kept.remove(at);
                return Ok(kept);
            }
            ZoomChange::Reload => return Ok(store.zoom_levels(id)),
        };
        if !store.save_zoom_level(
            id,
            site,
            percent,
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_err(|_| "Check the system clock.")?
                .as_secs() as i64,
        ) {
            return Err("Couldn’t save this site’s zoom.");
        }
        Ok(store.zoom_levels(id))
    })
}
fn serial() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}
fn update(tx: &Sender, change: impl FnOnce(&mut PageState)) {
    tx.send_modify(|state| {
        let state = Arc::make_mut(state);
        state.revision += 1;
        change(state)
    })
}
fn scheduled(result: NativeDispatch) -> Result<()> {
    match result {
        NativeDispatch::Scheduled => Ok(()),
        NativeDispatch::Unsupported => Err("This action isn’t available on this system."),
        NativeDispatch::Rejected => Err("The page isn’t ready. Try again."),
    }
}
pub(crate) struct Tools {
    tx: Sender,
    item: ItemId,
    site: Option<String>,
    epoch: u64,
    url: String,
    zoom: Weak<Zoom>,
    settings: Feed<Settings>,
    about: Option<tokio::task::JoinHandle<()>>,
    seek: Option<tokio::task::JoinHandle<()>>,
    follow: Option<tokio::task::JoinHandle<()>>,
    timeout: Option<tokio::task::JoinHandle<()>>,
    engine: Weak<WebviewEngine>,
    /// Where the words of this page go, until they have.
    remembers: Option<Remembers>,
    reads: Option<tokio::task::JoinHandle<()>>,
}
type Remembers = (Weak<crate::history::History>, crate::history::Visit);
/// A page looked at for less than this was only passed.
const LOOKED_AT: std::time::Duration = std::time::Duration::from_millis(2500);
/// A page with less on it may still be building itself.
const LITTLE: usize = 200;

/// What a page says to somebody who reads it: no buttons, nothing written in
/// its fields, and no line that looks like a secret.
fn said(passages: &[PagePassage]) -> String {
    let mut words = String::new();
    for passage in passages {
        let read = matches!(
            passage.role,
            PageRole::Heading(_)
                | PageRole::Text
                | PageRole::ListItem
                | PageRole::Cell
                | PageRole::Link { .. }
        );
        let text = passage.text.trim();
        if !read || text.is_empty() || zephium_agentic::contains_recognized_secret(text) {
            continue;
        }
        if words.len() + text.len() + 1 > zephium_core::words::MAX_PAGE_WORDS {
            break;
        }
        words.push_str(text);
        words.push('\n');
    }
    words
}

/// Reads the page once, after the person has looked at it for a while.
async fn remember(
    engine: Weak<WebviewEngine>,
    id: ItemId,
    epoch: u64,
    url: String,
    (history, visit): Remembers,
) {
    for wait in [LOOKED_AT, LOOKED_AT * 2] {
        tokio::time::sleep(wait).await;
        if page_reader::committed_epoch(id) != Some(epoch) {
            return;
        }
        if !page_reader::readable(id) {
            continue;
        }
        let Some(engine) = engine.upgrade() else {
            return;
        };
        let (send, read) = tokio::sync::oneshot::channel();
        engine.page_read(id, epoch, move |page| {
            let _ = send.send(page);
        });
        drop(engine);
        let Ok(Ok(page)) = read.await else { continue };
        if page.epoch != epoch {
            return;
        }
        let words = said(&page.passages);
        if !words.is_empty()
            && let Some(history) = history.upgrade()
        {
            let _ = history.words(visit.clone(), url.clone(), words.clone());
        }
        if words.len() >= LITTLE {
            return;
        }
    }
}
impl Drop for Tools {
    fn drop(&mut self) {
        self.reset()
    }
}
impl Tools {
    pub(crate) fn new(item: ItemId, zoom: Weak<Zoom>, settings: Feed<Settings>) -> Self {
        Self {
            tx: watch::channel(Arc::default()).0,
            item,
            site: None,
            epoch: 0,
            url: String::new(),
            zoom,
            settings,
            about: None,
            seek: None,
            follow: None,
            timeout: None,
            engine: Weak::new(),
            remembers: None,
            reads: None,
        }
    }
    pub(crate) fn feed(&self) -> PageFeed {
        self.tx.subscribe()
    }
    pub(crate) fn certificate_failed(
        &self,
        engine: &WebviewEngine,
        url: &url::Url,
        problem: zephium_core::certificates::CertificateProblem,
    ) {
        if let Ok(origin) = zephium_core::permissions::PageOrigin::from_url(url) {
            let failure = serial();
            update(&self.tx, |s| {
                s.failure_id = Some(failure);
                s.refused_leaf_sha256 = None;
                s.certificate_failure = Some((origin.clone(), problem));
            });
            let tx = self.tx.clone();
            engine.refused_leaf(
                self.item,
                origin,
                Box::new(move |leaf| {
                    tx.send_if_modified(|state| {
                        if state.failure_id != Some(failure) || leaf.is_none() {
                            return false;
                        }
                        let state = Arc::make_mut(state);
                        state.refused_leaf_sha256 = leaf;
                        state.revision += 1;
                        true
                    });
                }),
            );
        }
    }
    pub(crate) fn reset(&mut self) {
        if let Some(task) = self.about.take() {
            task.abort();
        }
        self.end_seek();
        if let Some(task) = self.follow.take() {
            task.abort()
        }
        if let Some(task) = self.timeout.take() {
            task.abort()
        }
        if let Some(task) = self.reads.take() {
            task.abort()
        }
        self.remembers = None;
        self.epoch = 0;
        update(&self.tx, |s| {
            *s = PageState {
                revision: s.revision,
                ..Default::default()
            }
        });
    }
    // Being painted isn't sufficient. Page tools can only run while the
    // window is active and this exact document is on screen.
    pub(crate) fn presented(&mut self, shown: bool) {
        let presented = shown && self.epoch != 0;
        if self.tx.borrow().presented == presented {
            return;
        }
        if !presented && let Some(task) = self.about.take() {
            task.abort();
        }
        if !presented {
            self.end_seek();
        }
        self.read_when_looked_at(presented);
        update(&self.tx, |state| {
            state.presented = presented;
            state.about_id = None;
            state.passage_id = None;
            state.passage = None;
            if !presented {
                state.about = None;
            }
        });
    }

    /// The words of this page are kept with this visit, and only while the
    /// person wants pages found by them.
    pub(crate) fn remembers(&mut self, to: Option<Remembers>) {
        self.remembers = to;
        let presented = self.tx.borrow().presented;
        self.read_when_looked_at(presented);
    }

    fn read_when_looked_at(&mut self, looked_at: bool) {
        if !looked_at {
            if let Some(task) = self.reads.take().filter(|task| !task.is_finished()) {
                task.abort();
            }
            return;
        }
        let wanted = self.settings.borrow().value.remembers_words();
        if let Some(to) = self.remembers.clone().filter(|_| wanted && self.epoch != 0)
            && self.reads.is_none()
        {
            self.reads = Some(tokio::spawn(remember(
                self.engine.clone(),
                self.item,
                self.epoch,
                self.url.clone(),
                to,
            )));
        }
    }

    fn end_seek(&mut self) {
        if let Some(task) = self.seek.take() {
            task.abort();
        }
    }

    pub(crate) fn document(&mut self, engine: &Arc<WebviewEngine>, epoch: u64, url: &str) {
        self.reset();
        self.epoch = epoch;
        update(&self.tx, |s| s.epoch = epoch);
        self.url = url.into();
        self.site = url::Url::parse(url)
            .ok()
            .and_then(|u| u.host_str().map(str::to_owned));
        let mut levels = self.zoom.upgrade().map(|z| z.feed());
        let mut settings = self.settings.clone();
        let site = self.site.clone();
        let item = self.item;
        let engine = Arc::downgrade(engine);
        self.engine = engine.clone();
        let tx = self.tx.clone();
        self.follow = Some(tokio::spawn(async move {
            let mut last = None;
            loop {
                let default = settings.borrow_and_update().value.zoom();
                let percent = levels
                    .as_mut()
                    .and_then(|levels| {
                        let latest = levels.borrow_and_update();
                        if let Some(error) = latest.error.filter(|error| *error != STALE) {
                            update(&tx, |state| state.error = Some(error));
                        }
                        latest
                            .value
                            .iter()
                            .find(|row| Some(&row.site) == site.as_ref())
                            .map(|r| r.percent)
                    })
                    .unwrap_or(default);
                if let Some(request) = follow_zoom(&tx, epoch, &mut last, percent) {
                    let Some(engine) = engine.upgrade() else {
                        break;
                    };
                    if engine.zoom(item, zoom::scale(percent), request) != NativeDispatch::Scheduled
                    {
                        update(&tx, |state| {
                            if state.zoom_request == Some((request, false)) {
                                state.zoom_request = None;
                                state.error = Some("Couldn’t apply page zoom.");
                            }
                        });
                    }
                }
                tokio::select! {
                    r=async {
                        match &mut levels {
                            Some(levels)=>levels.changed().await,
                            None=>std::future::pending().await,
                        }
                    }=>if r.is_err(){break},
                    r=settings.changed()=>if r.is_err(){break},
                }
            }
        }));
    }
    /// Puts the page back at the size it was left at. Nothing is saved.
    pub(crate) fn restore_zoom(&mut self, engine: &WebviewEngine, percent: u16) {
        let request = ZoomRequestId(serial());
        if engine.zoom(self.item, zoom::scale(percent), request) == NativeDispatch::Scheduled {
            update(&self.tx, |s| restoring(s, request, percent));
        }
    }

    pub(crate) fn ask(&mut self, engine: &Arc<WebviewEngine>, ask: PageAsk) -> Result<()> {
        if self.epoch == 0 {
            return Err(STALE);
        }
        let id = self.item;
        match ask {
            PageAsk::About | PageAsk::EndAbout => {
                if let Some(task) = self.about.take() {
                    task.abort();
                }
                if matches!(ask, PageAsk::EndAbout) {
                    update(&self.tx, |s| {
                        s.about_id = None;
                        s.passage_id = None;
                        s.passage = None;
                        s.about = None;
                    });
                    return Ok(());
                }
                let epoch = self.epoch;
                let tx = self.tx.clone();
                let token = serial();
                update(&tx, |s| {
                    s.about_id = Some(token);
                    s.about = None;
                });
                let engine = Arc::downgrade(engine);
                let url = self.url.clone();
                self.about = Some(tokio::spawn(async move {
                    let result = tokio::time::timeout(
                        std::time::Duration::from_secs(8),
                        read_about(engine, id, epoch, &url),
                    )
                    .await;
                    let info = result
                        .unwrap_or(Err(PageReadFailure::NotReady))
                        .unwrap_or_else(|failure| About {
                            failure: Some(failure),
                            ..About::default()
                        });
                    tx.send_if_modified(|state| {
                        if state.about_id != Some(token) || state.epoch != epoch || !state.presented
                        {
                            return false;
                        }
                        let state = Arc::make_mut(state);
                        state.revision += 1;
                        state.about = Some(info);
                        state.about_id = None;
                        true
                    });
                }));
            }
            PageAsk::Passage {
                quote,
                scroll,
                epoch,
            } => {
                if self.epoch != epoch {
                    return Err(STALE);
                }
                self.end_seek();
                let tx = self.tx.clone();
                let token = serial();
                update(&tx, |s| {
                    s.passage_id = Some(token);
                    s.passage = None;
                    s.error = None;
                });
                engine.page_highlight(id, epoch, quote, scroll, move |found| {
                    tx.send_if_modified(|state| {
                        if state.passage_id != Some(token) || state.epoch != epoch {
                            return false;
                        }
                        let state = Arc::make_mut(state);
                        state.revision += 1;
                        state.passage_id = None;
                        state.passage = Some(if !found {
                            if scroll {
                                state.error =
                                    Some("These words can’t be found on the page as it is now.");
                            }
                            PassageResult::Missing
                        } else if scroll {
                            PassageResult::Scrolled
                        } else {
                            PassageResult::Previewed
                        });
                        true
                    });
                });
            }
            PageAsk::Spot { spot, epoch } => {
                if self.epoch != epoch {
                    return Err(STALE);
                }
                self.end_seek();
                let engine = Arc::downgrade(engine);
                self.seek = Some(tokio::spawn(async move {
                    let most = std::time::Duration::from_secs(8);
                    let _ = tokio::time::timeout(most, seek(engine, id, epoch, spot)).await;
                }));
            }
            PageAsk::Find { query, forward } if !query.is_empty() && query.len() <= 1024 => {
                scheduled(engine.find(
                    id,
                    Some(FindRequest {
                        query: query.clone(),
                        forward,
                    }),
                ))?;
                update(&self.tx, |s| {
                    s.query = query;
                    s.matches = None;
                    s.found = None
                });
            }
            PageAsk::EndFind => {
                scheduled(engine.find(id, None))?;
                update(&self.tx, |s| {
                    s.query.clear();
                    s.matches = None;
                    s.found = None
                });
            }
            PageAsk::Zoom(_) | PageAsk::ZoomStep(_) | PageAsk::ResetZoom => {
                let usual = self.settings.borrow().value.zoom();
                let percent = match ask {
                    PageAsk::Zoom(n) => n,
                    PageAsk::ZoomStep(up) => zoom::step(self.tx.borrow().zoom_from(usual), up),
                    _ => usual,
                };
                if !zoom::valid_percent(percent) {
                    return Err("Choose a zoom between 30% and 300%.");
                }
                let request = ZoomRequestId(serial());
                scheduled(engine.zoom(id, zoom::scale(percent), request))?;
                update(&self.tx, |s| {
                    s.zoom_request = Some((request, true));
                    s.zoom_wanted = Some(percent);
                });
                // The page may go on to another address before it is there.
                self.save_zoom(percent);
            }
            PageAsk::PasswordSuggestions => crate::credentials::suggestions(engine, id, &self.url)?,
            PageAsk::Print => scheduled(engine.print(id))?,
            PageAsk::Save => scheduled(engine.save_page(id))?,
            PageAsk::PictureInPicture => {
                scheduled(engine.watch_media(id))?;
                scheduled(engine.media_action(id, MediaAction::PictureInPicture))?
            }
            PageAsk::Source | PageAsk::Reader => {
                if self.tx.borrow().pending.is_some() {
                    return Err(crate::owner::BUSY);
                }
                let token = serial();
                let epoch = self.epoch;
                if matches!(ask, PageAsk::Source) {
                    scheduled(engine.read_document(id, DocumentReadId(token)))?
                }
                update(&self.tx, |s| {
                    s.error = None;
                    s.pending = Some(token);
                    s.reading = Some(Reading::Loading)
                });
                if matches!(ask, PageAsk::Reader) {
                    let tx = self.tx.clone();
                    engine.page_read(id, epoch, move |result| {
                        let reading = result.ok().filter(|r| r.epoch == epoch).and_then(|r| {
                            let parts: Vec<_> = r
                                .passages
                                .into_iter()
                                .filter(|p| {
                                    matches!(
                                        p.role,
                                        PageRole::Heading(_)
                                            | PageRole::Text
                                            | PageRole::ListItem
                                            | PageRole::Cell
                                    )
                                })
                                .collect();
                            (!parts.is_empty()).then(|| Reading::Reader(parts.into()))
                        });
                        finish(&tx, token, reading)
                    });
                }
                let tx = self.tx.clone();
                if let Some(old) = self.timeout.replace(tokio::spawn(async move {
                    tokio::time::sleep(std::time::Duration::from_secs(10)).await;
                    finish(&tx, token, None)
                })) {
                    old.abort()
                }
            }
            PageAsk::CloseReading => update(&self.tx, |s| {
                s.pending = None;
                s.reading = None
            }),
            _ => return Err("Enter a shorter search term."),
        }
        Ok(())
    }
    pub(crate) fn observe(&mut self, event: &EngineEvent) {
        use EngineEvent::*;
        match event {
            // A slow document can finish after the initial bounded read.
            LoadingChanged { loading: false, .. }
                if self.tx.borrow().about.as_ref().is_some_and(|a| {
                    !a.readable && matches!(a.failure, None | Some(PageReadFailure::NotReady))
                }) =>
            {
                update(&self.tx, |state| state.about = None);
            }
            DocumentRead { read, result, .. } if self.tx.borrow().pending == Some(read.0) => {
                let reading = result
                    .as_ref()
                    .ok()
                    .filter(|doc| doc.url == self.url)
                    .map(|doc| Reading::Source {
                        html: Arc::from(without_ours(&doc.html.0).as_ref()),
                        truncated: doc.truncated,
                    });
                finish(&self.tx, read.0, reading)
            }
            FindResult {
                query,
                matches,
                active,
                at,
                ..
            } if self.tx.borrow().query == *query => update(&self.tx, |s| {
                s.matches = Some((*matches, *active));
                s.found = *at
            }),
            MediaChanged { media, .. } => update(&self.tx, |s| {
                s.in_picture = media.as_ref().map(|m| m.in_pip)
            }),
            ZoomSettled {
                request,
                applied_scale,
                succeeded,
                ..
            } => {
                if let Some(n) = finish_zoom(&self.tx, *request, *applied_scale, *succeeded) {
                    self.save_zoom(n)
                }
            }
            ZoomGesture { scale, .. } if self.epoch != 0 => {
                let n = zoom::percent(*scale);
                update(&self.tx, |s| s.zoom = Some(n));
                self.save_zoom(n)
            }
            _ => {}
        }
    }
    fn save_zoom(&self, n: u16) {
        if let (Some(site), Some(owner)) = (self.site.clone(), self.zoom.upgrade()) {
            let level = (n != self.settings.borrow().value.zoom()).then_some(n);
            if let Err(e) = owner.ask(ZoomChange::Save(site, level)) {
                update(&self.tx, |s| s.error = Some(e))
            }
        }
    }
}

fn follow_zoom(
    tx: &Sender,
    epoch: u64,
    last: &mut Option<u16>,
    percent: u16,
) -> Option<ZoomRequestId> {
    let first = last.is_none();
    if last.replace(percent) == Some(percent) {
        return None;
    }
    let request = ZoomRequestId(serial());
    tx.send_if_modified(|state| {
        if state.epoch != epoch
            || (first && state.restored)
            || state.zoom_request.is_some_and(|(_, manual)| manual)
            || (state.zoom_request.is_none() && state.zoom == Some(percent))
        {
            return false;
        }
        let state = Arc::make_mut(state);
        state.revision += 1;
        state.zoom_request = Some((request, false));
        true
    })
    .then_some(request)
}

fn restoring(state: &mut PageState, request: ZoomRequestId, percent: u16) {
    state.zoom_request = Some((request, false));
    state.zoom_wanted = Some(percent);
    state.restored = true;
}

fn finish_zoom(tx: &Sender, request: ZoomRequestId, scale: f64, succeeded: bool) -> Option<u16> {
    let mut save = None;
    tx.send_if_modified(|state| {
        let Some((expected, manual)) = state.zoom_request else {
            return false;
        };
        if request != expected {
            return false;
        }
        let state = Arc::make_mut(state);
        state.revision += 1;
        state.zoom_request = None;
        state.zoom_wanted = None;
        let percent = zoom::percent(scale);
        state.zoom = Some(percent);
        if succeeded {
            save = manual.then_some(percent);
        } else {
            state.error = Some("Couldn’t change page zoom.");
        }
        true
    });
    save
}

fn finish(tx: &Sender, token: u64, reading: Option<Reading>) {
    tx.send_if_modified(|state| {
        if state.pending != Some(token) {
            return false;
        }
        let state = Arc::make_mut(state);
        state.revision += 1;
        state.pending = None;
        if reading.is_none() {
            state.error = Some("Couldn’t read this page.")
        }
        state.reading = reading;
        true
    });
}

/// A document as its site wrote it, without the styles this browser put in it.
fn without_ours(html: &str) -> std::borrow::Cow<'_, str> {
    let mut html = std::borrow::Cow::Borrowed(html);
    for style in crate::profile::initial_styles() {
        let ours = format!("<style>{}</style>", style.css);
        if html.contains(&ours) {
            // The page could hold the same words; only one of them is ours.
            html = std::borrow::Cow::Owned(html.replacen(&ours, "", 1));
        }
    }
    html
}

#[cfg(all(test, windows))]
#[test]
fn the_source_shows_only_what_the_site_wrote() {
    let style = &crate::profile::initial_styles()[0].css;
    let html = format!(
        "<html><head><title>a</title><style>{style}</style><style>b{{}}</style></head></html>"
    );
    assert_eq!(
        without_ours(&html),
        "<html><head><title>a</title><style>b{}</style></head></html>"
    );
    assert_eq!(without_ours("<p>a</p>"), "<p>a</p>");
}

#[test]
fn reset_supersedes_an_unconfirmed_site_zoom() {
    let (tx, _) = watch::channel(Arc::new(PageState {
        epoch: 7,
        zoom: Some(100),
        ..Default::default()
    }));
    let mut last = None;
    assert_eq!(follow_zoom(&tx, 7, &mut last, 100), None);
    let first = follow_zoom(&tx, 7, &mut last, 150).unwrap();
    assert_eq!(follow_zoom(&tx, 7, &mut last, 150), None);
    let reset = follow_zoom(&tx, 7, &mut last, 100).unwrap();
    assert_ne!(first, reset);
    assert_eq!(finish_zoom(&tx, first, 1.5, true), None);
    assert_eq!(tx.borrow().zoom, Some(100));
    assert_eq!(tx.borrow().zoom_request, Some((reset, false)));
    assert_eq!(finish_zoom(&tx, reset, 1.0, true), None);
    assert_eq!(tx.borrow().zoom_request, None);
    assert_eq!(finish_zoom(&tx, first, 1.5, false), None);
    assert!(tx.borrow().error.is_none());

    assert!(follow_zoom(&tx, 7, &mut last, 150).is_some());
    let reset = follow_zoom(&tx, 7, &mut last, 100).unwrap();
    assert_eq!(finish_zoom(&tx, reset, 1.5, false), None);
    assert_eq!(tx.borrow().zoom, Some(150));
    assert!(tx.borrow().error.is_some());
}

#[test]
fn following_zoom_respects_navigation_and_manual_changes() {
    let (tx, _) = watch::channel(Arc::new(PageState {
        epoch: 8,
        ..Default::default()
    }));
    assert_eq!(follow_zoom(&tx, 7, &mut None, 150), None);
    let manual = ZoomRequestId(serial());
    update(&tx, |s| s.zoom_request = Some((manual, true)));
    assert_eq!(follow_zoom(&tx, 8, &mut None, 100), None);
    assert_eq!(finish_zoom(&tx, manual, 1.25, true), Some(125));
    assert_eq!(tx.borrow().zoom, Some(125));
}

#[test]
fn quick_zoom_steps_go_on_from_what_was_asked() {
    let mut state = PageState::default();
    assert_eq!(state.zoom_from(110), 110);
    state.zoom = Some(100);
    let mut steps = vec![];
    for _ in 0..3 {
        let next = zoom::step(state.zoom_from(110), true);
        state.zoom_wanted = Some(next);
        steps.push(next);
    }
    assert_eq!(steps, [110, 125, 150]);
    let request = ZoomRequestId(serial());
    state.zoom_request = Some((request, true));
    let (tx, _) = watch::channel(Arc::new(state));
    // The page holds less than was asked for: the next step starts there.
    finish_zoom(&tx, request, 1.25, false);
    assert_eq!(tx.borrow().zoom_from(110), 125);
}

#[test]
fn a_restored_zoom_is_told_and_neither_saved_nor_undone() {
    let (tx, _) = watch::channel(Arc::new(PageState {
        epoch: 8,
        ..Default::default()
    }));
    let request = ZoomRequestId(serial());
    update(&tx, |s| restoring(s, request, 150));
    let mut last = None;
    // Before it settles and after it, what the setting already asks for waits.
    assert_eq!(follow_zoom(&tx, 8, &mut last, 100), None);
    assert_eq!(finish_zoom(&tx, request, 1.5, true), None);
    assert_eq!(tx.borrow().zoom, Some(150));
    assert_eq!(follow_zoom(&tx, 8, &mut None, 100), None);
    assert!(follow_zoom(&tx, 8, &mut last, 125).is_some());
}
