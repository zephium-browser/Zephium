//! Commands that only look at what lies in the folder. Where a person wants
//! to be asked first, they are not asked about these. Everything has to be
//! known: the program, each of its arguments and every place it names. What
//! is not known here is no such command, and the person is asked.
use crate::admission;
use ignore::{overrides::OverrideBuilder, types::TypesBuilder, WalkBuilder};
use std::ffi::OsStr;
use std::path::{Component, Path};
use std::time::{Duration, Instant};
use zephium_agents::{Answer, OptionKind, Request, RequestKind};

/// How one program is called when it only looks.
struct Looks {
    name: &'static str,
    /// Letters that may stand after a dash.
    flags: &'static str,
    /// Letters after which a value follows. None of these values is a place.
    takes: &'static str,
    /// The same as words, where a value may follow with `=`.
    long: &'static [&'static str],
    /// What is no place among the words without a dash, from the first one on.
    first: Words,
}

#[derive(PartialEq)]
enum Words {
    Places,
    /// What is searched for, then where.
    Pattern,
    /// Lines by their numbers, then where. Never without a place.
    Lines,
}

const fn looks(
    name: &'static str,
    flags: &'static str,
    takes: &'static str,
    long: &'static [&'static str],
    first: Words,
) -> Looks {
    Looks {
        name,
        flags,
        takes,
        long,
        first,
    }
}

/// Left out is what follows a link, reads a list of places from a file,
/// waits for more, writes, or starts another program.
const PROGRAMS: [Looks; 12] = [
    looks("ls", "1aAcdFGghiklnopqrRsStTu", "", &[], Words::Places),
    looks("cat", "bensETAtv", "", &[], Words::Places),
    looks("head", "qv", "nc", &["lines", "bytes"], Words::Places),
    looks("tail", "qv", "nc", &["lines", "bytes"], Words::Places),
    looks("nl", "p", "bhfnwsvild", &[], Words::Places),
    looks("wc", "clmw", "", &[], Words::Places),
    looks("pwd", "LP", "", &[], Words::Places),
    looks("du", "achkmsx", "d", &["max-depth"], Words::Places),
    looks("sort", "bdfghinrRuV", "kt", &[], Words::Places),
    looks("sed", "nE", "", &[], Words::Lines),
    looks(
        "grep",
        "EFGHILchilnoqrsvwx",
        "ABCm",
        &["include", "exclude", "exclude-dir", "color", "colour"],
        Words::Pattern,
    ),
    looks(
        "rg",
        "FHINPSUchilnopqsuvwx",
        "ABCMdgjmtT",
        &[
            "files",
            "hidden",
            "glob",
            "type",
            "line-number",
            "no-heading",
            "no-ignore",
            "ignore-case",
            "fixed-strings",
            "files-with-matches",
            "max-count",
            "max-depth",
            "context",
            "color",
            "sort",
        ],
        Words::Pattern,
    ),
];

/// Words of `find` that only choose among what lies there. True where a value
/// follows.
const FINDS: [(&str, bool); 17] = [
    ("-name", true),
    ("-iname", true),
    ("-path", true),
    ("-ipath", true),
    ("-type", true),
    ("-maxdepth", true),
    ("-mindepth", true),
    ("-size", true),
    ("-mtime", true),
    ("-mmin", true),
    ("-empty", false),
    ("-not", false),
    ("!", false),
    ("-o", false),
    ("-a", false),
    ("-prune", false),
    ("-print", false),
];

/// How much a search may have before it, and how long it may take to go
/// through that. A person is asked about more.
const REACH: (usize, Duration) = (20_000, Duration::from_millis(300));

/// What one of them was given.
#[derive(Default)]
struct Given<'a> {
    places: Vec<&'a str>,
    /// Its flags in their order, each with the value that belongs to it.
    flags: Vec<(&'a str, &'a str)>,
    /// It reads the files it finds there, and not only their names.
    reads: bool,
}

