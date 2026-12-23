//! The real repository supplies names, ignores and existing objects. All writes (including
//! objects, index locks and refs) go to a disposable, independently configured Git directory.
use super::*;
use std::{
    process::{Command, Stdio},
    sync::{Arc, Mutex, Weak},
    thread,
};

const REUSE: Duration = Duration::from_secs(600);
const MAX_LIST: usize = 16 << 20;
const MAX_TREE: u64 = 512 << 20;
const MAX_FILE: u64 = 8 << 20;
const INVALID: io::ErrorKind = io::ErrorKind::InvalidData;
type Entries = BTreeMap<PathBuf, (String, Permissions)>;

pub(super) struct Snapshot {
    pub store: Arc<Store>,
    pub entries: Entries,
    pub submodules: bool,
    pub skipped: BTreeSet<PathBuf>,
}
struct Index {
    paths: BTreeSet<PathBuf>,
    count: usize,
}
pub(super) struct Store {
    pub(super) dir: tempfile::TempDir,
    root: PathBuf,
    born: Instant,
    objects: Option<PathBuf>,
    index: Mutex<Index>,
}
static STORES: Mutex<Vec<Weak<Store>>> = Mutex::new(Vec::new());

pub(in crate::changes) fn program() -> io::Result<PathBuf> {
    // Without the developer tools, /usr/bin/git only offers to install them.
    #[cfg(target_os = "macos")]
    for path in [
        "/Library/Developer/CommandLineTools/usr/bin/git",
        "/Applications/Xcode.app/Contents/Developer/usr/bin/git",
        "/opt/homebrew/bin/git",
        "/usr/local/bin/git",
    ] {
        if Path::new(path).is_file() {
            return Ok(path.into());
        }
    }
    #[cfg(windows)]
    for key in ["ProgramFiles", "ProgramW6432", "LOCALAPPDATA"] {
        if let Some(base) = std::env::var_os(key) {
            let path = PathBuf::from(base).join(if key == "LOCALAPPDATA" {
                "Programs/Git/cmd/git.exe"
            } else {
                "Git/cmd/git.exe"
            });
            if crate::process::local(&path) && path.is_file() {
                return Ok(path);
            }
        }
    }
    Err(io::ErrorKind::NotFound.into())
}

pub(in crate::changes) fn command(root: &Path) -> io::Result<Command> {
    let mut cmd = Command::new(program()?);
    cmd.current_dir(root).env_clear();
    for key in ["SystemRoot", "TEMP", "TMP", "TMPDIR"] {
        if let Some(value) = std::env::var_os(key) {
            cmd.env(key, value);
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    let null = if cfg!(windows) { "NUL" } else { "/dev/null" };
    cmd.env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", null)
        .env("GIT_ATTR_NOSYSTEM", "1")
        .env("GIT_ALLOW_PROTOCOL", "")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_NO_LAZY_FETCH", "1")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_NO_REPLACE_OBJECTS", "1")
        .args([
            "--no-pager",
            "--literal-pathspecs",
            "-c",
            "core.fsmonitor=false",
            "-c",
            "core.untrackedCache=false",
            "-c",
            "core.autocrlf=false",
            "-c",
            "commit.gpgSign=false",
            "-c",
            "tag.gpgSign=false",
            "-c",
            "gc.auto=0",
            "-c",
            "maintenance.auto=false",
            "-c",
            "protocol.allow=never",
            "-c",
            &format!("core.hooksPath={null}"),
        ]);
    Ok(cmd)
}

// No inherited input, terminal, diagnostics or unbounded output. Blocking pool only.
pub(in crate::changes) fn run(
    cmd: Command,
    args: &[&str],
    input: &[u8],
    limit: usize,
) -> io::Result<Vec<u8>> {
    use std::io::Seek;
    let mut output = tempfile::tempfile()?;
    run_into(cmd, args, input, limit, &output)?;
    output.rewind()?;
    let mut bytes = vec![];
    output.take(limit as u64 + 1).read_to_end(&mut bytes)?;
    Ok(bytes)
}

pub(in crate::changes) fn run_into(
    mut cmd: Command,
    args: &[&str],
    input: &[u8],
    limit: usize,
    output: &std::fs::File,
) -> io::Result<()> {
    use std::io::Seek;
    let mut stdin = tempfile::tempfile()?;
    stdin.write_all(input)?;
    stdin.rewind()?;
    let mut child = cmd
        .args(args)
        .stdin(stdin)
        .stdout(output.try_clone()?)
        .stderr(Stdio::null())
        .spawn()?;
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => break,
            Ok(Some(_)) => return Err(INVALID.into()),
            Ok(None)
                if start.elapsed() < Duration::from_secs(30)
                    && output.metadata().is_ok_and(|m| m.len() <= limit as u64) =>
            {
                thread::sleep(Duration::from_millis(2))
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(io::ErrorKind::TimedOut.into());
            }
        }
    }
    if output.metadata()?.len() > limit as u64 {
        return Err(INVALID.into());
    }
    Ok(())
}
pub(super) fn linked_head(root: &Path) -> io::Result<String> {
    let output = run(
        command(root)?,
        &["rev-parse", "HEAD", "--symbolic-full-name", "HEAD"],
        &[],
        4096,
    )?;
    String::from_utf8(output).map_err(|_| INVALID.into())
}

