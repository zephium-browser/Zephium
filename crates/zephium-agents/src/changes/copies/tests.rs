use super::*;
pub(super) fn project() -> (tempfile::TempDir, Shelf, PathBuf) {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().canonicalize().unwrap();
    let shelf = Shelf::open(&root.join("profile")).unwrap();
    let folder = root.join("project");
    fs::create_dir(&folder).unwrap();
    fs::write(folder.join(".gitignore"), ".env\n*.tmp\n").unwrap();
    fs::write(folder.join(".env"), "local").unwrap();
    fs::write(folder.join("Ångström"), "uncommitted").unwrap();
    (temp, shelf, folder)
}

#[test]
fn separate_even_when_the_program_removes_everything() {
    let (_temp, shelf, folder) = project();
    fs::create_dir_all(folder.join("nested/.git")).unwrap();
    fs::create_dir(folder.join("sub")).unwrap();
    fs::write(folder.join("sub/.git"), "gitdir: ../.git/modules/sub").unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(&folder, folder.join("outside")).unwrap();
    let made = shelf.make("a", &folder, |_| true).unwrap();
    assert!(made.omitted >= 2);
    let work = shelf.work("a").unwrap();
    assert!(work.join(".git/HEAD").exists());
    assert!(!work.join("outside").exists());
    for name in [".env", "Ångström"] {
        assert_eq!(
            fs::read(work.join(name)).unwrap(),
            fs::read(folder.join(name)).unwrap()
        );
        fs::write(work.join(name), "changed").unwrap();
    }
    fs::remove_dir_all(&work).unwrap();
    let preview = shelf.preview_discard("a").unwrap();
    assert_eq!(preview.apart.ignored, 1);
    assert_eq!(preview.apart.files.len(), 2);
    assert!(preview.apart.files.iter().all(|change| change.deleted));
    assert_eq!(fs::read(folder.join(".env")).unwrap(), b"local");
    assert_eq!(fs::read(folder.join("Ångström")).unwrap(), b"uncommitted");
    assert_eq!(
        fs::read(shelf.dir("a").unwrap().join("base/.env")).unwrap(),
        b"local"
    );
}

#[test]
fn cancellation_and_insufficient_room_leave_no_partial_copy() {
    let (_temp, shelf, folder) = project();
    assert_eq!(room(5_000_000_001, 2), Err(Error::Space));
    assert_eq!(
        shelf.make("a", &folder, |n| n < 1).unwrap_err(),
        Error::Cancelled
    );
    let free = std::cell::Cell::new(6_000_000_000);
    let result = shelf.make_with_space(
        "b",
        &folder,
        |n| {
            if n > 0 {
                free.set(4_999_999_999)
            }
            true
        },
        || Ok(free.get()),
    );
    assert_eq!(result.unwrap_err(), Error::Space);
    assert_eq!(fs::read(folder.join(".env")).unwrap(), b"local");
    assert_eq!(fs::read_dir(shelf.0).unwrap().count(), 0);
}

#[test]
fn three_sides_ignored_files_and_exact_undo() {
    let (_temp, shelf, folder) = project();
    shelf.make("a", &folder, |_| true).unwrap();
    let work = shelf.work("a").unwrap();
    fs::write(work.join(".git/config"), "[core]\nfsmonitor = bad\n").unwrap();
    fs::write(work.join(".git/hooks/pre-commit"), "exit 1").unwrap();
    fs::write(work.join(".gitattributes"), "* filter=bad diff=bad").unwrap();
    fs::write(work.join(".env"), "agent").unwrap();
    fs::write(folder.join(".env"), "edited").unwrap();
    fs::rename(work.join("Ångström"), work.join("renamed")).unwrap();
    fs::create_dir(work.join(".vscode")).unwrap();
    fs::write(work.join(".vscode/tasks.json"), "{}").unwrap();
    fs::write(work.join("package.json"), "{}").unwrap();
    let preview = shelf.preview_joining("a").unwrap();
    assert_eq!(preview.apart.ignored, 1);
    assert_eq!(preview.apart.files.iter().filter(|f| f.runs).count(), 3);
    assert!(preview.apart.git_changed);
    fs::write(folder.join("Ångström"), "person").unwrap();
    assert!(matches!(
        shelf.join("a", preview.seen),
        Err(Error::Changed(_))
    ));
    let conflict = shelf.preview_joining("a").unwrap();
    assert_eq!(conflict.conflicts.len(), 1);
    assert!(matches!(
        shelf.join("a", conflict.seen),
        Err(Error::Conflicts(_))
    ));
    assert!(!folder.join("renamed").exists());
    fs::write(folder.join("Ångström"), "uncommitted").unwrap();
    let preview = shelf.preview_joining("a").unwrap();
    shelf.join("a", preview.seen).unwrap();
    assert!(shelf.apart("a").unwrap().files.is_empty());
    assert_eq!(fs::read(folder.join(".env")).unwrap(), b"edited");
    assert_eq!(fs::read(folder.join("renamed")).unwrap(), b"uncommitted");
    assert!(!folder.join(".git").exists());
    fs::write(folder.join("renamed"), "person").unwrap();
    assert!(matches!(shelf.take_back("a"), Err(Error::Changed(_))));
    assert!(folder.join(".vscode/tasks.json").exists());
    fs::write(folder.join("renamed"), "uncommitted").unwrap();
    shelf.take_back("a").unwrap();
    assert_eq!(fs::read(folder.join("Ångström")).unwrap(), b"uncommitted");
    assert!(!folder.join(".vscode").exists());
}

