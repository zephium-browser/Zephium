//! Windowless live proof. Only anonymous public reads through the configured
//! local search service and the browser's bounded public reader.
use super::*;
use zephium_public_fetch::{self as fetch, PublicReader, RouteSource};
use zephium_search::{ConfiguredServer, Depth, Kind, Mode, ResultReader};

pub(super) struct Network {
    reader: PublicReader,
    searches: Mutex<BTreeMap<CardId, ResultReader>>,
}

impl Network {
    pub fn new() -> Self {
        let routes = RouteSource::new(&tokio::runtime::Handle::current());
        routes.set_app_proxy(None);
        Self {
            reader: PublicReader::new(Default::default(), routes),
            searches: Mutex::default(),
        }
    }

    pub async fn search(&self, id: CardId, query: String) -> Result<String> {
        let mut request = zephium_search::Request::new(query, Mode::Everything);
        request.depth = Depth::Deeper;
        request.parts = vec![Kind::Web];
        let (subject, reader) = ConfiguredServer::new(super::replay::LOCAL)
            .map_err(|_| Error::Invalid)?
            .search_reading(request, |_| {})
            .await
            .inspect_err(|e| eprintln!("Search failed ({e})"))
            .map_err(|_| Error::Unavailable)?;
        eprintln!(
            "Search returned {} hits (failures {:?})",
            subject.hits().len(),
            subject.failures()
        );
        if let Some(reader) = reader {
            self.searches.lock().unwrap().insert(id, reader);
        }
        let mut text = String::new();
        for hit in subject.hits() {
            let item = &hit.first.item;
            if !allowed(&item.url) {
                continue;
            }
            let snippet = item
                .text
                .as_deref()
                .unwrap_or("")
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ");
            let line = format!(
                "{} {} | {}\n",
                item.title,
                item.url,
                truncate(&snippet, 280).0
            );
            if text.len() + line.len() > MAX_CONTEXT_ITEM_BYTES {
                break;
            }
            if safe(&line, MAX_CONTEXT_ITEM_BYTES) {
                text.push_str(&line);
            }
        }
        Ok(text)
    }

    pub async fn read(&self, search: Option<CardId>, address: String) -> Result<Found> {
        let url = url::Url::parse(&address).map_err(|_| Error::Invalid)?;
        require(allowed(&url))?;
        let reader = search.and_then(|id| self.searches.lock().unwrap().get(&id).cloned());
        let deadline = std::time::Instant::now() + Duration::from_secs(8);
        let mut best = match fetch::read_page(&self.reader, url.clone(), deadline, &allowed).await {
            Ok((at, page)) => {
                require(zephium_agentic::wall_address_reason(&at).is_none())?;
                Some(page)
            }
            Err(fetch::PageRefusal::Empty) => None,
            Err(_) => return Err(Error::Unavailable),
        };
        // Same sparse-page fallback as the host. A refusal is final.
        let len = |page: &fetch::PageWords| page.blocks.iter().map(|b| b.text.len()).sum::<usize>();
        let size = best.as_ref().map_or(0, len);
        if size < 1200
            && let Some(reader) = reader
            && let Ok(Ok(item)) =
                tokio::time::timeout(Duration::from_secs(8), reader.read(Kind::Web, &url)).await
        {
            let mut page = fetch::from_markdown(item.text.as_deref().unwrap_or_default());
            if len(&page) > size {
                page.title = item.title;
                page.dated = item
                    .published
                    .and_then(|d| d.get(..10).map(str::to_owned))
                    .filter(|s| s.bytes().all(|b| b.is_ascii_digit() || b == b'-'))
                    .or_else(|| best.as_mut()?.dated.take());
                page.picture = item
                    .picture
                    .map(|p| p.url)
                    .or_else(|| best.as_mut()?.picture.take());
                best = Some(page);
            }
        }
        let page = best.ok_or(Error::Unavailable)?;
        Ok(Found {
            title: page.title,
            dated: page.dated,
            picture: page.picture.map(Into::into),
            passages: page
                .blocks
                .into_iter()
                .map(|b| Passage {
                    heading: b.heading,
                    text: b.text,
                })
                .collect(),
        })
    }

    pub async fn picture(&self, address: String) -> Result<Vec<u8>> {
        let url = url::Url::parse(&address).map_err(|_| Error::Invalid)?;
        require(allowed(&url))?;
        let picture = zephium_search::Picture {
            url,
            width: None,
            height: None,
            shape: None,
        };
        let image = zephium_search::Pictures::new(&self.reader)
            .fetch(&picture)
            .await
            .map_err(|_| Error::Unavailable)?
            .image();
        let (w, h) = image::ImageReader::new(std::io::Cursor::new(&image.bytes[..]))
            .with_guessed_format()
            .map_err(|_| Error::Unavailable)?
            .into_dimensions()
            .map_err(|_| Error::Unavailable)?;
        require(
            w >= 440
                && h >= 260
                && w.saturating_mul(10) >= h.saturating_mul(7)
                && w <= h.saturating_mul(3),
        )?;
        Ok(image.bytes.to_vec())
    }
}

fn allowed(url: &url::Url) -> bool {
    url.scheme() == "https"
        && url.username().is_empty()
        && url.password().is_none()
        && url.port().is_none()
        && crate::sites::site_of(url.as_str()).is_some_and(|s| !crate::sites::is_sensitive(&s))
}
