//! Floating download indicator: persisted settings, live speed aggregation and
//! the pure state machine that decides what the overlay shows.
//!
//! Everything here is deterministic and clock-injected so the state machine,
//! speed smoothing, aggregation and filename sanitisation can be tested
//! without native windows or a running download.

use crate::ids::ProfileId;
use serde::{Deserialize, Serialize};
use specta::Type;
use std::collections::VecDeque;
use std::time::{Duration, Instant};

/// Preference keys owned by the download indicator. They live in the same
/// flat app-setting store as every other UI preference.
pub const KEY_VISIBILITY: &str = "download-indicator.visibility";
pub const KEY_COMPLETION: &str = "download-indicator.completion";
pub const KEY_SHOW_PERCENTAGE: &str = "download-indicator.show-percentage";
pub const KEY_SHOW_SPEED: &str = "download-indicator.show-speed";
pub const KEY_STYLE: &str = "download-indicator.style";
pub const KEY_POSITION: &str = "download-indicator.position";
pub const PREFERENCE_KEYS: &[&str] = &[
    KEY_VISIBILITY,
    KEY_COMPLETION,
    KEY_SHOW_PERCENTAGE,
    KEY_SHOW_SPEED,
    KEY_STYLE,
    KEY_POSITION,
];

/// How long the finished state stays by default before the indicator leaves.
pub const DEFAULT_COMPLETION_MS: u64 = 3_000;
/// How many settled downloads the compact list remembers.
pub const RECENT_ENTRIES: usize = 8;
/// Progress samples closer together than this are ignored: a burst of native
/// callbacks must not turn into a division by a near-zero interval.
const MIN_SAMPLE: Duration = Duration::from_millis(50);
/// A transfer that has not advanced for this long reports zero speed.
const STALL: Duration = Duration::from_millis(1_000);
/// Weight of the newest sample in the exponential moving average.
const EMA_ALPHA: f64 = 0.3;
const MAX_FILENAME_CHARS: usize = 180;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, Default)]
#[serde(rename_all = "snake_case")]
pub enum IndicatorVisibility {
    /// Show only while a download is active, or briefly when one settles.
    #[default]
    Activity,
    /// Keep an idle pill on screen too.
    Always,
    /// Never draw the indicator, while still tracking downloads.
    Off,
}

impl IndicatorVisibility {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "activity" => Some(Self::Activity),
            "always" => Some(Self::Always),
            "off" => Some(Self::Off),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, Default)]
pub enum CompletionHold {
    #[serde(rename = "2")]
    Seconds2,
    #[default]
    #[serde(rename = "3")]
    Seconds3,
    #[serde(rename = "5")]
    Seconds5,
    #[serde(rename = "10")]
    Seconds10,
    /// Keep the settled state until the person dismisses it.
    #[serde(rename = "manual")]
    Manual,
}

impl CompletionHold {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "2" => Some(Self::Seconds2),
            "3" => Some(Self::Seconds3),
            "5" => Some(Self::Seconds5),
            "10" => Some(Self::Seconds10),
            "manual" => Some(Self::Manual),
            _ => None,
        }
    }

    pub fn millis(self) -> Option<u64> {
        match self {
            Self::Seconds2 => Some(2_000),
            Self::Seconds3 => Some(3_000),
            Self::Seconds5 => Some(5_000),
            Self::Seconds10 => Some(10_000),
            Self::Manual => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, Default)]
#[serde(rename_all = "snake_case")]
pub enum IndicatorStyle {
    #[default]
    Detailed,
    Compact,
}

impl IndicatorStyle {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "detailed" => Some(Self::Detailed),
            "compact" => Some(Self::Compact),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, Default)]
#[serde(rename_all = "kebab-case")]
pub enum IndicatorPosition {
    #[default]
    TopRight,
    TopLeft,
    BottomRight,
    BottomLeft,
}

impl IndicatorPosition {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "top-right" => Some(Self::TopRight),
            "top-left" => Some(Self::TopLeft),
            "bottom-right" => Some(Self::BottomRight),
            "bottom-left" => Some(Self::BottomLeft),
            _ => None,
        }
    }
}

/// Persisted download indicator preferences. Unknown or malformed stored
/// values fall back to the default for that field alone.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(default)]
pub struct DownloadIndicatorSettings {
    pub visibility: IndicatorVisibility,
    pub completion: CompletionHold,
    pub show_percentage: bool,
    pub show_speed: bool,
    pub style: IndicatorStyle,
    pub position: IndicatorPosition,
}

impl Default for DownloadIndicatorSettings {
    fn default() -> Self {
        Self {
            visibility: IndicatorVisibility::Activity,
            completion: CompletionHold::Seconds3,
            show_percentage: true,
            show_speed: true,
            style: IndicatorStyle::Detailed,
            position: IndicatorPosition::TopRight,
        }
    }
}

impl DownloadIndicatorSettings {
    /// Reads settings from a flat key/value source. Missing, unknown and
    /// malformed values keep their defaults.
    pub fn from_lookup(lookup: impl Fn(&str) -> Option<String>) -> Self {
        let mut settings = Self::default();
        if let Some(value) = lookup(KEY_VISIBILITY) {
            settings.visibility = IndicatorVisibility::parse(&value).unwrap_or_default();
        }
        if let Some(value) = lookup(KEY_COMPLETION) {
            settings.completion = CompletionHold::parse(&value).unwrap_or_default();
        }
        if let Some(value) = lookup(KEY_SHOW_PERCENTAGE) {
            if let Some(parsed) = parse_bool(&value) {
                settings.show_percentage = parsed;
            }
        }
        if let Some(value) = lookup(KEY_SHOW_SPEED) {
            if let Some(parsed) = parse_bool(&value) {
                settings.show_speed = parsed;
            }
        }
        if let Some(value) = lookup(KEY_STYLE) {
            settings.style = IndicatorStyle::parse(&value).unwrap_or_default();
        }
        if let Some(value) = lookup(KEY_POSITION) {
            settings.position = IndicatorPosition::parse(&value).unwrap_or_default();
        }
        settings
    }

