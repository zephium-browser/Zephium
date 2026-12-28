//! What words do by themselves, whatever the person has: an address, a site
//! searched by its key, a sum, a time to focus, a task.

use zephium_core::{
    navigation,
    product::ProfileId,
    search::{SearchEngine, ShortcutRegistry},
    time::FocusPlan,
};
use zephium_search::{Action, Field, InstantAnswer, Suggestion};

/// Reads words with one profile's own sites and search engine.
pub struct Reader {
    profile: ProfileId,
    field: Field,
    shortcuts: ShortcutRegistry,
    engine: SearchEngine,
    /// The address of an engine the person set up.
    template: String,
}

/// What complete words mean, before anything is looked for.
#[derive(Clone, Debug, PartialEq)]
pub enum Meant {
    Address(String),
    /// A site by its key: its address with the words, its name, the words.
    Site {
        url: String,
        name: String,
        words: String,
    },
    Answer(InstantAnswer),
    Focus(u16),
    Task(String),
}

impl Reader {
    pub fn new(
        profile: ProfileId,
        shortcuts: ShortcutRegistry,
        engine: SearchEngine,
        template: String,
    ) -> Self {
        Self {
            profile,
            field: Field::new(profile, []).with_shortcuts(shortcuts.clone()),
            shortcuts,
            engine,
            template,
        }
    }

    /// Sites everyone knows, and the ones with a key.
    pub fn sites(&self, input: &str) -> zephium_search::Result<Vec<Suggestion>> {
        self.field.suggest(self.profile, input, None)
    }

    /// Words after a site's key that lead nowhere on it: nothing else should
    /// be offered for them.
    pub fn refuses(&self, input: &str) -> bool {
        owns(input) && self.field.rejects_shortcut(input)
    }

    /// A complete address or key owns Return, even if a page's title, a draft
    /// or the agent also fits. `sites` is what [`Self::sites`] said.
    pub fn meant(&self, input: &str, sites: &[Suggestion]) -> Option<Meant> {
        let words = input.trim();
        if !navigation::is_query(words) {
            return navigation::classify(words).map(|url| Meant::Address(url.to_string()));
        }
        if owns(input)
            && let Some(site) = site(sites)
        {
            return Some(site);
        }
        if let Some(Action::Answer(answer)) = sites.first().map(|s| &s.action) {
            return Some(Meant::Answer(answer.clone()));
        }
        let minutes = words.strip_prefix("focus ");
        if let Some(minutes) = minutes.and_then(|s| s.trim().parse::<u16>().ok())
            && (FocusPlan {
                minutes,
                breaks: false,
            })
            .valid()
        {
            return Some(Meant::Focus(minutes));
        }
        task(words).map(Meant::Task)
    }

    /// The words as a search of the site this address is on, where it has one.
    pub fn on_site(&self, url: &str, words: &str) -> Option<String> {
        let url = url::Url::parse(url).ok()?;
        let bare = |host: &str| host.strip_prefix("www.").unwrap_or(host).to_owned();
        let host = bare(url.host_str()?);
        let mut all = self.shortcuts.entries().iter().filter(|s| s.enabled);
        let own = all.find(|s| bare(&s.domain) == host)?;
        own.resolve(words).map(Into::into)
    }

    /// The words as a search of the whole web.
    pub fn web(&self, words: &str) -> Option<String> {
        let url = self.engine.configured_search(words, &self.template)?;
        Some(url.into())
    }
    pub fn engine(&self) -> SearchEngine {
        self.engine
    }
}

/// "github copilot price" is a search first, and one of GitHub second.
pub fn site(sites: &[Suggestion]) -> Option<Meant> {
    let site = sites.first()?;
    let (Some(words), Action::Address(url)) = (&site.shortcut_query, &site.action) else {
        return None;
    };
    Some(Meant::Site {
        url: url.to_string(),
        name: site.title.clone(),
        words: words.clone(),
    })
}

/// Words that are something to do, without what only says so.
pub fn task(words: &str) -> Option<String> {
    ["new task ", "remind me to "].iter().find_map(|start| {
        let begins = words.get(..start.len())?.eq_ignore_ascii_case(start);
        let title = words.get(start.len()..)?.trim();
        (begins && !title.is_empty()).then(|| title.to_owned())
    })
}

/// "turn off the blocker" and "blocker off": which way, and what.
pub fn turned(words: &str) -> Option<(bool, &str)> {
    const WAYS: [(&str, bool); 8] = [
        ("turn on ", true),
        ("turn off ", false),
        ("switch on ", true),
        ("switch off ", false),
        ("enable ", true),
        ("disable ", false),
        ("start ", true),
        ("stop ", false),
    ];
    let begins = |start: &str| {
        let begins = words.get(..start.len())?.eq_ignore_ascii_case(start);
        begins.then(|| words[start.len()..].trim())
    };
    let ends = |end: &str| {
        let at = words.len().checked_sub(end.len())?;
        let ends = words.get(at..)?.eq_ignore_ascii_case(end);
        ends.then(|| words[..at].trim())
    };
    let first = WAYS.iter().find_map(|(way, on)| Some((*on, begins(way)?)));
    let (on, what) = first
        .or_else(|| Some((true, ends(" on")?)))
        .or_else(|| Some((false, ends(" off")?)))?;
    let what = what.strip_prefix("the ").unwrap_or(what);
    (!what.is_empty()).then_some((on, what))
}

/// A key nobody types as the first word of something else. A site's whole
/// name is one: "github copilot price" is a search.
pub fn owns(words: &str) -> bool {
    let mut words = words.split_whitespace();
    words
        .next()
        .is_some_and(|key| key.len() <= 4 || key.starts_with('!'))
        || words.any(|word| word.starts_with('!'))
}
