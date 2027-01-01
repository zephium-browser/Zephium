//! The public pages a run reads: their words, their pictures, and the
//! banners in front of them.
use super::*;
use serde_json::Value;
use std::sync::atomic::{AtomicUsize, Ordering};
use w::{Found, Passage, Shown};
use zephium_page_assist::{
    actions::Verb,
    consent,
    steps::{self, StepEffect, StepRequest},
};
use zephium_public_fetch::{
    self as fetch, PageRefusal, PublicReader, ReadRefusal, RouteSource, StatusRefusal,
};

/// Fewer words than this on a page are nothing to look at.
const SEEN: usize = 40;
/// Words enough that nobody else has to be asked for the page.
const ENOUGH: usize = 1200;
/// Smaller pictures are marks and buttons, not pictures of a thing.
const LEAST: (u32, u32) = (440, 260);

/// One anonymous reader for a run's pages, so their connections are shared.
pub(super) struct Web {
    reader: PublicReader,
    routes: RouteSource,
    /// Held while one opened page is brought into view and read.
    pub watched: Arc<tokio::sync::Mutex<()>>,
    /// Reads waiting for that; showing a page gives way to them.
    pub wanted: Arc<AtomicUsize>,
    pub held: Held,
    /// Pages the reader was at that may be opened as well.
    opens: std::sync::Mutex<HashSet<String>>,
    /// A run opens so many at once, and leaves room for the others.
    turns: tokio::sync::Semaphore,
}

/// The page whose offers the run may still take up. No other page comes into
/// view meanwhile: one that left the window has to be read again before
/// anything is done on it, and a person would have allowed it for nothing.
#[derive(Clone, Default)]
pub(super) struct Held(Arc<watch::Sender<Option<Hold>>>);

#[derive(Clone, Copy, PartialEq, Eq)]
struct Hold {
    card: CardId,
    asked: bool,
}

impl Held {
    /// From the start of a read. An open question stays in front of it.
    pub fn read(&self, card: CardId) {
        self.change(|_| Some(Hold { card, asked: false }));
    }
    /// The read failed or offered nothing.
    pub fn let_go(&self) {
        self.change(|_| None);
    }
    fn change(&self, to: impl FnOnce(Option<Hold>) -> Option<Hold>) {
        self.0.send_if_modified(|h| {
            let next = if h.is_some_and(|h| h.asked) {
                *h
            } else {
                to(*h)
            };
            std::mem::replace(h, next) != next
        });
    }
    /// Follows what the run says of itself.
    pub fn hear(&self, event: &w::Event) {
        use w::{Activity::*, Event};
        match event {
            Event::Permission(q) => {
                self.0.send_replace(Some(Hold {
                    card: q.card,
                    asked: true,
                }));
            }
            // What they said yes to is still to be done on the page they saw.
            Event::Step(Approved) => {
                self.0.send_if_modified(|h| match h {
                    Some(h) => std::mem::take(&mut h.asked),
                    None => false,
                });
            }
            Event::Step(Declined | Corrected | Paused | Stopped) => {
                self.0.send_replace(None);
            }
            // Part of reading and of making up its mind.
            Event::Step(Read(..) | Model(_) | Asked(..))
            | Event::Result(..)
            | Event::Finding(..) => {}
            // It went on without acting on the page.
            _ => self.let_go(),
        }
    }
    fn bars(&self, card: CardId) -> bool {
        self.0.borrow().is_some_and(|h| h.card != card)
    }
    async fn until(&self, free: impl Fn(Hold) -> bool) {
        let mut held = self.0.subscribe();
        // Never closed: this is a sender too.
        let _ = held.wait_for(|h| h.is_none_or(&free)).await;
    }
    /// Until a page may come into view just to be looked at.
    async fn until_free(&self, card: CardId) {
        self.until(|h| h.card == card).await
    }
    /// Until a page may come into view to be read.
    pub async fn until_answered(&self, card: CardId) {
        self.until(|h| h.card == card || !h.asked).await
    }
}

/// Counts a waiting read, also when it is dropped while it waits.
struct Waiting<'a>(&'a AtomicUsize);
impl Drop for Waiting<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

