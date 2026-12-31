//! A sidebar item: folder or tab. A pinned tab is a bookmark that can be
//! alive; there is no separate bookmarks model.

use unicode_normalization::UnicodeNormalization as _;
use url::Url;

use crate::ids::{ItemId, ProfileId, SpaceId};

pub const MAX_PAGE_TITLE_CHARS: usize = 512;

fn page_title_char_is_allowed(c: char) -> bool {
    !c.is_control()
        && !matches!(
            c,
            '\u{061c}'
                | '\u{200e}'
                | '\u{200f}'
                | '\u{202a}'..='\u{202e}'
                | '\u{2066}'..='\u{2069}'
        )
}

/// Reports whether a title is already in the canonical representation used
/// by browser chrome. This is the allocation-free validation counterpart to
/// [`sanitize_page_title`] for trusted-state projection boundaries.
pub fn page_title_is_sanitized(title: &str) -> bool {
    if title.is_empty() {
        return false;
    }
    let mut characters = 0_usize;
    for c in title.chars() {
        if !page_title_char_is_allowed(c) {
            return false;
        }
        characters += 1;
        if characters > MAX_PAGE_TITLE_CHARS {
            return false;
        }
    }
    true
}

/// Page titles and legacy/session titles are equally untrusted. Keep one
/// canonical sanitizer so restored data cannot bypass the renderer boundary.
pub fn sanitize_page_title(title: &str) -> String {
    let title: String = title
        .chars()
        .filter(|c| page_title_char_is_allowed(*c))
        .take(MAX_PAGE_TITLE_CHARS)
        .collect();
    if title.is_empty() {
        "Untitled".into()
    } else {
        title
    }
}

/// The part of a host that says whose it is: `en.wikipedia.org` is
/// `wikipedia.org`.
pub fn domain_of(host: &str) -> Option<&str> {
    psl::domain_str(host)
}

/// The title without the name of its site, which many pages end with:
/// "Eiffel Tower - Wikipedia" is the Eiffel Tower.
pub fn title_without_site<'a>(title: &'a str, host: &str) -> &'a str {
    let title = title.trim();
    let Some(domain) = psl::domain(host.as_bytes()) else {
        return title;
    };
    let site = domain.trim().as_bytes();
    let site = &site[..site
        .len()
        .saturating_sub(domain.suffix().as_bytes().len() + 1)];
    let tail = [" | ", " - ", " – ", " — ", " · ", " • ", " : "]
        .iter()
        .filter_map(|between| title.rfind(between).map(|at| (at, at + between.len())))
        .max();
    match tail {
        Some((end, at)) if end > 0 && names_site(&title[at..], site) => title[..end].trim_end(),
        _ => title,
    }
}

/// Whether these words are the name behind an address: "The New York Times"
/// is nytimes. What the site calls itself beyond that may follow.
fn names_site(text: &str, site: &[u8]) -> bool {
    /// Each word gives its beginning, or an article nothing.
    fn spelled(words: &[Vec<u8>], site: &[u8]) -> bool {
        if site.is_empty() {
            return words.len() <= 2;
        }
        let Some((word, rest)) = words.split_first() else {
            return false;
        };
        let common = word.iter().zip(site).take_while(|(a, b)| a == b).count();
        word == b"the" && spelled(rest, site)
            || (1..=common).rev().any(|n| spelled(rest, &site[n..]))
    }
    let words: Vec<Vec<u8>> = text
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(|word| {
            // An address has no accents.
            let plain = word.nfd().filter(char::is_ascii);
            plain.map(|c| c.to_ascii_lowercase() as u8).collect()
        })
        .collect();
    // "The Rust Programming Language" on rust-lang: each part begins a word.
    let mut after = words.iter();
    if words.len() <= 6
        && site
            .split(|c| *c == b'-')
            .all(|part| part.len() > 2 && after.any(|word| word.starts_with(part)))
    {
        return words.len() > 1 || words[0].len() == site.len();
    }
    let site: Vec<u8> = site.iter().filter(|c| **c != b'-').copied().collect();
    match &words[..] {
        [] => false,
        // One word is the whole name, not its first letter.
        [only] => *only == site,
        several => several.len() <= 6 && site.len() > 1 && spelled(several, &site),
    }
}

