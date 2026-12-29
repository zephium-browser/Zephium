//! Reads what a person exported from Raycast, where that is the launcher they
//! come from: one file they chose, opened with the password they gave it. Its
//! own data on this computer is never looked at, and the password is gone when
//! the file is read.

use std::collections::HashMap;
use std::fmt;
use std::io::{self, BufReader, Read};
use std::path::Path;

use aes_gcm::aead::generic_array::typenum::U16;
use aes_gcm::aead::generic_array::GenericArray;
use aes_gcm::aes::cipher::{BlockDecrypt, KeyInit};
use aes_gcm::aes::Aes256;
use aes_gcm::{AeadInPlace, AesGcm};
use flate2::read::GzDecoder;
use serde::de::{Deserializer, IgnoredAny, MapAccess, SeqAccess, Visitor};
use serde::Deserialize;
use serde_json::Value;
use sha2::{Digest as _, Sha256};
use zeroize::Zeroizing;

/// What that launcher is called.
pub const NAME: &str = "Raycast";
/// How the names of its files end.
pub const ENDS: &str = "rayconfig";

const MAGIC: &[u8] = b"RAYCFG3\n";
/// The same of any version.
const FAMILY: &[u8] = b"RAYCFG";
const GZIP: [u8; 2] = [0x1f, 0x8b];
const HEADER: usize = 1 << 20;
const LARGEST: u64 = 256 << 20;
/// Opened, and read as it comes: what was copied there may be in it.
const OPENED: u64 = 512 << 20;
const BLOCK: usize = 16;
/// The most of each kind that is taken.
const MOST: usize = 2000;
const LONGEST: usize = 100_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wrong {
    /// It can't be opened, or is too large.
    Closed,
    /// It isn't such a file.
    Other,
    /// It was written by a version nobody knows here.
    Newer,
    Password,
}

/// A key and what is held with it, by where they lie on that system's
/// keyboard: Command, Shift, Option, Control.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Keys {
    At(u16, [bool; 4]),
    /// Two presses of one key, or something else that isn't one key.
    Other,
}

/// What the person gave to one of the things there.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Own {
    pub word: Option<String>,
    pub keys: Option<Keys>,
    /// Where it stands among what is pinned.
    pub pinned: Option<i64>,
}

impl Own {
    fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct App {
    pub path: String,
    pub own: Own,
}

/// Where a link leads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Leads {
    Page(String),
    /// What is typed goes where `{query}` stands.
    Search(String),
    /// To a folder, into an app, or with something only that launcher knows.
    Elsewhere,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link {
    pub name: String,
    pub leads: Leads,
    pub own: Own,
}

/// Words that are kept to be written again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Words {
    pub name: String,
    pub text: String,
    /// What was typed there to have it written.
    pub short: Option<String>,
    /// Something is filled in when it is written, so it isn't only its words.
    pub fills: bool,
}

/// What has something in it that nothing here is made for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Part {
    Extensions,
    Copied,
    Notes,
    Talks,
    Windows,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Export {
    /// It was written on a Mac, as far as it says.
    pub of_a_mac: bool,
    pub apps: Vec<App>,
    pub links: Vec<Link>,
    pub words: Vec<Words>,
    /// What opened the launcher itself.
    pub opens: Option<Keys>,
    /// And what was copied.
    pub copied: Option<Keys>,
    /// Its other commands that had a word, keys or a place of their own.
    pub commands: usize,
    pub stays: Vec<Part>,
}

/// A file that was read and not opened yet.
pub struct Sealed {
    bytes: Vec<u8>,
    lock: Lock,
    of_a_mac: bool,
}

enum Lock {
    None,
    Now { salt: [u8; 16], iv: [u8; 16] },
    Before,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Header {
    schema_version: u64,
    #[serde(default)]
    os_name: Option<String>,
    #[serde(default)]
    encryption: Option<Encryption>,
}
#[derive(Deserialize)]
struct Encryption {
    iv: String,
    salt: String,
}

fn sixteen(hex: &str) -> Option<[u8; 16]> {
    let mut out = [0; 16];
    if hex.len() != 32 || !hex.is_ascii() {
        return None;
    }
    for (n, byte) in out.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&hex[n * 2..n * 2 + 2], 16).ok()?;
    }
    Some(out)
}

