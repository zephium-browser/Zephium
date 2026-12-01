use std::collections::VecDeque;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};
use std::time::Duration;

use tokio::{
    sync::Semaphore,
    time::{timeout_at, Instant},
};
use zephium_core::{ids::ProfileId, work::WorkEnvironmentId};
use zephium_map::{
    doc::{Doc, DocLimits},
    session::{Expect, Failure, FetchResult},
};
use zephium_map_driver::{
    media, FetchRequest, Fetcher, PublicIo, Raster, RasterFetcher, RasterRequest, Reading,
};

use super::{Host, LinkPicture};

const ENTRIES: usize = 512;
const BYTES: usize = 1024 * 1024;
const REQUESTS: usize = 32;
const PAGE_BYTES: u32 = 256 * 1024;
const PAGE_TIMEOUT: Duration = Duration::from_secs(4);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(15);

type Scope = (ProfileId, WorkEnvironmentId);
type Picture = Option<Arc<[u8]>>;

#[derive(Debug)]
struct Retry;

struct Entry {
    scope: Scope,
    id: u64,
    url: tauri::Url,
    flight: Arc<tokio::sync::Mutex<()>>,
    result: Option<Picture>,
    title: Option<String>,
}

#[derive(Default)]
struct Cache {
    entries: VecDeque<Entry>,
    revision: u64,
}

impl Cache {
    fn name(&mut self, scope: Scope, url: tauri::Url) -> Option<u64> {
        if let Some(index) = self
            .entries
            .iter()
            .position(|entry| entry.scope == scope && entry.url == url)
        {
            let entry = self.entries.remove(index)?;
            let id = entry.id;
            self.entries.push_back(entry);
            return Some(id);
        }
        self.revision = self.revision.checked_add(1)?;
        if self.entries.len() == ENTRIES {
            self.entries.pop_front();
        }
        self.entries.push_back(Entry {
            scope,
            id: self.revision,
            url,
            flight: Arc::default(),
            result: None,
            title: None,
        });
        Some(self.revision)
    }

    fn entry(&self, scope: Scope, id: u64) -> Option<&Entry> {
        self.entries
            .iter()
            .find(|entry| entry.scope == scope && entry.id == id)
    }

    #[cfg(feature = "work-product")]
    fn description(&self, scope: Scope, id: u64) -> super::LinkDescription {
        self.entry(scope, id)
            .map_or_else(Default::default, |entry| super::LinkDescription {
                title: entry.title.clone(),
                has_picture: matches!(entry.result, Some(Some(_))),
            })
    }

    fn keep(&mut self, scope: Scope, id: u64, picture: Picture) {
        let Some(index) = self
            .entries
            .iter()
            .position(|entry| entry.scope == scope && entry.id == id)
        else {
            return;
        };
        let Some(mut entry) = self.entries.remove(index) else {
            return;
        };
        entry.result = Some(picture);
        self.entries.push_back(entry);
        let mut used = 0;
        for entry in self.entries.iter_mut().rev() {
            if let Some(Some(bytes)) = &entry.result {
                if used + bytes.len() > BYTES {
                    entry.result = None;
                } else {
                    used += bytes.len();
                }
            }
        }
    }
}

pub(super) struct LinkPictures {
    cache: Mutex<Cache>,
    requests: Semaphore,
}

impl Default for LinkPictures {
    fn default() -> Self {
        Self {
            cache: Mutex::default(),
            requests: Semaphore::new(REQUESTS),
        }
    }
}

impl LinkPictures {
    fn cache(&self) -> std::sync::MutexGuard<'_, Cache> {
        self.cache
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub(super) fn name(&self, scope: Scope, raw: &str) -> Option<String> {
        let id = self.ticket(scope, raw)?;
        Some(crate::media::link_picture_url(scope.0, scope.1, id))
    }

