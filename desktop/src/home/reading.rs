use super::*;
use std::collections::VecDeque;
use zephium_ipc::map::{HomeReadAdmissionV1, MapFailure, MapReading};
use zephium_map_driver::{
    media::{read_raster, RobotsBook},
    FetchRequest, Fetcher,
};

#[derive(Clone, Debug, Eq, PartialEq)]
struct Key {
    profile: ProfileId,
    map: MapId,
    search: SearchId,
    id: String,
}

struct Page {
    reading: MapReading,
    links: Vec<tauri::Url>,
    images: Vec<tauri::Url>,
}

// A1's reading projection supplies the two native index tables at merge.
fn project(_doc: &zephium_map::Doc) -> Option<Page> {
    None
}

pub(super) struct Shelf {
    pages: Mutex<VecDeque<(Key, Arc<Page>)>>,
    read: Arc<tokio::sync::Semaphore>,
    images: tokio::sync::Semaphore,
}

impl Default for Shelf {
    fn default() -> Self {
        Self {
            pages: Mutex::default(),
            read: Arc::new(tokio::sync::Semaphore::new(1)),
            images: tokio::sync::Semaphore::new(4),
        }
    }
}
impl Shelf {
    fn page(&self, key: &Key) -> Option<Arc<Page>> {
        self.pages
            .lock()
            .ok()?
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, p)| p.clone())
    }
    fn keep(&self, key: Key, page: Arc<Page>) {
        let mut pages = self
            .pages
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        pages.retain(|(k, _)| k != &key);
        if pages.len() == 2 {
            pages.pop_front();
        }
        pages.push_back((key, page));
    }
    pub(super) fn forget(&self, map: MapId) {
        self.pages
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .retain(|(k, _)| k.map != map);
    }
    pub(super) fn forget_profile(&self, profile: ProfileId) {
        self.pages
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .retain(|(k, _)| k.profile != profile);
    }
}
async fn scope(
    app: &tauri::AppHandle,
    search: &str,
    id: &str,
) -> Option<(Arc<Host>, Key, tauri::Url)> {
    if shutdown_started(app) || !entry_id(id) {
        return None;
    }
    let search = search_id(search)?;
    let host = app.try_state::<HomeHost>()?.0.clone();
    let (tx, rx) = tokio::sync::oneshot::channel();
    if !(host.dispatch)(Command::Home(Box::new(HomeCommand::Records {
        done: Reply::new(move |r| {
            let _ = tx.send(r);
        }),
    }))) {
        return None;
    }
    let records = tokio::time::timeout(RECORDS_TIMEOUT, rx)
        .await
        .ok()?
        .ok()??;
    let item = records.searches.iter().find(|s| s.id == search)?;
    let map = item.map?;
    let key = Key {
        map,
        search,
        profile: records.profile,
        id: id.to_owned(),
    };
    let url = {
        let maps = host.maps();
        let live = maps.get(&map)?;
        if live.profile != key.profile || live.search != search {
            return None;
        }
        live.targets
            .get(0, &MapTarget::Destination { id: id.to_owned() })?
    };
    zephium_public_fetch::guard::public_target(&url).then_some((host, key, url))
}
async fn fetch_page(host: &Host, url: tauri::Url) -> Result<Page, MapFailure> {
    let reader = host.reader.as_ref().ok_or(MapFailure::Offline)?;
    let io = PublicIo::new(reader);
    let robots = RobotsBook::default();
    if !robots.allows(&io, &url).await {
        return Err(MapFailure::Blocked);
    }
    let limits = zephium_map::DocLimits::ARTICLE;
    let body = io
        .fetch(FetchRequest {
            url,
            expect: zephium_map::session::Expect::Html,
            max_bytes: limits.input_bytes,
            timeout: Duration::from_secs(8),
        })
        .await
        .map_err(|e| match e {
            zephium_map::session::Failure::Timeout => MapFailure::Timeout,
            zephium_map::session::Failure::Missing => MapFailure::Missing,
            zephium_map::session::Failure::Challenge => MapFailure::Challenge,
            zephium_map::session::Failure::Consent => MapFailure::Consent,
            _ => MapFailure::Unavailable,
        })?;
    if !robots.allows(&io, &body.final_url).await {
        return Err(MapFailure::Blocked);
    }
    tokio::task::spawn_blocking(move || {
        let doc = zephium_map::Doc::from_html(
            &body.final_url,
            &body.bytes,
            body.charset.as_deref(),
            limits,
        )
        .ok()?;
        let mut page = project(&doc)?;
        page.reading.truncated |= body.truncated;
        Some(page)
    })
    .await
    .ok()
    .flatten()
    .ok_or(MapFailure::Unreadable)
}

