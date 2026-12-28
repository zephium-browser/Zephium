//! The writer reads its own page once more, in the conversation it was
//! written in. It names the exact words that are wrong and what belongs
//! there. If that fails the answer stands.
use super::*;
use crate::workspace::answer::written::Left;

pub(in crate::workspace) type Fix = (String, String);

/// What the second look came to.
#[derive(Default)]
pub(in crate::workspace) struct Second {
    pub fixes: Vec<Fix>,
    /// Why it takes another one now than they saw it take.
    pub turned: Option<String>,
}

/// So many places are put right in one look.
const MOST: usize = 24;

/// What is asked. The lines are the writer's own.
pub(in crate::workspace) fn ask(
    doubtful: &[String],
    left: &Left,
    unsold: &[String],
    unmarked: bool,
    took: Option<&str>,
    // Where they choose: what decides for them, as it was set out.
    reason: Option<&str>,
) -> String {
    let mut text = "Read your page once more, as someone who will act on it, against what you read. Wrong is a figure, name, date or condition nobody states and you do not know for certain, a feature given to the wrong thing, a value that does not answer its column or label, a row that tells more of one than of the others (what holds for one alone goes into a sentence, or the other's cell says exactly: not stated), your own opinion where a value belongs, a claim turned around, a choice that what you read speaks against. A sum from their figures is right if the arithmetic is.".to_owned();
    if !doubtful.is_empty() {
        text.push_str(" These lines hold figures found nowhere you looked; what you know for certain may stand:\n");
        for line in doubtful {
            text.push_str("- ");
            text.push_str(line);
            text.push('\n');
        }
    }
    let Left {
        missing,
        unproven,
        unlike,
        fuller,
    } = left;
    if !missing.is_empty() {
        text.push_str(" These places in your tables, facts and charts stay empty, because neither the page you named nor they themselves give the figure. Put the page that gives it, as [n], or the words without the figure. Several cells can be put right at once, each by its own words:\n");
        for line in missing.iter().take(12) {
            text.push_str("- ");
            text.push_str(&truncate(line, 160).0);
            text.push('\n');
        }
    }
    if !unproven.is_empty() {
        text.push_str(" These cells show no page yet, and leave the table if they stay so. Put behind each the few words of a page that say it, copied exactly and in its own language: None [3 \"does not use cookies\"], No public price [2 \"Talk to sales\"]. Where a cell's words stand more than once, or several cells of a row need it, wrong and right are its whole line. A row that asks what no page can say goes whole:\n");
        for line in unproven.iter().take(MOST) {
            text.push_str("- ");
            text.push_str(&truncate(line, 160).0);
            text.push('\n');
        }
    }
    if !unlike.is_empty() {
        text.push_str(" These cells give words where another one has a measured figure, and that compares nothing. Put there the figure a page gives for this one, or exactly these two words: not measured. Leave them only where the words are the whole answer to that row, such as none, or no public price:\n");
        for line in unlike.iter().take(12) {
            text.push_str("- ");
            text.push_str(&truncate(line, 160).0);
            text.push('\n');
        }
    }
    if !fuller.is_empty() {
        text.push_str(" These cells tell more than the others in their row do. Leave there only what the others tell too. The rest goes into a sentence, if it changes anything for them:\n");
        for line in fuller.iter().take(12) {
            text.push_str("- ");
            text.push_str(&truncate(line, 160).0);
            text.push('\n');
        }
    }
    if !unsold.is_empty() {
        text.push_str(" The page you took the price from says that nobody can buy these today, or only used. They leave the table by themselves: leave them out of your sentences too, and take another where one of them is your choice:\n");
        for name in unsold.iter().take(12) {
            text.push_str("- ");
            text.push_str(&truncate(name, 100).0);
            text.push('\n');
        }
    }
    if unmarked {
        text.push_str(" No name in your table is marked. If your first line would have them take one of these, put its name in the table in **bold**: wrong is the bar before it and the name, \"| Fold One\", right the same with the name in bold, \"| **Fold One**\".");
    }
    if let Some(decides) = reason {
        text.push_str(
            " Then ask yourself: what do they want it for, and does the reason you give name that?",
        );
        text.push_str(decides);
        text.push_str(" A reason that would be as good for any other use is none. If what you read says how these compare in what decides, and your paragraph does not, wrong is its first sentence as it stands and right the one that says it, with its page. If it speaks for another one, that is the choice, and the first line and the bold name change with it. If nothing you read says it, the sentence says in a few words that nobody does.");
    }
    if let Some(took) = took {
        text.push_str(&format!(" They have seen you take {}. Only if your corrections make it another one, correct the first line with them and add to the reply \"turned\":\"one short sentence, said to them, with what turned it round and the name of the one before\".", truncate(took, 100).0));
    }
    text.push_str(" Call nothing. Reply with JSON alone: {\"fixes\":[{\"wrong\":\"the words exactly as they stand, short and found once\",\"right\":\"what belongs there, in the same language, form and tone\"}]}. An empty list when all is right. A sentence that cannot be saved goes whole, with right empty, and so does a line of a table that they did not ask for and that says nothing about one of the things. Never write about checking, pages or sources there, and leave the bars of a table alone.");
    text
}

/// Reads the reply. Anything but the list it was asked for is no correction.
pub(in crate::workspace) fn second(reply: &str) -> Second {
    #[derive(Deserialize)]
    struct Found {
        wrong: String,
        right: String,
    }
    #[derive(Deserialize)]
    struct Fixes {
        fixes: Vec<Found>,
        turned: Option<String>,
    }
    let inner = reply
        .find('{')
        .zip(reply.rfind('}'))
        .and_then(|(a, b)| reply.get(a..=b));
    let Some(read) = inner.and_then(|json| serde_json::from_str::<Fixes>(json).ok()) else {
        return Second::default();
    };
    let turned = read.turned.map(|why| why.trim().to_owned());
    Second {
        fixes: (read.fixes.into_iter())
            .map(|f| (f.wrong, f.right))
            .collect(),
        turned: turned.filter(|why| safe(why, 240) && !why.contains('\n')),
    }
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
        assert_eq!(found.fixes, [("a b".to_owned(), "c".to_owned())]);
        let turned = second("{\"fixes\":[],\"turned\":\" It costs less. \"}").turned;
        assert_eq!(turned.as_deref(), Some("It costs less."));
        for reply in ["It is all right.", "{}", "{\"fixes\":[]}", "} {"] {
            assert!(second(reply).fixes.is_empty());
        }
    }
}
