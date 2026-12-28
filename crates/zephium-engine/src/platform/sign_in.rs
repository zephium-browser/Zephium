use std::{
    cell::RefCell,
    collections::HashMap,
    time::{Duration, Instant},
};
use zephium_core::{
    ids::ProfileId,
    sign_in::{SignIn, SignInSite},
};
pub(crate) enum SignInMessage {
    /// The person sent this; whether it worked is not known yet.
    Sent(SignIn),
    /// The form it was typed into is no longer there.
    Gone,
}

thread_local! {
    /// Profiles that keep passwords, and whether they offer to. A private
    /// window's is never here, so its pages carry no script at all.
    static KEEPING: RefCell<HashMap<ProfileId, bool>> = RefCell::new(HashMap::new());
}

pub(crate) fn keeps(profile: ProfileId) -> bool {
    KEEPING.with(|keeping| keeping.borrow().contains_key(&profile))
}
pub(crate) fn offers(profile: ProfileId) -> bool {
    KEEPING.with(|keeping| keeping.borrow().get(&profile).copied().unwrap_or(false))
}
pub(crate) fn set_keeping(profile: ProfileId, offers: bool) {
    KEEPING.with(|keeping| keeping.borrow_mut().insert(profile, offers));
}

pub(crate) fn remove_profile(profile: ProfileId) {
    KEEPING.with_borrow_mut(|keeping| keeping.remove(&profile));
}

pub(crate) struct FirstStep {
    pub(crate) site: SignInSite,
    pub(crate) name: String,
    pub(crate) at: Instant,
}
impl FirstStep {
    pub(crate) fn for_site(self, site: &SignInSite) -> Option<String> {
        (self.site == *site && self.at.elapsed() < Duration::from_secs(60)).then_some(self.name)
    }
}

#[cfg(any(windows, test))]
pub(crate) mod channel;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_first_step_belongs_to_one_site_for_one_minute() {
        let site = SignInSite::parse("https://shop.example").unwrap();
        let first = |at| FirstStep {
            site: site.clone(),
            name: "ana".into(),
            at,
        };
        let now = Instant::now();
        assert_eq!(first(now).for_site(&site).as_deref(), Some("ana"));
        assert!(first(now - Duration::from_secs(61))
            .for_site(&site)
            .is_none());
        for other in ["https://shop.example:444", "https://other.example"] {
            assert!(first(now)
                .for_site(&SignInSite::parse(other).unwrap())
                .is_none());
        }
    }
    #[test]
    fn removing_one_profile_drops_its_forms_only() {
        let (a, b) = (ProfileId::generate(), ProfileId::generate());
        set_keeping(a, true);
        set_keeping(b, false);
        remove_profile(a);
        assert!(!keeps(a) && !offers(a) && keeps(b) && !offers(b));
        remove_profile(b);
    }
}
