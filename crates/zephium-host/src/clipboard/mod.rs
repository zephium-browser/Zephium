//! What a person copied, for as long as they want it. It is off until they
//! turn it on. What is kept is sealed with a key that lies in the system's own
//! store; what looks like a secret is held in memory for a moment and never
//! written. Nothing opened stays here: the list is made when somebody looks,
//! and is gone with them.
mod kind;
mod safe;

use ring::digest::{digest, SHA256};
use serde::{Deserialize, Serialize};
use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::{Duration, SystemTime},
};
use zeroize::{Zeroize, Zeroizing};

pub use kind::{colour, link, of as kind_of, secret_site, Kind};
pub use safe::{Closed, Key, SystemVault, Vault};
use safe::{Part, Place};

/// For how many days things can be kept.
pub const DAYS: [u16; 4] = [1, 7, 30, 90];
/// How long what looks like a secret is held.
pub const BRIEF: Duration = Duration::from_secs(600);
/// So many things, and so much of them, whatever the days say.
const MOST: usize = 1000;
const ROOM: u64 = 200 << 20;
/// The same where it all lies in memory.
const ROOM_IN_MEMORY: u64 = 40 << 20;
/// Secrets at once.
const MOST_BRIEF: usize = 20;
/// So much of a text is looked through and shown in the list.
const HEAD: usize = 1000;
const DAY: i64 = 24 * 60 * 60 * 1000;
const RULES: &str = "clipboard.json";
const FOLDER: &str = "clipboard";
/// The system's own two apps for passwords.
const NEVER: [(&str, &str); 2] = [
    ("com.apple.Passwords", "Passwords"),
    ("com.apple.keychainaccess", "Keychain Access"),
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Content {
    Text(String),
    /// A picture file.
    Picture(Vec<u8>),
    Files(Vec<String>),
}

/// How a text looked, in one of the ways apps say it.
pub type Dress = (String, Vec<u8>);

/// Something with the place it came from: an app by its identifier and name,
/// and a page by its address and title.
#[derive(Clone, Debug)]
pub struct New {
    pub content: Content,
    pub dress: Vec<Dress>,
    /// Its picture, small, and how large it is itself.
    pub small: Option<(Vec<u8>, [u32; 2])>,
    pub app: Option<(String, String)>,
    pub page: Option<(String, String)>,
}

/// One thing in the list.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Entry {
    #[serde(skip)]
    pub id: u64,
    /// When it was copied last, in milliseconds since 1970.
    pub at: i64,
    pub kind: Kind,
    /// The beginning of it. For a secret nothing, or where it leads if it is
    /// a link.
    pub head: String,
    /// Lines of a text, or how many files.
    pub many: u32,
    pub size: u64,
    pub app: Option<(String, String)>,
    pub page: Option<(String, String)>,
    pub sides: Option<[u32; 2]>,
    pub pinned: bool,
    /// Its app also said how it looks.
    pub dressed: bool,
    /// When it goes, for what is only held for a moment.
    #[serde(skip)]
    pub until: Option<i64>,
    /// Tells whether the same was copied before.
    same: [u8; 32],
}

/// Whether anything is kept, and why not.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stand {
    Off,
    On,
    /// It is turned on, and the key couldn't be had.
    Shut(&'static str),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Rules {
    pub on: bool,
    pub days: u16,
    /// Apps nothing is kept from, by their identifier and name.
    pub never: Vec<(String, String)>,
    /// The person was asked whether Zephium may paste for them.
    pub asked_to_paste: bool,
}

impl Default for Rules {
    fn default() -> Self {
        let never = NEVER.map(|(id, name)| (id.to_owned(), name.to_owned()));
        Self {
            on: false,
            days: DAYS[1],
            never: never.to_vec(),
            asked_to_paste: false,
        }
    }
}

const NO_ANSWER: &str = "The system’s password store didn’t answer, so nothing is kept.";
const NO_KEY: &str = "The key to what was kept is gone. Turn it off and on to begin again.";
const NO_DISK: &str = "The disk didn’t take it, so nothing is kept.";

/// What is held for a moment.
struct Brief {
    entry: Entry,
    text: String,
    dress: Vec<Dress>,
}

impl Drop for Brief {
    fn drop(&mut self) {
        self.text.zeroize();
        for (_, bytes) in &mut self.dress {
            bytes.zeroize();
        }
    }
}

enum Lock {
    /// The vault wasn't asked yet since the program started.
    Unasked,
    Open(Key),
    Shut,
}

