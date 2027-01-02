//! What the places of a person's library ask beside their lists: where a page
//! was left, the pictures of kept pages, and what a downloaded file shows.
use super::*;
use crate::downloads::files::Face;
use std::io::Cursor;
use zephium_core::bookmarks::{BookmarkReply, BookmarkRequest};
use zephium_core::ports::store::Store;
use zephium_core::product::Forgotten;

/// A page that was seen lately is kept as large as it stands on the canvas.
/// This is what one sees of it after every start, until it is there itself.
pub const PAGE_WIDE: u32 = 1024;
/// An older one, and a picture a page names as its own, is at most this large.
const WIDE: u32 = 480;
const HIGH: u32 = 360;
/// The store takes no more for one of them, and for an older one this much.
const ROOM: usize = 128 * 1024;
const LIGHT: usize = 64 * 1024;
/// A page changes, and the first picture of a visit is often of a page still
/// being drawn: a later one takes its place, though not at every step.
const HOLDS: i64 = 1;

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

/// The top of the page in the shape of a tile.
fn tile(image: &image::RgbaImage, wide: u32, room: usize) -> Option<Vec<u8>> {
    let (w, h) = image.dimensions();
    if w < 64 || h < 40 {
        return None;
    }
    let high = (w * HIGH / WIDE).min(h);
    let top = image::imageops::crop_imm(image, 0, 0, w, high).to_image();
    let small = if w > wide {
        image::imageops::thumbnail(&top, wide, (high * wide / w).max(1))
    } else {
        top
    };
    let small = image::DynamicImage::ImageRgba8(small).into_rgb8();
    jpeg(&small, room)
}

/// Pages that were not seen for a while take less room.
async fn lighten(aside: &Aside, service: &Product) {
    for (url, seen, body) in service.heavy_pictures().await.unwrap_or_default() {
        let made = aside.does(move || {
            let image = image::load_from_memory_with_format(&body, image::ImageFormat::Jpeg);
            tile(&image.ok()?.into_rgba8(), WIDE, LIGHT)
        });
        if let Some(Some(body)) = made.await {
            let _ = service.lighter_picture(url, seen, body).await;
        }
    }
}

/// One that a search showed. It may be seen large again.
fn found(image: &image::RgbaImage) -> Option<Vec<u8>> {
    const SIDE: u32 = 640;
    let (w, h) = image.dimensions();
    let most = w.max(h);
    let small = (most > SIDE).then(|| {
        let side = |of: u32| (of * SIDE / most).max(1);
        image::imageops::thumbnail(image, side(w), side(h))
    });
    on_white(small.as_ref().unwrap_or(image))
}

/// Its clear parts are seen on white, as on most pages.
fn on_white(image: &image::RgbaImage) -> Option<Vec<u8>> {
    let mut ground = image::RgbaImage::from_pixel(image.width(), image.height(), [255; 4].into());
    image::imageops::overlay(&mut ground, image, 0, 0);
    jpeg(&image::DynamicImage::ImageRgba8(ground).into_rgb8(), ROOM)
}

fn jpeg(small: &image::RgbImage, room: usize) -> Option<Vec<u8>> {
    [84, 68, 50].into_iter().find_map(|quality| {
        let mut body = Cursor::new(Vec::new());
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut body, quality)
            .encode_image(small)
            .ok()?;
        Some(body.into_inner()).filter(|body| body.len() <= room)
    })
}

/// The whole of a picture the page names, small.
fn small(bytes: &[u8]) -> Option<Vec<u8>> {
    let reader = image::ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let (w, h) = reader.into_dimensions().ok()?;
    // A site's mark or a line of a banner shows nothing of the page.
    if w < 200 || h < 105 || w > h * 4 || h > w * 3 || u64::from(w) * u64::from(h) > 40_000_000 {
        return None;
    }
    let image = image::load_from_memory(bytes).ok()?;
    let small = if w > WIDE || h > HIGH {
        image.thumbnail(WIDE, HIGH)
    } else {
        image
    };
    on_white(&small.into_rgba8())
}

fn bookmarked(store: &dyn Store, profile: ProfileId, url: &str) -> bool {
    let find = BookmarkRequest::Find {
        query: None,
        url: Some(url.to_owned()),
        title: None,
    };
    matches!(store.bookmarks(profile, find),
        BookmarkReply::Entries(rows) if !rows.is_empty())
}

