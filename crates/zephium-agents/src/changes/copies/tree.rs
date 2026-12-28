use super::*;
use ignore::gitignore::{Gitignore, GitignoreBuilder};
use std::io::Read;
use unicode_normalization::UnicodeNormalization;

pub(super) fn folded(path: &Path) -> Result<String> {
    let raw = path.to_str().ok_or(Error::Invalid)?;
    let invisible = |c: char| {
        c.is_control()
            || matches!(c,'\u{200b}'..='\u{200f}'|'\u{202a}'..='\u{202e}'|'\u{2060}'..='\u{206f}'|'\u{feff}')
    };
    if raw.len() > 4096 || raw.is_empty() || raw.chars().any(invisible) {
        return Err(Error::Unsafe(path.into()));
    }
    for part in path.components() {
        let Component::Normal(name) = part else {
            return Err(Error::Unsafe(path.into()));
        };
        let name = name
            .to_str()
            .ok_or(Error::Invalid)?
            .nfkc()
            .collect::<String>()
            .to_lowercase();
        let stem = name.split('.').next().unwrap_or("").trim_end();
        if name.ends_with(['.', ' '])
            || name.contains([':', '\\', '/', '?', '*', '"', '<', '>', '|'])
            || name == ".git"
            || stem.starts_with("git~")
            || name.starts_with(".git~")
            || name
                .split_once('~')
                .is_some_and(|(_, tail)| tail.starts_with(|c: char| c.is_ascii_digit()))
            || matches!(stem, "con" | "prn" | "aux" | "nul" | "conin$" | "conout$")
            || (stem.starts_with("com") || stem.starts_with("lpt"))
                && stem.len() == 4
                && stem.as_bytes()[3].is_ascii_digit()
        {
            return Err(Error::Unsafe(path.into()));
        }
    }
    Ok(raw.nfkc().collect::<String>().to_uppercase().to_lowercase())
}

#[derive(Default)]
pub(super) struct Tree {
    pub files: BTreeMap<PathBuf, u64>,
    pub dirs: BTreeSet<PathBuf>,
    pub links: BTreeMap<PathBuf, PathBuf>,
    pub nested: BTreeSet<PathBuf>,
    pub excluded: BTreeSet<PathBuf>,
    pub bytes: u64,
    #[cfg(target_os = "macos")]
    pub read_only_dirs: Vec<PathBuf>,
    pub rules: BTreeMap<PathBuf, Gitignore>,
    names: BTreeMap<String, PathBuf>,
    collisions: BTreeSet<String>,
    rules_bytes: usize,
}

impl Tree {
    pub fn scan(root: &Path, tick: impl FnMut() -> Result<()>) -> Result<Self> {
        Self::walk(root, tick, true)
    }

    pub fn inventory(root: &Path, tick: impl FnMut() -> Result<()>) -> Result<Self> {
        Self::walk(root, tick, false)
    }

    fn walk(root: &Path, mut tick: impl FnMut() -> Result<()>, review: bool) -> Result<Self> {
        let mut tree = Self::default();
        let mut names_bytes = 0;
        let mut count = 0;
        let mut next = vec![PathBuf::new()];
        while let Some(dir) = next.pop() {
            let here = root.join(&dir);
            disk::check_dir(&here)?;
            if !dir.as_os_str().is_empty()
                && ["HEAD", "objects", "refs"]
                    .iter()
                    .all(|n| here.join(n).symlink_metadata().is_ok())
            {
                tree.excluded.insert(dir);
                continue;
            }
            for entry in fs::read_dir(&here)? {
                tick()?;
                let entry = entry?;
                let name = entry.file_name();
                if name.eq_ignore_ascii_case(".git") {
                    if !dir.as_os_str().is_empty() {
                        tree.nested.insert(dir.clone());
                    } else if name != ".git" {
                        tree.excluded.insert(dir.join(name));
                    }
                    continue;
                }
                let path = dir.join(name);
                count += 1;
                names_bytes += path.as_os_str().len();
                if names_bytes > 32 << 20 || count > 500_000 || path.components().count() > 128 {
                    return Err(Error::Limit);
                }
                if path.to_str().is_none() {
                    tree.excluded
                        .insert(PathBuf::from(path.to_string_lossy().as_ref()));
                    continue;
                }
                #[cfg(windows)]
                if !review && folded(&path).is_err() {
                    tree.excluded.insert(path);
                    continue;
                }
                if review
                    && let Ok(key) = folded(&path)
                    && tree.names.insert(key.clone(), path.clone()).is_some()
                {
                    tree.collisions.insert(key);
                }
                let meta = entry.metadata()?;
                if disk::link(&meta) {
                    if let Ok(target) = fs::read_link(entry.path())
                        && target.to_str().is_some()
                        && target.as_os_str().len() <= 4096
                    {
                        names_bytes += target.as_os_str().len();
                        tree.links.insert(path, target);
                    } else {
                        tree.excluded.insert(path);
                    }
                } else if meta.is_dir() {
                    #[cfg(target_os = "macos")]
                    if meta.permissions().readonly() {
                        tree.read_only_dirs.push(path.clone());
                    }
                    tree.dirs.insert(path.clone());
                    next.push(path);
                } else if meta.is_file() {
                    tree.bytes = tree.bytes.checked_add(meta.len()).ok_or(Error::Limit)?;
                    if (review || cfg!(windows)) && path.ends_with(".gitignore") {
                        tree.add_rules(&dir, &entry.path())?;
                    }
                    tree.files.insert(path, meta.len());
                } else {
                    tree.excluded.insert(path);
                }
            }
        }
        Ok(tree)
    }

    pub fn add_rules(&mut self, dir: &Path, path: &Path) -> Result<()> {
        let mut text = String::new();
        disk::regular(path)?
            .take(1 << 20)
            .read_to_string(&mut text)?;
        self.rules_bytes += text.len();
        if text.len() >= 1 << 20 || self.rules_bytes > 4 << 20 {
            return Err(Error::Limit);
        }
        let mut b = GitignoreBuilder::new("");
        b.case_insensitive(true).map_err(|_| Error::Invalid)?;
        for line in text.lines() {
            b.add_line(None, line).map_err(|_| Error::Invalid)?;
        }
        self.rules
            .insert(dir.into(), b.build().map_err(|_| Error::Invalid)?);
        Ok(())
    }

    pub fn ignored(&self, path: &Path) -> bool {
        // A negation inside an excluded directory cannot reopen a file in it.
        // Match each component against the nearest applicable rule first.
        for entry in path.ancestors().take_while(|p| !p.as_os_str().is_empty()) {
            let directory = entry != path;
            let nearest = entry.ancestors().skip(1).find_map(|dir| {
                let ignore = self.rules.get(dir)?;
                let matched = ignore.matched(entry.strip_prefix(dir).ok()?, directory);
                (!matched.is_none()).then(|| matched.is_ignore())
            });
            if nearest.unwrap_or_else(|| {
                self.rules
                    .get(Path::new("/"))
                    .is_some_and(|g| g.matched(entry, directory).is_ignore())
            }) {
                return true;
            }
        }
        false
    }

    pub fn accepts(&self, path: &Path) -> bool {
        path.ancestors()
            .take_while(|p| !p.as_os_str().is_empty())
            .all(|p| {
                folded(p).is_ok_and(|key| {
                    !self.collisions.contains(&key)
                        && self.names.get(&key).is_none_or(|other| other == p)
                })
            })
    }
}
