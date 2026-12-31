use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use crate::blocker::{ContentPolicyGeneration, ContentRuleApplyFailure, ContentRules};
use crate::extensions::{
    ExtensionBrowserRequest, ExtensionBrowserRequestId, ExtensionBrowserRequestSettlement,
    ExtensionBrowserSurface,
};
use crate::geometry::Rect;
use crate::ids::{ExtensionInstallId, ItemId, ProfileId, ScriptId, UserscriptId, WindowId};
use crate::injection::MatchSet;
pub use crate::permissions::PagePermissionKind as PermissionKind;
use crate::permissions::{
    PagePermissionRequest, PagePermissionRequestId, PagePermissionRequestSettlement,
};
use crate::runtime_security::RuntimeSecurityAdvisories;
use crate::split::Pane;

/// The privileged surface whose cut is being raised or released.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum ChromePurpose {
    ToolPanel,
    Sheet,
}

/// OS memory pressure, independent of tab count or process RSS estimates.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MemoryPressure {
    #[default]
    Normal,
    Warning,
    Critical,
}

/// Only WebKit camera and microphone are native observations. Track
/// reports never establish permission or prove that a device is off.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CaptureDeviceState {
    #[default]
    None,
    Active,
    Muted,
    Unknown,
    Unverified,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CaptureDevice {
    Camera,
    Microphone,
    Screen,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MediaCaptureState {
    pub camera: CaptureDeviceState,
    pub microphone: CaptureDeviceState,
    pub screen: CaptureDeviceState,
    /// Trusted external ends for camera and microphone respectively. A
    /// reason for a missing sign only, never evidence for a Stop.
    pub interrupted: [bool; 2],
    /// Advances only when a Stop is accounted for in this document. The
    /// window can receive a new capture before it draws the intervening end.
    pub stop_generation: u16,
}

impl MediaCaptureState {
    pub fn is_capturing(self) -> bool {
        self.camera != CaptureDeviceState::None
            || self.microphone != CaptureDeviceState::None
            || self.screen != CaptureDeviceState::None
    }
}

/// A prepared extension package the user has consented to run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WebExtensionLoad {
    pub install: ExtensionInstallId,
    /// The Chrome Web Store ID, which is also the extension's origin.
    pub extension_id: String,
    pub root: std::path::PathBuf,
    pub permissions: Vec<String>,
    /// Explicit original native-app grant bound to authenticated package provenance.
    pub external_native_messaging: bool,
    /// The authenticated package may ask for native-app access it declares
    /// optional; the person answers at run time.
    pub native_messaging_grantable: bool,
    pub match_patterns: Vec<String>,
    /// Set when the package changed since WebKit last ran it, so its
    /// background runs once and WebKit relearns what it listens for.
    pub start_background: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WebExtensionLoaded {
    pub name: String,
    pub version: String,
}

/// Which engine data partition a view lives in. Every persistent profile gets
/// its own engine store; incognito is ephemeral and never intentionally
/// persists browsing data. Within one engine process a `ProfileId` is
/// permanently bound to either the durable class (`Default`/`Persistent`) or
/// `Ephemeral`; callers must mint a new id instead of changing that class.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Partition {
    Default(ProfileId),
    Persistent(ProfileId),
    Ephemeral(ProfileId),
}

