//! No Git invocation after handing the directory to a program.
use super::*;
use crate::changes::repository::git::{command, program, run};

pub(super) fn prepare(work: &Path, source: &Path) -> Result<(bool, BTreeSet<PathBuf>)> {
    let git = work.join(".git");
    for name in ["objects", "refs/heads", "refs/tags", "info", "hooks"] {
        fs::create_dir_all(git.join(name))?;
    }
    fs::write(git.join("HEAD"), "ref: refs/heads/session\n")?;
    let null = if cfg!(windows) { "NUL" } else { "/dev/null" };
    let config = format!(
        "[core]\nrepositoryformatversion = 0\nbare = false\nfsmonitor = false\nhooksPath = {null}\n\
        [gc]\nauto = 0\n[user]\nname = Zephium\nemail = session@localhost\n"
    );
    fs::write(git.join("config"), config)?;
    fs::write(
        git.join("info/attributes"),
        "* -filter -text -crlf -ident !working-tree-encoding -diff\n",
    )?;
    let mut tracked = BTreeSet::new();
    if program().is_err() {
        return Ok((false, tracked));
    }
    // Only read the index of a normal repository. A gitdir file can point anywhere.
    let mark = source.join(".git");
    if mark
        .symlink_metadata()
        .is_ok_and(|m| m.is_dir() && !disk::link(&m))
    {
        let index = mark.join("index");
        if index.try_exists()? {
            if index.symlink_metadata()?.len() > 64 << 20 {
                return Err(Error::Limit);
            }
            let private = git.join("start.index");
            disk::duplicate(&index, &private, false, || Ok(()))?;
            let mut cmd = command(work)?;
            cmd.env("GIT_DIR", &git)
                .env("HOME", &git)
                .env("GIT_INDEX_FILE", &private);
            let names = run(cmd, &["ls-files", "--cached", "-z"], &[], 32 << 20)?;
            fs::remove_file(private)?;
            for name in names.split(|b| *b == 0).filter(|s| !s.is_empty()) {
                let name = PathBuf::from(std::str::from_utf8(name).map_err(|_| Error::Invalid)?);
                tree::folded(&name)?;
                tracked.insert(name);
            }
        }
    }
    Ok((true, tracked))
}

pub(super) fn start(work: &Path, files: Vec<u8>) -> Result<()> {
    let execute = |args: &[&str], input: &[u8]| {
        let mut cmd = command(work)?;
        cmd.env("GIT_DIR", work.join(".git"))
            .env("GIT_WORK_TREE", work)
            .env("HOME", work.join(".git"))
            .env("GIT_AUTHOR_NAME", "Zephium")
            .env("GIT_COMMITTER_NAME", "Zephium")
            .env("GIT_AUTHOR_EMAIL", "session@localhost")
            .env("GIT_COMMITTER_EMAIL", "session@localhost");
        run(cmd, args, input, 4096)
    };
    execute(&["update-index", "--add", "-z", "--stdin"], &files)?;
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
    )?;
    Ok(())
}
