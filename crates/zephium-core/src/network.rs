//! Strongly typed network settings: DNS-over-HTTPS (DoH) and Custom Proxy
//! configuration, built-in DoH presets, strict input validation, and Chromium /
//! WebView2 argument and Local State projection.
//!
//! Plaintext proxy credentials are never stored in this module; only opaque
//! encrypted blobs (sealed by `zephium-credentials::dpapi`) cross persistence
//! boundaries, and credentials are never embedded in command-line arguments.

use std::fmt;
use std::net::{Ipv4Addr, Ipv6Addr};
use std::num::NonZeroU16;

use serde::{Deserialize, Serialize};
use url::Url;

use crate::proxy::{ProxyKind, ProxyServer};

/// Maximum byte length of a validated DoH endpoint URL or template.
pub const MAX_DOH_URL_BYTES: usize = 512;
/// Maximum byte length of a validated PAC URL.
pub const MAX_PAC_URL_BYTES: usize = 1024;
/// Maximum byte length of a sanitized proxy bypass list.
pub const MAX_BYPASS_LIST_BYTES: usize = 2048;
/// Maximum number of individual entries in a proxy bypass list.
pub const MAX_BYPASS_ENTRIES: usize = 64;
/// Maximum byte length of a proxy authentication username.
pub const MAX_PROXY_USERNAME_BYTES: usize = 256;
/// Maximum byte length of an opaque base64-encoded encrypted secret.
pub const MAX_ENCRYPTED_SECRET_B64_BYTES: usize = 16 * 1024;
/// Default Chromium/WebView2 proxy bypass list.
pub const DEFAULT_PROXY_BYPASS_LIST: &str = "localhost;127.0.0.1;<-loopback>";
/// Maximum serialized byte size for one persisted network config record.
pub const MAX_NETWORK_CONFIG_JSON_BYTES: usize = 16 * 1024;

/// Validation failures for network configuration inputs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NetworkConfigError {
    InvalidDohUrl(&'static str),
    InvalidNextDnsProfileId,
    UnknownDohPreset,
    InvalidProxyHost(&'static str),
    InvalidProxyPort,
    InvalidBypassList(&'static str),
    InvalidPacUrl(&'static str),
    InvalidProxyUsername(&'static str),
    InvalidEncryptedSecret,
}

impl fmt::Display for NetworkConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidDohUrl(reason) => write!(f, "Invalid DoH URL: {reason}"),
            Self::InvalidNextDnsProfileId => {
                f.write_str("NextDNS Profile ID must be 1–32 ASCII letters or digits")
            }
            Self::UnknownDohPreset => f.write_str("Unknown DoH preset"),
            Self::InvalidProxyHost(reason) => write!(f, "Invalid proxy host: {reason}"),
            Self::InvalidProxyPort => f.write_str("Proxy port must be between 1 and 65535"),
            Self::InvalidBypassList(reason) => write!(f, "Invalid bypass list: {reason}"),
            Self::InvalidPacUrl(reason) => write!(f, "Invalid PAC URL: {reason}"),
            Self::InvalidProxyUsername(reason) => write!(f, "Invalid proxy username: {reason}"),
            Self::InvalidEncryptedSecret => f.write_str("Invalid encrypted proxy credential blob"),
        }
    }
}

impl std::error::Error for NetworkConfigError {}

/// Built-in DNS-over-HTTPS provider preset descriptor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DohPresetInfo {
    pub id: &'static str,
    pub name: &'static str,
    pub endpoint: &'static str,
    pub summary: &'static str,
    pub tags: &'static [&'static str],
    pub requires_profile_id: bool,
}