struct Kept {
    /// Nothing in runs that end with everything they had.
    vault: Option<Arc<dyn Vault>>,
    lock: Lock,
    place: Place,
    brief: Vec<Brief>,
    next: u64,
}

/// One history for this computer. Everything but [`Self::stand`] and
/// [`Self::rules`] may wait for the disk or the system: never ask it where
/// something is drawn.
pub struct History {
    said: Mutex<(Stand, Rules)>,
    rules: Option<PathBuf>,
    kept: Mutex<Kept>,
}

fn held<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
    what.lock().unwrap_or_else(PoisonError::into_inner)
}

fn now() -> i64 {
    let since = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH);
    since.map_or(0, |since| since.as_millis() as i64)
}

impl History {
    /// Everything in memory, and the system's store is never asked: for
    /// builds that aren't the released one, and for temporary profiles.
    pub fn in_memory() -> Self {
        Self::with(None, None, Place::Memory(Default::default()))
    }

    /// In this folder, with the key where `vault` has it.
    pub fn at(root: &Path, vault: Arc<dyn Vault>) -> Self {
        let place = Place::Folder(root.join(FOLDER));
        Self::with(Some(vault), Some(root.join(RULES)), place)
    }

    fn with(vault: Option<Arc<dyn Vault>>, rules: Option<PathBuf>, place: Place) -> Self {
        let read = rules.as_ref().and_then(|path| std::fs::read(path).ok());
        let said: Rules = read
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        let stand = if said.on { Stand::On } else { Stand::Off };
        Self {
            said: Mutex::new((stand, said)),
            rules,
            kept: Mutex::new(Kept {
                vault,
                lock: Lock::Unasked,
                place,
                brief: Vec::new(),
                next: 1,
            }),
        }
    }

    pub fn stand(&self) -> Stand {
        held(&self.said).0
    }

    pub fn rules(&self) -> Rules {
        held(&self.said).1.clone()
    }

    /// The folder it lies in, if it lies anywhere.
    pub fn folder(&self) -> Option<PathBuf> {
        match &held(&self.kept).place {
            Place::Folder(folder) => Some(folder.clone()),
            Place::Memory(_) => None,
        }
    }

    fn say(&self, stand: Stand, change: impl FnOnce(&mut Rules)) -> bool {
        let mut said = held(&self.said);
        let mut rules = said.1.clone();
        change(&mut rules);
        let kept = self.rules.as_ref().is_none_or(|path| {
            serde_json::to_vec(&rules).is_ok_and(|bytes| safe::replace(path, &bytes).is_ok())
        });
        if kept {
            said.1 = rules;
        }
        said.0 = if kept { stand } else { Stand::Shut(NO_DISK) };
        kept
    }

    /// Begins with a new key and nothing else.
    pub fn turn_on(&self) -> bool {
        self.begin(true)
    }

    /// The key goes first: whatever is left of the files after that, here or
    /// in a copy somewhere, can't be opened by anybody.
    pub fn turn_off(&self) -> bool {
        let gone = self.erase();
        self.say(Stand::Off, |rules| rules.on = false) && gone
    }

    /// The same, and it goes on with a new key.
    pub fn clear(&self) -> bool {
        self.begin(false)
    }

    fn erase(&self) -> bool {
        let mut kept = held(&self.kept);
        kept.lock = Lock::Unasked;
        kept.brief.clear();
        let vault = kept.vault.clone();
        let key = vault.is_none_or(|vault| vault.remove().is_ok());
        // The files go also when the key couldn't.
        let files = kept.place.wipe().is_ok();
        key && files
    }

    fn begin(&self, asked: bool) -> bool {
        if !asked && self.stand() == Stand::Off {
            return false;
        }
        if !self.erase() {
            self.say(Stand::Shut(NO_ANSWER), |rules| rules.on |= asked);
            return false;
        }
        let mut kept = held(&self.kept);
        let key = safe::new_key();
        let vault = kept.vault.clone();
        let key = key.filter(|key| vault.is_none_or(|vault| vault.write(key).is_ok()));
        let there = key.is_some();
        kept.lock = key.map_or(Lock::Shut, Lock::Open);
        drop(kept);
        if there {
            self.say(Stand::On, |rules| rules.on |= asked)
        } else {
            self.say(Stand::Shut(NO_ANSWER), |rules| rules.on |= asked);
            false
        }
    }

