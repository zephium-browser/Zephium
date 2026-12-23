//! What a program that keeps its commands in a box may read: the system, the
//! tools it works with, the project, and what lies in the folder for
//! temporary files that everybody here can read. What else people keep, on
//! this disk or another, waits for a yes. Nothing opened here is known to
//! hold a key: of a tool's folder only the part it runs from is named.

use crate::{setup, *};
use std::{
    collections::BTreeMap,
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

/// Where Git keeps what belongs to this folder, if that is not inside of it.
fn git(folder: &Path) -> Vec<PathBuf> {
    let Some(top) = folder.ancestors().find(|p| p.join(".git").exists()) else {
        return vec![];
    };
    let mark = top.join(".git");
    let mut all = vec![top.to_owned()];
    // A file here names another place. It counts only if that place knows of
    // this folder too, so that nobody opens a place by naming it.
    let named = fs::read_to_string(&mark).ok().filter(|w| w.len() < 8192);
    let place = named
        .as_deref()
        .and_then(|w| w.strip_prefix("gitdir:"))
        .and_then(|w| real(&top.join(w.trim())));
    let Some(place) = place else { return all };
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
    all.extend(git(&spec.folder));
    all.push(spec.attachments_dir.clone());
    all.extend(spec.mcp.as_ref().map(|m| m.program.clone()));
    if spec.own_setup {
        all.extend([".codex/plugins", ".agents/skills"].map(|p| home.join(p)));
    }
    let mut all: Vec<_> = all.iter().filter_map(|p| real(p)).collect();
    all.retain(|p| !wide(p, home));
    all
}

fn rules(spec: &StartSpec, home: &Path, path: &[PathBuf], writes: bool) -> Rules {
    let mut rules = Rules::new();
    let mut set = |path: &Path, access: &str| {
        if let Some(path) = path.to_str() {
            rules.insert(path.into(), access.into());
        }
    };
    // Nothing is expressly closed: what is could not be opened by a yes either.
    set(Path::new(":minimal"), "read");
    // Its own basics would let it write there.
    set(Path::new(":slash_tmp"), "read");
    for place in programs().iter().filter_map(|p| real(p)) {
        set(&place, "read");
    }
    // Without this every call of a developer tool looks for it anew, for seconds.
    let found = shared_temp().and_then(|t| real(&t.join("xcrun_db")));
    for place in places(spec, home, path).iter().chain(&found) {
        set(place, "read");
    }
    let mut own = Rules::new();
    own.insert(".".into(), if writes { "write" } else { "read" }.into());
    for kept in [".agents", ".codex", ".git"] {
        own.insert(kept.into(), "read".into());
    }
    rules.insert(
        ":workspace_roots".into(),
        toml::Value::try_from(own).expect("words"),
    );
    if writes {
        rules.insert(":tmpdir".into(), "write".into());
    }
    rules
}

/// Both boxes, as the program is told of them when it starts.
pub(crate) fn boxes(spec: &StartSpec) -> Result<Vec<String>, Failure> {
    let home = env::home_dir()
        .and_then(|h| real(&h))
        .ok_or(Failure::Storage)?;
    let path: Vec<_> = env::split_paths(&env::var_os("PATH").unwrap_or_default()).collect();
    setup::own_temp(spec)?;
    let each = [(WRITES, true), (READS, false)];
    let each = each.map(|(name, writes)| {
        let rules = rules(spec, &home, &path, writes);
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
        let of = |writes| rules(&spec(&folder, &own), &home, &path, writes);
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
}
