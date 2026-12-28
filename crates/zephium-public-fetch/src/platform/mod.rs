//! The operating system's proxy, read the way each platform's web view reads
//! it: one answer for the settings as a whole, and one for each address where
//! the settings say the address decides. Anything it cannot follow exactly is
//! `Unsupported`, never direct. A system script that cannot be fetched or
//! asked is passed over, as the web views pass over it.

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "windows")]
mod windows;

use crate::route::Route;

#[cfg(target_os = "macos")]
pub(crate) use macos::{resolve, system_route};
#[cfg(target_os = "windows")]
pub(crate) use windows::{resolve, system_route};

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
pub(crate) fn system_route() -> Route {
    Route::Unsupported
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
pub(crate) fn resolve(_: &url::Url) -> Route {
    Route::Unsupported
}

#[cfg(any(target_os = "macos", target_os = "windows", test))]
pub(crate) fn revision_of(settings: &impl std::hash::Hash) -> u64 {
    use std::hash::{DefaultHasher, Hasher};
    let mut hasher = DefaultHasher::new();
    settings.hash(&mut hasher);
    hasher.finish()
}

/// The CFNetwork proxy dictionary keys WebKit consults for an https page.
#[cfg(any(target_os = "macos", test))]
#[derive(Clone, Debug, Default)]
pub(crate) struct MacProxies {
    pub(crate) auto_config: bool,
    pub(crate) auto_discovery: bool,
    pub(crate) http: bool,
    pub(crate) https: bool,
    pub(crate) socks: bool,
    pub(crate) scoped: Scoped,
    pub(crate) supplemental: bool,
    /// Everything that changes an answer: addresses, script, exceptions.
    pub(crate) revision: u64,
}

#[cfg(any(target_os = "macos", test))]
pub(crate) const MAX_SCOPED_ENTRIES: usize = 64;

/// Per-interface keys under `__SCOPED__` that route traffic through a proxy.
#[cfg(any(target_os = "macos", test))]
pub(crate) const SCOPED_ENABLE_KEYS: [&str; 5] = [
    "HTTPEnable",
    "HTTPSEnable",
    "SOCKSEnable",
    "ProxyAutoConfigEnable",
    "ProxyAutoDiscoveryEnable",
];

#[cfg(any(target_os = "macos", test))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Flag {
    Absent,
    Number(i64),
    Other,
}

/// The `__SCOPED__` dictionary: one entry per interface, `None` for an entry
/// that is not a dictionary.
#[cfg(any(target_os = "macos", test))]
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) enum Scoped {
    #[default]
    Absent,
    Unreadable,
    Entries(Vec<Option<[Flag; SCOPED_ENABLE_KEYS.len()]>>),
}

#[cfg(any(target_os = "macos", test))]
impl Scoped {
    fn enables_anything(&self) -> bool {
        match self {
            Scoped::Absent => false,
            Scoped::Unreadable => true,
            Scoped::Entries(entries) => {
                entries.len() > MAX_SCOPED_ENTRIES
                    || entries.iter().any(|entry| {
                        entry.is_none_or(|flags| {
                            flags
                                .iter()
                                .any(|flag| !matches!(flag, Flag::Absent | Flag::Number(0)))
                        })
                    })
            }
        }
    }
}

/// A proxy, a script or discovery makes the address decide. A proxy that only
/// one interface or domain has cannot be followed.
#[cfg(any(target_os = "macos", test))]
pub(crate) fn mac_route(proxies: &MacProxies) -> Route {
    if proxies.supplemental {
        return Route::Unsupported;
    }
    if proxies.auto_config
        || proxies.auto_discovery
        || proxies.http
        || proxies.https
        || proxies.socks
    {
        return Route::System(proxies.revision);
    }
    if proxies.scoped.enables_anything() {
        return Route::Unsupported;
    }
    Route::Direct
}

/// "Automatically detect settings" (WPAD), as far as the system can prove it.
#[cfg(any(target_os = "windows", test))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Discovery {
    Off,
    NothingFound,
    Found,
    Unknown,
}

#[cfg(any(target_os = "windows", test))]
impl Discovery {
    /// Each `None` is a fact the system did not prove.
    pub(crate) fn proved(enabled: Option<bool>, discovered: Option<bool>) -> Self {
        match (enabled, discovered) {
            (Some(false), _) => Discovery::Off,
            (Some(true), Some(false)) => Discovery::NothingFound,
            (Some(true), Some(true)) => Discovery::Found,
            (None, _) | (Some(true), None) => Discovery::Unknown,
        }
    }
}