    /// Asks for the key once more. Only when the person says so.
    pub fn try_again(&self) -> bool {
        held(&self.kept).lock = Lock::Unasked;
        self.open();
        self.stand() == Stand::On
    }

    /// The key, asked for once after a start.
    fn open(&self) -> Option<(MutexGuard<'_, Kept>, Key)> {
        if !self.rules().on {
            return None;
        }
        let mut kept = held(&self.kept);
        if matches!(kept.lock, Lock::Unasked) {
            let read = match &kept.vault {
                Some(vault) => vault.read().map_err(|Closed| NO_ANSWER),
                // Its key was only in memory, and a new start has a new one.
                None => Ok(safe::new_key()),
            };
            let (lock, stand) = match read.and_then(|key| key.ok_or(NO_KEY)) {
                Ok(key) => (Lock::Open(key), Stand::On),
                Err(why) => (Lock::Shut, Stand::Shut(why)),
            };
            kept.lock = lock;
            held(&self.said).0 = stand;
        }
        let Lock::Open(key) = &kept.lock else {
            return None;
        };
        let key = key.clone();
        Some((kept, key))
    }

    pub fn keep_for(&self, days: u16) -> bool {
        let known = DAYS.contains(&days);
        known && self.say(self.stand(), |rules| rules.days = days) && {
            self.list();
            true
        }
    }

    /// Nothing is kept from this app any more, or it is again.
    pub fn never_from(&self, app: (String, String), never: bool) -> bool {
        self.say(self.stand(), |rules| {
            rules.never.retain(|(id, _)| *id != app.0);
            if never {
                rules.never.push(app);
            }
        })
    }

    pub fn asked_to_paste(&self) {
        self.say(self.stand(), |rules| rules.asked_to_paste = true);
    }

    /// Whether anything may be kept that this app copied.
    pub fn takes_from(&self, app: Option<&str>) -> bool {
        let said = held(&self.said);
        said.0 == Stand::On
            && app.is_none_or(|app| {
                said.1
                    .never
                    .iter()
                    .all(|(id, _)| !id.eq_ignore_ascii_case(app))
            })
    }

    /// Keeps it, or moves it to the top if it was there.
    pub fn keep(&self, new: New) -> Option<u64> {
        self.keep_at(new, now())
    }

    /// The same for something copied at another time.
    pub fn keep_at(&self, new: New, now: i64) -> Option<u64> {
        if !self.takes_from(new.app.as_ref().map(|(id, _)| id.as_str())) {
            return None;
        }
        let kind = match &new.content {
            Content::Text(text) => kind_of(text),
            Content::Picture(_) => Kind::Picture,
            Content::Files(_) => Kind::Files,
        };
        let entry = entry(&new, kind, now);
        if let (Kind::Secret, Content::Text(text)) = (kind, &new.content) {
            return self.hold(entry, text.clone(), new.dress, now);
        }
        self.write(entry, new.content, new.dress, new.small, now)
    }

    fn hold(&self, mut entry: Entry, text: String, dress: Vec<Dress>, now: i64) -> Option<u64> {
        let (mut kept, _) = self.open()?;
        entry.head = secret_site(&text).unwrap_or_default();
        entry.until = Some(now + BRIEF.as_millis() as i64);
        entry.id = kept.number();
        kept.brief
            .retain(|held| held.entry.same != entry.same && !held.is_over(now));
        if kept.brief.len() >= MOST_BRIEF {
            kept.brief.remove(0);
        }
        let id = entry.id;
        kept.brief.push(Brief { entry, text, dress });
        Some(id)
    }

    fn write(
        &self,
        mut entry: Entry,
        content: Content,
        dress: Vec<Dress>,
        small: Option<(Vec<u8>, [u32; 2])>,
        now: i64,
    ) -> Option<u64> {
        let (mut kept, key) = self.open()?;
        let mut all = kept.entries(&key);
        if let Some(at) = all.iter().position(|old| old.same == entry.same) {
            let old = all.remove(at);
            entry.id = old.id;
            entry.pinned |= old.pinned;
            // It was copied again from somewhere that doesn't say where.
            entry.page = entry.page.or(old.page);
        } else {
            entry.id = kept.number();
            let body = Zeroizing::new(pack(&content, &dress));
            let done = kept.place.set_part(&key, entry.id, Part::Body, &body)
                && small.is_none_or(|(small, _)| {
                    kept.place.set_part(&key, entry.id, Part::Small, &small)
                });
            if !done {
                kept.place.forget(entry.id);
                return None;
            }
        }
        let id = entry.id;
        all.push(entry);
        self.trim(&mut kept, &key, all, vec![id], now);
        Some(id)
    }

