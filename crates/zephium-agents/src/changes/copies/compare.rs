use super::*;
use sha2::{Digest, Sha256};
use std::io::Read;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub(super) struct Stamp {
    pub hash: [u8; 32],
    pub mode: u32,
    pub size: u64,
}

#[derive(Default)]
struct Usage {
    allocated: Option<u64>,
    private: Option<u64>,
}
impl Usage {
    fn add(&mut self, file: &File, meta: &fs::Metadata) {
        self.allocated = self
            .allocated
            .and_then(|total| total.checked_add(disk::allocated(file, meta)?));
        self.private = self
            .private
            .and_then(|total| total.checked_add(disk::private_bytes(file)?));
    }
}

pub(super) fn stamp(path: &Path) -> Result<Stamp> {
    measure(path, &mut Usage::default())
}

fn measure(path: &Path, usage: &mut Usage) -> Result<Stamp> {
    let mut file = disk::regular(path)?;
    let m = file.metadata()?;
    usage.add(&file, &m);
    #[cfg(unix)]
    let mode = {
        use std::os::unix::fs::MetadataExt;
        m.mode() & 0o777
    };
    #[cfg(windows)]
    let mode = if m.permissions().readonly() {
        0o444
    } else {
        0o644
    };
    let mut hash = Sha256::new();
    if io::copy(&mut (&mut file).take(m.len() + 1), &mut hash)? != m.len() {
        return Err(Error::Changed(vec![path.into()]));
    }
    Ok(Stamp {
        hash: hash.finalize().into(),
        mode,
        size: m.len(),
    })
}

