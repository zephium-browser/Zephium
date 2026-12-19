use super::{now_secs, Hub};
use crate::{
    desk_pictures::{create_directory, real_directory},
    SqliteStore,
};
use rusqlite::{params, Connection, OptionalExtension, Result};
use sha2::{Digest, Sha256};
use std::{
    fs,
    path::{Path, PathBuf},
};
use zephium_core::ids::{ItemId, ProfileId};

const DAY: i64 = 86_400;
const MAP_BYTES: i64 = 64 * 1024 * 1024;
const SITE_BYTES: i64 = 16 * 1024 * 1024;

#[derive(Clone)]
pub struct CachedGlance {
    pub at: i64,
    pub glance: Vec<u8>,
    pub node_picture: Option<String>,
    pub card_picture: Option<String>,
    pub colour: Option<u32>,
}

impl CachedGlance {
    pub fn stale(&self, now: i64) -> bool {
        now.saturating_sub(self.at) >= DAY
    }
}

fn hex_digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn valid_digest(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn valid_jpeg(bytes: &[u8], max: usize) -> bool {
    bytes.len() <= max
        && bytes.ends_with(&[0xff, 0xd9])
        && image::ImageReader::with_format(std::io::Cursor::new(bytes), image::ImageFormat::Jpeg)
            .into_dimensions()
            .is_ok_and(|(w, h)| (1..=640).contains(&w) && (1..=640).contains(&h))
}

fn checked_dir(
    root: &Path,
    profile: ProfileId,
    folder: &str,
    create: bool,
) -> std::io::Result<Option<PathBuf>> {
    let mut path = root.to_owned();
    for name in ["browser-cache", &profile.to_string(), folder] {
        path.push(name);
        if create {
            create_directory(&path)?;
        } else if !real_directory(&path)? {
            return Ok(None);
        }
    }
    Ok(Some(path))
}

#[cfg(not(windows))]
fn private_folder(
    dir: &Path,
    create: bool,
) -> std::io::Result<zephium_private_fs::PrivateDirectory> {
    use zephium_private_fs::{LockedPrivateNamespace, PrivateComponent};
    let parent = dir.parent().ok_or(std::io::ErrorKind::InvalidInput)?;
    let root = if create {
        LockedPrivateNamespace::open_or_create(parent)
    } else {
        LockedPrivateNamespace::open_existing(parent)
    }
    .map_err(std::io::Error::other)?;
    let folder = PrivateComponent::new(
        dir.file_name()
            .and_then(|s| s.to_str())
            .ok_or(std::io::ErrorKind::InvalidInput)?,
    )
    .map_err(std::io::Error::other)?;
    root.directory()
        .open_private_child(&folder)
        .map_err(std::io::Error::other)
}

fn read_file(dir: &Path, digest: &str, max: usize) -> Option<Vec<u8>> {
    if !valid_digest(digest) {
        return None;
    }
    let name = format!("{digest}.jpg");
    #[cfg(not(windows))]
    let bytes = private_folder(dir, false)
        .ok()?
        .read_bounded_regular(
            &zephium_private_fs::PrivateComponent::new(name).ok()?,
            zephium_private_fs::ByteLimit::new(max).ok()?,
        )
        .ok()??;
    #[cfg(windows)]
    let bytes = {
        use std::io::Read;
        let path = dir.join(name);
        let meta = fs::symlink_metadata(&path).ok()?;
        if !meta.is_file() || meta.len() > max as u64 {
            return None;
        }
        let mut bytes = Vec::with_capacity(meta.len() as usize);
        fs::File::open(path)
            .ok()?
            .take(max as u64 + 1)
            .read_to_end(&mut bytes)
            .ok()?;
        bytes
    };
    (valid_jpeg(&bytes, max) && hex_digest(&bytes) == digest).then_some(bytes)
}
#[cfg(not(windows))]
fn publish(dir: &Path, digest: &str, bytes: &[u8]) -> std::io::Result<()> {
    use zephium_private_fs::{ByteLimit, PrivateComponent};
    let folder = private_folder(dir, true)?;
    let name = PrivateComponent::new(format!("{digest}.jpg")).map_err(std::io::Error::other)?;
    let limit = ByteLimit::new(bytes.len()).map_err(std::io::Error::other)?;
    if let Some(held) = folder
        .read_bounded_regular(&name, limit)
        .map_err(std::io::Error::other)?
    {
        return if held == bytes {
            Ok(())
        } else {
            Err(std::io::ErrorKind::InvalidData.into())
        };
    }
    let tmp = PrivateComponent::new(format!(
        "{}.tmp",
        ulid::Ulid::new().to_string().to_ascii_lowercase()
    ))
    .map_err(std::io::Error::other)?;
    folder
        .write_new_synced(&tmp, bytes, limit)
        .map_err(std::io::Error::other)?;
    folder
        .publish_noreplace_verified_regular(&tmp, &name)
        .map(|_| ())
        .map_err(std::io::Error::other)
}
#[cfg(windows)]
fn publish(dir: &Path, digest: &str, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let path = dir.join(format!("{digest}.jpg"));
    if path.try_exists()? {
        return if read_file(dir, digest, bytes.len()).is_some() {
            Ok(())
        } else {
            Err(std::io::ErrorKind::InvalidData.into())
        };
    }
    let tmp = dir.join(format!(
        "{}.tmp",
        ulid::Ulid::new().to_string().to_ascii_lowercase()
    ));
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&tmp)?;
    let result = (|| {
        file.write_all(bytes)?;
        file.sync_data()?;
        drop(file);
        zephium_private_fs::rename_file_no_replace(&tmp, &path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}

fn io_error(error: std::io::Error) -> rusqlite::Error {
    rusqlite::Error::ToSqlConversionFailure(Box::new(error))
}

fn remove_file(dir: &Path, digest: &str) -> Result<()> {
    if !valid_digest(digest) {
        return Err(rusqlite::Error::InvalidQuery);
    }
    match fs::remove_file(dir.join(format!("{digest}.jpg"))) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        other => other.map_err(io_error),
    }
}

fn remove_unused_preview(conn: &Connection, dir: &Path, digest: &str) -> Result<()> {
    let held: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM tab_preview WHERE digest=?1)",
        [digest],
        |row| row.get(0),
    )?;
    if !held {
        remove_file(dir, digest)?;
    }
    Ok(())
}

