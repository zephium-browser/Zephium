//! Resolve against the inventory, never by opening a target supplied by the
//! project. Even a chain that steps out and then returns must not be copied.
use super::*;

fn resolve(tree: &Tree, root: &Path, name: &Path) -> Option<PathBuf> {
    let mut here = PathBuf::new();
    let mut next: Vec<_> = name.components().rev().collect();
    let mut hops = 0;
    while let Some(part) = next.pop() {
        match part {
            Component::CurDir => continue,
            Component::ParentDir if here.pop() => continue,
            Component::Normal(n) => here.push(n),
            _ => return None,
        }
        if let Some(target) = tree.links.get(&here) {
            hops += 1;
            if hops > 40 || next.len() > 512 {
                return None;
            }
            let target = if target.is_absolute() {
                here.clear();
                target.strip_prefix(root).ok()?
            } else {
                here.pop();
                target.as_path()
            };
            next.extend(target.components().rev());
        } else if tree.excluded.contains(&here)
            || !(tree.dirs.contains(&here) || next.is_empty() && tree.files.contains_key(&here))
        {
            return None;
        }
    }
    Some(here)
}

fn create(target: &Path, path: &Path, directory: bool) -> io::Result<()> {
    #[cfg(unix)]
    {
        let _ = directory;
        std::os::unix::fs::symlink(target, path)
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::{symlink_dir, symlink_file};
        if directory {
            symlink_dir(target, path)
        } else {
            symlink_file(target, path)
        }
    }
}

pub(super) fn copy(
    tree: &Tree,
    source: &Path,
    base: &Path,
    work: &Path,
    omitted: &mut BTreeSet<PathBuf>,
    mut tick: impl FnMut() -> Result<()>,
) -> Result<usize> {
    let mut kept = BTreeSet::new();
    for (name, target) in &tree.links {
        tick()?;
        if name.ancestors().any(|p| omitted.contains(p)) {
            omitted.insert(name.clone());
            continue;
        }
        let Some(end) = resolve(tree, source, name).filter(|p| !omitted.contains(p)) else {
            omitted.insert(name.clone());
            continue;
        };
        let relative;
        let value = if target.is_absolute() {
            let mut path = PathBuf::new();
            for _ in name.components().skip(1) {
                path.push("..");
            }
            path.push(&end);
            if path.as_os_str().is_empty() {
                path.push(".");
            }
            relative = path;
            &relative
        } else {
            target
        };
        let directory = end.as_os_str().is_empty() || tree.dirs.contains(&end);
        let saved = base.join(name);
        let dest = work.join(name);
        if create(value, &saved, directory).is_err() {
            omitted.insert(name.clone());
            continue;
        }
        if create(value, &dest, directory).is_err() {
            remove(&saved)?;
            omitted.insert(name.clone());
            continue;
        }
        kept.insert(name.clone());
    }
    // A dependent link can be missing on Windows (privilege or copy limit).
    for name in &kept {
        tick()?;
        if !work
            .join(name)
            .canonicalize()
            .is_ok_and(|p| p.starts_with(work))
        {
            remove(&work.join(name))?;
            remove(&base.join(name))?;
            omitted.insert(name.clone());
        }
    }
    Ok(kept.difference(omitted).count())
}

fn remove(path: &Path) -> io::Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::fs::FileTypeExt;
        if path.symlink_metadata()?.file_type().is_symlink_dir() {
            return fs::remove_dir(path);
        }
    }
    fs::remove_file(path)
}
