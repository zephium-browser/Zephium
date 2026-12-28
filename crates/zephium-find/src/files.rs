//! Files the system found. Many can have the same name: two of them are shown,
//! the rest is behind one more row, and each says where it differs from the
//! others.

use std::collections::{BTreeSet, HashMap};

use crate::everywhere::PICKED;
use crate::{Found, Named, Thing, What};

/// So many of one name are shown by themselves.
const ALIKE: usize = 2;
/// The most folders that are named of where one lies.
const NAMED: usize = 4;
const APART: &str = " › ";

#[derive(Default)]
pub struct Files {
    /// What is looked through: of one name never more than are shown.
    pub named: Named,
    /// All of those of which there are more.
    alike: HashMap<String, Vec<Thing>>,
}

impl Files {
    /// `files` have the last used first. When not `all` of them were read,
    /// nobody knows how many there are.
    pub fn new(files: Vec<Thing>, all_read: bool) -> Self {
        let mut names: HashMap<String, Vec<Thing>> = HashMap::new();
        let mut order = Vec::new();
        for file in files {
            let name = file.name.to_lowercase();
            let same = names.entry(name.clone()).or_default();
            if same.is_empty() {
                order.push(name);
            }
            same.push(file);
        }
        let mut all = Self::default();
        for name in order {
            let Some(mut same) = names.remove(&name) else {
                continue;
            };
            tell_apart(&mut same);
            let named = &mut all.named.0;
            named.extend(same.iter().take(ALIKE).cloned());
            if same.len() > ALIKE {
                let more = if all_read {
                    format!("{} more with this name", same.len() - ALIKE)
                } else {
                    "More with this name".to_owned()
                };
                let (own, worth) = (same[0].name.clone(), same[ALIKE - 1].worth);
                let row = Thing::new(What::Files(own.clone()), own, worth - 0.01);
                named.push(row.detail(more));
                all.alike.insert(name, same);
            }
        }
        all
    }

    /// All with this name, called by where they are, for words that are in it.
    pub fn of(&self, name: &str, words: &str) -> Vec<Found> {
        let words = words.to_lowercase();
        let all = self.alike.get(&name.to_lowercase()).into_iter().flatten();
        let mut rows = Vec::new();
        for file in all {
            let What::File(path) = &file.what else {
                continue;
            };
            let place = match within(path).join(APART) {
                place if place.is_empty() => "Home folder".to_owned(),
                place => place,
            };
            let plain = place.to_lowercase();
            if words.split_whitespace().all(|word| plain.contains(word)) {
                rows.push(Found {
                    name: place,
                    detail: String::new(),
                    ..Found::from(file)
                });
            }
        }
        rows
    }

    /// The rows with those of one name together.
    pub fn put(&self, rows: Vec<Found>) -> Vec<Found> {
        let mut shown: HashMap<String, usize> = HashMap::new();
        // The row for the rest goes where the last of them is.
        let (more, rows): (Vec<_>, Vec<_>) = rows
            .into_iter()
            .partition(|row| matches!(row.what, What::Files(_)));
        let mut out = Vec::with_capacity(rows.len() + more.len());
        for mut row in rows {
            if let What::File(path) = &row.what {
                let name = row.name.to_lowercase();
                if let Some(same) = self.alike.get(&name) {
                    let many = shown.entry(name).or_default();
                    *many += 1;
                    if *many > ALIKE {
                        continue;
                    }
                    // One that was opened before for these words comes from
                    // memory.
                    let is = |file: &&Thing| matches!(&file.what, What::File(own) if own == path);
                    if let Some(file) = same.iter().find(is) {
                        row.detail.clone_from(&file.detail);
                    }
                }
            }
            out.push(row);
        }
        for row in more {
            let name = row.name.to_lowercase();
            let last = out.iter().rposition(|file| same_name(file, &name));
            out.insert(last.map_or(out.len(), |at| at + 1), row);
        }
        out
    }

    /// What of `new` can come in below `there`, where nothing may move.
    pub fn below(&self, there: &mut [Found], new: Vec<Found>) -> Vec<Found> {
        for row in there.iter_mut() {
            let mut named = self.named.0.iter();
            if let Some(file) = named.find(|file| file.what == row.what) {
                row.detail.clone_from(&file.detail);
            }
        }
        let mut new = self.put(new);
        let mut shown: HashMap<String, usize> = HashMap::new();
        for row in there.iter() {
            if matches!(row.what, What::File(_)) {
                *shown.entry(row.name.to_lowercase()).or_default() += 1;
            }
        }
        new.retain(|row| {
            if there.iter().any(|old| old.what == row.what) {
                return false;
            }
            if !matches!(row.what, What::File(_)) {
                return true;
            }
            let many = shown.entry(row.name.to_lowercase()).or_default();
            *many += 1;
            *many <= ALIKE
        });
        new
    }
}

