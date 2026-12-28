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
    std::os::unix::fs::symlink(folder.parent().unwrap(), folder.join("outside")).unwrap();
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
    if !repository::test_repository(&folder) {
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

#[test]
#[cfg(unix)]
fn package_links_stay_local_across_copy_join_and_undo() {
    use std::os::unix::fs::symlink;
    let (_temp, shelf, folder) = project();
    let module = "node_modules/.pnpm/tool@1/node_modules/tool";
    fs::create_dir_all(folder.join(module)).unwrap();
    fs::create_dir(folder.join("node_modules/.bin")).unwrap();
    fs::write(folder.join(module).join("cli"), "old").unwrap();
    symlink(
        ".pnpm/tool@1/node_modules/tool",
        folder.join("node_modules/tool"),
    )
    .unwrap();
    symlink("../tool/cli", folder.join("node_modules/.bin/tool")).unwrap();
    symlink(
        folder.join("node_modules/.bin/tool"),
        folder.join("absolute"),
    )
    .unwrap();
    symlink("..", folder.join("away")).unwrap();
    symlink("away/project", folder.join("back")).unwrap();
    symlink("away/profile", folder.join("escape")).unwrap();
    symlink("escape", folder.join("other")).unwrap();
    let made = shelf.make("a", &folder, |_| true).unwrap();
    assert_eq!(made.links, 3);
    assert_eq!(made.omitted, 4);
    let work = shelf.work("a").unwrap();
    assert_eq!(
        fs::read_link(work.join("node_modules/.bin/tool")).unwrap(),
        Path::new("../tool/cli")
    );
    assert!(fs::read_link(work.join("absolute")).unwrap().is_relative());
    for name in ["away", "escape", "other", "back"] {
        assert!(work.join(name).symlink_metadata().is_err());
    }
    fs::write(work.join("absolute"), "new").unwrap();
    assert_eq!(fs::read(folder.join("absolute")).unwrap(), b"old");
    fs::remove_file(work.join("absolute")).unwrap();
    symlink(".env", work.join("absolute")).unwrap();
    symlink(".env", work.join("new-link")).unwrap();
    let p = shelf.preview_joining("a").unwrap();
    assert_eq!(
        p.apart.links,
        vec![PathBuf::from("absolute"), "new-link".into()]
    );
    assert_eq!(p.apart.files.len(), 1);
    fs::remove_file(work.join("new-link")).unwrap();
    symlink("./.env", work.join("new-link")).unwrap();
    assert!(
        matches!(shelf.join("a",p.seen), Err(Error::Changed(paths)) if paths==[PathBuf::from("new-link")])
    );
    assert_eq!(fs::read(folder.join("absolute")).unwrap(), b"old");
    shelf
        .join("a", shelf.preview_joining("a").unwrap().seen)
        .unwrap();
    assert!(!folder.join("new-link").exists());
    assert_eq!(fs::read(folder.join("absolute")).unwrap(), b"new");
    shelf.take_back("a").unwrap();
    assert_eq!(fs::read(folder.join("absolute")).unwrap(), b"old");
}

#[test]
#[cfg(unix)]
fn a_link_replacing_a_directory_is_never_a_batch_of_deletions() {
    let (_temp, shelf, folder) = project();
    fs::create_dir(folder.join("src")).unwrap();
    fs::write(folder.join("src/main"), "keep").unwrap();
    shelf.make("a", &folder, |_| true).unwrap();
    let work = shelf.work("a").unwrap();
    fs::remove_dir_all(work.join("src")).unwrap();
    std::os::unix::fs::symlink(folder.join("src"), work.join("src")).unwrap();
    fs::write(work.join("other"), "new").unwrap();
    let p = shelf.preview_joining("a").unwrap();
    assert_eq!(p.conflicts, vec![PathBuf::from("src/main")]);
    assert!(matches!(shelf.join("a", p.seen), Err(Error::Conflicts(_))));
    assert_eq!(fs::read(folder.join("src/main")).unwrap(), b"keep");
    assert!(!folder.join("other").exists());
}

#[test]
fn nested_repository_and_submodule_keep_files_and_their_own_metadata() {
    let (_temp, shelf, folder) = project();
    fs::create_dir_all(folder.join("dep/.git")).unwrap();
    fs::create_dir(folder.join("sub")).unwrap();
    fs::write(folder.join("dep/.git/config"), "private").unwrap();
    fs::write(folder.join("sub/.git"), "gitdir: ../.git/modules/sub").unwrap();
    for dir in ["dep", "sub"] {
        fs::write(folder.join(dir).join("lib"), "old").unwrap();
    }
    shelf.make("a", &folder, |_| true).unwrap();
    let work = shelf.work("a").unwrap();
    for dir in ["dep", "sub"] {
        assert!(!work.join(dir).join(".git").exists());
        assert_eq!(fs::read(work.join(dir).join("lib")).unwrap(), b"old");
        fs::write(work.join(dir).join("lib"), "new").unwrap();
    }
    let p = shelf.preview_joining("a").unwrap();
    assert_eq!(p.apart.files.len(), 2);
    assert!(p.apart.files.iter().all(|f| f.in_repository));
    shelf.join("a", p.seen).unwrap();
    for dir in ["dep", "sub"] {
        assert_eq!(fs::read(folder.join(dir).join("lib")).unwrap(), b"new");
    }
    shelf.take_back("a").unwrap();
    for dir in ["dep", "sub"] {
        assert_eq!(fs::read(folder.join(dir).join("lib")).unwrap(), b"old");
    }
    assert_eq!(
        fs::read(folder.join("dep/.git/config")).unwrap(),
        b"private"
    );
    assert_eq!(
        fs::read(folder.join("sub/.git")).unwrap(),
        b"gitdir: ../.git/modules/sub"
    );
}

#[test]
#[cfg(unix)]
fn odd_names_only_block_their_own_changes() {
    use std::os::unix::net::UnixListener;
    let (_temp, shelf, folder) = project();
    let _socket = UnixListener::bind(folder.join("socket")).unwrap();
    let names = ["aux.js", "a~1", "x:y"];
    for name in names {
        fs::write(folder.join(name), "keep").unwrap();
    }
    fs::write(folder.join("Case"), "upper").unwrap();
    let sensitive = !folder.join("case").exists();
    if sensitive {
        fs::write(folder.join("case"), "lower").unwrap();
    }
    let made = shelf.make("a", &folder, |_| true).unwrap();
    assert!(made.left_out.contains(&"socket".into()));
    let work = shelf.work("a").unwrap();
    for name in names {
        assert_eq!(fs::read(work.join(name)).unwrap(), b"keep");
        fs::write(work.join(name), "changed").unwrap();
    }
    if sensitive {
        fs::write(work.join("case"), "changed").unwrap();
    }
    fs::write(work.join("ordinary"), "safe").unwrap();
    let p = shelf.preview_joining("a").unwrap();
    assert_eq!(p.apart.blocked.len(), 3 + usize::from(sensitive));
    shelf.join("a", p.seen).unwrap();
    assert!(folder.join("ordinary").exists());
    for name in names {
        assert_eq!(fs::read(folder.join(name)).unwrap(), b"keep");
    }
    shelf.take_back("a").unwrap();
    assert!(!folder.join("ordinary").exists());
}

fn git(root: &Path, args: &[&str]) -> String {
    use crate::changes::repository::git::{command, run};
    String::from_utf8(run(command(root).unwrap(), args, &[], 1 << 20).unwrap()).unwrap()
}

#[test]
fn copy_preserves_staged_and_working_bytes_before_the_first_commit() {
    if crate::changes::repository::git::program().is_err() {
        return;
    }
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().canonicalize().unwrap().join("Ångström project");
    let shelf = Shelf::open(&root.join("profile")).unwrap();
    for (value, staged) in [("true", "staged\n"), ("false", "staged\r\n")] {
        // Populate a normal repository independently of the private command
        // and its attributes. Override the runner's command-line default.
        let folder = root.join(value);
        fs::create_dir(&folder).unwrap();
        git(&folder, &["init", "--quiet", "--template="]);
        let config = format!("[core]\nautocrlf = {value}\n[private]\ntoken = local-only\n");
        fs::write(folder.join(".git/config"), &config).unwrap();
        let file = folder.join("notes");
        fs::write(&file, b"staged\r\n").unwrap();
        git(
            &folder,
            &[
                "-c",
                &format!("core.autocrlf={value}"),
                "add",
                "--",
                "notes",
            ],
        );
        let index = fs::read(folder.join(".git/index")).unwrap();
        fs::write(&file, b"working\r\n").unwrap();
        shelf.make(value, &folder, |_| true).unwrap();
        let work = shelf.work(value).unwrap();
        assert_eq!(git(&work, &["show", ":notes"]), staged);
        assert_eq!(fs::read(work.join("notes")).unwrap(), b"working\r\n");
        assert!(!fs::read_to_string(work.join(".git/config"))
            .unwrap()
            .contains("local-only"));
        assert_eq!(fs::read(folder.join(".git/index")).unwrap(), index);
        assert_eq!(
            fs::read_to_string(folder.join(".git/config")).unwrap(),
            config
        );
        assert_eq!(fs::read(&file).unwrap(), b"working\r\n");
    }
}

#[test]
fn linked_history_is_independent_and_has_no_local_secrets() {
    let (temp, shelf, folder) = project();
    if !repository::test_repository(&folder) {
        return;
    }
    fs::write(folder.join("tracked.tmp"), "first\n").unwrap();
    repository::start(&folder, b"tracked.tmp\0".to_vec()).unwrap();
    git(&folder, &["branch", "main"]);
    git(&folder, &["tag", "release"]);
    git(&folder, &["pack-refs", "--all"]);
    fs::write(folder.join("tracked.tmp"), "second\n").unwrap();
    repository::start(&folder, b"tracked.tmp\0".to_vec()).unwrap();
    let head = git(&folder, &["rev-parse", "HEAD"]);
    fs::write(folder.join("tracked.tmp"), "staged\n").unwrap();
    git(&folder, &["add", "-f", "tracked.tmp"]);
    fs::write(folder.join("tracked.tmp"), "actual\n").unwrap();
    let common = folder.with_file_name("common");
    fs::rename(folder.join(".git"), &common).unwrap();
    let admin = common.join("worktrees/feature");
    fs::create_dir_all(&admin).unwrap();
    for file in ["HEAD", "index"] {
        fs::rename(common.join(file), admin.join(file)).unwrap();
    }
    fs::write(common.join("HEAD"), "ref: refs/heads/main\n").unwrap();
    fs::write(folder.join(".git"), "gitdir: ../common/worktrees/feature\n").unwrap();
    fs::write(admin.join("commondir"), "../..\n").unwrap();
    fs::write(admin.join("gitdir"), folder.join(".git").to_str().unwrap()).unwrap();
    let secret = "https://user:example-password@invalid.example/project";
    fs::write(
        common.join("config"),
        format!("[remote \"origin\"]\nurl = {secret}\n[include]\npath = private\n"),
    )
    .unwrap();
    fs::write(common.join("hooks/post-checkout"), secret).unwrap();
    fs::write(admin.join("MERGE_HEAD"), &head).unwrap();
    fs::write(admin.join("MERGE_MSG"), secret).unwrap();
    fs::write(admin.join("FETCH_HEAD"), secret).unwrap();
    fs::create_dir_all(common.join("objects/info")).unwrap();
    fs::write(common.join("objects/info/alternates"), "").unwrap();
    let made = shelf.make("a", &folder, |_| true).unwrap();
    assert!(made.history && !made.shallow);
    let work = shelf.work("a").unwrap();
    assert!(work.join(".git").is_dir());
    for name in [
        "commondir",
        "MERGE_HEAD",
        "MERGE_MSG",
        "objects/info/alternates",
        "hooks/post-checkout",
        "FETCH_HEAD",
    ] {
        assert!(!work.join(".git").join(name).exists());
    }
    let repo = work.join(".git");
    for name in Tree::inventory(&repo, || Ok(())).unwrap().files.keys() {
        let bytes = fs::read(repo.join(name)).unwrap();
        assert!(!bytes.windows(secret.len()).any(|s| s == secret.as_bytes()));
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            assert_eq!(repo.join(name).metadata().unwrap().nlink(), 1);
        }
    }
    assert_eq!(git(&work, &["rev-parse", "HEAD"]), head);
    assert_eq!(git(&work, &["branch", "--show-current"]).trim(), "session");
    assert_eq!(git(&work, &["show", ":tracked.tmp"]), "staged\n");
    assert_eq!(git(&work, &["show", "release:tracked.tmp"]), "first\n");
    assert_eq!(git(&work, &["log", "--oneline"]).lines().count(), 2);
    assert!(git(&work, &["blame", "HEAD", "--", "tracked.tmp"]).contains("second"));
    assert!(git(&work, &["diff", "main"]).contains("+actual"));
    fs::write(work.join("tracked.tmp"), "agent\n").unwrap();
    repository::start(&work, b"tracked.tmp\0".to_vec()).unwrap();
    assert_eq!(git(&work, &["log", "--oneline"]).lines().count(), 3);
    assert_eq!(
        fs::read_to_string(common.join("refs/heads/session")).unwrap(),
        head
    );
    let p = shelf.preview_joining("a").unwrap();
    assert!(p.apart.git_changed);
    shelf.join("a", p.seen).unwrap();
    assert_eq!(fs::read(folder.join("tracked.tmp")).unwrap(), b"agent\n");
    shelf.take_back("a").unwrap();
    assert_eq!(fs::read(folder.join("tracked.tmp")).unwrap(), b"actual\n");
    let small = temp.path().canonicalize().unwrap().join("small");
    fs::create_dir(&small).unwrap();
    let mut made = Made::default();
    fs::remove_file(common.join("objects/info/alternates")).unwrap();
    repository::prepare(
        &small,
        repository::source(&folder).unwrap().as_ref(),
        &mut made,
        0,
        || Ok(()),
    )
    .unwrap();
    assert!(made.shallow);
    fs::rename(&common, folder.with_file_name("unavailable")).unwrap();
    assert_eq!(git(&small, &["show", "HEAD:tracked.tmp"]), "second\n");
    assert_eq!(git(&small, &["show", ":tracked.tmp"]), "staged\n");
    assert_eq!(git(&small, &["log", "--oneline"]).lines().count(), 1);
    assert_eq!(git(&work, &["log", "--oneline"]).lines().count(), 3);
}

