//! The two lists against cookie questions, read for what refuses and nothing
//! else. uBlock Origin's marks what accepts by its sections and by a comment
//! before a rule; EasyList's marks nothing, so a rule that stores an answer
//! is taken only when the answer itself says no, or only that the question
//! was seen. What cannot be told is left out.
use crate::ListConditions;

/// uBlock Origin's list against cookie questions.
pub const UBLOCK_COOKIES: &str = "ublock-cookies";
/// EasyList's.
pub const EASYLIST_COOKIES: &str = "easylist-cookies";

/// A word in a comment that says the next rules take more than needed.
const TAKES_MORE: &[&str] = &[
    "accept",
    "aceept",
    "consent-wall",
    "functional",
    "social",
    "marketing",
    "analytic",
    "statistic",
    "targeting",
    "personali",
    "performance",
    "agree",
    "allow",
];
/// Words of a name or a control that stand for a yes.
const YES: &[&str] = &[
    "accept", "aceit", "acept", "accett", "akzept", "akcept", "zustimm", "agree", "allow", "grant",
    "approv", "optin", "opt-in", "opt_in", "permit", "enable", "confirm",
];
/// Words for what is stored beyond what is needed.
const OPTIONAL: &[&str] = &[
    "analy",
    "marketing",
    "statist",
    "track",
    "target",
    "social",
    "perform",
    "preference",
    "functional",
    "personal",
    "third",
    "youtube",
    "vimeo",
    "maps",
    "external",
    "media",
    "experience",
    "advert",
    "ads",
    "checkbox",
    "category",
    "all",
];
const NO: &[&str] = &[
    "reject",
    "declin",
    "refus",
    "deny",
    "denied",
    "denies",
    "disallow",
    "disagree",
    "not agree",
    "optout",
    "opt-out",
    "opt_out",
    "necessar",
    "essential",
    "mandatory",
    "required",
];
/// Those of them for what a site calls necessary.
const NEEDED: &[&str] = &["necessar", "essential", "mandatory", "required"];
/// Words of a name that only says the question was seen or is away.
const SEEN: &[&str] = &[
    "dismiss", "close", "hide", "hidden", "seen", "shown", "view", "display", "notif", "notice",
    "banner", "popup", "pop-up", "message", "msg", "modal", "prompt", "toast", "overlay", "read",
];
/// Answers that say no by themselves.
const REFUSALS: &[&str] = &[
    "false",
    "0",
    "no",
    "n",
    "off",
    "f",
    "deny",
    "denied",
    "decline",
    "declined",
    "reject",
    "rejected",
    "refuse",
    "refused",
    "disable",
    "disabled",
    "disagree",
    "disallow",
    "disapproved",
    "notaccepted",
    "forbidden",
    "none",
    "essential",
    "necessary",
    "required",
    "mandatory",
    "[]",
    "{}",
    "",
];

/// Pages our own rules answer, in `zephium_cookie_rules.txt`. Hidden by a
/// list and not answered by it they would stay empty.
const OURS: &[&str] = &["consent.google.", "consent.youtube.", "www.google."];

/// The site's own way back to the question, in its footer. It asks nobody.
const REOPENS: &[&str] = &[
    "##.ot-sdk-show-settings",
    "##.optanon-show-settings",
    "###ot-sdk-btn:not(button)",
];

fn has(text: &str, words: &[&str]) -> bool {
    words.iter().any(|word| text.contains(word))
}

/// Whether storing `value` under `name` refuses, or only closes the question.
fn refuses(name: &str, value: &str) -> bool {
    let name = name.to_ascii_lowercase();
    let value = value.trim_matches(['\'', '"']).to_ascii_lowercase();
    let more = [
        "nonnec", "non-nec", "non_nec", "unnec", "noness", "non-ess", "non_ess",
    ];
    let (yes, no) = (has(&name, YES), has(&name, NO) && !has(&name, &more));
    if REFUSALS.contains(&value.as_str()) {
        // "declined = false" takes the refusal back.
        return !no || !matches!(value.as_str(), "false" | "0" | "no" | "n" | "off" | "f");
    }
    if yes || has(&name, &more) || !no && has(&name, OPTIONAL) {
        return false;
    }
    let granted = [
        "accept", "allow", "agree", "grant", "approv", "all", "enable",
    ];
    !has(&value, &granted) && (no || has(&name, SEEN))
}

