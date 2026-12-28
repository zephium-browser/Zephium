//! What a program that keeps its commands in a box may read: the system, the
//! tools it works with, the project, and what lies in the folder for
//! temporary files that everybody here can read. What else people keep, on
//! this disk or another, waits for a yes. Nothing opened here is known to
//! hold a key: of a tool's folder only the part it runs from is named.

use crate::{setup, *};
use std::{
    collections::{BTreeMap, BTreeSet},
    env, fs,
    path::{Path, PathBuf},
};

/// The box by the way a session works.
pub(crate) const WRITES: &str = "zephium-writes";
pub(crate) const READS: &str = "zephium-reads";
const OPEN: &str = ":danger-full-access";

const SYSTEM: [&str; 9] = [
    "/Applications",
    "/Library",
    "/System",
    "/bin",
    "/dev",
    "/nix",
    "/private/etc",
    "/private/var/db",
    "/sbin",
];
const TOOLS: [&str; 37] = [
    ".asdf/installs",
    ".asdf/shims",
    ".bun/bin",
    ".bun/install",
    ".cargo/bin",
    ".cargo/env",
    ".cargo/git",
    ".cargo/registry",
    ".codex/skills",
    ".config/git/attributes",
    ".config/git/config",
    ".config/git/ignore",
    ".deno/bin",
    ".gitconfig",
    ".gitignore",
    ".gitignore_global",
    ".gradle/caches",
    ".gradle/wrapper",
    ".local/bin",
    ".local/share/fnm",
    ".local/share/mise/installs",
    ".local/share/mise/shims",
    ".local/share/pnpm",
    ".local/share/uv",
    ".m2/repository",
    ".npm/_cacache",
    ".nvm",
    ".pyenv",
    ".rbenv",
    ".rustup",
    ".sdkman/candidates",
    ".volta",
    "Library/Caches/Homebrew",
    "Library/Caches/pnpm",
    "Library/pnpm",
    "go/bin",
    "go/pkg",
];

/// The system's programs and those that were added to them, without the data
/// some keep beside them.
fn programs() -> Vec<PathBuf> {
    let within = |dir: &Path| {
        let all = fs::read_dir(dir).into_iter().flatten().flatten();
        let all = all.map(|e| e.path());
        all.filter(|p| !p.ends_with("var") && !p.ends_with("usr/local"))
            .collect::<Vec<_>>()
    };
    let mut all: Vec<_> = SYSTEM.iter().map(PathBuf::from).collect();
    all.extend(["run", "select"].map(|p| Path::new("/private/var").join(p)));
    all.extend(
        ["/usr", "/usr/local"]
            .iter()
            .flat_map(|p| within(Path::new(p))),
    );
    all.extend(within(Path::new("/opt")).iter().flat_map(|p| within(p)));
    all
}

type Rules = BTreeMap<String, toml::Value>;

fn real(path: &Path) -> Option<PathBuf> {
    fs::canonicalize(path).ok()
}

/// The person's folder and those around it are never opened as a whole.
fn wide(path: &Path, home: &Path) -> bool {
    home.starts_with(path)
}

/// The place a file named `.git` stands for.
fn named_in(mark: &Path) -> Option<PathBuf> {
    let words = fs::read_to_string(mark).ok().filter(|w| w.len() < 8192)?;
    let place = words.strip_prefix("gitdir:")?.trim();
    real(&mark.parent()?.join(place))
}

/// Ways from the project to what can only be read in it.
type Kept = BTreeSet<PathBuf>;

/// So many folders of a project are looked through.
const FOLDERS: usize = 500_000;

/// What Git runs without asking lies in every repository, so all that are in
/// this folder can only be read, by their way from it. A repository can also
/// have its place under another name, and a file that stands for it.
fn repositories(folder: &Path, most: usize) -> Kept {
    let mut kept = Kept::new();
    let mut left = most;
    let (below, _) = looked(folder, &mut kept);
    for child in below {
        let mut next = vec![child.clone()];
        while let Some(dir) = next.pop() {
            if left == 0 {
                // What nobody looked through is not written to either.
                kept.insert(child);
                break;
            }
            left -= 1;
            let (below, bare) = looked(&dir, &mut kept);
            if bare {
                kept.insert(dir);
            } else {
                next.extend(below);
            }
        }
    }
    let own = kept.iter().filter_map(|p| p.strip_prefix(folder).ok());
    own.filter(|p| !p.as_os_str().is_empty())
        .map(plain)
        .collect()
}