#[test]
fn a_title_loses_the_name_of_its_site() {
    for (title, host, want) in [
        (
            "Eiffel Tower - Wikipedia",
            "en.wikipedia.org",
            "Eiffel Tower",
        ),
        (
            "Sagrada Família - Official tickets | Sagrada Família",
            "sagradafamilia.org",
            "Sagrada Família - Official tickets",
        ),
        (
            "What to see – The New York Times",
            "www.nytimes.com",
            "What to see",
        ),
        (
            "What Is Ownership? - The Rust Programming Language",
            "doc.rust-lang.org",
            "What Is Ownership?",
        ),
        ("Sofas | IKEA Deutschland", "www.ikea.com", "Sofas"),
        ("Rain later - BBC Weather", "www.bbc.co.uk", "Rain later"),
        // Not the site's name, or nothing else.
        ("Tea - a history", "tea.example.org", "Tea - a history"),
        (
            "iPhone 16 - Accessories",
            "www.apple.com",
            "iPhone 16 - Accessories",
        ),
        ("Letters - Xylophone", "x.com", "Letters - Xylophone"),
        ("Wikipedia", "en.wikipedia.org", "Wikipedia"),
        ("Dune", "localhost", "Dune"),
    ] {
        assert_eq!(title_without_site(title, host), want, "{title}");
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lifecycle {
    Active,
    Inactive,
    Hibernated,
}

/// A browser-owned page has no URL or native content WebView. The closed
/// discriminator can later be extended for independently owned documents.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BrowserOwnedTab {
    Settings,
    Extensions,
    /// The source of a page, shown read-only. Transient: it holds a document
    /// the shell keeps in memory, so it is never saved with the session.
    Source,
}

impl BrowserOwnedTab {
    pub const fn title(self) -> &'static str {
        match self {
            Self::Settings => "Settings",
            Self::Extensions => "Extensions",
            Self::Source => "Page Source",
        }
    }
}

/// Content ownership is separate from a committed network URL.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TabContent {
    Web,
    BrowserOwned(BrowserOwnedTab),
    /// Native guest ownership is bound separately by the extension broker.
    /// This marker carries no URL, install ID, or execution authority.
    ExtensionOwned,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum SpaceSection {
    Pinned,
    Today,
}

/// Where an item lives: a space's Essentials (`Favorites`), a section of a
/// space, or a mini window. Children of a folder share the folder's
/// placement.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum Placement {
    Favorites {
        space: SpaceId,
    },
    Space {
        space: SpaceId,
        section: SpaceSection,
    },
    /// The one page of a mini window: never in the sidebar, never saved
    /// with the session, and out of every space's scope until it moves into
    /// one.
    Mini {
        profile: ProfileId,
    },
}