/// Curated catalog of popular DNS-over-HTTPS resolvers.
pub const DOH_PRESETS: &[DohPresetInfo] = &[
    DohPresetInfo {
        id: "cloudflare",
        name: "Cloudflare",
        endpoint: "https://cloudflare-dns.com/dns-query",
        summary: "Fast, no-logging",
        tags: &["Fast", "Privacy"],
        requires_profile_id: false,
    },
    DohPresetInfo {
        id: "cloudflare_security",
        name: "Cloudflare Security",
        endpoint: "https://security.cloudflare-dns.com/dns-query",
        summary: "Malware blocking",
        tags: &["Fast", "Security"],
        requires_profile_id: false,
    },
    DohPresetInfo {
        id: "cloudflare_family",
        name: "Cloudflare Family",
        endpoint: "https://family.cloudflare-dns.com/dns-query",
        summary: "Malware + adult filter",
        tags: &["Security", "Family"],
        requires_profile_id: false,
    },
    DohPresetInfo {
        id: "quad9",
        name: "Quad9",
        endpoint: "https://dns.quad9.net/dns-query",
        summary: "Security, DNSSEC",
        tags: &["Security", "Privacy"],
        requires_profile_id: false,
    },
    DohPresetInfo {
        id: "google",
        name: "Google Public DNS",
        endpoint: "https://dns.google/dns-query",
        summary: "High reliability",
        tags: &["Fast"],
        requires_profile_id: false,
    },
    DohPresetInfo {
        id: "adguard_default",
        name: "AdGuard DNS (Default)",
        endpoint: "https://dns.adguard-dns.com/dns-query",
        summary: "Ads & trackers",
        tags: &["Adblock", "Privacy"],
        requires_profile_id: false,
    },
    DohPresetInfo {
        id: "adguard_unfiltered",
        name: "AdGuard DNS (Unfiltered)",
        endpoint: "https://unfiltered.adguard-dns.com/dns-query",
        summary: "No filtering",
        tags: &["Privacy"],
        requires_profile_id: false,
    },
    DohPresetInfo {
        id: "adguard_family",
        name: "AdGuard DNS (Family)",
        endpoint: "https://family.adguard-dns.com/dns-query",
        summary: "Ads + adult filter",
        tags: &["Adblock", "Family"],
        requires_profile_id: false,
    },
    DohPresetInfo {
        id: "nextdns",
        name: "NextDNS",
        endpoint: "https://dns.nextdns.io/",
        summary: "Custom profile rules",
        tags: &["Privacy", "Adblock", "Security"],
        requires_profile_id: true,
    },
    DohPresetInfo {
        id: "mullvad_base",
        name: "Mullvad DNS (Base)",
        endpoint: "https://dns.mullvad.net/dns-query",
        summary: "Privacy-first",
        tags: &["Privacy"],
        requires_profile_id: false,
    },
    DohPresetInfo {
        id: "mullvad_adblock",
        name: "Mullvad DNS (Adblock)",
        endpoint: "https://adblock.dns.mullvad.net/dns-query",
        summary: "Privacy + adblock",
        tags: &["Privacy", "Adblock"],
        requires_profile_id: false,
    },
    DohPresetInfo {
        id: "opendns",
        name: "OpenDNS",
        endpoint: "https://doh.opendns.com/dns-query",
        summary: "Cisco / OpenDNS",
        tags: &["Security"],
        requires_profile_id: false,
    },
    DohPresetInfo {
        id: "controld_unfiltered",
        name: "Control D (Unfiltered)",
        endpoint: "https://freedns.controld.com/p0",
        summary: "No filtering",
        tags: &["Privacy"],
        requires_profile_id: false,
    },
    DohPresetInfo {
        id: "controld_malware",
        name: "Control D (Malware)",
        endpoint: "https://freedns.controld.com/p1",
        summary: "Malware blocking",
        tags: &["Security"],
        requires_profile_id: false,
    },
    DohPresetInfo {
        id: "controld_ads",
        name: "Control D (Ads)",
        endpoint: "https://freedns.controld.com/p2",
        summary: "Ads & malware blocking",
        tags: &["Adblock", "Security"],
        requires_profile_id: false,
    },
    DohPresetInfo {
        id: "cleanbrowsing_security",
        name: "CleanBrowsing (Security)",
        endpoint: "https://doh.cleanbrowsing.org/doh/security-filter/",
        summary: "Malware & phishing filter",
        tags: &["Security"],
        requires_profile_id: false,
    },
];

/// Finds a built-in DoH preset by id.
pub fn doh_preset(id: &str) -> Option<&'static DohPresetInfo> {
    DOH_PRESETS.iter().find(|preset| preset.id == id)
}

fn contains_cli_hazard(text: &str) -> bool {
    text.bytes().any(|b| {
        b.is_ascii_control()
            || b.is_ascii_whitespace()
            || matches!(b, b'"' | b'\'' | b'`' | b'\\' | b'<' | b'>' | b'|')
    }) || text.contains("--")
}

/// Validated NextDNS profile identifier (`[a-zA-Z0-9]{1,32}`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct NextDnsProfileId(String);