pub fn public_page(url: &url::Url) -> bool {
    page_reader::public_target(url.as_str()) && !super::super::sensitive_page(url.as_str())
}
/// Where a site that shows a file of code with its own frame around it has the
/// file itself.
pub fn file_behind(url: &url::Url) -> Option<url::Url> {
    let mut parts: Vec<_> = url.path_segments()?.collect();
    let mut file = url.clone();
    file.set_query(None);
    file.set_fragment(None);
    match url.host_str()? {
        "github.com" if parts.len() > 4 && parts[2] == "blob" => {
            parts.remove(2);
            file.set_host(Some("raw.githubusercontent.com")).ok()?;
        }
        "gitlab.com" => {
            let at = parts.windows(2).position(|w| w == ["-", "blob"])?;
            parts[at + 1] = "raw";
        }
        "codeberg.org" if parts.len() > 5 && parts[2] == "src" => parts[2] = "raw",
        _ => return None,
    }
    file.set_path(&parts.join("/"));
    Some(file)
}

impl Web {
    /// By the profile's own way to the network, its proxy included.
    pub fn by(routes: RouteSource, held: Held) -> Self {
        Self {
            reader: PublicReader::new(Default::default(), routes.clone()),
            routes,
            watched: Arc::default(),
            wanted: Arc::default(),
            held,
            opens: Default::default(),
            turns: tokio::sync::Semaphore::new(real::FOR_ONE),
        }
    }

    pub fn opens(&self, url: &str) -> bool {
        self.opens.lock().is_ok_and(|urls| urls.contains(url))
    }

    /// Reads a page that kept the reader out as the page it is.
    pub async fn open(&self, key: Key, url: &url::Url, runs: &Runs) -> Result<Found> {
        let asked = self.opens.lock().map(|mut urls| urls.remove(url.as_str()));
        if !asked.unwrap_or_default() {
            return Err(Error::Unavailable);
        }
        let _turn = self.turns.acquire().await;
        let real = real::Real {
            engine: &runs.engine,
            partition: runs.search.partition(),
            native: runs.jobs.actions.get().ok_or(Error::Unavailable)?,
            reader: self.reader().await,
            sites: &runs.jobs.sites,
            refuses_cookies: runs.rules().refuses_cookies(),
        };
        let admits = |to: &str| {
            url::Url::parse(to).is_ok_and(|to| public_page(&to)) && runs.allowed_site(to)
        };
        real.read(key, url, &admits).await
    }

    pub async fn turn(&self) -> tokio::sync::MutexGuard<'_, ()> {
        self.wanted.fetch_add(1, Ordering::SeqCst);
        let _waiting = Waiting(&self.wanted);
        self.watched.lock().await
    }

    async fn reader(&self) -> &PublicReader {
        self.routes.settled().await;
        &self.reader
    }

    /// A file as it is written.
    pub async fn file(&self, url: url::Url, runs: &Runs) -> Result<String> {
        let deadline = Instant::now() + Duration::from_secs(8);
        let allows = |u: &url::Url| public_page(u) && runs.allowed_site(u.as_str());
        fetch::read_text(self.reader().await, url, deadline, &allows)
            .await
            .map_err(|_| Error::Unavailable)
    }

    /// A page's words, read here; when the page shows too few without being
    /// run, the search's own reading of it is asked for.
    pub async fn words(
        &self,
        url: url::Url,
        other: Option<zephium_search::ResultReader>,
        runs: &Runs,
    ) -> Result<Found> {
        if runs.jobs.sites.is_shut(url.as_str()) {
            return Err(Error::Unavailable);
        }
        let deadline = Instant::now() + Duration::from_secs(8);
        let opens = || {
            if let Ok(mut urls) = self.opens.lock()
                && urls.len() < 64
            {
                urls.insert(url.to_string());
            }
        };
        let own = match fetch::read_page(self.reader().await, url.clone(), deadline, &|u| {
            public_page(u) && runs.allowed_site(u.as_str())
        })
        .await
        {
            Ok((at, page)) => match zephium_agentic::wall_address_reason(&at) {
                None => Some(found(page)),
                Some(_) => return Err(Error::Unavailable),
            },
            // A deeper search can fill in a sparse page, never get around
            // a refusal, a human check or the profile's network route.
            Err(PageRefusal::Empty) => None,
            Err(PageRefusal::Read(ReadRefusal::Status(StatusRefusal::Missing))) => {
                return Err(Error::Missing)
            }
            Err(why) => {
                if why == PageRefusal::Read(ReadRefusal::Status(StatusRefusal::Challenge)) {
                    runs.jobs.sites.shut(url.as_str());
                }
                if real::may_open(&why) {
                    opens();
                }
                return Err(Error::Unavailable);
            }
        };
        let length = |f: &Found| f.passages.iter().map(|p| p.text.len()).sum::<usize>();
        opens();
        if own.as_ref().is_some_and(|f| length(f) >= ENOUGH) {
            return own.ok_or(Error::Unavailable);
        }
        let Some(other) = other.filter(|_| runs.rules().unrestricted()) else {
            return own.ok_or(Error::Unavailable);
        };
        let read = other.read(zephium_search::Kind::Web, &url);
        let Ok(Ok(item)) = tokio::time::timeout(Duration::from_secs(8), read).await else {
            return own.ok_or(Error::Unavailable);
        };
        let mut page = found(fetch::from_markdown(
            item.text.as_deref().unwrap_or_default(),
        ));
        page.title = item.title;
        page.dated = item
            .published
            .and_then(|d| d.get(..10).map(str::to_owned))
            .filter(|d| d.bytes().all(|b| b.is_ascii_digit() || b == b'-'));
        page.picture = item.picture.map(|p| p.url.into());
        Ok(match own {
            Some(own) if length(&own) >= length(&page) => own,
            Some(own) => Found {
                dated: page.dated.or(own.dated),
                picture: page.picture.or(own.picture),
                ..page
            },
            None => page,
        })
    }

    /// The picture a page names, if it is large enough to show a thing.
    pub async fn picture(&self, url: url::Url) -> Result<Vec<u8>> {
        let pictures = zephium_search::Pictures::new(self.reader().await);
        let picture = zephium_search::Picture {
            url,
            width: None,
            height: None,
            shape: None,
        };
        let bytes = pictures
            .fetch(&picture)
            .await
            .map_err(|_| Error::Unavailable)?
            .image()
            .bytes;
        tokio::task::spawn_blocking(move || {
            let (width, height) = image::ImageReader::new(std::io::Cursor::new(&bytes[..]))
                .with_guessed_format()
                .ok()?
                .into_dimensions()
                .ok()?;
            let shaped = width * 10 >= height * 7 && width <= height * 3;
            (width >= LEAST.0 && height >= LEAST.1 && shaped).then(|| bytes.to_vec())
        })
        .await
        .ok()
        .flatten()
        .ok_or(Error::Unavailable)
    }
}

