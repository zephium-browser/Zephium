//! Files the system found. A computer is full of them, and most are not what a
//! person means: two are shown at the most, never two of one name, and one more
//! row leads to all of them. There each says where it differs from the others.

use std::collections::{BTreeSet, HashMap, HashSet};

use crate::everywhere::PICKED;
use crate::fit::Typed;
use crate::{Found, Named, Thing, What};

/// So many are shown among everything else.
const SHOWN: usize = 2;
/// The most folders that are named of where one lies.
const NAMED: usize = 4;
const APART: &str = " › ";

#[derive(Default)]
pub struct Files {
    /// What is looked through for every letter: those the person could mean,
    /// one of each name.
    pub named: Named,
    all: Vec<Thing>,
    /// The system had no more of them.
    whole: bool,
}

impl Files {
    /// `files` have the last used first, and say whether the person could
    /// mean them. When not `all` of them were read, nobody knows how many
    /// there are.
    pub fn new(files: Vec<(Thing, bool)>, all_read: bool) -> Self {
        let (theirs, others): (Vec<_>, Vec<_>) = files.into_iter().partition(|file| file.1);
        let meant = theirs.len();
        let all = theirs.into_iter().chain(others);
        let mut all: Vec<_> = all.map(|(file, _)| file).collect();
        tell_apart(&mut all);
        let mut names = HashSet::new();
        let theirs = all.iter().take(meant);
        let named = theirs.filter(|file| names.insert(file.name.to_lowercase()));
        Self {
            named: Named(named.cloned().collect()),
            whole: all_read,
            all,
        }
    }

    /// All that fit the words that led here, and have `also` in their name or
    /// in where they are.
    pub fn of(&self, led: &str, also: &str) -> Vec<Found> {
        let also = also.to_lowercase();
        let place = |path: &str| within(path).join(APART).to_lowercase();
        self.fitting(led)
            .filter(|file| {
                let mut words = also.split_whitespace().peekable();
                let What::File(path) = &file.what else {
                    return false;
                };
                if words.peek().is_none() {
                    return true;
                }
                let plain = format!("{} {}", file.name.to_lowercase(), place(path));
                words.all(|word| plain.contains(word))
            })
            .map(Found::from)
            .collect()
    }

    fn fitting(&self, words: &str) -> impl Iterator<Item = &Thing> {
        let typed = Typed::new(words);
        let fits = move |file: &&Thing| file.fits(&typed).is_some();
        self.all.iter().filter(fits)
    }

    /// Takes the files out of the rows and gives those to show after
    /// everything else. One that stands first or before what can be done, or
    /// that was opened before for these words, stays where it is.
    pub fn part(&self, words: &str, rows: &mut Vec<Found>) -> Vec<Found> {
        let (mut stay, mut files) = (Vec::with_capacity(rows.len()), Vec::new());
        let command = |row: &Found| matches!(row.what, What::Command(_));
        let command = rows.iter().rposition(command).unwrap_or_default();
        let mut names = HashSet::new();
        for (i, mut row) in rows.drain(..).enumerate() {
            let is_file = matches!(row.what, What::File(_));
            let before = i < command && names.len() < SHOWN;
            let before = before && is_file && names.insert(row.name.to_lowercase());
            if is_file && let Some(file) = self.all.iter().find(|file| file.what == row.what) {
                row.detail.clone_from(&file.detail);
            }
            if is_file && !stay.is_empty() && !before && row.score < PICKED {
                files.push(row);
            } else {
                stay.push(row);
            }
        }
        *rows = stay;
        self.beside(words, rows, files)
    }

