//! A change as it is written between programs, read into lines to look at.

use zephium_ui::parts::session::{DiffKind, DiffLine, Told};

/// More lines than this of one file are not laid out.
const MOST: usize = 4_000;

/// Reads one file's change. Its lines carry the numbers they have now, and
/// those that went have none.
pub(in crate::shell) fn read(diff: &str) -> Vec<DiffLine> {
    let mut out: Vec<DiffLine> = Vec::new();
    let mut now = 1u32;
    let mut inside = Told::Plain;
    // A file that is new may come as its words alone.
    let whole = !diff.lines().any(|l| l.starts_with("@@"));
    let signs = ['+', '-', ' '];
    let alone = whole && diff.lines().any(|l| !l.is_empty() && !l.starts_with(signs));
    let mut within = false;
    for line in diff.lines() {
        if out.len() >= MOST {
            break;
        }
        if let Some(head) = line.strip_prefix("@@") {
            within = true;
            let from = numbers(head).unwrap_or(now);
            let left = from.saturating_sub(now);
            if left > 0 {
                let lines = if left == 1 { "line" } else { "lines" };
                out.push(DiffLine {
                    kind: DiffKind::Gap,
                    number: None,
                    words: format!("{left} {lines} as before").into(),
                    marked: vec![],
                    inside: Told::Plain,
                });
            }
            now = from;
            inside = Told::Plain;
            continue;
        }
        // The names of the file stand before the first stretch.
        let names = ["+++", "---"].iter().any(|h| line.starts_with(h)) && !within;
        let says = ["diff ", "index ", "\\ No"];
        if !whole && (names || says.iter().any(|h| line.starts_with(h))) {
            within &= !line.starts_with("diff ");
            continue;
        }
        let (kind, words) = match line.as_bytes().first() {
            _ if alone => (DiffKind::Added, line),
            Some(b'+') => (DiffKind::Added, &line[1..]),
            Some(b'-') => (DiffKind::Removed, &line[1..]),
            Some(b' ') => (DiffKind::Same, &line[1..]),
            _ if whole => (DiffKind::Added, line),
            _ => (DiffKind::Same, line),
        };
        let number = (kind != DiffKind::Removed).then_some(now);
        now += u32::from(number.is_some());
        let words = words.replace('\t', "    ");
        let began = inside;
        inside = leaves(&words, inside);
        out.push(DiffLine {
            kind,
            number,
            words: words.into(),
            marked: vec![],
            inside: began,
        });
    }
    pair(&mut out);
    out
}

/// Where the new lines of a stretch begin.
fn numbers(head: &str) -> Option<u32> {
    let after = head.split('+').nth(1)?;
    let digits = after.split(|c: char| !c.is_ascii_digit()).next()?;
    digits.parse().ok().map(|n: u32| n.max(1))
}

/// Whether a comment that runs over lines is still open after this one.
fn leaves(line: &str, inside: Told) -> Told {
    let (open, close) = (line.rfind("/*"), line.rfind("*/"));
    match (open, close, inside) {
        (Some(o), Some(c), _) if o > c => Told::Aside,
        (Some(_), None, _) => Told::Aside,
        (_, Some(_), _) => Told::Plain,
        _ => inside,
    }
}

/// Marks what differs where as many lines came as went.
fn pair(lines: &mut [DiffLine]) {
    let run = |lines: &[DiffLine], from: usize, kind| {
        lines[from..].iter().take_while(|l| l.kind == kind).count()
    };
    let mut at = 0;
    while at < lines.len() {
        let went = run(lines, at, DiffKind::Removed);
        let came = run(lines, at + went, DiffKind::Added);
        if went > 0 && went == came {
            for i in at..at + went {
                let (a, b) = (lines[i].words.clone(), lines[i + went].words.clone());
                if let Some((left, right)) = apart(&a, &b) {
                    lines[i].marked = vec![left];
                    lines[i + went].marked = vec![right];
                }
            }
        }
        at += (went + came).max(1);
    }
}

type Part = std::ops::Range<usize>;

/// The middle in which two lines differ, where most of them is the same.
fn apart(a: &str, b: &str) -> Option<(Part, Part)> {
    let same = |a: &mut dyn Iterator<Item = char>, b: &mut dyn Iterator<Item = char>| {
        let both = a.zip(b).take_while(|(a, b)| a == b);
        both.map(|(c, _)| c.len_utf8()).sum::<usize>()
    };
    let head = same(&mut a.chars(), &mut b.chars());
    let tail = same(&mut a[head..].chars().rev(), &mut b[head..].chars().rev());
    let (left, right) = (head..a.len() - tail, head..b.len() - tail);
    let kept = a[..head].trim_start().len() + tail;
    (kept * 3 > a.trim_start().len()).then_some((left, right))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_keep_their_numbers_over_what_is_left_out() {
        let lines =
            read("@@ -10,3 +10,3 @@\n a\n-let żółć = 1;\n+let żółw = 1;\n@@ -40 +40 @@\n+b");
        assert_eq!(lines[1].number, Some(10));
        assert_eq!((lines[2].number, lines[3].number), (None, Some(11)));
        assert_eq!(&lines[3].words[lines[3].marked[0].clone()], "w");
        assert_eq!(lines[5].number, Some(40));
    }

    #[test]
    fn a_new_file_is_new_to_its_last_line() {
        let words = "<style>\n  a { top: 0 }\n- one\n\n</style>";
        let whole = format!("@@ -0,0 +1,5 @@\n+{}\n", words.replace('\n', "\n+"));
        for told in [words, whole.as_str()] {
            let lines = read(told);
            assert!(lines.iter().all(|l| l.kind == DiffKind::Added));
            let shown: Vec<_> = lines.iter().map(|l| l.words.to_string()).collect();
            assert_eq!(shown.join("\n"), words);
            assert_eq!(lines[4].number, Some(5));
        }
        // A line that went may look like the name of a file.
        let lines = read("--- a/x\n+++ b/x\n@@ -1,2 +1 @@\n--- one\n a\ndiff --git a/y b/y\n--- a/y\n+++ b/y\n@@ -1 +1 @@\n-b\n+c");
        let kinds: Vec<_> = lines.iter().map(|l| l.kind).collect();
        use DiffKind::{Added, Removed, Same};
        assert_eq!(kinds, [Removed, Same, Removed, Added]);
    }
}
