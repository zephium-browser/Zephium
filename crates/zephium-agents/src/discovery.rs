use crate::{
    bounds::*,
    locate::{self, Located},
    protocol::*,
    runtime::Runtime,
    *,
};
use serde_json::{json, Value as V};
use std::{
    collections::HashSet,
    fs::{self, File},
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    sync::Mutex,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tokio::sync::{mpsc, oneshot};

#[derive(Default)]
pub(crate) struct Discovery {
    closed: std::sync::atomic::AtomicBool,
    worker: Mutex<Option<Worker>>,
    claude: tokio::sync::Mutex<Option<Index>>,
}
struct Worker {
    tx: mpsc::Sender<Query>,
    task: tokio::task::JoinHandle<()>,
}
enum Query {
    List(Located, DiscoverQuery, oneshot::Sender<DiscoverPage>),
    Preview(Located, NativeId, oneshot::Sender<Preview>),
}
struct Server {
    _slot: tokio::sync::SemaphorePermit<'static>,
    provider: Provider,
    link: Link,
    caps: V,
}
impl Server {
    async fn open(loc: &Located) -> Result<Self, Failure> {
        static SLOT: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);
        let slot = SLOT.try_acquire().map_err(|_| Failure::Overloaded)?;
        let spec = StartSpec {
            id: SessionId(ulid::Ulid::new()),
            provider: loc.provider.clone(),
            folder: locate::home().ok_or(Failure::FolderMissing)?,
            launch: Launch::New { prompt: None },
            model: None,
            effort: None,
            mode: ModeId("ask".into()),
            mcp: None,
            own_setup: false,
            #[cfg(target_os = "macos")]
            group_record: None,
            place: Default::default(),
            copy_of: None,
            attachments_dir: PathBuf::new(),
        };
        let mut link = Link::open(
            loc,
            &spec,
            (
                if loc.provider == Provider::Codex {
                    codex::args(&spec)?
                } else {
                    vec![]
                },
                vec![],
            ),
            None,
        )
        .await?;
        let caps = if loc.provider == Provider::Codex {
            codex::initialize(&mut link, &mut vec![]).await?;
            V::Null
        } else {
            acp::initialize(&mut link, &mut vec![]).await?
        };
        Ok(Self {
            provider: loc.provider.clone(),
            _slot: slot,
            link,
            caps,
        })
    }
    async fn list(&mut self, q: DiscoverQuery) -> Result<DiscoverPage, Failure> {
        let codex = q.provider == Provider::Codex;
        let mut p = json!({});
        if let Some(cursor) = q.cursor {
            if cursor.len() > 4096 {
                return Err(Failure::Protocol);
            }
            p["cursor"] = json!(cursor)
        }
        if let Some(folder) = q.folder {
            p["cwd"] = json!(folder)
        }
        let method = if codex {
            p["limit"] = json!(PAGE);
            p["sortKey"] = json!("updated_at");
            "thread/list"
        } else if self.caps["sessionCapabilities"]["list"].is_object() {
            "session/list"
        } else {
            return Ok(DiscoverPage::default());
        };
        let v = self.link.call(method, p, &mut vec![]).await?;
        let rows = arr(&v[if codex { "data" } else { "sessions" }])
            .take(PAGE)
            .filter_map(|r| listed(&q.provider, r))
            .collect();
        Ok(DiscoverPage {
            rows,
            truncated: false,
            cursor: v["nextCursor"].as_str().map(|s| cap(s, 4096)),
        })
    }
    async fn preview(&mut self, n: &NativeId) -> Result<Preview, Failure> {
        if self.provider != Provider::Codex {
            return Ok(vec![]);
        }
        codex::history(&mut self.link, n, &mut vec![], PREVIEW, false).await
    }
}
/// One session as the program lists it. It is called by its own name, or by
/// what was first said in it, which is often many lines.
fn listed(provider: &Provider, r: &V) -> Option<FoundSession> {
    let codex = *provider == Provider::Codex;
    let folder = PathBuf::from(r["cwd"].as_str()?);
    let (stamp, updated) = if let Some(secs) = r["updatedAt"].as_i64() {
        (secs, stamp(secs))
    } else {
        let str = r["updatedAt"].as_str().unwrap_or_default();
        (
            str.parse::<jiff::Timestamp>()
                .map(|t| t.as_second())
                .unwrap_or(0),
            cap(str, 80),
        )
    };
    let title = ["name", "title", "preview"]
        .iter()
        .filter_map(|key| r[key].as_str())
        .map(|said| line(said, 512))
        .find(|said| !said.is_empty());
    Some(FoundSession {
        provider: provider.clone(),
        native: NativeId(ident(&r[if codex { "id" } else { "sessionId" }]).ok()?),
        title: title.unwrap_or_else(|| "Untitled".into()),
        folder_exists: folder_exists(&folder),
        folder,
        branch: r["gitInfo"]["branch"].as_str().map(|s| cap(s, 256)),
        updated_at: updated,
        running_elsewhere: recent(stamp),
    })
}
async fn serve(mut rx: mpsc::Receiver<Query>) {
    let mut server: Option<Server> = None;
    while let Ok(Some(query)) = tokio::time::timeout(Duration::from_secs(60), rx.recv()).await {
        let result = tokio::time::timeout(Duration::from_secs(60), async {
            let loc = match &query {
                Query::List(l, ..) | Query::Preview(l, ..) => l,
            };
            let registered = matches!(&loc.provider, Provider::Acp { preset_or_custom }
                if ulid::Ulid::from_string(preset_or_custom).is_ok());
            if registered || server.as_ref().is_none_or(|s| s.provider != loc.provider) {
                drop(server.take());
                server = Some(Server::open(loc).await?)
            }
            let s = server.as_mut().expect("initialized");
            match query {
                Query::List(_, q, r) => {
                    let _ = r.send(s.list(q).await?);
                }
                Query::Preview(_, n, r) => {
                    let _ = r.send(s.preview(&n).await?);
                }
            }
            Ok::<_, Failure>(())
        })
        .await;
        if !matches!(result, Ok(Ok(()))) {
            server = None
        }
    }
}
impl Discovery {
    async fn query(&self, q: Query) {
        let tx = {
            let mut worker = self.worker.lock().expect("discovery");
            if self.closed.load(std::sync::atomic::Ordering::Acquire) {
                return;
            }
            if worker.as_ref().is_none_or(|w| w.tx.is_closed()) {
                let (tx, rx) = mpsc::channel(4);
                *worker = Some(Worker {
                    tx,
                    task: tokio::spawn(serve(rx)),
                })
            }
            worker.as_ref().expect("worker").tx.clone()
        };
        let _ = tx.send(q).await;
    }
    pub async fn close(&self) {
        self.closed
            .store(true, std::sync::atomic::Ordering::Release);
        let worker = self.worker.lock().expect("discovery").take();
        if let Some(w) = worker {
            w.task.abort();
            let _ = w.task.await;
        }
        if let Ok(mut index) = self.claude.try_lock() {
            index.take();
        }
    }
    pub async fn list(
        &self,
        rt: &Runtime,
        q: DiscoverQuery,
        custom: Option<Located>,
    ) -> DiscoverPage {
        if self.closed.load(std::sync::atomic::Ordering::Acquire) {
            return DiscoverPage::default();
        }
        if q.provider == Provider::Claude && !configured_root_allowed() {
            return DiscoverPage::default();
        }
        let loc = match custom {
            Some(loc) if loc.provider == q.provider => Some(loc),
            Some(_) => return DiscoverPage::default(),
            None => rt.located(&q.provider, false).await,
        };
        if q.provider != Provider::Claude {
            let Some(loc) = loc else {
                return DiscoverPage::default();
            };
            if loc.below_floor {
                return DiscoverPage::default();
            }
            let (tx, rx) = oneshot::channel();
            self.query(Query::List(loc, q, tx)).await;
            return rx.await.unwrap_or_default();
        }
        let mut index = self.claude.lock().await;
        if q.cursor.is_none() || index.is_none() {
            let Some(root) = config_root(loc.as_ref()).filter(|r| folder_exists(r)) else {
                *index = None;
                return DiscoverPage::default();
            };
            let active = if let Some(loc) = &loc {
                locate::probe(loc, &["agents", "--json"])
                    .await
                    .and_then(|(_, o, _)| serde_json::from_slice::<V>(&o).ok())
                    .map(|v| {
                        arr(&v)
                            .filter_map(|e| {
                                e["sessionId"]
                                    .as_str()
                                    .or_else(|| e["session_id"].as_str())
                                    .or_else(|| e["id"].as_str())
                                    .map(str::to_owned)
                            })
                            .collect()
                    })
                    .unwrap_or_default()
            } else {
                HashSet::new()
            };
            *index = tokio::task::spawn_blocking(move || Index::scan(&root, active))
                .await
                .ok()
        }
        let Some(index) = index.as_ref() else {
            return DiscoverPage::default();
        };
        let start = match q.cursor {
            Some(c) => match c.parse::<usize>() {
                Ok(n) => n,
                Err(_) => return DiscoverPage::default(),
            },
            None => 0,
        };
        let (files, more) = index.page(q.folder.as_deref(), start);
        let rows = tokio::task::spawn_blocking(move || {
            files
                .into_iter()
                .map(|(f, active)| f.summary(active))
                .filter(|row| {
                    q.folder
                        .as_ref()
                        .is_none_or(|folder| same_folder(folder, &row.folder))
                })
                .collect()
        })
        .await
        .unwrap_or_default();
        DiscoverPage {
            rows,
            truncated: index.truncated,
            cursor: more.then(|| (start + PAGE).to_string()),
        }
    }
    pub async fn preview(&self, rt: &Runtime, p: Provider, n: &NativeId) -> Preview {
        if self.closed.load(std::sync::atomic::Ordering::Acquire)
            || n.0.is_empty()
            || n.0.len() > 512
        {
            return vec![];
        }
        if p == Provider::Claude {
            if !configured_root_allowed() {
                return vec![];
            }
            let cached = {
                self.claude
                    .lock()
                    .await
                    .as_ref()
                    .and_then(|i| i.files.iter().find(|f| f.id == *n).cloned())
            };
            let loc = if cached.is_none() {
                rt.located(&p, false).await
            } else {
                None
            };
            let root = config_root(loc.as_ref());
            let n = n.clone();
            return tokio::task::spawn_blocking(move || {
                cached
                    .or_else(|| {
                        Index::scan(&root?, HashSet::new())
                            .files
                            .into_iter()
                            .find(|f| f.id == n)
                    })
                    .map(|f| f.preview())
                    .unwrap_or_default()
            })
            .await
            .unwrap_or_default();
        }
        if p != Provider::Codex {
            return vec![];
        }
        let Some(loc) = rt.located(&p, false).await else {
            return vec![];
        };
        let (tx, rx) = oneshot::channel();
        self.query(Query::Preview(loc, n.clone(), tx)).await;
        rx.await.unwrap_or_default()
    }
}
fn configured_root_allowed() -> bool {
    #[cfg(windows)]
    {
        std::env::var_os("CLAUDE_CONFIG_DIR").is_none_or(|dir| folder_exists(Path::new(&dir)))
    }
    #[cfg(not(windows))]
    {
        true
    }
}
fn config_root(loc: Option<&Located>) -> Option<PathBuf> {
    loc.and_then(|l| l.config_dir.clone())
        .or_else(|| {
            std::env::var_os("CLAUDE_CONFIG_DIR")
                .map(PathBuf::from)
                .filter(|p| p.is_absolute())
        })
        .or_else(|| locate::home().map(|p| p.join(".claude")))
}
fn stamp(secs: i64) -> String {
    jiff::Timestamp::from_second(secs)
        .map(|t| t.display_with_offset(jiff::tz::Offset::UTC).to_string())
        .unwrap_or_default()
}
fn epoch(t: SystemTime) -> i64 {
    t.duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}