/// The file a person chose. Nothing of it is known until it is read.
pub fn open(path: &Path) -> Result<Sealed, Wrong> {
    let file = std::fs::File::open(path).map_err(|_| Wrong::Closed)?;
    let about = file.metadata().map_err(|_| Wrong::Closed)?;
    if !about.is_file() || about.len() > LARGEST {
        return Err(Wrong::Closed);
    }
    let mut bytes = Vec::with_capacity(about.len() as usize);
    let read = file.take(LARGEST + 1).read_to_end(&mut bytes);
    read.map_err(|_| Wrong::Closed)?;
    if bytes.len() as u64 > LARGEST {
        return Err(Wrong::Closed);
    }
    let ends = path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case(ENDS));
    Sealed::of(bytes, ends)
}

impl Sealed {
    fn of(mut bytes: Vec<u8>, named: bool) -> Result<Self, Wrong> {
        let whole = |bytes, lock, of_a_mac| {
            Ok(Self {
                bytes,
                lock,
                of_a_mac,
            })
        };
        if bytes.starts_with(MAGIC) {
            let long = bytes
                .get(MAGIC.len()..MAGIC.len() + 4)
                .ok_or(Wrong::Other)?;
            let long = u32::from_le_bytes(long.try_into().map_err(|_| Wrong::Other)?) as usize;
            let from = MAGIC.len() + 4;
            if long == 0 || long > HEADER || bytes.len() < from + long {
                return Err(Wrong::Other);
            }
            let header = GzDecoder::new(&bytes[from..from + long]).take(HEADER as u64);
            let header: Header = serde_json::from_reader(header).map_err(|_| Wrong::Other)?;
            if header.schema_version != 3 {
                return Err(Wrong::Newer);
            }
            let lock = match header.encryption {
                None => Lock::None,
                Some(lock) => Lock::Now {
                    salt: sixteen(&lock.salt).ok_or(Wrong::Newer)?,
                    iv: sixteen(&lock.iv).ok_or(Wrong::Newer)?,
                },
            };
            let of_a_mac = header.os_name.as_deref().is_none_or(is_a_mac);
            bytes.drain(..from + long);
            return whole(bytes, lock, of_a_mac);
        }
        if bytes.starts_with(FAMILY) {
            return Err(Wrong::Newer);
        }
        // The version before had no header, and was only made for a Mac.
        if !named {
            return Err(Wrong::Other);
        }
        if bytes.starts_with(&GZIP) {
            return whole(bytes, Lock::None, true);
        }
        if bytes.len() < BLOCK * 2 || !bytes.len().is_multiple_of(BLOCK) {
            return Err(Wrong::Other);
        }
        whole(bytes, Lock::Before, true)
    }

    pub fn is_locked(&self) -> bool {
        !matches!(self.lock, Lock::None)
    }

    /// All of it, or nothing.
    pub fn read(&self, password: &str) -> Result<Export, Wrong> {
        let opened;
        let bytes = match &self.lock {
            Lock::None => &self.bytes[..],
            Lock::Now { salt, iv } => {
                opened = unlock(self.bytes.clone(), password, salt, iv)?;
                &opened[..]
            }
            Lock::Before => {
                opened = unlock_before(&self.bytes, password)?;
                &opened[..]
            }
        };
        if !bytes.starts_with(&GZIP) {
            return Err(if self.is_locked() {
                Wrong::Password
            } else {
                Wrong::Other
            });
        }
        let mut export = parsed(GzDecoder::new(bytes)).map_err(|_| Wrong::Other)?;
        export.of_a_mac = self.of_a_mac;
        Ok(export)
    }
}

fn is_a_mac(name: &str) -> bool {
    !name.to_ascii_lowercase().contains("win")
}