impl Hub {
    fn cache_conn(&mut self, profile: ProfileId) -> Result<&mut Connection> {
        if !self.knows(profile) {
            return Err(rusqlite::Error::InvalidQuery);
        }
        self.profile_conn(profile)
    }

    fn cache_dir(&mut self, profile: ProfileId, folder: &str, create: bool) -> Result<PathBuf> {
        self.cache_conn(profile)?;
        checked_dir(
            self.dir.as_deref().ok_or(rusqlite::Error::InvalidQuery)?,
            profile,
            folder,
            create,
        )
        .map_err(io_error)?
        .ok_or(rusqlite::Error::QueryReturnedNoRows)
    }

    fn clear_cache(&mut self, profile: ProfileId) -> Result<()> {
        let tx = self.cache_conn(profile)?.transaction()?;
        tx.execute_batch("DELETE FROM map_site; DELETE FROM map_robots; DELETE FROM map_glance; DELETE FROM map_picture; DELETE FROM tab_preview;")?;
        tx.commit()?;
        if let Some(root) = &self.dir {
            super::deletion::remove_profile_directory(root, profile, "browser-cache")
                .map_err(io_error)?;
        }
        Ok(())
    }

    fn put_picture(&mut self, profile: ProfileId, bytes: &[u8]) -> Result<String> {
        if !valid_jpeg(bytes, 72 * 1024) {
            return Err(rusqlite::Error::InvalidQuery);
        }
        let dir = self.cache_dir(profile, "map-pictures", true)?;
        let hash = hex_digest(bytes);
        publish(&dir, &hash, bytes).map_err(io_error)?;
        let tx = self.cache_conn(profile)?.transaction()?;
        tx.execute("INSERT OR REPLACE INTO map_picture VALUES (?1,(SELECT COALESCE(MAX(used),0)+1 FROM map_picture),?2)",params![hash,bytes.len()])?;
        let (mut size, mut count): (i64, i64) =
            tx.query_row("SELECT SUM(bytes),COUNT(*) FROM map_picture", [], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })?;
        let mut evicted = Vec::new();
        while size > MAP_BYTES || count > 4000 {
            let (old, n): (String, i64) = tx.query_row(
                "SELECT digest,bytes FROM map_picture ORDER BY used LIMIT 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?;
            tx.execute("DELETE FROM map_picture WHERE digest=?1", [&old])?;
            evicted.push(old);
            size -= n;
            count -= 1;
        }
        tx.commit()?;
        for old in evicted {
            remove_file(&dir, &old)?;
        }
        Ok(hash)
    }

