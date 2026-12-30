//! An unpublished transaction can simply be dropped. A pending one always
//! rolls back. Renaming it to a numbered receipt is the commit point.
//! Undo moves that receipt back to pending, using the same restart path.
use super::*;
use compare::{stamp, Images, Stamp};
use std::io::Read;

#[derive(Serialize, Deserialize)]
struct Edit {
    path: PathBuf,
    old: Option<Stamp>,
    new: Option<Stamp>,
}
#[derive(Serialize, Deserialize)]
struct Plan {
    changes: Vec<Edit>,
    created: BTreeSet<PathBuf>,
    nonce: String,
}

fn receipt(dir: &Path, n: usize) -> PathBuf {
    dir.join(format!("joined-{n}"))
}

pub(super) fn history(
    dir: &Path,
    images: &mut Images,
    sources: &mut BTreeMap<PathBuf, PathBuf>,
) -> Result<usize> {
    if dir.join("pending").try_exists()? {
        return Err(Error::Recovery);
    }
    for n in 0..1024 {
        let at = receipt(dir, n);
        if !at.try_exists()? {
            return Ok(n);
        }
        let plan: Plan = read(&at.join("plan"))?;
        for (i, e) in plan.changes.into_iter().enumerate() {
            tree::folded(&e.path)?;
            if let Some(new) = e.new {
                sources.insert(e.path.clone(), at.join(format!("new-{i}")));
                images.insert(e.path, new);
            } else {
                images.remove(&e.path);
                sources.remove(&e.path);
            }
        }
    }
    Err(Error::Limit)
}

fn parents(root: &Path, path: &Path) -> Result<BTreeSet<PathBuf>> {
    tree::folded(path)?;
    disk::check_dir(root)?;
    let mut missing = BTreeSet::new();
    for dir in path
        .ancestors()
        .skip(1)
        .filter(|p| !p.as_os_str().is_empty())
    {
        let here = root.join(dir);
        match here.symlink_metadata() {
            Ok(_) => {
                disk::check_dir(&here)?;
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                missing.insert(dir.to_owned());
            }
            Err(e) => return Err(e.into()),
        }
    }
    Ok(missing)
}

