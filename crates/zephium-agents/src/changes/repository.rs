//! Capture the working files as they actually are, including uncommitted edits.
//! Never invoke repository hooks, write Git's index or resolve paths from a patch.
use super::*;
mod git;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, Permissions},
    time::Instant,
};

#[derive(Debug, PartialEq, Eq)]
pub enum Refusal {
    Unsupported,
    Submodule,
    LargeFile,
    Changed,
    Unattributed,
    Save,
    Recovery(Vec<PathBuf>),
}
impl Refusal {
    pub fn reason(&self) -> &'static str {
        match self {
            Self::Submodule => "Submodules are left alone. Review their changes separately.",
            Self::LargeFile => "Large file pointers are left alone. Review the file separately.",
            Self::Unsupported => {
                "This folder can’t be restored exactly. Review individual files instead."
            }
            Self::Changed => "Files changed again. Review the current files before going back.",
            Self::Unattributed => {
                "Other edits were found during this turn. No files were restored."
            }
            Self::Save => "Could not save the changes. Check free space and file permissions.",
            Self::Recovery(_) => {
                "Another edit prevented rollback. Keep the saved copies and review them."
            }
        }
    }
}
#[derive(PartialEq, Eq)]
struct Image {
    bytes: Vec<u8>,
    permissions: Permissions,
}

pub struct Repository {
    root: PathBuf,
    snapshot: git::Snapshot,
    marker: PathBuf,
    head: String,
}
pub struct Undo {
    root: PathBuf,
    head: String,
    edits: Vec<Edit>,
    marker: PathBuf,
    _lease: Option<git::Lease>,
    pub skipped_submodules: bool,
    pub other_files: usize,
}
pub struct Edit {
    path: PathBuf,
    before: Option<Image>,
    after: Option<Image>,
}