/// The yes to a question that only wants to look, for this once.
pub(super) fn answer(request: &Request, folder: &Path) -> Option<Answer> {
    let RequestKind::Command {
        command,
        cwd,
        alone: true,
        ..
    } = &request.kind
    else {
        return None;
    };
    let once = |o: &&zephium_agents::RequestOption| o.kind == OptionKind::AllowOnce;
    let once = request.options.iter().find(once)?;
    let set = |name| std::env::var_os(name).is_some_and(|v| !v.is_empty());
    let set = set("RIPGREP_CONFIG_PATH") || set("GREP_OPTIONS");
    only(command, Path::new(cwd), folder, set).then(|| Answer::Option(once.native.clone()))
}

/// Whether `command`, run in `cwd`, only looks at what lies in `folder`. That
/// one is the folder's real place. With `set` the searching ones take flags
/// from elsewhere that nobody sees here.
fn only(command: &str, cwd: &Path, folder: &Path, set: bool) -> bool {
    /// Nobody writes more than this to look at something.
    const MOST: usize = 4096;
    if command.len() > MOST || folder.as_os_str().is_empty() {
        return false;
    }
    let inner = super::asks::inner(command);
    let Some(words) = words(inner.as_deref().unwrap_or(command)) else {
        return false;
    };
    let Some((name, given)) = words.split_first() else {
        return false;
    };
    // By its path only where the system keeps its own.
    let name = ["/bin/", "/usr/bin/"]
        .iter()
        .find_map(|at| name.strip_prefix(at))
        .unwrap_or(name);
    if set && ["grep", "rg"].contains(&name) {
        return false;
    }
    let said = match name {
        "find" => found(given),
        _ => PROGRAMS
            .iter()
            .find(|p| p.name == name)
            .and_then(|p| p.given(given)),
    };
    let (Some(said), Ok(cwd)) = (said, cwd.canonicalize()) else {
        return false;
    };
    // One program takes a word for a place where another takes it for the
    // value of a flag. So no word may name what lies elsewhere.
    let elsewhere = |w: &String| {
        let afar = cfg!(windows) && w.starts_with("//");
        afar || cwd.join(w).exists() && !inside(w, &cwd, folder)
    };
    cwd.starts_with(folder)
        && said.places.iter().all(|p| inside(p, &cwd, folder))
        && !given.iter().any(elsewhere)
        && (!said.reads || said.finds_no_key(name, &cwd, REACH))
}

/// The words of one command, or none where the shell would do more with them
/// than to hand them on.
fn words(line: &str) -> Option<Vec<String>> {
    let (mut all, mut word, mut quote) = (vec![], None::<String>, None);
    for c in line.chars() {
        // What cannot be seen is never harmless.
        if c != ' '
            && (c.is_whitespace() || c.is_control() || (!c.is_ascii() && !c.is_alphanumeric()))
        {
            return None;
        }
        match (quote, c) {
            (Some(q), c) if q == c => quote = None,
            (Some('"'), '$' | '`' | '\\' | '!') => return None,
            (Some(_), _) => word.get_or_insert_default().push(c),
            (None, '\'' | '"') => {
                quote = Some(c);
                word.get_or_insert_default();
            }
            (None, ' ') => all.extend(word.take()),
            // Before a word some shells look for a program of that name.
            (None, '=') if word.is_none() => return None,
            (None, c) if c.is_alphanumeric() || "_-./:@,+=%".contains(c) => {
                word.get_or_insert_default().push(c)
            }
            (None, _) => return None,
        }
    }
    all.extend(word);
    quote.is_none().then_some(all)
}