    fn ticket(&self, scope: Scope, raw: &str) -> Option<u64> {
        if raw.len() > zephium_map::key::MAX_URL_BYTES {
            return None;
        }
        let mut url = tauri::Url::parse(raw).ok()?;
        url.set_fragment(None);
        if !eligible(&url) {
            return None;
        }
        self.cache().name(scope, url)
    }

    pub(super) fn forget_profile(&self, profile: ProfileId) {
        self.cache()
            .entries
            .retain(|entry| entry.scope.0 != profile);
    }

    pub(super) async fn read(&self, host: &Host, scope: Scope, id: u64) -> LinkPicture {
        match self
            .resolve(scope, id, async |url, deadline| {
                load(host, url, deadline, |title| {
                    if let Some(entry) = self
                        .cache()
                        .entries
                        .iter_mut()
                        .find(|entry| entry.scope == scope && entry.id == id)
                    {
                        entry.title = Some(title);
                    }
                })
                .await
            })
            .await
        {
            Ok(Some(bytes)) => LinkPicture::Ready(bytes),
            Ok(None) => LinkPicture::Missing,
            Err(Retry) => LinkPicture::Retry,
        }
    }

    #[cfg(feature = "work-product")]
    pub(super) async fn describe(
        &self,
        host: &Host,
        scope: Scope,
        url: &str,
    ) -> super::LinkDescription {
        let Some(id) = self.ticket(scope, url) else {
            return Default::default();
        };
        let cached = self.cache().description(scope, id);
        if cached.title.is_some() || cached.has_picture {
            return cached;
        }
        self.read(host, scope, id).await;
        self.cache().description(scope, id)
    }

    async fn resolve(
        &self,
        scope: Scope,
        id: u64,
        load: impl AsyncFnOnce(tauri::Url, Instant) -> Result<Picture, Retry>,
    ) -> Result<Picture, Retry> {
        let deadline = Instant::now() + REQUEST_TIMEOUT;
        let flight = {
            let cache = self.cache();
            let Some(entry) = cache.entry(scope, id) else {
                return Ok(None);
            };
            if let Some(result) = &entry.result {
                return Ok(result.clone());
            }
            entry.flight.clone()
        };
        let _request = self.requests.try_acquire().map_err(|_| Retry)?;
        let _guard = timeout_at(deadline, flight.lock())
            .await
            .map_err(|_| Retry)?;
        let url = {
            let cache = self.cache();
            let Some(entry) = cache.entry(scope, id) else {
                return Ok(None);
            };
            if let Some(result) = &entry.result {
                return Ok(result.clone());
            }
            entry.url.clone()
        };
        let picture = load(url, deadline).await?;
        let mut cache = self.cache();
        if cache.entry(scope, id).is_none() {
            return Ok(None);
        }
        cache.keep(scope, id, picture.clone());
        Ok(picture)
    }
}

fn eligible(url: &tauri::Url) -> bool {
    // An unattended GET cannot determine whether an arbitrary query value is a credential.
    if url.query().is_some() || !media::admitted(url) {
        return false;
    }
    #[cfg(feature = "work-product")]
    if !zephium_agentic::ContextNavigationTarget::try_new(url.clone())
        .is_ok_and(|target| target.is_public_disclosure_safe())
    {
        return false;
    }
    true
}

async fn load(
    host: &Host,
    url: tauri::Url,
    deadline: Instant,
    title: impl FnOnce(String),
) -> Result<Picture, Retry> {
    let reader = host.reader.as_ref().ok_or(Retry)?;
    let permit = timeout_at(deadline, host.reads.clone().acquire_owned())
        .await
        .map_err(|_| Retry)?
        .map_err(|_| Retry)?;
    let io = PreviewIo {
        public: PublicIo::direct(reader, eligible),
        transient: Arc::default(),
    };
    let Some(bytes) = timeout_at(deadline, page_image(&io, &url, title))
        .await
        .map_err(|_| Retry)?
    else {
        return if io.transient.load(Ordering::Relaxed) {
            Err(Retry)
        } else {
            Ok(None)
        };
    };
    decode_until(deadline, permit, move || {
        crate::raster::picture(&bytes).map(Arc::from)
    })
    .await
}