impl NextDnsProfileId {
    pub fn parse(raw: &str) -> Result<Self, NetworkConfigError> {
        let trimmed = raw.trim();
        if trimmed.is_empty()
            || trimmed.len() > 32
            || !trimmed.bytes().all(|b| b.is_ascii_alphanumeric())
        {
            return Err(NetworkConfigError::InvalidNextDnsProfileId);
        }
        Ok(Self(trimmed.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn doh_url(&self) -> Result<ValidatedDohUrl, NetworkConfigError> {
        ValidatedDohUrl::parse(&format!("https://dns.nextdns.io/{}", self.0))
    }
}

impl TryFrom<String> for NextDnsProfileId {
    type Error = NetworkConfigError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::parse(&value)
    }
}

impl From<NextDnsProfileId> for String {
    fn from(value: NextDnsProfileId) -> Self {
        value.0
    }
}

/// Strictly validated HTTPS DNS-over-HTTPS endpoint URL (optionally ending in
/// RFC 8484 `{?dns}`). Guaranteed safe against command-line and Local State injection.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct ValidatedDohUrl(String);

impl ValidatedDohUrl {
    pub fn parse(raw: &str) -> Result<Self, NetworkConfigError> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err(NetworkConfigError::InvalidDohUrl("URL is empty"));
        }
        if trimmed.len() > MAX_DOH_URL_BYTES {
            return Err(NetworkConfigError::InvalidDohUrl(
                "URL exceeds length limit",
            ));
        }
        if trimmed.starts_with('-') || trimmed.contains("--") {
            return Err(NetworkConfigError::InvalidDohUrl(
                "URL contains disallowed option prefix",
            ));
        }
        if trimmed.bytes().any(|b| {
            b.is_ascii_control()
                || b.is_ascii_whitespace()
                || matches!(b, b'"' | b'\'' | b'\\' | b'`')
        }) {
            return Err(NetworkConfigError::InvalidDohUrl(
                "URL contains disallowed whitespace, quotes, or control characters",
            ));
        }

        // Allow RFC 8484 optional `{?dns}` template suffix only at the end.
        let (base_part, has_template) = match trimmed.strip_suffix("{?dns}") {
            Some(base) => (base, true),
            None => (trimmed, false),
        };
        if base_part.contains('{') || base_part.contains('}') {
            return Err(NetworkConfigError::InvalidDohUrl(
                "Only RFC 8484 {?dns} suffix template is supported",
            ));
        }
        let parsed = Url::parse(base_part)
            .map_err(|_| NetworkConfigError::InvalidDohUrl("malformed URL"))?;
        if parsed.scheme() != "https" {
            return Err(NetworkConfigError::InvalidDohUrl("must use https://"));
        }
        if !parsed.username().is_empty() || parsed.password().is_some() {
            return Err(NetworkConfigError::InvalidDohUrl(
                "embedded credentials are not allowed",
            ));
        }
        if parsed.fragment().is_some() {
            return Err(NetworkConfigError::InvalidDohUrl(
                "URL fragments are not allowed",
            ));
        }
        let Some(host) = parsed.host_str() else {
            return Err(NetworkConfigError::InvalidDohUrl("missing host"));
        };
        if host.is_empty() || host.contains("--") {
            return Err(NetworkConfigError::InvalidDohUrl("invalid host"));
        }
        let mut canonical = parsed.to_string();
        if has_template {
            canonical.push_str("{?dns}");
        }
        if canonical.len() > MAX_DOH_URL_BYTES {
            return Err(NetworkConfigError::InvalidDohUrl(
                "URL exceeds length limit",
            ));
        }
        Ok(Self(canonical))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Concrete HTTPS request URL with any RFC 8484 `{?dns}` suffix removed
    /// (for direct POST `application/dns-message` queries).
    pub fn post_endpoint(&self) -> &str {
        self.0.strip_suffix("{?dns}").unwrap_or(&self.0)
    }
}

impl TryFrom<String> for ValidatedDohUrl {
    type Error = NetworkConfigError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::parse(&value)
    }
}

impl From<ValidatedDohUrl> for String {
    fn from(value: ValidatedDohUrl) -> Self {
        value.0
    }
}

/// DNS-over-HTTPS selection mode.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DohMode {
    #[default]
    System,
    Preset,
    Custom,
}

/// Fallback behavior when a DoH resolver cannot be reached.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DohFallback {
    /// Chromium `automatic` mode: prefer DoH, allow fallback to system DNS.
    #[default]
    Automatic,
    /// Chromium `secure` mode: strict DoH only, never fall back to plaintext DNS.
    Secure,
}

impl DohFallback {
    /// Value expected by Chromium / WebView2 `Local State` (`dns_over_https.mode`).
    pub fn chromium_mode(self) -> &'static str {
        match self {
            Self::Automatic => "automatic",
            Self::Secure => "secure",
        }
    }
}

/// Complete DNS-over-HTTPS configuration.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DnsConfig {
    pub mode: DohMode,
    #[serde(default)]
    pub fallback: DohFallback,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preset_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nextdns_profile_id: Option<NextDnsProfileId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_url: Option<ValidatedDohUrl>,
}

impl DnsConfig {
    /// Resolves the effective validated DoH template URL, or `None` when using System DNS.
    pub fn resolved_url(&self) -> Result<Option<ValidatedDohUrl>, NetworkConfigError> {
        match self.mode {
            DohMode::System => Ok(None),
            DohMode::Preset => {
                let id = self
                    .preset_id
                    .as_deref()
                    .ok_or(NetworkConfigError::UnknownDohPreset)?;
                let preset = doh_preset(id).ok_or(NetworkConfigError::UnknownDohPreset)?;
                if preset.requires_profile_id {
                    let profile = self
                        .nextdns_profile_id
                        .as_ref()
                        .ok_or(NetworkConfigError::InvalidNextDnsProfileId)?;
                    Ok(Some(profile.doh_url()?))
                } else {
                    Ok(Some(ValidatedDohUrl::parse(preset.endpoint)?))
                }
            }
            DohMode::Custom => {
                let url = self
                    .custom_url
                    .clone()
                    .ok_or(NetworkConfigError::InvalidDohUrl("custom URL is required"))?;
                Ok(Some(url))
            }
        }
    }

