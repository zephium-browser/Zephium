//! Network configuration (DoH DNS + Custom Proxy) for content views,
//! supporting both a Global default and optional per-Space (`storage_profile`)
//! overrides.
//!
//! Each `storage_profile` owns its own WebView2 `user_data_folder` and
//! `CoreWebView2Environment`. Proxy arguments are merged with Zephium's base
//! WebView2 arguments at environment creation; DoH settings are merged
//! atomically into `<user_data_folder>/EBWebView/Local State`; proxy auth
//! credentials are never placed on the command line and are decrypted only
//! on demand when WebView2 raises a matching proxy `BasicAuthenticationRequested`
//! challenge.

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, OnceLock, RwLock};

use base64::Engine as _;
use url::Url;
use zeroize::Zeroizing;

use zephium_core::ids::ProfileId;
use zephium_core::network::{NetworkConfig, ProxyMode};
use zephium_core::proxy::ProxyServer;

const BASE_WEBVIEW2_ARGS: &str = "--disable-features=msWebOOUI,msPdfOOUI";

pub type ProxySecretDecryptor = Arc<dyn Fn(&[u8]) -> Option<Zeroizing<Vec<u8>>> + Send + Sync>;

#[derive(Default)]
struct NetworkState {
    legacy_proxy: Option<ProxyServer>,
    configured: bool,
    global: NetworkConfig,
    overrides: HashMap<ProfileId, NetworkConfig>,
    applied_profiles: HashMap<ProfileId, NetworkConfig>,
    secret_decryptor: Option<ProxySecretDecryptor>,
}

fn state() -> &'static RwLock<NetworkState> {
    static STATE: OnceLock<RwLock<NetworkState>> = OnceLock::new();
    STATE.get_or_init(|| RwLock::new(NetworkState::default()))
}

pub(crate) fn set(proxy: Option<ProxyServer>) {
    let mut guard = state()
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    guard.legacy_proxy = proxy;
}

#[cfg_attr(not(any(target_os = "macos", test)), allow(dead_code))]
pub(crate) fn current() -> Option<ProxyServer> {
    let guard = state()
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if guard.configured {
        guard.global.proxy.to_legacy_proxy_server()
    } else {
        guard.legacy_proxy.clone()
    }
}

/// Replaces the structured Global and per-Space network configuration snapshot.
pub(crate) fn set_configs(global: NetworkConfig, overrides: HashMap<ProfileId, NetworkConfig>) {
    let mut guard = state()
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    guard.configured = true;
    guard.legacy_proxy = global.proxy.to_legacy_proxy_server();
    guard.global = global;
    guard.overrides = overrides;
}

/// Registers the OS secret decryptor (Windows DPAPI) for proxy authentication.
pub(crate) fn set_secret_decryptor(decryptor: ProxySecretDecryptor) {
    let mut guard = state()
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    guard.secret_decryptor = Some(decryptor);
}

/// Resolves the effective network configuration for `profile` (Space override
/// if present, otherwise Global default).
pub(crate) fn effective_for(profile: ProfileId) -> NetworkConfig {
    let guard = state()
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(override_cfg) = guard.overrides.get(&profile) {
        return override_cfg.clone();
    }
    guard.global.clone()
}

/// Records the exact config applied when `profile`'s WebView2 environment launched.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub(crate) fn record_applied_for(profile: ProfileId, config: NetworkConfig) {
    let mut guard = state()
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    guard.applied_profiles.insert(profile, config);
}

/// Drops the applied-environment record once a profile's browser process exits
/// or is erased.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub(crate) fn clear_applied_for(profile: ProfileId) {
    let mut guard = state()
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    guard.applied_profiles.remove(&profile);
}