    fn put_preview(
        &mut self,
        profile: ProfileId,
        tab: ItemId,
        address: [u8; 32],
        bytes: &[u8],
    ) -> Result<()> {
        if !valid_jpeg(bytes, 80 * 1024) {
            return Err(rusqlite::Error::InvalidQuery);
        }
        let dir = self.cache_dir(profile, "tab-previews", true)?;
        let digest = hex_digest(bytes);
        publish(&dir, &digest, bytes).map_err(io_error)?;
        let tx = self.cache_conn(profile)?.transaction()?;
        let old: Option<String> = tx
            .query_row(
                "SELECT digest FROM tab_preview WHERE tab=?1",
                [tab.bytes()],
                |r| r.get(0),
            )
            .optional()?;
        tx.execute(
            "INSERT OR REPLACE INTO tab_preview VALUES
             (?1,?2,?3,(SELECT COALESCE(MAX(used),0)+1 FROM tab_preview),?4)",
            params![tab.bytes(), address, digest, bytes.len()],
        )?;
        let evicted: Option<String> = tx
            .query_row(
                "DELETE FROM tab_preview WHERE tab IN
             (SELECT tab FROM tab_preview ORDER BY used DESC LIMIT -1 OFFSET 64) RETURNING digest",
                [],
                |row| row.get(0),
            )
            .optional()?;
        tx.commit()?;
        let conn = self.cache_conn(profile)?;
        for hash in old.iter().chain(evicted.iter()) {
            remove_unused_preview(conn, &dir, hash)?;
        }
        Ok(())
    }

    fn forget_preview(&mut self, profile: ProfileId, tab: ItemId) -> Result<()> {
        let dir = self.cache_dir(profile, "tab-previews", false)?;
        let tx = self.cache_conn(profile)?.transaction()?;
        let old: Option<String> = tx
            .query_row(
                "DELETE FROM tab_preview WHERE tab=?1 RETURNING digest",
                [tab.bytes()],
                |r| r.get(0),
            )
            .optional()?;
        tx.commit()?;
        if let Some(old) = old {
            remove_unused_preview(self.cache_conn(profile)?, &dir, &old)?;
        }
        Ok(())
    }

