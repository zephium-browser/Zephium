//! "Give this to Codex": handing something to an agent in plain words, from
//! wherever they are said.

use zephium_host::cards::outside::protocol::Provider;

use super::model::known;
use super::*;

/// The most that goes along where only "this" was said of all that lies here.
const ALL: usize = 8;

/// What was asked for, in words that hand it to somebody.
#[derive(Clone, Debug, PartialEq)]
pub(in crate::shell) struct Handed {
    pub to: Provider,
    /// What to do, where they said it.
    pub words: String,
    /// They meant what they have before them.
    pub this: bool,
}

const THIS: &[&str] = &["this", "it", "that", "these", "those", "them"];
const DOES: &[&str] = &[
    "add",
    "build",
    "change",
    "clean",
    "design",
    "draw",
    "finish",
    "fix",
    "implement",
    "improve",
    "look",
    "make",
    "refactor",
    "repair",
    "solve",
    "test",
    "update",
    "write",
];

fn plain(word: &str) -> String {
    let ends = |c: char| !c.is_alphanumeric();
    word.trim_matches(ends).to_lowercase()
}

/// How many words from `at` on name one of these, and which.
fn name_at<'a>(words: &[&str], at: usize, here: &'a [Provider]) -> Option<(usize, &'a Provider)> {
    here.iter().find_map(|provider| {
        let (_, whole) = known(provider);
        let whole: Vec<_> = whole.split_whitespace().map(str::to_lowercase).collect();
        let same = |n: usize| {
            let said = words.get(at..at + n);
            said.is_some_and(|said| said.iter().zip(&whole).all(|(a, b)| plain(a) == *b))
        };
        let long = same(whole.len()).then_some(whole.len());
        // Of two words the first is enough.
        long.or_else(|| (whole.len() > 1 && same(1)).then_some(1))
            .map(|n| (n, provider))
    })
}

fn capital(words: &str) -> String {
    let mut letters = words.chars();
    let first = letters.next().into_iter().flat_map(char::to_uppercase);
    first.chain(letters).collect()
}

/// Whether these words hand something to one of the agents that are here.
/// Anything less plain than that is left for what it was typed into.
pub(in crate::shell) fn handed(said: &str, here: &[Provider]) -> Option<Handed> {
    let mut words: Vec<&str> = said.split_whitespace().collect();
    while words
        .first()
        .is_some_and(|w| ["please", "and", "now", "can", "could", "you"].contains(&&*plain(w)))
    {
        words.remove(0);
    }
    let this = |w: &str| THIS.contains(&&*plain(w));
    let first = plain(words.first()?);
    let after = |at: usize| words.get(at..).unwrap_or_default().join(" ");
    let told = |to: &Provider, words: String, this: bool| {
        let words = words.trim_start_matches(|c: char| !c.is_alphanumeric());
        let words = capital(words.strip_prefix("and ").unwrap_or(words));
        Some(Handed {
            to: to.clone(),
            words,
            this,
        })
    };
    match first.as_str() {
        // "Give this to Codex", "hand all of it over to Codex and …".
        "give" | "hand" | "pass" | "send" => {
            let to = words.iter().take(8).position(|w| plain(w) == "to")?;
            if !words[1..to].iter().any(|w| this(w)) {
                return None;
            }
            let (n, who) = name_at(&words, to + 1, here)?;
            told(who, after(to + 1 + n), true)
        }
        // "Let Codex fix this".
        "let" | "have" | "get" | "tell" | "ask" => {
            let (n, who) = name_at(&words, 1, here)?;
            let mut at = 1 + n;
            if words.get(at).is_some_and(|w| plain(w) == "to") {
                at += 1;
            }
            let does = plain(words.get(at)?);
            // A question is for whoever answers questions.
            if first == "ask" && !DOES.contains(&&*does) {
                return None;
            }
            told(who, after(at), words[at..].iter().any(|w| this(w)))
        }
        // "Start Codex on this".
        "start" | "use" => {
            let (n, who) = name_at(&words, 1, here)?;
            let at = 1 + n;
            let ends = words.len() == at;
            let does = words.get(at).map(|w| plain(w));
            match does.as_deref() {
                _ if ends => told(who, String::new(), false),
                Some("on" | "with" | "for") if this(words.get(at + 1)?) => {
                    told(who, after(at + 2), true)
                }
                Some("to") => told(who, after(at + 1), words[at..].iter().any(|w| this(w))),
                _ => None,
            }
        }
        does => {
            // "Codex, fix this".
            if let Some((n, who)) = name_at(&words, 0, here) {
                let speaks = words[n - 1].ends_with([',', ':']) && words.len() > n;
                return speaks
                    .then(|| told(who, after(n), words[n..].iter().any(|w| this(w))))
                    .flatten();
            }
            // "Fix this with Codex".
            let with = words
                .iter()
                .rposition(|w| ["with", "using"].contains(&&*plain(w)))?;
            let (n, who) = name_at(&words, with + 1, here)?;
            if !DOES.contains(&does) || with + 1 + n != words.len() {
                return None;
            }
            let does = &words[..with];
            told(who, does.join(" "), does.iter().any(|w| this(w)))
        }
    }
}

