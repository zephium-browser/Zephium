//! Before and after images of text files the person selected. No path or
//! replacement text comes from the protocol. Call on the blocking pool.
pub mod copies;
pub mod repository;
use crate::bounds;
use std::{
    fs::OpenOptions,
    io::{self, Read, Write},
    path::{Component, Path, PathBuf},
    time::Duration,
};

const FILE: usize = 256 << 10;
const TOTAL: usize = 2 << 20;
pub struct Checkpoint(Vec<Snapshot>);
struct Snapshot {
    path: PathBuf,
    name: String,
    text: String,
}
pub struct Change {
    before: Snapshot,
    after: String,
}

fn open(path: &Path, limit: usize) -> io::Result<std::fs::File> {
    if !crate::process::local(path)
        || path.canonicalize()? != path
        || !path.symlink_metadata()?.is_file()
    {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.custom_flags(0x00200000);
    }
    let file = options.open(path)?;
    let meta = file.metadata()?;
    if !meta.is_file() || meta.len() > limit as u64 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if meta.nlink() != 1 || meta.mode() & 0o6000 != 0 {
            return Err(io::ErrorKind::InvalidInput.into());
        }
    }
    Ok(file)
}
fn read(path: &Path, limit: usize) -> io::Result<String> {
    let file = open(path, limit)?;
    let mut text = String::new();
    file.take((limit + 1) as u64).read_to_string(&mut text)?;
    if text.len() > limit || text.contains('\0') || path.canonicalize()? != path {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(text)
}
impl Checkpoint {
    /// The root is the admitted working directory. Paths are relative names
    /// from a trusted file selection, never an agent's list of changed files.
    pub fn capture(root: &Path, files: Vec<PathBuf>) -> io::Result<Self> {
        if files.is_empty()
            || files.len() > bounds::FILES
            || !crate::process::local(root)
            || root.parent().is_none()
        {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let root = root.canonicalize()?;
        let mut snapshots = Vec::new();
        let mut left = TOTAL;
        for file in files {
            let name = file.to_str().ok_or(io::ErrorKind::InvalidInput)?;
            if name.len() > 4096
                || name.contains(':')
                || name.chars().any(char::is_control)
                || file
                    .components()
                    .any(|c| !matches!(c,Component::Normal(n) if !n.eq_ignore_ascii_case(".git")))
            {
                return Err(io::ErrorKind::InvalidInput.into());
            }
            let path = root.join(&file);
            let text = read(&path, FILE.min(left))?;
            left -= text.len();
            snapshots.push(Snapshot {
                path,
                name: name.to_owned(),
                text,
            });
        }
        Ok(Self(snapshots))
    }

    pub fn finish(self) -> io::Result<Vec<Change>> {
        let mut left = TOTAL;
        let mut changes = vec![];
        for before in self.0 {
            let after = read(&before.path, FILE.min(left))?;
            left -= after.len();
            if before.text != after {
                changes.push(Change { before, after })
            }
        }
        Ok(changes)
    }
}
impl Change {
    pub fn name(&self) -> &str {
        &self.before.name
    }
    /// Compute only when the inspector opens this file.
    pub fn diff(&self) -> String {
        let diff = similar::TextDiff::configure()
            .timeout(Duration::from_millis(100))
            .diff_lines(&self.before.text, &self.after);
        let mut output = String::new();
        for group in diff.unified_diff().iter_hunks() {
            use std::fmt::Write;
            let _ = write!(output, "{group}");
            if output.len() > bounds::TURN_DIFF {
                break;
            }
        }
        bounds::cap(&output, bounds::TURN_DIFF)
    }
    /// Only after the person reviews this file. Refuse later edits and leave
    /// the original intact if saving the replacement fails.
    pub fn restore(&self) -> io::Result<()> {
        let path = &self.before.path;
        let parent = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
        if read(path, FILE)? != self.after {
            return Err(io::ErrorKind::AlreadyExists.into());
        }
        let permissions = path.metadata()?.permissions();
        if permissions.readonly() {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        let mut temp = tempfile::NamedTempFile::new_in(parent)?;
        temp.write_all(self.before.text.as_bytes())?;
        temp.as_file().set_permissions(permissions)?;
        temp.as_file().sync_all()?;
        if read(path, FILE)? != self.after {
            return Err(io::ErrorKind::AlreadyExists.into());
        }
        temp.persist(path).map_err(|e| e.error)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    #[test]
    fn restoration_never_consumes_a_later_edit() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("draft.txt");
        fs::write(&path, "before\n").unwrap();
        assert!(Checkpoint::capture(dir.path(), vec!["../draft.txt".into()]).is_err());
        let mark = Checkpoint::capture(dir.path(), vec!["draft.txt".into()]).unwrap();
        fs::write(&path, "after\n").unwrap();
        let change = mark.finish().unwrap().pop().unwrap();
        assert!(change.diff().contains("-before\n+after"));
        fs::write(&path, "later\n").unwrap();
        assert!(change.restore().is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "later\n");
        fs::write(&path, "after\n").unwrap();
        change.restore().unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "before\n");
    }
}