fn unlock(
    bytes: Vec<u8>,
    password: &str,
    salt: &[u8; 16],
    iv: &[u8; 16],
) -> Result<Zeroizing<Vec<u8>>, Wrong> {
    let mut bytes = Zeroizing::new(bytes);
    let mut key = Zeroizing::new([0u8; 32]);
    let params = scrypt::Params::new(14, 8, 1, 32).map_err(|_| Wrong::Other)?;
    scrypt::scrypt(password.as_bytes(), salt, &params, &mut key[..]).map_err(|_| Wrong::Other)?;
    let long = bytes.len().checked_sub(BLOCK).ok_or(Wrong::Other)?;
    let tag = *GenericArray::from_slice(&bytes[long..]);
    let cipher = AesGcm::<Aes256, U16>::new(GenericArray::from_slice(&key[..]));
    bytes.truncate(long);
    cipher
        .decrypt_in_place_detached(GenericArray::from_slice(iv), b"", &mut bytes, &tag)
        .map_err(|_| Wrong::Password)?;
    Ok(bytes)
}

/// As the version before locked it.
fn unlock_before(bytes: &[u8], password: &str) -> Result<Zeroizing<Vec<u8>>, Wrong> {
    let key = Zeroizing::new(<[u8; 32]>::from(Sha256::digest(password.as_bytes())));
    let cipher = Aes256::new(GenericArray::from_slice(&key[..]));
    let mut out = Zeroizing::new(bytes[BLOCK..].to_vec());
    let (blocks, _) = out.as_chunks_mut::<BLOCK>();
    for (block, before) in blocks.iter_mut().zip(bytes.as_chunks::<BLOCK>().0) {
        cipher.decrypt_block(GenericArray::from_mut_slice(block));
        block.iter_mut().zip(before).for_each(|(a, b)| *a ^= b);
    }
    let long = out.last().copied().map_or(0, usize::from);
    let fits = (1..=BLOCK).contains(&long) && out.len() >= long;
    if !fits
        || out[out.len() - long..]
            .iter()
            .any(|b| usize::from(*b) != long)
    {
        return Err(Wrong::Password);
    }
    let end = out.len() - long;
    out.truncate(end);
    Ok(out)
}

// What is in it ---------------------------------------------------------------

/// Whether there is anything, without keeping any of it.
struct Any(bool);

impl<'de> Deserialize<'de> for Any {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        struct Looks;
        impl<'de> Visitor<'de> for Looks {
            type Value = bool;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("anything")
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut all: A) -> Result<bool, A::Error> {
                let mut any = false;
                while all.next_element::<IgnoredAny>()?.is_some() {
                    any = true;
                }
                Ok(any)
            }
            fn visit_map<A: MapAccess<'de>>(self, mut all: A) -> Result<bool, A::Error> {
                let mut any = false;
                while let Some((_, Any(has))) = all.next_entry::<IgnoredAny, Any>()? {
                    any |= has;
                }
                Ok(any)
            }
            fn visit_bool<E>(self, _: bool) -> Result<bool, E> {
                Ok(false)
            }
            fn visit_i64<E>(self, _: i64) -> Result<bool, E> {
                Ok(false)
            }
            fn visit_u64<E>(self, _: u64) -> Result<bool, E> {
                Ok(false)
            }
            fn visit_f64<E>(self, _: f64) -> Result<bool, E> {
                Ok(false)
            }
            fn visit_str<E>(self, _: &str) -> Result<bool, E> {
                Ok(false)
            }
            fn visit_unit<E>(self) -> Result<bool, E> {
                Ok(false)
            }
        }
        from.deserialize_any(Looks).map(Any)
    }
}

const SETTINGS: &str = "settings";
const LINKS: [&str; 2] = ["quicklinks", "builtin_package_quicklinks"];
const WORDS: [&str; 2] = ["snippets", "builtin_package_snippets"];
const BEFORE: &str = "builtin_package_rootSearch";

#[derive(Default)]
struct Whole {
    known: HashMap<String, Value>,
    stays: Vec<Part>,
}

impl<'de> Deserialize<'de> for Whole {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        struct Reads;
        impl<'de> Visitor<'de> for Reads {
            type Value = Whole;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("what was exported")
            }
            fn visit_map<A: MapAccess<'de>>(self, mut all: A) -> Result<Whole, A::Error> {
                let mut whole = Whole::default();
                while let Some(name) = all.next_key::<String>()? {
                    let known = [SETTINGS, BEFORE].contains(&&*name)
                        || LINKS.contains(&&*name)
                        || WORDS.contains(&&*name);
                    if known {
                        whole.known.insert(name, all.next_value()?);
                    } else {
                        let Any(any) = all.next_value()?;
                        whole.stays.extend(part(&name).filter(|_| any));
                    }
                }
                whole.stays.sort();
                whole.stays.dedup();
                Ok(whole)
            }
        }
        from.deserialize_map(Reads)
    }
}

