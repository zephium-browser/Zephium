//! The everyday browser of this window's profile: what it remembers, how it
//! is set and what it can bring over. Its owners answer by themselves, so an
//! ask here settles on its own and never waits behind an edit of the canvas.
use crate::{
    bookmarks::{BookmarkAsk, BookmarkList},
    cards::Profile,
    extensions::{ExtensionAsk, Extensions},
    history::{HistoryAsk, HistoryLine, HistoryPage},
    memory::{Memory, MemoryAsk},
    migration::{MigrationAsk, MigrationLine, MigrationState},
    owner::{Line, Receipt, Result, State},
    profiles::{ProfileAsk, ProfilesView},
    settings::{SettingChange, Settings},
    sites::{SiteAsk, SiteState},
};
use std::sync::Arc;
use tokio::sync::watch;
use zephium_core::preferences::{Preference, PreferenceValue};

pub enum BrowserAsk {
    History(HistoryAsk),
    Bookmarks(BookmarkAsk),
    Settings(SettingChange),
    Profiles(ProfileAsk),
    Site(SiteAsk),
    Bring(MigrationAsk),
    Extensions(ExtensionAsk),
    Memory(MemoryAsk),
}

/// The owners' latest values, taken together at a frame boundary.
#[derive(Clone)]
pub struct BrowserView {
    pub history: Arc<State<HistoryPage>>,
    pub bookmarks: Arc<State<BookmarkList>>,
    pub settings: Arc<State<Settings>>,
    pub profiles: Arc<State<ProfilesView>>,
    pub site: Arc<State<SiteState>>,
    pub bringing: Arc<MigrationState>,
    pub extensions: Arc<State<Extensions>>,
    pub memory: Arc<State<Memory>>,
}

pub struct Browser {
    history: HistoryLine,
    bookmarks: Line<BookmarkAsk, BookmarkList>,
    settings: Line<SettingChange, Settings>,
    profiles: Line<ProfileAsk, ProfilesView>,
    site: Line<SiteAsk, SiteState>,
    bringing: MigrationLine,
    extensions: Line<ExtensionAsk, Extensions>,
    memory: Line<MemoryAsk, Memory>,
    /// Nothing of this window outlives it.
    pub private: bool,
}

impl Browser {
    pub(super) fn connect(profile: &Profile, changed: &watch::Sender<u64>) -> Self {
        let browser = Self {
            history: profile.history.line(),
            bookmarks: profile.bookmarks.line(),
            settings: profile.settings.line(),
            profiles: profile.profiles.line(),
            site: profile.controls.line(),
            bringing: profile.migration.line(),
            extensions: profile.extensions.line(),
            memory: profile.memory.line(),
            private: profile.temporary(),
        };
        follow(browser.history.feed(), changed);
        follow(browser.bookmarks.feed(), changed);
        follow(browser.settings.feed(), changed);
        follow(browser.profiles.feed(), changed);
        follow(browser.site.feed(), changed);
        follow(browser.bringing.feed(), changed);
        follow(browser.extensions.feed(), changed);
        follow(browser.memory.feed(), changed);
        browser
    }

    pub fn view(&self) -> BrowserView {
        BrowserView {
            history: self.history.latest(),
            bookmarks: self.bookmarks.latest(),
            settings: self.settings.latest(),
            profiles: self.profiles.latest(),
            site: self.site.latest(),
            bringing: self.bringing.latest(),
            extensions: self.extensions.latest(),
            memory: self.memory.latest(),
        }
    }

    pub fn ask(&self, ask: BrowserAsk) -> Result<Receipt> {
        match ask {
            BrowserAsk::History(ask) => self.history.ask(ask),
            BrowserAsk::Bookmarks(ask) => self.bookmarks.ask(ask),
            BrowserAsk::Settings(ask) => self.settings.ask(ask),
            BrowserAsk::Profiles(ask) => self.profiles.ask(ask),
            BrowserAsk::Site(ask) => self.site.ask(ask),
            BrowserAsk::Bring(ask) => self.bringing.ask(ask),
            BrowserAsk::Extensions(ask) => self.extensions.ask(ask),
            BrowserAsk::Memory(ask) => self.memory.ask(ask),
        }
    }

    /// A profile nobody has used yet. It stays new until the first start was
    /// gone through or skipped, also over a restart.
    pub(super) fn begin(&self) {
        let _ = self.settings.ask(SettingChange::Set(
            Preference::FirstStart,
            PreferenceValue::Text("pending".into()),
        ));
    }
}

/// Tells the window that a feed moved. Ends with the feed's owner.
fn follow<T: Send + Sync + 'static>(mut feed: watch::Receiver<T>, changed: &watch::Sender<u64>) {
    let changed = changed.clone();
    tokio::spawn(async move {
        while feed.changed().await.is_ok() {
            changed.send_modify(|n| *n = n.wrapping_add(1));
        }
    });
}