#[test]
fn unsafe_names_and_a_changed_copy_are_refused() {
    for name in [
        "..",
        "con",
        "aux.rs",
        "LPT¹.exe",
        "d:stream",
        "git~1",
        "x ",
        ".GiT",
        ".git.",
        "../a",
        #[cfg(not(windows))]
        "a\\b",
    ] {
        assert!(tree::folded(Path::new(name)).is_err(), "{name}");
    }
    let (_temp, shelf, folder) = project();
    shelf.make("a", &folder, |_| true).unwrap();
    let work = shelf.work("a").unwrap();
    let seen = shelf.preview_joining("a").unwrap().seen;
    fs::write(work.join("new"), "one").unwrap();
    assert!(matches!(shelf.join("a", seen), Err(Error::Changed(_))));
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&folder, work.join("escape")).unwrap();
        let p = shelf.preview_joining("a").unwrap();
        assert!(matches!(shelf.join("a", p.seen), Err(Error::Unsafe(_))));
        assert!(!folder.join("new").exists());
    }
}

#[test]
#[ignore = "large filesystem exercise"]
fn fifty_thousand_files() {
    let (_temp, shelf, folder) = project();
    for i in 0..50_000 {
        fs::write(folder.join(i.to_string()), "a").unwrap();
    }
    let start = Instant::now();
    let made = shelf.make("many", &folder, |_| true).unwrap();
    eprintln!("{made:?} {:?}", start.elapsed());
    assert_eq!(made.files, 50_003);
    assert!(shelf.apart("many").unwrap().files.is_empty());
}

#[test]
fn closing_after_a_join_keeps_the_receipt() {
    let (_temp, shelf, folder) = project();
    shelf.make("a", &folder, |_| true).unwrap();
    let work = shelf.work("a").unwrap();
    fs::write(work.join("new"), "hello").unwrap();
    shelf
        .join("a", shelf.preview_joining("a").unwrap().seen)
        .unwrap();
    shelf
        .throw_away("a", shelf.preview_discard("a").unwrap().seen)
        .unwrap();
    assert!(!work.exists());
    assert!(shelf.copies().unwrap().is_empty());
    shelf.recover().unwrap();
    shelf.take_back("a").unwrap();
    assert!(!folder.join("new").exists());
}

#[test]
fn tracked_but_ignored_files_keep_the_uncommitted_version() {
    let (_temp, shelf, folder) = project();
    if !repository::prepare(&folder, &folder).unwrap().0 {
        return;
    }
    fs::write(folder.join("tracked.tmp"), "first").unwrap();
    repository::start(&folder, b"tracked.tmp\0".to_vec()).unwrap();
    let index = fs::read(folder.join(".git/index")).unwrap();
    fs::write(folder.join("tracked.tmp"), "uncommitted").unwrap();
    fs::write(folder.join("ignored.tmp"), "local").unwrap();
    fs::write(folder.join(".git/config"), "invalid config").unwrap();
    shelf.make("a", &folder, |_| true).unwrap();
    let work = shelf.work("a").unwrap();
    assert_eq!(fs::read(work.join("tracked.tmp")).unwrap(), b"uncommitted");
    fs::write(work.join("tracked.tmp"), "second").unwrap();
    fs::write(work.join("ignored.tmp"), "secret").unwrap();
    let preview = shelf.preview_joining("a").unwrap();
    assert_eq!(preview.apart.ignored, 1);
    assert_eq!(preview.apart.files.len(), 1);
    assert!(preview.apart.files[0]
        .patch
        .as_ref()
        .unwrap()
        .contains("-uncommitted"));
    shelf.join("a", preview.seen).unwrap();
    assert_eq!(fs::read(folder.join("tracked.tmp")).unwrap(), b"second");
    assert_eq!(fs::read(folder.join("ignored.tmp")).unwrap(), b"local");
    assert_eq!(fs::read(folder.join(".git/index")).unwrap(), index);
}

#[test]
fn an_ignored_directory_cannot_be_reopened_from_inside() {
    let (_temp, shelf, folder) = project();
    fs::create_dir(folder.join("private")).unwrap();
    fs::write(folder.join(".gitignore"), "private/\n").unwrap();
    fs::write(folder.join("private/.gitignore"), "!secret").unwrap();
    shelf.make("a", &folder, |_| true).unwrap();
    let work = shelf.work("a").unwrap();
    fs::write(work.join("private/secret"), "secret").unwrap();
    let preview = shelf.preview_joining("a").unwrap();
    assert_eq!(preview.apart.ignored, 1);
    assert!(preview.apart.files.is_empty());
}
