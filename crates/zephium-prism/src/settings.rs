//! Per-Space download preferences, stored as a bounded JSON document.

use serde::{Deserialize, Serialize};

/// A quality preset for one-click and picker media downloads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum VideoPreset {
    BestMp4_2160p,
    #[default]
    BestMp4_1080p,
    Mp4_720p,
    Mp4_480p,
    Mp3_320k,
    Mp3_192k,
    M4a,
}

impl VideoPreset {
    pub fn is_audio(self) -> bool {
        matches!(self, Self::Mp3_320k | Self::Mp3_192k | Self::M4a)
    }

    /// Tallest video the preset accepts.
    pub fn max_height(self) -> Option<u32> {
        match self {
            Self::BestMp4_2160p => Some(2160),
            Self::BestMp4_1080p => Some(1080),
            Self::Mp4_720p => Some(720),
            Self::Mp4_480p => Some(480),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::BestMp4_2160p => "best_mp4_2160p",
            Self::BestMp4_1080p => "best_mp4_1080p",
            Self::Mp4_720p => "mp4_720p",
            Self::Mp4_480p => "mp4_480p",
            Self::Mp3_320k => "mp3_320k",
            Self::Mp3_192k => "mp3_192k",
            Self::M4a => "m4a",
        }
    }
}

/// Download preferences of one Space.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(default)]
pub struct PrismSettings {
    /// Connections per file, `1..=32`.
    pub max_connections: u32,
    /// Downloads running at once, `1..=10`; the rest wait in the queue.
    pub max_concurrent: u32,
    /// Speed limit in KiB/s for the Space, `0` for none.
    pub speed_limit_kib: u32,
    /// Hand browser downloads to Prism.
    pub accelerate_browser_downloads: bool,
    /// Smallest browser download, in MiB, Prism takes over (`0` for all).
    pub accelerate_min_mib: u32,
    pub default_video_quality: VideoPreset,
    /// The floating Download button starts a download at once.
    pub auto_download_on_button_click: bool,
    /// Give yt-dlp this Space's cookies for the site, for private posts
    /// (Instagram, TikTok, Facebook and other sites; YouTube has its own).
    pub use_space_cookies_for_media: bool,
    /// Give yt-dlp this Space's YouTube sign-in. Off by default: signed-in
    /// requests are steered to YouTube clients that want a PO token, which
    /// breaks public videos; turn it on for private, members-only or
    /// age-restricted ones.
    pub youtube_space_cookies: bool,
    /// Show the floating Download button on videos.
    pub floating_button: bool,
    pub subtitles: bool,
    /// Ask the fallback REST API when yt-dlp cannot read a TikTok or
    /// Instagram post. Off until the person turns it on.
    pub fallback_api_enabled: bool,
    /// The fallback service's public `https` base address.
    pub fallback_api_base_url: String,
    /// Whether a key is stored for it; set by the host from the sealed key,
    /// never read from the frame.
    pub has_fallback_api_key: bool,
    /// The key, sealed by the host (DPAPI on Windows, a Keychain marker on
    /// macOS). Stored with the settings, never sent to the frame.
    #[serde(skip)]
    pub fallback_api_key_sealed: Option<String>,
}

/// The stored document's own field for the sealed key.
const SEALED_FIELD: &str = "fallback_api_key_sealed";
/// Longest sealed key kept, in bytes.
const MAX_SEALED: usize = 8 * 1024;

impl Default for PrismSettings {
    fn default() -> Self {
        Self {
            max_connections: 8,
            max_concurrent: 3,
            speed_limit_kib: 0,
            accelerate_browser_downloads: true,
            accelerate_min_mib: 8,
            default_video_quality: VideoPreset::BestMp4_1080p,
            auto_download_on_button_click: true,
            use_space_cookies_for_media: true,
            youtube_space_cookies: false,
            floating_button: true,
            subtitles: false,
            fallback_api_enabled: false,
            fallback_api_base_url: crate::fallback::DEFAULT_FALLBACK_BASE.into(),
            has_fallback_api_key: false,
            fallback_api_key_sealed: None,
        }
    }
}

impl PrismSettings {
    /// Brings every field into range.
    pub fn clamped(mut self) -> Self {
        self.max_connections = self.max_connections.clamp(1, 32);
        self.max_concurrent = self.max_concurrent.clamp(1, 10);
        self.speed_limit_kib = self.speed_limit_kib.min(10 * 1024 * 1024);
        self.accelerate_min_mib = self.accelerate_min_mib.min(100 * 1024);
        self.fallback_api_base_url = crate::fallback::fallback_base(&self.fallback_api_base_url)
            .map(|u| u.as_str().trim_end_matches('/').to_string())
            .unwrap_or_else(|| crate::fallback::DEFAULT_FALLBACK_BASE.into());
        self.fallback_api_key_sealed = self
            .fallback_api_key_sealed
            .filter(|s| !s.is_empty() && s.len() <= MAX_SEALED && s.is_ascii());
        self.has_fallback_api_key = self.fallback_api_key_sealed.is_some();
        self
    }

    /// Reads a stored document; anything unreadable falls back to defaults.
    pub fn from_stored(doc: Option<&str>) -> Self {
        let Some(value) = doc.and_then(|d| serde_json::from_str::<serde_json::Value>(d).ok())
        else {
            return Self::default().clamped();
        };
        let sealed = value
            .get(SEALED_FIELD)
            .and_then(serde_json::Value::as_str)
            .map(str::to_string);
        let mut settings = serde_json::from_value::<Self>(value).unwrap_or_default();
        settings.fallback_api_key_sealed = sealed;
        settings.clamped()
    }

