//! Where the pieces lie, and what they are sealed with. Every piece is sealed
//! by itself, bound to its number and its part, so that none can stand in for
//! another. Without the key nothing here says anything, not even when.
use ring::aead::{Aad, LessSafeKey, Nonce, UnboundKey, CHACHA20_POLY1305, NONCE_LEN};
use ring::rand::{SecureRandom, SystemRandom};
use std::{
    collections::HashMap,
    io::Write as _,
    path::{Path, PathBuf},
};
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

pub fn seal(key: &Key, id: u64, part: Part, plain: &[u8]) -> Option<Vec<u8>> {
    let mut nonce = [0; NONCE_LEN];
    SystemRandom::new().fill(&mut nonce).ok()?;
    let sealer = LessSafeKey::new(UnboundKey::new(&CHACHA20_POLY1305, &key[..]).ok()?);
    // As much room as it needs, so nothing readable is left by growing.
    let room = NONCE_LEN + plain.len() + CHACHA20_POLY1305.tag_len();
    let mut out = Vec::with_capacity(room);
    out.extend_from_slice(&nonce);
    out.extend_from_slice(plain);
    let nonce = Nonce::assume_unique_for_key(nonce);
    let tag = sealer
        .seal_in_place_separate_tag(nonce, bound(id, part), &mut out[NONCE_LEN..])
        .ok()?;
    out.extend_from_slice(tag.as_ref());
    Some(out)
}

pub fn open(key: &Key, id: u64, part: Part, sealed: &[u8]) -> Option<Zeroizing<Vec<u8>>> {
    let (nonce, sealed) = sealed.split_at_checked(NONCE_LEN)?;
    let nonce = Nonce::try_assume_unique_for_key(nonce).ok()?;
    let sealer = LessSafeKey::new(UnboundKey::new(&CHACHA20_POLY1305, &key[..]).ok()?);
    let mut plain = Zeroizing::new(sealed.to_vec());
    let long = sealer
        .open_in_place(nonce, bound(id, part), &mut plain)
        .ok()?
        .len();
    plain.truncate(long);
    Some(plain)
}

/// A folder of its own, or nothing but memory.
pub enum Place {
    Folder(PathBuf),
    Memory(HashMap<String, Vec<u8>>),
}

impl Place {
    fn read(&self, name: &str) -> Option<Vec<u8>> {
        match self {
            Self::Folder(folder) => std::fs::read(folder.join(name)).ok(),
            Self::Memory(files) => files.get(name).cloned(),
        }
    }

    fn write(&mut self, name: &str, bytes: Vec<u8>) -> std::io::Result<()> {
        match self {
            Self::Folder(folder) => replace(&folder.join(name), &bytes),
            Self::Memory(files) => {
                files.insert(name.to_owned(), bytes);
                Ok(())
            }
        }
    }

    /// The heads that open with this key.
    pub fn heads(&self, key: &Key) -> Vec<(u64, Zeroizing<Vec<u8>>)> {
        let names: Vec<String> = match self {
            Self::Folder(folder) => {
                let files = std::fs::read_dir(folder).into_iter().flatten().flatten();
                files
                    .filter_map(|file| file.file_name().into_string().ok())
                    .collect()
            }
            Self::Memory(files) => files.keys().cloned().collect(),
        };
        let mut heads = Vec::new();
        for name in names.iter().filter(|name| name.starts_with(HEADS)) {
            let all = self.read(name).unwrap_or_default();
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
        &mut self,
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
            self.write(&name, all).is_ok()
        })
    }

    fn remove(&mut self, name: &str) {
        match self {
            Self::Folder(folder) => {
                let _ = std::fs::remove_file(folder.join(name));
            }
            Self::Memory(files) => {
                files.remove(name);
            }
        }
    }

    pub fn part(&self, key: &Key, id: u64, part: Part) -> Option<Zeroizing<Vec<u8>>> {
        open(key, id, part, &self.read(&part.file(id))?)
    }

    pub fn set_part(&mut self, key: &Key, id: u64, part: Part, plain: &[u8]) -> bool {
        seal(key, id, part, plain).is_some_and(|sealed| self.write(&part.file(id), sealed).is_ok())
    }

    pub fn forget(&mut self, id: u64) {
        for part in [Part::Body, Part::Small] {
            self.remove(&part.file(id));
        }
    }

    /// Everything goes, and an empty folder is there again.
    pub fn wipe(&mut self) -> std::io::Result<()> {
        match self {
            Self::Folder(folder) => {
                match std::fs::remove_dir_all(&*folder) {
                    Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e),
                    _ => {}
                }
                make(folder)
            }
            Self::Memory(files) => {
                files.clear();
                Ok(())
            }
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
