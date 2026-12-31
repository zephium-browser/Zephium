//! Which branch a folder is on, read from the files of its repository. No
//! program is run for it, so nothing the folder says can start one.
use crate::{bounds::cap, Known};
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
};

fn small(path: &Path) -> Option<String> {
    // Only a plain file: a pipe of this name would be waited on for ever.
    if !fs::metadata(path).ok()?.is_file() {
        return None;
    }
    let mut text = String::new();
    let file = fs::File::open(path).ok()?;
    file.take(4096).read_to_string(&mut text).ok()?;
    Some(text)
}

pub(crate) fn told(folder: &Path) -> Known {
    let found = folder.ancestors().find_map(|at| {
        let kept = at.join(".git");
        if kept.is_dir() {
            return Some(kept);
        }
        // A work tree or a submodule says where it is kept.
        let words = small(&kept)?;
        let named = PathBuf::from(words.strip_prefix("gitdir:")?.trim());
        Some(at.join(named))
    });
    let head = found.and_then(|kept| small(&kept.join("HEAD")));
    let branch = head.as_deref().and_then(|head| {
        let name = head.trim().strip_prefix("ref: refs/heads/")?;
        let plain = !name.chars().any(char::is_control);
        (plain && !name.is_empty()).then(|| cap(name, 256))
    });
    Known::Folder {
        repository: head.is_some(),
        branch,
    }
}

#[test]
fn a_branch_is_read_and_a_strange_one_is_not() {
    let dir = tempfile::tempdir().unwrap();
    let is = |repository, branch: Option<&str>| {
        assert_eq!(
            told(dir.path()),
            Known::Folder {
                repository,
                branch: branch.map(str::to_owned)
            }
        );
    };
    fs::write(dir.path().join(".git"), "nonsense").unwrap();
    is(false, None);
    fs::write(dir.path().join(".git"), "gitdir: kept").unwrap();
    fs::create_dir(dir.path().join("kept")).unwrap();
    fs::write(dir.path().join("kept/HEAD"), "0123456789\n").unwrap();
    is(true, None);
    fs::write(dir.path().join("kept/HEAD"), "ref: refs/heads/side/one\n").unwrap();
    is(true, Some("side/one"));
}
