use super::*;
use sha2::{Digest, Sha256};
use std::io::Read;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub(super) struct Stamp {
    pub hash: [u8; 32],
    pub mode: u32,
    pub size: u64,
}

pub(super) fn stamp(path: &Path) -> Result<Stamp> {
    let mut file = disk::regular(path)?;
    let m = file.metadata()?;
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
fn images(root: &Path, tree: &Tree, start: Instant) -> Result<Images> {
    let mut files = Images::new();
    if tree.bytes > 64 << 30 {
        return Err(Error::Limit);
    }
    for path in tree.files.keys() {
        if start.elapsed() > Duration::from_secs(180) {
            return Err(Error::Limit);
        }
        files.insert(path.clone(), stamp(&root.join(path))?);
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
    /// A bounded unified diff for a person's review, never sent to the agent.
    pub patch: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct Apart {
    pub files: Vec<FileChange>,
    pub ignored: usize,
    pub omitted: usize,
    pub blocked: Vec<PathBuf>,
    pub bytes: u64,
    pub git_changed: bool,
}

#[derive(Debug, Clone)]
pub struct Preview {
    pub apart: Apart,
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

pub(super) fn git_images(work: &Path) -> Result<Images> {
    let git = work.join(".git");
    if !git.try_exists()? {
        return Ok(Images::new());
    }
    let tree = Tree::scan(&git, || Ok(()))?;
    if !tree.excluded.is_empty() {
        return Err(Error::Unsafe(".git".into()));
    }
    images(&git, &tree, Instant::now())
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
        let exclude_path = root.join(".git/info/exclude");
        let exclude = if joining
            && disk::check_dir(&root.join(".git")).is_ok()
            && disk::check_dir(&root.join(".git/info")).is_ok()
            && exclude_path.try_exists()?
        {
            let value = stamp(&exclude_path)?;
            project.add_rules(Path::new("/"), &exclude_path)?;
            Some(value)
        } else {
            None
        };
        current.compatible(&original)?;
        current.compatible(&project)?;
        original.compatible(&project)?;
        let mut before = images(&base, &original, start)?;
        let mut sources = BTreeMap::new();
        let history = journal::history(&dir, &mut before, &mut sources)?;
        let copy = images(&work, &current, start)?;
        let folder = images(root, &project, start)?;
        let git = git_images(&work)?;
        let mut apart = Apart {
            bytes: current.bytes + git.values().map(|s| s.size).sum::<u64>(),
            omitted: origin.made.omitted,
            git_changed: git != read::<Images>(&dir.join("git"))?,
            ..Default::default()
        };
        let mut conflicts = vec![];
        let mut patch_budget = 2 << 20;
        let mut blocked = current.excluded.clone();
        let paths = BTreeSet::from_iter(before.keys().chain(copy.keys()));
        for path in paths {
            tick()?;
            let old = before.get(path);
            let new = copy.get(path);
            if old == new {
                continue;
            }
            if path.ancestors().any(|p| {
                origin.omitted.contains(p)
                    || current.excluded.contains(p)
                    || project.excluded.contains(p)
            }) || project.dirs.contains(path)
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
            conflicts,
            seen: Seen {
                joining,
                exclude,
                dir,
                copy,
                folder,
                git,
                history,
                blocked,
            },
        })
    }
}