/// The same for a session, before its box is made.
pub(crate) fn kept(folder: &Path) -> Kept {
    real(folder).map_or_else(Kept::new, |f| repositories(&f, FOLDERS))
}

/// The folders in this one, and whether it is itself what Git keeps.
fn looked(dir: &Path, kept: &mut Kept) -> (Vec<PathBuf>, bool) {
    let Ok(entries) = fs::read_dir(dir) else {
        kept.insert(dir.to_owned());
        return (vec![], false);
    };
    let (mut below, mut parts) = (vec![], 0);
    for entry in entries.flatten() {
        let (name, path) = (entry.file_name(), entry.path());
        if name.eq_ignore_ascii_case(".git") {
            let place = named_in(&path).or_else(|| real(&path));
            let shared = place.as_ref().and_then(|p| {
                let named = fs::read_to_string(p.join("commondir")).ok()?;
                real(&p.join(named.trim()))
            });
            kept.extend(place.into_iter().chain(shared).chain([path]));
            continue;
        }
        parts += usize::from(["HEAD", "objects", "refs"].iter().any(|p| name == *p));
        if entry.file_type().is_ok_and(|t| t.is_dir()) {
            below.push(path);
        }
    }
    (below, parts == 3)
}

/// The program takes some letters for a pattern, and those cannot be opened.
fn pattern(path: &Path) -> bool {
    path.to_str()
        .is_none_or(|p| p.contains(['*', '?', '[', ']']))
}

/// The nearest folder around it that can be named.
fn plain(path: &Path) -> PathBuf {
    let up = path.ancestors().find(|p| !pattern(p));
    up.filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."))
        .to_owned()
}

/// Where Git keeps what belongs to this folder, if that is not inside of it.
fn git(folder: &Path) -> Vec<PathBuf> {
    let Some(top) = folder.ancestors().find(|p| p.join(".git").exists()) else {
        return vec![];
    };
    let mark = top.join(".git");
    let mut all = vec![top.to_owned()];
    // A file here names another place. It counts only if that place knows of
    // this folder too, so that nobody opens a place by naming it.
    let Some(place) = named_in(&mark) else {
        return all;
    };
    let back = fs::read_to_string(place.join("gitdir")).ok();
    let knows = back.and_then(|b| real(&place.join(b.trim()))) == real(&mark);
    let part = |up: &&Path| place.starts_with(up.join(".git/modules"));
    if knows && real(&mark).is_some() {
        let shared = fs::read_to_string(place.join("commondir")).unwrap_or_default();
        let shared = real(&place.join(shared.trim()));
        all.extend(shared.filter(|s| place.starts_with(s.join("worktrees"))));
    } else if top.ancestors().skip(1).any(|up| part(&up)) {
        all.push(place);
    }
    all
}

/// Where this computer keeps the person's temporary files, whatever a program
/// was told of its own.
fn shared_temp() -> Option<PathBuf> {
    use std::os::unix::ffi::OsStringExt;
    let mut name = vec![0u8; libc::PATH_MAX as usize];
    // It writes at most as much as it is told there is room for.
    let len = unsafe {
        libc::confstr(
            libc::_CS_DARWIN_USER_TEMP_DIR,
            name.as_mut_ptr().cast(),
            name.len(),
        )
    };
    if len == 0 || len > name.len() {
        return None;
    }
    name.truncate(len - 1);
    Some(std::ffi::OsString::from_vec(name).into())
}

