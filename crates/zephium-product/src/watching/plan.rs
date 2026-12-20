use super::*;

pub const LOCAL_MINUTES: u32 = 360;
pub const LOCAL_LIMIT: usize = 8;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Rule {
    Change,
    Price(String, i64),
    Release(String),
    Merged,
    Equals(String),
}

impl Rule {
    pub fn parse(words: &str) -> Option<Self> {
        let words = words.trim().trim_end_matches(['.', '?']);
        if !safe(words, 500) {
            return None;
        }
        let lower = words.to_ascii_lowercase();
        if matches!(
            lower.as_str(),
            "changes" | "this changes" | "the text changes" | "it changes"
        ) {
            return Some(Self::Change);
        }
        if matches!(
            lower.as_str(),
            "merged" | "this is merged" | "the pull request is merged" | "it is merged"
        ) {
            return Some(Self::Merged);
        }
        if let Some((_, v)) = lower
            .rsplit_once("release ")
            .or_else(|| lower.strip_prefix("version ").map(|v| ("", v)))
        {
            let v = v.trim_start_matches('v');
            if v.contains('.') && v.split('.').all(|n| n.parse::<u32>().is_ok()) {
                return Some(Self::Release(v.into()));
            }
            return None;
        }
        for prefix in [
            "this is under ",
            "it is under ",
            "under ",
            "below ",
            "the price is below ",
            "the price drops below ",
        ] {
            if let Some(v) = lower.strip_prefix(prefix) {
                let (currency, n) = if let Some(v) = v.strip_prefix('$') {
                    ("USD", v)
                } else if let Some(v) = v.strip_prefix('€') {
                    ("EUR", v)
                } else if let Some(v) = v.strip_prefix('£') {
                    ("GBP", v)
                } else {
                    let (n, c) = v.split_once(' ')?;
                    (c, n)
                };
                let n = n.trim().parse::<i64>().ok()?;
                return (n > 0
                    && currency.len() == 3
                    && currency.bytes().all(|c| c.is_ascii_alphabetic()))
                .then(|| Self::Price(currency.to_ascii_uppercase(), n));
            }
        }
        words
            .strip_prefix("it says ")
            .filter(|v| safe(v, 400))
            .map(|s| Self::Equals(s.into()))
    }

