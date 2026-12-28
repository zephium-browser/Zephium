//! What is known about the proxies in use: which addresses they are, and the
//! names and passwords the person typed for them, so requests that are not a
//! page's can pass too. Held in memory for this run only; never written down
//! or printed.

use std::sync::{PoisonError, RwLock};

use zephium_core::http_auth::HttpCredentials;

use crate::route::Route;

static SEEN: RwLock<Vec<(String, u16)>> = RwLock::new(Vec::new());

/// Notes a proxy the system named.
pub(crate) fn seen(route: &Route) {
    let Route::Http { host, port } = route else {
        return;
    };
    let proxy = (host.to_ascii_lowercase(), *port);
    let mut seen = SEEN.write().unwrap_or_else(PoisonError::into_inner);
    if !seen.contains(&proxy) {
        if seen.len() >= MAX_PROXIES {
            seen.remove(0);
        }
        seen.push(proxy);
    }
}

#[cfg(windows)]
pub(crate) fn none_seen() -> bool {
    SEEN.read()
        .unwrap_or_else(PoisonError::into_inner)
        .is_empty()
}

/// Whether the system has named `host:port` as a proxy in this run.
pub fn is_system_proxy(host: &str, port: u16) -> bool {
    SEEN.read()
        .unwrap_or_else(PoisonError::into_inner)
        .iter()
        .any(|(known, at)| *at == port && known.eq_ignore_ascii_case(host))
}

const MAX_PROXIES: usize = 16;

#[derive(Default)]
struct SignIns {
    revision: u64,
    known: Vec<(String, HttpCredentials)>,
}

static SIGN_INS: RwLock<SignIns> = RwLock::new(SignIns {
    revision: 0,
    known: Vec::new(),
});

/// `host` or `host:port`, as a sign-in card names the proxy.
fn key(proxy: &str) -> String {
    let proxy = proxy.to_ascii_lowercase();
    let after = proxy
        .rsplit_once(']')
        .map_or(proxy.as_str(), |(_, rest)| rest);
    if after.contains(':') {
        proxy
    } else {
        format!("{proxy}:80")
    }
}

pub fn remember_proxy_sign_in(proxy: &str, credentials: HttpCredentials) {
    let mut sign_ins = SIGN_INS.write().unwrap_or_else(PoisonError::into_inner);
    let key = key(proxy);
    sign_ins.known.retain(|(known, _)| *known != key);
    if sign_ins.known.len() >= MAX_PROXIES {
        sign_ins.known.remove(0);
    }
    sign_ins.known.push((key, credentials));
    sign_ins.revision = sign_ins.revision.wrapping_add(1);
}

/// A refused password must not be sent again: some networks lock the account.
pub fn forget_proxy_sign_in(proxy: &str) {
    let mut sign_ins = SIGN_INS.write().unwrap_or_else(PoisonError::into_inner);
    let key = key(proxy);
    sign_ins.known.retain(|(known, _)| *known != key);
    sign_ins.revision = sign_ins.revision.wrapping_add(1);
}

pub(crate) fn revision() -> u64 {
    SIGN_INS
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .revision
}

/// What was typed for the proxy at this address.
pub(crate) fn for_proxy(proxy: &str) -> Option<HttpCredentials> {
    let url = url::Url::parse(proxy).ok()?;
    let here = format!(
        "{}:{}",
        url.host_str()?.to_ascii_lowercase(),
        url.port_or_known_default()?
    );
    let sign_ins = SIGN_INS.read().unwrap_or_else(PoisonError::into_inner);
    let known = sign_ins.known.iter().find(|(known, _)| *known == here);
    known.map(|(_, credentials)| credentials.clone())
}

/// The proxy's address, carrying the sign-in typed for it.
pub(crate) fn signed(proxy: &str) -> Option<url::Url> {
    let mut url = url::Url::parse(proxy).ok()?;
    if let Some(credentials) = for_proxy(proxy) {
        url.set_username(credentials.username()).ok()?;
        url.set_password(Some(credentials.password())).ok()?;
    }
    Some(url)
}