impl Partition {
    pub fn profile(self) -> ProfileId {
        match self {
            Partition::Default(p) | Partition::Persistent(p) | Partition::Ephemeral(p) => p,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ContentScope {
    Global,
    Profile(ProfileId),
}

/// Native security principal for one isolated script world.
///
/// The variant is part of the identity: a userscript and extension can never
/// alias merely because their persistent ids happen to contain equal bytes.
/// `UserscriptId` is the durable catalog-row identity and
/// `ExtensionInstallId` is the durable per-profile installation identity;
/// source/package updates retain those ids, while delete-and-reinstall must
/// mint a new domain id. [`ScriptId`] remains owner-local registration state
/// and must never be promoted into a security principal.
/// Native adapters derive world and handler names from this value and must
/// never accept a principal supplied by page JavaScript.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ScriptPrincipal {
    Userscript(UserscriptId),
    Extension(ExtensionInstallId),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ScriptOwner {
    Builtin,
    Principal(ScriptPrincipal),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum World {
    Page,
    Isolated(ScriptPrincipal),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RunAt {
    DocumentStart,
    DocumentEnd,
    DocumentIdle,
}

/// Exact process-local identity for one desired user-content generation.
/// Values never wrap: exhausted owners must restart instead of risking a late
/// native callback being accepted as a newer replacement.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct UserContentGeneration(u64);

impl UserContentGeneration {
    pub const fn new(value: u64) -> Option<Self> {
        if value == 0 {
            None
        } else {
            Some(Self(value))
        }
    }

    pub const fn get(self) -> u64 {
        self.0
    }

    pub const fn next(self) -> Option<Self> {
        match self.0.checked_add(1) {
            Some(value) => Some(Self(value)),
            None => None,
        }
    }
}

/// What the engine can truthfully establish at its synchronous call boundary.
///
/// `Scheduled` is deliberately not a claim that WebKit/WebView2 applied the
/// action, navigated, or produced a renderer result. It proves that the exact,
/// lifecycle-checked task was admitted to the owning native UI event loop. A
/// task can still be invalidated by an ordered close before that queue runs.
///
/// Some platforms have a second bounded host queue because a native engine
/// can pump the event loop re-entrantly. Refusal at that later boundary is not
/// silently treated as success: the backend terminally revokes content
/// authority and invokes its mandatory fatal callback.
#[must_use]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeDispatch {
    Scheduled,
    Rejected,
    Unsupported,
}

/// Opaque identity for one native main-frame navigation presentation.
///
/// The browser shell may return this token only to [`Engine::present_navigation`].
/// URLs are deliberately not identities: redirects and overlapping loads can
/// otherwise reveal content before chrome has attributed the exact commit.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct NavigationPresentationId(u64);

impl NavigationPresentationId {
    /// Native adapters mint non-wrapping identities from their own exact
    /// navigation epochs. Callers must treat the value as opaque.
    pub const fn from_raw(value: u64) -> Self {
        Self(value)
    }

    pub const fn into_raw(self) -> u64 {
        self.0
    }
}

pub struct TabRestoreCover {
    pub url: String,
    pub title: String,
    pub favicon: Option<Vec<u8>>,
    pub preview: Option<Vec<u8>>,
}

#[derive(Clone)]
pub struct TabPreviewTarget {
    pub scroll_y: i32,
    pub window: WindowId,
    pub id: ItemId,
    pub url: String,
    pub navigation: Option<NavigationPresentationId>,
    pub timing: TabPreviewTiming,
}

/// What a page shows just before its frame is taken for the desk: where it
/// is scrolled, and whether a consent banner, a dialog or a check covers it,
/// so its picture would show that instead of the page.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PageFrameRead {
    pub scroll: Option<i32>,
    pub veiled: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TabPreviewTiming {
    BeforeLayout,
    AfterLayout,
    Background,
}

impl NativeDispatch {
    pub fn from_scheduled(scheduled: bool) -> Self {
        if scheduled {
            Self::Scheduled
        } else {
            Self::Rejected
        }
    }
}

/// Result of permanently retiring an engine profile and erasing the native
/// web engine data it owned.
///
/// `Verified` is deliberately narrow: the engine has released every native
/// view/context it knows for the profile and proved its engine-owned data
/// store absent (or empty for an ephemeral native store). It does not include
/// Zephium's SQLite/session data; callers must coordinate that separate store
/// transaction before removing a profile from the registry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProfileDataErasureOutcome {
    /// Native work settled and the scoped engine data was proven absent.
    Verified,
    /// The native attempt reached a terminal failure, including refusal to
    /// dispatch it. A retry may be admitted, but the synchronous retirement
    /// gate remains permanent and this outcome is never proof that existing
    /// native references closed or that their data was deleted. A dispatcher
    /// refusal is terminal for continued browsing and requires process exit
    /// unless a later attempt reaches `Verified`.
    Failed,
    /// The caller's bounded wait elapsed. This is not native cancellation or
    /// settlement; the in-process attempt remains active until a later native
    /// terminal callback, so an immediate retry must be rejected. Existing
    /// native references and data are unproven; continued browsing is unsafe
    /// and the coordinator must drive verified teardown or process exit.
    TimedOut,
}

/// One pipeline for everything injected into content: cosmetic CSS, Boosts,
/// userscripts, adblock cosmetics and a future extensions layer.
pub const MAX_USER_SCRIPTS_PER_SCOPE: usize = 256;
/// The most one site's look may weigh, everything on it together.
pub const MAX_PAGE_STYLE_BYTES: usize = 16 * 1024;
pub const MAX_USER_STYLES_PER_SCOPE: usize = 256;
pub const MAX_USER_SCRIPTS_PER_OWNER: usize = 64;
pub const MAX_USER_STYLES_PER_OWNER: usize = 64;
pub const MAX_USER_SCRIPT_BYTES: usize = 2 * 1024 * 1024;
// JSON escaping can expand one CSS byte to six source bytes before the
// document-start wrapper is installed. Keep the worst-case generated script
// below MAX_USER_SCRIPT_BYTES without needing an unbounded second pass.
pub const MAX_USER_STYLE_BYTES: usize = 256 * 1024;
pub const MAX_USER_CONTENT_BYTES_PER_SCOPE: usize = 16 * 1024 * 1024;
pub const MAX_USER_CONTENT_BYTES_PER_OWNER: usize = 4 * 1024 * 1024;
pub const MAX_USER_CONTENT_RETAINED_BYTES_PER_OWNER: usize = 16 * 1024 * 1024;
pub const MAX_USER_CONTENT_RETAINED_BYTES_PER_SCOPE: usize = 32 * 1024 * 1024;
pub const MAX_USER_CONTENT_RETAINED_BYTES_PROCESS: usize = 64 * 1024 * 1024;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UserContent {
    pub scripts: Vec<UserScript>,
    pub styles: Vec<UserStyle>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UserScript {
    pub id: ScriptId,
    pub owner: ScriptOwner,
    pub source: Arc<str>,
    pub world: World,
    pub matches: MatchSet,
    pub run_at: RunAt,
    pub all_frames: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UserStyle {
    pub id: ScriptId,
    pub owner: ScriptOwner,
    pub css: Arc<str>,
    pub matches: MatchSet,
    pub all_frames: bool,
}

/// Stable registration identity. Script ids are owner-local, so native diff
/// maps must retain both fields when global/profile sets are composed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct UserScriptKey {
    pub owner: ScriptOwner,
    pub id: ScriptId,
}

impl UserScript {
    pub const fn key(&self) -> UserScriptKey {
        UserScriptKey {
            owner: self.owner,
            id: self.id,
        }
    }
}

impl UserStyle {
    pub const fn key(&self) -> UserScriptKey {
        UserScriptKey {
            owner: self.owner,
            id: self.id,
        }
    }
}

fn user_script_retained_budget_bytes(script: &UserScript) -> Option<usize> {
    script
        .source
        .len()
        .checked_add(script.matches.retained_budget_bytes())?
        .checked_add(256)
}

fn user_style_retained_budget_bytes(style: &UserStyle) -> Option<usize> {
    // JSON string escaping is at most six ASCII bytes per UTF-8 input byte
    // for the control characters that expand the most. Charge the cached
    // wrapper before it is materialized in the host.
    style
        .css
        .len()
        .checked_mul(6)?
        .checked_add(512)?
        .checked_add(style.matches.retained_budget_bytes())?
        .checked_add(256)
}

impl UserContent {
    /// Conservative process-memory charge used by both synchronous dispatch
    /// admission and the host's retained-registry budget.
    pub fn retained_budget_bytes(&self) -> Option<usize> {
        self.scripts
            .iter()
            .map(user_script_retained_budget_bytes)
            .chain(self.styles.iter().map(user_style_retained_budget_bytes))
            .try_fold(0_usize, |total, bytes| total.checked_add(bytes?))
    }

    /// Validates allocation and principal invariants before content reaches a
    /// native adapter. The returned refusal list is bounded by the already
    /// checked script/style count limits.
    pub fn validate(&self) -> Result<(), UserContentApplyFailure> {
        if self.scripts.len() > MAX_USER_SCRIPTS_PER_SCOPE {
            return Err(UserContentApplyFailure::TooManyScripts);
        }
        if self.styles.len() > MAX_USER_STYLES_PER_SCOPE {
            return Err(UserContentApplyFailure::TooManyStyles);
        }

        #[derive(Default)]
        struct OwnerUsage {
            scripts: usize,
            styles: usize,
            source_bytes: usize,
            retained_bytes: usize,
        }

        let mut total_bytes = 0_usize;
        let mut retained_bytes = 0_usize;
        let mut owner_usage = HashMap::<ScriptOwner, OwnerUsage>::new();
        let mut ids = HashSet::with_capacity(self.scripts.len() + self.styles.len());
        let mut refusals = Vec::new();
        for script in &self.scripts {
            total_bytes = total_bytes
                .checked_add(script.source.len())
                .ok_or(UserContentApplyFailure::TotalSourceTooLarge)?;
            let registration_bytes = user_script_retained_budget_bytes(script)
                .ok_or(UserContentApplyFailure::TotalRetainedTooLarge)?;
            retained_bytes = retained_bytes
                .checked_add(registration_bytes)
                .ok_or(UserContentApplyFailure::TotalRetainedTooLarge)?;
            let usage = owner_usage.entry(script.owner).or_default();
            usage.scripts = usage.scripts.saturating_add(1);
            usage.source_bytes = usage
                .source_bytes
                .checked_add(script.source.len())
                .ok_or(UserContentApplyFailure::OwnerBudgetExceeded)?;
            usage.retained_bytes = usage
                .retained_bytes
                .checked_add(registration_bytes)
                .ok_or(UserContentApplyFailure::OwnerBudgetExceeded)?;
            if script.source.is_empty() {
                refusals.push(UserScriptRefusal {
                    registration: script.key(),
                    reason: UserScriptRefusalReason::EmptySource,
                });
            } else if script.source.len() > MAX_USER_SCRIPT_BYTES {
                refusals.push(UserScriptRefusal {
                    registration: script.key(),
                    reason: UserScriptRefusalReason::SourceTooLarge,
                });
            } else if script.source.as_bytes().contains(&0) {
                // WebKitGTK consumes NUL-terminated UTF-8 and would otherwise
                // install only the caller-controlled prefix. Keep the core
                // contract identical on every platform instead of relying on
                // an adapter-specific conversion failure.
                refusals.push(UserScriptRefusal {
                    registration: script.key(),
                    reason: UserScriptRefusalReason::EmbeddedNul,
                });
            }
            let owner_matches_world = matches!(
                (script.owner, script.world),
                (ScriptOwner::Builtin, World::Page)
            ) || matches!(
                (script.owner, script.world),
                (ScriptOwner::Principal(owner), World::Isolated(world)) if owner == world
            );
            if !owner_matches_world {
                refusals.push(UserScriptRefusal {
                    registration: script.key(),
                    reason: UserScriptRefusalReason::OwnerWorldMismatch,
                });
            }
            if !ids.insert(script.key()) {
                refusals.push(UserScriptRefusal {
                    registration: script.key(),
                    reason: UserScriptRefusalReason::DuplicateId,
                });
            }
        }
        for style in &self.styles {
            total_bytes = total_bytes
                .checked_add(style.css.len())
                .ok_or(UserContentApplyFailure::TotalSourceTooLarge)?;
            let registration_bytes = user_style_retained_budget_bytes(style)
                .ok_or(UserContentApplyFailure::TotalRetainedTooLarge)?;
            retained_bytes = retained_bytes
                .checked_add(registration_bytes)
                .ok_or(UserContentApplyFailure::TotalRetainedTooLarge)?;
            let usage = owner_usage.entry(style.owner).or_default();
            usage.styles = usage.styles.saturating_add(1);
            usage.source_bytes = usage
                .source_bytes
                .checked_add(style.css.len())
                .ok_or(UserContentApplyFailure::OwnerBudgetExceeded)?;
            usage.retained_bytes = usage
                .retained_bytes
                .checked_add(registration_bytes)
                .ok_or(UserContentApplyFailure::OwnerBudgetExceeded)?;
            if style.css.is_empty() {
                refusals.push(UserScriptRefusal {
                    registration: style.key(),
                    reason: UserScriptRefusalReason::EmptySource,
                });
            } else if style.css.len() > MAX_USER_STYLE_BYTES {
                refusals.push(UserScriptRefusal {
                    registration: style.key(),
                    reason: UserScriptRefusalReason::SourceTooLarge,
                });
            } else if style.css.as_bytes().contains(&0) {
                refusals.push(UserScriptRefusal {
                    registration: style.key(),
                    reason: UserScriptRefusalReason::EmbeddedNul,
                });
            }
            if !ids.insert(style.key()) {
                refusals.push(UserScriptRefusal {
                    registration: style.key(),
                    reason: UserScriptRefusalReason::DuplicateId,
                });
            }
        }
        if total_bytes > MAX_USER_CONTENT_BYTES_PER_SCOPE {
            return Err(UserContentApplyFailure::TotalSourceTooLarge);
        }
        if retained_bytes > MAX_USER_CONTENT_RETAINED_BYTES_PER_SCOPE {
            return Err(UserContentApplyFailure::TotalRetainedTooLarge);
        }
        if owner_usage.values().any(|usage| {
            usage.scripts > MAX_USER_SCRIPTS_PER_OWNER
                || usage.styles > MAX_USER_STYLES_PER_OWNER
                || usage.source_bytes > MAX_USER_CONTENT_BYTES_PER_OWNER
                || usage.retained_bytes > MAX_USER_CONTENT_RETAINED_BYTES_PER_OWNER
        }) {
            return Err(UserContentApplyFailure::OwnerBudgetExceeded);
        }
        if refusals.is_empty() {
            Ok(())
        } else {
            Err(UserContentApplyFailure::Scripts(refusals))
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum UserScriptRefusalReason {
    EmptySource,
    SourceTooLarge,
    EmbeddedNul,
    OwnerWorldMismatch,
    DuplicateId,
    UnsupportedWorld,
    UnsupportedRunAt,
    UnsupportedFrameTarget,
    UnsupportedMatchSet,
    HostOnlyOwner,
    InvalidScope,
    ProtectedRegistration,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct UserScriptRefusal {
    pub registration: UserScriptKey,
    pub reason: UserScriptRefusalReason,
}

/// Stable, bounded failure classes for one atomic user-content replacement.
/// Native/parser strings and injected source are intentionally absent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UserContentApplyFailure {
    StaleGeneration,
    TooManyScripts,
    TooManyStyles,
    TooManyScopes,
    ReservedScope,
    TotalSourceTooLarge,
    TotalRetainedTooLarge,
    OwnerBudgetExceeded,
    ProcessBudgetExceeded,
    Scripts(Vec<UserScriptRefusal>),
    NativeInstallation,
    NativeCleanup,
    UnsupportedPlatform,
}

/// Terminal native state for one desired user-content generation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UserContentSettlement {
    Applied {
        generation: UserContentGeneration,
    },
    Retained {
        generation: UserContentGeneration,
        failure: UserContentApplyFailure,
    },
    Unavailable {
        failure: UserContentApplyFailure,
    },
}

/// Longest text one find may search for.
pub const MAX_FIND_QUERY_BYTES: usize = 1024;
/// Matches an engine counts before it stops.
pub const MAX_FIND_MATCHES: u32 = 1000;

/// A find in the page. Repeating the same `query` steps to the next match
/// (or the previous one when `forward` is false); a different query starts a
/// new search.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FindRequest {
    pub query: String,
    pub forward: bool,
}

/// The browser's own install button on a Chrome Web Store listing, shown in
/// the page where the store's "Add to Chrome" is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoreButton {
    /// The listing's extension ID; the page shows the button only there.
    pub extension: String,
    pub state: StoreButtonState,
    pub label: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StoreButtonState {
    Add,
    Adding,
    Remove,
}

pub const MAX_STORE_BUTTON_LABEL_CHARS: usize = 200;

/// A resolved keyboard shortcut for platforms where the engine must
/// intercept keys natively (WebView2 AcceleratorKeyPressed).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shortcut {
    pub id: String,
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    pub key: u32,
}

impl Shortcut {
    /// Exact bindings take precedence over conventional Windows zoom keys.
    pub fn match_windows(
        shortcuts: &[Self],
        key: u32,
        ctrl: bool,
        shift: bool,
        alt: bool,
    ) -> Option<&Self> {
        shortcuts
            .iter()
            .find(|s| s.key == key && s.ctrl == ctrl && s.shift == shift && s.alt == alt)
            .or_else(|| {
                if !ctrl || alt {
                    return None;
                }
                // VK_OEM_PLUS with Shift, VK_ADD and VK_SUBTRACT.
                let (id, bound_key) = match (key, shift) {
                    (0xBB, true) | (0x6B, false) => ("zoom.in", 0xBB),
                    (0x6D, false) => ("zoom.out", 0xBD),
                    _ => return None,
                };
                shortcuts
                    .iter()
                    .find(|s| s.id == id && s.ctrl && !s.shift && !s.alt && s.key == bound_key)
            })
    }
}

#[cfg(test)]
mod shortcut_matching_tests {
    use super::Shortcut;

    fn binding(id: &str, key: u32, shift: bool) -> Shortcut {
        Shortcut {
            id: id.into(),
            key,
            ctrl: true,
            shift,
            alt: false,
        }
    }

    #[test]
    fn windows_zoom_accepts_shifted_plus_and_keypad_keys() {
        let shortcuts = [
            binding("zoom.in", 0xBB, false),
            binding("zoom.out", 0xBD, false),
        ];
        for (key, shift, id) in [
            (0xBB, false, "zoom.in"),
            (0xBB, true, "zoom.in"),
            (0x6B, false, "zoom.in"),
            (0x6D, false, "zoom.out"),
        ] {
            assert_eq!(
                Shortcut::match_windows(&shortcuts, key, true, shift, false).map(|s| s.id.as_str()),
                Some(id)
            );
            assert!(Shortcut::match_windows(&shortcuts, key, false, shift, false).is_none());
            assert!(Shortcut::match_windows(&shortcuts, key, true, shift, true).is_none());
        }
    }

    #[test]
    fn exact_bindings_win_and_rebound_or_disabled_zoom_has_no_alias() {
        let shortcuts = [
            binding("zoom.in", 0xBB, false),
            binding("tab.new", 0xBB, true),
            binding("tab.close", 0x6B, false),
        ];
        assert_eq!(
            Shortcut::match_windows(&shortcuts, 0xBB, true, true, false)
                .unwrap()
                .id,
            "tab.new"
        );
        assert_eq!(
            Shortcut::match_windows(&shortcuts, 0x6B, true, false, false)
                .unwrap()
                .id,
            "tab.close"
        );
        assert!(Shortcut::match_windows(
            &[binding("zoom.in", 0x4A, false)],
            0x6B,
            true,
            false,
            false
        )
        .is_none());
        assert!(Shortcut::match_windows(&[], 0xBB, true, true, false).is_none());
    }
}

/// How a content layout that follows a deliberate change of the window's
/// shape is carried out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StageMotion {
    /// The content keeps its size for the journey and slides to its new
    /// place, so a page is laid out at most once.
    Slide,
    /// The content was hidden behind a browser page and returns to view.
    Arrive,
}

/// A tab dragged over a pane's edge, shown before it is dropped: the pane's
/// page slides aside by `shift` without being resized and the tint marks where
/// the new pane will stand. Rects are relative to the content region; nothing
/// is laid out until the drop.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DropPreview {
    pub tab: ItemId,
    pub zone: Rect,
    pub shift: (f64, f64),
}

/// Where page content goes when it enters element fullscreen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FullscreenPresentation {
    /// The engine moves the page into a fullscreen window of its own (WebKit
    /// on macOS). Browser layout stays as it is.
    OwnWindow,
    /// The page fills its own view only (WebView2). The browser makes its
    /// window fullscreen and lays that one view over the whole of it.
    FillHostWindow,
}

/// Exactly-once completion ownership for a per-profile native site snapshot.
/// Dropping a refused or shutdown task reports failure rather than stranding
/// an accepted caller. It carries no page data or native handles.
pub struct BlockerSiteCompletion(Option<Box<dyn FnOnce(bool) + Send>>);

impl BlockerSiteCompletion {
    pub fn new(done: impl FnOnce(bool) + Send + 'static) -> Self {
        Self(Some(Box::new(done)))
    }
    pub fn finish(mut self, applied: bool) {
        if let Some(done) = self.0.take() {
            done(applied);
        }
    }
}

impl Drop for BlockerSiteCompletion {
    fn drop(&mut self) {
        if let Some(done) = self.0.take() {
            done(false);
        }
    }
}

/// Native candidate admission does not install profile or view policy.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ContentRuleValidationOutcome {
    Valid,
    /// Dispatch/queue/lifecycle refusal is retryable, not a bad list verdict.
    Unavailable,
    Rejected(crate::blocker::ContentRuleApplyFailure),
}