fn recent(secs: i64) -> bool {
    epoch(SystemTime::now()).saturating_sub(secs) < 120
}
#[cfg(windows)]
fn pin_directory(path: &Path) -> Option<Vec<File>> {
    use windows::{core::PCWSTR, Win32::Storage::FileSystem::QueryDosDeviceW};
    pin_local_directory(path, |drive| {
        let name = [u16::from(drive), u16::from(b':'), 0];
        let mut target = [0u16; 512];
        let n = unsafe { QueryDosDeviceW(PCWSTR(name.as_ptr()), Some(&mut target)) } as usize;
        let Some(end) = target[..n].iter().position(|&u| u == 0) else {
            return false;
        };
        String::from_utf16(&target[..end]).is_ok_and(|device| local_volume(&device))
    })
}
#[cfg(windows)]
fn local_volume(device: &str) -> bool {
    // Query the DOS mapping before any filesystem call, including opening a mapped drive root.
    [
        r"\Device\HarddiskVolume",
        r"\Device\CdRom",
        r"\Device\Floppy",
        r"\Device\Ramdisk",
    ]
    .iter()
    .any(|prefix| {
        device
            .get(..prefix.len())
            .is_some_and(|head| head.eq_ignore_ascii_case(prefix))
            && device
                .get(prefix.len()..)
                .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
    })
}
#[cfg(windows)]
fn disk_component(name: &std::ffi::OsStr) -> bool {
    let Some(name) = name.to_str() else {
        return false;
    };
    let stem = name
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end_matches(' ');
    !name.ends_with(['.', ' '])
        && !name.contains([':', '/', '\\'])
        && !["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$"]
            .iter()
            .any(|s| stem.eq_ignore_ascii_case(s))
        && !stem.get(..3).is_some_and(|prefix| {
            (prefix.eq_ignore_ascii_case("COM") || prefix.eq_ignore_ascii_case("LPT"))
                && matches!(
                    &stem[3..],
                    "0" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
                )
        })
}
#[cfg(windows)]
fn pin_local_directory(path: &Path, local: impl FnOnce(u8) -> bool) -> Option<Vec<File>> {
    use std::{
        os::windows::fs::{MetadataExt, OpenOptionsExt},
        path::{Component, Prefix},
    };
    use windows::Win32::Storage::FileSystem::{
        FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
        FILE_LIST_DIRECTORY, FILE_READ_ATTRIBUTES, FILE_SHARE_READ,
    };
    let mut parts = path.components();
    let Some(Component::Prefix(prefix)) = parts.next() else {
        return None;
    };
    let Prefix::Disk(drive) = prefix.kind() else {
        return None;
    };
    if parts.next() != Some(Component::RootDir)
        || !parts
            .clone()
            .enumerate()
            .all(|(i, part)| i < 255 && matches!(part, Component::Normal(n) if disk_component(n)))
        || !local(drive)
    {
        return None;
    }
    let mut current = PathBuf::from(format!(r"\\?\{}:\", char::from(drive)));
    let mut guards = Vec::new();
    loop {
        // Hold each ancestor against replacement and reparse-point changes during the lookup.
        let handle = File::options()
            .access_mode((FILE_READ_ATTRIBUTES | FILE_LIST_DIRECTORY).0)
            .share_mode(FILE_SHARE_READ.0)
            .custom_flags((FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT).0)
            .open(&current)
            .ok()?;
        let meta = handle.metadata().ok()?;
        if !meta.is_dir() || meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 {
            return None;
        }
        guards.push(handle);
        let Some(part) = parts.next() else {
            return Some(guards);
        };
        let Component::Normal(name) = part else {
            return None;
        };
        current.push(name);
    }
}
fn folder_exists(path: &Path) -> bool {
    #[cfg(windows)]
    {
        pin_directory(path).is_some()
    }
    #[cfg(not(windows))]
    {
        path.is_absolute() && path.is_dir()
    }
}
fn same_folder(a: &Path, b: &Path) -> bool {
    if a == b {
        return true;
    }
    #[cfg(windows)]
    let (Some(_a), Some(_b)) = (pin_directory(a), pin_directory(b)) else {
        return false;
    };
    a.canonicalize()
        .ok()
        .zip(b.canonicalize().ok())
        .is_some_and(|(a, b)| a == b)
}
fn plain(path: &Path, dir: bool) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| {
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            if m.file_attributes() & 0x400 != 0 {
                return false;
            }
        }
        if dir {
            m.is_dir()
        } else {
            m.is_file()
        }
    })
}
#[derive(Clone)]
struct Transcript {
    id: NativeId,
    path: PathBuf,
    mtime: SystemTime,
}
struct Index {
    truncated: bool,
    files: Vec<Transcript>,
    active: HashSet<String>,
}
impl Index {
    fn scan(root: &Path, active: HashSet<String>) -> Self {
        Self::scan_with_limits(root, active, 8000, 4000)
    }
    fn scan_with_limits(root: &Path, active: HashSet<String>, budget: usize, keep: usize) -> Self {
        let mut newest = std::collections::BTreeSet::new();
        let mut remaining = budget;
        let mut truncated = false;
        let projects = root.join("projects");
        #[cfg(windows)]
        let guards = pin_directory(&projects);
        #[cfg(windows)]
        let safe = guards.is_some();
        #[cfg(not(windows))]
        let safe = plain(root, true) && plain(&projects, true);
        if safe && let Ok(mut dirs) = projects.read_dir() {
            'dirs: loop {
                if remaining == 0 {
                    truncated = true;
                    break;
                }
                let Some(dir) = dirs.next() else { break };
                remaining -= 1;
                let Ok(dir) = dir else { continue };
                let path = dir.path();
                #[cfg(windows)]
                let Some(_dir) = pin_directory(&path) else {
                    continue;
                };
                if !plain(&path, true) {
                    continue;
                }
                if let Ok(mut entries) = path.read_dir() {
                    loop {
                        if remaining == 0 {
                            truncated = true;
                            break 'dirs;
                        }
                        let Some(entry) = entries.next() else { break };
                        remaining -= 1;
                        let Ok(e) = entry else { continue };
                        #[cfg(windows)]
                        if !disk_component(&e.file_name()) {
                            continue;
                        }
                        let path = e.path();
                        if path.extension().is_none_or(|ext| ext != "jsonl") {
                            continue;
                        }
                        let Ok(meta) = fs::symlink_metadata(&path) else {
                            continue;
                        };
                        #[cfg(windows)]
                        if std::os::windows::fs::MetadataExt::file_attributes(&meta) & 0x400 != 0 {
                            continue;
                        }
                        if !meta.is_file() {
                            continue;
                        }
                        let Some(id) = path.file_stem().and_then(|n| n.to_str()) else {
                            continue;
                        };
                        let mtime = std::cmp::Reverse(meta.modified().unwrap_or(UNIX_EPOCH));
                        newest.insert((mtime, id.to_owned(), path));
                        if newest.len() > keep {
                            newest.pop_last();
                            truncated = true;
                        }
                    }
                }
            }
        }
        let files = newest
            .into_iter()
            .map(|(mtime, id, path)| Transcript {
                mtime: mtime.0,
                id: NativeId(id),
                path,
            })
            .collect();
        Self {
            files,
            active,
            truncated,
        }
    }
    fn page(&self, folder: Option<&Path>, start: usize) -> (Vec<(Transcript, bool)>, bool) {
        let encoded = folder.map(|f| {
            let path = f.to_string_lossy();
            #[cfg(windows)]
            let path = path.strip_prefix(r"\\?\").unwrap_or(&path);
            path.encode_utf16()
                .map(|unit| {
                    u8::try_from(unit)
                        .ok()
                        .filter(u8::is_ascii_alphanumeric)
                        .map_or('-', char::from)
                })
                .collect::<String>()
        });
        let mut files = self
            .files
            .iter()
            .filter(|f| {
                encoded.as_ref().is_none_or(|e| {
                    f.path
                        .parent()
                        .and_then(Path::file_name)
                        .and_then(|n| n.to_str())
                        .is_some_and(|name| {
                            name == e
                                || (e.len() > 200
                                    && name.starts_with(&e[..200])
                                    && name.as_bytes().get(200) == Some(&b'-'))
                        })
                })
            })
            .skip(start);
        let page = files
            .by_ref()
            .take(PAGE)
            .map(|f| (f.clone(), self.active.contains(&f.id.0)))
            .collect();
        (page, files.next().is_some())
    }
}
impl Transcript {
    fn open(&self) -> Option<File> {
        #[cfg(windows)]
        let _guards = {
            if !disk_component(self.path.file_name()?) {
                return None;
            }
            pin_directory(self.path.parent()?)?
        };
        for p in self.path.ancestors().skip(1).take(3) {
            if !plain(p, true) {
                return None;
            }
        }
        if !plain(&self.path, false) {
            return None;
        }
        let mut opts = File::options();
        opts.read(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            opts.custom_flags(0x00200000);
        }
        let f = opts.open(&self.path).ok()?;
        let meta = f.metadata().ok()?;
        #[cfg(windows)]
        if std::os::windows::fs::MetadataExt::file_attributes(&meta) & 0x400 != 0 {
            return None;
        }
        meta.is_file().then_some(f)
    }
    fn edges(&self) -> Vec<u8> {
        let mut out = vec![];
        if let Some(mut f) = self.open() {
            let size = f.metadata().map(|m| m.len()).unwrap_or(0);
            let _ = (&mut f).take(PROBE as u64).read_to_end(&mut out);
            if size > PROBE as u64
                && f.seek(SeekFrom::Start((size - PROBE as u64).max(PROBE as u64)))
                    .is_ok()
            {
                if size > 2 * PROBE as u64 {
                    out.push(b'\n')
                }
                let _ = f.take(PROBE as u64).read_to_end(&mut out);
            }
        }
        out
    }
    fn summary(&self, active: bool) -> FoundSession {
        let mut title = None;
        let mut first = None;
        let mut folder = PathBuf::new();
        let mut branch = None;
        for v in values(&self.edges()) {
            if let Some(path) = v["cwd"].as_str() {
                folder = PathBuf::from(path)
            }
            if let Some(b) = v["gitBranch"].as_str() {
                branch = Some(cap(b, 256))
            }
            match s(&v, "type") {
                "custom-title" | "ai-title" | "title" | "summary" => {
                    if let Some(text) = v["customTitle"]
                        .as_str()
                        .or_else(|| v["aiTitle"].as_str())
                        .or_else(|| v["title"].as_str())
                        .or_else(|| v["summary"].as_str())
                    {
                        title = Some(line(text, 512)).filter(|t| !t.is_empty())
                    }
                }
                "user" if first.is_none() => {
                    first = message_text(&v)
                        .map(|said| line(said, 512))
                        .filter(|said| !said.is_empty())
                }
                _ => {}
            }
        }
        let updated_at = stamp(epoch(self.mtime));
        FoundSession {
            provider: Provider::Claude,
            native: self.id.clone(),
            title: title
                .or(first)
                .unwrap_or_else(|| format!("Untitled · {}", updated_at.get(..10).unwrap_or(""))),
            folder_exists: folder_exists(&folder),
            folder,
            branch,
            updated_at,
            running_elsewhere: active || recent(epoch(self.mtime)),
        }
    }
    fn preview(&self) -> Preview {
        let mut bytes = vec![];
        if let Some(f) = self.open() {
            let _ = f.take(4 << 20).read_to_end(&mut bytes);
        }
        let mut rows: Vec<Item> = vec![];
        let mut turn = TurnId("history".into());
        for v in values(&bytes) {
            let id = v["uuid"]
                .as_str()
                .map(|s| cap(s, 512))
                .unwrap_or_else(|| format!("line-{}", rows.len()));
            if v["type"] == "assistant" {
                if let Ok(items) = claude::assistant_items(&turn, &v) {
                    for mut item in items {
                        if rows.len() == PREVIEW {
                            break;
                        }
                        item.seq = rows.len() as u64 + 1;
                        item.rev = 1;
                        if item.status == ItemStatus::Running {
                            item.status = ItemStatus::Interrupted
                        }
                        rows.push(item);
                    }
                    if rows.len() == PREVIEW {
                        break;
                    }
                    continue;
                }
            } else if v["type"] == "user" {
                for block in arr(&v["message"]["content"]).filter(|b| b["type"] == "tool_result") {
                    if let Some(item) = rows
                        .iter_mut()
                        .rev()
                        .find(|i| i.id.0 == s(block, "tool_use_id"))
                    {
                        let failed = block["is_error"] == true;
                        item.rev += 1;
                        item.status = if failed {
                            ItemStatus::Failed
                        } else {
                            ItemStatus::Done
                        };
                        match &mut item.body {
                            ItemBody::Command { output_tail, .. } => {
                                *output_tail = claude::result_text(&block["content"])
                            }
                            ItemBody::Tool { result, error, .. } => {
                                *result = cap(&claude::result_text(&block["content"]), TOOL_RESULT);
                                *error = failed
                            }
                            _ => {}
                        }
                    }
                }
            }
            let body = match s(&v, "type") {
                "user" => {
                    let Some(text) = message_text(&v) else {
                        continue;
                    };
                    turn = TurnId(id.clone());
                    ItemBody::User {
                        text: cap(text, TEXT),
                        attachments: vec![],
                        handoff: None,
                    }
                }
                "assistant" => {
                    let Some(text) = message_text(&v) else {
                        continue;
                    };
                    ItemBody::Agent {
                        markdown: cap(text, TEXT),
                    }
                }
                _ => continue,
            };
            rows.push(Item {
                id: ItemId(id),
                turn: turn.clone(),
                seq: rows.len() as u64 + 1,
                rev: 1,
                status: ItemStatus::Done,
                body,
                parent: None,
            });
            if rows.len() == PREVIEW {
                break;
            }
        }
        rows
    }
}
fn values(bytes: &[u8]) -> impl Iterator<Item = V> + '_ {
    bytes
        .split(|&b| b == b'\n')
        .filter_map(|line| serde_json::from_slice(line).ok())
}
fn message_text(v: &V) -> Option<&str> {
    let c = &v["message"]["content"];
    c.as_str()
        .or_else(|| arr(c).find_map(|b| b["text"].as_str()))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_message_of_several_lines_is_listed_as_one_name() {
        let row = json!({"id":"thread","cwd":"/project","preview":"Fix the login\n\nand then\r\nlook at the tests"});
        let found = listed(&Provider::Codex, &row).expect("a row");
        assert_eq!(found.title, "Fix the login and then look at the tests");

        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("projects/-project");
        fs::create_dir_all(&dir).unwrap();
        let said =
            json!({"type":"user","cwd":"/project","message":{"content":"Plan it\nday by day"}});
        fs::write(dir.join("native.jsonl"), format!("{said}\n")).unwrap();
        let found = Index::scan(tmp.path(), HashSet::new()).files[0].summary(false);
        assert_eq!(found.title, "Plan it day by day");
    }
    #[test]
    fn sparse_transcript_reads_two_edges_and_preserves_recent_title() {
        use std::io::Write;
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("projects/-project");
        fs::create_dir_all(&dir).unwrap();
        let mut f = File::create(dir.join("native.jsonl")).unwrap();
        writeln!(f,"garbage\n{}",json!({"type":"user","cwd":"/project","gitBranch":"main","message":{"content":[{"type":"text","text":"first"}]}})).unwrap();
        f.seek(SeekFrom::Start(200 << 20)).unwrap();
        writeln!(
            f,
            "\n{}",
            json!({"type":"custom-title","customTitle":"Final"})
        )
        .unwrap();
        drop(f);
        #[cfg(unix)]
        std::os::unix::fs::symlink(tmp.path(), dir.join("loop.jsonl")).unwrap();
        let index = Index::scan(tmp.path(), HashSet::new());
        assert_eq!(index.files.len(), 1);
        let row = &index.files[0];
        assert_eq!(row.edges().len(), 2 * PROBE + 1);
        let found = row.summary(false);
        assert_eq!(found.title, "Final");
        assert_eq!(found.branch.as_deref(), Some("main"));
        assert!(found.running_elsewhere);
        assert_eq!(row.preview().len(), 1);
        assert!(index.page(Some(Path::new("/other")), 0).0.is_empty());
    }
    #[test]
    fn scan_caps_files_and_pages_and_tolerates_garbage() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("projects/p");
        fs::create_dir_all(&dir).unwrap();
        for n in 0..5000 {
            fs::write(dir.join(format!("{n}.jsonl")), b"?").unwrap();
        }
        let index = Index::scan(tmp.path(), HashSet::new());
        assert_eq!(index.files.len(), 4000);
        let (rows, more) = index.page(None, 50);
        assert!(more);
        assert_eq!(rows.len(), 50);
        assert!(rows[0].0.summary(false).title.starts_with("Untitled · "));
        assert!(!recent(epoch(SystemTime::now()) - 120));
    }
}