/// The record as it reads, without the coding sites wrap it in.
fn plain_record(value: &str) -> String {
    use base64::Engine as _;
    let text = value.trim_matches(['\'', '"']);
    let coded = base64::engine::general_purpose::STANDARD_NO_PAD;
    if (text.starts_with("eyJ") || text.starts_with("IlJ"))
        && let Ok(bytes) = coded.decode(text.trim_end_matches('='))
        && let Ok(text) = String::from_utf8(bytes)
    {
        return text.to_ascii_lowercase();
    }
    let bytes = text.as_bytes();
    let (mut out, mut at) = (Vec::new(), 0);
    while let Some(&byte) = bytes.get(at) {
        let code = bytes.get(at + 1..at + 3).filter(|_| byte == b'%');
        let code = code.and_then(|hex| std::str::from_utf8(hex).ok());
        let code = code.and_then(|hex| u8::from_str_radix(hex, 16).ok());
        at += if code.is_some() { 3 } else { 1 };
        out.push(code.unwrap_or(byte));
    }
    String::from_utf8_lossy(&out).to_ascii_lowercase()
}

/// Whether a consent string of the advertising industry's framework allows
/// no purpose and no special feature. `None` when it is none.
fn framework_refuses(value: &str) -> Option<bool> {
    let core = value.trim_matches(['\'', '"']).split('.').next()?;
    if core.len() < 36 || !core.starts_with(['C', 'B']) {
        return None;
    }
    let mut bits = Vec::new();
    for ch in core.bytes() {
        let six = match ch {
            b'A'..=b'Z' => ch - b'A',
            b'a'..=b'z' => ch - b'a' + 26,
            b'0'..=b'9' => ch - b'0' + 52,
            b'-' => 62,
            b'_' => 63,
            _ => return None,
        };
        bits.extend((0..6).rev().map(|n| six >> n & 1));
    }
    // Version 2; the features at 140, the purposes at 152.
    let version = bits[..6].iter().fold(0, |all, bit| all << 1 | bit);
    (version == 2).then(|| !bits.get(140..176).is_some_and(|all| all.contains(&1)))
}

/// Whether a whole record refuses: everything it names beyond what is needed
/// has a no behind it, and there is a no in it, or what is needed by name.
fn record_refuses(value: &str) -> bool {
    if let Some(refuses) = framework_refuses(value) {
        return refuses;
    }
    const NEGATIVE: &[&str] = &[
        "false",
        "0",
        "no",
        "n",
        "off",
        "denied",
        "deny",
        "rejected",
        "reject",
        "refused",
        "declined",
        "withdrawn",
        "null",
        "none",
        "disabled",
        "minus",
    ];
    let text = plain_record(value);
    // "c0002:1", "c2-1": a numbered part beyond the first is never needed.
    let text = text.replace("[]", " none ").replace("{}", " none ");
    // Each word, and whether a list or a record of its own follows it.
    let mut words: Vec<(&str, bool)> = Vec::new();
    let mut rest = text.as_str();
    while let Some(from) = rest.find(|ch: char| ch.is_ascii_alphanumeric() || ch == '_') {
        let word = &rest[from..];
        let end = word.find(|ch: char| !ch.is_ascii_alphanumeric() && ch != '_');
        let (word, after) = word.split_at(end.unwrap_or(word.len()));
        let between = after.find(|ch: char| ch.is_ascii_alphanumeric());
        let between = &after[..between.unwrap_or(after.len())];
        words.push((
            word,
            between.contains([':', '=']) && between.contains(['{', '[']),
        ));
        rest = after;
    }
    let blocked = text.starts_with("block") || text.starts_with('-') || text.contains("disagree");
    let mut no = blocked;
    for (at, (word, holds)) in words.iter().enumerate() {
        let next = words.get(at + 1).map_or("", |next| next.0);
        let numbered = word
            .strip_prefix(['c', 'g'])
            .and_then(|n| n.parse::<u32>().ok())
            .is_some_and(|n| n > 1);
        let yes = has(word, YES) && !has(word, NO) || has(word, OPTIONAL) || numbered;
        if yes && !holds && !blocked && !NEGATIVE.contains(&next) {
            return false;
        }
        no |= has(word, NO) || has(word, &["technical", "dismiss"]) || NEGATIVE.contains(word);
    }
    no
}

