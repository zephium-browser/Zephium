//! The lead's one question to the person: what it may ask, and what the
//! model reads back whatever the person does with it.

use serde_json::Value;

/// The option the app adds to every question: the run goes on either way.
pub(crate) const DECIDE: &str = "Decide for me";
pub(crate) const MAX_OPTION_CHARS: usize = 40;
const MAX_PROMPT_CHARS: usize = 200;

pub(crate) const LATE: &str = "Not asked: the person is asked once, before any part starts. Decide yourself: choose sensible values and state them as your assumption in the reply.";
pub(crate) const WAITING: &str =
    "Not run: wait for the person's answer to your question, then call it again with that answer.";
pub(crate) const REPLY_IS_A_QUESTION: &str = "Not published: a reply that only asks the person ends the run before any work. Put the question to them with ask (prompt and two to four options), then do the work with their answer.";

/// The prompt and options of a well-formed `ask`, the app's own option last.
pub(crate) fn shape(args: &Value) -> Result<(String, Vec<String>), String> {
    let prompt = args
        .get("prompt")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("");
    let options: Vec<String> = args
        .get("options")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::trim)
        .filter(|o| !o.is_empty() && !o.eq_ignore_ascii_case(DECIDE))
        .map(str::to_owned)
        .collect();
    let fits = |o: &String| o.chars().count() <= MAX_OPTION_CHARS;
    if prompt.is_empty()
        || prompt.chars().count() > MAX_PROMPT_CHARS
        || !(2..=4).contains(&options.len())
        || !options.iter().all(fits)
    {
        return Err(format!(
            "ask takes a prompt of at most {MAX_PROMPT_CHARS} characters and two to four options of at most {MAX_OPTION_CHARS} characters each; the app adds \"{DECIDE}\" itself."
        ));
    }
    let mut options = options;
    options.dedup();
    options.push(DECIDE.to_owned());
    Ok((prompt.to_owned(), options))
}

/// What the model reads once the question settled. `None`: the person let
/// the app decide, declined or did not answer; the run goes on regardless.
pub(crate) fn answered(answer: Option<&str>) -> String {
    match answer.map(str::trim).filter(|a| !a.is_empty() && *a != DECIDE) {
        Some(answer) => format!(
            "The person answered: {answer}. Do the work with it now; do not ask again."
        ),
        None => "The person left it to you. Choose sensible values, state them as your assumption in the reply, and do the work now; do not ask again.".to_owned(),
    }
}

/// Whether a reply's whole content is a question to the person.
pub(crate) fn only_asks(data: &Value) -> bool {
    let field = |key: &str| data.get(key).and_then(Value::as_str).unwrap_or("").trim();
    let has_more = ["figures", "points"].iter().any(|key| {
        data.get(*key)
            .and_then(Value::as_array)
            .is_some_and(|a| !a.is_empty())
    });
    if has_more {
        return false;
    }
    let said = format!("{} {}", field("headline"), field("text"));
    let mut ends = said
        .char_indices()
        .filter(|(i, c)| {
            matches!(c, '.' | '!' | '?')
                && said[i + c.len_utf8()..]
                    .chars()
                    .next()
                    .is_none_or(char::is_whitespace)
        })
        .map(|(_, c)| c)
        .peekable();
    ends.peek().is_some() && ends.all(|c| c == '?') && said.trim_end().ends_with('?')
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_question_takes_two_to_four_short_options_and_gets_decide_for_me() {
        let (prompt, options) =
            shape(&json!({"prompt":"When and how much?","options":["May 3 to 10, under €1,500","June, no limit"]}))
                .unwrap();
        assert_eq!(prompt, "When and how much?");
        assert_eq!(options.last().map(String::as_str), Some(DECIDE));
        assert_eq!(options.len(), 3);
        for bad in [
            json!({"prompt":"When?","options":["May"]}),
            json!({"prompt":"When?","options":["a","b","c","d","e"]}),
            json!({"prompt":"","options":["a","b"]}),
            json!({"prompt":"When?","options":["a", "x".repeat(41)]}),
            json!({"prompt":"When?","options":["May", DECIDE]}),
            json!({"prompt":"When?"}),
        ] {
            assert!(shape(&bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn deciding_declining_and_silence_all_go_on() {
        for answer in [None, Some(DECIDE), Some("  ")] {
            assert!(answered(answer).contains("Choose sensible values"));
        }
        assert!(answered(Some("June 2 to 9")).contains("June 2 to 9"));
    }

    #[test]
    fn only_a_reply_that_wholly_asks_is_a_question() {
        let asks = json!({"headline":"Pick dates and budget","text":"Which dates do you travel? What is your budget?"});
        assert!(only_asks(&asks));
        let asks = json!({"headline":"When do you travel?","text":"Which dates, and what budget?"});
        assert!(only_asks(&asks));
        let answer =
            json!({"headline":"6 nights in Lisbon?","text":"Flights from €120. Want me to book?"});
        assert!(!only_asks(&answer));
        let with_points = json!({"headline":"Which one?","text":"Which?","points":["A: 8 USD"]});
        assert!(!only_asks(&with_points));
        assert!(!only_asks(&json!({"headline":"Done","text":""})));
    }
}
