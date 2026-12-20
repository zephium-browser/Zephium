//! Zephium's adapter for the vendored Prism download engine (`prism-engine`)
//! and video backend (`prism-video`). Jobs, checkpoints and preferences are
//! kept per Space isolation identity (`storage_profile`) in Zephium's own
//! SQLite store; Prism's own core, database and torrent support are not used.

pub mod fallback;
pub mod manager;
pub mod media;
pub mod policy;
pub mod proxy;
pub mod settings;
pub mod store;
pub mod thumbnail;
pub mod updates;
pub mod view;

pub use fallback::{
    clean_key as clean_fallback_key, fallback_base, fallback_site, fallback_triggers,
    FallbackError, FallbackHook, FallbackItem, FallbackMedia, FallbackRequest,
    DEFAULT_FALLBACK_BASE,
};
pub use manager::{FileStart, PrismManager, PrismRefusal, ProgressSink};
pub use media::{
    clean_user_agent, slide_file_name, MediaChoiceView, MediaProbeView, MediaRefusal, MediaStart,
    PostMedia, PostSlide, ProbeFailure, ToolInstallPhase, ToolInstallProgress, ToolView, ToolsView,
    MAX_SLIDES, TIKTOK_PHOTO_DETAIL,
};
pub use policy::{
    media_site, safe_file_name, tiktok_photo_post, validate_url, MediaSite, UrlRefusal,
};
pub use proxy::{PrismProxy, PrismProxyMode, ProxyResolver};
pub use settings::{PrismSettings, VideoPreset};
pub use store::{MemoryStore, PrismStorePort};
pub use updates::{ToolChoice, UpstreamStatus, PINNED_PRISM_COMMIT, PINNED_PRISM_VERSION};
pub use url::Url;
pub use view::{
    PrismErrorCode, PrismJobKind, PrismJobView, PrismSegmentStatus, PrismSegmentView, PrismStatus,
};
