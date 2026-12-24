//! Video thumbnails for the Quality Picker and the Downloads page. The
//! privileged frame's CSP keeps remote images out (`img-src` has no
//! `https:`), so a thumbnail is fetched here, through the Space's proxy and
//! without its cookies, checked to be a small JPEG, PNG or WebP, and handed
//! back as a `data:` URL the CSP already admits.

use std::net::IpAddr;

use prism_engine::{DownloadRequest, EngineConfig};
use url::Url;
use zephium_core::ids::ProfileId;

use crate::manager::PrismManager;
use crate::policy::validate_url;

/// Largest thumbnail accepted, in bytes: room for a 720p JPEG or WebP,
/// still small enough to hold in memory and send as `data:`.
pub const MAX_THUMBNAIL_BYTES: usize = 3 * 512 * 1024;

/// The thumbnail address, if it may be fetched: `https` only, no
/// credentials, and a public host (no loopback, private or link-local
/// address, no `localhost`).
pub fn thumbnail_url(raw: &str) -> Option<Url> {
    let url = validate_url(raw).ok()?;
    if url.scheme() != "https" {
        return None;
    }
    let host = url
        .host_str()?
        .trim_matches(['[', ']'])
        .to_ascii_lowercase();
    if host == "localhost" || host.ends_with(".localhost") {
        return None;
    }
    if let Ok(ip) = host.parse::<IpAddr>() {
        let private = match ip {
            IpAddr::V4(v4) => {
                v4.is_loopback()
                    || v4.is_private()
                    || v4.is_link_local()
                    || v4.is_unspecified()
                    || v4.is_broadcast()
            }
            IpAddr::V6(v6) => {
                v6.is_loopback()
                    || v6.is_unspecified()
                    || (v6.segments()[0] & 0xfe00) == 0xfc00
                    || (v6.segments()[0] & 0xffc0) == 0xfe80
            }
        };
        if private {
            return None;
        }
    }
    Some(url)
}

/// The image type of `bytes` by its signature.
fn sniff(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("image/jpeg")
    } else if bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        Some("image/png")
    } else if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some("image/webp")
    } else {
        None
    }
}

/// A `data:` URL for a fetched thumbnail: the server's `Content-Type` must
/// name JPEG, PNG or WebP, the bytes must carry that signature, and the
/// image must be at most [`MAX_THUMBNAIL_BYTES`].
pub fn data_url(content_type: Option<&str>, bytes: &[u8]) -> Option<String> {
    if bytes.is_empty() || bytes.len() > MAX_THUMBNAIL_BYTES {
        return None;
    }
    let declared = content_type?.split(';').next()?.trim().to_ascii_lowercase();
    let declared = if declared == "image/jpg" {
        "image/jpeg".to_string()
    } else {
        declared
    };
    let actual = sniff(bytes)?;
    (declared == actual).then(|| format!("data:{actual};base64,{}", base64(bytes)))
}

fn base64(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [
            chunk[0],
            chunk.get(1).copied().unwrap_or(0),
            chunk.get(2).copied().unwrap_or(0),
        ];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        out.push(char::from(TABLE[(n >> 18) as usize & 63]));
        out.push(char::from(TABLE[(n >> 12) as usize & 63]));
        out.push(if chunk.len() > 1 {
            char::from(TABLE[(n >> 6) as usize & 63])
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            char::from(TABLE[n as usize & 63])
        } else {
            '='
        });
    }
    out
}

impl PrismManager {
    /// Fetches a thumbnail through the Space's proxy, never with its
    /// cookies; `None` for anything that is not a small image.
    pub async fn fetch_thumbnail(&self, profile: ProfileId, raw: &str) -> Option<String> {
        let url = thumbnail_url(raw)?;
        let mut request = DownloadRequest::new(url.clone(), std::env::temp_dir());
        request.proxy = Some((self.inner.proxy)(profile).engine_config_for(&url));
        request.cookies = None;
        let config = EngineConfig {
            user_agent: format!("Zephium/{}", env!("CARGO_PKG_VERSION")),
            ..EngineConfig::default()
        };
        let file = prism_engine::fetch_small_file(&config, &request, MAX_THUMBNAIL_BYTES)
            .await
            .ok()?;
        // A redirect may not lead somewhere a first request could not go.
        thumbnail_url(file.final_url.as_str())?;
        data_url(file.mime.as_deref(), &file.bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const JPEG: &[u8] = &[0xFF, 0xD8, 0xFF, 0xE0, 0, 0x10];
    const PNG: &[u8] = &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0];

    #[test]
    fn only_public_https_addresses_are_fetched() {
        assert!(thumbnail_url("https://i.ytimg.com/vi/x/hqdefault.jpg").is_some());
        assert!(thumbnail_url("http://i.ytimg.com/vi/x/hqdefault.jpg").is_none());
        assert!(thumbnail_url("https://user:pw@i.ytimg.com/a.jpg").is_none());
        assert!(thumbnail_url("https://localhost/a.jpg").is_none());
        assert!(thumbnail_url("https://127.0.0.1/a.jpg").is_none());
        assert!(thumbnail_url("https://192.168.1.1/a.jpg").is_none());
        assert!(thumbnail_url("https://169.254.169.254/a.jpg").is_none());
        assert!(thumbnail_url("https://[::1]/a.jpg").is_none());
        assert!(thumbnail_url("file:///C:/a.jpg").is_none());
        assert!(thumbnail_url("data:image/png;base64,AAAA").is_none());
    }

    #[test]
    fn a_thumbnail_must_be_a_small_image_of_the_type_it_claims() {
        assert_eq!(
            data_url(Some("image/jpeg"), JPEG).as_deref(),
            Some("data:image/jpeg;base64,/9j/4AAQ")
        );
        assert!(data_url(Some("image/png; charset=binary"), PNG).is_some());
        assert!(data_url(Some("image/jpg"), JPEG).is_some());
        // Mismatched or non-image types are refused.
        assert!(data_url(Some("image/png"), JPEG).is_none());
        assert!(data_url(Some("text/html"), b"<html>").is_none());
        assert!(data_url(Some("image/svg+xml"), b"<svg/>").is_none());
        assert!(data_url(None, JPEG).is_none());
        // Too large.
        let mut big = JPEG.to_vec();
        big.resize(MAX_THUMBNAIL_BYTES + 1, 0);
        assert!(data_url(Some("image/jpeg"), &big).is_none());
        assert!(data_url(Some("image/jpeg"), &[]).is_none());
    }

    #[test]
    fn base64_pads_like_the_standard() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
    }
}
