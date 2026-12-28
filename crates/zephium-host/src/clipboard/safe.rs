//! Where the pieces lie, and what they are sealed with. Every piece is sealed
//! by itself, bound to its number and its part, so that none can stand in for
//! another. Without the key nothing here says anything, not even when.
use ring::aead::{Aad, LessSafeKey, Nonce, UnboundKey, CHACHA20_POLY1305, NONCE_LEN};
use ring::rand::{SecureRandom, SystemRandom};
use std::{
    fs::File,
    io::Write as _,
    ops::Deref,
    path::{Path, PathBuf},
    sync::{Mutex, PoisonError},
};
use zephium_system::Big;
use zeroize::Zeroizing;

const MAGIC: &[u8; 8] = b"ZEPHCB01";
const KEY_LEN: usize = 32;
/// Every head has its number, how long it is, and is sealed.
const FRAME: usize = 8 + 4;
/// Heads whose numbers are next to each other lie in one file, so that a list
/// is read quickly and a change writes little.
const HEADS: &str = "heads-";
const SHARE: u64 = 8;
pub type Key = Zeroizing<[u8; KEY_LEN]>;

/// Where the key is. It holds one, for one history.
pub trait Vault: Send + Sync {
    fn read(&self) -> Result<Option<Key>, Closed>;
    fn write(&self, key: &Key) -> Result<(), Closed>;
    fn remove(&self) -> Result<(), Closed>;
}
/// It didn't answer, or said no.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Closed;

/// The Keychain on macOS and Credential Manager on Windows.
pub struct SystemVault;

#[cfg(any(target_os = "macos", windows))]
const SERVICE: &str = "app.zephium.clipboard";

#[cfg(any(target_os = "macos", windows))]
impl Vault for SystemVault {
    fn read(&self) -> Result<Option<Key>, Closed> {
        use zephium_credentials as vault;
        let _turn = vault::turn().map_err(|_| Closed)?;
        match vault::read_password(vault::running_identity(), SERVICE, "key") {
            Ok(bytes) => {
                let bytes = Zeroizing::new(bytes);
                // Another length is no key of ours, and opens nothing.
                Ok(<[u8; KEY_LEN]>::try_from(bytes.as_slice())
                    .ok()
                    .map(Zeroizing::new))
            }
            Err(vault::VaultError::Missing) => Ok(None),
            Err(_) => Err(Closed),
        }
    }
    fn write(&self, key: &Key) -> Result<(), Closed> {
        use zephium_credentials as vault;
        let _turn = vault::turn().map_err(|_| Closed)?;
        vault::write_password(SERVICE, "key", &key[..]).map_err(|_| Closed)
    }
    fn remove(&self) -> Result<(), Closed> {
        use zephium_credentials as vault;
        let _turn = vault::turn().map_err(|_| Closed)?;
        match vault::delete_password(SERVICE, "key") {
            Ok(()) | Err(vault::VaultError::Missing) => Ok(()),
            Err(_) => Err(Closed),
        }
    }
}

/// For a copy of the program whose things are gone when it quits: its key is
/// only ever in memory, and nobody is asked for it.
#[derive(Default)]
pub struct OwnVault(Mutex<Option<Key>>);

impl Vault for OwnVault {
    fn read(&self) -> Result<Option<Key>, Closed> {
        Ok(self
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone())
    }
    fn write(&self, key: &Key) -> Result<(), Closed> {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = Some(key.clone());
        Ok(())
    }
    fn remove(&self) -> Result<(), Closed> {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = None;
        Ok(())
    }
}

pub fn new_key() -> Option<Key> {
    let mut key = Zeroizing::new([0; KEY_LEN]);
    SystemRandom::new().fill(&mut key[..]).ok()?;
    Some(key)
}

/// The parts of one piece.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    /// What the list needs of it.
    Head,
    Body,
    /// Its picture, small.
    Small,
}

impl Part {
    fn file(self, id: u64) -> String {
        match self {
            Self::Head => format!("{HEADS}{}", id / SHARE),
            Self::Body => format!("{id}.body"),
            Self::Small => format!("{id}.small"),
        }
    }
}

/// Whether the heads of these two lie in the same file.
pub fn together(one: u64, other: u64) -> bool {
    one / SHARE == other / SHARE
}

fn bound(id: u64, part: Part) -> Aad<[u8; 17]> {
    let mut said = [0; 17];
    said[..8].copy_from_slice(MAGIC);
    said[8..16].copy_from_slice(&id.to_le_bytes());
    said[16] = part as u8;
    Aad::from(said)
}