/// Exactly-once native preflight completion; dropped work remains unavailable.
pub struct ContentRuleValidationCompletion(
    Option<Box<dyn FnOnce(ContentRuleValidationOutcome) + Send>>,
);
impl ContentRuleValidationCompletion {
    pub fn new(done: impl FnOnce(ContentRuleValidationOutcome) + Send + 'static) -> Self {
        Self(Some(Box::new(done)))
    }
    pub fn finish(mut self, outcome: ContentRuleValidationOutcome) {
        if let Some(done) = self.0.take() {
            done(outcome);
        }
    }
}
impl Drop for ContentRuleValidationCompletion {
    fn drop(&mut self) {
        if let Some(done) = self.0.take() {
            done(ContentRuleValidationOutcome::Unavailable);
        }
    }
}

pub trait Engine {
    /// Shuts sites to top-level loads while a focus round runs; `None` opens
    /// everything again.
    fn set_focus_gate(&self, _gate: Option<crate::time::FocusGate>) {}
    /// Holds a view's audio and video still while it is covered for focus.
    fn set_media_suspended(&self, _id: ItemId, _suspended: bool) {}
    fn set_blocker_statistics(
        &self,
        _profile: ProfileId,
        _counter: crate::blocker::BlockedLoadCounter,
    ) {
    }
    fn collect_blocker_statistics(
        &self,
        _profile: ProfileId,
        _reset: bool,
        done: Box<dyn FnOnce() + Send>,
    ) {
        done();
    }

    fn validate_content_rules(
        &self,
        _rules: Arc<ContentRules>,
        completion: ContentRuleValidationCompletion,
    ) {
        completion.finish(ContentRuleValidationOutcome::Unavailable);
    }

    fn element_picker(
        &self,
        _profile: ProfileId,
        _id: ItemId,
        _site: crate::blocker::BlockerSite,
        _request: crate::blocker::ElementPickerRequest,
        completion: crate::blocker::ElementPickerCompletion,
    ) {
        completion.finish(None);
    }

    fn set_blocker_site_preferences(
        &self,
        _profile: ProfileId,
        _preferences: Arc<crate::blocker::PreparedBlockerSites>,
        completion: BlockerSiteCompletion,
    ) {
        completion.finish(false);
    }
    /// Names the storage of a profile's views before the first one exists,
    /// so native state made ahead of them, such as the profile's scriptlet
    /// context, is made where those views will look for it. Call it before
    /// the profile's first content policy.
    fn prepare_profile(&self, _partition: Partition) {}
    /// Replaces the sites in `profile` whose pages may open a new tab
    /// without a click.
    fn set_popup_sites(&self, _profile: ProfileId, _origins: Vec<crate::permissions::PageOrigin>) {}
    /// Replaces the download decision `profile` keeps per site: true lets a
    /// site save files without asking, false refuses them.
    fn set_download_sites(
        &self,
        _profile: ProfileId,
        _sites: Vec<(crate::permissions::PageOrigin, bool)>,
    ) {
    }
    /// The decisions the engine itself saved in `profile`. None when it keeps
    /// none of its own, as on macOS, or cannot read them now.
    fn site_permissions(&self, _profile: ProfileId, done: crate::permissions::SitePermissionsDone) {
        done(None);
    }
    /// A complete native catalog for negative grant proofs. None if the
    /// source is unavailable, truncated or contains a malformed known entry.
    /// UI listings may be partial and cannot establish that a grant is absent.
    fn site_permission_snapshot(
        &self,
        _profile: ProfileId,
        done: crate::permissions::SitePermissionsDone,
    ) {
        done(None);
    }
    /// Saves one decision in the engine's own store for `profile`; None
    /// forgets it so the site is asked again.
    fn set_site_permission(
        &self,
        _profile: ProfileId,
        _origin: crate::permissions::PageOrigin,
        _kind: crate::permissions::SitePermissionKind,
        _decision: Option<crate::permissions::RememberedPagePermission>,
        done: crate::permissions::SitePermissionSetDone,
    ) {
        done(false);
    }
    /// Replaces the Ask panel page style of one registrable site in
    /// `profile`; an empty sheet removes it. The CSS must come from the
    /// page-assist validator, never from a page or a model directly.
    fn set_page_style(&self, _profile: ProfileId, _site: String, _css: Arc<str>) {}
    /// Clears or lists the website data of one persistent profile's engine
    /// store. Only trusted Shell admission supplies the partition; a private
    /// partition, another profile's or Work's own store is never reachable
    /// from here. The completion answers once, after the engine has finished.
    fn browsing_data_call(
        &self,
        _partition: Partition,
        _call: crate::browsing_data::EngineDataCall,
        completion: crate::browsing_data::EngineDataCompletion,
    ) {
        completion.finish(crate::browsing_data::EngineDataReply::Failed(
            crate::browsing_data::EngineDataFailure::Unsupported,
        ));
    }
    /// Browser-owned file actions. Only trusted Shell admission supplies the
    /// profile partition; the caller supplies IDs, never filesystem paths.
    fn download_call(
        &self,
        _partition: Partition,
        _call: crate::downloads::DownloadCall,
        done: crate::downloads::DownloadCompletion,
    ) -> bool {
        done.finish(crate::downloads::DownloadResponse::Error {
            error: crate::downloads::DownloadError::Unsupported,
        });
        true
    }