fn names(data: &[u8]) -> impl Iterator<Item = io::Result<&str>> {
    data.split(|b| *b == 0)
        .filter(|b| !b.is_empty())
        .map(|b| std::str::from_utf8(b).map_err(|_| INVALID.into()))
}
fn path(name: &str) -> io::Result<&Path> {
    let path = Path::new(name);
    if name.len() > 4096
        || name.contains([':', '\\'])
        || name.chars().any(char::is_control)
        || path
            .components()
            .any(|c| !matches!(c,Component::Normal(n) if !n.eq_ignore_ascii_case(".git")))
    {
        return Err(INVALID.into());
    }
    Ok(path)
}

// Reviews keep their own verified bytes. Retaining a review must not keep an
// expired object database on disk. Dropping it early cancels its lease.
pub(super) struct Lease {
    _stop: tokio::sync::oneshot::Sender<()>,
}
impl Store {
    pub fn lease(self: &Arc<Self>) -> Option<Lease> {
        let runtime = tokio::runtime::Handle::try_current().ok()?;
        let (stop, closed) = tokio::sync::oneshot::channel();
        let store = self.clone();
        let remaining = REUSE.saturating_sub(self.born.elapsed());
        runtime.spawn(async move {
            let _ = tokio::time::timeout(remaining, closed).await;
            tokio::task::spawn_blocking(move || drop(store)).await.ok();
        });
        Some(Lease { _stop: stop })
    }