    pub fn validate(&self) -> Result<(), NetworkConfigError> {
        let _ = self.resolved_url()?;
        Ok(())
    }

    /// Chromium / WebView2 `Local State` `dns_over_https` settings `(mode, templates)`.
    pub fn local_state_values(&self) -> Result<(&'static str, String), NetworkConfigError> {
        match self.resolved_url()? {
            None => Ok(("off", String::new())),
            Some(url) => Ok((self.fallback.chromium_mode(), url.as_str().to_owned())),
        }
    }
}

/// Proxy operating mode.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProxyMode {
    #[default]
    System,
    Direct,
    Manual,
    PacUrl,
}

/// Proxy transport protocol for Manual mode.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProxyProtocol {
    #[default]
    Http,
    Https,
    Socks4,
    Socks5,
}

impl ProxyProtocol {
    pub fn scheme(self) -> &'static str {
        match self {
            Self::Http => "http",
            Self::Https => "https",
            Self::Socks4 => "socks4",
            Self::Socks5 => "socks5",
        }
    }
}

/// Validated proxy host + port (`1..=65535`). Host is stored normalized
/// lowercase, without IPv6 brackets internally.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "RawProxyEndpoint", into = "RawProxyEndpoint")]
pub struct ProxyEndpoint {
    host: String,
    port: NonZeroU16,
}

#[derive(Serialize, Deserialize)]
struct RawProxyEndpoint {
    host: String,
    port: u16,
}

impl TryFrom<RawProxyEndpoint> for ProxyEndpoint {
    type Error = NetworkConfigError;

    fn try_from(raw: RawProxyEndpoint) -> Result<Self, Self::Error> {
        Self::new(&raw.host, raw.port)
    }
}

impl From<ProxyEndpoint> for RawProxyEndpoint {
    fn from(value: ProxyEndpoint) -> Self {
        Self {
            host: value.host,
            port: value.port.get(),
        }
    }
}

impl ProxyEndpoint {
    pub fn new(raw_host: &str, port: u16) -> Result<Self, NetworkConfigError> {
        let port = NonZeroU16::new(port).ok_or(NetworkConfigError::InvalidProxyPort)?;
        let trimmed = raw_host.trim();
        if trimmed.is_empty() {
            return Err(NetworkConfigError::InvalidProxyHost("host is empty"));
        }
        if contains_cli_hazard(trimmed)
            || trimmed.contains('/')
            || trimmed.contains('?')
            || trimmed.contains('@')
            || trimmed.contains('#')
        {
            return Err(NetworkConfigError::InvalidProxyHost(
                "host contains disallowed characters",
            ));
        }
        let normalized_host =
            if let Some(inner) = trimmed.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
                inner
                    .parse::<Ipv6Addr>()
                    .map_err(|_| NetworkConfigError::InvalidProxyHost("invalid IPv6 literal"))?;
                inner.to_ascii_lowercase()
            } else if trimmed.parse::<Ipv4Addr>().is_ok() {
                trimmed.to_owned()
            } else if trimmed.parse::<Ipv6Addr>().is_ok() || is_valid_dns_host(trimmed) {
                trimmed.to_ascii_lowercase()
            } else {
                return Err(NetworkConfigError::InvalidProxyHost(
                    "must be a domain name, IPv4 address, or bracketed IPv6 literal",
                ));
            };
        Ok(Self {
            host: normalized_host,
            port,
        })
    }

    pub fn host(&self) -> &str {
        &self.host
    }

    pub fn port(&self) -> u16 {
        self.port.get()
    }

    /// Host formatted with brackets when it is an IPv6 literal.
    pub fn host_for_url(&self) -> String {
        if self.host.contains(':') {
            format!("[{}]", self.host)
        } else {
            self.host.clone()
        }
    }

    /// `host:port` (with bracketed IPv6) suitable for URLs and Chromium flags.
    pub fn authority(&self) -> String {
        format!("{}:{}", self.host_for_url(), self.port.get())
    }
}

fn is_valid_dns_host(host: &str) -> bool {
    if host.is_empty() || host.len() > 253 || host.starts_with('-') || host.ends_with('-') {
        return false;
    }
    if host
        .rsplit('.')
        .next()
        .is_some_and(|last| last.bytes().all(|b| b.is_ascii_digit()))
    {
        return false;
    }
    host.split('.').all(|label| {
        (1..=63).contains(&label.len())
            && label
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
            && !label.starts_with('-')
            && !label.ends_with('-')
    })
}

