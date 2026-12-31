//! A page that stays open out of sight for pictures that only it can show.
//! They are cut from what it draws, one after the other. Dropping it closes
//! the page.

use super::*;
use zephium_engine::PagePicture;
use zephium_search::PageTile;

const COMES: Duration = Duration::from_millis(40);
/// How long the pictures of a page of results have, all of them and each.
const ALL: Duration = Duration::from_millis(2600);
const EACH: Duration = Duration::from_millis(900);
/// The longer side of one in the page. It is taken at twice that.
const SIDE: u32 = 200;
/// A row of what is sold holds fewer.
const MOST: usize = 6;

pub(super) struct Drawn {
    pub read: Read,
    pub events: async_channel::Sender<EngineEvent>,
    pub at: (String, NavigationPresentationId),
    pub names: Arc<[String]>,
    pub side: u32,
}

impl Drawn {
    pub fn ask(&mut self, wanted: &[url::Url], side: u32) {
        self.names = wanted.iter().map(url::Url::to_string).collect();
        self.side = side;
    }

    /// One of them, once it is there. The page may not have it.
    pub async fn picture(
        &self,
        at: usize,
        picture: url::Url,
        is_open: impl Fn() -> bool,
    ) -> Option<PageTile> {
        let (search, (url, navigation)) = (&self.read.search, &self.at);
        let page = || (url.clone(), *navigation);
        while is_open() && !self.events.is_closed() {
            let (send, recv) = oneshot::channel();
            let names = self.names.clone();
            let id = self.read.id;
            let said = move |said| _ = send.send(said);
            search
                .engine
                .page_picture(id, page(), names, at, self.side, said);
            match recv.await.ok()? {
                PagePicture::Missing => return None,
                PagePicture::Coming => tokio::time::sleep(COMES).await,
                PagePicture::Before(place) => {
                    return tiles::one(&self.read, page(), picture, place).await;
                }
            }
        }
        None
    }

    /// All of them that come in time.
    pub fn pictures(mut self) -> zephium_search::PagePictures {
        Box::new(move |mut wanted| {
            Box::pin(async move {
                wanted.truncate(MOST);
                self.ask(&wanted, SIDE);
                let until = tokio::time::Instant::now() + ALL;
                let mut out = Vec::new();
                for (at, url) in wanted.into_iter().enumerate() {
                    let until = until.min(tokio::time::Instant::now() + EACH);
                    let is_open = || self.read.search.ready.load(Ordering::Acquire);
                    let one = self.picture(at, url, is_open);
                    out.extend(tokio::time::timeout_at(until, one).await.ok().flatten());
                }
                out
            })
        })
    }
}
