//! Network settings IPC (Custom DoH DNS + Custom Proxy, Global default and
//! per-Space overrides), Windows DPAPI proxy-auth sealing, and bounded 5 s
//! DNS / Proxy diagnostic probes.

use std::sync::Arc;
use std::time::{Duration, Instant};

use base64::Engine as _;
use serde::{Deserialize, Serialize};
use tauri::{Manager as _, WebviewWindow};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
#[cfg(windows)]
use zephium_credentials::dpapi::Zeroizing;

use zephium_app::Handle;
use zephium_core::ids::{ProfileId, SpaceId};
use zephium_core::network::{
    DnsConfig, DohFallback, DohMode, NetworkConfig, NetworkConfigError, NetworkProxyConfig,
    NextDnsProfileId, PersistedProxyAuth, ProxyEndpoint, ProxyMode, ProxyProtocol,
    ValidatedBypassList, ValidatedDohUrl, ValidatedPacUrl, DEFAULT_PROXY_BYPASS_LIST, DOH_PRESETS,
};
use zephium_store::SqliteStore;

use crate::{authorize, shutdown_started, CallerPolicy, APP_STORE};

#[cfg(windows)]
const DPAPI_PROXY_AUTH_PURPOSE: &[u8] = b"proxy-auth";

const PROBE_TIMEOUT: Duration = Duration::from_secs(5);
const RESOLVE_SPACE_TIMEOUT: Duration = Duration::from_millis(500);
const MAX_PAC_BODY_BYTES: usize = 256 * 1024;
const MAX_PROXY_PASSWORD_BYTES: usize = 1024;

#[cfg(not(windows))]
struct Zeroizing<T>(T);
#[cfg(not(windows))]
impl<T> Zeroizing<T> {
    fn new(value: T) -> Self {
        Self(value)
    }
}
#[cfg(not(windows))]
impl<T> std::ops::Deref for Zeroizing<T> {
    type Target = T;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}
#[cfg(not(windows))]
impl<T> std::ops::DerefMut for Zeroizing<T> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}

/// Initializes engine-side network settings and proxy secret unsealing at startup.
pub(crate) fn init(store: &SqliteStore) {
    #[cfg(windows)]
    zephium_engine::set_proxy_secret_decryptor(Arc::new(|ciphertext| {
        let sealed =
            zephium_credentials::dpapi::EncryptedSecret::from_bytes(ciphertext.to_vec()).ok()?;
        zephium_credentials::dpapi::unprotect_current_user(&sealed, DPAPI_PROXY_AUTH_PURPOSE).ok()
    }));

    if let Some((global, overrides)) = store.load_network_configs() {
        zephium_engine::set_network_configs(global, overrides);
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, specta::Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(crate) enum NetworkScopeInput {
    Global,
    Space { space_id: String },
}

#[derive(Clone, Debug, Serialize, Deserialize, specta::Type)]
pub(crate) struct DohPresetView {
    pub id: String,
    pub name: String,
    pub endpoint: String,
    pub summary: String,
    pub tags: Vec<String>,
    pub requires_profile_id: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, specta::Type)]
pub(crate) struct NetworkDnsView {
    /// `"system"` | `"preset"` | `"custom"`
    pub mode: String,
    /// `"automatic"` | `"secure"`
    pub fallback: String,
    pub preset_id: Option<String>,
    pub nextdns_profile_id: String,
    pub custom_url: String,
    pub resolved_url: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, specta::Type)]
pub(crate) struct NetworkProxyView {
    /// `"system"` | `"direct"` | `"manual"` | `"pac_url"`
    pub mode: String,
    /// `"http"` | `"https"` | `"socks4"` | `"socks5"`
    pub protocol: String,
    pub host: String,
    pub port: u16,
    pub bypass_list: String,
    pub username: String,
    pub has_password: bool,
    pub remote_dns_over_socks5: bool,
    pub pac_url: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, specta::Type)]
pub(crate) struct NetworkConfigView {
    pub dns: NetworkDnsView,
    pub proxy: NetworkProxyView,
}

#[derive(Clone, Debug, Serialize, Deserialize, specta::Type)]
pub(crate) struct NetworkStateView {
    pub global: NetworkConfigView,
    pub active_space_id: Option<String>,
    pub active_space_name: Option<String>,
    pub active_space_private: bool,
    pub space_override: Option<NetworkConfigView>,
    pub effective: NetworkConfigView,
    pub pending_restart: bool,
    pub space_pending_restart: bool,
    pub dpapi_available: bool,
    pub presets: Vec<DohPresetView>,
}

#[derive(Clone, Debug, Serialize, Deserialize, specta::Type)]
pub(crate) struct NetworkDnsInput {
    pub mode: String,
    pub fallback: String,
    pub preset_id: Option<String>,
    pub nextdns_profile_id: Option<String>,
    pub custom_url: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, specta::Type)]
pub(crate) struct NetworkProxyInput {
    pub mode: String,
    pub protocol: String,
    pub host: String,
    pub port: u16,
    pub bypass_list: String,
    pub username: String,
    /// New plaintext password to seal with DPAPI, `None` when unchanged.
    pub password: Option<String>,
    /// True to keep an already-stored encrypted password when `password` is `None`.
    pub keep_existing_password: bool,
    pub remote_dns_over_socks5: bool,
    pub pac_url: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, specta::Type)]
pub(crate) struct NetworkSaveInput {
    pub scope: NetworkScopeInput,
    /// For Space scope: true removes any Space override (`InheritGlobal`).
    pub inherit_global: bool,
    pub dns: NetworkDnsInput,
    pub proxy: NetworkProxyInput,
}

#[derive(Clone, Debug, Serialize, Deserialize, specta::Type)]
pub(crate) struct NetworkSaveResult {
    pub ok: bool,
    pub error: Option<String>,
    pub state: Option<NetworkStateView>,
}

#[derive(Clone, Debug, Serialize, Deserialize, specta::Type)]
pub(crate) struct NetworkTestResult {
    pub ok: bool,
    pub kind: NetworkTestKind,
    /// Display name of the built-in provider under test, when there is one.
    pub provider_label: Option<String>,
    pub latency_ms: Option<u32>,
    pub error_kind: Option<NetworkTestErrorKind>,
    /// Remote HTTP status for `http_status` / `auth_required` failures.
    pub http_status: Option<u16>,
}