/// Does what would hold up the one who asks. What a window is asked may be
/// waited for from anywhere, also from a thread that knows no runtime.
#[derive(Clone)]
pub(super) struct Aside(tokio::runtime::Handle);

impl Aside {
    pub fn here() -> Self {
        Self(tokio::runtime::Handle::current())
    }

    async fn does<T: Send + 'static>(
        &self,
        work: impl FnOnce() -> T + Send + 'static,
    ) -> Option<T> {
        self.0.spawn_blocking(work).await.ok()
    }
}

/// Of pages nobody has any more, those that aren't bookmarks either.
async fn forget_unkept(
    aside: Aside,
    service: Product,
    store: std::sync::Weak<zephium_store::SqliteStore>,
    profile: ProfileId,
    left: Vec<String>,
) {
    if left.is_empty() {
        return;
    }
    let gone = aside.does(move || {
        let store = store.upgrade()?;
        let kept = |url: &String| bookmarked(&*store, profile, url);
        Some(left.into_iter().filter(|url| !kept(url)).collect())
    });
    if let Some(Some(gone)) = gone.await {
        let _ = service.forget_pictures(gone).await;
    }
}

impl Window {
    fn library(&self) -> bool {
        crate::door::window_scope(self.queue.id, self.issued.window, !self.private)
    }

