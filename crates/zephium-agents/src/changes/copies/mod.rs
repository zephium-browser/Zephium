//! Private session directories. Operations run on a blocking worker, under the
//! profile writer's lock. Only work/ is ever given to the program.
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    io,
    path::{Component, Path, PathBuf},
    time::{Duration, Instant},
};
use tree::Tree;
mod disk;
mod links;
mod repository;
mod tree;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    Invalid,
    Storage,
    Space,
    Limit,
    Cancelled,
    Busy,
    Unsafe(PathBuf),
    Changed(Vec<PathBuf>),
    Conflicts(Vec<PathBuf>),
    Recovery,
}
impl From<io::Error> for Error {
    fn from(e: io::Error) -> Self {
        Self::storage("filesystem", e)
    }
}
impl Error {
    fn storage(step: &'static str, e: io::Error) -> Self {
        // The message and command diagnostics can contain paths or credentials.
        eprintln!("session copy: {step} failed ({:?})", e.kind());
        if e.kind() == io::ErrorKind::StorageFull {
            Self::Space
        } else {
            Self::Storage
        }
    }
}
pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Made {
    pub links: usize,
    pub history: bool,
    pub shallow: bool,
    pub files: usize,
    pub bytes: u64,
    pub cloned: usize,
    pub copied: usize,
    pub omitted: usize,
    /// A short sample for the start notice. The full inventory stays private.
    pub left_out: Vec<PathBuf>,
    pub git: bool,
}

#[derive(Serialize, Deserialize)]
struct Origin {
    #[serde(default)]
    nested: BTreeSet<PathBuf>,
    folder: PathBuf,
    made: Made,
    tracked: BTreeSet<PathBuf>,
    omitted: BTreeSet<PathBuf>,
}

#[derive(Clone)]
pub struct Shelf(PathBuf);

fn room(free: u64, cost: u64) -> Result<()> {
    if free.saturating_sub(cost) < 5_000_000_000 {
        Err(Error::Space)
    } else {
        Ok(())
    }
}

fn write<T: Serialize>(path: &Path, value: &T) -> Result<()> {
    use std::io::Write;
    let mut out = io::BufWriter::new(File::create_new(path)?);
    serde_json::to_writer(&mut out, value)
        .map_err(|e| Error::storage("write copy record", e.into()))?;
    out.flush()?;
    if out.get_ref().metadata()?.len() > 128 << 20 {
        return Err(Error::Limit);
    }
    out.get_ref().sync_all()?;
    Ok(())
}

fn read<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T> {
    let file = disk::regular(path)?;
    if file.metadata()?.len() > 128 << 20 {
        return Err(Error::Limit);
    }
    serde_json::from_reader(io::BufReader::new(file)).map_err(|_| Error::Invalid)
}

