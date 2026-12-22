//! The pages a person has open in another browser. A browser keeps them on
//! disk to bring them back after a crash; that file is read into memory once
//! and never written. Private windows are not in these files, and are left
//! out where one says so.
//!
//! What cannot be read whole is refused instead of guessed: the number of
//! pages is said to the person.

use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::{mozlz4, ImportError};

/// More than people have open, and few enough to draw.
pub const MAX_OPEN_TABS: usize = 2_000;
/// The largest file read. A browser rewrites its own long before this.
const MAX_FILE_BYTES: u64 = 64 * 1024 * 1024;
const MAX_TITLE_CHARS: usize = 300;

/// A page open in another browser.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OpenTab {
    pub title: String,
    pub url: String,
    /// Which window it is in, counted from nought in the browser's order.
    pub window: usize,
    pub pinned: bool,
    /// The name of the tab group or space the person put it in.
    pub group: Option<String>,
    /// When it was last looked at, in seconds since 1970, where it is known.
    pub seen: Option<i64>,
}

/// The pages as they are shown: links that can be opened, within bounds.
/// The flag says that there were more.
pub(crate) fn bound(tabs: Vec<OpenTab>) -> (Vec<OpenTab>, bool) {
    let mut windows = Vec::new();
    let mut kept = Vec::new();
    for mut tab in tabs {
        if !zephium_core::navigation::is_allowed_str(&tab.url) {
            continue;
        }
        if kept.len() == MAX_OPEN_TABS {
            return (kept, true);
        }
        // A window of the browser's own pages alone leaves no gap.
        tab.window = match windows.iter().position(|window| *window == tab.window) {
            Some(at) => at,
            None => {
                windows.push(tab.window);
                windows.len() - 1
            }
        };
        tab.title = short(&tab.title);
        tab.group = tab
            .group
            .map(|name| short(&name))
            .filter(|name| !name.is_empty());
        kept.push(tab);
    }
    (kept, false)
}

fn short(words: &str) -> String {
    words.trim().chars().take(MAX_TITLE_CHARS).collect()
}

fn read(path: &Path) -> Result<Vec<u8>, ImportError> {
    let file = std::fs::File::open(path)?;
    let mut bytes = Vec::new();
    file.take(MAX_FILE_BYTES + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_FILE_BYTES {
        return Err(ImportError::Unreadable);
    }
    Ok(bytes)
}

// Chromium: a log of what happened to every tab, replayed from its start.

const MAGIC: &[u8] = b"SNSS";
const VERSION: u32 = 3;
/// Microseconds from Chromium's epoch, 1601, to 1970.
const EPOCH: i64 = 11_644_473_600 * 1_000_000;

/// Files begun this near to each other, in microseconds, are of one session.
const TOGETHER: i64 = 5 * 60 * 1_000_000;

/// Session files of a directory, newest first. The name ends in the time the
/// browser began it.
fn sessions(dir: &Path) -> Vec<(i64, PathBuf)> {
    let mut found: Vec<(i64, PathBuf)> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let name = entry.file_name();
            let begun = name.to_str()?.strip_prefix("Session_")?.parse().ok()?;
            Some((begun, entry.path()))
        })
        .collect();
    found.sort_by_key(|(begun, _)| std::cmp::Reverse(*begun));
    found
}

pub(crate) fn chromium(profile: &Path) -> Result<Vec<OpenTab>, ImportError> {
    let plain = sessions(&profile.join("Sessions"));
    // Newer versions seal the file with a key of the system's, which is not
    // ours to ask for. For now most of them write both at once; where only
    // the sealed one goes on, what stayed in the open is an old state.
    let sealed = sessions(&profile.join("Sessions_Encrypted"));
    let newest = plain.first().map_or(i64::MIN, |(begun, _)| *begun);
    if sealed
        .first()
        .is_some_and(|(begun, _)| *begun > newest.saturating_add(TOGETHER))
    {
        return Err(ImportError::Unreadable);
    }
    let mut refused = ImportError::Missing;
    for (_, path) in plain {
        match read(&path).and_then(|bytes| replay(&bytes)) {
            Ok(tabs) => return Ok(tabs),
            // The browser replaces the file while it runs; the one before is
            // then the last that was finished.
            Err(error @ (ImportError::Busy | ImportError::Permission)) => return Err(error),
            Err(error) => refused = error,
        }
    }
    Err(refused)
}

