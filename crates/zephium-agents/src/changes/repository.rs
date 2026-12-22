//! Capture the working files as they actually are, including uncommitted edits.
//! Never invoke repository hooks, use Git's index or resolve paths from a patch.
use super::*;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, Permissions},
    time::Instant,
};

#[derive(Debug, PartialEq, Eq)]
pub enum Refusal {
    Unsupported,
    Changed,
    Unattributed,
    Save,
    Recovery(Vec<PathBuf>),
}
impl Refusal {
    pub fn reason(&self) -> &'static str {
        match self {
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
type Files = BTreeMap<PathBuf, Image>;
pub struct Repository {
    root: PathBuf,
    files: Files,
    directories: BTreeSet<PathBuf>,
    head: String,
}
pub struct Undo {
    root: PathBuf,
    head: String,
    edits: Vec<Edit>,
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
        // Linked worktrees store a pointer. Never follow it outside the folder.
        let pointer = read(&git, 4096)?;
        if pointer.starts_with("gitdir: ") {
            Ok(pointer)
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
        Self::scan(folder).map_err(|_| Refusal::Unsupported)
    }
    fn scan(folder: &Path) -> io::Result<Self> {
        let invalid = io::ErrorKind::InvalidInput;
        if !crate::process::local(folder) {
            return Err(invalid.into());
        }
        let root = folder.canonicalize()?;
        if root.parent().is_none() {
            return Err(invalid.into());
        }
        let head = identity(&root)?;
        let mut directories = BTreeSet::new();
        let mut files = Files::new();
        let mut dirs = vec![root.clone()];
        let mut left = 16 << 20;
        let mut count = 0;
        let deadline = Instant::now() + Duration::from_secs(5);
        while let Some(dir) = dirs.pop() {
            if dir.canonicalize()? != dir {
                return Err(invalid.into());
            }
            for entry in fs::read_dir(dir)? {
                count += 1;
                if count > 8192 || Instant::now() > deadline {
                    return Err(invalid.into());
                }
                let entry = entry?;
                let path = entry.path();
                if path == root.join(".git") {
                    continue;
                }
                let leaf = entry.file_name();
                let name = leaf.to_str().ok_or(invalid)?;
                if name.eq_ignore_ascii_case(".git")
                    || name.contains(':')
                    || name.chars().any(char::is_control)
                    || path.as_os_str().len() > 4096
                {
                    return Err(invalid.into());
                }
                let kind = entry.file_type()?;
                if kind.is_dir() {
                    directories.insert(path.clone());
                    dirs.push(path);
                    continue;
                }
                if !kind.is_file() {
                    return Err(invalid.into());
                }
                let data = image(&path, left.min(4 << 20))?;
                left -= data.bytes.len();
                files.insert(path, data);
            }
        }
        Ok(Self {
            root,
            files,
            head,
            directories,
        })
    }
    /// Reported paths can only exclude changes from consideration. Every path
    /// actually used below was discovered independently on disk.
    pub fn finish(mut self, reported: &Reports) -> Result<Undo, Refusal> {
        let mut next = Self::capture(&self.root)?;
        if self.head != next.head || self.directories != next.directories {
            return Err(Refusal::Changed);
        }
        let paths: BTreeSet<_> = self
            .files
            .keys()
            .chain(next.files.keys())
            .cloned()
            .collect();
        let mut edits = vec![];
        for path in paths {
            let before = self.files.remove(&path);
            let after = next.files.remove(&path);
            if before == after {
                continue;
            }
            let name = path
                .strip_prefix(&self.root)
                .map_err(|_| Refusal::Unsupported)?;
            if reported.ambiguous {
                return Err(Refusal::Unattributed);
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
            let patch = reported
                .patches
                .get(name)
                .or_else(|| reported.patches.get(&path))
                .ok_or(Refusal::Unattributed)?;
            if !edit.matches(patch) {
                return Err(Refusal::Unattributed);
            }
            edits.push(edit);
        }
        Ok(Undo {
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
        if identity(&self.root).as_ref().ok() != Some(&self.head) {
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
        fs::create_dir(root.join(".git")).unwrap();
        for (name, data) in [
            (".git/HEAD", "ref: refs/heads/test"),
            (".git/index", "staged"),
            ("a", "dirty"),
            ("b", "old"),
        ] {
            fs::write(root.join(name), data).unwrap()
        }
        let first = Repository::capture(root).unwrap();
        let second = Repository::capture(root).unwrap();
        let mixed = Repository::capture(root).unwrap();
        fs::write(root.join("a"), "new").unwrap();
        fs::remove_file(root.join("b")).unwrap();
        fs::write(root.join("c"), "addition").unwrap();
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
        assert_eq!(fs::read(root.join(".git/index")).unwrap(), b"staged");
    }
}