/// Returns whether a restart is required for the saved network config to take
/// effect on running WebView2 environments.
pub(crate) fn pending_restart(scope: Option<ProfileId>) -> bool {
    let guard = state()
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    match scope {
        Some(profile) => {
            let Some(applied) = guard.applied_profiles.get(&profile) else {
                return false;
            };
            let current = guard.overrides.get(&profile).unwrap_or(&guard.global);
            current.requires_restart_from(applied)
        }
        None => guard.applied_profiles.iter().any(|(profile, applied)| {
            let current = guard.overrides.get(profile).unwrap_or(&guard.global);
            current.requires_restart_from(applied)
        }),
    }
}

/// Returns the applied config for a specific running profile, if any.
pub(crate) fn applied_for(profile: ProfileId) -> Option<NetworkConfig> {
    let guard = state()
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    guard.applied_profiles.get(&profile).cloned()
}

/// WebView2's browser arguments for a new environment (Global fallback).
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub(crate) fn browser_arguments() -> String {
    let guard = state()
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if guard.configured {
        return guard.global.merge_webview2_arguments(BASE_WEBVIEW2_ARGS);
    }
    let mut arguments = String::from(BASE_WEBVIEW2_ARGS);
    if let Some(proxy) = &guard.legacy_proxy {
        arguments.push(' ');
        arguments.push_str(&proxy.browser_argument());
    }
    arguments
}

/// WebView2's browser arguments for a specific Space (`storage_profile`).
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub(crate) fn browser_arguments_for(profile: ProfileId) -> String {
    let guard = state()
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if guard.configured {
        let effective = guard.overrides.get(&profile).unwrap_or(&guard.global);
        return effective.merge_webview2_arguments(BASE_WEBVIEW2_ARGS);
    }
    let mut arguments = String::from(BASE_WEBVIEW2_ARGS);
    if let Some(proxy) = &guard.legacy_proxy {
        arguments.push(' ');
        arguments.push_str(&proxy.browser_argument());
    }
    arguments
}

/// Applies DNS-over-HTTPS settings into `<user_data_dir>/EBWebView/Local State`
/// before WebView2 starts its browser process for `profile`, preserving all
/// unrelated keys in `Local State` via atomic write-and-replace.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub(crate) fn prepare_windows_profile_network(
    user_data_dir: &Path,
    profile: ProfileId,
) -> NetworkConfig {
    let effective = effective_for(profile);
    if let Err(error) = sync_local_state_doh(user_data_dir, &effective) {
        eprintln!("network: could not sync DoH Local State: {error}");
    }
    effective
}

/// Updates `dns_over_https.{mode,templates}` inside `<user_data_dir>/EBWebView/Local State`.
pub(crate) fn sync_local_state_doh(
    user_data_dir: &Path,
    config: &NetworkConfig,
) -> std::io::Result<()> {
    let (mode, templates) = config
        .dns
        .local_state_values()
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidInput, e.to_string()))?;

    let eb_dir = user_data_dir.join("EBWebView");
    let local_state_path = eb_dir.join("Local State");

    // If DoH is System/off and Local State does not exist yet, there is nothing to write.
    if mode == "off" && !local_state_path.exists() {
        return Ok(());
    }

    std::fs::create_dir_all(&eb_dir)?;
    let mut root = match std::fs::read(&local_state_path) {
        Ok(bytes) => match serde_json::from_slice::<serde_json::Value>(&bytes) {
            Ok(serde_json::Value::Object(map)) => map,
            _ => serde_json::Map::new(),
        },
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => serde_json::Map::new(),
        Err(err) => return Err(err),
    };

    let already_matches = root
        .get("dns_over_https")
        .and_then(serde_json::Value::as_object)
        .is_some_and(|doh| {
            doh.get("mode").and_then(serde_json::Value::as_str) == Some(mode)
                && doh.get("templates").and_then(serde_json::Value::as_str)
                    == Some(templates.as_str())
        });
    if already_matches {
        return Ok(());
    }

    let doh_entry = root
        .entry("dns_over_https".to_owned())
        .or_insert_with(|| serde_json::Value::Object(serde_json::Map::new()));
    if !doh_entry.is_object() {
        *doh_entry = serde_json::Value::Object(serde_json::Map::new());
    }
    if let Some(obj) = doh_entry.as_object_mut() {
        obj.insert(
            "mode".to_owned(),
            serde_json::Value::String(mode.to_owned()),
        );
        obj.insert("templates".to_owned(), serde_json::Value::String(templates));
    }

    let serialized = serde_json::to_vec(&serde_json::Value::Object(root))
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    let tmp_path = eb_dir.join("Local State.zephium.tmp");
    std::fs::write(&tmp_path, &serialized)?;
    // On Windows std::fs::rename does not always overwrite an existing target.
    if local_state_path.exists() {
        let _ = std::fs::remove_file(&local_state_path);
    }
    std::fs::rename(&tmp_path, &local_state_path)?;
    Ok(())
}

