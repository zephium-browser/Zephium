//! Admission policy for Prism work: which URLs may be fetched, which names
//! may be written, and which site a media URL belongs to.

use url::Url;

/// Why a URL was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum UrlRefusal {
    #[error("the address is not a valid URL")]
    Malformed,
    #[error("only http and https addresses can be downloaded")]
    Scheme,
    #[error("addresses with embedded credentials are refused")]
    Credentials,
    #[error("the address is too long")]
    TooLong,
}

/// Longest URL accepted, in bytes.
pub const MAX_URL_BYTES: usize = 4_096;

/// Parses `raw` as an `http`/`https` URL with a host and no embedded
/// credentials. Every Prism entry point (file, media probe, media download)
/// goes through here, so a URL handed to yt-dlp can never begin with `-`.
pub fn validate_url(raw: &str) -> Result<Url, UrlRefusal> {
    let raw = raw.trim();
    if raw.len() > MAX_URL_BYTES {
        return Err(UrlRefusal::TooLong);
    }
    let url = Url::parse(raw).map_err(|_| UrlRefusal::Malformed)?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err(UrlRefusal::Scheme);
    }
    if url.host_str().is_none_or(str::is_empty) {
        return Err(UrlRefusal::Malformed);
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(UrlRefusal::Credentials);
    }
    Ok(url)
}

/// A file name safe to create in a download folder: no directory parts,
/// no reserved or control characters, no Windows device names.
pub fn safe_file_name(name: &str) -> String {
    prism_engine::filename::sanitize(name)
}

/// Sites the media grabber knows by name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum MediaSite {
    Youtube,
    Tiktok,
    Instagram,
    Facebook,
    Video,
}

impl MediaSite {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Youtube => "youtube",
            Self::Tiktok => "tiktok",
            Self::Instagram => "instagram",
            Self::Facebook => "facebook",
            Self::Video => "video",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        Some(match value {
            "youtube" => Self::Youtube,
            "tiktok" => Self::Tiktok,
            "instagram" => Self::Instagram,
            "facebook" => Self::Facebook,
            "video" => Self::Video,
            _ => return None,
        })
    }
}

fn host_is(host: &str, domain: &str) -> bool {
    host == domain || host.ends_with(&format!(".{domain}"))
}

/// The named site `url` belongs to, or `Video` for any other page.
pub fn media_site(url: &Url) -> MediaSite {
    let host = url.host_str().unwrap_or_default().to_ascii_lowercase();
    if host_is(&host, "youtube.com") || host == "youtu.be" || host_is(&host, "youtube-nocookie.com")
    {
        MediaSite::Youtube
    } else if host_is(&host, "tiktok.com") {
        MediaSite::Tiktok
    } else if host_is(&host, "instagram.com") {
        MediaSite::Instagram
    } else if host_is(&host, "facebook.com") || host == "fb.watch" {
        MediaSite::Facebook
    } else {
        MediaSite::Video
    }
}

/// A TikTok photo post (`/@handle/photo/<id>` or `/photo/<id>`): a
/// slideshow yt-dlp cannot read. Its photos come from the page itself, or
/// from the fallback API.
pub fn tiktok_photo_post(url: &Url) -> bool {
    if media_site(url) != MediaSite::Tiktok {
        return false;
    }
    let Some(mut parts) = url.path_segments() else {
        return false;
    };
    let first = parts.next().unwrap_or_default();
    let kind = if first.starts_with('@') {
        parts.next().unwrap_or_default()
    } else {
        first
    };
    let id = parts.next().unwrap_or_default();
    kind == "photo" && (6..=25).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_digit())
}

/// The yt-dlp arguments that end every command: the URL as a positional
/// argument after `--`, so it can never be read as an option.
pub fn positional_url_args(url: &Url) -> [String; 2] {
    ["--".to_string(), url.as_str().to_string()]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_plain_web_urls_are_admitted() {
        assert!(validate_url("https://example.com/a.zip").is_ok());
        assert!(validate_url(" http://example.com ").is_ok());
        for (raw, why) in [
            ("file:///C:/Windows/win.ini", UrlRefusal::Scheme),
            ("javascript:alert(1)", UrlRefusal::Scheme),
            ("ftp://example.com/a", UrlRefusal::Scheme),
            ("--exec=calc.exe", UrlRefusal::Malformed),
            ("-o x https://e.com", UrlRefusal::Malformed),
            ("https://user:pw@example.com/", UrlRefusal::Credentials),
            ("not a url", UrlRefusal::Malformed),
        ] {
            assert_eq!(validate_url(raw), Err(why), "{raw}");
        }
        let long = format!("https://e.com/{}", "a".repeat(MAX_URL_BYTES));
        assert_eq!(validate_url(&long), Err(UrlRefusal::TooLong));
    }

    #[test]
    fn admitted_urls_never_look_like_options() {
        let url = validate_url("https://e.com/--exec").unwrap();
        let args = positional_url_args(&url);
        assert_eq!(args[0], "--");
        assert!(!args[1].starts_with('-'));
    }

    #[test]
    fn file_names_cannot_escape_or_name_devices() {
        assert_eq!(safe_file_name("../../etc/passwd"), "passwd");
        assert_eq!(safe_file_name("..\\..\\boot.ini"), "boot.ini");
        assert_eq!(safe_file_name("CON"), "_CON");
        assert_eq!(safe_file_name("nul.txt"), "_nul.txt");
        assert_eq!(safe_file_name("COM1.log"), "_COM1.log");
        assert_eq!(safe_file_name("a\u{0007}b\nc.mp4"), "a_b_c.mp4");
        assert!(!safe_file_name("x:y?.txt").contains([':', '?']));
    }

    #[test]
    fn sites_are_recognized_by_registrable_domain() {
        let site = |s: &str| media_site(&Url::parse(s).unwrap());
        assert_eq!(
            site("https://www.youtube.com/watch?v=x"),
            MediaSite::Youtube
        );
        assert_eq!(site("https://youtu.be/x"), MediaSite::Youtube);
        assert_eq!(site("https://m.tiktok.com/@a/video/1"), MediaSite::Tiktok);
        assert_eq!(
            site("https://www.instagram.com/reel/x/"),
            MediaSite::Instagram
        );
        assert_eq!(
            site("https://web.facebook.com/watch?v=1"),
            MediaSite::Facebook
        );
        assert_eq!(site("https://notyoutube.com/x"), MediaSite::Video);
        assert_eq!(site("https://youtube.com.evil.example/x"), MediaSite::Video);
    }

    #[test]
    fn tiktok_photo_posts_are_told_from_videos() {
        let photo = |s: &str| tiktok_photo_post(&Url::parse(s).unwrap());
        assert!(photo(
            "https://www.tiktok.com/@maartenfaez/photo/7692396581202513160"
        ));
        assert!(photo(
            "https://www.tiktok.com/photo/7692396581202513160?lang=en"
        ));
        assert!(photo(
            "https://m.tiktok.com/@a.b_c/photo/7692396581202513160/"
        ));
        assert!(!photo(
            "https://www.tiktok.com/@a/video/7692396581202513160"
        ));
        assert!(!photo("https://www.tiktok.com/@a/photo/notanid"));
        assert!(!photo("https://www.tiktok.com/@a/photo/"));
        assert!(!photo("https://www.tiktok.com/search?q=photo"));
        assert!(!photo("https://evil.example/@a/photo/7692396581202513160"));
    }
}