async fn decode_until(
    deadline: Instant,
    permit: tokio::sync::OwnedSemaphorePermit,
    decode: impl FnOnce() -> Picture + Send + 'static,
) -> Result<Picture, Retry> {
    timeout_at(
        deadline,
        tokio::task::spawn_blocking(move || {
            let _permit = permit;
            decode()
        }),
    )
    .await
    .map_err(|_| Retry)?
    .map_err(|_| Retry)
}

struct PreviewIo {
    public: PublicIo,
    transient: Arc<AtomicBool>,
}

fn track<T>(transient: &AtomicBool, result: Result<T, Failure>) -> Result<T, Failure> {
    if matches!(
        result,
        Err(Failure::Timeout | Failure::Unavailable | Failure::Server)
    ) {
        transient.store(true, Ordering::Relaxed);
    }
    result
}

impl Fetcher for PreviewIo {
    fn fetch(&self, request: FetchRequest) -> Reading<Result<FetchResult, Failure>> {
        let read = self.public.fetch(request);
        let transient = self.transient.clone();
        Box::pin(async move { track(&transient, read.await) })
    }
}

impl RasterFetcher for PreviewIo {
    fn raster(&self, request: RasterRequest) -> Reading<Result<Raster, Failure>> {
        let read = self.public.raster(request);
        let transient = self.transient.clone();
        Box::pin(async move { track(&transient, read.await) })
    }
}

