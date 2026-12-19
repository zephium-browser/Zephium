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
use zephium_public_fetch::{self as fetch, PageRefusal, PublicReader, RouteSource};

/// Words enough that nobody else has to be asked for the page.
const ENOUGH: usize = 1200;
/// Smaller pictures are marks and buttons, not pictures of a thing.
const LEAST: (u32, u32) = (440, 260);

/// One anonymous reader for a run's pages, so their connections are shared.
#[derive(Default)]
pub(super) struct Web {
    reader: tokio::sync::OnceCell<PublicReader>,
    /// Held while one opened page is brought into view and read.
    pub watched: Arc<tokio::sync::Mutex<()>>,
    /// Reads waiting for that; showing a page gives way to them.
    pub wanted: Arc<AtomicUsize>,
}

/// Counts a waiting read, also when it is dropped while it waits.
struct Waiting<'a>(&'a AtomicUsize);
impl Drop for Waiting<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

pub(super) fn public_page(url: &url::Url) -> bool {
    page_reader::public_target(url.as_str()) && !super::super::sensitive_page(url.as_str())
}
impl Web {
    pub async fn turn(&self) -> tokio::sync::MutexGuard<'_, ()> {
        self.wanted.fetch_add(1, Ordering::SeqCst);
        let _waiting = Waiting(&self.wanted);
        self.watched.lock().await
    }

    async fn reader(&self) -> &PublicReader {
        self.reader
            .get_or_init(|| async {
                let routes = RouteSource::new(&tokio::runtime::Handle::current());
                routes.set_app_proxy(None);
                routes.settled().await;
                PublicReader::new(Default::default(), routes)
            })
            .await
    }

    /// A page's words, read here; when the page shows too few without being
    /// run, the search's own reading of it is asked for.
    pub async fn words(
        &self,
        url: url::Url,
        other: Option<zephium_search::ResultReader>,
    ) -> Result<Found> {
        let deadline = Instant::now() + Duration::from_secs(8);
        let own = match fetch::read_page(self.reader().await, url.clone(), deadline, &public_page)
            .await
        {
            Ok((at, page)) => match zephium_agentic::wall_address_reason(&at) {
                None => Some(found(page)),
                Some(zephium_agentic::WorkReadFailure::Consent) => None,
                Some(_) => return Err(Error::Unavailable),
            },
            // The site asks not to be read this way.
            Err(PageRefusal::Robots | PageRefusal::Read(fetch::ReadRefusal::RedirectRefused)) => {
                return Err(Error::Unavailable)
            }
            Err(PageRefusal::Read(_) | PageRefusal::Empty) => None,
        };
        let length = |f: &Found| f.passages.iter().map(|p| p.text.len()).sum::<usize>();
        if own.as_ref().is_some_and(|f| length(f) >= ENOUGH) {
            return own.ok_or(Error::Unavailable);
        }
        let Some(other) = other else {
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

fn found(page: fetch::PageWords) -> Found {
    let line = |text: String| Passage {
        heading: false,
        text,
    };
    let mut passages: Vec<Passage> = offers(&page.records).into_iter().map(line).collect();
    passages.extend(page.blocks.into_iter().map(|b| Passage {
        heading: b.heading,
        text: b.text,
    }));
    Found {
        title: page.title,
        dated: page.dated,
        picture: page.picture.map(Into::into),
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

impl Runs {
    /// Brings a page the run opened into view and clears its cookie banner,
    /// so the person sees the page and not the banner. Says how it stands,
    /// or nothing when a read needs the view first.
    async fn show(
        &self,
        key: Key,
        card: CardId,
        events: &mpsc::Sender<Update>,
        wanted: &AtomicUsize,
    ) -> Option<Shown> {
        let started = Instant::now();
        let mut asked = None::<Instant>;
        let gone = || self.check(key).is_err() || events.is_closed();
        while started.elapsed() < Duration::from_secs(10) {
            if gone() {
                return Some(Shown::Clear);
            }
            if wanted.load(Ordering::SeqCst) > 0 {
                return None;
            }
            match self.visible.page(key.scope(), card, None) {
                Some(page) if page.anonymous && page_reader::readable(page.item) => {
                    // Blank until it could be looked at once.
                    let mut now = Shown::Blank;
                    // The banner often comes a while after the page.
                    for _ in 0..7 {
                        tokio::time::sleep(Duration::from_millis(700)).await;
                        if gone() {
                            return Some(Shown::Clear);
                        }
                        if wanted.load(Ordering::SeqCst) > 0 {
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
                            Ok(Banner::Refused) => return Some(Shown::Clear),
                            // Some checks say so only in their title.
                            Ok(Banner::None)
                                if zephium_agentic::WallHeading::classify(&title).is_some() =>
                            {
                                now = Shown::Blank
                            }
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

    /// Shows a page in its turn, and again after the reads it gave way to.
    pub(super) async fn show_in_turn(
        &self,
        key: Key,
        card: CardId,
        events: mpsc::Sender<Update>,
        watched: Arc<tokio::sync::Mutex<()>>,
        wanted: Arc<AtomicUsize>,
    ) -> Shown {
        let started = Instant::now();
        while started.elapsed() < Duration::from_secs(60) {
            let turn = watched.lock().await;
            if let Some(shown) = self.show(key, card, &events, &wanted).await {
                return shown;
            }
            drop(turn);
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
        Shown::Clear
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

    /// Refuses optional cookies on an anonymous page the run opened, also in
    /// the banner's own settings when it shows no refusal at first. Never
    /// accepts: a page that opens only to those who do is `Consent`.
    pub(super) async fn refuse_cookies(
        &self,
        key: Key,
        card: CardId,
        page: Page,
    ) -> Result<Banner> {
        let (mut refused, mut inside) = (false, false);
        for _ in 0..4 {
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
                } else {
                    Ok(Banner::None)
                }
            };
            let found = if inside {
                consent::refusal(look).map(|t| (t, false))
            } else {
                consent::dismissal(look)
                    .map(|t| (t, false))
                    .or_else(|| consent::settings(look).map(|t| (t, true)))
            };
            let Some((target, settings)) = found else {
                return stays();
            };
            let step = StepRequest {
                verb: Verb::Click,
                read: read.read,
                target: None,
                direction: None,
                value: None,
            };
            // The same policy that judges every click has to call this one
            // harmless too.
            let Some(plan) = steps::plan(look, kept.frame(), Some(target), &step)
                .ok()
                .filter(|plan| matches!(plan.resolved.effect, StepEffect::Read))
            else {
                return stays();
            };
            if !self.untouched(page).await {
                return Err(Error::Stale);
            }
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
                        cancel: None,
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
            inside |= settings;
            refused |= !settings;
            #[cfg(debug_assertions)]
            if std::env::var_os("ZEPHIUM_AGENT_TRACE").is_some() {
                eprintln!("COOKIES {}", if settings { "settings" } else { "refused" });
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
}

#[cfg(test)]
mod tests {
    use super::*;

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
