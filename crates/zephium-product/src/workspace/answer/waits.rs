//! What waits for the person, each thing with who it is from, what they say
//! and what takes one press. Names, times, words and figures stand on a page
//! that was read, or not at all.
use super::known::Place;
use super::written::{line, named, unmarked, Pages};
use super::*;

#[derive(Clone, Default, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Wait {
    pub name: String,
    /// Where it is dealt with. Empty where no page of it was seen.
    pub url: String,
    pub who: String,
    pub when: Words,
    pub why: Words,
    /// Their own words, and the page they stand on.
    pub says: String,
    pub from: Citation,
    /// What the person could answer, for them to send.
    pub reply: String,
    /// What pressing it does, in a few words.
    pub press: String,
    /// What a change adds and takes away.
    pub change: Option<(u32, u32)>,
    pub steps: Vec<Passed>,
    /// The one that has to be done before this one.
    pub after: Option<u8>,
    /// It can wait.
    pub later: bool,
}

/// Something that has passed, or has not.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Passed {
    pub name: String,
    pub passed: bool,
    pub note: Words,
}

const MOST: usize = 24;
const STEPS: usize = 8;

/// The two amounts in "+1,046 -134", where a page gives both.
fn change(text: &str, pages: &Pages) -> Option<(u32, u32)> {
    let text = text.replace('−', "-");
    let amount = |sign: char| {
        let from = text.find(sign)? + 1;
        let digits: &str = text[from..]
            .split(|c: char| !(c.is_ascii_digit() || matches!(c, ',' | '.')))
            .next()?;
        let there = |s: &Source| {
            s.text
                .match_indices(digits)
                .any(|(at, _)| s.text[..at].ends_with([sign, '−', '-', '+']))
        };
        let plain: String = digits.chars().filter(char::is_ascii_digit).collect();
        (!plain.is_empty() && pages.sources.iter().any(there)).then(|| plain.parse().ok())?
    };
    Some((amount('+')?, amount('-')?))
}

/// What a line under a thing may begin with.
const KEYS: [&str; 8] = [
    "who", "when", "why", "says", "reply", "do", "change", "after",
];

impl Wait {
    /// Takes over one line under a thing. What it says and no page does goes.
    fn take(&mut self, key: &str, value: &str, pages: &Pages) -> bool {
        let words = || line(value, pages);
        let said = |words: &Words| {
            let all = (1..=pages.sources.len()).filter_map(|n| Citation::try_from(n).ok());
            let words = spoken(words);
            all.into_iter().find(|n| pages.says(*n, &words))
        };
        match key {
            "who" => {
                let name = spoken(&words());
                if pages.knows(&name) {
                    self.who = truncate(&name, 48).0;
                }
            }
            "when" => {
                let words = words();
                self.when = match pages.place(&words, 0) {
                    Place::Known(known) => known.words().to_vec(),
                    _ if said(&words).is_some() => words,
                    _ => vec![],
                };
            }
            "why" => self.why = words(),
            "says" => {
                let marks = ['"', '“', '”', '„', '«', '»', ' '];
                let words: Words = words().into_iter().filter(|s| s.page().is_none()).collect();
                if let Some(n) = said(&words) {
                    let plain = spoken(&words);
                    self.says = truncate(plain.trim_matches(marks), 600).0;
                    self.from = n;
                }
            }
            "reply" => {
                let marks = ['"', '“', '”', '„', '«', '»', ' '];
                self.reply = truncate(value.trim_matches(marks), 600).0;
            }
            "do" => self.press = truncate(&spoken(&words()), 48).0,
            "change" => self.change = change(value, pages),
            _ => return false,
        }
        true
    }

    fn holds(&self, pages: &Pages) -> bool {
        let line = |w: &Words| w.is_empty() || super::written::holds_line(w, pages);
        safe(&self.name, 512)
            && (self.url.is_empty() || valid_url(&self.url))
            && line(&self.when)
            && line(&self.why)
            && maybe(&self.who, 64)
            && maybe(&self.says, 1024)
            && maybe(&self.reply, 1024)
            && maybe(&self.press, 64)
            && (self.says.is_empty() || pages.get(self.from).is_some())
            && self.steps.len() <= STEPS
            && self
                .steps
                .iter()
                .all(|s| safe(&s.name, 160) && line(&s.note))
    }