/// Sanitized Chromium `--proxy-bypass-list` value.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct ValidatedBypassList(String);

impl Default for ValidatedBypassList {
    fn default() -> Self {
        Self(DEFAULT_PROXY_BYPASS_LIST.to_owned())
    }
}

impl ValidatedBypassList {
    pub fn parse(raw: &str) -> Result<Self, NetworkConfigError> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Ok(Self(String::new()));
        }
        if trimmed.len() > MAX_BYPASS_LIST_BYTES {
            return Err(NetworkConfigError::InvalidBypassList(
                "bypass list exceeds maximum length",
            ));
        }
        let mut entries = Vec::new();
        for piece in trimmed.split([';', ',', '\n']) {
            let entry = piece.trim();
            if entry.is_empty() {
                continue;
            }
            if entries.len() >= MAX_BYPASS_ENTRIES {
                return Err(NetworkConfigError::InvalidBypassList(
                    "too many bypass entries",
                ));
            }
            if !is_valid_bypass_entry(entry) {
                return Err(NetworkConfigError::InvalidBypassList(
                    "contains invalid host, wildcard, or disallowed characters",
                ));
            }
            entries.push(entry);
        }
        let joined = entries.join(";");
        if joined.len() > MAX_BYPASS_LIST_BYTES {
            return Err(NetworkConfigError::InvalidBypassList(
                "bypass list exceeds maximum length",
            ));
        }
        Ok(Self(joined))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

fn is_valid_bypass_entry(entry: &str) -> bool {
    if entry.len() > 256 || entry.contains("--") {
        return false;
    }
    if matches!(entry, "<-loopback>" | "<local>") {
        return true;
    }
    if entry.starts_with('-') {
        return false;
    }
    entry.bytes().all(|b| {
        b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b':' | b'/' | b'*' | b'[' | b']')
    })
}

impl TryFrom<String> for ValidatedBypassList {
    type Error = NetworkConfigError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::parse(&value)
    }
}

impl From<ValidatedBypassList> for String {
    fn from(value: ValidatedBypassList) -> Self {
        value.0
    }
}

/// Validated `http://` or `https://` PAC script URL.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct ValidatedPacUrl(String);

impl ValidatedPacUrl {
    pub fn parse(raw: &str) -> Result<Self, NetworkConfigError> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err(NetworkConfigError::InvalidPacUrl("PAC URL is empty"));
        }
        if trimmed.len() > MAX_PAC_URL_BYTES {
            return Err(NetworkConfigError::InvalidPacUrl(
                "PAC URL exceeds length limit",
            ));
        }
        if trimmed.starts_with('-') || trimmed.contains("--") {
            return Err(NetworkConfigError::InvalidPacUrl(
                "PAC URL contains disallowed option prefix",
            ));
        }
        if trimmed.bytes().any(|b| {
            b.is_ascii_control()
                || b.is_ascii_whitespace()
                || matches!(b, b'"' | b'\'' | b'\\' | b'`')
        }) {
            return Err(NetworkConfigError::InvalidPacUrl(
                "PAC URL contains disallowed whitespace, quotes, or control characters",
            ));
        }
        let parsed =
            Url::parse(trimmed).map_err(|_| NetworkConfigError::InvalidPacUrl("malformed URL"))?;
        if !matches!(parsed.scheme(), "http" | "https") {
            return Err(NetworkConfigError::InvalidPacUrl(
                "must use http:// or https://",
            ));
        }
        if !parsed.username().is_empty() || parsed.password().is_some() {
            return Err(NetworkConfigError::InvalidPacUrl(
                "embedded credentials are not allowed",
            ));
        }
        let Some(host) = parsed.host_str() else {
            return Err(NetworkConfigError::InvalidPacUrl("missing host"));
        };
        if host.is_empty() || host.contains("--") {
            return Err(NetworkConfigError::InvalidPacUrl("invalid host"));
        }
        let canonical = parsed.to_string();
        if canonical.len() > MAX_PAC_URL_BYTES {
            return Err(NetworkConfigError::InvalidPacUrl(
                "PAC URL exceeds length limit",
            ));
        }
        Ok(Self(canonical))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for ValidatedPacUrl {
    type Error = NetworkConfigError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::parse(&value)
    }
}

impl From<ValidatedPacUrl> for String {
    fn from(value: ValidatedPacUrl) -> Self {
        value.0
    }
}

/// Optional proxy authentication metadata persisted with DPAPI-encrypted password.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PersistedProxyAuth {
    pub username: String,
    /// Base64-encoded Windows DPAPI ciphertext; never plaintext.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub password_enc_b64: Option<String>,
}