#[derive(Default)]
struct Replayed {
    window: i32,
    index: i32,
    pages: HashMap<i32, (String, String)>,
    at: i32,
    pinned: bool,
    group: Option<[u8; 16]>,
    seen: Option<i64>,
}

fn i32_at(bytes: &[u8], at: usize) -> Option<i32> {
    Some(i32::from_le_bytes(
        bytes.get(at..at.checked_add(4)?)?.try_into().ok()?,
    ))
}

fn i64_at(bytes: &[u8], at: usize) -> Option<i64> {
    Some(i64::from_le_bytes(
        bytes.get(at..at.checked_add(8)?)?.try_into().ok()?,
    ))
}

/// Chromium's `Pickle`: a length, then values on four-byte boundaries.
struct Pickle<'a>(&'a [u8]);

impl<'a> Pickle<'a> {
    fn new(bytes: &'a [u8]) -> Option<Pickle<'a>> {
        let length = usize::try_from(i32_at(bytes, 0)?).ok()?;
        Some(Pickle(bytes.get(4..)?.get(..length)?))
    }

    fn take(&mut self, length: usize) -> Option<&'a [u8]> {
        let taken = self.0.get(..length)?;
        // The last value may end without its padding.
        let next = length.checked_next_multiple_of(4)?.min(self.0.len());
        self.0 = &self.0[next..];
        Some(taken)
    }

    fn int(&mut self) -> Option<i32> {
        i32_at(self.take(4)?, 0)
    }

    fn string(&mut self) -> Option<String> {
        let length = usize::try_from(self.int()?).ok()?;
        Some(String::from_utf8_lossy(self.take(length)?).into_owned())
    }

    fn string16(&mut self) -> Option<String> {
        let length = usize::try_from(self.int()?).ok()?.checked_mul(2)?;
        let units: Vec<u16> = self
            .take(length)?
            .as_chunks()
            .0
            .iter()
            .map(|pair| u16::from_le_bytes(*pair))
            .collect();
        Some(String::from_utf16_lossy(&units))
    }
}

#[derive(Default)]
struct Log {
    tabs: HashMap<i32, Replayed>,
    /// Windows that are not a row of tabs: pop-ups, apps, tools.
    others: HashMap<i32, bool>,
    groups: HashMap<[u8; 16], String>,
}

impl Log {
    fn tab(&mut self, id: i32) -> &mut Replayed {
        self.tabs.entry(id).or_default()
    }

    /// One thing that happened. What this does not know changes nothing of
    /// what is asked for here.
    fn apply(&mut self, id: u8, bytes: &[u8]) -> Option<()> {
        let one = || i32_at(bytes, 0);
        let two = || i32_at(bytes, 4);
        match id {
            0 => self.tab(two()?).window = one()?,
            2 => self.tab(one()?).index = two()?,
            6 => {
                let mut page = Pickle::new(bytes)?;
                let (tab, index) = (page.int()?, page.int()?);
                let (url, title) = (page.string()?, page.string16()?);
                self.tab(tab).pages.insert(index, (url, title));
            }
            7 => self.tab(one()?).at = two()?,
            9 => {
                self.others.insert(one()?, two()? != 0);
            }
            12 => self.tab(one()?).pinned = *bytes.get(4)? != 0,
            16 => {
                self.tabs.remove(&one()?);
            }
            17 => {
                let window = one()?;
                self.tabs.retain(|_, tab| tab.window != window);
            }
            21 => self.tab(one()?).seen = Some(i64_at(bytes, 8)?.saturating_sub(EPOCH) / 1_000_000),
            24 => {
                let (from, count) = (two()?, i32_at(bytes, 8)?);
                if from >= 0 && count > 0 {
                    self.prune(one()?, from, count);
                }
            }
            5 => self.prune(one()?, two()?.max(0), i32::MAX),
            11 => {
                let count = two()?;
                if count > 0 {
                    self.prune(one()?, 0, count);
                }
            }
            25 => {
                let group = bytes.get(8..24)?.try_into().ok()?;
                self.tab(one()?).group = (*bytes.get(24)? != 0).then_some(group);
            }
            27 => {
                let mut group = Pickle::new(bytes)?;
                let token = group.take(16)?.try_into().ok()?;
                let name = group.string16()?;
                self.groups.insert(token, name);
            }
            _ => {}
        }
        Some(())
    }