pub(super) fn found(page: fetch::PageWords) -> Found {
    let line = |text: String| Passage {
        heading: false,
        text,
    };
    let mut passages: Vec<Passage> = offers(&page.records).into_iter().map(line).collect();
    passages.extend(page.blocks.into_iter().map(|b| Passage {
        heading: b.heading,
        text: b.text,
    }));
    let shown = page.shown.into_iter().map(|shown| w::Pictured {
        under: shown.under,
        says: shown.says,
        url: shown.url.into(),
    });
    Found {
        title: page.title,
        dated: page.dated,
        picture: page.picture.map(Into::into),
        shown: shown.collect(),
        passages,
    }
}

/// What a shop's own record says it sells and for how much, written the way
/// its page shows it.
fn offers(records: &[String]) -> Vec<String> {
    fn walk<'a>(value: &'a Value, out: &mut Vec<&'a Value>, depth: u8) {
        if depth > 6 || out.len() >= 12 {
            return;
        }
        match value {
            Value::Array(list) => list.iter().for_each(|v| walk(v, out, depth + 1)),
            Value::Object(map) => {
                if map.contains_key("offers") && map.contains_key("name") {
                    out.push(value);
                }
                map.values().for_each(|v| walk(v, out, depth + 1));
            }
            _ => {}
        }
    }
    let text = |v: &Value| match v {
        Value::String(s) => Some(s.trim().to_owned()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    };
    let mut lines = Vec::new();
    for record in records {
        let Ok(record) = serde_json::from_str::<Value>(record) else {
            continue;
        };
        let mut products = Vec::new();
        walk(&record, &mut products, 0);
        for product in products {
            let Some(name) = text(&product["name"]).filter(|n| n.len() <= 160) else {
                continue;
            };
            let offer = match &product["offers"] {
                Value::Array(list) => list.first().unwrap_or(&Value::Null),
                one => one,
            };
            let price = ["price", "lowPrice"]
                .iter()
                .find_map(|k| text(&offer[*k]))
                .or_else(|| text(&offer["priceSpecification"]["price"]))
                .filter(|p| {
                    p.len() <= 12
                        && p.bytes()
                            .all(|b| b.is_ascii_digit() || matches!(b, b'.' | b','))
                });
            let (Some(price), Some(currency)) = (price, text(&offer["priceCurrency"])) else {
                continue;
            };
            let price = match currency.as_str() {
                "USD" => format!("${price}"),
                "EUR" => format!("€{price}"),
                "GBP" => format!("£{price}"),
                other if other.len() == 3 => format!("{price} {other}"),
                _ => continue,
            };
            let mut line = format!("{name}: {price}");
            if let (Some(score), Some(count)) = (
                text(&product["aggregateRating"]["ratingValue"]),
                text(&product["aggregateRating"]["reviewCount"])
                    .or_else(|| text(&product["aggregateRating"]["ratingCount"])),
            ) && score.len() <= 6
                && count.len() <= 9
            {
                line.push_str(&format!(" | rated {score} in {count} reviews"));
            }
            if !lines.contains(&line) && lines.len() < 8 {
                lines.push(line);
            }
        }
    }
    lines
}