/// Returns decrypted proxy credentials ONLY when `challenge_uri` matches the
/// configured Manual proxy's exact host and port for `profile`, preventing
/// proxy credentials from ever leaking to an origin website's 401 Basic Auth.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub(crate) fn proxy_credentials_for(
    profile: ProfileId,
    challenge_uri: &str,
) -> Option<(String, Zeroizing<String>)> {
    let (config, decryptor) = {
        let guard = state()
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let cfg = guard
            .overrides
            .get(&profile)
            .unwrap_or(&guard.global)
            .clone();
        (cfg, guard.secret_decryptor.clone())
    };
    if config.proxy.mode != ProxyMode::Manual {
        return None;
    }
    let endpoint = config.proxy.endpoint.as_ref()?;
    let auth = config.proxy.auth.as_ref()?;
    if auth.username.is_empty() {
        return None;
    }
    if !challenge_matches_proxy(challenge_uri, endpoint.host(), endpoint.port()) {
        return None;
    }
    let password = match &auth.password_enc_b64 {
        Some(b64) => {
            let decrypt = decryptor?;
            let ciphertext = base64::engine::general_purpose::STANDARD.decode(b64).ok()?;
            let plain_bytes = decrypt(&ciphertext)?;
            let plain_str = String::from_utf8(plain_bytes.to_vec()).ok()?;
            Zeroizing::new(plain_str)
        }
        None => Zeroizing::new(String::new()),
    };
    Some((auth.username.clone(), password))
}

/// Proxy for Zephium's own outbound transfers (the Prism download manager) of
/// one Space. The password is decrypted into memory only; never log it.
pub struct OutboundProxy {
    pub mode: ProxyMode,
    /// `scheme://host:port` without credentials (Manual mode only).
    pub url: Option<String>,
    pub socks: bool,
    pub username: Option<String>,
    pub password: Option<Zeroizing<String>>,
    pub bypass: Vec<String>,
}

impl std::fmt::Debug for OutboundProxy {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OutboundProxy")
            .field("mode", &self.mode)
            .field("socks", &self.socks)
            .field("has_username", &self.username.is_some())
            .field("has_password", &self.password.is_some())
            .finish_non_exhaustive()
    }
}

