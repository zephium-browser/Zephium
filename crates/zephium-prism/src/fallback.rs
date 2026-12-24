//! An optional REST fallback for TikTok and Instagram posts yt-dlp cannot
//! read: the person names a service and gives it their own API key, which
//! the desktop host seals with the OS (DPAPI on Windows, the Keychain on
//! macOS) and hands here only for one request. The key travels in the
//! request's query and is never logged, stored by this crate or returned;
//! every address the service answers with is checked like a page's own.

use std::sync::Arc;
use std::time::Duration;

use prism_engine::{DownloadRequest, EngineConfig};
use serde_json::Value;
use url::Url;
use zephium_core::ids::ProfileId;

use crate::manager::PrismManager;
use crate::media::MAX_SLIDES;
use crate::policy::{media_site, MediaSite};
use crate::thumbnail::thumbnail_url;

/// The service the setting starts with; nothing is sent to it until the
/// person turns the fallback on and gives a key.
pub const DEFAULT_FALLBACK_BASE: &str = "https://api.neoxr.eu";
/// How long one request may take.
pub const FALLBACK_TIMEOUT: Duration = Duration::from_secs(20);
/// Largest answer read, in bytes.
pub const MAX_FALLBACK_JSON: usize = 256 * 1024;
/// Longest key accepted, in bytes.
pub const MAX_FALLBACK_KEY: usize = 256;

/// The service's base address, if it may be used: public `https`, no
/// credentials, query or fragment. Answers with no trailing slash.
pub fn fallback_base(raw: &str) -> Option<Url> {
    let raw = raw.trim();
    if raw.len() > 512 {
        return None;
    }
    let mut url = thumbnail_url(raw)?;
    if url.query().is_some() || url.fragment().is_some() {
        return None;
    }
    let path = url.path().trim_end_matches('/').to_string();
    url.set_path(&path);
    Some(url)
}

/// A key as typed: printable ASCII, no spaces, bounded. `None` when empty.
pub fn clean_key(raw: &str) -> Option<&str> {
    let key = raw.trim();
    (!key.is_empty() && key.len() <= MAX_FALLBACK_KEY && key.bytes().all(|b| b.is_ascii_graphic()))
        .then_some(key)
}

/// Whether a yt-dlp failure is one the fallback may answer: the site
/// refused it (403, 401, a login wall), yt-dlp could not read the page, or
/// it reads no such page at all (a TikTok photo post is an "Unsupported URL").
/// Only TikTok and Instagram pages ever reach the fallback ([`fallback_site`]).
pub fn fallback_triggers(message: &str) -> bool {
    const SIGNS: &[&str] = &[
        "http error 403",
        "403: forbidden",
        "http error 401",
        "401: unauthorized",
        "login required",
        "log in",
        "login",
        "unable to extract",
        "there is no video",
        "empty media response",
        "not granting access",
        "requested content is not available",
        "unsupported url",
    ];
    let lower = message.to_ascii_lowercase();
    SIGNS.iter().any(|s| lower.contains(s))
}

/// Which sites the fallback serves.
pub fn fallback_site(page: &Url) -> Option<MediaSite> {
    match media_site(page) {
        site @ (MediaSite::Tiktok | MediaSite::Instagram) => Some(site),
        _ => None,
    }
}

/// `<base>/api/tiktok?url=…&apikey=…` or `<base>/api/ig?url=…&apikey=…`.
fn endpoint(base: &Url, site: MediaSite, page: &Url, key: &str) -> Option<Url> {
    let route = match site {
        MediaSite::Tiktok => "tiktok",
        MediaSite::Instagram => "ig",
        _ => return None,
    };
    let mut url = base.clone();
    url.set_path(&format!(
        "{}/api/{route}",
        base.path().trim_end_matches('/')
    ));
    url.query_pairs_mut()
        .append_pair("url", page.as_str())
        .append_pair("apikey", key);
    Some(url)
}

/// One file the service named.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FallbackItem {
    pub url: Url,
    pub ext: String,
    pub video: bool,
}

/// What the service found in a post.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FallbackMedia {
    pub title: Option<String>,
    pub thumbnail: Option<String>,
    pub items: Vec<FallbackItem>,
}

