//! The writer reads its own page once more, in the conversation it was
//! written in. It names the exact words that are wrong and what belongs
//! there. If that fails the answer stands.
use super::*;
use crate::workspace::answer::written::Left;

pub(in crate::workspace) type Fix = (String, String);

/// So many places are put right in one look.
const MOST: usize = 24;

/// What is asked. The lines are the writer's own.
pub(in crate::workspace) fn ask(doubtful: &[String], left: &Left, unsold: &[String]) -> String {
    let mut text = "Read your page once more against what you read, before they see it. Wrong is a figure, name, date or condition nobody states and you do not know for certain, a feature given to the wrong thing, a claim turned around, a choice that what you read speaks against. A sum from their figures is right if the arithmetic is.".to_owned();
    let mut list = |head: &str, lines: &[String]| {
        if lines.is_empty() {
            return;
        }
        text.push_str(head);
        for line in lines.iter().take(12) {
            text.push_str("\n- ");
            text.push_str(&truncate(line, 160).0);
        }
        text.push('\n');
    };
    list(
        " These lines hold figures found nowhere you looked. What you know for certain may stand:",
        doubtful,
    );
    list(" These values stand on no page you named, and leave the table if they stay so. Put the page that gives it, as [n]:", &left.missing);
    list(" The page you took the price from says that nobody can buy these today, or only used. Leave them out of your sentences too, and take another where one of them is your choice:", unsold);
    text.push_str(" Call nothing. Reply with JSON alone: {\"fixes\":[{\"wrong\":\"the words exactly as they stand, short and found once\",\"right\":\"what belongs there, in the same language, form and tone\"}]}. An empty list when all is right. A sentence that cannot be saved goes whole, with right empty. Never write about checking, pages or sources there.");
    text
}

/// Reads the reply. Anything but the list it was asked for is no correction.
pub(in crate::workspace) fn second(reply: &str) -> Vec<Fix> {
    #[derive(Deserialize)]
    struct Found {
        wrong: String,
        right: String,
    }
    #[derive(Deserialize)]
    struct Fixes {
        fixes: Vec<Found>,
    }
    let inner = reply
        .find('{')
        .zip(reply.rfind('}'))
        .and_then(|(a, b)| reply.get(a..=b));
    let read = inner.and_then(|json| serde_json::from_str::<Fixes>(json).ok());
    let fixes = read.into_iter().flat_map(|read| read.fixes);
    fixes.map(|f| (f.wrong, f.right)).collect()
}

/// The page without a line of a table, if another one is left below its head.
fn without_row(words: &str, row: &str) -> Option<String> {
    let lines: Vec<&str> = words.lines().collect();
    let mut found = lines.iter().enumerate().filter(|(_, l)| l.trim() == row);
    let (Some((at, _)), None) = (found.next(), found.next()) else {
        return None;
    };
    let rule = |l: &&str| l.contains("--") && l.chars().all(|c| "|-: ".contains(c));
    let table = |l: &&&str| l.trim_start().starts_with('|');
    let above = lines[..at].iter().rev().take_while(table).count();
    let below = lines[at + 1..].iter().take_while(table).count();
    let head = lines[at - above..at].iter().position(rule)?;
    if above - head - 1 + below == 0 {
        return None;
    }
    let kept = lines[..at].iter().chain(&lines[at + 1..]).copied();
    Some(kept.collect::<Vec<_>>().join("\n"))
}

/// Applies what names its place exactly once. A correction that could mean
/// two places, or would break a table, changes nothing.
pub(in crate::workspace) fn corrected(words: &str, fixes: &[Fix]) -> (String, usize) {
    let mut out = words.to_owned();
    let mut count = 0;
    let shape = |s: &str| s.matches(['|', '\n']).count();
    for (wrong, right) in fixes.iter().take(MOST) {
        let (wrong, right) = (wrong.trim(), right.trim());
        if right.is_empty() && wrong.starts_with('|') {
            if let Some(less) = without_row(&out, wrong) {
                out = less;
                count += 1;
            }
            continue;
        }
        if wrong.len() < 3
            || wrong == right
            || right.len() > 2048
            || right.contains("```")
            || shape(wrong) != shape(right)
            || !(right.is_empty() || safe(right, 2048))
            || out.matches(wrong).count() != 1
        {
            continue;
        }
        let Some((before, after)) = out.split_once(wrong) else {
            continue;
        };
        out = if right.is_empty() {
            // Nothing dangles where a clause was.
            let after = after.trim_start_matches(' ');
            let before = before.trim_end_matches(' ');
            let before = if after.starts_with(['[', '.']) {
                before.trim_end_matches([';', ','])
            } else {
                before
            };
            let gap = if after.starts_with('.') || before.ends_with('\n') {
                ""
            } else {
                " "
            };
            format!("{before}{gap}{after}")
        } else {
            format!("{before}{right}{after}")
        };
        count += 1;
    }
    (out, count)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_line_of_a_table_goes_whole_and_never_its_head_or_its_last() {
        let fix = |a: &str| [(a.to_owned(), String::new())];
        let text = "It folds.\n\n| | A | B |\n|---|---|---|\n| Costs | 5 | |\n| Weighs | 1 | 2 |\n\nSo it is.";
        let less = "It folds.\n\n| | A | B |\n|---|---|---|\n| Weighs | 1 | 2 |\n\nSo it is.";
        assert_eq!(corrected(text, &fix("| Costs | 5 | |")), (less.into(), 1));
        for stays in ["| Weighs | 1 | 2 |", "| | A | B |", "|---|---|---|"] {
            assert_eq!(corrected(less, &fix(stays)), (less.into(), 0));
        }
    }
    #[test]
    fn a_correction_changes_only_the_one_place_it_names() {
        let fix = |a: &str, b: &str| (a.to_owned(), b.to_owned());
        let text = "It weighs 264 g. The case weighs 100 g.";
        assert_eq!(
            corrected(text, &[fix("264 g", "254 g [1]"), fix("weighs", "is")]),
            ("It weighs 254 g [1]. The case weighs 100 g.".into(), 1)
        );
        assert_eq!(corrected(text, &[fix("300 g", "254 g")]).1, 0);
        let text = "It has a larger display; it is also red [2]. More.";
        assert_eq!(
            corrected(text, &[fix("it is also red", "")]).0,
            "It has a larger display [2]. More."
        );
        // A row stays a row.
        let row = "| A | 5 kg |\n| B | 6 kg |";
        assert_eq!(corrected(row, &[fix("| A | 5 kg |", "")]).1, 0);
        assert_eq!(corrected(row, &[fix("5 kg", "4 kg | [n]")]).1, 0);
    }

    #[test]
    fn only_the_list_it_was_asked_for_corrects() {
        let found = second("```json\n{\"fixes\":[{\"wrong\":\"a b\",\"right\":\"c\"}]}\n```");
        assert_eq!(found, [("a b".to_owned(), "c".to_owned())]);
        for reply in ["It is all right.", "{}", "{\"fixes\":[]}", "} {"] {
            assert!(second(reply).is_empty());
        }
    }
}