/// What a diagnostics probe exercised.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub(crate) enum NetworkTestKind {
    SystemDns,
    Doh,
    Proxy,
}

/// Coarse, credential-free failure class. Never carries raw error text.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub(crate) enum NetworkTestErrorKind {
    Unauthorized,
    InvalidConfig,
    Timeout,
    TlsError,
    Unreachable,
    HttpStatus,
    InvalidUrl,
    EmptyResponse,
    AuthRequired,
    InvalidResponse,
    Other,
}

impl NetworkTestResult {
    fn success(kind: NetworkTestKind, provider_label: Option<String>, started: Instant) -> Self {
        Self {
            ok: true,
            kind,
            provider_label,
            latency_ms: Some(started.elapsed().as_millis().min(u128::from(u32::MAX)) as u32),
            error_kind: None,
            http_status: None,
        }
    }

    fn failure(kind: NetworkTestKind, error_kind: NetworkTestErrorKind) -> Self {
        Self {
            ok: false,
            kind,
            provider_label: None,
            latency_ms: None,
            error_kind: Some(error_kind),
            http_status: None,
        }
    }

    fn http_failure(kind: NetworkTestKind, error_kind: NetworkTestErrorKind, status: u16) -> Self {
        Self {
            http_status: Some(status),
            ..Self::failure(kind, error_kind)
        }
    }
}

/// Buckets an error's text into a failure class without ever returning the text.
fn classify_error_text(text: &str, is_connect: bool) -> NetworkTestErrorKind {
    let lower = text.to_ascii_lowercase();
    if ["certificate", "tls", "ssl", "handshake"]
        .iter()
        .any(|needle| lower.contains(needle))
    {
        NetworkTestErrorKind::TlsError
    } else if is_connect
        || [
            "dns error",
            "connection refused",
            "unreachable",
            "connection reset",
        ]
        .iter()
        .any(|needle| lower.contains(needle))
    {
        NetworkTestErrorKind::Unreachable
    } else {
        NetworkTestErrorKind::Other
    }
}