impl fmt::Debug for PersistedProxyAuth {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PersistedProxyAuth")
            .field("username_len", &self.username.len())
            .field("has_password", &self.password_enc_b64.is_some())
            .finish()
    }
}

impl PersistedProxyAuth {
    pub fn new(
        username: &str,
        password_enc_b64: Option<String>,
    ) -> Result<Self, NetworkConfigError> {
        let username = username.trim();
        if username.len() > MAX_PROXY_USERNAME_BYTES
            || username.bytes().any(|b| b == 0 || b == b'\r' || b == b'\n')
        {
            return Err(NetworkConfigError::InvalidProxyUsername(
                "username exceeds limit or contains control characters",
            ));
        }
        if let Some(ref b64) = password_enc_b64 {
            if b64.is_empty()
                || b64.len() > MAX_ENCRYPTED_SECRET_B64_BYTES
                || !b64
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'='))
            {
                return Err(NetworkConfigError::InvalidEncryptedSecret);
            }
        }
        Ok(Self {
            username: username.to_owned(),
            password_enc_b64,
        })
    }

    pub fn is_empty(&self) -> bool {
        self.username.is_empty() && self.password_enc_b64.is_none()
    }
}

/// Complete Proxy configuration.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NetworkProxyConfig {
    pub mode: ProxyMode,
    #[serde(default)]
    pub protocol: ProxyProtocol,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub endpoint: Option<ProxyEndpoint>,
    #[serde(default)]
    pub bypass_list: ValidatedBypassList,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auth: Option<PersistedProxyAuth>,
    #[serde(default)]
    pub remote_dns_over_socks5: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pac_url: Option<ValidatedPacUrl>,
}

impl Default for NetworkProxyConfig {
    fn default() -> Self {
        Self {
            mode: ProxyMode::System,
            protocol: ProxyProtocol::Http,
            endpoint: None,
            bypass_list: ValidatedBypassList::default(),
            auth: None,
            remote_dns_over_socks5: false,
            pac_url: None,
        }
    }
}

impl NetworkProxyConfig {
    pub fn validate(&self) -> Result<(), NetworkConfigError> {
        match self.mode {
            ProxyMode::System | ProxyMode::Direct => Ok(()),
            ProxyMode::Manual => {
                if self.endpoint.is_none() {
                    return Err(NetworkConfigError::InvalidProxyHost(
                        "host and port are required for manual proxy",
                    ));
                }
                if let Some(auth) = &self.auth {
                    let _ = PersistedProxyAuth::new(&auth.username, auth.password_enc_b64.clone())?;
                }
                Ok(())
            }
            ProxyMode::PacUrl => {
                if self.pac_url.is_none() {
                    return Err(NetworkConfigError::InvalidPacUrl("PAC URL is required"));
                }
                Ok(())
            }
        }
    }

    /// Converts to the legacy `ProxyServer` when a manual HTTP or SOCKS5 proxy
    /// is active so existing consumers (`favicons`, macOS `WKWebsiteDataStore`)
    /// stay synchronized.
    pub fn to_legacy_proxy_server(&self) -> Option<ProxyServer> {
        if self.mode != ProxyMode::Manual {
            return None;
        }
        let endpoint = self.endpoint.as_ref()?;
        let kind = match self.protocol {
            ProxyProtocol::Http | ProxyProtocol::Https => ProxyKind::Http,
            ProxyProtocol::Socks5 | ProxyProtocol::Socks4 => ProxyKind::Socks5,
        };
        Some(ProxyServer {
            kind,
            host: endpoint.host().to_owned(),
            port: endpoint.port(),
        })
    }

    /// Chromium / WebView2 proxy arguments for this configuration.
    /// Never embeds credentials in `--proxy-server`.
    pub fn webview2_arguments(&self) -> Vec<String> {
        let mut args = Vec::new();
        match self.mode {
            ProxyMode::System => {}
            ProxyMode::Direct => {
                args.push("--no-proxy-server".to_owned());
            }
            ProxyMode::Manual => {
                if let Some(endpoint) = &self.endpoint {
                    args.push(format!(
                        "--proxy-server={}://{}",
                        self.protocol.scheme(),
                        endpoint.authority()
                    ));
                    if !self.bypass_list.is_empty() {
                        args.push(format!("--proxy-bypass-list={}", self.bypass_list.as_str()));
                    }
                    if self.protocol == ProxyProtocol::Socks5 && self.remote_dns_over_socks5 {
                        // Exclude the proxy host itself so Chromium can resolve
                        // the SOCKS5 endpoint while sending all target hostnames
                        // remotely over SOCKS5 instead of resolving them locally.
                        args.push(format!(
                            "--host-resolver-rules=\"MAP * ~NOTFOUND , EXCLUDE {}\"",
                            endpoint.host()
                        ));
                    }
                }
            }
            ProxyMode::PacUrl => {
                if let Some(pac) = &self.pac_url {
                    args.push(format!("--proxy-pac-url={}", pac.as_str()));
                }
            }
        }
        args
    }
}

