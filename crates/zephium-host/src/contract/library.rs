//! What the places of a person's library ask beside their lists: where a page
//! was left, the pictures of kept pages, and what a downloaded file shows.
use super::*;
use crate::downloads::files::Face;
use std::io::Cursor;
use zephium_core::bookmarks::{BookmarkReply, BookmarkRequest};
use zephium_core::ports::store::Store;

/// A kept page is drawn at most this large.
const WIDE: u32 = 480;
const HIGH: u32 = 300;
/// The store takes no more for one of them.
const ROOM: usize = 128 * 1024;
/// A page changes; its picture is taken again after this long.
const HOLDS: i64 = 6 * 3600;

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

/// The top of the page in the shape of a tile.
fn tile(image: &image::RgbaImage) -> Option<Vec<u8>> {
    let (w, h) = image.dimensions();
    if w < 64 || h < 40 {
        return None;
    }
    let high = (w * HIGH / WIDE).min(h);
    let top = image::imageops::crop_imm(image, 0, 0, w, high).to_image();
    let small = if w > WIDE {
        image::imageops::thumbnail(&top, WIDE, (high * WIDE / w).max(1))
    } else {
        top
    };
    let small = image::DynamicImage::ImageRgba8(small).into_rgb8();
    [84, 68, 50].into_iter().find_map(|quality| {
        let mut body = Cursor::new(Vec::new());
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut body, quality)
            .encode_image(&small)
            .ok()?;
        Some(body.into_inner()).filter(|body| body.len() <= ROOM)
    })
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

    /// Keeps the picture of a page that is a bookmark, unless a late one is
    /// there. True when it was kept.
    pub fn picture_bookmark<F>(
        &self,
        url: String,
        picture: F,
    ) -> impl Future<Output = bool> + Send + 'static + use<F>
    where
        F: FnOnce() -> Option<image::RgbaImage> + Send + 'static,
    {
        let service = self.library().then(|| self.service.clone());
        let store = self.export_store.clone();
        let profile = self.issued.canvas.scope.profile;
        async move {
            let (Some(service), Some(store)) = (service, store.upgrade()) else {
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
            let find = BookmarkRequest::Find {
                query: None,
                url: Some(url.clone()),
                title: None,
            };
            let made = tokio::task::spawn_blocking(move || {
                let kept = matches!(store.bookmarks(profile, find),
                    BookmarkReply::Entries(rows) if !rows.is_empty());
                if kept {
                    tile(&picture()?)
                } else {
                    None
                }
            });
            match made.await {
                Ok(Some(body)) => service.keep_picture(url, now, body).await.is_ok(),
                _ => false,
            }
        }
    }

    pub fn bookmark_picture(
        &self,
        url: String,
    ) -> impl Future<Output = Option<image::RgbaImage>> + Send + 'static + use<> {
        let service = self.library().then(|| self.service.clone());
        async move {
            let body = service?.kept_picture(url).await.ok()??;
            tokio::task::spawn_blocking(move || {
                let image =
                    image::load_from_memory_with_format(&body, image::ImageFormat::Jpeg).ok()?;
                (image.width() <= WIDE && image.height() <= HIGH).then(|| image.into_rgba8())
            })
            .await
            .ok()?
        }
    }

    /// The pictures of pages that were removed. One that is kept in another
    /// folder too stays.
    pub fn forget_pictures(
        &self,
        urls: Vec<String>,
    ) -> impl Future<Output = ()> + Send + 'static + use<> {
        let service = self.library().then(|| self.service.clone());
        let store = self.export_store.clone();
        let profile = self.issued.canvas.scope.profile;
        async move {
            let (Some(service), Some(store)) = (service, store.upgrade()) else {
                return;
            };
            let gone = tokio::task::spawn_blocking(move || {
                let kept = |url: &String| {
                    let find = BookmarkRequest::Find {
                        query: None,
                        url: Some(url.clone()),
                        title: None,
                    };
                    matches!(store.bookmarks(profile, find),
                        BookmarkReply::Entries(rows) if !rows.is_empty())
                };
                urls.into_iter().filter(|url| !kept(url)).collect()
            });
            if let Ok(gone) = gone.await {
                let _ = service.forget_pictures(gone).await;
            }
        }
    }

    /// What a finished download shows, once the file is seen to be there.
    pub fn face_of(&self, download: String) -> impl Future<Output = Face> + Send + 'static + use<> {
        let allowed = crate::door::window_scope(self.queue.id, self.issued.window, true);
        let files = self.downloaded.upgrade().filter(|_| allowed);
        async move {
            match files.map(|files| files.face(download)) {
                Some(face) => face.await,
                None => Face::Unknown,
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