fn classify_reqwest(err: &reqwest::Error) -> NetworkTestErrorKind {
    if err.is_timeout() {
        return NetworkTestErrorKind::Timeout;
    }
    if err.is_builder() {
        return NetworkTestErrorKind::InvalidUrl;
    }
    let mut text = String::new();
    let mut source: Option<&(dyn std::error::Error + 'static)> = Some(err);
    while let Some(current) = source {
        text.push_str(&current.to_string());
        text.push(' ');
        source = current.source();
    }
    classify_error_text(&text, err.is_connect())
}

fn preset_views() -> Vec<DohPresetView> {
    DOH_PRESETS
        .iter()
        .map(|p| DohPresetView {
            id: p.id.to_owned(),
            name: p.name.to_owned(),
            endpoint: p.endpoint.to_owned(),
            summary: p.summary.to_owned(),
            tags: p.tags.iter().map(|t| (*t).to_owned()).collect(),
            requires_profile_id: p.requires_profile_id,
        })
        .collect()
}

fn config_to_view(cfg: &NetworkConfig) -> NetworkConfigView {
    let dns_mode = match cfg.dns.mode {
        DohMode::System => "system",
        DohMode::Preset => "preset",
        DohMode::Custom => "custom",
    };
    let dns_fallback = match cfg.dns.fallback {
        DohFallback::Automatic => "automatic",
        DohFallback::Secure => "secure",
    };
    let proxy_mode = match cfg.proxy.mode {
        ProxyMode::System => "system",
        ProxyMode::Direct => "direct",
        ProxyMode::Manual => "manual",
        ProxyMode::PacUrl => "pac_url",
    };
    let proxy_protocol = cfg.proxy.protocol.scheme();
    let (host, port) = cfg
        .proxy
        .endpoint
        .as_ref()
        .map(|e| (e.host_for_url(), e.port()))
        .unwrap_or_else(|| (String::new(), 8080));
    let (username, has_password) = cfg
        .proxy
        .auth
        .as_ref()
        .map(|a| (a.username.clone(), a.password_enc_b64.is_some()))
        .unwrap_or_else(|| (String::new(), false));
    NetworkConfigView {
        dns: NetworkDnsView {
            mode: dns_mode.to_owned(),
            fallback: dns_fallback.to_owned(),
            preset_id: cfg.dns.preset_id.clone(),
            nextdns_profile_id: cfg
                .dns
                .nextdns_profile_id
                .as_ref()
                .map(|id| id.as_str().to_owned())
                .unwrap_or_default(),
            custom_url: cfg
                .dns
                .custom_url
                .as_ref()
                .map(|u| u.as_str().to_owned())
                .unwrap_or_default(),
            resolved_url: cfg
                .dns
                .resolved_url()
                .ok()
                .flatten()
                .map(|u| u.as_str().to_owned()),
        },
        proxy: NetworkProxyView {
            mode: proxy_mode.to_owned(),
            protocol: proxy_protocol.to_owned(),
            host,
            port,
            bypass_list: if cfg.proxy.bypass_list.is_empty() && cfg.proxy.mode != ProxyMode::Manual
            {
                DEFAULT_PROXY_BYPASS_LIST.to_owned()
            } else {
                cfg.proxy.bypass_list.as_str().to_owned()
            },
            username,
            has_password,
            remote_dns_over_socks5: cfg.proxy.remote_dns_over_socks5,
            pac_url: cfg
                .proxy
                .pac_url
                .as_ref()
                .map(|u| u.as_str().to_owned())
                .unwrap_or_default(),
        },
    }
}

fn parse_dns_input(input: &NetworkDnsInput) -> Result<DnsConfig, NetworkConfigError> {
    let mode = match input.mode.as_str() {
        "system" => DohMode::System,
        "preset" => DohMode::Preset,
        "custom" => DohMode::Custom,
        _ => return Err(NetworkConfigError::InvalidDohUrl("unknown DNS mode")),
    };
    let fallback = match input.fallback.as_str() {
        "automatic" => DohFallback::Automatic,
        "secure" => DohFallback::Secure,
        _ => DohFallback::Automatic,
    };
    let nextdns_profile_id = match input.nextdns_profile_id.as_deref().map(str::trim) {
        Some(raw) if !raw.is_empty() => Some(NextDnsProfileId::parse(raw)?),
        _ => None,
    };
    let custom_url = match input.custom_url.as_deref().map(str::trim) {
        Some(raw) if !raw.is_empty() => Some(ValidatedDohUrl::parse(raw)?),
        _ => None,
    };
    let cfg = DnsConfig {
        mode,
        fallback,
        preset_id: input.preset_id.clone(),
        nextdns_profile_id,
        custom_url,
    };
    cfg.validate()?;
    Ok(cfg)
}

fn seal_password_b64(plaintext: &str) -> Result<String, String> {
    if plaintext.len() > MAX_PROXY_PASSWORD_BYTES {
        return Err("Proxy password exceeds maximum length.".to_owned());
    }
    #[cfg(windows)]
    {
        let sealed = zephium_credentials::dpapi::protect_current_user(
            plaintext.as_bytes(),
            DPAPI_PROXY_AUTH_PURPOSE,
        )
        .map_err(|err| err.to_string())?;
        Ok(base64::engine::general_purpose::STANDARD.encode(sealed.as_bytes()))
    }
    #[cfg(not(windows))]
    {
        let _ = plaintext;
        Err("Encrypted proxy authentication requires Windows DPAPI on this host.".to_owned())
    }
}

fn unseal_password_b64(b64: &str) -> Result<Zeroizing<String>, String> {
    #[cfg(windows)]
    {
        let raw = base64::engine::general_purpose::STANDARD
            .decode(b64)
            .map_err(|_| "Stored proxy credential could not be decoded.".to_owned())?;
        let sealed = zephium_credentials::dpapi::EncryptedSecret::from_bytes(raw)
            .map_err(|err| err.to_string())?;
        let bytes =
            zephium_credentials::dpapi::unprotect_current_user(&sealed, DPAPI_PROXY_AUTH_PURPOSE)
                .map_err(|err| err.to_string())?;
        let text = String::from_utf8(bytes.to_vec())
            .map_err(|_| "Stored proxy credential is not valid UTF-8.".to_owned())?;
        Ok(Zeroizing::new(text))
    }
    #[cfg(not(windows))]
    {
        let _ = b64;
        Err("Encrypted proxy authentication requires Windows DPAPI on this host.".to_owned())
    }
}

fn parse_proxy_input(
    input: &NetworkProxyInput,
    existing_auth: Option<&PersistedProxyAuth>,
) -> Result<NetworkProxyConfig, String> {
    let mode = match input.mode.as_str() {
        "system" => ProxyMode::System,
        "direct" => ProxyMode::Direct,
        "manual" => ProxyMode::Manual,
        "pac_url" => ProxyMode::PacUrl,
        _ => return Err("Unknown proxy mode.".to_owned()),
    };
    let protocol = match input.protocol.as_str() {
        "http" => ProxyProtocol::Http,
        "https" => ProxyProtocol::Https,
        "socks4" => ProxyProtocol::Socks4,
        "socks5" => ProxyProtocol::Socks5,
        _ => return Err("Unknown proxy protocol.".to_owned()),
    };
    let endpoint = if mode == ProxyMode::Manual {
        Some(ProxyEndpoint::new(&input.host, input.port).map_err(|e| e.to_string())?)
    } else if !input.host.trim().is_empty() && input.port != 0 {
        ProxyEndpoint::new(&input.host, input.port).ok()
    } else {
        None
    };
    let bypass_list = ValidatedBypassList::parse(&input.bypass_list).map_err(|e| e.to_string())?;
    let pac_url = if mode == ProxyMode::PacUrl {
        Some(ValidatedPacUrl::parse(&input.pac_url).map_err(|e| e.to_string())?)
    } else if !input.pac_url.trim().is_empty() {
        ValidatedPacUrl::parse(&input.pac_url).ok()
    } else {
        None
    };

    let username = input.username.trim();
    let password_enc_b64 = match input.password.as_deref() {
        Some(plain) if !plain.is_empty() => Some(seal_password_b64(plain)?),
        Some(_) => None,
        None if input.keep_existing_password => {
            existing_auth.and_then(|a| a.password_enc_b64.clone())
        }
        None => None,
    };
    let auth = if username.is_empty() && password_enc_b64.is_none() {
        None
    } else {
        let parsed =
            PersistedProxyAuth::new(username, password_enc_b64).map_err(|e| e.to_string())?;
        if parsed.is_empty() {
            None
        } else {
            Some(parsed)
        }
    };

    let cfg = NetworkProxyConfig {
        mode,
        protocol,
        endpoint,
        bypass_list,
        auth,
        remote_dns_over_socks5: protocol == ProxyProtocol::Socks5 && input.remote_dns_over_socks5,
        pac_url,
    };
    cfg.validate().map_err(|e| e.to_string())?;
    Ok(cfg)
}

fn resolve_space(shell: &Handle, requested: Option<&str>) -> Option<zephium_app::SpaceStorageInfo> {
    let parsed = match requested {
        Some(raw) if !raw.is_empty() => Some(SpaceId::parse(raw)?),
        _ => None,
    };
    shell
        .resolve_space_storage(parsed)
        .recv_timeout(RESOLVE_SPACE_TIMEOUT)
        .ok()
        .flatten()
}

fn build_state_view(
    store: &SqliteStore,
    space_info: Option<zephium_app::SpaceStorageInfo>,
) -> NetworkStateView {
    let (global, overrides) = store.load_network_configs().unwrap_or_default();
    let space_override_cfg = space_info
        .as_ref()
        .filter(|info| !info.is_private)
        .and_then(|info| overrides.get(&info.storage_profile))
        .cloned();
    let effective = space_override_cfg.as_ref().unwrap_or(&global);
    let space_pending = space_info
        .as_ref()
        .filter(|info| !info.is_private)
        .is_some_and(|info| zephium_engine::network_pending_restart(Some(info.storage_profile)));
    NetworkStateView {
        global: config_to_view(&global),
        active_space_id: space_info.as_ref().map(|i| i.space_id.to_string()),
        active_space_name: space_info.as_ref().map(|i| i.space_name.clone()),
        active_space_private: space_info.as_ref().is_some_and(|i| i.is_private),
        space_override: space_override_cfg.as_ref().map(config_to_view),
        effective: config_to_view(effective),
        pending_restart: zephium_engine::network_pending_restart(None),
        space_pending_restart: space_pending,
        dpapi_available: cfg!(windows),
        presets: preset_views(),
    }
}

fn sync_legacy_proxy_preferences(shell: &Handle, store: &SqliteStore, global: &NetworkConfig) {
    use zephium_core::ports::store::Store as _;
    let (mode, address) = match global.proxy.to_legacy_proxy_server() {
        Some(server) => {
            let mode = match server.kind {
                zephium_core::proxy::ProxyKind::Http => "http",
                zephium_core::proxy::ProxyKind::Socks5 => "socks5",
            };
            let host = if server.host.contains(':') {
                format!("[{}]", server.host)
            } else {
                server.host
            };
            (mode.to_owned(), format!("{host}:{}", server.port))
        }
        None => ("system".to_owned(), String::new()),
    };
    let _ = store.set_app_setting("network.proxy".to_owned(), mode.clone());
    let _ = store.set_app_setting("network.proxy-address".to_owned(), address.clone());
    shell.dispatch(zephium_app::Command::SetAppSetting {
        key: "network.proxy".to_owned(),
        value: mode,
    });
    shell.dispatch(zephium_app::Command::SetAppSetting {
        key: "network.proxy-address".to_owned(),
        value: address,
    });
}

#[tauri::command]
#[specta::specta]
pub(crate) async fn network_state_get(
    caller: WebviewWindow,
    space_id: Option<String>,
) -> Option<NetworkStateView> {
    if !authorize(&caller, CallerPolicy::Main, "network_state_get") {
        return None;
    }
    let store = APP_STORE.get()?.clone();
    let shell_handle = caller.app_handle().try_state::<Handle>()?.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let info = resolve_space(&shell_handle, space_id.as_deref());
        build_state_view(&store, info)
    })
    .await
    .ok()
}