/// Why the fallback found nothing. Carries no text: the service's own
/// messages may echo the request, key included.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum FallbackError {
    #[error("the fallback API serves only TikTok and Instagram")]
    Unsupported,
    #[error("the fallback API address is not a public https address")]
    InvalidBase,
    #[error("the fallback API refused the key")]
    Unauthorized,
    #[error("the fallback API could not be reached")]
    Unreachable,
    #[error("the fallback API took too long")]
    Timeout,
    #[error("the fallback API found nothing to save")]
    Empty,
}

fn text_of(value: Option<&Value>, max: usize) -> Option<String> {
    let text: String = value?
        .as_str()?
        .chars()
        .filter(|c| !c.is_control())
        .take(max)
        .collect();
    let text = text.trim().to_string();
    (!text.is_empty()).then_some(text)
}

fn ext_of(url: &Url, video: bool) -> String {
    let ext = url
        .path()
        .rsplit_once('.')
        .map(|(_, e)| e.to_ascii_lowercase())
        .unwrap_or_default();
    let known = if video {
        matches!(ext.as_str(), "mp4" | "webm" | "mov")
    } else {
        matches!(ext.as_str(), "jpg" | "jpeg" | "png" | "webp" | "heic")
    };
    if known {
        ext
    } else if video {
        "mp4".into()
    } else {
        "jpg".into()
    }
}

/// Reads one carousel item: `{url, type}`, `{url}`, or a bare address.
fn item_of(value: &Value) -> Option<(String, Option<bool>)> {
    if let Some(s) = value.as_str() {
        return Some((s.to_string(), None));
    }
    let url = text_of(value.get("url"), 4096)?;
    let kind = value
        .get("type")
        .and_then(Value::as_str)
        .map(str::to_ascii_lowercase);
    let video = kind.map(|k| k.contains("video") || k == "mp4");
    Some((url, video))
}

/// Reads the service's answer tolerantly: `{status, data: {video, videoWM,
/// images[]}}` for a TikTok post (the video without the watermark first),
/// `{status, data: [{url, type}]}` for an Instagram carousel. Every address
/// must be public `https`; at most [`MAX_SLIDES`] items, deduplicated.
pub fn parse_fallback(body: &[u8]) -> Option<FallbackMedia> {
    if body.len() > MAX_FALLBACK_JSON {
        return None;
    }
    let doc: Value = serde_json::from_slice(body).ok()?;
    let refused = match doc.get("status") {
        Some(Value::Bool(ok)) => !ok,
        Some(Value::Number(n)) => n.as_u64().is_some_and(|n| n >= 300),
        Some(Value::String(s)) => {
            let s = s.to_ascii_lowercase();
            s == "false" || s == "error" || s == "fail" || s == "failed"
        }
        _ => false,
    };
    if refused {
        return None;
    }
    let data = doc.get("data").or_else(|| doc.get("result"))?;
    let mut raw: Vec<(String, Option<bool>)> = Vec::new();
    let mut title = None;
    let mut thumbnail = None;
    match data {
        Value::Array(list) => raw.extend(list.iter().take(MAX_SLIDES * 2).filter_map(item_of)),
        Value::Object(_) => {
            title = text_of(data.get("caption"), 300)
                .or_else(|| text_of(data.get("title"), 300))
                .or_else(|| text_of(data.get("description"), 300));
            thumbnail = text_of(data.get("thumbnail"), 4096)
                .or_else(|| text_of(data.get("cover"), 4096))
                .and_then(|t| thumbnail_url(&t))
                .map(|t| t.to_string());
            let images = data
                .get("images")
                .or_else(|| data.get("photo"))
                .and_then(Value::as_array);
            if let Some(images) = images {
                raw.extend(
                    images
                        .iter()
                        .take(MAX_SLIDES * 2)
                        .filter_map(item_of)
                        .map(|(u, v)| (u, Some(v.unwrap_or(false)))),
                );
            }
            // A slideshow keeps its photos; a video post its plain video,
            // else the watermarked one.
            if raw.is_empty() {
                let video = ["video", "videoNoWM", "nowm", "play", "videoWM", "wm"]
                    .iter()
                    .find_map(|k| text_of(data.get(*k), 4096));
                if let Some(video) = video {
                    raw.push((video, Some(true)));
                }
            }
            if raw.is_empty() {
                if let Some(list) = data.get("media").and_then(Value::as_array) {
                    raw.extend(list.iter().take(MAX_SLIDES * 2).filter_map(item_of));
                } else if let Some(one) = item_of(data) {
                    raw.push(one);
                }
            }
        }
        _ => return None,
    }
    let mut items: Vec<FallbackItem> = Vec::new();
    for (raw, video) in raw {
        let Some(url) = thumbnail_url(&raw) else {
            continue;
        };
        if items.iter().any(|i| i.url == url) {
            continue;
        }
        let video = video.unwrap_or_else(|| {
            matches!(ext_of(&url, true).as_str(), "mp4" | "webm" | "mov")
                && url.path().to_ascii_lowercase().ends_with(".mp4")
        });
        let ext = ext_of(&url, video);
        items.push(FallbackItem { url, ext, video });
        if items.len() >= MAX_SLIDES {
            break;
        }
    }
    (!items.is_empty()).then_some(FallbackMedia {
        title,
        thumbnail: thumbnail.or_else(|| items.iter().find(|i| !i.video).map(|i| i.url.to_string())),
        items,
    })
}