pub(super) type Images = BTreeMap<PathBuf, Stamp>;
fn images(root: &Path, tree: &Tree, start: Instant, usage: &mut Usage) -> Result<Images> {
    let mut files = Images::new();
    if tree.bytes > 64 << 30 {
        return Err(Error::Limit);
    }
    for path in tree.files.keys() {
        if start.elapsed() > Duration::from_secs(180) {
            return Err(Error::Limit);
        }
        files.insert(path.clone(), measure(&root.join(path), usage)?);
    }
    Ok(files)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Seen {
    joining: bool,
    pub(super) dir: PathBuf,
    pub(super) copy: Images,
    pub(super) folder: Images,
    exclude: Option<Stamp>,
    pub(super) git: Images,
    pub(super) history: usize,
    links: [BTreeMap<PathBuf, std::ffi::OsString>; 2],
    nested: [BTreeSet<PathBuf>; 2],
    pub(super) unsafe_links: BTreeSet<PathBuf>,
    pub(super) blocked: BTreeSet<PathBuf>,
}

impl Seen {
    pub(super) fn check(&self, current: &Self) -> Result<()> {
        if self == current {
            return Ok(());
        }
        let mut names = BTreeSet::new();
        for (old, new) in [
            (&self.copy, &current.copy),
            (&self.folder, &current.folder),
            (&self.git, &current.git),
        ] {
            for path in old.keys().chain(new.keys()) {
                if old.get(path) != new.get(path) {
                    names.insert(path.clone());
                }
            }
        }
        for (old, new) in self.links.iter().zip(&current.links) {
            for path in old.keys().chain(new.keys()) {
                if old.get(path) != new.get(path) {
                    names.insert(path.clone());
                }
            }
        }
        for (old, new) in self.nested.iter().zip(&current.nested) {
            names.extend(old.symmetric_difference(new).cloned());
        }
        if self.exclude != current.exclude {
            names.insert(".git/info/exclude".into());
        }
        names.extend(self.blocked.symmetric_difference(&current.blocked).cloned());
        Err(Error::Changed(names.into_iter().collect()))
    }
}

#[derive(Debug, Clone)]
pub struct FileChange {
    pub path: PathBuf,
    pub new: bool,
    pub deleted: bool,
    pub added: usize,
    pub removed: usize,
    pub counted: bool,
    pub runs: bool,
    pub in_repository: bool,
    /// A bounded unified diff for a person's review, never sent to the agent.
    pub patch: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct Apart {
    pub files: Vec<FileChange>,
    pub ignored: usize,
    pub omitted: usize,
    pub blocked: Vec<PathBuf>,
    /// Changed links are listed for review and never installed.
    pub links: Vec<PathBuf>,
    /// Exclusive file data, including the private start and receipts, when
    /// reported by the filesystem. bytes is the logical working folder size.
    pub private_bytes: Option<u64>,
    /// Fallback where the system cannot distinguish shared blocks.
    pub allocated_bytes: Option<u64>,
    pub bytes: u64,
    pub git_changed: bool,
}

#[derive(Debug, Clone)]
pub struct Preview {
    pub apart: Apart,
    /// Some of it is in the folder already.
    pub joined: bool,
    pub conflicts: Vec<PathBuf>,
    pub seen: Seen,
}

fn launches(path: &Path, mode: u32) -> bool {
    let name = path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .to_lowercase();
    mode & 0o111 != 0
        || path.iter().any(|part| {
            matches!(
                &*part.to_string_lossy().to_lowercase(),
                ".vscode"
                    | ".idea"
                    | ".github"
                    | ".circleci"
                    | ".husky"
                    | "hooks"
                    | ".githooks"
                    | ".gitlab"
                    | ".cargo"
                    | ".devcontainer"
                    | ".agents"
                    | ".codex"
                    | ".claude"
                    | ".gemini"
            )
        })
        || matches!(
            name.as_str(),
            "package.json"
                | ".envrc"
                | ".gitlab-ci.yml"
                | ".gitmodules"
                | ".gitattributes"
                | "build.rs"
                | "makefile"
                | "dockerfile"
                | ".npmrc"
                | ".yarnrc.yml"
                | ".pre-commit-config.yaml"
                | "jenkinsfile"
                | "azure-pipelines.yml"
                | "bitbucket-pipelines.yml"
                | "cargo.toml"
                | "pyproject.toml"
                | "setup.py"
        )
        || matches!(
            name.rsplit('.').next(),
            Some(
                "cmd"
                    | "ps1"
                    | "bat"
                    | "exe"
                    | "com"
                    | "scr"
                    | "lnk"
                    | "vbs"
                    | "sh"
                    | "command"
                    | "app"
                    | "msi"
                    | "dll"
            )
        )
}

fn lines(path: &Path, value: Option<&Stamp>) -> Option<String> {
    let Some(value) = value else {
        return Some(String::new());
    };
    if value.size > 1 << 20 {
        return None;
    }
    let mut text = String::new();
    disk::regular(path)
        .ok()?
        .take((1 << 20) + 1)
        .read_to_string(&mut text)
        .ok()?;
    (!text.contains('\0')
        && text.lines().take(32_769).count() <= 32_768
        && text.len() as u64 == value.size
        && Sha256::digest(text.as_bytes())[..] == value.hash)
        .then_some(text)
}

// Starting a session must not read entire packs. The baseline is only for
// deciding whether to retain a closed copy. The press always uses full stamps.
#[derive(Serialize, Deserialize)]
#[serde(untagged)]
pub(super) enum Baseline {
    Inventory([u8; 32]),
    Original(Images),
}

fn fingerprint(git: &Path, tree: &Tree) -> Result<[u8; 32]> {
    let mut hash = Sha256::new();
    for (name, size) in &tree.files {
        let m = git.join(name).symlink_metadata()?;
        hash.update(name.as_os_str().as_encoded_bytes());
        hash.update([0]);
        hash.update(size.to_le_bytes());
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            hash.update(m.ctime().to_le_bytes());
            hash.update(m.ctime_nsec().to_le_bytes());
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            hash.update(m.creation_time().to_le_bytes());
            hash.update(m.last_write_time().to_le_bytes());
        }
    }
    Ok(hash.finalize().into())
}

pub(super) fn git_baseline(work: &Path) -> Result<Baseline> {
    let git = work.join(".git");
    Ok(Baseline::Inventory(fingerprint(
        &git,
        &Tree::inventory(&git, || Ok(()))?,
    )?))
}

fn git_images(
    work: &Path,
    baseline: Baseline,
    usage: &mut Usage,
    start: Instant,
) -> Result<(Images, bool)> {
    let git = work.join(".git");
    if !git.try_exists()? {
        return Ok((Images::new(), true));
    }
    let tree = Tree::inventory(&git, || Ok(()))?;
    if !tree.excluded.is_empty() || !tree.links.is_empty() || !tree.nested.is_empty() {
        return Err(Error::Unsafe(".git".into()));
    }
    let stamps = images(&git, &tree, start, usage)?;
    let changed = match baseline {
        Baseline::Original(old) => old != stamps,
        Baseline::Inventory(old) => old != fingerprint(&git, &tree)?,
    };
    Ok((stamps, changed))
}

fn overhead(dir: &Path, usage: &mut Usage) -> Result<()> {
    let mut dirs = vec![dir.to_owned()];
    let mut count = 0;
    while let Some(here) = dirs.pop() {
        disk::check_dir(&here)?;
        for entry in fs::read_dir(&here)? {
            count += 1;
            if count > 1_000_000 {
                return Err(Error::Limit);
            }
            let entry = entry?;
            if entry.file_type()?.is_file() {
                let file = disk::regular(&entry.path())?;
                usage.add(&file, &file.metadata()?);
            } else if here == dir && entry.file_name().to_string_lossy().starts_with("joined-") {
                dirs.push(entry.path());
            }
        }
    }
    Ok(())
}

impl Shelf {
    pub fn apart(&self, key: &str) -> Result<Apart> {
        Ok(self.compare(key, false)?.apart)
    }
    pub fn preview_joining(&self, key: &str) -> Result<Preview> {
        self.compare(key, true)
    }
    pub fn preview_discard(&self, key: &str) -> Result<Preview> {
        self.compare(key, false)
    }

    fn compare(&self, key: &str, joining: bool) -> Result<Preview> {
        let dir = self.dir(key)?;
        disk::check_dir(&dir)?;
        let work = dir.join("work");
        let base = dir.join("base");
        let origin: Origin = read(&dir.join("origin"))?;
        let root = &origin.folder;
        let start = Instant::now();
        let tick = || {
            if start.elapsed() > Duration::from_secs(180) {
                Err(Error::Limit)
            } else {
                Ok(())
            }
        };
        let mut original = Tree::scan(&base, tick)?;
        if dir.join("exclude").try_exists()? {
            original.add_rules(Path::new("/"), &dir.join("exclude"))?;
        }
        let current = match work.symlink_metadata() {
            Ok(_) => Tree::scan(&work, tick)?,
            Err(e) if e.kind() == io::ErrorKind::NotFound => Tree::default(),
            Err(e) => return Err(e.into()),
        };
        let mut project = if joining {
            Tree::scan(root, tick)?
        } else {
            Tree::default()
        };
        let exclude =
            if joining && let Some(path) = repository::source(root)?.and_then(|s| s.exclude()) {
                let value = stamp(&path)?;
                project.add_rules(Path::new("/"), &path)?;
                Some(value)
            } else {
                None
            };
        let mut usage = Usage {
            allocated: Some(0),
            private: Some(0),
        };
        overhead(&dir, &mut usage)?;
        let mut before = images(&base, &original, start, &mut usage)?;
        let mut sources = BTreeMap::new();
        let history = journal::history(&dir, &mut before, &mut sources)?;
        let copy = images(&work, &current, start, &mut usage)?;
        let folder = images(root, &project, start, &mut Usage::default())?;
        let (git, git_changed) = git_images(&work, read(&dir.join("git"))?, &mut usage, start)?;
        let mut apart = Apart {
            bytes: current.bytes + git.values().map(|s| s.size).sum::<u64>(),
            omitted: origin.made.omitted,
            git_changed,
            private_bytes: usage.private,
            allocated_bytes: usage.allocated,
            ..Default::default()
        };
        let mut conflicts = vec![];
        let mut patch_budget = 2 << 20;
        let mut blocked = current.excluded.clone();
        let mut unsafe_links = BTreeSet::new();
        for path in BTreeSet::from_iter(original.links.keys().chain(current.links.keys())) {
            if original.links.get(path).map(|p| p.as_os_str())
                != current.links.get(path).map(|p| p.as_os_str())
            {
                apart.links.push(path.clone());
                // Refuse a route directly back to the original. Other new
                // links (including dangling ones) are reported and skipped.
                if current
                    .links
                    .get(path)
                    .is_some_and(|target| target.starts_with(root))
                {
                    unsafe_links.insert(path.clone());
                }
            }
        }
        blocked.extend(current.nested.iter().map(|dir| dir.join(".git")));
        let paths = BTreeSet::from_iter(before.keys().chain(copy.keys()));
        for path in paths {
            tick()?;
            let old = before.get(path);
            let new = copy.get(path);
            if old == new {
                continue;
            }
            if path.ancestors().any(|p| {
                current.links.contains_key(p)
                    || project.links.contains_key(p)
                    || original.links.contains_key(p)
            }) {
                if joining {
                    conflicts.push(path.clone());
                }
                blocked.insert(path.clone());
                continue;
            }
            if !original.accepts(path)
                || !current.accepts(path)
                || !project.accepts(path)
                || path.ancestors().any(|p| {
                    origin.omitted.contains(p)
                        || current.excluded.contains(p)
                        || project.excluded.contains(p)
                })
                || project.dirs.contains(path)
                || current.dirs.contains(path)
                || path
                    .ancestors()
                    .skip(1)
                    .any(|p| folder.contains_key(p) || before.contains_key(p))
            {
                blocked.insert(path.clone());
                continue;
            }
            if !origin.tracked.contains(path)
                && (original.ignored(path) || project.ignored(path) || current.ignored(path))
            {
                apart.ignored += 1;
                continue;
            }
            if joining && folder.get(path) == new {
                continue;
            }
            if joining && folder.get(path) != old {
                conflicts.push(path.clone())
            }
            let prior = sources
                .get(path)
                .cloned()
                .unwrap_or_else(|| base.join(path));
            let mut change = FileChange {
                path: path.clone(),
                new: old.is_none(),
                deleted: new.is_none(),
                added: 0,
                removed: 0,
                counted: false,
                in_repository: path
                    .ancestors()
                    .any(|p| origin.nested.contains(p) || project.nested.contains(p)),
                runs: launches(path, new.or(old).map_or(0, |s| s.mode)),
                patch: None,
            };
            if let (Some(a), Some(b)) = (lines(&prior, old), lines(&work.join(path), new)) {
                let diff = similar::TextDiff::configure()
                    .timeout(Duration::from_millis(100))
                    .diff_lines(&a, &b);
                for op in diff.ops() {
                    if op.tag() != similar::DiffTag::Equal {
                        change.added += op.new_range().len();
                        change.removed += op.old_range().len();
                    }
                }
                change.counted = true;
                if joining && a.len() + b.len() <= patch_budget.min(256 << 10) {
                    let patch = diff.unified_diff().to_string();
                    if patch.len() <= patch_budget && !patch.is_empty() {
                        patch_budget -= patch.len();
                        change.patch = Some(patch);
                    }
                }
            }
            apart.files.push(change);
        }
        apart.blocked = blocked.iter().cloned().collect();
        Ok(Preview {
            apart,
            joined: history > 0,
            conflicts,
            seen: Seen {
                joining,
                exclude,
                dir,
                copy,
                folder,
                git,
                history,
                unsafe_links,
                links: [current.links, project.links].map(|targets| {
                    targets
                        .into_iter()
                        .map(|(p, t)| (p, t.into_os_string()))
                        .collect()
                }),
                nested: [current.nested, project.nested],
                blocked,
            },
        })
    }
}
