//! Optional access belongs to one running installation. Never broaden the
//! prepared manifest, or turn optional access into an install-time grant.
use crate::manifest::Manifest;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Access {
    pub permissions: BTreeSet<String>,
    pub origins: BTreeSet<String>,
}

impl Access {
    pub fn optional(manifest: &Manifest) -> Self {
        Self {
            permissions: manifest.optional_permissions().into_iter().collect(),
            origins: manifest.optional_host_permissions().into_iter().collect(),
        }
    }

    pub fn admits(&self, ask: &Self) -> bool {
        (1..=12).contains(&(ask.permissions.len() + ask.origins.len()))
            && ask.permissions.is_subset(&self.permissions)
            && ask.origins.is_subset(&self.origins)
            && ask
                .permissions
                .iter()
                .chain(&ask.origins)
                .all(|s| !s.is_empty() && s.len() <= 256 && !s.chars().any(char::is_control))
    }

    /// What WebView2 has no way to give a running extension. Only `privacy`
    /// is ours to give; a yes to anything else would be an empty promise.
    pub fn beyond_reach(&self) -> Vec<&str> {
        let permissions = self.permissions.iter().filter(|p| *p != "privacy");
        permissions
            .chain(&self.origins)
            .map(String::as_str)
            .collect()
    }

    pub fn missing(&self, ask: &Self) -> Self {
        Self {
            permissions: &ask.permissions - &self.permissions,
            origins: &ask.origins - &self.origins,
        }
    }

    pub fn empty(&self) -> bool {
        self.permissions.is_empty() && self.origins.is_empty()
    }

    pub fn add(&mut self, next: Self) -> bool {
        if !next.beyond_reach().is_empty() {
            return false;
        }
        if self.permissions.len() + self.origins.len() + next.permissions.len() + next.origins.len()
            > 128
        {
            return false;
        }
        self.permissions.extend(next.permissions);
        self.origins.extend(next.origins);
        true
    }

    pub fn revoke(&mut self, removed: &Self) -> bool {
        let before = self.permissions.len() + self.origins.len();
        self.permissions
            .retain(|p| !removed.permissions.contains(p));
        self.origins.retain(|p| !removed.origins.contains(p));
        self.permissions.len() + self.origins.len() != before
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn what_windows_cannot_give_is_never_put_to_the_person() {
        let temp = tempfile::tempdir().unwrap();
        std::fs::write(
            temp.path().join("manifest.json"),
            json!({"manifest_version":3,"name":"a","version":"1",
                "optional_permissions":["privacy","history"],
                "optional_host_permissions":["https://one.test/*"]})
            .to_string(),
        )
        .unwrap();
        let declared = Access::optional(&Manifest::load(temp.path()).unwrap());
        let ask = |permissions: &[&str], origins: &[&str]| -> Access {
            serde_json::from_value(json!({"permissions":permissions,"origins":origins})).unwrap()
        };
        let mut granted = Access::default();
        for (ask, beyond) in [
            (ask(&["history", "privacy"], &[]), "history"),
            (
                ask(&["privacy"], &["https://one.test/*"]),
                "https://one.test/*",
            ),
        ] {
            assert!(declared.admits(&ask));
            assert_eq!(ask.beyond_reach(), [beyond]);
            assert!(!granted.add(ask));
            assert!(granted.empty());
        }
        let privacy = ask(&["privacy"], &[]);
        assert!(declared.admits(&privacy) && privacy.beyond_reach().is_empty());
        assert!(granted.add(privacy));
    }

    #[test]
    fn narrowed_optional_hosts_and_api_permissions_cannot_be_widened() {
        let declared: Access = serde_json::from_value(json!({
            "permissions":["privacy"],"origins":["https://one.test/*"]
        }))
        .unwrap();
        for (api, host) in [
            ("privacy", "<all_urls>"),
            ("nativeMessaging", "https://one.test/*"),
        ] {
            assert!(!declared.admits(
                &serde_json::from_value(json!({
                    "permissions":[api], "origins":[host]
                }))
                .unwrap()
            ));
        }
    }
}
