//! Which folders of the person the launcher may look into, as they answered
//! the system. It is about this computer, so it belongs to no profile.

use std::sync::{Arc, Weak};

use serde::{Deserialize, Serialize};
use zephium_core::ports::store::Store;
use zephium_store::SqliteStore;

const KEPT: &str = "launcher.folders";

/// A folder a Mac asks for before an app may read in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Folder {
    Desktop,
    Documents,
    Downloads,
}

impl Folder {
    pub const ALL: [Self; 3] = [Self::Desktop, Self::Documents, Self::Downloads];

    /// What it is called in the person's own folder.
    pub fn name(self) -> &'static str {
        match self {
            Self::Desktop => "Desktop",
            Self::Documents => "Documents",
            Self::Downloads => "Downloads",
        }
    }
}

/// What was answered. Nothing, where nobody was asked.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Answers {
    pub yes: Vec<Folder>,
    pub no: Vec<Folder>,
}

/// Where the answers are kept. It doesn't hold the store open.
#[derive(Clone, Default)]
pub struct Folders(Weak<SqliteStore>);

impl Folders {
    pub(crate) fn new(store: &Arc<SqliteStore>) -> Self {
        Self(Arc::downgrade(store))
    }

    pub fn read(&self) -> Answers {
        let text = self.0.upgrade().and_then(|store| store.app_setting(KEPT));
        text.and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }

    /// Whether they are kept now. It waits for the disk.
    pub fn write(&self, answers: &Answers) -> bool {
        let Some(store) = self.0.upgrade() else {
            return false;
        };
        serde_json::to_string(answers).is_ok_and(|text| {
            store.set_app_setting(KEPT.into(), text.clone())
                && store.flush()
                && store.app_setting(KEPT) == Some(text)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn what_cannot_be_read_allows_nothing() {
        let (dir, temp) = crate::ProfileDirectory::throwaway().unwrap();
        let root = temp.path().to_owned();
        drop(dir);
        let profile = crate::cards::Profile::prepare(crate::ProfileDirectory::open(root).unwrap())
            .await
            .unwrap();
        let kept = profile.folders();
        assert_eq!(kept.read(), Answers::default());
        let answers = Answers {
            yes: vec![Folder::Documents],
            no: vec![Folder::Desktop, Folder::Downloads],
        };
        assert!(kept.write(&answers));
        assert_eq!(kept.read(), answers);
        for wrong in ["", "yes", r#"{"yes":["Library"],"no":[]}"#] {
            let store = profile.fixture_store();
            assert!(store.set_app_setting(KEPT.into(), wrong.into()));
            assert_eq!(kept.read(), Answers::default(), "{wrong}");
        }
        assert!(profile.close().await);
        assert!(!kept.write(&answers));
    }
}