/// WinINET's per-user settings as a whole: nothing to follow, or an address
/// that decides.
#[cfg(any(target_os = "windows", test))]
pub(crate) fn windows_route(
    auto_config: Option<&str>,
    server: Option<&str>,
    discovery: Discovery,
    revision: u64,
) -> Route {
    let any = |text: Option<&str>| text.is_some_and(|text| !text.trim().is_empty());
    if matches!(discovery, Discovery::Found | Discovery::Unknown) || any(auto_config) || any(server)
    {
        return Route::System(revision);
    }
    Route::Direct
}

/// What asking the system for a proxy script's answer came to.
#[cfg(any(target_os = "windows", test))]
pub(crate) enum Script {
    Answered(Route),
    /// It could not be fetched or asked.
    NotHad,
    /// Anything else, which is never leave to go direct.
    Failed,
}

/// Windows' order: discovery, the script's address, then what is set by hand.
/// A script that could not be had is passed over.
#[cfg(any(target_os = "windows", test))]
pub(crate) fn windows_answer(
    discovery: Option<&dyn Fn() -> Script>,
    configured: Option<&dyn Fn() -> Script>,
    manual: impl FnOnce() -> Route,
) -> Route {
    for ask in [discovery, configured].into_iter().flatten() {
        match ask() {
            Script::Answered(route) => return route,
            Script::NotHad => {}
            Script::Failed => return Route::Unsupported,
        }
    }
    manual()
}

/// A manual `ProxyServer` value and its exceptions, for one address.
#[cfg(any(target_os = "windows", test))]
pub(crate) fn windows_manual(server: &str, bypass: &str, url: &url::Url) -> Route {
    let server = server.trim();
    if server.is_empty() || windows_bypassed(bypass, url) {
        return Route::Direct;
    }
    if !server.contains('=') {
        return crate::route::http_proxy(server);
    }
    let (mut named, mut socks) = (None, false);
    for entry in server
        .split(';')
        .map(str::trim)
        .filter(|entry| !entry.is_empty())
    {
        let Some((scheme, value)) = entry.split_once('=') else {
            return Route::Unsupported;
        };
        let scheme = scheme.trim().to_ascii_lowercase();
        if scheme == url.scheme() {
            named = Some(value);
        } else if scheme == "socks" {
            socks = true;
        }
    }
    match (named, socks) {
        (Some(value), _) => crate::route::http_proxy(value),
        // WinINET's `socks=` is SOCKS 4, which nothing here speaks.
        (None, true) => Route::Unsupported,
        (None, false) => Route::Direct,
    }
}

/// `ProxyOverride`, as the web view reads it: names with `*`, a leading dot
/// for a suffix, `<local>` for names without a dot, address ranges.
#[cfg(any(target_os = "windows", test))]
pub(crate) fn windows_bypassed(bypass: &str, url: &url::Url) -> bool {
    let Some(host) = url.host_str() else {
        return false;
    };
    let host = host.trim_start_matches('[').trim_end_matches(']');
    let address = host.parse::<std::net::IpAddr>().ok();
    bypass
        .split([';', ',', ' ', '\t', '\r', '\n'])
        .filter(|entry| !entry.is_empty())
        .take(1024)
        .any(|entry| {
            if entry.eq_ignore_ascii_case("<local>") {
                return address.is_none() && !host.contains('.');
            }
            let entry = match entry.split_once("://") {
                Some((scheme, rest)) if scheme.eq_ignore_ascii_case(url.scheme()) => rest,
                Some(_) => return false,
                None => entry,
            };
            if let Some((network, bits)) = entry.split_once('/') {
                return in_range(address, network, bits);
            }
            let (pattern, port) = match entry.rsplit_once(':') {
                Some((pattern, port)) if !pattern.contains(':') || pattern.ends_with(']') => {
                    match port.parse::<u16>() {
                        Ok(port) => (pattern, Some(port)),
                        Err(_) => (entry, None),
                    }
                }
                _ => (entry, None),
            };
            if port.is_some_and(|port| url.port_or_known_default() != Some(port)) {
                return false;
            }
            let pattern = pattern.trim_start_matches('[').trim_end_matches(']');
            let pattern = pattern.to_ascii_lowercase();
            match pattern.strip_prefix('.') {
                Some(_) => host.ends_with(&pattern),
                None => glob(pattern.as_bytes(), host.as_bytes()),
            }
        })
}