#[derive(Clone, Debug)]
pub struct TabState {
    pub content: TabContent,
    pub title: String,
    pub url: Option<Url>,
    pub loading: bool,
    /// Something the page asked for that waits on the person. Runtime only,
    /// and cleared when the tab commits another document.
    pub page_request: Option<Box<PageRequest>>,
    /// Counts the requests set on this tab, so an answer names the one it
    /// was shown.
    pub page_request_serial: u32,
    pub can_go_back: bool,
    pub can_go_forward: bool,
    pub zoom: f64,
    pub lifecycle: Lifecycle,
    /// When the person last had this tab in front, in Unix milliseconds.
    /// Persisted, so archiving idle tabs holds across a relaunch.
    pub last_active_ms: Option<u64>,
    pub desk: Option<Box<crate::work::desk::TabDesk>>,
    pub desk_admission: Option<Box<crate::work::desk::DeskPageAdmission>>,
    /// The last navigation the person asked for that did not load. Runtime
    /// only: never persisted, and cleared by the next attempt or commit.
    pub failure: Option<Box<NavigationFailure>>,
    /// Process-local native state, never restored or persisted.
    pub capture: Option<(
        crate::ports::engine::NavigationPresentationId,
        crate::ports::engine::MediaCaptureState,
    )>,
    /// Sound and mute. Process-local: never restored or persisted.
    pub audio: crate::audio::TabAudio,
    // Distinct from `url`: a restored/hibernated tab has a url but no live view.
    pub(crate) view: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PageRequest {
    /// A link for an application on this computer, and that application's
    /// name when the system knows one.
    ExternalApp {
        url: Url,
        app: Option<String>,
        /// The site that asked, kept for an "always" answer and named on the
        /// card.
        site: Option<crate::permissions::PageOrigin>,
    },
    /// A new tab the page tried to open that was not let through, with its
    /// address when it was an ordinary web page.
    Popup { url: Option<Url> },
    /// A native address was unreadable or too large to open. No partial URL
    /// or authority to retry is retained; this notice can only be dismissed.
    NavigationRefused { embedded: bool },
    /// The site or its proxy asks to sign in; the engine holds the request.
    HttpAuth(crate::http_auth::HttpAuthPrompt),
    /// The site wants to save a file; the engine holds the download.
    Download(crate::permissions::DownloadPermissionPrompt),
    /// AutoFill was asked for on a page that is not encrypted.
    InsecureAutofill,
    /// The page stopped responding; the person may wait or end it.
    Unresponsive,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NavigationFailure {
    pub url: Url,
    pub reason: crate::ports::engine::NavigationFailureReason,
    /// The engine replaced the page with an empty error document. The view
    /// stays out of the layout, history intact, until another document
    /// commits in it.
    pub covers_page: bool,
    /// A refused page the person may open anyway: only where the refusal is
    /// Zephium's own check, which an allowance lifts.
    pub can_continue: bool,
}

impl TabState {
    pub(crate) fn new() -> Self {
        Self {
            content: TabContent::Web,
            title: "New Tab".into(),
            url: None,
            loading: false,
            page_request: None,
            page_request_serial: 0,
            can_go_back: false,
            can_go_forward: false,
            zoom: 1.0,
            lifecycle: Lifecycle::Inactive,
            last_active_ms: None,
            desk: None,
            desk_admission: None,
            failure: None,
            capture: None,
            audio: crate::audio::TabAudio::default(),
            view: false,
        }
    }

    pub(crate) fn browser_owned(page: BrowserOwnedTab) -> Self {
        Self {
            content: TabContent::BrowserOwned(page),
            title: page.title().into(),
            ..Self::new()
        }
    }

    pub(crate) fn extension_owned() -> Self {
        Self {
            content: TabContent::ExtensionOwned,
            title: "Extension".into(),
            ..Self::new()
        }
    }

    pub fn has_view(&self) -> bool {
        self.view
    }

    /// Whether the native view is laid out: it lives and no failure covers
    /// it.
    pub fn shows_page(&self) -> bool {
        self.view && !self.failure_covers_page()
    }

    pub fn failure_covers_page(&self) -> bool {
        self.failure
            .as_ref()
            .is_some_and(|failure| failure.covers_page)
    }
}

#[derive(Clone, Debug)]
pub enum ItemKind {
    Folder { name: String },
    Tab(TabState),
}

#[derive(Clone, Debug)]
pub struct Item {
    pub id: ItemId,
    pub parent: Option<ItemId>,
    pub placement: Placement,
    pub kind: ItemKind,
}

impl Item {
    pub fn tab(&self) -> Option<&TabState> {
        match &self.kind {
            ItemKind::Tab(t) => Some(t),
            ItemKind::Folder { .. } => None,
        }
    }

    pub(crate) fn tab_mut(&mut self) -> Option<&mut TabState> {
        match &mut self.kind {
            ItemKind::Tab(t) => Some(t),
            ItemKind::Folder { .. } => None,
        }
    }
}
