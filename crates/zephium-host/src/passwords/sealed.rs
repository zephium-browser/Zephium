//! What a person keeps, as one sealed file per profile. Sites and names are
//! sealed too: the file says nothing about where they have accounts. The key
//! lives in the system's own store and is read only when the file is.
use super::Kept;
use ring::aead::{Aad, LessSafeKey, Nonce, UnboundKey, CHACHA20_POLY1305, NONCE_LEN};
use ring::rand::{SecureRandom, SystemRandom};
use std::{
    collections::HashMap,
    io::Write as _,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, PoisonError},
};
use zephium_core::ids::ProfileId;
use zeroize::Zeroizing;

const MAGIC: &[u8; 8] = b"ZEPHPW01";
const MAX_FILE: u64 = 32 * 1024 * 1024;
pub const KEY_LEN: usize = 32;
pub type Key = Zeroizing<[u8; KEY_LEN]>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    /// There is a file and no key for it, or it is not what was written.
    Lost,
    /// The system's store did not answer.
    Closed,
    /// The disk did not take it. Nothing changed.
    Unsaved,
}

/// Where the keys are. Tests and throwaway profiles never use the system's.
pub trait Keys: Send + Sync {
    fn read(&self, profile: ProfileId) -> Result<Option<Key>, Fault>;
    fn write(&self, profile: ProfileId, key: &Key) -> Result<(), Fault>;
    fn remove(&self, profile: ProfileId) -> Result<(), Fault>;
}

/// The Keychain on macOS and Credential Manager on Windows.
pub(super) struct SystemKeys;

#[cfg(any(target_os = "macos", windows))]
impl SystemKeys {
    fn service(profile: ProfileId) -> String {
        format!("app.zephium.passwords.{profile}")
    }
}
#[cfg(any(target_os = "macos", windows))]
impl Keys for SystemKeys {
    fn read(&self, profile: ProfileId) -> Result<Option<Key>, Fault> {
        use zephium_credentials as vault;
        let _turn = vault::turn().map_err(|_| Fault::Closed)?;
        match vault::read_password(vault::running_identity(), &Self::service(profile), "key") {
            Ok(bytes) => <[u8; KEY_LEN]>::try_from(bytes.as_slice())
                .map(|key| Some(Zeroizing::new(key)))
                .map_err(|_| Fault::Lost),
            Err(vault::VaultError::Missing) => Ok(None),
            Err(_) => Err(Fault::Closed),
        }
    }
    fn write(&self, profile: ProfileId, key: &Key) -> Result<(), Fault> {
        use zephium_credentials as vault;
        let _turn = vault::turn().map_err(|_| Fault::Closed)?;
        vault::write_password(&Self::service(profile), "key", &key[..]).map_err(|_| Fault::Closed)
    }
    fn remove(&self, profile: ProfileId) -> Result<(), Fault> {
        use zephium_credentials as vault;
        let _turn = vault::turn().map_err(|_| Fault::Closed)?;
        vault::delete_password(&Self::service(profile), "key").map_err(|_| Fault::Closed)
    }
}

/// Keys that live as long as the program: for throwaway profiles and tests.
#[derive(Clone, Default)]
pub(super) struct MadeUpKeys(Arc<Mutex<HashMap<ProfileId, Key>>>);
impl Keys for MadeUpKeys {
    fn read(&self, profile: ProfileId) -> Result<Option<Key>, Fault> {
        let keys = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        Ok(keys.get(&profile).cloned())
    }
    fn write(&self, profile: ProfileId, key: &Key) -> Result<(), Fault> {
        let mut keys = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        keys.insert(profile, key.clone());
        Ok(())
    }
    fn remove(&self, profile: ProfileId) -> Result<(), Fault> {
        let mut keys = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        keys.remove(&profile);
        Ok(())
    }
}

pub(super) struct File {
    path: PathBuf,
    profile: ProfileId,
    keys: Arc<dyn Keys>,
    key: Option<Key>,
}

pub(super) fn path(root: &Path, profile: ProfileId) -> PathBuf {
    root.join("passwords").join(format!("{profile}.sealed"))
}