    /// Takes pages out of a tab's way there and back.
    fn prune(&mut self, tab: i32, from: i32, count: i32) {
        let to = from.saturating_add(count);
        let tab = self.tab(tab);
        tab.pages = std::mem::take(&mut tab.pages)
            .into_iter()
            .filter(|(at, _)| *at < from || *at >= to)
            .map(|(at, page)| (if at >= to { at - count } else { at }, page))
            .collect();
        if tab.at >= to {
            tab.at -= count;
        } else if tab.at >= from {
            tab.at = (from - 1).max(0);
        }
    }

    fn open(self) -> Vec<OpenTab> {
        let mut tabs: Vec<(i32, Replayed)> = self
            .tabs
            .into_iter()
            .filter(|(_, tab)| !self.others.get(&tab.window).copied().unwrap_or(false))
            .collect();
        tabs.sort_by_key(|(id, tab)| (tab.window, tab.index, *id));
        tabs.into_iter()
            .filter_map(|(_, mut tab)| {
                // Only a few pages around the shown one are kept, so the
                // shown one may be missing: then the nearest before it.
                let shown = tab
                    .pages
                    .keys()
                    .copied()
                    .filter(|at| *at <= tab.at)
                    .max()
                    .or_else(|| tab.pages.keys().copied().min())?;
                let (url, title) = tab.pages.remove(&shown)?;
                Some(OpenTab {
                    title,
                    url,
                    window: usize::try_from(tab.window).ok()?,
                    pinned: tab.pinned,
                    group: tab.group.and_then(|id| self.groups.get(&id).cloned()),
                    seen: tab.seen.filter(|seen| *seen > 0),
                })
            })
            .collect()
    }
}

fn replay(bytes: &[u8]) -> Result<Vec<OpenTab>, ImportError> {
    let version = bytes
        .strip_prefix(MAGIC)
        .and_then(|rest| i32_at(rest, 0))
        .ok_or(ImportError::Unreadable)?;
    if version as u32 != VERSION {
        return Err(ImportError::Unreadable);
    }
    let mut rest = &bytes[MAGIC.len() + 4..];
    let mut log = Log::default();
    let mut whole = false;
    while let [low, high, more @ ..] = rest {
        let size = usize::from(u16::from_le_bytes([*low, *high]));
        // A browser that runs may be in the middle of writing the last one.
        let Some(command) = more.get(..size) else {
            break;
        };
        let Some((&id, contents)) = command.split_first() else {
            break;
        };
        if id == 255 {
            whole = true;
        } else if log.apply(id, contents).is_none() {
            return Err(ImportError::Unreadable);
        }
        rest = &more[size..];
    }
    // The mark follows the state the file begins with. Without it that state
    // was never finished.
    if whole {
        Ok(log.open())
    } else {
        Err(ImportError::Unreadable)
    }
}

// Firefox: the whole state as JSON, packed.

/// What Firefox itself would bring back, in the order it looks: the file of a
/// clean end, then the one it keeps while it runs, then the one before that.
const STATES: [&str; 3] = [
    "sessionstore.jsonlz4",
    "sessionstore-backups/recovery.jsonlz4",
    "sessionstore-backups/recovery.baklz4",
];

pub(crate) fn firefox(profile: &Path) -> Result<Vec<OpenTab>, ImportError> {
    let mut refused = ImportError::Missing;
    for name in STATES {
        match read(&profile.join(name)).and_then(|bytes| state(&bytes)) {
            Ok(tabs) => return Ok(tabs),
            Err(ImportError::Missing) => {}
            Err(error) => refused = error,
        }
    }
    Err(refused)
}

fn state(bytes: &[u8]) -> Result<Vec<OpenTab>, ImportError> {
    let decoded = mozlz4::decode(bytes).ok_or(ImportError::Unreadable)?;
    let state: Value = serde_json::from_slice(&decoded).map_err(|_| ImportError::Unreadable)?;
    parse_state(&state).ok_or(ImportError::Unreadable)
}

fn list<'a>(of: &'a Value, name: &str) -> impl Iterator<Item = &'a Value> {
    of.get(name).and_then(Value::as_array).into_iter().flatten()
}

fn names<'a>(of: &'a Value, all: &str, id: &str) -> HashMap<&'a str, &'a str> {
    list(of, all)
        .filter_map(|one| Some((one.get(id)?.as_str()?, one.get("name")?.as_str()?)))
        .collect()
}

fn is(of: &Value, name: &str) -> bool {
    of.get(name).and_then(Value::as_bool).unwrap_or(false)
}

