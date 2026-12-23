//! Changes are applied against the latest profile state on the settings owner.
use super::{Preference, PreferenceValue, Settings};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use zephium_core::time::{normalize_site, site_covers};
use zephium_product::sites::is_sensitive;

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Debug)]
pub enum Access {
    Allow,
    Ask,
    Never,
}
impl Access {
    pub fn label(self) -> &'static str {
        match self {
            Self::Allow => "Without asking",
            Self::Ask => "Ask first",
            Self::Never => "Never",
        }
    }
}
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Debug, Ord, PartialOrd)]
pub enum Action {
    Local,
    Send,
    Publish,
    Pay,
    Delete,
    Irreversible,
}
impl Action {
    pub fn default_access(self) -> Access {
        if self == Self::Local {
            Access::Allow
        } else {
            Access::Ask
        }
    }
}
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Rule {
    Action(Action),
    Site(String),
    Skill(String),
    Memory,
    /// Refusing optional cookies on pages an agent opened for itself.
    Cookies,
    OtherSites,
    /// A site that is opened as the person whenever they name it.
    AsMe(String),
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Change {
    pub rule: Rule,
    pub value: Option<Access>,
    pub at: u64,
}
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Rules {
    actions: BTreeMap<Action, Access>,
    pub sites: BTreeMap<String, Access>,
    disabled: BTreeSet<String>,
    no_memory: bool,
    #[serde(default)]
    leaves_cookies: bool,
    #[serde(default)]
    only_listed: bool,
    #[serde(default)]
    as_me: BTreeSet<String>,
    pub history: Vec<Change>,
}
/// A site by its own name, which is not one that is never opened as somebody.
fn may_enter(site: &str) -> bool {
    site.len() <= 253 && normalize_site(site).as_deref() == Some(site) && !is_sensitive(site)
}

impl Rules {
    pub fn action(&self, action: Action) -> Access {
        self.actions
            .get(&action)
            .copied()
            .unwrap_or_else(|| action.default_access())
    }
    pub fn skill(&self, name: &str) -> bool {
        !self.disabled.contains(name)
    }
    pub fn memory(&self) -> bool {
        !self.no_memory
    }
    pub fn refuses_cookies(&self) -> bool {
        !self.leaves_cookies
    }
    pub fn other_sites(&self) -> bool {
        !self.only_listed
    }
    /// Whether this site is opened as the person whenever they name it.
    pub fn enters(&self, site: &str) -> bool {
        self.as_me.contains(site) && !is_sensitive(site)
    }
    pub fn entered(&self) -> impl Iterator<Item = &str> {
        self.as_me.iter().map(String::as_str)
    }
    // A reader without a per-redirect policy can only be used with unrestricted sites.
    pub(crate) fn unrestricted(&self) -> bool {
        self.other_sites() && self.sites.is_empty()
    }
    pub fn allows(&self, url: &str) -> bool {
        if self.sites.is_empty() {
            return !self.only_listed;
        }
        let Some(host) = normalize_site(url) else {
            return false;
        };
        let mut allowed = !self.only_listed;
        for (site, access) in &self.sites {
            if site_covers(site, &host) {
                if *access == Access::Never {
                    return false;
                }
                allowed = true;
            }
        }
        allowed
    }
    fn change(&mut self, rule: Rule, value: Option<Access>) -> Option<()> {
        match (&rule, value) {
            (Rule::Action(action), Some(v)) if *action == Action::Local || v != Access::Allow => {
                self.actions.insert(*action, v);
            }
            (Rule::Site(site), value)
                if normalize_site(site).as_ref() == Some(site)
                    && site.len() <= 253
                    && value != Some(Access::Ask) =>
            {
                if let Some(v) = value {
                    if self.sites.len() >= 64 && !self.sites.contains_key(site) {
                        return None;
                    }
                    self.sites.insert(site.clone(), v);
                } else {
                    self.sites.remove(site);
                }
            }
            (Rule::AsMe(site), value) if value.is_none_or(|v| v == Access::Allow) => {
                if value.is_none() {
                    self.as_me.remove(site);
                } else if self.as_me.len() < 64 && may_enter(site) {
                    self.as_me.insert(site.clone());
                } else {
                    return None;
                }
            }
            (Rule::Skill(name), Some(v))
                if v != Access::Ask && !name.is_empty() && name.len() <= 128 =>
            {
                if v == Access::Never {
                    if self.disabled.len() >= 40 {
                        return None;
                    }
                    self.disabled.insert(name.clone());
                } else {
                    self.disabled.remove(name);
                }
                return Some(());
            }
            (Rule::OtherSites, Some(v)) if v != Access::Ask => {
                self.only_listed = v == Access::Never
            }
            (Rule::Cookies, Some(v)) if v != Access::Ask => {
                self.leaves_cookies = v == Access::Never;
                return Some(());
            }
            (Rule::Memory, Some(v)) if v != Access::Ask => {
                self.no_memory = v == Access::Never;
                return Some(());
            }
            _ => return None,
        }
        let at = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .ok()?
            .as_secs();
        self.history.insert(0, Change { rule, value, at });
        self.history.truncate(64);
        Some(())
    }
}
pub(super) fn read(
    values: &BTreeMap<Preference, PreferenceValue>,
) -> Result<Arc<Rules>, &'static str> {
    const INVALID: &str = "Couldn’t read agent permissions.";
    let Some(PreferenceValue::Text(raw)) = values.get(&Preference::AgentRules) else {
        return Ok(Arc::default());
    };
    if raw.is_empty() {
        return Ok(Arc::default());
    }
    let rules: Rules = serde_json::from_str(raw).map_err(|_| INVALID)?;
    if rules.history.len() > 64
        || rules.sites.len() > 64
        || rules.disabled.len() > 40
        || rules.as_me.len() > 64
        || !rules.as_me.iter().all(|s| may_enter(s))
        || rules
            .actions
            .iter()
            .any(|(a, v)| *a != Action::Local && *v == Access::Allow)
        || rules
            .sites
            .iter()
            .any(|(s, v)| *v == Access::Ask || normalize_site(s).as_ref() != Some(s))
    {
        return Err(INVALID);
    }
    Ok(Arc::new(rules))
}
impl Settings {
    pub fn rules(&self) -> Arc<Rules> {
        self.rules.clone()
    }
    pub(super) fn changed_rule(&self, rule: Rule, value: Option<Access>) -> Option<String> {
        let mut rules = (*self.rules).clone();
        rules.change(rule, value)?;
        serde_json::to_string(&rules)
            .ok()
            .filter(|s| s.len() <= 65536)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_site_is_entered_only_after_they_said_so_and_never_a_bank() {
        let mut r = Rules::default();
        let site = |s: &str| Rule::AsMe(s.into());
        assert!(!r.enters("github.com"));
        for no in ["paypal.com", "https://github.com/pulls", "", "GitHub.com"] {
            assert!(r.change(site(no), Some(Access::Allow)).is_none(), "{no}");
        }
        assert!(r.change(site("github.com"), Some(Access::Ask)).is_none());
        r.change(site("github.com"), Some(Access::Allow)).unwrap();
        let mut r: Rules = serde_json::from_str(&serde_json::to_string(&r).unwrap()).unwrap();
        assert!(r.enters("github.com") && !r.enters("evil.github.com"));
        r.change(site("github.com"), None).unwrap();
        assert!(!r.enters("github.com"));
    }
    #[test]
    fn cookies_are_refused_until_they_say_otherwise() {
        let before = r#"{"actions":{},"sites":{},"disabled":[],"no_memory":false,"history":[]}"#;
        let mut r: Rules = serde_json::from_str(before).unwrap();
        assert!(r.refuses_cookies());
        assert!(r.change(Rule::Cookies, Some(Access::Ask)).is_none());
        r.change(Rule::Cookies, Some(Access::Never)).unwrap();
        let r: Rules = serde_json::from_str(&serde_json::to_string(&r).unwrap()).unwrap();
        assert!(!r.refuses_cookies());
    }
    #[test]
    fn a_rule_never_grants_irreversible_actions_and_covers_subdomains() {
        let mut r = Rules::default();
        assert!(r
            .change(Rule::Action(Action::Pay), Some(Access::Allow))
            .is_none());
        r.change(Rule::Site("example.org".into()), Some(Access::Never))
            .unwrap();
        let r: Rules = serde_json::from_str(&serde_json::to_string(&r).unwrap()).unwrap();
        assert!(!r.allows("https://a.example.org/page"));
        assert!(r.allows("https://otherexample.org"));
        let mut r = r;
        r.change(Rule::OtherSites, Some(Access::Never)).unwrap();
        assert!(!r.allows("https://otherexample.org"));
        r.change(Rule::Site("otherexample.org".into()), Some(Access::Allow))
            .unwrap();
        assert!(r.allows("https://otherexample.org"));
    }
}