#[cfg(target_os = "macos")]
#[test]
fn shared_blocks_only_count_when_overwritten() {
    let (_temp, shelf, folder) = project();
    let data = vec![42; 256 << 10];
    fs::write(folder.join("large"), &data).unwrap();
    let made = shelf.make("a", &folder, |_| true).unwrap();
    if made.cloned == 0 {
        return;
    }
    let first = shelf.apart("a").unwrap();
    assert!(first.allocated_bytes.unwrap() >= 2 * data.len() as u64);
    fs::write(shelf.work("a").unwrap().join("large"), vec![43; data.len()]).unwrap();
    let second = shelf.apart("a").unwrap();
    assert!(second.private_bytes.unwrap() >= first.private_bytes.unwrap() + data.len() as u64);
}

#[test]
fn an_unfinished_merge_keeps_the_working_text_without_an_unmerged_index() {
    use crate::changes::repository::git::{command, run};
    let (_temp, shelf, folder) = project();
    if !repository::test_repository(&folder) {
        return;
    }
    fs::write(folder.join("code"), "original").unwrap();
    repository::start(&folder, b"code\0".to_vec()).unwrap();
    let blob = git(&folder, &["rev-parse", "HEAD:code"]);
    let head = git(&folder, &["rev-parse", "HEAD"]);
    let index = format!(
        "0 {}\tcode\n100644 {} 2\tcode\n100644 {} 3\tcode\n",
        "0".repeat(40),
        blob.trim(),
        blob.trim()
    );
    run(
        command(&folder).unwrap(),
        &["update-index", "--index-info"],
        index.as_bytes(),
        4096,
    )
    .unwrap();
    fs::write(folder.join(".git/MERGE_HEAD"), &head).unwrap();
    fs::write(folder.join("code"), "resolution in progress").unwrap();
    let unresolved = git(&folder, &["ls-files", "-u"]);
    assert!(!unresolved.is_empty());
    shelf.make("a", &folder, |_| true).unwrap();
    let work = shelf.work("a").unwrap();
    assert!(git(&work, &["ls-files", "-u"]).is_empty());
    assert!(!work.join(".git/MERGE_HEAD").exists());
    assert_eq!(
        fs::read(work.join("code")).unwrap(),
        b"resolution in progress"
    );
    fs::write(work.join("code"), "resolved").unwrap();
    shelf
        .join("a", shelf.preview_joining("a").unwrap().seen)
        .unwrap();
    assert_eq!(fs::read(folder.join("code")).unwrap(), b"resolved");
    shelf.take_back("a").unwrap();
    assert_eq!(
        fs::read(folder.join("code")).unwrap(),
        b"resolution in progress"
    );
    assert_eq!(git(&folder, &["ls-files", "-u"]), unresolved);
    assert_eq!(
        fs::read_to_string(folder.join(".git/MERGE_HEAD")).unwrap(),
        head
    );
}

#[test]
fn a_case_only_rename_cannot_replace_the_original_on_join() {
    let (_temp, shelf, folder) = project();
    fs::write(folder.join("Case"), "upper").unwrap();
    shelf.make("a", &folder, |_| true).unwrap();
    let work = shelf.work("a").unwrap();
    fs::rename(work.join("Case"), work.join("hold")).unwrap();
    fs::rename(work.join("hold"), work.join("case")).unwrap();
    fs::write(work.join("case"), "lower").unwrap();
    fs::write(work.join("safe"), "ok").unwrap();
    let preview = shelf.preview_joining("a").unwrap();
    assert_eq!(preview.apart.blocked.len(), 2);
    shelf.join("a", preview.seen).unwrap();
    assert_eq!(fs::read(folder.join("Case")).unwrap(), b"upper");
    assert!(folder.join("safe").exists());
    shelf.take_back("a").unwrap();
    assert!(!folder.join("safe").exists());
}