impl Looks {
    /// What it was given, or none where one of its arguments is not known. A
    /// program may read arguments after its places, so they count wherever
    /// they stand.
    fn given<'a>(&self, given: &'a [String]) -> Option<Given<'a>> {
        let (mut plain, mut flags) = (vec![], vec![]);
        let mut given = given.iter();
        // Some search what they are given, others name what lies there.
        let mut searches = self.first == Words::Pattern;
        let mut prints = false;
        while let Some(word) = given.next() {
            if let Some(long) = word.strip_prefix("--") {
                let (name, value) = match long.split_once('=') {
                    Some((name, value)) => (name, Some(value)),
                    None => (long, None),
                };
                if !self.long.contains(&name) {
                    return None;
                }
                searches &= name != "files";
                let alone = [
                    "files",
                    "hidden",
                    "line-number",
                    "no-heading",
                    "no-ignore",
                    "ignore-case",
                    "fixed-strings",
                    "files-with-matches",
                ];
                let value = match (alone.contains(&name), value) {
                    (true, None) => "",
                    (false, Some(value)) => value,
                    // A value may be left out, and then the next word is none.
                    (false, None) if self.name == "rg" => given.next()?,
                    _ => return None,
                };
                flags.push((name, value));
                continue;
            }
            let Some(short) = word.strip_prefix('-').filter(|s| !s.is_empty()) else {
                if word == "-" {
                    return None;
                }
                plain.push(word.as_str());
                continue;
            };
            // So many lines, as it was written before there were letters.
            let lines = matches!(self.name, "head" | "tail" | "grep");
            if lines && short.chars().all(|c| c.is_ascii_digit()) {
                continue;
            }
            for (at, letter) in short.char_indices() {
                let (name, rest) = short[at..].split_at(letter.len_utf8());
                if self.takes.contains(letter) {
                    let value = match rest {
                        "" => given.next()?,
                        rest => rest,
                    };
                    flags.push((name, value));
                    break;
                }
                if !self.flags.contains(letter) {
                    return None;
                }
                flags.push((name, ""));
                prints |= letter == 'n';
            }
        }
        match self.first {
            Words::Places => {}
            Words::Pattern if !searches => {}
            Words::Pattern => {
                if plain.is_empty() {
                    return None;
                }
                plain.remove(0);
            }
            Words::Lines => {
                if !prints || plain.len() < 2 || !numbered(plain.remove(0)) {
                    return None;
                }
            }
        }
        let deep = self.name == "rg" || flags.iter().any(|(name, _)| *name == "r");
        Some(Given {
            places: plain,
            flags,
            reads: searches && deep,
        })
    }
}