    /// Lets go of what is too old or too much, and writes that and what else
    /// was `changed`.
    fn trim(
        &self,
        kept: &mut Kept,
        key: &Key,
        all: Vec<Entry>,
        mut changed: Vec<u64>,
        now: i64,
    ) -> Vec<Entry> {
        let oldest = now - i64::from(self.rules().days) * DAY;
        let most = match kept.place {
            Place::Folder(_) => ROOM,
            Place::Memory(_) => ROOM_IN_MEMORY,
        };
        let (mut many, mut room) = (0, 0);
        let mut left = Vec::with_capacity(all.len());
        for entry in all.into_iter().rev() {
            many += 1;
            room += entry.size;
            if entry.pinned || (entry.at >= oldest && many <= MOST && room <= most) {
                left.push(entry);
            } else {
                kept.place.forget(entry.id);
                changed.push(entry.id);
            }
        }
        left.reverse();
        kept.set_entries(key, &left, &changed);
        left
    }

    /// What there is, the last thing first.
    pub fn list(&self) -> Vec<Entry> {
        self.list_at(now())
    }

    fn list_at(&self, now: i64) -> Vec<Entry> {
        let Some((mut kept, key)) = self.open() else {
            return Vec::new();
        };
        let all = kept.entries(&key);
        let oldest = now - i64::from(self.rules().days) * DAY;
        let mut left = if all.iter().any(|entry| !entry.pinned && entry.at < oldest) {
            self.trim(&mut kept, &key, all, Vec::new(), now)
        } else {
            all
        };
        kept.brief.retain(|held| !held.is_over(now));
        left.extend(kept.brief.iter().map(|held| held.entry.clone()));
        left.sort_by_key(|entry| std::cmp::Reverse((entry.at, entry.id)));
        left
    }

    /// Lets go of what is over, while nobody looks. It says when to come
    /// back, if anything is held for a moment.
    pub fn tidy(&self) -> Option<Duration> {
        let now = now();
        let mut kept = held(&self.kept);
        kept.brief.retain(|held| !held.is_over(now));
        let next = kept
            .brief
            .iter()
            .filter_map(|held| held.entry.until)
            .min()?;
        Some(Duration::from_millis((next - now).max(0) as u64))
    }

    /// All of it, as it was copied.
    pub fn whole(&self, id: u64) -> Option<(Content, Vec<Dress>)> {
        let (kept, key) = self.open()?;
        if let Some(held) = kept.brief.iter().find(|held| held.entry.id == id) {
            let over = held.is_over(now());
            return (!over).then(|| (Content::Text(held.text.clone()), held.dress.clone()));
        }
        unpack(&kept.place.part(&key, id, Part::Body)?)
    }

    pub fn small(&self, id: u64) -> Option<Vec<u8>> {
        let (kept, key) = self.open()?;
        Some(kept.place.part(&key, id, Part::Small)?.to_vec())
    }

    pub fn forget(&self, id: u64) -> bool {
        let Some((mut kept, key)) = self.open() else {
            return false;
        };
        kept.brief.retain(|held| held.entry.id != id);
        let mut all = kept.entries(&key);
        let many = all.len();
        all.retain(|entry| entry.id != id);
        if all.len() == many {
            return true;
        }
        kept.place.forget(id);
        kept.set_entries(&key, &all, &[id])
    }

    pub fn pin(&self, id: u64, pinned: bool) -> bool {
        let Some((mut kept, key)) = self.open() else {
            return false;
        };
        let mut all = kept.entries(&key);
        for entry in all.iter_mut().filter(|entry| entry.id == id) {
            entry.pinned = pinned;
        }
        kept.set_entries(&key, &all, &[id])
    }

    /// The person wants what looked like a secret as an ordinary thing.
    pub fn keep_held(&self, id: u64) -> Option<u64> {
        let (mut kept, key) = self.open()?;
        let at = kept.brief.iter().position(|held| held.entry.id == id)?;
        let held = kept.brief.remove(at);
        drop((kept, key));
        let mut entry = held.entry.clone();
        entry.until = None;
        entry.kind = match link(held.text.trim()) {
            Some(_) => Kind::Link,
            None => Kind::Text,
        };
        entry.head = head(&held.text);
        let content = Content::Text(held.text.clone());
        self.write(entry, content, held.dress.clone(), None, now())
    }
}