    /// Schedules creation on the native UI thread. `false` means the request
    /// was not admitted at all, so the shell must roll back its live-view bit.
    fn create_view(&self, id: ItemId, partition: Partition, url: &str, bounds: Rect) -> bool;
    fn create_view_with_cover(
        &self,
        id: ItemId,
        partition: Partition,
        url: &str,
        bounds: Rect,
        _cover: Option<TabRestoreCover>,
    ) -> bool {
        self.create_view(id, partition, url, bounds)
    }
    /// Schedules a navigation on the native UI thread. `false` means the
    /// request was not admitted. An admitted request can still fail before
    /// its identity-bearing native commit, synchronously or asynchronously;
    /// that arrives as `EngineEvent::NavigationFailed` with the same request
    /// id.
    fn navigate(&self, id: ItemId, url: &str, request: NavigationRequestId) -> bool;
    /// Reveals an initially hidden native view only if `navigation` is still
    /// the exact committed main-frame epoch whose URL was delivered to the
    /// shell. The shell calls this only after privileged chrome has applied
    /// and verified the matching revision-bearing URL projection; native
    /// completion may re-drive the same idempotent acknowledgement.
    fn present_navigation(
        &self,
        _id: ItemId,
        _navigation: NavigationPresentationId,
    ) -> NativeDispatch {
        NativeDispatch::Unsupported
    }
    fn reload(&self, id: ItemId) -> NativeDispatch;
    /// Reloads without using the cache, where the engine offers it; a plain
    /// reload where it does not.
    fn hard_reload(&self, id: ItemId) -> NativeDispatch {
        self.reload(id)
    }
    fn stop(&self, id: ItemId) -> NativeDispatch;
    fn go_back(&self, id: ItemId) -> NativeDispatch;
    fn go_forward(&self, id: ItemId) -> NativeDispatch;
    /// Asks for the entries the view can go back and forward to. The answer
    /// arrives as `EngineEvent::HistoryEntries` carrying `request`.
    fn history_entries(&self, _id: ItemId, _request: HistoryRequestId) -> NativeDispatch {
        NativeDispatch::Unsupported
    }
    /// Goes to the entry `offset` steps from the current one, negative for
    /// back. The engine goes only if that entry is still at `url`, so a page
    /// that navigated since the list was read is never sent somewhere else.
    fn go_to_history_entry(&self, _id: ItemId, _offset: i32, _url: &str) -> NativeDispatch {
        NativeDispatch::Unsupported
    }
    fn read_page_frame(
        &self,
        _target: TabPreviewTarget,
        done: Box<dyn FnOnce(PageFrameRead) + Send>,
    ) {
        done(PageFrameRead::default());
    }
    fn restore_map_scroll(
        &self,
        _id: ItemId,
        _url: String,
        _navigation: NavigationPresentationId,
        _scroll: i32,
    ) {
    }
    fn capture_tab_preview(
        &self,
        _target: TabPreviewTarget,
        done: Box<dyn FnOnce(Option<Vec<u8>>) + Send>,
    ) {
        done(None);
    }
    fn close(&self, id: ItemId) -> NativeDispatch;
    /// Lay the split `tree` into `region` of `window`, or hide that window's
    /// content when `region` is `None`. `active` identifies the leaf that
    /// should receive keyboard focus if focus transfers onto the stage. The
    /// engine owns pane geometry so resize stays in the native pass.
    fn set_content(
        &self,
        window: WindowId,
        tree: Option<Pane>,
        region: Option<Rect>,
        active: Option<ItemId>,
    ) -> NativeDispatch;
    fn set_drop_indicator(&self, window: WindowId, preview: Option<DropPreview>) -> NativeDispatch;
    /// Whether a window other than the main one can host a page in its own
    /// native window, as a mini window does.
    fn hosts_mini_windows(&self) -> bool {
        false
    }
    /// Retires the stage of a window other than the main one before its
    /// native window goes away. A later layout for it is refused.
    fn release_window(&self, _window: WindowId) -> NativeDispatch {
        NativeDispatch::Unsupported
    }
    /// Gives a page the keyboard inside its own window, as a mini window's
    /// page takes it when the window opens.
    fn focus_page(&self, _id: ItemId) -> NativeDispatch {
        NativeDispatch::Unsupported
    }
    /// A transient guide in window coordinates; never changes pane geometry.
    fn set_resize_guide(&self, _window: WindowId, _zone: Option<Rect>) -> NativeDispatch {
        NativeDispatch::Unsupported
    }
    /// Stacks the chrome over the content while a hidden sidebar is shown, or
    /// back beneath it. Only the stacking changes; nothing is laid out.
    /// `card` is where the column stands over the page, in window
    /// coordinates, for a platform whose chrome must be cut to it.
    /// `slide` follows the card as it slides in or out, rather than cutting
    /// to it at once.
    fn raise_chrome(
        &self,
        _window: WindowId,
        _raised: bool,
        _card: Rect,
        _slide: bool,
    ) -> NativeDispatch {
        NativeDispatch::Unsupported
    }
    /// Asks the next content layout applied to `window` to move rather than
    /// jump, because it follows a deliberate change of the window's shape
    /// and not a resize. Consumed by that layout whether or not it moved
    /// anything; an engine without native motion ignores it.
    fn hint_stage_motion(&self, _window: WindowId, _motion: StageMotion) -> NativeDispatch {
        NativeDispatch::Unsupported
    }
    /// Requests an exact page zoom for the current native-view generation.
    /// Queue admission is not application: the authoritative native scale
    /// arrives as [`EngineEvent::ZoomSettled`] carrying the same `request`.
    fn zoom(&self, id: ItemId, scale: f64, request: ZoomRequestId) -> NativeDispatch;
    /// Mutes or unmutes the current native view. The view keeps it across
    /// navigations; a new view starts unmuted, so the shell sends it again.
    fn set_muted(&self, id: ItemId, muted: bool) -> NativeDispatch;
    /// Whether [`Engine::set_muted`] works here, so chrome can offer it.
    fn can_mute(&self) -> bool {
        false
    }
    /// Watches the current document's media until it has none, reporting
    /// each change as [`EngineEvent::MediaChanged`]. A tab already watched is
    /// left as it is.
    fn watch_media(&self, _id: ItemId) -> NativeDispatch {
        NativeDispatch::Unsupported
    }
    /// Acts on the media the watch reports. The new state arrives through
    /// the watch.
    fn media_action(&self, _id: ItemId, _action: MediaAction) -> NativeDispatch {
        NativeDispatch::Unsupported
    }
    /// One step of finding text in the page; `None` ends the session and
    /// clears its highlights. Results arrive as `EngineEvent::FindResult`.
    fn find(&self, id: ItemId, request: Option<FindRequest>) -> NativeDispatch;
    /// Shows the install button on the Web Store listing `id` displays.
    /// Clicks arrive as `EngineEvent::StoreButtonClicked`.
    fn show_store_button(&self, _id: ItemId, _button: StoreButton) {}
    /// Result arrives as `EngineEvent::Captured`.
    fn capture(&self, id: ItemId) -> NativeDispatch;
    /// Result arrives as `EngineEvent::HtmlExtracted`.
    fn extract_html(&self, id: ItemId) -> NativeDispatch;
    /// Reads the committed document of `id` for the shell itself, never for
    /// display. A scheduled read settles through `EngineEvent::DocumentRead`.
    fn read_document(&self, _id: ItemId, _read: DocumentReadId) -> NativeDispatch {
        NativeDispatch::Unsupported
    }
    /// Saves the page in front through the engine's own Save As: the web
    /// engine's dialog on Windows, a save panel offering a web archive or the
    /// page's source on macOS. Only a page a person reads is ever saved, and
    /// nothing is written until they choose where.
    fn save_page(&self, _id: ItemId) -> NativeDispatch {
        NativeDispatch::Unsupported
    }
    /// Opens the system's saved-passwords panel at the text field focused in
    /// the page, as the page's right-click AutoFill menu does. Nothing opens
    /// unless the page has the keyboard and a field in it has focus. WebView2
    /// offers saved passwords itself as a field takes focus.
    fn autofill_password(&self, _id: ItemId) -> NativeDispatch {
        NativeDispatch::Unsupported
    }
    /// Whether the engine itself tries every top-level `http` page over
    /// https first and falls back on failure, so the browser does not.
    fn upgrades_https_natively(&self) -> bool {
        false
    }
    /// Opens the passwords panel on a page that is not encrypted, once the
    /// person has said to fill there anyway; the page gets the keyboard back
    /// first.
    fn autofill_insecure_password(&self, _id: ItemId) -> NativeDispatch {
        NativeDispatch::Unsupported
    }
    /// Starts watching the committed document's icon links: what they name
    /// arrives as `EngineEvent::FaviconCandidates` when the head first has
    /// icons and whenever they change until the page has loaded. One call per
    /// committed document; a later call replaces the earlier watch. Nothing is
    /// polled.
    fn discover_favicon(&self, id: ItemId) -> NativeDispatch;
    /// Asks the sandboxed page renderer to fetch and decode one icon address
    /// the page declared. An exact 32x32 RGBA result arrives as
    /// `EngineEvent::FaviconPixels`, a failure as `FaviconRasterFailed`.
    fn rasterize_favicon(&self, id: ItemId, url: &str) -> NativeDispatch;
    /// Whether the engine reports each page's icon itself as
    /// `EngineEvent::FaviconImage`, the exact one the web engine chose. The
    /// declared candidates then only back it up.
    fn native_favicons(&self) -> bool {
        false
    }
    /// Asynchronously asks the exact live native-view generation and its
    /// current committed navigation whether it is safe to discard. A missing
    /// or malformed response is deliberately not a positive result. Callers
    /// must correlate `probe` with `EngineEvent::DiscardSafety` and recheck
    /// visibility/loading state before closing the view.
    fn probe_discard_safety(&self, id: ItemId, probe: DiscardProbeId) -> bool;
    /// Refreshes safety and prepares restoration before retiring a probed view.
    /// Refusal keeps the view live; successful completion arrives only after
    /// native destruction. False means admission failed without retirement.
    fn discard_view(&self, id: ItemId, probe: DiscardProbeId) -> bool;
    /// Synchronously cancels this exact pending discard before retirement.
    /// Its eventual terminal event still settles the caller's closing state.
    fn cancel_discard(&self, _id: ItemId, _probe: DiscardProbeId) {}
    /// Erases volatile restoration data on logical close or browsing-data deletion.
    /// None clears the profile; this never closes an active page.
    fn forget_discarded_state(&self, _profile: ProfileId, _item: Option<ItemId>) {}
    fn print(&self, id: ItemId) -> NativeDispatch;
    /// Opens the page's own inspector. Browser chrome is never inspectable.
    fn open_devtools(&self, _id: ItemId) -> NativeDispatch {
        NativeDispatch::Rejected
    }
    /// Hands an application link the person allowed to the system.
    fn open_external_app(&self, _url: &str) -> NativeDispatch {
        NativeDispatch::Rejected
    }
    /// Atomically replaces one ownership scope's desired injected content.
    /// Queue admission is not native application; the terminal outcome is
    /// reported as [`EngineEvent::UserContentSettled`]. `Rejected` is a
    /// synchronous terminal result for malformed/over-budget candidates,
    /// reserved host scope, lifecycle retirement, or bounded in-flight
    /// backpressure; no settlement follows a rejected dispatch.
    /// Product composition must not call this before the authoritative app
    /// shell has completed bootstrap: pre-bootstrap native facts are rejected
    /// and there is deliberately no inferred user-content snapshot to replay.
    fn set_user_content(
        &self,
        scope: ContentScope,
        generation: UserContentGeneration,
        content: UserContent,
    ) -> NativeDispatch;
    fn set_shortcuts(&self, shortcuts: Vec<Shortcut>);
    /// The proxy views created from now on go through, or none for the
    /// system's. Views already open keep what they were made with.
    fn set_proxy(&self, _proxy: Option<crate::proxy::ProxyServer>) {}
    /// Prebuild a hidden webview for `partition` so the next open adopts it
    /// instead of paying the renderer spawn. Safe moment: after a page load.
    fn warm_spare(&self, _partition: Partition) {}
    /// Close the warm spare, if one is waiting: browsing has gone quiet, and
    /// the next completed load warms another.
    fn release_spare(&self) {}
    /// Hidden views the shell's idle policy wants suspended. The engine
    /// suspends where it has a primitive (WebView2, WebKit scheduling policy)
    /// and resumes implicitly when a view becomes visible again. A page that
    /// cannot be suspended is reported with `EngineEvent::DormancyRefused`,
    /// naming the `request` it answered; requests are numbered upward.
    fn set_dormant(&self, _ids: Vec<ItemId>, _request: u64) {}
    /// Drops speculative resources during OS pressure; never evicts user work.
    fn set_memory_pressure(&self, _pressure: MemoryPressure) {}
    /// Requests `EngineEvent::PageMemory` for these live pages where the
    /// platform can attribute a renderer process to a page.
    fn sample_page_memory(&self, _ids: Vec<ItemId>) {}
    /// Replaces one profile's Shell-owned logical window/tab routing facts.
    ///
    /// This projection is deliberately incapable of creating a native view.
    /// Platform adapters may bind only tabs for which the engine already owns
    /// the exact live view generation; discarded tabs remain logical entries.
    /// Newer generations supersede older ones, and a rejected dispatch has no
    /// later settlement.
    fn set_extension_browser_surface(&self, _surface: ExtensionBrowserSurface) -> NativeDispatch {
        NativeDispatch::Unsupported
    }
    /// Loads a prepared extension package into the profile's runtime, or
    /// replaces the loaded one for the same install. The outcome arrives as
    /// [`EngineEvent::WebExtensionSettled`].
    fn load_web_extension(&self, _profile: ProfileId, _load: WebExtensionLoad) -> NativeDispatch {
        NativeDispatch::Unsupported
    }
    /// Stops one installed extension; it keeps its stored data.
    fn unload_web_extension(
        &self,
        _profile: ProfileId,
        _install: ExtensionInstallId,
    ) -> NativeDispatch {
        NativeDispatch::Unsupported
    }
    /// Settles a [`EngineEvent::WebExtensionAccessRequested`].
    fn answer_web_extension_access(
        &self,
        _profile: ProfileId,
        _request: u64,
        _allowed: bool,
    ) -> NativeDispatch {
        NativeDispatch::Unsupported
    }
    /// Stops an extension being uninstalled and erases what it stored.
    fn remove_web_extension(&self, _profile: ProfileId, _load: WebExtensionLoad) -> NativeDispatch {
        NativeDispatch::Unsupported
    }
    /// Settles a [`EngineEvent::WebExtensionDataRequested`].
    fn answer_web_extension_data(
        &self,
        _profile: ProfileId,
        _request: u64,
        _reply: crate::extension_data::ExtensionDataReply,
    ) -> NativeDispatch {
        NativeDispatch::Unsupported
    }
    /// Tells the profile's extensions what changed in its data; sent only
    /// for what [`EngineEvent::WebExtensionDataInterest`] said they hear.
    fn web_extension_data_changed(
        &self,
        _profile: ProfileId,
        _change: crate::extension_data::ExtensionDataChange,
    ) -> NativeDispatch {
        NativeDispatch::Unsupported
    }
    /// Requests one complete effective toolbar-action cohort for the exact
    /// published logical tab generation. The terminal result arrives as
    /// [`EngineEvent::ExtensionActionsSnapshotSettled`]. This query may read
    /// native action metadata but must never create a tab or popup webview.
    fn request_extension_actions(
        &self,
        _profile: ProfileId,
        _tab: ItemId,
        _surface_generation: crate::extensions::ExtensionBrowserSurfaceGeneration,
    ) -> NativeDispatch {
        NativeDispatch::Unsupported
    }
    /// Invokes one Shell-authored, exact-version toolbar action. Page and
    /// extension content must have no route to this port. The terminal result
    /// arrives as [`EngineEvent::ExtensionActionSettled`].
    fn invoke_extension_action(
        &self,
        _request: crate::extensions::ExtensionActionRequest,
    ) -> NativeDispatch {
        NativeDispatch::Unsupported
    }
    /// Settles one exact native WebExtension browser mutation. The native
    /// adapter retains the platform completion handler behind the
    /// `(profile, request)` correlation pair and invokes it exactly once.
    fn settle_extension_browser_request(
        &self,
        _profile: ProfileId,
        _request: ExtensionBrowserRequestId,
        _settlement: ExtensionBrowserRequestSettlement,
        _first_url_after_reply: Option<(Arc<str>, NavigationRequestId)>,
    ) -> NativeDispatch {
        NativeDispatch::Unsupported
    }
    /// Settles one exact, origin-labelled native page-permission completion.
    ///
    /// The adapter must bind all four coordinates to the same live view and
    /// retained native request. Unknown, stale, navigated, retired, or already
    /// settled identities are rejected and can never target a replacement
    /// view reusing the same logical item id.
    fn settle_page_permission_request(
        &self,
        _profile: ProfileId,
        _item: ItemId,
        _request: PagePermissionRequestId,
        _settlement: PagePermissionRequestSettlement,
    ) -> NativeDispatch {
        NativeDispatch::Unsupported
    }
    /// The person chose to continue past the certificate the tab's engine
    /// refused at `url`. The engine accepts only an https address on a local
    /// host, with the exact leaf it refused there; anything else is ignored.
    fn allow_certificate_exception(&self, _item: ItemId, _url: String) -> NativeDispatch {
        NativeDispatch::Unsupported
    }
    /// The person chose to open the page the lists refused at `url` anyway.
    /// Its host stays allowed in the tab's profile until the app quits.
    fn allow_blocked_navigation(&self, _item: ItemId, _url: String) -> NativeDispatch {
        NativeDispatch::Unsupported
    }
    /// Answers the tab's sign-in prompt with credentials, or cancels it with
    /// None. A stale or unknown request is ignored and its credentials are
    /// dropped.
    fn answer_http_auth(
        &self,
        _item: ItemId,
        _request: u32,
        _credentials: Option<crate::http_auth::HttpCredentials>,
    ) -> NativeDispatch {
        NativeDispatch::Unsupported
    }
    /// Answers the download prompt `request` on `item`: true lets every
    /// download it holds continue, false cancels them. A stale or unknown
    /// request is ignored.
    fn answer_download_permission(
        &self,
        _item: ItemId,
        _request: u32,
        _allow: bool,
    ) -> NativeDispatch {
        NativeDispatch::Unsupported
    }
    /// Ends a page that stopped responding: its view is closed as if its
    /// renderer had crashed, and `EngineEvent::Crashed` follows.
    fn end_unresponsive_page(&self, _item: ItemId) -> NativeDispatch {
        NativeDispatch::Unsupported
    }
    /// How a page's element fullscreen is presented on this engine.
    fn fullscreen_presentation(&self) -> FullscreenPresentation {
        FullscreenPresentation::OwnWindow
    }
    /// Browser tab selection, never a page or Work command. Returning closes
    /// only the video PiP owned by this automatic presentation.
    fn automatic_pip(&self, _id: ItemId, _background: bool) -> NativeDispatch {
        NativeDispatch::Unsupported
    }
    fn cancel_automatic_pip(&self) {}