/// The press that refuses optional cookies, where the page offers one plainly.
/// The policy that judges every click has to call it harmless too.
pub(super) fn plain_refusal(read: &page_reader::PageRead) -> Option<steps::PlannedStep> {
    let look = read.observation();
    let target = consent::refusal(look)?;
    let step = StepRequest {
        verb: Verb::Click,
        read: read.id(),
        target: None,
        direction: None,
        value: None,
    };
    steps::plan(look, read.frame(), Some(target), &step)
        .ok()
        .filter(|plan| matches!(plan.resolved.effect, StepEffect::Read))
}

impl Runs {
    /// Brings a page the run opened into view and clears its cookie banner,
    /// so the person sees the page and not the banner. Says how it stands as
    /// soon as that is known, or goes on looking where `stays`. Says nothing
    /// when a read needs the view first or a page is held in it.
    async fn show(
        &self,
        key: Key,
        card: CardId,
        events: &mpsc::Sender<Update>,
        (wanted, stays): (Option<&AtomicUsize>, bool),
        held: &Held,
    ) -> Option<Shown> {
        let started = Instant::now();
        let mut asked = None::<Instant>;
        let way = || wanted.is_some_and(|n| n.load(Ordering::SeqCst) > 0) || held.bars(card);
        let gone = || self.check(key).is_err() || events.is_closed();
        while started.elapsed() < Duration::from_secs(10) {
            if gone() {
                return Some(Shown::Clear);
            }
            if way() {
                return None;
            }
            match self.visible.page(key.scope(), card, None) {
                Some(page) if page.anonymous && page_reader::readable(page.item) => {
                    // Blank until it could be looked at once.
                    let mut now = if stays { Shown::Clear } else { Shown::Blank };
                    // The banner often comes a while after the page.
                    for _ in 0..7 {
                        tokio::time::sleep(Duration::from_millis(700)).await;
                        if gone() {
                            return Some(Shown::Clear);
                        }
                        if way() {
                            return None;
                        }
                        let Ok(View::Page { title, .. }) = self.shown(key, card).await else {
                            return Some(Shown::Clear);
                        };
                        // Taken anew: the window may have drawn it again.
                        let Some(page) = self
                            .visible
                            .page(key.scope(), card, None)
                            .filter(|p| p.anonymous)
                        else {
                            continue;
                        };
                        match self.refuse_cookies(key, card, page).await {
                            Ok(Banner::Refused) => return Some(Shown::Refused),
                            // Some checks say so only in their title.
                            Ok(Banner::None)
                                if zephium_agentic::WallHeading::classify(&title).is_some() =>
                            {
                                now = Shown::Blank
                            }
                            // Its words are known, and it shows none of them.
                            Ok(Banner::Empty) => now = Shown::Blank,
                            Ok(Banner::None) if !stays => return Some(Shown::Clear),
                            Ok(Banner::None) => now = Shown::Clear,
                            Ok(Banner::Shut) => now = Shown::Blank,
                            // Seen twice: it was tried and does not go.
                            Ok(Banner::Stays) if now == Shown::Covered => {
                                return Some(Shown::Covered)
                            }
                            Ok(Banner::Stays) | Err(Error::Consent) => now = Shown::Covered,
                            Err(Error::Stale | Error::Unavailable) => {}
                            Err(_) => return Some(now),
                        }
                    }
                    if now == Shown::Blank {
                        break;
                    }
                    return Some(now);
                }
                Some(_) => {}
                // The card may not be on the canvas yet when first asked for.
                None if asked.is_none_or(|t| t.elapsed() > Duration::from_millis(900)) => {
                    asked = Some(Instant::now());
                    let _ = events.try_send(Update::Show(card));
                }
                None => {}
            }
            tokio::time::sleep(Duration::from_millis(80)).await;
        }
        // In the window all this time, with nothing to see on it.
        Some(if self.visible.holds(card) {
            Shown::Blank
        } else {
            Shown::Clear
        })
    }