/// Complete network configuration (DoH + Proxy) for Global default or one Space override.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NetworkConfig {
    #[serde(default)]
    pub dns: DnsConfig,
    #[serde(default)]
    pub proxy: NetworkProxyConfig,
}

impl NetworkConfig {
    pub fn validate(&self) -> Result<(), NetworkConfigError> {
        self.dns.validate()?;
        self.proxy.validate()?;
        Ok(())
    }

    pub fn is_system_default(&self) -> bool {
        self.dns.mode == DohMode::System && self.proxy.mode == ProxyMode::System
    }

    /// Merges base WebView2 browser flags with validated proxy flags.
    /// Never overwrites `base_args` (such as `--disable-features=msWebOOUI,msPdfOOUI`).
    pub fn merge_webview2_arguments(&self, base_args: &str) -> String {
        let mut parts: Vec<String> = Vec::new();
        let trimmed_base = base_args.trim();
        if !trimmed_base.is_empty() {
            parts.push(trimmed_base.to_owned());
        }
        parts.extend(self.proxy.webview2_arguments());
        parts.join(" ")
    }

    /// Whether a running WebView2 environment launched with `applied` requires
    /// a restart to adopt `self`.
    pub fn requires_restart_from(&self, applied: &Self) -> bool {
        // Compare effective runtime behavior (DoH + Proxy flags). Auth-only
        // updates are picked up live on the next proxy challenge, while DoH
        // Local State and Chromium proxy switches apply on environment launch.
        if self.dns.local_state_values().ok() != applied.dns.local_state_values().ok() {
            return true;
        }
        self.proxy.webview2_arguments() != applied.proxy.webview2_arguments()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_builtin_doh_presets_validate() {
        assert!(DOH_PRESETS.len() >= 16);
        for preset in DOH_PRESETS {
            if preset.requires_profile_id {
                let cfg = DnsConfig {
                    mode: DohMode::Preset,
                    fallback: DohFallback::Automatic,
                    preset_id: Some(preset.id.to_owned()),
                    nextdns_profile_id: Some(NextDnsProfileId::parse("abc123").unwrap()),
                    custom_url: None,
                };
                let url = cfg.resolved_url().unwrap().unwrap();
                assert_eq!(url.as_str(), "https://dns.nextdns.io/abc123");
            } else {
                let cfg = DnsConfig {
                    mode: DohMode::Preset,
                    fallback: DohFallback::Secure,
                    preset_id: Some(preset.id.to_owned()),
                    nextdns_profile_id: None,
                    custom_url: None,
                };
                let url = cfg
                    .resolved_url()
                    .unwrap_or_else(|e| panic!("preset {} failed: {e}", preset.id))
                    .unwrap();
                assert!(url.as_str().starts_with("https://"), "{}", preset.id);
            }
        }
    }

    #[test]
    fn doh_url_rejects_http_injection_and_malformed_inputs() {
        for bad in [
            "",
            "   ",
            "http://cloudflare-dns.com/dns-query",
            "ftp://dns.example/dns-query",
            "https://dns.example/dns-query --no-sandbox",
            "https://dns.example/dns-query\" --evil",
            "https://dns.example/dns-query\n--evil",
            "https://user:pass@dns.example/dns-query",
            "https://dns.example/dns-query#frag",
            "https://dns.example/dns-query{?other}",
            "--dns-over-https=https://evil.example",
            "https://--bad.example/dns-query",
        ] {
            assert!(ValidatedDohUrl::parse(bad).is_err(), "must reject {bad:?}");
        }

        let rfc8484 = ValidatedDohUrl::parse("https://dns.google/dns-query{?dns}").unwrap();
        assert_eq!(rfc8484.as_str(), "https://dns.google/dns-query{?dns}");
        assert_eq!(rfc8484.post_endpoint(), "https://dns.google/dns-query");
    }

    #[test]
    fn proxy_endpoint_accepts_ipv4_ipv6_and_dns_and_rejects_injection() {
        assert_eq!(
            ProxyEndpoint::new("127.0.0.1", 8080).unwrap().authority(),
            "127.0.0.1:8080"
        );
        assert_eq!(
            ProxyEndpoint::new("[::1]", 1080).unwrap().authority(),
            "[::1]:1080"
        );
        assert_eq!(
            ProxyEndpoint::new("::1", 1080).unwrap().authority(),
            "[::1]:1080"
        );
        assert_eq!(
            ProxyEndpoint::new("Proxy.Example.com", 3128)
                .unwrap()
                .authority(),
            "proxy.example.com:3128"
        );

        assert!(ProxyEndpoint::new("127.0.0.1", 0).is_err());
        for bad in [
            "",
            "proxy.example.com --no-sandbox",
            "proxy.example.com\" --evil",
            "proxy.example.com\n--evil",
            "user:pass@proxy.example.com",
            "http://proxy.example.com",
            "proxy.example.com/path",
            "--proxy-server=evil",
            "-bad.example.com",
        ] {
            assert!(
                ProxyEndpoint::new(bad, 8080).is_err(),
                "must reject {bad:?}"
            );
        }
    }

    #[test]
    fn bypass_list_sanitizes_and_rejects_flag_injection() {
        let parsed =
            ValidatedBypassList::parse("localhost, 127.0.0.1; <-loopback>; *.corp.local").unwrap();
        assert_eq!(
            parsed.as_str(),
            "localhost;127.0.0.1;<-loopback>;*.corp.local"
        );

        for bad in [
            "localhost --no-sandbox",
            "localhost\" --evil",
            "localhost;--disable-web-security",
            "-evil.local",
        ] {
            assert!(
                ValidatedBypassList::parse(bad).is_err(),
                "must reject {bad:?}"
            );
        }
    }

    #[test]
    fn pac_url_validation_accepts_http_https_and_rejects_injection() {
        assert_eq!(
            ValidatedPacUrl::parse("https://corp.example/proxy.pac")
                .unwrap()
                .as_str(),
            "https://corp.example/proxy.pac"
        );
        assert_eq!(
            ValidatedPacUrl::parse("http://127.0.0.1:8080/wpad.dat")
                .unwrap()
                .as_str(),
            "http://127.0.0.1:8080/wpad.dat"
        );
        for bad in [
            "",
            "file:///C:/proxy.pac",
            "javascript:alert(1)",
            "https://corp.example/proxy.pac --no-sandbox",
            "https://corp.example/proxy.pac\n--evil",
            "https://user:pass@corp.example/proxy.pac",
        ] {
            assert!(ValidatedPacUrl::parse(bad).is_err(), "must reject {bad:?}");
        }
    }

    #[test]
    fn webview2_argument_merging_preserves_base_flags_and_handles_all_schemes() {
        let base = "--disable-features=msWebOOUI,msPdfOOUI";

        let direct = NetworkConfig {
            proxy: NetworkProxyConfig {
                mode: ProxyMode::Direct,
                ..Default::default()
            },
            ..Default::default()
        };
        assert_eq!(
            direct.merge_webview2_arguments(base),
            "--disable-features=msWebOOUI,msPdfOOUI --no-proxy-server"
        );

        for (protocol, scheme) in [
            (ProxyProtocol::Http, "http"),
            (ProxyProtocol::Https, "https"),
            (ProxyProtocol::Socks4, "socks4"),
            (ProxyProtocol::Socks5, "socks5"),
        ] {
            let cfg = NetworkConfig {
                proxy: NetworkProxyConfig {
                    mode: ProxyMode::Manual,
                    protocol,
                    endpoint: Some(ProxyEndpoint::new("[::1]", 1080).unwrap()),
                    bypass_list: ValidatedBypassList::default(),
                    auth: Some(PersistedProxyAuth::new("alice", Some("ZW5j".into())).unwrap()),
                    remote_dns_over_socks5: protocol == ProxyProtocol::Socks5,
                    pac_url: None,
                },
                ..Default::default()
            };
            let merged = cfg.merge_webview2_arguments(base);
            assert!(merged.starts_with(base));
            assert!(merged.contains(&format!("--proxy-server={scheme}://[::1]:1080")));
            assert!(merged.contains("--proxy-bypass-list=localhost;127.0.0.1;<-loopback>"));
            assert!(
                !merged.contains("alice"),
                "auth must never appear in CLI args"
            );
            assert!(
                !merged.contains("ZW5j"),
                "auth must never appear in CLI args"
            );
            if protocol == ProxyProtocol::Socks5 {
                assert!(merged.contains("--host-resolver-rules=\"MAP * ~NOTFOUND , EXCLUDE ::1\""));
            } else {
                assert!(!merged.contains("--host-resolver-rules"));
            }
        }

        let pac = NetworkConfig {
            proxy: NetworkProxyConfig {
                mode: ProxyMode::PacUrl,
                pac_url: Some(ValidatedPacUrl::parse("https://corp.example/proxy.pac").unwrap()),
                ..Default::default()
            },
            ..Default::default()
        };
        assert_eq!(
            pac.merge_webview2_arguments(base),
            "--disable-features=msWebOOUI,msPdfOOUI --proxy-pac-url=https://corp.example/proxy.pac"
        );
    }

    #[test]
    fn persisted_proxy_auth_debug_never_exposes_secret_or_username() {
        let auth = PersistedProxyAuth::new("secret-user", Some("c2VjcmV0".into())).unwrap();
        let dbg = format!("{auth:?}");
        assert!(!dbg.contains("secret-user"));
        assert!(!dbg.contains("c2VjcmV0"));
    }
}
