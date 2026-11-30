use super::{DeskPageId, ThreadId, WorkEnvironmentId, WorkId};
use crate::home::SearchId;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

pub const LIVE_MAP_PAGES: usize = 3;
pub const MAP_PIN_LIMIT: u8 = 6;
pub const LEDGER_LIMIT: usize = 128;
pub const THREAD_PAGE_LIMIT: u16 = 32;

pub fn valid_moment(id: &str) -> bool {
    WorkId::parse(id).is_some()
        || SearchId::parse(id).is_some_and(|s| s.to_string() == id && s.0 != 0)
}

pub fn valid_thread_page(after: Option<&str>, limit: u16) -> bool {
    (1..=THREAD_PAGE_LIMIT).contains(&limit) && after.is_none_or(valid_moment)
}

fn tokens(query: &str) -> BTreeSet<String> {
    if query.len() > super::MAX_WORK_TEXT_BYTES
        || query.chars().any(|c| c.is_control() && !c.is_whitespace())
    {
        return BTreeSet::new();
    }
    query
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .take(64)
        .map(str::to_lowercase)
        .filter(|word| {
            !matches!(
                word.as_str(),
                "a" | "an" | "and" | "for" | "of" | "the" | "to" | "what" | "is"
            )
        })
        .collect()
}

pub fn follows_topic(query: &str, recent: &[String]) -> bool {
    let query = tokens(query);
    !query.is_empty()
        && recent.iter().take(9).any(|text| {
            let other = tokens(text);
            let shared = query.intersection(&other).count();
            shared > 0 && shared * 2 >= query.len() + other.len() - shared
        })
}

#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ContactKind {
    Engine,
    CookielessRead,
    EngineIcon,
    FallbackIcon,
}

#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[derive(Clone, Serialize)]
pub struct MomentContact {
    pub host: String,
    pub kind: ContactKind,
}

impl MomentContact {
    pub fn from_url(url: &url::Url, kind: ContactKind) -> Option<Self> {
        matches!(url.scheme(), "http" | "https").then_some(())?;
        let host = url.host_str()?;
        (host.len() <= 253).then(|| Self {
            host: host.into(),
            kind,
        })
    }

    pub fn valid(&self) -> bool {
        self.host.len() <= 253
            && url::Host::parse(&self.host).is_ok_and(|h| h.to_string() == self.host)
    }
}

#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MomentKind {
    Search,
    Agent,
}

#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[derive(Clone, Serialize)]
pub struct OpenedPageView {
    pub id: DeskPageId,
    pub title: String,
    pub host: String,
    pub frame_ref: Option<String>,
    #[serde(skip)]
    pub frame_revision: u64,
    pub scroll: i32,
    pub opened_at: f64,
    pub pinned: bool,
}

#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[derive(Clone, Serialize)]
pub struct MomentView {
    pub id: String,
    pub kind: MomentKind,
    pub query: String,
    pub engine: Option<crate::search::SearchEngine>,
    pub agent: Option<String>,
    pub at: f64,
    pub map_ref: Option<String>,
    pub result_ref: Option<String>,
    pub source_moment: Option<String>,
    pub pages: Vec<OpenedPageView>,
    pub contacted_hosts: u16,
}

#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[derive(Clone, Serialize)]
pub struct ThreadView {
    pub id: ThreadId,
    pub title: String,
    pub created: f64,
    pub updated: f64,
    pub moments: Vec<MomentView>,
}

#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[derive(Clone, Serialize)]
pub struct DeskThreads {
    pub profile: crate::ids::ProfileId,
    pub desk: WorkEnvironmentId,
    pub threads: Vec<ThreadView>,
    pub next: Option<String>,
    pub pin_limit: u8,
}

#[derive(Clone)]
pub enum ThreadAction {
    List {
        after: Option<String>,
        limit: u16,
    },
    Move {
        moment: String,
        thread: ThreadId,
    },
    Split {
        moment: String,
    },
    Pin {
        page: DeskPageId,
        pinned: bool,
    },
    Ledger {
        moment: String,
    },
    Contact {
        moment: String,
        contact: MomentContact,
    },
}

impl ThreadAction {
    pub fn validate(&self) -> Result<(), super::WorkError> {
        let valid = match self {
            Self::List { limit, after } => valid_thread_page(after.as_deref(), *limit),
            Self::Move { moment, .. } | Self::Split { moment } | Self::Ledger { moment } => {
                valid_moment(moment)
            }
            Self::Contact { moment, contact } => valid_moment(moment) && contact.valid(),
            Self::Pin { .. } => true,
        };
        valid.then_some(()).ok_or(super::WorkError::Invalid)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn joins_at_half_the_distinct_tokens() {
        let recent = ["Rust browser".into()];
        assert!(follows_topic("rust", &recent));
        assert!(follows_topic("Rust browser memory", &recent));
        assert!(!follows_topic("rust problems", &recent));
        for bad in ["", "the is", "---", "Rust\0browser", &"rust ".repeat(2000)] {
            assert!(!follows_topic(bad, &recent));
        }
    }

    #[test]
    fn contact_discards_everything_but_the_host() {
        let url =
            url::Url::parse("https://user:secret@Example.org:999/private?q=secret#token").unwrap();
        let contact = MomentContact::from_url(&url, ContactKind::Engine).unwrap();
        assert_eq!(contact.host, "example.org");
        assert!(contact.valid());
        assert!(!MomentContact {
            host: url.to_string(),
            ..contact
        }
        .valid());
    }
}