#[cfg(test)]
mod scan_regressions {
    use super::*;
    #[test]
    fn irrelevant_files_consume_the_same_work_budget_across_projects() {
        let tmp = tempfile::tempdir().unwrap();
        for n in 0..4 {
            let dir = tmp.path().join(format!("projects/p{n}"));
            fs::create_dir_all(&dir).unwrap();
            for i in 0..20 {
                File::create(dir.join(format!("{i}.txt"))).unwrap();
            }
        }
        let scan = Index::scan_with_limits(tmp.path(), HashSet::new(), 40, 20);
        assert!(scan.truncated);
        assert!(scan.files.is_empty());
        let scan = Index::scan_with_limits(tmp.path(), HashSet::new(), 85, 20);
        assert!(!scan.truncated);
    }
    #[test]
    fn newest_transcript_survives_when_encountered_after_the_retention_limit() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("projects/p");
        fs::create_dir_all(&dir).unwrap();
        for i in 0..8 {
            File::create(dir.join(format!("{i}.jsonl")))
                .unwrap()
                .set_modified(UNIX_EPOCH + Duration::from_secs(100))
                .unwrap();
        }
        let last = dir.read_dir().unwrap().last().unwrap().unwrap().path();
        File::options()
            .write(true)
            .open(&last)
            .unwrap()
            .set_modified(UNIX_EPOCH + Duration::from_secs(101))
            .unwrap();
        let index = Index::scan_with_limits(tmp.path(), HashSet::new(), 20, 3);
        assert!(index.truncated);
        assert_eq!(index.files.len(), 3);
        assert_eq!(index.files[0].path, last);
    }
    #[cfg(windows)]
    #[test]
    fn rejects_remote_device_and_mapped_paths_before_lookup() {
        assert!(local_volume(r"\Device\HarddiskVolume5"));
        for target in [
            r"\Device\Mup\server\share",
            r"\Device\LanmanRedirector\;Z:123\share",
            r"\??\C:\junction",
            r"\Device\HarddiskVolume3\remote",
        ] {
            assert!(!local_volume(target));
        }
        for path in [
            r"\\example.invalid\share\dir",
            r"\\?\UNC\example.invalid\share",
            r"\\.\C:\dir",
            r"\\?\C:\dir",
            r"relative",
            r"C:\NUL.txt",
            r"C:\test\LPT1",
        ] {
            assert!(pin_local_directory(Path::new(path), |_| panic!(
                "should reject namespace first"
            ))
            .is_none());
        }
        assert!(pin_local_directory(Path::new(r"Z:\saved"), |_| false).is_none());
    }
    #[cfg(windows)]
    #[test]
    fn ancestor_junction_is_refused_for_transcript_root_and_cwd() {
        use std::os::windows::process::CommandExt;
        let tmp = tempfile::tempdir().unwrap();
        let target = tmp.path().join("target");
        let link = tmp.path().join("junction");
        fs::create_dir_all(target.join("config/projects/p")).unwrap();
        fs::write(target.join("config/projects/p/session.jsonl"), b"{}").unwrap();
        assert!(std::process::Command::new("cmd.exe")
            .args(["/d", "/c", "mklink", "/J"])
            .arg(&link)
            .arg(&target)
            .creation_flags(0x08000000)
            .status()
            .unwrap()
            .success());
        assert!(folder_exists(&target.join("config")));
        assert!(!folder_exists(&link.join("config")));
        assert_eq!(
            Index::scan(&target.join("config"), HashSet::new())
                .files
                .len(),
            1
        );
        assert!(Index::scan(&link.join("config"), HashSet::new())
            .files
            .is_empty());
        let f = Transcript {
            id: NativeId("session".into()),
            path: link.join("config/projects/p/session.jsonl"),
            mtime: UNIX_EPOCH,
        };
        assert!(f.open().is_none());
        let safe = target.join("config/projects/p/session.jsonl");
        fs::write(
            &safe,
            json!({"type":"user","cwd":link.join("config"),"message":{"content":"hello"}})
                .to_string(),
        )
        .unwrap();
        let transcript = Transcript { path: safe, ..f };
        assert!(!transcript.summary(false).folder_exists);
    }
}