pub(crate) fn outbound_proxy_for(profile: ProfileId) -> OutboundProxy {
    let (config, decryptor) = {
        let guard = state()
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let cfg = guard
            .overrides
            .get(&profile)
            .unwrap_or(&guard.global)
            .clone();
        (cfg, guard.secret_decryptor.clone())
    };
    let proxy = &config.proxy;
    let bypass = proxy
        .bypass_list
        .as_str()
        .split([';', ',', '\n'])
        .map(str::trim)
        .filter(|e| !e.is_empty())
        .map(str::to_string)
        .collect();
    let mut out = OutboundProxy {
        mode: proxy.mode,
        url: None,
        socks: false,
        username: None,
        password: None,
        bypass,
    };
    if proxy.mode != ProxyMode::Manual {
        return out;
    }
    let Some(endpoint) = proxy.endpoint.as_ref() else {
        out.mode = ProxyMode::System;
        return out;
    };
    let scheme = match proxy.protocol {
        zephium_core::network::ProxyProtocol::Socks5 if proxy.remote_dns_over_socks5 => "socks5h",
        other => other.scheme(),
    };
    out.socks = scheme.starts_with("socks");
    out.url = Some(format!(
        "{scheme}://{}:{}",
        endpoint.host_for_url(),
        endpoint.port()
    ));
    if let Some(auth) = proxy.auth.as_ref().filter(|a| !a.username.is_empty()) {
        out.username = Some(auth.username.clone());
        out.password = auth.password_enc_b64.as_ref().and_then(|b64| {
            let ciphertext = base64::engine::general_purpose::STANDARD.decode(b64).ok()?;
            let plain = decryptor.as_ref()?(&ciphertext)?;
            String::from_utf8(plain.to_vec()).ok().map(Zeroizing::new)
        });
    }
    out
}

