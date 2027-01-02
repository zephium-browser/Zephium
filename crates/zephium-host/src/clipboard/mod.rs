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
#[cfg(target_os = "macos")]
pub(crate) use safe::replace;
pub use safe::{Closed, Key, Opened, SystemVault, Vault};
use safe::{OwnVault, Part, Passing, Place};
use zephium_system::Big;

use crate::spot::Spot;

/// Until the person takes it away.
pub const ALWAYS: u16 = 0;
/// For how many days things can be kept.
pub const DAYS: [u16; 5] = [1, 7, 30, 90, ALWAYS];
/// How much room it may take, in megabytes.
pub const ROOMS: [u32; 4] = [250, 1000, 5000, 20_000];
/// How long what looks like a secret is held.
pub const BRIEF: Duration = Duration::from_secs(600);
/// So many things, whatever the days say: more than anybody goes through, and
/// a list that is still read in a moment.
pub const MOST: usize = 3000;
/// Secrets at once.
const MOST_BRIEF: usize = 20;
/// So much of a text is looked through and shown in the list.
const HEAD: usize = 1000;
const DAY: i64 = 24 * 60 * 60 * 1000;
const RULES: &str = "clipboard.json";
const FOLDER: &str = "clipboard";
/// Where the copies of the program keep theirs that throw it away.
const PASSING: &str = "zephium-clipboard";
/// The system's own two apps for passwords. Nobody can allow them.
const NEVER: [(&str, &str); 2] = [
    ("com.apple.Passwords", "Passwords"),
    ("com.apple.keychainaccess", "Keychain Access"),
];