    /// What of `new` is shown when `there` is already, and the way to all.
    pub fn beside(&self, words: &str, there: &[Found], new: Vec<Found>) -> Vec<Found> {
        let there = there.iter().filter(|row| matches!(row.what, What::File(_)));
        let mut names: HashSet<_> = there.map(|row| row.name.to_lowercase()).collect();
        let room = SHOWN.saturating_sub(names.len());
        let mut shown: Vec<_> = new
            .into_iter()
            .filter(|row| matches!(row.what, What::File(_)))
            .filter(|row| names.insert(row.name.to_lowercase()))
            .take(room)
            .collect();
        let many = self.fitting(words).count();
        if many > names.len() {
            let many = match self.whole {
                true => format!("{many} with these words"),
                false => "Many with these words".to_owned(),
            };
            shown.push(Found::from(
                &Thing::new(What::Files, "All files", 0.).detail(many),
            ));
        }
        shown
    }
}

/// Zephium's own places and the person's things come before their files. Only
/// a file that was opened before for these words keeps its place.
pub fn last(rows: Vec<Found>) -> Vec<Found> {
    let (mut own, mut files, mut sites) = (Vec::new(), Vec::new(), Vec::new());
    for row in rows {
        match row.what {
            What::File(_) if row.score >= PICKED => own.push(row),
            What::File(_) | What::Files => files.push(row),
            // A site they have never been to isn't theirs.
            What::Site(_) if !files.is_empty() => sites.push(row),
            _ => own.push(row),
        }
    }
    own.extend(files);
    own.extend(sites);
    own
}

/// Where the system keeps what a person has in its cloud.
const CLOUD: &str = "com~apple~CloudDocs";

/// The folders it is in, without the disk and the person's own folder, which
/// say nothing.
pub(crate) fn within(path: &str) -> Vec<&str> {
    let mut parts: Vec<_> = path.split(['/', '\\']).collect();
    parts.pop();
    if let Some(at) = parts.iter().position(|part| *part == CLOUD) {
        parts[at] = "iCloud Drive";
        parts.drain(..at);
        return parts;
    }
    let home = match parts.as_slice() {
        ["", "Users" | "home", _, ..] | [_, "Users", _, ..] => 3,
        _ => 1,
    };
    parts.drain(..home.min(parts.len()));
    parts
}

/// Each of one name says the folders in which it differs from the others, and
/// its own.
fn tell_apart(files: &mut [Thing]) {
    let mut names: HashMap<String, Vec<usize>> = HashMap::new();
    for (i, file) in files.iter().enumerate() {
        names.entry(file.name.to_lowercase()).or_default().push(i);
    }
    for same in names.into_values().filter(|same| same.len() > 1) {
        let path = |i: &usize| match &files[*i].what {
            What::File(path) => path.clone(),
            _ => String::new(),
        };
        let paths: Vec<_> = same.iter().map(path).collect();
        let all: Vec<_> = paths.iter().map(|path| within(path)).collect();
        for (n, i) in same.iter().enumerate() {
            let others = all.iter().enumerate().filter(|(other, _)| *other != n);
            files[*i].detail = place(&all[n], others.map(|(_, other)| other.as_slice()));
        }
    }
}