    fn git(&self, args: &[&str], input: &[u8], limit: usize) -> io::Result<Vec<u8>> {
        let mut cmd = command(&self.root)?;
        cmd.env("GIT_DIR", self.dir.path())
            .env("GIT_INDEX_FILE", self.dir.path().join("turn.index"))
            .env("GIT_WORK_TREE", &self.root)
            .env("HOME", self.dir.path());
        if let Some(objects) = &self.objects {
            cmd.env("GIT_ALTERNATE_OBJECT_DIRECTORIES", objects);
        }
        run(cmd, args, input, limit)
    }
    fn acquire(root: &Path) -> io::Result<Arc<Self>> {
        let mut stores = STORES.lock().map_err(|_| INVALID)?;
        stores.retain(|s| s.strong_count() > 0);
        for s in stores.iter().filter_map(Weak::upgrade) {
            if s.root == root
                && s.born.elapsed() < REUSE
                && s.index.lock().map_err(|_| INVALID)?.count < 32
            {
                return Ok(s);
            }
        }
        if stores.len() >= 8 {
            return Err(INVALID.into());
        }
        let dir = tempfile::Builder::new().prefix("zephium-turn-").tempdir()?;
        if dir.path().canonicalize()?.starts_with(root) {
            return Err(INVALID.into());
        }
        // Reuse blobs that are already in Git. A missing object (e.g. after a
        // concurrent prune) always refuses undo, never fetches from a remote.
        let mut source = command(root)?;
        source.env("HOME", dir.path());
        let raw = run(
            source,
            &[
                "rev-parse",
                "--path-format=absolute",
                "--git-path",
                "objects",
            ],
            &[],
            4096,
        )?;
        let objects = std::str::from_utf8(&raw)
            .ok()
            .map(str::trim_end)
            .map(PathBuf::from)
            .filter(|p| {
                crate::process::local(p)
                    && p.is_dir()
                    && !p.join("info/alternates").exists()
                    && !p
                        .to_string_lossy()
                        .contains(if cfg!(windows) { ';' } else { ':' })
            });
        let store = Arc::new(Self {
            objects,
            dir,
            root: root.to_owned(),
            born: Instant::now(),
            index: Mutex::new(Index {
                paths: Default::default(),
                count: 0,
            }),
        });
        let mut init = command(store.dir.path())?;
        init.env("HOME", store.dir.path());
        run(
            init,
            &[
                "init",
                "--quiet",
                "--bare",
                "--template=",
                "--object-format=sha1",
                ".",
            ],
            &[],
            1024,
        )?;
        let info = store.dir.path().join("info");
        fs::create_dir_all(&info)?;
        fs::write(
            info.join("attributes"),
            b"* -filter -text -crlf -ident !working-tree-encoding\n",
        )?;
        stores.push(Arc::downgrade(&store));
        Ok(store)
    }