fn part(name: &str) -> Option<Part> {
    let name = name.to_ascii_lowercase();
    let has = |word: &str| name.contains(word);
    Some(match () {
        () if has("extension") => Part::Extensions,
        () if has("clipboard") => Part::Copied,
        () if has("note") => Part::Notes,
        () if has("window") => Part::Windows,
        () if name == "ai" || has("chat") || name.ends_with("_ai") => Part::Talks,
        () => return None,
    })
}

fn parsed(from: impl Read) -> io::Result<Export> {
    let from = BufReader::new(from.take(OPENED));
    let whole: Whole = serde_json::from_reader(from)?;
    if whole.known.is_empty() && whole.stays.is_empty() {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut export = Export {
        stays: whole.stays,
        ..Default::default()
    };
    // One of these, as the version it is from has them.
    let any = |names: [&str; 2]| names.into_iter().find_map(|name| whole.known.get(name));
    let mut given: Vec<Given> = Vec::new();
    if let Some(settings) = whole.known.get(SETTINGS) {
        export.opens = keys(settings.pointer("/general/globalHotkey"));
        given.extend(list(settings.get("commands"), "commands").map(Given::of));
    }
    given.extend(list(whole.known.get(BEFORE), "rootSearch").map(Given::of));
    given.truncate(MOST * 4);
    let mut mine = vec![false; given.len()];
    for link in list(any(LINKS), "quicklinks").take(MOST) {
        let said = |name| text(link.get(name), 4096);
        let Some(leads) = said("link").or_else(|| said("url")) else {
            continue;
        };
        let id = said("id").filter(|id| id.len() >= 8);
        let own = given
            .iter()
            .position(|given| id.as_ref().is_some_and(|id| given.id.contains(id.as_str())));
        if let Some(at) = own {
            mine[at] = true;
        }
        export.links.push(Link {
            name: said("name").or_else(|| said("title")).unwrap_or_default(),
            leads: leads_to(&leads),
            own: own.map(|at| given[at].own.clone()).unwrap_or_default(),
        });
    }
    for words in list(any(WORDS), "snippets").take(MOST) {
        let said = |name, most| text(words.get(name), most);
        let Some(text) = said("text", LONGEST) else {
            continue;
        };
        let fills = holes(&text).any(|hole| FILLS.contains(&&*word(hole)));
        export.words.push(Words {
            name: said("title", 400)
                .or_else(|| said("name", 400))
                .unwrap_or_default(),
            fills,
            text,
            short: said("keyword", 100),
        });
    }
    for (given, _) in given.into_iter().zip(mine).filter(|(_, mine)| !mine) {
        if given.own.is_empty() {
            continue;
        }
        if let Some(path) = given.app {
            if export.apps.len() < MOST {
                export.apps.push(App {
                    path,
                    own: given.own,
                });
            }
        } else if given.id.contains("clipboard-history") || given.id.contains("clipboardHistory") {
            export.copied = given.own.keys;
        } else {
            export.commands += 1;
        }
    }
    export
        .apps
        .sort_by_key(|app| app.own.pinned.unwrap_or(i64::MAX));
    Ok(export)
}

struct Given {
    id: String,
    app: Option<String>,
    own: Own,
}

impl Given {
    fn of(from: &Value) -> Self {
        let said = |name: &str| text(from.get(name), 4096);
        let id = said("id").or_else(|| said("key")).unwrap_or_default();
        let pinned = from.get("favoriteOrder").and_then(Value::as_i64);
        Self {
            app: app(&id),
            id,
            own: Own {
                word: said("alias"),
                keys: keys(from.get("macosHotkey").or_else(|| from.get("hotkey"))),
                pinned,
            },
        }
    }
}

/// The app a command opens, by where it is.
fn app(id: &str) -> Option<String> {
    if let Some((what, path)) = id.rsplit_once("::=::") {
        return (what.contains("application") && !path.is_empty()).then(|| path.to_owned());
    }
    let from = id.find('/')?;
    let path = id[from..].trim_end_matches('/');
    path.ends_with(".app").then(|| path.to_owned())
}

/// A list, alone or under its name.
fn list<'a>(from: Option<&'a Value>, name: &str) -> impl Iterator<Item = &'a Value> {
    let all = from.and_then(|from| from.as_array().or_else(|| from.get(name)?.as_array()));
    all.into_iter().flatten()
}