fn image(path: &Path, limit: usize) -> io::Result<Image> {
    let mut file = super::open(path, limit)?;
    let permissions = file.metadata()?.permissions();
    let mut bytes = Vec::new();
    (&mut file)
        .take((limit + 1) as u64)
        .read_to_end(&mut bytes)?;
    if bytes.len() > limit || path.canonicalize()? != path {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(Image { bytes, permissions })
}

fn identity(root: &Path) -> io::Result<String> {
    let git = root.join(".git");
    let kind = git.symlink_metadata()?.file_type();
    if kind.is_dir() {
        read(&git.join("HEAD"), 4096)
    } else if kind.is_file() {
        // The pointer stays identical across a branch switch in a linked worktree.
        let pointer = read(&git, 4096)?;
        if let Some(dir) = pointer.strip_prefix("gitdir: ")
            && crate::process::local(&root.join(dir.trim_end()))
        {
            Ok(format!("{pointer}\0{}", git::linked_head(root)?))
        } else {
            Err(io::ErrorKind::InvalidData.into())
        }
    } else {
        Err(io::ErrorKind::InvalidData.into())
    }
}

/// Evidence can veto a restore. It is never a source of replacement bytes.
#[derive(Default)]
pub struct Reports {
    patches: BTreeMap<PathBuf, String>,
    bytes: usize,
    ambiguous: bool,
}
impl Reports {
    pub fn record(&mut self, file: &crate::FileDiff) {
        if self.ambiguous
            || file.path.len() > 4096
            || self.patches.len() >= bounds::FILES
            || file.diff.len() >= bounds::TEXT
            || self.bytes + file.diff.len() > bounds::TURN_DIFF
        {
            self.ambiguous = true;
            return;
        }
        self.bytes += file.diff.len();
        if self
            .patches
            .insert(file.path.clone().into(), file.diff.clone())
            .is_some()
        {
            self.ambiguous = true;
        }
    }
}

impl Repository {
    pub fn capture(folder: &Path) -> Result<Self, Refusal> {
        if !crate::process::local(folder) {
            return Err(Refusal::Unsupported);
        }
        let root = folder.canonicalize().map_err(|_| Refusal::Unsupported)?;
        let marker = root
            .ancestors()
            .find(|p| p.join(".git").symlink_metadata().is_ok())
            .ok_or(Refusal::Unsupported)?
            .to_owned();
        if marker.parent().is_none() {
            return Err(Refusal::Unsupported);
        }
        let head = identity(&marker).map_err(|_| Refusal::Unsupported)?;
        let snapshot = git::Snapshot::capture(&root).map_err(|_| Refusal::Unsupported)?;
        Ok(Self {
            root,
            head,
            marker,
            snapshot,
        })
    }
    pub fn finish(self, reported: &Reports) -> Result<Undo, Refusal> {
        if reported.ambiguous {
            return Err(Refusal::Unattributed);
        }
        let next = self.snapshot.next().map_err(|_| Refusal::Unsupported)?;
        if identity(&self.marker).as_ref().ok() != Some(&self.head) {
            return Err(Refusal::Changed);
        }
        let skipped_submodules = self.snapshot.submodules || next.submodules;
        let mut edits = vec![];
        let mut other_files = 0;
        let mut remaining = TOTAL;
        let mut seen = BTreeSet::new();
        for name in self.snapshot.entries.keys().chain(next.entries.keys()) {
            if !seen.insert(name) || self.snapshot.entries.get(name) == next.entries.get(name) {
                continue;
            }
            let path = self.root.join(name);
            let Some(patch) = reported
                .patches
                .get(name)
                .or_else(|| reported.patches.get(&path))
            else {
                other_files += 1;
                continue;
            };
            if self.snapshot.skipped.contains(name) || next.skipped.contains(name) {
                return Err(Refusal::Unsupported);
            }
            let before = self.snapshot.image(name)?;
            let after = next.image(name)?;
            for im in before.iter().chain(&after) {
                remaining = remaining
                    .checked_sub(im.bytes.len())
                    .ok_or(Refusal::Unsupported)?;
            }
            if edits.len() >= bounds::FILES
                || before.iter().chain(&after).any(|x| {
                    x.bytes.len() > FILE
                        || x.bytes.contains(&0)
                        || std::str::from_utf8(&x.bytes).is_err()
                        || x.permissions.readonly()
                })
                || matches!((&before,&after),(Some(a),Some(b)) if a.permissions!=b.permissions)
                || !path.parent().is_some_and(Path::is_dir)
            {
                return Err(Refusal::Unsupported);
            }
            let edit = Edit {
                path: name.to_owned(),
                before,
                after,
            };
            edit.check(&path)?;
            if !edit.matches(patch) {
                return Err(Refusal::Unattributed);
            }
            edits.push(edit);
        }
        if edits.len() != reported.patches.len() {
            if skipped_submodules
                && reported.patches.keys().any(|name| {
                    let name = name.strip_prefix(&self.root).unwrap_or(name);
                    self.snapshot
                        .skipped
                        .iter()
                        .chain(&next.skipped)
                        .any(|p| name.starts_with(p) && name != p)
                })
            {
                return Err(Refusal::Submodule);
            }
            return Err(Refusal::Unattributed);
        }
        if other_files > 0 && edits.is_empty() {
            return Err(Refusal::Unattributed);
        }
        Ok(Undo {
            _lease: self.snapshot.store.lease(),
            marker: self.marker,
            skipped_submodules,
            other_files,
            root: self.root,
            head: self.head,
            edits,
        })
    }
}
impl Edit {
    fn matches(&self, patch: &str) -> bool {
        let (old, new) = self.texts();
        let (old, new) = (old.unwrap_or_default(), new.unwrap_or_default());
        if old == new || patch.is_empty() {
            return false;
        }
        if crate::protocol::replacement(old, new) == patch {
            return true;
        }
        if self.before.is_none() && patch == new || self.after.is_none() && patch == old {
            return true;
        }
        // Providers may send a standard unified patch, including file labels.
        let Some(start) = patch.find("@@ -") else {
            return false;
        };
        let diff = similar::TextDiff::configure()
            .timeout(Duration::from_millis(25))
            .diff_lines(old, new);
        let mut actual = String::new();
        for group in diff.unified_diff().iter_hunks() {
            use std::fmt::Write;
            let _ = write!(actual, "{group}");
            if actual.len() > bounds::TEXT {
                return false;
            }
        }
        actual == patch[start..]
    }
    pub fn path(&self) -> &Path {
        &self.path
    }
    /// Full text on request, including the distinction between absent and empty.
    pub fn texts(&self) -> (Option<&str>, Option<&str>) {
        fn text(v: &Option<Image>) -> Option<&str> {
            std::str::from_utf8(&v.as_ref()?.bytes).ok()
        }
        (text(&self.before), text(&self.after))
    }
    fn check(&self, path: &Path) -> Result<(), Refusal> {
        let parent = path.parent().ok_or(Refusal::Unsupported)?;
        if parent.canonicalize().ok().as_deref() != Some(parent) {
            return Err(Refusal::Changed);
        }
        match &self.after {
            Some(data) if image(path, FILE).as_ref().ok() == Some(data) => Ok(()),
            None if path
                .symlink_metadata()
                .is_err_and(|e| e.kind() == io::ErrorKind::NotFound) =>
            {
                Ok(())
            }
            _ => Err(Refusal::Changed),
        }
    }
}

struct Pending<'a> {
    edit: &'a Edit,
    path: PathBuf,
    replacement: Option<tempfile::NamedTempFile>,
    backup: Option<tempfile::TempPath>,
    installed: bool,
}
impl Pending<'_> {
    fn apply(&mut self) -> Result<(), Refusal> {
        self.edit.check(&self.path)?;
        if let Some(after) = &self.edit.after {
            let backup =
                tempfile::NamedTempFile::new_in(self.path.parent().ok_or(Refusal::Unsupported)?)
                    .map_err(|_| Refusal::Save)?
                    .into_temp_path();
            fs::rename(&self.path, &backup).map_err(|_| Refusal::Save)?;
            self.backup = Some(backup);
            if self
                .backup
                .as_ref()
                .and_then(|p| image(p, FILE).ok())
                .as_ref()
                != Some(after)
            {
                return Err(Refusal::Changed);
            }
        }
        if let Some(file) = self.replacement.take() {
            file.persist_noclobber(&self.path)
                .map_err(|_| Refusal::Save)?;
            self.installed = true;
        }
        Ok(())
    }
    fn rollback(&mut self, failed: &mut Vec<PathBuf>) {
        if self.installed
            && (image(&self.path, FILE).ok() != self.edit.before
                || fs::remove_file(&self.path).is_err())
        {
            failed.push(self.path.clone());
        }
        if let Some(backup) = self.backup.take()
            && let Err(e) = backup.persist_noclobber(&self.path)
        {
            let path = e.path.to_path_buf();
            std::mem::forget(e.path);
            failed.push(path)
        }
    }
}
impl Undo {
    pub fn edits(&self) -> &[Edit] {
        &self.edits
    }
    /// Only after review of the entire list. Stage every replacement before
    /// moving any original. Never overwrite a file that raced the operation.
    pub fn restore(&self) -> Result<(), Refusal> {
        if identity(&self.marker).as_ref().ok() != Some(&self.head) {
            return Err(Refusal::Changed);
        }
        let mut batch = vec![];
        for edit in &self.edits {
            let path = self.root.join(&edit.path);
            edit.check(&path)?;
            let replacement = edit
                .before
                .as_ref()
                .map(|data| -> io::Result<_> {
                    let mut file = tempfile::NamedTempFile::new_in(
                        path.parent().ok_or(io::ErrorKind::InvalidInput)?,
                    )?;
                    file.write_all(&data.bytes)?;
                    file.as_file().set_permissions(data.permissions.clone())?;
                    file.as_file().sync_all()?;
                    Ok(file)
                })
                .transpose()
                .map_err(|_| Refusal::Save)?;
            batch.push(Pending {
                edit,
                path,
                replacement,
                backup: None,
                installed: false,
            })
        }
        for i in 0..batch.len() {
            if let Err(error) = batch[i].apply() {
                let mut failed = vec![];
                for op in batch[..=i].iter_mut().rev() {
                    op.rollback(&mut failed)
                }
                return Err(if failed.is_empty() {
                    error
                } else {
                    Refusal::Recovery(failed)
                });
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preflight_preserves_dirty_work_and_refuses_unrelated_or_later_edits() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        git::test_git(root, &["init", "--template=", "--quiet"]);
        fs::write(root.join("a"), "staged").unwrap();
        git::test_git(root, &["add", "a"]);
        let index = fs::read(root.join(".git/index")).unwrap();
        fs::write(root.join("a"), "dirty").unwrap();
        fs::write(root.join("b"), "old").unwrap();
        fs::write(root.join(".gitignore"), "target/\nnode_modules/\n").unwrap();
        fs::create_dir(root.join("target")).unwrap();
        fs::File::create(root.join("target/ignored"))
            .unwrap()
            .set_len(600 << 20)
            .unwrap();
        let first = Repository::capture(root).unwrap();
        let second = Repository::capture(root).unwrap();
        let mixed = Repository::capture(root).unwrap();
        fs::write(root.join("a"), "new").unwrap();
        fs::remove_file(root.join("b")).unwrap();
        fs::write(root.join("c"), "addition").unwrap();
        fs::write(root.join("mine"), "unrelated").unwrap();
        assert!(matches!(
            first.finish(&Reports::default()),
            Err(Refusal::Unattributed)
        ));
        let mut reports = Reports::default();
        for (path, old, new) in [
            ("a", "dirty", "new"),
            ("b", "old", ""),
            ("c", "", "addition"),
        ] {
            reports.record(&crate::protocol::file(
                path,
                crate::FileChangeKind::Update,
                crate::protocol::replacement(old, new),
            ));
        }
        fs::write(root.join("a"), "new and mine").unwrap();
        assert!(matches!(mixed.finish(&reports), Err(Refusal::Unattributed)));
        fs::write(root.join("a"), "new").unwrap();
        let undo = second.finish(&reports).unwrap();
        assert_eq!(undo.edits().len(), 3);
        fs::write(root.join("c"), "later").unwrap();
        assert_eq!(undo.restore(), Err(Refusal::Changed));
        assert_eq!(fs::read(root.join("a")).unwrap(), b"new");
        fs::write(root.join("c"), "addition").unwrap();
        undo.restore().unwrap();
        assert_eq!(fs::read(root.join("a")).unwrap(), b"dirty");
        assert_eq!(fs::read(root.join("b")).unwrap(), b"old");
        assert!(!root.join("c").exists());
        assert_eq!(fs::read(root.join(".git/index")).unwrap(), index);
        assert_eq!(fs::read(root.join("mine")).unwrap(), b"unrelated");
    }
}

#[cfg(test)]
mod projects {
    use super::*;
    fn report(name: &str, old: &str, new: &str) -> Reports {
        let mut reports = Reports::default();
        reports.record(&crate::protocol::file(
            name,
            crate::FileChangeKind::Update,
            crate::protocol::replacement(old, new),
        ));
        reports
    }
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    #[ignore = "measures cold and warm captures in a disposable local clone"]
    async fn project_cost() {
        let dir = tempfile::tempdir().unwrap();
        let source = Path::new(env!("CARGO_MANIFEST_DIR"))
            .ancestors()
            .nth(2)
            .unwrap();
        git::clone_project(dir.path(), source);
        let root = dir.path().join("project");
        let target = root.join("sample.txt");
        fs::write(&target, "before").unwrap();
        let mut held = Vec::new();
        let mut private = None;
        for i in 0..4 {
            let start = Instant::now();
            let repo = Repository::capture(&root).unwrap();
            let path = repo.snapshot.store.dir.path();
            assert_eq!(private.get_or_insert_with(|| path.to_owned()), path);
            let count = repo.snapshot.entries.len();
            let before = start.elapsed();
            fs::write(&target, "after").unwrap();
            let turn = repo
                .finish(&report("sample.txt", "before", "after"))
                .unwrap();
            let elapsed = start.elapsed();
            turn.restore().unwrap();
            eprintln!(
                "{count} files pass {i} before {before:?} after {:?} total {elapsed:?}",
                elapsed - before
            );
            held.push(turn);
        }
        let private = private.unwrap();
        drop(held);
        tokio::time::timeout(Duration::from_secs(10), async {
            while private.exists() {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .unwrap();
        git::test_git(
            &root,
            &[
                "worktree",
                "add",
                "--quiet",
                "--detach",
                "../linked",
                "HEAD",
            ],
        );
        let inside = dir.path().join("linked/crates/zephium-agents");
        fs::write(inside.join("sample"), "mine").unwrap();
        let repo = Repository::capture(&inside).unwrap();
        fs::write(inside.join("sample"), "ours").unwrap();
        repo.finish(&report("sample", "mine", "ours"))
            .unwrap()
            .restore()
            .unwrap();
        assert_eq!(fs::read(inside.join("sample")).unwrap(), b"mine");
    }
    #[test]
    fn no_filters_hooks_or_submodule_edits() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        git::test_git(root, &["init", "--quiet", "--template="]);
        git::test_git(root, &["config", "filter.external.clean", "touch ran"]);
        fs::write(
            root.join(".gitattributes"),
            "*.txt filter=external text eol=lf\n",
        )
        .unwrap();
        fs::create_dir(root.join("lib")).unwrap();
        fs::write(root.join("lib/keep"), "mine").unwrap();
        git::test_git(
            root,
            &[
                "update-index",
                "--add",
                "--cacheinfo",
                "160000,aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa,lib",
            ],
        );
        fs::write(root.join("sample.txt"), "before\r\n").unwrap();
        let repo = Repository::capture(root).unwrap();
        fs::write(root.join("sample.txt"), "after\r\n").unwrap();
        let turn = repo
            .finish(&report("sample.txt", "before\r\n", "after\r\n"))
            .unwrap();
        assert!(turn.skipped_submodules);
        turn.restore().unwrap();
        assert_eq!(fs::read(root.join("sample.txt")).unwrap(), b"before\r\n");
        assert!(!root.join("ran").exists());
        assert_eq!(fs::read(root.join("lib/keep")).unwrap(), b"mine");
        let ptr = "version https://git-lfs.github.com/spec/v1\noid sha256:0000\n";
        fs::write(root.join("large"), ptr).unwrap();
        let repo = Repository::capture(root).unwrap();
        fs::write(root.join("large"), "new").unwrap();
        assert!(matches!(
            repo.finish(&report("large", ptr, "new")),
            Err(Refusal::LargeFile)
        ));
    }
}
