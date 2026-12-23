//! Whether what an agent reported it changed is all that changed. Each engine
//! tells it in its own way: a patch with any amount of lines around it, one
//! piece for another, or a whole file. Whatever the way, the reports applied
//! to the file as it was have to give the file as it is, sign for sign.

/// So many readings of a report are followed. More is no proof.
const WAYS: usize = 8;

pub(super) fn explains(old: &str, reports: &[String], new: &str) -> bool {
    if old == new || reports.is_empty() {
        return false;
    }
    let mut now = vec![old.to_owned()];
    for (at, report) in reports.iter().enumerate() {
        let last = (at + 1 == reports.len()).then_some(new);
        let mut next: Vec<String> = Vec::new();
        for text in &now {
            if steps(text, report, last, &mut next).is_none() {
                return false;
            }
        }
        now = next;
    }
    now.iter().any(|text| text == new)
}

/// Every text `report` can mean, made from `text`. With an `end` only that one
/// is of interest. None where there are too many.
fn steps(text: &str, report: &str, end: Option<&str>, out: &mut Vec<String>) -> Option<()> {
    let mut found = |made: String| {
        if end.is_some_and(|end| end != made) || out.contains(&made) {
            return Some(());
        }
        out.push(made);
        (out.len() <= WAYS).then_some(())
    };
    let Some(start) = report.find("@@ -") else {
        // The whole of a file that is new, or of one that is gone.
        if text.is_empty() {
            found(report.to_owned())?;
        } else if text == report {
            found(String::new())?;
        }
        return Some(());
    };
    let patch = &report[start..];
    if let Some(made) = apply(text, patch) {
        found(made)?;
    }
    let mut now = vec![text.to_owned()];
    let pieces = pieces(patch).unwrap_or_default();
    for (at, (gone, come)) in pieces.iter().enumerate() {
        let last = at + 1 == pieces.len();
        let mut next: Vec<String> = Vec::new();
        for text in &now {
            for made in exchanged(text, gone, come) {
                if last {
                    found(made)?;
                } else if !next.contains(&made) {
                    next.push(made);
                    if next.len() > WAYS {
                        return None;
                    }
                }
            }
        }
        now = next;
    }
    Some(())
}

/// A patch as every tool writes it. Each line of it has to fit.
fn apply(text: &str, patch: &str) -> Option<String> {
    let old: Vec<&str> = text.split_inclusive('\n').collect();
    let (mut out, mut at) = (String::with_capacity(text.len()), 0);
    let mut lines = patch.split_terminator('\n').peekable();
    while let Some(head) = lines.next() {
        let (from, had, has) = numbers(head)?;
        // Nothing was there: it comes behind the line that is named.
        let from = if had == 0 { from } else { from.checked_sub(1)? };
        out.extend(old.get(at..from)?.iter().copied());
        at = from;
        let (mut left, mut right) = (had, has);
        while left > 0 || right > 0 {
            let line = lines.next()?;
            let (sign, words) = line.split_at_checked(1).unwrap_or((" ", ""));
            let ends = lines.next_if(|l| l.starts_with('\\')).is_none();
            let whole = format!("{words}{}", if ends { "\n" } else { "" });
            if sign != "+" {
                // An engine that leaves the last mark out says nothing of it.
                let was = *old.get(at)?;
                if was != whole && (was.ends_with('\n') || was != words) {
                    return None;
                }
                (at, left) = (at + 1, left.checked_sub(1)?);
                if sign == " " {
                    out.push_str(was);
                }
            }
            match sign {
                "+" => out.push_str(&whole),
                " " | "-" => {}
                _ => return None,
            }
            if sign != "-" {
                right = right.checked_sub(1)?;
            }
        }
    }
    out.extend(old.get(at..)?.iter().copied());
    Some(out)
}

/// Where a part of a patch begins, and how many lines it had and has.
fn numbers(head: &str) -> Option<(usize, usize, usize)> {
    let (old, rest) = head.strip_prefix("@@ -")?.split_once(" +")?;
    let (new, _) = rest.split_once(" @@")?;
    let two = |s: &str| match s.split_once(',') {
        Some((at, many)) => Some((at.parse().ok()?, many.parse().ok()?)),
        None => Some((s.parse().ok()?, 1)),
    };
    let (from, had) = two(old)?;
    Some((from, had, two(new)?.1))
}

/// One piece for another, told without where it is: "@@ -1,2 +1,3 @@", then
/// all that went and all that came.
fn pieces(patch: &str) -> Option<Vec<(String, String)>> {
    let mut all = Vec::new();
    let mut lines = patch.lines();
    while let Some(head) = lines.next() {
        let (from, had, has) = numbers(head)?;
        if from != 1 {
            return None;
        }
        let mut take = |many: usize, sign: char| {
            let some = (0..many).map(|_| lines.next()?.strip_prefix(sign));
            some.collect::<Option<Vec<_>>>().map(|l| l.join("\n"))
        };
        all.push((take(had, '-')?, take(has, '+')?));
    }
    Some(all)
}