/// Zephium's own places and the person's things come before their files. Only
/// a file that was opened before for these words keeps its place.
pub fn last(rows: Vec<Found>) -> Vec<Found> {
    let (mut own, mut files, mut sites) = (Vec::new(), Vec::new(), Vec::new());
    for row in rows {
        match row.what {
            What::File(_) if row.score >= PICKED => own.push(row),
            What::File(_) | What::Files(_) => files.push(row),
            // A site they have never been to isn't theirs.
            What::Site(_) if !files.is_empty() => sites.push(row),
            _ => own.push(row),
        }
    }
    own.extend(files);
    own.extend(sites);
    own
}

fn same_name(row: &Found, name: &str) -> bool {
    matches!(row.what, What::File(_)) && row.name.to_lowercase() == name
}

/// The folders it is in, without the disk and the person's own folder, which
/// say nothing.
pub(crate) fn within(path: &str) -> Vec<&str> {
    let mut parts: Vec<_> = path.split(['/', '\\']).collect();
    parts.pop();
    let home = match parts.as_slice() {
        ["", "Users" | "home", _, ..] | [_, "Users", _, ..] => 3,
        _ => 1,
    };
    parts.drain(..home.min(parts.len()));
    parts
}

/// Each says the folders in which it differs from the others, and its own.
fn tell_apart(same: &mut [Thing]) {
    if same.len() < 2 {
        return;
    }
    let path = |file: &Thing| match &file.what {
        What::File(path) => path.clone(),
        _ => String::new(),
    };
    let paths: Vec<_> = same.iter().map(path).collect();
    let all: Vec<_> = paths.iter().map(|path| within(path)).collect();
    for (i, file) in same.iter_mut().enumerate() {
        let others = all.iter().enumerate().filter(|(n, _)| *n != i);
        file.detail = place(&all[i], others.map(|(_, other)| other.as_slice()));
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

    #[test]
    fn many_of_one_name_are_two_and_a_row_for_the_rest() {
        let projects = ["ferry", "ferry-2", "ferry-old", "ferry-try"];
        let path = |name: &str| format!("/Users/maya/Code/{name}/parts/boat-host/src/clipboard");
        let mut all: Vec<_> = projects.iter().map(|name| file(&path(name))).collect();
        all.push(file("/Users/maya/Notes/clipboard.md"));
        let some = Files::new(all.clone(), false);
        assert_eq!(some.named.0[2].detail, "More with this name");
        let files = Files::new(all, true);
        let shown = files.put(rows(&files));
        assert_eq!(
            said(&shown),
            [
                "clipboard | ferry › … › src",
                "clipboard | ferry-2 › … › src",
                "clipboard | 2 more with this name",
                "clipboard.md | Notes",
            ]
        );
        assert_eq!(files.of("Clipboard", "").len(), 4);
        let old = files.of("clipboard", "OLD boat");
        assert_eq!(old.len(), 1);
        assert_eq!(old[0].name, "Code › ferry-old › parts › boat-host › src");
        // One from memory takes a place of the two, and says where it is.
        let third = Found::from(&file(&path("ferry-old")));
        let mut with = vec![third];
        with.extend(rows(&files));
        let shown = said(&files.put(with));
        assert_eq!(shown[0], "clipboard | ferry-old › … › src");
        assert_eq!(shown[2], "clipboard | 2 more with this name");
        assert_eq!(shown.len(), 4);
    }

    #[test]
    fn files_come_after_what_is_the_persons_own() {
        let path = |n| format!("/Users/maya/Files/harbour {n}.pdf");
        let files = Files::new((0..9).map(|n| file(&path(n))).collect(), true);
        let mut all = rows(&files);
        all[1].score = PICKED;
        for name in ["harbour, a note", "harbour, a page"] {
            all.push(Found::from(&Thing::new(What::Page(name.into()), name, 0.)));
        }
        let shown = last(files.put(all));
        assert_eq!(shown[0].name, "harbour 1.pdf");
        assert_eq!(shown[1].name, "harbour, a note");
        assert_eq!(shown[2].name, "harbour, a page");
        assert_eq!(shown.len(), 11);
    }

    #[test]
    fn nothing_that_is_there_moves_for_files_that_come() {
        let path = |n| format!("/Users/maya/Code/{n}/map.csv");
        let few = Files::new((0..2).map(|n| file(&path(n))).collect(), true);
        let mut there = rows(&few);
        let names: Vec<_> = there.iter().map(|row| row.what.clone()).collect();
        let more = Files::new((0..6).map(|n| file(&path(5 - n))).collect(), true);
        let new = more.below(&mut there, rows(&more));
        let still: Vec<_> = there.iter().map(|row| row.what.clone()).collect();
        assert_eq!(still, names);
        assert_eq!(said(&new), ["map.csv | 4 more with this name"]);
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