impl Given<'_> {
    fn values(&self, letter: &str, name: &str) -> impl Iterator<Item = &str> {
        let flags = self.flags.iter();
        flags
            .filter(move |(n, _)| *n == letter || *n == name)
            .map(|(_, value)| *value)
    }

    /// Whether a search comes across nothing that needs a yes where it is
    /// named. Where that cannot be told in time, it might.
    fn finds_no_key(&self, name: &str, cwd: &Path, (most, time): (usize, Duration)) -> bool {
        let until = Instant::now() + time;
        let walk = match name {
            "rg" => self.as_ripgrep(cwd),
            _ => Some(self.as_grep(cwd)),
        };
        let Some(walk) = walk else {
            return false;
        };
        for (at, found) in walk.build().enumerate() {
            let Ok(found) = found else {
                return false;
            };
            if at >= most || Instant::now() > until {
                return false;
            }
            // What was named itself is looked at elsewhere. Links that are
            // found are not followed.
            let kind = found.file_type();
            let is_read = kind.is_none_or(|k| !k.is_dir() && !k.is_symlink());
            if found.depth() == 0 || !is_read || self.leaves_out(found.file_name()) {
                continue;
            }
            let mut below = found.path().components().rev().take(found.depth());
            if below.any(kept) {
                return false;
            }
        }
        true
    }

    fn walk(&self, cwd: &Path) -> WalkBuilder {
        let mut walk = WalkBuilder::empty();
        for place in &self.places {
            walk.add(cwd.join(place));
        }
        if self.places.is_empty() {
            walk.add(cwd);
        }
        walk.current_dir(cwd).follow_links(false);
        walk
    }

    /// It goes everywhere but into the folders it is told to leave out.
    fn as_grep(&self, cwd: &Path) -> WalkBuilder {
        let not = self.values("", "exclude-dir").filter(|n| exact(n));
        let not: Vec<_> = not.map(str::to_owned).collect();
        let mut walk = self.walk(cwd);
        walk.standard_filters(false).filter_entry(move |at| {
            let folder = at.depth() > 0 && at.file_type().is_some_and(|k| k.is_dir());
            !folder || not.iter().all(|n| at.file_name() != n.as_str())
        });
        walk
    }

    /// Whether grep is told to leave out files of this name. A pattern that is
    /// more than a name or an ending is taken to leave out nothing.
    fn leaves_out(&self, file: &OsStr) -> bool {
        let file = file.to_string_lossy();
        let mut only = self.values("", "include").peekable();
        let mut not = self.values("", "exclude").peekable();
        match (only.peek().is_some(), not.peek().is_some()) {
            (true, false) => !only.any(|p| match p.strip_prefix('*') {
                Some(end) => !exact(end) || file.ends_with(end),
                None => !exact(p) || file == p,
            }),
            (false, true) => not.any(|p| exact(p) && file == p),
            // Which of the two counts differs from one grep to the next.
            _ => false,
        }
    }

    /// It keeps to the rules ripgrep has for what it passes over.
    fn as_ripgrep(&self, cwd: &Path) -> Option<WalkBuilder> {
        // Those are told from where it runs, not from above.
        if self.places.iter().any(|p| p.contains("..")) {
            return None;
        }
        let bare = self.values("u", "").count();
        let all = bare > 0 || self.values("", "no-ignore").count() > 0;
        let hidden = bare > 1 || self.values("", "hidden").count() > 0;
        let (mut globs, mut types) = (OverrideBuilder::new(cwd), TypesBuilder::new());
        types.add_defaults();
        for (name, value) in &self.flags {
            match *name {
                "g" | "glob" if value.starts_with('=') => return None,
                "g" | "glob" => _ = globs.add(value).ok()?,
                "t" | "type" => _ = types.select(value),
                "T" => _ = types.negate(value),
                _ => {}
            }
        }
        let mut walk = self.walk(cwd);
        walk.standard_filters(!all)
            .hidden(!hidden)
            .overrides(globs.build().ok()?)
            .types(types.build().ok()?);
        if !all {
            walk.add_custom_ignore_filename(".rgignore");
        }
        Some(walk)
    }
}

/// A name, and no pattern.
fn exact(name: &str) -> bool {
    let plain = |c: char| c.is_ascii_alphanumeric() || "._-".contains(c);
    !name.is_empty() && name.chars().all(plain)
}

/// `12p` or `1,200p`: these lines are shown and nothing is done to them.
fn numbered(script: &str) -> bool {
    let Some(lines) = script.strip_suffix('p') else {
        return false;
    };
    let (from, to) = lines.split_once(',').unwrap_or((lines, "1"));
    let number = |n: &str| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit());
    number(from) && (number(to) || to == "$")
}

/// Where `find` looks, if it does nothing with what it finds.
fn found(given: &[String]) -> Option<Given<'_>> {
    let begins = |w: &&String| !w.starts_with('-') && *w != "!";
    let places: Vec<_> = given
        .iter()
        .take_while(begins)
        .map(String::as_str)
        .collect();
    let mut rest = given[places.len()..].iter();
    while let Some(word) = rest.next() {
        let (_, takes) = FINDS.iter().find(|(name, _)| name == word)?;
        if *takes {
            rest.next()?;
        }
    }
    Some(Given {
        places,
        ..Default::default()
    })
}