fn parse_state(state: &Value) -> Option<Vec<OpenTab>> {
    let windows = state.get("windows")?.as_array()?;
    let mut tabs = Vec::new();
    for (at, window) in windows.iter().enumerate() {
        if is(window, "isPrivate") || is(window, "isPopup") {
            continue;
        }
        let groups = names(window, "groups", "id");
        tabs.extend(list(window, "tabs").filter_map(|tab| {
            let group = tab.get("groupId").and_then(Value::as_str);
            page(tab, at, group.and_then(|id| groups.get(id).copied()))
        }));
    }
    Some(tabs)
}

/// The page a tab shows. `index` counts from one.
fn page(tab: &Value, window: usize, group: Option<&str>) -> Option<OpenTab> {
    let entries = tab.get("entries")?.as_array()?;
    let at = tab
        .get("index")
        .and_then(Value::as_u64)
        .and_then(|at| usize::try_from(at).ok())
        .unwrap_or(entries.len())
        .clamp(1, entries.len().max(1));
    let entry = entries.get(at - 1)?;
    Some(OpenTab {
        title: entry
            .get("title")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        url: entry.get("url")?.as_str()?.to_owned(),
        window,
        pinned: is(tab, "pinned"),
        group: group.map(str::to_owned),
        seen: tab
            .get("lastAccessed")
            .and_then(Value::as_i64)
            .map(|at| at / 1000)
            .filter(|at| *at > 0),
    })
}

