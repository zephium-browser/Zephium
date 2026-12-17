//! Signed release staging. The installer receives bytes only after a second
//! verification of the same anonymous file. Recovery never supplies authority.
mod artifact;
#[cfg(any(windows, test))]
mod recovery;

use semver::Version;
use serde_json::Value;
use std::time::Duration;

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

pub async fn check(
    current: &Version,
    #[cfg(windows)] recovery_path: std::path::PathBuf,
) -> Result<Option<Pending>, String> {
    let settings: Value = serde_json::from_str(include_str!("../../../packaging/release.json"))
        .map_err(|_| "invalid package settings")?;
    let updater = &settings["plugins"]["updater"];
    let key = updater["pubkey"]
        .as_str()
        .ok_or("missing verification key")?
        .to_owned();
    let endpoint = updater["endpoints"][0]
        .as_str()
        .ok_or("missing release endpoint")?;
    let mut response = reqwest::Client::builder()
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
        if bytes.len().saturating_add(chunk.len()) > 256 * 1024 {
            return Err("release manifest too large".into());
        }
        bytes.extend_from_slice(&chunk);
    }
    let manifest: Value = serde_json::from_slice(&bytes).map_err(|_| "invalid release manifest")?;
    let version = Version::parse(
        manifest["version"]
            .as_str()
            .ok_or("missing release version")?
            .trim_start_matches('v'),
    )
    .map_err(|_| "invalid release version")?;
    if version.cmp_precedence(current).is_le() || !version.pre.is_empty() {
        return Ok(None);
    }
    let os = if cfg!(windows) { "windows" } else { "darwin" };
    let platform = &manifest["platforms"][format!("{os}-{}", std::env::consts::ARCH)];
    let url = reqwest::Url::parse(platform["url"].as_str().ok_or("missing release asset")?)
        .map_err(|_| "invalid release URL")?;
    let signature = platform["signature"]
        .as_str()
        .ok_or("missing release signature")?
        .to_owned();
    #[cfg(windows)]
    let cached = {
        let manifest = manifest.clone();
        let key = key.clone();
        let signature = signature.clone();
        tokio::task::spawn_blocking(move || {
            let bytes = recovery::load_matching(&recovery_path, &manifest).ok()??;
            artifact::Artifact::from_bytes(&bytes, &key, &signature).ok()
        })
        .await
        .map_err(|_| "recovery interrupted")?
    };
    #[cfg(not(windows))]
    let cached = None;
    let payload = match cached {
        Some(payload) => payload,
        None => artifact::download(&url, key, signature).await?,
    };
    Ok(Some(Pending {
        version,
        payload,
        #[cfg(windows)]
        manifest,
    }))
}