#[tauri::command]
#[specta::specta]
pub(crate) async fn home_map_read(
    caller: WebviewWindow,
    app: tauri::AppHandle,
    search: String,
    id: String,
) -> HomeReadAdmissionV1 {
    let refused = |failure| HomeReadAdmissionV1 {
        accepted: false,
        refusal: Some(failure),
    };
    if !authorize(&caller, HOME_POLICY, "home_map_read") {
        return refused(MapFailure::Unavailable);
    }
    let Some((host, key, url)) = scope(&app, &search, &id).await else {
        return refused(MapFailure::Missing);
    };
    let Some(permit) = host.reading.read.clone().try_acquire_owned().ok() else {
        return refused(MapFailure::Limit);
    };
    tauri::async_runtime::spawn(async move {
        let _permit = permit;
        let page = match host.reading.page(&key) {
            Some(page) => Ok(page),
            None => fetch_page(&host, url).await.map(Arc::new),
        };
        if !scope(&app, &search, &id)
            .await
            .is_some_and(|(_, current, _)| current == key)
        {
            return;
        }
        let (reading, failure) = match page {
            Ok(page) => {
                let maps = host.maps();
                if !maps.contains_key(&key.map) {
                    return;
                }
                host.reading.keep(key, page.clone());
                (Some(page.reading.clone()), None)
            }
            Err(e) => (None, Some(e)),
        };
        emit_to_privileged(
            &app,
            MAIN_LABEL,
            "zephium:home-map-reading",
            &HomeReadingV1 {
                search,
                id,
                reading,
                failure,
            },
        );
    });
    HomeReadAdmissionV1 {
        accepted: true,
        refusal: None,
    }
}

#[tauri::command]
#[specta::specta]
pub(crate) async fn home_map_reading_image(
    caller: WebviewWindow,
    app: tauri::AppHandle,
    search: String,
    id: String,
    index: u16,
) -> Option<String> {
    if !authorize(&caller, HOME_POLICY, "home_map_reading_image") || index >= 12 {
        return None;
    }
    let (host, key, _) = scope(&app, &search, &id).await?;
    host.reading.page(&key)?.images.get(usize::from(index))?;
    Some(crate::tab_previews::reading_url(&search, &id, index))
}

pub(crate) async fn image(
    app: &tauri::AppHandle,
    search: &str,
    id: &str,
    index: u16,
) -> Option<Vec<u8>> {
    let (host, key, _) = scope(app, search, id).await?;
    let page = host.reading.page(&key)?;
    let url = page.images.get(usize::from(index))?;
    let _permit = host.reading.images.try_acquire().ok()?;
    let io = PublicIo::new(host.reader.as_ref()?);
    let bytes = read_raster(
        &io,
        &io,
        &RobotsBook::default(),
        url,
        zephium_map_driver::media::MAX_PICTURE_BYTES,
        Duration::from_secs(8),
    )
    .await
    .ok()?;
    let _decode = host.decodes.acquire().await.ok()?;
    let jpeg = tokio::task::spawn_blocking(move || crate::raster::reading_picture(&bytes))
        .await
        .ok()??;
    let (_, current, _) = scope(app, search, id).await?;
    (current == key).then_some(jpeg)
}

#[tauri::command]
#[specta::specta]
pub(crate) async fn home_map_reading_link(
    caller: WebviewWindow,
    app: tauri::AppHandle,
    search: String,
    id: String,
    link: u16,
    background: bool,
) -> zephium_ipc::OperationAdmission {
    if !authorize(&caller, HOME_POLICY, "home_map_reading_link") || link >= 400 {
        return rejected_operation();
    }
    let Some((host, key, _)) = scope(&app, &search, &id).await else {
        return rejected_operation();
    };
    let Some(url) = host
        .reading
        .page(&key)
        .and_then(|p| p.links.get(usize::from(link)).cloned())
        .filter(zephium_public_fetch::guard::public_target)
    else {
        return rejected_operation();
    };
    let mode = if background { "bg" } else { "fg" };
    let command = HomeCommand::OpenPage {
        search: key.search,
        slot: 0,
        entry: format!("reading-{mode}-{id}-{link}"),
        url: Some(url),
    };
    dispatch_operation(
        &app,
        &app.state::<Handle>(),
        Command::Home(Box::new(command)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    fn key(id: u64) -> Key {
        Key {
            map: MapId(id),
            search: SearchId(id),
            profile: ProfileId::from(1),
            id: format!("{id:016x}"),
        }
    }
    fn page() -> Arc<Page> {
        Arc::new(Page {
            links: vec![],
            images: vec![],
            reading: MapReading {
                title: "Example".into(),
                site: "Example".into(),
                byline: None,
                published: None,
                minutes: 1,
                lead_picture: None,
                blocks: vec![],
                truncated: false,
            },
        })
    }
    #[test]
    fn quick_look_bounds_concurrent_reads_and_releases_retired_maps() {
        let shelf = Shelf::default();
        let _active = shelf.read.try_acquire().unwrap();
        assert!(shelf.read.try_acquire().is_err());
        let _images = shelf.images.try_acquire_many(4).unwrap();
        assert!(shelf.images.try_acquire().is_err());
        let first = page();
        let weak = Arc::downgrade(&first);
        shelf.keep(key(1), first);
        shelf.keep(key(2), page());
        shelf.keep(key(3), page());
        assert!(weak.upgrade().is_none());
        assert!(shelf.page(&key(1)).is_none());
        shelf.forget(MapId(2));
        assert!(shelf.page(&key(2)).is_none());
        shelf.forget_profile(1.into());
        assert!(shelf.page(&key(3)).is_none());
    }
}