    /// Asks the page to leave element fullscreen. The result arrives as
    /// [`EngineEvent::FullscreenChanged`]; picture in picture is unaffected.
    fn exit_fullscreen(&self, _id: ItemId) -> NativeDispatch {
        NativeDispatch::Unsupported
    }
    /// Request a change in the exact resident document. Only an observation
    /// can change the indicator.
    fn mute_capture(
        &self,
        _item: ItemId,
        _navigation: NavigationPresentationId,
        _device: CaptureDevice,
        _muted: bool,
    ) -> NativeDispatch {
        NativeDispatch::Unsupported
    }

    fn stop_media_capture(
        &self,
        _item: ItemId,
        _navigation: NavigationPresentationId,
    ) -> NativeDispatch {
        NativeDispatch::Unsupported
    }
    /// Installs one exact, immutable profile-scoped content policy.
    ///
    /// Queue admission is not native application. The terminal result arrives
    /// as [`EngineEvent::ContentRulesSettled`]. A profile has no implicit
    /// allow-all state: callers must install an explicit `AllowAll` generation
    /// before its first view can be created.
    fn install_content_rules(
        &self,
        _profile: ProfileId,
        _generation: ContentPolicyGeneration,
        _rules: Arc<ContentRules>,
    ) -> NativeDispatch {
        NativeDispatch::Unsupported
    }
    /// Sticky process-local signal that the native browser runtime reported a
    /// newer version. `true` never means the running environments adopted the
    /// update: the composition root must use its ordinary ordered shutdown
    /// path and perform a whole-application restart, including privileged
    /// chrome, before clearing this state.
    fn runtime_restart_required(&self) -> bool {
        false
    }
    /// Non-fatal result of the process-start native runtime assessment.
    ///
    /// This is immutable for the current native process generation. It is
    /// computed locally before WebView construction and performs no network,
    /// filesystem, actor, or page-derived work.
    fn runtime_security_advisories(&self) -> RuntimeSecurityAdvisories {
        RuntimeSecurityAdvisories::new()
    }
    /// Permanently tombstones `profile` at the synchronous call boundary,
    /// rejects all future native access to it except cleanup, and schedules
    /// closure of every existing view/context plus asynchronous erasure of
    /// the profile's engine-owned data. The completion is invoked exactly
    /// once.
    ///
    /// Retirement does not depend on native-thread dispatch: even `Failed`
    /// leaves the profile inaccessible for the rest of this engine process.
    /// When dispatch itself fails, the backend must also reject continued
    /// content use globally because existing native pages cannot be proven
    /// closed; callers must terminate unless a retry verifies erasure.
    /// `Failed` may otherwise be retried because the native attempt is
    /// terminal, but it must never be interpreted as successful teardown.
    /// `TimedOut` is only a one-shot report to the caller: retry remains denied
    /// while the old native work might still be running, and a late terminal
    /// callback releases admission without invoking `done` again.
    fn erase_profile_data(
        &self,
        _profile: ProfileId,
        done: Box<dyn FnOnce(ProfileDataErasureOutcome) + Send>,
    );
    /// Close every native view/context on its owning thread. Completion runs
    /// only after native references have been released; composition roots use
    /// this as the final process-lifecycle barrier.
    fn shutdown(&self, done: Box<dyn FnOnce(bool) + Send>) {
        done(true);
    }
}

/// Correlates an explicit shell navigation with a native failure before its
/// identity-bearing main-frame commit.
///
/// Successful commits intentionally do not carry this token: page-initiated
/// navigations, redirects and same-document history changes have no shell
/// request and all use the same authoritative `UrlChanged` path.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct NavigationRequestId(pub u64);

/// Process-local correlation identity for one shell read of a document.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct DocumentReadId(pub u64);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DocumentReadRefusal {
    NoView,
    NotCommitted,
    DocumentChanged,
    Evaluation,
    Empty,
    Invalid,
    Limit,
    CallbackDropped,
}

#[derive(Clone, PartialEq, Eq)]
pub struct DocumentSnapshot {
    pub navigation: NavigationPresentationId,
    pub url: String,
    pub html: PageHtml,
    pub truncated: bool,
}

impl std::fmt::Debug for DocumentSnapshot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DocumentSnapshot")
            .field("html", &self.html)
            .field("truncated", &self.truncated)
            .finish_non_exhaustive()
    }
}

/// A page's markup. Its `Debug` names only its length, so no page text reaches
/// a log through an event.
#[derive(Clone, PartialEq, Eq)]
pub struct PageHtml(pub String);

impl std::fmt::Debug for PageHtml {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "PageHtml({} bytes)", self.0.len())
    }
}

/// Process-local correlation identity for one native page-zoom request.
///
/// Zoom is persisted only after the exact live native generation reports its
/// applied scale. Keeping this distinct from navigation identity prevents a
/// late result from a replaced view from mutating the replacement tab.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ZoomRequestId(pub u64);

/// Process-local correlation identity for one request of a view's history
/// list. A list read before the page navigated again is told apart by it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct HistoryRequestId(pub u64);