fn challenge_matches_proxy(challenge_uri: &str, proxy_host: &str, proxy_port: u16) -> bool {
    let trimmed = challenge_uri.trim();
    let parsed = Url::parse(trimmed).or_else(|_| Url::parse(&format!("http://{trimmed}")));
    let Ok(url) = parsed else {
        return false;
    };
    let Some(host) = url.host_str() else {
        return false;
    };
    let normalized_host = host
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .unwrap_or(host);
    if !normalized_host.eq_ignore_ascii_case(proxy_host) {
        return false;
    }
    match url.port_or_known_default() {
        Some(port) => port == proxy_port,
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zephium_core::network::{
        DnsConfig, DohFallback, DohMode, NetworkProxyConfig, PersistedProxyAuth, ProxyEndpoint,
        ProxyProtocol, ValidatedBypassList,
    };
    use zephium_core::proxy::from_settings;

    static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn reset_state() {
        let mut guard = state()
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        *guard = NetworkState::default();
    }

    #[test]
    fn a_new_environment_carries_the_proxy_chosen_when_it_is_made() {
        let _serial = SERIAL
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        reset_state();
        set(None);
        assert_eq!(
            browser_arguments(),
            "--disable-features=msWebOOUI,msPdfOOUI"
        );
        set(from_settings("socks5", "127.0.0.1:9050"));
        assert_eq!(
            browser_arguments(),
            "--disable-features=msWebOOUI,msPdfOOUI --proxy-server=socks5://127.0.0.1:9050"
        );
        reset_state();
        assert_eq!(current(), None);
    }

    #[test]
    fn page_environments_keep_their_network_service_in_its_own_process() {
        let _serial = SERIAL
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        reset_state();
        for proxy in [None, from_settings("socks5", "127.0.0.1:9050")] {
            set(proxy);
            let arguments = browser_arguments().to_ascii_lowercase();
            assert!(!arguments.contains("networkserviceinprocess"));
            assert!(!arguments.contains("--enable-features"));
            assert!(!arguments.contains("single-process"));
        }
        reset_state();
    }

    #[test]
    fn per_space_override_and_pending_restart_tracking() {
        let _serial = SERIAL
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        reset_state();
        let space1 = ProfileId::generate();
        let space2 = ProfileId::generate();
        let global = NetworkConfig::default();
        let space2_cfg = NetworkConfig {
            dns: DnsConfig {
                mode: DohMode::Preset,
                fallback: DohFallback::Secure,
                preset_id: Some("cloudflare".into()),
                nextdns_profile_id: None,
                custom_url: None,
            },
            proxy: NetworkProxyConfig {
                mode: ProxyMode::Manual,
                protocol: ProxyProtocol::Http,
                endpoint: Some(ProxyEndpoint::new("127.0.0.1", 8080).unwrap()),
                bypass_list: ValidatedBypassList::default(),
                auth: None,
                remote_dns_over_socks5: false,
                pac_url: None,
            },
        };
        let mut overrides = HashMap::new();
        overrides.insert(space2, space2_cfg.clone());
        set_configs(global.clone(), overrides);

        assert_eq!(
            browser_arguments_for(space1),
            "--disable-features=msWebOOUI,msPdfOOUI"
        );
        assert!(browser_arguments_for(space2).contains("--proxy-server=http://127.0.0.1:8080"));

        record_applied_for(space1, global.clone());
        record_applied_for(space2, space2_cfg.clone());
        assert!(!pending_restart(None));
        assert!(!pending_restart(Some(space2)));

        // Changing space2's DNS mode marks space2 (and global check) pending restart.
        let mut changed_space2 = space2_cfg;
        changed_space2.dns.fallback = DohFallback::Automatic;
        let mut overrides2 = HashMap::new();
        overrides2.insert(space2, changed_space2);
        set_configs(global, overrides2);
        assert!(!pending_restart(Some(space1)));
        assert!(pending_restart(Some(space2)));
        assert!(pending_restart(None));
        reset_state();
    }

    #[test]
    fn local_state_doh_merge_preserves_existing_keys() {
        let dir = tempfile::tempdir().unwrap();
        let eb_dir = dir.path().join("EBWebView");
        std::fs::create_dir_all(&eb_dir).unwrap();
        std::fs::write(
            eb_dir.join("Local State"),
            r#"{"os_crypt":{"encrypted_key":"keep-me"},"browser":{"enabled_labs_experiments":[]}}"#,
        )
        .unwrap();

        let cfg = NetworkConfig {
            dns: DnsConfig {
                mode: DohMode::Preset,
                fallback: DohFallback::Secure,
                preset_id: Some("quad9".into()),
                nextdns_profile_id: None,
                custom_url: None,
            },
            proxy: NetworkProxyConfig::default(),
        };
        sync_local_state_doh(dir.path(), &cfg).unwrap();
        let text = std::fs::read_to_string(eb_dir.join("Local State")).unwrap();
        let json: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(json["os_crypt"]["encrypted_key"], "keep-me");
        assert_eq!(json["dns_over_https"]["mode"], "secure");
        assert_eq!(
            json["dns_over_https"]["templates"],
            "https://dns.quad9.net/dns-query"
        );
    }

    #[test]
    fn proxy_credentials_only_match_exact_configured_proxy_host_and_port() {
        let _serial = SERIAL
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        reset_state();
        let profile = ProfileId::generate();
        let b64 = base64::engine::general_purpose::STANDARD.encode(b"sealed-bytes");
        set_secret_decryptor(Arc::new(|bytes| {
            (bytes == b"sealed-bytes").then(|| Zeroizing::new(b"s3cr3t".to_vec()))
        }));
        let cfg = NetworkConfig {
            dns: DnsConfig::default(),
            proxy: NetworkProxyConfig {
                mode: ProxyMode::Manual,
                protocol: ProxyProtocol::Http,
                endpoint: Some(ProxyEndpoint::new("proxy.corp.local", 8080).unwrap()),
                bypass_list: ValidatedBypassList::default(),
                auth: Some(PersistedProxyAuth::new("alice", Some(b64)).unwrap()),
                remote_dns_over_socks5: false,
                pac_url: None,
            },
        };
        set_configs(cfg, HashMap::new());

        // Exact proxy host+port matches.
        let creds = proxy_credentials_for(profile, "http://proxy.corp.local:8080").unwrap();
        assert_eq!(creds.0, "alice");
        assert_eq!(creds.1.as_str(), "s3cr3t");

        // Arbitrary origin websites or wrong ports MUST NOT receive proxy credentials!
        assert!(proxy_credentials_for(profile, "https://evil.example/login").is_none());
        assert!(proxy_credentials_for(profile, "http://proxy.corp.local:9999").is_none());
        reset_state();
    }
}
