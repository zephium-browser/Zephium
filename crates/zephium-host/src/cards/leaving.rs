//! What a person never wants kept over a quit. It is cleared as the app goes,
//! and at the next start where it went without having been asked.
use super::*;
use crate::downloads::DownloadAsk;
use crate::{history::HistoryAsk, memory::MemoryAsk, sites::SiteAsk};
use zephium_core::preferences::{Preference, PreferenceValue};

/// What the rest of a quit needs for itself.
const REST: Duration = Duration::from_secs(3);

impl Profile {
    fn leaves(&self) -> Vec<String> {
        if self.private {
            return Vec::new();
        }
        let settings = self.settings.latest();
        match settings.value.value(Preference::ClearOnQuit) {
            PreferenceValue::Text(kinds) => kinds.lines().map(str::to_owned).collect(),
            _ => Vec::new(),
        }
    }

    fn unfinished(&self) -> String {
        format!("profile.{}.clears.v1", self.id())
    }

    fn ask_to_clear(&self, kind: &str) -> crate::owner::Result<crate::owner::Receipt> {
        match kind {
            "history" => {
                let _ = self.memory.ask(MemoryAsk::Forget);
                self.history.ask(HistoryAsk::Clear)
            }
            "cookies" => self.controls.ask(SiteAsk::ClearCookies { since: None }),
            "cache" => self.controls.ask(SiteAsk::ClearCache { since: None }),
            _ => self.downloads.ask(DownloadAsk::Clear),
        }
    }
}

/// Asks for one after the other. True once all of it is gone.
async fn clear(
    kinds: Vec<String>,
    ask: impl Fn(&str) -> Option<crate::owner::Result<crate::owner::Receipt>>,
) -> bool {
    let mut all = true;
    for kind in kinds {
        all &= match ask(&kind) {
            Some(Ok(done)) => matches!(done.await, Ok(Ok(_))),
            _ => false,
        };
    }
    all
}

impl Profile {
    async fn clear_on_quit(&self, deadline: Instant) {
        let kinds = self.leaves();
        if kinds.is_empty() {
            return;
        }
        // Said first: a quit that is cut short is finished at the next start.
        let mark = self.unfinished();
        self.store.set_app_setting(mark.clone(), "1".into());
        let until = deadline.checked_sub(REST).unwrap_or(deadline);
        let cleared = clear(kinds, |kind| Some(self.ask_to_clear(kind)));
        if tokio::time::timeout_at(until.into(), cleared).await == Ok(true) {
            self.store.set_app_setting(mark, String::new());
        }
    }
}

impl CardHost {
    /// As the app quits, once its pages are closed.
    pub async fn clear_on_quit(&self, deadline: Instant) {
        self.profile.clear_on_quit(deadline).await
    }

    /// At the start: what was to go and is still there. It holds nothing of
    /// the app while it waits, so that a quit doesn't wait for it.
    pub fn clear_left(
        self: &std::rc::Rc<Self>,
        interrupted: bool,
    ) -> impl Future<Output = ()> + use<> {
        let profile = &self.profile;
        let (kinds, mark) = (profile.leaves(), profile.unfinished());
        let left = profile.store.app_setting(&mark);
        let left = interrupted || left.is_some_and(|left| !left.is_empty());
        let host = std::rc::Rc::downgrade(self);
        async move {
            if kinds.is_empty() || !left {
                return;
            }
            let cleared = clear(kinds, |kind| {
                Some(host.upgrade()?.profile.ask_to_clear(kind))
            });
            if cleared.await
                && let Some(host) = host.upgrade()
            {
                host.profile.store.set_app_setting(mark, String::new());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn what_is_not_to_be_kept_goes_with_the_quit_and_what_could_not_is_remembered() {
        let (dir, temp) = ProfileDirectory::throwaway().unwrap();
        let root = temp.path().to_owned();
        drop(dir);
        // From before an upgrade, with what is erased later still in it.
        let copies = root.join("before-upgrade");
        let copied = || std::fs::create_dir_all(copies.join("1")).unwrap();
        let profile = Profile::prepare(ProfileDirectory::open(root).unwrap());
        let profile = profile.await.unwrap();
        let store = profile.fixture_store();
        let visit = zephium_core::ports::store::ImportedVisit {
            url: "https://walks.example/".into(),
            title: "Walks".into(),
            visited_at: 100,
        };
        let keep = async |kinds: &str| {
            let change = crate::settings::SettingChange::Set(
                Preference::ClearOnQuit,
                PreferenceValue::Text(kinds.into()),
            );
            profile.settings.ask(change).unwrap().await.unwrap()
        };
        let deadline = || Instant::now() + Duration::from_secs(8);
        let mark = || store.app_setting(&profile.unfinished()).unwrap_or_default();
        store.import_history(profile.id(), vec![visit]).unwrap();
        // Nothing is cleared unless somebody asked for it.
        copied();
        profile.clear_on_quit(deadline()).await;
        assert!(copies.exists());
        assert_eq!(mark(), "");
        assert!(keep("everything").await.is_err());
        keep("history").await.unwrap();
        profile.clear_on_quit(deadline()).await;
        assert_eq!(mark(), "");
        let left = store.clear_history_checked(profile.id(), None).unwrap();
        assert_eq!(left, 0);
        assert!(!copies.exists());
        // Without its engine the cookies can't be cleared: the next start does.
        keep("cookies").await.unwrap();
        copied();
        profile.clear_on_quit(deadline()).await;
        assert_eq!(mark(), "1");
        assert!(copies.exists());
        assert!(profile.close().await);
    }
}
