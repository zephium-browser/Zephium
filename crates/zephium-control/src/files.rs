use crate::{
    auth::{Token, TokenHash},
    ports::{Caller, ClientKind},
    transport::{native, Discovery},
    wire::{self, Error},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};
use ulid::Ulid;
#[derive(Clone)]
pub struct ControlFiles {
    dir: PathBuf,
    index_lock: Arc<Mutex<()>>,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GrantFile {
    pub client: String,
    pub token: Token,
}
type Index = BTreeMap<String, String>;

/// A connection the person said yes to, kept until they take it back.
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Known {
    pub caller: Caller,
    pub digest: TokenHash,
    /// Sites it may read as the person.
    #[serde(default)]
    pub sites: Vec<String>,
}

fn valid_id(id: &str) -> Result<(), Error> {
    if Ulid::from_string(id).is_ok() && id.len() == 26 {
        Ok(())
    } else {
        Err(Error::Invalid)
    }
}
fn read(path: &Path, max: usize) -> io::Result<Vec<u8>> {
    let mut buf = Vec::new();
    native::file(path, false)?
        .take(max as u64 + 1)
        .read_to_end(&mut buf)?;
    if buf.len() > max {
        return Err(io::ErrorKind::FileTooLarge.into());
    }
    Ok(buf)
}
fn atomic(path: &Path, content: &[u8]) -> io::Result<()> {
    let tmp = path.with_file_name(format!(".{}.tmp", Ulid::new()));
    let mut f = native::file(&tmp, true)?;
    let result = (|| {
        f.write_all(content)?;
        f.sync_all()?;
        drop(f);
        fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}
impl ControlFiles {
    pub fn open(dir: PathBuf, create: bool) -> io::Result<Self> {
        if !dir.is_absolute() {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        native::directory(&dir, create)?;
        Ok(Self {
            dir,
            index_lock: Default::default(),
        })
    }
    fn child(&self, name: &str, create: bool) -> Result<PathBuf, Error> {
        native::directory(&self.dir, false).map_err(|_| Error::Unauthorized)?;
        let p = self.dir.join(name);
        native::directory(&p, create).map_err(|_| Error::Unavailable)?;
        Ok(p)
    }
    pub fn discovery(&self) -> io::Result<Discovery> {
        native::directory(&self.dir, false)?;
        Ok(serde_json::from_slice(&read(
            &self.dir.join("endpoint.json"),
            wire::REQUEST_BYTES,
        )?)?)
    }
    pub fn publish(&self, d: &Discovery) -> io::Result<()> {
        atomic(
            &self.dir.join("endpoint.json"),
            &wire::encode(d, wire::REQUEST_BYTES).map_err(io::Error::other)?,
        )
    }
    pub(crate) fn unpublish(&self) {
        let _ = fs::remove_file(self.dir.join("endpoint.json"));
    }
    pub fn read_grant(&self, path: &Path) -> Result<GrantFile, Error> {
        let parent = self.child("grants", false)?;
        if path.parent() != Some(&parent) {
            return Err(Error::Unauthorized);
        }
        let id = path
            .file_name()
            .and_then(|s| s.to_str())
            .ok_or(Error::Invalid)?;
        valid_id(id)?;
        let grant: GrantFile =
            serde_json::from_slice(&read(path, 512).map_err(|_| Error::Unauthorized)?)
                .map_err(|_| Error::Unauthorized)?;
        if grant.client != id {
            return Err(Error::Unauthorized);
        }
        Ok(grant)
    }
    pub(crate) fn write_grant(&self, grant: &GrantFile) -> Result<PathBuf, Error> {
        valid_id(&grant.client)?;
        let path = self.child("grants", true)?.join(&grant.client);
        atomic(&path, &wire::encode(grant, 512)?).map_err(|_| Error::Unavailable)?;
        Ok(path)
    }
    pub(crate) fn clear_session_grants(&self) -> Result<(), Error> {
        if let Some(dir) = self.existing_child("grants")? {
            for entry in fs::read_dir(dir).map_err(|_| Error::Unavailable)? {
                let entry = entry.map_err(|_| Error::Unavailable)?;
                if !entry.file_type().map_err(|_| Error::Unavailable)?.is_dir()
                    && entry.file_name().to_str().is_some_and(|name| {
                        valid_id(
                            name.strip_prefix('.')
                                .and_then(|s| s.strip_suffix(".tmp"))
                                .unwrap_or(name),
                        )
                        .is_ok()
                    })
                {
                    remove(&entry.path())?;
                }
            }
        }
        Ok(())
    }
    pub(crate) fn delete_grant(&self, id: &str) -> Result<(), Error> {
        valid_id(id)?;
        let Some(path) = self.existing_child("grants")? else {
            return Ok(());
        };
        remove(&path.join(id))
    }
    fn index(path: &Path) -> Result<Index, Error> {
        match read(&path.join("index.json"), wire::REQUEST_BYTES) {
            Ok(bytes) => serde_json::from_slice(&bytes).map_err(|_| Error::Invalid),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Index::new()),
            Err(_) => Err(Error::Unauthorized),
        }
    }
    /// Avoid automatically selecting another launcher's credential merely
    /// because its display name matches. This is a lookup hint only. The
    /// server authenticates the token, never a process or display name.
    pub fn key(kind: ClientKind, name: &str, profile: &str) -> String {
        Self::peer_key(kind, name, profile, std::process::id())
    }

    pub(crate) fn peer_key(kind: ClientKind, name: &str, profile: &str, pid: u32) -> String {
        let parent = crate::transport::parent_process_name(pid);
        Self::lookup(kind, name, profile, parent.as_deref())
    }

    fn lookup(kind: ClientKind, name: &str, profile: &str, parent: Option<&str>) -> String {
        use sha2::{Digest, Sha256};
        let door = match kind {
            ClientKind::Cli => "cli",
            ClientKind::Mcp => "mcp",
            ClientKind::Session => "session",
        };
        let mut key = Sha256::new();
        for field in [parent.unwrap_or_default(), name, profile] {
            key.update((field.len() as u64).to_le_bytes());
            key.update(field.as_bytes());
        }
        format!("{door}:2:{:x}", key.finalize())
    }
    fn existing_child(&self, name: &str) -> Result<Option<PathBuf>, Error> {
        native::directory(&self.dir, false).map_err(|_| Error::Unauthorized)?;
        let path = self.dir.join(name);
        match native::directory(&path, false) {
            Ok(()) => Ok(Some(path)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(_) => Err(Error::Unauthorized),
        }
    }
    pub fn paired_token(&self, key: &str) -> Result<Option<Token>, Error> {
        let Some(path) = self.existing_child("tokens")? else {
            return Ok(None);
        };
        let Some(id) = Self::index(&path)?.remove(key) else {
            return Ok(None);
        };
        self.token_by_id(&id)
    }
    pub(crate) fn token_by_id(&self, id: &str) -> Result<Option<Token>, Error> {
        valid_id(id)?;
        let path = self.child("tokens", false)?;
        let bytes = match read(&path.join(id), 57) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(_) => return Err(Error::Unauthorized),
        };
        String::from_utf8(bytes)
            .map_err(|_| Error::Unauthorized)?
            .try_into()
            .map(Some)
    }
    /// Keep the key for a name. Returns the connection that had it before.
    pub(crate) fn write_token(
        &self,
        key: String,
        id: &str,
        token: &Token,
    ) -> Result<Option<String>, Error> {
        valid_id(id)?;
        let _guard = self.index_lock.lock().map_err(|_| Error::Unavailable)?;
        let path = self.child("tokens", true)?;
        let mut index = Self::index(&path)?;
        let old = index.insert(key, id.to_owned());
        let bytes = wire::encode(&index, wire::REQUEST_BYTES)?;
        let dest = path.join(id);
        atomic(&dest, token.bytes()).map_err(|_| Error::Unavailable)?;
        if atomic(&path.join("index.json"), &bytes).is_err() {
            let _ = remove(&dest);
            return Err(Error::Unavailable);
        }
        if let Some(old) = &old {
            valid_id(old)?;
            remove(&path.join(old))?;
        }
        Ok(old)
    }
    fn read_known(&self) -> Result<Vec<Known>, Error> {
        native::directory(&self.dir, false).map_err(|_| Error::Unauthorized)?;
        match read(&self.dir.join("clients.json"), wire::REQUEST_BYTES) {
            Ok(bytes) => serde_json::from_slice(&bytes).map_err(|_| Error::Invalid),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
            Err(_) => Err(Error::Unauthorized),
        }
    }
    fn change_known(&self, change: impl FnOnce(&mut Vec<Known>)) -> Result<(), Error> {
        let _guard = self.index_lock.lock().map_err(|_| Error::Unavailable)?;
        // A damaged list is no reason to keep a door open: it starts again empty.
        let mut rows = self.read_known().unwrap_or_default();
        change(&mut rows);
        atomic(
            &self.dir.join("clients.json"),
            &wire::encode(&rows, wire::REQUEST_BYTES)?,
        )
        .map_err(|_| Error::Unavailable)
    }
    /// What the person allowed in this profile.
    pub fn known(&self, profile: &str) -> Vec<Known> {
        let mut rows = self.read_known().unwrap_or_default();
        rows.retain(|k| {
            k.caller.profile.id == profile
                && k.caller.kind != ClientKind::Session
                && valid_id(&k.caller.client).is_ok()
        });
        rows
    }
    pub fn remember(&self, known: Known) -> Result<(), Error> {
        self.change_known(|rows| {
            rows.retain(|k| k.caller.client != known.caller.client);
            rows.push(known);
        })
    }
    /// Forget a connection and its key.
    pub fn forget(&self, id: &str) -> Result<(), Error> {
        self.change_known(|rows| rows.retain(|k| k.caller.client != id))?;
        self.delete_token(id)
    }
    pub fn delete_token(&self, id: &str) -> Result<(), Error> {
        valid_id(id)?;
        let _guard = self.index_lock.lock().map_err(|_| Error::Unavailable)?;
        let Some(path) = self.existing_child("tokens")? else {
            return Ok(());
        };
        remove(&path.join(id))?;
        let mut index = Self::index(&path)?;
        index.retain(|_, v| v != id);
        atomic(
            &path.join("index.json"),
            &wire::encode(&index, wire::REQUEST_BYTES)?,
        )
        .map_err(|_| Error::Unavailable)
    }
}
fn remove(path: &Path) -> Result<(), Error> {
    match fs::remove_file(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        r => r.map_err(|_| Error::Unavailable),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_display_name_in_another_launcher_does_not_pick_up_the_saved_pairing() {
        let key =
            |name, launcher| ControlFiles::lookup(ClientKind::Mcp, name, "profile", Some(launcher));
        let own = key("A B", "first");
        assert_ne!(own, key("A B", "second"));
        assert_ne!(own, key("A-B", "first"));
    }

    #[test]
    fn startup_removes_dead_grants_and_preserves_paired_tokens() {
        let dir = tempfile::tempdir().unwrap();
        let files = ControlFiles::open(dir.path().join("control"), true).unwrap();
        let client = Ulid::new().to_string();
        let grant = GrantFile {
            client: client.clone(),
            token: Token::generate().unwrap(),
        };
        let path = files.write_grant(&grant).unwrap();
        let token = files.child("tokens", true).unwrap().join(&client);
        atomic(&token, grant.token.bytes()).unwrap();
        files.clear_session_grants().unwrap();
        files.clear_session_grants().unwrap();
        assert!(!path.exists());
        assert!(files.token_by_id(&client).unwrap().is_some());
    }
}
