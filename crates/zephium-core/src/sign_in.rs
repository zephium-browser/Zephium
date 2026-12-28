//! A name and password on their way from a page to the person's kept ones, or
//! back. The site is always the one the engine itself saw, never what a page
//! says it is.

use std::fmt;

use url::{Host, Url};
use zeroize::Zeroizing;

const MAX_NAME_BYTES: usize = 1024;
const MAX_PASSWORD_BYTES: usize = 4096;

/// One origin that can be signed in to: encrypted, or on this computer.
/// A password kept for one is never offered on another.
#[derive(
    Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
#[serde(try_from = "String", into = "String")]
pub struct SignInSite(String);

impl SignInSite {
    pub fn of(url: &Url) -> Option<Self> {
        let here = match url.host()? {
            Host::Domain(name) => name == "localhost",
            Host::Ipv4(at) => at.is_loopback(),
            Host::Ipv6(at) => at.is_loopback(),
        };
        (url.scheme() == "https" || url.scheme() == "http" && here)
            .then(|| Self(url.origin().ascii_serialization()))
    }
    /// The origin written out, as kept or as an engine reports it.
    pub fn parse(origin: &str) -> Option<Self> {
        let site = Self::of(&Url::parse(origin).ok()?)?;
        (site.0 == origin).then_some(site)
    }
    pub fn as_str(&self) -> &str {
        &self.0
    }
    /// Keep every part that distinguishes two sign-in origins.
    pub fn name(&self) -> &str {
        self.0.strip_prefix("https://").unwrap_or(&self.0)
    }
}

impl TryFrom<String> for SignInSite {
    type Error = &'static str;
    fn try_from(origin: String) -> Result<Self, Self::Error> {
        Self::parse(&origin).ok_or("not a site that can be signed in to")
    }
}
impl From<SignInSite> for String {
    fn from(site: SignInSite) -> Self {
        site.0
    }
}

/// What was typed into a site's own form. It is wiped when dropped and never
/// printed.
#[derive(Clone, PartialEq, Eq)]
pub struct SignIn {
    pub site: SignInSite,
    /// Empty when the page asked for the password alone.
    pub name: String,
    pub password: Zeroizing<String>,
}

impl SignIn {
    pub fn new(site: SignInSite, name: String, password: String) -> Option<Self> {
        let password = Zeroizing::new(password);
        (!password.is_empty()
            && password.len() <= MAX_PASSWORD_BYTES
            && name.len() <= MAX_NAME_BYTES
            && !name.chars().any(char::is_control)
            && !password.contains('\0'))
        .then_some(Self {
            site,
            name: name.trim().to_owned(),
            password,
        })
    }
}

impl fmt::Debug for SignIn {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SignIn(redacted)")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_password_belongs_to_one_encrypted_origin() {
        let of = |url: &str| SignInSite::of(&Url::parse(url).unwrap());
        let site = of("https://www.example.com/login?next=1#top").unwrap();
        assert_eq!(site.as_str(), "https://www.example.com");
        assert_eq!(site.name(), "www.example.com");
        for (origin, label) in [
            ("https://example.com:8443", "example.com:8443"),
            ("https://localhost", "localhost"),
            ("http://localhost", "http://localhost"),
            ("http://[::1]:8000", "http://[::1]:8000"),
        ] {
            assert_eq!(SignInSite::parse(origin).unwrap().name(), label);
        }
        for other in [
            "https://example.com",
            "https://example.com.evil.test",
            "https://www.example.com:8443",
        ] {
            assert_ne!(of(other), Some(site.clone()), "{other}");
        }
        for refused in [
            "http://www.example.com",
            "http://localhost.evil.test",
            "data:text/html,x",
            "file:///tmp/a",
            "about:blank",
        ] {
            assert_eq!(of(refused), None, "{refused}");
        }
        assert!(of("http://127.0.0.1:8080/in").is_some());
        assert_eq!(SignInSite::parse("https://www.example.com/"), None);
        assert_eq!(SignInSite::parse("https://www.example.com"), Some(site));
    }

    #[test]
    fn a_sign_in_never_prints() {
        let site = SignInSite::parse("https://example.com").unwrap();
        let kept = SignIn::new(site, "ana".into(), "hunter2".into()).unwrap();
        let said = format!("{kept:?}");
        assert!(!said.contains("hunter2") && !said.contains("ana"));
    }
}