#[tauri::command]
#[specta::specta]
pub(crate) async fn network_config_save(
    caller: WebviewWindow,
    input: NetworkSaveInput,
) -> NetworkSaveResult {
    if !authorize(&caller, CallerPolicy::Main, "network_config_save")
        || shutdown_started(caller.app_handle())
    {
        return NetworkSaveResult {
            ok: false,
            error: Some("Unauthorized or shutting down.".to_owned()),
            state: None,
        };
    }
    let Some(store) = APP_STORE.get().cloned() else {
        return NetworkSaveResult {
            ok: false,
            error: Some("Settings store is unavailable.".to_owned()),
            state: None,
        };
    };
    let Some(shell_handle) = caller
        .app_handle()
        .try_state::<Handle>()
        .map(|s| s.inner().clone())
    else {
        return NetworkSaveResult {
            ok: false,
            error: Some("Browser shell is unavailable.".to_owned()),
            state: None,
        };
    };
    tauri::async_runtime::spawn_blocking(move || {
        let (target_storage, space_info): (
            Option<ProfileId>,
            Option<zephium_app::SpaceStorageInfo>,
        ) = match &input.scope {
            NetworkScopeInput::Global => (None, resolve_space(&shell_handle, None)),
            NetworkScopeInput::Space { space_id } => {
                let Some(info) = resolve_space(&shell_handle, Some(space_id)) else {
                    return NetworkSaveResult {
                        ok: false,
                        error: Some("Selected Space could not be resolved.".to_owned()),
                        state: None,
                    };
                };
                if info.is_private {
                    return NetworkSaveResult {
                        ok: false,
                        error: Some("Private windows inherit global network settings.".to_owned()),
                        state: None,
                    };
                }
                (Some(info.storage_profile), Some(info))
            }
        };

        if target_storage.is_some() && input.inherit_global {
            if !store.save_network_config(target_storage, None) {
                return NetworkSaveResult {
                    ok: false,
                    error: Some("Failed to clear Space network override.".to_owned()),
                    state: None,
                };
            }
            if let Some((global, overrides)) = store.load_network_configs() {
                zephium_engine::set_network_configs(global, overrides);
            }
            return NetworkSaveResult {
                ok: true,
                error: None,
                state: Some(build_state_view(&store, space_info)),
            };
        }

        let (current_global, current_overrides) = store.load_network_configs().unwrap_or_default();
        let existing_auth = match target_storage {
            None => current_global.proxy.auth.as_ref(),
            Some(profile) => current_overrides
                .get(&profile)
                .and_then(|cfg| cfg.proxy.auth.as_ref()),
        };

        let dns = match parse_dns_input(&input.dns) {
            Ok(dns) => dns,
            Err(err) => {
                return NetworkSaveResult {
                    ok: false,
                    error: Some(err.to_string()),
                    state: None,
                };
            }
        };
        let proxy = match parse_proxy_input(&input.proxy, existing_auth) {
            Ok(proxy) => proxy,
            Err(err) => {
                return NetworkSaveResult {
                    ok: false,
                    error: Some(err),
                    state: None,
                };
            }
        };

        let config = NetworkConfig { dns, proxy };
        if let Err(err) = config.validate() {
            return NetworkSaveResult {
                ok: false,
                error: Some(err.to_string()),
                state: None,
            };
        }

        if !store.save_network_config(target_storage, Some(config.clone())) {
            return NetworkSaveResult {
                ok: false,
                error: Some("Failed to persist network configuration.".to_owned()),
                state: None,
            };
        }

        if let Some((global, overrides)) = store.load_network_configs() {
            if target_storage.is_none() {
                sync_legacy_proxy_preferences(&shell_handle, &store, &global);
            }
            zephium_engine::set_network_configs(global, overrides);
        }

        NetworkSaveResult {
            ok: true,
            error: None,
            state: Some(build_state_view(&store, space_info)),
        }
    })
    .await
    .unwrap_or_else(|_| NetworkSaveResult {
        ok: false,
        error: Some("Network settings task cancelled.".to_owned()),
        state: None,
    })
}