impl File {
    pub fn new(root: &Path, profile: ProfileId, keys: Arc<dyn Keys>) -> Self {
        Self {
            path: path(root, profile),
            profile,
            keys,
            key: None,
        }
    }
    /// Whether there is anything to open. Asks the disk only, never the key.
    pub fn exists(&self) -> bool {
        self.path.exists()
    }
    fn aad(&self) -> Aad<Vec<u8>> {
        let mut said = MAGIC.to_vec();
        said.extend_from_slice(&self.profile.bytes());
        Aad::from(said)
    }
    fn sealer(key: &Key) -> Result<LessSafeKey, Fault> {
        UnboundKey::new(&CHACHA20_POLY1305, &key[..])
            .map(LessSafeKey::new)
            .map_err(|_| Fault::Lost)
    }

    pub fn read(&mut self) -> Result<Kept, Fault> {
        match std::fs::symlink_metadata(&self.path) {
            Ok(file) if file.is_file() && file.len() <= MAX_FILE => {}
            Ok(_) => return Err(Fault::Lost),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Kept::default()),
            Err(_) => return Err(Fault::Closed),
        }
        let bytes = std::fs::read(&self.path).map_err(|_| Fault::Closed)?;
        let sealed = bytes.strip_prefix(MAGIC).ok_or(Fault::Lost)?;
        let (nonce, sealed) = sealed.split_at_checked(NONCE_LEN).ok_or(Fault::Lost)?;
        let nonce = Nonce::try_assume_unique_for_key(nonce).map_err(|_| Fault::Lost)?;
        let key = self.keys.read(self.profile)?.ok_or(Fault::Lost)?;
        let mut open = Zeroizing::new(sealed.to_vec());
        let plain = Self::sealer(&key)?
            .open_in_place(nonce, self.aad(), &mut open)
            .map_err(|_| Fault::Lost)?;
        let kept = serde_json::from_slice(plain).map_err(|_| Fault::Lost)?;
        self.key = Some(key);
        Ok(kept)
    }

    /// Writes beside the old file and then takes its place, so what was there
    /// stays whole whatever happens.
    pub fn write(&mut self, kept: &Kept) -> Result<(), Fault> {
        let random = SystemRandom::new();
        if self.key.is_none() {
            // A file whose key is gone is never written over in passing.
            if self.exists() {
                return Err(Fault::Lost);
            }
            let mut key = Zeroizing::new([0; KEY_LEN]);
            random.fill(&mut key[..]).map_err(|_| Fault::Closed)?;
            self.keys.write(self.profile, &key)?;
            self.key = Some(key);
        }
        let key = self.key.as_ref().ok_or(Fault::Lost)?;
        let mut nonce = [0; NONCE_LEN];
        random.fill(&mut nonce).map_err(|_| Fault::Closed)?;
        // Room for the tag, so nothing readable is left behind by growing.
        let plain = Zeroizing::new(serde_json::to_vec(kept).map_err(|_| Fault::Unsaved)?);
        let mut sealed = Zeroizing::new(Vec::with_capacity(plain.len() + 16));
        sealed.extend_from_slice(&plain);
        Self::sealer(key)?
            .seal_in_place_append_tag(
                Nonce::assume_unique_for_key(nonce),
                self.aad(),
                &mut *sealed,
            )
            .map_err(|_| Fault::Unsaved)?;
        self.put(&nonce, &sealed).map_err(|_| Fault::Unsaved)
    }
    fn put(&self, nonce: &[u8], sealed: &[u8]) -> std::io::Result<()> {
        let folder = self.path.parent().ok_or(std::io::ErrorKind::NotFound)?;
        std::fs::create_dir_all(folder)?;
        // Only this account may read it: the temporary file is made so.
        let mut file = tempfile::NamedTempFile::new_in(folder)?;
        file.write_all(MAGIC)?;
        file.write_all(nonce)?;
        file.write_all(sealed)?;
        file.as_file().sync_all()?;
        file.persist(&self.path)?;
        Ok(())
    }

    /// Everything goes: the file first, so a key left over opens nothing.
    pub fn forget(&mut self) -> Result<(), Fault> {
        self.key = None;
        forget(&self.path, self.profile, &*self.keys)
    }
}

pub(super) fn forget(path: &Path, profile: ProfileId, keys: &dyn Keys) -> Result<(), Fault> {
    match std::fs::remove_file(path) {
        // Nothing was ever kept, so the system's store is not asked either.
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(_) => Err(Fault::Unsaved),
        Ok(()) => keys.remove(profile),
    }
}