fn place<'a>(own: &[&str], others: impl Iterator<Item = &'a [&'a str]>) -> String {
    let Some(last) = own.len().checked_sub(1) else {
        return "Home folder".into();
    };
    let differs = |other: &[&str]| {
        let mut pairs = own.iter().zip(other);
        let at = pairs.position(|(a, b)| a != b);
        at.unwrap_or(own.len().min(other.len())).min(last)
    };
    let mut named: BTreeSet<usize> = others.map(differs).collect();
    named.insert(last);
    if own.len() < NAMED {
        named.extend(0..own.len());
    }
    // The first ones are the projects; of the others the last says the most.
    while named.len() > NAMED {
        let Some(at) = named.iter().rev().nth(1).copied() else {
            break;
        };
        named.remove(&at);
    }
    let (mut words, mut before) = (Vec::new(), None);
    for at in named {
        match before.map(|before| at - before) {
            // One folder takes no more room than the sign for it.
            Some(2) => words.push(own[at - 1]),
            Some(3..) => words.push("…"),
            _ => {}
        }
        words.push(own[at]);
        before = Some(at);
    }
    words.join(APART)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(path: &str) -> Thing {
        let name = path.rsplit('/').next().unwrap_or(path);
        Thing::new(What::File(path.into()), name, 0.).detail(crate::list::folder(path))
    }

    fn rows(files: &Files) -> Vec<Found> {
        files.named.0.iter().map(Found::from).collect()
    }

    fn said(rows: &[Found]) -> Vec<String> {
        let say = |row: &Found| format!("{} | {}", row.name, row.detail);
        rows.iter().map(say).collect()
    }

    fn other(name: &str) -> Found {
        Found::from(&Thing::new(What::Page(name.into()), name, 0.))
    }

    #[test]
    fn a_project_full_of_one_name_is_one_row_that_leads_to_all() {
        let path = |n| format!("/Users/maya/Code/ferry-{n}/parts/boat-host/src/clipboard");
        let mut all: Vec<_> = (0..4).map(|n| (file(&path(n)), false)).collect();
        all.push((file("/Users/maya/Notes/clipboard.md"), true));
        let files = Files::new(all.clone(), true);
        let mut list = vec![other("clipboard, a page")];
        list.extend(rows(&files));
        list.push(other("clipboard, another"));
        let shown = files.part("clip", &mut list);
        assert_eq!(list.len(), 2);
        assert_eq!(
            said(&shown),
            ["clipboard.md | Notes", "All files | 5 with these words"]
        );
        let there = files.of("clip", "");
        assert_eq!(there[0].name, "clipboard.md");
        assert_eq!(there[1].detail, "ferry-0 › … › src");
        assert_eq!(files.of("clip", "FERRY-2 clipboard").len(), 1);
        assert!(files.of("harbour", "").is_empty());
        let some = Files::new(all, false).part("clip", &mut Vec::new());
        assert_eq!(said(&some), ["All files | Many with these words"]);
    }

    #[test]
    fn two_are_shown_and_never_the_same_name_twice() {
        let path = |n| format!("/Users/maya/Files/harbour {n}.pdf");
        let mut all: Vec<_> = (0..5).map(|n| (file(&path(n)), true)).collect();
        all.insert(1, (file("/Users/maya/Old/Harbour 0.pdf"), true));
        let files = Files::new(all, true);
        assert_eq!(files.named.0.len(), 5);
        // What was opened for these words stays, and counts.
        let mut list = vec![other("harbour, a note")];
        list.extend(rows(&files));
        list[3].score = PICKED;
        let shown = files.part("harbour", &mut list);
        assert_eq!(said(&list), ["harbour, a note | ", "harbour 2.pdf | Files"]);
        assert_eq!(
            said(&shown),
            ["harbour 0.pdf | Files", "All files | 6 with these words"]
        );
        // With nothing else there, the first of them stands large.
        let mut list = rows(&files);
        assert_eq!(files.part("harbour", &mut list).len(), 2);
        assert_eq!(list.len(), 1);
        // All that there are, are shown.
        let two = Files::new((0..2).map(|n| (file(&path(n)), true)).collect(), true);
        let mut list = vec![other("harbour, a note")];
        list.extend(rows(&two));
        assert_eq!(two.part("harbour", &mut list).len(), 2);
    }

    #[test]
    fn a_place_says_where_it_differs() {
        let place = |own: &[&str], others: &[&[&str]]| place(own, others.iter().copied());
        assert_eq!(place(&[], &[&["Code"]]), "Home folder");
        assert_eq!(place(&["Code"], &[&["Code", "a"]]), "Code");
        assert_eq!(place(&["a", "b", "c"], &[&["a", "x"]]), "a › b › c");
        let long = ["Code", "one", "x", "y", "z", "src"];
        assert_eq!(place(&long, &[&["Code", "two"]]), "one › … › src");
        let near = ["Code", "one", "x", "y", "src"];
        assert_eq!(place(&near, &[&["Code", "one", "x", "z"]]), "y › src");
        assert_eq!(
            place(&near, &[&["Code", "two"], &["Code", "one", "x", "z"]]),
            "one › x › y › src"
        );
    }
}