#[tauri::command]
#[specta::specta]
pub(crate) async fn network_config_reset(
    caller: WebviewWindow,
    scope: NetworkScopeInput,
) -> NetworkSaveResult {
    if !authorize(&caller, CallerPolicy::Main, "network_config_reset")
        || shutdown_started(caller.app_handle())
    {
        return NetworkSaveResult {
            ok: false,
            error: Some("Unauthorized or shutting down.".to_owned()),
            state: None,
        };
    }
    let Some(store) = APP_STORE.get().cloned() else {
        return NetworkSaveResult {
            ok: false,
            error: Some("Settings store is unavailable.".to_owned()),
            state: None,
        };
    };
    let Some(shell_handle) = caller
        .app_handle()
        .try_state::<Handle>()
        .map(|s| s.inner().clone())
    else {
        return NetworkSaveResult {
            ok: false,
            error: Some("Browser shell is unavailable.".to_owned()),
            state: None,
        };
    };
    tauri::async_runtime::spawn_blocking(move || {
        let (target_storage, space_info) = match &scope {
            NetworkScopeInput::Global => (None, resolve_space(&shell_handle, None)),
            NetworkScopeInput::Space { space_id } => {
                let Some(info) = resolve_space(&shell_handle, Some(space_id)) else {
                    return NetworkSaveResult {
                        ok: false,
                        error: Some("Selected Space could not be resolved.".to_owned()),
                        state: None,
                    };
                };
                (Some(info.storage_profile), Some(info))
            }
        };
        if !store.save_network_config(target_storage, None) {
            return NetworkSaveResult {
                ok: false,
                error: Some("Failed to reset network configuration.".to_owned()),
                state: None,
            };
        }
        if let Some((global, overrides)) = store.load_network_configs() {
            if target_storage.is_none() {
                sync_legacy_proxy_preferences(&shell_handle, &store, &global);
            }
            zephium_engine::set_network_configs(global, overrides);
        }
        NetworkSaveResult {
            ok: true,
            error: None,
            state: Some(build_state_view(&store, space_info)),
        }
    })
    .await
    .unwrap_or_else(|_| NetworkSaveResult {
        ok: false,
        error: Some("Reset task cancelled.".to_owned()),
        state: None,
    })
}

/// Minimal RFC 1035 wire-format DNS query for `example.com` type A, class IN.
fn example_com_dns_query() -> [u8; 29] {
    [
        0x12, 0x34, // ID
        0x01, 0x00, // Flags: standard query, RD=1
        0x00, 0x01, // QDCOUNT = 1
        0x00, 0x00, // ANCOUNT = 0
        0x00, 0x00, // NSCOUNT = 0
        0x00, 0x00, // ARCOUNT = 0
        0x07, b'e', b'x', b'a', b'm', b'p', b'l', b'e', // label "example"
        0x03, b'c', b'o', b'm', // label "com"
        0x00, // root label
        0x00, 0x01, // QTYPE = A
        0x00, 0x01, // QCLASS = IN
    ]
}

