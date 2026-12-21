//! Windowless daily check with anonymous public reads and no page actions.
use super::*;
use zephium_public_fetch::RouteSource;
use zephium_search::{ConfiguredServer, Depth, Kind, Mode, ResultReader};

struct Network {
    product: p::ProductService,
    web: pages::Web,
    server: ConfiguredServer,
    readers: Mutex<HashMap<CardId, ResultReader>>,
}

impl w::Checkpoints for Network {
    async fn load(&self, key: Key) -> Result<Vec<u8>> {
        self.product.load(key).await
    }

    async fn replace(&self, key: Key, previous: u64, bytes: Vec<u8>) -> Result<()> {
        self.product.replace(key, previous, bytes).await
    }
}

fn address(raw: &str) -> Result<url::Url> {
    let url = url::Url::parse(raw).map_err(|_| Error::Invalid)?;
    if url.scheme() != "https" || !public_page(&url) {
        return Err(Error::Invalid);
    }
    Ok(url)
}

impl w::Host for Network {
    async fn read(&self, key: Key, mode: w::ReadMode, s: Selection) -> Result<w::Reading> {
        let View::Card(Some(card)) = self.product.read(key.scope(), Query::Card(s.card)).await?
        else {
            return Err(Error::Missing);
        };
        match (mode, card.kind) {
            (w::ReadMode::Public, p::CardKind::Search(id)) => {
                let View::Search { query, .. } =
                    self.product.read(key.scope(), Query::Search(id)).await?
                else {
                    return Err(Error::Missing);
                };
                let mut request = zephium_search::Request::new(query, Mode::Everything);
                request.depth = Depth::Deeper;
                request.parts = vec![Kind::Web];
                let (subject, reader) = self
                    .server
                    .search_reading(request, |_| {})
                    .await
                    .map_err(|_| Error::Unavailable)?;
                if let Some(reader) = reader {
                    self.readers.lock().unwrap().insert(s.card, reader);
                }
                browser::search_reading(&subject)
            }
            (w::ReadMode::Workspace, p::CardKind::Note(_)) => Ok(w::Reading {
                text: card.title,
                detail: None,
                actions: vec![],
            }),
            _ => Err(Error::Unavailable),
        }
    }

    fn reads_results(&self) -> bool {
        true
    }

    async fn read_result(&self, _: Key, search: Option<CardId>, url: String) -> Result<w::Found> {
        let reader = search.and_then(|id| self.readers.lock().unwrap().get(&id).cloned());
        self.web
            .words(address(&url)?, reader, Default::default)
            .await
    }

    async fn picture(&self, _: Key, url: String) -> Result<Vec<u8>> {
        self.web.picture(address(&url)?).await
    }

    async fn perform(&self, _: Key, _: w::Job, _: watch::Receiver<bool>) -> Result<String> {
        Err(Error::Invalid)
    }
}

#[tokio::test]
#[ignore = "uses the local model and live public web"]
async fn answers_from_pages_that_were_read() {
    w::check_live_answers(|product, origin| {
        let routes = RouteSource::new(&tokio::runtime::Handle::current());
        routes.set_app_proxy(None);
        Network {
            product,
            web: pages::Web::by(routes, Default::default()),
            server: ConfiguredServer::new(origin).unwrap(),
            readers: Mutex::default(),
        }
    })
    .await;
}
