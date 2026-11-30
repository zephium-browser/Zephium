use super::wire::MapFailure;
use super::*;
use std::collections::VecDeque;
use zephium_ipc::map::{MapBlock, MapReading, MapRun};
use zephium_map_driver::media::{read_destination, read_raster, RobotsBook};

#[derive(Clone, Debug, Eq, PartialEq)]
struct Key {
    profile: ProfileId,
    map: MapId,
    search: SearchId,
    id: String,
}

struct ArticleTargets {
    links: Vec<tauri::Url>,
    images: Vec<tauri::Url>,
}

fn project(mut article: zephium_map::reading::Reading) -> (MapReading, ArticleTargets) {
    use zephium_map::reading::{Block, Run};
    fn runs(source: Vec<Run>) -> Vec<MapRun> {
        source
            .into_iter()
            .map(|r| MapRun {
                text: r.text,
                strong: r.strong,
                emphasis: r.emphasis,
                code: r.code,
                link: r.link,
            })
            .collect()
    }
    let (links, images) = article.take_targets();
    let blocks = article
        .blocks
        .into_iter()
        .map(|block| match block {
            Block::Heading { level, text } => MapBlock::Heading { level, text },
            Block::Paragraph(r) => MapBlock::Paragraph { runs: runs(r) },
            Block::List { ordered, items } => MapBlock::List {
                ordered,
                items: items.into_iter().map(runs).collect(),
            },
            Block::Quote(r) => MapBlock::Quote { runs: runs(r) },
            Block::Code { text, language } => MapBlock::Code { text, language },
            Block::Image {
                index,
                alt,
                caption,
                ratio_milli,
            } => MapBlock::Image {
                index,
                alt,
                caption,
                ratio_milli,
            },
            Block::Table { header, rows } => MapBlock::Table { header, rows },
            Block::Rule => MapBlock::Rule,
        })
        .collect();
    (
        MapReading {
            title: article.title,
            site: article.site,
            byline: article.byline,
            published: article.published.map(|d| d.as_str().to_owned()),
            minutes: article.minutes,
            lead_picture: article.lead_picture,
            blocks,
            truncated: article.truncated,
        },
        ArticleTargets { links, images },
    )
}

pub(super) struct Shelf {
    pages: Mutex<VecDeque<(Key, Arc<ArticleTargets>)>>,
    read: Arc<tokio::sync::Semaphore>,
    images: tokio::sync::Semaphore,
    glances: tokio::sync::Semaphore,
}