    /// Goes on looking at a page that stands clear: its banner often comes
    /// a while after the page.
    pub(super) async fn watch(
        &self,
        key: Key,
        card: CardId,
        events: mpsc::Sender<Update>,
        held: Held,
    ) -> Shown {
        if self.visible.page(key.scope(), card, None).is_none() {
            return Shown::Clear;
        }
        let shown = self.show(key, card, &events, (None, true), &held).await;
        shown.unwrap_or(Shown::Clear)
    }

    /// Shows a page as soon as it lies in view with others, or in its turn,
    /// and again after what it gave way to.
    pub(super) async fn show_in_turn(
        &self,
        key: Key,
        card: CardId,
        events: mpsc::Sender<Update>,
        watched: Arc<tokio::sync::Mutex<()>>,
        wanted: Arc<AtomicUsize>,
        held: Held,
    ) -> Shown {
        /// How long the page may take to come into view by itself.
        const COMES: Duration = Duration::from_millis(1500);
        let mut started = Instant::now();
        let mut told = false;
        while started.elapsed() < COMES {
            if !told && !held.bars(card) {
                told = events.try_send(Update::Show(card)).is_ok();
            }
            let page = self.visible.page(key.scope(), card, None);
            if page.is_some_and(|p| p.anonymous) {
                if let Some(shown) = self.show(key, card, &events, (None, false), &held).await {
                    return shown;
                }
                break;
            }
            tokio::time::sleep(Duration::from_millis(60)).await;
        }
        while started.elapsed() < Duration::from_secs(60) {
            // A person may take as long as they like to answer.
            let waiting = Instant::now();
            held.until_free(card).await;
            started += waiting.elapsed();
            let turn = watched.lock().await;
            if let Some(shown) = self
                .show(key, card, &events, (Some(&wanted), false), &held)
                .await
            {
                return shown;
            }
            drop(turn);
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
        Shown::Clear
    }

    /// Shows on the page itself what was taken from it, where the run opened
    /// that page and nobody else has it.
    pub(super) fn point_out(&self, scope: Scope, card: CardId, words: &str) {
        let page = self.visible.page(scope, card, None);
        let Some(page) = page.filter(|page| page.anonymous) else {
            return;
        };
        let words = words.trim_end_matches('…').to_owned();
        let visible = self.visible.clone();
        let done = move |found| {
            if found {
                visible.outdate(card);
            }
        };
        self.engine
            .page_highlight(page.item, page.epoch, words, true, done);
    }

    async fn shown(&self, key: Key, card: CardId) -> Result<View> {
        let View::Card(Some(item)) = self.product.read(key.scope(), Query::Card(card)).await?
        else {
            return Err(Error::Missing);
        };
        let p::CardKind::Page(page) = item.kind else {
            return Err(Error::Invalid);
        };
        Ok(self.product.read(key.scope(), Query::Page(page)).await?)
    }

    /// Presses a plain refusal of optional cookies on a page the run opened
    /// for itself, unless they turned that off. Nothing else is pressed: never
    /// an accept, and no settings. A page that opens only to those who accept
    /// is `Consent`.
    pub(super) async fn refuse_cookies(
        &self,
        key: Key,
        card: CardId,
        page: Page,
    ) -> Result<Banner> {
        let mut refused = false;
        let may = page.anonymous && self.rules().refuses_cookies();
        for _ in 0..2 {
            let read = self.observe(page).await?;
            let kept = page_reader::planned_read(page.item, read.read)
                .filter(|r| r.epoch() == page.epoch)
                .ok_or(Error::Stale)?;
            let look = kept.observation();
            let stays = || {
                let wall = zephium_agentic::document_wall_heading(look).map(|h| h.reason());
                if consent::walled(look) {
                    Err(Error::Consent)
                } else if wall.is_some() {
                    Ok(Banner::Shut)
                } else if consent::covered(look) {
                    Ok(Banner::Stays)
                } else if refused {
                    // Its picture may still show the banner.
                    self.visible.outdate(card);
                    Ok(Banner::Refused)
                } else if read.passages.iter().map(|p| p.text.len()).sum::<usize>() < SEEN {
                    Ok(Banner::Empty)
                } else {
                    Ok(Banner::None)
                }
            };
            let Some(plan) = plain_refusal(&kept).filter(|_| may) else {
                return stays();
            };
            if !self.untouched(page).await {
                return Err(Error::Stale);
            }
            // Dropping the read also retires a press waiting on the page.
            let (_active, cancel) = watch::channel(false);
            let pressed = self
                .jobs
                .actions
                .get()
                .ok_or(Error::Stale)?
                .agent(
                    crate::door::Offered {
                        key,
                        card,
                        changed: None,
                        page,
                        url: None,
                        issued: Instant::now(),
                        effect: Effect::Local,
                        approved: false,
                        cancel,
                    },
                    &kept,
                    plan.proposal,
                )
                .await;
            match pressed {
                // The page says next whether it worked.
                Ok(()) | Err(Error::Unknown) => {}
                Err(e) => return Err(e),
            }
            refused = true;
            #[cfg(debug_assertions)]
            if std::env::var_os("ZEPHIUM_AGENT_TRACE").is_some() {
                eprintln!("COOKIES refused");
            }
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
        Ok(Banner::Stays)
    }
}

/// What became of a page's cookie banner.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Banner {
    None,
    Refused,
    /// It covers the page and offers no refusal, or kept it.
    Stays,
    /// No banner: the site shows a check or a refusal in place of the page.
    Shut,
    /// No banner, and nothing else to see either, or not yet.
    Empty,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn no_other_page_comes_into_view_while_one_is_asked_about() {
        use w::{Activity, Event};
        let held = Held::default();
        let (card, other) = (CardId::generate(), CardId::generate());
        let effect = w::Effect::Send;
        let looked = |held: Held, card| async move {
            tokio::time::timeout(Duration::from_millis(20), held.until_free(card))
                .await
                .is_ok()
        };
        let read = |held: Held, card| async move {
            tokio::time::timeout(Duration::from_millis(20), held.until_answered(card))
                .await
                .is_ok()
        };
        let asks = |card| {
            Event::Permission(w::Permission {
                id: ResourceId::generate(),
                card,
                effect,
                target: "https://example.org".into(),
                preview: "Send".into(),
                cost: None,
                why: String::new(),
            })
        };
        // Read, but nothing is asked yet. Another read goes on.
        held.read(card);
        held.hear(&Event::Step(Activity::Read(card, 1)));
        assert!(held.bars(other) && !held.bars(card));
        assert!(!looked(held.clone(), other).await && looked(held.clone(), card).await);
        assert!(read(held.clone(), other).await);
        // Asked: a read waits as well, and no read takes the question's place.
        held.hear(&Event::Step(Activity::Asked(card, effect)));
        held.hear(&asks(card));
        held.read(other);
        held.let_go();
        held.hear(&Event::Step(Activity::Search(other)));
        assert!(held.bars(other) && !read(held.clone(), other).await);
        // They said yes: the page stays until it was pressed or could not be.
        for done in [Activity::Used(card, effect), Activity::Refused] {
            held.hear(&asks(card));
            held.hear(&Event::Step(Activity::Approved));
            assert!(held.bars(other) && !looked(held.clone(), other).await);
            held.hear(&Event::Step(done));
            assert!(!held.bars(other) && looked(held.clone(), other).await);
        }
        // They said no: the look that waited goes on.
        held.hear(&asks(card));
        let waiting = tokio::spawn(looked(held.clone(), other));
        tokio::task::yield_now().await;
        held.hear(&Event::Step(Activity::Declined));
        assert!(waiting.await.unwrap() && !held.bars(other));
        // A run that goes on without acting lets go by itself.
        held.read(card);
        held.hear(&Event::Step(Activity::Search(other)));
        assert!(!held.bars(other));
    }

    #[test]
    fn a_shops_record_gives_its_price_as_the_page_writes_it() {
        let record = r#"{"@graph":[{"@type":"Product","name":"Quiet One",
            "offers":{"@type":"Offer","price":349.99,"priceCurrency":"USD"},
            "aggregateRating":{"ratingValue":"4.6","reviewCount":1234}},
            {"@type":"Product","name":"No price","offers":{"priceCurrency":"USD"}},
            {"@type":"Product","name":"Odd","offers":{"price":"call us","priceCurrency":"USD"}}]}"#;
        assert_eq!(
            offers(&[record.into(), "not json".into()]),
            ["Quiet One: $349.99 | rated 4.6 in 1234 reviews"]
        );
    }
}