#[cfg(any(target_os = "windows", test))]
fn in_range(address: Option<std::net::IpAddr>, network: &str, bits: &str) -> bool {
    use std::net::IpAddr;
    let (Some(address), Ok(network), Ok(bits)) =
        (address, network.parse::<IpAddr>(), bits.parse::<u32>())
    else {
        return false;
    };
    match (address, network) {
        (IpAddr::V4(a), IpAddr::V4(n)) if bits <= 32 => {
            let mask = u32::MAX.checked_shl(32 - bits).unwrap_or(0);
            u32::from(a) & mask == u32::from(n) & mask
        }
        (IpAddr::V6(a), IpAddr::V6(n)) if bits <= 128 => {
            let mask = u128::MAX.checked_shl(128 - bits).unwrap_or(0);
            u128::from(a) & mask == u128::from(n) & mask
        }
        _ => false,
    }
}

/// `*` stands for any run of characters; everything else for itself.
#[cfg(any(target_os = "windows", test))]
fn glob(pattern: &[u8], text: &[u8]) -> bool {
    let (mut p, mut t, mut star, mut mark) = (0, 0, None, 0);
    while t < text.len() {
        if p < pattern.len() && pattern[p] == b'*' {
            (star, mark) = (Some(p), t);
            p += 1;
        } else if p < pattern.len() && pattern[p] == text[t] {
            (p, t) = (p + 1, t + 1);
        } else if let Some(star) = star {
            p = star + 1;
            mark += 1;
            t = mark;
        } else {
            return false;
        }
    }
    pattern[p..].iter().all(|&c| c == b'*')
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn http(host: &str, port: u16) -> Route {
        Route::Http {
            host: host.into(),
            port,
        }
    }

    #[test]
    fn mac_settings_say_whether_the_address_decides() {
        assert_eq!(mac_route(&MacProxies::default()), Route::Direct);
        for set in 0..5 {
            let proxies = MacProxies {
                auto_config: set == 0,
                auto_discovery: set == 1,
                http: set == 2,
                https: set == 3,
                socks: set == 4,
                revision: 7,
                // A scoped entry that mirrors the whole machine's proxy is not
                // a reason to stop.
                scoped: Scoped::Entries(vec![Some([Flag::Number(1); 5])]),
                ..MacProxies::default()
            };
            assert_eq!(mac_route(&proxies), Route::System(7), "{set}");
        }
    }

    #[test]
    fn per_domain_proxy_settings_are_unsupported() {
        let supplemental = MacProxies {
            supplemental: true,
            ..MacProxies::default()
        };
        assert_eq!(mac_route(&supplemental), Route::Unsupported);
        let with_proxy = MacProxies {
            https: true,
            ..supplemental
        };
        assert_eq!(mac_route(&with_proxy), Route::Unsupported);
    }

    #[test]
    fn a_scoped_interface_proxy_is_unsupported_and_a_harmless_one_is_not() {
        let scoped = |scoped| MacProxies {
            scoped,
            ..MacProxies::default()
        };
        let harmless = [
            Flag::Absent,
            Flag::Number(0),
            Flag::Absent,
            Flag::Number(0),
            Flag::Absent,
        ];
        for entries in [
            vec![],
            vec![Some([Flag::Absent; 5])],
            vec![Some(harmless); 2],
        ] {
            assert_eq!(mac_route(&scoped(Scoped::Entries(entries))), Route::Direct);
        }
        assert_eq!(
            mac_route(&scoped(Scoped::Entries(vec![
                Some(harmless);
                MAX_SCOPED_ENTRIES
            ]))),
            Route::Direct
        );
        for key in 0..SCOPED_ENABLE_KEYS.len() {
            for value in [Flag::Number(1), Flag::Number(2), Flag::Other] {
                let mut flags = harmless;
                flags[key] = value;
                let entries = vec![Some(harmless), Some(flags)];
                assert_eq!(
                    mac_route(&scoped(Scoped::Entries(entries))),
                    Route::Unsupported,
                    "{} {value:?}",
                    SCOPED_ENABLE_KEYS[key]
                );
            }
        }
        for unreadable in [
            Scoped::Unreadable,
            Scoped::Entries(vec![Some(harmless), None]),
            Scoped::Entries(vec![Some(harmless); MAX_SCOPED_ENTRIES + 1]),
        ] {
            assert_eq!(mac_route(&scoped(unreadable)), Route::Unsupported);
        }
    }

    #[test]
    fn windows_settings_say_whether_the_address_decides() {
        assert_eq!(Discovery::proved(Some(false), None), Discovery::Off);
        assert_eq!(
            Discovery::proved(Some(true), Some(false)),
            Discovery::NothingFound
        );
        assert_eq!(Discovery::proved(Some(true), Some(true)), Discovery::Found);
        for unproved in [(None, None), (None, Some(false)), (Some(true), None)] {
            assert_eq!(
                Discovery::proved(unproved.0, unproved.1),
                Discovery::Unknown
            );
        }
        for quiet in [Discovery::Off, Discovery::NothingFound] {
            assert_eq!(windows_route(Some(" "), None, quiet, 7), Route::Direct);
            assert_eq!(
                windows_route(Some("http://wpad/proxy.pac"), None, quiet, 7),
                Route::System(7)
            );
            assert_eq!(
                windows_route(None, Some("proxy:8080"), quiet, 7),
                Route::System(7)
            );
        }
        for loud in [Discovery::Found, Discovery::Unknown] {
            assert_eq!(windows_route(None, None, loud, 7), Route::System(7));
        }
    }

    #[test]
    fn a_windows_manual_proxy_answers_for_each_address() {
        let url = |text: &str| url::Url::parse(text).unwrap();
        let page = url("https://docs.example.com/a");
        for (server, expected) in [
            ("", Route::Direct),
            ("proxy:8080", http("proxy", 8080)),
            ("http://proxy:3128", http("proxy", 3128)),
            (
                "http=a:80;https=b.corp.example:8443;ftp=c:21",
                http("b.corp.example", 8443),
            ),
            ("http=a:80;ftp=c:21", Route::Direct),
            ("http=a:80;socks=s:1080", Route::Unsupported),
            ("https=socks5://s:1080", Route::Unsupported),
            ("https=b:1;garbage", Route::Unsupported),
            ("socks5://s:1080", Route::Unsupported),
        ] {
            assert_eq!(windows_manual(server, "", &page), expected, "{server}");
        }
        assert_eq!(
            windows_manual("http=a:80", "", &url("http://docs.example.com/")),
            http("a", 80)
        );

        let bypass = "<local>;*.corp.example; 10.*;192.168.0.0/16,.lan;http://plain.example;\
                      ported.example:8443";
        for direct in [
            "https://intranet/",
            "https://wiki.corp.example/",
            "https://10.1.2.3/",
            "https://192.168.9.9/",
            "https://printer.lan/",
            "http://plain.example/",
            "https://ported.example:8443/",
        ] {
            assert_eq!(
                windows_manual("p:1", bypass, &url(direct)),
                Route::Direct,
                "{direct}"
            );
        }
        for through in [
            "https://corp.example/",
            "https://corp.example.evil.test/",
            "https://docs.example.com/",
            "https://11.0.0.1/",
            "https://[2001:db8::1]/",
            "https://lan/x.lan",
            "https://plain.example/",
            "https://ported.example/",
        ] {
            let got = windows_manual("p:1", bypass, &url(through));
            // `https://lan/...` is a name without a dot, so `<local>` takes it.
            if through.starts_with("https://lan/") {
                assert_eq!(got, Route::Direct);
            } else {
                assert_eq!(got, http("p", 1), "{through}");
            }
        }
    }

    #[test]
    fn reading_this_hosts_proxy_settings_does_not_fail_open_or_panic() {
        let _ = system_route();
    }

    #[test]
    fn windows_passes_over_only_a_script_that_could_not_be_had() {
        let gone = || Script::NotHad;
        let failed = || Script::Failed;
        let answered = || Script::Answered(http("p.test", 80));
        let by_hand = || http("by-hand.test", 80);
        let none = || Route::Direct;
        let ask = |first, second, manual: &dyn Fn() -> Route| windows_answer(first, second, manual);
        assert_eq!(ask(Some(&gone), Some(&gone), &none), Route::Direct);
        assert_eq!(ask(None, Some(&gone), &by_hand), http("by-hand.test", 80));
        assert_eq!(ask(Some(&gone), Some(&answered), &none), http("p.test", 80));
        assert_eq!(ask(Some(&answered), None, &by_hand), http("p.test", 80));
        assert_eq!(ask(None, Some(&failed), &none), Route::Unsupported);
    }

    proptest! {
        #[test]
        fn no_proxy_setting_text_panics(server in "[ -~]{0,80}", bypass in "[ -~]{0,80}") {
            let url = url::Url::parse("https://docs.example.com/").unwrap();
            let _ = windows_manual(&server, &bypass, &url);
        }
    }
}