    pub fn target(&self, at: PagePlace, signed: bool) -> Target {
        let condition = match self {
            Self::Price(currency, below)
                if !signed && at.quote.is_empty() && at.selector == "main" =>
            {
                return Target::Price {
                    currency: currency.clone(),
                    below: *below,
                    url: at.url,
                    product: None,
                }
            }
            Self::Price(_, below) => Condition::Below(*below),
            Self::Equals(text) => Condition::TextEquals(text.clone()),
            _ => Condition::Appeared,
        };
        Target::Place(Watch { at, condition })
    }
    pub fn matches(&self, value: &str) -> bool {
        match self {
            Self::Change | Self::Price(..) => false,
            Self::Merged => value.eq_ignore_ascii_case("merged"),
            Self::Equals(text) => value == text,
            Self::Release(want) => value.strip_prefix('v').unwrap_or(value) == want,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Options {
    pub card: CardId,
    pub at: PagePlace,
    pub words: String,
    pub minutes: u32,
    pub until: Option<i64>,
    pub urgent: bool,
    pub signed: bool,
    pub account: Option<String>,
    pub complete: Option<ResourceId>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Finding {
    pub id: String,
    pub before: Option<String>,
    pub after: String,
    pub at: i64,
    pub seen: bool,
    pub task: Option<ResourceId>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Remote {
    pub anchor: ResourceId,
    pub id: Option<String>,
    pub generation: u64,
    pub cursor: String,
    pub dirty: bool,
    pub reset: bool,
    pub removing: bool,
    pub feedback: Vec<(String, bool)>,
    pub next: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Plan {
    pub lines: Vec<String>,
    pub mark: Option<String>,
    pub options: Options,
    pub task_revision: Option<String>,
    pub findings: Vec<Finding>,
    pub muted: bool,
    pub remote: Option<Remote>,
}

pub struct Sync {
    pub remote: Remote,
    pub last: Option<Sample>,
    pub findings: Vec<Finding>,
    pub problem: Option<String>,
    pub deleted: bool,
    pub more: bool,
}

pub fn timestamp(at: i64) -> Option<String> {
    jiff::Timestamp::from_millisecond(at)
        .ok()
        .map(|t| t.to_string())
}
pub fn millis(text: &str) -> Option<i64> {
    Some(text.parse::<jiff::Timestamp>().ok()?.as_millisecond())
}

pub fn public_address(url: &str) -> bool {
    use zephium_core::work::{
        artifact::public_host,
        runtime::{path_class, WorkPathClass},
    };
    if !safe(url, 2048) || sites::personal_page(url) || path_class(url) == WorkPathClass::Action {
        return false;
    }
    let Some(raw) = url.strip_prefix("https://") else {
        return false;
    };
    let Ok(parsed) = url::Url::parse(url) else {
        return false;
    };
    let Some(domain) = parsed.domain() else {
        return false;
    };
    if !public_host(domain)
        || parsed.port().is_some()
        || !parsed.username().is_empty()
        || parsed.password().is_some()
        || matches!(
            domain.rsplit('.').next(),
            Some(
                "local"
                    | "localhost"
                    | "internal"
                    | "onion"
                    | "arpa"
                    | "lan"
                    | "home"
                    | "alt"
                    | "invalid"
                    | "test"
                    | "example"
                    | "corp"
            )
        )
        || !raw
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-._~/".contains(&b))
    {
        return false;
    }
    let raw = raw.to_ascii_lowercase();
    let forbidden = [
        "token",
        "access",
        "auth",
        "oauth",
        "authorize",
        "login",
        "logout",
        "sign",
        "signin",
        "session",
        "sessionid",
        "sid",
        "secret",
        "key",
        "apikey",
        "bearer",
        "password",
        "reset",
        "invite",
        "magic",
        "verify",
        "unsubscribe",
        "confirm",
        "private",
        "share",
        "signed",
        "signature",
        "sso",
        "callback",
        "redeem",
        "delete",
        "checkout",
        "account",
    ];
    !raw.split(['.', '/', '_', '-'])
        .any(|s| forbidden.contains(&s) || s.starts_with("eyj"))
        && !raw.split(['.', '/', '-']).any(|s| s.len() >= 32)
        && !raw
            .split(|c: char| !c.is_ascii_hexdigit())
            .any(|s| s.len() >= 20)
        && !parsed
            .path()
            .split('/')
            .any(|s| s.len() >= 36 && s.matches('-').count() >= 4)
}

impl Options {
    pub fn target(&self) -> Option<Target> {
        if !self.at.valid()
            || !safe(&self.at.url, 8192)
            || !safe(&self.at.selector, 2048)
            || (!self.at.quote.is_empty() && !safe(&self.at.quote, 4096))
            || self.minutes > 43200
            || self.until.is_some_and(|t| timestamp(t).is_none())
        {
            return None;
        }
        if let Some(owner) = &self.account {
            if !safe(owner, 512)
                || self.signed
                || self.at.selector != "main"
                || !public_address(&self.at.url)
                || !self.at.quote.is_empty()
                || self.minutes < 10
            {
                return None;
            }
        } else if self.minutes < LOCAL_MINUTES {
            return None;
        }
        let rule = Rule::parse(&self.words)?;
        if let Rule::Price(currency, _) = &rule
            && (self.signed || !self.at.quote.is_empty())
            && !matches!(currency.as_str(), "USD" | "GBP" | "EUR")
        {
            return None;
        }
        Some(rule.target(self.at.clone(), self.signed))
    }
}
impl Finding {
    fn valid(&self) -> bool {
        safe(&self.id, 64)
            && safe(&self.after, 1024)
            && self.before.as_ref().is_none_or(|v| safe(v, 1024))
    }
}
impl Plan {
    pub(super) fn new(options: Options) -> Self {
        let remote = options.account.as_ref().map(|_| Remote {
            anchor: ResourceId::generate(),
            id: None,
            generation: 0,
            cursor: "0".into(),
            dirty: true,
            reset: false,
            removing: false,
            feedback: vec![],
            next: None,
        });
        Self {
            lines: vec![],
            mark: None,
            options,
            task_revision: None,
            remote,
            muted: false,
            findings: vec![],
        }
    }
    pub(super) fn valid(&self, row: &Watching) -> bool {
        self.options.complete.is_some() == self.task_revision.is_some()
            && self.lines.len() <= 128
            && self.lines.iter().map(String::len).sum::<usize>() <= 32768
            && self.lines.iter().all(|s| safe(s, 1024))
            && self.mark.as_ref().is_none_or(|s| safe(s, 1024))
            && self.options.target().as_ref() == Some(&row.target)
            && self.options.signed == row.signed_in
            && self.options.minutes == row.minutes
            && self.options.account.is_some() == self.remote.is_some()
            && self.findings.len() <= HISTORY
            && self.findings.iter().all(Finding::valid)
            && self.remote.as_ref().is_none_or(|r| {
                r.cursor.parse::<u64>().is_ok()
                    && r.feedback.len() <= HISTORY
                    && r.feedback.iter().all(|(id, _)| id.parse::<u64>().is_ok())
                    && r.id.as_ref().is_none_or(|id| safe(id, 64))
            })
    }
    pub(super) fn add(&mut self, mut finding: Finding) -> Result<bool, Error> {
        if !finding.valid() {
            return Err(Error::Invalid);
        }
        if self.findings.iter().any(|f| f.id == finding.id) {
            return Ok(false);
        }
        if self.findings.len() >= HISTORY {
            self.findings.remove(0);
        }
        finding.seen |= self.muted;
        let notify = !finding.seen;
        self.findings.push(finding);
        Ok(notify)
    }
}
impl Watching {
    pub fn remote(&self) -> Option<&Remote> {
        self.plan.as_ref()?.remote.as_ref()
    }
    pub fn ended(&self, now: i64) -> bool {
        self.plan
            .as_ref()
            .and_then(|p| p.options.until)
            .is_some_and(|at| at <= now)
    }
    pub(super) fn scheduled(&self) -> bool {
        !self.paused
            || self
                .remote()
                .is_some_and(|r| r.dirty || r.removing || !r.feedback.is_empty())
    }
}
