//! Both paths are private staging directories. Import only browser records,
//! never pending transfers, API clients, application sessions or their grants.
use super::*;
use std::collections::BTreeMap;
use std::path::Path;
use zephium_core::preferences::Preference;
use zephium_core::session::SessionState;

/// Return false to interrupt staging. SQLite and the backup loop also tick
/// during a single large profile.
pub type ImportProgress = std::sync::Arc<dyn Fn() -> bool + Send + Sync>;

pub struct StagedProfiles {
    pub(super) profiles: Vec<PersistedProfile>,
    pub(super) selected: Option<ProfileId>,
    pub(super) keys: HashSet<String>,
}
impl StagedProfiles {
    pub fn profiles(&self) -> &[PersistedProfile] {
        &self.profiles
    }
}

pub struct BrowserImport {
    pub staged: StagedProfiles,
    pub state: SessionState,
    pub visits: usize,
    pub bookmarks: usize,
    pub notes: usize,
    pub downloads: usize,
    pub unfinished: usize,
    pub skipped_downloads: usize,
    pub scripts: usize,
    pub download_preferences: usize,
    pub skipped_settings: usize,
    pub display: BTreeMap<String, String>,
}
impl BrowserImport {
    pub fn extension_key(id: ProfileId) -> String {
        format!("migration.extensions.{id}")
    }