    pub(crate) fn prune_map_caches(&mut self) {
        for profile in self.registry.clone() {
            for (folder, table) in [
                ("map-pictures", "map_picture"),
                ("tab-previews", "tab_preview"),
            ] {
                let Some(dir) = self
                    .dir
                    .as_ref()
                    .and_then(|root| checked_dir(root, profile, folder, false).ok().flatten())
                else {
                    continue;
                };
                let Ok(entries) = dir.read_dir() else {
                    continue;
                };
                let Ok(conn) = self.cache_conn(profile) else {
                    continue;
                };
                let prune = if table == "map_picture" {
                    "DELETE FROM map_picture WHERE digest IN (
                      SELECT digest FROM (SELECT digest, ROW_NUMBER() OVER (ORDER BY used DESC) AS n,
                        SUM(bytes) OVER (ORDER BY used DESC) AS size FROM map_picture)
                      WHERE n>4000 OR size>67108864)"
                } else {
                    "DELETE FROM tab_preview WHERE tab IN (SELECT tab FROM tab_preview ORDER BY used DESC LIMIT -1 OFFSET 64)"
                };
                if conn.execute(prune, []).is_err() {
                    continue;
                }
                let Ok(mut query) = conn.prepare(&format!("SELECT digest FROM {table}")) else {
                    continue;
                };
                let Ok(rows) = query.query_map([], |r| r.get::<_, String>(0)) else {
                    continue;
                };
                let Ok(known) = rows.collect::<Result<std::collections::HashSet<_>>>() else {
                    continue;
                };
                for entry in entries.flatten() {
                    let name = entry.file_name();
                    let Some(name) = name.to_str() else { continue };
                    let orphan = name
                        .strip_suffix(".jpg")
                        .filter(|s| valid_digest(s))
                        .is_some_and(|hash| !known.contains(hash));
                    if orphan
                        || name
                            .strip_suffix(".tmp")
                            .is_some_and(|s| ulid::Ulid::from_string(s).is_ok())
                    {
                        let _ = fs::remove_file(entry.path());
                    }
                }
            }
        }
    }
}

