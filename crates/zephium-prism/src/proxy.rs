//! A Space's proxy, as Prism's engine and yt-dlp take it. Credentials are
//! held only in memory and never formatted by `Debug`.

use std::sync::Arc;

use prism_engine::ProxyConfig;
use url::Url;
use zephium_core::ids::ProfileId;

/// Resolves the effective proxy (Space override, else Global) of a Space.
pub type ProxyResolver = Arc<dyn Fn(ProfileId) -> PrismProxy + Send + Sync>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrismProxyMode {
    System,
    Direct,
    Manual,
}

#[derive(Clone)]
pub struct PrismProxy {
    pub mode: PrismProxyMode,
    /// `scheme://host:port` without credentials (Manual only).
    pub url: Option<Url>,
    pub username: Option<String>,
    pub password: Option<String>,
    pub bypass: Vec<String>,
}

impl std::fmt::Debug for PrismProxy {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PrismProxy")
            .field("mode", &self.mode)
            .field("has_username", &self.username.is_some())
            .field("has_password", &self.password.is_some())
            .finish_non_exhaustive()
    }
}

impl PrismProxy {
    pub fn system() -> Self {
        Self {
            mode: PrismProxyMode::System,
            url: None,
            username: None,
            password: None,
            bypass: Vec::new(),
        }
    }

    fn bypassed(&self, target: &Url) -> bool {
        target
            .host_str()
            .is_some_and(|h| prism_video::proxy_bypassed(h, &self.bypass))
    }

    /// The engine's proxy for a request to `target`.
    pub fn engine_config_for(&self, target: &Url) -> ProxyConfig {
        match (self.mode, &self.url) {
            (PrismProxyMode::Direct, _) => ProxyConfig::None,
            (PrismProxyMode::Manual, Some(url)) if self.bypassed(target) => {
                let _ = url;
                ProxyConfig::None
            }
            (PrismProxyMode::Manual, Some(url)) => {
                let username = self.username.clone();
                let password = self.password.clone();
                let base = format!(
                    "{}://{}:{}",
                    if url.scheme().starts_with("socks") {
                        url.scheme()
                    } else {
                        "http"
                    },
                    url.host_str().unwrap_or_default(),
                    url.port_or_known_default().unwrap_or(0)
                );
                if url.scheme().starts_with("socks") {
                    ProxyConfig::Socks5 {
                        url: base,
                        username,
                        password,
                    }
                } else {
                    ProxyConfig::Http {
                        url: if url.scheme() == "https" {
                            url.as_str().trim_end_matches('/').to_string()
                        } else {
                            base
                        },
                        username,
                        password,
                    }
                }
            }
            _ => ProxyConfig::System,
        }
    }

    /// The `--proxy` value for yt-dlp: `None` keeps the system proxy, `""`
    /// connects directly. Credentials ride in the URL; the vendored
    /// `prism-video` moves such a value into the child's environment so it
    /// never appears on the command line.
    pub fn ytdlp_value(&self) -> Option<String> {
        match (self.mode, &self.url) {
            (PrismProxyMode::Direct, _) => Some(String::new()),
            (PrismProxyMode::Manual, Some(url)) => {
                let mut with_auth = url.clone();
                if let Some(user) = self.username.as_deref().filter(|u| !u.is_empty()) {
                    if with_auth.set_username(user).is_err() {
                        return Some(url.to_string());
                    }
                    let _ = with_auth.set_password(self.password.as_deref());
                }
                Some(with_auth.as_str().trim_end_matches('/').to_string())
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manual(scheme: &str) -> PrismProxy {
        PrismProxy {
            mode: PrismProxyMode::Manual,
            url: Some(Url::parse(&format!("{scheme}://proxy.local:3128")).unwrap()),
            username: Some("u".into()),
            password: Some("s3cret".into()),
            bypass: vec!["*.intranet".into()],
        }
    }

    #[test]
    fn manual_proxies_map_to_the_engine_and_honor_bypass() {
        let target = Url::parse("https://example.com/a").unwrap();
        match manual("http").engine_config_for(&target) {
            ProxyConfig::Http {
                url,
                username,
                password,
            } => {
                assert_eq!(url, "http://proxy.local:3128");
                assert_eq!(username.as_deref(), Some("u"));
                assert_eq!(password.as_deref(), Some("s3cret"));
            }
            other => panic!("{other:?}"),
        }
        assert!(matches!(
            manual("socks5").engine_config_for(&target),
            ProxyConfig::Socks5 { .. }
        ));
        let inside = Url::parse("https://files.intranet/a").unwrap();
        assert_eq!(manual("http").engine_config_for(&inside), ProxyConfig::None);
        assert_eq!(
            PrismProxy::system().engine_config_for(&target),
            ProxyConfig::System
        );
    }

    #[test]
    fn debug_never_prints_credentials() {
        let text = format!("{:?}", manual("http"));
        assert!(!text.contains("s3cret"));
        assert!(!text.contains("proxy.local"));
    }

    #[test]
    fn ytdlp_value_carries_credentials_only_inside_the_url() {
        assert_eq!(
            manual("http").ytdlp_value().as_deref(),
            Some("http://u:s3cret@proxy.local:3128")
        );
        let direct = PrismProxy {
            mode: PrismProxyMode::Direct,
            ..PrismProxy::system()
        };
        assert_eq!(direct.ytdlp_value().as_deref(), Some(""));
        assert_eq!(PrismProxy::system().ytdlp_value(), None);
    }
}