/// Zen keeps its tabs in one list, each with the space it belongs to.
pub(crate) fn parse_zen(session: &Value) -> Vec<OpenTab> {
    let spaces = names(session, "spaces", "uuid");
    list(session, "tabs")
        .filter(|tab| !is(tab, "zenIsEmpty"))
        .filter_map(|tab| {
            let space = tab.get("zenWorkspace").and_then(Value::as_str);
            page(tab, 0, space.and_then(|id| spaces.get(id).copied()))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    // Files made by hand, after the formats in the browsers' own sources.

    fn command(file: &mut Vec<u8>, id: u8, contents: &[u8]) {
        file.extend_from_slice(&(contents.len() as u16 + 1).to_le_bytes());
        file.push(id);
        file.extend_from_slice(contents);
    }

    fn ints(values: &[i32]) -> Vec<u8> {
        values.iter().flat_map(|v| v.to_le_bytes()).collect()
    }

    fn text(out: &mut Vec<u8>, length: usize, bytes: &[u8]) {
        out.extend_from_slice(&(length as i32).to_le_bytes());
        out.extend_from_slice(bytes);
        out.resize(out.len().next_multiple_of(4), 0);
    }

    fn text16(out: &mut Vec<u8>, words: &str) {
        let units: Vec<u16> = words.encode_utf16().collect();
        let bytes: Vec<u8> = units.iter().flat_map(|u| u.to_le_bytes()).collect();
        text(out, units.len(), &bytes);
    }

    fn pickled(body: Vec<u8>) -> Vec<u8> {
        let mut out = (body.len() as u32).to_le_bytes().to_vec();
        out.extend(body);
        out
    }

    fn visit(tab: i32, index: i32, url: &str, title: &str) -> Vec<u8> {
        let mut body = ints(&[tab, index]);
        text(&mut body, url.len(), url.as_bytes());
        text16(&mut body, title);
        // What follows (page state, referrer, times) is not read.
        body.extend([7; 24]);
        pickled(body)
    }

    fn begin() -> Vec<u8> {
        let mut file = MAGIC.to_vec();
        file.extend_from_slice(&VERSION.to_le_bytes());
        file
    }

    fn put(file: &mut Vec<u8>, window: i32, tab: i32, place: i32, url: &str, title: &str) {
        command(file, 0, &ints(&[window, tab]));
        command(file, 2, &ints(&[tab, place]));
        command(file, 6, &visit(tab, 0, url, title));
        command(file, 7, &ints(&[tab, 0]));
    }

    #[test]
    fn a_log_is_replayed_to_what_is_open_now() {
        let mut file = begin();
        command(&mut file, 9, &ints(&[1, 0]));
        put(
            &mut file,
            1,
            11,
            1,
            "https://second.example/",
            "Zweite – 二",
        );
        put(&mut file, 1, 10, 0, "https://start.example/", "Start");
        put(&mut file, 1, 12, 2, "https://closed.example/", "Closed");
        // An app's window is not a row of tabs, a closed one is gone.
        command(&mut file, 9, &ints(&[2, 2]));
        put(&mut file, 2, 20, 0, "https://app.example/", "App");
        put(&mut file, 3, 30, 0, "https://gone.example/", "Gone");
        put(&mut file, 4, 40, 0, "https://other.example/", "Other");
        command(&mut file, 255, &[]);
        command(&mut file, 6, &visit(10, 1, "https://now.example/a", "Now"));
        command(&mut file, 7, &ints(&[10, 1]));
        command(&mut file, 12, &[10, 0, 0, 0, 1, 0, 0, 0]);
        let mut seen = ints(&[10, 0]);
        seen.extend((EPOCH + 1_700_000_000_000_000).to_le_bytes());
        command(&mut file, 21, &seen);
        let mut group = ints(&[11, 0]);
        group.extend([9; 16]);
        group.extend([1, 0, 0, 0, 0, 0, 0, 0]);
        command(&mut file, 25, &group);
        let mut named = vec![9; 16];
        text16(&mut named, "Reise");
        named.extend(ints(&[3, 0]));
        command(&mut file, 27, &pickled(named));
        command(&mut file, 16, &[ints(&[12, 0]), vec![0; 8]].concat());
        command(&mut file, 17, &[ints(&[3, 0]), vec![0; 8]].concat());
        // Something a later version may write.
        command(&mut file, 90, &[1, 2, 3]);
        // The last write is not finished yet.
        file.extend([40, 0, 6, 1]);

        let (tabs, more) = bound(replay(&file).unwrap());
        assert!(!more);
        assert_eq!(
            tabs,
            [
                OpenTab {
                    title: "Now".into(),
                    url: "https://now.example/a".into(),
                    pinned: true,
                    seen: Some(1_700_000_000),
                    ..OpenTab::default()
                },
                OpenTab {
                    title: "Zweite – 二".into(),
                    url: "https://second.example/".into(),
                    group: Some("Reise".into()),
                    ..OpenTab::default()
                },
                OpenTab {
                    title: "Other".into(),
                    url: "https://other.example/".into(),
                    window: 1,
                    ..OpenTab::default()
                },
            ]
        );
    }

    #[test]
    fn going_back_and_pruning_keep_the_shown_page() {
        let mut log = Log::default();
        for at in 0..6 {
            let page = visit(1, at, &format!("https://{at}.example/"), "");
            log.apply(6, &page).unwrap();
        }
        log.apply(7, &ints(&[1, 4])).unwrap();
        // Two from the front go: the shown page keeps its address.
        log.apply(24, &ints(&[1, 0, 2])).unwrap();
        // All after the shown page go.
        log.apply(5, &ints(&[1, 3])).unwrap();
        let open = log.open();
        assert_eq!(open[0].url, "https://4.example/");
    }

    #[test]
    fn a_damaged_or_sealed_log_is_refused_instead_of_guessed() {
        let mut unfinished = begin();
        put(&mut unfinished, 1, 1, 0, "https://a.example/", "");
        assert!(replay(&unfinished).is_err(), "no mark");
        let mut whole = unfinished.clone();
        command(&mut whole, 255, &[]);
        assert_eq!(replay(&whole).unwrap().len(), 1);
        let mut sealed = whole.clone();
        sealed[4] = 5;
        assert!(replay(&sealed).is_err(), "encrypted");
        let mut lies = whole.clone();
        command(&mut lies, 6, &ints(&[i32::MAX, 1, 0, i32::MAX]));
        assert!(replay(&lies).is_err(), "a length beyond the file");
        // A time before all times.
        let mut early = whole.clone();
        command(
            &mut early,
            21,
            &[ints(&[1, 0]), i64::MIN.to_le_bytes().to_vec()].concat(),
        );
        assert_eq!(replay(&early).unwrap()[0].seen, None);
        for end in 0..whole.len() {
            let _ = replay(&whole[..end]);
        }
        for at in 0..whole.len() {
            let mut bent = whole.clone();
            bent[at] ^= 0xff;
            let _ = replay(&bent);
        }
    }

    #[test]
    fn a_newer_sealed_session_makes_the_open_one_old() {
        let profile = tempfile::tempdir().unwrap();
        let plain = profile.path().join("Sessions");
        let sealed = profile.path().join("Sessions_Encrypted");
        std::fs::create_dir_all(&plain).unwrap();
        std::fs::create_dir_all(&sealed).unwrap();
        assert!(matches!(
            chromium(profile.path()),
            Err(ImportError::Missing)
        ));
        let mut file = begin();
        put(&mut file, 1, 1, 0, "https://a.example/", "");
        // The newest is not finished: the one before it counts.
        std::fs::write(plain.join("Session_300"), &file).unwrap();
        std::fs::write(plain.join("Tabs_900"), b"other").unwrap();
        command(&mut file, 255, &[]);
        std::fs::write(plain.join("Session_200"), &file).unwrap();
        assert_eq!(chromium(profile.path()).unwrap().len(), 1);
        // Both are written while the browser moves over to the sealed one.
        std::fs::write(sealed.join("Session_400"), b"SNSS").unwrap();
        assert_eq!(chromium(profile.path()).unwrap().len(), 1);
        let later = format!("Session_{}", 301 + TOGETHER);
        std::fs::write(sealed.join(later), b"SNSS").unwrap();
        assert!(matches!(
            chromium(profile.path()),
            Err(ImportError::Unreadable)
        ));
    }

    /// Packs without compressing: one run of literals.
    fn packed(state: &Value) -> Vec<u8> {
        let json = state.to_string().into_bytes();
        let mut out = b"mozLz40\0".to_vec();
        out.extend((json.len() as u32).to_le_bytes());
        out.push(0xf0);
        let mut left = json.len() - 15;
        while left >= 255 {
            out.push(255);
            left -= 255;
        }
        out.push(left as u8);
        out.extend(json);
        out
    }

    #[test]
    fn firefox_gives_the_shown_page_of_every_tab_but_no_private_one() {
        let state = serde_json::json!({
            "windows": [
                {"isPrivate": true, "tabs": [
                    {"entries": [{"url": "https://private.example/"}], "index": 1}]},
                {"groups": [{"id": "g", "name": "Trip"}],
                 "_closedTabs": [{"state": {"entries": [{"url": "https://closed.example/"}]}}],
                 "tabs": [
                    {"entries": [{"url": "https://a.example/", "title": "A"},
                                 {"url": "https://b.example/", "title": "B"}],
                     "index": 1, "pinned": true, "lastAccessed": 1_700_000_000_123_i64},
                    {"entries": [{"url": "https://c.example/"}], "index": 9, "groupId": "g"},
                    {"entries": [{"url": "about:preferences"}], "index": 1},
                    {"entries": [], "index": 1}]}
            ],
            "_closedWindows": [{"tabs": [{"entries": [{"url": "https://old.example/"}]}]}]
        });
        let profile = tempfile::tempdir().unwrap();
        let backups = profile.path().join("sessionstore-backups");
        std::fs::create_dir_all(&backups).unwrap();
        std::fs::write(backups.join("recovery.jsonlz4"), b"half written").unwrap();
        assert!(matches!(
            firefox(profile.path()),
            Err(ImportError::Unreadable)
        ));
        std::fs::write(backups.join("recovery.baklz4"), packed(&state)).unwrap();
        let (tabs, _) = bound(firefox(profile.path()).unwrap());
        assert_eq!(
            tabs,
            [
                OpenTab {
                    title: "A".into(),
                    url: "https://a.example/".into(),
                    pinned: true,
                    seen: Some(1_700_000_000),
                    ..OpenTab::default()
                },
                OpenTab {
                    url: "https://c.example/".into(),
                    group: Some("Trip".into()),
                    ..OpenTab::default()
                }
            ]
        );
    }

    #[test]
    fn zen_names_the_space_a_page_is_in() {
        let session = serde_json::json!({
            "tabs": [{"zenWorkspace": "w", "index": 1,
                      "entries": [{"url": "https://today.example/", "title": "Today"}]}],
            "spaces": [{"uuid": "w", "name": "Studio"}]
        });
        assert_eq!(parse_zen(&session)[0].group.as_deref(), Some("Studio"));
    }

    #[test]
    fn what_is_shown_is_bounded_and_can_be_opened() {
        let tab = |url: String, window| OpenTab {
            title: "x".repeat(5_000),
            url,
            window,
            ..OpenTab::default()
        };
        let (kept, more) = bound(vec![
            tab("chrome://settings/".into(), 3),
            tab("https://user:secret@example.com/".into(), 3),
            tab("https://ok.example/".into(), 7),
        ]);
        assert_eq!((kept.len(), kept[0].window, more), (1, 0, false));
        assert_eq!(kept[0].title.len(), MAX_TITLE_CHARS);
        let many = (0..=MAX_OPEN_TABS).map(|i| tab(format!("https://{i}.example/"), 0));
        let (kept, more) = bound(many.collect());
        assert_eq!((kept.len(), more), (MAX_OPEN_TABS, true));
    }
}