fn places(spec: &StartSpec, home: &Path, path: &[PathBuf]) -> Vec<PathBuf> {
    let mut all: Vec<_> = TOOLS.iter().map(|t| home.join(t)).collect();
    let runs = |p: &&PathBuf| {
        let name = p.file_name().and_then(|n| n.to_str());
        name.is_some_and(|n| ["bin", "sbin", "shims"].contains(&n))
    };
    all.extend(path.iter().filter(runs).cloned());
    if spec.copy_of.is_none() {
        all.extend(git(&spec.folder));
    }
    all.push(spec.attachments_dir.clone());
    all.extend(spec.mcp.as_ref().map(|m| m.program.clone()));
    if spec.own_setup {
        all.extend([".codex/plugins", ".agents/skills"].map(|p| home.join(p)));
    }
    let mut all: Vec<_> = all.iter().filter_map(|p| real(p)).collect();
    all.retain(|p| !wide(p, home));
    all
}

fn rules(
    spec: &StartSpec,
    home: &Path,
    path: &[PathBuf],
    kept: &Kept,
    writes: bool,
) -> Result<Rules, Failure> {
    let mut rules = Rules::new();
    let mut set = |path: &Path, access: &str| {
        if let Some(path) = path.to_str().filter(|_| !pattern(path)) {
            rules.insert(path.into(), access.into());
        }
    };
    // Nothing is expressly closed: what is could not be opened by a yes either.
    set(Path::new(":minimal"), "read");
    // Its own basics would let it write there.
    if spec.copy_of.is_none() {
        set(Path::new(":slash_tmp"), "read");
    }
    for place in programs().iter().filter_map(|p| real(p)) {
        set(&place, "read");
    }
    // Without this every call of a developer tool looks for it anew, for seconds.
    let found = shared_temp().and_then(|t| real(&t.join("xcrun_db")));
    for place in places(spec, home, path).iter().chain(&found) {
        set(place, "read");
    }
    if let Some(original) = &spec.copy_of {
        let private = spec
            .folder
            .parent()
            .and_then(Path::parent)
            .ok_or(Failure::Storage)?;
        if pattern(original) || pattern(private) || pattern(&spec.folder) {
            return Err(Failure::Storage);
        }
        rules.retain(|name, _| {
            let p = Path::new(name);
            ![original.as_path(), private]
                .iter()
                .any(|d| p.starts_with(d) || d.starts_with(p))
        });
        rules.insert(original.to_string_lossy().into_owned(), "deny".into());
        let session = spec.folder.parent().ok_or(Failure::Storage)?;
        for part in [
            "base",
            "origin",
            "exclude",
            "git",
            "pending",
            "joined-*",
            ".staging-*",
        ] {
            rules.insert(
                session.join(part).to_string_lossy().into_owned(),
                "deny".into(),
            );
        }
    }
    let mut own = Rules::new();
    own.insert(".".into(), if writes { "write" } else { "read" }.into());
    for kept in [".agents", ".codex", ".git"] {
        own.insert(kept.into(), "read".into());
    }
    for place in kept.iter().filter(|_| writes) {
        let place = place.to_str().ok_or(Failure::Storage)?;
        own.insert(place.into(), "read".into());
    }
    if spec.copy_of.is_some() && writes {
        own.insert(".git".into(), "write".into());
        for path in [
            ".git/config",
            ".git/config.worktree",
            ".git/hooks",
            ".git/info",
            ".git/objects/info",
            ".git/commondir",
            ".git/modules",
            ".git/worktrees",
        ] {
            own.insert(path.into(), "read".into());
        }
    }
    rules.insert(
        ":workspace_roots".into(),
        toml::Value::try_from(own).expect("words"),
    );
    if writes {
        rules.insert(":tmpdir".into(), "write".into());
    }
    Ok(rules)
}