/// Seals what `fill` writes, which is `long` bytes, where it is written: a
/// large picture is there once and never twice.
pub fn seal_with(
    key: &Key,
    id: u64,
    part: Part,
    long: usize,
    fill: impl FnOnce(&mut Big),
) -> Option<Big> {
    let mut nonce = [0; NONCE_LEN];
    SystemRandom::new().fill(&mut nonce).ok()?;
    let sealer = LessSafeKey::new(UnboundKey::new(&CHACHA20_POLY1305, &key[..]).ok()?);
    let mut out = Big::room(NONCE_LEN + long + CHACHA20_POLY1305.tag_len());
    out.extend_from_slice(&nonce);
    fill(&mut out);
    let nonce = Nonce::assume_unique_for_key(nonce);
    let tag = sealer
        .seal_in_place_separate_tag(nonce, bound(id, part), &mut out[NONCE_LEN..])
        .ok()?;
    out.extend_from_slice(tag.as_ref());
    Some(out)
}

pub fn seal(key: &Key, id: u64, part: Part, plain: &[u8]) -> Option<Big> {
    seal_with(key, id, part, plain.len(), |out| {
        out.extend_from_slice(plain)
    })
}

/// Opens it where it lies, and says how long it is after the nonce.
fn open_within(key: &Key, id: u64, part: Part, all: &mut [u8]) -> Option<usize> {
    let (nonce, sealed) = all.split_at_mut_checked(NONCE_LEN)?;
    let nonce = Nonce::try_assume_unique_for_key(nonce).ok()?;
    let sealer = LessSafeKey::new(UnboundKey::new(&CHACHA20_POLY1305, &key[..]).ok()?);
    let plain = sealer.open_in_place(nonce, bound(id, part), sealed).ok()?;
    Some(plain.len())
}

pub fn open(key: &Key, id: u64, part: Part, sealed: &[u8]) -> Option<Zeroizing<Vec<u8>>> {
    let mut plain = Zeroizing::new(sealed.to_vec());
    let long = open_within(key, id, part, &mut plain)?;
    plain.drain(..NONCE_LEN);
    plain.truncate(long);
    Some(plain)
}

/// One part, opened in the memory it was read into.
pub struct Opened {
    all: Big,
    long: usize,
}

impl Deref for Opened {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        &self.all[NONCE_LEN..NONCE_LEN + self.long]
    }
}

/// The folder everything lies in.
pub struct Place(pub PathBuf);

impl Place {
    fn write(&self, name: &str, bytes: &[u8]) -> bool {
        replace(&self.0.join(name), bytes).is_ok()
    }

    /// The heads that open with this key, in no order. Somebody waits for the
    /// list, so many files are read by several hands.
    pub fn heads(&self, key: &Key) -> Vec<(u64, Zeroizing<Vec<u8>>)> {
        const HANDS: usize = 4;
        let files = std::fs::read_dir(&self.0).into_iter().flatten().flatten();
        let names = files.filter_map(|file| file.file_name().into_string().ok());
        let names: Vec<_> = names.filter(|name| name.starts_with(HEADS)).collect();
        if names.len() < HANDS * 4 {
            return self.heads_in(&names, key);
        }
        std::thread::scope(|scope| {
            let parts = names.chunks(names.len().div_ceil(HANDS));
            let hands: Vec<_> = parts
                .map(|part| scope.spawn(|| self.heads_in(part, key)))
                .collect();
            let read = hands.into_iter().filter_map(|hand| hand.join().ok());
            read.flatten().collect()
        })
    }

    fn heads_in(&self, names: &[String], key: &Key) -> Vec<(u64, Zeroizing<Vec<u8>>)> {
        let mut heads = Vec::new();
        for name in names {
            let all = std::fs::read(self.0.join(name)).unwrap_or_default();
            let mut rest = all.as_slice();
            while let Some((frame, after)) = rest.split_at_checked(FRAME) {
                let (id, long) = frame.split_at(8);
                let id = u64::from_le_bytes(id.try_into().unwrap_or_default());
                let long = u32::from_le_bytes(long.try_into().unwrap_or_default());
                let Some((sealed, after)) = after.split_at_checked(long as usize) else {
                    break;
                };
                heads.extend(open(key, id, Part::Head, sealed).map(|head| (id, head)));
                rest = after;
            }
        }
        heads
    }