fn exchanged(text: &str, gone: &str, come: &str) -> Vec<String> {
    if gone.is_empty() {
        // A file that was written anew.
        return vec![come.to_owned(), format!("{come}\n")];
    }
    let mut out = Vec::new();
    let line = format!("{gone}\n");
    let ways = [
        (gone, come.to_owned()),
        (&line, format!("{come}\n")),
        (&line, come.to_owned()),
    ];
    for (gone, come) in ways {
        for (at, _) in text.match_indices(gone).take(WAYS + 1) {
            let (before, after) = (&text[..at], &text[at + gone.len()..]);
            out.push(format!("{before}{come}{after}"));
        }
        if text.matches(gone).nth(1).is_some() {
            out.push(text.replace(gone, &come));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::explains;
    use crate::protocol::replacement;

    fn told(old: &str, reports: &[&str], new: &str) -> bool {
        let reports: Vec<_> = reports.iter().map(|r| (*r).to_owned()).collect();
        explains(old, &reports, new)
    }

    #[test]
    fn a_report_explains_a_change_in_every_way_it_is_told() {
        let old = "a\nb\nc\nd\ne\nf\n";
        let new = "a\nb\nX\nd\ne\nf\n";
        // With no, one and three lines around it.
        assert!(told(old, &["@@ -3 +3 @@\n-c\n+X\n"], new));
        assert!(told(old, &["@@ -2,3 +2,3 @@\n b\n-c\n+X\n d"], new));
        let labelled = "--- a/x\n+++ b/x\n@@ -1,6 +1,6 @@\n a\n b\n-c\n+X\n d\n e\n f\n";
        assert!(told(old, &[labelled], new));
        // Between two lines, and an empty line without its space.
        assert!(told("a\n\nb\n", &["@@ -1,0 +2 @@\n+x\n"], "a\nx\n\nb\n"));
        assert!(told("a\n\nb\n", &["@@ -2,2 +2,1 @@\n\n-b\n"], "a\n\n"));
        // Without an end to the last line.
        let bare =
            "@@ -1 +1 @@\n-a\n\\ No newline at end of file\n+b\n\\ No newline at end of file\n";
        assert!(told("a", &[bare], "b"));
        // A piece of a line, a line that goes, and a whole file.
        assert!(told(
            "f(1);\ng();\n",
            &[&replacement("1", "2")],
            "f(2);\ng();\n"
        ));
        assert!(told("a\nb\n", &[&replacement("a\n", "")], "b\n"));
        assert!(told("a\n", &[&replacement("", "x\ny\n")], "x\ny\n"));
        assert!(told("", &["x\ny\n"], "x\ny\n"));
        // One after the other.
        let twice = [&*replacement("a", "b"), "@@ -1,2 +1,2 @@\n b\n-c\n+d\n"];
        assert!(told("a\nc\n", &twice, "b\nd\n"));
    }

    #[test]
    fn nothing_but_what_was_reported_is_explained() {
        let patch = "@@ -2,3 +2,3 @@\n b\n-c\n+X\n d\n";
        for new in [
            // Somebody else wrote as well: far away, right there, at the end.
            "a!\nb\nX\nd\ne\n",
            "a\nb\nX!\nd\ne\n",
            "a\nb\nX\nd\ne\nmine\n",
            "a\nb\nX\nd\ne",
            // It was not made at all.
            "a\nb\nc\nd\nE\n",
        ] {
            assert!(!told("a\nb\nc\nd\ne\n", &[patch], new), "{new:?}");
        }
        // It speaks of another file than the one that was there.
        assert!(!told("a\nB\nc\nd\ne\n", &[patch], "a\nB\nX\nd\ne\n"));
        assert!(!told("a\n", &[&replacement("a", "b")], "b\nmine\n"));
        assert!(!told("a\n", &[&replacement("", "x\n")], "x\nmine\n"));
        assert!(!told("a\n", &[&replacement("z", "b")], "b\n"));
        assert!(!told("a\n", &["x\n"], "x\n"));
        for broken in [
            "@@ -9,1 +9,1 @@\n-a\n+b\n",
            "@@ -1,2 +1,1 @@\n-a\n",
            "@@ -x +1 @@\n",
            "@@ -0 +1 @@\n-a\n+b\n",
            "",
        ] {
            assert!(!told("a\n", &[broken], "b\n"), "{broken:?}");
        }
        // Too many ways to read it.
        let many = "a ".repeat(40);
        let unclear = [&*replacement("a", "b"), &*replacement("a", "b")];
        assert!(!told(&many, &unclear, &many.replacen('a', "b", 2)));
    }
}