impl Shelf {
    pub fn open(root: &Path) -> Result<Self> {
        if !crate::process::local(root) {
            return Err(Error::Invalid);
        }
        if root.symlink_metadata().is_ok_and(|m| disk::link(&m)) {
            return Err(Error::Invalid);
        }
        fs::create_dir_all(root)?;
        let root = root.canonicalize()?;
        if root.iter().any(|name| {
            let part = name.to_string_lossy().to_lowercase();
            matches!(
                part.as_str(),
                "cloudstorage"
                    | "mobile documents"
                    | "icloud drive"
                    | "dropbox"
                    | "google drive"
                    | "onedrive"
            ) || part.starts_with("onedrive - ")
        }) {
            return Err(Error::Invalid);
        }
        disk::check_dir(&root)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&root, fs::Permissions::from_mode(0o700))?;
        }
        Ok(Self(root))
    }
    pub fn contains(&self, folder: &Path) -> bool {
        folder.starts_with(&self.0)
    }
    fn dir(&self, key: &str) -> Result<PathBuf> {
        if key.is_empty()
            || key.len() > 64
            || !key.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
        {
            return Err(Error::Invalid);
        }
        Ok(self.0.join(format!("copy-{key}")))
    }
    pub fn work(&self, key: &str) -> Result<PathBuf> {
        let dir = self.dir(key)?;
        disk::check_dir(&dir)?;
        let path = dir.join("work");
        disk::check_dir(&path)?;
        Ok(path)
    }

    pub fn make(
        &self,
        key: &str,
        folder: &Path,
        progress: impl FnMut(usize) -> bool,
    ) -> Result<Made> {
        self.make_with_space(key, folder, progress, || disk::available(&self.0))
    }

    fn make_with_space(
        &self,
        key: &str,
        folder: &Path,
        mut progress: impl FnMut(usize) -> bool,
        mut available: impl FnMut() -> Result<u64>,
    ) -> Result<Made> {
        let to = self.dir(key)?;
        let folder = folder.canonicalize()?;
        if self.0.join(format!("undo-{key}")).try_exists()?
            || folder.parent().is_none()
            || self.0.starts_with(&folder)
            || folder.starts_with(&self.0)
            || to.try_exists()?
        {
            return Err(Error::Invalid);
        }
        let clock = Instant::now();
        let mut tick = |done| {
            if !progress(done) {
                Err(Error::Cancelled)
            } else if clock.elapsed() > Duration::from_secs(180) {
                Err(Error::Limit)
            } else {
                Ok(())
            }
        };
        tick(0)?;
        room(available()?, 0)?;
        let mut tree = Tree::inventory(&folder, || tick(0))?;
        if tree.bytes > 64 << 30 {
            return Err(Error::Limit);
        }
        let overhead = 8192 * (tree.files.len() + tree.dirs.len() + tree.links.len()) as u64;
        room(available()?, overhead)?;
        let temp = tempfile::Builder::new()
            .prefix(".making-")
            .tempdir_in(&self.0)?;
        let base = temp.path().join("base");
        let work = temp.path().join("work");
        let source = repository::source(&folder)?;
        let mut made = Made::default();
        let tracked = repository::prepare(
            temp.path(),
            source.as_ref(),
            &mut made,
            repository::HISTORY_LIMIT,
            || tick(0),
        )?;
        if let Some(exclude) = source.as_ref().and_then(repository::Source::exclude) {
            disk::duplicate(&exclude, &temp.path().join("exclude"), false, || tick(0))?;
            tree.add_rules(Path::new("/"), &temp.path().join("exclude"))?;
        }
        let mut omitted = tree.excluded.clone();
        let bulk = bulk_clone(&tree, &folder, &base, &work, &mut tick)?;
        if bulk {
            made.cloned = tree.files.len();
            made.files = made.cloned;
            made.bytes = tree.bytes;
        } else {
            fs::create_dir(&work)?;
            fs::create_dir(&base)?;
            for dir in &tree.dirs {
                tick(0)?;
                if dir.ancestors().any(|p| omitted.contains(p)) {
                    continue;
                }
                // Case-sensitive sources can live on a different volume.
                if base.join(dir).try_exists()? {
                    omitted.insert(dir.clone());
                    continue;
                }
                fs::create_dir(base.join(dir))?;
                fs::create_dir(work.join(dir))?;
            }
            for (path, len) in &tree.files {
                tick(made.files)?;
                if made.files.is_multiple_of(256) {
                    room(available()?, 0)?
                }
                let omit = cfg!(windows)
                    && !tracked.contains(path)
                    && tree.ignored(path)
                    && (*len > 1 << 20
                        || path.iter().any(|c| {
                            ["node_modules", "target", "build", "dist", ".next"]
                                .iter()
                                .any(|s| c == *s)
                        }));
                let saved = base.join(path);
                if path.ancestors().any(|p| omitted.contains(p)) || saved.try_exists()? {
                    omitted.insert(path.clone());
                    continue;
                }
                let Some(first) =
                    disk::duplicate(&folder.join(path), &saved, omit, || tick(made.files))?
                else {
                    omitted.insert(path.clone());
                    continue;
                };
                let second = disk::duplicate(&saved, &work.join(path), false, || tick(made.files))?;
                if first && second == Some(true) {
                    made.cloned += 1
                } else {
                    made.copied += 1
                }
                made.files += 1;
                made.bytes += len;
            }
            made.links = links::copy(&tree, &folder, &base, &work, &mut omitted, || {
                tick(made.files)
            })?;
        }
        for dir in &tree.nested {
            omitted.insert(dir.join(".git"));
        }
        made.omitted = omitted.len();
        made.left_out = omitted.iter().take(16).cloned().collect();
        tick(made.files)?;
        room(available()?, 0)?;
        fs::rename(temp.path().join(".git"), work.join(".git"))
            .map_err(|e| Error::storage("install private repository", e))?;
        write(&temp.path().join("git"), &compare::git_baseline(&work)?)?;
        tick(made.files)?;
        room(available()?, 0)?;
        write(
            &temp.path().join("origin"),
            &Origin {
                folder,
                nested: tree.nested,
                made: made.clone(),
                tracked,
                omitted,
            },
        )?;
        disk::sync_dir(temp.path())?;
        disk::publish(temp.path(), &to)?;
        Ok(made)
    }
}

mod compare;
mod journal;
#[cfg(test)]
mod tests;
pub use compare::{Apart, FileChange, Preview, Seen};
pub use journal::Listing;

fn bulk_clone(
    tree: &Tree,
    folder: &Path,
    base: &Path,
    work: &Path,
    tick: &mut impl FnMut(usize) -> Result<()>,
) -> Result<bool> {
    #[cfg(windows)]
    {
        let _ = (tree, folder, base, work, tick);
        Ok(false)
    }
    #[cfg(target_os = "macos")]
    {
        if tree.files.len() < 256
            || folder.metadata()?.permissions().readonly()
            || !tree.links.is_empty()
            || !tree.nested.is_empty()
            || !tree.excluded.is_empty()
            || folder.join(".git").is_dir()
            || !disk::clone_dir(folder, base)
        {
            return Ok(false);
        }
        // The clone inherits mode bits. Make our private directories
        // removable before any cancellation point and before cloning again.
        for path in &tree.read_only_dirs {
            disk::Parent::open(&base.join(path))?.allow_owner()?;
        }
        tick(tree.files.len() / 2)?;
        // A linked worktree's marker is never part of either image.
        if base.join(".git").symlink_metadata().is_ok() {
            fs::remove_file(base.join(".git"))?;
        }
        let actual = Tree::inventory(base, || tick(tree.files.len() / 2))?;
        if !actual.links.is_empty()
            || !actual.nested.is_empty()
            || !actual.excluded.is_empty()
            || actual.files != tree.files
            || actual.dirs != tree.dirs
        {
            return Err(Error::Changed(vec![folder.into()]));
        }
        if disk::clone_dir(base, work) {
            return Ok(true);
        }
        fs::remove_dir_all(base)?;
        Ok(false)
    }
}