fn at(root: &Path, path: &Path) -> Result<Option<Stamp>> {
    if !parents(root, path)?.is_empty() {
        return Ok(None);
    }
    let file = root.join(path);
    match file.symlink_metadata() {
        Ok(_) => stamp(&file).map(Some),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

fn leaf(path: &Path) -> Result<&str> {
    path.file_name()
        .and_then(|n| n.to_str())
        .ok_or(Error::Invalid)
}

fn save(root: &Path, path: &Path, file: &Path, expected: &Stamp) -> Result<()> {
    let source = disk::regular(&root.join(path))?;
    let parent = disk::Parent::open(file.parent().ok_or(Error::Invalid)?)?;
    let mut out = parent.create(leaf(file)?)?;
    io::copy(&mut source.take(expected.size + 1), &mut out)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        out.set_permissions(fs::Permissions::from_mode(expected.mode))?;
    }
    #[cfg(windows)]
    out.set_permissions(source_permissions(expected, &out)?)?;
    out.sync_all()?;
    if &stamp(file)? != expected {
        return Err(Error::Changed(vec![path.into()]));
    }
    Ok(())
}

#[cfg(windows)]
fn source_permissions(expected: &Stamp, out: &File) -> Result<fs::Permissions> {
    let mut p = out.metadata()?.permissions();
    if expected.mode == 0o444 {
        p.set_readonly(true)
    }
    Ok(p)
}

impl Plan {
    fn stage(preview: &Preview, root: &Path, staging: &Path) -> Result<Self> {
        let mut plan = Self {
            changes: vec![],
            created: BTreeSet::new(),
            nonce: uuid::Uuid::new_v4().to_string(),
        };
        let work = preview.seen.dir.join("work");
        for (i, change) in preview.apart.files.iter().enumerate() {
            let path = &change.path;
            plan.created.extend(parents(root, path)?);
            let old = preview.seen.folder.get(path).cloned();
            let new = preview.seen.copy.get(path).cloned();
            if let Some(s) = &old {
                save(root, path, &staging.join(format!("old-{i}")), s)?
            }
            if let Some(s) = &new {
                save(&work, path, &staging.join(format!("new-{i}")), s)?
            }
            plan.changes.push(Edit {
                path: path.clone(),
                old,
                new,
            });
        }
        write(&staging.join("plan"), &plan)?;
        disk::sync_dir(staging)?;
        Ok(plan)
    }

    fn install(&self, root: &Path, pending: &Path, i: usize, back: bool) -> Result<()> {
        let edit = &self.changes[i];
        let path = &edit.path;
        let (from, to, label) = if back {
            (&edit.new, &edit.old, "old")
        } else {
            (&edit.old, &edit.new, "new")
        };
        let now = at(root, path)?;
        let dest = root.join(path);
        let parent = dest.parent().ok_or(Error::Invalid)?;
        let nonce = uuid::Uuid::parse_str(&self.nonce).map_err(|_| Error::Invalid)?;
        let name = format!(".zephium-{nonce}-{i}");
        let temp = parent.join(&name);
        if back && temp.symlink_metadata().is_ok() {
            disk::check_dir(parent)?;
            disk::Parent::open(parent)?.remove(&name, false)?;
        }
        if back && &now == to {
            return Ok(());
        }
        if &now != from {
            return Err(Error::Changed(vec![path.clone()]));
        }
        for dir in parents(root, path)? {
            if !self.created.contains(&dir) {
                return Err(Error::Changed(vec![dir]));
            }
            let here = root.join(dir);
            let above = here.parent().ok_or(Error::Invalid)?;
            disk::check_dir(above)?;
            disk::Parent::open(above)?.mkdir(leaf(&here)?)?;
        }
        let target = disk::Parent::open(parent)?;
        if let Some(s) = to {
            save(pending, Path::new(&format!("{label}-{i}")), &temp, s)?;
        }
        if &at(root, path)? != from {
            return Err(Error::Changed(vec![path.clone()]));
        }
        if to.is_none() {
            target.remove(leaf(path)?, false)?;
        } else {
            target.publish(&name, leaf(path)?, from.is_some())?;
        }
        target.sync()
    }
}

fn rollback(dir: &Path, root: &Path) -> Result<()> {
    let pending = dir.join("pending");
    let plan: Plan = read(&pending.join("plan"))?;
    let mut failed = false;
    for i in (0..plan.changes.len()).rev() {
        failed |= plan.install(root, &pending, i, true).is_err();
    }
    if failed {
        return Err(Error::Recovery);
    }
    for path in plan.created.iter().rev() {
        tree::folded(path)?;
        if parents(root, path)?.is_empty() {
            let dir = root.join(path);
            let parent = disk::Parent::open(dir.parent().ok_or(Error::Invalid)?)?;
            let _ = parent.remove(leaf(path)?, true);
        }
    }
    retire(dir, &pending)
}

fn retire(parent: &Path, path: &Path) -> Result<()> {
    let trash = parent.join(format!(".retired-{}", uuid::Uuid::new_v4()));
    disk::publish(path, &trash)?;
    disk::sync_dir(parent)?;
    fs::remove_dir_all(trash)?;
    Ok(())
}

fn clear_archive(dir: &Path) -> Result<()> {
    for part in ["work", "base"] {
        let at = dir.join(part);
        if at.try_exists()? {
            fs::remove_dir_all(at)?
        }
    }
    for part in ["git", "exclude"] {
        let at = dir.join(part);
        if at.try_exists()? {
            fs::remove_file(at)?
        }
    }
    Ok(())
}

// Release the advisory lock even when a concurrent fork briefly retains
// another descriptor for this open file before exec.
struct Writer(File);
impl Drop for Writer {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

impl Shelf {
    fn lock(&self) -> Result<Writer> {
        let file = fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(self.0.join(".writer"))?;
        file.try_lock().map_err(|_| Error::Busy)?;
        Ok(Writer(file))
    }

    pub fn join(&self, key: &str, seen: Seen) -> Result<Apart> {
        let _lock = self.lock()?;
        let preview = self.preview_joining(key)?;
        seen.check(&preview.seen)?;
        if !preview.conflicts.is_empty() {
            return Err(Error::Conflicts(preview.conflicts));
        }
        if let Some(path) = preview.seen.unsafe_links.first() {
            return Err(Error::Unsafe(path.clone()));
        }
        if preview.apart.files.is_empty() {
            return Ok(preview.apart);
        }
        if seen.history >= 1023 {
            return Err(Error::Limit);
        }
        let dir = &seen.dir;
        let origin: Origin = read(&dir.join("origin"))?;
        let root = &origin.folder;
        let stage = tempfile::Builder::new()
            .prefix(".staging-")
            .tempdir_in(dir)?;
        let plan = Plan::stage(&preview, root, stage.path())?;
        seen.check(&self.preview_joining(key)?.seen)?;
        let pending = dir.join("pending");
        disk::publish(stage.path(), &pending)?;
        disk::sync_dir(dir)?;
        let apply = || {
            for i in 0..plan.changes.len() {
                plan.install(root, &pending, i, false)?;
            }
            disk::publish(&pending, &receipt(dir, seen.history))?;
            Ok(())
        };
        if let Err(e) = apply() {
            if pending.try_exists()? {
                rollback(dir, root)?;
            }
            return Err(e);
        }
        disk::sync_dir(dir)?;
        Ok(preview.apart)
    }

    pub fn take_back(&self, key: &str) -> Result<()> {
        let _lock = self.lock()?;
        let mut dir = self.dir(key)?;
        let archived = !dir.try_exists()?;
        if archived {
            dir = self.0.join(format!("undo-{key}"));
        }
        disk::check_dir(&dir)?;
        let origin: Origin = read(&dir.join("origin"))?;
        let count = history(&dir, &mut Images::new(), &mut BTreeMap::new())?;
        let last = receipt(&dir, count.checked_sub(1).ok_or(Error::Invalid)?);
        let plan: Plan = read(&last.join("plan"))?;
        let mut changed = vec![];
        for e in plan.changes {
            if at(&origin.folder, &e.path)? != e.new {
                changed.push(e.path)
            }
        }
        if !changed.is_empty() {
            return Err(Error::Changed(changed));
        }
        disk::publish(&last, &dir.join("pending"))?;
        disk::sync_dir(&dir)?;
        rollback(&dir, &origin.folder)?;
        if archived && count == 1 {
            retire(&self.0, &dir)?
        }
        Ok(())
    }

    pub fn throw_away(&self, key: &str, seen: Seen) -> Result<()> {
        let _lock = self.lock()?;
        seen.check(&self.preview_discard(key)?.seen)?;
        if seen.history == 0 {
            return retire(&self.0, &self.dir(key)?);
        }
        // Receipts outlive the session directory. A crash here leaves only
        // redundant work/base data, removed the next time we open the shelf.
        let archive = self.0.join(format!("undo-{key}"));
        disk::publish(&seen.dir, &archive)?;
        clear_archive(&archive)
    }

    /// What was brought in from a copy that is gone can still be taken back,
    /// under another name, while a new copy stands where the old one was.
    pub fn set_aside(&self, key: &str, to: &str) -> Result<bool> {
        let _lock = self.lock()?;
        let named =
            |key: &str| Ok::<_, Error>((self.dir(key)?, self.0.join(format!("undo-{key}"))));
        let ((_, from), (copy, to)) = (named(key)?, named(to)?);
        if !from.try_exists()? {
            return Ok(false);
        }
        if copy.try_exists()? || to.try_exists()? {
            return Err(Error::Invalid);
        }
        disk::publish(&from, &to)?;
        disk::sync_dir(&self.0)?;
        Ok(true)
    }

    pub fn recover(&self) -> Result<Vec<String>> {
        let _lock = self.lock()?;
        let mut trouble = vec![];
        for item in fs::read_dir(&self.0)? {
            let entry = item?;
            let path = entry.path();
            let name = entry.file_name();
            let name = name.to_str().ok_or(Error::Invalid)?;
            if name.starts_with(".making-") || name.starts_with(".retired-") {
                fs::remove_dir_all(path)?;
            } else if let Some(key) = name
                .strip_prefix("copy-")
                .or_else(|| name.strip_prefix("undo-"))
            {
                disk::check_dir(&path)?;
                if name.starts_with("undo-") {
                    clear_archive(&path)?;
                }
                for child in fs::read_dir(&path)? {
                    let child = child?;
                    if child
                        .file_name()
                        .to_str()
                        .is_some_and(|n| n.starts_with(".staging-") || n.starts_with(".retired-"))
                    {
                        fs::remove_dir_all(child.path())?;
                    }
                }
                if path.join("pending").try_exists()? {
                    let result = read::<Origin>(&path.join("origin"))
                        .and_then(|o| rollback(&path, &o.folder));
                    if result.is_err() {
                        trouble.push(key.to_owned())
                    }
                }
            }
        }
        Ok(trouble)
    }

    pub fn copies(&self) -> Result<Vec<Listing>> {
        let mut rows = vec![];
        for item in fs::read_dir(&self.0)? {
            let entry = item?;
            let name = entry.file_name();
            let Some(key) = name.to_str().and_then(|s| s.strip_prefix("copy-")) else {
                continue;
            };
            let origin: Origin = read(&self.dir(key)?.join("origin"))?;
            rows.push(Listing {
                key: key.to_owned(),
                folder: origin.folder,
                made: origin.made,
                contents: self.apart(key),
            });
        }
        Ok(rows)
    }
}

pub struct Listing {
    pub key: String,
    pub folder: PathBuf,
    pub made: Made,
    pub contents: Result<Apart>,
}

#[cfg(test)]
mod tests {
    use super::*;
    const CASE: &str = "changes::copies::journal::tests::interrupted_writer";

    #[test]
    fn interrupted_writer() {
        let Some(root) = std::env::var_os("ZEPHIUM_INTERRUPTED_COPY") else {
            return;
        };
        let root = PathBuf::from(root);
        let shelf = Shelf::open(&root.join("profile")).unwrap();
        let folder = root.join("project");
        let (phase, index) = std::env::var("ZEPHIUM_COPY_STEP")
            .unwrap()
            .split_once('-')
            .map(|(a, b)| (a.to_owned(), b.parse::<usize>().unwrap()))
            .unwrap();
        if phase == "make" {
            shelf
                .make("partial", &folder, |done| {
                    if done == index {
                        std::process::exit(77)
                    }
                    true
                })
                .unwrap();
        } else {
            let preview = shelf.preview_joining("a").unwrap();
            let pending = preview.seen.dir.join("pending");
            let stage = tempfile::Builder::new()
                .prefix(".staging-")
                .tempdir_in(&preview.seen.dir)
                .unwrap();
            let plan = Plan::stage(&preview, &folder, stage.path()).unwrap();
            if phase == "stage" {
                std::process::exit(77)
            }
            disk::publish(stage.path(), &pending).unwrap();
            for i in 0..index {
                plan.install(&folder, &pending, i, false).unwrap()
            }
            if phase == "commit" {
                disk::publish(&pending, &receipt(&preview.seen.dir, 0)).unwrap();
            }
        }
        // Exit with no unwinding, including the temporary directory guard.
        std::process::exit(77)
    }

    #[test]
    fn restart_rolls_back_every_prefix_of_a_multi_file_write() {
        let (temp, shelf, folder) = super::super::tests::project();
        let interrupt = |step: &str| {
            let status = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", CASE])
                .env(
                    "ZEPHIUM_INTERRUPTED_COPY",
                    temp.path().canonicalize().unwrap(),
                )
                .env("ZEPHIUM_COPY_STEP", step)
                .status()
                .unwrap();
            assert_eq!(status.code(), Some(77));
            assert!(shelf.recover().unwrap().is_empty());
        };
        for step in ["make-0", "make-1", "make-2", "make-3"] {
            interrupt(step);
            assert!(shelf.copies().unwrap().is_empty());
            assert!(!fs::read_dir(&shelf.0).unwrap().any(|e| e
                .unwrap()
                .file_name()
                .to_string_lossy()
                .starts_with(".making-")));
        }
        shelf.make("a", &folder, |_| true).unwrap();
        let work = shelf.work("a").unwrap();
        fs::remove_file(work.join("Ångström")).unwrap();
        fs::write(work.join(".gitignore"), "*.tmp\n").unwrap();
        fs::create_dir_all(work.join("a/b")).unwrap();
        fs::write(work.join("a/b/c"), "new").unwrap();
        for step in ["stage-0", "join-0", "join-1", "join-2", "join-3"] {
            interrupt(step);
            assert_eq!(fs::read(folder.join("Ångström")).unwrap(), b"uncommitted");
            assert_eq!(
                fs::read(folder.join(".gitignore")).unwrap(),
                b".env\n*.tmp\n"
            );
            assert!(!folder.join("a").exists());
        }
        interrupt("commit-3");
        assert_eq!(fs::read(folder.join("a/b/c")).unwrap(), b"new");
        shelf.take_back("a").unwrap();
        assert_eq!(fs::read(folder.join("Ångström")).unwrap(), b"uncommitted");
    }
}
