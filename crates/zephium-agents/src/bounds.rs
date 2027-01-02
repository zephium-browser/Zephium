use std::time::Duration;
pub const LIVE: usize = 5;
pub const ITEMS: usize = 2_000;
pub const HISTORY: usize = 16 << 20;
pub const LINE: usize = 16 << 20;
pub const TEXT: usize = 256 << 10;
pub const COMMAND_PERSIST: usize = 64 << 10;
pub const FILES: usize = 64;
pub const TURN_DIFF: usize = 512 << 10;
pub const TOOL_INPUT: usize = 2048;
pub const TOOL_RESULT: usize = 4096;
pub const STDERR: usize = 16 << 10;
pub const PROBE: usize = 64 << 10;
pub const PAGE: usize = 50;
pub const OFFERS: usize = 256;
pub const PREVIEW: usize = 200;
pub const ATTACHMENTS: usize = 8;
pub const IMAGE: usize = 5 << 20;
pub const IDLE: Duration = Duration::from_secs(600);
pub const EVENTS: usize = 512;
pub const CODEX_FLOOR: &str = "0.172.0";
pub const CLAUDE_FLOOR: &str = "2.1.332";
pub(crate) const MARK: &str = "…(trimmed)";
pub(crate) fn cap(s: &str, max: usize) -> String {
    if s.len() <= max {
        return s.into();
    }
    let mut out = s[..s.floor_char_boundary(max - MARK.len())].to_owned();
    out.push_str(MARK);
    out
}
/// Words as a name: on one line, and no longer than `max`.
pub(crate) fn line(s: &str, max: usize) -> String {
    let words = s.split(|c: char| c.is_whitespace() || c.is_control());
    let words: Vec<_> = words.filter(|word| !word.is_empty()).collect();
    cap(&words.join(" "), max)
}
pub(crate) fn tail(s: &str, max: usize) -> String {
    if s.len() <= max {
        return s.into();
    }
    let s = s.strip_suffix(MARK).unwrap_or(s);
    let mut out = s[s.ceil_char_boundary(s.len().saturating_sub(max - MARK.len()))..].to_owned();
    out.push_str(MARK);
    out
}