impl Brief {
    fn is_over(&self, now: i64) -> bool {
        self.entry.until.is_none_or(|until| until <= now)
    }
}

impl Kept {
    fn number(&mut self) -> u64 {
        self.next += 1;
        self.next
    }

    /// What was copied last is the last one.
    fn entries(&mut self, key: &Key) -> Vec<Entry> {
        let heads = self.place.heads(key);
        let mut all: Vec<Entry> = heads
            .iter()
            .filter_map(|(id, head)| {
                let mut entry: Entry = serde_json::from_slice(head).ok()?;
                entry.id = *id;
                Some(entry)
            })
            .collect();
        let last = all.iter().map(|entry| entry.id).max().unwrap_or_default();
        self.next = self.next.max(last);
        all.sort_by_key(|entry| (entry.at, entry.id));
        all
    }

    fn set_entries(&mut self, key: &Key, all: &[Entry], changed: &[u64]) -> bool {
        let heads: Option<Vec<_>> = all
            .iter()
            .filter(|entry| changed.iter().any(|id| safe::together(*id, entry.id)))
            .map(|entry| Some((entry.id, Zeroizing::new(serde_json::to_vec(entry).ok()?))))
            .collect();
        heads.is_some_and(|heads| self.place.set_heads(key, &heads, changed))
    }
}

fn head(text: &str) -> String {
    text.trim_start_matches(['\n', '\r'])
        .chars()
        .take(HEAD)
        .collect()
}

fn entry(new: &New, kind: Kind, now: i64) -> Entry {
    let (begins, many, size, bytes) = match &new.content {
        Content::Text(text) => {
            let lines = text.trim().lines().count();
            (head(text), lines, text.len(), text.as_bytes().to_vec())
        }
        Content::Picture(bytes) => (String::new(), 1, bytes.len(), bytes.clone()),
        Content::Files(paths) => {
            let names = paths.join("\n");
            (head(&names), paths.len(), names.len(), names.into_bytes())
        }
    };
    let bytes = Zeroizing::new(bytes);
    let dress: usize = new.dress.iter().map(|(_, bytes)| bytes.len()).sum();
    let small = new.small.as_ref().map_or(0, |(bytes, _)| bytes.len());
    Entry {
        id: 0,
        at: now,
        kind,
        head: begins,
        many: many as u32,
        size: (size + dress + small) as u64,
        app: new.app.clone(),
        page: new.page.clone(),
        sides: new.small.as_ref().map(|(_, sides)| *sides),
        pinned: false,
        dressed: !new.dress.is_empty(),
        until: None,
        same: digest(&SHA256, &bytes)
            .as_ref()
            .try_into()
            .unwrap_or_default(),
    }
}

/// What it is, and then every part with its length before it.
fn pack(content: &Content, dress: &[Dress]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut add = |bytes: &[u8]| {
        out.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
        out.extend_from_slice(bytes);
    };
    match content {
        Content::Text(text) => {
            add(b"text");
            add(text.as_bytes());
            for (kind, bytes) in dress {
                add(kind.as_bytes());
                add(bytes);
            }
        }
        Content::Picture(bytes) => {
            add(b"picture");
            add(bytes);
        }
        Content::Files(paths) => {
            add(b"files");
            for path in paths {
                add(path.as_bytes());
            }
        }
    }
    out
}

fn unpack(mut rest: &[u8]) -> Option<(Content, Vec<Dress>)> {
    let mut parts = Vec::new();
    while let Some((long, after)) = rest.split_at_checked(4) {
        let long = u32::from_le_bytes(long.try_into().ok()?) as usize;
        let (part, after) = after.split_at_checked(long)?;
        parts.push(part);
        rest = after;
    }
    let words = |bytes: &[u8]| String::from_utf8(bytes.to_vec()).ok();
    let (what, parts) = parts.split_first()?;
    Some(match *what {
        b"text" => {
            let (text, worn) = parts.split_first()?;
            let dress = worn.as_chunks::<2>().0.iter();
            let dress = dress.map(|[kind, bytes]| Some((words(kind)?, bytes.to_vec())));
            (Content::Text(words(text)?), dress.collect::<Option<_>>()?)
        }
        b"picture" => (Content::Picture(parts.first()?.to_vec()), Vec::new()),
        b"files" => {
            let paths = parts.iter().map(|path| words(path));
            (Content::Files(paths.collect::<Option<_>>()?), Vec::new())
        }
        _ => return None,
    })
}

#[cfg(test)]
mod tests;