impl Default for Shelf {
    fn default() -> Self {
        Self {
            pages: Mutex::default(),
            read: Arc::new(tokio::sync::Semaphore::new(1)),
            images: tokio::sync::Semaphore::new(4),
            glances: tokio::sync::Semaphore::new(2),
        }
    }
}
impl Shelf {
    fn page(&self, key: &Key) -> Option<Arc<ArticleTargets>> {
        self.pages
            .lock()
            .ok()?
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, p)| p.clone())
    }
    fn keep(&self, key: Key, page: Arc<ArticleTargets>) {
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
async fn fetch_page(
    host: &Host,
    url: tauri::Url,
) -> Result<
    (
        Option<(MapReading, ArticleTargets)>,
        zephium_map::glance::Glance,
    ),
    MapFailure,
> {
    let reader = host.reader.as_ref().ok_or(MapFailure::Offline)?;
    let io = PublicIo::new(reader);
    read_destination(
        &io,
        &RobotsBook::default(),
        &url,
        zephium_map::DocLimits::ARTICLE,
        |doc| {
            let (article, glance) = zephium_map::reading::reading_with_glance(doc)
                .ok_or(zephium_map::session::Failure::Unreadable)?;
            Ok((article.map(project), glance))
        },
    )
    .await
    .map_err(Into::into)
}

fn remember(
    host: &Arc<Host>,
    key: &Key,
    glance: &zephium_map::glance::Glance,
) -> Option<wire::MapGlance> {
    if !glance.has_content() {
        return None;
    }
    let maps = host.maps();
    let live = maps
        .get(&key.map)
        .filter(|live| live.search == key.search && live.profile == key.profile)?;
    let wire = wire::MapGlance::from(glance);
    if !live.private {
        if let (Some(store), Ok(hash), Ok(bytes)) = (
            host.store.get(),
            u64::from_str_radix(&key.id, 16),
            serde_json::to_vec(&wire),
        ) {
            store.queue_map_glance(key.profile, hash.to_be_bytes(), bytes);
        }
    }
    drop(maps);
    media::requested_glance(host, key.map, &key.id, glance);
    Some(wire)
}

#[tauri::command]
#[specta::specta]
pub(crate) async fn home_map_glance(
    caller: WebviewWindow,
    app: tauri::AppHandle,
    search: String,
    id: String,
) -> Option<wire::MapGlance> {
    if !authorize(&caller, HOME_POLICY, "home_map_glance") {
        return None;
    }
    let (host, key, url) = scope(&app, &search, &id).await?;
    let _permit = host.reading.glances.try_acquire().ok()?;
    let private = {
        let maps = host.maps();
        let live = maps.get(&key.map)?;
        if let Some(MapChange::Glance { glance, .. }) = live.folded.glances.get(&id) {
            return Some(glance.clone());
        }
        live.private
    };
    let hash = u64::from_str_radix(&id, 16).ok()?;
    let store = (!private).then(|| host.store.get().cloned()).flatten();
    let profile = key.profile;
    let cached = tokio::task::spawn_blocking(move || {
        let row = store?.map_glance(profile, hash.to_be_bytes())?;
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .ok()?
            .as_secs() as i64;
        if row.at > now || row.stale(now) {
            return None;
        }
        let wire: wire::MapGlance = serde_json::from_slice(&row.glance).ok()?;
        wire.cached(row.at.try_into().ok()?)
            .map(|g| wire::MapGlance::from(&g))
    })
    .await
    .ok()?;
    let current = || async {
        scope(&app, &search, &id)
            .await
            .is_some_and(|(_, k, u)| k == key && u == url)
    };
    if !current().await {
        return None;
    }
    if cached.is_some() {
        return cached;
    }
    let io = PublicIo::new(host.reader.as_ref()?);
    let glance = read_destination(
        &io,
        &RobotsBook::default(),
        &url,
        zephium_map::DocLimits::GLANCE,
        |doc| {
            let glance = zephium_map::glance::glance(doc);
            glance
                .has_content()
                .then_some(glance)
                .ok_or(zephium_map::session::Failure::Unreadable)
        },
    )
    .await
    .ok()?;
    if !current().await {
        return None;
    }
    remember(&host, &key, &glance)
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
        let page = fetch_page(&host, url).await;
        if !scope(&app, &search, &id)
            .await
            .is_some_and(|(_, current, _)| current == key)
        {
            return;
        }
        let map = key.map.to_string();
        let (article, glance) = match page {
            Ok((article, glance)) => (
                article.ok_or(MapFailure::Unreadable),
                remember(&host, &key, &glance),
            ),
            Err(failure) => (Err(failure), None),
        };
        let (reading, failure) = match article {
            Ok((reading, targets)) => {
                let maps = host.maps();
                if !maps.contains_key(&key.map) {
                    return;
                }
                host.reading.keep(key, Arc::new(targets));
                (Some(reading), None)
            }
            Err(failure) => {
                host.reading
                    .pages
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .retain(|(k, _)| k != &key);
                (None, Some(failure))
            }
        };
        emit_to_privileged(
            &app,
            MAIN_LABEL,
            "zephium:home-map-reading",
            &HomeReadingV1 {
                map,
                search,
                id,
                reading,
                glance,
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
    if !authorize(&caller, HOME_POLICY, "home_map_reading_image")
        || usize::from(index) >= zephium_map::reading::MAX_IMAGES
    {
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
        zephium_map_driver::media::PICTURE_READ_TIMEOUT,
    )
    .await
    .ok()?;
    let _decode = host.decodes.acquire().await.ok()?;
    let jpeg = tokio::task::spawn_blocking(move || crate::raster::reading_picture(&bytes))
        .await
        .ok()??;
    let (_, current, _) = scope(app, search, id).await?;
    (current == key
        && host
            .reading
            .page(&key)
            .is_some_and(|held| Arc::ptr_eq(&held, &page)))
    .then_some(jpeg)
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
    if !authorize(&caller, HOME_POLICY, "home_map_reading_link")
        || usize::from(link) >= zephium_map::reading::MAX_LINKS
    {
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

    let command = HomeCommand::OpenPage {
        search: key.search,
        slot: 0,
        entry: format!("reading-{id}-{link}"),
        background,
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
    fn page() -> Arc<ArticleTargets> {
        Arc::new(ArticleTargets {
            links: vec![],
            images: vec![],
        })
    }
    #[test]
    fn article_projection_keeps_the_link_and_image_tables_native() {
        let url = tauri::Url::parse("https://journal.example.com/story").unwrap();
        let body = format!("<title>Wildlife</title><meta property='og:image' content='/cover.jpg'><main><p>{}<a href='/guide'>Read the guide</a></p></main>", "Foxes thrive in the Arctic. ".repeat(30));
        let doc = zephium_map::Doc::from_html(
            &url,
            body.as_bytes(),
            None,
            zephium_map::DocLimits::ARTICLE,
        )
        .unwrap();
        let (reading, page) = project(zephium_map::reading::reading(&doc).unwrap());
        let index = reading
            .blocks
            .iter()
            .find_map(|b| match b {
                MapBlock::Paragraph { runs } => runs.iter().find_map(|r| r.link),
                _ => None,
            })
            .unwrap();
        assert_eq!(page.links[usize::from(index)].path(), "/guide");
        assert_eq!(
            page.images[usize::from(reading.lead_picture.unwrap())].path(),
            "/cover.jpg"
        );
        let json = serde_json::to_string(&reading).unwrap();
        for private in ["://", "/cover.jpg", "/guide"] {
            assert!(!json.contains(private));
        }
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