    /// As plain lines, for the next question and for reading out.
    pub(super) fn plain(&self) -> String {
        let mut out = format!("{} ({})", self.name, self.url);
        for (name, words) in [
            ("from", self.who.clone()),
            ("when", plainly(&self.when)),
            ("why", plainly(&self.why)),
            ("they say", self.says.clone()),
            ("proposed reply", self.reply.clone()),
        ] {
            if !words.is_empty() {
                out.push_str(&format!("; {name}: {words}"));
            }
        }
        for step in &self.steps {
            let how = if step.passed { "passed" } else { "failed" };
            out.push_str(&format!("; {} {how} {}", step.name, plainly(&step.note)));
        }
        out
    }
}

impl From<Item> for Wait {
    fn from(item: Item) -> Self {
        Self {
            name: item.name,
            url: item.url,
            why: item.detail,
            ..Self::default()
        }
    }
}

impl Wait {
    /// Only what it is and why, as something that opens.
    pub fn item(&self) -> Item {
        Item {
            name: self.name.clone(),
            url: self.url.clone(),
            detail: self.why.clone(),
        }
    }
}

/// The longest run of things of which each has to wait for the one before.
pub(super) fn chain(items: &[Wait]) -> Vec<usize> {
    let mut longest = vec![];
    for i in 0..items.len() {
        let before = |i: &usize| items[*i].after.map(usize::from).filter(|b| b < i);
        let mut way: Vec<usize> = std::iter::successors(Some(i), before).collect();
        way.reverse();
        if way.len() > longest.len() {
            longest = way;
        }
    }
    longest.truncate(4);
    if longest.len() < 2 {
        longest.clear();
    }
    longest
}

/// Whether all of them hold and none waits for one after it.
pub(super) fn hold(items: &[Wait], pages: &Pages) -> bool {
    (1..=MOST).contains(&items.len())
        && items.iter().enumerate().all(|(i, item)| {
            item.holds(pages) && item.after.is_none_or(|before| usize::from(before) < i)
        })
}

