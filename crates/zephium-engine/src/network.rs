//! Proxy selection follows the partition of each new native view.
//! Public cards use their owner's network settings without sharing cookies.
use std::{
    collections::HashMap,
    sync::{LazyLock, OnceLock, RwLock},
};
use zephium_core::{ids::ProfileId, proxy::ProxyServer};

#[derive(Default)]
struct Routes {
    proxies: HashMap<ProfileId, Option<ProxyServer>>,
    owners: HashMap<ProfileId, ProfileId>,
}
static ROUTES: LazyLock<RwLock<Routes>> = LazyLock::new(Default::default);

impl Routes {
    fn owner(&self, id: ProfileId) -> ProfileId {
        self.owners.get(&id).copied().unwrap_or(id)
    }
}

#[cfg(any(feature = "agentic-browser", test))]
pub(crate) fn register(
    id: ProfileId,
    public: ProfileId,
    owner: Option<ProfileId>,
    proxy: Option<ProxyServer>,
) -> bool {
    let Ok(mut routes) = ROUTES.write() else {
        return false;
    };
    if [id, public]
        .iter()
        .any(|key| routes.owners.contains_key(key) || routes.proxies.contains_key(key))
        || id == public
    {
        return false;
    }
    let source = owner.unwrap_or(id);
    if owner.is_some() {
        if !routes.proxies.contains_key(&source) {
            return false;
        }
        routes.owners.insert(id, source);
    } else {
        routes.proxies.insert(id, proxy);
    }
    routes.owners.insert(public, source);
    true
}

pub(crate) fn set_profile(id: ProfileId, proxy: Option<ProxyServer>) -> bool {
    let Ok(mut routes) = ROUTES.write() else {
        return false;
    };
    let Some(value) = routes.proxies.get_mut(&id) else {
        return false;
    };
    *value = proxy;
    true
}

pub(crate) fn retire(id: ProfileId, public: ProfileId) {
    let mut routes = ROUTES
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    routes.proxies.remove(&id);
    routes
        .owners
        .retain(|key, owner| *owner != id && *key != id && *key != public);
}
pub(crate) fn for_profile(id: ProfileId) -> Result<Option<ProxyServer>, &'static str> {
    let routes = ROUTES.read().map_err(|_| "network settings unavailable")?;
    routes
        .proxies
        .get(&routes.owner(id))
        .cloned()
        .ok_or("unknown network profile")
}

// Private profiles and anonymous cards inherit a route. Only an ordinary
// profile has its own entry, even when no proxy is configured.
#[cfg(all(feature = "agentic-browser", any(target_os = "macos", windows)))]
pub(crate) fn owns_route(id: ProfileId) -> bool {
    ROUTES
        .read()
        .is_ok_and(|routes| routes.proxies.contains_key(&id))
}

pub(crate) fn owner(id: ProfileId) -> Option<ProfileId> {
    ROUTES.read().ok()?.owners.get(&id).copied()
}

/// The app says which addresses are the system's proxies: WebView2 names a
/// proxy that asks for a sign-in by its address alone.
pub fn recognise_system_proxy(known: fn(&str, u16) -> bool) {
    let _ = SYSTEM_PROXY.set(known);
}
static SYSTEM_PROXY: OnceLock<fn(&str, u16) -> bool> = OnceLock::new();

/// Whether `host:port` is the proxy this profile's pages go through.
#[cfg(any(windows, test))]
pub(crate) fn is_proxy(profile: ProfileId, host: &str, port: u16) -> bool {
    match for_profile(profile) {
        Ok(Some(manual)) => {
            let named = manual.host.trim_start_matches('[').trim_end_matches(']');
            named.eq_ignore_ascii_case(host) && manual.port == port
        }
        _ => SYSTEM_PROXY.get().is_some_and(|known| known(host, port)),
    }
}

static PROXY: RwLock<Option<ProxyServer>> = RwLock::new(None);

pub(crate) fn set(proxy: Option<ProxyServer>) {
    *PROXY
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = proxy;
}

