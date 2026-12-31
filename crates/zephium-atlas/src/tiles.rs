//! Where tiles come from: the folder, and else OpenFreeMap over https, with no
//! cookies, no referrer and bounded answers.

use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        Mutex, PoisonError,
    },
    time::{Duration, Instant, SystemTime},
};

use futures_util::future::join_all;
use reqwest::{header, redirect, Client};
use tokio::sync::{OnceCell, Semaphore};
use url::Url;
use zephium_public_fetch::RouteSource;

use crate::frame::At;

const USER_AGENT: &str = "Zephium/2.0 (https://zephium.app)";
const HOST: &str = "https://tiles.openfreemap.org/";
/// What tells the address of the current tiles.
const SOURCE: &str = "https://tiles.openfreemap.org/planet";
const SOURCE_KEPT: Duration = Duration::from_secs(60 * 60);
const MAX_PACKED: usize = 2 * 1024 * 1024;
const MAX_PLAIN: u64 = 8 * 1024 * 1024;
const AT_ONCE: usize = 4;

const ENDING: &str = "tile";
const KEPT: Duration = Duration::from_secs(30 * 24 * 60 * 60);
const MAX_KEPT_BYTES: u64 = 60 * 1000 * 1000;

/// A tile's own bytes.
pub(crate) struct Fetched {
    pub at: At,
    pub bytes: Vec<u8>,
}

pub(crate) enum Net {
    Live {
        routes: RouteSource,
        client: OnceCell<Client>,
    },
    #[cfg(test)]
    Recorded(crate::tests::Recorded),
}

impl Net {
    pub fn live(routes: RouteSource) -> Self {
        Self::Live {
            routes,
            client: OnceCell::new(),
        }
    }

    /// The body of a 200, empty for a 204; None for everything else.
    pub async fn get(&self, url: &str) -> Option<Vec<u8>> {
        match self {
            Self::Live { routes, client } => {
                let client = client
                    .get_or_try_init(|| async {
                        let builder = Client::builder()
                            .https_only(true)
                            .referer(false)
                            .redirect(redirect::Policy::none())
                            .user_agent(USER_AGENT)
                            .connect_timeout(Duration::from_secs(4))
                            .timeout(Duration::from_secs(5));
                        routes.client(builder).await.map_err(|_| ())
                    })
                    .await
                    .ok()?;
                fetch(client, Url::parse(url).ok()?).await
            }
            #[cfg(test)]
            Self::Recorded(recorded) => recorded.get(url),
        }
    }
}

async fn fetch(client: &Client, url: Url) -> Option<Vec<u8>> {
    let mut response = client
        .get(url)
        .header(header::ACCEPT_ENCODING, "gzip")
        .send()
        .await
        .ok()?;
    match response.status().as_u16() {
        204 => return Some(Vec::new()),
        200 => {}
        _ => return None,
    }
    let kind = response
        .headers()
        .get(header::CONTENT_TYPE)?
        .to_str()
        .ok()?;
    let kind = kind.split(';').next()?.trim();
    if !matches!(
        kind,
        "application/json" | "application/vnd.mapbox-vector-tile" | "application/x-protobuf"
    ) {
        return None;
    }
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.ok()? {
        if body.len() + chunk.len() > MAX_PACKED {
            return None;
        }
        body.extend_from_slice(&chunk);
    }
    Some(body)
}

/// The tile's own bytes, out of gzip where it is in it.
pub(crate) fn unpack(bytes: &[u8]) -> Option<Vec<u8>> {
    if !bytes.starts_with(&[0x1f, 0x8b]) {
        return Some(bytes.to_vec());
    }
    let mut plain = Vec::new();
    flate2::read::GzDecoder::new(bytes)
        .take(MAX_PLAIN + 1)
        .read_to_end(&mut plain)
        .ok()?;
    (plain.len() as u64 <= MAX_PLAIN).then_some(plain)
}

pub(crate) struct Tiles {
    pub(crate) net: Net,
    folder: Option<PathBuf>,
    /// The address tiles are asked at, and when it was told.
    source: Mutex<Option<(String, Instant)>>,
    asking: Semaphore,
}

impl Tiles {
    pub fn new(net: Net, folder: Option<PathBuf>) -> Self {
        Self {
            net,
            folder,
            source: Mutex::default(),
            asking: Semaphore::new(AT_ONCE),
        }
    }

