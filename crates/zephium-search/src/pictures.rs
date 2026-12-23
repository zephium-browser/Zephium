use crate::{Error, Item, Keep, Picture, Result};
use zephium_canvas_model::Image;
use zephium_core::{home::picture_revision, product::Open};
use zephium_map_driver::{media, PublicIo};
use zephium_public_fetch::PublicReader;

/// One bounded read session per search, for its pictures. No account and no
/// cookies go with it.
pub struct Pictures {
    pub(crate) io: PublicIo,
    pub(crate) robots: media::RobotsBook,
    films: bool,
}

pub struct Fetched {
    url: url::Url,
    image: Image,
}

impl Fetched {
    pub fn image(&self) -> Image {
        self.image.clone()
    }

    pub fn keep(&self, item: &Item) -> Result<Open> {
        if item.keep != Keep::Always || item.picture.as_ref().is_none_or(|p| p.url != self.url) {
            return Err(Error::Refused);
        }
        Ok(Open::Picture {
            title: item.title.clone(),
            url: self.url.to_string(),
            bytes: self.image.bytes.clone(),
        })
    }
}

impl Pictures {
    pub fn new(reader: &PublicReader) -> Self {
        Self {
            io: PublicIo::new(reader).only(media::admitted),
            robots: Default::default(),
            films: false,
        }
    }

    /// Whether the site a film is at may be asked for its still.
    pub fn with_films(self, films: bool) -> Self {
        Self { films, ..self }
    }

    pub fn has_films(&self) -> bool {
        self.films
    }

    /// The picture the page at `url` names as its own.
    pub async fn of_page(&self, url: &url::Url) -> Result<Picture> {
        if crate::is_result_redirect(url) {
            return Err(Error::Refused);
        }
        let limits = crate::watching::LIMITS;
        media::read_destination(&self.io, &self.robots, url, limits, |doc| {
            Ok(zephium_map::glance::result(doc).picture)
        })
        .await
        .ok()
        .flatten()
        .map(|url| Picture {
            url,
            width: None,
            height: None,
            shape: None,
        })
        .ok_or(Error::Unavailable)
    }

    pub async fn fetch(&self, picture: &Picture) -> Result<Fetched> {
        if crate::is_result_redirect(&picture.url) {
            return Err(Error::Refused);
        }
        let read = media::read_raster(
            &self.io,
            &self.io,
            &self.robots,
            &picture.url,
            media::MAX_PICTURE_BYTES,
            media::PICTURE_READ_TIMEOUT,
        );
        Self::fetched(&picture.url, read.await).await
    }

    /// One picture of a page the person opened, as it would be loaded there.
    pub async fn of_visited(&self, url: &url::Url) -> Result<Fetched> {
        let read = media::read_visited(
            &self.io,
            url,
            media::MAX_PICTURE_BYTES,
            media::PICTURE_READ_TIMEOUT,
        );
        Self::fetched(url, read.await).await
    }

    async fn fetched(
        url: &url::Url,
        read: std::result::Result<Vec<u8>, media::MediaRefusal>,
    ) -> Result<Fetched> {
        let bytes = read.map_err(|e| match e {
            media::MediaRefusal::NotPublic | media::MediaRefusal::Robots => Error::Refused,
            media::MediaRefusal::Bound => Error::Limit,
            _ => Error::Unavailable,
        })?;
        let image = tokio::task::spawn_blocking(move || Image {
            key: picture_revision(&bytes),
            bytes: bytes.into(),
        })
        .await
        .map_err(|_| Error::Unavailable)?;
        Ok(Fetched {
            url: url.clone(),
            image,
        })
    }
}
