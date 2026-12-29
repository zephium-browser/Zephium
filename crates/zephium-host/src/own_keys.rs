//! The keys a person gave to things, heard over every app: one table for all
//! of them. It belongs to the person and not to a profile, and stays on this
//! computer: what it opens is here, and so is the keyboard.

use std::collections::HashSet;
use std::sync::{Arc, Weak};

use serde::{Deserialize, Serialize};
use zephium_core::accelerator::{Accelerator, Platform};
use zephium_core::commands;
use zephium_core::ids::ProfileId;
use zephium_core::ports::store::Store;
use zephium_store::SqliteStore;

const KEPT: &str = "keys.own";
/// More than anybody can remember.
const MOST: usize = 200;
const LONGEST: usize = 4096;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OwnKey {
    /// The place on the keyboard and what is held with it.
    pub keys: String,
    /// What it opens, by what that is remembered by.
    pub of: String,
    /// What that was called when it got the key.
    pub name: String,
    /// The whole address of a page.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// The profile it is in, for what belongs to one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub whose: Option<ProfileId>,
    /// It isn't there any more, and the key is free.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub gone: bool,
}

/// Where the table is kept. It doesn't hold the store open.
#[derive(Clone, Default)]
pub struct OwnKeys(Weak<SqliteStore>);

fn read(store: &SqliteStore) -> Option<Vec<OwnKey>> {
    let text = store.app_setting(KEPT)?;
    let all: Vec<OwnKey> = serde_json::from_str(&text).unwrap_or_default();
    let (mut keys, mut things) = (HashSet::new(), HashSet::new());
    let fits = |own: &OwnKey| {
        [&own.keys, &own.of, &own.name]
            .into_iter()
            .chain(&own.url)
            .all(|text| !text.is_empty() && text.len() <= LONGEST)
            && Accelerator::parse(&own.keys, Platform::CURRENT)
                .is_some_and(|keys| keys.everywhere(Platform::CURRENT).is_ok())
    };
    let all = all
        .into_iter()
        .filter(fits)
        .filter(|own| (own.gone || keys.insert(own.keys.clone())) && things.insert(own.of.clone()));
    Some(all.take(MOST).collect())
}

impl OwnKeys {
    pub(crate) fn new(store: &Arc<SqliteStore>) -> Self {
        Self(Arc::downgrade(store))
    }

    /// `before` are the keys the launcher and the clipboard had where there
    /// was no table yet.
    pub fn read(&self, before: &[crate::keymap::KeymapEntry]) -> Vec<OwnKey> {
        let Some(store) = self.0.upgrade() else {
            return Vec::new();
        };
        read(&store).unwrap_or_else(|| {
            let of = |id: &str, of: &str, name: &str| {
                let entry = before.iter().find(|entry| entry.id == id)?;
                Some(OwnKey {
                    keys: entry.accelerator.clone()?,
                    of: of.to_owned(),
                    name: name.to_owned(),
                    url: None,
                    whose: None,
                    gone: false,
                })
            };
            let all = [
                of(commands::LAUNCHER, LAUNCHER, "Launcher"),
                of(commands::CLIPBOARD, CLIPBOARD, "Clipboard"),
            ];
            all.into_iter().flatten().collect()
        })
    }

    /// Whether they are kept now. It waits for the disk.
    pub fn write(&self, all: &[OwnKey]) -> bool {
        let Some(store) = self.0.upgrade() else {
            return false;
        };
        all.len() <= MOST
            && serde_json::to_string(all).is_ok_and(|text| {
                store.set_app_setting(KEPT.into(), text.clone())
                    && store.flush()
                    && store.app_setting(KEPT) == Some(text)
            })
    }
}

/// How the launcher itself and what was copied stand in the table.
pub const LAUNCHER: &str = "do:launcher.toggle";
pub const CLIPBOARD: &str = "do:copied";

/// A profile that is removed leaves none of its names here.
pub(crate) fn erase(store: &SqliteStore, profile: ProfileId) {
    let Some(mut all) = read(store) else { return };
    let many = all.len();
    all.retain(|own| own.whose != Some(profile));
    if all.len() < many
        && let Ok(text) = serde_json::to_string(&all)
    {
        store.set_app_setting(KEPT.into(), text);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn the_table_is_the_persons_and_survives_what_is_wrong_in_it() {
        let (dir, temp) = crate::ProfileDirectory::throwaway().unwrap();
        let root = temp.path().to_owned();
        drop(dir);
        let profile = crate::cards::Profile::prepare(crate::ProfileDirectory::open(root).unwrap())
            .await
            .unwrap();
        let kept = profile.own_keys();
        let own = |keys: &str, of: &str| OwnKey {
            keys: keys.into(),
            of: of.into(),
            name: of.into(),
            url: None,
            whose: of.starts_with("note:").then(|| profile.id()),
            gone: false,
        };
        assert!(kept.read(&[]).is_empty());
        let good = [own("Ctrl+Shift+R", "do:copied"), own("Alt+N", "note:one")];
        assert!(kept.write(&good));
        let good = kept.read(&[]);
        assert_eq!(good.len(), 2);
        // A letter alone, a key given twice and a thing with two of them.
        let wrong = [
            own("Ctrl+Shift+R", "do:copied"),
            own("R", "app:one"),
            own("Ctrl+Shift+R", "app:two"),
            own("Alt+M", "do:copied"),
        ];
        assert!(kept.write(&wrong));
        assert_eq!(kept.read(&[]), good[..1]);
        assert!(kept.write(&good));
        erase(&profile.fixture_store(), profile.id());
        assert_eq!(kept.read(&[]), good[..1]);
        assert!(profile.close().await);
    }
}