    /// Where a page with this address was left last.
    pub fn position_of(
        &self,
        url: String,
    ) -> impl Future<Output = Option<PagePosition>> + Send + 'static + use<> {
        let service = self.library().then(|| self.service.clone());
        async move { service?.position_of(url).await.ok().flatten() }
    }

    /// Keeps the picture of a page that is a bookmark or lies in a workspace,
    /// unless a late one is there. True when it was kept. A private window
    /// keeps none. Whoever calls it has made sure that nothing lies over the
    /// page and that nothing secret is written in it.
    ///
    /// This is the one place for pictures of pages: in the profile, the top of
    /// the page at most 480 by 360, 2000 of them and 40 MiB together. One goes
    /// when its page is closed for good, or with the history and the data of
    /// its site.
    pub fn keep_page_picture<F>(
        &self,
        url: String,
        picture: F,
    ) -> impl Future<Output = bool> + Send + 'static + use<F>
    where
        F: FnOnce() -> Option<image::RgbaImage> + Send + 'static,
    {
        let service = self.library().then(|| self.service.clone());
        let store = self.export_store.clone();
        let aside = self.aside.clone();
        let profile = self.issued.canvas.scope.profile;
        async move {
            let Some(service) = service else {
                return false;
            };
            let now = now();
            if !service
                .picture_wanted(url.clone(), now - HOLDS)
                .await
                .unwrap_or(false)
            {
                return false;
            }
            let held = service.page_held(url.clone()).await.unwrap_or(false);
            let asked = url.clone();
            let kept = store.clone();
            let made = aside.does(move || {
                let kept = held || bookmarked(&*kept.upgrade()?, profile, &asked);
                let image = kept.then(picture).flatten()?;
                tile(&image, PAGE_WIDE, ROOM)
            });
            let Some(Some(body)) = made.await else {
                return false;
            };
            let Ok(left) = service.keep_picture(url, now, body).await else {
                return false;
            };
            lighten(&aside, &service).await;
            forget_unkept(aside, service, store, profile, left).await;
            true
        }
    }

    /// The picture a kept page names as its own, small. It is asked for as
    /// anybody would, without an account.
    pub async fn own_picture(reader: zephium_search::Pictures, url: url::Url) -> Option<Vec<u8>> {
        let picture = zephium_search::Picture {
            url,
            width: None,
            height: None,
            shape: None,
        };
        let bytes = reader.fetch(&picture).await.ok()?.image().bytes;
        tokio::task::spawn_blocking(move || small(&bytes))
            .await
            .ok()?
    }

    /// The pages of one collection and of those in it, in their order.
    pub fn collection_pages(
        &self,
        id: i64,
    ) -> impl Future<Output = Vec<(String, String)>> + Send + 'static + use<> {
        let asked = self.kept(BookmarkRequest::Subtree { root: Some(id) });
        async move {
            match asked.await {
                Some(BookmarkReply::Entries(all)) => all
                    .into_iter()
                    .filter_map(|e| Some((e.title, e.url?)))
                    .collect(),
                _ => Vec::new(),
            }
        }
    }

    /// Kept pages nobody asked about since `before`, the longest ago first.
    pub fn unchecked_pages(
        &self,
        before: i64,
        limit: u32,
    ) -> impl Future<Output = Vec<(i64, String)>> + Send + 'static + use<> {
        let asked = self.kept(BookmarkRequest::Unchecked { before, limit });
        async move {
            match asked.await {
                Some(BookmarkReply::Nodes(all)) => all
                    .into_iter()
                    .filter_map(|n| Some((n.id, n.url?)))
                    .collect(),
                _ => Vec::new(),
            }
        }
    }

    fn kept(
        &self,
        asked: BookmarkRequest,
    ) -> impl Future<Output = Option<BookmarkReply>> + Send + 'static + use<> {
        let store = self.export_store.clone();
        let store = self.library().then_some(store);
        let aside = self.aside.clone();
        let profile = self.issued.canvas.scope.profile;
        async move {
            let store = store?;
            let read = move || Some(store.upgrade()?.bookmarks(profile, asked));
            aside.does(read).await?
        }
    }

    /// What was asked on the days from `since` on and before `today`.
    pub fn asked_rows(
        &self,
        since: Date,
        today: Date,
    ) -> impl Future<Output = Vec<AskedRow>> + Send + 'static + use<> {
        let service = self.library().then(|| self.service.clone());
        let space = self.issued.canvas.scope.space;
        async move {
            match service {
                Some(service) => {
                    let rows = service.asked_rows(space, since, today).await;
                    rows.unwrap_or_default()
                }
                None => Vec::new(),
            }
        }
    }

    /// Whether what they came back to may be offered as a workspace now, where
    /// the day began at `today`. Never in a private window.
    pub fn may_offer(
        &self,
        about: String,
        today: i64,
    ) -> impl Future<Output = bool> + Send + 'static + use<> {
        let service = self.library().then(|| self.service.clone());
        let space = self.issued.canvas.scope.space;
        async move {
            match service {
                Some(service) => {
                    let may = service.may_offer(space, about, today).await;
                    may.unwrap_or(false)
                }
                None => false,
            }
        }
    }

    /// They don't want that to be a workspace.
    pub fn refuse_offer(&self, about: String) -> impl Future<Output = ()> + Send + 'static + use<> {
        let service = self.library().then(|| self.service.clone());
        let space = self.issued.canvas.scope.space;
        async move {
            if let Some(service) = service {
                let _ = service.refuse_offer(space, about).await;
            }
        }
    }

    /// Keeps the first pictures a search showed, for when it is looked at
    /// after the app was closed: at most four, and 60 MiB of all of them. They
    /// go with the search, the history of that time and the data of their
    /// sites. A private window keeps none.
    pub fn keep_found<F>(
        &self,
        card: CardId,
        pictures: F,
    ) -> impl Future<Output = bool> + Send + 'static + use<F>
    where
        F: FnOnce() -> Vec<(String, Option<String>, image::RgbaImage)> + Send + 'static,
    {
        let service = self.library().then(|| self.service.clone());
        let aside = self.aside.clone();
        async move {
            let Some(service) = service else {
                return false;
            };
            let made = aside.does(move || {
                let small = |(name, page, picture): (String, Option<String>, image::RgbaImage)| {
                    let body = found(&picture)?;
                    Some(FoundPicture { name, page, body })
                };
                pictures().into_iter().filter_map(small).take(4).collect()
            });
            match made.await {
                Some(all) => service.keep_found(card, now(), all).await.is_ok(),
                None => false,
            }
        }
    }

    /// The pictures a search showed first, each with what it is of and the
    /// page it is from.
    pub fn found_pictures(
        &self,
        card: CardId,
    ) -> impl Future<Output = Vec<(String, Option<String>, image::RgbaImage)>> + Send + 'static + use<>
    {
        let service = self.library().then(|| self.service.clone());
        let aside = self.aside.clone();
        async move {
            let Some(service) = service else {
                return Vec::new();
            };
            let all = service.found_pictures(card).await.unwrap_or_default();
            if all.is_empty() {
                return Vec::new();
            }
            let drawn = aside.does(move || {
                let drawn = all.into_iter().filter_map(|picture| {
                    let image = image::load_from_memory_with_format(
                        &picture.body,
                        image::ImageFormat::Jpeg,
                    );
                    Some((picture.name, picture.page, image.ok()?.into_rgba8()))
                });
                drawn.collect()
            });
            drawn.await.unwrap_or_default()
        }
    }

    /// The page's own picture where it is kept, else what was seen of it, at
    /// most `wide`.
    pub fn page_picture(
        &self,
        url: String,
        wide: u32,
    ) -> impl Future<Output = Option<image::RgbaImage>> + Send + 'static + use<> {
        let service = self.library().then(|| self.service.clone());
        let store = self.export_store.clone();
        let aside = self.aside.clone();
        let profile = self.issued.canvas.scope.profile;
        async move {
            let service = service?;
            let asked = BookmarkRequest::Picture { url: url.clone() };
            let own = aside.does(move || match store.upgrade()?.bookmarks(profile, asked) {
                BookmarkReply::Picture(picture) => picture,
                _ => None,
            });
            let body = match own.await? {
                Some(own) => own,
                None => service.kept_picture(url).await.ok()??,
            };
            aside
                .does(move || {
                    let image =
                        image::load_from_memory_with_format(&body, image::ImageFormat::Jpeg)
                            .ok()?;
                    let (w, h) = (image.width(), image.height());
                    if w > PAGE_WIDE || h > PAGE_WIDE {
                        return None;
                    }
                    let image = image.into_rgba8();
                    Some(match w > wide {
                        true => image::imageops::thumbnail(&image, wide, (h * wide / w).max(1)),
                        false => image,
                    })
                })
                .await?
        }
    }

    /// The pictures of bookmarks that were removed. One that is kept in
    /// another folder too, or lies in a workspace, stays.
    pub fn forget_pictures(
        &self,
        urls: Vec<String>,
    ) -> impl Future<Output = ()> + Send + 'static + use<> {
        let service = self.library().then(|| self.service.clone());
        let store = self.export_store.clone();
        let aside = self.aside.clone();
        let profile = self.issued.canvas.scope.profile;
        async move {
            let Some(service) = service else { return };
            let mut left = Vec::new();
            for url in urls {
                if matches!(service.page_held(url.clone()).await, Ok(false)) {
                    left.push(url);
                }
            }
            forget_unkept(aside, service, store, profile, left).await;
        }
    }

    /// The pictures of a site whose data is cleared.
    pub fn forget_site_pictures(
        &self,
        site: String,
    ) -> impl Future<Output = ()> + Send + 'static + use<> {
        let service = self.library().then(|| self.service.clone());
        async move {
            if let Some(service) = service {
                let _ = service.forget_seen(Forgotten::Site(site)).await;
            }
        }
    }

    /// After something was cleared one by one: what was copied before an
    /// upgrade goes too. True once there is none.
    pub fn forget_copies(&self) -> impl Future<Output = bool> + Send + 'static + use<> {
        let (aside, store) = (self.aside.clone(), self.export_store.clone());
        async move {
            let gone = move || store.upgrade().is_none_or(|store| store.forget_copies());
            aside.does(gone).await.unwrap_or(false)
        }
    }

    /// What a finished download shows, once the file is seen to be there.
    pub fn face_of(
        &self,
        download: String,
        side: u32,
    ) -> impl Future<Output = Face> + Send + 'static + use<> {
        let allowed = crate::door::window_scope(self.queue.id, self.issued.window, true);
        let files = self.downloaded.upgrade().filter(|_| allowed);
        async move {
            match files.map(|files| files.face(download, side)) {
                Some(face) => face.await,
                None => Face::Unknown,
            }
        }
    }

    /// Puts visits of another time into the history, each with the words of its
    /// search and of its page. Only for the gallery and the app check.
    #[cfg(debug_assertions)]
    pub fn seed_visits(
        &self,
        visits: Vec<(
            zephium_core::ports::store::ImportedVisit,
            Option<String>,
            String,
        )>,
    ) {
        let Some(store) = self.export_store.upgrade() else {
            return;
        };
        let profile = self.issued.canvas.scope.profile;
        for (visit, search, words) in visits {
            let url = visit.url.clone();
            store.edit_visit(profile, zephium_store::VisitEdit::Seed(visit, search));
            if !words.is_empty() {
                store.edit_visit(profile, zephium_store::VisitEdit::Words(url, words));
            }
        }
    }

    /// The file of a finished download, for as long as it is there.
    pub fn file_of(
        &self,
        download: String,
    ) -> impl Future<Output = Option<std::path::PathBuf>> + Send + 'static + use<> {
        let files = self.downloaded.upgrade().filter(|_| self.library());
        async move { files?.place(download).await.ok() }
    }
}