#[cfg(any(target_os = "macos", test))]
pub(crate) fn current() -> Option<ProxyServer> {
    PROXY
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone()
}

/// WebView2's browser arguments for a new environment. An environment keeps
/// them for as long as its browser process runs.
#[cfg(test)]
pub(crate) fn browser_arguments() -> String {
    arguments(current())
}
#[cfg(windows)]
pub(crate) fn profile_arguments(id: ProfileId) -> Option<String> {
    Some(arguments(for_profile(id).ok()?))
}
#[cfg(any(windows, test))]
fn arguments(proxy: Option<ProxyServer>) -> String {
    let mut arguments = String::from("--disable-features=msWebOOUI,msPdfOOUI");
    if let Some(proxy) = proxy {
        arguments.push(' ');
        arguments.push_str(&proxy.browser_argument());
        // WebView2 otherwise silently bypasses an explicit proxy for loopback.
        arguments.push_str(" --proxy-bypass-list=<-loopback>");
    }
    arguments
}

#[cfg(test)]
mod tests {
    use super::*;
    use zephium_core::proxy::from_settings;

    #[test]
    fn a_sign_in_is_the_proxys_only_at_the_proxys_own_address() {
        let [named, public] = std::array::from_fn(|_| ProfileId::generate());
        let proxy = from_settings("http", "proxy.test:8080");
        assert!(register(named, public, None, proxy));
        assert!(is_proxy(named, "PROXY.test", 8080));
        for (host, port) in [("proxy.test", 80), ("site.test", 8080)] {
            assert!(!is_proxy(named, host, port), "{host}:{port}");
        }
    }

    #[test]
    fn private_and_public_views_follow_only_the_registered_owner() {
        let [named, public, private, anonymous] = std::array::from_fn(|_| ProfileId::generate());
        let proxy = from_settings("http", "127.0.0.1:8080");
        assert!(for_profile(public).is_err());
        assert!(!register(private, anonymous, Some(named), None));
        assert!(register(named, public, None, proxy.clone()));
        assert!(register(private, anonymous, Some(named), None));
        for id in [named, public, private, anonymous] {
            assert_eq!(for_profile(id), Ok(proxy.clone()));
        }
        let changed = from_settings("socks5", "127.0.0.1:9050");
        assert!(set_profile(named, changed.clone()));
        assert_eq!(for_profile(private), Ok(changed.clone()));
        assert_eq!(for_profile(anonymous), Ok(changed.clone()));
        retire(private, anonymous);
        assert!(for_profile(private).is_err() && for_profile(anonymous).is_err());
        assert_eq!(for_profile(public), Ok(changed));
        assert!(set_profile(named, None));
        assert_eq!(for_profile(public), Ok(None));
        retire(named, public);
        assert!(!set_profile(named, proxy));
        assert!(for_profile(named).is_err() && for_profile(public).is_err());
    }

    // The proxy is process-wide; tests that set it take turns.
    static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());

    #[test]
    fn a_new_environment_carries_the_proxy_chosen_when_it_is_made() {
        let _serial = SERIAL
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        set(None);
        assert_eq!(
            browser_arguments(),
            "--disable-features=msWebOOUI,msPdfOOUI"
        );
        set(from_settings("socks5", "127.0.0.1:9050"));
        assert_eq!(
            browser_arguments(),
            "--disable-features=msWebOOUI,msPdfOOUI --proxy-server=socks5://127.0.0.1:9050 --proxy-bypass-list=<-loopback>"
        );
        set(None);
        assert_eq!(current(), None);
    }

    #[test]
    fn page_environments_keep_their_network_service_in_its_own_process() {
        let _serial = SERIAL
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        for proxy in [None, from_settings("socks5", "127.0.0.1:9050")] {
            set(proxy);
            let arguments = browser_arguments().to_ascii_lowercase();
            assert!(!arguments.contains("networkserviceinprocess"));
            assert!(!arguments.contains("--enable-features"));
            assert!(!arguments.contains("single-process"));
        }
        set(None);
    }
}