impl Shell {
    /// Who these words hand something to, if they do.
    pub(in crate::shell) fn hands_on(&self, words: &str) -> Option<Handed> {
        if self.store.link.private || words.len() > 4096 {
            return None;
        }
        handed(words, &self.working.installed)
    }

    /// Opens the field for whoever was named, with what they have before them
    /// and what they said. Nothing starts before they have seen it.
    pub(in crate::shell) fn give_over(
        &mut self,
        handed: Handed,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let open = self.open_page_id();
        let mut given: Vec<Given> = match open {
            Some(page) => self.given_card(page),
            None => self.chosen_things(cx),
        };
        // Only "this" was said, and what lies here is all there is.
        if given.is_empty() && handed.this {
            let cards = self.cards().iter().filter(|c| !self.is_run_card(c));
            let cards: Vec<_> = cards.map(|c| c.id).collect();
            if cards.len() <= ALL {
                given = cards.into_iter().flat_map(|c| self.given_card(c)).collect();
            }
        }
        if open.is_some() {
            self.show_aside(false, cx);
            self.go_back(window, cx);
        }
        self.begin_with(handed.to, given, handed.words, window, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_words_hand_it_to_whoever_is_named() {
        let here = [Provider::Claude, Provider::Codex];
        let hands = |said: &str| {
            let h = handed(said, &here)?;
            Some((h.to == Provider::Codex, h.words, h.this))
        };
        let told = |codex: bool, words: &str, this: bool| Some((codex, words.to_owned(), this));
        assert_eq!(hands("Give this to Codex"), told(true, "", true));
        assert_eq!(hands("give these to codex."), told(true, "", true));
        assert_eq!(
            hands("give this to Claude Code and fix the first one"),
            told(false, "Fix the first one", true)
        );
        assert_eq!(hands("let claude fix this"), told(false, "Fix this", true));
        assert_eq!(
            hands("Codex, make a page for Low tide"),
            told(true, "Make a page for Low tide", false)
        );
        assert_eq!(hands("fix this with codex"), told(true, "Fix this", true));
        assert_eq!(hands("start codex"), told(true, "", false));
        assert_eq!(hands("start codex on this"), told(true, "", true));
        for other in [
            "codex",
            "codex pricing",
            "claude code vs codex",
            "give codex access to my repo",
            "ask claude what a monad is",
            "how do I use codex",
            "best editor with codex",
            "give this to anna",
            "let it go",
        ] {
            assert_eq!(hands(other), None, "{other}");
        }
        assert!(handed("give this to codex", &[Provider::Claude]).is_none());
    }
}