    /// Writes the files these `changed` ones are in. `heads` are all that
    /// belong there, see [`together`].
    pub fn set_heads(
        &self,
        key: &Key,
        heads: &[(u64, Zeroizing<Vec<u8>>)],
        changed: &[u64],
    ) -> bool {
        let mut files: Vec<u64> = changed.iter().map(|id| id / SHARE).collect();
        files.sort_unstable();
        files.dedup();
        files.into_iter().all(|file| {
            let mut all = Vec::new();
            for (id, head) in heads.iter().filter(|(id, _)| id / SHARE == file) {
                let Some(sealed) = seal(key, *id, Part::Head, head) else {
                    return false;
                };
                all.extend_from_slice(&id.to_le_bytes());
                all.extend_from_slice(&(sealed.len() as u32).to_le_bytes());
                all.extend_from_slice(&sealed);
            }
            let name = Part::Head.file(file * SHARE);
            if all.is_empty() {
                self.remove(&name);
                return true;
            }
            self.write(&name, &all)
        })
    }

    fn remove(&self, name: &str) {
        let _ = std::fs::remove_file(self.0.join(name));
    }

    pub fn part(&self, key: &Key, id: u64, part: Part) -> Option<Opened> {
        let mut file = File::open(self.0.join(part.file(id))).ok()?;
        let long = usize::try_from(file.metadata().ok()?.len()).ok()?;
        let mut all = Big::read_from(&mut file, long)?;
        let long = open_within(key, id, part, &mut all)?;
        Some(Opened { all, long })
    }

    /// Writes what [`seal`] made of this part.
    pub fn set_part(&self, id: u64, part: Part, sealed: Option<Big>) -> bool {
        sealed.is_some_and(|sealed| self.write(&part.file(id), &sealed))
    }

    pub fn forget(&self, id: u64) {
        for part in [Part::Body, Part::Small] {
            self.remove(&part.file(id));
        }
    }

    /// Everything goes, and an empty folder is there again.
    pub fn wipe(&self) -> std::io::Result<()> {
        gone(&self.0)?;
        make(&self.0)
    }
}

fn gone(folder: &Path) -> std::io::Result<()> {
    match std::fs::remove_dir_all(folder) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// A folder that goes with the program. Whoever made it holds its lock, so
/// one that nobody holds was left behind by a crash, and goes at the next
/// start. Its key was only in memory: nobody could open it any more.
pub struct Passing {
    pub folder: PathBuf,
    lock: PathBuf,
    held: Option<File>,
}

impl Passing {
    pub fn new(all: &Path) -> std::io::Result<Self> {
        make(all)?;
        sweep(all);
        loop {
            let mut number = [0; 8];
            SystemRandom::new()
                .fill(&mut number)
                .map_err(|_| std::io::ErrorKind::Other)?;
            let folder = all.join(format!("{:016x}", u64::from_le_bytes(number)));
            let lock = folder.with_extension("lock");
            let held = File::create_new(&lock)?;
            // Another start may have taken it for one that was left behind.
            if held.try_lock().is_err() || !lock.exists() {
                continue;
            }
            make(&folder)?;
            let held = Some(held);
            return Ok(Self { folder, lock, held });
        }
    }

    pub fn end(&mut self) {
        if let Some(held) = self.held.take() {
            let _ = gone(&self.folder);
            drop(held);
            let _ = std::fs::remove_file(&self.lock);
        }
    }
}

impl Drop for Passing {
    fn drop(&mut self) {
        self.end();
    }
}

/// Clears away what a program left behind that is gone.
pub fn sweep(all: &Path) {
    for file in std::fs::read_dir(all).into_iter().flatten().flatten() {
        let lock = file.path();
        if lock.extension().is_none_or(|end| end != "lock") {
            continue;
        }
        let Ok(held) = File::open(&lock) else {
            continue;
        };
        if held.try_lock().is_ok() && gone(&lock.with_extension("")).is_ok() {
            drop(held);
            let _ = std::fs::remove_file(&lock);
        }
    }
}

/// A folder only this account can look into.
pub fn make(folder: &Path) -> std::io::Result<()> {
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt as _;
        builder.mode(0o700);
    }
    builder.create(folder)
}

/// Writes beside the old file and then takes its place, so what was there
/// stays whole whatever happens. Only this account can read it.
pub fn replace(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let folder = path.parent().ok_or(std::io::ErrorKind::NotFound)?;
    make(folder)?;
    let mut file = tempfile::NamedTempFile::new_in(folder)?;
    file.write_all(bytes)?;
    file.persist(path)?;
    Ok(())
}