/// Entries kept on each side of the current one.
pub const MAX_HISTORY_SIDE: usize = 50;
pub const MAX_HISTORY_TITLE_CHARS: usize = 200;

/// One place a view can go back or forward to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HistoryEntry {
    /// Steps from the current entry: negative is back, positive forward.
    pub offset: i32,
    pub title: String,
    pub url: String,
}

/// The entries on each side of the current one, nearest first, so
/// `back[0]` is one step back and `forward[0]` one step ahead.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HistoryEntries {
    pub back: Vec<HistoryEntry>,
    pub forward: Vec<HistoryEntry>,
}

impl HistoryEntries {
    /// Builds the list from every entry of a view in order and the index of the
    /// current one. Entries that are not an address the browser would load,
    /// such as the blank page a warm view starts on, are left out; the
    /// offsets keep counting through them, because they are still steps.
    pub fn from_session(entries: &[(String, String)], current: usize) -> Self {
        if current >= entries.len() {
            return Self::default();
        }
        let entry = |at: usize, offset: i32| {
            let (title, url) = entries.get(at)?;
            let web = url::Url::parse(url).is_ok_and(|url| {
                matches!(url.scheme(), "http" | "https") && crate::navigation::is_allowed(&url)
            });
            web.then(|| HistoryEntry {
                offset,
                title: crate::item::sanitize_page_title(title)
                    .chars()
                    .take(MAX_HISTORY_TITLE_CHARS)
                    .collect(),
                url: url.clone(),
            })
        };
        let step = |at: usize| i32::try_from(at).unwrap_or(i32::MAX);
        Self {
            back: (0..current)
                .rev()
                .take(MAX_HISTORY_SIDE)
                .filter_map(|at| entry(at, -step(current - at)))
                .collect(),
            forward: (current.saturating_add(1)..entries.len())
                .take(MAX_HISTORY_SIDE)
                .filter_map(|at| entry(at, step(at - current)))
                .collect(),
        }
    }
}

/// Process-local correlation identity for one renderer-state discard probe.
/// It is never persisted or accepted from page content.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct DiscardProbeId(pub u64);

/// A native browser action whose synchronous platform invocation failed.
///
/// This does not describe page-load completion. Reload/history success still
/// settles through the ordinary navigation callbacks; this enum exists so an
/// HRESULT/native refusal is never silently discarded.
/// Why a navigation the person asked for did not load, as a category safe
/// to show them. Never carries native error text.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NavigationFailureReason {
    Offline,
    HostNotFound,
    Unreachable,
    TimedOut,
    Insecure,
    /// The server's certificate was refused, and what the engine could tell
    /// about why.
    Certificate(crate::certificates::CertificateProblem),
    /// The person's filter lists refused the page.
    Blocked(NavigationBlockReason),
    /// The server wants a name and a password, and got none it takes.
    SignIn,
    Other,
}

/// Why the filter lists refused a page.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NavigationBlockReason {
    /// A known scam or malware site, from uBlock Origin's badware list.
    Badware,
    /// A known ad or tracking redirect.
    FilterLists,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NativeAction {
    Reload,
    HardReload,
    GoBack,
    GoForward,
}

/// Terminal native state for one requested content-policy generation.
///
/// The shape deliberately cannot express contradictory states such as a
/// successful application with a failure, or a failed replacement without
/// saying whether a prior generation remains active.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContentRuleSettlement {
    Applied {
        generation: ContentPolicyGeneration,
    },
    Retained {
        generation: ContentPolicyGeneration,
        failure: ContentRuleApplyFailure,
    },
    Unavailable {
        failure: ContentRuleApplyFailure,
    },
}

type NativeTabDecision = Box<dyn FnOnce(bool) + Send>;
struct NativeTabAdoptionInner(std::sync::Mutex<Option<NativeTabDecision>>);
#[derive(Clone)]
pub struct NativeTabAdoption(Arc<NativeTabAdoptionInner>);
impl NativeTabAdoption {
    pub fn new(done: impl FnOnce(bool) + Send + 'static) -> Self {
        Self(Arc::new(NativeTabAdoptionInner(std::sync::Mutex::new(
            Some(Box::new(done)),
        ))))
    }
    pub fn finish(&self, accepted: bool) {
        let done = self
            .0
             .0
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .take();
        if let Some(done) = done {
            done(accepted);
        }
    }
}
impl Drop for NativeTabAdoptionInner {
    fn drop(&mut self) {
        if let Some(done) = self
            .0
            .get_mut()
            .unwrap_or_else(|error| error.into_inner())
            .take()
        {
            done(false);
        }
    }
}
impl std::fmt::Debug for NativeTabAdoption {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("NativeTabAdoption")
    }
}
impl PartialEq for NativeTabAdoption {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WebExtensionAccessRequest {
    pub profile: ProfileId,
    pub request: u64,
    pub extension_id: String,
    pub warnings: Vec<String>,
    pub permissions: Vec<String>,
    pub patterns: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WebExtensionDataRequest {
    pub profile: ProfileId,
    pub request: u64,
    pub call: crate::extension_data::ExtensionDataCall,
}

/// Access an extension gave up itself (`permissions.remove`), so it is not
/// granted again when the extension next starts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WebExtensionAccessRemoval {
    pub profile: ProfileId,
    pub request: u64,
    pub extension_id: String,
    pub permissions: Vec<String>,
    pub patterns: Vec<String>,
}

/// What the sidebar's player may ask of a tab's media.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MediaAction {
    Play,
    Pause,
    /// Seconds from the start.
    Seek(f64),
    /// Enters picture in picture, or leaves it.
    PictureInPicture,
}

#[derive(Clone, PartialEq)]
pub struct PageNotice {
    pub origin: crate::permissions::PageOrigin,
    pub title: String,
    pub body: String,
}

impl std::fmt::Debug for PageNotice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("PageNotice")
    }
}

/// The command of a [`EngineEvent::ShortcutPressed`] that says a page had an
/// Escape and did nothing with it.
pub const PAGE_ESCAPE: &str = "page.escape";