/// `[what it is](address)` begins each, and the lines under it say more. What
/// can wait and has no address comes back as it was written.
pub(super) fn read<'a>(body: &'a str, pages: &Pages) -> (Vec<Wait>, Vec<&'a str>) {
    // Each with the number it was written under.
    let mut items: Vec<(usize, Wait)> = vec![];
    let (mut later, mut written, mut loose) = (false, 0, vec![]);
    for raw in body.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let text = unmarked(raw.trim_start_matches("**"));
        if text
            .trim_end_matches(':')
            .trim_matches('*')
            .eq_ignore_ascii_case("later")
        {
            later = true;
            continue;
        }
        let box_ = ["[x] ", "[X] ", "[ ] "]
            .iter()
            .find_map(|b| Some((*b, text.strip_prefix(b)?)));
        if let (Some((mark, rest)), Some((_, item))) = (box_, items.last_mut()) {
            let (name, note) = named(rest).unwrap_or((rest, ""));
            let (name, note) = (line(name, pages), line(note, pages));
            // Which page says so may be named with either.
            let page = name.iter().chain(&note).any(|s| s.page().is_some());
            if item.steps.len() < STEPS && (page || pages.states(&spoken(&name))) {
                item.steps.push(Passed {
                    name: truncate(&spoken(&name), 96).0,
                    passed: mark != "[ ] ",
                    note,
                });
            }
            continue;
        }
        if text.starts_with('[') && text.contains("](") {
            written += 1;
            let words = line(text, pages);
            let (name, url) = match words.first() {
                Some(Span::Link { words, url }) => (words.clone(), url.clone()),
                // An address nobody saw is left out, and the thing stays.
                Some(Span::Plain(all)) => {
                    let name = text[1..].split("](").next().unwrap_or(all);
                    (name.to_owned(), String::new())
                }
                _ => continue,
            };
            let named = usize::from(!url.is_empty());
            let mut why: Words = match named {
                1 => words[1..].to_vec(),
                _ => vec![],
            };
            if let Some(Span::Plain(t)) = why.first_mut() {
                *t = t
                    .trim_start_matches([' ', ':', ',', '-', '–', '—', '·'])
                    .to_owned();
            }
            why.retain(|s| !matches!(s, Span::Plain(t) if t.is_empty()));
            let twice = |(_, i): &(usize, Wait)| !url.is_empty() && i.url == url;
            if items.len() < MOST && !items.iter().any(twice) {
                items.push((
                    written,
                    Wait {
                        name: truncate(&name, 256).0,
                        url,
                        why,
                        later,
                        ..Wait::default()
                    },
                ));
            }
            continue;
        }
        let pair = named(text).map(|(key, value)| (key.to_lowercase(), value));
        let known = |(key, _): &(String, &str)| KEYS.contains(&key.as_str());
        let Some((key, value)) = pair.filter(known) else {
            if later {
                loose.push(text);
            }
            continue;
        };
        if key == "after" {
            let number = value.trim_start_matches('#').parse::<usize>().ok();
            let before = items.iter().rposition(|(n, _)| Some(*n) == number);
            let last = items.len().saturating_sub(1);
            if let (Some(before), Some((_, item))) =
                (before.filter(|b| *b < last), items.last_mut())
            {
                item.after = u8::try_from(before).ok();
            }
        } else if let Some((_, item)) = items.last_mut() {
            item.take(&key, value, pages);
        }
    }
    (items.into_iter().map(|(_, item)| item).collect(), loose)
}

#[cfg(test)]
mod tests {
    use super::super::written::tests::page;
    use super::*;

    #[test]
    fn what_waits_says_only_what_the_pages_do() {
        let pages = [
            page(
                "https://hub.example/398",
                "lenaq commented 5 hours ago does anybody still need this, or can I take it out? https://hub.example/new",
                false,
            ),
            page(
                "https://hub.example/run",
                "Status Failure build (windows-latest) succeeded sign failed. +1,046 -134",
                false,
            ),
        ];
        let body = "[Answer Lena](https://hub.example/398)\nwho: Lena\nwhen: 5 hours ago [1]\nsays: \"Does anybody still need this?\"\nwhy: 0.3 % still use it.\nreply: \"No, take it out.\"\n[The release](https://hub.example/run)\nwho: Omar\nafter: 1\nwhen: yesterday\nsays: I made this up\nchange: +1,046 −134 [2]\n- [x] Windows [2 \"build (windows-latest) succeeded\"]\n- [ ] sign: failed [2]\n- [x] never heard of\n[Answer Lena again](https://hub.example/398)\nlater:\n[Something new](https://hub.example/new): a wish\n[Elsewhere](https://evil.example/x): no\n";
        let (got, _) = read(body, &Pages::new(&pages, ""));
        assert_eq!(got.len(), 4);
        let lena = &got[0];
        assert_eq!((lena.who.as_str(), lena.from), ("Lena", 1));
        assert_eq!(spoken(&lena.when), "5 hours ago");
        assert_eq!(lena.says, "Does anybody still need this?");
        assert_eq!(lena.reply, "No, take it out.");
        let run = &got[1];
        assert_eq!((run.who.as_str(), run.says.as_str()), ("", ""));
        assert!(run.when.is_empty());
        assert_eq!((run.after, run.change), (Some(0), Some((1046, 134))));
        let steps: Vec<_> = run.steps.iter().map(|s| (&s.name[..], s.passed)).collect();
        assert_eq!(steps, [("Windows", true), ("sign", false)]);
        assert!(got[2].later && spoken(&got[2].why) == "a wish");
        assert_eq!(got[3].url, "");
        assert!(hold(&got, &Pages::new(&pages, "")));
    }
}
