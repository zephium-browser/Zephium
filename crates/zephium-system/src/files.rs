//! Files by their name, from the index the system keeps. Zephium has none.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::system;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct File {
    pub path: String,
    pub name: String,
    pub folder: bool,
    /// When it was opened last, in days before now.
    pub used: Option<u32>,
    /// The person could mean it: they opened it, or it lies where people keep
    /// things. What lies inside a project is only meant by its whole name.
    pub theirs: bool,
}

/// What was read of the index.
#[derive(Clone, Debug, Default)]
pub struct Read {
    pub files: Vec<File>,
    /// The index had no more of them.
    pub all: bool,
}

/// The most words that are looked for.
const WORDS: usize = 6;

/// A file inside a project is meant without its whole name for so many days
/// after it was opened.
const LATELY: u32 = 14;

/// Files whose name has all of the words, the last opened first. It waits for
/// the system, for a tenth of a second or so. `within` is one folder, or
/// everything the person has. `many` are read, and fewer come when some are
/// what tools keep.
pub fn find(said: &str, within: Option<&str>, many: usize) -> Read {
    let words: Vec<String> = said
        .split_whitespace()
        .map(plain)
        .filter(|w| !w.is_empty())
        .take(WORDS)
        .collect();
    if words.is_empty() || words.iter().map(String::len).sum::<usize>() > 200 {
        return Read::default();
    }
    let mut found = system::find(&words, within, many);
    let all = found.len() < many;
    let mut projects = Projects::new(system::home());
    for file in &mut found {
        let lately = file.used.is_some_and(|days| days <= LATELY);
        // What people keep has a kind. Without one it is some program's.
        let kept = file.folder || file.name.contains('.');
        file.theirs = lately || is_called(&file.name, said) || kept && !projects.has(&file.path);
    }
    found.retain(|file| wanted(&file.path) || file.theirs);
    found.sort_by_key(|file| (file.used.unwrap_or(u32::MAX), file.path.len()));
    Read { files: found, all }
}

/// What the person typed is only ever a word to the index, never a part of
/// the question.
fn plain(word: &str) -> String {
    word.chars()
        .filter(|c| {
            !c.is_control() && !matches!(c, '"' | '\'' | '\\' | '*' | '?' | '%' | '[' | ']')
        })
        .collect()
}

/// It is named as a whole. "hello" is not "hello.rs", of which there are many.
fn is_called(name: &str, said: &str) -> bool {
    name.to_lowercase() == said.trim().to_lowercase()
}

/// Where the system keeps what a person has in its cloud. It lies among what
/// tools keep.
const CLOUD: &str = "Library/Mobile Documents/com~apple~CloudDocs/";

/// Not what tools keep for themselves.
fn wanted(path: &str) -> bool {
    let own = path.split_once(CLOUD).map_or(path, |(_, own)| own);
    own.split(['/', '\\']).all(|part| {
        !part.starts_with('.')
            && !matches!(
                part,
                "node_modules"
                    | "target"
                    | "DerivedData"
                    | "Library"
                    | "AppData"
                    | "__pycache__"
                    | "site-packages"
            )
    })
}

/// What lies at the top of a project, whatever it is written in.
const TOPS: [&str; 12] = [
    ".git",
    "Cargo.toml",
    "package.json",
    "go.mod",
    "pyproject.toml",
    "setup.py",
    "CMakeLists.txt",
    "Package.swift",
    "pom.xml",
    "build.gradle",
    "Gemfile",
    ".hg",
];

/// Folders that only a project has.
fn is_inner(folder: &str) -> bool {
    matches!(
        folder,
        "src" | "crates" | "packages" | "vendor" | "third_party" | "dist"
    )
}

/// Which folders are inside of a project. Each is looked at once.
struct Projects {
    home: Option<PathBuf>,
    known: HashMap<PathBuf, bool>,
}

impl Projects {
    fn new(home: Option<PathBuf>) -> Self {
        Self {
            home,
            known: HashMap::new(),
        }
    }

    /// The top of a project itself is something a person means.
    fn has(&mut self, path: &str) -> bool {
        // Only what is below the person's own folder says whose it is.
        let whole = Path::new(path);
        let own = self.home.as_ref().and_then(|h| whole.strip_prefix(h).ok());
        if !wanted(own.and_then(Path::to_str).unwrap_or(path)) {
            return true;
        }
        whole.parent().is_some_and(|at| self.is_in(at))
    }

    fn is_in(&mut self, folder: &Path) -> bool {
        // The person's own folder may be one that is kept in versions.
        let Some(own) = self.home.as_ref().and_then(|h| folder.strip_prefix(h).ok()) else {
            return false;
        };
        let mut names = own.components().map(|part| part.as_os_str());
        let Some(first) = names.next() else {
            return false;
        };
        if let Some(known) = self.known.get(folder) {
            return *known;
        }
        // Looking into these makes the system ask the person. Their names
        // have to say it.
        let guarded = cfg!(target_os = "macos")
            && [
                "Desktop",
                "Documents",
                "Downloads",
                "Library",
                "Movies",
                "Music",
                "Pictures",
            ]
            .contains(&&*first.to_string_lossy());
        let named = folder.file_name().and_then(|name| name.to_str());
        let is = named.is_some_and(is_inner)
            || !guarded && TOPS.iter().any(|top| folder.join(top).exists())
            || folder.parent().is_some_and(|over| self.is_in(over));
        self.known.insert(folder.to_owned(), is);
        is
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_words_never_become_a_question_of_their_own() {
        assert_eq!(plain("a\"||kMDItemFSName=\"*"), "a||kMDItemFSName=");
        assert_eq!(plain("x' OR 1=1"), "x OR 1=1");
        assert!(wanted("/Users/ana/Documents/Plan.pdf"));
        assert!(!wanted("/Users/ana/site/node_modules/a/index.js"));
        assert!(!wanted("/Users/ana/.ssh/known"));
        assert!(!wanted("/Users/ana/Library/Mail/Plan.pdf"));
        assert!(wanted(&format!("/Users/ana/{CLOUD}Plan.pdf")));
        assert!(wanted(&format!("{CLOUD}Plan.pdf")));
    }

    #[test]
    fn what_lies_in_a_project_is_not_meant() {
        let home = tempfile::Builder::new().prefix("ana").tempdir().unwrap();
        let folder = |path: &str| {
            let folder = home.path().join(path);
            std::fs::create_dir_all(&folder).unwrap();
            folder
        };
        folder(".git");
        folder("Code/ferry/.git");
        std::fs::write(folder("Code/copies/boat").join("package.json"), "").unwrap();
        let mut projects = Projects::new(Some(home.path().to_owned()));
        let mut has = |path: &str| {
            let path = path
                .split('/')
                .fold(home.path().to_owned(), |at, p| at.join(p));
            projects.has(path.to_str().unwrap())
        };
        assert!(has("Code/ferry/examples/hello_world.rs"));
        assert!(has("Code/copies/boat/README.md"));
        assert!(has("Documents/Site/src/hello.ts"));
        assert!(has("Code/copies/boat/node_modules/a/hello.js"));
        for own in [
            "Code/ferry",
            "Code/plan.md",
            "Taxes/2026/hello.pdf",
            "hello.txt",
            "Documents/Letters/hello.pdf",
        ] {
            assert!(!has(own), "{own}");
        }
    }

    #[test]
    fn a_whole_name_has_its_ending() {
        assert!(is_called("Hello_World.rs", " hello_world.rs "));
        assert!(!is_called("hello.rs", "hello"));
        assert!(!is_called("hello_world", "hello world"));
    }
}