    fn snapshot(self: &Arc<Self>) -> io::Result<Snapshot> {
        let mut index = self.index.lock().map_err(|_| INVALID)?;
        if index.count >= 64 || self.born.elapsed() > Duration::from_secs(3600) {
            return Err(INVALID.into());
        }
        let mut permissions = BTreeMap::new();
        let mut parents = BTreeSet::new();
        let mut skipped = BTreeSet::new();
        let mut submodules = false;
        let mut size = 0;
        let mut list = Vec::new();
        let mut source = command(&self.root)?;
        source.env("HOME", self.dir.path());
        let inventory = run(
            source,
            &[
                "ls-files",
                "-z",
                "-t",
                "--cached",
                "--stage",
                "--others",
                "--exclude-standard",
                "--",
                ".",
            ],
            &[],
            MAX_LIST,
        )?;
        for (i, name) in names(&inventory).enumerate() {
            if i >= 200_000 {
                return Err(INVALID.into());
            }
            let row = name?;
            let (header, name) = if let Some(other) = row.strip_prefix("? ") {
                ("", other)
            } else {
                row.get(2..)
                    .and_then(|line| line.split_once('\t'))
                    .ok_or(INVALID)?
            };
            let relative = path(name)?;
            if header.starts_with("160000 ") {
                submodules = true;
                skipped.insert(relative.to_owned());
                continue;
            }
            let absolute = self.root.join(relative);
            let parent = absolute.parent().ok_or(INVALID)?;
            if parents.insert(parent.to_owned()) {
                match parent.canonicalize() {
                    Ok(actual) if actual != parent => return Err(INVALID.into()),
                    Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
                    _ => {}
                }
            }
            let meta = match absolute.symlink_metadata() {
                Ok(m) => m,
                Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
                Err(e) => return Err(e),
            };
            if meta.is_dir() {
                submodules = true;
                skipped.insert(relative.to_owned());
                continue;
            }
            #[cfg(unix)]
            let invalid = {
                use std::os::unix::fs::MetadataExt;
                meta.nlink() != 1 || meta.mode() & 0o6000 != 0
            };
            #[cfg(not(unix))]
            let invalid = false;
            if invalid || !meta.is_file() || meta.len() > MAX_FILE {
                skipped.insert(relative.to_owned());
                continue;
            }
            size += meta.len();
            if size > MAX_TREE {
                return Err(INVALID.into());
            }
            if permissions
                .insert(relative.to_owned(), meta.permissions())
                .is_some()
            {
                return Err(INVALID.into());
            }
            list.extend_from_slice(name.as_bytes());
            list.push(0);
        }
        let mut removed = vec![];
        for old in index.paths.iter().filter(|p| !permissions.contains_key(*p)) {
            removed.extend_from_slice(old.to_str().ok_or(INVALID)?.as_bytes());
            removed.push(0);
        }
        if !removed.is_empty() {
            self.git(
                &["update-index", "--force-remove", "-z", "--stdin"],
                &removed,
                1024,
            )?;
        }
        self.git(
            &["update-index", "--add", "--remove", "-z", "--stdin"],
            &list,
            1024,
        )?;
        index.paths = permissions.keys().cloned().collect();
        index.count += 1;
        let raw = self.git(&["ls-files", "--stage", "-z"], &[], MAX_LIST)?;
        let mut entries = Entries::new();
        for row in names(&raw) {
            let (header, name) = row?.split_once('\t').ok_or(INVALID)?;
            let name = path(name)?;
            let mut fields = header.split(' ');
            if !matches!(fields.next(), Some("100644" | "100755")) {
                return Err(INVALID.into());
            }
            let oid = fields.next().ok_or(INVALID)?;
            if oid.len() != 40 || fields.next() != Some("0") {
                return Err(INVALID.into());
            }
            entries.insert(
                name.into(),
                (oid.into(), permissions.remove(name).ok_or(INVALID)?),
            );
        }
        if !permissions.is_empty() {
            return Err(INVALID.into());
        }
        let tree = String::from_utf8(self.git(&["write-tree"], &[], 64)?)
            .map_err(|_| INVALID)?
            .trim()
            .to_owned();
        if tree.len() != 40 {
            return Err(INVALID.into());
        }
        self.git(
            &[
                "update-ref",
                &format!("refs/zephium/turns/{}", index.count),
                &tree,
            ],
            &[],
            1024,
        )?;
        let count = self.git(&["count-objects"], &[], 256)?;
        let used = std::str::from_utf8(&count)
            .map_err(|_| INVALID)?
            .split_ascii_whitespace()
            .nth(2)
            .and_then(|n| n.parse::<u64>().ok())
            .ok_or(INVALID)?;
        if used > MAX_TREE / 1024 {
            index.count = 64;
            return Err(INVALID.into());
        }
        Ok(Snapshot {
            store: self.clone(),
            entries,
            submodules,
            skipped,
        })
    }
}
impl Snapshot {
    pub fn capture(root: &Path) -> io::Result<Self> {
        Store::acquire(root)?.snapshot()
    }
    pub fn next(&self) -> io::Result<Self> {
        self.store.snapshot()
    }
    pub fn image(&self, name: &Path) -> Result<Option<Image>, Refusal> {
        let Some((oid, permissions)) = self.entries.get(name) else {
            return Ok(None);
        };
        let bytes = self
            .store
            .git(&["cat-file", "blob", oid], &[], FILE)
            .map_err(|_| Refusal::Unsupported)?;
        let hash = self
            .store
            .git(&["hash-object", "--no-filters", "--stdin"], &bytes, 64)
            .map_err(|_| Refusal::Unsupported)?;
        if hash.strip_suffix(b"\n") != Some(oid.as_bytes()) {
            return Err(Refusal::Changed);
        }
        if bytes.starts_with(b"version https://git-lfs.github.com/spec/") {
            return Err(Refusal::LargeFile);
        }
        Ok(Some(Image {
            bytes,
            permissions: permissions.clone(),
        }))
    }
}

#[cfg(test)]
pub(super) fn test_git(root: &Path, args: &[&str]) {
    run(command(root).unwrap(), args, &[], MAX_LIST).unwrap();
}

#[cfg(test)]
pub(super) fn clone_project(root: &Path, source: &Path) {
    let mut cmd = command(root).unwrap();
    cmd.env("GIT_ALLOW_PROTOCOL", "file");
    run(
        cmd,
        &[
            "clone",
            "--quiet",
            "--local",
            "--no-hardlinks",
            "--template=",
            "--",
            source.to_str().unwrap(),
            "project",
        ],
        &[],
        MAX_LIST,
    )
    .unwrap();
}