/// Both boxes, as the program is told of them when it starts.
pub(crate) fn boxes(spec: &StartSpec, kept: &Kept) -> Result<Vec<String>, Failure> {
    let home = env::home_dir()
        .and_then(|h| real(&h))
        .ok_or(Failure::Storage)?;
    let path: Vec<_> = env::split_paths(&env::var_os("PATH").unwrap_or_default()).collect();
    setup::own_temp(spec)?;
    let each = [(WRITES, true), (READS, false)];
    let each = each.map(|(name, writes)| {
        let rules = rules(spec, &home, &path, kept, writes)?;
        let set = toml::Table::from_iter([(
            "filesystem".to_owned(),
            toml::Value::try_from(rules).map_err(|_| Failure::Protocol)?,
        )]);
        Ok(format!("permissions.{name}={}", toml::Value::Table(set)))
    });
    // It does not start with boxes and none named as the usual one.
    let mut args = vec!["-c".into(), format!("default_permissions={READS:?}")];
    for set in each {
        args.extend(["-c".to_owned(), set?]);
    }
    Ok(args)
}

/// The box for a way of working.
pub(crate) fn named(sandbox: &str) -> &'static str {
    match sandbox {
        "workspace-write" => WRITES,
        "read-only" => READS,
        _ => OPEN,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(folder: &Path, own: &Path) -> StartSpec {
        StartSpec {
            id: SessionId(ulid::Ulid::new()),
            provider: Provider::Codex,
            folder: folder.into(),
            launch: Launch::New { prompt: None },
            model: None,
            effort: None,
            mode: ModeId("ask".into()),
            mcp: None,
            own_setup: false,
            place: Default::default(),
            copy_of: None,
            attachments_dir: own.into(),
            group_record: None,
        }
    }

    #[test]
    fn people_stay_closed_and_nobody_opens_a_place_by_naming_it() {
        let root = tempfile::tempdir().unwrap();
        let root = real(root.path()).unwrap();
        let make = |path: &str| {
            fs::create_dir_all(root.join(path)).unwrap();
            root.join(path)
        };
        let home = make("home");
        let (folder, own) = (make("home/code/copy"), make("home/own"));
        make("home/.cargo/bin");
        fs::write(home.join(".cargo/credentials.toml"), "").unwrap();
        // A folder that names the person's own.
        let secret = make("home/diary");
        fs::write(folder.join(".git"), format!("gitdir: {}", secret.display())).unwrap();
        // A tool's folder that is a link to all of it.
        std::os::unix::fs::symlink(&home, home.join(".nvm")).unwrap();
        let path = [home.clone(), make("home/tools/bin"), make("home/letters")];
        let of = |writes| rules(&spec(&folder, &own), &home, &path, &Kept::new(), writes).unwrap();
        let told = |rules: &Rules, p: &Path| {
            rules
                .get(p.to_str().unwrap())
                .and_then(|v| v.as_str().map(str::to_owned))
        };
        let writes = of(true);
        for wide in [
            &*home,
            &root,
            Path::new("/"),
            Path::new("/Users"),
            Path::new(":root"),
        ] {
            assert_eq!(told(&writes, wide), None, "{wide:?}");
        }
        assert!(!writes.values().any(|v| v.as_str() == Some("deny")));
        for open in [
            "home/.cargo/bin",
            "home/tools/bin",
            "home/own",
            "home/code/copy",
        ] {
            assert_eq!(
                told(&writes, &root.join(open)).as_deref(),
                Some("read"),
                "{open}"
            );
        }
        for closed in [
            "home/diary",
            "home/letters",
            "home/.cargo",
            "home/.cargo/credentials.toml",
        ] {
            assert_eq!(told(&writes, &root.join(closed)), None, "{closed}");
        }
        assert_eq!(writes[":workspace_roots"]["."].as_str(), Some("write"));
        assert_eq!(writes[":workspace_roots"][".git"].as_str(), Some("read"));
        let reads = of(false);
        assert_eq!(reads[":workspace_roots"]["."].as_str(), Some("read"));
        assert!(!reads.values().any(|v| v.as_str() == Some("write")));

        // A copy that Git itself made is known on both sides.
        let kept = make("home/code/list/.git/worktrees/copy");
        fs::write(folder.join(".git"), format!("gitdir: {}\n", kept.display())).unwrap();
        fs::write(
            kept.join("gitdir"),
            format!("{}\n", folder.join(".git").display()),
        )
        .unwrap();
        fs::write(kept.join("commondir"), "../..\n").unwrap();
        let shared = root.join("home/code/list/.git");
        assert_eq!(told(&of(true), &shared).as_deref(), Some("read"));
    }

    #[test]
    fn every_repository_in_a_project_can_only_be_read() {
        let root = tempfile::tempdir().unwrap();
        let root = real(root.path()).unwrap();
        let top = root.join("project");
        let make = |path: &str| fs::create_dir_all(top.join(path)).unwrap();
        let mark = |path: &str, place: &str| {
            fs::write(top.join(path).join(".git"), format!("gitdir: {place}\n")).unwrap();
        };
        for dir in [
            ".git/modules/part/hooks",
            "deep/below/other/.git/hooks",
            "part/src",
            "copy/src",
            "far",
            "apart",
            "kept/apart.data/hooks",
            "bare.git/objects",
            "bare.git/refs",
            "app/[name]/lent/.git",
            "app/plain",
        ] {
            make(dir);
        }
        fs::write(top.join("bare.git/HEAD"), "ref: refs/heads/main\n").unwrap();
        // A submodule, a worktree of the one further down, one of a
        // repository elsewhere, and one that keeps its own under another name.
        mark("part", "../.git/modules/part");
        make("deep/below/other/.git/worktrees/copy");
        let of = top.join("deep/below/other/.git/worktrees/copy");
        fs::write(of.join("commondir"), "../..\n").unwrap();
        mark("copy", of.to_str().unwrap());
        fs::create_dir_all(root.join("elsewhere/.git/worktrees/far")).unwrap();
        mark("far", "../../elsewhere/.git/worktrees/far");
        mark("apart", "../kept/apart.data");
        std::os::unix::fs::symlink(root.join("elsewhere"), top.join("lead")).unwrap();

        let kept = repositories(&top, FOLDERS);
        let told: Vec<_> = kept.iter().filter_map(|p| p.to_str()).collect();
        assert_eq!(
            told,
            [
                ".git",
                ".git/modules/part",
                "apart/.git",
                "app",
                "bare.git",
                "copy/.git",
                "deep/below/other/.git",
                "deep/below/other/.git/worktrees/copy",
                "far/.git",
                "kept/apart.data",
                "part/.git",
            ]
        );
        // A project too large to look through is closed where nobody looked.
        let some = repositories(&top, 0);
        for child in ["app", "deep", "kept", "part", ".git"] {
            assert!(some.contains(Path::new(child)), "{child}");
        }

        let set = rules(&spec(&top, &root), &root, &[], &kept, true).unwrap();
        assert_eq!(set[":workspace_roots"]["."].as_str(), Some("write"));
        let one = &set[":workspace_roots"]["deep/below/other/.git"];
        assert_eq!(one.as_str(), Some("read"));
    }
    #[test]
    fn separate_permission_profiles_never_grant_the_project_or_the_private_start() {
        let temp = tempfile::tempdir().unwrap();
        let home = real(temp.path()).unwrap();
        let project = home.join("code");
        let session = home.join("profile/copy-one");
        let work = session.join("work");
        for dir in [
            &project,
            &work,
            &session.join("base"),
            &home.join("attachments"),
        ] {
            fs::create_dir_all(dir).unwrap();
        }
        let mut start = spec(&work, &home.join("attachments"));
        start.copy_of = Some(project.clone());
        start.place = Place::OwnCopy;
        for writes in [false, true] {
            let set = rules(&start, &home, &[], &Kept::new(), writes).unwrap();
            assert!(!set.contains_key(":slash_tmp"));
            assert_eq!(set[project.to_str().unwrap()].as_str(), Some("deny"));
            assert_eq!(
                set[session.join("base").to_str().unwrap()].as_str(),
                Some("deny")
            );
            if writes {
                assert_eq!(set[":workspace_roots"][".git"].as_str(), Some("write"));
                for child in [".git/hooks", ".git/config", ".git/info"] {
                    assert_eq!(set[":workspace_roots"][child].as_str(), Some("read"));
                }
            }
        }
    }
}