    /// Deserialises a JSON object, falling back to defaults for any field
    /// that is missing or malformed.
    pub fn from_json(text: &str) -> Self {
        serde_json::from_str::<Self>(text).unwrap_or_default()
    }
}

fn parse_bool(value: &str) -> Option<bool> {
    match value {
        "true" => Some(true),
        "false" => Some(false),
        _ => None,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum IndicatorPhase {
    Idle,
    Downloading,
    Completed,
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum IndicatorEntryState {
    /// Admitted; waiting for its destination before bytes can flow.
    Starting,
    /// Held back by a site permission question or a native save dialog.
    Waiting,
    Downloading,
    Paused,
    /// Received in full and waiting for the person to keep or delete it.
    Held,
    Completed,
    Failed,
    Cancelled,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type)]
pub struct DownloadIndicatorEntry {
    pub id: String,
    pub filename: String,
    pub state: IndicatorEntryState,
    #[specta(type = f64)]
    pub received: u64,
    #[specta(type = f64)]
    pub total: Option<u64>,
    /// Whole percent, only when the total is known and positive.
    pub percent: Option<u8>,
    #[specta(type = f64)]
    pub speed_bps: u64,
    pub speed_text: String,
    pub can_cancel: bool,
    pub can_open: bool,
    pub can_reveal: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type)]
pub struct DownloadIndicatorSnapshot {
    pub phase: IndicatorPhase,
    pub active_count: u32,
    #[specta(type = f64)]
    pub total_speed_bps: u64,
    pub total_speed_text: String,
    #[specta(type = f64)]
    pub received_total: u64,
    pub received_text: String,
    /// Present only when every active transfer reports a positive total.
    #[specta(type = f64)]
    pub total: Option<u64>,
    /// Combined percent, only when every active transfer has a known total.
    pub percent: Option<u8>,
    pub entries: Vec<DownloadIndicatorEntry>,
    /// Milliseconds since the most recent transfer settled, for the hold timer.
    #[specta(type = f64)]
    pub settled_ago_ms: Option<u64>,
    /// Whether that settle was a successful completion.
    pub settled_ok: bool,
}

impl DownloadIndicatorSnapshot {
    /// What the overlay should draw right now, applying the visibility and
    /// completion-hold preferences. `hovered` pauses the hold.
    pub fn display(&self, settings: &DownloadIndicatorSettings, hovered: bool) -> IndicatorDisplay {
        if settings.visibility == IndicatorVisibility::Off {
            return IndicatorDisplay::Hidden;
        }
        match self.phase {
            IndicatorPhase::Downloading => IndicatorDisplay::Downloading,
            IndicatorPhase::Idle => {
                if settings.visibility == IndicatorVisibility::Always {
                    IndicatorDisplay::Idle
                } else {
                    IndicatorDisplay::Hidden
                }
            }
            IndicatorPhase::Completed | IndicatorPhase::Failed => {
                let settled = if self.phase == IndicatorPhase::Completed {
                    IndicatorDisplay::Completed
                } else {
                    IndicatorDisplay::Failed
                };
                if hovered {
                    return settled;
                }
                let expired = match settings.completion.millis() {
                    None => false,
                    Some(hold) => self.settled_ago_ms.is_some_and(|ago| ago >= hold),
                };
                if !expired {
                    settled
                } else if settings.visibility == IndicatorVisibility::Always {
                    IndicatorDisplay::Idle
                } else {
                    IndicatorDisplay::Hidden
                }
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IndicatorDisplay {
    Hidden,
    Idle,
    Downloading,
    Completed,
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IndicatorOutcome {
    Completed,
    Failed,
    Cancelled,
}

struct Active {
    profile: ProfileId,
    id: String,
    filename: String,
    received: u64,
    total: Option<u64>,
    speed_bps: f64,
    last_received: u64,
    last_sample: Instant,
    state: IndicatorEntryState,
}

struct Settled {
    profile: ProfileId,
    id: String,
    filename: String,
    state: IndicatorEntryState,
    received: u64,
    total: Option<u64>,
    ok: bool,
    finished_at: Instant,
    has_destination: bool,
}

/// Main-thread tracker fed by the native download coordinator.
#[derive(Default)]
pub struct IndicatorTracker {
    active: Vec<Active>,
    recent: VecDeque<Settled>,
}

impl IndicatorTracker {
    pub fn new() -> Self {
        Self::default()
    }

    /// A native download was admitted. Re-using an id replaces the old row.
    pub fn started(
        &mut self,
        profile: ProfileId,
        id: &str,
        filename: &str,
        total: Option<u64>,
        now: Instant,
    ) {
        self.active.retain(|entry| entry.id != id);
        self.active.push(Active {
            profile,
            id: id.to_owned(),
            filename: sanitize_filename(filename),
            received: 0,
            total: total.filter(|value| *value > 0),
            speed_bps: 0.0,
            last_received: 0,
            last_sample: now,
            state: IndicatorEntryState::Starting,
        });
    }

    /// The transfer cannot move until the person answers: a site's download
    /// question or a native save dialog. Its speed drops to zero.
    pub fn waiting(&mut self, profile: ProfileId, id: &str) {
        if let Some(entry) = self
            .active
            .iter_mut()
            .find(|entry| entry.id == id && entry.profile == profile)
        {
            if entry.state != IndicatorEntryState::Held {
                entry.state = IndicatorEntryState::Waiting;
                entry.speed_bps = 0.0;
            }
        }
    }

    /// The transfer arrived in full but its type needs the person's decision
    /// before the file is placed among their files.
    pub fn held(&mut self, profile: ProfileId, id: &str) {
        if let Some(entry) = self
            .active
            .iter_mut()
            .find(|entry| entry.id == id && entry.profile == profile)
        {
            entry.state = IndicatorEntryState::Held;
            entry.speed_bps = 0.0;
            // A held file was received in full and waits only for the
            // person: its ring is complete, never the last sample's share.
            match entry.total {
                Some(total) if total > 0 => entry.received = total,
                _ if entry.received > 0 => entry.total = Some(entry.received),
                _ => {}
            }
        }
    }

    /// Takes a transfer off the list without a result: it was handed to
    /// another downloader before it wrote anything.
    pub fn withdraw(&mut self, profile: ProfileId, id: &str) {
        self.active
            .retain(|entry| !(entry.id == id && entry.profile == profile));
    }

    /// Updates progress from a sampling tick. Samples closer together than
    /// `MIN_SAMPLE` are ignored; a stalled transfer decays to zero speed.
    pub fn progress(
        &mut self,
        profile: ProfileId,
        id: &str,
        received: u64,
        total: Option<u64>,
        now: Instant,
    ) {
        let Some(entry) = self
            .active
            .iter_mut()
            .find(|entry| entry.id == id && entry.profile == profile)
        else {
            return;
        };
        if entry.state == IndicatorEntryState::Paused {
            return;
        }
        entry.state = IndicatorEntryState::Downloading;
        if let Some(total) = total.filter(|value| *value > 0) {
            entry.total = Some(total);
        }
        let elapsed = now.saturating_duration_since(entry.last_sample);
        if elapsed < MIN_SAMPLE {
            return;
        }
        let delta = received.saturating_sub(entry.last_received);
        let instant = delta as f64 / elapsed.as_secs_f64();
        entry.speed_bps = if entry.last_received == 0 && entry.speed_bps == 0.0 {
            instant
        } else {
            EMA_ALPHA * instant + (1.0 - EMA_ALPHA) * entry.speed_bps
        };
        entry.received = received;
        entry.last_received = received;
        entry.last_sample = now;
    }

    pub fn paused(&mut self, profile: ProfileId, id: &str) {
        if let Some(entry) = self
            .active
            .iter_mut()
            .find(|entry| entry.id == id && entry.profile == profile)
        {
            entry.state = IndicatorEntryState::Paused;
            entry.speed_bps = 0.0;
        }
    }

    /// A transfer reached a terminal state. Removes it from the active set and
    /// records it in the bounded recent list.
    #[allow(clippy::too_many_arguments)]
    pub fn finished(
        &mut self,
        profile: ProfileId,
        id: &str,
        filename: &str,
        outcome: IndicatorOutcome,
        destination: bool,
        received: u64,
        total: Option<u64>,
        now: Instant,
    ) {
        let previous = self
            .active
            .iter()
            .position(|entry| entry.id == id && entry.profile == profile)
            .map(|index| self.active.remove(index));
        let (filename, received, total) = match previous {
            Some(entry) => (
                if filename.is_empty() {
                    entry.filename
                } else {
                    sanitize_filename(filename)
                },
                if received > 0 {
                    received
                } else {
                    entry.received
                },
                total.filter(|value| *value > 0).or(entry.total),
            ),
            None => (
                sanitize_filename(filename),
                received,
                total.filter(|value| *value > 0),
            ),
        };
        let (state, ok) = match outcome {
            IndicatorOutcome::Completed => (IndicatorEntryState::Completed, true),
            IndicatorOutcome::Failed => (IndicatorEntryState::Failed, false),
            IndicatorOutcome::Cancelled => (IndicatorEntryState::Cancelled, false),
        };
        self.recent.push_front(Settled {
            profile,
            id: id.to_owned(),
            filename,
            state,
            received,
            total,
            ok,
            finished_at: now,
            has_destination: destination && ok,
        });
        // Bounded per profile, and globally bounded across profiles.
        let mut kept = 0usize;
        self.recent.retain(|entry| {
            if entry.profile != profile {
                return true;
            }
            kept += 1;
            kept <= RECENT_ENTRIES
        });
        while self.recent.len() > RECENT_ENTRIES * 8 {
            self.recent.pop_back();
        }
    }

    /// Drops every row belonging to a profile that is being retired.
    pub fn forget(&mut self, profile: ProfileId) {
        self.active.retain(|entry| entry.profile != profile);
        self.recent.retain(|entry| entry.profile != profile);
    }

    /// Whether any download is still active for any profile.
    pub fn has_active(&self) -> bool {
        !self.active.is_empty()
    }

    fn speed_at(entry: &Active, now: Instant) -> u64 {
        if matches!(
            entry.state,
            IndicatorEntryState::Paused | IndicatorEntryState::Waiting | IndicatorEntryState::Held
        ) {
            return 0;
        }
        if now.saturating_duration_since(entry.last_sample) > STALL {
            return 0;
        }
        entry.speed_bps.max(0.0).round() as u64
    }

    pub fn snapshot(&self, profile: ProfileId, now: Instant) -> DownloadIndicatorSnapshot {
        let active: Vec<&Active> = self
            .active
            .iter()
            .filter(|entry| entry.profile == profile)
            .collect();
        let active_count = active.len() as u32;
        let mut entries = Vec::new();
        let mut total_speed = 0u64;
        let mut received_total = 0u64;
        let mut all_known = !active.is_empty();
        let mut total_sum = 0u64;
        for entry in &active {
            let speed = Self::speed_at(entry, now);
            total_speed = total_speed.saturating_add(speed);
            received_total = received_total.saturating_add(entry.received);
            let percent = match entry.total {
                Some(total) if total > 0 => {
                    total_sum = total_sum.saturating_add(total);
                    Some(percent_of(entry.received, total))
                }
                _ => {
                    all_known = false;
                    None
                }
            };
            entries.push(DownloadIndicatorEntry {
                id: entry.id.clone(),
                filename: entry.filename.clone(),
                state: entry.state,
                received: entry.received,
                total: entry.total,
                percent,
                speed_bps: speed,
                speed_text: format_speed(speed),
                can_cancel: entry.state != IndicatorEntryState::Held,
                can_open: false,
                can_reveal: false,
            });
        }
        let combined_percent = if all_known && total_sum > 0 {
            Some(percent_of(received_total, total_sum))
        } else {
            None
        };
        let combined_total = if all_known { Some(total_sum) } else { None };
        let settled = self.recent.iter().find(|entry| entry.profile == profile);
        for entry in self
            .recent
            .iter()
            .filter(|entry| entry.profile == profile)
            .take(RECENT_ENTRIES)
        {
            entries.push(DownloadIndicatorEntry {
                id: entry.id.clone(),
                filename: entry.filename.clone(),
                state: entry.state,
                received: entry.received,
                total: entry.total,
                percent: entry
                    .total
                    .and_then(|total| (total > 0).then(|| percent_of(entry.received, total))),
                speed_bps: 0,
                speed_text: format_speed(0),
                can_cancel: false,
                can_open: entry.state == IndicatorEntryState::Completed,
                can_reveal: entry.state == IndicatorEntryState::Completed && entry.has_destination,
            });
        }
        let phase = if active_count > 0 {
            IndicatorPhase::Downloading
        } else {
            match settled {
                Some(entry) if entry.ok => IndicatorPhase::Completed,
                Some(_) => IndicatorPhase::Failed,
                None => IndicatorPhase::Idle,
            }
        };
        DownloadIndicatorSnapshot {
            phase,
            active_count,
            total_speed_bps: total_speed,
            total_speed_text: format_speed(total_speed),
            received_total,
            received_text: format_bytes(received_total),
            total: combined_total,
            percent: combined_percent,
            entries,
            settled_ago_ms: settled
                .map(|entry| now.saturating_duration_since(entry.finished_at).as_millis() as u64),
            settled_ok: settled.is_some_and(|entry| entry.ok),
        }
    }
}

fn percent_of(received: u64, total: u64) -> u8 {
    if total == 0 {
        return 0;
    }
    ((received.min(total) as f64 / total as f64) * 100.0).round() as u8
}

/// Human-readable transfer speed using binary units: `0 B/s`, `450 KB/s`,
/// `1.2 MB/s`, `3.4 GB/s`.
pub fn format_speed(bps: u64) -> String {
    if bps < 1024 {
        return format!("{bps} B/s");
    }
    let (value, unit) = scale_units(bps as f64);
    format!("{} {unit}/s", format_scaled(value))
}

/// Human-readable byte size using binary units: `2.4 MB`.
pub fn format_bytes(bytes: u64) -> String {
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let (value, unit) = scale_units(bytes as f64);
    format!("{} {unit}", format_scaled(value))
}

fn scale_units(mut value: f64) -> (f64, &'static str) {
    let units = ["KB", "MB", "GB", "TB"];
    let mut index = 0;
    value /= 1024.0;
    while value >= 1024.0 && index < units.len() - 1 {
        value /= 1024.0;
        index += 1;
    }
    (value, units[index])
}

fn format_scaled(value: f64) -> String {
    if value < 10.0 {
        format!("{value:.1}")
    } else {
        format!("{value:.0}")
    }
}

/// A filename safe to show in the overlay: the basename only, without
/// control, bidirectional or zero-width characters, bounded in length.
pub fn sanitize_filename(raw: &str) -> String {
    let base = raw.rsplit(['/', '\\']).next().unwrap_or(raw);
    let mut cleaned = String::with_capacity(base.len().min(MAX_FILENAME_CHARS));
    for character in base.chars() {
        if character.is_control()
            || matches!(
                character,
                '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{feff}'
            )
        {
            continue;
        }
        cleaned.push(character);
    }
    let cleaned = cleaned.trim().trim_matches('.').trim();
    if cleaned.is_empty() {
        return "download".into();
    }
    if cleaned.chars().count() > MAX_FILENAME_CHARS {
        cleaned.chars().take(MAX_FILENAME_CHARS).collect()
    } else {
        cleaned.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn profile() -> ProfileId {
        ProfileId::generate()
    }

    #[test]
    fn settings_defaults_match_the_brief_and_round_trip() {
        let defaults = DownloadIndicatorSettings::default();
        assert_eq!(defaults.visibility, IndicatorVisibility::Activity);
        assert_eq!(defaults.completion, CompletionHold::Seconds3);
        assert!(defaults.show_percentage);
        assert!(defaults.show_speed);
        assert_eq!(defaults.style, IndicatorStyle::Detailed);
        assert_eq!(defaults.position, IndicatorPosition::TopRight);
        assert_eq!(CompletionHold::default().millis(), Some(3_000));
        let json = serde_json::to_string(&defaults).unwrap();
        assert_eq!(
            serde_json::from_str::<DownloadIndicatorSettings>(&json).unwrap(),
            defaults
        );
    }

    #[test]
    fn settings_lookup_keeps_defaults_for_unknown_or_malformed_values() {
        let settings = DownloadIndicatorSettings::from_lookup(|key| match key {
            KEY_VISIBILITY => Some("always".into()),
            KEY_COMPLETION => Some("nonsense".into()),
            KEY_SHOW_PERCENTAGE => Some("maybe".into()),
            KEY_SHOW_SPEED => Some("false".into()),
            KEY_STYLE => Some("compact".into()),
            KEY_POSITION => Some("bottom-left".into()),
            _ => None,
        });
        assert_eq!(settings.visibility, IndicatorVisibility::Always);
        assert_eq!(settings.completion, CompletionHold::Seconds3);
        assert!(settings.show_percentage);
        assert!(!settings.show_speed);
        assert_eq!(settings.style, IndicatorStyle::Compact);
        assert_eq!(settings.position, IndicatorPosition::BottomLeft);
    }

    #[test]
    fn settings_json_falls_back_on_malformed_input() {
        let valid = DownloadIndicatorSettings::from_json(
            r#"{"visibility":"off","completion":"manual","show_percentage":false,"show_speed":false,"style":"compact","position":"top-left"}"#,
        );
        assert_eq!(valid.visibility, IndicatorVisibility::Off);
        assert_eq!(valid.completion, CompletionHold::Manual);
        assert!(!valid.show_percentage);
        assert!(!valid.show_speed);
        assert_eq!(valid.style, IndicatorStyle::Compact);
        assert_eq!(valid.position, IndicatorPosition::TopLeft);
        let partial = DownloadIndicatorSettings::from_json(r#"{"visibility":"always"}"#);
        assert_eq!(partial.visibility, IndicatorVisibility::Always);
        assert_eq!(partial.completion, CompletionHold::Seconds3);
        assert_eq!(
            DownloadIndicatorSettings::from_json("{not json"),
            DownloadIndicatorSettings::default()
        );
        assert_eq!(
            DownloadIndicatorSettings::from_json(r#"{"completion":"never"}"#),
            DownloadIndicatorSettings::default()
        );
    }

    #[test]
    fn speed_uses_an_ema_and_ignores_too_close_samples() {
        let p = profile();
        let start = Instant::now();
        let mut tracker = IndicatorTracker::new();
        tracker.started(p, "a", "file.bin", Some(4_000_000), start);
        // Below the 50 ms floor: ignored entirely.
        tracker.progress(
            p,
            "a",
            10_000,
            Some(4_000_000),
            start + Duration::from_millis(10),
        );
        let first = tracker.snapshot(p, start + Duration::from_millis(10));
        assert_eq!(first.total_speed_bps, 0);
        assert_eq!(first.received_total, 0);
        // 250 KB in 250 ms -> 1 MB/s seed sample.
        tracker.progress(
            p,
            "a",
            250_000,
            Some(4_000_000),
            start + Duration::from_millis(250),
        );
        let seeded = tracker.snapshot(p, start + Duration::from_millis(250));
        assert_eq!(seeded.total_speed_bps, 1_000_000);
        // Another 500 KB in 250 ms -> 2 MB/s instant; EMA = 0.3 * 2 + 0.7 * 1 = 1.3 MB/s.
        tracker.progress(
            p,
            "a",
            750_000,
            Some(4_000_000),
            start + Duration::from_millis(500),
        );
        let smoothed = tracker.snapshot(p, start + Duration::from_millis(500));
        assert_eq!(smoothed.total_speed_bps, 1_300_000);
        assert_eq!(smoothed.total_speed_text, "1.2 MB/s");
    }

    #[test]
    fn speed_decays_to_zero_after_a_stall() {
        let p = profile();
        let start = Instant::now();
        let mut tracker = IndicatorTracker::new();
        tracker.started(p, "a", "file.bin", Some(4_000_000), start);
        tracker.progress(
            p,
            "a",
            250_000,
            Some(4_000_000),
            start + Duration::from_millis(250),
        );
        assert!(
            tracker
                .snapshot(p, start + Duration::from_millis(250))
                .total_speed_bps
                > 0
        );
        let stalled = tracker.snapshot(
            p,
            start + Duration::from_millis(250) + STALL + Duration::from_millis(1),
        );
        assert_eq!(stalled.total_speed_bps, 0);
        assert_eq!(stalled.total_speed_text, "0 B/s");
        assert_eq!(stalled.phase, IndicatorPhase::Downloading);
    }

    #[test]
    fn formatting_covers_every_unit() {
        assert_eq!(format_speed(0), "0 B/s");
        assert_eq!(format_speed(512), "512 B/s");
        assert_eq!(format_speed(450 * 1024), "450 KB/s");
        assert_eq!(format_speed(1_258_291), "1.2 MB/s");
        assert_eq!(format_speed(3_650_722_201), "3.4 GB/s");
        assert_eq!(format_bytes(0), "0 B");
        assert_eq!(format_bytes(1023), "1023 B");
        assert_eq!(format_bytes(1024), "1.0 KB");
        assert_eq!(format_bytes(2_516_582), "2.4 MB");
        assert_eq!(format_bytes(450 * 1024), "450 KB");
    }

    #[test]
    fn single_download_reports_percentage_only_when_total_is_known() {
        let p = profile();
        let start = Instant::now();
        let mut tracker = IndicatorTracker::new();
        tracker.started(p, "a", "report.pdf", Some(1000), start);
        tracker.progress(p, "a", 250, Some(1000), start + Duration::from_millis(200));
        let known = tracker.snapshot(p, start + Duration::from_millis(200));
        assert_eq!(known.phase, IndicatorPhase::Downloading);
        assert_eq!(known.active_count, 1);
        assert_eq!(known.percent, Some(25));
        assert_eq!(known.total, Some(1000));
        assert_eq!(known.entries.len(), 1);
        assert_eq!(known.entries[0].percent, Some(25));
        assert_eq!(known.entries[0].filename, "report.pdf");
        assert!(known.entries[0].can_cancel);

        let mut unknown = IndicatorTracker::new();
        unknown.started(p, "b", "stream.bin", None, start);
        unknown.progress(p, "b", 2048, None, start + Duration::from_millis(200));
        let indeterminate = unknown.snapshot(p, start + Duration::from_millis(200));
        assert_eq!(indeterminate.percent, None);
        assert_eq!(indeterminate.total, None);
        assert_eq!(indeterminate.received_total, 2048);
        assert_eq!(indeterminate.received_text, "2.0 KB");
        assert_eq!(indeterminate.entries[0].percent, None);
    }

    #[test]
    fn multiple_downloads_aggregate_and_require_all_totals_for_percent() {
        let p = profile();
        let start = Instant::now();
        let mut tracker = IndicatorTracker::new();
        tracker.started(p, "a", "one.bin", Some(1000), start);
        tracker.started(p, "b", "two.bin", Some(3000), start);
        tracker.progress(p, "a", 250, Some(1000), start + Duration::from_millis(200));
        tracker.progress(p, "b", 750, Some(3000), start + Duration::from_millis(200));
        let both = tracker.snapshot(p, start + Duration::from_millis(200));
        assert_eq!(both.active_count, 2);
        assert_eq!(both.received_total, 1000);
        assert_eq!(both.total, Some(4000));
        assert_eq!(both.percent, Some(25));
        assert_eq!(both.total_speed_bps, 2 * 2_500);
        assert_eq!(both.entries.len(), 2);

        tracker.started(p, "c", "three.bin", None, start);
        let mixed = tracker.snapshot(p, start + Duration::from_millis(200));
        assert_eq!(mixed.active_count, 3);
        assert_eq!(mixed.total, None);
        assert_eq!(mixed.percent, None);
        assert_eq!(mixed.received_total, 1000);
    }

    #[test]
    fn completed_holds_only_after_the_last_active_download_finishes() {
        let p = profile();
        let start = Instant::now();
        let mut tracker = IndicatorTracker::new();
        tracker.started(p, "a", "one.bin", Some(100), start);
        tracker.started(p, "b", "two.bin", Some(200), start);
        tracker.finished(
            p,
            "a",
            "one.bin",
            IndicatorOutcome::Completed,
            true,
            100,
            Some(100),
            start + Duration::from_millis(500),
        );
        let halfway = tracker.snapshot(p, start + Duration::from_millis(500));
        assert_eq!(halfway.phase, IndicatorPhase::Downloading);
        assert_eq!(halfway.active_count, 1);
        assert!(halfway
            .entries
            .iter()
            .any(|entry| entry.state == IndicatorEntryState::Completed));

        let done_at = start + Duration::from_millis(900);
        tracker.finished(
            p,
            "b",
            "two.bin",
            IndicatorOutcome::Completed,
            true,
            200,
            Some(200),
            done_at,
        );
        let done = tracker.snapshot(p, done_at);
        assert_eq!(done.phase, IndicatorPhase::Completed);
        assert!(done.settled_ok);
        assert_eq!(done.active_count, 0);
        let activity = DownloadIndicatorSettings::default();
        assert_eq!(done.display(&activity, false), IndicatorDisplay::Completed);
        // Hovering pauses the hold indefinitely.
        let much_later = tracker.snapshot(p, done_at + Duration::from_secs(60));
        assert_eq!(
            much_later.display(&activity, true),
            IndicatorDisplay::Completed
        );
        // Without hover the 3 second default hides an activity-only pill.
        assert_eq!(
            much_later.display(&activity, false),
            IndicatorDisplay::Hidden
        );

        let always = DownloadIndicatorSettings {
            visibility: IndicatorVisibility::Always,
            ..Default::default()
        };
        assert_eq!(much_later.display(&always, false), IndicatorDisplay::Idle);
        let manual = DownloadIndicatorSettings {
            completion: CompletionHold::Manual,
            ..Default::default()
        };
        assert_eq!(
            much_later.display(&manual, false),
            IndicatorDisplay::Completed
        );
        let off = DownloadIndicatorSettings {
            visibility: IndicatorVisibility::Off,
            ..Default::default()
        };
        assert_eq!(done.display(&off, false), IndicatorDisplay::Hidden);
    }

    #[test]
    fn failed_and_cancelled_downloads_never_show_completed() {
        let p = profile();
        let start = Instant::now();
        let settings = DownloadIndicatorSettings::default();
        for outcome in [IndicatorOutcome::Failed, IndicatorOutcome::Cancelled] {
            let mut tracker = IndicatorTracker::new();
            tracker.started(p, "a", "one.bin", Some(100), start);
            tracker.finished(
                p,
                "a",
                "one.bin",
                outcome,
                false,
                10,
                Some(100),
                start + Duration::from_millis(200),
            );
            let snapshot = tracker.snapshot(p, start + Duration::from_millis(200));
            assert_eq!(snapshot.phase, IndicatorPhase::Failed);
            assert!(!snapshot.settled_ok);
            assert_eq!(snapshot.display(&settings, false), IndicatorDisplay::Failed);
            assert_ne!(
                snapshot.display(&settings, false),
                IndicatorDisplay::Completed
            );
            let entry = &snapshot.entries[0];
            assert!(!entry.can_open);
            assert!(!entry.can_reveal);
        }
    }

    #[test]
    fn a_new_download_cancels_the_completed_hold() {
        let p = profile();
        let start = Instant::now();
        let settings = DownloadIndicatorSettings::default();
        let mut tracker = IndicatorTracker::new();
        tracker.started(p, "a", "one.bin", Some(100), start);
        tracker.finished(
            p,
            "a",
            "one.bin",
            IndicatorOutcome::Completed,
            true,
            100,
            Some(100),
            start + Duration::from_millis(100),
        );
        assert_eq!(
            tracker
                .snapshot(p, start + Duration::from_millis(200))
                .display(&settings, false),
            IndicatorDisplay::Completed
        );
        tracker.started(p, "b", "two.bin", None, start + Duration::from_millis(500));
        let snapshot = tracker.snapshot(p, start + Duration::from_millis(500));
        assert_eq!(snapshot.phase, IndicatorPhase::Downloading);
        assert_eq!(
            snapshot.display(&settings, false),
            IndicatorDisplay::Downloading
        );
        // The settled row remains available in the list.
        assert!(snapshot
            .entries
            .iter()
            .any(|entry| entry.id == "a" && entry.can_open));
    }

    #[test]
    fn recent_list_is_bounded_and_newest_first() {
        let p = profile();
        let start = Instant::now();
        let mut tracker = IndicatorTracker::new();
        for index in 0..20 {
            let id = format!("id-{index}");
            tracker.started(p, &id, "file.bin", Some(10), start);
            tracker.finished(
                p,
                &id,
                "file.bin",
                IndicatorOutcome::Completed,
                true,
                10,
                Some(10),
                start + Duration::from_millis(index),
            );
        }
        let snapshot = tracker.snapshot(p, start + Duration::from_millis(20));
        assert_eq!(snapshot.entries.len(), RECENT_ENTRIES);
        assert_eq!(snapshot.entries[0].id, "id-19");
        assert_eq!(snapshot.entries[RECENT_ENTRIES - 1].id, "id-12");
    }

    #[test]
    fn paused_downloads_report_no_speed_and_forget_drops_a_profile() {
        let p = profile();
        let other = profile();
        let start = Instant::now();
        let mut tracker = IndicatorTracker::new();
        tracker.started(p, "a", "one.bin", Some(1000), start);
        tracker.progress(p, "a", 500, Some(1000), start + Duration::from_millis(200));
        tracker.paused(p, "a");
        let paused = tracker.snapshot(p, start + Duration::from_millis(200));
        assert_eq!(paused.entries[0].state, IndicatorEntryState::Paused);
        assert_eq!(paused.total_speed_bps, 0);
        assert_eq!(paused.percent, Some(50));
        tracker.started(other, "b", "other.bin", None, start);
        tracker.finished(
            p,
            "a",
            "one.bin",
            IndicatorOutcome::Cancelled,
            false,
            500,
            Some(1000),
            start + Duration::from_millis(300),
        );
        tracker.forget(p);
        let gone = tracker.snapshot(p, start + Duration::from_millis(300));
        assert_eq!(gone.phase, IndicatorPhase::Idle);
        assert!(gone.entries.is_empty());
        assert!(tracker.has_active());
    }

    #[test]
    fn filenames_are_sanitised_before_display() {
        assert_eq!(
            sanitize_filename("C:\\Users\\me\\Downloads\\report.pdf"),
            "report.pdf"
        );
        assert_eq!(sanitize_filename("/home/me/../evil.sh"), "evil.sh");
        assert_eq!(
            sanitize_filename("  \u{202e}invoice\u{0007}.exe  "),
            "invoice.exe"
        );
        assert_eq!(sanitize_filename(".."), "download");
        assert_eq!(sanitize_filename(""), "download");
        assert_eq!(sanitize_filename("folder/"), "download");
        let long = "a".repeat(400);
        assert_eq!(sanitize_filename(&long).chars().count(), MAX_FILENAME_CHARS);
        let p = profile();
        let mut tracker = IndicatorTracker::new();
        tracker.started(
            p,
            "a",
            "C:\\tmp\\..\\\u{0000}weird\u{200f}.txt",
            Some(1),
            Instant::now(),
        );
        let snapshot = tracker.snapshot(p, Instant::now());
        assert_eq!(snapshot.entries[0].filename, "weird.txt");
    }

    #[test]
    fn waiting_permission_is_explicit_until_bytes_flow() {
        let p = profile();
        let start = Instant::now();
        let mut tracker = IndicatorTracker::new();
        tracker.started(p, "a", "setup.exe", Some(16_934_974), start);
        let started = tracker.snapshot(p, start);
        assert_eq!(started.phase, IndicatorPhase::Downloading);
        assert_eq!(started.entries[0].state, IndicatorEntryState::Starting);
        assert_eq!(started.entries[0].percent, Some(0));
        assert!(started.entries[0].can_cancel);

        tracker.waiting(p, "a");
        let waiting = tracker.snapshot(p, start + Duration::from_secs(30));
        assert_eq!(waiting.entries[0].state, IndicatorEntryState::Waiting);
        assert_eq!(waiting.total_speed_bps, 0);
        assert!(waiting.entries[0].can_cancel);

        // The destination was answered and WebView2 is about to write.
        tracker.progress(p, "a", 0, Some(16_934_974), start + Duration::from_secs(31));
        let resuming = tracker.snapshot(p, start + Duration::from_secs(31));
        assert_eq!(resuming.entries[0].state, IndicatorEntryState::Downloading);
        assert_eq!(resuming.total_speed_bps, 0);
    }

    #[test]
    fn a_held_download_shows_its_full_ring_whatever_the_last_sample_said() {
        let p = profile();
        let start = Instant::now();
        let mut tracker = IndicatorTracker::new();
        // WebView2's last sample before completion came in at 0 bytes.
        tracker.started(p, "a", "setup.exe", Some(4096), start);
        tracker.progress(p, "a", 0, Some(4096), start + Duration::from_millis(250));
        tracker.held(p, "a");
        let held = tracker.snapshot(p, start + Duration::from_millis(300));
        assert_eq!(held.entries[0].percent, Some(100));
        assert_eq!(held.entries[0].received, 4096);
        // No size was ever known: what arrived is the whole file.
        tracker.started(p, "b", "tool.msi", None, start);
        tracker.progress(p, "b", 2048, None, start + Duration::from_millis(250));
        tracker.held(p, "b");
        let held = tracker.snapshot(p, start + Duration::from_millis(300));
        let b = held.entries.iter().find(|e| e.id == "b").unwrap();
        assert_eq!(b.percent, Some(100));
        assert_eq!(b.total, Some(2048));
    }

    #[test]
    fn held_downloads_report_waiting_for_a_decision_without_cancel() {
        let p = profile();
        let start = Instant::now();
        let mut tracker = IndicatorTracker::new();
        tracker.started(p, "a", "setup.exe", Some(1000), start);
        tracker.progress(p, "a", 1000, Some(1000), start + Duration::from_millis(250));
        tracker.held(p, "a");
        let held = tracker.snapshot(p, start + Duration::from_millis(250));
        assert_eq!(held.phase, IndicatorPhase::Downloading);
        assert_eq!(held.entries[0].state, IndicatorEntryState::Held);
        assert_eq!(held.entries[0].percent, Some(100));
        assert_eq!(held.total_speed_bps, 0);
        assert!(!held.entries[0].can_cancel);

        // A keep decision finishes the transfer and lands in the completed hold.
        tracker.finished(
            p,
            "a",
            "setup.exe",
            IndicatorOutcome::Completed,
            true,
            1000,
            Some(1000),
            start + Duration::from_millis(500),
        );
        let done = tracker.snapshot(p, start + Duration::from_millis(500));
        assert_eq!(done.phase, IndicatorPhase::Completed);
        assert!(done.settled_ok);
        assert!(done.entries[0].can_open);
        assert!(done.entries[0].can_reveal);
    }

    #[test]
    fn interrupted_waiting_download_settles_as_failed_or_cancelled() {
        let p = profile();
        let start = Instant::now();
        let mut tracker = IndicatorTracker::new();
        tracker.started(p, "a", "setup.exe", Some(1000), start);
        tracker.waiting(p, "a");
        tracker.finished(
            p,
            "a",
            "setup.exe",
            IndicatorOutcome::Cancelled,
            false,
            0,
            Some(1000),
            start + Duration::from_secs(1),
        );
        let cancelled = tracker.snapshot(p, start + Duration::from_secs(1));
        assert_eq!(cancelled.phase, IndicatorPhase::Failed);
        assert_eq!(cancelled.entries[0].state, IndicatorEntryState::Cancelled);
        assert!(!cancelled.settled_ok);
        assert_eq!(cancelled.active_count, 0);

        tracker.started(p, "b", "setup.exe", Some(1000), start);
        tracker.waiting(p, "b");
        tracker.finished(
            p,
            "b",
            "setup.exe",
            IndicatorOutcome::Failed,
            false,
            0,
            Some(1000),
            start + Duration::from_secs(2),
        );
        let failed = tracker.snapshot(p, start + Duration::from_secs(2));
        assert_eq!(failed.phase, IndicatorPhase::Failed);
        assert_eq!(failed.entries[0].state, IndicatorEntryState::Failed);
    }

    #[test]
    fn cancelling_one_of_two_keeps_the_other_and_the_last_cancel_auto_hides() {
        let p = profile();
        let start = Instant::now();
        let activity = DownloadIndicatorSettings::default();
        let always = DownloadIndicatorSettings {
            visibility: IndicatorVisibility::Always,
            ..Default::default()
        };
        let mut tracker = IndicatorTracker::new();
        tracker.started(p, "a", "one.bin", Some(1000), start);
        tracker.started(p, "b", "two.bin", Some(2000), start);
        tracker.progress(p, "a", 500, Some(1000), start + Duration::from_millis(200));
        tracker.progress(p, "b", 500, Some(2000), start + Duration::from_millis(200));
        tracker.finished(
            p,
            "a",
            "one.bin",
            IndicatorOutcome::Cancelled,
            false,
            500,
            Some(1000),
            start + Duration::from_millis(400),
        );
        let one = tracker.snapshot(p, start + Duration::from_millis(400));
        assert_eq!(one.phase, IndicatorPhase::Downloading);
        assert_eq!(one.active_count, 1);
        assert_eq!(one.display(&activity, false), IndicatorDisplay::Downloading);
        let active = one.entries.iter().find(|entry| entry.id == "b").unwrap();
        assert_eq!(active.state, IndicatorEntryState::Downloading);
        assert!(active.can_cancel);
        let settled = one.entries.iter().find(|entry| entry.id == "a").unwrap();
        assert_eq!(settled.state, IndicatorEntryState::Cancelled);
        assert!(!settled.can_cancel && !settled.can_open && !settled.can_reveal);

        let done_at = start + Duration::from_millis(700);
        tracker.finished(
            p,
            "b",
            "two.bin",
            IndicatorOutcome::Cancelled,
            false,
            700,
            Some(2000),
            done_at,
        );
        let done = tracker.snapshot(p, done_at);
        assert_eq!(done.phase, IndicatorPhase::Failed);
        assert!(!done.settled_ok);
        assert_eq!(done.active_count, 0);
        assert_eq!(done.entries[0].state, IndicatorEntryState::Cancelled);
        assert_eq!(done.display(&activity, false), IndicatorDisplay::Failed);
        assert_ne!(done.display(&activity, false), IndicatorDisplay::Completed);
        let later = tracker.snapshot(p, done_at + Duration::from_secs(3));
        assert_eq!(later.display(&activity, false), IndicatorDisplay::Hidden);
        assert_eq!(later.display(&always, false), IndicatorDisplay::Idle);
        assert_ne!(later.display(&always, false), IndicatorDisplay::Completed);
    }

    #[test]
    fn a_new_download_during_a_cancelled_hold_takes_over() {
        let p = profile();
        let start = Instant::now();
        let activity = DownloadIndicatorSettings::default();
        let mut tracker = IndicatorTracker::new();
        tracker.started(p, "a", "one.bin", Some(100), start);
        tracker.finished(
            p,
            "a",
            "one.bin",
            IndicatorOutcome::Cancelled,
            false,
            10,
            Some(100),
            start + Duration::from_millis(100),
        );
        assert_eq!(
            tracker
                .snapshot(p, start + Duration::from_millis(200))
                .display(&activity, false),
            IndicatorDisplay::Failed
        );
        tracker.started(
            p,
            "b",
            "two.bin",
            Some(200),
            start + Duration::from_millis(300),
        );
        let fresh = tracker.snapshot(p, start + Duration::from_millis(300));
        assert_eq!(fresh.phase, IndicatorPhase::Downloading);
        assert_eq!(
            fresh.display(&activity, false),
            IndicatorDisplay::Downloading
        );
        tracker.finished(
            p,
            "b",
            "two.bin",
            IndicatorOutcome::Cancelled,
            false,
            0,
            Some(200),
            start + Duration::from_millis(500),
        );
        let next = tracker.snapshot(p, start + Duration::from_millis(500));
        assert_eq!(next.phase, IndicatorPhase::Failed);
        assert_eq!(next.entries[0].id, "b");
        assert_eq!(next.entries[0].state, IndicatorEntryState::Cancelled);
        assert_eq!(next.display(&activity, false), IndicatorDisplay::Failed);
        assert_ne!(next.display(&activity, false), IndicatorDisplay::Completed);
    }
}