async fn page_image(
    io: &PreviewIo,
    url: &tauri::Url,
    title: impl FnOnce(String),
) -> Option<Vec<u8>> {
    let robots = media::RobotsBook::default();
    if !robots.allows(io, url).await {
        return None;
    }
    let page = io
        .fetch(FetchRequest {
            url: url.clone(),
            expect: Expect::Html,
            max_bytes: PAGE_BYTES,
            timeout: PAGE_TIMEOUT,
        })
        .await
        .ok()?;
    if page.final_url != *url && !robots.allows(io, &page.final_url).await {
        return None;
    }
    let doc = Doc::from_html(
        &page.final_url,
        &page.bytes,
        page.charset.as_deref(),
        DocLimits::SITE_PAGE,
    )
    .ok()?;
    let name = doc.head().title.trim();
    if !name.is_empty() {
        title(name[..name.floor_char_boundary(name.len().min(512))].to_owned());
    }
    let image = doc.head().image.clone()?;
    drop(doc);
    drop(page);
    if !eligible(&image) {
        return None;
    }
    media::read_raster(
        io,
        io,
        &robots,
        &image,
        media::MAX_PICTURE_BYTES,
        media::PICTURE_READ_TIMEOUT,
    )
    .await
    .ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(feature = "work-product")]
    #[test]
    fn picture_only_description_is_scoped_to_its_desk() {
        let mut cache = Cache::default();
        let scope = (ProfileId::generate(), WorkEnvironmentId::generate());
        let id = cache
            .name(scope, tauri::Url::parse("https://example.com").unwrap())
            .unwrap();
        cache.keep(scope, id, Some(vec![1].into()));
        let learned = cache.description(scope, id);
        assert!(learned.has_picture);
        assert!(learned.title.is_none());
        assert!(
            !cache
                .description((scope.0, WorkEnvironmentId::generate()), id)
                .has_picture
        );
    }

    #[test]
    fn tickets_are_scoped_and_preview_bytes_are_bounded() {
        let mut cache = Cache::default();
        let scope = (ProfileId::generate(), WorkEnvironmentId::generate());
        let other = (ProfileId::generate(), scope.1);
        let url = |index| tauri::Url::parse(&format!("https://example.com/{index}")).unwrap();
        let id = cache.name(scope, url(0)).unwrap();
        assert_eq!(cache.name(scope, url(0)), Some(id));
        assert!(cache.entry(other, id).is_none());
        for index in 0..ENTRIES {
            let id = cache.name(scope, url(index)).unwrap();
            cache.keep(
                scope,
                id,
                Some(vec![1; crate::raster::MAX_PICTURE_BYTES].into()),
            );
        }
        let bytes = cache
            .entries
            .iter()
            .filter_map(|entry| entry.result.as_ref()?.as_ref())
            .map(|picture| picture.len())
            .sum::<usize>();
        assert_eq!(bytes, 983_040);
        assert_eq!(cache.entries.len(), ENTRIES);
        assert!(cache.entry(scope, id).unwrap().result.is_none());
        cache.name(scope, url(ENTRIES)).unwrap();
        assert!(cache.entry(scope, id).is_none());
    }

    #[test]
    fn admission_reuses_fragmentless_public_urls_and_refuses_inward_targets() {
        let pictures = LinkPictures::default();
        let scope = (ProfileId::generate(), WorkEnvironmentId::generate());
        for url in [
            "http://example.com",
            "https://localhost/image",
            "https://127.0.0.1/",
            "https://user:pass@example.com/",
            "https://example.com/reset?next=opaque",
            "https://example.com/invite?invite=opaque",
            "https://example.com/image.png?sig=opaque",
        ] {
            assert!(pictures.name(scope, url).is_none());
        }
        let named = pictures.name(scope, "https://example.com/page#one");
        assert!(named.is_some());
        assert_eq!(pictures.name(scope, "https://example.com/page#two"), named);
        pictures.forget_profile(scope.0);
        assert!(pictures.cache().entries.is_empty());
    }

    #[tokio::test]
    async fn saturation_and_transient_failures_leave_the_ticket_available() {
        let pictures = LinkPictures::default();
        let scope = (ProfileId::generate(), WorkEnvironmentId::generate());
        let id = pictures
            .cache()
            .name(scope, "https://example.com/".parse().unwrap())
            .unwrap();
        let slots = pictures
            .requests
            .acquire_many(REQUESTS as u32)
            .await
            .unwrap();
        assert!(matches!(
            pictures
                .resolve(scope, id, async |_, _| panic!("no free slot"))
                .await,
            Err(Retry)
        ));
        drop(slots);
        assert!(matches!(
            pictures.resolve(scope, id, async |_, _| Err(Retry)).await,
            Err(Retry)
        ));
        assert!(pictures.cache().entry(scope, id).unwrap().result.is_none());
        assert_eq!(
            pictures
                .resolve(scope, id, async |_, _| Ok(Some(Arc::from([1]))))
                .await
                .unwrap(),
            Some(Arc::from([1]))
        );
        assert_eq!(
            pictures
                .resolve(scope, id, async |_, _| panic!("already cached"))
                .await
                .unwrap(),
            Some(Arc::from([1]))
        );
        let missing = pictures
            .cache()
            .name(scope, "https://example.com/no-image".parse().unwrap())
            .unwrap();
        assert!(pictures
            .resolve(scope, missing, async |_, _| Ok(None))
            .await
            .unwrap()
            .is_none());
        assert!(pictures
            .resolve(scope, missing, async |_, _| panic!("confirmed miss"))
            .await
            .unwrap()
            .is_none());
    }

    #[tokio::test]
    async fn decoder_deadline_does_not_release_the_workers_permit() {
        let reads = Arc::new(Semaphore::new(1));
        let permit = reads.clone().acquire_owned().await.unwrap();
        let (release, blocked) = std::sync::mpsc::channel();
        let result = decode_until(
            Instant::now() + Duration::from_millis(10),
            permit,
            move || {
                let _ = blocked.recv();
                None
            },
        )
        .await;
        assert!(matches!(result, Err(Retry)));
        let retained = reads.try_acquire().is_err();
        release.send(()).unwrap();
        assert!(retained);
        assert!(
            timeout_at(Instant::now() + Duration::from_secs(1), reads.acquire())
                .await
                .is_ok()
        );
    }
}