impl SqliteStore {
    pub fn clear_map_cache_done(
        &self,
        profile: ProfileId,
        done: impl FnOnce(bool) + Send + 'static,
    ) -> bool {
        self.queue_browser_cache(move |hub| done(hub.clear_cache(profile).is_ok()))
    }
    pub fn clear_map_cache(&self, profile: ProfileId) -> bool {
        self.browser_cache_request(move |hub| hub.clear_cache(profile).is_ok())
            .unwrap_or(false)
    }
    pub fn map_picture(&self, profile: ProfileId, digest: String) -> Option<Vec<u8>> {
        if !valid_digest(&digest) {
            return None;
        }
        self.browser_cache_request(move |hub| {
            let dir=hub.cache_dir(profile,"map-pictures",false).ok()?;
            let count=hub.cache_conn(profile).ok()?.execute("UPDATE map_picture SET used=(SELECT MAX(used)+1 FROM map_picture) WHERE digest=?1",[&digest]).ok()?;
            (count==1).then(||read_file(&dir,&digest,72*1024)).flatten()
        }).flatten()
    }
    pub fn save_map_picture(&self, profile: ProfileId, bytes: Vec<u8>) -> Option<String> {
        self.browser_cache_request(move |hub| hub.put_picture(profile, &bytes).ok())
            .flatten()
    }
    pub fn saved_tab_preview(&self, profile: ProfileId, tab: ItemId, url: &str) -> Option<Vec<u8>> {
        let address: [u8; 32] = Sha256::digest(url.as_bytes()).into();
        self.browser_cache_request(move |hub| {
            let dir = hub.cache_dir(profile, "tab-previews", false).ok()?;
            let hash: String = hub
                .cache_conn(profile)
                .ok()?
                .query_row(
                    "SELECT digest FROM tab_preview WHERE tab=?1 AND address=?2",
                    params![tab.bytes(), address],
                    |r| r.get(0),
                )
                .ok()?;
            read_file(&dir, &hash, 80 * 1024)
        })
        .flatten()
    }
    pub fn queue_tab_preview(
        &self,
        profile: ProfileId,
        tab: ItemId,
        url: &str,
        bytes: &[u8],
    ) -> bool {
        if !valid_jpeg(bytes, 80 * 1024) {
            return false;
        }
        let address = Sha256::digest(url.as_bytes()).into();
        let bytes = bytes.to_vec();
        self.queue_browser_cache(move |hub| {
            let _ = hub.put_preview(profile, tab, address, &bytes);
        })
    }
    pub fn save_tab_preview(
        &self,
        profile: ProfileId,
        tab: ItemId,
        url: &str,
        bytes: Vec<u8>,
    ) -> bool {
        let address = Sha256::digest(url.as_bytes()).into();
        self.browser_cache_request(move |hub| {
            hub.put_preview(profile, tab, address, &bytes).is_ok()
        })
        .unwrap_or(false)
    }
    pub fn forget_tab_preview(&self, profile: ProfileId, tab: ItemId) -> bool {
        self.browser_cache_request(move |hub| hub.forget_preview(profile, tab).is_ok())
            .unwrap_or(false)
    }
    pub fn queue_map_glance(&self, profile: ProfileId, key: [u8; 8], glance: Vec<u8>) -> bool {
        if glance.is_empty() || glance.len() > 4096 {
            return false;
        }
        self.queue_browser_cache(move |hub|{
            let mut update=||->Result<()> {
                let tx=hub.cache_conn(profile)?.transaction()?;
                tx.execute("INSERT INTO map_glance(key,at,glance) VALUES (?1,?2,?3) ON CONFLICT(key) DO UPDATE SET at=excluded.at, glance=excluded.glance",params![key,now_secs(),glance])?;
                tx.execute("DELETE FROM map_glance WHERE key IN (SELECT key FROM map_glance ORDER BY at DESC,key DESC LIMIT -1 OFFSET 4000)",[])?;
                tx.commit()
            };
            let _=update();
        })
    }
    pub fn queue_map_pictures(
        &self,
        profile: ProfileId,
        key: [u8; 8],
        node: &[u8],
        card: &[u8],
        colour: Option<u32>,
    ) -> bool {
        if !valid_jpeg(node, 28 * 1024) || !valid_jpeg(card, 72 * 1024) {
            return false;
        }
        let (node, card) = (node.to_vec(), card.to_vec());
        self.queue_browser_cache(move |hub| {
            let (Ok(n), Ok(c)) = (
                hub.put_picture(profile, &node),
                hub.put_picture(profile, &card),
            ) else {
                return;
            };
            if let Ok(conn) = hub.cache_conn(profile) {
                let _ = conn.execute(
                    "UPDATE map_glance SET node_picture=?2,card_picture=?3,colour=?4 WHERE key=?1",
                    params![key, n, c, colour],
                );
            }
        })
    }
    pub fn save_map_glance(&self, profile: ProfileId, key: [u8; 8], glance: CachedGlance) -> bool {
        self.browser_cache_request(move |hub| {
            let tx=hub.cache_conn(profile)?.transaction()?;
            tx.execute("INSERT OR REPLACE INTO map_glance VALUES (?1,?2,?3,?4,?5,?6)",params![key,now_secs(),glance.glance,glance.node_picture,glance.card_picture,glance.colour])?;
            tx.execute("DELETE FROM map_glance WHERE key IN (SELECT key FROM map_glance ORDER BY at DESC,key DESC LIMIT -1 OFFSET 4000)",[])?;
            tx.commit()
        }).is_some_and(|r|r.is_ok())
    }
    pub fn map_glance(&self, profile: ProfileId, key: [u8; 8]) -> Option<CachedGlance> {
        self.browser_cache_request(move |hub|hub.cache_conn(profile).ok()?.query_row(
            "SELECT at,glance,node_picture,card_picture,colour FROM map_glance WHERE key=?1 AND at>?2 AND at<=?3",params![key,now_secs()-7*DAY,now_secs()],
            |r|Ok(CachedGlance{at:r.get(0)?,glance:r.get(1)?,node_picture:r.get(2)?,card_picture:r.get(3)?,colour:r.get(4)?})).ok()).flatten()
    }
    pub fn save_map_site(&self, profile: ProfileId, place: &str, bytes: Vec<u8>) -> bool {
        let place = hex_digest(place.as_bytes());
        self.browser_cache_request(move |hub|{
            let tx=hub.cache_conn(profile)?.transaction()?;
            tx.execute("INSERT OR REPLACE INTO map_site VALUES (?1,?2,?3)",params![place,now_secs(),bytes])?;
            tx.execute("DELETE FROM map_site WHERE place IN (SELECT place FROM (SELECT place,SUM(length(memo)) OVER (ORDER BY at DESC,place DESC) AS used,ROW_NUMBER() OVER (ORDER BY at DESC,place DESC) AS n FROM map_site) WHERE used>?1 OR n>4000)",[SITE_BYTES])?;
            tx.commit()
        }).is_some_and(|r|r.is_ok())
    }
    pub fn map_site(&self, profile: ProfileId, place: &str) -> Option<Vec<u8>> {
        let place = hex_digest(place.as_bytes());
        self.browser_cache_request(move |hub| {
            hub.cache_conn(profile)
                .ok()?
                .query_row(
                    "SELECT memo FROM map_site WHERE place=?1 AND at>?2 AND at<=?3",
                    params![place, now_secs() - DAY, now_secs()],
                    |r| r.get(0),
                )
                .ok()
        })
        .flatten()
    }
    pub fn save_map_robots(&self, profile: ProfileId, origin: String, rules: Vec<u8>) -> bool {
        if !super::favicons::valid_favicon_origin(&origin) || !origin.starts_with("https://") {
            return false;
        }
        self.browser_cache_request(move |hub| {
            let tx=hub.cache_conn(profile)?.transaction()?;
            tx.execute("INSERT OR REPLACE INTO map_robots VALUES (?1,?2,?3)",params![origin,now_secs(),rules])?;
            tx.execute("DELETE FROM map_robots WHERE origin IN (SELECT origin FROM (SELECT origin,SUM(length(rules)) OVER (ORDER BY at DESC,origin DESC) AS used,ROW_NUMBER() OVER (ORDER BY at DESC,origin DESC) AS n FROM map_robots) WHERE used>?1 OR n>4000)",[SITE_BYTES])?;
            tx.commit()
        }).is_some_and(|r|r.is_ok())
    }
    pub fn map_robots(&self, profile: ProfileId, origin: String) -> Option<(i64, Vec<u8>)> {
        self.browser_cache_request(move |hub| {
            hub.cache_conn(profile)
                .ok()?
                .query_row(
                    "SELECT at,rules FROM map_robots WHERE origin=?1 AND at>?2 AND at<=?3",
                    params![origin, now_secs() - DAY, now_secs()],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .ok()
        })
        .flatten()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zephium_core::{
        ports::store::Store,
        profiles::ProfileKind,
        session::{PersistedProfile, SessionState},
    };

    fn setup() -> (tempfile::TempDir, SqliteStore, ProfileId) {
        let dir = tempfile::tempdir().unwrap();
        let store = SqliteStore::open(dir.path()).unwrap();
        let id = ProfileId::from(1);
        store.save_session(SessionState {
            profiles: vec![PersistedProfile {
                id,
                kind: ProfileKind::Default,
                name: "Test".into(),
            }],
            ..Default::default()
        });
        assert!(store.flush());
        (dir, store, id)
    }
    fn jpeg(tag: u8, len: usize) -> Vec<u8> {
        let mut original = Vec::new();
        image::codecs::jpeg::JpegEncoder::new(&mut original)
            .encode(&[tag; 3], 1, 1, image::ExtendedColorType::Rgb8)
            .unwrap();
        let mut out = vec![255, 216];
        let mut padding = len - original.len();
        while padding > 0 {
            let chunk = padding.min(65530);
            out.extend_from_slice(&[255, 254]);
            out.extend_from_slice(&((chunk - 2) as u16).to_be_bytes());
            out.resize(out.len() + chunk - 4, tag);
            padding -= chunk;
        }
        out.extend_from_slice(&original[2..]);
        out
    }
    fn glance(size: usize) -> CachedGlance {
        CachedGlance {
            at: now_secs(),
            glance: vec![42; size],
            node_picture: None,
            card_picture: None,
            colour: Some(0xef532a),
        }
    }

    #[test]
    fn profile_cache_migrates_without_altering_existing_history() {
        let mut db = Connection::open_in_memory().unwrap();
        let migrations = crate::migrations::PROFILE;
        crate::migrations::apply(&mut db, &migrations[..48]).unwrap();
        let before: i64 = db
            .query_row("SELECT count(*) FROM history", [], |r| r.get(0))
            .unwrap();
        crate::migrations::apply(&mut db, migrations).unwrap();
        assert_eq!(
            db.pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))
                .unwrap(),
            crate::migrations::PROFILE.last().unwrap().version
        );
        assert_eq!(
            db.query_row("SELECT count(*) FROM history", [], |r| r.get::<_, i64>(0))
                .unwrap(),
            before
        );
        assert!(db
            .execute(
                "INSERT INTO map_glance(key,at,glance) VALUES (zeroblob(7),1,zeroblob(16))",
                []
            )
            .is_err());
    }

