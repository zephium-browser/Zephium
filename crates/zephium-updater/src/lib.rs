//! Signed release staging. The installer receives bytes only after a second
//! verification of the same anonymous file. Recovery never supplies authority.
mod artifact;
mod install;
#[cfg(test)]
mod local_feed;
pub use install::{State, Updates};
#[cfg(any(windows, test))]
mod recovery;

use semver::Version;
use serde_json::Value;
use std::time::Duration;

const SETTINGS: &str = include_str!("../../../packaging/release.json");
const MAX_MANIFEST_BYTES: usize = 256 * 1024;

static PROXY: std::sync::OnceLock<reqwest::Proxy> = std::sync::OnceLock::new();

/// The app sets the way update checks and downloads leave this computer.
pub fn use_proxy(proxy: reqwest::Proxy) {
    let _ = PROXY.set(proxy);
}

fn client_builder() -> reqwest::ClientBuilder {
    let builder = reqwest::Client::builder();
    match PROXY.get() {
        Some(proxy) => builder.proxy(proxy.clone()),
        None => builder,
    }
}

pub struct Pending {
    version: Version,
    payload: artifact::Artifact,
    #[cfg(windows)]
    manifest: Value,
}

impl Pending {
    pub fn version(&self) -> &Version {
        &self.version
    }

    pub async fn verified_bytes(mut self) -> Result<Vec<u8>, String> {
        tokio::task::spawn_blocking(move || self.payload.verified_bytes())
            .await
            .map_err(|_| "update verification interrupted")?
    }

    #[cfg(windows)]
    pub async fn retain(mut self, path: std::path::PathBuf) -> Result<(), String> {
        tokio::task::spawn_blocking(move || {
            let bytes = self.payload.verified_bytes()?;
            recovery::save(&path, &self.manifest, &bytes)
                .map_err(|_| "could not retain update".to_owned())
        })
        .await
        .map_err(|_| "update retention interrupted")?
    }
}

#[cfg(windows)]
pub use recovery::retained_version;

async fn check(
    current: &Version,
    status: &tokio::sync::watch::Sender<State>,
    #[cfg(windows)] recovery_path: std::path::PathBuf,
) -> Result<Option<Pending>, String> {
    let settings: Value = serde_json::from_str(SETTINGS).map_err(|_| "invalid package settings")?;
    let updater = &settings["plugins"]["updater"];
    let key = updater["pubkey"]
        .as_str()
        .ok_or("missing verification key")?
        .to_owned();
    let endpoint = updater["endpoints"][0]
        .as_str()
        .ok_or("missing release endpoint")?;
    let mut response = client_builder()
        .https_only(true)
        .timeout(Duration::from_secs(30))
        .redirect(reqwest::redirect::Policy::limited(5))
        .build()
        .map_err(|_| "update transport unavailable")?
        .get(endpoint)
        .send()
        .await
        .map_err(|_| "release check failed")?
        .error_for_status()
        .map_err(|_| "release check refused")?;
    let mut bytes = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| "release check interrupted")?
    {
        if bytes.len().saturating_add(chunk.len()) > MAX_MANIFEST_BYTES {
            return Err("release manifest too large".into());
        }
        bytes.extend_from_slice(&chunk);
    }
    let Some(release) = select(
        &bytes,
        current,
        endpoint,
        std::env::consts::OS,
        std::env::consts::ARCH,
    )?
    else {
        return Ok(None);
    };
    status.send_replace(State::Available);
    #[cfg(windows)]
    let cached = {
        let manifest = release.manifest.clone();
        let key = key.clone();
        let signature = release.signature.clone();
        tokio::task::spawn_blocking(move || {
            let bytes = recovery::load_matching(&recovery_path, &manifest).ok()??;
            artifact::Artifact::from_bytes(&bytes, &key, signature).ok()
        })
        .await
        .map_err(|_| "recovery interrupted")?
    };
    #[cfg(not(windows))]
    let cached = None;
    let payload = match cached {
        Some(payload) => payload,
        None => artifact::download(&release.url, key, release.signature.clone()).await?,
    };
    release.pending(payload).map(Some)
}

struct Release {
    version: Version,
    url: reqwest::Url,
    target: &'static str,
    signature: minisign_verify::Signature,
    #[cfg(windows)]
    manifest: Value,
}

impl Release {
    fn pending(self, payload: artifact::Artifact) -> Result<Pending, String> {
        if !payload.bound_to(&self.version, self.target) {
            return Err("wrong signed release identity".into());
        }
        Ok(Pending {
            version: self.version,
            payload,
            #[cfg(windows)]
            manifest: self.manifest,
        })
    }
}

fn select(
    bytes: &[u8],
    current: &Version,
    endpoint: &str,
    os: &str,
    arch: &str,
) -> Result<Option<Release>, String> {
    if bytes.len() > MAX_MANIFEST_BYTES {
        return Err("release manifest too large".into());
    }
    let manifest: Value = serde_json::from_slice(bytes).map_err(|_| "invalid release manifest")?;
    let raw = manifest["version"]
        .as_str()
        .ok_or("missing release version")?;
    let version = Version::parse(raw.strip_prefix('v').unwrap_or(raw))
        .map_err(|_| "invalid release version")?;
    if version.cmp_precedence(current).is_le() || !version.pre.is_empty() {
        return Ok(None);
    }
    let (platform, target, name) = match (os, arch) {
        ("windows", "x86_64") => (
            "windows-x86_64",
            "windows-x86_64-nsis",
            "Zephium-Windows-x64-setup.exe",
        ),
        ("macos", "aarch64") => (
            "darwin-aarch64",
            "darwin-aarch64-app",
            "Zephium-macOS-arm64.app.tar.gz",
        ),
        _ => return Err("unsupported release platform".into()),
    };
    let platform = &manifest["platforms"][platform];
    let url = reqwest::Url::parse(platform["url"].as_str().ok_or("missing release asset")?)
        .map_err(|_| "invalid release URL")?;
    let base = endpoint
        .strip_suffix("latest/download/latest.json")
        .ok_or("invalid release endpoint")?;
    if url.scheme() != "https" || url.as_str() != format!("{base}download/v{version}/{name}") {
        return Err("unexpected release asset".into());
    }
    let signature = artifact::signature(
        platform["signature"]
            .as_str()
            .ok_or("missing release signature")?,
    )?;
    Ok(Some(Release {
        version,
        url,
        target,
        signature,
        #[cfg(windows)]
        manifest,
    }))
}