    pub const DISPLAY: [Preference; 9] = [
        Preference::Appearance,
        Preference::Motion,
        Preference::Contrast,
        Preference::FontSize,
        Preference::Density,
        Preference::Material,
        Preference::Sidebar,
        Preference::Width,
        Preference::Zoom,
    ];
}
pub fn import_browser(
    copy: &Path,
    destination: &Path,
    progress: ImportProgress,
    extensions: &BTreeMap<ProfileId, String>,
    mut profile: impl FnMut(usize, usize),
) -> Result<BrowserImport, StoreOpenError> {
    if copy.file_name() != Some(std::ffi::OsStr::new("copy"))
        || destination.file_name() != Some(std::ffi::OsStr::new("ready"))
        || copy.parent() != destination.parent()
        || copy.parent().and_then(Path::file_name) != Some(std::ffi::OsStr::new(".carry-stage"))
    {
        return Err(rusqlite::Error::InvalidQuery.into());
    }
    let mut visits = 0;
    let mut bookmarks = 0;
    let mut notes = 0;
    let (mut downloads, mut unfinished, mut skipped_downloads, mut scripts, mut preferences) =
        (0, 0, 0, 0, 0);
    let mut source = Hub::open(copy.to_owned())?;
    let state = source.load()?.ok_or(rusqlite::Error::InvalidQuery)?;
    if !source.degraded_profile_ids().is_empty()
        || state.profiles.is_empty()
        || zephium_core::session::canonicalize(state.clone()) != state
    {
        return Err(rusqlite::Error::InvalidQuery.into());
    }
    let mut target = Hub::open(destination.to_owned())?;
    if target.has_authoritative_snapshot()? {
        return Err(rusqlite::Error::InvalidQuery.into());
    }
    target.save(&SessionState {
        profiles: state.profiles.clone(),
        ..Default::default()
    })?;
    let original_settings = source.app_setting_keys()?;
    for (name, value) in zephium_core::preferences::migrations(|key| source.app_setting(key)) {
        if !source.set_app_setting(name, &value)? {
            return Err(rusqlite::Error::InvalidQuery.into());
        }
    }
    let mut display = BTreeMap::new();
    for key in zephium_core::preferences::KEYS
        .iter()
        .copied()
        .chain(["keymap"])
    {
        let Some(mut value) = source.app_setting(key) else {
            continue;
        };
        if let Some(pref) = Preference::named(key)
            && BrowserImport::DISPLAY.contains(&pref)
        {
            if !pref.spec().accepts(&value) {
                continue;
            }
            if pref == Preference::Sidebar && value == "compact" {
                value = "hidden".into();
            }
            display.insert(key.to_owned(), value.clone());
        }
        if !target.set_app_setting(key, &value)? {
            return Err(rusqlite::Error::InvalidQuery.into());
        }
    }
    let skipped_settings = original_settings
        .difference(&target.app_setting_keys()?)
        .count();
    let selected = state
        .spaces
        .iter()
        .find(|s| Some(s.id) == state.active_space)
        .map(|s| s.profile);
    for (index, p) in state.profiles.iter().enumerate() {
        profile(index, state.profiles.len());
        if !progress() {
            return Err(rusqlite::Error::InvalidQuery.into());
        }
        let id = p.id;
        if let Some(list) = extensions.get(&id)
            && !target.set_app_setting(&BrowserImport::extension_key(id), list)?
        {
            return Err(rusqlite::Error::InvalidQuery.into());
        }
        let previous = source.profile_conn(id)?;
        notes += previous.query_row(
            "SELECT count(*) FROM user_resources WHERE kind='note' AND trashed=0",
            [],
            |row| row.get::<_, usize>(0),
        )?;
        let db = target.profile_conn(id)?;
        let tick = progress.clone();
        db.progress_handler(20_000, Some(move || !tick()))?;
        let path = copy.join(format!("profile-{id}.sqlite"));
        db.execute(
            "ATTACH DATABASE ? AS previous",
            [path
                .to_str()
                .ok_or(rusqlite::Error::InvalidPath(path.clone()))?],
        )?;
        let tx = db.transaction()?;
        tx.execute_batch("PRAGMA defer_foreign_keys=ON;
            INSERT INTO history SELECT * FROM previous.history ORDER BY id;
            INSERT INTO bookmarks SELECT * FROM previous.bookmarks;
            INSERT INTO site_zoom SELECT * FROM previous.site_zoom;
            INSERT INTO page_favicons SELECT * FROM previous.page_favicons;
            INSERT INTO search_queries SELECT * FROM previous.search_queries;
            INSERT INTO popup_sites SELECT * FROM previous.popup_sites;
            INSERT INTO download_sites SELECT * FROM previous.download_sites;
            INSERT INTO app_link_sites SELECT * FROM previous.app_link_sites;
            UPDATE page_permission_catalog SET revision=(SELECT revision FROM previous.page_permission_catalog WHERE id=1) WHERE id=1;
            INSERT INTO page_permission_grants SELECT * FROM previous.page_permission_grants;")?;
        scripts += tx.query_row("SELECT count(*) FROM previous.userscripts", [], |r| {
            r.get::<_, usize>(0)
        })?;
        preferences += tx.query_row(
            "SELECT count(*) FROM previous.download_preferences",
            [],
            |r| r.get::<_, usize>(0),
        )?;
        let (saved, stopped, skipped) = download_list(&tx, &progress)?;
        downloads += saved;
        unfinished += stopped;
        skipped_downloads += skipped;
        visits += tx.query_row("SELECT count(*) FROM history", [], |row| {
            row.get::<_, usize>(0)
        })?;
        bookmarks += tx.query_row("SELECT count(*) FROM bookmarks", [], |row| {
            row.get::<_, usize>(0)
        })?;
        tx.commit()?;
        db.execute_batch("DETACH DATABASE previous; PRAGMA wal_checkpoint(TRUNCATE);")?;
        if !matches!(
            target.load_page_permission_catalog(id)?,
            zephium_core::ports::store::PagePermissionCatalogLoadOutcome::Loaded(_)
        ) {
            return Err(rusqlite::Error::InvalidQuery.into());
        }
    }
    target.meta.execute(
        "ATTACH DATABASE ? AS previous",
        [copy
            .join("meta.sqlite")
            .to_str()
            .ok_or(rusqlite::Error::InvalidQuery)?],
    )?;
    target.meta.execute_batch(
        "INSERT OR REPLACE INTO profile_blocker_settings SELECT * FROM previous.profile_blocker_settings;
        INSERT OR REPLACE INTO profile_blocker_sites SELECT * FROM previous.profile_blocker_sites;
        INSERT OR REPLACE INTO profile_avatars SELECT * FROM previous.profile_avatars;
        DETACH DATABASE previous;",
    )?;
    Ok(BrowserImport {
        display,
        staged: StagedProfiles {
            profiles: state.profiles.clone(),
            selected,
            keys: target.app_setting_keys()?,
        },
        state,
        downloads,
        unfinished,
        skipped_downloads,
        scripts,
        download_preferences: preferences,
        skipped_settings,
        visits,
        bookmarks,
        notes,
    })
}

// History only. In particular a carried record must never authorize cleanup
// of a file in a running or restored 1.0 installation.
fn download_list(
    tx: &Connection,
    progress: &ImportProgress,
) -> rusqlite::Result<(usize, usize, usize)> {
    use zephium_core::downloads::*;
    let total: usize = tx.query_row("SELECT count(*) FROM previous.downloads", [], |r| r.get(0))?;
    let mut query = tx.prepare("SELECT id,session,revision,terminal,payload FROM previous.downloads ORDER BY id DESC LIMIT ?")?;
    let mut rows = query.query([MAX_DOWNLOAD_HISTORY])?;
    let mut insert = tx
        .prepare("INSERT INTO downloads(id,session,revision,terminal,payload) VALUES(?,?,?,1,?)")?;
    let (mut saved, mut stopped) = (0, 0);
    while let Some(row) = rows.next()? {
        if !progress() {
            return Err(rusqlite::Error::InvalidQuery);
        }
        let Ok(payload) = row.get_ref(4)?.as_str() else {
            continue;
        };
        let Ok(mut record) = super::downloads::decode_record(payload) else {
            continue;
        };
        if row.get::<_, String>(0)? != record.id.to_string()
            || row.get::<_, String>(1)? != record.session.to_string()
            || row.get::<_, i64>(2)? != i64::from(record.revision)
            || row.get::<_, bool>(3)? != record.state.terminal()
        {
            continue;
        }
        if !record.state.terminal() {
            record.state = DownloadState::Interrupted;
            record.error = Some(DownloadError::Unavailable);
            stopped += 1;
        }
        if record.state != DownloadState::Completed {
            record.destination = None;
            record.identity = None;
        }
        record.staging = None;
        record.staging_identity = None;
        record.writer = None;
        record.writer_released = true;
        let payload = serde_json::to_string(&record).map_err(|_| rusqlite::Error::InvalidQuery)?;
        insert.execute(params![
            record.id.to_string(),
            record.session.to_string(),
            record.revision,
            payload
        ])?;
        saved += 1;
    }
    Ok((saved, stopped, total - saved))
}