#[derive(Clone, Debug, PartialEq)]
pub enum EngineEvent {
    PageNotification {
        id: ItemId,
        navigation: NavigationPresentationId,
        serial: u64,
        notice: Option<PageNotice>,
    },
    CaptureSelection {
        id: ItemId,
        profile: ProfileId,
        page: crate::tasks::TaskContext,
        selection: String,
    },
    /// A native browser environment reported that a newer runtime is
    /// available. This is a process-global, sticky notification: recycling a
    /// content profile alone cannot update privileged chrome and must not be
    /// presented as successful adoption.
    RuntimeRestartRequired,
    /// The engine can no longer prove which browser process owns this
    /// profile's data, so it retired the profile's views and refuses new ones
    /// until Zephium restarts. Sticky for the life of the process.
    ProfileRestartRequired {
        profile: ProfileId,
    },
    /// One exact native content-policy installation attempt settled.
    ///
    /// Replacement failure reports `Retained` with the prior known-good
    /// generation. `Unavailable` means no explicit policy is active, so the
    /// engine continues to reject view creation for this profile.
    ///
    /// On WebKit, native rule-list changes govern future resource loads and
    /// navigations; settlement is not a claim that resources already loaded
    /// by the current document were retroactively filtered.
    ContentRulesSettled {
        profile: ProfileId,
        requested: ContentPolicyGeneration,
        settlement: ContentRuleSettlement,
    },
    /// One exact user-content replacement settled. A retained result means
    /// the prior generation remains the only authoritative native set. The
    /// shell's bounded mailbox may retain only the newest settlement per
    /// scope, so owners reconcile by monotonic `requested` generation rather
    /// than waiting independently on every superseded intermediate event.
    UserContentSettled {
        scope: ContentScope,
        requested: UserContentGeneration,
        settlement: UserContentSettlement,
    },
    /// A native WebExtension context requested a mutation of Shell-owned
    /// browser state. The engine retains and times out the exact platform
    /// completion; the Shell must answer through
    /// [`Engine::settle_extension_browser_request`].
    ExtensionBrowserRequested {
        request: ExtensionBrowserRequest,
    },
    /// The exact native tabs.create completion has returned to its extension.
    /// Shell may now dispatch this previously admitted first URL for the
    /// still-owned logical tab. It grants no committed document or URL.
    ExtensionCreatedTabReplied {
        profile: ProfileId,
        request: ExtensionBrowserRequestId,
        tab: ItemId,
        url: Arc<str>,
        intent: NavigationRequestId,
    },
    /// An extension was turned off, removed or started anew, so the views of
    /// its own pages no longer work.
    ExtensionStopped {
        profile: ProfileId,
        extension: Arc<str>,
    },
    /// Terminal response to one exact effective action-cohort query.
    ExtensionActionsSnapshotSettled {
        profile: ProfileId,
        tab: ItemId,
        surface_generation: crate::extensions::ExtensionBrowserSurfaceGeneration,
        settlement: crate::extensions::ExtensionActionSnapshotSettlement,
    },
    /// Terminal response to one exact trusted toolbar invocation.
    ExtensionActionSettled {
        profile: ProfileId,
        request: crate::extensions::ExtensionActionRequestId,
        settlement: crate::extensions::ExtensionActionSettlement,
    },
    /// A browser-owned row was chosen from a native extension action menu.
    ExtensionActionMenuSelected {
        profile: ProfileId,
        command: String,
    },
    /// Coalescible native notification that one or more effective actions for
    /// this profile changed. It carries no native or extension identity; the
    /// Shell responds by requesting a fresh exact replacement cohort.
    ExtensionActionsInvalidated {
        profile: ProfileId,
    },
    WebExtensionSettled {
        profile: ProfileId,
        install: ExtensionInstallId,
        result: Result<WebExtensionLoaded, String>,
    },
    /// An extension asked at run time for access the user must approve;
    /// answered through [`EnginePort::answer_web_extension_access`].
    WebExtensionAccessRequested(Box<WebExtensionAccessRequest>),
    WebExtensionAccessRemoved(Box<WebExtensionAccessRemoval>),
    /// An extension asked for the profile's history, bookmarks or closed
    /// tabs; answered through [`EnginePort::answer_web_extension_data`].
    WebExtensionDataRequested(Box<WebExtensionDataRequest>),
    /// Which data changes the profile's extensions now listen to.
    WebExtensionDataInterest {
        profile: ProfileId,
        interest: crate::extension_data::ExtensionDataInterest,
    },
    /// A native command matched the reserved browser-action shortcut for one
    /// exact published runtime in the window in front. It carries no popup
    /// geometry: Shell must rejoin it to the current action snapshot and ask
    /// privileged chrome for the already-rendered browser-owned button anchor.
    ExtensionActionShortcutRequested {
        runtime: crate::extensions::ExtensionRuntimeInstance,
    },
    TitleChanged {
        id: ItemId,
        title: String,
    },
    UrlChanged {
        id: ItemId,
        url: String,
    },
    /// The exact committed URL has already been delivered ahead of this
    /// event. After applying that URL to privileged chrome, the shell returns
    /// this opaque identity immediately to authorize the first presentation.
    PresentationPending {
        id: ItemId,
        navigation: NavigationPresentationId,
        /// Exact canonical URL emitted through `UrlChanged` immediately
        /// before this token. The shell must match both facts before it can
        /// acknowledge presentation; callback/queue order alone is not an
        /// authorization boundary.
        url: String,
    },
    /// Native completion re-drives the same exact presentation fact. This is
    /// an idempotent recovery path when a bounded queue coalesced `Pending`;
    /// it is not a prerequisite or an intentional first-paint delay.
    PresentationReady {
        id: ItemId,
        navigation: NavigationPresentationId,
        /// Same committed URL bound to `navigation`. This is repeated because
        /// a bounded lifecycle queue may coalesce `Pending` into `Ready`.
        url: String,
    },
    NavigationFailed {
        id: ItemId,
        request: NavigationRequestId,
    },
    /// A main-frame URL failed the bounded native copy boundary. This is a
    /// policy refusal, independent of transport failure or HTTPS fallback.
    NativeNavigationRefused {
        id: ItemId,
        /// Child content refusal does not affect the top-level navigation.
        embedded: bool,
    },
    /// Why the view's current main-frame navigation failed, reported before
    /// its failure settles.
    NavigationFailureReported {
        id: ItemId,
        reason: NavigationFailureReason,
        /// The main-frame address that failed, from the engine's own
        /// navigation record: for a refused certificate, and whenever
        /// `replaced_page` is set. It may differ from the one asked for after
        /// redirects.
        url: Option<String>,
        /// The engine put an empty error document in place of the page that
        /// was showing (WebView2). The view and its history stay; chrome
        /// shows the failure over it until another document commits.
        replaced_page: bool,
    },
    /// The main document started scrolling, or came to rest at this position.
    PageScroll {
        id: ItemId,
        navigation: NavigationPresentationId,
        position: Option<crate::product::PagePosition>,
    },
    /// The exact native zoom invocation settled. `applied_scale` is the
    /// adapter's last successfully applied scale for this view generation, so
    /// the newest event remains authoritative even when intermediate results
    /// are coalesced under pressure.
    ZoomSettled {
        id: ItemId,
        request: ZoomRequestId,
        applied_scale: f64,
        succeeded: bool,
    },
    /// The person zoomed the page itself, such as with Ctrl and the mouse
    /// wheel, and the view already shows `scale`. It carries no request:
    /// nothing was asked of the engine.
    ZoomGesture {
        id: ItemId,
        scale: f64,
    },
    /// A reload/history platform call returned an error. An `Ok` call is only
    /// native invocation success, never a claim that navigation completed.
    NativeActionFailed {
        id: ItemId,
        action: NativeAction,
    },
    LoadingChanged {
        id: ItemId,
        loading: bool,
    },
    /// The view's native filters left it unprotected while resumed
    /// (`degraded`), or a replaced policy left filters behind on it that a
    /// retry on its next navigation tries to take back.
    ContentProtectionChanged {
        id: ItemId,
        degraded: bool,
        stranded_filters: u32,
    },
    MediaCaptureChanged {
        id: ItemId,
        navigation: NavigationPresentationId,
        state: MediaCaptureState,
    },
    /// The page's renderer stopped responding (`responding: false`, repeated
    /// every few seconds while it stays hung) or ran again.
    PageResponsiveness {
        id: ItemId,
        responding: bool,
    },
    /// The page started or stopped making sound, muted or not. Native state
    /// that page script cannot fake.
    AudioChanged {
        id: ItemId,
        audible: bool,
    },
    /// What the page's media is doing, as page script reports it; `None`
    /// once the document has none it can control, or is gone.
    MediaChanged {
        id: ItemId,
        media: Option<Box<crate::media::MediaSnapshot>>,
    },
    /// The page entered or left element fullscreen. At most one view per
    /// engine is reported active at a time.
    FullscreenChanged {
        id: ItemId,
        active: bool,
    },
    FaviconPixels {
        id: ItemId,
        page_url: String,
        rgba: Vec<u8>,
    },
    /// The page renderer could not decode the address it was asked to.
    FaviconRasterFailed {
        id: ItemId,
        page_url: String,
        url: String,
    },
    /// The icon addresses a committed document's head names. Every report is
    /// a full snapshot; `complete` marks the last one the watch makes.
    FaviconCandidates {
        id: ItemId,
        page_url: String,
        complete: bool,
        candidates: Vec<crate::icon::IconCandidate>,
    },
    /// The icon the web engine itself chose for a page, as a bounded PNG. The
    /// privileged side decodes it with the same decoders as any fetched icon.
    FaviconImage {
        id: ItemId,
        page_url: String,
        png: Vec<u8>,
    },
    /// The same renderer-side discovery as [`EngineEvent::FaviconPixels`],
    /// run on a Work page the agent read. It names no item: the icon is
    /// cached by the page's origin under the profile the page ran in.
    WorkPageFavicon {
        profile: ProfileId,
        page_url: String,
        rgba: Vec<u8>,
    },
    /// Positive results have already passed exact native-view generation,
    /// navigation-epoch, fixed-schema DOM-state, and (where available)
    /// native audio-state checks. The shell still owns the final visibility
    /// and idle/budget revalidation.
    DiscardSafety {
        id: ItemId,
        probe: DiscardProbeId,
        can_discard: bool,
    },
    ViewDiscarded {
        id: ItemId,
        profile: ProfileId,
        probe: DiscardProbeId,
    },
    /// Final native safety/restoration checks vetoed a requested discard.
    /// The exact resident view remains alive; this is not a close acknowledgement.
    ViewDiscardRefused {
        id: ItemId,
        profile: ProfileId,
        probe: DiscardProbeId,
    },
    /// A hidden page the shell asked to suspend refused, also on its retry,
    /// and keeps running until it is shown or no longer meant to sleep.
    DormancyRefused {
        id: ItemId,
        profile: ProfileId,
        /// The latest `set_dormant` request the engine had when it gave up.
        request: u64,
    },
    /// Physical footprint of the renderer process serving one live page.
    PageMemory {
        id: ItemId,
        profile: ProfileId,
        bytes: u64,
    },
    NavState {
        id: ItemId,
        can_go_back: bool,
        can_go_forward: bool,
    },
    /// The answer to `Engine::history_entries`.
    HistoryEntries {
        id: ItemId,
        request: HistoryRequestId,
        entries: HistoryEntries,
    },
    /// The engine already owns this fully configured native child. Shell must
    /// adopt the exact id or reject the lease; it must never replay the URL.
    NativeTabOpened {
        id: ItemId,
        child: ItemId,
        foreground: bool,
        adoption: NativeTabAdoption,
    },
    NativeTabCloseRequested {
        id: ItemId,
    },
    /// A video the page presents outside itself, in picture in picture, asked
    /// to go back to it. The engine puts it back once the page is on screen,
    /// so the person's tab should come forward, as from its own return button.
    MediaReturnRequested {
        id: ItemId,
    },
    PageOpenBlocked {
        id: ItemId,
        /// The refused page, only when it is an ordinary web address.
        url: Option<String>,
    },
    /// The page asked to open a link in another application. Nothing is
    /// opened until the person allows it.
    ExternalAppRequested {
        id: ItemId,
        url: String,
        app: Option<String>,
        /// The person clicked, rather than the page navigating by itself.
        user_gesture: bool,
        /// Which document asked.
        initiator: crate::navigation::AppLinkSource,
    },
    /// A top-level load was shut because a focus round is running.
    FocusBlocked {
        id: ItemId,
        url: String,
    },
    /// The filter lists refused the page the view's main frame was about to
    /// load; the page that was showing stays, and nothing was requested.
    NavigationBlocked {
        id: ItemId,
        url: String,
        reason: NavigationBlockReason,
        /// The navigation the shell asked for that this refuses, when the
        /// engine can tell; a refused link or redirect names none.
        request: Option<NavigationRequestId>,
        /// False where the engine itself refuses the page (WebKit's content
        /// rules), which allowing the host cannot lift.
        can_continue: bool,
    },
    LinkedDownloadStarted {
        id: ItemId,
    },
    NewWindowRequested {
        id: ItemId,
        url: String,
    },
    PermissionRequested {
        id: ItemId,
        profile: ProfileId,
        /// The committed document that asked. The engine settles an Allow
        /// only while this document is still the view's current one.
        navigation: NavigationPresentationId,
        /// A stop invalidates saved allowances for this document, never refusals.
        require_prompt: bool,
        request: PagePermissionRequest,
    },
    /// The tab's site, or its proxy, asks the person to sign in. The native
    /// request waits until [`Engine::answer_http_auth`] or until the
    /// engine cancels it, which [`EngineEvent::HttpAuthEnded`] reports.
    HttpAuthRequested {
        id: ItemId,
        prompt: crate::http_auth::HttpAuthPrompt,
    },
    /// The engine cancelled this prompt itself: the tab navigated, a newer
    /// challenge replaced it, or it waited too long.
    HttpAuthEnded {
        id: ItemId,
        request: u32,
    },
    /// A download waits for the person on this tab, until
    /// [`Engine::answer_download_permission`] or until the engine gives up on
    /// it, which [`EngineEvent::DownloadPermissionEnded`] reports.
    DownloadPermissionRequested {
        id: ItemId,
        prompt: crate::permissions::DownloadPermissionPrompt,
    },
    /// Every download this prompt held has ended without an answer.
    DownloadPermissionEnded {
        id: ItemId,
        request: u32,
    },
    /// AutoFill was asked for on a page that is not encrypted; nothing is
    /// filled until the person says to.
    InsecureAutofillRequested {
        id: ItemId,
    },
    /// The person sent a site's own sign-in form. Whether it worked is not
    /// known yet. Only profiles that keep passwords are ever told.
    SignInSent {
        id: ItemId,
        sign_in: crate::sign_in::SignIn,
    },
    /// The form of the last [`EngineEvent::SignInSent`] left the page.
    SignInGone {
        id: ItemId,
    },
    /// The person pressed the key in a sign-in field.
    PasswordsRequested {
        id: ItemId,
    },
    DownloadRequested {
        id: ItemId,
        url: String,
    },
    ViewCreationFailed {
        id: ItemId,
    },
    /// The engine has already revoked and physically removed every listed
    /// native controller from the exited browser-process generation. The
    /// shell may recreate an id and must not issue a second id-only close.
    ProfileProcessExited {
        profile: ProfileId,
        ids: Vec<ItemId>,
    },
    /// The exact native-view generation was revoked and physically removed
    /// before this event was emitted. The shell may recreate `id` and must not
    /// send a cleanup close that could race the replacement generation.
    Crashed {
        id: ItemId,
    },
    Captured {
        id: ItemId,
        png: Vec<u8>,
    },
    HtmlExtracted {
        id: ItemId,
        html: String,
        truncated: bool,
    },
    /// The document `read` asked for, with the address it was committed at.
    DocumentRead {
        id: ItemId,
        read: DocumentReadId,
        result: Result<DocumentSnapshot, DocumentReadRefusal>,
    },
    /// Where a find in `id` landed. `query` names the search it answers, so a
    /// result for text since replaced can be told apart.
    FindResult {
        id: ItemId,
        query: String,
        matches: u32,
        /// One-based position of the current match, when the engine knows it.
        active: Option<u32>,
        /// Where that match is seen, in parts of the page's view.
        at: Option<Rect>,
    },
    /// A person clicked the install button the browser showed on the Web
    /// Store listing `extension`, the page `id` has committed.
    StoreButtonClicked {
        id: ItemId,
        extension: String,
    },
    SplitChanged {
        window: WindowId,
        tree: Pane,
    },
    ShortcutPressed {
        item: ItemId,
        command: String,
        at: std::time::Instant,
    },
    /// First release of a held shortcut, before focus has left the page.
    ShortcutReleased {
        item: ItemId,
        pressed: std::time::Instant,
        at: std::time::Instant,
    },
}