fn validate_dns_wire_response(bytes: &[u8]) -> Result<(), NetworkTestErrorKind> {
    if bytes.is_empty() {
        return Err(NetworkTestErrorKind::EmptyResponse);
    }
    if bytes.len() < 12 {
        return Err(NetworkTestErrorKind::InvalidResponse);
    }
    let qr = (bytes[2] & 0x80) != 0;
    if !qr {
        return Err(NetworkTestErrorKind::InvalidResponse);
    }
    let rcode = bytes[3] & 0x0f;
    if rcode != 0 {
        return Err(NetworkTestErrorKind::InvalidResponse);
    }
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub(crate) async fn network_test_dns(
    caller: WebviewWindow,
    dns: NetworkDnsInput,
) -> NetworkTestResult {
    let kind = if dns.mode == "system" {
        NetworkTestKind::SystemDns
    } else {
        NetworkTestKind::Doh
    };
    if !authorize(&caller, CallerPolicy::Main, "network_test_dns") {
        return NetworkTestResult::failure(kind, NetworkTestErrorKind::Unauthorized);
    }
    let parsed = match parse_dns_input(&dns) {
        Ok(cfg) => cfg,
        Err(_) => return NetworkTestResult::failure(kind, NetworkTestErrorKind::InvalidConfig),
    };
    let resolved = match parsed.resolved_url() {
        Ok(url) => url,
        Err(_) => return NetworkTestResult::failure(kind, NetworkTestErrorKind::InvalidUrl),
    };
    let provider_label = if dns.mode == "preset" {
        dns.preset_id
            .as_deref()
            .and_then(zephium_core::network::doh_preset)
            .map(|preset| preset.name.to_owned())
    } else {
        None
    };

    let started = Instant::now();
    let Some(doh_url) = resolved else {
        // System DNS mode check.
        return match tokio::time::timeout(PROBE_TIMEOUT, tokio::net::lookup_host("example.com:443"))
            .await
        {
            Ok(Ok(mut addrs)) => {
                if addrs.next().is_some() {
                    NetworkTestResult::success(NetworkTestKind::SystemDns, None, started)
                } else {
                    NetworkTestResult::failure(
                        NetworkTestKind::SystemDns,
                        NetworkTestErrorKind::EmptyResponse,
                    )
                }
            }
            Ok(Err(_)) => NetworkTestResult::failure(
                NetworkTestKind::SystemDns,
                NetworkTestErrorKind::Unreachable,
            ),
            Err(_) => NetworkTestResult::failure(
                NetworkTestKind::SystemDns,
                NetworkTestErrorKind::Timeout,
            ),
        };
    };

    let client = match reqwest::Client::builder()
        .timeout(PROBE_TIMEOUT)
        .connect_timeout(PROBE_TIMEOUT)
        .redirect(reqwest::redirect::Policy::none())
        .build()
    {
        Ok(c) => c,
        Err(_) => return NetworkTestResult::failure(kind, NetworkTestErrorKind::Other),
    };

    let query = example_com_dns_query();
    let endpoint = doh_url.post_endpoint().to_owned();
    let result = tokio::time::timeout(PROBE_TIMEOUT, async move {
        let resp = client
            .post(&endpoint)
            .header("content-type", "application/dns-message")
            .header("accept", "application/dns-message")
            .body(query.to_vec())
            .send()
            .await;
        let resp = match resp {
            Ok(r) if matches!(r.status().as_u16(), 405 | 415 | 501) => {
                // Fallback to RFC 8484 GET ?dns=<base64url>
                let encoded = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(query);
                let sep = if endpoint.contains('?') { '&' } else { '?' };
                let get_url = format!("{endpoint}{sep}dns={encoded}");
                client
                    .get(&get_url)
                    .header("accept", "application/dns-message")
                    .send()
                    .await
            }
            other => other,
        }
        .map_err(|err| (classify_reqwest(&err), None))?;

        let status = resp.status();
        if !status.is_success() {
            return Err((NetworkTestErrorKind::HttpStatus, Some(status.as_u16())));
        }
        let body = resp
            .bytes()
            .await
            .map_err(|err| (classify_reqwest(&err), None))?;
        validate_dns_wire_response(&body).map_err(|kind| (kind, None))?;
        Ok::<(), (NetworkTestErrorKind, Option<u16>)>(())
    })
    .await;

    match result {
        Ok(Ok(())) => NetworkTestResult::success(NetworkTestKind::Doh, provider_label, started),
        Ok(Err((error_kind, Some(status)))) => {
            NetworkTestResult::http_failure(NetworkTestKind::Doh, error_kind, status)
        }
        Ok(Err((error_kind, None))) => NetworkTestResult::failure(NetworkTestKind::Doh, error_kind),
        Err(_) => NetworkTestResult::failure(NetworkTestKind::Doh, NetworkTestErrorKind::Timeout),
    }
}

async fn probe_socks4(host: &str, port: u16, userid: &str) -> Result<(), NetworkTestErrorKind> {
    let mut stream = tokio::net::TcpStream::connect((host, port))
        .await
        .map_err(|_| NetworkTestErrorKind::Unreachable)?;
    // SOCKS4a CONNECT to example.com:443
    let mut req = Vec::with_capacity(32 + userid.len());
    req.push(0x04); // VN=4
    req.push(0x01); // CD=CONNECT
    req.extend_from_slice(&443u16.to_be_bytes());
    req.extend_from_slice(&[0, 0, 0, 1]); // SOCKS4a sentinel IP
    req.extend_from_slice(userid.as_bytes());
    req.push(0x00);
    req.extend_from_slice(b"example.com");
    req.push(0x00);
    stream
        .write_all(&req)
        .await
        .map_err(|_| NetworkTestErrorKind::Other)?;
    let mut reply = [0u8; 8];
    stream
        .read_exact(&mut reply)
        .await
        .map_err(|_| NetworkTestErrorKind::InvalidResponse)?;
    match reply[1] {
        0x5A => Ok(()),
        // 0x5C / 0x5D: identd missing or userid rejected.
        0x5C | 0x5D => Err(NetworkTestErrorKind::AuthRequired),
        _ => Err(NetworkTestErrorKind::Other),
    }
}

async fn probe_socks5(
    host: &str,
    port: u16,
    auth: Option<(String, Zeroizing<String>)>,
) -> Result<(), NetworkTestErrorKind> {
    let mut stream = tokio::net::TcpStream::connect((host, port))
        .await
        .map_err(|_| NetworkTestErrorKind::Unreachable)?;

    let greeting: &[u8] = if auth.is_some() {
        &[0x05, 0x02, 0x00, 0x02]
    } else {
        &[0x05, 0x01, 0x00]
    };
    stream
        .write_all(greeting)
        .await
        .map_err(|_| NetworkTestErrorKind::Other)?;
    let mut method_reply = [0u8; 2];
    stream
        .read_exact(&mut method_reply)
        .await
        .map_err(|_| NetworkTestErrorKind::InvalidResponse)?;
    if method_reply[0] != 0x05 {
        return Err(NetworkTestErrorKind::InvalidResponse);
    }
    match method_reply[1] {
        0x00 => {}
        0x02 => {
            let Some((user, pass)) = auth else {
                return Err(NetworkTestErrorKind::AuthRequired);
            };
            let ubytes = user.as_bytes();
            let pbytes = pass.as_bytes();
            if ubytes.len() > 255 || pbytes.len() > 255 {
                return Err(NetworkTestErrorKind::InvalidConfig);
            }
            let mut auth_req = Zeroizing::new(Vec::with_capacity(3 + ubytes.len() + pbytes.len()));
            auth_req.push(0x01);
            auth_req.push(ubytes.len() as u8);
            auth_req.extend_from_slice(ubytes);
            auth_req.push(pbytes.len() as u8);
            auth_req.extend_from_slice(pbytes);
            stream
                .write_all(&auth_req)
                .await
                .map_err(|_| NetworkTestErrorKind::Other)?;
            let mut auth_reply = [0u8; 2];
            stream
                .read_exact(&mut auth_reply)
                .await
                .map_err(|_| NetworkTestErrorKind::InvalidResponse)?;
            if auth_reply[1] != 0x00 {
                return Err(NetworkTestErrorKind::AuthRequired);
            }
        }
        0xFF => return Err(NetworkTestErrorKind::AuthRequired),
        _ => return Err(NetworkTestErrorKind::InvalidResponse),
    }

    // CONNECT to domain example.com:443
    let target = b"example.com";
    let mut connect = Vec::with_capacity(7 + target.len());
    connect.extend_from_slice(&[0x05, 0x01, 0x00, 0x03, target.len() as u8]);
    connect.extend_from_slice(target);
    connect.extend_from_slice(&443u16.to_be_bytes());
    stream
        .write_all(&connect)
        .await
        .map_err(|_| NetworkTestErrorKind::Other)?;
    let mut hdr = [0u8; 4];
    stream
        .read_exact(&mut hdr)
        .await
        .map_err(|_| NetworkTestErrorKind::InvalidResponse)?;
    if hdr[0] != 0x05 {
        return Err(NetworkTestErrorKind::InvalidResponse);
    }
    match hdr[1] {
        0x00 => Ok(()),
        0x02..=0x05 => Err(NetworkTestErrorKind::Unreachable),
        _ => Err(NetworkTestErrorKind::Other),
    }
}

/// Maps one finished proxy probe future to a structured result.
fn proxy_probe_result<E>(
    outcome: Result<Result<(), NetworkTestErrorKind>, E>,
    started: Instant,
) -> NetworkTestResult {
    match outcome {
        Ok(Ok(())) => NetworkTestResult::success(NetworkTestKind::Proxy, None, started),
        Ok(Err(error_kind)) => NetworkTestResult::failure(NetworkTestKind::Proxy, error_kind),
        Err(_) => NetworkTestResult::failure(NetworkTestKind::Proxy, NetworkTestErrorKind::Timeout),
    }
}

/// Maps an HTTP probe reply to a structured result.
fn proxy_http_result(
    outcome: Result<Result<reqwest::Response, reqwest::Error>, tokio::time::error::Elapsed>,
    started: Instant,
    accept_any_status: bool,
) -> NetworkTestResult {
    match outcome {
        Ok(Ok(resp)) if resp.status().as_u16() == 407 => NetworkTestResult::http_failure(
            NetworkTestKind::Proxy,
            NetworkTestErrorKind::AuthRequired,
            407,
        ),
        Ok(Ok(resp))
            if accept_any_status
                || resp.status().is_success()
                || resp.status().is_redirection() =>
        {
            NetworkTestResult::success(NetworkTestKind::Proxy, None, started)
        }
        Ok(Ok(resp)) => NetworkTestResult::http_failure(
            NetworkTestKind::Proxy,
            NetworkTestErrorKind::HttpStatus,
            resp.status().as_u16(),
        ),
        Ok(Err(err)) => NetworkTestResult::failure(NetworkTestKind::Proxy, classify_reqwest(&err)),
        Err(_) => NetworkTestResult::failure(NetworkTestKind::Proxy, NetworkTestErrorKind::Timeout),
    }
}

#[tauri::command]
#[specta::specta]
pub(crate) async fn network_test_proxy(
    caller: WebviewWindow,
    proxy: NetworkProxyInput,
    scope: NetworkScopeInput,
) -> NetworkTestResult {
    let fail = |kind| NetworkTestResult::failure(NetworkTestKind::Proxy, kind);
    if !authorize(&caller, CallerPolicy::Main, "network_test_proxy") {
        return fail(NetworkTestErrorKind::Unauthorized);
    }

    // Resolve existing encrypted auth if keep_existing_password is requested.
    let existing_auth = if proxy.password.is_none() && proxy.keep_existing_password {
        if let (Some(store), Some(shell_handle)) = (
            APP_STORE.get().cloned(),
            caller
                .app_handle()
                .try_state::<Handle>()
                .map(|s| s.inner().clone()),
        ) {
            let scope_clone = scope.clone();
            tauri::async_runtime::spawn_blocking(move || {
                let (global, overrides) = store.load_network_configs().unwrap_or_default();
                match scope_clone {
                    NetworkScopeInput::Global => global.proxy.auth,
                    NetworkScopeInput::Space { space_id } => {
                        resolve_space(&shell_handle, Some(&space_id))
                            .and_then(|info| overrides.get(&info.storage_profile).cloned())
                            .and_then(|cfg| cfg.proxy.auth)
                    }
                }
            })
            .await
            .ok()
            .flatten()
        } else {
            None
        }
    } else {
        None
    };

    let mode = match proxy.mode.as_str() {
        "system" => ProxyMode::System,
        "direct" => ProxyMode::Direct,
        "manual" => ProxyMode::Manual,
        "pac_url" => ProxyMode::PacUrl,
        _ => return fail(NetworkTestErrorKind::InvalidConfig),
    };

    let started = Instant::now();
    match mode {
        ProxyMode::System | ProxyMode::Direct => {
            let mut builder = reqwest::Client::builder()
                .timeout(PROBE_TIMEOUT)
                .connect_timeout(PROBE_TIMEOUT);
            if mode == ProxyMode::Direct {
                builder = builder.no_proxy();
            }
            let Ok(client) = builder.build() else {
                return fail(NetworkTestErrorKind::Other);
            };
            let outcome =
                tokio::time::timeout(PROBE_TIMEOUT, client.head("https://example.com").send())
                    .await;
            proxy_http_result(outcome, started, false)
        }
        ProxyMode::PacUrl => {
            let Ok(pac) = ValidatedPacUrl::parse(&proxy.pac_url) else {
                return fail(NetworkTestErrorKind::InvalidUrl);
            };
            let Ok(client) = reqwest::Client::builder()
                .timeout(PROBE_TIMEOUT)
                .connect_timeout(PROBE_TIMEOUT)
                .build()
            else {
                return fail(NetworkTestErrorKind::Other);
            };
            let outcome = tokio::time::timeout(PROBE_TIMEOUT, async move {
                let resp = client
                    .get(pac.as_str())
                    .send()
                    .await
                    .map_err(|e| classify_reqwest(&e))?;
                if !resp.status().is_success() {
                    return Err(NetworkTestErrorKind::HttpStatus);
                }
                let body = resp.bytes().await.map_err(|e| classify_reqwest(&e))?;
                if body.len() > MAX_PAC_BODY_BYTES {
                    return Err(NetworkTestErrorKind::InvalidResponse);
                }
                if !String::from_utf8_lossy(&body).contains("FindProxyForURL") {
                    return Err(NetworkTestErrorKind::InvalidResponse);
                }
                Ok(())
            })
            .await;
            proxy_probe_result(outcome, started)
        }
        ProxyMode::Manual => {
            let protocol = match proxy.protocol.as_str() {
                "http" => ProxyProtocol::Http,
                "https" => ProxyProtocol::Https,
                "socks4" => ProxyProtocol::Socks4,
                "socks5" => ProxyProtocol::Socks5,
                _ => return fail(NetworkTestErrorKind::InvalidConfig),
            };
            let Ok(endpoint) = ProxyEndpoint::new(&proxy.host, proxy.port) else {
                return fail(NetworkTestErrorKind::InvalidConfig);
            };
            let username = proxy.username.trim().to_owned();
            let plain_password: Option<Zeroizing<String>> = match proxy.password.as_deref() {
                Some(plain) if !plain.is_empty() => Some(Zeroizing::new(plain.to_owned())),
                Some(_) => None,
                None if proxy.keep_existing_password => existing_auth
                    .as_ref()
                    .and_then(|a| a.password_enc_b64.as_deref())
                    .and_then(|b64| unseal_password_b64(b64).ok()),
                None => None,
            };

            match protocol {
                ProxyProtocol::Http | ProxyProtocol::Https => {
                    let proxy_url = format!("{}://{}", protocol.scheme(), endpoint.authority());
                    let Ok(mut req_proxy) = reqwest::Proxy::all(&proxy_url) else {
                        return fail(NetworkTestErrorKind::InvalidUrl);
                    };
                    if !username.is_empty() {
                        let pass = plain_password
                            .as_ref()
                            .map(|p| p.as_str())
                            .unwrap_or_default();
                        req_proxy = req_proxy.basic_auth(&username, pass);
                    }
                    let Ok(client) = reqwest::Client::builder()
                        .timeout(PROBE_TIMEOUT)
                        .connect_timeout(PROBE_TIMEOUT)
                        .proxy(req_proxy)
                        .build()
                    else {
                        return fail(NetworkTestErrorKind::Other);
                    };
                    let outcome = tokio::time::timeout(
                        PROBE_TIMEOUT,
                        client.head("https://example.com").send(),
                    )
                    .await;
                    proxy_http_result(outcome, started, true)
                }
                ProxyProtocol::Socks4 => {
                    let host = endpoint.host().to_owned();
                    let port = endpoint.port();
                    let outcome =
                        tokio::time::timeout(PROBE_TIMEOUT, probe_socks4(&host, port, &username))
                            .await;
                    proxy_probe_result(outcome, started)
                }
                ProxyProtocol::Socks5 => {
                    let host = endpoint.host().to_owned();
                    let port = endpoint.port();
                    let auth = if !username.is_empty() {
                        Some((
                            username,
                            plain_password.unwrap_or_else(|| Zeroizing::new(String::new())),
                        ))
                    } else {
                        None
                    };
                    let outcome =
                        tokio::time::timeout(PROBE_TIMEOUT, probe_socks5(&host, port, auth)).await;
                    proxy_probe_result(outcome, started)
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wire_dns_query_and_response_validation() {
        let query = example_com_dns_query();
        assert_eq!(query.len(), 29);
        assert!(validate_dns_wire_response(&query).is_err());

        let mut ok_resp = query;
        ok_resp[2] = 0x81; // QR=1
        ok_resp[3] = 0x80; // RCODE=0 (NOERROR)
        assert!(validate_dns_wire_response(&ok_resp).is_ok());

        ok_resp[3] = 0x82; // SERVFAIL
        assert!(validate_dns_wire_response(&ok_resp).is_err());
    }

    #[cfg(windows)]
    #[test]
    fn wire_response_failures_map_to_credential_free_kinds() {
        assert_eq!(
            validate_dns_wire_response(&[]),
            Err(NetworkTestErrorKind::EmptyResponse)
        );
        assert_eq!(
            validate_dns_wire_response(&[0u8; 4]),
            Err(NetworkTestErrorKind::InvalidResponse)
        );
    }

    #[test]
    fn error_text_classification_never_echoes_the_text() {
        let secret = "proxy http://user:hunter2@10.0.0.1:8080 certificate verify failed";
        assert_eq!(
            classify_error_text(secret, true),
            NetworkTestErrorKind::TlsError
        );
        assert_eq!(
            classify_error_text("error sending request: connection refused", false),
            NetworkTestErrorKind::Unreachable
        );
        assert_eq!(
            classify_error_text("dns error: no record", true),
            NetworkTestErrorKind::Unreachable
        );
        assert_eq!(
            classify_error_text("something odd", false),
            NetworkTestErrorKind::Other
        );
        let json = serde_json::to_string(&NetworkTestResult::http_failure(
            NetworkTestKind::Proxy,
            NetworkTestErrorKind::AuthRequired,
            407,
        ))
        .unwrap();
        assert_eq!(
            json,
            r#"{"ok":false,"kind":"proxy","provider_label":null,"latency_ms":null,"error_kind":"auth_required","http_status":407}"#
        );
    }

    #[test]
    fn success_and_failure_constructors_set_one_side_only() {
        let ok = NetworkTestResult::success(
            NetworkTestKind::Doh,
            Some("Cloudflare".to_owned()),
            Instant::now(),
        );
        assert!(ok.ok && ok.error_kind.is_none() && ok.latency_ms.is_some());
        assert_eq!(ok.provider_label.as_deref(), Some("Cloudflare"));
        let bad =
            NetworkTestResult::failure(NetworkTestKind::SystemDns, NetworkTestErrorKind::Timeout);
        assert!(!bad.ok && bad.latency_ms.is_none() && bad.http_status.is_none());
    }

    #[tokio::test]
    async fn socks5_probe_reports_auth_and_unreachable_kinds() {
        use tokio::net::TcpListener;
        // Nothing listens on a freshly released port.
        let port = {
            let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
            l.local_addr().unwrap().port()
        };
        assert_eq!(
            probe_socks5("127.0.0.1", port, None).await,
            Err(NetworkTestErrorKind::Unreachable)
        );
        // A server that demands user/pass while none is configured.
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            if let Ok((mut sock, _)) = listener.accept().await {
                let mut greet = [0u8; 3];
                let _ = sock.read_exact(&mut greet).await;
                let _ = sock.write_all(&[0x05, 0x02]).await;
            }
        });
        assert_eq!(
            probe_socks5("127.0.0.1", port, None).await,
            Err(NetworkTestErrorKind::AuthRequired)
        );
    }

    #[test]
    fn dpapi_proxy_password_sealing_leaves_zero_plaintext_in_json() {
        let input = NetworkProxyInput {
            mode: "manual".into(),
            protocol: "socks5".into(),
            host: "127.0.0.1".into(),
            port: 1080,
            bypass_list: DEFAULT_PROXY_BYPASS_LIST.into(),
            username: "proxy-alice".into(),
            password: Some("SuperSecretProxyPass!99".into()),
            keep_existing_password: false,
            remote_dns_over_socks5: true,
            pac_url: String::new(),
        };
        let cfg = parse_proxy_input(&input, None).expect("parse proxy input");
        let serialized = serde_json::to_string(&cfg).expect("serialize");
        assert!(
            !serialized.contains("SuperSecretProxyPass!99"),
            "plaintext password must never appear in serialized config"
        );
        let b64 = cfg
            .auth
            .as_ref()
            .and_then(|a| a.password_enc_b64.as_deref())
            .expect("encrypted blob stored");
        let opened = unseal_password_b64(b64).expect("unseal");
        assert_eq!(opened.as_str(), "SuperSecretProxyPass!99");
    }
}