/// A rule's arguments. A comma inside one is escaped, or the whole is quoted.
fn arguments(call: &str) -> Vec<&str> {
    let (mut all, mut rest) = (Vec::new(), call);
    loop {
        rest = rest.trim_start();
        let quote = rest
            .chars()
            .next()
            .filter(|ch| matches!(ch, '"' | '\'' | '`'));
        let quoted = quote.and_then(|quote| {
            rest.match_indices(quote).skip(1).find_map(|(at, _)| {
                let after = rest[at + 1..].trim_start();
                (after.is_empty() || after.starts_with(',')).then_some((&rest[1..at], after))
            })
        });
        let (one, after) = quoted.unwrap_or_else(|| {
            let mut escaped = false;
            let end = rest.find(|ch: char| {
                let ends = ch == ',' && !escaped;
                escaped = ch == '\\' && !escaped;
                ends
            });
            rest.split_at(end.unwrap_or(rest.len()))
        });
        all.push(one.trim());
        let Some(next) = after.strip_prefix(',') else {
            return all;
        };
        rest = next;
    }
}

/// Whether the rule answers a question with anything but a refusal.
fn accepts(line: &str) -> bool {
    let Some((_, call)) = line.split_once("##+js(") else {
        return false;
    };
    let all = arguments(call.strip_suffix(')').unwrap_or(call));
    let at = |n: usize| all.get(n).copied().unwrap_or_default();
    match at(0).strip_suffix(".js").unwrap_or(at(0)) {
        "set-cookie"
        | "set-cookie-reload"
        | "set-local-storage-item"
        | "set-session-storage-item" => !refuses(at(1), at(2)),
        "trusted-set-cookie"
        | "trusted-set-cookie-reload"
        | "trusted-set-local-storage-item"
        | "trusted-set-session-storage-item" => {
            let value = at(2);
            let record = value.contains(['{', '[', '%', '=', ':', '|']) || value.len() > 16;
            let time = value.starts_with('$') && !value[1..].contains(':');
            if record && !time {
                !record_refuses(value)
            } else {
                !refuses(at(1), if time { "1" } else { value })
            }
        }
        "trusted-click-element" => {
            let pressed = at(1).to_ascii_lowercase();
            // "Only necessary" is a yes to something as well.
            let (yes, needed) = (has(&pressed, YES), has(&pressed, NEEDED));
            (yes || needed)
                && !NO
                    .iter()
                    .any(|no| !NEEDED.contains(no) && pressed.contains(no))
        }
        "set" | "set-constant" | "trusted-set" | "trusted-set-constant" => {
            matches!(at(2), "true" | "1" | "trueFunc" | "yes") && !refuses(at(1), "true")
        }
        _ => false,
    }
}

/// What is left of one of the two lists, and what was not taken over.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Refused {
    /// The rules, one to a line.
    pub rules: String,
    /// How many those are.
    pub kept: usize,
    /// Rules the list itself says take more than needed.
    pub marked: usize,
    /// Rules that store or press a yes, or where it cannot be told.
    pub accepting: usize,
    /// Rules for a page our own rules answer.
    pub ours: usize,
    /// Rules that hide the way back to the site's own settings.
    pub reopening: usize,
    /// Rules that stop a request. A question is answered, not kept from
    /// loading: that cannot be turned on and off for one site.
    pub requests: usize,
}

/// Takes from the list `id`, [`UBLOCK_COOKIES`] or [`EASYLIST_COOKIES`], what
/// hides a question, refuses or closes it.
pub fn refusing_rules(id: &str, text: &str) -> Refused {
    let mut all = Refused::default();
    let mut conditions = ListConditions::default();
    let mut reader = Refusing {
        marked: id == UBLOCK_COOKIES,
        section: false,
        comment: false,
    };
    // One product keeps the answer in one cookie and that it was given in
    // another. Where the answer we take is a refusal, its closing is taken
    // too, out of a section that is otherwise left out.
    let (mut answered, mut closing) = (std::collections::BTreeSet::new(), Vec::new());
    for line in text.lines().map(str::trim) {
        let there = conditions.keep(line);
        let keeps = reader.keeps(line);
        if !there || line.is_empty() || line.starts_with(['!', '[']) {
            continue;
        }
        if OURS.iter().any(|site| line.starts_with(site)) {
            all.ours += 1;
        } else if REOPENS.contains(&line) {
            all.reopening += 1;
        } else if !keeps {
            if accepts(line) {
                all.accepting += 1;
            } else {
                all.marked += 1;
                closing.extend(stores(line, "OptanonAlertBoxClosed"));
            }
        } else if !crate::compiler::looks_like_cosmetic_rule(line) {
            all.requests += 1;
        } else {
            let sites = stores(line, "OptanonConsent").map(|(sites, _)| sites);
            answered.extend(sites.into_iter().flat_map(|sites| sites.split(',')));
            all.rules.push_str(line);
            all.rules.push('\n');
            all.kept += 1;
        }
    }
    for (sites, call) in closing {
        let sites: Vec<_> = sites.split(',').filter(|s| answered.contains(s)).collect();
        if !sites.is_empty() {
            all.rules
                .push_str(&format!("{}##+js({call}\n", sites.join(",")));
            all.kept += 1;
        }
    }
    all
}