#[cfg(test)]
mod user_content_tests {
    use super::*;

    fn script(id: u128) -> UserScript {
        let principal = ScriptPrincipal::Userscript(UserscriptId::from(id + 1_000));
        UserScript {
            id: ScriptId::from(id),
            owner: ScriptOwner::Principal(principal),
            source: "document.documentElement.dataset.zephium = '1'".into(),
            world: World::Isolated(principal),
            matches: MatchSet::all_urls(),
            run_at: RunAt::DocumentStart,
            all_frames: false,
        }
    }

    #[test]
    fn user_content_rejects_cross_principal_worlds() {
        let mut candidate = script(1);
        candidate.world = World::Isolated(ScriptPrincipal::Userscript(UserscriptId::from(9_999)));
        let failure = UserContent {
            scripts: vec![candidate],
            styles: Vec::new(),
        }
        .validate()
        .unwrap_err();
        assert!(matches!(
            failure,
            UserContentApplyFailure::Scripts(refusals)
                if refusals == vec![UserScriptRefusal {
                    registration: script(1).key(),
                    reason: UserScriptRefusalReason::OwnerWorldMismatch,
                }]
        ));
    }

    #[test]
    fn user_content_rejects_duplicate_ids_across_scripts_and_styles() {
        let script = script(2);
        let failure = UserContent {
            scripts: vec![script.clone()],
            styles: vec![UserStyle {
                id: ScriptId::from(2),
                owner: script.owner,
                css: "html { color: black; }".into(),
                matches: MatchSet::all_urls(),
                all_frames: false,
            }],
        }
        .validate()
        .unwrap_err();
        assert!(matches!(
            failure,
            UserContentApplyFailure::Scripts(refusals)
                if refusals.iter().any(|refusal| refusal.registration == script.key()
                    && refusal.reason == UserScriptRefusalReason::DuplicateId)
        ));
    }

    #[test]
    fn user_content_rejects_embedded_nul_before_native_conversion() {
        let mut script = script(3);
        script.source = "prefix\0suffix".into();
        let style = UserStyle {
            id: ScriptId::from(4),
            owner: script.owner,
            css: "html { color: red; }\0html { color: green; }".into(),
            matches: MatchSet::all_urls(),
            all_frames: false,
        };
        let expected = vec![
            UserScriptRefusal {
                registration: script.key(),
                reason: UserScriptRefusalReason::EmbeddedNul,
            },
            UserScriptRefusal {
                registration: style.key(),
                reason: UserScriptRefusalReason::EmbeddedNul,
            },
        ];

        let failure = UserContent {
            scripts: vec![script],
            styles: vec![style],
        }
        .validate()
        .unwrap_err();

        assert_eq!(failure, UserContentApplyFailure::Scripts(expected));
    }

    #[test]
    fn user_content_checks_count_before_walking_untrusted_entries() {
        let content = UserContent {
            scripts: (0..=MAX_USER_SCRIPTS_PER_SCOPE)
                .map(|index| script(index as u128 + 10))
                .collect(),
            styles: Vec::new(),
        };
        assert_eq!(
            content.validate(),
            Err(UserContentApplyFailure::TooManyScripts)
        );
    }

    #[test]
    fn script_identity_is_owner_qualified() {
        let first = script(50);
        let mut second = script(50);
        let second_principal = ScriptPrincipal::Extension(ExtensionInstallId::from(99_999));
        second.owner = ScriptOwner::Principal(second_principal);
        second.world = World::Isolated(second_principal);
        assert_ne!(first.key(), second.key());
        assert!(UserContent {
            scripts: vec![first, second],
            styles: Vec::new(),
        }
        .validate()
        .is_ok());
    }

    #[test]
    fn durable_principal_survives_edits_but_not_delete_and_reinstall() {
        let original = script(60);
        let mut edited = original.clone();
        edited.source = "globalThis.edited = true".into();
        assert_eq!(original.key(), edited.key());

        let reinstalled_principal = ScriptPrincipal::Userscript(UserscriptId::from(61_001));
        let mut reinstalled = edited;
        reinstalled.owner = ScriptOwner::Principal(reinstalled_principal);
        reinstalled.world = World::Isolated(reinstalled_principal);

        assert_eq!(original.id, reinstalled.id);
        assert_ne!(original.key(), reinstalled.key());
    }

    #[test]
    fn per_owner_script_count_is_bounded_below_scope_count() {
        let principal = ScriptPrincipal::Userscript(UserscriptId::from(50_000));
        let content = UserContent {
            scripts: (0..=MAX_USER_SCRIPTS_PER_OWNER)
                .map(|index| {
                    let mut script = script(index as u128 + 1_000);
                    script.owner = ScriptOwner::Principal(principal);
                    script.world = World::Isolated(principal);
                    script
                })
                .collect(),
            styles: Vec::new(),
        };
        assert_eq!(
            content.validate(),
            Err(UserContentApplyFailure::OwnerBudgetExceeded)
        );
    }

    #[test]
    fn retained_budget_counts_compiled_patterns_and_css_expansion() {
        let principal = ScriptPrincipal::Userscript(UserscriptId::from(123));
        let styles = (0..12)
            .map(|index| UserStyle {
                id: ScriptId::from(index + 10_000),
                owner: ScriptOwner::Principal(principal),
                css: std::iter::repeat_n('\u{1f}', MAX_USER_STYLE_BYTES)
                    .collect::<String>()
                    .into(),
                matches: MatchSet::all_urls(),
                all_frames: false,
            })
            .collect();
        let content = UserContent {
            scripts: Vec::new(),
            styles,
        };
        assert_eq!(
            content.validate(),
            Err(UserContentApplyFailure::OwnerBudgetExceeded)
        );
    }
}

#[cfg(test)]
mod native_tab_adoption_tests {
    use super::*;
    #[test]
    fn abandoned_native_tabs_are_rejected_once_after_the_last_clone() {
        let (send, receive) = std::sync::mpsc::channel();
        let lease = NativeTabAdoption::new(move |accepted| send.send(accepted).unwrap());
        let retained = lease.clone();
        drop(lease);
        assert!(receive.try_recv().is_err());
        drop(retained);
        assert!(!receive.recv().unwrap());
        assert!(receive.try_recv().is_err());
    }
    #[test]
    fn a_settled_adoption_cannot_be_rejected_by_a_late_clone() {
        let (send, receive) = std::sync::mpsc::channel();
        let lease = NativeTabAdoption::new(move |accepted| send.send(accepted).unwrap());
        let retained = lease.clone();
        lease.finish(true);
        retained.finish(false);
        drop(lease);
        drop(retained);
        assert!(receive.recv().unwrap());
        assert!(receive.try_recv().is_err());
    }
}

#[cfg(test)]
mod history_entries_tests {
    use super::*;

    fn session(urls: &[&str]) -> Vec<(String, String)> {
        urls.iter()
            .map(|url| (format!("Title of {url}"), (*url).to_owned()))
            .collect()
    }

    #[test]
    fn entries_are_counted_in_steps_from_the_current_one_nearest_first() {
        let list = HistoryEntries::from_session(
            &session(&[
                "https://a.example/",
                "https://b.example/",
                "https://c.example/",
                "https://d.example/",
                "https://e.example/",
            ]),
            2,
        );
        fn steps(entries: &[HistoryEntry]) -> Vec<(i32, &str)> {
            entries
                .iter()
                .map(|entry| (entry.offset, entry.url.as_str()))
                .collect()
        }
        assert_eq!(
            steps(&list.back),
            [(-1, "https://b.example/"), (-2, "https://a.example/")]
        );
        assert_eq!(
            steps(&list.forward),
            [(1, "https://d.example/"), (2, "https://e.example/")]
        );
        assert_eq!(list.back[0].title, "Title of https://b.example/");
    }

    #[test]
    fn each_side_is_bounded_to_the_nearest_entries() {
        let urls: Vec<String> = (0..300)
            .map(|at| format!("https://e{at}.example/"))
            .collect();
        let urls: Vec<&str> = urls.iter().map(String::as_str).collect();
        let list = HistoryEntries::from_session(&session(&urls), 150);
        assert_eq!(list.back.len(), MAX_HISTORY_SIDE);
        assert_eq!(list.forward.len(), MAX_HISTORY_SIDE);
        assert_eq!(list.back[0].offset, -1);
        assert_eq!(list.back.last().unwrap().offset, -(MAX_HISTORY_SIDE as i32));
        assert_eq!(list.forward.last().unwrap().offset, MAX_HISTORY_SIDE as i32);
        assert_eq!(list.back[0].url, "https://e149.example/");
    }

    #[test]
    fn a_blank_start_page_and_unloadable_entries_are_hidden_but_still_count_as_steps() {
        let list = HistoryEntries::from_session(
            &session(&[
                "about:blank",
                "https://a.example/",
                "javascript:alert(1)",
                "https://current.example/",
                "file:///etc/hosts",
                "https://z.example/",
            ]),
            3,
        );
        assert_eq!(
            list.back
                .iter()
                .map(|entry| entry.offset)
                .collect::<Vec<_>>(),
            [-2]
        );
        assert_eq!(
            list.forward
                .iter()
                .map(|entry| entry.offset)
                .collect::<Vec<_>>(),
            [2]
        );
    }

    #[test]
    fn titles_are_cleaned_and_bounded_and_a_bad_index_yields_an_empty_list() {
        let list = HistoryEntries::from_session(
            &[
                (
                    "a\u{7}\nb".to_owned() + &"x".repeat(500),
                    "https://a.example/".into(),
                ),
                ("now".into(), "https://b.example/".into()),
            ],
            1,
        );
        assert!(list.back[0].title.starts_with("abxx"));
        assert!(list.back[0].title.chars().count() <= MAX_HISTORY_TITLE_CHARS);
        assert_eq!(
            HistoryEntries::from_session(&session(&["https://a.example/"]), 9),
            HistoryEntries::default()
        );
    }
}
