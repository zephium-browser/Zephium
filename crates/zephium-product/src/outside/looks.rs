//! Commands that only look at what lies in the folder. Where a person wants
//! to be asked first, they are not asked about these. Everything has to be
//! known: the program, each of its arguments and every place it names. What
//! is not known here is no such command, and the person is asked.
use crate::admission;
use std::path::{Component, Path};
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
    only(command, Path::new(cwd), folder).then(|| Answer::Option(once.native.clone()))
}

/// Whether `command`, run in `cwd`, only looks at what lies in `folder`. That
/// one is the folder's real place.
fn only(command: &str, cwd: &Path, folder: &Path) -> bool {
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
    let places = match name {
        "find" => found(given),
        _ => PROGRAMS
            .iter()
            .find(|p| p.name == name)
            .and_then(|p| p.places(given)),
    };
    let (Some(places), Ok(cwd)) = (places, cwd.canonicalize()) else {
        return false;
    };
    // One program takes a word for a place where another takes it for the
    // value of a flag. So no word may name what lies elsewhere.
    let elsewhere = |w: &String| {
        let afar = cfg!(windows) && w.starts_with("//");
        afar || cwd.join(w).exists() && !inside(w, &cwd, folder)
    };
    cwd.starts_with(folder)
        && places.iter().all(|p| inside(p, &cwd, folder))
        && !given.iter().any(elsewhere)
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
    /// The places it looks at, or none where one of its arguments is not
    /// known. A program may read arguments after its places, so they count
    /// wherever they stand.
    fn places<'a>(&self, given: &'a [String]) -> Option<Vec<&'a str>> {
        let (mut plain, mut given) = (vec![], given.iter());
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
                match (alone.contains(&name), value) {
                    (true, None) | (false, Some(_)) => {}
                    // A value may be left out, and then the next word is none.
                    (false, None) if self.name == "rg" => {
                        given.next()?;
                    }
                    _ => return None,
                }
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
                if self.takes.contains(letter) {
                    if at + letter.len_utf8() == short.len() {
                        given.next()?;
                    }
                    break;
                }
                if !self.flags.contains(letter) {
                    return None;
                }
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
        Some(plain)
    }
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
fn found(given: &[String]) -> Option<Vec<&str>> {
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
    Some(places)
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
    let kept = |path: &Path| {
        path.components().any(|part| {
            let Component::Normal(name) = part else {
                return false;
            };
            let name = name.to_string_lossy().to_lowercase();
            name == ".git" || name.starts_with(".env") || admission::keys(&name)
        })
    };
    real.strip_prefix(folder)
        .is_ok_and(|short| !kept(short) && !kept(Path::new(word)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder() -> (tempfile::TempDir, std::path::PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().canonicalize().unwrap().join("site");
        for made in ["src/deep", ".git", "keys"] {
            std::fs::create_dir_all(folder.join(made)).unwrap();
        }
        for (name, words) in [
            ("index.html", "<h1>Hello</h1>"),
            ("a b.txt", "one"),
            ("src/list.ts", "export {}"),
            (".env", "TOKEN=1"),
            (".git/config", "[remote]"),
            ("keys/server.pem", "1"),
            ("../notes.txt", "mine"),
        ] {
            std::fs::write(folder.join(name), words).unwrap();
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;
            symlink("../notes.txt", folder.join("out")).unwrap();
            symlink("..", folder.join("up")).unwrap();
            symlink("src", folder.join("same")).unwrap();
        }
        (dir, folder)
    }

    #[test]
    fn looking_at_what_lies_in_the_folder_needs_no_yes() {
        let (_dir, folder) = folder();
        let whole = format!("cat '{}'", folder.join("index.html").display());
        for command in [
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
            whole.as_str(),
            #[cfg(unix)]
            "ls same",
        ] {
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