/// The sites and the call of a rule that stores the cookie `name`.
fn stores<'a>(line: &'a str, name: &str) -> Option<(&'a str, &'a str)> {
    let (sites, call) = line.split_once("##+js(")?;
    let all = arguments(call);
    (all[0] == "trusted-set-cookie" && all.get(1) == Some(&name)).then_some((sites, call))
}

/// Reads one of the two lists line by line.
struct Refusing {
    /// It says itself what accepts.
    marked: bool,
    /// In a section that takes more than needed.
    section: bool,
    /// After a comment that says so, up to the next comment or empty line.
    comment: bool,
}

impl Refusing {
    /// Whether the line is taken over.
    fn keeps(&mut self, line: &str) -> bool {
        if let Some(said) = line.strip_prefix('!').filter(|said| !said.starts_with('#')) {
            if self.marked {
                self.hears(&said.to_ascii_lowercase());
            }
            return true;
        }
        self.comment &= !line.is_empty();
        line.is_empty() || !self.section && !self.comment && !accepts(line)
    }

    fn hears(&mut self, said: &str) {
        if said.starts_with("!!") {
            // Its two halves: the plain rules, and those with more power.
            (self.section, self.comment) = (false, false);
        } else if said.starts_with('!') {
            // A section nobody has read yet is taken for one that accepts.
            self.section = !said.contains("reject all additional");
            self.comment = false;
        } else {
            let refuses = ["reject", "declin", "only necessary", "only mandatory"];
            self.comment = has(said, TAKES_MORE) && !has(said, &refuses);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[track_caller]
    fn taken(rule: &str, yes: bool) {
        assert_eq!(!accepts(&format!("a.example##+js({rule})")), yes, "{rule}");
    }

    #[test]
    fn a_plain_answer_is_taken_when_it_says_no_or_only_that_it_was_seen() {
        for (rule, yes) in [
            ("set-cookie, cookies_accepted, false", true),
            ("set-cookie, cookies_accepted, true", false),
            ("set-cookie, accept_cookies, essential", true),
            ("set-cookie, cookie-consent, 1", false),
            ("set-cookie, cookieConsent, denied", true),
            ("set-cookie, cookieConsent, accepted", false),
            ("set-cookie, DenyAllCookies, 1", true),
            ("set-cookie, DenyAllCookies, false", false),
            ("set-cookie, non-necessary_cookies, yes", false),
            ("set-cookie, cookie_banner_seen, true", true),
            ("set-cookie, cookie_notice_accepted, 1", false),
            ("set-cookie, cookielawinfo-checkbox-functional, yes", false),
            ("set-cookie, cookielawinfo-checkbox-analytics, no", true),
            ("set-local-storage-item, isTrackingAllowed, false", true),
            ("set-local-storage-item, analytics_cookies, true", false),
            ("set-session-storage-item, hidePopup, true", true),
            ("set-cookie, cookieNotice, accept-all", false),
            ("trusted-set-cookie, cookie-notice-hidden, $now$", true),
            ("trusted-set-cookie, cookie_accepted_at, $now$", false),
            ("trusted-set-cookie, choice, ACCEPTED", false),
            ("set, cookies.accepted, true", false),
            ("set, site.cookie_functional, true", false),
            ("set, site.cookieBannerShown, true", true),
            ("aeld, load, cookie", true),
        ] {
            taken(rule, yes);
        }
    }

    #[test]
    fn a_record_is_taken_when_everything_optional_in_it_is_refused() {
        for (value, yes) in [
            (r#"'{"necessary":true,"performance":false}'"#, true),
            (r#"'{"necessary":true,"performance":true}'"#, false),
            (r#"'{"categories":["analytics"],"revision":0}'"#, false),
            (r#"'{"categories":["necessary"],"revision":0}'"#, true),
            ("%7B%22marketing%22%3Afalse%7D", true),
            ("%7B%22marketing%22%3Atrue%7D", false),
            ("groups=C0001%3A1%2CC0002%3A0%2CC0003%3A0", true),
            ("groups=C0001%3A1%2CC0002%3A0%2CC0003%3A1", false),
            ("c1-1|c2-0|c3-0|consent-true", true),
            ("'block:performance\\,marketing'", true),
            ("eyJuZWNlc3NhcnkiOnRydWUsIm1hcmtldGluZyI6ZmFsc2V9", true),
            ("eyJuZWNlc3NhcnkiOnRydWUsIm1hcmtldGluZyI6dHJ1ZX0=", false),
            // What it says cannot be told.
            ("12562660:1", false),
            (r#"'{"Id":"c2457eddbecc20cb","CategoryID":4}'"#, false),
        ] {
            taken(&format!("trusted-set-cookie, consent, {value}"), yes);
        }
        // Nobody may do anything; and several purposes.
        taken("trusted-set-cookie, euconsent-v2, CPubvkAPubvkAAHABBENDMCgAAAAAAAAAB5YAAAAAAAA.YAAAAAAAAAAA", true);
        taken("trusted-set-cookie, euconsent-v2, CPywmUAPywmUAAHABBENDYCsAP_AAH_AAAAAJrNf_X__b2_r-_7_f_t0eY1P9", false);
    }

    #[test]
    fn a_button_is_pressed_when_it_refuses() {
        for (button, yes) in [
            (r#"button[title="I do not agree"]"#, true),
            (r#"button[title="I agree"]"#, false),
            ("#reject-all", true),
            ("#reject-non-essential", true),
            ("#only-essential", false),
            (r#"[data-test="cookie-necessary-button"]"#, false),
            (".accept", false),
        ] {
            taken(&format!("trusted-click-element, {button}"), yes);
        }
    }

    #[test]
    fn what_ublock_marks_as_taking_more_is_left_out_with_its_whole_section() {
        let list = "\
! Title: x
!!! Normal filters
a.example##.cookie
||a.example/cookie.js
!!! Trusted scriptlets---
!! Accept mandatory cookies / reject all additional cookies
b.example##+js(trusted-click-element, #no)
! consent-wall (accept)
c.example##+js(trusted-click-element, #wall)
c.example##.wall

d.example##+js(trusted-click-element, #reject)
e.example##+js(trusted-click-element, #accept-all)
!#if env_mobile
m.example##.cookie
!#endif
!! Needs additional cookies
f.example##+js(trusted-click-element, #more)
f.example##.more
!! Something new
g.example##.new
";
        let all = refusing_rules(UBLOCK_COOKIES, list);
        assert_eq!(
            all.rules,
            "a.example##.cookie\nb.example##+js(trusted-click-element, #no)\nd.example##+js(trusted-click-element, #reject)\n"
        );
        let counts = (all.kept, all.marked, all.accepting, all.requests);
        assert_eq!(counts, (3, 5, 1, 1));
        // A refusal is taken with the word that it was given, elsewhere or not.
        let list = "\
a.example##+js(trusted-set-cookie, OptanonConsent, groups=C0001%3A1%2CC0002%3A0)
b.example##+js(trusted-set-cookie, OptanonConsent, groups=C0001%3A1%2CC0002%3A1)
!! Needs additional cookies
a.example,b.example,c.example##+js(trusted-set-cookie, OptanonAlertBoxClosed, $currentDate$, 1year)
";
        let all = refusing_rules(UBLOCK_COOKIES, list);
        assert!(all.rules.ends_with(
            "\na.example##+js(trusted-set-cookie, OptanonAlertBoxClosed, $currentDate$, 1year)\n"
        ));
        assert_eq!((all.kept, all.marked, all.accepting), (2, 1, 1));
        let all = refusing_rules(EASYLIST_COOKIES, "##.ot-sdk-show-settings\n##.ask\n");
        assert_eq!((all.rules.as_str(), all.reopening), ("##.ask\n", 1));
        // EasyList's comments name what a rule hides, not what it does.
        let all = refusing_rules(EASYLIST_COOKIES, "!! .cookie-accept\n##.cookie-accept\n");
        assert_eq!(all.kept, 1);
    }

    /// The decision is made again over what the app carries.
    #[test]
    fn nothing_shipped_says_yes() {
        for line in crate::questions::shipped_rules() {
            assert!(!accepts(&line), "{line}");
        }
    }
}