/// Whether this app is for passwords, whatever the rules say.
pub fn is_for_passwords(app: &str) -> bool {
    NEVER.iter().any(|(id, _)| id.eq_ignore_ascii_case(app))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Content {
    Text(String),
    /// A picture file.
    Picture(Big),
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
    /// Where in that page the words stood.
    pub spot: Option<Spot>,
    /// It is a picture of the screen.
    pub shot: bool,
    /// It was copied on another of the person's devices.
    pub far: bool,
}

impl New {
    /// Something nothing more is known about.
    pub fn of(content: Content) -> Self {
        Self {
            content,
            dress: Vec::new(),
            small: None,
            app: None,
            page: None,
            spot: None,
            shot: false,
            far: false,
        }
    }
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
    #[serde(default)]
    pub spot: Option<Spot>,
    #[serde(default)]
    pub shot: bool,
    #[serde(default)]
    pub far: bool,
    /// What is written in a picture, once it was read. Nothing when it wasn't.
    #[serde(default)]
    pub words: Option<String>,
    /// When it goes, for what is only held for a moment.
    #[serde(skip)]
    pub until: Option<i64>,
    /// What the person calls it, and the short word they had for it, where
    /// they keep it to paste it again and again.
    #[serde(default)]
    pub called: Option<(String, String)>,
    /// Tells whether the same was copied before.
    same: [u8; 32],
}

impl Entry {
    /// Whether [`Self::head`] is all of it.
    pub fn is_short(&self) -> bool {
        self.head.chars().nth(HEAD - 1).is_none()
    }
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
    /// Megabytes.
    pub room: u32,
    /// Apps nothing is kept from, by their identifier and name, besides those
    /// for passwords.
    pub never: Vec<(String, String)>,
    /// The person was asked whether Zephium may paste for them.
    pub asked_to_paste: bool,
}

impl Default for Rules {
    fn default() -> Self {
        Self {
            on: false,
            days: DAYS[2],
            room: ROOMS[1],
            never: Vec::new(),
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
    vault: Arc<dyn Vault>,
    lock: Lock,
    place: Place,
    brief: Vec<Brief>,
    next: u64,
    /// There may be a picture whose words nobody has read.
    unread: bool,
    passing: Option<Passing>,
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
    /// For a copy of the program whose things are gone when it quits: sealed
    /// in a folder of its own, with a key that is only in memory. The system's
    /// store is never asked. Without a folder nothing is kept.
    pub fn passing() -> Self {
        Self::passing_in(&std::env::temp_dir().join(PASSING))
    }

    fn passing_in(all: &Path) -> Self {
        let passing = Passing::new(all).ok();
        let folder = passing.as_ref().map(|passing| passing.folder.clone());
        let place = Place(folder.unwrap_or_default());
        let history = Self::with(Arc::new(OwnVault::default()), None, place);
        if passing.is_none() {
            held(&history.said).0 = Stand::Shut(NO_DISK);
        }
        held(&history.kept).passing = passing;
        history
    }

    /// In this folder, with the key where `vault` has it.
    pub fn at(root: &Path, vault: Arc<dyn Vault>) -> Self {
        safe::sweep(&std::env::temp_dir().join(PASSING));
        Self::with(vault, Some(root.join(RULES)), Place(root.join(FOLDER)))
    }

    fn with(vault: Arc<dyn Vault>, rules: Option<PathBuf>, place: Place) -> Self {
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
                unread: true,
                passing: None,
            }),
        }
    }

    /// The program quits: what passes with it goes now.
    pub fn end(&self) {
        let mut kept = held(&self.kept);
        if let Some(passing) = &mut kept.passing {
            passing.end();
            kept.lock = Lock::Shut;
        }
    }

    /// Whether it all goes when the program quits.
    pub fn passes(&self) -> bool {
        self.rules.is_none()
    }

    pub fn stand(&self) -> Stand {
        held(&self.said).0
    }

    pub fn rules(&self) -> Rules {
        held(&self.said).1.clone()
    }

    /// The folder it lies in.
    pub fn folder(&self) -> PathBuf {
        held(&self.kept).place.0.clone()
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
        let key = kept.vault.remove().is_ok();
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
        let key = safe::new_key().filter(|key| kept.vault.write(key).is_ok());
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
            let read = kept.vault.read().map_err(|Closed| NO_ANSWER);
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

    pub fn room_for(&self, room: u32) -> bool {
        let known = ROOMS.contains(&room);
        known && self.say(self.stand(), |rules| rules.room = room) && {
            if let Some((mut kept, key)) = self.open() {
                let all = kept.entries(&key);
                self.trim(&kept, &key, all, Vec::new(), now());
            }
            true
        }
    }

    /// How many things there are, and how many bytes they take.
    pub fn used(&self) -> (usize, u64) {
        let all = self.open().map(|(mut kept, key)| kept.entries(&key));
        let all = all.unwrap_or_default();
        (all.len(), all.iter().map(|entry| entry.size).sum())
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
                !is_for_passwords(app)
                    && said
                        .1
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
            let same = entry.page.is_none() || entry.page == old.page;
            if same && entry.spot.is_none() {
                entry.spot = old.spot;
            }
            entry.page = entry.page.or(old.page);
            entry.shot |= old.shot;
            entry.words = old.words;
            entry.called = old.called;
        } else {
            entry.id = kept.seal(&key, &content, &dress, small)?;
            kept.unread |= entry.kind == Kind::Picture;
        }
        let id = entry.id;
        all.push(entry);
        self.trim(&kept, &key, all, vec![id], now);
        Some(id)
    }

    /// Keeps these for good, each with its name, the short word for it and
    /// what it says. Nobody copied them just now, so they come after what was.
    /// It says how many there are.
    pub fn bring(&self, all: Vec<(String, String, String)>) -> Option<usize> {
        let (mut kept, key) = self.open()?;
        let mut there = kept.entries(&key);
        let mut changed = Vec::with_capacity(all.len());
        // The last thing is listed first.
        for (name, short, text) in all.into_iter().rev() {
            let kind = kind_of(&text);
            if kind == Kind::Secret {
                continue;
            }
            let content = Content::Text(text);
            let mut entry = entry(&New::of(content.clone()), kind, 0);
            let called = Some((name, short));
            if let Some(old) = there.iter_mut().find(|old| old.same == entry.same) {
                old.pinned = true;
                old.called = called;
                changed.push(old.id);
                continue;
            }
            let Some(id) = kept.seal(&key, &content, &[], None) else {
                break;
            };
            entry.id = id;
            entry.pinned = true;
            entry.called = called;
            there.insert(0, entry);
            changed.push(id);
        }
        let many = changed.len();
        kept.set_entries(&key, &there, &changed).then_some(many)
    }

    /// Lets go of what is too old or too much, and writes that and what else
    /// was `changed`.
    fn trim(
        &self,
        kept: &Kept,
        key: &Key,
        all: Vec<Entry>,
        mut changed: Vec<u64>,
        now: i64,
    ) -> Vec<Entry> {
        let rules = self.rules();
        let oldest = oldest(&rules, now);
        let most = u64::from(rules.room) << 20;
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
        let oldest = oldest(&self.rules(), now);
        let mut left = if all.iter().any(|entry| !entry.pinned && entry.at < oldest) {
            self.trim(&kept, &key, all, Vec::new(), now)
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

    /// The words in this picture, if they were read and there are any.
    pub fn words_in(&self, id: u64) -> Option<String> {
        let (mut kept, key) = self.open()?;
        let entry = kept.entries(&key).into_iter().find(|e| e.id == id)?;
        entry.words.filter(|words| !words.trim().is_empty())
    }

    pub fn small(&self, id: u64) -> Option<Opened> {
        let (kept, key) = self.open()?;
        kept.place.part(&key, id, Part::Small)
    }

    /// The newest picture whose words nobody has read yet. It costs nothing
    /// to ask once there is none.
    pub fn unread(&self) -> Option<(u64, Big)> {
        if !self.rules().on || !held(&self.kept).unread {
            return None;
        }
        let (mut kept, key) = self.open()?;
        let all = kept.entries(&key);
        let next = all
            .iter()
            .rev()
            .find(|entry| entry.kind == Kind::Picture && entry.words.is_none());
        let Some(id) = next.map(|entry| entry.id) else {
            kept.unread = false;
            return None;
        };
        let whole = kept.place.part(&key, id, Part::Body);
        match whole.and_then(|whole| unpack(&whole)) {
            Some((Content::Picture(picture), _)) => Some((id, picture)),
            _ => {
                drop((kept, key));
                self.has_words(id, String::new());
                None
            }
        }
    }

    /// What is written in this picture. None at all is an answer too.
    pub fn has_words(&self, id: u64, words: String) -> bool {
        self.change(id, |entry| entry.words = Some(words))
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
        self.change(id, |entry| entry.pinned = pinned)
    }

    fn change(&self, id: u64, change: impl FnOnce(&mut Entry)) -> bool {
        let Some((mut kept, key)) = self.open() else {
            return false;
        };
        let mut all = kept.entries(&key);
        let Some(entry) = all.iter_mut().find(|entry| entry.id == id) else {
            return false;
        };
        change(entry);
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

    /// Seals a new thing itself, and says what it is known by.
    fn seal(
        &mut self,
        key: &Key,
        content: &Content,
        dress: &[Dress],
        small: Option<(Vec<u8>, [u32; 2])>,
    ) -> Option<u64> {
        let id = self.number();
        let body = packed(content, dress);
        let long = body.iter().map(|part| 4 + part.len()).sum();
        let body = safe::seal_with(key, id, Part::Body, long, |out| {
            for part in &body {
                out.extend_from_slice(&(part.len() as u32).to_le_bytes());
                out.extend_from_slice(part);
            }
        });
        let done = self.place.set_part(id, Part::Body, body)
            && small.is_none_or(|(small, _)| {
                let small = safe::seal(key, id, Part::Small, &small);
                self.place.set_part(id, Part::Small, small)
            });
        if !done {
            self.place.forget(id);
            return None;
        }
        Some(id)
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

    fn set_entries(&self, key: &Key, all: &[Entry], changed: &[u64]) -> bool {
        let heads: Option<Vec<_>> = all
            .iter()
            .filter(|entry| changed.iter().any(|id| safe::together(*id, entry.id)))
            .map(|entry| Some((entry.id, Zeroizing::new(serde_json::to_vec(entry).ok()?))))
            .collect();
        heads.is_some_and(|heads| self.place.set_heads(key, &heads, changed))
    }
}

fn oldest(rules: &Rules, now: i64) -> i64 {
    match rules.days {
        ALWAYS => i64::MIN,
        days => now - i64::from(days) * DAY,
    }
}

fn head(text: &str) -> String {
    text.trim_start_matches(['\n', '\r'])
        .chars()
        .take(HEAD)
        .collect()
}

fn entry(new: &New, kind: Kind, now: i64) -> Entry {
    let names;
    let (begins, many, bytes) = match &new.content {
        Content::Text(text) => {
            let lines = text.trim().lines().count();
            (head(text), lines, text.as_bytes())
        }
        Content::Picture(bytes) => (String::new(), 1, &**bytes),
        Content::Files(paths) => {
            names = paths.join("\n");
            (head(&names), paths.len(), names.as_bytes())
        }
    };
    let dress: usize = new.dress.iter().map(|(_, bytes)| bytes.len()).sum();
    let small = new.small.as_ref().map_or(0, |(bytes, _)| bytes.len());
    Entry {
        id: 0,
        at: now,
        kind,
        head: begins,
        many: many as u32,
        size: (bytes.len() + dress + small) as u64,
        app: new.app.clone(),
        page: new.page.clone(),
        sides: new.small.as_ref().map(|(_, sides)| *sides),
        pinned: false,
        dressed: !new.dress.is_empty(),
        spot: new.spot.clone(),
        shot: new.shot,
        far: new.far,
        words: None,
        called: None,
        until: None,
        same: digest(&SHA256, bytes)
            .as_ref()
            .try_into()
            .unwrap_or_default(),
    }
}

/// What it is, and then every part of it. Each is written with its length
/// before it.
fn packed<'a>(content: &'a Content, dress: &'a [Dress]) -> Vec<&'a [u8]> {
    match content {
        Content::Text(text) => {
            let dress = dress
                .iter()
                .flat_map(|(kind, bytes)| [kind.as_bytes(), bytes]);
            [&b"text"[..], text.as_bytes()]
                .into_iter()
                .chain(dress)
                .collect()
        }
        Content::Picture(bytes) => vec![b"picture", bytes],
        Content::Files(paths) => std::iter::once(&b"files"[..])
            .chain(paths.iter().map(|path| path.as_bytes()))
            .collect(),
    }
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
        b"picture" => (Content::Picture(Big::of(parts.first()?)), Vec::new()),
        b"files" => {
            let paths = parts.iter().map(|path| words(path));
            (Content::Files(paths.collect::<Option<_>>()?), Vec::new())
        }
        _ => return None,
    })
}

#[cfg(test)]
mod tests;