    #[test]
    fn cache_survives_reopen_expires_and_clears_every_owner() {
        let (dir, store, p) = setup();
        let image = jpeg(3, 4900);
        let digest = store.save_map_picture(p, image.clone()).unwrap();
        let mut g = glance(4096);
        g.node_picture = Some(digest.clone());
        assert!(store.save_map_glance(p, [3; 8], g));
        assert!(!store.save_map_glance(p, [3; 8], glance(4097)));
        assert!(store.save_map_site(p, "example.org", vec![3; 256 * 1024]));
        assert!(!store.save_map_site(p, "example.org", vec![0; 256 * 1024 + 1]));
        assert!(store.save_map_robots(p, "https://example.org".into(), vec![1; 65536]));
        assert!(!store.save_map_robots(p, "https://example.org/path?q=private".into(), vec![1]));
        drop(store);
        let store = SqliteStore::open(dir.path()).unwrap();
        assert_eq!(store.map_picture(p, digest.clone()), Some(image));
        assert!(!store.map_glance(p, [3; 8]).unwrap().stale(now_secs()));
        assert!(store.map_site(p, "example.org").is_some());
        assert!(store.map_robots(p, "https://example.org".into()).is_some());
        store.control_request(move |hub|hub.cache_conn(p).unwrap().execute_batch("UPDATE map_glance SET at=at-86401; UPDATE map_site SET at=at-86401; UPDATE map_robots SET at=at-86401;").unwrap()).unwrap();
        assert!(store.map_glance(p, [3; 8]).unwrap().stale(now_secs()));
        assert!(store.map_site(p, "example.org").is_none());
        assert!(store.map_robots(p, "https://example.org".into()).is_none());
        store
            .control_request(move |hub| {
                hub.cache_conn(p)
                    .unwrap()
                    .execute("UPDATE map_glance SET at=at-604800", [])
                    .unwrap()
            })
            .unwrap();
        assert!(store.map_glance(p, [3; 8]).is_none());
        assert!(store.clear_map_cache(p));
        assert!(store.map_picture(p, digest).is_none());
        assert!(!dir
            .path()
            .join("browser-cache")
            .join(p.to_string())
            .exists());
    }