fn text(from: Option<&Value>, most: usize) -> Option<String> {
    let text = from?.as_str()?;
    (!text.trim().is_empty() && text.len() <= most).then(|| text.to_owned())
}

fn keys(from: Option<&Value>) -> Option<Keys> {
    let from = from?;
    if let Some(said) = from.as_str() {
        return (!said.is_empty()).then(|| keys_before(said).unwrap_or(Keys::Other));
    }
    from.is_object()
        .then(|| keys_now(from).unwrap_or(Keys::Other))
}

fn keys_now(from: &Value) -> Option<Keys> {
    let is = |from: &Value, name: &str, only: &str| {
        from.get(name).is_none_or(|v| v.is_null() || v == only)
    };
    let kind = from.get("kind")?;
    if !is(from, "locality", "Global") || !is(kind, "type", "SingleStep") {
        return None;
    }
    let press = kind.get("shortcut")?;
    let key = press.get("key")?;
    if key.get("type")?.as_str()? != "LayoutIndependent" {
        return None;
    }
    let code = u16::try_from(key.get("code")?.as_u64()?).ok()?;
    let mut held = [false; 4];
    for with in press.get("modifiers")?.as_array()? {
        // The left or the right one alone is more than one can hold here.
        if with.as_object()?.values().filter(|v| !v.is_null()).count() > 1 {
            return None;
        }
        hold(&mut held, with.get("modifier")?.as_str()?)?;
    }
    Some(Keys::At(code, held))
}

/// `Command-Shift-12`, as the version before wrote it.
fn keys_before(said: &str) -> Option<Keys> {
    let (with, code) = said.rsplit_once('-').unwrap_or(("", said));
    let mut held = [false; 4];
    for with in with.split('-').filter(|with| !with.is_empty()) {
        hold(&mut held, with)?;
    }
    Some(Keys::At(code.parse().ok()?, held))
}

fn hold(held: &mut [bool; 4], name: &str) -> Option<()> {
    let at = match name.to_ascii_lowercase().as_str() {
        "meta" | "command" | "cmd" => 0,
        "shift" => 1,
        "alt" | "option" | "opt" => 2,
        "ctrl" | "control" => 3,
        _ => return None,
    };
    held[at] = true;
    Some(())
}

/// What is filled in when words are written.
const FILLS: [&str; 11] = [
    "cursor",
    "clipboard",
    "selection",
    "date",
    "time",
    "datetime",
    "day",
    "uuid",
    "argument",
    "snippet",
    "browser-tab",
];

/// What stands between braces.
fn holes(text: &str) -> impl Iterator<Item = &str> {
    text.split('{')
        .skip(1)
        .filter_map(|rest| Some(rest.split_once('}')?.0))
}

/// The first word of it, which says what it is.
fn word(hole: &str) -> String {
    let end = hole.find(|c: char| !c.is_ascii_alphanumeric() && c != '-');
    hole[..end.unwrap_or(hole.len())].to_ascii_lowercase()
}

fn leads_to(link: &str) -> Leads {
    let link = link.trim();
    let web = ["http://", "https://"];
    if !web.iter().any(|web| {
        link.get(..web.len())
            .is_some_and(|begins| begins.eq_ignore_ascii_case(web))
    }) {
        return Leads::Elsewhere;
    }
    let open = link.replace("%7B", "{").replace("%7b", "{");
    let open = open.replace("%7D", "}").replace("%7d", "}");
    // Other braces belong to the address.
    let mut all = holes(&open).filter(|hole| {
        let word = word(hole);
        word == "query" || FILLS.contains(&&*word)
    });
    match (all.next(), all.next()) {
        (None, _) => Leads::Page(link.to_owned()),
        (Some(hole), None) if ["query", "argument"].contains(&&*word(hole)) => {
            Leads::Search(open.replacen(&format!("{{{hole}}}"), "{query}", 1))
        }
        _ => Leads::Elsewhere,
    }
}

#[cfg(test)]
#[path = "launcher/tests.rs"]
mod tests;