    pub fn to_stored(&self) -> Option<String> {
        let settings = self.clone().clamped();
        let mut value = serde_json::to_value(&settings).ok()?;
        if let (Some(sealed), Some(doc)) =
            (&settings.fallback_api_key_sealed, value.as_object_mut())
        {
            doc.insert(SEALED_FIELD.into(), sealed.clone().into());
        }
        serde_json::to_string(&value).ok()
    }

    /// Whether yt-dlp gets this Space's sign-in for a page of `site`:
    /// YouTube by its own switch (off by default), other sites by the
    /// general one (on by default, as their posts often need it).
    pub fn space_cookies_for(&self, site: crate::policy::MediaSite) -> bool {
        match site {
            crate::policy::MediaSite::Youtube => self.youtube_space_cookies,
            _ => self.use_space_cookies_for_media,
        }
    }

    /// Remembers the picker's sign-in choice for pages of `site`.
    pub fn set_space_cookies_for(&mut self, site: crate::policy::MediaSite, enabled: bool) {
        match site {
            crate::policy::MediaSite::Youtube => self.youtube_space_cookies = enabled,
            _ => self.use_space_cookies_for_media = enabled,
        }
    }

    pub fn speed_limit_bytes(&self) -> u64 {
        u64::from(self.speed_limit_kib) * 1024
    }

    pub fn accelerate_min_bytes(&self) -> u64 {
        u64::from(self.accelerate_min_mib) * 1024 * 1024
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stored_settings_round_trip_and_clamp() {
        let s = PrismSettings {
            max_connections: 99,
            max_concurrent: 0,
            ..PrismSettings::default()
        };
        let stored = s.to_stored().unwrap();
        let back = PrismSettings::from_stored(Some(&stored));
        assert_eq!(back.max_connections, 32);
        assert_eq!(back.max_concurrent, 1);
        assert_eq!(
            PrismSettings::from_stored(Some("{garbage")),
            PrismSettings::default()
        );
        assert_eq!(PrismSettings::from_stored(None).max_connections, 8);
        let partial = PrismSettings::from_stored(Some("{\"floating_button\":false}"));
        assert!(!partial.floating_button);
        assert_eq!(partial.default_video_quality, VideoPreset::BestMp4_1080p);
    }

    #[test]
    fn the_sealed_fallback_key_is_stored_but_never_serialized_for_the_frame() {
        let s = PrismSettings {
            fallback_api_enabled: true,
            fallback_api_base_url: "https://api.example/v1/".into(),
            fallback_api_key_sealed: Some("c2VhbGVk".into()),
            ..PrismSettings::default()
        };
        let stored = s.to_stored().unwrap();
        assert!(stored.contains("c2VhbGVk"));
        let back = PrismSettings::from_stored(Some(&stored));
        assert_eq!(back.fallback_api_key_sealed.as_deref(), Some("c2VhbGVk"));
        assert!(back.has_fallback_api_key);
        assert!(back.fallback_api_enabled);
        assert_eq!(back.fallback_api_base_url, "https://api.example/v1");
        // What the frame receives.
        let shown = serde_json::to_string(&back).unwrap();
        assert!(!shown.contains("c2VhbGVk"));
        assert!(shown.contains("\"has_fallback_api_key\":true"));
        // The frame cannot claim a key or plant a sealed one.
        let forged: PrismSettings = serde_json::from_str(
            "{\"has_fallback_api_key\":true,\"fallback_api_key_sealed\":\"x\"}",
        )
        .unwrap();
        assert_eq!(forged.fallback_api_key_sealed, None);
        assert!(!forged.clamped().has_fallback_api_key);
    }

    #[test]
    fn the_fallback_is_off_by_default_and_its_base_must_be_public_https() {
        let s = PrismSettings::default();
        assert!(!s.fallback_api_enabled);
        assert!(!s.has_fallback_api_key);
        assert_eq!(s.fallback_api_base_url, "https://api.neoxr.eu");
        for bad in [
            "http://api.neoxr.eu",
            "https://127.0.0.1",
            "https://a:b@x.example",
            "x",
        ] {
            let s = PrismSettings {
                fallback_api_base_url: bad.into(),
                ..PrismSettings::default()
            }
            .clamped();
            assert_eq!(s.fallback_api_base_url, "https://api.neoxr.eu", "{bad}");
        }
    }

    #[test]
    fn settings_saved_before_youtube_sign_in_keep_it_off() {
        let old = PrismSettings::from_stored(Some(
            "{\"use_space_cookies_for_media\":true,\"floating_button\":true}",
        ));
        assert!(!old.youtube_space_cookies);
        assert!(old.use_space_cookies_for_media);
        let d = PrismSettings::default();
        assert!(!d.youtube_space_cookies && d.floating_button);
        use crate::policy::MediaSite;
        assert!(!d.space_cookies_for(MediaSite::Youtube));
        for site in [MediaSite::Instagram, MediaSite::Tiktok, MediaSite::Facebook] {
            assert!(d.space_cookies_for(site), "{site:?}");
        }
        let mut s = d.clone();
        s.set_space_cookies_for(MediaSite::Youtube, true);
        assert!(s.space_cookies_for(MediaSite::Youtube) && s.use_space_cookies_for_media);
        s.set_space_cookies_for(MediaSite::Instagram, false);
        assert!(s.youtube_space_cookies && !s.space_cookies_for(MediaSite::Tiktok));
    }
}