    #[test]
    fn preview_bounds_navigation_identity_retirement_and_private_refusal() {
        let (dir, store, p) = setup();
        let private = ProfileId::from(88);
        let url = "https://example.org/page?personal";
        assert!(!store.save_tab_preview(private, 1.into(), url, jpeg(1, 1024)));
        assert!(store.save_map_picture(private, jpeg(1, 1024)).is_none());
        assert!(!store.save_map_glance(private, [1; 8], glance(64)));
        assert!(!store.save_map_site(private, "test", vec![1]));
        assert!(!store.save_map_robots(private, "https://example.org".into(), vec![1]));
        assert!(!dir.path().join("browser-cache").exists());
        assert!(!dir
            .path()
            .join(format!("profile-{private}.sqlite"))
            .exists());
        assert!(!store.save_tab_preview(p, 1.into(), url, vec![0; 100]));
        assert!(!store.save_tab_preview(p, 1.into(), url, vec![255, 216, 255, 0, 255, 217]));
        assert!(!store.save_tab_preview(p, 1.into(), url, jpeg(0, 81921)));
        // Seed the full cache in one actor turn, independent of the UI's RPC deadline.
        store
            .control_request(move |hub| {
                let address = Sha256::digest(url.as_bytes()).into();
                for i in 0..64 {
                    hub.put_preview(p, (i as u128).into(), address, &jpeg(i, 81920))
                        .unwrap();
                }
            })
            .unwrap();
        assert!(store.save_tab_preview(p, 64.into(), url, jpeg(64, 81920)));
        assert!(store.saved_tab_preview(p, 0.into(), url).is_none());
        assert!(store
            .saved_tab_preview(p, 64.into(), "https://else.example/")
            .is_none());
        assert_eq!(
            store.saved_tab_preview(p, 64.into(), url),
            Some(jpeg(64, 81920))
        );
        let folder = dir
            .path()
            .join("browser-cache")
            .join(p.to_string())
            .join("tab-previews");
        let total: u64 = folder
            .read_dir()
            .unwrap()
            .map(|e| e.unwrap().metadata().unwrap().len())
            .sum();
        assert_eq!(total, 64 * 81920);
        assert!(store.forget_tab_preview(p, 64.into()));
        assert_eq!(folder.read_dir().unwrap().count(), 63);
        assert!(store.saved_tab_preview(p, 64.into(), url).is_none());
    }
    #[test]
    fn picture_index_evicts_oldest_by_count_and_bytes() {
        let (_dir, store, p) = setup();
        for (rows, size) in [(4000, 1024), (911, 73728)] {
            store
                .control_request(move |hub| {
                    let tx = hub.cache_conn(p).unwrap().transaction().unwrap();
                    tx.execute("DELETE FROM map_picture", []).unwrap();
                    for i in 0..rows {
                        tx.execute(
                            "INSERT INTO map_picture VALUES (?1,?2,?3)",
                            params![format!("{i:064x}"), i, size],
                        )
                        .unwrap();
                    }
                    tx.commit().unwrap();
                })
                .unwrap();
            let newest = store.save_map_picture(p, jpeg(5, 73728)).unwrap();
            let (count,bytes,oldest):(u32,i64,bool)=store.control_request(move|hub|hub.cache_conn(p).unwrap().query_row(
                "SELECT COUNT(*),SUM(bytes),EXISTS(SELECT 1 FROM map_picture WHERE digest=?1) FROM map_picture",[format!("{:064x}",0)],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?)) ).unwrap()).unwrap();
            assert!(count <= 4000 && bytes <= MAP_BYTES && !oldest);
            assert!(store.map_picture(p, newest).is_some());
            println!("picture index after insert: {count} files, {bytes} bytes");
        }
    }

    #[test]
    fn digest_files_deduplicate_and_reconciliation_removes_only_orphans() {
        let (dir, store, p) = setup();
        let digest = store.save_map_picture(p, jpeg(0, 2048)).unwrap();
        assert_eq!(store.save_map_picture(p, jpeg(0, 2048)).unwrap(), digest);
        assert!(store.map_picture(p, "../test".into()).is_none());
        let folder = dir
            .path()
            .join("browser-cache")
            .join(p.to_string())
            .join("map-pictures");
        let orphan = folder.join(format!("{}.jpg", "f".repeat(64)));
        fs::write(&orphan, [1; 100]).unwrap();
        store.control_request(|hub| hub.prune_map_caches()).unwrap();
        assert!(!orphan.exists());
        assert_eq!(folder.read_dir().unwrap().count(), 1);
        assert!(store.map_picture(p, digest).is_some());
    }
}