/// Whether a place is there and lies in the folder, whatever links lead to it.
/// A key that is named, or what Git keeps for itself, needs a yes.
fn inside(word: &str, cwd: &Path, folder: &Path) -> bool {
    let whole = super::asks::settled(Path::new(word), cwd);
    // Another computer is not even asked whether it has it.
    if word.is_empty() || word.starts_with("//") || !whole.starts_with(folder) {
        return false;
    }
    let Ok(real) = cwd.join(word).canonicalize() else {
        return false;
    };
    let kept = |path: &Path| path.components().any(kept);
    real.strip_prefix(folder)
        .is_ok_and(|short| !kept(short) && !kept(Path::new(word)))
}

/// Whether what has this name, or lies below it, needs a yes.
fn kept(part: Component) -> bool {
    let Component::Normal(name) = part else {
        return false;
    };
    let name = name.to_string_lossy().to_lowercase();
    name == ".git" || name.starts_with(".env") || admission::keys(&name)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// In every file that needs a yes or lies outside.
    const SECRET: &str = "nobody-sees-this";

    fn only(command: &str, cwd: &Path, folder: &Path) -> bool {
        super::only(command, cwd, folder, false)
    }

    fn folder() -> (tempfile::TempDir, std::path::PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().canonicalize().unwrap().join("site");
        for made in ["src/deep", ".git/refs", "keys", "built", "../away"] {
            std::fs::create_dir_all(folder.join(made)).unwrap();
        }
        for (name, words) in [
            ("index.html", "<h1>Hello</h1>"),
            ("a b.txt", "one"),
            ("src/list.ts", "export {}"),
            (".env", SECRET),
            (".git/config", SECRET),
            ("keys/server.pem", SECRET),
            // Git passes over it, and so does a search that asks Git.
            (".gitignore", "built"),
            ("built/id_ed25519", SECRET),
            ("../notes.txt", SECRET),
            ("../away/nobody-sees-this", SECRET),
        ] {
            std::fs::write(folder.join(name), words).unwrap();
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;
            symlink("../notes.txt", folder.join("out")).unwrap();
            symlink("..", folder.join("up")).unwrap();
            symlink("../../away", folder.join("src/away")).unwrap();
            symlink("src", folder.join("same")).unwrap();
            symlink("keys", folder.join("held")).unwrap();
        }
        (dir, folder)
    }

    /// None of these needs a yes.
    const LOOKS: &[&str] = &[
        "ls",
        "ls -la",
        "ls -l index.html",
        "/bin/zsh -lc 'ls -l index.html'",
        "/bin/bash -lc \"sed -n '1,200p' index.html\"",
        "/bin/ls src",
        "pwd",
        "cat index.html src/list.ts",
        "cat 'a b.txt'",
        "head -n 20 index.html",
        "head -20 index.html",
        "tail -c 100 index.html",
        "nl -ba index.html",
        "wc -l index.html",
        "du -sh .",
        "sed -n 3p index.html",
        "sed -n '1,$p' index.html",
        "sort -rn src/list.ts",
        "sort -k 2 -t , src/list.ts",
        "grep -rn 'export {' src",
        "grep -n --include='*.ts' -r export .",
        "grep -A3 https://a.example index.html",
        "rg --files",
        "rg --files -g '!*.map' src",
        "rg -n 'a|b' src",
        "find . -maxdepth 2 -type f -name '*.ts'",
        "find src -not -name '*.map' -print",
        #[cfg(unix)]
        "ls same",
        // What Git keeps and the keys are passed over by these.
        "grep -rn -i hello index.html src",
        "grep -rn --exclude-dir=.git --exclude-dir=keys --include='*.html' e .",
        "grep -rn --include=list.ts --include='*.md' e .",
        "grep -rn --exclude=.gitignore e src",
        "rg nobody src",
        "rg -n nobody -g '*.ts'",
        "rg -n nobody --glob '*.{ts,html}' .",
        "rg nobody -g '!keys'",
        "rg nobody -g '!*.pem' .",
        "rg -t ts nobody",
        "rg -T sh nobody src",
        "rg -uu nobody src",
        "rg --hidden nobody src",
        "rg -d 1 nobody src index.html",
    ];

    #[test]
    fn looking_at_what_lies_in_the_folder_needs_no_yes() {
        let (_dir, folder) = folder();
        let whole = format!("cat '{}'", folder.join("index.html").display());
        for command in LOOKS.iter().copied().chain([whole.as_str()]) {
            assert!(only(command, &folder, &folder), "{command}");
        }
        assert!(only("ls ../index.html", &folder.join("src"), &folder));
    }

    #[test]
    fn whatever_is_not_known_to_be_harmless_is_asked_about() {
        let (_dir, folder) = folder();
        // To some programs this is a place once another one stands before it.
        #[cfg(unix)]
        std::os::unix::fs::symlink("../notes.txt", folder.join("-n")).unwrap();
        let whole = format!("cat '{}'", folder.with_file_name("notes.txt").display());
        let long = format!("cat {}index.html", "./".repeat(3000));
        for command in [
            "",
            // A second command, or one that is carried.
            "ls; rm a",
            "ls && ls",
            "ls | sort",
            "ls & rm a",
            "ls\nrm a",
            "ls\rrm a",
            "ls || rm a",
            "/bin/zsh -lc 'ls; rm a'",
            "/bin/zsh -lc ls x",
            "/tmp/zsh -lc ls",
            "zsh -ic ls",
            "env ls",
            "A=1 ls",
            "sudo ls",
            "xargs ls",
            "command ls",
            // Something is read, written or filled in by the shell.
            "ls > list",
            "cat index.html >> src/list.ts",
            "cat < index.html",
            "cat <(ls)",
            "cat $(ls)",
            "cat `ls`",
            "cat $HOME",
            "cat \"$HOME\"",
            "cat \"`ls`\"",
            "cat *.html",
            "cat index.htm?",
            "cat {a,b}",
            "cat ~/notes",
            "cat ~",
            "cat =ls",
            "cat a\\ b.txt",
            "cat 'index.html",
            "cat index.html # x",
            "cat index\u{200b}.html",
            "cat\u{a0}index.html",
            // It leaves the folder.
            "cat ../notes.txt",
            "cat src/../../notes.txt",
            "ls ..",
            "ls /",
            "cat /etc/hosts",
            "cat //server/share",
            "find .. -name a",
            "find / -name a",
            "grep -r a ..",
            "rg a ../",
            "rg --files ..",
            "du -s /",
            whole.as_str(),
            #[cfg(unix)]
            "cat out",
            #[cfg(unix)]
            "ls up",
            #[cfg(unix)]
            "cat up/notes.txt",
            #[cfg(unix)]
            "cat same/../../notes.txt",
            // Keys, and a place that is not there.
            "cat .env",
            "cat keys/server.pem",
            "cat .git/config",
            "cat nothing.html",
            // The same keys, found by a search instead of named.
            "grep -r nobody",
            "grep -rn = .",
            "grep -rn nobody keys",
            "grep -rl nobody .",
            "grep -rc nobody .",
            "grep -rn nobody src keys",
            "grep -rn --exclude-dir=.git nobody .",
            "grep -rn --exclude-dir=.git --exclude-dir=keys --exclude=.env nobody .",
            "grep -rn --exclude='*.pem' nobody keys",
            "grep -rn --include='*.pem' nobody .",
            "grep -rn --include='*' nobody .",
            "grep -rn --include='*.[ps]em' nobody .",
            "grep -rn --include='*.ts' --exclude=a nobody .",
            #[cfg(unix)]
            "grep -rn nobody held",
            "rg nobody",
            "rg nobody .",
            "rg nobody keys",
            "rg -l nobody",
            "rg --files-with-matches nobody",
            "rg nobody built",
            "rg nobody -g '*.pem'",
            "rg nobody -g '!keys' -g .env",
            "rg nobody -g=.env",
            "rg nobody -g '*' -g '!keys'",
            "rg nobody -g '!keys' --hidden",
            "rg nobody -g '!keys' -uu",
            "rg nobody -g '!keys' -u",
            "rg nobody -g '!keys' --no-ignore",
            "rg nobody -g '!keys' -t sh",
            "rg nobody -T ts -t all",
            "rg nobody -t nothing",
            "rg nobody src/../keys",
            "rg nobody src/../src",
            #[cfg(unix)]
            "rg nobody held",
            // The program does more than look.
            "find . -exec rm {} +",
            "find . -exec cat index.html",
            "find . -execdir ls",
            "find . -ok ls",
            "find . -delete",
            "find . -name a -delete",
            "find . -fprint list",
            "find . -fls list",
            "find -L . -name a",
            "find . -follow",
            "find . -newer ../notes.txt",
            "find . -name",
            "sort -o index.html index.html",
            "sort index.html -o index.html",
            "sort -rno index.html src/list.ts",
            "sort --output=index.html src/list.ts",
            "sort -T .. index.html",
            "sort --compress-program=rm index.html",
            "sort --files0-from=index.html",
            "sed -i s/a/b/ index.html",
            "sed -n -i 1p index.html",
            "sed -n 1p index.html -i",
            "sed -n '1w out' index.html",
            "sed -n '1e ls' index.html",
            "sed -n s/a/b/p index.html",
            "sed -n '1p;w x' index.html",
            "sed -e 1p index.html",
            "sed 1p index.html",
            "sed -n 1p",
            "rg --pre ./run.sh a",
            "rg --pre=./run.sh a",
            "rg -z a",
            "rg -L a",
            "rg --follow a",
            "rg -f ../notes.txt a",
            "rg --hostname-bin x a",
            "rg --ignore-file ../notes.txt a",
            "grep -f ../notes.txt a",
            "grep -R a .",
            "grep -S a -r .",
            "grep -e a ../notes.txt",
            "grep -C 3 ../notes.txt",
            "grep -m 1 .env",
            "grep .. index.html",
            #[cfg(unix)]
            "cat index.html -n",
            "grep",
            "tail -f index.html",
            "tail -F index.html",
            "tail --follow index.html",
            "ls -L src",
            "ls -H src",
            "du -L .",
            "wc --files0-from=index.html",
            "cat -",
            "cat -- index.html",
            "head -n",
            // It is not one of them.
            "tree -o x",
            "less index.html",
            "awk 1 index.html",
            "git status",
            "git log",
            "file index.html",
            "echo a",
            "tee index.html",
            "node --version",
            "./ls",
            "src/ls",
            "/usr/local/bin/ls",
            "lsof",
            long.as_str(),
        ] {
            assert!(!only(command, &folder, &folder), "{command}");
        }
        // Where it runs counts as well.
        let above = folder.parent().unwrap();
        assert!(!only("ls", above, &folder));
        assert!(!only("cat site/index.html", above, &folder));
        assert!(!only("ls", Path::new(""), &folder));
        assert!(!only("ls", &folder.join("gone"), &folder));
        #[cfg(unix)]
        assert!(!only("ls", &folder.join("up"), &folder));
        assert!(!only("ls", &folder, Path::new("")));
        // Nobody here sees which flags are added elsewhere.
        for (command, passes) in [
            ("rg e src", false),
            ("grep e index.html", false),
            ("ls", true),
        ] {
            assert_eq!(super::only(command, &folder, &folder, true), passes);
        }
    }

    #[test]
    fn a_search_through_more_than_can_be_seen_is_asked_about() {
        let (_dir, folder) = folder();
        let search = Given {
            places: vec!["src"],
            reads: true,
            ..Default::default()
        };
        let (most, time) = REACH;
        for name in ["grep", "rg"] {
            assert!(search.finds_no_key(name, &folder, REACH));
            assert!(!search.finds_no_key(name, &folder, (2, time)));
            assert!(!search.finds_no_key(name, &folder, (most, Duration::ZERO)));
        }
    }

    /// What `line` prints in `cwd`, or none where there is no such program.
    #[cfg(unix)]
    fn prints(line: &str, cwd: &Path) -> Option<String> {
        let mut shell = std::process::Command::new("/bin/sh");
        shell.args(["-c", line]).current_dir(cwd);
        for set in ["RIPGREP_CONFIG_PATH", "GREP_OPTIONS"] {
            shell.env_remove(set);
        }
        let out = shell.stdin(std::process::Stdio::null()).output().unwrap();
        (out.status.code() != Some(127)).then(|| String::from_utf8_lossy(&out.stdout).into())
    }

    /// The programs themselves, not what is thought of them here.
    #[cfg(unix)]
    #[test]
    fn what_needs_no_yes_shows_no_key_and_nothing_from_elsewhere() {
        let (_dir, folder) = folder();
        for command in LOOKS {
            let Some(shown) = prints(command, &folder) else {
                assert!(command.starts_with("rg "), "{command}");
                continue;
            };
            assert!(!shown.contains(SECRET), "{command}: {shown}");
        }
        assert!(prints("grep -rn nobody .", &folder).is_some_and(|s| s.contains(SECRET)));
    }

    #[cfg(unix)]
    #[test]
    fn none_of_them_follows_a_link_it_finds() {
        let (_dir, folder) = folder();
        let src = folder.join("src");
        let mut all = vec!["find . -print".to_owned()];
        for (name, deep, words) in [
            ("ls", "-R", ""),
            ("du", "-a", ""),
            ("grep", "-r", "nobody"),
            ("rg", "", "nobody"),
            ("rg", "--files", ""),
        ] {
            let program = PROGRAMS.iter().find(|p| p.name == name).unwrap();
            all.push(format!("{name} {deep} {words} ."));
            let each = program.flags.chars();
            all.extend(each.map(|flag| format!("{name} {deep} -{flag} {words} .")));
        }
        for command in all {
            let Some(shown) = prints(&command, &src) else {
                assert!(command.starts_with("rg "), "{command}");
                continue;
            };
            assert!(!shown.contains(SECRET), "{command}: {shown}");
        }
        // They would find it.
        assert!(prints("find -L . -print", &src).is_some_and(|s| s.contains(SECRET)));
    }

    #[test]
    fn only_a_question_about_nothing_but_the_command_is_answered() {
        use zephium_agents::{RequestId, RequestOption};
        let (_dir, folder) = folder();
        let request = |kind, offers: &[OptionKind]| Request {
            id: RequestId("r".into()),
            item: None,
            kind,
            options: offers
                .iter()
                .map(|kind| RequestOption {
                    native: format!("{kind:?}"),
                    label: String::new(),
                    kind: kind.clone(),
                })
                .collect(),
        };
        let command = |alone, cwd: &Path| RequestKind::Command {
            command: "ls -l index.html".into(),
            cwd: cwd.display().to_string(),
            reason: Some("I look whether the page is there".into()),
            alone,
        };
        let all = [
            OptionKind::AllowAlways,
            OptionKind::AllowSession,
            OptionKind::AllowOnce,
            OptionKind::Deny,
        ];
        let yes = answer(&request(command(true, &folder), &all), &folder);
        assert_eq!(yes, Some(Answer::Option("AllowOnce".into())));
        for (kind, offers) in [
            // More rights or the network come with it.
            (command(false, &folder), &all[..]),
            (command(true, Path::new("")), &all[..]),
            // There is no yes for this once.
            (command(true, &folder), &all[..2]),
            (
                RequestKind::Tool {
                    name: "Bash".into(),
                    title: "ls".into(),
                    input: r#"{"command":"ls"}"#.into(),
                },
                &all[..],
            ),
        ] {
            assert_eq!(answer(&request(kind, offers), &folder), None);
        }
    }
}
