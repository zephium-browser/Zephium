//! Only a private repository ever goes to Git. Import data by allowlist:
//! no original config, remotes, hooks, reflogs, alternates or operation state.
use super::*;
use crate::changes::repository::git::{command, program, run, run_into};
use std::io::Read;

pub(super) struct Source {
    local: PathBuf,
    common: PathBuf,
}

fn text(path: &Path, max: u64) -> Result<String> {
    let mut s = String::new();
    disk::regular(path)?.take(max + 1).read_to_string(&mut s)?;
    if s.len() as u64 > max {
        return Err(Error::Limit);
    }
    Ok(s)
}

fn local(dir: &Path, name: &str) -> Result<PathBuf> {
    let path = dir.join(name.trim_end());
    if !crate::process::local(&path) {
        return Err(Error::Invalid);
    }
    let path = path.canonicalize()?;
    if !crate::process::local(&path) {
        return Err(Error::Invalid);
    }
    Ok(path)
}

pub(super) fn source(root: &Path) -> Result<Option<Source>> {
    let marker = root.join(".git");
    let meta = match marker.symlink_metadata() {
        Ok(m) => m,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    if disk::link(&meta) {
        return Err(Error::Unsafe(marker));
    }
    if meta.is_dir() {
        disk::check_dir(&marker)?;
        return Ok(Some(Source {
            local: marker.clone(),
            common: marker,
        }));
    }
    let pointer = text(&marker, 32768)?;
    let dir = local(
        root,
        pointer.strip_prefix("gitdir: ").ok_or(Error::Invalid)?,
    )?;
    disk::check_dir(&dir)?;
    let common = local(&dir, &text(&dir.join("commondir"), 32768)?)?;
    // Require Git's reciprocal registration. An arbitrary gitdir file
    // must not give an agent access to some other repository.
    if dir.parent() != Some(&common.join("worktrees"))
        || local(&dir, &text(&dir.join("gitdir"), 32768)?)? != marker
    {
        return Err(Error::Invalid);
    }
    Ok(Some(Source { local: dir, common }))
}

impl Source {
    pub fn exclude(&self) -> Option<PathBuf> {
        let info = self.common.join("info");
        disk::check_dir(&info).ok()?;
        let path = info.join("exclude");
        path.symlink_metadata().ok().map(|_| path)
    }
}

fn init(work: &Path, sha256: bool) -> Result<PathBuf> {
    let git = work.join(".git");
    for name in ["objects/pack", "refs/heads", "refs/tags", "info", "hooks"] {
        fs::create_dir_all(git.join(name))?;
    }
    fs::write(git.join("HEAD"), "ref: refs/heads/session\n")?;
    let null = if cfg!(windows) { "NUL" } else { "/dev/null" };
    let version = u8::from(sha256);
    let extension = if sha256 {
        "[extensions]\nobjectFormat = sha256\n"
    } else {
        ""
    };
    let config = format!(
        "[core]\nrepositoryformatversion = {version}\nbare = false\nfsmonitor = false\nhooksPath = {null}\n\
        [gc]\nauto = 0\n[user]\nname = Zephium\nemail = session@localhost\n{extension}"
    );
    fs::write(git.join("config"), config)?;
    fs::write(
        git.join("info/attributes"),
        "* -filter -text -crlf -ident !working-tree-encoding !diff\n",
    )?;
    Ok(git)
}

fn hex(name: &str, len: usize) -> bool {
    name.len() == len && name.bytes().all(|b| b.is_ascii_hexdigit())
}

fn object(path: &Path, len: usize) -> bool {
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    let Some(dir) = path.parent().and_then(|p| p.to_str()) else {
        return false;
    };
    if dir == "pack" {
        return name
            .strip_prefix("pack-")
            .and_then(|n| n.split_once('.'))
            .is_some_and(|(id, ext)| hex(id, len) && matches!(ext, "pack" | "idx" | "rev"));
    }
    hex(dir, 2) && hex(name, len - 2)
}

fn refs(
    source: &Source,
    git: &Path,
    len: usize,
    tick: &mut impl FnMut() -> Result<()>,
) -> Result<()> {
    let head = text(&source.local.join("HEAD"), 4096)?;
    let value = head.trim_end();
    if !hex(value, len)
        && !value.strip_prefix("ref: refs/heads/").is_some_and(|name| {
            !name.is_empty() && !name.contains(['\n', '\r', '\\', ':']) && !name.contains("..")
        })
    {
        return Err(Error::Invalid);
    }
    fs::write(git.join("HEAD"), head)?;
    let packed = source.common.join("packed-refs");
    if packed.try_exists()? {
        let mut selected = String::new();
        for line in text(&packed, 32 << 20)?.lines() {
            if let Some((id, name)) = line.split_once(' ')
                && hex(id, len)
                && (name.starts_with("refs/heads/") || name.starts_with("refs/tags/"))
            {
                selected.push_str(line);
                selected.push('\n');
            }
        }
        fs::write(git.join("packed-refs"), selected)?;
    }
    for kind in ["refs/heads", "refs/tags"] {
        let root = source.common.join(kind);
        if !root.try_exists()? {
            continue;
        }
        let tree = Tree::inventory(&root, &mut *tick)?;
        if !tree.links.is_empty() {
            return Err(Error::Unsafe(root));
        }
        for path in tree.files.keys() {
            tick()?;
            if path.extension().is_some_and(|s| s == "lock") {
                continue;
            }
            let value = text(&root.join(path), 4096)?;
            if !hex(value.trim_end(), len) {
                continue;
            }
            let dest = git.join(kind).join(path);
            fs::create_dir_all(dest.parent().ok_or(Error::Invalid)?)?;
            fs::write(dest, value)?;
        }
    }
    Ok(())
}

fn private(work: &Path) -> Result<std::process::Command> {
    let mut cmd = command(work).map_err(|e| Error::storage("open private repository", e))?;
    // The child starts in work. Keep the repository explicit (no parent
    // discovery) without passing Windows verbatim paths to Git's parser.
    cmd.env("GIT_DIR", ".git")
        .env("GIT_WORK_TREE", ".")
        .env("HOME", ".git");
    Ok(cmd)
}

#[cfg(windows)]
fn object_directory(objects: &Path) -> Result<&Path> {
    // This directory is outside work. Only use the ordinary drive spelling
    // when Windows resolves it back to the exact store we inspected.
    let name = objects.to_str().ok_or(Error::Invalid)?;
    let plain = Path::new(name.strip_prefix(r"\\?\").unwrap_or(name));
    if !crate::process::local(plain) || plain.canonicalize()? != objects {
        return Err(Error::Invalid);
    }
    Ok(plain)
}

// Above the fallback budget keep a shallow repository at the branch and
// tag tips, including staged blobs. No alternate is installed in the copy.
fn shallow(work: &Path, objects: &Path, limit: usize) -> Result<()> {
    #[cfg(windows)]
    let objects = object_directory(objects)?;
    let read = || -> Result<_> {
        let mut cmd = private(work)?;
        cmd.env("GIT_OBJECT_DIRECTORY", objects);
        Ok(cmd)
    };
    let tips = run(
        read()?,
        &["rev-list", "--no-walk", "--all", "HEAD"],
        &[],
        8 << 20,
    )
    .map_err(|e| Error::storage("read history tips", e))?;
    let git = work.join(".git");
    fs::write(git.join("shallow"), tips)?;
    let pack = git.join("objects/pack/session.pack");
    let out = File::create_new(&pack)?;
    run_into(
        read()?,
        &[
            "pack-objects",
            "--stdout",
            "--revs",
            "--all",
            "--indexed-objects",
            "--threads=1",
            "--window-memory=32m",
        ],
        b"",
        limit,
        &out,
    )
    .map_err(|e| Error::storage("pack history", e))?;
    drop(out);
    let id = run(
        private(work)?,
        &[
            "index-pack",
            "--threads=1",
            ".git/objects/pack/session.pack",
        ],
        &[],
        128,
    )
    .map_err(|e| Error::storage("index history pack", e))?;
    let id = std::str::from_utf8(&id).map_err(|_| Error::Invalid)?.trim();
    if !hex(id, 40) && !hex(id, 64) {
        return Err(Error::Invalid);
    }
    for ext in ["idx", "pack"] {
        fs::rename(
            pack.with_extension(ext),
            pack.with_file_name(format!("pack-{id}.{ext}")),
        )?;
    }
    Ok(())
}

pub(super) const HISTORY_LIMIT: u64 = if cfg!(windows) { 512 << 20 } else { 64 << 30 };
pub(super) fn prepare(
    work: &Path,
    source: Option<&Source>,
    made: &mut Made,
    budget: u64,
    mut tick: impl FnMut() -> Result<()>,
) -> Result<BTreeSet<PathBuf>> {
    made.git = program().is_ok();
    let mut tracked = BTreeSet::new();
    let Some(source) = source else {
        init(work, false)?;
        return Ok(tracked);
    };
    let config = source.common.join("config");
    let mut sha256 = false;
    if config.try_exists()? {
        let mut extensions = false;
        for line in text(&config, 4 << 20)?.lines() {
            let line = line.trim();
            if line.starts_with('[') {
                extensions = line.eq_ignore_ascii_case("[extensions]");
            }
            if extensions && let Some((key, value)) = line.split_once('=') {
                match key.trim().to_ascii_lowercase().as_str() {
                    "objectformat" => sha256 = value.trim().eq_ignore_ascii_case("sha256"),
                    "refstorage" if !value.trim().eq_ignore_ascii_case("files") => {
                        return Err(Error::Invalid)
                    }
                    _ => (),
                }
            }
        }
    }
    let git = init(work, sha256)?;
    let len = if sha256 { 64 } else { 40 };
    refs(source, &git, len, &mut tick)?;
    for (i, item) in fs::read_dir(&source.local)?.enumerate() {
        tick()?;
        if i >= 10000 {
            return Err(Error::Limit);
        }
        let item = item?;
        let name = item.file_name();
        let Some(n) = name.to_str() else { continue };
        if n == "index"
            || n.strip_prefix("sharedindex.")
                .is_some_and(|id| hex(id, len))
        {
            if item.metadata()?.len() > 64 << 20 {
                return Err(Error::Limit);
            }
            disk::duplicate(&item.path(), &git.join(name), false, &mut tick)?;
        }
    }
    let original = source.common.join("objects");
    let tree = Tree::inventory(&original, &mut tick)?;
    let size: u64 = tree
        .files
        .iter()
        .filter(|(p, _)| object(p, len))
        .map(|(_, n)| n)
        .sum();
    let alternates = tree
        .files
        .get(Path::new("info/alternates"))
        .is_some_and(|n| *n != 0);
    let partial = source.common.join("shallow");
    if partial.try_exists()? {
        disk::duplicate(&partial, &git.join("shallow"), false, &mut tick)?;
        made.shallow = true;
    }
    if size > budget {
        if !made.git
            || !tree.links.is_empty()
            || tree.files.contains_key(Path::new("info/alternates"))
        {
            return Err(Error::Limit);
        }
        let limit = 512 << 20;
        room(disk::available(work)?, limit)?;
        shallow(work, &original, limit as usize)?;
        made.shallow = true;
    } else {
        for path in tree.files.keys().filter(|p| object(p, len)) {
            tick()?;
            let dest = git.join("objects").join(path);
            fs::create_dir_all(dest.parent().ok_or(Error::Invalid)?)?;
            disk::duplicate(&original.join(path), &dest, false, &mut tick)?;
        }
    }
    if alternates {
        // Never follow a project-controlled path to a second object store.
        // Only accept the import if the private history is self-contained.
        if !made.git {
            return Err(Error::Invalid);
        }
        run(
            private(work)?,
            &[
                "rev-list",
                "--all",
                "--objects",
                "--quiet",
                "--missing=error",
            ],
            &[],
            4096,
        )
        .map_err(|e| Error::storage("verify private history", e))?;
    }
    made.history = true;
    if made.git {
        // An unresolved index belongs to the interrupted operation. The
        // working files are preserved independently, including conflicted text.
        if !run(private(work)?, &["ls-files", "-u", "-z"], &[], 32 << 20)
            .map_err(|e| Error::storage("inspect merge stages", e))?
            .is_empty()
        {
            run(private(work)?, &["read-tree", "--reset", "HEAD"], &[], 4096)
                .map_err(|e| Error::storage("reset private index", e))?;
        }
        let names = run(
            private(work)?,
            &["ls-files", "--cached", "-z"],
            &[],
            32 << 20,
        )
        .map_err(|e| Error::storage("list tracked files", e))?;
        for name in names.split(|b| *b == 0).filter(|s| !s.is_empty()) {
            if let Ok(name) = std::str::from_utf8(name) {
                tracked.insert(PathBuf::from(name));
            }
        }
    }
    Ok(tracked)
}
#[cfg(test)]
pub(super) fn start(work: &Path, files: Vec<u8>) -> Result<()> {
    let execute = |args: &[&str], input: &[u8]| {
        let mut cmd = private(work).map_err(|_| std::io::Error::other("private repository"))?;
        cmd.env("GIT_AUTHOR_NAME", "Zephium")
            .env("GIT_COMMITTER_NAME", "Zephium")
            .env("GIT_AUTHOR_EMAIL", "session@localhost")
            .env("GIT_COMMITTER_EMAIL", "session@localhost");
        run(cmd, args, input, 4096)
    };
    execute(&["update-index", "--add", "-z", "--stdin"], &files)
        .map_err(|e| Error::storage("stage initial files", e))?;
    execute(
        &[
            "commit",
            "--quiet",
            "--allow-empty",
            "--no-verify",
            "-m",
            "Start of session",
        ],
        &[],
    )
    .map_err(|e| Error::storage("record initial history", e))?;
    Ok(())
}

#[cfg(test)]
pub(super) fn test_repository(folder: &Path) -> bool {
    init(folder, false).unwrap();
    program().is_ok()
}
