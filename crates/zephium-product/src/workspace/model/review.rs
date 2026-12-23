//! The writer reads its own page once more, in the conversation it was
//! written in. It names the exact words that are wrong and what belongs
//! there. If that fails the answer stands.
use super::*;
use crate::workspace::answer::written::Left;

pub(in crate::workspace) type Fix = (String, String);

/// What is asked. The lines are the writer's own.
pub(in crate::workspace) fn ask(doubtful: &[String], left: &Left, unsold: &[String]) -> String {
    let mut text = "Read your page once more, as someone who will act on it, against what you read. Wrong is a figure, name, date or condition nobody states and you do not know for certain, a feature given to the wrong thing, a value that does not answer its column or label, a claim turned around, a choice that what you read speaks against. A sum from their figures is right if the arithmetic is.".to_owned();
    if !doubtful.is_empty() {
        text.push_str(" These lines hold figures found nowhere you looked; what you know for certain may stand:\n");
        for line in doubtful {
            text.push_str("- ");
            text.push_str(line);
            text.push('\n');
        }
    }
    let Left { missing, unproven } = left;
    if !missing.is_empty() {
        text.push_str(" These places in your tables, facts and charts stay empty, because neither the page you named nor they themselves give the figure. Put the page that gives it, as [n], or the words without the figure. Several cells can be put right at once, each by its own words:\n");
        for line in missing.iter().take(12) {
            text.push_str("- ");
            text.push_str(&truncate(line, 160).0);
            text.push('\n');
        }
    }
    if !unproven.is_empty() {
        text.push_str(" These cells show no page yet, and leave the table if they stay so. Put behind each the few words of a page that say it, copied exactly and in its own language: None [3 \"does not use cookies\"], No public price [2 \"Talk to sales\"]. Where a cell's words stand more than once, wrong and right are its whole row:\n");
        for line in unproven.iter().take(12) {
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
    text.push_str(" Call nothing. Reply with JSON alone: {\"fixes\":[{\"wrong\":\"the words exactly as they stand, short and found once\",\"right\":\"what belongs there, in the same language, form and tone\"}]}. An empty list when all is right. A sentence that cannot be saved goes whole, with right empty. Never write about checking, pages or sources there, and leave the bars of a table alone.");
    text
}

/// Reads the reply. Anything but the list it was asked for is no correction.
pub(in crate::workspace) fn fixes(reply: &str) -> Vec<Fix> {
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
    inner
        .and_then(|json| serde_json::from_str::<Fixes>(json).ok())
        .into_iter()
        .flat_map(|f| f.fixes)
        .map(|f| (f.wrong, f.right))
        .collect()
}

/// Applies what names its place exactly once. A correction that could mean
/// two places, or would break a table, changes nothing.
pub(in crate::workspace) fn corrected(words: &str, fixes: &[Fix]) -> (String, usize) {
    let mut out = words.to_owned();
    let mut count = 0;
    let shape = |s: &str| s.matches(['|', '\n']).count();
    for (wrong, right) in fixes.iter().take(12) {
        let (wrong, right) = (wrong.trim(), right.trim());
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
        let found = fixes("```json\n{\"fixes\":[{\"wrong\":\"a b\",\"right\":\"c\"}]}\n```");
        assert_eq!(found, [("a b".to_owned(), "c".to_owned())]);
        for reply in ["It is all right.", "{}", "{\"fixes\":[]}", "} {"] {
            assert!(fixes(reply).is_empty());
        }
    }
}