/// Asked when a TikTok or Instagram download fails in a way the fallback
/// may answer (see [`fallback_triggers`]). The host decides whether the
/// Space turned it on and holds a key.
#[derive(Debug, Clone)]
pub struct FallbackRequest {
    pub profile: ProfileId,
    /// The failed job, which the host may remove once the fallback saved
    /// the post.
    pub job_id: String,
    pub url: Url,
    pub title: Option<String>,
}

pub type FallbackHook = Arc<dyn Fn(FallbackRequest) + Send + Sync>;

impl PrismManager {
    /// Lets the host answer TikTok and Instagram failures with the fallback.
    pub fn set_fallback_hook(&self, hook: FallbackHook) {
        let _ = self.inner.fallback.set(hook);
    }

    /// Asks the fallback service about `page`, through the Space's proxy,
    /// without cookies, within [`FALLBACK_TIMEOUT`].
    pub async fn fetch_fallback(
        &self,
        profile: ProfileId,
        page: &Url,
        base: &str,
        key: &str,
    ) -> Result<FallbackMedia, FallbackError> {
        let site = fallback_site(page).ok_or(FallbackError::Unsupported)?;
        let base = fallback_base(base).ok_or(FallbackError::InvalidBase)?;
        let key = clean_key(key).ok_or(FallbackError::Unauthorized)?;
        let url = endpoint(&base, site, page, key).ok_or(FallbackError::Unsupported)?;
        let mut request = DownloadRequest::new(url.clone(), std::env::temp_dir());
        request.proxy = Some((self.inner.proxy)(profile).engine_config_for(&url));
        request.cookies = None;
        request.referer = None;
        let config = EngineConfig {
            user_agent: format!("Zephium/{}", env!("CARGO_PKG_VERSION")),
            connect_timeout: FALLBACK_TIMEOUT,
            read_timeout: FALLBACK_TIMEOUT,
            ..EngineConfig::default()
        };
        let answer = tokio::time::timeout(
            FALLBACK_TIMEOUT,
            prism_engine::fetch_small(&config, &request, MAX_FALLBACK_JSON),
        )
        .await
        .map_err(|_| FallbackError::Timeout)?
        // The engine's error may quote the address, key included: drop it.
        .map_err(|_| FallbackError::Unreachable)?;
        match answer.status {
            200..=299 => {}
            401 | 403 => return Err(FallbackError::Unauthorized),
            _ => return Err(FallbackError::Unreachable),
        }
        // A redirect may not lead off the service's public https.
        thumbnail_url(answer.final_url.as_str()).ok_or(FallbackError::Unreachable)?;
        parse_fallback(&answer.bytes).ok_or(FallbackError::Empty)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(raw: &str) -> Url {
        Url::parse(raw).unwrap()
    }

    #[test]
    fn only_a_public_https_base_is_used() {
        assert_eq!(
            fallback_base("https://api.neoxr.eu/").map(|u| u.to_string()),
            Some("https://api.neoxr.eu/".into())
        );
        assert_eq!(
            fallback_base(" https://api.example/v2/ ").map(|u| u.path().to_string()),
            Some("/v2".into())
        );
        for bad in [
            "http://api.neoxr.eu",
            "https://user:pw@api.neoxr.eu",
            "https://api.neoxr.eu/?apikey=x",
            "https://127.0.0.1",
            "https://192.168.0.2",
            "https://localhost:8080",
            "https://[::1]/",
            "file:///C:/x",
            "javascript:alert(1)",
            "",
        ] {
            assert_eq!(fallback_base(bad), None, "{bad}");
        }
    }

    #[test]
    fn the_endpoint_carries_the_page_and_key_only_in_its_query() {
        let base = fallback_base("https://api.example").unwrap();
        let tiktok = page("https://www.tiktok.com/@a/video/7350000000000000123");
        let url = endpoint(&base, MediaSite::Tiktok, &tiktok, "k3y").unwrap();
        assert_eq!(url.path(), "/api/tiktok");
        let pairs: Vec<(String, String)> = url.query_pairs().into_owned().collect();
        assert_eq!(
            pairs,
            [
                ("url".to_string(), tiktok.to_string()),
                ("apikey".to_string(), "k3y".to_string())
            ]
        );
        let ig = endpoint(
            &base,
            MediaSite::Instagram,
            &page("https://www.instagram.com/p/C1/"),
            "k",
        )
        .unwrap();
        assert_eq!(ig.path(), "/api/ig");
        assert_eq!(endpoint(&base, MediaSite::Youtube, &tiktok, "k"), None);
        // The key never reaches a stored or shown detail.
        let shown = crate::view::error_detail(&format!("ERROR: GET {url} failed"));
        assert!(!shown.unwrap_or_default().contains("k3y"));
    }

    #[test]
    fn keys_are_printable_and_bounded() {
        assert_eq!(clean_key("  abc-123_XYZ "), Some("abc-123_XYZ"));
        assert_eq!(clean_key(""), None);
        assert_eq!(clean_key("a b"), None);
        assert_eq!(clean_key("a\r\nb"), None);
        assert_eq!(clean_key(&"k".repeat(MAX_FALLBACK_KEY + 1)), None);
    }

    #[test]
    fn only_refusals_and_unreadable_pages_call_the_fallback() {
        for yes in [
            "ERROR: [TikTok] 1: Unable to download webpage: HTTP Error 403: Forbidden",
            "ERROR: [Instagram] C1: Requested content is not available, rate-limit reached or login required",
            "ERROR: [Instagram] C1: Instagram sent an empty media response",
            "ERROR: [TikTok] 1: Unable to extract universal data for rehydration",
            "ERROR: [Instagram] C1: There is no video in this post",
            "ERROR: HTTP Error 401: Unauthorized",
            // yt-dlp reads no TikTok photo post (`/photo/<id>`) at all.
            "ERROR: Unsupported URL: https://www.tiktok.com/@a/photo/7692396581202513160",
        ] {
            assert!(fallback_triggers(yes), "{yes}");
        }
        for no in [
            "ERROR: unable to write data: No space left on device",
            "ERROR: HTTP Error 404: Not Found",
            "Postprocessing: ffmpeg not found",
        ] {
            assert!(!fallback_triggers(no), "{no}");
        }
        assert_eq!(
            fallback_site(&page("https://vm.tiktok.com/ZS1/")),
            Some(MediaSite::Tiktok)
        );
        assert_eq!(
            fallback_site(&page("https://www.youtube.com/watch?v=x")),
            None
        );
    }

    #[test]
    fn a_tiktok_answer_prefers_the_video_without_the_watermark() {
        let body = serde_json::json!({
            "creator": "x",
            "status": true,
            "data": {
                "caption": "Sunset run",
                "video": "https://v16m.tiktokcdn.com/a/nowm.mp4?x=1",
                "videoWM": "https://v16m.tiktokcdn.com/a/wm.mp4",
                "audio": "https://sf16.tiktokcdn.com/a.mp3"
            }
        })
        .to_string();
        let media = parse_fallback(body.as_bytes()).unwrap();
        assert_eq!(media.title.as_deref(), Some("Sunset run"));
        assert_eq!(media.items.len(), 1);
        assert!(media.items[0].video);
        assert_eq!(media.items[0].ext, "mp4");
        assert!(media.items[0].url.path().ends_with("nowm.mp4"));
        // Only the watermarked one: that, rather than nothing.
        let wm = br#"{"status":true,"data":{"videoWM":"https://v16m.tiktokcdn.com/wm"}}"#;
        let media = parse_fallback(wm).unwrap();
        assert!(media.items[0].video);
        assert_eq!(media.items[0].ext, "mp4");
    }

    #[test]
    fn a_slideshow_keeps_every_photo_and_drops_unsafe_addresses() {
        let body = serde_json::json!({
            "status": true,
            "data": {
                "images": [
                    "https://p16.tiktokcdn.com/1.jpeg",
                    "http://p16.tiktokcdn.com/2.jpeg",
                    "https://127.0.0.1/3.jpeg",
                    "https://user:pw@p16.tiktokcdn.com/4.jpeg",
                    "https://p16.tiktokcdn.com/1.jpeg",
                    {"url": "https://p16.tiktokcdn.com/5.webp"},
                    7
                ],
                "video": "https://v16m.tiktokcdn.com/slideshow.mp4"
            }
        })
        .to_string();
        let media = parse_fallback(body.as_bytes()).unwrap();
        let names: Vec<&str> = media.items.iter().map(|i| i.url.path()).collect();
        assert_eq!(names, ["/1.jpeg", "/5.webp"]);
        assert!(media.items.iter().all(|i| !i.video));
        assert_eq!(media.items[1].ext, "webp");
    }

    #[test]
    fn an_instagram_carousel_is_read_in_order_and_bounded() {
        let mut data: Vec<Value> = vec![
            serde_json::json!({"url": "https://scontent.cdninstagram.com/1.jpg", "type": "image"}),
            serde_json::json!({"url": "https://scontent.cdninstagram.com/2.mp4", "type": "video"}),
        ];
        for i in 0..50 {
            data.push(
                serde_json::json!({"url": format!("https://scontent.cdninstagram.com/x{i}.jpg")}),
            );
        }
        let body = serde_json::json!({"status": true, "data": data}).to_string();
        let media = parse_fallback(body.as_bytes()).unwrap();
        assert_eq!(media.items.len(), MAX_SLIDES);
        assert!(!media.items[0].video);
        assert!(media.items[1].video);
        assert_eq!(media.items[1].ext, "mp4");
        assert_eq!(
            media.thumbnail.as_deref(),
            Some("https://scontent.cdninstagram.com/1.jpg")
        );
    }

    #[test]
    fn neoxr_answers_as_the_service_sends_them() {
        // TikTok: a video post, `photo: false`, the plain video on a download
        // host whose path names no extension.
        let tiktok = serde_json::json!({
            "creator": "x",
            "status": true,
            "data": {
                "id": "7480000000000000000",
                "caption": "a caption #tag",
                "author": {"uniqueId": "someone", "avatarLarger": "https://p16.tiktokcdn-us.com/a.jpeg"},
                "statistic": {"likes": 1},
                "music": {"cover": "https://p16.tiktokcdn-us.com/c.jpeg", "duration": 21},
                "published": "1741781376",
                "photo": false,
                "audio": "https://dl.snapcdn.app/get?token=a",
                "video": "https://dl.snapcdn.app/get?token=v",
                "videoWM": "https://v16m.tiktokcdn-us.com/x/"
            }
        })
        .to_string();
        let media = parse_fallback(tiktok.as_bytes()).unwrap();
        assert_eq!(media.title.as_deref(), Some("a caption #tag"));
        assert_eq!(media.items.len(), 1);
        assert!(media.items[0].video);
        assert_eq!(media.items[0].ext, "mp4");
        assert_eq!(media.items[0].url.query(), Some("token=v"));
        // Instagram: a list of `{type, url}` (the type is the extension).
        let ig = serde_json::json!({
            "creator": "x",
            "status": true,
            "data": [
                {"type": "mp4", "url": "https://dl.snapcdn.app/download?token=1"},
                {"type": "jpg", "url": "https://dl.snapcdn.app/download?token=2"}
            ]
        })
        .to_string();
        let media = parse_fallback(ig.as_bytes()).unwrap();
        assert_eq!(media.items.len(), 2);
        assert!(media.items[0].video);
        assert_eq!(media.items[0].ext, "mp4");
        assert!(!media.items[1].video);
        assert_eq!(media.items[1].ext, "jpg");
    }

    #[test]
    fn refusals_and_malformed_answers_find_nothing() {
        for body in [
            &br#"{"status":false,"msg":"Invalid apikey"}"#[..],
            br#"{"status":"error","data":{"video":"https://a.example/v.mp4"}}"#,
            br#"{"status":true}"#,
            br#"{"status":true,"data":[]}"#,
            br#"{"status":true,"data":{"video":"http://a.example/v.mp4"}}"#,
            br#"{"status":true,"data":42}"#,
            b"<html>nope</html>",
            b"",
        ] {
            assert_eq!(parse_fallback(body), None);
        }
        let big = vec![b' '; MAX_FALLBACK_JSON + 1];
        assert_eq!(parse_fallback(&big), None);
    }
}