    /// All of these, or None if one cannot be had. What could be had is kept.
    pub async fn all(&self, wanted: &[At]) -> Option<Vec<Fetched>> {
        let mut had = Vec::with_capacity(wanted.len());
        let mut missing = Vec::new();
        for &at in wanted {
            match self.kept(at) {
                Some(bytes) => had.push(Fetched { at, bytes }),
                None => missing.push(at),
            }
        }
        if missing.is_empty() {
            return Some(had);
        }
        let source = self.source().await?;
        let fetched = join_all(missing.iter().map(|&at| {
            let source = &source;
            async move {
                let _turn = self.asking.acquire().await.ok()?;
                let url = source
                    .replace("{z}", &at.z.to_string())
                    .replace("{x}", &at.x().to_string())
                    .replace("{y}", &at.y.to_string());
                let sent = self.net.get(&url).await?;
                let bytes = unpack(&sent)?;
                // Only what reads is kept, as it came.
                crate::mvt::read(&bytes, "en")?;
                self.keep(at, &sent);
                Some(Fetched { at, bytes })
            }
        }))
        .await;
        self.prune();
        for tile in fetched {
            match tile {
                Some(tile) => had.push(tile),
                None => {
                    // The address may have moved on to newer tiles.
                    *self.source.lock().unwrap_or_else(PoisonError::into_inner) = None;
                    return None;
                }
            }
        }
        Some(had)
    }

    async fn source(&self) -> Option<String> {
        let kept = self
            .source
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        if let Some((source, told)) = kept
            && told.elapsed() < SOURCE_KEPT
        {
            return Some(source);
        }
        #[derive(serde::Deserialize)]
        struct Told {
            tiles: Vec<String>,
        }
        let body = unpack(&self.net.get(SOURCE).await?)?;
        let told: Told = serde_json::from_slice(&body).ok()?;
        let source = told.tiles.into_iter().next()?;
        // Only the same host is ever asked, whatever the answer says.
        let ours = source.starts_with(HOST)
            && ["{z}", "{x}", "{y}"]
                .iter()
                .all(|part| source.contains(part));
        if !ours {
            return None;
        }
        *self.source.lock().unwrap_or_else(PoisonError::into_inner) =
            Some((source.clone(), Instant::now()));
        Some(source)
    }

    fn path(&self, at: At) -> Option<PathBuf> {
        let name = format!("{}-{}-{}.{ENDING}", at.z, at.x(), at.y);
        Some(self.folder.as_ref()?.join(name))
    }

    fn kept(&self, at: At) -> Option<Vec<u8>> {
        let path = self.path(at)?;
        let file = fs::File::open(&path).ok()?;
        let data = file.metadata().ok()?;
        if age(data.modified().ok()?) >= KEPT || data.len() > MAX_PACKED as u64 {
            return None;
        }
        let mut kept = Vec::new();
        file.take(MAX_PACKED as u64).read_to_end(&mut kept).ok()?;
        // A damaged tile fails to unpack and is asked for again.
        unpack(&kept)
    }

    /// A tile that cannot be written is only asked for again.
    fn keep(&self, at: At, bytes: &[u8]) {
        let Some(path) = self.path(at) else {
            return;
        };
        static WRITTEN: AtomicU64 = AtomicU64::new(0);
        let number = WRITTEN.fetch_add(1, Ordering::Relaxed);
        let part = path.with_extension(format!("part{number}"));
        let written = self
            .folder
            .as_ref()
            .is_some_and(|folder| fs::create_dir_all(folder).is_ok())
            && write(&part, bytes)
            && fs::rename(&part, &path).is_ok();
        if !written {
            let _ = fs::remove_file(&part);
        }
    }

    /// Drops what is too old, then the oldest until the folder is small enough.
    pub(crate) fn prune(&self) {
        let Some(folder) = &self.folder else {
            return;
        };
        let Ok(entries) = fs::read_dir(folder) else {
            return;
        };
        let mut files = Vec::new();
        let mut total = 0;
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().is_none_or(|ending| ending != ENDING) {
                continue;
            }
            let Ok(data) = entry.metadata() else {
                continue;
            };
            let told = data.modified().unwrap_or(SystemTime::UNIX_EPOCH);
            if age(told) >= KEPT {
                let _ = fs::remove_file(path);
                continue;
            }
            total += data.len();
            files.push((told, data.len(), path));
        }
        files.sort();
        for (_, size, path) in files {
            if total <= MAX_KEPT_BYTES {
                break;
            }
            if fs::remove_file(path).is_ok() {
                total -= size;
            }
        }
    }
}

fn write(path: &Path, bytes: &[u8]) -> bool {
    fs::File::create(path)
        .and_then(|mut file| file.write_all(bytes))
        .is_ok()
}

fn age(told: SystemTime) -> Duration {
    SystemTime::now().duration_since(told).unwrap_or_default()
}
